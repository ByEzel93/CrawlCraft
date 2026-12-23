//! What the Content Cluster Diagram draws: points, axes, links and a legend as plain shapes, so that
//! the window and the saved picture are the same.

use std::collections::{HashMap, HashSet};

use crawlcraft_core::clusters::Point;
use egui::{Align2, Color32, Pos2, Rect, Vec2, pos2, vec2};
use serde::{Deserialize, Serialize};

use crate::i18n::{tr, tr_args};
use crate::picture::{Picture, Rgb, Shape, View, colour};
use crate::theme::Theme;

/// A set of colours groups take in turn.
pub struct Scheme {
    pub name: &'static str,
    pub colours: &'static [u32],
}

/// The schemes of ColorBrewer (Cynthia Brewer, Apache-2.0) and the ten colours of d3 (ISC).
pub const SCHEMES: [Scheme; 9] = [
    Scheme { name: "Category10", colours: &[0x1f77b4, 0xff7f0e, 0x2ca02c, 0xd62728, 0x9467bd, 0x8c564b, 0xe377c2, 0x7f7f7f, 0xbcbd22, 0x17becf] },
    Scheme { name: "Accent", colours: &[0x7fc97f, 0xbeaed4, 0xfdc086, 0xffff99, 0x386cb0, 0xf0027f, 0xbf5b17, 0x666666] },
    Scheme { name: "Dark2", colours: &[0x1b9e77, 0xd95f02, 0x7570b3, 0xe7298a, 0x66a61e, 0xe6ab02, 0xa6761d, 0x666666] },
    Scheme {
        name: "Paired",
        colours: &[0xa6cee3, 0x1f78b4, 0xb2df8a, 0x33a02c, 0xfb9a99, 0xe31a1c, 0xfdbf6f, 0xff7f00, 0xcab2d6, 0x6a3d9a, 0xffff99, 0xb15928],
    },
    Scheme { name: "Pastel1", colours: &[0xfbb4ae, 0xb3cde3, 0xccebc5, 0xdecbe4, 0xfed9a6, 0xffffcc, 0xe5d8bd, 0xfddaec, 0xf2f2f2] },
    Scheme { name: "Pastel2", colours: &[0xb3e2cd, 0xfdcdac, 0xcbd5e8, 0xf4cae4, 0xe6f5c9, 0xfff2ae, 0xf1e2cc, 0xcccccc] },
    Scheme { name: "Set1", colours: &[0xe41a1c, 0x377eb8, 0x4daf4a, 0x984ea3, 0xff7f00, 0xffff33, 0xa65628, 0xf781bf, 0x999999] },
    Scheme { name: "Set2", colours: &[0x66c2a5, 0xfc8d62, 0x8da0cb, 0xe78ac3, 0xa6d854, 0xffd92f, 0xe5c494, 0xb3b3b3] },
    Scheme { name: "Set3", colours: &[0x8dd3c7, 0xffffb3, 0xbebada, 0xfb8072, 0x80b1d3, 0xfdb462, 0xb3de69, 0xfccde5, 0xd9d9d9, 0xbc80bd, 0xccebc5, 0xffed6f] },
];

impl Scheme {
    pub fn rgb(&self) -> Vec<Rgb> {
        self.colours.iter().map(|c| [(c >> 16) as u8, (c >> 8) as u8, *c as u8]).collect()
    }
}

/// The colours of the diagram and whether it has a legend.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub legend: bool,
    /// The name of one of [`SCHEMES`].
    pub scheme: String,
    /// Its colours, as changed here.
    pub colours: Vec<Rgb>,
    pub unsegmented: Rgb,
    pub inlinks: Rgb,
    pub outlinks: Rgb,
    /// `None` follows the light or dark theme.
    pub background: Option<Rgb>,
    pub text: Option<Rgb>,
}

impl Default for Look {
    fn default() -> Self {
        let [first, ..] = &SCHEMES;
        Look {
            legend: true,
            scheme: first.name.into(),
            colours: first.rgb(),
            unsegmented: [0xff, 0, 0],
            inlinks: [0xab, 0xb7, 0xd8],
            outlinks: [0xff, 0x8d, 0x8d],
            background: None,
            text: None,
        }
    }
}

