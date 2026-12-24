//! Visualisations › the force-directed diagrams, flat and in 3D: the crawl's pages as nodes that push
//! each other away and are held together by the crawl's links or by the folders.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use crawlcraft_engine::graphs::Layout;
use crawlcraft_engine::links::LinkTable;
use egui::{PointerButton, Sense, Ui};

use crate::Shell;
use crate::cluster_chart::Links;
use crate::custom_window::combo;
use crate::force_chart::{self, Camera, Eye, ForceChart, ForceLook};
use crate::forces::Forces;
use crate::i18n::{tr, tr_args};
use crate::page_graph::{self, Asked, Key, Measure, PageGraph};
use crate::pages_dialog::spin;
use crate::picture::{Bounds, View, paint};
use crate::segments_pane::bar;
use crate::visualisations::{self, Kept, Panel, Part, Sought, explain, footer, line, panel, panel_button, pick_colour, save_buttons, section, travel, window};

/// How long nodes are moved in one frame.
const FRAME: Duration = Duration::from_millis(8);

/// Which of the diagrams a window shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Kind {
    pub layout: Layout,
    /// In 3D.
    pub space: bool,
}

impl Kind {
    /// In the order of the menu.
    pub const ALL: [Kind; 4] = [
        Kind { layout: Layout::Crawl, space: false },
        Kind { layout: Layout::Directory, space: false },
        Kind { layout: Layout::Crawl, space: true },
        Kind { layout: Layout::Directory, space: true },
    ];

    pub fn title(self) -> &'static str {
        match (self.layout, self.space) {
            (Layout::Crawl, false) => "Force-Directed Crawl Diagram",
            (Layout::Directory, false) => "Force-Directed Directory Tree Diagram",
            (Layout::Crawl, true) => "3D Force-Directed Crawl Diagram",
            (Layout::Directory, true) => "3D Force-Directed Directory Tree Diagram",
        }
    }

    /// What a menu entry and a file are called.
    pub fn id(self) -> &'static str {
        match (self.layout, self.space) {
            (Layout::Crawl, false) => "force_directed_crawl_diagram",
            (Layout::Directory, false) => "force_directed_directory_tree_diagram",
            (Layout::Crawl, true) => "3d_force_directed_crawl_diagram",
            (Layout::Directory, true) => "3d_force_directed_directory_tree_diagram",
        }
    }

    fn look(self, kept: &mut Kept) -> &mut ForceLook {
        match (self.layout, self.space) {
            (Layout::Crawl, false) => &mut kept.crawl_force,
            (Layout::Directory, false) => &mut kept.directory_force,
            (Layout::Crawl, true) => &mut kept.crawl_space,
            (Layout::Directory, true) => &mut kept.directory_space,
        }
    }
}

/// Which links of a node are to be shown, or hidden again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LinksWanted {
    Inlinks,
    Outlinks,
    Both,
    InlinksOfChildren,
    OutlinksOfChildren,
}

/// An open window. There may be one for each kind.
pub struct ForceWindow {
    kind: Kind,
    pages: PageGraph,
    look: ForceLook,
    /// What the kept file holds.
    saved: ForceLook,
    forces: Forces,
    /// Each node's part of the greatest value of the measure.
    shares: Vec<Option<f32>>,
    /// The nodes whose links are shown.
    lines: HashMap<usize, Links>,
    eye: Eye,
    /// The eye was moved, so it doesn't follow the nodes.
    moved: bool,
    /// The node being dragged.
    dragged: Option<usize>,
}

impl ForceWindow {
    fn new(kind: Kind) -> Self {
        let (mut kept, failed) = Kept::load();
        let look = kind.look(&mut kept).clone();
        ForceWindow {
            kind,
            pages: PageGraph::new(kind.layout, failed),
            saved: look.clone(),
            look,
            forces: Forces::default(),
            shares: Vec::new(),
            lines: HashMap::new(),
            eye: if kind.space { Eye::Space(Camera::default()) } else { Eye::Flat(View::default()) },
            moved: false,
            dragged: None,
        }
    }

    /// Drops what was drawn: the crawl it was about isn't shown any more.
    pub fn forget(&mut self) {
        self.pages.forget();
        self.arrange();
    }

