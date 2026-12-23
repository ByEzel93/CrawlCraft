//! The right-hand panel's Issues tab: a bar with Export, the found or all issues, a search and a
//! reset; a row of type buttons with their counts (Issues, Warnings, Opportunities, Total,
//! Disabled); and the table of issues with their type, priority, URLs and share. A click on an
//! issue opens its tab and filter; the row menu disables the selected issues, or gives them another
//! type or priority. With two crawls compared it has the numbers of both. Below the list, [`crate::issue_details`] explains the selected one.

use std::collections::HashSet;

use egui::{Rect, Sense, Stroke, Ui, pos2, vec2};

use crate::Shell;
use crate::i18n::{search_matches, tr, tr_args};
use crate::theme::Theme;
use crate::widgets::{CellMark, DataTable, Glyph, RowSelection, TableState, glyph, light_button, rows_text, search_field, toggle_button};
use crawlcraft_core::{FilterId, TabId};
use crawlcraft_engine::Command;
use crawlcraft_engine::crawl_comparison::{Move, Numbers, Shown as Listed};
use crawlcraft_engine::issues::{self, Issue, IssueChange, IssueChanges, IssueKind, Priority};

/// Which issues the table lists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shown {
    Kind(IssueKind),
    #[default]
    Total,
    Disabled,
}

/// The Issues tab's choices, kept between frames.
#[derive(Default)]
pub struct IssuesView {
    /// Every issue checked for, not only those found.
    pub every: bool,
    pub shown: Shown,
    pub search: String,
    /// The selected issues; the focused one is the tab and filter shown.
    selection: HashSet<(TabId, FilterId)>,
    anchor: Option<(TabId, FilterId)>,
    /// The pane below the list.
    pub details: crate::issue_details::Details,
    /// The table's widths and order while two crawls are compared.
    compared: TableState,
    /// The question before every change is undone is open.
    ask_reset: bool,
}

fn kind_mark(k: IssueKind) -> CellMark {
    match k {
        IssueKind::Issue => CellMark::Issue,
        IssueKind::Warning => CellMark::Warning,
        IssueKind::Opportunity => CellMark::Opportunity,
    }
}

fn priority_mark(p: Priority) -> CellMark {
    match p {
        Priority::High => CellMark::High,
        Priority::Medium => CellMark::Medium,
        Priority::Low => CellMark::Low,
    }
}

/// A line of the table.
struct Row {
    issue: Issue,
    name: String,
    /// Its filter's line in the comparison of two crawls, and the numbers there.
    line: Option<usize>,
    numbers: Option<Numbers>,
}

/// The headings after the priority, with one crawl and with two.
const NUMBERS: [&str; 2] = ["URLs", "% of Total"];
const COMPARED: [&str; 8] = ["Current", "Previous", "Change", "Change %", "Added", "New", "Removed", "Missing"];

impl Row {
    /// The number under one of [`NUMBERS`], or of [`COMPARED`], and whether it is a share.
    fn number(&self, column: usize, comparing: bool) -> Option<(f64, bool)> {
        if !comparing {
            return Some(if column == 0 { (self.issue.urls as f64, false) } else { (f64::from(self.issue.percent), true) });
        }
        let n = self.numbers.as_ref()?;
        match column {
            0 => Some((n.now as f64, false)),
            1 => Some((n.before as f64, false)),
            2 => Some((n.change as f64, false)),
            3 => Some((n.percent, true)),
            c => n.moves?.get(c - 4).map(|n| (*n as f64, false)),
        }
    }
}

/// Which URLs a click on column `col` of the table lists while two crawls are compared.
fn listed(col: usize) -> Listed {
    match col.checked_sub(3) {
        Some(1) => Listed::Previous,
        Some(c) => c.checked_sub(4).and_then(|m| Move::ALL.get(m)).map_or(Listed::Current, |m| Listed::Moved(*m)),
        None => Listed::Current,
    }
}

