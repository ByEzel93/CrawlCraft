//! What the windows of the Visualisations menu share: their settings file, the rows of their settings
//! panels, finding a point, moving around, and saving the picture.

use std::path::PathBuf;

use crawlcraft_core::clusters::ClusterSettings;
use egui::{Color32, Pos2, Rect, RichText, Stroke, Ui, pos2, vec2};
use serde::{Deserialize, Serialize};

use crate::cluster_chart::Look;
use crate::force_chart::ForceLook;
use crate::i18n::{settings_file, tr};
use crate::picture::{Bounds, Rgb, View, colour};
use crate::theme::Theme;
use crate::tree_chart::TreeLook;
use crate::widgets::{self, Glyph, icon_button, icon_button_if, search_field};
use crate::word_cloud::CloudLook;

/// What is kept between runs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    pub clusters: ClusterSettings,
    pub look: Look,
    pub crawl_tree: TreeLook,
    pub directory_tree: TreeLook,
    pub word_cloud: CloudLook,
    pub crawl_force: ForceLook,
    pub directory_force: ForceLook,
    pub crawl_space: ForceLook,
    pub directory_space: ForceLook,
}

impl Default for Kept {
    fn default() -> Self {
        Kept {
            clusters: ClusterSettings::default(),
            look: Look::default(),
            crawl_tree: TreeLook::default(),
            directory_tree: TreeLook::default(),
            word_cloud: CloudLook::default(),
            crawl_force: ForceLook::usual(false),
            directory_force: ForceLook::usual(false),
            crawl_space: ForceLook::usual(true),
            directory_space: ForceLook::usual(true),
        }
    }
}

impl Kept {
    const FILE: &'static str = "visualisations.json";

    pub fn load() -> (Kept, Option<String>) {
        let (mut kept, problem): (Kept, _) = settings_file(Self::FILE).map(|p| crate::saved_file::load_json(&p)).unwrap_or_default();
        kept.clusters = kept.clusters.in_range();
        kept.crawl_tree = kept.crawl_tree.in_range();
        kept.directory_tree = kept.directory_tree.in_range();
        kept.word_cloud = kept.word_cloud.in_range();
        kept.crawl_force = kept.crawl_force.in_range(false);
        kept.directory_force = kept.directory_force.in_range(false);
        kept.crawl_space = kept.crawl_space.in_range(true);
        kept.directory_space = kept.directory_space.in_range(true);
        (kept, problem)
    }

    /// Changes the file. The windows open beside each other each write their own part.
    pub fn change(how: impl FnOnce(&mut Kept)) -> Result<(), String> {
        let path = settings_file(Self::FILE).ok_or("No home folder to save the settings in.")?;
        let mut kept = Kept::load().0;
        how(&mut kept);
        crawlcraft_engine::session::write_whole(&path, serde_json::to_string_pretty(&kept).map_err(|e| e.to_string())?.as_bytes())
    }
}

/// A set of colours groups take in turn.
pub struct Scheme {
    pub name: &'static str,
    pub colours: &'static [u32],
}

