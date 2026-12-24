//! Places nodes by forces: linked nodes pull each other to a set distance, all nodes push each other
//! away, and everything is drawn to the middle. The nodes move less and less until they stand still.

use std::collections::HashMap;
use std::f32::consts::TAU;
use std::ops::Range;
use std::time::Instant;

use crawlcraft_engine::graphs::Graph;

pub type Place = [f32; 3];

/// How strong the forces are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rules {
    /// Nothing leaves the plane.
    pub flat: bool,
    /// How far apart linked nodes want to be.
    pub length: f32,
    /// How hard nodes push each other away.
    pub push: f32,
    /// How hard the middle pulls.
    pub pull: f32,
}

struct Link {
    from: usize,
    to: usize,
    /// How much it gives way, less where many links meet.
    strength: f32,
    /// The part of the way its second end goes.
    share: f32,
    /// Times the usual length.
    long: f32,
}

/// Below this nothing moves any more.
const COLD: f32 = 0.001;
/// How warm it gets when something changes.
const WARM: f32 = 0.5;
/// How warm it stays while a node is held.
const HELD: f32 = 0.3;
/// The part of the heat, and of the speed, that a step takes away.
const COOLING: f32 = 0.023;
const FRICTION: f32 = 0.4;
/// How often the links are worked through in a step.
const LINK_ROUNDS: usize = 10;

#[derive(Default)]
pub struct Forces {
    /// Where each node of the graph is, shown or not.
    places: Vec<Place>,
    speeds: Vec<Place>,
    /// Where each was put at first: one that shows again goes back beside its parent.
    starts: Vec<Place>,
    shown: Vec<bool>,
    /// The nodes that show.
    moving: Vec<usize>,
    links: Vec<Link>,
    /// The room each node keeps for itself.
    radii: Vec<f32>,
    heat: f32,
    held: Option<(usize, Place)>,
}

fn plus(a: Place, b: Place, times: f32) -> Place {
    [a[0] + b[0] * times, a[1] + b[1] * times, a[2] + b[2] * times]
}

fn minus(a: Place, b: Place) -> Place {
    plus(a, b, -1.0)
}

fn square(a: Place) -> f32 {
    a[0] * a[0] + a[1] * a[1] + a[2] * a[2]
}

impl Forces {
    /// Puts the nodes of a graph around its first, level by level, so that they needn't cross to
    /// where they belong.
    pub fn new(graph: &Graph, rules: &Rules) -> Forces {
        let nodes = &graph.nodes;
        let mut leaves = vec![0_usize; nodes.len()];
        let mut on_level: Vec<usize> = Vec::new();
        for (i, n) in nodes.iter().enumerate().rev() {
            let own = leaves.get(i).copied().unwrap_or(0).max(1);
            if let Some(l) = leaves.get_mut(i) {
                *l = own;
            }
            if let Some(above) = n.parent.and_then(|p| leaves.get_mut(p)) {
                *above += own;
            }
            on_level.resize(on_level.len().max(n.depth + 1), 0);
            if let Some(count) = on_level.get_mut(n.depth) {
                *count += 1;
            }
        }
        let mut radius = vec![0.0_f32];
        for count in on_level.iter().skip(1) {
            let needed = if rules.flat { *count as f32 * 0.3 / TAU } else { (*count as f32).sqrt() * 0.4 };
            radius.push((radius.last().unwrap_or(&0.0) + rules.length).max(needed * rules.length));
        }
        // Each node has a slice of the circle as wide as the leaves under it.
        let mut slices: Vec<Range<f32>> = vec![0.0..TAU; nodes.len()];
        let mut heights = vec![0.0_f32; nodes.len()];
        let mut starts: Vec<Place> = Vec::with_capacity(nodes.len());
        for (i, n) in nodes.iter().enumerate() {
            let (slice, height) = (slices.get(i).cloned().unwrap_or(0.0..TAU), heights.get(i).copied().unwrap_or(0.0));
            let (sin, cos) = ((slice.start + slice.end) / 2.0).sin_cos();
            let r = radius.get(n.depth).copied().unwrap_or(0.0);
            let around = (1.0 - height * height).max(0.0).sqrt();
            starts.push([r * around * cos, r * around * sin, r * height]);
            let all = n.children.clone().filter_map(|c| leaves.get(c)).sum::<usize>().max(1) as f32;
            let mut from = slice.start;
            for c in n.children.clone() {
                let wide = (slice.end - slice.start) * leaves.get(c).copied().unwrap_or(1) as f32 / all;
                if let (Some(s), Some(h)) = (slices.get_mut(c), heights.get_mut(c)) {
                    *s = from..from + wide;
                    // Spread evenly over the height too, near the parent's.
                    let spread = ((c as f32 * 0.618_034).fract() - 0.5) * 2.0 / (n.depth + 1) as f32;
                    *h = if rules.flat { 0.0 } else { (height + spread).clamp(-0.95, 0.95) };
                }
                from += wide;
            }
        }
        let none = vec![[0.0; 3]; nodes.len()];
        Forces { places: starts.clone(), starts, speeds: none, shown: vec![false; nodes.len()], heat: 1.0, ..Forces::default() }
    }

