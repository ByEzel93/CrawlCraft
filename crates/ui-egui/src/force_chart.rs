//! What the force-directed diagrams draw: the nodes where the forces put them, seen flat or in space.

use std::collections::{HashMap, HashSet};
use std::ops::RangeInclusive;

use egui::{Align2, Color32, Pos2, Rect, Vec2, vec2};
use serde::{Deserialize, Serialize};

use crate::cluster_chart::Links;
use crate::forces::{Forces, Place, Rules};
use crate::page_graph::{FOUND, Measure, NodeLook, Nodes, READABLE, Tint, found_radius, text_size};
use crate::picture::{Picture, Rgb, Shape, View, colour};
use crate::visualisations::real;

/// The settings of a force-directed diagram.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ForceLook {
    pub nodes: NodeLook,
    /// What makes a node large and its colour strong.
    pub measure: Measure,
    /// How far apart linked nodes want to be.
    pub length: f32,
    pub push: f32,
    /// The part of a node's size that others keep away from.
    pub room: f32,
    /// How large the largest node is, or in space the smallest.
    pub size: f32,
    /// The colour of a page whose links are shown.
    pub focused: Rgb,
    pub inlinks: Rgb,
    pub outlinks: Rgb,
    /// Of the lines, and how wide they are.
    pub opacity: f32,
    pub width: f32,
}

pub const LENGTH: RangeInclusive<f32> = 1.0..=200.0;
pub const PUSH: RangeInclusive<f32> = 0.0..=1000.0;
pub const ROOM: RangeInclusive<f32> = 0.0..=1.0;
pub const OPACITY: RangeInclusive<f32> = 0.0..=1.0;
pub const WIDTH: RangeInclusive<f32> = 0.1..=10.0;

pub fn sizes(space: bool) -> RangeInclusive<f32> {
    if space { 1.0..=6.0 } else { 5.0..=50.0 }
}

impl Default for ForceLook {
    fn default() -> Self {
        ForceLook::usual(false)
    }
}

impl ForceLook {
    /// The settings nobody changed, of a flat diagram or of one in space.
    pub fn usual(space: bool) -> ForceLook {
        let nodes = NodeLook { text_size: 10.0, text_levels: 2, open_levels: 100, link: [0x80, 0x80, 0x80], ..NodeLook::default() };
        let flat = ForceLook {
            nodes: nodes.clone(),
            measure: Measure::Depth,
            length: 60.0,
            push: 120.0,
            room: 0.0,
            size: 20.0,
            focused: [0x80, 0x4d, 0x80],
            inlinks: [0xab, 0xb7, 0xd8],
            outlinks: [0xff, 0x8d, 0x8d],
            opacity: 1.0,
            width: 1.0,
        };
        if !space {
            return flat;
        }
        let nodes = NodeLook { text_levels: 0, link: [0xff; 3], highlighted: [0xfe, 0xfe, 0], background: Some([0x2f; 3]), text: Some([0xff; 3]), ..nodes };
        ForceLook { nodes, length: 30.0, push: 30.0, size: 4.0, inlinks: [0x0b, 0xb7, 0xd8], opacity: 0.7, ..flat }
    }

    /// A settings file may say anything.
    pub fn in_range(self, space: bool) -> ForceLook {
        let d = ForceLook::usual(space);
        ForceLook {
            nodes: self.nodes.in_range(&d.nodes),
            length: real(self.length, d.length, LENGTH),
            push: real(self.push, d.push, PUSH),
            room: real(self.room, d.room, ROOM),
            size: real(self.size, d.size, sizes(space)),
            opacity: real(self.opacity, d.opacity, OPACITY),
            width: real(self.width, d.width, WIDTH),
            ..self
        }
    }

    pub fn rules(&self, space: bool) -> Rules {
        Rules { flat: !space, length: self.length, push: self.push, pull: if space { 0.02 } else { 0.1 } }
    }

    /// How large a node is, by its share of the greatest value.
    pub fn radius(&self, share: Option<f32>, space: bool) -> f32 {
        let share = share.unwrap_or(0.0);
        // In space a node's volume says it, so its size grows slower.
        if space { self.size * egui::lerp(1.0..=40.0, share).cbrt() } else { egui::lerp(5.0_f32.min(self.size)..=self.size, share) }
    }
}

