//! The lower window's View Source tab: a page's HTML, visible content or Markdown, as served and as
//! rendered, each with a search and an export, or the differences between them.

use crawlcraft_core::dom::{Dom, Sought};
use crawlcraft_core::extraction::Item;
use crawlcraft_core::{PageRecord, Rendering};
use crawlcraft_engine::Command;
use crawlcraft_engine::bulk::{PageFile, page_text};
use egui::{Align, Key, Layout, Rect, Stroke, Ui, pos2, vec2};

use crate::Shell;
use crate::code_view::{CodeText, Comparison};
use crate::i18n::tr;
use crate::theme::Theme;
use crate::widgets::{Glyph, dropdown_item, light_button, placeholder, search_field, separator, toggle_button};

const KINDS: [(PageFile, &str); 3] = [(PageFile::Source, "HTML"), (PageFile::Text, "Visible Content"), (PageFile::Markdown, "Markdown")];

pub struct State {
    kind: PageFile,
    differences: bool,
    preview: [bool; 2],
    /// What the sides were made from: the address, the data's generation and the kind.
    key: Option<(String, u64, PageFile)>,
    /// The page as served and as rendered; `None` when there is nothing to show.
    sides: [Option<CodeText>; 2],
    comparison: Option<Comparison>,
    /// An element to show: the page's address and a selector.
    wanted: Option<(String, Sought)>,
}

impl Default for State {
    fn default() -> Self {
        State { kind: PageFile::Source, differences: false, preview: [false; 2], key: None, sides: [None, None], comparison: None, wanted: None }
    }
}

impl State {
    /// Shows the HTML of `address` at an element, the next time the tab is drawn.
    pub fn point_at(&mut self, address: String, sought: Sought) {
        (self.kind, self.differences, self.wanted) = (PageFile::Source, false, Some((address, sought)));
    }
}

pub fn show(shell: &mut Shell, ui: &mut Ui, record: Option<&PageRecord>) {
    let full = ui.available_rect_before_wrap();
    ui.painter().rect_filled(full, 0.0, Theme::c().background);
    let bar = full.with_max_y(full.top() + Theme::FILTER_BAR_HEIGHT);
    let rest = full.with_min_y(bar.bottom());
    let config = shell.session.config();
    if let Some(r) = record {
        read(shell, r);
        point(shell, r);
    }
    let both = record.is_some() && shell.source.sides.iter().all(Option::is_some);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(bar.shrink2(vec2(8.5, Theme::BAR_INSET))).layout(Layout::left_to_right(Align::Center)));
    choices(&mut shell.source, &mut child, both);
    ui.painter().hline(full.x_range(), bar.bottom(), Stroke::new(1.0, Theme::c().border));

    let mut body = ui.new_child(egui::UiBuilder::new().max_rect(rest));
    let Some(r) = record else { return placeholder(&mut body, &tr("No URL selected")) };
    if shell.selected_urls().len() > 1 {
        return placeholder(&mut body, &tr("Multiple URLs selected"));
    }
    if !r.internal {
        return placeholder(&mut body, &tr("Only internal pages are kept"));
    }
    if both && shell.source.differences {
        let s = &mut shell.source;
        let html = s.kind == PageFile::Source;
        let text = |i: usize| s.sides.get(i).and_then(Option::as_ref).map(CodeText::text).unwrap_or_default();
        let shown = s.comparison.get_or_insert_with(|| Comparison::new(text(0), text(1), html));
        if shown.is_empty() {
            return placeholder(&mut body, &tr("Rendering changed nothing here"));
        }
        body.painter().rect_filled(rest, 0.0, Theme::c().surface);
        return shown.show(&mut body);
    }
    if r.kind == crawlcraft_core::page::ContentKind::Pdf && shell.source.sides.iter().all(Option::is_none) {
        let why = match (shell.source.kind, &r.pdf) {
            (PageFile::Text, Some(p)) if p.file.is_some() => "No text could be read from this PDF",
            (PageFile::Text, _) => "This PDF's text wasn't kept. Turn on Store PDF in Configuration > Crawl > Extraction.",
            _ => "A PDF has no HTML. Choose Visible Content.",
        };
        return placeholder(&mut body, &tr(why));
    }
    let rendered = r.is_html() && (config.render.mode == Rendering::JavaScript || r.rendered_source.is_some());
    let width = if rendered { rest.width() / 2.0 } else { rest.width() };
    for i in 0..if rendered { 2 } else { 1 } {
        let rect = Rect::from_min_size(pos2(rest.left() + width * i as f32, rest.top()), vec2(width, rest.height()));
        let kept = config.extracts(if i == 0 { Item::Html } else { Item::RenderedHtml });
        side(shell, &mut ui.new_child(egui::UiBuilder::new().max_rect(rect)), r, i, kept);
        if i > 0 {
            ui.painter().vline(rect.left(), rect.y_range(), Stroke::new(1.0, Theme::c().border));
        }
    }
}

