//! The measurements of an API: a row for each group, which opens to the measurements in it, and which are chosen.

use egui::Ui;

use crate::i18n::tr;
use crate::tick_rows::{Fold, Tick, TickRow, inside, tick_columns};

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
        self.head(ui, "All Metric Groups", &all, Fold::Never);
        for group in self.groups {
            let own: Vec<M> = all.iter().copied().filter(|m| (self.group)(*m) == *group).collect();
            let id = ui.make_persistent_id((self.id, group));
            let open = self.head(ui, group, &own, Fold::Kept(id));
            if open {
                inside(ui, |ui| self.metrics(ui, &own));
            }
        }
    }

    /// The measurements of an open group.
    fn metrics(&mut self, ui: &mut Ui, own: &[M]) {
        let ticks = own.iter().map(|m| Tick { label: tr((self.label)(*m)), on: self.on(*m), enabled: !(self.fixed)(*m) }).collect();
        if let Some((i, on)) = tick_columns(ui, ticks)
            && let Some(m) = own.get(i)
        {
            self.set(*m, on);
        }
    }

    /// The row that ticks all of `own`; whether it is open.
    fn head(&mut self, ui: &mut Ui, label: &str, own: &[M], fold: Fold) -> bool {
        let chosen = own.iter().filter(|m| self.on(**m)).count();
        let said = TickRow { label: &tr(label), chosen, total: own.len(), strong: fold == Fold::Never, fold }.show(ui);
        if let Some(on) = said.set {
            own.iter().for_each(|m| self.set(*m, on));
        }
        said.open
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
