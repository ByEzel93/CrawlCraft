//! What the graphs of a crawl's pages share, however they lay them out: the nodes and their colours,
//! what a graph begins with, finding a page, and the panels and menus around it.

use std::collections::HashSet;
use std::ops::RangeInclusive;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Duration;

use crawlcraft_core::query::parse_number;
use crawlcraft_core::{Column, Indexability, ahrefs, analytics, moz, pagespeed, search_console, urls};
use crawlcraft_engine::graphs::{ALL_SITES, Graph, LEVELS, Layout, MOST, Missing, Node, Wanted};
use egui::{Color32, RichText, Sense, Ui, Vec2, vec2};
use serde::{Deserialize, Serialize};

use crate::Shell;
use crate::custom_window::combo;
use crate::i18n::{tr, tr_args};
use crate::pages_dialog::spin;
use crate::picture::{Rgb, View, colour};
use crate::theme::Theme;
use crate::visualisations::{Find, Open, Panel, Sought, check, explain, line, panel_button, pick_colour, real, theme_colours};
use crate::widgets::{self, Glyph, icon_button, icon_button_if, placeholder, search_field};

/// What is written beside a page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Label {
    #[default]
    Name,
    Title,
    H1,
    H2,
}

impl Label {
    pub const ALL: [Label; 4] = [Label::Name, Label::Title, Label::H1, Label::H2];

    pub fn label(self) -> &'static str {
        match self {
            Label::Name => "Last Part of the URL",
            Label::Title => "Page Title",
            Label::H1 => "H1",
            Label::H2 => "H2",
        }
    }

    pub fn of(self, node: &Node) -> &str {
        match (self, &node.page) {
            (Label::Name, _) => &node.name,
            (_, None) => "",
            (Label::Title, Some(p)) => &p.title,
            (Label::H1, Some(p)) => &p.h1,
            (Label::H2, Some(p)) => &p.h2,
        }
    }
}

/// What the colour of a page says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Tint {
    #[default]
    Indexability,
    Response,
    Segment,
}

impl Tint {
    pub const ALL: [Tint; 3] = [Tint::Indexability, Tint::Response, Tint::Segment];

    pub fn label(self) -> &'static str {
        match self {
            Tint::Indexability => "Indexability",
            Tint::Response => "Response Code",
            Tint::Segment => "Segment",
        }
    }
}

/// The settings all graphs have.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NodeLook {
    pub label: Label,
    /// How many levels have text.
    pub text_levels: usize,
    pub text_size: f32,
    /// How many levels are open at first.
    pub open_levels: usize,
    pub non_indexable: bool,
    pub tint: Tint,
    pub tint_leaves: bool,
    /// A regular expression; the URLs it matches have a colour of their own.
    pub highlight: String,
    pub node: Rgb,
    pub non_indexable_node: Rgb,
    pub leaf: Rgb,
    pub collapsed: Rgb,
    pub highlighted: Rgb,
    /// No response, then 2xx to 5xx.
    pub responses: [Rgb; 5],
    pub link: Rgb,
    /// `None` follows the light or dark theme.
    pub background: Option<Rgb>,
    pub text: Option<Rgb>,
}

const TEXT_SIZE: RangeInclusive<f32> = 1.0..=50.0;
const TEXT_LEVELS: RangeInclusive<usize> = 0..=500;
const OPEN_LEVELS: RangeInclusive<usize> = 0..=LEVELS;

impl Default for NodeLook {
    fn default() -> Self {
        NodeLook {
            label: Label::default(),
            text_levels: 10,
            text_size: 12.0,
            open_levels: 10,
            non_indexable: true,
            tint: Tint::default(),
            tint_leaves: false,
            highlight: String::new(),
            node: [0x45, 0x71, 0x18],
            non_indexable_node: [0xc9, 0x2d, 0x2d],
            leaf: [0, 0, 0],
            collapsed: [0xfc, 0xbb, 0x31],
            highlighted: [0x2a, 0x55, 0xb5],
            responses: [[0xff, 0x8d, 0x8d], [0x73, 0xb7, 0x2b], [0xfc, 0xbb, 0x31], [0xc9, 0x2d, 0x2d], [0x7c, 0x14, 0x14]],
            link: [0x90, 0x90, 0x90],
            background: None,
            text: None,
        }
    }
}

