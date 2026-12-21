//! A read-only view of a long text: line numbers, HTML colours, wrapping and search. Only the lines
//! on screen are drawn, so a page of several megabytes scrolls as well as a short one.

use std::collections::HashMap;
use std::ops::Range;

use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, Sense, Ui, vec2};

use crate::i18n::tr_args;
use crate::theme::Theme;
use crawlcraft_core::compare;

const SIZE: f32 = 12.0;
/// The most places a search lists.
const MAX_HITS: usize = 10_000;

/// What a part of HTML is, for its colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ink {
    Text,
    Tag,
    Attribute,
    Value,
    Comment,
}

impl Ink {
    pub fn colour(self) -> Color32 {
        let c = Theme::c();
        match self {
            Ink::Text => c.text,
            Ink::Tag => c.link_blue,
            Ink::Attribute => c.orange,
            Ink::Value => c.serp_green,
            Ink::Comment => c.text_muted,
        }
    }
}

/// A row on screen: a line, or a part of one too long for the width.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Row {
    /// The line's number from 1, or 0 for the rest of a line.
    number: usize,
    start: usize,
    end: usize,
}

#[derive(Default)]
pub struct CodeText {
    text: String,
    /// Where each colour begins.
    inks: Vec<(usize, Ink)>,
    /// The rows for a width in characters.
    rows: (usize, Vec<Row>),
    lines: usize,
    pub search: String,
    searched: String,
    hits: Vec<Range<usize>>,
    hit: usize,
    /// Scroll to the current hit.
    jump: bool,
    /// A new text begins at its top.
    top: bool,
}

impl CodeText {
    /// Shows another text; the search stays.
    pub fn set(&mut self, text: String, html: bool) {
        let search = std::mem::take(&mut self.search);
        let inks = if html { inks(&text) } else { Vec::new() };
        *self = CodeText { lines: text.lines().count(), text, inks, search, top: true, ..Default::default() };
        self.find();
        self.jump = false;
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// Which hit is shown, and how many there are.
    pub fn found(&self) -> (usize, usize) {
        if self.hits.is_empty() { (0, 0) } else { (self.hit + 1, self.hits.len()) }
    }

    /// Looks for the search text again when it changed.
    pub fn find(&mut self) {
        if self.search != self.searched {
            self.searched.clone_from(&self.search);
            self.hits = hits(&self.text, &self.search);
            (self.hit, self.jump) = (0, true);
        }
    }

    /// Marks one part of the text and scrolls to it.
    pub fn mark(&mut self, part: Range<usize>) {
        self.search.clear();
        self.searched.clear();
        (self.hits, self.hit, self.jump) = (vec![part], 0, true);
    }

    /// Goes to the next hit, or the one before.
    pub fn step(&mut self, forward: bool) {
        let n = self.hits.len();
        if n > 0 {
            self.hit = (self.hit + if forward { 1 } else { n - 1 }) % n;
            self.jump = true;
        }
    }

    pub fn show(&mut self, ui: &mut Ui, id: impl egui::AsIdSalt) {
        let (letter, height) = letter(ui);
        let digits = self.lines.max(1).ilog10() as f32 + 1.0;
        let margin = digits * letter + 16.0;
        let columns = ((ui.available_width() - margin - 20.0) / letter).max(20.0) as usize;
        if self.rows.0 != columns {
            self.rows = (columns, wrap(&self.text, columns, false));
        }
        let mut area = egui::ScrollArea::vertical().id_salt(id).auto_shrink(false);
        if std::mem::take(&mut self.top) {
            area = area.vertical_scroll_offset(0.0);
        }
        if std::mem::take(&mut self.jump)
            && let Some(hit) = self.hits.get(self.hit)
        {
            let row = self.rows.1.partition_point(|r| r.end <= hit.start);
            area = area.vertical_scroll_offset((row as f32 * height - ui.available_height() / 2.0).max(0.0));
        }
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        area.show_rows(ui, height, self.rows.1.len(), |ui, shown| {
            for row in self.rows.1.get(shown).unwrap_or_default() {
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(margin, height), Sense::hover());
                    if row.number > 0 {
                        let at = rect.right_center() - vec2(10.0, 0.0);
                        ui.painter().text(at, egui::Align2::RIGHT_CENTER, row.number.to_string(), Theme::mono(SIZE), Theme::c().text_disabled);
                    }
                    ui.add(egui::Label::new(self.line(row.start..row.end)).extend());
                });
            }
        });
    }

    /// A part of the text with its colours, the hits marked.
    fn line(&self, part: Range<usize>) -> LayoutJob {
        let mut job = LayoutJob::default();
        let mut cuts = vec![part.start, part.end];
        let first = self.inks.partition_point(|i| i.0 <= part.start).saturating_sub(1);
        cuts.extend(
            self.inks.get(first.min(self.inks.len())..).unwrap_or_default().iter().map(|i| i.0).take_while(|&at| at < part.end).filter(|&at| at > part.start),
        );
        let from = self.hits.partition_point(|h| h.end <= part.start);
        let hits = || self.hits.get(from..).unwrap_or_default().iter().enumerate().take_while(|(_, h)| h.start < part.end);
        cuts.extend(hits().flat_map(|(_, h)| [h.start, h.end]).filter(|at| part.contains(at)));
        cuts.sort_unstable();
        cuts.dedup();
        for w in cuts.windows(2) {
            let &[start, end] = w else { continue };
            let ink = self.inks.get(..self.inks.partition_point(|i| i.0 <= start)).unwrap_or_default().last().map_or(Ink::Text, |i| i.1);
            let (color, background) = match hits().find(|(_, h)| h.contains(&start)) {
                Some((i, _)) if from + i == self.hit => (Theme::c().text_on_accent, Theme::accent()),
                Some(_) => (ink.colour(), Theme::selection()),
                None => (ink.colour(), Color32::TRANSPARENT),
            };
            job.append(self.text.get(start..end).unwrap_or_default(), 0.0, TextFormat { font_id: Theme::mono(SIZE), color, background, ..Default::default() });
        }
        job
    }
}