    /// Opens the levels the settings say and places the nodes anew.
    fn arrange(&mut self) {
        self.pages.open_levels(&self.look.nodes);
        (self.lines, self.dragged, self.moved) = (HashMap::new(), None, false);
        self.forces = self.pages.graph().map(|g| Forces::new(g, &self.look.rules(self.kind.space))).unwrap_or_default();
        self.show_open();
        self.keep_apart();
    }

    /// Has the forces work on the nodes that aren't under a closed one.
    fn show_open(&mut self) {
        let Some(graph) = self.pages.graph() else { return };
        let mut shown: Vec<bool> = Vec::with_capacity(graph.nodes.len());
        for n in &graph.nodes {
            shown.push(n.parent.is_none_or(|p| self.pages.open.get(p) == Some(&true) && shown.get(p) == Some(&true)));
        }
        self.forces.show(graph, shown, |i| self.lines.contains_key(&i));
    }

    fn keep_apart(&mut self) {
        let of = |share: &Option<f32>| self.look.radius(*share, self.kind.space) * self.look.room;
        self.forces.keep_apart(if self.look.room > 0.0 { self.shares.iter().map(of).collect() } else { Vec::new() });
    }

    /// Works out how large each node is.
    fn weigh(&mut self, shell: &mut Shell) {
        self.shares = self.pages.graph().map(|g| self.look.measure.shares(shell, g)).unwrap_or_default();
        self.keep_apart();
    }

    fn toggle(&mut self, node: usize) {
        self.pages.toggle(node);
        self.show_open();
    }

    /// Goes to the next node found, or the one before.
    fn step(&mut self, back: bool) {
        if let Some(found) = self.pages.step(back) {
            self.go_to(found, self.pages.find.centre);
        }
    }

    /// Goes to a node; what it is under may just have been opened.
    fn go_to(&mut self, found: usize, centre: bool) {
        self.show_open();
        let Some(place) = self.forces.place(found).filter(|_| centre) else { return };
        self.moved = true;
        match &mut self.eye {
            Eye::Flat(view) => {
                view.scale = 1.0;
                view.centre(egui::pos2(place[0], place[1]), Bounds::plane(self.pages.size));
            }
            Eye::Space(camera) => (camera.centre, camera.far) = (place, 300.0),
        }
    }

