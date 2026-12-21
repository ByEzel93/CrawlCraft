//! The visual extractor: a page to click on, and the extractor that finds what was clicked.

use egui::{Color32, Rect, RichText, Sense, Stroke, StrokeKind, TextEdit, TextureHandle, Ui, UiBuilder, pos2, vec2};

use crate::custom_window::{EXTRACTORS, combo, new_extractor};
use crate::html_tree::HtmlTree;
use crate::i18n::tr;
use crate::theme::Theme;
use crate::widgets::{self, Glyph, icon_button, ok_cancel, placeholder, search_field, toggle_button};
use crawlcraft_core::CrawlConfig;
use crawlcraft_core::custom::{ExtractBy, ExtractWhat, Extractor, MAX_CUSTOM, extract};
use crawlcraft_core::dom::XValue;
use crawlcraft_core::picked::{Picked, Suggestions, split_attribute, with_attribute};
use crawlcraft_engine::visual::{News, Size, Viewer};

const PANEL: f32 = 400.0;
const LABEL: f32 = 130.0;
const GAP: f32 = 10.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum View {
    #[default]
    WebPage,
    Rendered,
    Source,
}

#[derive(Clone, Debug, Default, PartialEq)]
enum Stage {
    #[default]
    Idle,
    Loading,
    Done,
    Failed(String),
}

pub struct VisualExtractor {
    /// A copy of the extractors, which OK keeps.
    list: Vec<Extractor>,
    at: usize,
    url: String,
    viewer: Option<Viewer>,
    size: Option<Size>,
    view: View,
    page: Stage,
    source_stage: Stage,
    picture: Option<TextureHandle>,
    marks: Vec<[f32; 4]>,
    rendered: HtmlTree,
    source: HtmlTree,
    suggestions: Suggestions,
    search: String,
    /// What the extractor gives on the page as rendered, and as served.
    previews: [Vec<String>; 2],
    /// The extractor the marks and previews are of; `None` once a page came.
    shown: Option<Extractor>,
}

/// Whether the window can work on it: a regular expression and a function's value have no element.
pub fn can_edit(e: &Extractor) -> bool {
    e.by != ExtractBy::Regex && e.what != ExtractWhat::FunctionValue
}

impl VisualExtractor {
    pub fn new(list: &[Extractor], at: usize) -> VisualExtractor {
        VisualExtractor {
            list: list.to_vec(),
            at,
            url: String::new(),
            viewer: None,
            size: None,
            view: View::default(),
            page: Stage::default(),
            source_stage: Stage::default(),
            picture: None,
            marks: Vec::new(),
            rendered: HtmlTree::default(),
            source: HtmlTree::default(),
            suggestions: Suggestions::default(),
            search: String::new(),
            previews: Default::default(),
            shown: None,
        }
    }

    fn open(&mut self, ctx: &egui::Context, config: &CrawlConfig) {
        if self.url.trim().is_empty() {
            return;
        }
        let size = self.size.unwrap_or(Size { width: 880, height: 640, scale: ctx.pixels_per_point() });
        let viewer = self.viewer.get_or_insert_with(|| {
            let ctx = ctx.clone();
            Viewer::new(config.clone(), size, move || ctx.request_repaint())
        });
        viewer.open(self.url.trim());
        self.loading();
    }

    fn loading(&mut self) {
        (self.page, self.source_stage) = (Stage::Loading, Stage::Loading);
        (self.picture, self.shown) = (None, None);
        self.marks.clear();
        self.suggestions = Suggestions::default();
        self.rendered.set(String::new());
        self.source.set(String::new());
    }

    fn hear(&mut self, ctx: &egui::Context) {
        while let Some(news) = self.viewer.as_ref().and_then(Viewer::news) {
            match news {
                News::Loading(url) => {
                    self.url = url;
                    self.loading();
                }
                News::Failed(why) => {
                    if self.page != Stage::Done {
                        self.source_stage = Stage::Failed(why.clone());
                    }
                    self.page = Stage::Failed(why);
                }
                News::Rendered { url, html } => {
                    self.url = url;
                    self.rendered.set(html);
                    (self.page, self.shown) = (Stage::Done, None);
                }
                News::Source(Ok(html)) => {
                    self.source.set(html);
                    (self.source_stage, self.shown) = (Stage::Done, None);
                }
                News::Source(Err(why)) => self.source_stage = Stage::Failed(why),
                News::Picture { jpeg, marks } => {
                    if let Some(image) = widgets::decode(&jpeg, ctx.input(|i| i.max_texture_side)) {
                        self.picture = Some(ctx.load_texture("visual_page", image, egui::TextureOptions::LINEAR));
                    }
                    self.marks = marks;
                }
                News::Picked(picked) => self.pick(&picked),
            }
        }
    }