impl Look {
    pub fn background(&self) -> Color32 {
        self.background.map_or(Theme::c().surface, colour)
    }

    pub fn text(&self) -> Color32 {
        self.text.map_or(Theme::c().text, colour)
    }
}

/// The pages whose links are drawn, with the points at their other ends.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Links {
    pub inlinks: Option<Vec<usize>>,
    pub outlinks: Option<Vec<usize>>,
}

/// Everything to draw on a chart, from its top left corner.
pub struct Scene {
    /// Where points and links show.
    pub plot: Rect,
    pub inside: Vec<Shape>,
    /// The axes and the legend.
    pub around: Vec<Shape>,
    /// The legend's lines, with the group each hides or shows.
    pub keys: Vec<(Rect, usize)>,
}

pub struct Chart<'a> {
    pub points: &'a [Point],
    pub look: &'a Look,
    /// The segments' names and colours when the groups are segments; the first is for pages in none.
    pub segments: &'a [(String, Rgb)],
    pub hidden: &'a HashSet<usize>,
    pub links: &'a HashMap<usize, Links>,
    /// The point found, drawn large.
    pub found: Option<usize>,
}

const MARGIN: f32 = 40.0;
const LEGEND: f32 = 160.0;
const LEGEND_BOX: f32 = 140.0;
const DOT: f32 = 3.0;
pub const DOT_LARGE: f32 = 6.0;
const FONT: f32 = 12.0;
/// A longer name is cut short in the legend.
const NAME: usize = 15;