impl NodeLook {
    /// A settings file may say anything. `usual` stands in for what is no number.
    pub fn in_range(self, usual: &NodeLook) -> NodeLook {
        NodeLook {
            text_size: real(self.text_size, usual.text_size, TEXT_SIZE),
            text_levels: self.text_levels.min(*TEXT_LEVELS.end()),
            open_levels: self.open_levels.min(*OPEN_LEVELS.end()),
            ..self
        }
    }

    pub fn background(&self) -> Color32 {
        self.background.map_or(Theme::c().surface, colour)
    }

    pub fn text(&self) -> Color32 {
        self.text.map_or(Theme::c().text, colour)
    }

    /// What is written at a node when the text is this large there, if anything.
    pub fn written<'a>(&self, node: &'a Node, size: f32) -> Option<&'a str> {
        let shown = node.depth < self.text_levels && size >= *READABLE.start();
        Some(self.label.of(node)).filter(|text| shown && !text.is_empty())
    }
}

/// Text drawn smaller than this can't be read, and larger isn't needed.
pub const READABLE: std::ops::RangeInclusive<f32> = 4.0..=64.0;
pub const FOUND: Color32 = Color32::from_rgb(0xfe, 0xfe, 0x51);

/// What the size of a node says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Measure {
    None,
    /// The nearer to the first node, the larger.
    #[default]
    Depth,
    UniqueInlinks,
    UniqueOutlinks,
    ExternalOutlinks,
    LinkScore,
    SchemaErrors,
    SchemaTypes,
    PageSpeed,
    WordCount,
    Sessions,
    Clicks,
    Impressions,
    UrlRating,
    PageAuthority,
}

impl Measure {
    pub const ALL: [Measure; 15] = [
        Measure::None,
        Measure::Depth,
        Measure::UniqueInlinks,
        Measure::UniqueOutlinks,
        Measure::ExternalOutlinks,
        Measure::LinkScore,
        Measure::SchemaErrors,
        Measure::SchemaTypes,
        Measure::PageSpeed,
        Measure::WordCount,
        Measure::Sessions,
        Measure::Clicks,
        Measure::Impressions,
        Measure::UrlRating,
        Measure::PageAuthority,
    ];

    /// In English, for `tr`.
    pub fn label(self) -> &'static str {
        match self {
            Measure::None => "None",
            Measure::Depth => "Depth",
            Measure::UniqueInlinks => "Unique Inlinks",
            Measure::UniqueOutlinks => "Unique Outlinks",
            Measure::ExternalOutlinks => "Unique External Outlinks",
            Measure::LinkScore => "Link Score",
            Measure::SchemaErrors => "Structured Data Errors",
            Measure::SchemaTypes => "Structured Data Types",
            Measure::PageSpeed => "PageSpeed Score",
            Measure::WordCount => "Word Count",
            Measure::Sessions => "Analytics Sessions",
            Measure::Clicks => "Search Console Clicks",
            Measure::Impressions => "Search Console Impressions",
            Measure::UrlRating => "Ahrefs URL Rating",
            Measure::PageAuthority => "Moz Page Authority",
        }
    }

    /// The column it is read from.
    fn column(self) -> Option<Column> {
        use Column as C;
        Some(match self {
            Measure::None | Measure::Depth => return None,
            Measure::UniqueInlinks => C::UniqueInlinks,
            Measure::UniqueOutlinks => C::UniqueOutlinks,
            Measure::ExternalOutlinks => C::UniqueExternalOutlinks,
            Measure::LinkScore => C::LinkScore,
            Measure::SchemaErrors => C::SchemaErrors,
            Measure::SchemaTypes => C::UniqueTypes,
            Measure::PageSpeed => C::PageSpeed(pagespeed::Metric::from_id("performance_score")?),
            Measure::WordCount => C::WordCount,
            Measure::Sessions => C::Analytics(analytics::Metric::from_id("sessions")?),
            Measure::Clicks => C::Search(search_console::Measure::Clicks),
            Measure::Impressions => C::Search(search_console::Measure::Impressions),
            Measure::UrlRating => C::Ahrefs(ahrefs::Cell::Value(ahrefs::Level::Exact, ahrefs::Metric::UrlRating)),
            Measure::PageAuthority => C::Moz(moz::Cell::Value(moz::Metric::PageAuthority)),
        })
    }

    /// Each node's part of the greatest value, from 0 to 1.
    pub fn shares(self, shell: &mut Shell, graph: &Graph) -> Vec<Option<f32>> {
        let Some(column) = self.column() else {
            let deepest = graph.nodes.iter().map(|n| n.depth).max().unwrap_or(0).max(1) as f32;
            return graph.nodes.iter().map(|n| Some(if self == Measure::Depth { 1.0 - n.depth as f32 / deepest } else { 1.0 })).collect();
        };
        let a = shell.analysis();
        let values = |n: &Node| shell.session.with_data(|d| parse_number(&column.value(d.get(&n.address)?, &a)));
        shares_of(&graph.nodes.iter().map(values).collect::<Vec<_>>())
    }
}