    /// Suggests paths to an element, and takes the likeliest.
    fn pick(&mut self, picked: &Picked) {
        self.suggestions = picked.suggestions();
        self.search.clear();
        let Some(e) = self.list.get_mut(self.at) else { return };
        // An attribute asked for stays while the elements picked have it.
        let attribute = Some(attribute(e)).filter(|a| self.suggestions.attributes.contains(a)).unwrap_or_default();
        if let Some(first) = paths(&self.suggestions, e.by).first() {
            e.expr.clone_from(first);
            set_attribute(e, &attribute);
        }
    }

    /// Works out what the extractor finds, when it or a page changed.
    fn follow(&mut self) {
        let Some(e) = self.list.get(self.at) else { return };
        if self.shown.as_ref() == Some(e) {
            return;
        }
        for (tree, preview) in [&mut self.rendered, &mut self.source].into_iter().zip(&mut self.previews) {
            let found = if e.expr.trim().is_empty() { Vec::new() } else { extract(tree.html(), tree.dom(), e).unwrap_or_default() };
            *preview = found.into_iter().map(|v| v.trim().replace(['\n', '\r'], "\t")).collect();
            let elements = match e.by {
                ExtractBy::Css => tree.dom().select(&e.expr).unwrap_or_default(),
                _ => {
                    let nodes = tree.dom().xpath(split_attribute(&e.expr).0).unwrap_or_default();
                    nodes.into_iter().filter_map(|v| if let XValue::Node(n) = v { Some(n) } else { None }).collect()
                }
            };
            tree.mark(elements);
        }
        if let Some(v) = &self.viewer {
            v.mark(e);
        }
        self.shown = Some(e.clone());
    }

    fn go_to(&mut self, at: usize) {
        self.at = at;
        self.suggestions = Suggestions::default();
        self.search.clear();
    }

    /// The nearest extractor before or after this one that the window can work on.
    fn beside(&self, back: bool) -> Option<usize> {
        let usable = |&i: &usize| self.list.get(i).is_some_and(can_edit);
        if back { (0..self.at).rev().find(usable) } else { (self.at + 1..self.list.len()).find(usable) }
    }

    fn page_view(&mut self, ui: &mut Ui) {
        let room = ui.available_rect_before_wrap();
        let size = Size { width: room.width() as u32, height: room.height() as u32, scale: ui.ctx().pixels_per_point() };
        if self.size != Some(size) {
            self.size = Some(size);
            if let Some(v) = &self.viewer {
                v.resize(size);
            }
        }
        let Some(picture) = &self.picture else { return waiting(ui) };
        let resp = ui.allocate_rect(room, Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, tr("Web Page")));
        let p = ui.painter().with_clip_rect(room);
        p.image(picture.id(), room, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        for &[x, y, w, h] in &self.marks {
            let mark = Rect::from_min_size(room.min + vec2(x, y), vec2(w, h));
            p.rect_filled(mark, 0.0, Color32::from_rgba_unmultiplied(22, 250, 20, 51));
            p.rect_stroke(mark, 0.0, Stroke::new(1.0, Color32::BLACK), StrokeKind::Inside);
        }
        let Some(viewer) = &self.viewer else { return };
        if let Some(at) = resp.interact_pointer_pos().filter(|_| resp.clicked()) {
            let at = at - room.min;
            viewer.click(at.x, at.y, ui.input(|i| i.modifiers.command));
        }
        if let Some(at) = resp.hover_pos() {
            let by = ui.input(|i| i.smooth_scroll_delta());
            if by != vec2(0.0, 0.0) {
                let at = at - room.min;
                viewer.scroll(at.x, at.y, [-by.x, -by.y]);
            }
        }
    }

