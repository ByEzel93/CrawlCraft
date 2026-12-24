//! A word cloud: the more often a word is used, the larger it is written.

use std::collections::HashMap;
use std::ops::RangeInclusive;

use egui::{Color32, Pos2, Rect, Sense, Ui, Vec2, vec2};
use serde::{Deserialize, Serialize};

use crate::picture::{Picture, Rgb, Shape, View, colour, paint, word_font};
use crate::theme::Theme;
use crate::visualisations::{SCHEMES, real};

pub const WORDS: RangeInclusive<usize> = 1..=1000;
pub const SIZES: RangeInclusive<f32> = 1.0..=200.0;
pub const ANGLES: RangeInclusive<usize> = 1..=500;
pub const TURNS: RangeInclusive<i32> = -90..=90;
pub const FADE: RangeInclusive<f32> = 0.0..=1.0;
/// Room around a word.
const GAP: f32 = 2.0;
/// The size a word is measured in.
const MEASURED: f32 = 24.0;
/// The part of a line's height that letters take.
const LETTERS: f32 = 0.85;
/// Room around a cloud.
const EDGE: f32 = 16.0;

/// How the uses of a word make its size.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Scale {
    Log,
    Linear,
    Sqrt,
}

impl Scale {
    pub const ALL: [Scale; 3] = [Scale::Log, Scale::Linear, Scale::Sqrt];

    pub fn label(self) -> &'static str {
        match self {
            Scale::Log => "Logarithmic",
            Scale::Linear => "Linear",
            Scale::Sqrt => "Square Root",
        }
    }

    /// Where `uses` is between the least (0) and the most (1).
    fn share(self, uses: u32, (least, most): (u32, u32)) -> f32 {
        let at = |n: u32| match self {
            Scale::Log => f64::from(n.max(1)).ln(),
            Scale::Linear => f64::from(n),
            Scale::Sqrt => f64::from(n).sqrt(),
        };
        let wide = at(most) - at(least);
        if wide > 0.0 { ((at(uses) - at(least)) / wide) as f32 } else { 0.5 }
    }
}

/// The way words go looking for room, from the middle out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Spiral {
    Round,
    Square,
}

impl Spiral {
    pub const ALL: [Spiral; 2] = [Spiral::Round, Spiral::Square];