    pub fn place(&self, node: usize) -> Option<Place> {
        self.shown.get(node).filter(|s| **s)?;
        self.places.get(node).copied()
    }

    /// The nodes that show.
    pub fn moving(&self) -> &[usize] {
        &self.moving
    }

    /// Says which nodes show, and which of them have longer links.
    pub fn show(&mut self, graph: &Graph, shown: Vec<bool>, long: impl Fn(usize) -> bool) {
        let first = self.moving.is_empty();
        let is = |list: &[bool], i: usize| list.get(i) == Some(&true);
        let mut ends = vec![0_u32; graph.nodes.len()];
        let mut links = Vec::new();
        for (i, n) in graph.nodes.iter().enumerate().filter(|(i, _)| is(&shown, *i)) {
            let Some(p) = n.parent.filter(|p| is(&shown, *p)) else { continue };
            for end in [i, p] {
                if let Some(e) = ends.get_mut(end) {
                    *e += 1;
                }
            }
            links.push(Link { from: p, to: i, strength: 0.0, share: 0.5, long: if long(i) || long(p) { 2.0 } else { 1.0 } });
            if !first && !is(&self.shown, i) {
                let beside = self.starts.get(i).zip(self.starts.get(p)).zip(self.places.get(p)).map(|((own, above), now)| plus(*now, minus(*own, *above), 0.3));
                if let (Some(place), Some(speed), Some(beside)) = (self.places.get_mut(i), self.speeds.get_mut(i), beside) {
                    (*place, *speed) = (beside, [0.0; 3]);
                }
            }
        }
        for l in &mut links {
            let many = |i: usize| ends.get(i).copied().unwrap_or(1).max(1) as f32;
            (l.strength, l.share) = (1.0 / many(l.from).min(many(l.to)), many(l.from) / (many(l.from) + many(l.to)));
        }
        self.moving = (0..graph.nodes.len()).filter(|i| is(&shown, *i)).collect();
        (self.links, self.shown) = (links, shown);
        self.stir();
    }

    /// The room each node keeps for itself; none where it is 0.
    pub fn keep_apart(&mut self, radii: Vec<f32>) {
        self.radii = radii;
        self.stir();
    }

    /// Has the nodes find their places anew.
    pub fn stir(&mut self) {
        self.heat = self.heat.max(WARM);
    }

    /// Holds a node at a place, or lets go of it.
    pub fn hold(&mut self, held: Option<(usize, Place)>) {
        self.held = held;
    }

    pub fn still(&self) -> bool {
        self.held.is_none() && self.heat < COLD
    }

    /// Moves the nodes until this time, at least one step and at most a few.
    pub fn run(&mut self, rules: &Rules, until: Instant) {
        const MOST: usize = 4;
        for _ in 0..MOST {
            self.step(rules);
            if self.still() || Instant::now() >= until {
                break;
            }
        }
    }