/// The schemes of ColorBrewer (Cynthia Brewer, Apache-2.0) and the ten colours of d3 (ISC).
pub const SCHEMES: [Scheme; 9] = [
    Scheme { name: "Category10", colours: &[0x1f77b4, 0xff7f0e, 0x2ca02c, 0xd62728, 0x9467bd, 0x8c564b, 0xe377c2, 0x7f7f7f, 0xbcbd22, 0x17becf] },
    Scheme { name: "Accent", colours: &[0x7fc97f, 0xbeaed4, 0xfdc086, 0xffff99, 0x386cb0, 0xf0027f, 0xbf5b17, 0x666666] },
    Scheme { name: "Dark2", colours: &[0x1b9e77, 0xd95f02, 0x7570b3, 0xe7298a, 0x66a61e, 0xe6ab02, 0xa6761d, 0x666666] },
    Scheme {
        name: "Paired",
        colours: &[0xa6cee3, 0x1f78b4, 0xb2df8a, 0x33a02c, 0xfb9a99, 0xe31a1c, 0xfdbf6f, 0xff7f00, 0xcab2d6, 0x6a3d9a, 0xffff99, 0xb15928],
    },
    Scheme { name: "Pastel1", colours: &[0xfbb4ae, 0xb3cde3, 0xccebc5, 0xdecbe4, 0xfed9a6, 0xffffcc, 0xe5d8bd, 0xfddaec, 0xf2f2f2] },
    Scheme { name: "Pastel2", colours: &[0xb3e2cd, 0xfdcdac, 0xcbd5e8, 0xf4cae4, 0xe6f5c9, 0xfff2ae, 0xf1e2cc, 0xcccccc] },
    Scheme { name: "Set1", colours: &[0xe41a1c, 0x377eb8, 0x4daf4a, 0x984ea3, 0xff7f00, 0xffff33, 0xa65628, 0xf781bf, 0x999999] },
    Scheme { name: "Set2", colours: &[0x66c2a5, 0xfc8d62, 0x8da0cb, 0xe78ac3, 0xa6d854, 0xffd92f, 0xe5c494, 0xb3b3b3] },
    Scheme { name: "Set3", colours: &[0x8dd3c7, 0xffffb3, 0xbebada, 0xfb8072, 0x80b1d3, 0xfdb462, 0xb3de69, 0xfccde5, 0xd9d9d9, 0xbc80bd, 0xccebc5, 0xffed6f] },
];

impl Scheme {
    pub fn rgb(&self) -> Vec<Rgb> {
        self.colours.iter().map(|c| [(c >> 16) as u8, (c >> 8) as u8, *c as u8]).collect()
    }
}

/// The parts of a window, from the top.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Bar,
    Body,
    Foot,
}

/// Draws a window; `add` fills each of its parts.
pub fn window(ctx: &egui::Context, id: egui::Id, title: String, open: &mut bool, mut add: impl FnMut(&mut Ui, Part)) {
    let room = ctx.content_rect().size() - vec2(40.0, 60.0);
    let dialog = widgets::dialog(title, ctx).id(id).default_size(vec2(1024.0, 768.0).min(room)).min_size([400.0, 300.0]);
    dialog.content_margin(egui::Margin::ZERO).open(open).show(ctx, |ui| {
        add(ui, Part::Bar);
        let area = ui.available_rect_before_wrap();
        let (body, foot) = area.split_top_bottom_at_y((area.bottom() - Theme::CONTROL_HEIGHT).max(area.top()));
        for (rect, part) in [(body, Part::Body), (foot, Part::Foot)] {
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
            child.set_clip_rect(rect.intersect(ui.clip_rect()));
            add(&mut child, part);
        }
        ui.allocate_rect(area, egui::Sense::hover());
    });
}

/// A number from a settings file, kept in its range.
pub fn real(v: f32, usual: f32, range: std::ops::RangeInclusive<f32>) -> f32 {
    if v.is_finite() { v.clamp(*range.start(), *range.end()) } else { usual }
}

/// The buttons that save a picture and open it in the browser. `page` makes it: an SVG picture
/// (`true`) or a web page.
pub fn save_buttons(ui: &mut Ui, on: bool, name: &str, page: impl Fn(bool) -> String) -> Result<(), String> {
    let saved = save_button(ui, on, name, &page);
    saved.and(browser_button(ui, on, name, || page(false)))
}

/// A panel under one of a window's buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    Find,
    About,
    Settings,
}

/// The panel that is open, and where.
pub type Open = Option<(Panel, Pos2)>;

/// The button of a panel; returns whether it was pressed.
pub fn panel_button(ui: &mut Ui, open: &mut Open, panel: Panel) -> bool {
    let (glyph, name) = match panel {
        Panel::Find => (Glyph::Search, "Find a Page"),
        Panel::About => (Glyph::Info, "About this Diagram"),
        Panel::Settings => (Glyph::Gear, "Diagram Settings"),
    };
    let button = icon_button(ui, glyph, &tr(name));
    if button.clicked() {
        *open = if open.is_some_and(|p| p.0 == panel) { None } else { Some((panel, button.rect.left_bottom() + vec2(0.0, 6.0))) };
    }
    button.clicked()
}

