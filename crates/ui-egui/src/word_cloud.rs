//! A word cloud: the more often a word is used, the larger it is written.

use std::f32::consts::FRAC_PI_2;
use std::sync::Arc;

use egui::epaint::TextShape;
use egui::{Galley, Pos2, Rect, Sense, Ui, Vec2, pos2, vec2};

use crate::theme::Theme;

/// The most words drawn.
pub const WORDS: usize = 100;
/// The smallest and the largest size, in points.
const SIZES: std::ops::RangeInclusive<f32> = 8.0..=80.0;
/// The largest word takes at most this much of the height.
const TALLEST: f32 = 0.3;
/// Room around a word.
const GAP: f32 = 2.0;

struct Word {
    /// Which of the words given it is.
    index: usize,
    galley: Arc<Galley>,
    upright: bool,
    /// Where it is, from the middle of the cloud.
    place: Rect,
}

/// The words laid out for one size of the room.
#[derive(Default)]
pub struct Cloud {
    room: Vec2,
    words: Vec<Word>,
}

impl Cloud {
    /// Draws `words`, the most used first; returns the one clicked. Set `fresh` when they changed.
    pub fn show(&mut self, ui: &mut Ui, words: &[(&str, u32)], fresh: bool) -> Option<usize> {
        let rect = ui.available_rect_before_wrap();
        ui.painter().rect_filled(rect, 0.0, Theme::c().surface);
        if fresh || (self.room - rect.size()).length() > 1.0 {
            self.room = rect.size();
            self.words = lay_out(ui, words, rect.size());
        }
        let painter = ui.painter_at(rect);
        let mut clicked = None;
        for w in &self.words {
            let place = w.place.translate(rect.center().to_vec2());
            let (name, uses) = words.get(w.index).copied().unwrap_or_default();
            let resp = ui.interact(place, ui.scope_id().with(("cloud", w.index)), Sense::click());
            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(format!("{name}: {uses}"));
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{name}: {uses}")));
            let color = if resp.hovered() { Theme::c().text } else { Theme::accent() };
            let turned = if w.upright { -FRAC_PI_2 } else { 0.0 };
            let at = if w.upright { place.left_bottom() } else { place.min };
            painter.add(TextShape::new(at, w.galley.clone(), color).with_override_text_color(color).with_angle(turned));
            if resp.clicked() {
                clicked = Some(w.index);
            }
        }
        clicked
    }
}

/// Lays the words out with the largest as large as it can be with all of them there. In a room too
/// small for that, words that fit nowhere are left out.
fn lay_out(ui: &Ui, words: &[(&str, u32)], room: Vec2) -> Vec<Word> {
    let mut largest = (room.y * TALLEST).clamp(*SIZES.start(), *SIZES.end());
    loop {
        let out = lay_out_at(ui, words, room, largest);
        if out.len() >= words.len().min(WORDS) || largest < 1.5 * SIZES.start() {
            return out;
        }
        largest *= 0.8;
    }
}

/// Puts each word as near the middle as there is room, going round in a spiral.
fn lay_out_at(ui: &Ui, words: &[(&str, u32)], room: Vec2, largest: f32) -> Vec<Word> {
    let uses = words.iter().take(WORDS).map(|w| w.1 as f32);
    let (least, most) = (uses.clone().fold(f32::MAX, f32::min), uses.fold(0.0, f32::max));
    let mut out: Vec<Word> = Vec::new();
    for (index, (name, n)) in words.iter().take(WORDS).enumerate() {
        let share = if most > least { (*n as f32 - least) / (most - least) } else { 0.5 };
        let size = egui::lerp(*SIZES.start()..=largest, share).round();
        let galley = ui.painter().layout_no_wrap((*name).to_string(), Theme::bold(size), Theme::c().text);
        // Every third word is upright, but not the one in the middle.
        let upright = index % 3 == 2;
        let taken = if upright { vec2(galley.size().y, galley.size().x) } else { galley.size() };
        if let Some(place) = free_place(taken, room, &out) {
            out.push(Word { index, galley, upright, place });
        }
    }
    out
}

fn free_place(size: Vec2, room: Vec2, words: &[Word]) -> Option<Rect> {
    let bounds = Rect::from_center_size(Pos2::ZERO, room);
    // As wide as the room is for its height.
    let stretch = vec2((room.x / room.y.max(1.0)).clamp(0.5, 4.0), 1.0);
    let (mut turn, end) = (0.0_f32, room.length());
    while 2.0 * turn < end {
        let reach = 2.0 * turn;
        let middle = pos2(reach * turn.cos() * stretch.x, reach * turn.sin() * stretch.y);
        let place = Rect::from_center_size(middle, size);
        if bounds.contains_rect(place) && words.iter().all(|w| !w.place.expand(GAP).intersects(place)) {
            return Some(place);
        }
        turn += 0.1 + 1.0 / (reach + 2.0);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_lie_inside_the_room_and_not_over_each_other() {
        let ctx = egui::Context::default();
        let mut words = Vec::new();
        // The fonts are there from the second frame on.
        ctx.run_ui(egui::RawInput::default(), |ui| Theme::apply(ui.ctx())).textures_delta.clear();
        let mut frame = ctx.run_ui(egui::RawInput::default(), |ui| {
            let names: Vec<String> = (0..60).map(|i| format!("word{i}")).collect();
            let given: Vec<(&str, u32)> = names.iter().enumerate().map(|(i, n)| (n.as_str(), 100 - i as u32)).collect();
            words = lay_out(ui, &given, vec2(500.0, 220.0));
        });
        frame.textures_delta.clear();
        assert_eq!(words.len(), 60);
        let room = Rect::from_center_size(Pos2::ZERO, vec2(500.0, 220.0));
        for (i, w) in words.iter().enumerate() {
            assert!(room.contains_rect(w.place));
            assert!(words[..i].iter().all(|o| !o.place.intersects(w.place)));
        }
    }
}
