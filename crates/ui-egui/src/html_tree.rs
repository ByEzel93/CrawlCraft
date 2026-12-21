//! A page's HTML as a tree that opens and folds. Only the rows on screen are drawn.

use std::collections::HashSet;

use egui::text::{LayoutJob, TextFormat};
use egui::{Align2, Color32, Sense, Ui, pos2, vec2};

use crate::code_view::Ink;
use crate::i18n::tr;
use crate::theme::Theme;
use crate::widgets::{Glyph, icon_button, search_field, triangle_down, triangle_right};
use crawlcraft_core::dom::Dom;

const SIZE: f32 = 12.0;
const ROW: f32 = 18.0;
const INDENT: f32 = 14.0;
/// An element that holds only a text this short is one row.
const SHORT: usize = 80;
/// The longest text drawn in a row.
const MOST: usize = 400;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    /// All there is to it: a text, an element with nothing to open, or one that is folded.
    Whole,
    Open,
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Row {
    id: usize,
    depth: usize,
    part: Part,
}

#[derive(Default)]
pub struct HtmlTree {
    html: String,
    dom: Dom,
    open: HashSet<usize>,
    rows: Vec<Row>,
    marks: HashSet<usize>,
    search: String,
    searched: String,
    hits: Vec<usize>,
    hit: usize,
    /// A node to scroll to.
    jump: Option<usize>,
}

impl HtmlTree {
    /// Shows another page; the search stays.
    pub fn set(&mut self, html: String) {
        let dom = Dom::parse(&html);
        let open = dom.elements().filter(|&e| matches!(dom.node(e).tag.as_str(), "html" | "body")).collect();
        *self = HtmlTree { html, dom, open, search: std::mem::take(&mut self.search), ..HtmlTree::default() };
        self.lay_out();
        self.find();
        self.jump = None;
    }

    pub fn html(&self) -> &str {
        &self.html
    }

    pub fn dom(&self) -> &Dom {
        &self.dom
    }

    /// Marks these elements and shows the first.
    pub fn mark(&mut self, found: Vec<usize>) {
        for &id in &found {
            self.reveal(id);
        }
        self.jump = found.first().copied();
        self.marks = found.into_iter().collect();
        self.lay_out();
    }

    fn reveal(&mut self, id: usize) {
        self.open.extend(self.dom.ancestors(id));
    }

    /// The nodes under `id` that have a row, unless they are its only, short text.
    fn inside(&self, id: usize) -> Vec<usize> {
        let node = self.dom.node(id);
        let shown: Vec<usize> = node.children.iter().copied().filter(|&c| self.dom.is_element(c) || !self.dom.node(c).text.trim().is_empty()).collect();
        match shown.as_slice() {
            [only] if !self.dom.is_element(*only) && self.dom.node(*only).text.trim().chars().count() <= SHORT => Vec::new(),
            _ => shown,
        }
    }

    fn lay_out(&mut self) {
        let mut rows = Vec::new();
        // A stack of its own: a page can be nested deeper than a function may call itself.
        let mut todo: Vec<Row> = self.dom.node(0).children.iter().rev().map(|&id| Row { id, depth: 0, part: Part::Whole }).collect();
        while let Some(row) = todo.pop() {
            let text = !self.dom.is_element(row.id);
            if text && self.dom.node(row.id).text.trim().is_empty() {
                continue;
            }
            let inside = if row.part == Part::Close || text || !self.open.contains(&row.id) { Vec::new() } else { self.inside(row.id) };
            if inside.is_empty() {
                rows.push(row);
                continue;
            }
            rows.push(Row { part: Part::Open, ..row });
            todo.push(Row { part: Part::Close, ..row });
            todo.extend(inside.iter().rev().map(|&id| Row { id, depth: row.depth + 1, part: Part::Whole }));
        }
        self.rows = rows;
    }

    fn toggle(&mut self, id: usize) {
        if !self.open.remove(&id) {
            self.open.insert(id);
        }
        self.lay_out();
    }