    fn step(&mut self, rules: &Rules) {
        let end = if self.held.is_some() { HELD } else { 0.0 };
        self.heat += (end - self.heat) * COOLING;
        self.pull_links(rules);
        let world = Cells::new(&self.places, &self.moving);
        for &i in &self.moving {
            let (Some(place), Some(speed)) = (self.places.get(i), self.speeds.get_mut(i)) else { continue };
            *speed = plus(*speed, world.push(i, *place, &self.places), rules.push * self.heat);
            *speed = plus(*speed, *place, -rules.pull * self.heat);
        }
        self.part();
        for &i in &self.moving {
            if let (Some(place), Some(speed)) = (self.places.get_mut(i), self.speeds.get_mut(i)) {
                *speed = speed.map(|v| v * (1.0 - FRICTION));
                *place = plus(*place, *speed, 1.0);
                if rules.flat {
                    place[2] = 0.0;
                }
            }
        }
        if let Some((i, at)) = self.held
            && let (Some(place), Some(speed)) = (self.places.get_mut(i), self.speeds.get_mut(i))
        {
            (*place, *speed) = (at, [0.0; 3]);
        }
    }

    fn pull_links(&mut self, rules: &Rules) {
        for _ in 0..LINK_ROUNDS {
            for l in &self.links {
                let next = |i: usize| Some(plus(*self.places.get(i)?, *self.speeds.get(i)?, 1.0));
                let (Some(from), Some(to)) = (next(l.from), next(l.to)) else { continue };
                let apart = minus(to, from);
                let far = square(apart).sqrt().max(0.001);
                let by = (far - rules.length * l.long) / far * self.heat * l.strength;
                for (end, part) in [(l.to, -l.share), (l.from, 1.0 - l.share)] {
                    if let Some(speed) = self.speeds.get_mut(end) {
                        *speed = plus(*speed, apart, by * part);
                    }
                }
            }
        }
    }

    /// Pushes nodes apart that are in each other's room.
    fn part(&mut self) {
        let radius = |i: usize| self.radii.get(i).copied().unwrap_or(0.0);
        let widest = 2.0 * self.moving.iter().map(|&i| radius(i)).fold(0.0, f32::max);
        if widest <= 0.0 {
            return;
        }
        let square_of = |p: Place| p.map(|v| (v / widest).floor() as i32);
        let mut squares: HashMap<[i32; 3], Vec<usize>> = HashMap::new();
        for (&i, place) in self.moving.iter().filter_map(|i| Some((i, *self.places.get(*i)?))) {
            squares.entry(square_of(place)).or_default().push(i);
        }
        let mut pushes: Vec<(usize, Place)> = Vec::new();
        for (&i, place) in self.moving.iter().filter_map(|i| Some((i, *self.places.get(*i)?))) {
            let [x, y, z] = square_of(place);
            let around = (0..27).map(|n| [x + n % 3 - 1, y + n / 3 % 3 - 1, z + n / 9 - 1]);
            for &other in around.filter_map(|s| squares.get(&s)).flatten().filter(|o| **o != i) {
                let Some(there) = self.places.get(other) else { continue };
                let (away, room) = (minus(place, *there), radius(i) + radius(other));
                let far = square(away).sqrt();
                if far < room {
                    // Two in one place part by their order.
                    let way = if far > 0.0 { away } else { [if i < other { -0.01 } else { 0.01 }, 0.0, 0.0] };
                    pushes.push((i, way.map(|v| v * (room - far) / far.max(0.01) / 2.0)));
                }
            }
        }
        for (i, push) in pushes {
            if let Some(speed) = self.speeds.get_mut(i) {
                *speed = plus(*speed, push, 1.0);
            }
        }
    }
}

/// A part of space with the nodes in it. The cells inside it follow it in the list.
struct Cell {
    nodes: Range<usize>,
    middle: Place,
    wide: f32,
    /// It isn't divided any more.
    last: bool,
    /// The first cell that isn't inside it.
    next: usize,
}