/// Draws the panel open under a button of the window `id`. It stays until its button or Escape is pressed.
pub fn panel(ctx: &egui::Context, id: egui::Id, open: &mut Open, add: impl FnOnce(&mut Ui, Panel)) {
    let Some((panel, at)) = *open else { return };
    let area = egui::Area::new(id.with(panel as u8)).order(egui::Order::Foreground).constrain(true).fixed_pos(at);
    area.show(ctx, |ui| {
        egui::Frame::popup(ui.style()).inner_margin(10.0).show(ui, |ui| add(ui, panel));
    });
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        *open = None;
    }
}

/// Texts under headings, for the About panel.
pub fn explain(ui: &mut Ui, parts: &[(&str, &str)]) {
    ui.set_max_width(400.0);
    for (title, text) in parts {
        if !title.is_empty() {
            ui.add_space(6.0);
            ui.label(RichText::new(tr(title)).font(Theme::bold(Theme::FONT)));
        }
        ui.add(egui::Label::new(tr(text)).wrap());
    }
}

/// Looks for points by their URL.
pub struct Find {
    pub text: String,
    /// The points found, the shortest URL first.
    found: Vec<usize>,
    at: Option<usize>,
    pub centre: bool,
    /// The panel was just opened: its field takes the keyboard.
    pub fresh: bool,
}

impl Default for Find {
    fn default() -> Self {
        Find { text: String::new(), found: Vec::new(), at: None, centre: true, fresh: false }
    }
}

/// What was asked in the find panel.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Sought {
    Changed,
    Next,
    Previous,
}

impl Find {
    pub fn clear(&mut self) {
        (self.found, self.at) = Default::default();
    }

    /// Looks for the text among these points.
    pub fn search<'a>(&mut self, points: impl Iterator<Item = (usize, &'a str)>) {
        let text = self.text.trim().to_lowercase();
        let mut found: Vec<(usize, usize)> =
            points.filter(|(_, address)| !text.is_empty() && address.to_lowercase().contains(&text)).map(|(i, address)| (address.len(), i)).collect();
        found.sort_unstable();
        (self.found, self.at) = (found.into_iter().map(|f| f.1).collect(), None);
    }

    /// The point found that is shown.
    pub fn current(&self) -> Option<usize> {
        self.found.get(self.at?).copied()
    }

    /// Goes to the next point found, or the one before.
    pub fn step(&mut self, back: bool) -> Option<usize> {
        let n = self.found.len();
        self.at = match (self.at, back) {
            _ if n == 0 => None,
            (None, false) => Some(0),
            (None, true) => Some(n - 1),
            (Some(i), false) => Some((i + 1) % n),
            (Some(i), true) => Some((i + n - 1) % n),
        };
        self.current()
    }

    /// Draws the panel. What was asked is in order: a slow frame can bring both a change and Enter.
    pub fn show(&mut self, ui: &mut Ui, id: &str) -> Vec<Sought> {
        let mut sought = Vec::new();
        ui.horizontal(|ui| {
            let field = search_field(ui, &mut self.text, 280.0, id, &tr("Find a URL..."));
            if std::mem::take(&mut self.fresh) {
                field.request_focus();
            }
            if field.changed() {
                sought.push(Sought::Changed);
            }
            if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                sought.push(if ui.input(|i| i.modifiers.shift) { Sought::Previous } else { Sought::Next });
                field.request_focus();
            }
            for (glyph, name, way) in [(Glyph::Up, "Previous", Sought::Previous), (Glyph::Down, "Next", Sought::Next)] {
                if icon_button_if(ui, !self.found.is_empty(), glyph, &tr(name)).clicked() {
                    sought.push(way);
                }
            }
            ui.label(format!("{}/{}", self.at.map_or(0, |i| i + 1), self.found.len()));
        });
        ui.add_space(4.0);
        ui.checkbox(&mut self.centre, tr("Centre the page found"));
        sought
    }
}