fn shares_of(values: &[Option<f64>]) -> Vec<Option<f32>> {
    let greatest = values.iter().flatten().copied().fold(0.0, f64::max);
    values.iter().map(|v| v.map(|v| if greatest > 0.0 { (v / greatest).clamp(0.0, 1.0) as f32 } else { 0.0 })).collect()
}

/// How large the node found is drawn.
pub fn found_radius(radius: f32) -> f32 {
    (radius * 3.0).min(30.0).max(radius)
}

/// The size a text of `size` is drawn in. Half points are fine enough, and don't have the letters made
/// anew for every step of the wheel.
pub fn text_size(size: f32) -> f32 {
    ((size * 2.0).round() / 2.0).min(*READABLE.end())
}

/// The nodes of a graph, as a chart draws them.
pub struct Nodes<'a> {
    pub graph: &'a Graph,
    pub look: &'a NodeLook,
    pub open: &'a [bool],
    pub highlighted: &'a HashSet<usize>,
    /// The segments' colours.
    pub segments: &'a [Rgb],
    /// The node found, drawn large.
    pub found: Option<usize>,
}

impl Nodes<'_> {
    fn is_open(&self, i: usize) -> bool {
        self.open.get(i) == Some(&true)
    }

    pub fn colour(&self, i: usize, node: &Node) -> Color32 {
        let look = self.look;
        let folded = !node.children.is_empty() && !self.is_open(i);
        if self.highlighted.contains(&i) {
            return colour(look.highlighted);
        }
        if node.truncated && !folded {
            return look.text();
        }
        if folded {
            return colour(look.collapsed);
        }
        let page = node.page.as_ref();
        let tint = match look.tint {
            Tint::Indexability => page.filter(|p| !p.indexable).map(|_| look.non_indexable_node),
            Tint::Response => page.map(|p| match p.status_code / 100 {
                2..=5 => look.responses.get(usize::from(p.status_code / 100) - 1).copied().unwrap_or(look.node),
                0 => look.responses[0],
                _ => look.node,
            }),
            Tint::Segment => page.and_then(|p| self.segments.get(p.segment?)).copied(),
        };
        let leaf = (look.tint_leaves && node.children.is_empty()).then_some(look.leaf);
        colour(tint.or(leaf).unwrap_or(look.node))
    }
}

/// What a window asks of the rest of the app.
#[derive(Default)]
pub struct Asked {
    pub run: bool,
    /// The node under the pointer.
    pub hovered: Option<usize>,
}

/// What the keyboard did with a node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Go(usize),
    /// It is to be opened or closed.
    Toggle(usize),
}

/// The graph of a window and what is done with it.
pub struct PageGraph {
    pub layout: Layout,
    /// What was begun with, the last at the end; those from `at` on were gone back from.
    visited: Vec<Option<String>>,
    at: usize,
    pub address: String,
    pub running: Option<Receiver<Result<Graph, Missing>>>,
    /// `None` until the first graph is there.
    pub drawn: Option<Result<Graph, Missing>>,
    pub open: Vec<bool>,
    pub highlighted: HashSet<usize>,
    /// Why the pattern can't be used.
    pub bad_pattern: Option<String>,
    segments: Vec<Rgb>,
    pub view: View,
    /// The view is to go to the start of the graph.
    pub fresh: bool,
    pub panel: Open,
    pub find: Find,
    /// The node the right-click menu is about.
    pub menu: Option<usize>,
    /// The node the keyboard went to.
    picked: Option<usize>,
    /// The size the graph had last.
    pub size: Vec2,
    pub failed: Option<String>,
}