/// Space divided over and over, so that many nodes far away count as one.
struct Cells {
    cells: Vec<Cell>,
    order: Vec<usize>,
}

impl Cells {
    /// A cell with no more nodes than this isn't divided.
    const FEW: usize = 8;
    const DEEPEST: usize = 24;
    /// A cell counts as one node when it is this much smaller than it is far.
    const FAR: f32 = 0.9;

    fn new(places: &[Place], nodes: &[usize]) -> Cells {
        let mut order = nodes.to_vec();
        let all = || nodes.iter().filter_map(|&i| places.get(i));
        let least = all().fold([f32::MAX; 3], |a, p| [a[0].min(p[0]), a[1].min(p[1]), a[2].min(p[2])]);
        let most = all().fold([f32::MIN; 3], |a, p| [a[0].max(p[0]), a[1].max(p[1]), a[2].max(p[2])]);
        let half = minus(most, least).into_iter().fold(0.0, f32::max) / 2.0;
        let mut cells = Vec::new();
        divide(&mut cells, places, &mut order, 0, (plus(least, minus(most, least), 0.5), half), 0);
        Cells { cells, order }
    }

    /// How hard and which way the other nodes push one at `at`.
    fn push(&self, node: usize, at: Place, places: &[Place]) -> Place {
        let away = |from: Place, many: f32| {
            let way = minus(at, from);
            // One very near doesn't push without end.
            way.map(|v| v * many / square(way).max(1.0))
        };
        let (mut total, mut i) = ([0.0; 3], 0);
        while let Some(c) = self.cells.get(i) {
            if c.wide * c.wide < Self::FAR * Self::FAR * square(minus(at, c.middle)) {
                total = plus(total, away(c.middle, c.nodes.len() as f32), 1.0);
                i = c.next;
            } else if c.last {
                let near = self.order.get(c.nodes.clone()).into_iter().flatten().filter(|o| **o != node);
                total = near.filter_map(|&o| places.get(o)).fold(total, |t, p| plus(t, away(*p, 1.0), 1.0));
                i = c.next;
            } else {
                i += 1;
            }
        }
        total
    }
}

