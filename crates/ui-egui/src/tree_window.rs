//! Visualisations › Crawl Tree Graph and Directory Tree Graph: the crawl's pages as a tree, by how
//! the crawl came to them or by their folders.

use crawlcraft_engine::graphs::Layout;
use egui::{Sense, Ui};

use crate::Shell;
use crate::custom_window::combo;
use crate::i18n::tr;
use crate::page_graph::{self, Asked, Key, PageGraph};
use crate::pages_dialog::spin;
use crate::picture::{Bounds, View, paint};
use crate::segments_pane::bar;
use crate::tree_chart::{self, Orientation, TreeChart, TreeLook, lay_out};
use crate::visualisations::{self, Kept, Panel, Part, Sought, footer, line, panel, panel_button, save_buttons, section, travel, window};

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
    pages: PageGraph,
    look: TreeLook,
    /// What the kept file holds.
    saved: TreeLook,
    across: Vec<Option<f32>>,
}

impl TreeWindow {
    fn new(layout: Layout) -> Self {
        let (mut kept, failed) = Kept::load();
        let look = look_of(&mut kept, layout).clone();
        TreeWindow { pages: PageGraph::new(layout, failed), saved: look.clone(), look, across: Vec::new() }
    }

    /// Drops what was drawn: the crawl it was about isn't shown any more.
    pub fn forget(&mut self) {
        self.pages.forget();
        self.arrange();
    }

    /// Opens the levels the settings say and lays the tree out anew.
    fn arrange(&mut self) {
        self.pages.open_levels(&self.look.nodes);
        self.lay_out();
    }

    fn lay_out(&mut self) {
        self.across = self.pages.graph().map(|g| lay_out(g, &self.pages.open)).unwrap_or_default();
    }

    fn toggle(&mut self, node: usize) {
        self.pages.toggle(node);
        self.lay_out();
    }

    /// Goes to the next node found, or the one before.
    fn step(&mut self, back: bool) {
        if let Some(found) = self.pages.step(back) {
            self.go_to(found, self.pages.find.centre);
        }
    }

    /// Goes to a node; what it is under may just have been opened.
    fn go_to(&mut self, found: usize, centre: bool) {
        self.lay_out();
        if let Some(place) = self.chart().and_then(|c| c.place(found)).filter(|_| centre) {
            self.pages.view.scale = 1.0;
            self.pages.view.centre(place, Bounds::plane(self.pages.size));
        }
    }

    fn chart(&self) -> Option<TreeChart<'_>> {
        Some(TreeChart { nodes: self.pages.nodes(&self.look.nodes)?, look: &self.look, across: &self.across })
    }

    /// Takes over settings changed in the panel.
    fn settings_changed(&mut self, before: &TreeLook, asked: &mut Asked) {
        let (now, then) = (&self.look.nodes, &before.nodes);
        asked.run |= now.non_indexable != then.non_indexable;
        self.pages.fresh |= self.look.orientation != before.orientation;
        if now.highlight != then.highlight {
            self.pages.mark(now);
        }
        if now.open_levels != then.open_levels {
            self.arrange();
        }
    }

    fn save_settings(&mut self) {
        if self.look != self.saved {
            let (layout, look) = (self.pages.layout, self.look.clone());
            self.pages.failed = Kept::change(|kept| *look_of(kept, layout) = look).err();
            self.saved = self.look.clone();
        }
    }
}