/// The width of a letter and the height of a line.
fn letter(ui: &Ui) -> (f32, f32) {
    let size = ui.painter().layout_no_wrap("0".repeat(20), Theme::mono(SIZE), Color32::BLACK).size();
    (size.x / 20.0, size.y.ceil())
}

/// A text cut into rows of at most `columns` characters, `between_words` where there are spaces.
fn wrap(text: &str, columns: usize, between_words: bool) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut at = 0;
    for (i, line) in text.split('\n').enumerate() {
        let line_end = at + line.trim_end_matches('\r').len();
        let mut number = i + 1;
        let mut start = at;
        loop {
            let mut end = text[start..line_end].char_indices().nth(columns).map_or(line_end, |(n, _)| start + n);
            if between_words
                && end < line_end
                && let Some(space) = text[start..end].rfind(' ')
            {
                end = start + space + 1;
            }
            rows.push(Row { number, start, end });
            (number, start) = (0, end);
            if end == line_end {
                break;
            }
        }
        at += line.len() + 1;
    }
    rows
}

/// Where `needle` stands in `text`, in any case.
fn hits(text: &str, needle: &str) -> Vec<Range<usize>> {
    let needle: Vec<char> = needle.chars().flat_map(char::to_lowercase).collect();
    let Some(&first) = needle.first() else { return Vec::new() };
    let mut out: Vec<Range<usize>> = Vec::new();
    for (at, c) in text.char_indices() {
        if out.len() == MAX_HITS {
            break;
        }
        if c.to_lowercase().next() != Some(first) || out.last().is_some_and(|h| at < h.end) {
            continue;
        }
        let mut wanted = needle.iter();
        let mut end = at;
        for c in text[at..].chars() {
            if wanted.as_slice().is_empty() || !c.to_lowercase().all(|l| wanted.next() == Some(&l)) {
                break;
            }
            end += c.len_utf8();
            if wanted.as_slice().is_empty() {
                out.push(at..end);
            }
        }
    }
    out
}

