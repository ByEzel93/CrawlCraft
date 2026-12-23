//! Visualisations › Crawl Tree Graph and Directory Tree Graph: the crawl's pages as a tree, by how
//! the crawl came to them or by their folders.

use std::collections::HashSet;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Duration;

use crawlcraft_core::{Column, Indexability, ahrefs, analytics, moz, pagespeed, search_console, urls};
use crawlcraft_engine::graphs::{Graph, LEVELS, Layout, MOST, Missing, Wanted};
use egui::{RichText, Sense, Ui, Vec2, vec2};

use crate::Shell;
use crate::custom_window::combo;
use crate::i18n::{tr, tr_args};
use crate::pages_dialog::spin;
use crate::picture::{Bounds, Rgb, View, paint};
use crate::segments_pane::bar;
use crate::theme::Theme;
use crate::tree_chart::{self, Label, Orientation, Tint, TreeChart, TreeLook, lay_out};
use crate::visualisations::{
    self, Find, Kept, Open, Panel, Part, Sought, browser_button, check, explain, footer, line, panel, panel_button, pick_colour, save_button, section,
    theme_colours, travel, window,
};
use crate::widgets::{self, Glyph, icon_button, icon_button_if, placeholder, search_field};

pub fn title(layout: Layout) -> &'static str {
    match layout {
        Layout::Crawl => "Crawl Tree Graph",
        Layout::Directory => "Directory Tree Graph",
    }
}

/// What a menu entry and a file are called.
pub fn id(layout: Layout) -> &'static str {
    match layout {
        Layout::Crawl => "crawl_tree_graph",
        Layout::Directory => "directory_tree_graph",
    }
}

fn look_of(kept: &mut Kept, layout: Layout) -> &mut TreeLook {
    match layout {
        Layout::Crawl => &mut kept.crawl_tree,
        Layout::Directory => &mut kept.directory_tree,
    }
}

/// An open window. There may be one for each layout.
pub struct TreeWindow {
    layout: Layout,
    look: TreeLook,
    /// What the kept file holds.
    saved: TreeLook,
    /// What was begun with, the last at the end; those from `at` on were gone back from.
    visited: Vec<Option<String>>,
    at: usize,
    address: String,
    running: Option<Receiver<Result<Graph, Missing>>>,
    /// `None` until the first graph is there.
    drawn: Option<Result<Graph, Missing>>,
    open: Vec<bool>,
    across: Vec<Option<f32>>,
    highlighted: HashSet<usize>,
    /// Why the pattern can't be used.
    bad_pattern: Option<String>,
    segments: Vec<Rgb>,
    view: View,
    /// The view is to go to the start of the tree.
    fresh: bool,
    panel: Open,
    find: Find,
    /// The node the right-click menu is about.
    menu: Option<usize>,
    /// The size the graph had last.
    size: Vec2,
    failed: Option<String>,
}

/// What the window asks of the rest of the app.
#[derive(Default)]
struct Asked {
    run: bool,
    /// The node under the pointer.
    hovered: Option<usize>,
}

impl TreeWindow {
    fn new(layout: Layout) -> Self {
        let (mut kept, failed) = Kept::load();
        let look = look_of(&mut kept, layout).clone();
        TreeWindow {
            layout,
            saved: look.clone(),
            look,
            visited: vec![None],
            at: 0,
            address: String::new(),
            running: None,
            drawn: None,
            open: Vec::new(),
            across: Vec::new(),
            highlighted: HashSet::new(),
            bad_pattern: None,
            segments: Vec::new(),
            view: View::default(),
            fresh: true,
            panel: None,
            find: Find::default(),
            menu: None,
            size: vec2(900.0, 600.0),
            failed,
        }
    }

    /// Drops what was drawn: the crawl it was about isn't shown any more.
    pub fn forget(&mut self) {
        (self.running, self.drawn) = (None, None);
        (self.visited, self.at) = (vec![None], 0);
        self.address.clear();
        self.arrange();
    }