/// Opens the window, or begins its tree anew with `from`.
pub fn open(shell: &mut Shell, layout: Layout, from: Option<&str>) {
    let is_open = shell.trees.iter().position(|w| w.pages.layout == layout);
    if is_open.is_some() && from.is_none() {
        return;
    }
    let mut w = is_open.map_or_else(|| TreeWindow::new(layout), |i| shell.trees.remove(i));
    if let Some(from) = from {
        w.pages.go(Some(from.to_string()));
    }
    w.pages.run(shell, &w.look.nodes);
    shell.trees.push(w);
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
    if w.pages.receive(ctx) {
        w.arrange();
    }
    let (mut open, mut asked, before) = (true, Asked::default(), w.look.clone());
    let name = egui::Id::unique("tree_window").with(id(w.pages.layout));
    window(ctx, name, tr(title(w.pages.layout)), &mut open, |ui, part| match part {
        Part::Bar => toolbar(w, ui, &mut asked),
        Part::Body => graph(w, ui, &mut asked),
        Part::Foot => footer(ui, &counts(w)),
    });
    panels(w, ctx, name.with("panel"), &mut asked);
    w.settings_changed(&before, &mut asked);
    if let Some(node) = asked.hovered {
        w.pages.hover_card(shell, ctx, node);
    }
    if !ctx.input(|i| i.pointer.any_down()) {
        w.save_settings();
    }
    if let Some(why) = w.pages.failed.take() {
        shell.message = Some((why, true));
    }
    if asked.run {
        w.pages.run(shell, &w.look.nodes);
    }
    open
}

fn toolbar(w: &mut TreeWindow, ui: &mut Ui, asked: &mut Asked) {
    let mut row = bar(ui);
    let name = id(w.pages.layout);
    w.pages.navigate(&mut row, name, asked);
    let title = tr(title(w.pages.layout));
    let saved = save_buttons(&mut row, w.pages.is_ready(), name, |picture| w.chart().map(|c| c.saved(&title, picture)).unwrap_or_default());
    panel_button(&mut row, &mut w.pages.panel, Panel::Settings);
    if let Err(why) = saved {
        w.pages.failed = Some(why);
    }
}

fn graph(w: &mut TreeWindow, ui: &mut Ui, asked: &mut Asked) {
    let rect = ui.max_rect();
    ui.painter().rect_filled(rect, 0.0, w.look.nodes.background());
    if !w.pages.is_there(ui) {
        return;
    }
    w.pages.size = rect.size();
    if std::mem::take(&mut w.pages.fresh) {
        let before = w.pages.graph().and_then(|g| g.nodes.first()).map_or(0.0, |n| w.look.text_room(n));
        w.pages.view = View { scale: 1.0, shift: w.look.orientation.start(rect.size(), before) };
    }
    let resp = ui.interact(rect, ui.scope_id().with("graph"), Sense::click_and_drag());
    let about = format!("{}: {}", tr(title(w.pages.layout)), counts(w).join(", "));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, &about));
    travel(&mut w.pages.view, ui, &resp, Bounds::plane(rect.size()), false);
    let Some(chart) = w.chart() else { return };
    paint(&ui.painter_at(rect), rect.min, &chart.shapes(rect.size(), &w.pages.view));
    let node = resp.hover_pos().and_then(|p| chart.near((p - rect.min).to_pos2(), &w.pages.view));
    if w.pages.point(ui, &resp, node, asked, |_, _, _| {})
        && let Some(node) = node
    {
        w.toggle(node);
    }
    match w.pages.keys(ui, &resp, asked) {
        Some(Key::Go(node)) => w.go_to(node, true),
        Some(Key::Toggle(node)) => w.toggle(node),
        None => {}
    }
}

fn counts(w: &TreeWindow) -> Vec<String> {
    w.pages.counts(w.across.iter().flatten().count())
}

/// The panel open under a button.
fn panels(w: &mut TreeWindow, ctx: &egui::Context, id: egui::Id, asked: &mut Asked) {
    let mut open = w.pages.panel;
    panel(ctx, id, &mut open, |ui, panel| match panel {
        Panel::Find => {
            if let Some(way) = w.pages.find_panel(ui) {
                w.step(way == Sought::Previous);
            }
        }
        Panel::About => {
            let use_it = "Click a node to open or close it. The wheel enlarges and dragging moves. Right click to start the graph at a node.";
            page_graph::about(ui, w.pages.layout, &w.look.nodes, use_it, &[]);
        }
        Panel::Settings => settings(w, ui, asked),
    });
    w.pages.panel = open;
}

