//! The small line drawings before the pages of a dialog's page list.

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Bars,
    Bell,
    Cabinet,
    Clock,
    Document,
    Gauge,
    Globe,
    Lines,
    Lock,
    Minus,
    Nodes,
    Person,
    Pie,
    Plug,
    Plus,
    Rewrite,
    Server,
    Shield,
    Sliders,
    Waves,
    Window,
}

/// Points on a circle round `c`, from one angle to another (degrees, clockwise from the right).
fn arc(c: Pos2, radius: f32, from: f32, to: f32) -> Vec<Pos2> {
    (0..=16)
        .map(|i| {
            let a = (from + (to - from) * i as f32 / 16.0).to_radians();
            c + vec2(a.cos(), a.sin()) * radius
        })
        .collect()
}

impl Icon {
    /// Draws it in a square of 16 pt round `c`.
    pub fn paint(self, p: &Painter, c: Pos2, color: Color32) {
        let s = Stroke::new(1.4, color);
        let at = |x: f32, y: f32| c + vec2(x, y);
        let line = |points: &[(f32, f32)]| _ = p.add(Shape::line(points.iter().map(|(x, y)| at(*x, *y)).collect(), s));
        let shape = |points: &[(f32, f32)]| _ = p.add(Shape::closed_line(points.iter().map(|(x, y)| at(*x, *y)).collect(), s));
        let curve = |x: f32, y: f32, r: f32, from: f32, to: f32| _ = p.add(Shape::line(arc(at(x, y), r, from, to), s));
        let ring = |x: f32, y: f32, r: f32| _ = p.circle_stroke(at(x, y), r, s);
        let dot = |x: f32, y: f32, r: f32| _ = p.circle_filled(at(x, y), r, color);
        let frame = |l: f32, t: f32, r: f32, b: f32, round: f32| _ = p.rect_stroke(Rect::from_min_max(at(l, t), at(r, b)), round, s, StrokeKind::Middle);
        match self {
            Icon::Bars => {
                line(&[(-6.5, 6.5), (6.5, 6.5)]);
                for (x, top) in [(-4.0, 1.0), (0.0, -6.0), (4.0, -2.0)] {
                    line(&[(x, 4.0), (x, top)]);
                }
            }
            Icon::Bell => {
                p.add(Shape::line([vec![at(-4.5, 3.5)], arc(at(0.0, -1.5), 4.5, 180.0, 360.0), vec![at(4.5, 3.5)]].concat(), s));
                line(&[(-6.5, 3.5), (6.5, 3.5)]);
                curve(0.0, 4.5, 2.0, 20.0, 160.0);
            }
            Icon::Cabinet => {
                p.add(Shape::ellipse_stroke(at(0.0, -4.5), vec2(5.5, 2.2), s));
                line(&[(-5.5, -4.5), (-5.5, 4.5)]);
                line(&[(5.5, -4.5), (5.5, 4.5)]);
                for y in [0.0, 4.5] {
                    let low = arc(at(0.0, 0.0), 1.0, 0.0, 180.0);
                    p.add(Shape::line(low.iter().map(|q| at((q.x - c.x) * 5.5, y + (q.y - c.y) * 2.2)).collect(), s));
                }
            }
            Icon::Clock => {
                ring(0.0, 0.0, 6.5);
                line(&[(0.0, -3.5), (0.0, 0.0), (2.8, 1.6)]);
            }
            Icon::Document => {
                shape(&[(-5.0, -6.5), (1.5, -6.5), (5.0, -3.0), (5.0, 6.5), (-5.0, 6.5)]);
                line(&[(-2.2, 0.0), (2.2, 0.0)]);
                line(&[(-2.2, 3.0), (2.2, 3.0)]);
            }
            Icon::Gauge => {
                curve(0.0, 1.5, 6.5, 160.0, 380.0);
                line(&[(0.0, 1.5), (3.0, -2.2)]);
                dot(0.0, 1.5, 1.3);
            }
            Icon::Globe => {
                ring(0.0, 0.0, 6.5);
                line(&[(-6.5, 0.0), (6.5, 0.0)]);
                p.add(Shape::ellipse_stroke(c, vec2(2.8, 6.5), s));
            }
            Icon::Lines => {
                for (y, right) in [(-4.5, 6.0), (0.0, 2.0), (4.5, 4.5)] {
                    line(&[(-6.0, y), (right, y)]);
                }
            }
            Icon::Lock => {
                frame(-5.0, -0.5, 5.0, 6.5, 1.5);
                p.add(Shape::line([vec![at(-3.0, -0.5)], arc(at(0.0, -3.5), 3.0, 180.0, 360.0), vec![at(3.0, -0.5)]].concat(), s));
            }
            Icon::Plus | Icon::Minus => {
                ring(0.0, 0.0, 6.5);
                line(&[(-3.0, 0.0), (3.0, 0.0)]);
                if self == Icon::Plus {
                    line(&[(0.0, -3.0), (0.0, 3.0)]);
                }
            }
            Icon::Nodes => {
                for (x, y) in [(0.0, -5.2), (-5.2, 4.2), (5.2, 4.2)] {
                    line(&[(x * 0.35, y * 0.35), (x * 0.7, y * 0.7)]);
                    ring(x, y, 1.7);
                }
                dot(0.0, 0.0, 2.0);
            }
            Icon::Person => {
                ring(0.0, -3.2, 3.0);
                curve(0.0, 7.5, 6.0, 190.0, 350.0);
            }
            Icon::Pie => {
                ring(0.0, 0.0, 6.5);
                line(&[(0.0, -6.5), (0.0, 0.0), (5.2, 3.9)]);
            }
            Icon::Plug => {
                line(&[(-2.4, -7.0), (-2.4, -3.5)]);
                line(&[(2.4, -7.0), (2.4, -3.5)]);
                p.add(Shape::line([vec![at(-4.5, -3.5), at(4.5, -3.5)], arc(at(0.0, -1.0), 4.5, 0.0, 180.0), vec![at(-4.5, -3.5)]].concat(), s));
                line(&[(0.0, 3.5), (0.0, 7.0)]);
            }
            Icon::Rewrite => {
                for way in [1.0, -1.0] {
                    line(&[(-6.0 * way, -3.0 * way), (6.0 * way, -3.0 * way)]);
                    line(&[(3.2 * way, -5.8 * way), (6.0 * way, -3.0 * way), (3.2 * way, -0.2 * way)]);
                }
            }
            Icon::Server => {
                for y in [-3.5, 3.5] {
                    frame(-6.5, y - 2.6, 6.5, y + 2.6, 1.5);
                    dot(-3.8, y, 0.9);
                }
            }
            Icon::Shield => {
                shape(&[(0.0, -7.0), (5.8, -4.8), (5.8, 0.0), (3.8, 4.2), (0.0, 7.0), (-3.8, 4.2), (-5.8, 0.0), (-5.8, -4.8)]);
                line(&[(-2.6, 0.0), (-0.6, 2.0), (2.8, -2.0)]);
            }
            Icon::Sliders => {
                for (y, knob) in [(-3.5, 2.0), (3.5, -2.0)] {
                    line(&[(-6.5, y), (knob - 2.0, y)]);
                    line(&[(knob + 2.0, y), (6.5, y)]);
                    ring(knob, y, 2.0);
                }
            }
            Icon::Waves => {
                for r in [4.5, 8.5] {
                    curve(0.0, 4.5, r, 225.0, 315.0);
                }
                dot(0.0, 4.5, 1.4);
            }
            Icon::Window => {
                frame(-6.5, -5.5, 6.5, 5.5, 1.5);
                line(&[(-6.5, -2.2), (6.5, -2.2)]);
            }
        }
    }
}