impl Chart<'_> {
    pub fn group_name(&self, group: usize) -> String {
        match self.segments.get(group) {
            Some((name, _)) => name.clone(),
            None => tr_args("Cluster {0}", &[&(group + 1).to_string()]),
        }
    }

    pub fn group_colour(&self, group: usize) -> Color32 {
        if !self.segments.is_empty() {
            let own = if group == 0 { None } else { self.segments.get(group).map(|s| s.1) };
            return colour(own.unwrap_or(self.look.unsegmented));
        }
        let place = group % self.look.colours.len().max(1);
        self.look.colours.get(place).copied().map_or(self.look.text(), colour)
    }

    pub fn shown(&self, point: &Point) -> bool {
        !self.hidden.contains(&point.group)
    }

    /// The groups in the legend: every segment, or the clusters there are.
    pub fn groups(&self) -> Vec<usize> {
        if self.segments.is_empty() {
            let there: std::collections::BTreeSet<usize> = self.points.iter().map(|p| p.group).collect();
            there.into_iter().collect()
        } else {
            (0..self.segments.len()).collect()
        }
    }

    /// Where the points show on a chart of this size.
    fn plot(&self, size: Vec2) -> Rect {
        let right = MARGIN + if self.look.legend { LEGEND } else { 0.0 };
        Rect::from_min_max(pos2(MARGIN, 0.0), pos2((size.x - right).max(MARGIN + 1.0), (size.y - MARGIN).max(1.0)))
    }

    /// The least and the most of an axis, with a twentieth of room at both ends.
    fn range(&self, of: impl Fn(&Point) -> f64) -> (f64, f64) {
        let least = self.points.iter().map(&of).fold(f64::INFINITY, f64::min);
        let most = self.points.iter().map(&of).fold(f64::NEG_INFINITY, f64::max);
        let room = if most > least { (most - least) * 0.05 } else { 1.0 };
        if self.points.is_empty() { (0.0, 1.0) } else { (least - room, most + room) }
    }

    /// Where each point is on the whole chart, not enlarged.
    pub fn places(&self, size: Vec2) -> Vec<Pos2> {
        let plot = self.plot(size);
        let (across, up) = (self.range(|p| p.x), self.range(|p| p.y));
        let part = |v: f64, (least, most): (f64, f64)| ((v - least) / (most - least)) as f32;
        self.points.iter().map(|p| pos2(plot.left() + part(p.x, across) * plot.width(), plot.bottom() - part(p.y, up) * (plot.height() - MARGIN))).collect()
    }

    pub fn scene(&self, size: Vec2, view: &View) -> Scene {
        let plot = self.plot(size);
        let mut scene = Scene { plot, inside: Vec::new(), around: Vec::new(), keys: Vec::new() };
        let places: Vec<Pos2> = self.places(size).into_iter().map(|p| view.apply(p)).collect();
        self.draw_links(&mut scene, &places);
        let text = self.look.text();
        let seen = plot.expand(DOT_LARGE);
        let dots = self.points.iter().zip(&places).enumerate().filter(|(_, (p, at))| self.shown(p) && seen.contains(**at));
        scene.inside.extend(dots.filter(|d| self.found != Some(d.0)).map(|(point, (p, at))| Shape::Dot {
            at: *at,
            radius: DOT,
            colour: self.group_colour(p.group),
            point,
        }));
        if let Some((point, at)) = self.found.and_then(|i| Some((i, *places.get(i)?))) {
            scene.inside.push(Shape::Dot { at, radius: DOT_LARGE, colour: text, point });
        }
        self.draw_axes(&mut scene, view, text);
        if self.look.legend {
            self.draw_legend(&mut scene, size, text);
        }
        scene
    }

    fn draw_links(&self, scene: &mut Scene, places: &[Pos2]) {
        let place = |i: usize| self.points.get(i).filter(|p| self.shown(p)).and_then(|_| places.get(i));
        let mut pages: Vec<_> = self.links.iter().collect();
        pages.sort_by_key(|p| p.0);
        for (&page, links) in pages {
            let Some(&to) = place(page) else { continue };
            for (others, shade) in [(&links.inlinks, self.look.inlinks), (&links.outlinks, self.look.outlinks)] {
                let ends = others.iter().flatten().filter_map(|&i| place(i));
                scene.inside.extend(ends.map(|&from| Shape::Line { from, to, colour: colour(shade) }));
            }
        }
    }

    fn draw_axes(&self, scene: &mut Scene, view: &View, colour: Color32) {
        let plot = scene.plot;
        let mut line = |from: Pos2, to: Pos2| scene.around.push(Shape::Line { from, to, colour });
        line(plot.left_bottom(), plot.right_bottom());
        line(pos2(plot.left(), MARGIN), plot.left_bottom());
        // The end of the scale at a place on the chart as it is seen.
        let value = |at: f32, shift: f32, start: f32, long: f32, (least, most): (f64, f64)| {
            let whole = (at - shift) / view.scale;
            least + f64::from((whole - start) / long) * (most - least)
        };
        let across = self.range(|p| p.x);
        let ends = [plot.left(), plot.right()].map(|x| value(x, view.shift.x, plot.left(), plot.width(), across));
        for (v, name) in ticks(ends) {
            let x = plot.left() + ((v - ends[0]) / (ends[1] - ends[0])) as f32 * plot.width();
            scene.around.push(Shape::Line { from: pos2(x, plot.bottom()), to: pos2(x, plot.bottom() + 6.0), colour });
            scene.around.push(Shape::Text {
                at: pos2(x, plot.bottom() + 9.0),
                align: Align2::CENTER_TOP,
                size: FONT,
                colour,
                text: name,
                turn: 0.0,
                behind: None,
            });
        }
        let up = self.range(|p| p.y);
        let tall = plot.height() - MARGIN;
        let ends = [plot.bottom(), MARGIN].map(|y| value(plot.bottom() - y, plot.bottom() * (1.0 - view.scale) - view.shift.y, 0.0, tall, up));
        for (v, name) in ticks(ends) {
            let y = plot.bottom() - ((v - ends[0]) / (ends[1] - ends[0])) as f32 * tall;
            scene.around.push(Shape::Line { from: pos2(plot.left() - 6.0, y), to: pos2(plot.left(), y), colour });
            scene.around.push(Shape::Text {
                at: pos2(plot.left() - 9.0, y),
                align: Align2::RIGHT_CENTER,
                size: FONT,
                colour,
                text: name,
                turn: 0.0,
                behind: None,
            });
        }
    }

    fn draw_legend(&self, scene: &mut Scene, size: Vec2, text: Color32) {
        const HEAD: f32 = 40.0;
        const FOOT: f32 = MARGIN + 20.0;
        let groups = self.groups();
        // Closer together when there are more than there is room for.
        let line = ((size.y - HEAD - FOOT - 10.0) / groups.len().max(1) as f32).min(20.0);
        let tall = HEAD + line * groups.len() as f32;
        let frame = Rect::from_min_size(pos2(size.x - LEGEND_BOX - MARGIN, size.y - tall - FOOT), vec2(LEGEND_BOX, tall));
        scene.around.push(Shape::Box { rect: frame, fill: self.look.background(), edge: Some((1.0, text)), round: 5.0 });
        let title = tr(if self.segments.is_empty() { "Clusters" } else { "Segments" });
        scene.around.push(Shape::Text {
            at: pos2(frame.center().x, frame.top() + 16.0),
            align: Align2::CENTER_CENTER,
            size: FONT,
            colour: text,
            text: title,
            turn: 0.0,
            behind: None,
        });
        for (i, group) in groups.into_iter().enumerate() {
            let y = frame.top() + HEAD - 3.0 + line * i as f32;
            let on = !self.hidden.contains(&group);
            let faded = |c: Color32| if on { c } else { c.gamma_multiply(0.4) };
            let square = Rect::from_center_size(pos2(frame.left() + 15.0, y), vec2(10.0, 10.0));
            let edge = if on { (2.0, Color32::BLACK) } else { (1.0, Color32::from_gray(0x99)) };
            scene.around.push(Shape::Box { rect: square, fill: faded(self.group_colour(group)), edge: Some(edge), round: 0.0 });
            let name = self.group_name(group);
            let short = if name.chars().count() > NAME { name.chars().take(NAME - 1).chain("...".chars()).collect() } else { name };
            scene.around.push(Shape::Text {
                at: pos2(frame.left() + 25.0, y),
                align: Align2::LEFT_CENTER,
                size: FONT,
                colour: faded(text),
                text: short,
                turn: 0.0,
                behind: None,
            });
            scene.keys.push((Rect::from_center_size(pos2(frame.center().x, y), vec2(LEGEND_BOX - 10.0, line)), group));
        }
    }

    /// The chart as a picture or, with it, a web page. Holding the pointer over a point shows its URL and group.
    pub fn saved(&self, size: Vec2, view: &View, picture: bool) -> String {
        let scene = self.scene(size, view);
        let about = |point: usize| self.points.get(point).map(|p| format!("{}\n{}", p.address, self.group_name(p.group))).unwrap_or_default();
        let whole = Picture { size, background: self.look.background(), clip: scene.plot, inside: &scene.inside, around: &scene.around, about: &about };
        if picture { whole.svg() } else { whole.html(&tr("Content Cluster Diagram")) }
    }
}