    /// What a row says, in its colours.
    fn parts(&self, row: Row) -> Vec<(String, Ink)> {
        let node = self.dom.node(row.id);
        let cut = |t: &str| {
            let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
            if t.chars().count() > MOST { t.chars().take(MOST).chain(['…']).collect() } else { t }
        };
        if node.tag.is_empty() {
            return vec![(cut(&node.text), Ink::Text)];
        }
        let close = (format!("</{}>", node.tag), Ink::Tag);
        if row.part == Part::Close {
            return vec![close];
        }
        let mut out = vec![(format!("<{}", node.tag), Ink::Tag)];
        for (k, v) in &node.attrs {
            out.push((format!(" {k}"), Ink::Attribute));
            if !v.is_empty() {
                out.push((format!("=\"{}\"", cut(v)), Ink::Value));
            }
        }
        out.push((">".into(), Ink::Tag));
        if row.part == Part::Whole {
            let text = if !self.inside(row.id).is_empty() {
                "…".into()
            } else if node.children.is_empty() {
                cut(&node.text)
            } else {
                cut(&self.dom.text_of(row.id))
            };
            out.extend([(text, Ink::Text), close]);
        }
        out
    }

    fn find(&mut self) {
        self.searched.clone_from(&self.search);
        let sought = self.search.trim().to_lowercase();
        self.hit = 0;
        self.hits = if sought.is_empty() {
            Vec::new()
        } else {
            let has = |t: &str| t.to_lowercase().contains(&sought);
            (1..self.dom.nodes.len())
                .filter(|&id| {
                    let n = self.dom.node(id);
                    has(&n.text) || (!n.tag.is_empty() && (has(&format!("<{}", n.tag)) || n.attrs.iter().any(|(k, v)| has(&format!("{k}=\"{v}\"")))))
                })
                .collect()
        };
        self.show_hit();
    }

    fn show_hit(&mut self) {
        if let Some(&id) = self.hits.get(self.hit) {
            self.reveal(id);
            self.jump = Some(id);
            self.lay_out();
        }
    }

    fn step(&mut self, back: bool) {
        let n = self.hits.len();
        if n > 0 {
            self.hit = (self.hit + if back { n - 1 } else { 1 }) % n;
            self.show_hit();
        }
    }

    /// The row a node is in: its own, or its parent's when it is a short text.
    fn row_of(&self, id: usize) -> Option<usize> {
        let of = |id: usize| self.rows.iter().position(|r| r.id == id);
        of(id).or_else(|| of(self.dom.node(id).parent))
    }

