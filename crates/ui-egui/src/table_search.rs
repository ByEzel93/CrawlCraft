//! The search fields above the main table and the lower tables: a text looks in one column (the
//! main table's addresses), rules (see [`crawlcraft_core::query_text`]) in any. The field's button
//! opens a window to put rules together.

use std::sync::Arc;

use crate::i18n::{problem, search_matches, tr, tr_args};
use crate::pages_dialog::footer;
use crate::rule_editor::{self, Fields};
use crate::widgets::{SearchMark, advanced_search_field};
use crate::{DetailTab, Shell};
use crawlcraft_core::query::{CellQuery, Query, Rule};
use crawlcraft_core::{Analysis, query_text};

/// What the field's text asks for.
#[derive(Debug, Default)]
pub enum Found {
    #[default]
    Nothing,
    /// Rows with this, in lower case, in the column a text is looked for in.
    Text(String),
    Rules(Vec<Vec<Rule>>),
    /// Rules that can't be followed, as far as they were read, and why. The table shows every row.
    Wrong(Vec<Vec<Rule>>, String),
}

impl Found {
    /// Reads the text; `wrong` says why rules can't be followed, if so.
    fn read(text: &str, fields: &Fields, wrong: impl Fn(&[Vec<Rule>]) -> Option<String>) -> Found {
        let is = |s: &str, name: &str| s.to_lowercase() == name.trim().to_lowercase();
        let field = |name: &str| fields.iter().find(|f| is(&f.1, name)).or_else(|| fields.iter().find(|f| is(&f.0, name))).map(|f| f.0.clone());
        match query_text::read(text, field) {
            _ if text.trim().is_empty() => Found::Nothing,
            Ok(None) => Found::Text(text.to_lowercase()),
            Ok(Some(groups)) => match wrong(&groups) {
                Some(why) => Found::Wrong(groups, why),
                None => Found::Rules(groups),
            },
            Err(e) => Found::Wrong(Vec::new(), e),
        }
    }

    /// The field's mark and its tooltip, for the main table or the lower table's column a text is
    /// looked for in.
    fn mark(&self, column: Option<&str>) -> (SearchMark, String) {
        let about = |main: &str, lower: &str| column.map_or_else(|| tr(main), |c| tr_args(lower, &[&tr(c)]));
        match self {
            Found::Nothing => (SearchMark::Empty, about("Type a part of an address, or rules", "Type a text to find in the column {0}, or rules")),
            Found::Text(_) => (SearchMark::Text, about("Shows the addresses with this text", "Shows the rows with this text in the column {0}")),
            Found::Rules(_) => (SearchMark::Rules, about("Shows the URLs the rules hold for", "Shows the rows the rules hold for")),
            Found::Wrong(_, e) => (SearchMark::Wrong, problem(e)),
        }
    }