/// The issues to choose from: of the crawl shown, or of the two that are compared.
fn pool(shell: &Shell, counts: &crawlcraft_engine::FilterCounts, config: &crawlcraft_core::CrawlConfig) -> Vec<Row> {
    let (every, th) = (shell.issues_view.every, &config.thresholds);
    let row = |issue: Issue, line, numbers| Row { name: name(&issue, th), issue, line, numbers };
    if let Some(c) = shell.compare.comparison() {
        let shown = c.issues().into_iter().filter(|i| every || i.found || i.issue.disabled);
        return shown.map(|i| row(i.issue, i.line, i.line.and_then(|l| c.numbers(c.lines.get(l)?)))).collect();
    }
    // An issue switched off stays in the Disabled list whether it was found or not.
    issues::all(counts, config).into_iter().filter(|i| every || i.urls > 0 || i.disabled).map(|i| row(i, None, None)).collect()
}

/// An issue's name as listed: its tab and filter.
pub fn name(i: &Issue, th: &crawlcraft_core::Thresholds) -> String {
    format!("{}: {}", tr(i.tab.title()), tr(&i.filter.label(i.tab, th)))
}

pub fn show(shell: &mut Shell, ui: &mut Ui) {
    let counts = shell.counts();
    let config = shell.session.config();
    let comparing = shell.compare.comparison().is_some();
    let mut matching = pool(shell, &counts, &config);
    let view = &shell.issues_view;
    let query = view.search.trim().to_string();
    matching.retain(|r| query.is_empty() || search_matches(&r.name, &query));
    let among = |s: Shown, i: &Issue| match s {
        Shown::Kind(k) => !i.disabled && i.kind == k,
        Shown::Total => !i.disabled,
        Shown::Disabled => i.disabled,
    };
    let count = |s: Shown| matching.iter().filter(|r| among(s, &r.issue)).count();
    let chips = [
        (Shown::Kind(IssueKind::Issue), "Issues:"),
        (Shown::Kind(IssueKind::Warning), "Warnings:"),
        (Shown::Kind(IssueKind::Opportunity), "Opportunities:"),
        (Shown::Total, "Total:"),
        (Shown::Disabled, "Disabled:"),
    ]
    .map(|(s, label)| (s, format!("{} {}", tr(label), count(s))));
    let shown = view.shown;
    let mut list: Vec<Row> = matching.into_iter().filter(|r| among(shown, &r.issue)).collect();

    // The bar: Export, found or all, search, reset.
    let bar = ui.allocate_exact_size(vec2(ui.available_width(), Theme::FILTER_BAR_HEIGHT), Sense::hover()).0;
    let row = Rect::from_min_size(pos2(bar.left() + 6.5, bar.top() + Theme::BAR_INSET), vec2(bar.width() - 13.0, Theme::CONTROL_HEIGHT));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(row).layout(egui::Layout::left_to_right(egui::Align::Center)));
    child.spacing_mut().item_spacing = vec2(0.0, 0.0);
    let has = counts.get(TabId::Internal, FilterId::All) > 0;
    if light_button(&mut child, &tr("Export"), 94.5, Glyph::Upload, has).on_hover_text(tr("Export the issues found to a CSV file in Downloads")).clicked() {
        if comparing {
            crate::menu::apply(shell, crate::menu::MenuAction::CompareIssues, ui.ctx());
        } else {
            shell.run(Command::ExportIssues(shell.table_path("issues_overview")));
        }
    }
    child.add_space(6.0);
    for (every, label) in [(false, "Found in Crawl"), (true, "All Issues")] {
        if toggle_button(&mut child, &tr(label), shell.issues_view.every == every).clicked() {
            shell.issues_view.every = every;
        }
        child.add_space(2.0);
    }
    child.add_space(4.0);
    let search_w = (child.available_width() - 36.0).max(80.0);
    search_field(&mut child, &mut shell.issues_view.search, search_w, "issues_search", &tr("Search issues"));
    child.add_space(6.0);
    // The settings of compared crawls stay as they are.
    let changed = !comparing && !config.issue_changes.is_empty();
    let (r, reset) = child.allocate_exact_size(vec2(30.0, Theme::CONTROL_HEIGHT), if changed { Sense::click() } else { Sense::hover() });
    let fill = match (changed, reset.hovered()) {
        (false, _) => Theme::c().control_disabled,
        (true, true) => Theme::c().danger.gamma_multiply(0.85),
        (true, false) => Theme::c().danger,
    };
    child.painter().rect_filled(r, Theme::radius(), fill);
    glyph(child.painter(), Glyph::Reset, r.center(), if changed { egui::Color32::WHITE } else { Theme::c().text_disabled });
    let reset_label = tr("Reset all issues to their defaults");
    reset.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, changed, &reset_label));
    if reset.on_hover_text(&reset_label).clicked() {
        shell.issues_view.ask_reset = true;
    }
    confirm_reset(shell, ui.ctx());

    // The type buttons, at the right.
    let (strip, _) = ui.allocate_exact_size(vec2(ui.available_width(), Theme::CONTROL_HEIGHT + 8.0), Sense::hover());
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(strip.shrink2(vec2(6.5, 4.0))).layout(egui::Layout::right_to_left(egui::Align::Center)));
    child.spacing_mut().item_spacing = vec2(3.0, 0.0);
    for (s, label) in chips.iter().rev() {
        if toggle_button(&mut child, label, shell.issues_view.shown == *s).clicked() {
            shell.issues_view.shown = *s;
        }
    }

    // The table, sorted by the header clicked.
    let area = ui.available_rect_before_wrap();
    let (upper, lower) = crate::widgets::split(ui, "issues_edge", area, &mut shell.issues_view.details.share, false);
    let table_rect = Rect::from_min_max(pos2(upper.left() + 6.5, upper.top()), pos2(upper.right() - 6.5, upper.bottom()));
    let numbers: &[&str] = if comparing { &COMPARED } else { &NUMBERS };
    let headers: Vec<String> = ["Issue Name", "Issue Type", "Issue Priority"].iter().chain(numbers).map(|h| tr(h)).collect();
    let numeric: Vec<bool> = (0..headers.len()).map(|c| c > 2).collect();
    let mut state = std::mem::take(if comparing { &mut shell.issues_view.compared } else { &mut shell.issue_table });
    let widths: &[f32] = if comparing { &[70.0, 70.0, 70.0, 80.0, 70.0, 60.0, 70.0, 70.0] } else { &[60.0, 80.0] };
    state.ensure(&[&[230.0, 100.0, 100.0], widths].concat());
    if let Some((col, asc)) = state.sort {
        let number = |r: &Row| r.number(col.saturating_sub(3), comparing).map_or(f64::NEG_INFINITY, |n| n.0);
        list.sort_by(|a, b| {
            let o = match col {
                0 => a.name.cmp(&b.name),
                1 => a.issue.kind.cmp(&b.issue.kind),
                2 => a.issue.priority.cmp(&b.issue.priority),
                _ => number(a).total_cmp(&number(b)),
            };
            if asc { o } else { o.reverse() }
        });
    }
    let selected = list.iter().position(|r| Some((r.issue.tab, r.issue.filter)) == shell.overview_selected);
    let marked: std::collections::BTreeSet<usize> =
        list.iter().enumerate().filter(|(_, r)| shell.issues_view.selection.contains(&(r.issue.tab, r.issue.filter))).map(|(at, _)| at).collect();
    let empty = tr(if shell.issues_view.every || !query.is_empty() || shown != Shown::Total { "No matching issues" } else { "No issues found" });
    let cell = |r: usize, c: usize| -> String {
        let Some(row) = list.get(r) else { return String::new() };
        match c {
            0 => row.name.clone(),
            1 => tr(row.issue.kind.label()),
            2 => tr(row.issue.priority.label()),
            c => match row.number(c - 3, comparing) {
                Some((n, true)) => crate::overview::percent(n as f32),
                Some((n, false)) => format!("{n:.0}"),
                None => String::new(),
            },
        }
    };
    let marks = |r: usize, c: usize| {
        list.get(r).and_then(|row| match c {
            1 => Some(kind_mark(row.issue.kind)),
            2 => Some(priority_mark(row.issue.priority)),
            _ => None,
        })
    };
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(table_rect));
    let ev = DataTable {
        id: "issues",
        name: &tr("Issues"),
        headers: &headers,
        numeric: &numeric,
        rows: list.len(),
        selected,
        marked: Some(&|r| marked.contains(&r)),
        row_numbers: false,
        chooser: false,
        empty: Some(&empty),
        tree: None,
        marks: Some(&marks),
    }
    .show(&mut child, &mut state, cell);
    *(if comparing { &mut shell.issues_view.compared } else { &mut shell.issue_table }) = state;
    ui.painter().rect_stroke(table_rect, 0.0, Stroke::new(1.0, Theme::c().border_faint), egui::StrokeKind::Outside);
    let key = |r: usize| list.get(r).map(|r| (r.issue.tab, r.issue.filter));
    let mut rows = RowSelection { anchor: shell.issues_view.anchor.and_then(|a| (0..list.len()).find(|&r| key(r) == Some(a))), focus: selected, rows: marked };
    // An issue opened from elsewhere is selected, though not by a click here.
    if rows.rows.is_empty() {
        rows.rows.extend(selected);
    }
    if rows.apply(&ev, list.len()) {
        shell.issues_view.selection = rows.rows.iter().filter_map(|&r| key(r)).collect();
        shell.issues_view.anchor = rows.anchor.and_then(key);
        if let Some(line) = rows.focus.and_then(|r| list.get(r)?.line) {
            let kind = ev.clicked_col.map(listed).or(shell.compare.shown()).unwrap_or_default();
            crate::compare::show(shell, line, kind);
        } else if let Some((tab, filter)) = rows.focus.and_then(key) {
            shell.overview_selected = Some((tab, filter));
            shell.select(tab, filter);
        }
    }
    let picked: Vec<&Issue> = rows.rows.iter().filter_map(|&r| list.get(r)).map(|r| &r.issue).collect();
    let text = || rows_text(rows.rows.iter().copied(), headers.len(), cell);
    if let Some(resp) = &ev.response
        && !picked.is_empty()
    {
        resp.context_menu(|ui| row_menu(shell, ui, &picked, &text));
    }

    crate::issue_details::show(shell, ui, lower, &picked);
    ui.allocate_rect(area, Sense::hover());
}