    fn chart(&self) -> Option<ForceChart<'_>> {
        let nodes = self.pages.nodes(&self.look.nodes)?;
        Some(ForceChart { nodes, look: &self.look, forces: &self.forces, shares: &self.shares, lines: &self.lines, eye: self.eye })
    }

    /// Takes over settings changed in the panel; returns whether the nodes are to be weighed again.
    fn settings_changed(&mut self, before: &ForceLook, asked: &mut Asked) -> bool {
        let (now, then) = (&self.look.nodes, &before.nodes);
        asked.run |= now.non_indexable != then.non_indexable;
        if now.highlight != then.highlight {
            self.pages.mark(now);
        }
        if now.open_levels != then.open_levels {
            self.arrange();
        }
        if (self.look.length, self.look.push) != (before.length, before.push) {
            self.forces.stir();
        }
        if (self.look.size, self.look.room) != (before.size, before.room) {
            self.keep_apart();
        }
        self.look.measure != before.measure
    }

    fn save_settings(&mut self) {
        if self.look != self.saved {
            let (kind, look) = (self.kind, self.look.clone());
            self.pages.failed = Kept::change(|kept| *kind.look(kept) = look).err();
            self.saved = self.look.clone();
        }
    }

    /// Shows the links of a node or of those under it, or hides them when all are shown.
    fn show_links(&mut self, node: usize, which: LinksWanted, find: impl Fn(&[String], LinkTable) -> HashMap<String, HashSet<String>>) {
        use LinksWanted as L;
        let Some(graph) = self.pages.graph() else { return };
        let nodes = if matches!(which, L::Inlinks | L::Outlinks | L::Both) { node..node + 1 } else { self.children(node) };
        let (inlinks, outlinks) =
            (matches!(which, L::Inlinks | L::Both | L::InlinksOfChildren), matches!(which, L::Outlinks | L::Both | L::OutlinksOfChildren));
        let hide = self.shows(nodes.clone(), inlinks, outlinks);
        let urls: Vec<String> = graph.nodes.get(nodes.clone()).into_iter().flatten().map(|n| n.address.clone()).collect();
        let at: HashMap<&str, usize> = graph.nodes.iter().enumerate().map(|(i, n)| (n.address.as_str(), i)).collect();
        let find = |on: bool, table| if on && !hide { find(&urls, table) } else { HashMap::new() };
        let (to, from) = (find(inlinks, LinkTable::Inlinks), find(outlinks, LinkTable::Outlinks));
        let ends = |of: &HashMap<String, HashSet<String>>, address: &str| {
            let mut ends: Vec<usize> = of.get(address).into_iter().flatten().filter_map(|e| at.get(e.as_str()).copied()).collect();
            ends.sort_unstable();
            ends
        };
        let mut changed = Vec::new();
        for (i, n) in nodes.clone().filter_map(|i| Some((i, graph.nodes.get(i)?))) {
            let mut now = self.lines.get(&i).cloned().unwrap_or_default();
            if inlinks {
                now.inlinks = (!hide).then(|| ends(&to, &n.address));
            }
            if outlinks {
                now.outlinks = (!hide).then(|| ends(&from, &n.address));
            }
            changed.push((i, now));
        }
        self.lines.extend(changed);
        self.lines.retain(|_, l| *l != Links::default());
        self.show_open();
    }

    /// The nodes that show right under one.
    fn children(&self, node: usize) -> std::ops::Range<usize> {
        let open = self.pages.open.get(node) == Some(&true);
        self.pages.graph().and_then(|g| g.nodes.get(node)).filter(|_| open).map(|n| n.children.clone()).unwrap_or_default()
    }

    /// Whether these links of all these nodes are shown.
    fn shows(&self, mut nodes: std::ops::Range<usize>, inlinks: bool, outlinks: bool) -> bool {
        nodes.all(|i| self.lines.get(&i).is_some_and(|l| (!inlinks || l.inlinks.is_some()) && (!outlinks || l.outlinks.is_some())))
    }

    /// What the menu of a node offers: what it is called, in English (for `tr`), and what it does.
    fn link_entries(&self, node: usize) -> Vec<(&'static str, LinksWanted)> {
        use LinksWanted as L;
        let (own, children) = (node..node + 1, self.children(node));
        let mut entries = vec![(if self.shows(own.clone(), true, false) { "Hide Inlinks" } else { "Show Inlinks" }, L::Inlinks)];
        if !children.is_empty() {
            let name = if self.shows(children.clone(), true, false) { "Hide Inlinks of the Nodes Below" } else { "Show Inlinks of the Nodes Below" };
            entries.push((name, L::InlinksOfChildren));
        }
        entries.push((if self.shows(own.clone(), false, true) { "Hide Outlinks" } else { "Show Outlinks" }, L::Outlinks));
        if !children.is_empty() {
            let name = if self.shows(children, false, true) { "Hide Outlinks of the Nodes Below" } else { "Show Outlinks of the Nodes Below" };
            entries.push((name, L::OutlinksOfChildren));
        }
        entries.push((if self.shows(own, true, true) { "Hide Inlinks and Outlinks" } else { "Show Inlinks and Outlinks" }, L::Both));
        entries
    }
}

/// Opens the window, or begins its diagram anew with `from`.
pub fn open(shell: &mut Shell, kind: Kind, from: Option<&str>) {
    let is_open = shell.forces.iter().position(|w| w.kind == kind);
    if is_open.is_some() && from.is_none() {
        return;
    }
    let mut w = is_open.map_or_else(|| ForceWindow::new(kind), |i| shell.forces.remove(i));
    if let Some(from) = from {
        w.pages.go(Some(from.to_string()));
    }
    w.pages.run(shell, &w.look.nodes);
    shell.forces.push(w);
}

pub fn show(shell: &mut Shell, ctx: &egui::Context) {
    for mut w in std::mem::take(&mut shell.forces) {
        if show_one(shell, &mut w, ctx) {
            shell.forces.push(w);
        }
    }
}