/// From where a diagram in space is seen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub yaw: f32,
    pub pitch: f32,
    /// How far it is from what it looks at.
    pub far: f32,
    pub centre: Place,
}

impl Default for Camera {
    fn default() -> Self {
        Camera { yaw: 0.6, pitch: 0.4, far: 600.0, centre: [0.0; 3] }
    }
}

impl Camera {
    /// How much larger than the room's height things look at a distance of one.
    const LENS: f32 = 1.2;
    const NEAREST: f32 = 1.0;

    /// The directions to the right, down and away.
    fn ways(&self) -> [Place; 3] {
        let ((sy, cy), (sp, cp)) = (self.yaw.sin_cos(), self.pitch.sin_cos());
        [[cy, 0.0, -sy], [sy * sp, cp, cy * sp], [sy * cp, -sp, cy * cp]]
    }

    fn see(&self, p: Place, room: Vec2) -> Option<(Pos2, f32)> {
        let d = [p[0] - self.centre[0], p[1] - self.centre[1], p[2] - self.centre[2]];
        let [x, y, z] = self.ways().map(|w| w[0] * d[0] + w[1] * d[1] + w[2] * d[2]);
        let away = z + self.far;
        let scale = Self::LENS * room.y / away;
        (away > Self::NEAREST).then(|| ((room / 2.0 + vec2(x, y) * scale).to_pos2(), scale))
    }

    pub fn turn(&mut self, by: Vec2) {
        const SPEED: f32 = 0.006;
        self.yaw -= by.x * SPEED;
        self.pitch = (self.pitch + by.y * SPEED).clamp(-1.5, 1.5);
    }

    pub fn zoom(&mut self, by: f32) {
        self.far = (self.far / by).clamp(5.0, 200_000.0);
    }
}

/// How a diagram is looked at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Eye {
    Flat(View),
    Space(Camera),
}

impl Eye {
    /// Where in the room a place is seen, and how many times enlarged.
    pub fn see(&self, p: Place, room: Vec2) -> Option<(Pos2, f32)> {
        match self {
            Eye::Flat(view) => Some((view.apply(Pos2::new(p[0], p[1])), view.scale)),
            Eye::Space(camera) => camera.see(p, room),
        }
    }

    /// A way in the room, as one in the diagram where it is enlarged `scale` times.
    pub fn way(&self, by: Vec2, scale: f32) -> Place {
        let by = by / scale.max(f32::MIN_POSITIVE);
        match self {
            Eye::Flat(_) => [by.x, by.y, 0.0],
            Eye::Space(camera) => {
                let [right, down, _] = camera.ways();
                [0, 1, 2].map(|i| right.get(i).unwrap_or(&0.0) * by.x + down.get(i).unwrap_or(&0.0) * by.y)
            }
        }
    }

    /// Looks at all of these places. A few nodes aren't enlarged.
    pub fn fit(&mut self, places: impl Iterator<Item = Place> + Clone, room: Vec2) {
        const EDGE: f32 = 40.0;
        const EDGE_IN_SPACE: f32 = 15.0;
        let far = |a: Place, b: Place| ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt();
        match self {
            Eye::Flat(view) => {
                let all = places.fold(Rect::NOTHING, |r, p| r.union(Rect::from_min_max(Pos2::new(p[0], p[1]), Pos2::new(p[0], p[1])))).expand(EDGE);
                if all.is_finite() {
                    view.scale = (room / all.size()).min_elem().clamp(0.01, 1.0);
                    view.shift = room / 2.0 - all.center().to_vec2() * view.scale;
                }
            }
            Eye::Space(camera) => {
                let many = places.clone().count().max(1) as f32;
                let sum = places.clone().fold([0.0; 3], |a: Place, p| [a[0] + p[0], a[1] + p[1], a[2] + p[2]]);
                camera.centre = sum.map(|v| v / many);
                let reach = places.map(|p| far(p, camera.centre)).fold(0.0, f32::max) + EDGE_IN_SPACE;
                camera.far = reach * (0.3 + 2.0 * Camera::LENS * room.y / room.min_elem().max(1.0));
            }
        }
    }