/// Where the colours of a page's HTML begin.
fn inks(html: &str) -> Vec<(usize, Ink)> {
    let mut out = vec![(0, Ink::Text)];
    let mut at = 0;
    while let Some(open) = html[at..].find('<').map(|i| at + i) {
        let rest = &html[open..];
        if rest.starts_with("<!--") {
            let end = rest.find("-->").map_or(html.len(), |i| open + i + 3);
            out.extend([(open, Ink::Comment), (end, Ink::Text)]);
            at = end;
            continue;
        }
        if !rest[1..].starts_with(|c: char| c.is_ascii_alphabetic() || matches!(c, '/' | '!')) {
            at = open + 1;
            continue;
        }
        let (end, name) = tag(html, open, &mut out);
        at = end;
        // What a script or style holds is no HTML.
        if matches!(name.as_str(), "script" | "style") {
            let closing = format!("</{name}");
            at = html
                .as_bytes()
                .get(end..)
                .unwrap_or_default()
                .windows(closing.len())
                .position(|w| w.eq_ignore_ascii_case(closing.as_bytes()))
                .map_or(html.len(), |i| end + i);
        }
    }
    out
}

/// Colours the tag that begins at `open`; returns where it ends and its name in lower case.
fn tag(html: &str, open: usize, out: &mut Vec<(usize, Ink)>) -> (usize, String) {
    let body = &html[open + 1..];
    let name_end = body.find(|c: char| c.is_whitespace() || c == '>').unwrap_or(body.len());
    let name = body[..name_end].to_ascii_lowercase();
    out.push((open, Ink::Tag));
    let mut quote = None;
    let mut ink = Ink::Tag;
    let mut paint = |out: &mut Vec<(usize, Ink)>, at: usize, now: Ink| {
        if now != ink {
            out.push((at, now));
            ink = now;
        }
    };
    let mut after_equals = false;
    for (i, c) in body[name_end..].char_indices() {
        let at = open + 1 + name_end + i;
        match (quote, c) {
            (Some(q), _) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '>') => {
                paint(out, at, Ink::Tag);
                out.push((at + 1, Ink::Text));
                return (at + 1, name);
            }
            (None, '"' | '\'') if after_equals => {
                paint(out, at, Ink::Value);
                (quote, after_equals) = (Some(c), false);
            }
            (None, '=') => {
                paint(out, at, Ink::Tag);
                after_equals = true;
            }
            (None, c) if c.is_whitespace() => {}
            (None, _) if after_equals => {
                paint(out, at, Ink::Value);
                after_equals = false;
            }
            // The rest of a value without quotes reads on as a value.
            (None, _) => {
                let continues = html[..at].ends_with(|b: char| !b.is_whitespace() && b != '"' && b != '\'');
                if !(continues && out.last().is_some_and(|l| l.1 == Ink::Value)) {
                    paint(out, at, Ink::Attribute);
                }
            }
        }
    }
    (html.len(), name)
}

/// The words that differ in each pair of changed lines.
fn words(rows: &[compare::Row], old: &[&str], new: &[&str]) -> HashMap<(usize, usize), [Vec<Range<usize>>; 2]> {
    let pairs = rows.iter().filter_map(|r| if let compare::Row::Changed(Some(i), Some(j)) = *r { Some((i, j)) } else { None });
    pairs.filter_map(|(i, j)| Some(((i, j), compare::words(old.get(i).copied()?, new.get(j).copied()?)))).collect()
}

/// A part of a line, with `marks` in the line on a colour of their own.
fn marked(line: &str, part: &Range<usize>, marks: &[Range<usize>], colour: Color32) -> LayoutJob {
    let mut job = LayoutJob::default();
    let mut add = |range: Range<usize>, background| {
        if !range.is_empty() {
            job.append(&line[range], 0.0, TextFormat { font_id: Theme::mono(SIZE), color: Theme::c().text, background, ..Default::default() });
        }
    };
    let mut at = part.start;
    for m in marks.iter().filter(|m| m.start < part.end && m.end > part.start) {
        let (from, to) = (m.start.max(at), m.end.min(part.end));
        add(at..from, Color32::TRANSPARENT);
        add(from..to, colour);
        at = to;
    }
    add(at..part.end, Color32::TRANSPARENT);
    job
}