/// Draws a window; returns whether it stays open.
fn show_one(shell: &mut Shell, w: &mut ForceWindow, ctx: &egui::Context) -> bool {
    if w.pages.receive(ctx) {
        w.arrange();
        w.weigh(shell);
    }
    let (mut open, mut asked, mut links, before) = (true, Asked::default(), None, w.look.clone());
    let name = egui::Id::unique("force_window").with(w.kind);
    window(ctx, name, tr(w.kind.title()), &mut open, |ui, part| match part {
        Part::Bar => toolbar(w, ui, &mut asked),
        Part::Body => diagram(w, ui, &mut asked, &mut links),
        Part::Foot => footer(ui, &counts(w)),
    });
    panels(w, ctx, name.with("panel"), &mut asked);
    if w.settings_changed(&before, &mut asked) {
        w.weigh(shell);
    }
    if let Some((node, which)) = links {
        w.show_links(node, which, |urls, table| shell.session.linked_pages(urls, table));
    }
    if let Some(node) = asked.hovered.filter(|_| w.dragged.is_none()) {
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

fn toolbar(w: &mut ForceWindow, ui: &mut Ui, asked: &mut Asked) {
    let mut row = bar(ui);
    w.pages.navigate(&mut row, w.kind.id(), asked);
    let (title, size) = (tr(w.kind.title()), w.pages.size);
    let page = |picture: bool| w.chart().map(|c| c.saved(&title, size, picture)).unwrap_or_default();
    let saved = save_buttons(&mut row, w.pages.is_ready(), w.kind.id(), page);
    panel_button(&mut row, &mut w.pages.panel, Panel::Settings);
    if let Err(why) = saved {
        w.pages.failed = Some(why);
    }
}

fn diagram(w: &mut ForceWindow, ui: &mut Ui, asked: &mut Asked, links: &mut Option<(usize, LinksWanted)>) {
    let rect = ui.max_rect();
    ui.painter().rect_filled(rect, 0.0, w.look.nodes.background());
    if !w.pages.is_there(ui) {
        return;
    }
    w.pages.size = rect.size();
    let resp = ui.interact(rect, ui.scope_id().with("diagram"), Sense::click_and_drag());
    let about = format!("{}: {}", tr(w.kind.title()), counts(w).join(", "));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, &about));
    drag(w, ui, &resp);
    if !w.forces.still() {
        w.forces.run(&w.look.rules(w.kind.space), Instant::now() + FRAME);
        ui.ctx().request_repaint();
    }
    if !w.moved {
        w.eye.fit(w.forces.moving().iter().filter_map(|&i| w.forces.place(i)), rect.size());
    }
    let Some(chart) = w.chart() else { return };
    paint(&ui.painter_at(rect), rect.min, &chart.shapes(rect.size()));
    let node = resp.hover_pos().and_then(|p| chart.near((p - rect.min).to_pos2(), rect.size()));
    if resp.double_clicked() && node.is_none() {
        w.moved = false;
    }
    let entries = w.pages.menu.map(|node| w.link_entries(node)).unwrap_or_default();
    let toggled = w.pages.point(ui, &resp, node, asked, |_, ui, node| {
        ui.separator();
        for (name, which) in entries {
            if ui.button(tr(name)).clicked() {
                *links = Some((node, which));
                ui.close();
            }
        }
    });
    if let Some(node) = node.filter(|_| toggled) {
        w.toggle(node);
    }
    match w.pages.keys(ui, &resp, asked) {
        Some(Key::Go(node)) => w.go_to(node, true),
        Some(Key::Toggle(node)) => w.toggle(node),
        None => {}
    }
}

/// Dragging moves a node, or else what is seen; the wheel enlarges.
fn drag(w: &mut ForceWindow, ui: &Ui, resp: &egui::Response) {
    let room = resp.rect.size();
    if resp.drag_started_by(PointerButton::Primary) {
        let from = ui.input(|i| i.pointer.press_origin());
        w.dragged = from.and_then(|p| w.chart()?.near((p - resp.rect.min).to_pos2(), room));
    }
    if !resp.dragged() {
        w.dragged = None;
    }
    let held = w.dragged.and_then(|i| Some((i, w.forces.place(i)?)));
    w.forces.hold(held.map(|(i, place)| {
        let scale = w.eye.see(place, room).map_or(1.0, |s| s.1);
        let way = w.eye.way(resp.drag_delta(), scale);
        (i, [place[0] + way[0], place[1] + way[1], place[2] + way[2]])
    }));
    if held.is_some() {
        // What is seen mustn't move away under the node.
        w.moved = true;
        return;
    }
    let mut eye = w.eye;
    match &mut eye {
        Eye::Flat(view) => travel(view, ui, resp, Bounds::plane(room), false),
        Eye::Space(camera) => {
            let sideways = resp.dragged_by(PointerButton::Middle) || ui.input(|i| i.modifiers.shift);
            if resp.dragged() && sideways {
                let scale = Eye::Space(*camera).see(camera.centre, room).map_or(1.0, |s| s.1);
                let way = Eye::Space(*camera).way(-resp.drag_delta(), scale);
                camera.centre = [camera.centre[0] + way[0], camera.centre[1] + way[1], camera.centre[2] + way[2]];
            } else if resp.dragged_by(PointerButton::Primary) {
                camera.turn(resp.drag_delta());
            }
            if resp.hovered() {
                camera.zoom(visualisations::wheel(ui));
            }
        }
    }
    w.moved |= eye != w.eye;
    w.eye = eye;
}