/// Changes how some issues count. The open Configuration window gets the change too.
fn change(shell: &mut Shell, picked: &[&Issue], f: impl Fn(&mut IssueChange)) {
    let mut config = shell.session.config();
    for i in picked {
        config.issue_changes.change(&i.key(), &f);
    }
    keep(shell, config);
}

fn keep(shell: &mut Shell, config: crawlcraft_core::CrawlConfig) {
    shell.config_draft.issue_changes = config.issue_changes.clone();
    shell.session.set_config(config);
}

/// The row menu: switch the selected issues off or on, set their type or priority, or go back to
/// the defaults.
fn row_menu(shell: &mut Shell, ui: &mut Ui, picked: &[&Issue], text: &dyn Fn() -> String) {
    if shell.compare.on {
        // The settings of a compared crawl stay as they are.
        if ui.button(tr("Copy")).clicked() {
            ui.ctx().copy_text(text());
            ui.close();
        }
        return;
    }
    let changes = shell.session.config().issue_changes;
    let of = |i: &&Issue| changes.get(&i.key());
    let n = picked.len();
    let label = |one: &str, many: &str, n: usize| if picked.len() == 1 { tr(one) } else { tr_args(many, &[&n.to_string()]) };
    let off = picked.iter().filter(|i| i.disabled).count();
    if off < n && ui.button(label("Disable Issue", "Disable {0} Issues", n - off)).clicked() {
        change(shell, picked, |c| c.disabled = true);
        ui.close();
    }
    if off > 0 && ui.button(label("Enable Issue", "Enable {0} Issues", off)).clicked() {
        change(shell, picked, |c| c.disabled = false);
        ui.close();
    }
    ui.separator();
    ui.menu_button(tr("Set Type"), |ui| {
        let set = common(picked.iter().map(|i| of(i).kind));
        let default = common(picked.iter().map(|i| i.default.0)).map(IssueKind::label);
        if let Some(kind) = choices(ui, &IssueKind::ALL, IssueKind::label, set, default) {
            change(shell, picked, |c| c.kind = kind);
        }
    });
    ui.menu_button(tr("Set Priority"), |ui| {
        let set = common(picked.iter().map(|i| of(i).priority));
        let default = common(picked.iter().map(|i| i.default.1)).map(Priority::label);
        if let Some(priority) = choices(ui, &Priority::ALL, Priority::label, set, default) {
            change(shell, picked, |c| c.priority = priority);
        }
    });
    let differs = picked.iter().any(|i| of(i) != IssueChange::default());
    if ui.add_enabled(differs, egui::Button::new(tr("Reset to Default"))).clicked() {
        change(shell, picked, |c| *c = IssueChange::default());
        ui.close();
    }
    ui.separator();
    if ui.button(tr("Copy")).clicked() {
        ui.ctx().copy_text(text());
        ui.close();
    }
}

