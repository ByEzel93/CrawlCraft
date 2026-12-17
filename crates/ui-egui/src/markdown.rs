//! A small Markdown reader for text we write ourselves, such as release notes: headings, bullet
//! lists (nested by indent), paragraphs, **bold**, `code` and [links](https://example.com).
//! Anything else shows as plain text.

use egui::{RichText, Ui};

use crate::theme::Theme;

/// A run of text inside a line.
#[derive(Debug, PartialEq, Eq)]
pub enum Span<'a> {
    Text(&'a str),
    Bold(&'a str),
    Code(&'a str),
    Link { text: &'a str, url: &'a str },
}

/// Splits a line into its runs. An opening mark with no closing one stays as text.
pub fn spans(line: &str) -> Vec<Span<'_>> {
    let mut out = Vec::new();
    let mut rest = line;
    while !rest.is_empty() {
        let next = [rest.find("**"), rest.find('`'), rest.find('[')].into_iter().flatten().min();
        let Some(at) = next else {
            out.push(Span::Text(rest));
            break;
        };
        let (before, from) = rest.split_at(at);
        let found = if let Some(body) = from.strip_prefix("**") {
            body.find("**").map(|end| (Span::Bold(&body[..end]), &body[end + 2..]))
        } else if let Some(body) = from.strip_prefix('`') {
            body.find('`').map(|end| (Span::Code(&body[..end]), &body[end + 1..]))
        } else {
            link(from)
        };
        if !before.is_empty() {
            out.push(Span::Text(before));
        }
        match found {
            Some((span, after)) => {
                out.push(span);
                rest = after;
            }
            None => {
                // Not a mark after all: keep its first character as text and go on after it.
                let skip = from.chars().next().map_or(1, char::len_utf8);
                out.push(Span::Text(&from[..skip]));
                rest = &from[skip..];
            }
        }
    }
    out
}

/// `[text](url)` at the start of `s`, and what follows it.
fn link(s: &str) -> Option<(Span<'_>, &str)> {
    let body = s.strip_prefix('[')?;
    let close = body.find("](")?;
    let after = &body[close + 2..];
    let end = after.find(')')?;
    Some((Span::Link { text: &body[..close], url: &after[..end] }, &after[end + 1..]))
}

/// Draws the runs of one line, wrapping at the edge.
fn line(ui: &mut Ui, text: &str, size: f32, strong: bool) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for span in spans(text) {
            match span {
                Span::Text(t) => {
                    ui.label(RichText::new(t).font(if strong { Theme::bold(size) } else { Theme::font(size) }).color(Theme::c().text));
                }
                Span::Bold(t) => {
                    ui.label(RichText::new(t).font(Theme::bold(size)).color(Theme::c().text));
                }
                Span::Code(t) => {
                    ui.label(RichText::new(t).size(size).code());
                }
                Span::Link { text, url } => {
                    if ui.link(RichText::new(text).size(size)).on_hover_text(url).clicked() {
                        crate::widgets::open_in_browser(ui.ctx(), &[url]);
                    }
                }
            }
        }
    });
}

/// Draws `text` as Markdown.
pub fn show(ui: &mut Ui, text: &str) {
    for raw in text.lines() {
        let trimmed = raw.trim_start();
        if trimmed.is_empty() {
            ui.add_space(6.0);
            continue;
        }
        let hashes = trimmed.chars().take_while(|&c| c == '#').count();
        if (1..=6).contains(&hashes) && trimmed[hashes..].starts_with(' ') {
            ui.add_space(4.0);
            line(ui, trimmed[hashes..].trim(), Theme::FONT + 2.0, true);
            ui.add_space(2.0);
            continue;
        }
        if let Some(item) = trimmed.strip_prefix("- ").or_else(|| trimmed.strip_prefix("* ")) {
            // Two spaces of indent are one level deeper.
            let depth = (raw.len() - trimmed.len()) / 2;
            ui.horizontal_top(|ui| {
                ui.add_space(4.0 + 16.0 * depth as f32);
                ui.label(RichText::new(if depth == 0 { "•" } else { "◦" }).font(Theme::bold(Theme::FONT)).color(Theme::c().text));
                ui.add_space(4.0);
                ui.vertical(|ui| line(ui, item, Theme::FONT, false));
            });
            continue;
        }
        line(ui, trimmed, Theme::FONT, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_become_runs_and_unclosed_marks_stay_text() {
        let s = spans("Use **Help** and `cli` or [open an issue](https://x.test/i).");
        assert!(s.contains(&Span::Bold("Help")));
        assert!(s.contains(&Span::Code("cli")));
        assert!(s.contains(&Span::Link { text: "open an issue", url: "https://x.test/i" }));
        let plain: String = spans("a ** b [c d").iter().map(|s| if let Span::Text(t) = s { *t } else { "" }).collect();
        assert_eq!(plain, "a ** b [c d");
    }
}