fn counts(w: &ForceWindow) -> Vec<String> {
    let mut all = w.pages.counts(w.forces.moving().len());
    if !all.is_empty() {
        all.insert(0, tr_args("Size by: {0}", &[&tr(w.look.measure.label())]));
    }
    all
}

/// The panel open under a button.
fn panels(w: &mut ForceWindow, ctx: &egui::Context, id: egui::Id, asked: &mut Asked) {
    let mut open = w.pages.panel;
    panel(ctx, id, &mut open, |ui, panel| match panel {
        Panel::Find => {
            if let Some(way) = w.pages.find_panel(ui) {
                w.step(way == Sought::Previous);
            }
        }
        Panel::About => about(w, ui),
        Panel::Settings => settings(w, ui, asked),
    });
    w.pages.panel = open;
}

fn about(w: &ForceWindow, ui: &mut Ui) {
    let use_it = if w.kind.space {
        "Click a node to open or close it, or drag it. The wheel enlarges, dragging turns and Shift with dragging moves. Double click beside the nodes to see all of them. Right click to start the graph at a node or to show its links."
    } else {
        "Click a node to open or close it, or drag it. The wheel enlarges and dragging moves. Double click beside the nodes to see all of them. Right click to start the graph at a node or to show its links."
    };
    page_graph::about(ui, w.kind.layout, &w.look.nodes, use_it, &[("Page Whose Links Are Shown", w.look.focused)]);
}

fn settings(w: &mut ForceWindow, ui: &mut Ui, asked: &mut Asked) {
    let bad = w.pages.bad_pattern.clone();
    let kind = w.kind;
    if w.look.measure != Measure::None && w.pages.graph().is_some() && w.shares.iter().all(Option::is_none) {
        explain(ui, &[("", "No page has a value to size the nodes by.")]);
    }
    visualisations::settings(ui, "force_settings", |ui| shape_settings(&mut w.look, kind, bad.as_deref(), ui));
    if ui.button(tr("Reset to Defaults")).clicked() {
        w.look = ForceLook::usual(kind.space);
        asked.run = true;
    }
}