    fn graph(&self) -> Option<&Graph> {
        self.drawn.as_ref()?.as_ref().ok()
    }

    /// Begins with another URL, or with the whole crawl.
    fn go(&mut self, from: Option<String>) {
        self.visited.truncate(self.at + 1);
        self.visited.push(from);
        self.at = self.visited.len() - 1;
    }

    fn receive(&mut self, ctx: &egui::Context) {
        let Some(from) = &self.running else { return };
        match from.try_recv() {
            Ok(drawn) => {
                (self.drawn, self.running, self.fresh) = (Some(drawn), None, true);
                self.arrange();
            }
            Err(TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(50)),
            Err(TryRecvError::Disconnected) => self.running = None,
        }
    }

    /// Opens the levels the settings say and lays the tree out anew.
    fn arrange(&mut self) {
        self.menu = None;
        let levels = self.look.open_levels;
        self.open = self.graph().map(|g| g.nodes.iter().map(|n| n.depth < levels).collect()).unwrap_or_default();
        self.lay_out();
        self.mark();
        self.search();
    }

    fn lay_out(&mut self) {
        self.across = self.graph().map(|g| lay_out(g, &self.open)).unwrap_or_default();
    }

    /// Finds the URLs the settings' pattern matches.
    fn mark(&mut self) {
        match self.graph().map(|g| g.matching(&self.look.highlight)).unwrap_or(Ok(HashSet::new())) {
            Ok(found) => (self.highlighted, self.bad_pattern) = (found, None),
            Err(why) => (self.highlighted, self.bad_pattern) = (HashSet::new(), Some(why)),
        }
    }

    fn toggle(&mut self, node: usize) {
        if let Some(open) = self.open.get_mut(node) {
            *open = !*open;
            self.lay_out();
        }
    }

    fn search(&mut self) {
        let mut find = std::mem::take(&mut self.find);
        find.search(self.graph().into_iter().flat_map(|g| g.nodes.iter().enumerate().map(|(i, n)| (i, n.address.as_str()))));
        self.find = find;
    }

    /// Goes to the next node found, or the one before, and opens what it is under.
    fn step(&mut self, back: bool) {
        let Some(found) = self.find.step(back) else { return };
        let mut above = self.graph().and_then(|g| g.nodes.get(found)?.parent);
        while let Some(i) = above {
            if let Some(open) = self.open.get_mut(i) {
                *open = true;
            }
            above = self.graph().and_then(|g| g.nodes.get(i)?.parent);
        }
        self.lay_out();
        if let Some(place) = self.chart().and_then(|c| c.place(found)).filter(|_| self.find.centre) {
            self.view.scale = 1.0;
            self.view.centre(place, Bounds::plane(self.size));
        }
    }

    fn chart(&self) -> Option<TreeChart<'_>> {
        let (graph, look, segments) = (self.graph()?, &self.look, &self.segments);
        Some(TreeChart { graph, look, open: &self.open, across: &self.across, highlighted: &self.highlighted, segments, found: self.find.current() })
    }

    /// Takes over settings changed in the panel, and keeps them once the mouse is let go.
    fn settings_changed(&mut self, before: &TreeLook, asked: &mut Asked) {
        if self.look.open_levels != before.open_levels {
            self.arrange();
        }
        if self.look.highlight != before.highlight {
            self.mark();
        }
        self.fresh |= self.look.orientation != before.orientation;
        asked.run |= self.look.non_indexable != before.non_indexable;
    }

    fn save_settings(&mut self) {
        if self.look != self.saved {
            let (layout, look) = (self.layout, self.look.clone());
            self.failed = Kept::change(|kept| *look_of(kept, layout) = look).err();
            self.saved = self.look.clone();
        }
    }
}