/// Two texts beside each other, row by row, with their changes marked.
#[derive(Default)]
pub struct Comparison {
    sides: [Vec<String>; 2],
    rows: Vec<compare::Row>,
    /// The words that differ in each changed pair of lines.
    words: HashMap<(usize, usize), [Vec<Range<usize>>; 2]>,
    /// Text for reading: lines break between words.
    prose: bool,
    /// The rows cut for a width in characters.
    cut: (usize, Vec<Cut>),
}

/// A row on screen.
enum Cut {
    /// Unchanged lines left out here.
    Gap(usize),
    /// A line of each side, and the part of it.
    Pair { parts: [Option<(usize, Range<usize>)>; 2], changed: bool },
}

impl Comparison {
    /// What differs between two versions of a page, with a few lines around each change.
    pub fn new(old: &str, new: &str, html: bool) -> Self {
        let sides = [old, new].map(|text| {
            let lines = if html { compare::tag_lines(text) } else { text.lines().collect() };
            lines.into_iter().map(str::to_string).collect::<Vec<String>>()
        });
        let [a, b] = sides.each_ref().map(|side| side.iter().map(String::as_str).collect::<Vec<_>>());
        let rows = compare::rows(&a, &b, Some(compare::AROUND));
        Comparison { words: words(&rows, &a, &b), sides, rows, prose: false, cut: Default::default() }
    }

    /// Two texts in full, with what differs marked.
    pub fn of_texts(old: &str, new: &str) -> Self {
        let [a, b] = [old, new].map(|text| text.lines().collect::<Vec<_>>());
        let rows = compare::rows(&a, &b, None);
        let words = words(&rows, &a, &b);
        Comparison { words, rows, prose: true, sides: [a, b].map(|side| side.into_iter().map(str::to_string).collect()), cut: Default::default() }
    }

    /// Two texts in full beside each other, with nothing marked.
    pub fn beside(texts: [&str; 2]) -> Self {
        let mut sides = texts.map(|text| text.lines().map(str::to_string).collect::<Vec<_>>());
        let lines = sides.iter().map(Vec::len).max().unwrap_or_default();
        sides.iter_mut().for_each(|side| side.resize(lines, String::new()));
        Comparison { words: Default::default(), rows: (0..lines).map(|i| compare::Row::Same(i, i)).collect(), prose: true, sides, cut: Default::default() }
    }

    /// The width of one side of a comparison drawn in `width`.
    pub fn side_width(width: f32) -> f32 {
        (width - 14.0) / 2.0
    }

    /// Nothing differs.
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    fn cut(&self, columns: usize) -> Vec<Cut> {
        let mut out = Vec::new();
        for row in &self.rows {
            let (lines, changed) = match *row {
                compare::Row::Gap(n) => {
                    out.push(Cut::Gap(n));
                    continue;
                }
                compare::Row::Same(i, j) => ([Some(i), Some(j)], false),
                compare::Row::Changed(i, j) => ([i, j], true),
            };
            let parts = [0, 1].map(|side| -> Option<(usize, Vec<Row>)> {
                let n = lines.get(side).copied().flatten()?;
                let text = self.sides.get(side)?.get(n)?;
                Some((n, wrap(text, columns, self.prose)))
            });
            let tallest = parts.iter().flatten().map(|(_, rows)| rows.len()).max().unwrap_or(0);
            out.extend(
                (0..tallest).map(|k| Cut::Pair {
                    parts: parts.each_ref().map(|p| p.as_ref().and_then(|(n, rows)| rows.get(k).map(|r| (*n, r.start..r.end)))),
                    changed,
                }),
            );
        }
        out
    }