/// Marks the element asked for, in the rendered HTML if there is one: that is what was checked.
fn point(shell: &mut Shell, r: &PageRecord) {
    let Some((_, sought)) = shell.source.wanted.take_if(|w| w.0 == r.address) else { return };
    let code = shell.source.sides.iter_mut().rev().flatten().next();
    let shown = code.is_some_and(|c| {
        let at = Dom::parse(c.text()).tag_of(c.text(), &sought, r.base().as_ref());
        at.is_some_and(|at| {
            c.mark(at);
            true
        })
    });
    if !shown {
        shell.message = Some(("The element isn't in the kept HTML".into(), true));
    }
}

/// Makes the texts of a page not read yet.
fn read(shell: &mut Shell, r: &PageRecord) {
    let key = (r.address.clone(), shell.session.generation(), shell.source.kind);
    if shell.source.key.as_ref() == Some(&key) {
        return;
    }
    let config = shell.session.config();
    let s = &mut shell.source;
    // During a crawl the data changes all the time; a page that stayed the same keeps its place.
    let same_page = s.key.as_ref().is_some_and(|k| (&k.0, k.2) == (&key.0, key.2));
    let mut changed = !same_page;
    for (i, side) in s.sides.iter_mut().enumerate() {
        match page_text(s.kind, i == 1, r, &config) {
            Some((_, text)) => {
                if !same_page || side.as_ref().is_none_or(|c| c.text() != text) {
                    side.get_or_insert_default().set(text, s.kind == PageFile::Source);
                    changed = true;
                }
            }
            None => changed |= side.take().is_some(),
        }
    }
    if changed {
        s.comparison = None;
    }
    s.key = Some(key);
}

/// What to show, and whether as differences.
fn choices(s: &mut State, ui: &mut Ui, both: bool) {
    let name = |kind| tr(KINDS.iter().find(|k| k.0 == kind).map_or("", |k| k.1));
    egui::ComboBox::from_id_salt("source_kind").width(150.0).selected_text(name(s.kind)).show_ui(ui, |ui| {
        for (kind, label) in KINDS {
            if dropdown_item(ui, kind == s.kind, &tr(label), None).clicked() {
                s.kind = kind;
            }
        }
    });
    separator(ui, Theme::CONTROL_HEIGHT);
    ui.add_enabled_ui(both, |ui| {
        let tip = tr("What rendering changed on the page. It needs both the original and the rendered HTML.");
        if toggle_button(ui, &tr("Show Differences"), both && s.differences).on_hover_text(&tip).on_disabled_hover_text(tip).clicked() {
            s.differences = !s.differences;
        }
    });
}

