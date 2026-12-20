//! The lower window's PageSpeed Details tab: the page's measurements and the audits it fails as a
//! tree, and beside it what the picked audit found.

use std::collections::HashSet;
use std::sync::Arc;

use crawlcraft_core::PageRecord;
use crawlcraft_core::pagespeed::{Audit, Metric, PAGE_GROUPS, PageSpeed, Row};
use crawlcraft_engine::Command;
use crawlcraft_engine::reports::Table;
use egui::{Stroke, Ui};

use crate::Shell;
use crate::details::{Rows, TextRows, arranged, table_of};
use crate::i18n::{message, tr, tr_args};
use crate::theme::Theme;
use crate::widgets::{self, CellMark, DataTable, Glyph, TableState, TreeCell, placeholder};

const INSIGHTS: &str = "Insights";
const DIAGNOSTICS: &str = "Diagnostics";

/// The widths of [`Row::HEADERS`].
const WIDTHS: [f32; Row::HEADERS.len()] = [330.0, 90.0, 110.0, 100.0, 80.0, 300.0];

/// A row of the tree: a group, or a measurement or a failed audit in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Line {
    Group(&'static str),
    Metric(Metric),
    Audit(Audit),
}

pub struct State {
    /// The tree's share of the width.
    share: f32,
    closed: HashSet<&'static str>,
    picked: Option<Line>,
    tree: TableState,
    /// The columns the picked audit fills, by their place in [`Row::HEADERS`].
    columns: Vec<usize>,
    /// What it found, after the search.
    found: Arc<TextRows>,
}

impl Default for State {
    fn default() -> Self {
        State { share: 0.5, closed: HashSet::from(PAGE_GROUPS), picked: None, tree: TableState::default(), columns: Vec::new(), found: Arc::default() }
    }
}

impl State {
    /// The names and widths of the table's columns.
    pub fn columns(&self) -> (Vec<&'static str>, Vec<f32>) {
        self.columns.iter().filter_map(|&c| Some((*Row::HEADERS.get(c)?, *WIDTHS.get(c)?))).unzip()
    }
}

/// Export beside the search: the rows of the picked audit.
pub fn toolbar(shell: &mut Shell, ui: &mut Ui) {
    let s = &shell.pagespeed_details;
    let ready = !s.found.is_empty();
    let tip = if ready { "Export the rows shown to a CSV file in Downloads" } else { "No item selected" };
    if widgets::light_button(ui, &tr("Export"), 94.5, Glyph::Upload, ready).on_hover_text(tr(tip)).clicked() {
        let table = Table { headers: s.columns().0.iter().map(|h| (*h).to_string()).collect(), rows: s.found.as_ref().clone() };
        let path = shell.export_path("pagespeed_details", "csv");
        shell.run(Command::ExportTable { table, path });
    }
}

/// Draws the tree and the table; returns how many rows the table has.
pub fn show(shell: &mut Shell, ui: &mut Ui, page: &PageRecord, pages: usize) -> usize {
    shell.pagespeed_details.found = Arc::default();
    let config = shell.session.config().pagespeed;
    if pages > 1 {
        placeholder(ui, &tr("Multiple URLs selected"));
        return 0;
    }
    let Some(p) = page.pagespeed.as_deref() else {
        let why =
            if config.enabled { "No PageSpeed data for this URL" } else { "PageSpeed isn't connected. Connect it in Configuration > API Access > PageSpeed." };
        placeholder(ui, &tr(why));
        return 0;
    };
    if let Some(why) = &p.failure {
        placeholder(ui, &format!("{}\n{}", tr("PageSpeed Status"), message(&why.text())));
        return 0;
    }
    let needle = shell.detail_needle();
    let s = &mut shell.pagespeed_details;
    let shown: Vec<Metric> = Metric::all().filter(|m| config.shows(*m)).collect();
    let (left, right) = widgets::split(ui, "pagespeed_edge", ui.available_rect_before_wrap(), &mut s.share, true);
    let before = s.picked;
    tree(&mut ui.new_child(egui::UiBuilder::new().max_rect(left)), p, &shown, s, &needle);
    if s.picked != before {
        shell.detail_selection.clear();
        shell.detail_table.sort = None;
    }
    ui.painter().vline(right.left(), right.y_range(), Stroke::new(1.0, Theme::c().border));
    let mut side = ui.new_child(egui::UiBuilder::new().max_rect(right));
    let Some(Line::Audit(audit)) = s.picked else {
        placeholder(&mut side, &tr(if matches!(s.picked, Some(Line::Metric(_))) { "No data for the selected item" } else { "No item selected" }));
        return 0;
    };
    let rows = p.rows.get(&audit).filter(|_| p.failed.contains(&audit)).map(Vec::as_slice).unwrap_or_default();
    let (columns, found) = filled(rows);
    if found.is_empty() {
        placeholder(&mut side, &tr("No data for the selected item"));
        return 0;
    }
    // A search for the audit's own name shows all it found.
    let named = tr(audit.label()).to_lowercase().contains(&needle);
    s.columns = columns;
    s.found = Arc::new(arranged(found, if named { "" } else { &needle }, shell.detail_table.sort));
    let rows = Rows::Shared(s.found.clone());
    widgets::heading(&mut side, &tr(audit.label()));
    table_of(shell, &mut side, &rows, true)
}