/// Opens the window, or begins its tree anew with `from`.
pub fn open(shell: &mut Shell, layout: Layout, from: Option<&str>) {
    let is_open = shell.trees.iter().position(|w| w.layout == layout);
    if is_open.is_some() && from.is_none() {
        return;
    }
    let mut w = is_open.map_or_else(|| TreeWindow::new(layout), |i| shell.trees.remove(i));
    if let Some(from) = from {
        w.go(Some(from.to_string()));
    }
    run(shell, &mut w);
    shell.trees.push(w);
}

/// Works the graph out anew.
fn run(shell: &mut Shell, w: &mut TreeWindow) {
    let from = w.visited.get(w.at).cloned().flatten();
    w.address = from.clone().unwrap_or_default();
    w.segments = shell.analysis().segments.iter().map(|s| s.colour).collect();
    w.running = Some(shell.session.graph(Wanted { layout: w.layout, from, indexable_only: !w.look.non_indexable }));
}

pub fn show(shell: &mut Shell, ctx: &egui::Context) {
    for mut w in std::mem::take(&mut shell.trees) {
        if show_one(shell, &mut w, ctx) {
            shell.trees.push(w);
        }
    }
}

/// Draws a window; returns whether it stays open.
fn show_one(shell: &mut Shell, w: &mut TreeWindow, ctx: &egui::Context) -> bool {
    w.receive(ctx);
    let (mut open, mut asked, before) = (true, Asked::default(), w.look.clone());
    window(ctx, egui::Id::unique("tree_window").with(id(w.layout)), tr(title(w.layout)), &mut open, |ui, part| match part {
        Part::Bar => toolbar(w, ui, &mut asked),
        Part::Body => graph(w, ui, &mut asked),
        Part::Foot => footer(ui, &counts(w)),
    });
    panels(w, ctx, &mut asked);
    w.settings_changed(&before, &mut asked);
    if let Some(node) = asked.hovered {
        hover_card(shell, w, ctx, node);
    }
    if !ctx.input(|i| i.pointer.any_down()) {
        w.save_settings();
    }
    if let Some(why) = w.failed.take() {
        shell.message = Some((why, true));
    }
    if asked.run {
        run(shell, w);
    }
    open
}

fn toolbar(w: &mut TreeWindow, ui: &mut Ui, asked: &mut Asked) {
    let mut row = bar(ui);
    if icon_button(&mut row, Glyph::Reset, &tr("Redraw")).clicked() {
        asked.run = true;
    }
    let ways = [(w.at > 0, Glyph::ArrowLeft, "Back", -1), (w.at + 1 < w.visited.len(), Glyph::ArrowRight, "Forward", 1)];
    for (on, glyph, name, by) in ways {
        if icon_button_if(&mut row, on, glyph, &tr(name)).clicked() {
            w.at = w.at.saturating_add_signed(by);
            asked.run = true;
        }
    }
    let field = search_field(&mut row, &mut w.address, 280.0, id(w.layout), &tr("Start the tree at a URL..."));
    if field.lost_focus() && row.input(|i| i.key_pressed(egui::Key::Enter)) {
        let text = w.address.trim();
        let url = url::Url::parse(text).map_or_else(|_| text.to_string(), |u| urls::key(&u));
        w.go(Some(url).filter(|u| !u.is_empty()));
        asked.run = true;
    }
    if panel_button(&mut row, &mut w.panel, Panel::Find) {
        w.find.fresh = true;
    }
    panel_button(&mut row, &mut w.panel, Panel::About);
    let (title, name, any) = (tr(title(w.layout)), id(w.layout), w.graph().is_some());
    let page = |picture: bool| w.chart().map(|c| c.saved(&title, picture)).unwrap_or_default();
    let saved = save_button(&mut row, any, name, page);
    let opened = browser_button(&mut row, any, name, || page(false));
    panel_button(&mut row, &mut w.panel, Panel::Settings);
    if let Err(why) = saved.and(opened) {
        w.failed = Some(why);
    }
}

