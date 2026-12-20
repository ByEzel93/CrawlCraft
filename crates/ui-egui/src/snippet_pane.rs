//! The lower window's SERP Snippet tab: the selected page as a search result, with its title and
//! description to edit and the other things a result can show.

use crawlcraft_core::extraction::Item;
use crawlcraft_core::serp::{self, Device, Line};
use crawlcraft_core::{PageRecord, pixels};
use crawlcraft_engine::Command;
use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, Sense, Ui, vec2};

use crate::i18n::{tr, tr_args};
use crate::theme::Theme;
use crate::widgets::{dropdown_item, placeholder, toggle};
use crate::{DetailTab, Shell};

/// The longest text in front of a description.
const PREFIX_CHARS: usize = 80;
/// The width search results have for the texts.
const RESULT_WIDTH: f32 = 600.0;

/// A page's title and description.
#[derive(Clone, Default, PartialEq)]
struct Texts {
    title: String,
    description: String,
}

#[derive(Default)]
pub struct State {
    /// The page being edited; empty before the first one.
    url: String,
    texts: Texts,
    /// What the crawl's results hold now, and what they held when the page was selected.
    kept: Texts,
    was: Texts,
    device: Device,
    site_name: String,
    keywords: String,
    prefix: String,
    rich: String,
    stars: bool,
}

/// Puts edits in the crawl's results once another URL or tab is shown.
pub fn settle(shell: &mut Shell) {
    if shell.detail_tab != DetailTab::SerpSnippet || shell.selected_url.as_deref() != Some(shell.snippet.url.as_str()) {
        keep(shell);
        shell.snippet.url.clear();
    }
}

/// Puts edits in the crawl's results.
fn keep(shell: &mut Shell) {
    let s = &mut shell.snippet;
    if !s.url.is_empty() && s.texts != s.kept {
        s.kept = s.texts.clone();
        let Texts { title, description } = s.texts.clone();
        let url = s.url.clone();
        shell.run(Command::SetSnippet { url, title, description });
    }
}

pub fn show(shell: &mut Shell, ui: &mut Ui, r: &PageRecord) {
    let config = shell.session.config();
    if shell.selected_urls().len() > 1 {
        return placeholder(ui, &tr("Multiple URLs selected"));
    }
    if !config.extracts(Item::PageTitle) || !config.extracts(Item::MetaDescription) {
        return placeholder(ui, &tr("Titles and descriptions aren't kept with this configuration"));
    }
    let first = |texts: &[String]| texts.first().cloned().unwrap_or_default();
    let now = Texts { title: first(&r.titles), description: first(&r.meta_descriptions) };
    let s = &mut shell.snippet;
    // Another page, or the same one crawled again.
    if s.url != r.address || s.kept != now {
        (s.url, s.texts, s.kept, s.was) = (r.address.clone(), now.clone(), now.clone(), now);
    }
    let title = serp::title(&s.texts.title, s.device);
    let description = serp::description(&s.prefix, &s.texts.description, s.device);

    ui.painter().rect_filled(ui.max_rect(), 0.0, Theme::c().background);
    let mut done = false;
    egui::ScrollArea::vertical().id_salt("serp_snippet").auto_shrink(false).show(ui, |ui| {
        egui::Frame::new().fill(Theme::c().surface).inner_margin(14.0).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let beside = ui.available_width() > RESULT_WIDTH + 400.0;
            let layout = if beside { egui::Layout::left_to_right(egui::Align::Min) } else { egui::Layout::top_down(egui::Align::Min) };
            ui.with_layout(layout, |ui| {
                ui.allocate_ui(vec2(RESULT_WIDTH.min(ui.available_width()), 10.0), |ui| ui.vertical(|ui| result(ui, s, r, &title, &description)));
                ui.add_space(16.0);
                numbers(ui, &title, &description);
            });
        });
        egui::Frame::new().inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| done = form(ui, s));
    });
    if done {
        keep(shell);
    }
}

/// `text` with the keywords in bold.
fn marked(text: &str, keywords: &str, size: f32, color: Color32, wrap: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap;
    let mut add = |part: &str, font| job.append(part, 0.0, TextFormat { font_id: font, color, ..Default::default() });
    let mut at = 0;
    for word in serp::keywords(text, keywords) {
        add(&text[at..word.start], Theme::font(size));
        add(&text[word.clone()], Theme::bold(size));
        at = word.end;
    }
    add(&text[at..], Theme::font(size));
    job
}