    fn left(&mut self, ui: &mut Ui, config: &CrawlConfig) {
        ui.horizontal(|ui| {
            ui.set_min_height(Theme::CONTROL_HEIGHT);
            let views = [(View::WebPage, "Web Page"), (View::Rendered, "Rendered HTML"), (View::Source, "Source HTML")];
            let taken: f32 =
                views.iter().map(|(_, l)| widgets::text_width(ui.painter(), &tr(l), &Theme::font(Theme::FONT)) + 22.0 + ui.spacing().item_spacing.x).sum();
            let hint = tr("Enter a URL and press Enter");
            let edit = ui.add(TextEdit::singleline(&mut self.url).hint_text(&hint).desired_width((ui.available_width() - taken - 12.0).max(120.0)));
            edit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, &hint));
            if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                self.open(ui.ctx(), config);
            }
            for (view, label) in views {
                if toggle_button(ui, &tr(label), self.view == view).clicked() {
                    self.view = view;
                }
            }
        });
        ui.add_space(6.0);
        let stage = if self.view == View::Source { &self.source_stage } else { &self.page };
        match stage {
            Stage::Idle => placeholder(ui, &idle()),
            Stage::Loading => waiting(ui),
            Stage::Failed(why) => placeholder(ui, &format!("{}\n{}", tr("The page can't be shown"), crate::i18n::problem(why))),
            Stage::Done => {
                let (tree, id) = match self.view {
                    View::WebPage => return self.page_view(ui),
                    View::Rendered => (&mut self.rendered, "visual_rendered"),
                    View::Source => (&mut self.source, "visual_source"),
                };
                if let Some(id) = tree.show(ui, id) {
                    let picked = Picked::in_dom(tree.dom(), id);
                    self.pick(&picked);
                }
            }
        }
    }

    fn right(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.y = 6.0;
        title(ui, "Extraction");
        self.settings(ui);
        ui.add_space(4.0);
        self.steps(ui);
        ui.add_space(GAP);
        let room = (ui.available_height() - 3.0 * 22.0 - Theme::CONTROL_HEIGHT - 2.0 * GAP - 40.0).max(180.0);
        title(ui, "Suggestions");
        search_field(ui, &mut self.search, PANEL, "visual_suggestions", &tr("Search..."));
        if let Some(e) = self.list.get_mut(self.at) {
            let sought = self.search.trim().to_lowercase();
            let fits: Vec<&String> = paths(&self.suggestions, e.by).iter().filter(|s| s.to_lowercase().contains(&sought)).collect();
            let attribute = attribute(e);
            let path = if e.by == ExtractBy::XPath { split_attribute(&e.expr).0 } else { &e.expr };
            let chosen = fits.iter().position(|s| *s == path);
            if let Some(s) = lines(ui, "visual_paths", room * 0.4, &fits, chosen).and_then(|i| fits.get(i)) {
                e.expr.clone_from(s);
                set_attribute(e, &attribute);
            }
        }
        for (i, name) in ["Rendered HTML Preview", "Source HTML Preview"].into_iter().enumerate() {
            ui.add_space(GAP);
            title(ui, name);
            let found: Vec<&String> = self.previews.get(i).into_iter().flatten().collect();
            lines(ui, name, room * 0.3, &found, None);
        }
    }

    fn settings(&mut self, ui: &mut Ui) {
        let Some(e) = self.list.get_mut(self.at) else { return };
        let row = |ui: &mut Ui, name: &str, add: &mut dyn FnMut(&mut Ui)| {
            ui.horizontal(|ui| {
                ui.allocate_ui_with_layout(vec2(LABEL, Theme::CONTROL_HEIGHT), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.set_min_width(LABEL);
                    ui.label(tr(name));
                });
                add(ui);
            });
        };
        let text = |ui: &mut Ui, value: &mut String, name: &str, width: f32| {
            let edit = ui.add(TextEdit::singleline(value).desired_width(width));
            edit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tr(name)));
            edit.changed()
        };
        row(ui, "Name", &mut |ui| _ = text(ui, &mut e.name, "Name", f32::INFINITY));
        row(ui, "Expression", &mut |ui| _ = text(ui, &mut e.expr, "Expression", f32::INFINITY));
        let before = e.by;
        row(ui, "Type", &mut |ui| combo(ui, "visual_by", &mut e.by, &[ExtractBy::XPath, ExtractBy::Css], ExtractBy::label, 180.0));
        if e.by != before {
            // The same place in the other list, with the same attribute.
            let asked = if before == ExtractBy::XPath { split_attribute(&e.expr).1.unwrap_or_default().to_string() } else { std::mem::take(&mut e.attribute) };
            let old = if before == ExtractBy::XPath { split_attribute(&e.expr).0 } else { &e.expr };
            let place = paths(&self.suggestions, before).iter().position(|s| s == old).unwrap_or(0);
            let new = paths(&self.suggestions, e.by);
            if let Some(path) = new.get(place).or(new.first()) {
                e.expr.clone_from(path);
                set_attribute(e, &asked);
            }
        }
        let what = [ExtractWhat::Element, ExtractWhat::InnerHtml, ExtractWhat::Text];
        row(ui, "Data", &mut |ui| combo(ui, "visual_what", &mut e.what, &what, ExtractWhat::label, 180.0));
        row(ui, "Attribute (optional)", &mut |ui| {
            let mut name = attribute(e);
            let known = &self.suggestions.attributes;
            let mut changed = text(ui, &mut name, "Attribute (optional)", ui.available_width() - 40.0);
            ui.add_enabled_ui(!known.is_empty(), |ui| {
                let button = icon_button(ui, Glyph::List, &tr("The element's attributes"));
                widgets::dropdown(&button, |ui| {
                    for a in known {
                        if widgets::dropdown_item(ui, *a == name, a, None).clicked() {
                            name.clone_from(a);
                            changed = true;
                        }
                    }
                });
            });
            if changed {
                set_attribute(e, &name);
            }
        });
    }

    fn steps(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            for (glyph, name, back) in [(Glyph::Up, "Previous", true), (Glyph::Down, "Next", false)] {
                let to = self.beside(back);
                let button = ui.add_enabled_ui(to.is_some(), |ui| icon_button(ui, glyph, &tr(name))).inner;
                if let Some(to) = to.filter(|_| button.clicked()) {
                    self.go_to(to);
                }
            }
            ui.label(RichText::new(format!("{}/{}", self.at + 1, self.list.len())).color(Theme::c().text_muted));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add_enabled(self.list.len() < MAX_CUSTOM, egui::Button::new(tr("+ Add Extractor"))).clicked() {
                    let mut new = new_extractor(self.list.len());
                    EXTRACTORS.rename(&mut self.list, &mut new);
                    self.list.push(new);
                    self.go_to(self.list.len() - 1);
                }
            });
        });
    }
}

