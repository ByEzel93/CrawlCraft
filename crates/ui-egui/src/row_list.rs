//! A list edited in place in a card: one line for each entry, its fields under the names of their columns, and the
//! buttons that order and remove it at the line's end.

use egui::{Align, Layout, RichText, TextEdit, Ui, vec2};

use crate::i18n::tr;
use crate::theme::Theme;
use crate::widgets::{Glyph, row_icon};

/// Between two fields of a line.
const GAP: f32 = 8.0;

/// How a list looks and what can be done with its lines.
#[derive(Clone, Copy, Debug)]
pub struct RowList<'a> {
    /// The columns, and how much of the width each takes next to the others.
    pub columns: &'a [(&'a str, f32)],
    /// Said in place of the lines when there are none.
    pub empty: &'a str,
    /// Whether the lines can be moved, for a list whose order counts.
    pub ordered: bool,
    /// Whether a line can be copied.
    pub copied: bool,
}

impl RowList<'_> {
    /// `cell` draws a line's field of one column in the room it is given; `problem` is what is wrong with a line. `new`
    /// says what Add adds, and where; `more` draws buttons after it.
    pub fn show<T: Clone>(
        &self,
        ui: &mut Ui,
        list: &mut Vec<T>,
        mut cell: impl FnMut(&mut Ui, usize, &mut T),
        problem: impl Fn(&T) -> Option<String>,
        new: impl FnOnce(&[T]) -> Option<(usize, T)>,
        more: impl FnOnce(&mut Ui, &mut Vec<T>),
    ) {
        if list.is_empty() {
            ui.label(RichText::new(tr(self.empty)).color(Theme::c().text_muted));
        } else {
            self.lines(ui, list, &mut cell, problem);
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui.button(tr("+ Add")).clicked()
                && let Some((at, item)) = new(list)
            {
                list.insert(at.min(list.len()), item);
            }
            more(ui, list);
            if !list.is_empty() {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.link(RichText::new(tr("Delete All")).color(Theme::c().text_muted)).clicked() {
                        list.clear();
                    }
                });
            }
        });
    }

    fn lines<T: Clone>(&self, ui: &mut Ui, list: &mut Vec<T>, cell: &mut impl FnMut(&mut Ui, usize, &mut T), problem: impl Fn(&T) -> Option<String>) {
        let buttons = 1.0 + if self.ordered { 2.0 } else { 0.0 } + if self.copied { 1.0 } else { 0.0 };
        let gaps = GAP * self.columns.len() as f32;
        let room = (ui.available_width() - buttons * Theme::ROW_ICON - gaps).max(0.0);
        let shares: f32 = self.columns.iter().map(|c| c.1).sum();
        let widths: Vec<f32> = self.columns.iter().map(|c| room * c.1 / shares).collect();
        ui.allocate_ui_with_layout(vec2(ui.available_width(), 16.0), Layout::left_to_right(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            for ((name, _), w) in self.columns.iter().zip(&widths) {
                let text = RichText::new(tr(name)).size(Theme::FONT_SMALL).color(Theme::c().text_muted);
                ui.allocate_ui_with_layout(vec2(*w, 16.0), Layout::left_to_right(Align::Center), |ui| {
                    ui.set_min_width(*w);
                    ui.add(egui::Label::new(text).truncate());
                });
            }
        });
        let last = list.len().saturating_sub(1);
        let mut change = None;
        for (i, item) in list.iter_mut().enumerate() {
            ui.push_id(i, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = GAP;
                    for (column, w) in widths.iter().enumerate() {
                        ui.push_id(column, |ui| {
                            ui.allocate_ui_with_layout(vec2(*w, Theme::CONTROL_HEIGHT), Layout::left_to_right(Align::Center), |ui| {
                                ui.set_min_width(*w);
                                ui.set_max_width(*w);
                                cell(ui, column, item);
                            });
                        });
                    }
                    ui.spacing_mut().item_spacing.x = 0.0;
                    if self.copied && row_icon(ui, true, Glyph::Copy, &tr("Make a Copy")).clicked() {
                        change = Some(Change::Copy(i));
                    }
                    if self.ordered {
                        if row_icon(ui, i > 0, Glyph::ArrowUp, &tr("Move Up")).clicked() {
                            change = Some(Change::Swap(i - 1, i));
                        }
                        if row_icon(ui, i < last, Glyph::ArrowDown, &tr("Move Down")).clicked() {
                            change = Some(Change::Swap(i, i + 1));
                        }
                    }
                    if row_icon(ui, true, Glyph::Bin, &tr("Remove")).clicked() {
                        change = Some(Change::Remove(i));
                    }
                });
            });
            if let Some(why) = problem(item) {
                ui.add(egui::Label::new(RichText::new(why).size(Theme::FONT_SMALL).color(Theme::c().danger)).wrap());
            }
        }
        if let Some(change) = change {
            change.make(list);
        }
    }
}

/// What a button at the end of a line does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Change {
    Copy(usize),
    Swap(usize, usize),
    Remove(usize),
}

impl Change {
    fn make<T: Clone>(self, list: &mut Vec<T>) {
        match self {
            Change::Copy(i) => {
                if let Some(copy) = list.get(i).cloned() {
                    list.insert(i + 1, copy);
                }
            }
            Change::Swap(a, b) if a < list.len() && b < list.len() => list.swap(a, b),
            Change::Remove(i) if i < list.len() => _ = list.remove(i),
            Change::Swap(..) | Change::Remove(_) => {}
        }
    }
}

/// A text field that fills its room, called `name` for screen readers.
pub fn text(ui: &mut Ui, value: &mut String, name: &str, hint: &str) -> egui::Response {
    let edit = ui.add(TextEdit::singleline(value).desired_width(f32::INFINITY).hint_text(tr(hint)));
    edit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tr(name)));
    edit
}

/// [`text`] that shows dots, for a password or a key.
pub fn secret(ui: &mut Ui, value: &mut String, name: &str) -> egui::Response {
    let edit = ui.add(TextEdit::singleline(value).password(true).desired_width(f32::INFINITY));
    edit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tr(name)));
    edit
}

/// What is wrong with a regular expression, when it has been typed.
pub fn pattern_problem(pattern: &str) -> Option<String> {
    let typed = Some(pattern.trim()).filter(|p| !p.is_empty())?;
    let why = crawlcraft_core::rules::check_pattern(typed).err()?;
    // The parser draws where it stopped, over several lines; the last one says what is wrong.
    let last = why.lines().last().unwrap_or_default();
    Some(format!("{} {}", tr("Not a valid regular expression:"), last.trim_start_matches("error: ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_touches_its_own_line_only() {
        let after = |c: Change| {
            let mut list = vec!["a", "b", "c"];
            c.make(&mut list);
            list.concat()
        };
        assert_eq!(after(Change::Copy(1)), "abbc", "the copy comes right after");
        assert_eq!(after(Change::Swap(0, 1)), "bac");
        assert_eq!(after(Change::Remove(2)), "ab");
        assert_eq!([Change::Copy(3), Change::Swap(2, 3), Change::Remove(3)].map(after), ["abc"; 3], "a line that isn't there");
    }

    #[test]
    fn an_empty_pattern_is_not_a_wrong_one() {
        assert_eq!([" ", "/blog/"].map(pattern_problem), [None, None]);
        let why = pattern_problem("(").unwrap_or_default();
        assert!(why.ends_with("unclosed group") && !why.contains('\n'), "{why}");
    }
}