fn graph(w: &mut TreeWindow, ui: &mut Ui, asked: &mut Asked) {
    let rect = ui.max_rect();
    ui.painter().rect_filled(rect, 0.0, w.look.background());
    let why = match &w.drawn {
        _ if w.running.is_some() => "Drawing the tree...",
        None => "Press Redraw to draw the crawl's pages",
        Some(Err(Missing::Empty)) => "There are no pages to draw",
        Some(Err(Missing::Unknown)) => "This URL isn't in the crawl",
        Some(Ok(_)) => "",
    };
    if !why.is_empty() {
        return placeholder(ui, &tr(why));
    }
    (w.size, w.fresh) = (rect.size(), w.fresh || w.size == Vec2::ZERO);
    if std::mem::take(&mut w.fresh) {
        let before = w.graph().and_then(|g| g.nodes.first()).map_or(0.0, |n| w.look.text_room(n));
        w.view = View { scale: 1.0, shift: w.look.orientation.start(rect.size(), before) };
    }
    let resp = ui.interact(rect, ui.scope_id().with("tree"), Sense::click_and_drag());
    let about = format!("{}: {}", tr(title(w.layout)), counts(w).join(", "));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, &about));
    travel(&mut w.view, ui, &resp, Bounds::plane(rect.size()), false);
    let Some(chart) = w.chart() else { return };
    paint(&ui.painter_at(rect), rect.min, &chart.shapes(rect.size(), &w.view));
    let node = resp.hover_pos().and_then(|p| chart.near((p - rect.min).to_pos2(), &w.view));
    if resp.secondary_clicked() {
        w.menu = node;
    }
    if let Some(node) = node.filter(|_| !resp.context_menu_opened()) {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        asked.hovered = Some(node);
        if resp.clicked() {
            if ui.input(|i| i.modifiers.shift) {
                focus(w, node, asked);
            } else {
                w.toggle(node);
            }
        }
    }
    if let Some(node) = w.menu {
        resp.context_menu(|ui| node_menu(w, ui, node, asked));
    }
}

/// Begins the tree with this node.
fn focus(w: &mut TreeWindow, node: usize, asked: &mut Asked) {
    if let Some(address) = w.graph().and_then(|g| g.nodes.get(node)).map(|n| n.address.clone()) {
        w.go(Some(address));
        asked.run = true;
    }
}

fn node_menu(w: &mut TreeWindow, ui: &mut Ui, node: usize, asked: &mut Asked) {
    let Some(address) = w.graph().and_then(|g| g.nodes.get(node)).map(|n| n.address.clone()) else { return };
    if ui.button(tr("Focus Here (Shift+Click)")).clicked() {
        focus(w, node, asked);
        ui.close();
    }
    if ui.button(tr("Copy")).clicked() {
        ui.ctx().copy_text(address.clone());
        ui.close();
    }
    if ui.button(tr("Open in Browser")).clicked() {
        widgets::open_in_browser(ui.ctx(), &[address]);
        ui.close();
    }
}

/// What is said of a page, after its title and headings.
fn facts() -> Vec<Column> {
    use Column as C;
    let mut all = vec![C::StatusCode, C::CrawlDepth, C::UniqueInlinks, C::UniqueOutlinks, C::ShareOfPages, C::WordCount];
    all.extend(analytics::Metric::from_id("sessions").map(C::Analytics));
    all.extend([C::Search(search_console::Measure::Clicks), C::Search(search_console::Measure::Impressions)]);
    all.push(C::Ahrefs(ahrefs::Cell::Value(ahrefs::Level::Exact, ahrefs::Metric::UrlRating)));
    all.push(C::Moz(moz::Cell::Value(moz::Metric::PageAuthority)));
    all.extend([C::LinkScore, C::SchemaErrors, C::UniqueTypes]);
    all.extend(pagespeed::Metric::from_id("performance_score").map(C::PageSpeed));
    all
}