    pub fn label(self) -> &'static str {
        match self {
            Spiral::Round => "Archimedean",
            Spiral::Square => "Rectangular",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CloudLook {
    /// The most words drawn.
    pub words: usize,
    pub bold: bool,
    /// The sizes of the least and the most used word.
    pub sizes: (f32, f32),
    pub scale: Scale,
    /// How many ways words are turned, evenly between the two of `turns`, in degrees.
    pub angles: usize,
    pub turns: (i32, i32),
    pub spiral: Spiral,
    /// Words take the colours of a scheme in turn, not one for all.
    pub many_colours: bool,
    /// `None` is the app's accent.
    pub colour: Option<Rgb>,
    pub scheme: String,
    pub colours: Vec<Rgb>,
    /// How much of its colour the least used word loses.
    pub fade: f32,
    /// `None` follows the light or dark theme.
    pub background: Option<Rgb>,
}

impl Default for CloudLook {
    fn default() -> Self {
        let scheme = &SCHEMES[0];
        CloudLook {
            words: 250,
            bold: true,
            sizes: (10.0, 130.0),
            scale: Scale::Linear,
            angles: 2,
            turns: (0, 90),
            spiral: Spiral::Round,
            many_colours: false,
            colour: None,
            scheme: scheme.name.into(),
            colours: scheme.rgb(),
            fade: 0.55,
            background: None,
        }
    }
}

impl CloudLook {
    /// Of the cloud beside the n-grams.
    pub fn beside() -> CloudLook {
        CloudLook { words: 100, sizes: (8.0, 80.0), ..CloudLook::default() }
    }

    /// A settings file may say anything.
    pub fn in_range(self) -> CloudLook {
        let d = CloudLook::default();
        let turn = |v: i32| v.clamp(*TURNS.start(), *TURNS.end());
        let sizes = (real(self.sizes.0, d.sizes.0, SIZES), real(self.sizes.1, d.sizes.1, SIZES));
        let turns = (turn(self.turns.0), turn(self.turns.1));
        CloudLook {
            words: self.words.clamp(*WORDS.start(), *WORDS.end()),
            sizes: (sizes.0.min(sizes.1), sizes.0.max(sizes.1)),
            angles: self.angles.clamp(*ANGLES.start(), *ANGLES.end()),
            turns: (turns.0.min(turns.1), turns.0.max(turns.1)),
            fade: real(self.fade, d.fade, FADE),
            colours: if self.colours.is_empty() { d.colours } else { self.colours },
            ..self
        }
    }

    pub fn background(&self) -> Color32 {
        self.background.map_or(Theme::c().surface, colour)
    }

    /// Whether the words lie elsewhere than they do with `other`.
    pub fn moves_words(&self, other: &CloudLook) -> bool {
        let of = |l: &CloudLook| (l.words, l.bold, l.sizes, l.scale, l.angles, l.turns, l.spiral);
        of(self) != of(other)
    }

    /// Which way the word at this place in the list is turned, in radians.
    fn turn(&self, index: usize) -> f32 {
        // Mixed, but the same each time the cloud is drawn.
        let mixed = (index as u32).wrapping_mul(0x9E37_79B9) >> 16;
        let step = mixed as usize % self.angles;
        let share = step as f32 / (self.angles - 1).max(1) as f32;
        egui::lerp(self.turns.0 as f32..=self.turns.1 as f32, share).to_radians()
    }

    fn colour_of(&self, index: usize) -> Color32 {
        let one = self.colour.map_or(Theme::accent(), colour);
        let many = || self.colours.get(index % self.colours.len().max(1)).map_or(one, |c| colour(*c));
        if self.many_colours { many() } else { one }
    }
}

/// The room a word takes: a box around `at`, turned.
#[derive(Clone, Copy, Debug)]
struct Tile {
    at: Pos2,
    half: Vec2,
    /// Which way its text goes.
    along: Vec2,
    /// Half of the upright box around it.
    around: Vec2,
}

impl Tile {
    fn new(at: Pos2, size: Vec2, turn: f32) -> Tile {
        let tile = Tile { at, half: size / 2.0, along: Vec2::angled(turn), around: Vec2::ZERO };
        Tile { around: vec2(tile.reach(Vec2::X), tile.reach(Vec2::Y)), ..tile }
    }

    /// How far it reaches from its middle in this direction.
    fn reach(&self, way: Vec2) -> f32 {
        self.half.x * self.along.dot(way).abs() + self.half.y * self.along.rot90().dot(way).abs()
    }

    fn touches(&self, other: &Tile) -> bool {
        let apart = other.at - self.at;
        let near = self.around + other.around + Vec2::splat(GAP);
        // Nearly all are far away, and this says so at once.
        if apart.x.abs() >= near.x || apart.y.abs() >= near.y {
            return false;
        }
        let ways = [self.along, self.along.rot90(), other.along, other.along.rot90()];
        ways.iter().all(|&way| apart.dot(way).abs() < self.reach(way) + other.reach(way) + GAP)
    }

    fn contains(&self, p: Pos2) -> bool {
        let d = p - self.at;
        d.dot(self.along).abs() <= self.half.x && d.dot(self.along.rot90()).abs() <= self.half.y
    }

    fn bounds(&self) -> Rect {
        Rect::from_center_size(self.at, 2.0 * self.around)
    }
}

struct Word {
    text: String,
    uses: u32,
    size: f32,
    turn: f32,
    /// Where its uses are between the least (0) and the most (1).
    share: f32,
    tile: Tile,
}

/// The words laid out around a middle, whatever the room they are seen in.
#[derive(Default)]
pub struct Cloud {
    words: Vec<Word>,
}

impl Cloud {
    /// Lays out `words`, the most used first, about as wide for its height as `room`.
    pub fn new(painter: &egui::Painter, words: &[(&str, u32)], look: &CloudLook, room: Vec2) -> Cloud {
        let words = words.get(..look.words).unwrap_or(words);
        let uses = || words.iter().map(|w| w.1);
        let range = (uses().min().unwrap_or(0), uses().max().unwrap_or(0));
        let wide = (room.x / room.y.max(1.0)).clamp(0.25, 4.0);
        let mut out: Vec<Word> = Vec::with_capacity(words.len());
        let mut taken = Taken::default();
        for (index, &(text, uses)) in words.iter().enumerate() {
            let size = egui::lerp(look.sizes.0..=look.sizes.1, look.scale.share(uses, range));
            let measured = painter.layout_no_wrap(text.to_string(), word_font(MEASURED, look.bold), Color32::BLACK).size();
            let turn = look.turn(index);
            let tile = Tile::new(Pos2::ZERO, measured * vec2(1.0, LETTERS) * (size / MEASURED), turn);
            let share = Scale::Linear.share(uses, range);
            if let Some(tile) = taken.free_place(tile, look.spiral, wide) {
                taken.add(tile);
                out.push(Word { text: text.to_string(), uses, size, turn, share, tile });
            }
        }
        Cloud { words: out }
    }

    pub fn len(&self) -> usize {
        self.words.len()
    }

    /// The view that shows all of it in the middle of `room`.
    pub fn fit(&self, room: Vec2) -> View {
        let all = self.words.iter().fold(Rect::NOTHING, |r, w| r.union(w.tile.bounds()));
        if !all.is_positive() {
            return View::default();
        }
        let inside = (room - Vec2::splat(2.0 * EDGE)).max(Vec2::splat(1.0));
        let scale = (inside / all.size()).min_elem();
        View { scale, shift: room / 2.0 - all.center().to_vec2() * scale }
    }

    /// The word at this place of the room.
    pub fn at(&self, p: Pos2, view: &View) -> Option<usize> {
        let p = ((p.to_vec2() - view.shift) / view.scale).to_pos2();
        self.words.iter().position(|w| w.tile.contains(p))
    }

    /// What is said of a word.
    pub fn about(&self, index: usize) -> String {
        self.words.get(index).map(|w| format!("{}: {}", w.text, w.uses)).unwrap_or_default()
    }

    /// The words as seen in `view`; the one at `lit` stands out.
    pub fn shapes(&self, view: &View, look: &CloudLook, lit: Option<usize>) -> Vec<Shape> {
        let shape = |(i, w): (usize, &Word)| Shape::Word {
            at: view.apply(w.tile.at),
            size: w.size * view.scale,
            width: 2.0 * w.tile.half.x * view.scale,
            bold: look.bold,
            colour: if lit == Some(i) { Theme::c().text } else { look.colour_of(i).gamma_multiply(egui::lerp(1.0 - look.fade..=1.0, w.share)) },
            text: w.text.clone(),
            turn: w.turn,
            point: i,
        };
        self.words.iter().enumerate().map(shape).collect()
    }

    /// The cloud as an SVG picture, or as a web page with it.
    pub fn saved(&self, title: &str, look: &CloudLook, size: Vec2, picture: bool) -> String {
        let shapes = self.shapes(&self.fit(size), look, None);
        let about = |i| self.about(i);
        let out = Picture { size, background: look.background(), clip: Rect::from_min_size(Pos2::ZERO, size), inside: &shapes, around: &[], about: &about };
        if picture { out.svg() } else { out.html(title) }
    }
}

/// The room taken so far, by squares of the plane, so that only what is near is looked at.
#[derive(Default)]
struct Taken {
    tiles: Vec<Tile>,
    squares: HashMap<(i32, i32), Vec<usize>>,
}

impl Taken {
    const SQUARE: f32 = 128.0;

    /// The squares a box is in.
    fn squares(tile: &Tile) -> impl Iterator<Item = (i32, i32)> {
        let square = |v: f32| (v / Self::SQUARE).floor() as i32;
        let reach = tile.around + Vec2::splat(GAP);
        let (from, to) = (tile.at - reach, tile.at + reach);
        (square(from.x)..=square(to.x)).flat_map(move |x| (square(from.y)..=square(to.y)).map(move |y| (x, y)))
    }

    fn add(&mut self, tile: Tile) {
        for square in Self::squares(&tile) {
            self.squares.entry(square).or_default().push(self.tiles.len());
        }
        self.tiles.push(tile);
    }

    fn touching(&self, tile: &Tile) -> Option<Tile> {
        let near = Self::squares(tile).filter_map(|s| self.squares.get(&s)).flatten();
        near.filter_map(|&i| self.tiles.get(i)).find(|t| t.touches(tile)).copied()
    }

    /// The place nearest the middle where a box touches no other, going round in a spiral.
    fn free_place(&self, tile: Tile, spiral: Spiral, wide: f32) -> Option<Tile> {
        const STEPS: usize = 200_000;
        let stretch = vec2(wide.sqrt(), 1.0 / wide.sqrt());
        // Mostly the word in the way at one place is in the way at the next too.
        let (mut turn, mut in_the_way) = (0.0_f32, None::<Tile>);
        for _ in 0..STEPS {
            let (reach, way) = (2.0 * turn, Vec2::angled(turn));
            let corner = if spiral == Spiral::Square { way.abs().max_elem() } else { 1.0 };
            let there = Tile { at: (way * stretch * (reach / corner)).to_pos2(), ..tile };
            if !in_the_way.is_some_and(|t| t.touches(&there)) {
                in_the_way = self.touching(&there);
                if in_the_way.is_none() {
                    return Some(there);
                }
            }
            turn += 0.1 + 1.0 / (reach + 2.0);
        }
        None
    }
}

/// The cloud of a pane, all of it in the room there is.
#[derive(Default)]
pub struct Shown {
    room: Vec2,
    cloud: Cloud,
}

impl Shown {
    /// Draws `words`, the most used first; returns the one clicked. Set `fresh` when they changed.
    pub fn show(&mut self, ui: &mut Ui, words: &[(&str, u32)], look: &CloudLook, fresh: bool) -> Option<usize> {
        let rect = ui.available_rect_before_wrap();
        ui.painter().rect_filled(rect, 0.0, look.background());
        if fresh || (self.room - rect.size()).length() > 1.0 {
            self.room = rect.size();
            self.cloud = Cloud::new(ui.painter(), words, look, rect.size());
        }
        let view = self.cloud.fit(rect.size());
        let (mut clicked, mut lit) = (None, None);
        for (i, w) in self.cloud.words.iter().enumerate() {
            let place = w.tile.bounds();
            let place = Rect::from_min_max(view.apply(place.min), view.apply(place.max)).translate(rect.min.to_vec2());
            let resp = ui.interact(place, ui.scope_id().with(("cloud", i)), Sense::click());
            let about = self.cloud.about(i);
            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(&about);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &about));
            lit = lit.or(resp.hovered().then_some(i));
            clicked = clicked.or(resp.clicked().then_some(i));
        }
        paint(&ui.painter_at(rect), rect.min, &self.cloud.shapes(&view, look, lit));
        clicked
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Lays out this many words, used ever less.
    pub(crate) fn cloud(words: usize, look: &CloudLook, room: Vec2) -> Cloud {
        let ctx = egui::Context::default();
        let mut cloud = Cloud::default();
        // The fonts are there from the second frame on.
        ctx.run_ui(egui::RawInput::default(), |ui| Theme::apply(ui.ctx())).textures_delta.clear();
        let mut frame = ctx.run_ui(egui::RawInput::default(), |ui| {
            let names: Vec<String> = (0..words).map(|i| format!("word{i}")).collect();
            let given: Vec<(&str, u32)> = names.iter().enumerate().map(|(i, n)| (n.as_str(), (words - i) as u32)).collect();
            cloud = Cloud::new(ui.painter(), &given, look, room);
        });
        frame.textures_delta.clear();
        cloud
    }

    #[test]
    fn words_lie_inside_the_room_and_not_over_each_other() {
        let room = vec2(500.0, 220.0);
        for (angles, spiral) in [(2, Spiral::Round), (7, Spiral::Round), (7, Spiral::Square)] {
            let look = CloudLook { angles, turns: (-60, 90), spiral, ..CloudLook::beside() };
            let c = cloud(60, &look, room);
            assert_eq!(c.len(), 60, "none is left out");
            let view = c.fit(room);
            for (i, w) in c.words.iter().enumerate() {
                let b = w.tile.bounds();
                assert!(Rect::from_min_size(Pos2::ZERO, room).contains_rect(Rect::from_min_max(view.apply(b.min), view.apply(b.max))));
                assert!(c.words[..i].iter().all(|o| !o.tile.touches(&w.tile)));
                assert_eq!(c.at(view.apply(w.tile.at), &view), Some(i));
            }
            assert!(c.words.iter().any(|w| w.turn != c.words[0].turn), "they are turned in more than one way");
        }
    }

    #[test]
    fn turned_boxes_touch_only_where_they_meet() {
        let long = Tile::new(Pos2::ZERO, vec2(100.0, 10.0), std::f32::consts::FRAC_PI_4);
        let small = |x, y| Tile::new(egui::pos2(x, y), vec2(10.0, 10.0), 0.0);
        assert!(long.bounds().intersects(small(25.0, -25.0).bounds()) && !long.touches(&small(25.0, -25.0)));
        assert!(long.touches(&small(25.0, 25.0)) && long.contains(egui::pos2(25.0, 25.0)));
    }

    #[test]
    fn a_word_used_more_is_larger_and_stronger() {
        for scale in Scale::ALL {
            let c = cloud(20, &CloudLook { scale, ..CloudLook::default() }, vec2(800.0, 600.0));
            assert!(c.words.windows(2).all(|w| w[0].size > w[1].size && w[0].share > w[1].share));
            assert_eq!((c.words[0].size, c.words[19].size), (130.0, 10.0));
        }
        assert!(Scale::Log.share(10, (1, 100)) > Scale::Sqrt.share(10, (1, 100)));
        assert_eq!(cloud(1, &CloudLook::default(), vec2(800.0, 600.0)).words[0].size, 70.0, "one word alone is in the middle");
    }

    #[test]
    fn settings_from_a_file_are_kept_in_range() {
        let odd = CloudLook { words: 0, angles: 0, sizes: (f32::NAN, 9e9), turns: (-900, 900), fade: 7.0, colours: vec![], ..CloudLook::default() }.in_range();
        assert_eq!((odd.words, odd.angles, odd.sizes, odd.turns, odd.fade), (1, 1, (10.0, 200.0), (-90, 90), 1.0));
        assert!(!odd.colours.is_empty());
        assert_eq!(CloudLook::default().in_range(), CloudLook::default());
        let d = CloudLook::default();
        let turned = CloudLook { sizes: (d.sizes.1, d.sizes.0), turns: (d.turns.1, d.turns.0), ..d.clone() };
        assert_eq!(turned.in_range(), d, "the least comes first");
    }

    #[test]
    fn counts_close_to_each_other_have_a_place_on_every_scale() {
        for scale in Scale::ALL {
            let near = (u32::MAX - 1, u32::MAX);
            assert!((0.0..=1.0).contains(&scale.share(near.1, near)), "{scale:?}");
            assert_eq!(scale.share(5, (5, 5)), 0.5);
        }
    }

    #[test]
    fn the_fade_shows_without_laying_the_words_out_again() {
        let look = CloudLook { fade: 0.0, ..CloudLook::default() };
        let c = cloud(3, &look, vec2(300.0, 200.0));
        let least = |fade| match c.shapes(&View::default(), &CloudLook { fade, ..look.clone() }, None).pop() {
            Some(Shape::Word { colour, .. }) => colour,
            _ => Color32::TRANSPARENT,
        };
        assert_eq!(least(0.0), look.colour_of(2));
        assert!(least(0.5).a() < least(0.0).a());
    }

    #[test]
    fn the_picture_saved_has_every_word() {
        let c = cloud(12, &CloudLook::default(), vec2(800.0, 600.0));
        let page = c.saved("A & B", &CloudLook::default(), vec2(800.0, 600.0), false);
        assert!(page.contains("<title>A &amp; B</title>") && page.contains("word0: 12"));
        assert_eq!(page.matches("<text ").count(), 12);
    }
}