/// The page as a search result.
fn result(ui: &mut Ui, s: &State, r: &PageRecord, title: &Line, description: &Line) {
    let c = Theme::c();
    ui.spacing_mut().item_spacing = vec2(8.0, 3.0);
    let host = url::Url::parse(&r.address).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_default();
    ui.horizontal(|ui| {
        let (dot, _) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::hover());
        ui.painter().circle_filled(dot.center(), 13.0, c.header);
        let letter = host.trim_start_matches("www.").chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
        ui.painter().text(dot.center(), egui::Align2::CENTER_CENTER, letter, Theme::bold(13.0), c.text_muted);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.label(egui::RichText::new(if s.site_name.trim().is_empty() { &host } else { &s.site_name }).font(Theme::font(14.0)).color(c.text));
            ui.label(egui::RichText::new(serp::url(&r.address, s.device)).font(Theme::font(s.device.url_px())).color(c.serp_green));
        });
    });
    ui.add(egui::Label::new(marked(&title.shown, &s.keywords, pixels::TITLE_PX, c.link_blue, f32::INFINITY)).extend());
    let prefix = if s.prefix.trim().is_empty() { String::new() } else { format!("{} ", s.prefix.trim()) };
    ui.label(marked(&format!("{prefix}{}", description.shown), &s.keywords, pixels::DESCRIPTION_PX, c.text_muted, RESULT_WIDTH));
    if !s.rich.trim().is_empty() {
        ui.horizontal(|ui| {
            if s.stars {
                ui.add(Stars(5));
            }
            ui.label(egui::RichText::new(&s.rich).font(Theme::font(pixels::DESCRIPTION_PX)).color(c.text_muted));
        });
    }
}

/// Stars in a row.
struct Stars(u8);

impl egui::Widget for Stars {
    fn ui(self, ui: &mut Ui) -> egui::Response {
        let (rect, resp) = ui.allocate_exact_size(vec2(15.0 * f32::from(self.0), 14.0), Sense::hover());
        for i in 0..self.0 {
            star(ui.painter(), egui::pos2(rect.left() + 7.5 + 15.0 * f32::from(i), rect.center().y), 6.5);
        }
        resp
    }
}

fn star(p: &egui::Painter, c: egui::Pos2, radius: f32) {
    let at = |i: usize, r: f32| c + r * egui::Vec2::angled(std::f32::consts::PI * (i as f32 / 5.0 - 0.5));
    // Triangles from the middle: a star isn't convex, so it can't be filled in one piece.
    for i in 0..10 {
        let r = |i: usize| if i.is_multiple_of(2) { radius } else { radius * 0.45 };
        p.add(egui::Shape::convex_polygon(vec![c, at(i, r(i)), at(i + 1, r(i + 1))], Theme::c().orange, egui::Stroke::NONE));
    }
}

/// The table of characters and pixels.
fn numbers(ui: &mut Ui, title: &Line, description: &Line) {
    let c = Theme::c();
    let cell = |ui: &mut Ui, text: String, color: Color32, bold: bool| {
        let font = if bold { Theme::bold(Theme::FONT) } else { Theme::font(Theme::FONT) };
        ui.label(egui::RichText::new(text).font(font).color(color));
    };
    egui::Grid::new("serp_numbers").striped(true).spacing(vec2(16.0, 4.0)).show(ui, |ui| {
        for h in ["", "Characters", "", "", "Pixels", "", ""] {
            cell(ui, if h.is_empty() { String::new() } else { tr(h) }, c.text, true);
        }
        ui.end_row();
        for h in ["Element", "Length", "Displayed", "Truncated", "Length", "Available", "Remaining"] {
            cell(ui, tr(h), c.text, true);
        }
        ui.end_row();
        for (name, l) in [("Title", title), ("Description", description)] {
            let judged = |bad: bool| if bad { c.danger } else { c.serp_green };
            cell(ui, tr(name), c.text, false);
            cell(ui, l.chars.to_string(), c.text, false);
            cell(ui, l.displayed.to_string(), c.text, false);
            cell(ui, l.truncated().to_string(), judged(l.truncated() > 0), false);
            cell(ui, l.width.to_string(), c.text, false);
            cell(ui, l.limit.to_string(), c.text, false);
            cell(ui, l.remaining().to_string(), judged(l.remaining() < 0), false);
            ui.end_row();
        }
    });
}