/// Says beside the pointer what is known of a node's page.
fn hover_card(shell: &mut Shell, w: &TreeWindow, ctx: &egui::Context, node: usize) {
    let Some(node) = w.graph().and_then(|g| g.nodes.get(node)) else { return };
    let mut rows: Vec<(String, String)> = Vec::new();
    if let Some(page) = &node.page {
        rows.extend([("Page Title", &page.title), ("H1", &page.h1), ("H2", &page.h2)].map(|(name, text)| (tr(name), text.clone())));
        let a = shell.analysis();
        shell.session.with_data(|d| {
            let Some(r) = d.get(&node.address) else { return };
            if r.indexability == Indexability::NonIndexable {
                rows.push((tr("Non-Indexable"), tr(&r.indexability_status)));
            }
            rows.extend(facts().into_iter().map(|c| (tr(&c.header()), c.value(r, &a))));
        });
    }
    egui::Tooltip::always_open(ctx.clone(), egui::LayerId::background(), egui::Id::unique("tree_tip"), egui::PopupAnchor::Pointer).gap(14.0).show(|ui| {
        ui.set_max_width(480.0);
        ui.label(RichText::new(&node.address).font(Theme::bold(Theme::FONT)));
        for (name, text) in rows.iter().filter(|r| !r.1.is_empty()) {
            ui.label(format!("{name}: {text}"));
        }
    });
}

fn counts(w: &TreeWindow) -> Vec<String> {
    let Some(graph) = w.graph() else { return Vec::new() };
    let shown = w.across.iter().flatten().count().to_string();
    let cut = graph.truncated().then(|| tr("Some pages are left out"));
    cut.into_iter().chain([tr_args("Nodes: {0}", &[&shown])]).collect()
}

/// The panel open under a button.
fn panels(w: &mut TreeWindow, ctx: &egui::Context, asked: &mut Asked) {
    let mut open = w.panel;
    panel(ctx, egui::Id::unique("tree_panel").with(id(w.layout)), &mut open, |ui, panel| match panel {
        Panel::Find => match w.find.show(ui, "tree_find") {
            Some(Sought::Changed) => w.search(),
            Some(way) => w.step(way == Sought::Previous),
            None => {}
        },
        Panel::About => about(w, ui),
        Panel::Settings => settings(w, ui, asked),
    });
    w.panel = open;
}

fn about(w: &TreeWindow, ui: &mut Ui) {
    let first = match w.layout {
        Layout::Crawl => "Every page is under the page the crawl first found it on. Pages that no link led to aren't in the tree.",
        Layout::Directory => "Every page is under its folder, as in the addresses of the site. A folder that is no page of its own has nothing but its name.",
    };
    explain(ui, &[("", first), ("", "Click a node to open or close it. The wheel enlarges and dragging moves. Right click to start the tree at a node.")]);
    let limit = tr_args(
        "A tree has at most {0} nodes and {1} levels. A node with more under it than there is room for has the colour of the text: focus on it to see the rest.",
        &[&MOST.to_string(), &LEVELS.to_string()],
    );
    ui.add(egui::Label::new(limit).wrap());
    ui.add_space(8.0);
    let look = &w.look;
    let mut key: Vec<(&str, Rgb)> = match look.tint {
        Tint::Indexability => vec![("Indexable", look.node), ("Non-Indexable", look.non_indexable_node)],
        Tint::Response => {
            ["No Response", "Success (2xx)", "Redirection (3xx)", "Client Error (4xx)", "Server Error (5xx)"].into_iter().zip(look.responses).collect()
        }
        Tint::Segment => vec![("Unsegmented", look.node)],
    };
    key.push(("Closed Node", look.collapsed));
    key.extend(look.tint_leaves.then_some(("Leaf", look.leaf)));
    key.extend((!look.highlight.is_empty()).then_some(("Highlighted", look.highlighted)));
    for (name, colour) in key {
        ui.horizontal(|ui| {
            let square = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover()).0;
            ui.painter().circle_filled(square.center(), 5.0, crate::picture::colour(colour));
            ui.label(tr(name));
        });
    }
}