/// The columns some row has something in, and the rows with only those.
fn filled(rows: &[Row]) -> (Vec<usize>, TextRows) {
    let cells: Vec<[String; Row::HEADERS.len()]> = rows.iter().map(Row::cells).collect();
    let columns: Vec<usize> = (0..Row::HEADERS.len()).filter(|&c| cells.iter().any(|r| r.get(c).is_some_and(|cell| !cell.trim().is_empty()))).collect();
    let text = |row: &[String; Row::HEADERS.len()], c: usize| {
        row.get(c).map_or_else(String::new, |cell| if c + 1 == Row::HEADERS.len() { tr(cell) } else { cell.clone() })
    };
    let found = cells.iter().map(|r| columns.iter().map(|&c| text(r, c)).collect()).collect();
    (columns, found)
}

/// The failed audits of one of the two groups, the worst first.
fn audits(p: &PageSpeed, insights: bool) -> Vec<Audit> {
    let mut own: Vec<Audit> = p.failed.iter().copied().filter(|a| a.is_insight() == insights).collect();
    own.sort_by(|a, b| p.score(*a).unwrap_or(1.0).total_cmp(&p.score(*b).unwrap_or(1.0)));
    own
}

/// The rows on screen. A search opens every group and leaves the rows that match.
fn lines(p: &PageSpeed, shown: &[Metric], closed: &HashSet<&'static str>, needle: &str, sort: Option<(usize, bool)>) -> Vec<Line> {
    let metrics = PAGE_GROUPS.map(|group| (group, shown.iter().copied().filter(|m| m.info().group == group).map(Line::Metric).collect::<Vec<_>>()));
    let failed = [(INSIGHTS, true), (DIAGNOSTICS, false)].map(|(group, insights)| (group, audits(p, insights).into_iter().map(Line::Audit).collect()));
    let mut out = Vec::new();
    for (group, mut own) in metrics.into_iter().chain(failed) {
        own.retain(|l| needle.is_empty() || name(p, *l).to_lowercase().contains(needle) || value(p, *l).to_lowercase().contains(needle));
        if own.is_empty() && (!needle.is_empty() || PAGE_GROUPS.contains(&group)) {
            continue;
        }
        widgets::sort_by_column(&mut own, sort, |l, col| cell(p, *l, col));
        out.push(Line::Group(group));
        if !needle.is_empty() || !closed.contains(group) {
            out.append(&mut own);
        }
    }
    out
}

fn name(p: &PageSpeed, line: Line) -> String {
    match line {
        Line::Group(g @ (INSIGHTS | DIAGNOSTICS)) => format!("{} ({})", tr(g), audits(p, g == INSIGHTS).len()),
        Line::Group(g) => tr(g),
        Line::Metric(m) => tr(m.info().label),
        Line::Audit(a) => tr(a.label()),
    }
}

/// A measurement, or what an audit measured or would save.
fn value(p: &PageSpeed, line: Line) -> String {
    let audit = match line {
        Line::Group(_) => return String::new(),
        Line::Metric(m) => return p.value(m).map_or_else(|| tr("No data"), |v| tr(&m.text(v))),
        Line::Audit(a) => a,
    };
    let measured = |id: &str, text: &str| p.value_of(id).map(|v| tr_args(text, &[&format!("{v:.0}")]));
    let by_kind = match audit {
        Audit::JavaScriptTime => measured("javascript_ms", "{0} ms"),
        Audit::MainThread => measured("main_thread_ms", "{0} ms"),
        Audit::DependencyTree => measured("chain_ms", "{0} ms"),
        Audit::DomSize => measured("dom_elements", "{0} elements"),
        Audit::NetworkPayload => p.value_of("page_bytes").map(kilobytes),
        _ => None,
    };
    by_kind.unwrap_or_else(|| {
        let saved = p.saved(audit);
        let bytes = saved.bytes.filter(|b| *b > 0.0).map(kilobytes);
        let ms = saved.ms.filter(|ms| *ms >= 0.5).map(|ms| tr_args("{0} ms", &[&format!("{ms:.0}")]));
        let parts: Vec<String> = bytes.into_iter().chain(ms).collect();
        if parts.is_empty() { String::new() } else { tr_args("Could save {0}", &[&parts.join(", ")]) }
    })
}

fn cell(p: &PageSpeed, line: Line, col: usize) -> String {
    if col == 0 { name(p, line) } else { value(p, line) }
}