/// Adds the cell of these nodes, the first of which is the `first` of all, and the cells inside it.
fn divide(cells: &mut Vec<Cell>, places: &[Place], order: &mut [usize], first: usize, (centre, half): (Place, f32), depth: usize) {
    if order.is_empty() {
        return;
    }
    let sum = order.iter().filter_map(|&i| places.get(i)).fold([0.0; 3], |a, p| plus(a, *p, 1.0));
    let last = order.len() <= Cells::FEW || depth >= Cells::DEEPEST;
    let own = cells.len();
    cells.push(Cell { nodes: first..first + order.len(), middle: sum.map(|v| v / order.len() as f32), wide: 2.0 * half, last, next: own + 1 });
    if last {
        return;
    }
    let part = |i: usize| {
        let p = places.get(i).copied().unwrap_or(centre);
        usize::from(p[0] > centre[0]) + 2 * usize::from(p[1] > centre[1]) + 4 * usize::from(p[2] > centre[2])
    };
    order.sort_unstable_by_key(|&i| part(i));
    let mut from = 0;
    for p in 0..8 {
        let to = from + order.get(from..).map_or(0, |rest| rest.partition_point(|&i| part(i) <= p));
        let way = [0, 1, 2].map(|axis| if p >> axis & 1 == 1 { half / 2.0 } else { -half / 2.0 });
        if let Some(inside) = order.get_mut(from..to) {
            divide(cells, places, inside, first + from, (plus(centre, way, 1.0), half / 2.0), depth + 1);
        }
        from = to;
    }
    let next = cells.len();
    if let Some(c) = cells.get_mut(own) {
        c.next = next;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::page_graph::tests::tree;

    const RULES: Rules = Rules { flat: true, length: 60.0, push: 120.0, pull: 0.1 };

    fn settle(f: &mut Forces, rules: &Rules) {
        for _ in 0..1000 {
            if !f.still() {
                f.step(rules);
            }
        }
    }

    fn far(f: &Forces, a: usize, b: usize) -> f32 {
        square(minus(f.places[a], f.places[b])).sqrt()
    }

    fn laid_out(graph: &Graph, rules: &Rules) -> Forces {
        let mut f = Forces::new(graph, rules);
        f.show(graph, vec![true; graph.nodes.len()], |_| false);
        f
    }

    #[test]
    fn linked_nodes_end_up_near_and_others_apart() {
        let g = tree(&[3, 4, 4, 4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        for rules in [RULES, Rules { flat: false, ..RULES }] {
            let mut f = laid_out(&g, &rules);
            settle(&mut f, &rules);
            assert!(f.still());
            for (i, n) in g.nodes.iter().enumerate().skip(1) {
                let own = far(&f, i, n.parent.unwrap());
                assert!((0.5..2.5).contains(&(own / rules.length)), "{i}: {own}");
                assert!(!n.children.is_empty() || (1..4).filter(|p| Some(*p) != n.parent).all(|p| far(&f, i, p) > own), "{i} is nearest its own parent");
            }
            assert_eq!(f.places.iter().all(|p| p[2] == 0.0), rules.flat);
            assert!(f.places.iter().flatten().all(|v| v.is_finite()));
        }
    }

    #[test]
    fn a_cell_far_away_pushes_as_its_nodes_do() {
        let places: Vec<Place> = (0..500).map(|i| [(i * 37 % 211) as f32, (i * 53 % 197) as f32, (i * 71 % 101) as f32]).collect();
        let nodes: Vec<usize> = (0..places.len()).collect();
        let cells = Cells::new(&places, &nodes);
        for i in (0..500).step_by(23) {
            let exact = nodes.iter().filter(|o| **o != i).fold([0.0; 3], |t, &o| {
                let way = minus(places[i], places[o]);
                plus(t, way, 1.0 / square(way).max(1.0))
            });
            let near = cells.push(i, places[i], &places);
            assert!(square(minus(near, exact)).sqrt() < 0.12 * square(exact).sqrt().max(1.0), "{i}: {near:?} for {exact:?}");
        }
        let alone = Cells::new(&[[1.0; 3]; 40], &(0..40).collect::<Vec<_>>());
        assert_eq!(alone.push(0, [1.0; 3], &[[1.0; 3]; 40]), [0.0; 3], "nodes in one place are no trouble");
    }

    #[test]
    fn a_node_held_stays_and_one_shown_again_comes_out_of_its_parent() {
        let g = tree(&[2, 1, 0, 0]);
        let mut f = laid_out(&g, &RULES);
        f.hold(Some((3, [500.0, 0.0, 0.0])));
        settle(&mut f, &RULES);
        assert_eq!(f.place(3), Some([500.0, 0.0, 0.0]));
        assert!(!f.still());
        f.hold(None);
        settle(&mut f, &RULES);
        assert!(f.still() && far(&f, 3, 1) < 200.0);

        f.show(&g, vec![true, true, true, false], |_| false);
        assert_eq!((f.place(3), f.moving().len(), f.still()), (None, 3, false));
        f.show(&g, vec![true; 4], |_| false);
        assert!(far(&f, 3, 1) < RULES.length);
    }

    #[test]
    fn nodes_keep_their_own_room_and_a_long_link_is_longer() {
        let g = tree(&[12, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        let rules = Rules { push: 0.0, length: 20.0, ..RULES };
        let mut f = laid_out(&g, &rules);
        f.keep_apart(vec![15.0; 13]);
        settle(&mut f, &rules);
        for a in 0..13 {
            assert!((0..a).all(|b| far(&f, a, b) > 24.0));
        }
        let g = tree(&[1, 0]);
        let (mut f, mut longer) = (laid_out(&g, &RULES), laid_out(&g, &RULES));
        longer.show(&g, vec![true; 2], |i| i == 1);
        settle(&mut f, &RULES);
        settle(&mut longer, &RULES);
        assert!(far(&longer, 0, 1) > 1.5 * far(&f, 0, 1));
    }
}