/// The fields. Returns whether an edit of the title or description is done.
fn form(ui: &mut Ui, s: &mut State) -> bool {
    ui.spacing_mut().item_spacing = vec2(10.0, 8.0);
    let mut done = false;
    ui.columns(2, |cols| {
        let [left, right] = cols else { return };
        egui::Grid::new("serp_texts").num_columns(2).show(left, |ui| {
            let room = |limit: u32| tr_args("At most {0} pixels are shown.", &[&limit.to_string()]);
            label(ui, "Title", None);
            let edit = egui::TextEdit::singleline(&mut s.texts.title).desired_width(f32::INFINITY);
            let tip = tr("The title as the crawl found it. Change it to see the result; the tables and reports get it too.");
            done |= ui.add(edit).on_hover_text(format!("{tip}\n{}", room(s.device.title_limit()))).lost_focus();
            ui.end_row();
            label(ui, "Description", None);
            let edit = egui::TextEdit::multiline(&mut s.texts.description).desired_width(f32::INFINITY).desired_rows(5);
            let tip = tr("The meta description as the crawl found it. Change it to see the result; the tables and reports get it too.");
            done |= ui.add(edit).on_hover_text(format!("{tip}\n{}", room(s.device.description_limit()))).lost_focus();
            ui.end_row();
            ui.label("");
            let tip = tr("Take back the changes to this title and description. After another URL is selected, they stay.");
            if ui.add_enabled(s.texts != s.was, egui::Button::new(tr("Revert Changes"))).on_hover_text(tip).clicked() {
                s.texts = s.was.clone();
                done = true;
            }
            ui.end_row();
        });
        egui::Grid::new("serp_result").num_columns(2).show(right, |ui| {
            let sizes = [pixels::TITLE_PX, s.device.url_px(), pixels::DESCRIPTION_PX].map(|px| format!("{px:.0}"));
            let tip = tr("Where the result is shown. The font sizes and the room for the texts differ.");
            let fonts = tr_args("Font sizes: title {0}, URL {1}, description {2} pixels.", &sizes.each_ref().map(String::as_str));
            label(ui, "Device", Some(format!("{tip}\n{fonts}")));
            egui::ComboBox::from_id_salt("serp_device").width(PRESETS).selected_text(tr(s.device.label())).show_ui(ui, |ui| {
                for d in Device::ALL {
                    if dropdown_item(ui, d == s.device, &tr(d.label()), None).clicked() {
                        s.device = d;
                    }
                }
            });
            ui.end_row();
            label(ui, "Site Name", None);
            ui.add(egui::TextEdit::singleline(&mut s.site_name).desired_width(f32::INFINITY));
            ui.end_row();
            label(ui, "Keywords", Some(tr("Words to show in bold in the title and description.")));
            ui.add(egui::TextEdit::singleline(&mut s.keywords).desired_width(f32::INFINITY));
            ui.end_row();
            label(ui, "Description Prefix", Some(tr("Text in front of the description, such as a date. It takes room from the description.")));
            let today = chrono::Local::now().format("%d.%m.%Y").to_string();
            ui.horizontal(|ui| {
                preset(ui, "serp_prefix", &mut s.prefix, &[("None", String::new()), ("Date", format!("{today} -")), ("Products", tr("10 products -"))]);
                ui.add(egui::TextEdit::singleline(&mut s.prefix).char_limit(PREFIX_CHARS).desired_width(f32::INFINITY));
            });
            ui.end_row();
            label(ui, "Rich Snippet", Some(tr("An extra line under the description. It takes no room from it.")));
            ui.horizontal(|ui| {
                let event = tr_args("{0} - Online event", &[&today]);
                let texts = [("None", String::new()), ("Reviews", tr("Rating: 4.5 - 12 reviews")), ("People", tr("Jane Doe - Author")), ("Events", event)];
                preset(ui, "serp_rich", &mut s.rich, &texts);
                let width = (ui.available_width() - 80.0).max(60.0);
                ui.add(egui::TextEdit::singleline(&mut s.rich).desired_width(width));
                s.stars &= !s.rich.is_empty();
                ui.add_enabled_ui(!s.rich.is_empty(), |ui| toggle(ui, &mut s.stars, &tr("Stars")).on_hover_text(tr("Stars")));
                ui.add(Stars(1));
            });
            ui.end_row();
        });
    });
    done
}

/// The width of the choices.
const PRESETS: f32 = 110.0;

fn label(ui: &mut Ui, text: &str, tip: Option<String>) {
    let resp = ui.label(tr(text));
    if let Some(tip) = tip {
        resp.on_hover_text(tip);
    }
}

/// A choice of ready texts for the field beside it, named after the one it holds.
fn preset(ui: &mut Ui, id: &str, text: &mut String, texts: &[(&str, String)]) {
    let now = texts.iter().find(|(_, t)| t == text).map_or(String::new(), |(name, _)| tr(name));
    egui::ComboBox::from_id_salt(id).width(PRESETS).selected_text(&now).show_ui(ui, |ui| {
        for (name, t) in texts {
            if dropdown_item(ui, t == text, &tr(name), None).clicked() {
                text.clone_from(t);
            }
        }
    });
}