fn kilobytes(bytes: f64) -> String {
    format!("{:.1} KB", bytes / 1024.0)
}

fn tree(ui: &mut Ui, p: &PageSpeed, metrics: &[Metric], s: &mut State, needle: &str) {
    let lines = lines(p, metrics, &s.closed, needle, s.tree.sort);
    // Both columns fit at first, so the values aren't out of sight.
    let room = (ui.available_width() - 48.0).max(240.0);
    s.tree.ensure(&[room * 0.58, room * 0.42]);
    let place = |row: usize| match lines.get(row) {
        Some(Line::Group(g)) => TreeCell { branch: true, open: !needle.is_empty() || !s.closed.contains(g), bare: true, ..Default::default() },
        _ => TreeCell { depth: 1, bare: true, ..Default::default() },
    };
    let mark = |row: usize, col: usize| match lines.get(row) {
        Some(Line::Audit(a)) if col == 0 => p.score(*a).map(|score| if score < 0.5 { CellMark::Issue } else { CellMark::Warning }),
        _ => None,
    };
    let cell = |row: usize, col: usize| lines.get(row).map(|l| cell(p, *l, col)).unwrap_or_default();
    let ev = DataTable {
        id: "pagespeed_tree",
        name: &tr("PageSpeed Details"),
        headers: &["Name", "Value"].map(tr),
        numeric: &[false; 2],
        rows: lines.len(),
        selected: s.picked.and_then(|p| lines.iter().position(|l| *l == p)),
        marked: None,
        row_numbers: false,
        chooser: false,
        empty: Some(&tr("Nothing matches the search")),
        tree: Some(&place),
        marks: Some(&mark),
    }
    .show(ui, &mut s.tree, cell);
    if let Some(Line::Group(group)) = ev.toggled_row.and_then(|r| lines.get(r))
        && !s.closed.remove(group)
    {
        s.closed.insert(group);
    }
    if let Some(line) = ev.clicked_row.or(ev.moved_to).or(ev.secondary_row).and_then(|r| lines.get(r)) {
        s.picked = Some(*line);
    }
    let at = s.tree.menu_cell;
    let Some(resp) = &ev.response else { return };
    resp.context_menu(|ui| {
        if ui.button(tr("Copy")).clicked() {
            ui.ctx().copy_text(at.map(|(row, col)| cell(row, col)).unwrap_or_default());
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page() -> PageSpeed {
        PageSpeed {
            values: [("performance_score", 57.0), ("unused_css_bytes", 2048.0), ("unused_css_ms", 300.0), ("dom_elements", 4000.0)]
                .map(|(k, v)| (k.to_string(), v))
                .into(),
            failed: vec![Audit::UnusedCss, Audit::DomSize, Audit::RenderBlocking],
            scores: [(Audit::UnusedCss, 0.0), (Audit::DomSize, 0.5), (Audit::RenderBlocking, 0.0)].into(),
            ..PageSpeed::default()
        }
    }

    #[test]
    fn failed_audits_come_in_two_groups_with_the_worst_first() {
        let p = page();
        let score = Metric::from_id("performance_score").expect("a measurement");
        let all = lines(&p, &[score], &HashSet::new(), "", None);
        let expected = [
            Line::Group(PAGE_GROUPS[0]),
            Line::Metric(score),
            Line::Group(INSIGHTS),
            Line::Audit(Audit::RenderBlocking),
            Line::Audit(Audit::DomSize),
            Line::Group(DIAGNOSTICS),
            Line::Audit(Audit::UnusedCss),
        ];
        assert_eq!(all, expected);
        let closed = HashSet::from([INSIGHTS, DIAGNOSTICS]);
        assert_eq!(lines(&p, &[], &closed, "", None), [Line::Group(INSIGHTS), Line::Group(DIAGNOSTICS)]);
        let needle = Audit::DomSize.label().to_lowercase();
        assert_eq!(lines(&p, &[score], &closed, &needle, None), [Line::Group(INSIGHTS), Line::Audit(Audit::DomSize)], "a search opens the groups");
    }

    #[test]
    fn an_audit_says_what_it_measured_or_would_save() {
        let p = page();
        assert_eq!(value(&p, Line::Audit(Audit::UnusedCss)), "Could save 2.0 KB, 300 ms");
        assert_eq!(value(&p, Line::Audit(Audit::DomSize)), "4000 elements");
        assert_eq!(value(&p, Line::Audit(Audit::RenderBlocking)), "");
    }

    #[test]
    fn the_table_has_only_the_columns_an_audit_fills() {
        let rows = [Row { item: "a.css".into(), saved_bytes: Some(10.0), ..Row::default() }, Row { item: "b.css".into(), ..Row::default() }];
        let (columns, found) = filled(&rows);
        assert_eq!(columns, [0, 2]);
        assert_eq!(found, [["a.css", "10"], ["b.css", ""]]);
        assert!(filled(&[]).1.is_empty());
    }
}