impl PageGraph {
    pub fn new(layout: Layout, failed: Option<String>) -> Self {
        PageGraph {
            layout,
            visited: vec![None],
            at: 0,
            address: String::new(),
            running: None,
            drawn: None,
            open: Vec::new(),
            highlighted: HashSet::new(),
            bad_pattern: None,
            segments: Vec::new(),
            view: View::default(),
            fresh: true,
            panel: None,
            find: Find::default(),
            menu: None,
            picked: None,
            size: vec2(900.0, 600.0),
            failed,
        }
    }

    /// Drops what was drawn: the crawl it was about isn't shown any more.
    pub fn forget(&mut self) {
        (self.running, self.drawn) = (None, None);
        (self.visited, self.at) = (vec![None], 0);
        self.address.clear();
    }

    pub fn graph(&self) -> Option<&Graph> {
        self.drawn.as_ref()?.as_ref().ok()
    }

    pub fn nodes<'a>(&'a self, look: &'a NodeLook) -> Option<Nodes<'a>> {
        let (graph, segments) = (self.graph()?, &self.segments);
        Some(Nodes { graph, look, open: &self.open, highlighted: &self.highlighted, segments, found: self.marked() })
    }

    /// Begins with another URL, or with the whole crawl.
    pub fn go(&mut self, from: Option<String>) {
        self.visited.truncate(self.at + 1);
        self.visited.push(from);
        self.at = self.visited.len() - 1;
    }

    /// Works the graph out anew.
    pub fn run(&mut self, shell: &mut Shell, look: &NodeLook) {
        let from = self.visited.get(self.at).cloned().flatten();
        self.address = from.clone().unwrap_or_default();
        self.segments = shell.analysis().segments.iter().map(|s| s.colour).collect();
        self.running = Some(shell.session.graph(Wanted { layout: self.layout, from, indexable_only: !look.non_indexable }));
    }

    /// Takes the graph worked out; returns whether it is there now.
    pub fn receive(&mut self, ctx: &egui::Context) -> bool {
        let Some(from) = &self.running else { return false };
        match from.try_recv() {
            Ok(drawn) => {
                (self.drawn, self.running, self.fresh) = (Some(drawn), None, true);
                return true;
            }
            Err(TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(50)),
            Err(TryRecvError::Disconnected) => self.running = None,
        }
        false
    }

    /// The node the keyboard went to, else the one found.
    fn marked(&self) -> Option<usize> {
        self.picked.or(self.find.current())
    }

    /// Whether the graph shown is the one asked for last, so that it can be saved.
    pub fn is_ready(&self) -> bool {
        self.running.is_none() && self.graph().is_some()
    }

    /// Opens the levels the settings say.
    pub fn open_levels(&mut self, look: &NodeLook) {
        (self.menu, self.picked) = (None, None);
        self.open = self.graph().map(|g| g.nodes.iter().map(|n| n.depth < look.open_levels).collect()).unwrap_or_default();
        self.mark(look);
        self.search();
    }

    /// Finds the URLs the settings' pattern matches.
    pub fn mark(&mut self, look: &NodeLook) {
        match self.graph().map(|g| g.matching(&look.highlight)).unwrap_or(Ok(HashSet::new())) {
            Ok(found) => (self.highlighted, self.bad_pattern) = (found, None),
            Err(why) => (self.highlighted, self.bad_pattern) = (HashSet::new(), Some(why)),
        }
    }

    pub fn toggle(&mut self, node: usize) {
        let Some(open) = self.open.get_mut(node) else { return };
        *open = !*open;
        // The keyboard doesn't stay at a node that is hidden now, whether it went there or it was found.
        if !*open && self.marked().is_some_and(|marked| self.is_under(marked, node)) {
            self.picked = Some(node);
        }
    }

    fn is_under(&self, node: usize, above: usize) -> bool {
        let parent = |i: &usize| self.graph()?.nodes.get(*i)?.parent;
        std::iter::successors(parent(&node), parent).any(|i| i == above)
    }

    pub fn search(&mut self) {
        let mut find = std::mem::take(&mut self.find);
        find.search(self.graph().into_iter().flat_map(|g| g.nodes.iter().enumerate().map(|(i, n)| (i, n.address.as_str()))));
        self.find = find;
    }

