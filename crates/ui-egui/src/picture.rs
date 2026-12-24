//! Pictures made of plain shapes, so that a diagram in a window and the one saved are the same.

use std::fmt::Write as _;

use crawlcraft_engine::sitemap_export::escape;
use egui::epaint::{CubicBezierShape, TextShape};
use egui::{Align2, Color32, Pos2, Rect, Stroke, StrokeKind, Vec2};

use crate::theme::Theme;

pub type Rgb = [u8; 3];

pub fn colour([r, g, b]: Rgb) -> Color32 {
    Color32::from_rgb(r, g, b)
}

/// How a diagram may be looked at.
#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    /// The room it is seen in.
    size: Vec2,
    scale: (f32, f32),
    /// It fills the room, and there is nothing to see beyond it.
    whole: bool,
}

impl Bounds {
    /// A chart that fills the room and can be enlarged.
    pub fn chart(size: Vec2) -> Bounds {
        Bounds { size, scale: (1.0, 100.0), whole: true }
    }

    /// A plane without edges.
    pub fn plane(size: Vec2) -> Bounds {
        Bounds { size, scale: (0.01, 10.0), whole: false }
    }
}

/// What part of the diagram is seen: everything, or enlarged and moved.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub scale: f32,
    pub shift: Vec2,
}

impl Default for View {
    fn default() -> Self {
        View { scale: 1.0, shift: Vec2::ZERO }
    }
}

impl View {
    /// Enlarges by `by` around `at` (from the corner of the room).
    pub fn zoom(&mut self, at: Pos2, by: f32, bounds: Bounds) {
        let scale = (self.scale * by).clamp(bounds.scale.0, bounds.scale.1);
        self.shift = at.to_vec2() - (at.to_vec2() - self.shift) * (scale / self.scale);
        self.scale = scale;
        self.keep_inside(bounds);
    }

    pub fn drag(&mut self, by: Vec2, bounds: Bounds) {
        self.shift += by;
        self.keep_inside(bounds);
    }

    /// Brings `at`, a place in the diagram, to the middle.
    pub fn centre(&mut self, at: Pos2, bounds: Bounds) {
        self.shift = bounds.size / 2.0 - at.to_vec2() * self.scale;
        self.keep_inside(bounds);
    }

    fn keep_inside(&mut self, bounds: Bounds) {
        if bounds.whole {
            self.shift = self.shift.clamp(bounds.size * (1.0 - self.scale), Vec2::ZERO);
        }
    }

    pub fn apply(&self, at: Pos2) -> Pos2 {
        (at.to_vec2() * self.scale + self.shift).to_pos2()
    }
}

pub enum Shape {
    Box {
        rect: Rect,
        fill: Color32,
        edge: Option<(f32, Color32)>,
        round: f32,
    },
    Line {
        from: Pos2,
        to: Pos2,
        colour: Color32,
        width: f32,
    },
    /// A line that leaves towards the first of `bend` and comes in from the second.
    Curve {
        from: Pos2,
        bend: [Pos2; 2],
        to: Pos2,
        colour: Color32,
    },
    Dot {
        at: Pos2,
        radius: f32,
        colour: Color32,
        /// Which of the diagram's points it is.
        point: usize,
        /// Lit from above, as a ball is.
        round: bool,
    },
    Text {
        at: Pos2,
        align: Align2,
        size: f32,
        colour: Color32,
        text: String,
        /// How far it is turned around `at`, clockwise and in radians.
        turn: f32,
        /// A colour that keeps the lines under it from running through the letters.
        behind: Option<Color32>,
    },
    /// A word of its own around `at`.
    Word {
        at: Pos2,
        size: f32,
        /// How wide it is, whatever the font of a saved picture is.
        width: f32,
        bold: bool,
        colour: Color32,
        text: String,
        /// Clockwise and in radians.
        turn: f32,
        point: usize,
    },
}

/// A diagram to save.
pub struct Picture<'a> {
    pub size: Vec2,
    pub background: Color32,
    /// Where the shapes of `inside` show.
    pub clip: Rect,
    pub inside: &'a [Shape],
    pub around: &'a [Shape],
    /// What is said about a point the pointer is over.
    pub about: &'a dyn Fn(usize) -> String,
}