/// About ten round numbers between the ends of a scale, with how each is written.
fn ticks([least, most]: [f64; 2]) -> Vec<(f64, String)> {
    const WANTED: f64 = 10.0;
    let rough = (most - least) / WANTED;
    if !rough.is_finite() || rough <= 0.0 {
        return Vec::new();
    }
    let ten = 10f64.powf(rough.log10().floor());
    let step = ten
        * match rough / ten {
            r if r >= 50f64.sqrt() => 10.0,
            r if r >= 10f64.sqrt() => 5.0,
            r if r >= 2f64.sqrt() => 2.0,
            _ => 1.0,
        };
    let places = (-step.log10().floor()).max(0.0) as usize;
    // A mark at the very end counts, though dividing leaves it a hair outside.
    let (first, last) = ((least / step - 1e-9).ceil() as i64, (most / step + 1e-9).floor() as i64);
    // Never "-0".
    (first..=last).map(|i| i as f64 * step + 0.0).map(|v| (v, format!("{v:.places$}"))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::picture::Bounds;

    fn points() -> Vec<Point> {
        let at = |address: &str, x: f64, y: f64, group| Point { address: address.into(), x, y, group };
        vec![at("https://a.example/?a=1&b=2", -10.0, 0.0, 0), at("https://a.example/b", 10.0, 50.0, 1), at("https://a.example/c", 0.0, 25.0, 1)]
    }

    const SIZE: Vec2 = vec2(1000.0, 700.0);

    fn chart<'a>(points: &'a [Point], look: &'a Look, hidden: &'a HashSet<usize>, links: &'a HashMap<usize, Links>) -> Chart<'a> {
        Chart { points, look, segments: &[], hidden, links, found: None }
    }

    fn texts(scene: &Scene) -> Vec<&str> {
        scene.around.iter().filter_map(|s| if let Shape::Text { text, .. } = s { Some(text.as_str()) } else { None }).collect()
    }

    #[test]
    fn points_lie_inside_and_the_axes_agree_with_them() {
        let (points, look, hidden, links) = (points(), Look::default(), HashSet::new(), HashMap::new());
        let chart = chart(&points, &look, &hidden, &links);
        let mut near = View::default();
        near.zoom(pos2(400.0, 300.0), 4.0, Bounds::chart(SIZE));
        for view in [View::default(), near] {
            let scene = chart.scene(SIZE, &view);
            // The third page is at 0 across and 25 up: so are the marks with those numbers.
            let Some(Shape::Dot { at, .. }) = scene.inside.iter().find(|s| matches!(s, Shape::Dot { point: 2, .. })) else { panic!("drawn") };
            assert!(scene.plot.contains(*at));
            let mark = |name: f64, across: bool| {
                scene.around.iter().find_map(|s| match s {
                    Shape::Text { at, align, text, .. } if text.parse() == Ok(name) && (*align == Align2::CENTER_TOP) == across => Some(*at),
                    _ => None,
                })
            };
            assert!((mark(0.0, true).unwrap().x - at.x).abs() < 0.5, "{view:?}");
            assert!((mark(25.0, false).unwrap().y - at.y).abs() < 0.5, "{view:?}");
        }
    }

    #[test]
    fn a_hidden_group_goes_with_its_links() {
        let (points, look) = (points(), Look::default());
        let links = HashMap::from([(0, Links { inlinks: Some(vec![1, 2]), outlinks: None })]);
        let count = |hidden: &HashSet<usize>| {
            let scene = chart(&points, &look, hidden, &links).scene(SIZE, &View::default());
            let dots = scene.inside.iter().filter(|s| matches!(s, Shape::Dot { .. })).count();
            (dots, scene.inside.len() - dots, scene.keys.len())
        };
        assert_eq!(count(&HashSet::new()), (3, 2, 2));
        assert_eq!(count(&HashSet::from([1])), (1, 0, 2));
    }

    #[test]
    fn segments_have_their_own_names_and_colours() {
        let (points, look, hidden, links) = (points(), Look::default(), HashSet::new(), HashMap::new());
        let segments = [("None".to_string(), [0, 0, 0]), ("A segment with a long name".to_string(), [1, 2, 3])];
        let chart = Chart { segments: &segments, ..chart(&points, &look, &hidden, &links) };
        assert_eq!((chart.group_colour(0), chart.group_colour(1)), (Color32::RED, Color32::from_rgb(1, 2, 3)));
        assert!(texts(&chart.scene(SIZE, &View::default())).contains(&"A segment with..."));
    }

    #[test]
    fn the_picture_saved_is_well_formed() {
        let (points, look, hidden, links) = (points(), Look::default(), HashSet::new(), HashMap::new());
        let svg = chart(&points, &look, &hidden, &links).saved(SIZE, &View::default(), true);
        assert_eq!(svg.matches("<circle").count(), 3);
        assert!(svg.contains("a=1&amp;b=2") && svg.starts_with("<svg") && svg.ends_with("</svg>"));
    }

    #[test]
    fn marks_are_round_numbers() {
        let names = |ends| ticks(ends).into_iter().map(|t| t.1).collect::<Vec<_>>();
        assert_eq!(names([-0.3, 0.31]), ["-0.30", "-0.25", "-0.20", "-0.15", "-0.10", "-0.05", "0.00", "0.05", "0.10", "0.15", "0.20", "0.25", "0.30"]);
        assert_eq!(names([0.0, 100.0]).len(), 11);
        assert!(names([1.0, 1.0]).is_empty());
    }
}
