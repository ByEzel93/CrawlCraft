//! The small signs of the file types beside their names in a graph's legend, drawn for this size:
//! shields for HTML and CSS and a square for JavaScript, as in the logos people know, a picture, a film...

use egui::{Align2, Color32, Painter, Pos2, Rect, Shape, Stroke, pos2, vec2};

use crate::theme::Theme;
use crate::widgets::bold_text;

const CUT: Color32 = Color32::WHITE;
/// The lettering on the yellow.
const INK: Color32 = Color32::from_rgb(0x32, 0x33, 0x30);

/// A shield with a number, its right half lighter.
fn shield(p: &Painter, c: Pos2, colour: Color32, number: &str) {
    let at = |x: f32, y: f32| c + vec2(x, y);
    p.add(Shape::convex_polygon(vec![at(-7.5, -8.0), at(7.5, -8.0), at(6.2, 5.8), at(0.0, 8.0), at(-6.2, 5.8)], colour, Stroke::NONE));
    let light = colour.lerp_to_gamma(Color32::WHITE, 0.18);
    p.add(Shape::convex_polygon(vec![at(0.0, -6.8), at(6.2, -6.8), at(5.1, 4.8), at(0.0, 6.6)], light, Stroke::NONE));
    bold_text(p, at(0.0, -0.6), Align2::CENTER_CENTER, number, 11.5, CUT);
}

/// A sheet with a folded corner.
fn sheet(p: &Painter, c: Pos2, colour: Color32) {
    let at = |x: f32, y: f32| c + vec2(x, y);
    p.add(Shape::convex_polygon(vec![at(-6.0, -8.0), at(2.0, -8.0), at(6.0, -4.0), at(6.0, 8.0), at(-6.0, 8.0)], colour, Stroke::NONE));
    p.add(Shape::convex_polygon(vec![at(2.0, -8.0), at(6.0, -4.0), at(2.0, -4.0)], colour.lerp_to_gamma(Color32::WHITE, 0.5), Stroke::NONE));
}

fn tile(p: &Painter, c: Pos2, colour: Color32) {
    p.rect_filled(Rect::from_center_size(c, vec2(16.0, 14.0)), 2.5, colour);
}

/// Draws the sign of a type, by its place in [`Theme::TYPE_COLOURS`], in about 16 points round `c`.
pub fn mark(p: &Painter, place: usize, c: Pos2) {
    let colour = Theme::TYPE_COLOURS.get(place).copied().unwrap_or(Color32::TRANSPARENT);
    let at = |x: f32, y: f32| c + vec2(x, y);
    let line = |points: &[(f32, f32)], width: f32| {
        p.add(Shape::line(points.iter().map(|&(x, y)| at(x, y)).collect(), Stroke::new(width, CUT)));
    };
    match place {
        0 => shield(p, c, colour, "5"),
        1 => {
            let square = Rect::from_center_size(c, vec2(15.0, 15.0));
            p.rect_filled(square, 0.0, colour);
            if let Some(edge) = Theme::slice_edge(colour, Theme::is_dark()) {
                p.rect_stroke(square, 0.0, Stroke::new(1.0, edge), egui::StrokeKind::Inside);
            }
            bold_text(p, square.right_bottom() + vec2(-1.5, 0.5), Align2::RIGHT_BOTTOM, "JS", 9.0, INK);
        }
        2 => shield(p, c, colour, "3"),
        3 => {
            tile(p, c, colour);
            p.circle_filled(at(-3.8, -2.8), 1.7, CUT);
            p.add(Shape::convex_polygon(vec![at(-6.5, 5.0), at(-2.8, 0.6), at(0.9, 5.0)], CUT, Stroke::NONE));
            p.add(Shape::convex_polygon(vec![at(-2.0, 5.0), at(2.4, -2.2), at(6.5, 5.0)], CUT, Stroke::NONE));
        }
        4 => {
            tile(p, c, colour);
            p.add(Shape::convex_polygon(vec![at(-2.6, -4.0), at(4.2, 0.0), at(-2.6, 4.0)], CUT, Stroke::NONE));
        }
        5 => {
            tile(p, c, colour);
            bold_text(p, c, Align2::CENTER_CENTER, "Aa", 10.0, CUT);
        }
        6 => {
            tile(p, c, colour);
            line(&[(-3.4, -3.0), (-6.0, 0.0), (-3.4, 3.0)], 1.4);
            line(&[(3.4, -3.0), (6.0, 0.0), (3.4, 3.0)], 1.4);
            line(&[(1.3, -4.0), (-1.3, 4.0)], 1.4);
        }
        7 => {
            sheet(p, c, colour);
            bold_text(p, at(0.0, 2.2), Align2::CENTER_CENTER, "PDF", 6.0, CUT);
        }
        8 => {
            // A piece of a jigsaw.
            p.rect_filled(Rect::from_min_max(at(-7.0, -3.5), at(4.0, 7.5)), 1.0, colour);
            p.circle_filled(at(-1.5, -5.0), 2.7, colour);
            p.circle_filled(at(5.2, 2.0), 2.7, colour);
        }
        9 => {
            sheet(p, c, colour);
            for y in [-0.8, 2.0, 4.8] {
                line(&[(-3.6, y), (3.6, y)], 1.2);
            }
        }
        _ => {
            p.circle_filled(c, 7.5, colour);
            bold_text(p, pos2(c.x, c.y), Align2::CENTER_CENTER, "?", 11.0, CUT);
        }
    }
}

#[cfg(test)]
mod tests {
    use crawlcraft_core::tabs::{FilterId as F, TabId};

    use crate::theme::Theme;

    #[test]
    fn the_signs_and_colours_are_in_the_order_of_the_types() {
        for tab in [TabId::Internal, TabId::External] {
            let types: Vec<F> = tab.filters().into_iter().filter(|f| *f != F::All).collect();
            assert_eq!(types, [F::Html, F::JavaScript, F::Css, F::Images, F::Media, F::Fonts, F::Xml, F::Pdf, F::Plugins, F::Other, F::Unknown]);
            assert_eq!(types.len(), Theme::TYPE_COLOURS.len());
        }
    }
}
