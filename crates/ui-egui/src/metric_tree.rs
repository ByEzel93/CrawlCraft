//! The measurements of an API: a row for each group, which opens to the measurements in it, and which are chosen.

use egui::{Align, Checkbox, Layout, RichText, Sense, Ui, UiBuilder};

use crate::i18n::tr;
use crate::pages_dialog::row;
use crate::theme::Theme;

/// What the tree shows, and what is chosen in it.
pub struct MetricTree<'a, M> {
    pub id: &'a str,
    pub all: &'a [M],
    /// In the order they are shown.
    pub groups: &'a [&'static str],
    pub group: fn(M) -> &'static str,
    pub label: fn(M) -> &'static str,
    /// Always chosen.
    pub fixed: fn(M) -> bool,
    /// Kept in the table's order.
    pub chosen: &'a mut Vec<M>,
}

impl<M: Copy + Ord> MetricTree<'_, M> {
    pub fn show(mut self, ui: &mut Ui) {
        let all = self.all.to_vec();
        self.head(ui, "All Metric Groups", &all, None);
        for group in self.groups {
            let own: Vec<M> = all.iter().copied().filter(|m| (self.group)(*m) == *group).collect();
            let id = ui.make_persistent_id((self.id, group));
            let open = ui.data_mut(|d| *d.get_persisted_mut_or_default::<bool>(id));
            if self.head(ui, group, &own, Some(open)) {
                ui.data_mut(|d| d.insert_persisted(id, !open));
            }
            if open {
                self.metrics(ui, &own);
            }
        }
    }

    /// The measurements of an open group, in two columns under its name.
    fn metrics(&mut self, ui: &mut Ui, own: &[M]) {
        ui.horizontal_top(|ui| {
            ui.add_space(Theme::CFG_INDENT);
            ui.columns(2, |columns| {
                for (i, m) in own.iter().enumerate() {
                    let Some(ui) = columns.get_mut(usize::from(i >= own.len().div_ceil(2))) else { continue };
                    let (fixed, mut on) = ((self.fixed)(*m), self.on(*m));
                    let text = RichText::new(tr((self.label)(*m)));
                    if ui.add_enabled(!fixed, Checkbox::new(&mut on, text)).changed() {
                        self.set(*m, on);
                    }
                }
            });
        });
        ui.add_space(6.0);
        crate::pages_dialog::end_row(ui);
    }

    /// The row of a group: a box that ticks all of `own` and shows a dash while only some are, its name, how many are
    /// chosen, and an arrow when it opens. Returns whether it was clicked to open or fold it.
    fn head(&mut self, ui: &mut Ui, label: &str, own: &[M], open: Option<bool>) -> bool {
        let shown = own.iter().filter(|m| self.on(**m)).count();
        let count = format!("{shown}/{}", own.len());
        let mut clicked = false;
        row(ui, |ui| {
            let sense = if open.is_some() { Sense::click() } else { Sense::hover() };
            let line = ui.scope_builder(UiBuilder::new().id_salt(label).sense(sense), |ui| {
                ui.horizontal(|ui| {
                    let mut on = shown == own.len();
                    // No wider than its box, so that it starts where the text of other rows does.
                    let tick = ui.scope(|ui| {
                        ui.spacing_mut().interact_size.y = ui.spacing().icon_width;
                        ui.add(Checkbox::without_text(&mut on).indeterminate(shown > 0 && shown < own.len()))
                    });
                    let tick = tick.inner;
                    tick.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, format!("{} ({count})", tr(label))));
                    if tick.changed() {
                        own.iter().for_each(|m| self.set(*m, on));
                    }
                    let font = if open.is_none() { Theme::bold(Theme::FONT) } else { Theme::font(Theme::FONT) };
                    ui.add(egui::Label::new(RichText::new(tr(label)).font(font).color(Theme::c().text)).selectable(false));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let (arrow, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), Sense::hover());
                        if let Some(open) = open {
                            crate::pages_dialog::fold_arrow(ui.painter(), arrow.center(), open);
                        }
                        ui.add(egui::Label::new(RichText::new(&count).color(Theme::c().text_muted)).selectable(false));
                    });
                });
            });
            if let Some(open) = open {
                let name = tr(label);
                line.response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, open, &name));
                clicked = line.response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked();
            }
        });
        clicked
    }

    fn on(&self, m: M) -> bool {
        (self.fixed)(m) || self.chosen.contains(&m)
    }

    fn set(&mut self, m: M, on: bool) {
        self.chosen.retain(|x| *x != m);
        if on {
            self.chosen.push(m);
            self.chosen.sort();
        }
    }
}
