//! A page's Markdown as it reads: headings, lists, quotes, code and tables.

use egui::text::{LayoutJob, TextFormat};
use egui::{Ui, vec2};

use crate::theme::Theme;

const SIZE: f32 = 13.0;

pub fn show(ui: &mut Ui, text: &str) {
    ui.spacing_mut().item_spacing = vec2(6.0, 5.0);
    let mut lines = text.lines().peekable();
    let mut tables = 0;
    while let Some(line) = lines.next() {
        let trimmed = line.trim_start();
        let depth = ((line.len() - trimmed.len()) / 2) as f32;
        if trimmed.starts_with("```") {
            let code: Vec<&str> = lines.by_ref().take_while(|l| !l.trim_start().starts_with("```")).collect();
            egui::Frame::new().fill(Theme::c().header).inner_margin(6.0).show(ui, |ui| ui.label(egui::RichText::new(code.join("\n")).font(Theme::mono(12.0))));
        } else if trimmed.starts_with('|') {
            let mut rows = vec![trimmed];
            while let Some(row) = lines.next_if(|l| l.trim_start().starts_with('|')) {
                rows.push(row.trim_start());
            }
            tables += 1;
            table(ui, &rows, tables);
        } else if let Some(level) = heading(trimmed) {
            ui.add_space(4.0);
            ui.label(inline(trimmed[level..].trim(), [22.0, 18.0, 16.0, 14.0][(level - 1).min(3)], true));
        } else if matches!(trimmed, "---" | "***" | "___") {
            ui.separator();
        } else if let Some(quote) = trimmed.strip_prefix('>') {
            ui.horizontal_top(|ui| {
                ui.add_space(6.0);
                let resp = ui.label(inline(quote.trim(), SIZE, false));
                ui.painter().vline(resp.rect.left() - 8.0, resp.rect.y_range(), egui::Stroke::new(3.0, Theme::c().border));
            });
        } else if let Some((mark, rest)) = item(trimmed) {
            ui.horizontal_top(|ui| {
                ui.add_space(14.0 + depth * 14.0);
                ui.label(mark);
                ui.add(egui::Label::new(inline(rest, SIZE, false)).wrap());
            });
        } else if !trimmed.is_empty() {
            ui.label(inline(trimmed, SIZE, false));
        }
    }
}

/// The level of a heading, 1 to 6.
fn heading(line: &str) -> Option<usize> {
    let level = line.bytes().take_while(|b| *b == b'#').count();
    ((1..=6).contains(&level) && line[level..].starts_with(' ')).then_some(level)
}

/// A list item's mark and its text.
fn item(line: &str) -> Option<(String, &str)> {
    if let Some(rest) = ["- ", "* ", "+ "].iter().find_map(|m| line.strip_prefix(m)) {
        return Some(("•".into(), rest));
    }
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    let rest = line[digits..].strip_prefix(". ")?;
    (digits > 0).then(|| (format!("{}.", &line[..digits]), rest))
}

fn table(ui: &mut Ui, rows: &[&str], id: usize) {
    egui::Grid::new(("markdown_table", id)).striped(true).spacing(vec2(16.0, 4.0)).show(ui, |ui| {
        for (i, row) in rows.iter().enumerate() {
            // The line under the heading row only says how columns are aligned.
            if i == 1 && row.chars().all(|c| matches!(c, '|' | '-' | ':' | ' ')) {
                continue;
            }
            for cell in cells(row) {
                ui.label(inline(&cell, SIZE, i == 0));
            }
            ui.end_row();
        }
    });
}

/// A table row's cells; `\|` is no border.
fn cells(row: &str) -> Vec<String> {
    let row = row.trim().trim_start_matches('|').replace("\\|", "\u{1}");
    row.strip_suffix('|').unwrap_or(&row).split('|').map(|c| c.trim().replace('\u{1}', "|")).collect()
}