    /// Goes to the next node found, or the one before, and opens what it is under.
    pub fn step(&mut self, back: bool) -> Option<usize> {
        let found = self.find.step(back)?;
        self.picked = None;
        let mut above = self.graph().and_then(|g| g.nodes.get(found)?.parent);
        while let Some(i) = above {
            if let Some(open) = self.open.get_mut(i) {
                *open = true;
            }
            above = self.graph().and_then(|g| g.nodes.get(i)?.parent);
        }
        Some(found)
    }

    fn address_of(&self, node: usize) -> Option<String> {
        self.graph()?.nodes.get(node).map(|n| n.address.clone())
    }

    /// Begins the graph with this node.
    fn focus(&mut self, node: usize, asked: &mut Asked) {
        if let Some(address) = self.address_of(node) {
            // The node above several sites is the whole crawl.
            self.go(Some(address).filter(|a| a != ALL_SITES));
            asked.run = true;
        }
    }

    /// The buttons that go somewhere: redraw, back, forward, the URL to begin with, find; and About.
    pub fn navigate(&mut self, ui: &mut Ui, id: &str, asked: &mut Asked) {
        if icon_button(ui, Glyph::Reset, &tr("Redraw")).clicked() {
            asked.run = true;
        }
        let ways = [(self.at > 0, Glyph::ArrowLeft, "Back", -1), (self.at + 1 < self.visited.len(), Glyph::ArrowRight, "Forward", 1)];
        for (on, glyph, name, by) in ways {
            if icon_button_if(ui, on, glyph, &tr(name)).clicked() {
                self.at = self.at.saturating_add_signed(by);
                asked.run = true;
            }
        }
        let field = search_field(ui, &mut self.address, 280.0, id, &tr("Start at a URL..."));
        if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            let text = self.address.trim();
            let url = url::Url::parse(text).map_or_else(|_| text.to_string(), |u| urls::key(&u));
            self.go(Some(url).filter(|u| !u.is_empty()));
            asked.run = true;
        }
        if panel_button(ui, &mut self.panel, Panel::Find) {
            self.find.fresh = true;
        }
        panel_button(ui, &mut self.panel, Panel::About);
    }

    /// Says why there is nothing to draw; returns whether there is a graph.
    pub fn is_there(&self, ui: &mut Ui) -> bool {
        let why = match &self.drawn {
            _ if self.running.is_some() => "Drawing the graph...",
            None => "Press Redraw to draw the crawl's pages",
            Some(Err(Missing::Empty)) => "There are no pages to draw",
            Some(Err(Missing::Unknown)) => "This URL isn't in the crawl",
            Some(Ok(_)) => return true,
        };
        placeholder(ui, &tr(why));
        false
    }

    /// The keyboard on a focused graph: the arrows go to the node above, the first one under it and those
    /// beside it, Home to the first; Enter opens or closes a node, and with Shift begins the graph with it.
    pub fn keys(&mut self, ui: &Ui, resp: &egui::Response, asked: &mut Asked) -> Option<Key> {
        if resp.clicked() {
            resp.request_focus();
        }
        if !resp.has_focus() {
            return None;
        }
        ui.painter().rect_stroke(resp.rect.shrink(1.0), 0.0, egui::Stroke::new(2.0, Theme::accent()), egui::StrokeKind::Inside);
        let arrows = egui::EventFilter { vertical_arrows: true, horizontal_arrows: true, ..Default::default() };
        ui.memory_mut(|m| m.set_focus_lock_filter(resp.id, arrows));
        use egui::Key as K;
        let (pressed, shift) = ui.input(|i| {
            let keys = [K::ArrowLeft, K::ArrowRight, K::ArrowUp, K::ArrowDown, K::Home, K::Enter, K::Space];
            (keys.into_iter().find(|k| i.key_pressed(*k)), i.modifiers.shift)
        });
        let (pressed, node) = (pressed?, self.marked().unwrap_or(0));
        if matches!(pressed, K::Enter | K::Space) {
            if shift {
                self.focus(node, asked);
                return None;
            }
            self.picked = Some(node);
            return Some(Key::Toggle(node));
        }
        let to = self.beside(node, pressed)?;
        self.picked = Some(to);
        Some(Key::Go(to))
    }

    /// The node an arrow leads to from `node`; the first one when none is marked yet.
    fn beside(&mut self, node: usize, key: egui::Key) -> Option<usize> {
        use egui::Key as K;
        let nodes = &self.graph()?.nodes;
        if self.marked().is_none() || key == K::Home {
            return (!nodes.is_empty()).then_some(0);
        }
        let at = nodes.get(node)?;
        let beside = at.parent.and_then(|p| nodes.get(p)).map_or(node..node + 1, |p| p.children.clone());
        let to = match key {
            K::ArrowLeft => at.parent,
            K::ArrowRight => (!at.children.is_empty()).then_some(at.children.start),
            K::ArrowUp => node.checked_sub(1),
            _ => Some(node + 1),
        }?;
        let there = matches!(key, K::ArrowLeft | K::ArrowRight) || beside.contains(&to);
        if key == K::ArrowRight
            && let Some(open) = self.open.get_mut(node)
        {
            *open = true;
        }
        there.then_some(to)
    }

    /// The mouse on a node: hovering, Shift and a click, the right-click menu with `more` of its own.
    /// Returns whether the node is to be opened or closed.
    pub fn point(&mut self, ui: &Ui, resp: &egui::Response, node: Option<usize>, asked: &mut Asked, more: impl FnOnce(&mut Self, &mut Ui, usize)) -> bool {
        if resp.secondary_clicked() {
            self.menu = node;
        }
        let mut toggled = false;
        if let Some(node) = node.filter(|_| !resp.context_menu_opened()) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            asked.hovered = Some(node);
            // Enter counts as a click too, and is for the node the keyboard is at.
            if resp.clicked_by(egui::PointerButton::Primary) {
                if ui.input(|i| i.modifiers.shift) {
                    self.focus(node, asked);
                } else {
                    toggled = true;
                }
            }
        }
        if let Some(node) = self.menu {
            resp.context_menu(|ui| {
                self.node_menu(ui, node, asked);
                more(self, ui, node);
            });
        }
        toggled
    }

    fn node_menu(&mut self, ui: &mut Ui, node: usize, asked: &mut Asked) {
        let Some(address) = self.address_of(node) else { return };
        if ui.button(tr("Focus Here (Shift+Click)")).clicked() {
            self.focus(node, asked);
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

    /// The find panel; returns whether it goes to another node, and which way.
    pub fn find_panel(&mut self, ui: &mut Ui) -> Option<Sought> {
        let mut sought = self.find.show(ui, "graph_find");
        if sought.contains(&Sought::Changed) {
            self.search();
            sought.retain(|s| *s != Sought::Changed);
        }
        sought.pop()
    }

    /// What the bottom line says, with the `shown` nodes counted.
    pub fn counts(&self, shown: usize) -> Vec<String> {
        let Some(graph) = self.graph() else { return Vec::new() };
        let cut = graph.truncated().then(|| tr("Some pages are left out"));
        self.picked.and_then(|i| self.address_of(i)).into_iter().chain(cut).chain([tr_args("Nodes: {0}", &[&shown.to_string()])]).collect()
    }

    /// Says beside the pointer what is known of a node's page.
    pub fn hover_card(&self, shell: &mut Shell, ctx: &egui::Context, node: usize) {
        let Some(node) = self.graph().and_then(|g| g.nodes.get(node)) else { return };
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
        egui::Tooltip::always_open(ctx.clone(), egui::LayerId::background(), egui::Id::unique("graph_tip"), egui::PopupAnchor::Pointer).gap(14.0).show(|ui| {
            ui.set_max_width(480.0);
            ui.label(RichText::new(&node.address).font(Theme::bold(Theme::FONT)));
            for (name, text) in rows.iter().filter(|r| !r.1.is_empty()) {
                ui.label(format!("{name}: {text}"));
            }
        });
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

/// What the graph shows, how it is used and what its colours mean. `more` are colours of its own.
pub fn about(ui: &mut Ui, layout: Layout, look: &NodeLook, use_it: &str, more: &[(&str, Rgb)]) {
    let first = match layout {
        Layout::Crawl => "Every page is under the page the crawl first found it on. Pages that no link led to aren't in the graph.",
        Layout::Directory => "Every page is under its folder, as in the addresses of the site. A folder that is no page of its own has nothing but its name.",
    };
    explain(ui, &[("", first), ("", use_it)]);
    let limit = tr_args(
        "A graph has at most {0} nodes and {1} levels. While it is open, a node with more under it than there is room for has the colour of the text: focus on it to see the rest.",
        &[&MOST.to_string(), &LEVELS.to_string()],
    );
    ui.add(egui::Label::new(limit).wrap());
    explain(ui, &[("", "With the keyboard, the arrows go from node to node, Enter opens or closes one and Shift+Enter starts the graph at it.")]);
    ui.add_space(8.0);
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
    key.extend(more);
    for (name, colour) in key {
        ui.horizontal(|ui| {
            let square = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover()).0;
            ui.painter().circle_filled(square.center(), 5.0, crate::picture::colour(colour));
            ui.label(tr(name));
        });
    }
}

/// The row of what is written beside a node.
pub fn label_line(ui: &mut Ui, look: &mut NodeLook, usual: &NodeLook) {
    line(ui, ("Node Label", ""), &mut look.label, &usual.label, true, |ui, v| combo(ui, "node_label", v, &Label::ALL, Label::label, 160.0));
}

pub fn open_line(ui: &mut Ui, look: &mut NodeLook, usual: &NodeLook) {
    line(ui, ("Open Levels", "How many levels are open when the graph is drawn."), &mut look.open_levels, &usual.open_levels, true, |ui, v| {
        spin(ui, v, OPEN_LEVELS);
    });
}

pub fn text_lines(ui: &mut Ui, look: &mut NodeLook, usual: &NodeLook) {
    line(ui, ("Text Size", ""), &mut look.text_size, &usual.text_size, true, |ui, v| {
        spin(ui, v, TEXT_SIZE);
    });
    line(ui, ("Levels with Text", ""), &mut look.text_levels, &usual.text_levels, true, |ui, v| {
        spin(ui, v, TEXT_LEVELS);
    });
}

/// Which pages there are and which stand out; `bad` is why the pattern can't be used.
pub fn page_lines(ui: &mut Ui, look: &mut NodeLook, d: &NodeLook, bad: Option<&str>) {
    line(ui, ("Non-Indexable Pages", "Off leaves them out of the graph."), &mut look.non_indexable, &d.non_indexable, true, check);
    line(ui, ("Highlight", "A regular expression. The URLs it matches have a colour of their own."), &mut look.highlight, &d.highlight, true, |ui, v| {
        let field = ui.add(egui::TextEdit::singleline(v).desired_width(160.0));
        if let Some(why) = bad {
            ui.painter().rect_stroke(field.rect, 3.0, egui::Stroke::new(1.0, Theme::c().danger), egui::StrokeKind::Outside);
            field.on_hover_text(why);
        }
    });
}

pub fn colour_lines(ui: &mut Ui, look: &mut NodeLook, d: &NodeLook) {
    line(ui, ("Colour by", ""), &mut look.tint, &d.tint, true, |ui, v| combo(ui, "node_tint", v, &Tint::ALL, Tint::label, 160.0));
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
pub(crate) mod tests {
    use super::*;
    use crawlcraft_engine::graphs::Page;

    /// A tree from the number of children of each node, level by level.
    pub(crate) fn tree(children: &[usize]) -> Graph {
        let mut nodes: Vec<Node> = Vec::new();
        let mut next = 1;
        for (i, n) in children.iter().enumerate() {
            let parent = nodes.iter().position(|p| p.children.contains(&i));
            let depth = parent.map_or(0, |p| nodes[p].depth + 1);
            let page = Some(Page { status_code: 200, indexable: true, ..Page::default() });
            nodes.push(Node {
                address: format!("https://a.test/{i}?a&b"),
                name: format!("n{i}"),
                depth,
                parent,
                children: next..next + n,
                truncated: false,
                page,
            });
            next += n;
        }
        Graph { nodes }
    }

    #[test]
    fn a_page_has_the_first_colour_that_applies() {
        let mut g = tree(&[2, 0, 0]);
        g.nodes[1].page = Some(Page { status_code: 404, segment: Some(0), ..Page::default() });
        let of = |tint, open: &[bool], marked: &[usize], i: usize| {
            let look = NodeLook { tint, ..NodeLook::default() };
            let highlighted = marked.iter().copied().collect();
            Nodes { graph: &g, look: &look, open, highlighted: &highlighted, segments: &[[1, 2, 3]], found: None }.colour(i, &g.nodes[i])
        };
        let (d, open) = (NodeLook::default(), [true; 3]);
        assert_eq!(of(Tint::Indexability, &open, &[], 1), colour(d.non_indexable_node));
        assert_eq!(of(Tint::Response, &open, &[], 1), colour(d.responses[3]));
        assert_eq!(of(Tint::Segment, &open, &[], 1), colour([1, 2, 3]));
        assert_eq!(of(Tint::Segment, &open, &[], 2), colour(d.node), "in no segment");
        assert_eq!(of(Tint::Response, &open, &[1], 1), colour(d.highlighted));
        assert_eq!(of(Tint::Response, &[false; 3], &[], 0), colour(d.collapsed));
    }

    #[test]
    fn a_new_place_to_begin_drops_those_gone_back_from() {
        let mut p = PageGraph::new(Layout::Crawl, None);
        for url in ["a", "b"] {
            p.go(Some(url.into()));
        }
        p.at = 1;
        p.go(Some("c".into()));
        assert_eq!(p.visited, [None, Some("a".into()), Some("c".into())]);
        p.forget();
        assert_eq!((p.visited.len(), p.at), (1, 0));
    }

    #[test]
    fn the_node_above_several_sites_begins_with_the_whole_crawl() {
        let mut p = PageGraph::new(Layout::Directory, None);
        let mut g = tree(&[1, 0]);
        g.nodes[0].address = ALL_SITES.into();
        p.drawn = Some(Ok(g));
        for node in [1, 0] {
            p.focus(node, &mut Asked::default());
        }
        assert_eq!(p.visited, [None, Some("https://a.test/1?a&b".into()), None]);
    }

    #[test]
    fn the_arrows_go_from_node_to_node() {
        use egui::Key as K;
        let mut p = PageGraph::new(Layout::Crawl, None);
        p.drawn = Some(Ok(tree(&[2, 1, 0, 0])));
        p.open = vec![false; 4];
        let mut go = |key| {
            let to = p.beside(p.marked().unwrap_or(0), key);
            p.picked = to.or(p.picked);
            to
        };
        let ways = [K::ArrowDown, K::ArrowLeft, K::ArrowDown, K::ArrowRight, K::ArrowUp, K::ArrowDown, K::ArrowDown, K::ArrowRight, K::ArrowUp];
        assert_eq!(ways.map(&mut go), [Some(0), None, None, Some(1), None, Some(2), None, None, Some(1)]);
        assert_eq!([K::ArrowRight, K::ArrowLeft, K::Home].map(go), [Some(3), Some(1), Some(0)]);
        assert_eq!(p.open, [true, true, false, false], "only what was gone into is opened");
        p.picked = Some(3);
        p.toggle(1);
        assert_eq!(p.picked, Some(1), "what is closed takes the keyboard from the node in it");
        p.toggle(2);
        assert_eq!(p.picked, Some(1));
        p.find.text = "/3".into();
        p.search();
        assert_eq!((p.step(false), p.marked()), (Some(3), Some(3)));
        p.toggle(2);
        assert_eq!(p.marked(), Some(3), "it isn't in what was closed");
        p.toggle(1);
        assert_eq!(p.marked(), Some(1), "nor does it stay at what was found");
    }

    #[test]
    fn a_node_is_as_large_as_its_part_of_the_greatest_value() {
        assert_eq!(shares_of(&[Some(5.0), None, Some(10.0), Some(-1.0)]), [Some(0.5), None, Some(1.0), Some(0.0)]);
        assert_eq!(shares_of(&[Some(0.0), None]), [Some(0.0), None]);
        let (g, mut shell) = (tree(&[1, 1, 0]), Shell::default());
        assert_eq!(Measure::Depth.shares(&mut shell, &g), [Some(1.0), Some(0.5), Some(0.0)]);
        assert!(Measure::None.shares(&mut shell, &g).iter().all(|s| *s == Some(1.0)));
        assert!(Measure::ALL.into_iter().skip(2).all(|m| m.column().is_some() && m.shares(&mut shell, &g) == [None; 3]));
    }
}