    /// The rules the window opens with; `new` is an empty one.
    fn draft(&self, text: &str, new: &Rule) -> Vec<Vec<Rule>> {
        match self {
            Found::Rules(groups) | Found::Wrong(groups, _) if !groups.is_empty() => groups.clone(),
            Found::Text(_) => vec![vec![Rule { value: text.to_string(), ..new.clone() }]],
            _ => vec![vec![new.clone()]],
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

/// A table of the lower window with a search of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Place {
    Tab(DetailTab),
    /// The anchor texts of a link tab.
    Anchors(DetailTab),
    /// The pages alike in meaning, in Duplicate Details.
    Similar,
    /// The pages beside the n-grams.
    NgramPages,
}

/// What the search of a lower table asks of its rows.
#[derive(Default)]
pub struct RowSearch {
    found: Found,
    query: Option<CellQuery>,
    /// The column a text is looked for in.
    column: usize,
}

impl RowSearch {
    fn read(text: &str, columns: &[&str], column: &str) -> RowSearch {
        let found = Found::read(text, &fields_of(columns), |groups| CellQuery::compile(groups, columns).err());
        let query = if let Found::Rules(groups) = &found { CellQuery::compile(groups, columns).ok() } else { None };
        RowSearch { found, query, column: columns.iter().position(|c| *c == column).unwrap_or_default() }
    }

    /// Whether it leaves rows out.
    pub fn on(&self) -> bool {
        matches!(self.found, Found::Text(_) | Found::Rules(_))
    }

    /// Whether a rule is about this column.
    pub fn reads(&self, column: usize) -> bool {
        self.query.as_ref().is_some_and(|q| q.reads(column))
    }

    /// Whether the row whose text in a column `cell` gives is to be shown.
    pub fn wants(&self, cell: impl Fn(usize) -> String) -> bool {
        match &self.found {
            Found::Text(text) => search_matches(&cell(self.column), text),
            _ => self.query.as_ref().is_none_or(|q| q.holds(cell)),
        }
    }
}

/// The text in the search field of a lower table, and what it was last read as for which columns.
#[derive(Default)]
pub struct Lower {
    pub text: String,
    read: Option<(LowerKey, Arc<RowSearch>)>,
}

type LowerKey = (String, Vec<&'static str>, crate::i18n::Lang);

/// A lower table's columns as the fields of its rules.
fn fields_of(columns: &[&str]) -> Fields {
    columns.iter().map(|c| ((*c).to_string(), tr(c), false)).collect()
}

/// The window, while it is open.
pub struct Draft {
    /// The lower table the rules are for; the main one when there is none.
    place: Option<Place>,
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
            self.search_read = Read { found: Arc::new(Found::read(&self.search, &fields, |g| wrong(g, &a))), key: Some(key) };
        }
        self.search_read.found.clone()
    }

    /// What the search field of a lower table asks for.
    pub fn lower_searched(&mut self, place: Place) -> Arc<RowSearch> {
        let (columns, column) = crate::details::columns(self, place);
        let lower = self.lower_searches.entry(place).or_default();
        let key = (lower.text.clone(), columns, crate::i18n::language());
        if let Some((k, read)) = &lower.read
            && *k == key
        {
            return read.clone();
        }
        let read = Arc::new(RowSearch::read(&key.0, &key.1, column));
        lower.read = Some((key, read.clone()));
        read
    }

    /// The text in the search field of a lower table.
    pub fn lower_text(&self, place: Place) -> String {
        self.lower_searches.get(&place).map(|l| l.text.clone()).unwrap_or_default()
    }
}

/// The field in the toolbar.
pub fn field(shell: &mut Shell, ui: &mut egui::Ui, width: f32) {
    let found = shell.searched();
    let (mark, about) = found.mark(None);
    if advanced_search_field(ui, &mut shell.search, width, "main_search", mark, &about) {
        shell.search_window = Some(Draft { place: None, groups: found.draft(&shell.search, &Rule::default()), search: String::new() });
    }
}

/// The field of a lower table.
pub fn lower_field(shell: &mut Shell, ui: &mut egui::Ui, width: f32, place: Place) {
    let search = shell.lower_searched(place);
    let column = crate::details::columns(shell, place).1;
    let (mark, about) = search.found.mark(Some(column));
    let text = &mut shell.lower_searches.entry(place).or_default().text;
    if advanced_search_field(ui, text, width, &format!("search_{place:?}"), mark, &about) {
        let new = Rule { field: column.into(), ..Rule::default() };
        shell.search_window = Some(Draft { place: Some(place), groups: search.found.draft(text, &new), search: String::new() });
    }
}

/// The fields a rule may be about, those the window lists, and a new rule.
fn choices(shell: &mut Shell, w: &Draft, a: &Analysis) -> (Fields, Fields, Rule) {
    if let Some(place) = w.place {
        let (columns, column) = crate::details::columns(shell, place);
        let all = fields_of(&columns);
        return (all.clone(), all, Rule { field: column.into(), ..Rule::default() });
    }
    let all = rule_editor::fields(a, &shell.session.config().thresholds);
    // The columns the table shows, and any other a rule is about already.
    let view = crate::column_chooser::View { tab: shell.tab, filter: shell.filter(), tree: shell.tree_view };
    let places = view.places(a);
    let shown: Vec<String> = shell.columns.shown(&view.name(), &places).iter().filter_map(|s| places.get(s.place)).map(|p| p.column.header_in(a)).collect();
    let used = |id: &str| w.groups.iter().flatten().any(|r| r.field.eq_ignore_ascii_case(id));
    let mut fields: Fields = shown.iter().filter_map(|id| all.iter().find(|f| f.0 == *id)).cloned().collect();
    fields.extend(all.iter().filter(|f| used(&f.0) && !shown.contains(&f.0)).cloned());
    (all, fields, Rule::default())
}

/// The window, when it is open.
pub fn show(shell: &mut Shell, ctx: &egui::Context) {
    let Some(mut w) = shell.search_window.take() else { return };
    let a = shell.analysis();
    let (all, fields, new) = choices(shell, &w, &a);
    let wrong = |groups: &[Vec<Rule>]| match w.place {
        Some(_) => CellQuery::compile(groups, &all.iter().map(|f| f.0.as_str()).collect::<Vec<_>>()).err(),
        None => wrong(groups, &a),
    };
    let (mut open, mut done) = (true, None);
    crate::widgets::dialog(tr("Advanced Table Search"), ctx).open(&mut open).default_size([820.0, 330.0]).min_size([560.0, 240.0]).show(ctx, |ui| {
        let height = (ui.available_height() - 78.0).max(80.0);
        egui::ScrollArea::vertical().max_height(height).min_scrolled_height(height).auto_shrink(false).show(ui, |ui| {
            rule_editor::show(ui, &mut w.groups, &fields, &new, &mut w.search);
        });
        ui.separator();
        if ui.button(tr("Reset")).clicked() {
            w.groups = vec![vec![new.clone()]];
        }
        let errors: Vec<String> = wrong(&w.groups).map(|e| problem(&e)).into_iter().collect();
        let (ok, cancel) = footer(ui, &errors);
        done = (ok || cancel).then_some(ok);
    });
    if done == Some(true) {
        let text = query_text::write(&w.groups, |id| all.iter().find(|f| f.0.eq_ignore_ascii_case(id)).map_or_else(|| id.to_string(), |f| f.1.clone()));
        match w.place {
            Some(place) => shell.lower_searches.entry(place).or_default().text = text,
            None => shell.search = text,
        }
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
        let read = |text: &str| Found::read(text, &fields, |g| wrong(g, &a));
        assert!(matches!(read("  "), Found::Nothing));
        assert!(matches!(read("/Shop"), Found::Text(t) if t == "/shop"));
        for text in ["[ADRES] Contains 'x'", "[address] Contains 'x'"] {
            assert!(matches!(read(text), Found::Rules(g) if g[0][0].field == address && g[0][0].op == Op::Contains), "{text}");
        }
        for text in ["[Adres] Contains 'x' And", "[Yok] Contains 'x'", "[Adres] Matches Regex '('"] {
            assert!(matches!(read(text), Found::Wrong(..)), "{text}");
        }
    }

    #[test]
    fn a_lower_table_is_searched_in_one_column_or_by_rules_about_any() {
        let columns = ["Type", "From", "To"];
        let rows = [["Hyperlink", "/shop", "/a"], ["Image", "/blog", "/shop"]];
        let shown = |text: &str| {
            let search = RowSearch::read(text, &columns, "From");
            rows.iter().enumerate().filter(|(_, r)| search.wants(|c| r[c].to_string())).map(|(i, _)| i).collect::<Vec<_>>()
        };
        assert_eq!(shown("SHOP"), [0], "a text is looked for in one column only");
        assert_eq!(shown("[To] Contains 'shop' And [Type] Equals 'image'"), [1]);
        assert_eq!(shown("[Address] Contains 'shop'"), [0, 1], "rules that can't be followed leave nothing out");
        assert!(!RowSearch::read("[Address] Contains 'shop'", &columns, "From").on());
    }
}