/// How much the wheel or a pinch enlarges in this frame.
pub fn wheel(ui: &Ui) -> f32 {
    let (wheel, pinch) = ui.input(|i| (i.smooth_scroll_delta().y, i.zoom_delta()));
    (wheel * 0.005).exp() * pinch
}

/// The wheel and a pinch enlarge, dragging moves; so does a double click where `double` says so.
pub fn travel(view: &mut View, ui: &Ui, resp: &egui::Response, bounds: Bounds, double: bool) {
    if resp.dragged_by(egui::PointerButton::Primary) {
        view.drag(resp.drag_delta(), bounds);
    }
    if let Some(at) = resp.hover_pos() {
        let by = wheel(ui) * if double && resp.double_clicked() { 2.0 } else { 1.0 };
        if by != 1.0 {
            view.zoom(at - resp.rect.min.to_vec2(), by, bounds);
        }
    }
}

/// The button that saves the picture under a name with this start. `write` makes the file, a picture
/// when the name ends in .svg (`true`), else a web page.
fn save_button(ui: &mut Ui, on: bool, name: &str, write: impl FnOnce(bool) -> String) -> Result<(), String> {
    if !icon_button_if(ui, on, Glyph::Save, &tr("Save as HTML or SVG")).clicked() {
        return Ok(());
    }
    let dialog = rfd::FileDialog::new().add_filter("HTML", &["html"]).add_filter("SVG", &["svg"]);
    let Some(path) = dialog.set_file_name(format!("{name}.html")).set_directory(crate::menu::downloads()).save_file() else { return Ok(()) };
    let picture = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg"));
    crawlcraft_engine::session::write_whole(&path, write(picture).as_bytes())
}

/// The button that opens the diagram in the browser.
fn browser_button(ui: &mut Ui, on: bool, name: &str, page: impl FnOnce() -> String) -> Result<(), String> {
    if !icon_button_if(ui, on, Glyph::Globe, &tr("Open in Browser")).clicked() {
        return Ok(());
    }
    widgets::open_own_page(ui.ctx(), &temporary_page(name, &page()).map_err(|e| e.to_string())?)
}

/// Writes a page for the browser. Each has a file of its own, so that a tab opened before keeps its page,
/// and only the person can read it.
fn temporary_page(name: &str, page: &str) -> std::io::Result<PathBuf> {
    let start = format!("crawlcraft-{}-", name.replace('_', "-"));
    let mut file = tempfile::Builder::new().prefix(&start).suffix(".html").tempfile()?;
    std::io::Write::write_all(&mut file, page.as_bytes())?;
    Ok(file.keep()?.1)
}

/// The line at the bottom of a window with what it counted, the last at the right.
pub fn footer(ui: &mut Ui, counts: &[String]) {
    let rect = ui.max_rect();
    ui.painter().hline(rect.x_range(), rect.top(), Stroke::new(1.0, Theme::c().border_faint));
    let room = Rect::from_min_max(pos2(rect.left() + 10.0, rect.top()), pos2(rect.right() - 20.0, rect.bottom()));
    let mut row = ui.new_child(egui::UiBuilder::new().max_rect(room).layout(egui::Layout::right_to_left(egui::Align::Center)));
    for (i, count) in counts.iter().rev().enumerate() {
        if i > 0 {
            widgets::separator(&mut row, 16.0);
        }
        row.label(count);
    }
}

/// The rows of a settings panel, which scrolls when the window is too low for it.
pub fn settings(ui: &mut Ui, id: &str, rows: impl FnOnce(&mut Ui)) {
    let tall = (ui.ctx().content_rect().bottom() - ui.max_rect().top() - 80.0).max(120.0);
    egui::ScrollArea::vertical().max_height(tall).show(ui, |ui| {
        egui::Grid::new(id).num_columns(3).spacing(vec2(14.0, 7.0)).show(ui, rows);
    });
    ui.add_space(6.0);
}

