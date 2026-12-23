//! What the tree graphs draw: the nodes that are open, laid out side by side level by level.

use std::collections::HashSet;

use crawlcraft_engine::graphs::{Graph, Node};
use egui::{Align2, Color32, Pos2, Rect, Vec2, vec2};
use serde::{Deserialize, Serialize};

use crate::picture::{Picture, Rgb, Shape, View, colour};
use crate::theme::Theme;

/// Which way the tree grows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Orientation {
    #[default]
    LeftToRight,
    RightToLeft,
    TopToBottom,
    BottomToTop,
}

impl Orientation {
    pub const ALL: [Orientation; 4] = [Orientation::LeftToRight, Orientation::RightToLeft, Orientation::TopToBottom, Orientation::BottomToTop];

    pub fn label(self) -> &'static str {
        match self {
            Orientation::LeftToRight => "Left to Right",
            Orientation::RightToLeft => "Right to Left",
            Orientation::TopToBottom => "Top to Bottom",
            Orientation::BottomToTop => "Bottom to Top",
        }
    }

    /// The direction from one level to the next.
    fn way(self) -> Vec2 {
        match self {
            Orientation::LeftToRight => vec2(1.0, 0.0),
            Orientation::RightToLeft => vec2(-1.0, 0.0),
            Orientation::TopToBottom => vec2(0.0, 1.0),
            Orientation::BottomToTop => vec2(0.0, -1.0),
        }
    }

    /// Where a node is, from its place among the others of its level and how far down that is.
    fn place(self, across: f32, down: f32) -> Pos2 {
        let way = self.way();
        (way * down + if way.x == 0.0 { vec2(across, 0.0) } else { vec2(0.0, across) }).to_pos2()
    }

    /// Where the first node is at the start, in a room of this size, with `before` in front of it for its text.
    pub fn start(self, size: Vec2, before: f32) -> Vec2 {
        const EDGE: f32 = 100.0;
        size / 2.0 - self.way() * (size / 2.0 - vec2(before.clamp(EDGE, EDGE.max(size.x / 2.0)), EDGE))
    }
}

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

    fn of(self, node: &Node) -> &str {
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

/// The settings of a tree graph.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TreeLook {
    pub label: Label,
    pub orientation: Orientation,
    pub level_spacing: f32,
    pub node_spacing: f32,
    /// How many levels have text.
    pub text_levels: usize,
    /// In degrees.
    pub text_angle: i32,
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

pub const LEVEL_SPACING: std::ops::RangeInclusive<f32> = 10.0..=500.0;
pub const NODE_SPACING: std::ops::RangeInclusive<f32> = 9.0..=500.0;
pub const TEXT_SIZE: std::ops::RangeInclusive<f32> = 1.0..=50.0;
pub const TEXT_LEVELS: std::ops::RangeInclusive<usize> = 0..=500;
pub const TEXT_ANGLE: std::ops::RangeInclusive<i32> = -90..=90;
pub const OPEN_LEVELS: std::ops::RangeInclusive<usize> = 0..=crawlcraft_engine::graphs::LEVELS;

impl Default for TreeLook {
    fn default() -> Self {
        TreeLook {
            label: Label::default(),
            orientation: Orientation::default(),
            level_spacing: 200.0,
            node_spacing: 15.0,
            text_levels: 10,
            text_angle: 0,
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

impl TreeLook {
    /// A settings file may say anything.
    pub fn in_range(self) -> TreeLook {
        let d = TreeLook::default();
        let real = |v: f32, usual: f32, range: std::ops::RangeInclusive<f32>| if v.is_finite() { v.clamp(*range.start(), *range.end()) } else { usual };
        TreeLook {
            level_spacing: real(self.level_spacing, d.level_spacing, LEVEL_SPACING),
            node_spacing: real(self.node_spacing, d.node_spacing, NODE_SPACING),
            text_size: real(self.text_size, d.text_size, TEXT_SIZE),
            text_levels: self.text_levels.min(*TEXT_LEVELS.end()),
            text_angle: self.text_angle.clamp(*TEXT_ANGLE.start(), *TEXT_ANGLE.end()),
            open_levels: self.open_levels.min(*OPEN_LEVELS.end()),
            ..self
        }
    }

    /// About how wide a node's text is, with the room around it.
    pub fn text_room(&self, node: &Node) -> f32 {
        self.label.of(node).chars().count() as f32 * self.text_size * 0.6 + 2.0 * TEXT_AT
    }

    pub fn background(&self) -> Color32 {
        self.background.map_or(Theme::c().surface, colour)
    }

    pub fn text(&self) -> Color32 {
        self.text.map_or(Theme::c().text, colour)
    }
}

/// Where each node is among the others of its level, in steps of the node spacing; `None` for one
/// under a closed node.
pub fn lay_out(graph: &Graph, open: &[bool]) -> Vec<Option<f32>> {
    let nodes = &graph.nodes;
    let is_open = |i: usize| open.get(i).copied().unwrap_or(false);
    let mut there = vec![false; nodes.len()];
    for (i, n) in nodes.iter().enumerate() {
        let shown = n.parent.is_none_or(|p| is_open(p) && there.get(p).copied().unwrap_or(false));
        if let Some(t) = there.get_mut(i) {
            *t = shown;
        }
    }
    // From the last level up: how far each node is from the middle of its siblings, and how wide what
    // is under it is, level by level.
    let mut off = vec![0.0_f32; nodes.len()];
    let mut wide: Vec<Vec<(f32, f32)>> = vec![Vec::new(); nodes.len()];
    for (i, n) in nodes.iter().enumerate().rev().filter(|(i, _)| there.get(*i) == Some(&true)) {
        let children = if is_open(i) { n.children.clone() } else { 0..0 };
        let mut all: Vec<(f32, f32)> = Vec::new();
        for c in children.clone() {
            let own = wide.get_mut(c).map(std::mem::take).unwrap_or_default();
            // Siblings are a step apart, others two.
            let between = all.iter().zip(&own).map(|(before, after)| before.1 - after.0);
            let shift = between.enumerate().map(|(level, d)| d + if level == 0 { 1.0 } else { 2.0 }).reduce(f32::max).unwrap_or(0.0);
            if let Some(o) = off.get_mut(c) {
                *o = shift;
            }
            for (level, (least, most)) in own.into_iter().enumerate() {
                match all.get_mut(level) {
                    Some(a) => *a = (a.0.min(least + shift), a.1.max(most + shift)),
                    None => all.push((least + shift, most + shift)),
                }
            }
        }
        let last = children.clone().last().and_then(|c| off.get(c)).copied().unwrap_or(0.0);
        children.filter_map(|c| off.get_mut(c).map(|o| *o -= last / 2.0)).for_each(drop);
        if let Some(w) = wide.get_mut(i) {
            *w = std::iter::once((0.0, 0.0)).chain(all.into_iter().map(|(least, most)| (least - last / 2.0, most - last / 2.0))).collect();
        }
    }
    let mut out: Vec<Option<f32>> = Vec::with_capacity(nodes.len());
    for (i, n) in nodes.iter().enumerate() {
        let above = n.parent.map_or(Some(0.0), |p| out.get(p).copied().flatten());
        out.push(above.filter(|_| there.get(i) == Some(&true)).map(|a| a + off.get(i).copied().unwrap_or(0.0)));
    }
    out
}

pub struct TreeChart<'a> {
    pub graph: &'a Graph,
    pub look: &'a TreeLook,
    pub open: &'a [bool],
    /// What [`lay_out`] gave.
    pub across: &'a [Option<f32>],
    pub highlighted: &'a HashSet<usize>,
    /// The segments' colours.
    pub segments: &'a [Rgb],
    /// The node found, drawn large.
    pub found: Option<usize>,
}

const DOT: f32 = 4.5;
/// How far a node's text is from its middle.
const TEXT_AT: f32 = 10.0;
/// Text drawn smaller than this can't be read, and larger isn't needed.
const READABLE: std::ops::RangeInclusive<f32> = 4.0..=64.0;
const FOUND: Color32 = Color32::from_rgb(0xfe, 0xfe, 0x51);

impl TreeChart<'_> {
    /// Where a node is, when it shows.
    pub fn place(&self, i: usize) -> Option<Pos2> {
        let (across, node) = (self.across.get(i).copied().flatten()?, self.graph.nodes.get(i)?);
        Some(self.look.orientation.place(across * self.look.node_spacing, node.depth as f32 * self.look.level_spacing))
    }

    pub fn is_open(&self, i: usize) -> bool {
        self.open.get(i) == Some(&true)
    }

    fn colour(&self, i: usize, node: &Node) -> Color32 {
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

    /// The shapes to draw in a room of this size.
    pub fn shapes(&self, size: Vec2, view: &View) -> Vec<Shape> {
        let room = Rect::from_min_size(Pos2::ZERO, size);
        let places: Vec<Option<Pos2>> = (0..self.graph.nodes.len()).map(|i| self.place(i).map(|p| view.apply(p))).collect();
        let at = |i: usize| places.get(i).copied().flatten();
        let (way, link) = (self.look.orientation.way(), colour(self.look.link));
        let mut shapes = Vec::new();
        for (i, n) in self.graph.nodes.iter().enumerate() {
            let (Some(from), Some(to)) = (at(i), n.parent.and_then(at)) else { continue };
            if room.intersects(Rect::from_two_pos(from, to)) {
                let half = way * ((to - from).dot(way) / 2.0);
                shapes.push(Shape::Curve { from, bend: [from + half, to - half], to, colour: link });
            }
        }
        let radius = DOT * view.scale;
        let text = self.look.text_size * view.scale;
        let found = self.found.into_iter();
        // The one found is on top of the others.
        for (i, n) in (0..self.graph.nodes.len()).filter(|i| self.found != Some(*i)).chain(found).filter_map(|i| Some((i, self.graph.nodes.get(i)?))) {
            let Some(at) = at(i) else { continue };
            let (radius, colour) = if self.found == Some(i) { ((radius * 3.0).min(30.0).max(radius), FOUND) } else { (radius, self.colour(i, n)) };
            if room.expand(radius).contains(at) {
                shapes.push(Shape::Dot { at, radius, colour, point: i });
            }
            let written = self.look.label.of(n);
            if n.depth < self.look.text_levels && !written.is_empty() && text >= *READABLE.start() {
                let text = self.text(at, view.scale, !n.children.is_empty(), written);
                if room.expand(written.chars().count() as f32 * self.look.text_size * view.scale).contains(at) {
                    shapes.push(text);
                }
            }
        }
        shapes
    }

    /// A node's text: before one with others under it, after one without.
    fn text(&self, at: Pos2, scale: f32, before: bool, text: &str) -> Shape {
        let side = self.look.orientation.way() * if before { -1.0 } else { 1.0 };
        let align = match (side.x, side.y) {
            (x, _) if x > 0.0 => Align2::LEFT_CENTER,
            (x, _) if x < 0.0 => Align2::RIGHT_CENTER,
            _ => Align2::CENTER_CENTER,
        };
        let turn = (self.look.text_angle as f32).to_radians();
        // Half points are fine enough, and don't have the letters made anew for every step of the wheel.
        let size = ((self.look.text_size * scale * 2.0).round() / 2.0).min(*READABLE.end());
        let at = at + egui::emath::Rot2::from_angle(turn) * (side * TEXT_AT * scale);
        Shape::Text { at, align, size, colour: self.look.text(), text: text.to_string(), turn, behind: Some(self.look.background()) }
    }

    /// The whole tree as a picture or, with it, a web page.
    pub fn saved(&self, title: &str, picture: bool) -> String {
        let places = (0..self.graph.nodes.len()).filter_map(|i| self.place(i));
        let shown = self.graph.nodes.iter().enumerate().filter(|(i, _)| self.across.get(*i).is_some_and(Option::is_some));
        // Room for the text of the outermost nodes.
        let room = shown.map(|(_, n)| self.look.text_room(n)).fold(0.0, f32::max).min(600.0);
        let whole = places.fold(Rect::NOTHING, |r, p| r.union(Rect::from_min_max(p, p))).expand(room);
        let shapes = self.shapes(whole.size(), &View { scale: 1.0, shift: -whole.min.to_vec2() });
        let about = |i: usize| self.graph.nodes.get(i).map(|n| n.address.clone()).unwrap_or_default();
        let clip = Rect::from_min_size(Pos2::ZERO, whole.size());
        let saved = Picture { size: whole.size(), background: self.look.background(), clip, inside: &shapes, around: &[], about: &about };
        if picture { saved.svg() } else { saved.html(title) }
    }

    /// The node at `at` in the room, if there is one within reach.
    pub fn near(&self, at: Pos2, view: &View) -> Option<usize> {
        let reach = (DOT * view.scale).max(6.0);
        let far = |i: usize| Some((i, view.apply(self.place(i)?).distance(at)));
        (0..self.graph.nodes.len()).filter_map(far).filter(|n| n.1 <= reach).min_by(|a, b| a.1.total_cmp(&b.1)).map(|n| n.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crawlcraft_engine::graphs::Page;
    use egui::pos2;

    /// A tree from the number of children of each node, level by level.
    fn tree(children: &[usize]) -> Graph {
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

    fn chart<'a>(graph: &'a Graph, look: &'a TreeLook, open: &'a [bool], across: &'a [Option<f32>], marked: &'a HashSet<usize>) -> TreeChart<'a> {
        TreeChart { graph, look, open, across, highlighted: marked, segments: &[[1, 2, 3]], found: None }
    }

    #[test]
    fn nodes_of_a_level_keep_apart_and_a_parent_is_in_the_middle() {
        let g = tree(&[3, 2, 0, 3, 0, 1, 0, 0, 0, 0]);
        let across = lay_out(&g, &[true; 10]);
        let at = |i: usize| across[i].expect("shown");
        for (a, n) in g.nodes.iter().enumerate() {
            for (b, m) in g.nodes.iter().enumerate().skip(a + 1).filter(|(_, m)| m.depth == n.depth) {
                let least = if n.parent == m.parent { 1.0 } else { 2.0 };
                assert!(at(b) - at(a) >= least - 0.001, "{a} and {b}: {across:?}");
            }
            if let (Some(first), Some(last)) = (n.children.clone().next(), n.children.clone().last()) {
                assert!((at(a) - (at(first) + at(last)) / 2.0).abs() < 0.001);
            }
        }
        let mut open = [true; 10];
        open[1] = false;
        let folded = lay_out(&g, &open);
        assert_eq!(folded.iter().filter(|p| p.is_none()).count(), 3, "what is under a closed node goes");
    }

    #[test]
    fn the_tree_grows_the_way_it_is_told() {
        let (g, none) = (tree(&[1, 0]), HashSet::new());
        let across = lay_out(&g, &[true; 2]);
        for (orientation, way) in Orientation::ALL.into_iter().zip([vec2(1.0, 0.0), vec2(-1.0, 0.0), vec2(0.0, 1.0), vec2(0.0, -1.0)]) {
            let look = TreeLook { orientation, ..TreeLook::default() };
            let c = chart(&g, &look, &[true; 2], &across, &none);
            assert_eq!(c.place(1).unwrap() - c.place(0).unwrap(), way * look.level_spacing);
            let start = orientation.start(vec2(1000.0, 600.0), 0.0);
            assert!((start - vec2(500.0, 300.0)).dot(way) < 0.0, "there is room where it grows");
        }
    }

    #[test]
    fn a_page_has_the_first_colour_that_applies() {
        let mut g = tree(&[2, 0, 0]);
        g.nodes[1].page = Some(Page { status_code: 404, segment: Some(0), ..Page::default() });
        let across = lay_out(&g, &[true; 3]);
        let of = |tint, open: &[bool], marked: &[usize], i: usize| {
            let look = TreeLook { tint, ..TreeLook::default() };
            chart(&g, &look, open, &across, &marked.iter().copied().collect()).colour(i, &g.nodes[i])
        };
        let (d, open) = (TreeLook::default(), [true; 3]);
        assert_eq!(of(Tint::Indexability, &open, &[], 1), colour(d.non_indexable_node));
        assert_eq!(of(Tint::Response, &open, &[], 1), colour(d.responses[3]));
        assert_eq!(of(Tint::Segment, &open, &[], 1), colour([1, 2, 3]));
        assert_eq!(of(Tint::Segment, &open, &[], 2), colour(d.node), "in no segment");
        assert_eq!(of(Tint::Response, &open, &[1], 1), colour(d.highlighted));
        assert_eq!(of(Tint::Response, &[false; 3], &[], 0), colour(d.collapsed));
    }

    #[test]
    fn the_picture_saved_has_the_whole_tree() {
        let (g, look, none) = (tree(&[2, 1, 0, 0]), TreeLook::default(), HashSet::new());
        let across = lay_out(&g, &[true; 4]);
        let c = chart(&g, &look, &[true; 4], &across, &none);
        let svg = c.saved("Tree", true);
        assert_eq!((svg.matches("<circle").count(), svg.matches("<path").count(), svg.matches("<text").count()), (4, 3, 4));
        assert!(svg.contains("?a&amp;b") && c.saved("A & B", false).contains("A &amp; B"));
        // In a small room only what is seen is drawn, and it is found where it is.
        let view = View { scale: 1.0, shift: vec2(20.0, 50.0) };
        assert!(c.shapes(vec2(60.0, 100.0), &view).iter().filter(|s| matches!(s, Shape::Dot { .. })).count() < 4);
        assert_eq!((c.near(pos2(22.0, 50.0), &view), c.near(pos2(60.0, 50.0), &view)), (Some(0), None));
    }

    #[test]
    fn settings_from_a_file_are_kept_in_range() {
        let odd = TreeLook { level_spacing: f32::NAN, node_spacing: 0.0, text_angle: 900, open_levels: 9999, ..TreeLook::default() }.in_range();
        assert_eq!((odd.level_spacing, odd.node_spacing, odd.text_angle, odd.open_levels), (200.0, 9.0, 90, 100));
        assert_eq!(TreeLook::default().in_range(), TreeLook::default());
    }
}