fn settings(w: &mut TreeWindow, ui: &mut Ui, asked: &mut Asked) {
    let bad = w.pages.bad_pattern.clone();
    let layout = w.pages.layout;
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
        page_graph::label_line(ui, &mut look.nodes, &d.nodes);
    }
    line(ui, ("Orientation", ""), &mut look.orientation, &d.orientation, true, |ui, v| {
        combo(ui, "tree_orientation", v, &Orientation::ALL, Orientation::label, 160.0);
    });
    page_graph::open_line(ui, &mut look.nodes, &d.nodes);
    line(ui, ("Level Spacing", ""), &mut look.level_spacing, &d.level_spacing, true, |ui, v| {
        spin(ui, v, tree_chart::LEVEL_SPACING);
    });
    line(ui, ("Node Spacing", ""), &mut look.node_spacing, &d.node_spacing, true, |ui, v| {
        spin(ui, v, tree_chart::NODE_SPACING);
    });
    section(ui, "Text", "");
    page_graph::text_lines(ui, &mut look.nodes, &d.nodes);
    line(ui, ("Text Angle", ""), &mut look.text_angle, &d.text_angle, true, |ui, v| {
        spin(ui, v, tree_chart::TEXT_ANGLE);
    });
    section(ui, "Pages", "");
    page_graph::page_lines(ui, &mut look.nodes, &d.nodes, bad);
    section(ui, "Colours", "");
    page_graph::colour_lines(ui, &mut look.nodes, &d.nodes);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crawlcraft_engine::graphs::{Graph, Node};

    /// A home page with a folder, in it a page.
    fn window() -> TreeWindow {
        let node = |name: &str, depth: usize, parent, children| {
            let address = format!("https://a.test/{name}");
            Node { address, name: name.into(), depth, parent, children, truncated: false, page: None }
        };
        let nodes = vec![node("", 0, None, 1..2), node("blog/", 1, Some(0), 2..3), node("blog/post", 2, Some(1), 3..3)];
        let mut w = TreeWindow::new(Layout::Directory);
        w.look = TreeLook::default();
        w.look.nodes.open_levels = 1;
        w.pages.drawn = Some(Ok(Graph { nodes }));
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
        w.pages.find.text = "post".into();
        w.pages.search();
        w.step(false);
        assert_eq!((shown(&w), w.pages.find.current()), (3, Some(2)));
        let place = w.chart().and_then(|c| c.place(2)).expect("shown");
        assert_eq!(w.pages.view.apply(place), (w.pages.size / 2.0).to_pos2());
        w.forget();
        assert_eq!(shown(&w), 0);
    }

    #[test]
    fn a_changed_setting_does_what_it_says() {
        let mut w = window();
        let before = w.look.clone();
        let look = &mut w.look.nodes;
        (look.open_levels, look.highlight, look.non_indexable) = (5, "blog/.+".into(), false);
        let mut asked = Asked::default();
        w.settings_changed(&before, &mut asked);
        assert_eq!((shown(&w), w.pages.highlighted.len(), asked.run), (3, 1, true));
        let before = w.look.clone();
        w.look.nodes.highlight = "(".into();
        w.settings_changed(&before, &mut Asked::default());
        assert!(w.pages.highlighted.is_empty() && w.pages.bad_pattern.is_some());
    }

    #[test]
    fn a_window_open_already_begins_with_the_url_asked_for() {
        let mut shell = Shell::default();
        open(&mut shell, Layout::Crawl, None);
        open(&mut shell, Layout::Crawl, Some("https://a.test/b"));
        open(&mut shell, Layout::Crawl, None);
        let w = shell.trees.first().expect("a window");
        assert_eq!((shell.trees.len(), w.pages.address.as_str()), (1, "https://a.test/b"));
    }
}
