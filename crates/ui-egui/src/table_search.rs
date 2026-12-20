//! The search field above the main table: a text looks for addresses with it, rules (see
//! [`crawlcraft_core::query_text`]) for what any column shows. The field's button opens a window
//! to put rules together.

use std::sync::Arc;

use crate::Shell;
use crate::i18n::{problem, tr};
use crate::pages_dialog::footer;
use crate::rule_editor::{self, Fields};
use crate::widgets::{SearchMark, advanced_search_field};
use crawlcraft_core::query::{Query, Rule};
use crawlcraft_core::{Analysis, query_text};

/// What the field's text asks for.
#[derive(Debug, Default)]
pub enum Found {
    #[default]
    Nothing,
    /// Addresses that contain this, in lower case.
    Text(String),
    Rules(Vec<Vec<Rule>>),
    /// Rules that can't be followed, as far as they were read, and why. The table shows every row.
    Wrong(Vec<Vec<Rule>>, String),
}

impl Found {
    fn read(text: &str, fields: &Fields, a: &Analysis) -> Found {
        let is = |s: &str, name: &str| s.to_lowercase() == name.trim().to_lowercase();
        let field = |name: &str| fields.iter().find(|f| is(&f.1, name)).or_else(|| fields.iter().find(|f| is(&f.0, name))).map(|f| f.0.clone());
        match query_text::read(text, field) {
            _ if text.trim().is_empty() => Found::Nothing,
            Ok(None) => Found::Text(text.to_lowercase()),
            Ok(Some(groups)) => match wrong(&groups, a) {
                Some(why) => Found::Wrong(groups, why),
                None => Found::Rules(groups),
            },
            Err(e) => Found::Wrong(Vec::new(), e),
        }
    }

    fn mark(&self) -> (SearchMark, String) {
        match self {
            Found::Nothing => (SearchMark::Empty, tr("Type a part of an address, or rules")),
            Found::Text(_) => (SearchMark::Text, tr("Shows the addresses with this text")),
            Found::Rules(_) => (SearchMark::Rules, tr("Shows the URLs the rules hold for")),
            Found::Wrong(_, e) => (SearchMark::Wrong, problem(e)),
        }
    }
}

/// Why the rules can't be followed, if so.
fn wrong(groups: &[Vec<Rule>], a: &Analysis) -> Option<String> {
    match Query::compile(groups, a) {
        Ok(q) => q.waits_for(a).map(|_| "This search needs Crawl Analysis: run it first".into()),
        Err(e) => Some(e),
    }
}

/// What the field's text was last read as, and what that depends on.
#[derive(Default)]
pub struct Read {
    key: Option<(String, u64, crate::i18n::Lang)>,
    found: Arc<Found>,
}

/// The window, while it is open.
pub struct Draft {
    groups: Vec<Vec<Rule>>,
    /// What is typed in the list of columns.
    search: String,
}

impl Shell {
    /// What the text in the search field asks for.
    pub fn searched(&mut self) -> Arc<Found> {
        let key = (self.search.clone(), self.session.view_generation(), crate::i18n::language());
        if self.search_read.key.as_ref() != Some(&key) {
            let a = self.analysis();
            let fields = rule_editor::fields(&a, &self.session.config().thresholds);
            self.search_read = Read { found: Arc::new(Found::read(&self.search, &fields, &a)), key: Some(key) };
        }
        self.search_read.found.clone()
    }
}

/// The field in the toolbar.
pub fn field(shell: &mut Shell, ui: &mut egui::Ui, width: f32) {
    let found = shell.searched();
    let (mark, about) = found.mark();
    if advanced_search_field(ui, &mut shell.search, width, "main_search", mark, &about) {
        let groups = match &*found {
            Found::Rules(groups) | Found::Wrong(groups, _) if !groups.is_empty() => groups.clone(),
            Found::Text(_) => vec![vec![Rule { value: shell.search.clone(), ..Rule::default() }]],
            _ => vec![vec![Rule::default()]],
        };
        shell.search_window = Some(Draft { groups, search: String::new() });
    }
}

/// The window, when it is open.
pub fn show(shell: &mut Shell, ctx: &egui::Context) {
    let Some(mut w) = shell.search_window.take() else { return };
    let a = shell.analysis();
    let all = rule_editor::fields(&a, &shell.session.config().thresholds);
    // The columns the table shows, and any other a rule is about already.
    let view = crate::column_chooser::View { tab: shell.tab, filter: shell.filter(), tree: shell.tree_view };
    let places = view.places(&a);
    let shown: Vec<String> = shell.columns.shown(&view.name(), &places).iter().filter_map(|s| places.get(s.place)).map(|p| p.column.header_in(&a)).collect();
    let used = |id: &str| w.groups.iter().flatten().any(|r| r.field.eq_ignore_ascii_case(id));
    let mut fields: Fields = shown.iter().filter_map(|id| all.iter().find(|f| f.0 == *id)).cloned().collect();
    fields.extend(all.iter().filter(|f| used(&f.0) && !shown.contains(&f.0)).cloned());
    let (mut open, mut done) = (true, None);
    crate::widgets::dialog(tr("Advanced Table Search"), ctx).open(&mut open).default_size([820.0, 330.0]).min_size([560.0, 240.0]).show(ctx, |ui| {
        let height = (ui.available_height() - 78.0).max(80.0);
        egui::ScrollArea::vertical().max_height(height).min_scrolled_height(height).auto_shrink(false).show(ui, |ui| {
            rule_editor::show(ui, &mut w.groups, &fields, &mut w.search);
        });
        ui.separator();
        if ui.button(tr("Reset")).clicked() {
            w.groups = vec![vec![Rule::default()]];
        }
        let errors: Vec<String> = wrong(&w.groups, &a).map(|e| problem(&e)).into_iter().collect();
        let (ok, cancel) = footer(ui, &errors);
        done = (ok || cancel).then_some(ok);
    });
    if done == Some(true) {
        shell.search = query_text::write(&w.groups, |id| all.iter().find(|f| f.0.eq_ignore_ascii_case(id)).map_or_else(|| id.to_string(), |f| f.1.clone()));
    }
    if open && done.is_none() {
        shell.search_window = Some(w);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crawlcraft_core::{Column, query::Op};

    #[test]
    fn the_field_takes_texts_rules_and_translated_names() {
        let a = Analysis::default();
        let address = Column::Address.header();
        let fields = vec![(address.clone(), "Adres".to_string(), false)];
        let read = |text: &str| Found::read(text, &fields, &a);
        assert!(matches!(read("  "), Found::Nothing));
        assert!(matches!(read("/Shop"), Found::Text(t) if t == "/shop"));
        for text in ["[ADRES] Contains 'x'", "[address] Contains 'x'"] {
            assert!(matches!(read(text), Found::Rules(g) if g[0][0].field == address && g[0][0].op == Op::Contains), "{text}");
        }
        for text in ["[Adres] Contains 'x' And", "[Yok] Contains 'x'", "[Adres] Matches Regex '('"] {
            assert!(matches!(read(text), Found::Wrong(..)), "{text}");
        }
    }
}