/// Shows the window while it is open. OK puts its extractors in `list` and picks the one shown last.
pub fn show(ctx: &egui::Context, config: &CrawlConfig, open: &mut Option<Box<VisualExtractor>>, list: &mut Vec<Extractor>, row: &mut Option<usize>) {
    let Some(w) = open else { return };
    w.hear(ctx);
    let (mut stays, mut answer) = (true, None);
    let screen = ctx.content_rect().size();
    let size = vec2(1300.0_f32.min(screen.x - 60.0), 720.0_f32.min(screen.y - 110.0));
    widgets::dialog(tr("Visual Custom Extraction"), ctx).resizable(false).open(&mut stays).show(ctx, |ui| {
        let (area, _) = ui.allocate_exact_size(size, Sense::hover());
        let split = area.right() - PANEL;
        ui.scope_builder(UiBuilder::new().max_rect(area.with_max_x(split - GAP)), |ui| w.left(ui, config));
        ui.scope_builder(UiBuilder::new().max_rect(area.with_min_x(split)), |ui| w.right(ui));
        ui.add_space(GAP);
        answer = ok_cancel(ui, true);
    });
    w.follow();
    if answer == Some(true) {
        *list = std::mem::take(&mut w.list);
        *row = Some(w.at);
    }
    if answer.is_some() || !stays {
        *open = None;
    }
}

fn idle() -> String {
    let lines = [
        "Enter the address of a page above to begin.",
        "Click anything on the page to extract it.",
        "To open a link of the page, hold Ctrl (⌘ on a Mac) and click it.",
        "The extractor can also be written by hand at the right.",
    ];
    lines.map(tr).join("\n")
}

fn waiting(ui: &mut Ui) {
    let rect = ui.available_rect_before_wrap();
    ui.painter().rect_filled(rect, 0.0, Theme::c().surface);
    ui.put(Rect::from_center_size(rect.center(), vec2(28.0, 28.0)), egui::Spinner::new().size(28.0));
    ui.advance_cursor_after_rect(rect);
}

fn title(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(tr(text)).font(Theme::bold(Theme::FONT)));
}