impl Picture<'_> {
    pub fn svg(&self) -> String {
        let mut out = String::new();
        let (w, h, p) = (self.size.x, self.size.y, self.clip);
        let _ = write!(out, r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}" font-family="sans-serif">"#);
        let _ = write!(out, r#"<clipPath id="plot"><rect x="{}" y="{}" width="{}" height="{}"/></clipPath>"#, p.left(), p.top(), p.width(), p.height());
        let _ = write!(out, r#"<rect width="{w}" height="{h}" fill="{}"/><g clip-path="url(#plot)">"#, hex(self.background));
        self.inside.iter().for_each(|s| self.write(&mut out, s));
        out.push_str("</g>");
        self.around.iter().for_each(|s| self.write(&mut out, s));
        out.push_str("</svg>");
        out
    }

    /// A web page with the picture.
    pub fn html(&self, title: &str) -> String {
        let (title, back) = (escape(title), hex(self.background));
        let head = format!(r#"<!DOCTYPE html><html><head><meta charset="utf-8"><title>{title}</title></head><body style="margin:0;background:{back}">"#);
        format!("{head}{}</body></html>\n", self.svg())
    }

    fn write(&self, out: &mut String, shape: &Shape) {
        let _ = match shape {
            Shape::Box { rect, fill, edge, round } => {
                let (thick, edge) = edge.unwrap_or((0.0, Color32::TRANSPARENT));
                let (x, y, w, h) = (rect.left(), rect.top(), rect.width(), rect.height());
                let (fill, see) = (hex(*fill), opacity(*fill));
                write!(
                    out,
                    r#"<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="{round}" fill="{fill}" fill-opacity="{see}" stroke="{}" stroke-width="{thick}"/>"#,
                    hex(edge)
                )
            }
            Shape::Line { from, to, colour, width } => {
                let (stroke, see) = (hex(*colour), opacity(*colour));
                let _ = write!(out, r#"<line x1="{:.1}" y1="{:.1}" x2="{:.1}" y2="{:.1}" "#, from.x, from.y, to.x, to.y);
                write!(out, r#"stroke="{stroke}" stroke-opacity="{see}" stroke-width="{width}"/>"#)
            }
            Shape::Curve { from, bend: [a, b], to, colour } => {
                let _ = write!(out, r#"<path d="M{:.1},{:.1}C{:.1},{:.1} {:.1},{:.1} "#, from.x, from.y, a.x, a.y, b.x, b.y);
                write!(out, r#"{:.1},{:.1}" fill="none" stroke="{}"/>"#, to.x, to.y, hex(*colour))
            }
            Shape::Dot { at, radius, colour, point, round } => {
                let about = escape(&(self.about)(*point));
                let shade = if *round { colour.lerp_to_gamma(Color32::BLACK, SHADED / 2.0) } else { *colour };
                let _ = write!(out, r#"<circle cx="{:.1}" cy="{:.1}" r="{radius}" fill="{}"><title>{about}</title></circle>"#, at.x, at.y, hex(shade));
                if *round {
                    let lit = *at + LIGHT * *radius;
                    let _ = write!(
                        out,
                        r##"<circle cx="{:.1}" cy="{:.1}" r="{:.1}" fill="#fff" fill-opacity="{LIT}" pointer-events="none"/>"##,
                        lit.x,
                        lit.y,
                        radius * 0.3
                    );
                }
                Ok(())
            }
            Shape::Text { at, align, size, colour, text, turn, behind } => {
                let anchor = match align.x() {
                    egui::Align::Min => "start",
                    egui::Align::Center => "middle",
                    egui::Align::Max => "end",
                };
                let base = if align.y() == egui::Align::Min { "hanging" } else { "central" };
                let _ = write!(out, r#"<text x="{:.1}" y="{:.1}" font-size="{size}" text-anchor="{anchor}" dominant-baseline="{base}""#, at.x, at.y);
                if *turn != 0.0 {
                    let _ = write!(out, r#" transform="rotate({:.1} {:.1} {:.1})""#, turn.to_degrees(), at.x, at.y);
                }
                if let Some(behind) = behind {
                    let _ = write!(out, r#" paint-order="stroke" stroke="{}" stroke-width="4""#, hex(*behind));
                }
                write!(out, r#" fill="{}" fill-opacity="{}">{}</text>"#, hex(*colour), opacity(*colour), escape(text))
            }
            Shape::Word { at, size, width, bold, colour, text, turn, point } => {
                let (weight, turn) = (if *bold { 700 } else { 400 }, turn.to_degrees());
                let _ = write!(out, r#"<text transform="translate({:.1} {:.1}) rotate({turn:.1})" font-size="{size:.1}" font-weight="{weight}""#, at.x, at.y);
                let _ = write!(out, r#" text-anchor="middle" dominant-baseline="central" textLength="{width:.1}" lengthAdjust="spacingAndGlyphs""#);
                let about = escape(&(self.about)(*point));
                write!(out, r#" fill="{}" fill-opacity="{}">{}<title>{about}</title></text>"#, hex(*colour), opacity(*colour), escape(text))
            }
        };
    }
}

fn hex(c: Color32) -> String {
    let [r, g, b, _] = c.to_srgba_unmultiplied();
    format!("#{r:02x}{g:02x}{b:02x}")
}

fn opacity(c: Color32) -> f32 {
    (f32::from(c.a()) / 2.55).round() / 100.0
}

/// Where the light falls on a ball, in parts of its radius, and how light it is there and dark at the edge.
const LIGHT: Vec2 = Vec2::new(-0.35, -0.4);
const LIT: f32 = 0.35;
const SHADED: f32 = 0.3;

/// A disc that looks like a ball: light where the light falls, dark around the edge.
fn ball(painter: &egui::Painter, at: Pos2, radius: f32, colour: Color32) {
    let edge = colour.lerp_to_gamma(Color32::BLACK, SHADED);
    painter.circle_filled(at, radius, edge);
    // Too small to see more of.
    if radius < 2.5 {
        return;
    }
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(at + LIGHT * radius, colour.lerp_to_gamma(Color32::WHITE, LIT));
    let sides = (radius as u32).clamp(12, 48);
    for i in 0..sides {
        // The disc under it has the smooth edge.
        mesh.colored_vertex(at + Vec2::angled(std::f32::consts::TAU * i as f32 / sides as f32) * (radius - 0.5), edge);
        mesh.add_triangle(0, i + 1, (i + 1) % sides + 1);
    }
    painter.add(mesh);
}

pub fn word_font(size: f32, bold: bool) -> egui::FontId {
    if bold { Theme::bold(size) } else { Theme::font(size) }
}

/// The nearest of a few sizes: every size drawn takes room among the letters kept ready.
fn near_size(size: f32) -> f32 {
    const STEP: f32 = 1.06;
    STEP.powf((size.max(1.0).ln() / STEP.ln()).round())
}

/// Draws shapes whose places count from `corner`.
pub fn paint(painter: &egui::Painter, corner: Pos2, shapes: &[Shape]) {
    let by = corner.to_vec2();
    for shape in shapes {
        match shape {
            Shape::Box { rect, fill, edge, round } => {
                let stroke = edge.map_or(Stroke::NONE, |(w, c)| Stroke::new(w, c));
                painter.rect(rect.translate(by), *round, *fill, stroke, StrokeKind::Middle);
            }
            Shape::Line { from, to, colour, width } => {
                painter.line_segment([*from + by, *to + by], Stroke::new(*width, *colour));
            }
            Shape::Curve { from, bend: [a, b], to, colour } => {
                let points = [*from + by, *a + by, *b + by, *to + by];
                painter.add(CubicBezierShape::from_points_stroke(points, false, Color32::TRANSPARENT, Stroke::new(1.0, *colour)));
            }
            Shape::Dot { at, radius, colour, round: true, .. } => ball(painter, *at + by, *radius, *colour),
            Shape::Dot { at, radius, colour, .. } => {
                painter.circle_filled(*at + by, *radius, *colour);
            }
            Shape::Text { at, align, size, colour, text, turn, behind } => {
                let galley = painter.layout_no_wrap(text.clone(), Theme::font(*size), *colour);
                // The text turns around its own corner, so that is put where the turn takes it.
                let (rect, turned) = (align.anchor_size(Pos2::ZERO, galley.size()), egui::emath::Rot2::from_angle(*turn));
                let there = |p: Pos2| *at + by + turned * p.to_vec2();
                if let Some(behind) = behind {
                    let corners = [rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom()].map(there).to_vec();
                    painter.add(egui::Shape::convex_polygon(corners, *behind, Stroke::NONE));
                }
                let corner = there(rect.min);
                painter.add(TextShape::new(corner, galley, *colour).with_angle(*turn));
            }
            Shape::Word { at, size, bold, colour, text, turn, .. } => {
                let galley = painter.layout_no_wrap(text.clone(), word_font(near_size(*size), *bold), *colour);
                let corner = *at + by - egui::emath::Rot2::from_angle(*turn) * (galley.size() / 2.0);
                painter.add(TextShape::new(corner, galley, *colour).with_angle(*turn));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2};

    #[test]
    fn a_chart_keeps_its_edges_and_a_plane_has_none() {
        let size = vec2(1000.0, 700.0);
        let (mut chart, mut plane) = (View::default(), View::default());
        chart.drag(vec2(50.0, 50.0), Bounds::chart(size));
        assert_eq!(chart, View::default());
        chart.zoom(pos2(0.0, 0.0), 1000.0, Bounds::chart(size));
        assert_eq!((chart.scale, chart.shift), (100.0, Vec2::ZERO));
        chart.zoom(pos2(0.0, 0.0), 0.0001, Bounds::chart(size));
        assert_eq!(chart, View::default());

        let bounds = Bounds::plane(size);
        plane.drag(vec2(50.0, 50.0), bounds);
        let under = pos2(300.0, 200.0);
        let before = (under.to_vec2() - plane.shift) / plane.scale;
        plane.zoom(under, 0.5, bounds);
        assert!((plane.apply(before.to_pos2()) - under).length() < 0.01, "what the pointer is on stays there");
        plane.centre(pos2(-900.0, 40.0), bounds);
        assert_eq!(plane.apply(pos2(-900.0, 40.0)), (size / 2.0).to_pos2());
    }
}