fn settings(w: &mut TreeWindow, ui: &mut Ui, asked: &mut Asked) {
    let bad = w.bad_pattern.clone();
    let layout = w.layout;
    visualisations::settings(ui, "tree_settings", |ui| shape_settings(&mut w.look, layout, bad.as_deref(), ui));
    if ui.button(tr("Reset to Defaults")).clicked() {
        w.look = TreeLook::default();
        asked.run = true;
    }
}

fn shape_settings(look: &mut TreeLook, layout: Layout, bad: Option<&str>, ui: &mut Ui) {
    let d = TreeLook::default();
    section(ui, "Layout", "");
    if layout == Layout::Crawl {
        line(ui, ("Node Label", ""), &mut look.label, &d.label, true, |ui, v| combo(ui, "tree_label", v, &Label::ALL, Label::label, 160.0));
    }
    line(ui, ("Orientation", ""), &mut look.orientation, &d.orientation, true, |ui, v| {
        combo(ui, "tree_orientation", v, &Orientation::ALL, Orientation::label, 160.0);
    });
    line(ui, ("Open Levels", "How many levels are open when the tree is drawn."), &mut look.open_levels, &d.open_levels, true, |ui, v| {
        spin(ui, v, tree_chart::OPEN_LEVELS);
    });
    line(ui, ("Level Spacing", ""), &mut look.level_spacing, &d.level_spacing, true, |ui, v| {
        spin(ui, v, tree_chart::LEVEL_SPACING);
    });
    line(ui, ("Node Spacing", ""), &mut look.node_spacing, &d.node_spacing, true, |ui, v| {
        spin(ui, v, tree_chart::NODE_SPACING);
    });
    section(ui, "Text", "");
    line(ui, ("Text Size", ""), &mut look.text_size, &d.text_size, true, |ui, v| {
        spin(ui, v, tree_chart::TEXT_SIZE);
    });
    line(ui, ("Text Angle", ""), &mut look.text_angle, &d.text_angle, true, |ui, v| {
        spin(ui, v, tree_chart::TEXT_ANGLE);
    });
    line(ui, ("Levels with Text", ""), &mut look.text_levels, &d.text_levels, true, |ui, v| {
        spin(ui, v, tree_chart::TEXT_LEVELS);
    });
    section(ui, "Pages", "");
    line(ui, ("Non-Indexable Pages", "Off leaves them out of the tree."), &mut look.non_indexable, &d.non_indexable, true, check);
    line(ui, ("Highlight", "A regular expression. The URLs it matches have a colour of their own."), &mut look.highlight, &d.highlight, true, |ui, v| {
        let field = ui.add(egui::TextEdit::singleline(v).desired_width(160.0));
        if let Some(why) = bad {
            ui.painter().rect_stroke(field.rect, 3.0, egui::Stroke::new(1.0, Theme::c().danger), egui::StrokeKind::Outside);
            field.on_hover_text(why);
        }
    });
    section(ui, "Colours", "");
    line(ui, ("Colour by", ""), &mut look.tint, &d.tint, true, |ui, v| combo(ui, "tree_tint", v, &Tint::ALL, Tint::label, 160.0));
    line(ui, ("Node Colour", ""), &mut look.node, &d.node, true, pick_colour);
    if look.tint == Tint::Indexability {
        line(ui, ("Non-Indexable", ""), &mut look.non_indexable_node, &d.non_indexable_node, true, pick_colour);
    }
    if look.tint == Tint::Response {
        let names = ["No Response", "Success (2xx)", "Redirection (3xx)", "Client Error (4xx)", "Server Error (5xx)"];
        for ((name, colour), usual) in names.into_iter().zip(&mut look.responses).zip(&d.responses) {
            line(ui, (name, ""), colour, usual, true, pick_colour);
        }
    }
    let mut leaf = (look.tint_leaves, look.leaf);
    line(ui, ("Leaf", "A page with none under it."), &mut leaf, &(d.tint_leaves, d.leaf), true, |ui, v| {
        ui.horizontal(|ui| {
            check(ui, &mut v.0);
            ui.add_enabled_ui(v.0, |ui| pick_colour(ui, &mut v.1));
        });
    });
    (look.tint_leaves, look.leaf) = leaf;
    line(ui, ("Closed Node", ""), &mut look.collapsed, &d.collapsed, true, pick_colour);
    line(ui, ("Highlighted", ""), &mut look.highlighted, &d.highlighted, true, pick_colour);
    line(ui, ("Link Colour", ""), &mut look.link, &d.link, true, pick_colour);
    theme_colours(ui, &mut look.background, &mut look.text);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crawlcraft_engine::graphs::Node;

    /// A home page with a folder, in it a page.
    fn window() -> TreeWindow {
        let node = |name: &str, depth: usize, parent, children| {
            let address = format!("https://a.test/{name}");
            Node { address, name: name.into(), depth, parent, children, truncated: false, page: None }
        };
        let nodes = vec![node("", 0, None, 1..2), node("blog/", 1, Some(0), 2..3), node("blog/post", 2, Some(1), 3..3)];
        let mut w = TreeWindow::new(Layout::Directory);
        w.look = TreeLook { open_levels: 1, ..TreeLook::default() };
        w.drawn = Some(Ok(Graph { nodes }));
        w.arrange();
        w
    }

    fn shown(w: &TreeWindow) -> usize {
        w.across.iter().flatten().count()
    }

    #[test]
    fn a_node_found_is_opened_up_to_and_centred() {
        let mut w = window();
        assert_eq!(shown(&w), 2, "one level is open");
        w.toggle(1);
        assert_eq!(shown(&w), 3);
        w.toggle(0);
        assert_eq!(shown(&w), 1);
        w.find.text = "post".into();
        w.search();
        w.step(false);
        assert_eq!((shown(&w), w.find.current()), (3, Some(2)));
        let place = w.chart().and_then(|c| c.place(2)).expect("shown");
        assert_eq!(w.view.apply(place), (w.size / 2.0).to_pos2());
    }

    #[test]
    fn a_new_place_to_begin_drops_those_gone_back_from() {
        let mut w = window();
        for url in ["a", "b"] {
            w.go(Some(url.into()));
        }
        w.at = 1;
        w.go(Some("c".into()));
        assert_eq!(w.visited, [None, Some("a".into()), Some("c".into())]);
        w.forget();
        assert_eq!((w.visited.len(), w.at, shown(&w)), (1, 0, 0));
    }

    #[test]
    fn a_changed_setting_does_what_it_says() {
        let mut w = window();
        let before = w.look.clone();
        (w.look.open_levels, w.look.highlight, w.look.non_indexable) = (5, "blog/.+".into(), false);
        let mut asked = Asked::default();
        w.settings_changed(&before, &mut asked);
        assert_eq!((shown(&w), w.highlighted.len(), asked.run), (3, 1, true));
        let before = std::mem::replace(&mut w.look.highlight, "(".into());
        w.settings_changed(&TreeLook { highlight: before, ..w.look.clone() }, &mut Asked::default());
        assert!(w.highlighted.is_empty() && w.bad_pattern.is_some());
    }

    #[test]
    fn a_window_open_already_begins_with_the_url_asked_for() {
        let mut shell = Shell::default();
        open(&mut shell, Layout::Crawl, None);
        open(&mut shell, Layout::Crawl, Some("https://a.test/b"));
        open(&mut shell, Layout::Crawl, None);
        let w = shell.trees.first().expect("a window");
        assert_eq!((shell.trees.len(), w.at, w.address.as_str()), (1, 1, "https://a.test/b"));
    }
}