/// A list of one-line texts of a fixed height; returns the one clicked.
fn lines(ui: &mut Ui, id: &str, height: f32, all: &[&String], chosen: Option<usize>) -> Option<usize> {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    ui.painter().rect(rect, Theme::radius(), Theme::c().surface, Stroke::new(1.0, Theme::c().control_border), StrokeKind::Inside);
    let mut clicked = None;
    ui.scope_builder(UiBuilder::new().max_rect(rect.shrink(2.0)), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        egui::ScrollArea::vertical().id_salt(id).auto_shrink(false).show_rows(ui, Theme::CONTROL_HEIGHT, all.len(), |ui, shown| {
            for i in shown {
                let Some(text) = all.get(i) else { continue };
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), Theme::CONTROL_HEIGHT), Sense::click());
                if chosen == Some(i) {
                    ui.painter().rect_filled(r, 0.0, Theme::selection_on(Theme::c().surface));
                } else if resp.hovered() {
                    ui.painter().rect_filled(r, 0.0, Theme::row_hover(Theme::c().surface));
                }
                let font = Theme::font(Theme::FONT);
                let cut = widgets::elide_in(ui.painter(), text.to_string(), r.width() - 12.0, &font);
                ui.painter().text(r.left_center() + vec2(6.0, 0.0), egui::Align2::LEFT_CENTER, &cut, font, Theme::c().text);
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListBoxOption, true, chosen == Some(i), text.as_str()));
                if resp.on_hover_text(text.as_str()).clicked() {
                    clicked = Some(i);
                }
            }
        });
    });
    clicked
}

fn paths(s: &Suggestions, by: ExtractBy) -> &[String] {
    if by == ExtractBy::Css { &s.css } else { &s.xpath }
}

/// The attribute an extractor reads: an XPath ends in it, a CSS path has it beside it.
fn attribute(e: &Extractor) -> String {
    if e.by == ExtractBy::XPath { split_attribute(&e.expr).1.unwrap_or_default().to_string() } else { e.attribute.clone() }
}

fn set_attribute(e: &mut Extractor, name: &str) {
    if e.by == ExtractBy::XPath {
        e.expr = with_attribute(&e.expr, name);
    } else {
        e.attribute = name.trim().to_string();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(list: &[Extractor]) -> VisualExtractor {
        let mut w = VisualExtractor::new(list, 0);
        w.rendered.set(r#"<html><body><div class="shop"><a href="/x">X</a><a href="/y">Y</a><h1>Shop</h1></div></body></html>"#.into());
        w.source.set("<html><body><h1>Old</h1></body></html>".into());
        w
    }

    fn pick(w: &mut VisualExtractor, css: &str) {
        let id = w.rendered.dom().select(css).expect("selector")[0];
        let picked = Picked::in_dom(w.rendered.dom(), id);
        w.pick(&picked);
        w.follow();
    }

    #[test]
    fn a_click_fills_the_extractor_and_shows_what_it_finds() {
        let mut w = window(&[Extractor { what: ExtractWhat::Text, ..Extractor::default() }]);
        pick(&mut w, "h1");
        assert_eq!((w.list[0].expr.as_str(), &w.previews), ("//h1", &[vec!["Shop".to_string()], vec!["Old".to_string()]]));
        pick(&mut w, "a");
        assert_eq!((w.list[0].expr.as_str(), w.previews[0].len()), ("//div[@class='shop']//a", 2));
        set_attribute(&mut w.list[0], "href");
        w.follow();
        assert_eq!((w.list[0].expr.as_str(), &w.previews[0]), ("//div[@class='shop']//a/@href", &vec!["/x".to_string(), "/y".to_string()]));
        pick(&mut w, "h1");
        assert_eq!(w.list[0].expr, "//h1", "a heading has no href");
    }

    #[test]
    fn stepping_skips_what_has_no_element() {
        let of = |by, what| Extractor { by, what, ..Extractor::default() };
        let w = window(&[
            of(ExtractBy::XPath, ExtractWhat::Text),
            of(ExtractBy::Regex, ExtractWhat::Text),
            of(ExtractBy::XPath, ExtractWhat::FunctionValue),
            of(ExtractBy::Css, ExtractWhat::Text),
        ]);
        assert_eq!((w.beside(true), w.beside(false)), (None, Some(3)));
    }
}
