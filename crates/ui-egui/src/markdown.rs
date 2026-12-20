//! A small Markdown reader, for release notes and the View Source tab: headings, lists (nested by
//! indent), quotes, tables, code blocks, **bold**, `code` and [links](https://example.com). Anything
//! else shows as plain text.

use egui::{RichText, Ui, vec2};

use crate::theme::Theme;

/// A run of text inside a line.
#[derive(Debug, PartialEq, Eq)]
pub enum Span {
    Text(String),
    Bold(String),
    Code(String),
    Link { text: String, url: String },
}

/// Splits a line into its runs. An opening mark with no closing one stays as text, as does a mark
/// after a backslash.
pub fn spans(line: &str) -> Vec<Span> {
    let mut out = Vec::new();
    let mut plain = String::new();
    let mut rest = line;
    while let Some(c) = rest.chars().next() {
        let found = if let Some(body) = rest.strip_prefix("**") {
            body.split_once("**").map(|(inside, after)| (Span::Bold(text_of(inside)), after))
        } else if let Some(body) = rest.strip_prefix('`') {
            body.split_once('`').map(|(inside, after)| (Span::Code(inside.into()), after))
        } else {
            link(rest)
        };
        if let Some((span, after)) = found {
            if !plain.is_empty() {
                out.push(Span::Text(std::mem::take(&mut plain)));
            }
            out.push(span);
            rest = after;
            continue;
        }
        if c == '\\' && rest[1..].starts_with(|n: char| n.is_ascii_punctuation()) {
            plain.push_str(&rest[1..2]);
            rest = &rest[2..];
        } else {
            plain.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    if !plain.is_empty() {
        out.push(Span::Text(plain));
    }
    out
}

/// A line's text without its marks.
fn text_of(line: &str) -> String {
    let mut out = String::new();
    for span in spans(line) {
        match span {
            Span::Text(t) | Span::Bold(t) | Span::Code(t) | Span::Link { text: t, .. } => out.push_str(&t),
        }
    }
    out
}

/// `[text](url)` or `![text](url)` at the start of `s`, and what follows it.
fn link(s: &str) -> Option<(Span, &str)> {
    let body = s.strip_prefix('!').unwrap_or(s).strip_prefix('[')?;
    // A picture can stand inside a link, so brackets are counted.
    let (mut open, mut escaped) = (1, false);
    let close = body.char_indices().find_map(|(i, c)| {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '[' => open += 1,
            ']' => open -= 1,
            _ => {}
        }
        (open == 0).then_some(i)
    })?;
    let (url, after) = body[close + 1..].strip_prefix('(')?.split_once(')')?;
    Some((Span::Link { text: text_of(&body[..close]), url: url.into() }, after))
}

/// Draws the runs of one line, wrapping at the edge.
fn line(ui: &mut Ui, text: &str, size: f32, strong: bool) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let font = if strong { Theme::bold(size) } else { Theme::font(size) };
        for span in spans(text) {
            match span {
                Span::Text(t) => {
                    ui.label(RichText::new(t).font(font.clone()).color(Theme::c().text));
                }
                Span::Bold(t) => {
                    ui.label(RichText::new(t).font(Theme::bold(size)).color(Theme::c().text));
                }
                Span::Code(t) => {
                    ui.label(RichText::new(t).size(size).code());
                }
                Span::Link { text, url } => {
                    if ui.link(RichText::new(text).font(font.clone()).color(Theme::c().link_blue)).on_hover_text(&url).clicked() {
                        crate::widgets::open_in_browser(ui.ctx(), &[&url]);
                    }
                }
            }
        }
    });
}

/// The level of a heading, 1 to 6.
fn heading(line: &str) -> Option<usize> {
    let level = line.bytes().take_while(|b| *b == b'#').count();
    ((1..=6).contains(&level) && line[level..].starts_with(' ')).then_some(level)
}

/// A list item's number, if it has one, and its text.
fn item(line: &str) -> Option<(Option<&str>, &str)> {
    if let Some(rest) = ["- ", "* ", "+ "].iter().find_map(|m| line.strip_prefix(m)) {
        return Some((None, rest));
    }
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    let rest = line[digits..].strip_prefix(". ")?;
    (digits > 0).then_some((Some(&line[..=digits]), rest))
}

/// A table row's cells; `\|` is no border.
fn cells(row: &str) -> Vec<String> {
    let row = row.trim().trim_start_matches('|').replace("\\|", "\u{1}");
    row.strip_suffix('|').unwrap_or(&row).split('|').map(|c| c.trim().replace('\u{1}', "|")).collect()
}