/// What all of `values` are, if they're the same.
fn common<T: PartialEq>(mut values: impl Iterator<Item = T>) -> Option<T> {
    let first = values.next()?;
    values.all(|v| v == first).then_some(first)
}

/// A choice among `all`, or back to the default; `set` is the one in force, where the selected
/// issues agree. Returns a new choice.
fn choices<T: Copy + PartialEq>(
    ui: &mut Ui,
    all: &[T],
    label: fn(T) -> &'static str,
    set: Option<Option<T>>,
    default: Option<&'static str>,
) -> Option<Option<T>> {
    let mut out = None;
    for &v in all {
        if ui.radio(set == Some(Some(v)), tr(label(v))).clicked() {
            out = Some(Some(v));
        }
    }
    ui.separator();
    let name = default.map_or_else(|| tr("Default"), |d| tr_args("Default ({0})", &[&tr(d)]));
    if ui.radio(set == Some(None), name).clicked() {
        out = Some(None);
    }
    if out.is_some() {
        ui.close();
    }
    out
}

/// Asks before every change to the issues is undone.
fn confirm_reset(shell: &mut Shell, ctx: &egui::Context) {
    if !shell.issues_view.ask_reset {
        return;
    }
    let text = tr("Every issue goes back to its own type and priority, and disabled issues are enabled again.");
    let answer = crate::widgets::confirm(ctx, Some(&tr("Reset Issues")), &text);
    if answer == Some(true) {
        let mut config = shell.session.config();
        config.issue_changes = IssueChanges::default();
        keep(shell, config);
    }
    if answer.is_some() {
        shell.issues_view.ask_reset = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_compared_crawls_have_their_issues_in_one_list() {
        let (mut shell, dir) = crate::compare_lower::tests::compared("issues");
        let rows = |shell: &mut Shell| {
            let (counts, config) = (shell.counts(), shell.session.config());
            pool(shell, &counts, &config)
        };
        let unanswered = |rows: Vec<Row>| rows.into_iter().find(|r| r.issue.key().contains("NoResponse")).expect("nobody answers there");
        let row = unanswered(rows(&mut shell));
        let numbers: Vec<Option<f64>> = (0..COMPARED.len()).map(|c| row.number(c, true).map(|n| n.0)).collect();
        assert_eq!(numbers[..3], [Some(3.0), Some(2.0), Some(1.0)], "now, before and the change");
        assert_eq!(numbers[4..].iter().flatten().sum::<f64>(), 1.0, "one URL is new");
        // The numbers don't depend on which of the two the window shows; a click on one lists its URLs.
        for (col, name) in COMPARED.iter().enumerate().filter(|(_, name)| !name.starts_with("Change")) {
            let kind = listed(col + 3);
            assert_eq!(kind.label(), *name);
            crate::compare::show(&mut shell, row.line.expect("its filter"), kind);
            let count = shell.compare.count(row.issue.tab, row.issue.filter).map(|n| n as f64);
            assert_eq!(count, numbers[col], "{name}");
            assert_eq!(unanswered(rows(&mut shell)).number(col, true).map(|n| n.0), numbers[col], "{name}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