/// One row of the settings: a name, a control and a button that puts the setting back.
pub fn line<T: Clone + PartialEq>(ui: &mut Ui, (name, help): (&str, &str), value: &mut T, usual: &T, on: bool, add: impl FnOnce(&mut Ui, &mut T)) {
    let label = ui.label(tr(name));
    if !help.is_empty() {
        label.on_hover_text(tr(help));
    }
    ui.add_enabled_ui(on, |ui| add(ui, value));
    let reset = format!("{}: {}", tr("Reset"), tr(name));
    if ui.add_enabled_ui(on && value != usual, |ui| icon_button(ui, Glyph::Reset, &reset)).inner.clicked() {
        *value = usual.clone();
    }
    ui.end_row();
}

pub fn section(ui: &mut Ui, name: &str, help: &str) {
    let title = ui.label(RichText::new(tr(name)).font(Theme::bold(Theme::FONT)));
    if !help.is_empty() {
        title.on_hover_text(tr(help));
    }
    ui.end_row();
}

pub fn check(ui: &mut Ui, on: &mut bool) {
    ui.checkbox(on, "");
}

pub fn pick_colour(ui: &mut Ui, c: &mut Rgb) {
    ui.color_edit_button_srgb(c);
}

/// The row of a set of colours, by its name and as changed here.
pub fn scheme_line(ui: &mut Ui, help: &str, (name, colours): (&mut String, &mut Vec<Rgb>), usual: (&str, &[Rgb]), on: bool) {
    let mut scheme = (name.clone(), colours.clone());
    line(ui, ("Colour Scheme", help), &mut scheme, &(usual.0.to_string(), usual.1.to_vec()), on, |ui, v| {
        ui.vertical(|ui| {
            egui::ComboBox::from_id_salt("scheme").width(160.0).selected_text(&v.0).show_ui(ui, |ui| {
                for s in &SCHEMES {
                    if widgets::dropdown_item(ui, s.name == v.0, s.name, None).clicked() {
                        *v = (s.name.to_string(), s.rgb());
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.set_max_width(170.0);
                ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
                ui.spacing_mut().interact_size = vec2(22.0, 16.0);
                v.1.iter_mut().for_each(|c| pick_colour(ui, c));
            });
        });
    });
    (*name, *colours) = scheme;
}

/// The row of a colour that is `now` as the theme goes, until one is picked.
pub fn theme_colour(ui: &mut Ui, name: &str, value: &mut Option<Rgb>, now: Color32, on: bool) {
    line(ui, (name, ""), value, &None, on, |ui, v| {
        let [r, g, b, _] = v.map_or(now, colour).to_array();
        let mut c = [r, g, b];
        if ui.color_edit_button_srgb(&mut c).changed() {
            *v = Some(c);
        }
    });
}

/// The rows of the background and the text.
pub fn theme_colours(ui: &mut Ui, background: &mut Option<Rgb>, text: &mut Option<Rgb>) {
    theme_colour(ui, "Background Colour", background, Theme::c().surface, true);
    theme_colour(ui, "Text Colour", text, Theme::c().text, true);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_page_for_the_browser_has_a_file_of_its_own() {
        let files = ["one", "two"].map(|page| temporary_page("a_tree", page).expect("written"));
        let read = files.each_ref().map(|f| std::fs::read_to_string(f).expect("there"));
        files.iter().for_each(|f| std::fs::remove_file(f).expect("removed"));
        assert_eq!(read, ["one", "two"]);
        assert!(files.iter().all(|f| f.extension().is_some_and(|e| e == "html")));
    }

    #[test]
    fn finding_goes_round_with_the_shortest_first() {
        let mut f = Find { text: " BLOG ".into(), ..Find::default() };
        let urls = ["https://a.test/blog/post", "https://a.test/", "https://a.test/blog/"];
        f.search(urls.iter().enumerate().map(|(i, u)| (i, *u)));
        assert_eq!([f.current(), f.step(false), f.step(false), f.step(false), f.step(true)], [None, Some(2), Some(0), Some(2), Some(0)]);
        f.text.clear();
        f.search(urls.iter().enumerate().map(|(i, u)| (i, *u)));
        assert_eq!(f.step(true), None, "no text finds nothing");
    }
}