/// A line's text with its bold, code and links.
fn inline(text: &str, size: f32, bold: bool) -> LayoutJob {
    let mut job = LayoutJob::default();
    let c = Theme::c();
    for (piece, kind) in pieces(text) {
        let (font_id, color) = match kind {
            Kind::Plain if bold => (Theme::bold(size), c.text),
            Kind::Plain => (Theme::font(size), c.text),
            Kind::Bold => (Theme::bold(size), c.text),
            Kind::Code => (Theme::mono(size - 1.0), c.text_muted),
            Kind::Link => (if bold { Theme::bold(size) } else { Theme::font(size) }, c.link_blue),
        };
        job.append(&piece, 0.0, TextFormat { font_id, color, ..Default::default() });
    }
    job
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Plain,
    Bold,
    Code,
    Link,
}

fn pieces(text: &str) -> Vec<(String, Kind)> {
    let mut out: Vec<(String, Kind)> = Vec::new();
    let mut plain = String::new();
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let special = if let Some(after) = rest.strip_prefix("**") {
            after.split_once("**").map(|(inside, after)| (inside.to_string(), Kind::Bold, after))
        } else if let Some(after) = rest.strip_prefix('`') {
            after.split_once('`').map(|(inside, after)| (inside.to_string(), Kind::Code, after))
        } else if rest.starts_with('[') || rest.starts_with("![") {
            link(rest).map(|(name, after)| (name, Kind::Link, after))
        } else {
            None
        };
        if let Some((piece, kind, after)) = special {
            if !plain.is_empty() {
                out.push((std::mem::take(&mut plain), Kind::Plain));
            }
            out.push((piece, kind));
            rest = after;
            continue;
        }
        // A backslash keeps the next mark as it is.
        let skip = usize::from(c == '\\' && rest[1..].starts_with(|n: char| n.is_ascii_punctuation()));
        let c = rest[skip..].chars().next().unwrap_or(c);
        plain.push(c);
        rest = &rest[skip + c.len_utf8()..];
    }
    if !plain.is_empty() {
        out.push((plain, Kind::Plain));
    }
    out
}

/// The name of the link or image `text` begins with, and what follows it.
fn link(text: &str) -> Option<(String, &str)> {
    let image = text.starts_with('!');
    let inside = &text[if image { 2 } else { 1 }..];
    // An image can stand inside a link, so brackets are counted.
    let mut open = 1;
    let mut escaped = false;
    let end = inside.char_indices().find_map(|(i, c)| {
        if escaped {
            escaped = false;
            return None;
        }
        match c {
            '\\' => escaped = true,
            '[' => open += 1,
            ']' => open -= 1,
            _ => {}
        }
        (open == 0).then_some(i)
    })?;
    let after = inside[end + 1..].strip_prefix('(')?;
    let close = after.find(')')?;
    let name: String = pieces(&inside[..end]).into_iter().map(|(piece, _)| piece).collect();
    Some((if image { format!("🖼 {name}") } else { name }, &after[close + 1..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_become_pieces() {
        let got = pieces(r"A **bold** [link](https://a.test) `x` and \*stars\*");
        let of = |s: &str, k| (s.to_string(), k);
        assert_eq!(
            got,
            [
                of("A ", Kind::Plain),
                of("bold", Kind::Bold),
                of(" ", Kind::Plain),
                of("link", Kind::Link),
                of(" ", Kind::Plain),
                of("x", Kind::Code),
                of(" and *stars*", Kind::Plain)
            ]
        );
        assert_eq!(pieces("[ open"), [of("[ open", Kind::Plain)]);
        assert_eq!(pieces("[![Logo](l.png)](/)")[0].1, Kind::Link);
    }

    #[test]
    fn lists_headings_and_tables_are_told_apart() {
        assert_eq!((heading("## Two"), heading("#no"), heading("text")), (Some(2), None, None));
        assert_eq!((item("- a"), item("12. b"), item("1.5 kg")), (Some(("•".into(), "a")), Some(("12.".into(), "b")), None));
        assert_eq!(cells(r"| a \| b | c |"), ["a | b", "c"]);
    }
}