/// One side: its bar, then its text.
fn side(shell: &mut Shell, ui: &mut Ui, r: &PageRecord, i: usize, kept: bool) {
    let full = ui.available_rect_before_wrap();
    let bar = full.with_max_y(full.top() + Theme::FILTER_BAR_HEIGHT);
    let kind = shell.source.kind;
    let mut export = false;
    let mut controls = ui.new_child(egui::UiBuilder::new().max_rect(bar.shrink2(vec2(8.5, Theme::BAR_INSET))).layout(Layout::left_to_right(Align::Center)));
    controls.label(egui::RichText::new(tr(["Original", "Rendered"].get(i).copied().unwrap_or_default())).font(Theme::bold(Theme::FONT)));
    controls.with_layout(Layout::right_to_left(Align::Center), |ui| {
        let s = &mut shell.source;
        let Some(code) = s.sides.get_mut(i).and_then(Option::as_mut) else { return };
        export = light_button(ui, &tr("Export"), 94.5, Glyph::Upload, true).on_hover_text(tr("Save this text to a file in Downloads")).clicked();
        separator(ui, Theme::CONTROL_HEIGHT);
        let reading = kind == PageFile::Markdown && s.preview.get(i).copied().unwrap_or(false);
        if !reading {
            let (hit, n) = code.found();
            if toggle_button(ui, "›", false).on_hover_text(tr("Next")).clicked() {
                code.step(true);
            }
            if toggle_button(ui, "‹", false).on_hover_text(tr("Previous")).clicked() {
                code.step(false);
            }
            // Room for the count, and for the preview's button.
            let beside = if kind == PageFile::Markdown { 160.0 } else { 70.0 };
            let width = (ui.available_width() - beside).clamp(60.0, 200.0);
            let field = search_field(ui, &mut code.search, width, ["source_search", "rendered_search"].get(i).copied().unwrap_or_default(), &tr("Search..."));
            code.find();
            if field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                code.step(!ui.input(|i| i.modifiers.shift));
                field.request_focus();
            }
            if !code.search.is_empty() {
                ui.add_space(4.0);
                ui.label(egui::RichText::new(format!("{hit}/{n}")).color(Theme::c().text_muted));
            }
        }
        if kind == PageFile::Markdown
            && toggle_button(ui, &tr("Preview"), reading).clicked()
            && let Some(preview) = s.preview.get_mut(i)
        {
            *preview = !reading;
        }
    });
    ui.painter().hline(full.x_range(), bar.bottom(), Stroke::new(1.0, Theme::c().border_faint));
    if export {
        let name = ["view_source_original", "view_source_rendered"].get(i).copied().unwrap_or_default();
        let ext = match kind {
            PageFile::Text => "txt",
            PageFile::Markdown => "md",
            _ => "html",
        };
        let path = shell.export_path(name, ext);
        shell.run(Command::ExportSource { url: r.address.clone(), rendered: i == 1, what: kind, path });
    }
    let mut body = ui.new_child(egui::UiBuilder::new().max_rect(full.with_min_y(bar.bottom() + 1.0)));
    let s = &mut shell.source;
    let Some(code) = s.sides.get_mut(i).and_then(Option::as_mut) else {
        let why = match (kept, kind) {
            (false, _) => ["The original HTML isn't kept with this configuration", "The rendered HTML isn't kept with this configuration"]
                .get(i)
                .copied()
                .unwrap_or_default(),
            (true, PageFile::Source) => "No HTML was kept for this URL.",
            _ => "The page has no visible content",
        };
        return placeholder(&mut body, &tr(why));
    };
    body.painter().rect_filled(body.max_rect(), 0.0, Theme::c().surface);
    if kind == PageFile::Markdown && s.preview.get(i).copied().unwrap_or(false) {
        egui::ScrollArea::vertical().id_salt(("markdown", i)).auto_shrink(false).show(&mut body, |ui| {
            egui::Frame::new().inner_margin(10.0).show(ui, |ui| crate::markdown::show(ui, code.text()));
        });
    } else {
        code.show(&mut body, ("source", i));
    }
}
