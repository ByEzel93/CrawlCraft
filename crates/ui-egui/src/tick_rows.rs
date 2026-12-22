//! Things to tick in a card: a row for each group, which says how many of it are chosen and opens to them, and the
//! ticks of an open group in two columns.

use egui::{Align, Checkbox, Id, Label, Layout, RichText, Sense, Ui, UiBuilder, vec2};

use crate::pages_dialog::{end_row, fold_arrow, row};
use crate::theme::Theme;

/// Whether a row opens to something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fold {
    /// There is nothing under it: a click anywhere on it ticks it.
    Never,
    /// It is open for as long as this says so, such as while a search shows what is in it.
    Open,
    /// A click opens or folds it, which is kept under this id.
    Kept(Id),
}

/// A row that ticks one thing or all of a group.
#[derive(Clone, Copy, Debug)]
pub struct TickRow<'a> {
    pub label: &'a str,
    pub chosen: usize,
    pub total: usize,
    /// Over all the groups: in bold.
    pub strong: bool,
    pub fold: Fold,
}

/// What a [`TickRow`] says once it was drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ticked {
    /// All of it was ticked, or unticked.
    pub set: Option<bool>,
    pub open: bool,
}

impl TickRow<'_> {
    /// Draws the box, which shows a dash while only some are chosen, the name, how many are, and an arrow when the row
    /// opens.
    pub fn show(&self, ui: &mut Ui) -> Ticked {
        let mut open = match self.fold {
            Fold::Never => false,
            Fold::Open => true,
            Fold::Kept(id) => ui.data_mut(|d| *d.get_persisted_mut_or_default::<bool>(id)),
        };
        let mut set = None;
        let all = self.total > 0 && self.chosen == self.total;
        let count = (self.total > 1 || self.fold != Fold::Never).then(|| format!("{}/{}", self.chosen, self.total));
        row(ui, |ui| {
            // Without a place of its own among those Tab stops at: its box has one.
            let sense = if self.fold == Fold::Never { Sense::CLICK } else { Sense::click() };
            let line = ui.scope_builder(UiBuilder::new().id_salt(self.label).sense(sense), |ui| {
                ui.horizontal(|ui| {
                    let mut on = all;
                    // No wider than its box, so that it starts where the text of other rows does.
                    let tick = ui.scope(|ui| {
                        ui.spacing_mut().interact_size.y = ui.spacing().icon_width;
                        ui.add(Checkbox::without_text(&mut on).indeterminate(self.chosen > 0 && !all))
                    });
                    let tick = tick.inner;
                    let name = count.as_ref().map_or_else(|| self.label.to_string(), |n| format!("{} ({n})", self.label));
                    tick.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, &name));
                    if tick.changed() {
                        set = Some(on);
                    }
                    let font = if self.strong { Theme::bold(Theme::FONT) } else { Theme::font(Theme::FONT) };
                    ui.add(Label::new(RichText::new(self.label).font(font).color(Theme::c().text)).selectable(false));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let (arrow, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                        if self.fold != Fold::Never {
                            fold_arrow(ui.painter(), arrow.center(), open);
                        }
                        if let Some(count) = &count {
                            ui.add(Label::new(RichText::new(count).color(Theme::c().text_muted)).selectable(false));
                        }
                    });
                });
            });
            let clicked = line.response.clone().on_hover_cursor(egui::CursorIcon::PointingHand).clicked();
            match self.fold {
                Fold::Never if clicked => set = Some(!all),
                Fold::Never | Fold::Open => {}
                Fold::Kept(id) => {
                    line.response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, open, self.label));
                    if clicked {
                        open = !open;
                        ui.data_mut(|d| d.insert_persisted(id, open));
                    }
                }
            }
        });
        Ticked { set, open }
    }
}

/// What an open row has under it, a little to the right.
pub fn inside(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.horizontal_top(|ui| {
        ui.add_space(Theme::CFG_INDENT);
        ui.vertical(add);
    });
    ui.add_space(6.0);
    end_row(ui);
}

/// One tick of [`tick_columns`].
pub struct Tick {
    pub label: String,
    pub on: bool,
    pub enabled: bool,
}

/// Ticks in two columns, read down the first and then the second; returns the one that was changed.
pub fn tick_columns(ui: &mut Ui, ticks: Vec<Tick>) -> Option<(usize, bool)> {
    let mut changed = None;
    let half = ticks.len().div_ceil(2);
    ui.columns(2, |columns| {
        for (i, mut tick) in ticks.into_iter().enumerate() {
            let Some(ui) = columns.get_mut(usize::from(i >= half)) else { continue };
            if ui.add_enabled(tick.enabled, Checkbox::new(&mut tick.on, tick.label)).changed() {
                changed = Some((i, tick.on));
            }
        }
    });
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_hand::Hand;

    /// Draws `row` and clicks what is called `name`; whether it was set, and whether it is open after that.
    fn click(hand: &Hand, row: TickRow<'_>, name: &str) -> (Option<bool>, bool) {
        let (mut set, mut open) = (None, false);
        hand.click(name, &mut |ui| {
            let said = row.show(ui);
            (set, open) = (set.or(said.set), said.open);
        });
        (set, open)
    }

    fn group(chosen: usize) -> TickRow<'static> {
        TickRow { label: "Group", chosen, total: 3, strong: false, fold: Fold::Kept(Id::unique("a group")) }
    }

    #[test]
    fn a_click_on_a_group_opens_it_and_the_next_one_folds_it() {
        let hand = Hand::new();
        assert_eq!(click(&hand, group(1), "Group"), (None, true));
        assert_eq!(click(&hand, group(1), "Group"), (None, false));
    }

    #[test]
    fn a_groups_box_ticks_all_of_it_and_only_a_full_one_unticks() {
        for (chosen, set) in [(0, true), (1, true), (3, false)] {
            let name = format!("Group ({chosen}/3)");
            assert_eq!(click(&Hand::new(), group(chosen), &name), (Some(set), false), "{name}");
        }
    }

    #[test]
    fn a_click_beside_the_name_of_a_single_row_ticks_it() {
        for (chosen, set) in [(0, true), (1, false)] {
            let row = TickRow { total: 1, fold: Fold::Never, ..group(chosen) };
            let mut said = Vec::new();
            // Its height is in reach of the pointer at 20 pt, whatever the margin over it.
            Hand::new().click_at(egui::pos2(400.0, 20.0), &mut |ui| said.extend(row.show(ui).set));
            assert_eq!(said, [set]);
        }
    }

    #[test]
    fn a_group_a_search_opened_stays_open() {
        assert_eq!(click(&Hand::new(), TickRow { fold: Fold::Open, ..group(0) }, "Group"), (None, true));
    }
}