fn table(ui: &mut Ui, rows: &[&str], id: usize) {
    egui::Grid::new(("markdown_table", id)).striped(true).spacing(vec2(16.0, 4.0)).show(ui, |ui| {
        for (i, row) in rows.iter().enumerate() {
            // The line under the heading row only says how columns are aligned.
            if i == 1 && row.chars().all(|c| matches!(c, '|' | '-' | ':' | ' ')) {
                continue;
            }
            for cell in cells(row) {
                let text = RichText::new(text_of(&cell));
                ui.label(if i == 0 { text.font(Theme::bold(Theme::FONT)) } else { text }.color(Theme::c().text));
            }
            ui.end_row();
        }
    });
}

/// Draws `text` as Markdown.
pub fn show(ui: &mut Ui, text: &str) {
    // Rows as high as their text, so a list's marks stand level with it.
    ui.spacing_mut().interact_size.y = 0.0;
    let mut lines = text.lines().peekable();
    let mut tables = 0;
    while let Some(raw) = lines.next() {
        let trimmed = raw.trim_start();
        if trimmed.is_empty() {
            ui.add_space(6.0);
        } else if trimmed.starts_with("```") {
            let code: Vec<&str> = lines.by_ref().take_while(|l| !l.trim_start().starts_with("```")).collect();
            egui::Frame::new().fill(Theme::c().header).inner_margin(6.0).show(ui, |ui| ui.label(RichText::new(code.join("\n")).font(Theme::mono(12.0))));
        } else if trimmed.starts_with('|') {
            let mut rows = vec![trimmed];
            while let Some(row) = lines.next_if(|l| l.trim_start().starts_with('|')) {
                rows.push(row.trim_start());
            }
            tables += 1;
            table(ui, &rows, tables);
        } else if let Some(level) = heading(trimmed) {
            ui.add_space(4.0);
            let size = [7.0, 4.0, 2.0, 1.0, 0.0, 0.0].get(level.saturating_sub(1)).copied().unwrap_or(0.0);
            line(ui, trimmed.get(level..).unwrap_or_default().trim(), Theme::FONT + size, true);
            ui.add_space(2.0);
        } else if matches!(trimmed, "---" | "***" | "___") {
            ui.separator();
        } else if let Some(quote) = trimmed.strip_prefix('>') {
            ui.horizontal_top(|ui| {
                ui.add_space(10.0);
                let rect = ui.vertical(|ui| line(ui, quote.trim(), Theme::FONT, false)).response.rect;
                ui.painter().vline(rect.left() - 6.0, rect.y_range(), egui::Stroke::new(3.0, Theme::c().border));
            });
        } else if let Some((number, text)) = item(trimmed) {
            // Two spaces of indent are one level deeper.
            let depth = (raw.len() - trimmed.len()) / 2;
            ui.horizontal_top(|ui| {
                ui.add_space(4.0 + 16.0 * depth as f32);
                let mark = number.unwrap_or(if depth == 0 { "•" } else { "◦" });
                ui.label(RichText::new(mark).font(Theme::bold(Theme::FONT)).color(Theme::c().text));
                ui.add_space(4.0);
                ui.vertical(|ui| line(ui, text, Theme::FONT, false));
            });
        } else {
            line(ui, trimmed, Theme::FONT, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_become_runs_and_unclosed_marks_stay_text() {
        let s = spans("Use **Help** and `cli` or [open an issue](https://x.test/i).");
        assert!(s.contains(&Span::Bold("Help".into())));
        assert!(s.contains(&Span::Code("cli".into())));
        assert!(s.contains(&Span::Link { text: "open an issue".into(), url: "https://x.test/i".into() }));
        assert_eq!(spans("a ** b [c d"), [Span::Text("a ** b [c d".into())]);
        assert_eq!(spans(r"\*no\* 1\.5 çok"), [Span::Text("*no* 1.5 çok".into())]);
        assert_eq!(spans("[![Logo](l.png)](/)"), [Span::Link { text: "Logo".into(), url: "/".into() }]);
    }

    #[test]
    fn lists_headings_and_tables_are_told_apart() {
        assert_eq!((heading("## Two"), heading("#no"), heading("text")), (Some(2), None, None));
        assert_eq!((item("- a"), item("12. b"), item("1.5 kg")), (Some((None, "a")), Some((Some("12."), "b")), None));
        assert_eq!(cells(r"| a \| b | c |"), ["a | b", "c"]);
    }
}
