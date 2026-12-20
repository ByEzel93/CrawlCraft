//! The tree of an API's measurements: groups with a box for each, and which are chosen.

use crate::i18n::tr;
use egui::Ui;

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
        self.branch(ui, "All Metric Groups", &all, true, |ui, tree| {
            for group in tree.groups {
                let own: Vec<M> = all.iter().copied().filter(|m| (tree.group)(*m) == *group).collect();
                tree.branch(ui, group, &own, false, |ui, tree| own.iter().for_each(|m| tree.leaf(ui, *m)));
            }
        });
    }

    fn leaf(&mut self, ui: &mut Ui, m: M) {
        let (fixed, mut on) = ((self.fixed)(m), self.on(m));
        if ui.add_enabled(!fixed, egui::Checkbox::new(&mut on, tr((self.label)(m)))).changed() {
            self.set(m, on);
        }
    }

    /// A branch: its box ticks all of `own`, and shows a dash while only some are.
    fn branch(&mut self, ui: &mut Ui, label: &str, own: &[M], open: bool, inside: impl FnOnce(&mut Ui, &mut Self)) {
        let id = ui.make_persistent_id((self.id, label));
        let shown = own.iter().filter(|m| self.on(**m)).count();
        let header = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, open).show_header(ui, |ui| {
            let mut on = shown == own.len();
            let text = format!("{} ({shown}/{})", tr(label), own.len());
            if ui.add(egui::Checkbox::new(&mut on, text).indeterminate(shown > 0 && shown < own.len())).changed() {
                own.iter().for_each(|m| self.set(*m, on));
            }
        });
        header.body(|ui| inside(ui, self));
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