fn shape_settings(look: &mut ForceLook, kind: Kind, bad: Option<&str>, ui: &mut Ui) {
    let d = ForceLook::usual(kind.space);
    section(ui, "Layout", "");
    line(ui, ("Size by", "What makes a node large and its colour strong."), &mut look.measure, &d.measure, true, |ui, v| {
        combo(ui, "force_measure", v, &Measure::ALL, Measure::label, 220.0);
    });
    line(ui, ("Node Size", ""), &mut look.size, &d.size, true, |ui, v| {
        spin(ui, v, force_chart::sizes(kind.space));
    });
    line(ui, ("Link Length", "How far apart linked nodes want to be."), &mut look.length, &d.length, true, |ui, v| {
        spin(ui, v, force_chart::LENGTH);
    });
    line(ui, ("Node Separation", "How hard nodes push each other away."), &mut look.push, &d.push, true, |ui, v| {
        spin(ui, v, force_chart::PUSH);
    });
    line(ui, ("Room around Nodes", "At 1, no node covers another. At 0 they may."), &mut look.room, &d.room, true, |ui, v| {
        spin(ui, v, force_chart::ROOM);
    });
    page_graph::open_line(ui, &mut look.nodes, &d.nodes);
    section(ui, "Text", "");
    if kind.layout == Layout::Crawl {
        page_graph::label_line(ui, &mut look.nodes, &d.nodes);
    }
    page_graph::text_lines(ui, &mut look.nodes, &d.nodes);
    section(ui, "Pages", "");
    page_graph::page_lines(ui, &mut look.nodes, &d.nodes, bad);
    section(ui, "Colours", "");
    page_graph::colour_lines(ui, &mut look.nodes, &d.nodes);
    line(ui, ("Page Whose Links Are Shown", ""), &mut look.focused, &d.focused, true, pick_colour);
    line(ui, ("Inlink Colour", ""), &mut look.inlinks, &d.inlinks, true, pick_colour);
    line(ui, ("Outlink Colour", ""), &mut look.outlinks, &d.outlinks, true, pick_colour);
    line(ui, ("Link Opacity", ""), &mut look.opacity, &d.opacity, true, |ui, v| {
        spin(ui, v, force_chart::OPACITY);
    });
    line(ui, ("Link Width", ""), &mut look.width, &d.width, true, |ui, v| {
        spin(ui, v, force_chart::WIDTH);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::page_graph::tests::tree;

    /// A first page with three under it, the first of which has two.
    fn window(kind: Kind) -> ForceWindow {
        let mut w = ForceWindow::new(kind);
        w.look = ForceLook::usual(kind.space);
        w.pages.drawn = Some(Ok(tree(&[3, 2, 0, 0, 0, 0])));
        w.arrange();
        w
    }

    #[test]
    fn closing_a_node_takes_away_what_is_under_it() {
        for kind in Kind::ALL {
            let mut w = window(kind);
            assert_eq!(w.forces.moving().len(), 6);
            w.toggle(1);
            assert_eq!(w.forces.moving().len(), 4);
            w.pages.find.text = "/5".into();
            w.pages.search();
            w.step(false);
            assert_eq!((w.forces.moving().len(), w.moved), (6, true), "what is found is opened up to");
            let place = w.forces.place(5).expect("shown");
            let at = w.eye.see(place, w.pages.size).expect("in sight").0;
            assert!((at - (w.pages.size / 2.0).to_pos2()).length() < 0.1);
            w.forget();
            assert!(w.forces.moving().is_empty() && w.chart().is_none());
        }
    }

    #[test]
    fn links_are_shown_and_hidden_again() {
        let mut w = window(Kind::ALL[0]);
        let find = |urls: &[String], _: LinkTable| {
            let first = urls.iter().find(|u| u.contains("/1?"));
            first.map(|u| (u.clone(), HashSet::from(["https://a.test/3?a&b".to_string()]))).into_iter().collect::<HashMap<_, _>>()
        };
        let names = |w: &ForceWindow, node| w.link_entries(node).into_iter().map(|e| e.0).collect::<Vec<_>>();
        assert_eq!(names(&w, 5).len(), 3, "nothing is under it");
        w.show_links(1, LinksWanted::Inlinks, find);
        assert_eq!(w.lines.get(&1), Some(&Links { inlinks: Some(vec![3]), outlinks: None }));
        assert!(names(&w, 1).contains(&"Hide Inlinks") && names(&w, 1).contains(&"Show Inlinks and Outlinks"));
        w.show_links(1, LinksWanted::Both, find);
        assert!(names(&w, 1).contains(&"Hide Inlinks and Outlinks"));
        w.show_links(0, LinksWanted::OutlinksOfChildren, find);
        assert_eq!(w.lines.len(), 3);
        w.show_links(0, LinksWanted::OutlinksOfChildren, find);
        w.show_links(1, LinksWanted::Inlinks, find);
        assert!(w.lines.is_empty(), "{:?}", w.lines);
    }

    #[test]
    fn each_kind_has_its_own_window_and_settings() {
        let mut shell = Shell::default();
        for kind in Kind::ALL {
            open(&mut shell, kind, None);
            open(&mut shell, kind, Some("https://a.test/b"));
        }
        assert_eq!(shell.forces.len(), 4);
        let mut kept = Kept::default();
        for (i, kind) in Kind::ALL.into_iter().enumerate() {
            assert_eq!(*kind.look(&mut kept), ForceLook::usual(kind.space));
            kind.look(&mut kept).length = 10.0 + i as f32;
        }
        assert!(Kind::ALL.into_iter().enumerate().all(|(i, kind)| kind.look(&mut kept).length == 10.0 + i as f32));
    }
}