    pub fn show(&mut self, ui: &mut Ui) {
        let (letter, height) = letter(ui);
        let half = Self::side_width(ui.available_width());
        let columns = ((half - 12.0) / letter).max(20.0) as usize;
        if self.cut.0 != columns {
            self.cut = (columns, self.cut(columns));
        }
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        let [tints, strong] = [0.12, 0.35].map(|part| [Theme::c().danger, Theme::c().serp_green].map(|c| c.gamma_multiply(part)));
        egui::ScrollArea::vertical().id_salt("source_changes").auto_shrink(false).show_rows(ui, height, self.cut.1.len(), |ui, shown| {
            for row in self.cut.1.get(shown).unwrap_or_default() {
                ui.horizontal(|ui| match row {
                    Cut::Gap(n) => {
                        let (rect, _) = ui.allocate_exact_size(vec2(half * 2.0, height), Sense::hover());
                        ui.painter().rect_filled(rect, 0.0, Theme::c().header);
                        let text = tr_args("{0} unchanged lines", &[&n.to_string()]);
                        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, text, Theme::font(11.0), Theme::c().text_muted);
                    }
                    Cut::Pair { parts, changed } => {
                        let pair = parts.each_ref().map(|p| p.as_ref().map(|(line, _)| *line));
                        let words = if let ([Some(i), Some(j)], true) = (pair, *changed) { self.words.get(&(i, j)) } else { None };
                        for (side, part) in parts.iter().enumerate() {
                            let (rect, _) = ui.allocate_exact_size(vec2(half, height), Sense::hover());
                            let Some((line, part)) = part else { continue };
                            let Some(text) = self.sides.get(side).and_then(|s| s.get(*line)) else { continue };
                            if *changed && let Some(tint) = tints.get(side) {
                                ui.painter().rect_filled(rect.with_max_x(rect.right() - 2.0), 0.0, *tint);
                            }
                            let marks = words.and_then(|w| w.get(side)).map_or(&[][..], |w| w.as_slice());
                            let colour = strong.get(side).copied().unwrap_or(Color32::TRANSPARENT);
                            let job = marked(text, part, marks, colour);
                            let text = ui.painter().layout_job(job);
                            ui.painter().galley(rect.left_top() + vec2(6.0, 0.0), text, Theme::c().text);
                        }
                    }
                });
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_lines_are_cut_into_rows_that_hold_the_whole_text() {
        let text = "çok uzun bir satır\r\n\nson";
        let rows = wrap(text, 7, false);
        assert_eq!(rows.iter().map(|r| r.number).collect::<Vec<_>>(), [1, 0, 0, 2, 3]);
        assert_eq!(rows.iter().map(|r| &text[r.start..r.end]).collect::<String>(), "çok uzun bir satırson");
        let rows = wrap("çok uzun birkelimedir", 7, true);
        assert_eq!(rows.iter().map(|r| &"çok uzun birkelimedir"[r.start..r.end]).collect::<Vec<_>>(), ["çok ", "uzun ", "birkeli", "medir"]);
    }

    #[test]
    fn a_search_finds_text_in_any_case() {
        let text = "Çay <B>ÇAY</B> çay aAaA";
        assert_eq!(hits(text, "çay").len(), 3);
        assert_eq!(hits(text, "aa").len(), 2, "hits don't overlap");
        assert!(hits(text, "").is_empty() && hits(text, "çayy").is_empty());
        let mut code = CodeText::default();
        code.set(text.into(), true);
        code.search = "çay".into();
        code.find();
        code.step(false);
        assert_eq!(code.found(), (3, 3));
        code.step(true);
        assert_eq!(code.found(), (1, 3));
    }

    #[test]
    fn html_gets_its_colours() {
        let html = "<p class=\"a b\" id=x>1 < 2</p><!-- <i> --><SCRIPT>if (a<b) {}</SCRIPT>";
        let found = inks(html);
        let at = |text: &str| {
            let at = html.find(text).unwrap();
            found.iter().rev().find(|i| i.0 <= at).unwrap().1
        };
        assert_eq!((at("p class"), at("class"), at("a b"), at("id"), at("x>")), (Ink::Tag, Ink::Attribute, Ink::Value, Ink::Attribute, Ink::Value));
        assert_eq!((at("1 < 2"), at("< 2"), at("<i>"), at("<b)"), at("</SCRIPT")), (Ink::Text, Ink::Text, Ink::Comment, Ink::Text, Ink::Tag));
    }
}