    pub fn space(&self) -> bool {
        matches!(self, Eye::Space(_))
    }
}

pub struct ForceChart<'a> {
    pub nodes: Nodes<'a>,
    pub look: &'a ForceLook,
    pub forces: &'a Forces,
    /// Each node's part of the greatest value of the measure.
    pub shares: &'a [Option<f32>],
    /// The nodes whose links are shown.
    pub lines: &'a HashMap<usize, Links>,
    pub eye: Eye,
}

/// A node as it is seen.
#[derive(Clone, Copy)]
struct Seen {
    node: usize,
    at: Pos2,
    radius: f32,
    scale: f32,
}

impl ForceChart<'_> {
    /// The nodes whose links are shown, and those at the other ends.
    fn touched(&self) -> HashSet<usize> {
        let ends = |l: &Links| l.inlinks.iter().chain(&l.outlinks).flatten().copied().collect::<Vec<_>>();
        self.lines.iter().flat_map(|(from, links)| std::iter::once(*from).chain(ends(links))).collect()
    }

    fn seen(&self, node: usize, room: Vec2) -> Option<Seen> {
        let (at, scale) = self.eye.see(self.forces.place(node)?, room)?;
        let share = if self.lines.contains_key(&node) { Some(1.0) } else { self.shares.get(node).copied().flatten() };
        Some(Seen { node, at, radius: self.look.radius(share, self.eye.space()) * scale, scale })
    }

    fn colour(&self, i: usize, touched: &HashSet<usize>) -> Color32 {
        let Some(node) = self.nodes.graph.nodes.get(i) else { return Color32::TRANSPARENT };
        let back = self.look.nodes.background();
        let own = if self.lines.contains_key(&i) { colour(self.look.focused) } else { self.nodes.colour(i, node) };
        if !touched.is_empty() && !touched.contains(&i) {
            // The others stay behind those that are linked.
            let grey = Color32::from_gray((own.intensity() * 255.0) as u8);
            return back.lerp_to_gamma(grey, 0.25);
        }
        // Response codes and segments are told apart by their colours, so those stay whole.
        let whole = self.look.nodes.tint != Tint::Indexability || self.nodes.highlighted.contains(&i) || self.lines.contains_key(&i);
        let strength = if whole { 1.0 } else { self.shares.get(i).copied().flatten().unwrap_or(0.0) };
        let least = if self.eye.space() { 0.5 } else { 0.3 };
        back.lerp_to_gamma(own, egui::lerp(least..=1.0, strength))
    }

    /// The shapes to draw in a room of this size.
    pub fn shapes(&self, room: Vec2) -> Vec<Shape> {
        let inside = Rect::from_min_size(Pos2::ZERO, room);
        let touched = self.touched();
        let mut shapes = Vec::new();
        let mut line = |from: usize, to: usize, c: Rgb, times: f32| {
            let see = |i: usize| self.eye.see(self.forces.place(i)?, room);
            if let (Some((from, _)), Some((to, _))) = (see(from), see(to))
                && inside.intersects(Rect::from_two_pos(from, to).expand(1.0))
            {
                shapes.push(Shape::Line { from, to, colour: colour(c).gamma_multiply(self.look.opacity), width: self.look.width * times });
            }
        };
        for (i, n) in self.nodes.graph.nodes.iter().enumerate() {
            if let Some(p) = n.parent {
                line(p, i, self.look.nodes.link, 1.0);
            }
        }
        for (&from, links) in self.lines {
            links.outlinks.iter().flatten().for_each(|&to| line(from, to, self.look.outlinks, 2.0));
            links.inlinks.iter().flatten().for_each(|&to| line(from, to, self.look.inlinks, 2.0));
        }
        let mut seen: Vec<Seen> = self.forces.moving().iter().filter_map(|&i| self.seen(i, room)).filter(|s| inside.expand(s.radius).contains(s.at)).collect();
        if self.eye.space() {
            seen.sort_by(|a, b| a.scale.total_cmp(&b.scale));
        } else {
            seen.sort_by_key(|s| touched.contains(&s.node));
        }
        for s in seen.iter().filter(|s| self.nodes.found != Some(s.node)) {
            shapes.push(Shape::Dot { at: s.at, radius: s.radius, colour: self.colour(s.node, &touched), point: s.node, round: self.eye.space() });
        }
        if let Some(s) = self.nodes.found.and_then(|i| self.seen(i, room)) {
            shapes.push(Shape::Dot { at: s.at, radius: found_radius(s.radius), colour: FOUND, point: s.node, round: self.eye.space() });
        }
        let look = &self.look.nodes;
        for s in &seen {
            let (Some(node), size) = (self.nodes.graph.nodes.get(s.node), look.text_size * s.scale) else { continue };
            let text = look.label.of(node);
            if node.depth < look.text_levels && !text.is_empty() && size >= *READABLE.start() {
                let at = s.at + vec2(s.radius + 3.0, 0.0);
                let (align, size, colour, text) = (Align2::LEFT_CENTER, text_size(size), look.text(), text.to_string());
                shapes.push(Shape::Text { at, align, size, colour, text, turn: 0.0, behind: None });
            }
        }
        shapes
    }

    /// The diagram as a picture or, with it, a web page: all of a flat one, one in space as it is seen.
    pub fn saved(&self, title: &str, room: Vec2, picture: bool) -> String {
        let places = || self.forces.moving().iter().filter_map(|&i| self.forces.place(i));
        let (mut eye, mut size) = (self.eye, room);
        if let Eye::Flat(view) = &mut eye {
            const EDGE: f32 = 100.0;
            let all = places().map(|p| Pos2::new(p[0], p[1])).fold(Rect::NOTHING, |r, p| r.union(Rect::from_min_max(p, p))).expand(EDGE);
            if all.is_finite() {
                (*view, size) = (View { scale: 1.0, shift: -all.min.to_vec2() }, all.size());
            }
        }
        let whole = ForceChart { nodes: Nodes { ..self.nodes }, eye, ..*self };
        let shapes = whole.shapes(size);
        let about = |i: usize| self.nodes.graph.nodes.get(i).map(|n| n.address.clone()).unwrap_or_default();
        let clip = Rect::from_min_size(Pos2::ZERO, size);
        let saved = Picture { size, background: self.look.nodes.background(), clip, inside: &shapes, around: &[], about: &about };
        if picture { saved.svg() } else { saved.html(title) }
    }

    /// The node at `at` in the room, the nearest to the eye if there are more.
    pub fn near(&self, at: Pos2, room: Vec2) -> Option<usize> {
        const REACH: f32 = 6.0;
        let hit = self.forces.moving().iter().filter_map(|&i| self.seen(i, room)).filter(|s| s.at.distance(at) <= s.radius.max(REACH));
        hit.min_by(|a, b| b.scale.total_cmp(&a.scale).then(a.at.distance(at).total_cmp(&b.at.distance(at)))).map(|s| s.node)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::page_graph::tests::tree;
    use crawlcraft_engine::graphs::Graph;
    use egui::pos2;

    const ROOM: Vec2 = vec2(800.0, 600.0);

    /// Calls `then` with the chart of a graph, its first nodes `lines` having links to the next.
    fn with_chart(g: &Graph, look: &ForceLook, mut eye: Eye, lines: &HashMap<usize, Links>, then: impl FnOnce(&ForceChart<'_>)) {
        let mut forces = Forces::new(g, &look.rules(eye.space()));
        forces.show(g, vec![true; g.nodes.len()], |_| false);
        eye.fit(forces.moving().iter().filter_map(|&i| forces.place(i)), ROOM);
        let (open, none) = (vec![true; g.nodes.len()], HashSet::new());
        let shares: Vec<Option<f32>> = g.nodes.iter().map(|n| Some(1.0 / (n.depth + 1) as f32)).collect();
        let nodes = Nodes { graph: g, look: &look.nodes, open: &open, highlighted: &none, segments: &[], found: None };
        then(&ForceChart { nodes, look, forces: &forces, shares: &shares, lines, eye });
    }

    fn dots(shapes: &[Shape]) -> Vec<(usize, f32, Color32)> {
        shapes.iter().filter_map(|s| if let Shape::Dot { radius, colour, point, .. } = s { Some((*point, *radius, *colour)) } else { None }).collect()
    }

    #[test]
    fn all_nodes_are_seen_and_found_where_they_are() {
        let g = tree(&[4, 3, 0, 5, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        for (space, eye) in [(false, Eye::Flat(View::default())), (true, Eye::Space(Camera::default()))] {
            let look = ForceLook::usual(space);
            with_chart(&g, &look, eye, &HashMap::new(), |c| {
                let shapes = c.shapes(ROOM);
                assert_eq!(dots(&shapes).len(), g.nodes.len());
                assert_eq!(shapes.iter().filter(|s| matches!(s, Shape::Line { .. })).count(), g.nodes.len() - 1);
                let (first, at) =
                    shapes.iter().rev().find_map(|s| if let Shape::Dot { at, point, .. } = s { Some((*point, *at)) } else { None }).expect("a dot");
                assert_eq!(c.near(at, ROOM), Some(first));
                assert_eq!(c.near(pos2(-500.0, 0.0), ROOM), None);
                let by_size: HashMap<usize, f32> = dots(&shapes).iter().map(|d| (d.0, d.1)).collect();
                assert!(space || by_size[&0] > by_size[&1] && by_size[&1] > by_size[&5]);
                let svg = c.saved("A & B", ROOM, true);
                assert_eq!((svg.matches("<title>").count(), svg.matches("<line").count()), (13, 12));
            });
        }
    }

    #[test]
    fn pages_that_arent_linked_stay_behind() {
        let g = tree(&[3, 0, 0, 0]);
        let lines = HashMap::from([(1, Links { outlinks: Some(vec![2]), inlinks: None })]);
        let look = ForceLook::usual(false);
        with_chart(&g, &look, Eye::Flat(View::default()), &lines, |c| {
            let shapes = c.shapes(ROOM);
            let of = |node: usize| dots(&shapes).into_iter().find(|d| d.0 == node).expect("a dot").2;
            let grey = |c: Color32| c.r().abs_diff(c.g()) <= 2 && c.g().abs_diff(c.b()) <= 2;
            assert!(grey(of(3)) && !grey(of(2)) && !grey(of(1)));
            assert_eq!(shapes.iter().filter(|s| matches!(s, Shape::Line { .. })).count(), 4);
            assert!(dots(&shapes)[2..].iter().all(|d| d.0 == 1 || d.0 == 2), "the linked ones are on top");
        });
    }

    #[test]
    fn a_way_in_the_room_leads_to_where_it_points() {
        let camera = Camera { yaw: 1.0, pitch: -0.7, far: 300.0, centre: [5.0, 6.0, 7.0] };
        for eye in [Eye::Flat(View { scale: 2.0, shift: vec2(10.0, 20.0) }), Eye::Space(camera)] {
            let p = [15.0, -20.0, 0.0];
            let (at, scale) = eye.see(p, ROOM).expect("in front");
            let way = eye.way(vec2(30.0, -12.0), scale);
            let (moved, _) = eye.see([p[0] + way[0], p[1] + way[1], p[2] + way[2]], ROOM).expect("in front");
            assert!((moved - at - vec2(30.0, -12.0)).length() < 0.01);
        }
        assert_eq!(Eye::Space(Camera { yaw: 0.0, pitch: 0.0, ..camera }).see([5.0, 6.0, -400.0], ROOM), None, "behind the eye");
    }

    #[test]
    fn settings_from_a_file_are_kept_in_range() {
        for space in [false, true] {
            let odd = ForceLook { length: f32::NAN, push: -5.0, size: 900.0, width: 0.0, ..ForceLook::usual(space) }.in_range(space);
            assert_eq!((odd.length, odd.push, odd.size, odd.width), (ForceLook::usual(space).length, 0.0, *sizes(space).end(), 0.1));
            assert_eq!(ForceLook::usual(space).in_range(space), ForceLook::usual(space));
        }
    }
}