    /// The search over the tree, and the tree; returns the element clicked.
    pub fn show(&mut self, ui: &mut Ui, id: &str) -> Option<usize> {
        ui.horizontal(|ui| {
            let field = search_field(ui, &mut self.search, 280.0, &format!("{id}_search"), &tr("Search..."));
            if self.search != self.searched {
                self.find();
            }
            if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                self.step(ui.input(|i| i.modifiers.shift));
                field.request_focus();
            }
            for (glyph, name, back) in [(Glyph::Up, "Previous", true), (Glyph::Down, "Next", false)] {
                if ui.add_enabled_ui(!self.hits.is_empty(), |ui| icon_button(ui, glyph, &tr(name))).inner.clicked() {
                    self.step(back);
                }
            }
            if !self.searched.trim().is_empty() {
                ui.label(format!("{}/{}", (self.hit + 1).min(self.hits.len()), self.hits.len()));
            }
        });
        ui.add_space(4.0);
        ui.painter().rect_filled(ui.available_rect_before_wrap(), 0.0, Theme::c().surface);
        let mut area = egui::ScrollArea::both().id_salt(id).auto_shrink(false);
        if let Some(row) = self.jump.take().and_then(|id| self.row_of(id)) {
            area = area.vertical_scroll_offset((row as f32 * ROW - ui.available_height() / 2.0).max(0.0)).horizontal_scroll_offset(0.0);
        }
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        let (mut clicked, mut toggled) = (None, None);
        area.show_rows(ui, ROW, self.rows.len(), |ui, shown| {
            for &row in self.rows.get(shown).unwrap_or_default() {
                let left = 16.0 + row.depth as f32 * INDENT;
                let text = ui.painter().layout_job(self.job(row));
                let width = (left + text.size().x + 8.0).max(ui.available_width());
                let (rect, resp) = ui.allocate_exact_size(vec2(width, ROW), Sense::click());
                let p = ui.painter();
                if self.marks.contains(&row.id) {
                    p.rect_filled(rect, 0.0, Theme::selection_on(Theme::c().surface));
                } else if resp.hovered() {
                    p.rect_filled(rect, 0.0, Theme::row_hover(Theme::c().surface));
                }
                let folds = row.part == Part::Open || (row.part == Part::Whole && self.dom.is_element(row.id) && !self.inside(row.id).is_empty());
                let at = pos2(rect.left() + left - 8.0, rect.center().y);
                if folds {
                    let draw = if row.part == Part::Open { triangle_down } else { triangle_right };
                    draw(p, at, 4.0, Theme::c().text_muted);
                }
                let said = text.text().to_string();
                p.galley(Align2::LEFT_CENTER.anchor_size(pos2(rect.left() + left, rect.center().y), text.size()).min, text, Theme::c().text);
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TreeItem, true, &said));
                let on_arrow = resp.interact_pointer_pos().is_some_and(|at| at.x < rect.left() + left);
                if folds && (resp.double_clicked() || (resp.clicked() && on_arrow)) {
                    toggled = Some(row.id);
                } else if resp.clicked() {
                    clicked = Some(if self.dom.is_element(row.id) { row.id } else { self.dom.node(row.id).parent });
                }
                resp.context_menu(|ui| {
                    if ui.button(tr("Copy Element")).clicked() {
                        ui.copy_text(self.dom.outer_html(row.id));
                        ui.close();
                    }
                });
            }
        });
        if let Some(id) = toggled {
            self.toggle(id);
        }
        clicked.filter(|&id| self.dom.is_element(id))
    }

    fn job(&self, row: Row) -> LayoutJob {
        let mut job = LayoutJob::default();
        let sought = self.searched.trim().to_lowercase();
        let current = self.hits.get(self.hit) == Some(&row.id);
        for (text, ink) in self.parts(row) {
            let low = text.to_lowercase();
            // Where lower case has another length, places in it aren't places in the text.
            let found = if sought.is_empty() || low.len() != text.len() { Vec::new() } else { low.match_indices(&sought).map(|(at, _)| at).collect() };
            let mut add = |part: Option<&str>, hit: bool| {
                let (color, background) = match (hit, current) {
                    (true, true) => (Theme::c().text_on_accent, Theme::accent()),
                    (true, false) => (ink.colour(), Theme::selection()),
                    _ => (ink.colour(), Color32::TRANSPARENT),
                };
                job.append(part.unwrap_or_default(), 0.0, TextFormat { font_id: Theme::mono(SIZE), color, background, ..Default::default() });
            };
            let mut from = 0;
            for at in found {
                add(text.get(from..at), false);
                add(text.get(at..at + sought.len()), true);
                from = at + sought.len();
            }
            add(text.get(from..), false);
        }
        job
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(t: &HtmlTree) -> Vec<String> {
        t.rows.iter().map(|&r| format!("{}{}", " ".repeat(r.depth), t.parts(r).into_iter().map(|p| p.0).collect::<String>())).collect()
    }

    #[test]
    fn a_page_opens_down_to_what_is_looked_for() {
        let mut t = HtmlTree::default();
        t.set("<html><head><title>T</title></head><body><div class=\"a\"><p>One</p><p>Two <b>big</b></p></div></body></html>".into());
        assert_eq!(lines(&t), ["<html>", " <head>…</head>", " <body>", "  <div class=\"a\">…</div>", " </body>", "</html>"]);
        t.search = "BIG".into();
        t.find();
        assert_eq!(lines(&t)[4..9], ["   <p>One</p>", "   <p>", "    Two", "    <b>big</b>", "   </p>"]);
        assert_eq!(t.row_of(t.hits[0]), Some(7), "a short text is on its element's row");
        let one = t.dom.select("p").expect("selector")[0];
        t.toggle(t.dom.node(one).parent);
        t.mark(vec![one]);
        assert!(lines(&t).contains(&"   <p>One</p>".to_string()), "what is marked is opened");
        let deep = format!("{}x{}", "<div>".repeat(50_000), "</div>".repeat(50_000));
        t.set(deep);
        assert!(!t.rows.is_empty());
    }
}
