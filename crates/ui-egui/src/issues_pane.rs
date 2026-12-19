//! The right-hand panel's Issues tab: a bar with Export, the found or all issues, a search and a
//! reset; a row of type buttons with their counts (Issues, Warnings, Opportunities, Total,
//! Disabled); and the table of issues with their type, priority, URLs and share. A click on an
//! issue opens its tab and filter; the row menu disables the selected issues, or gives them another
//! type or priority.

use std::collections::HashSet;

use egui::{Align2, Rect, Sense, Stroke, Ui, pos2, vec2};

use crate::Shell;
use crate::i18n::{tr, tr_args};
use crate::theme::Theme;
use crate::widgets::{CellMark, DataTable, Glyph, RowSelection, glyph, light_button, rows_text, search_field, toggle_button};
use crawlcraft_core::{FilterId, TabId};
use crawlcraft_engine::Command;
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

/// An issue's name as listed: its tab and filter.
fn name(i: &Issue, th: &crawlcraft_core::Thresholds) -> String {
    format!("{}: {}", tr(i.tab.title()), tr(&i.filter.label(i.tab, th)))
}

pub fn show(shell: &mut Shell, ui: &mut Ui) {
    let counts = shell.counts();
    let config = shell.session.config();
    let th = &config.thresholds;
    let view = &shell.issues_view;
    // An issue switched off stays in the Disabled list whether it was found or not.
    let pool = issues::all(&counts, &config).into_iter().filter(|i| view.every || i.urls > 0 || i.disabled);
    let query = view.search.trim().to_lowercase();
    let matching: Vec<(Issue, String)> =
        pool.map(|i| (name(&i, th), i)).map(|(n, i)| (i, n)).filter(|(_, n)| query.is_empty() || n.to_lowercase().contains(&query)).collect();
    let count = |s: Shown| {
        matching
            .iter()
            .filter(|(i, _)| match s {
                Shown::Kind(k) => !i.disabled && i.kind == k,
                Shown::Total => !i.disabled,
                Shown::Disabled => i.disabled,
            })
            .count()
    };
    let chips = [
        (Shown::Kind(IssueKind::Issue), "Issues:"),
        (Shown::Kind(IssueKind::Warning), "Warnings:"),
        (Shown::Kind(IssueKind::Opportunity), "Opportunities:"),
        (Shown::Total, "Total:"),
        (Shown::Disabled, "Disabled:"),
    ]
    .map(|(s, label)| (s, format!("{} {}", tr(label), count(s))));
    let shown = view.shown;
    let mut list: Vec<(Issue, String)> = matching
        .into_iter()
        .filter(|(i, _)| match shown {
            Shown::Kind(k) => !i.disabled && i.kind == k,
            Shown::Total => !i.disabled,
            Shown::Disabled => i.disabled,
        })
        .collect();

    // The bar: Export, found or all, search, reset.
    let bar = ui.allocate_exact_size(vec2(ui.available_width(), Theme::FILTER_BAR_HEIGHT), Sense::hover()).0;
    let row = Rect::from_min_size(pos2(bar.left() + 6.5, bar.top() + Theme::BAR_INSET), vec2(bar.width() - 13.0, Theme::CONTROL_HEIGHT));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(row).layout(egui::Layout::left_to_right(egui::Align::Center)));
    child.spacing_mut().item_spacing = vec2(0.0, 0.0);
    let has = counts.get(TabId::Internal, FilterId::All) > 0;
    if light_button(&mut child, &tr("Export"), 94.5, Glyph::Upload, has).on_hover_text(tr("Export the issues found to a CSV file in Downloads")).clicked() {
        shell.run(Command::ExportIssues(shell.export_path("issues_overview", "csv")));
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
    search_field(&mut child, &mut shell.issues_view.search, search_w, "issues_search", &tr("Search issues"), false);
    child.add_space(6.0);
    let changed = !config.issue_changes.is_empty();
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
    let footer_h = Theme::CONTROL_HEIGHT + 10.0;
    let area = ui.available_rect_before_wrap();
    let table_rect = Rect::from_min_max(pos2(area.left() + 6.5, area.top()), pos2(area.right() - 6.5, area.bottom() - footer_h));
    let headers: Vec<String> = ["Issue Name", "Issue Type", "Issue Priority", "URLs", "% of Total"].iter().map(|h| tr(h)).collect();
    let numeric = [false, false, false, true, true];
    let mut state = std::mem::take(&mut shell.issue_table);
    state.ensure(&[230.0, 100.0, 100.0, 60.0, 80.0]);
    if let Some((col, asc)) = state.sort {
        list.sort_by(|(a, an), (b, bn)| {
            let o = match col {
                0 => an.cmp(bn),
                1 => a.kind.cmp(&b.kind),
                2 => a.priority.cmp(&b.priority),
                3 => a.urls.cmp(&b.urls),
                _ => a.percent.total_cmp(&b.percent),
            };
            if asc { o } else { o.reverse() }
        });
    }
    let selected = list.iter().position(|(i, _)| Some((i.tab, i.filter)) == shell.overview_selected);
    let marked: std::collections::BTreeSet<usize> =
        (0..list.len()).filter(|&r| shell.issues_view.selection.contains(&(list[r].0.tab, list[r].0.filter))).collect();
    let empty = tr(if shell.issues_view.every || !query.is_empty() || shown != Shown::Total { "No matching issues" } else { "No issues found" });
    let cell = |r: usize, c: usize| -> String {
        let Some((i, n)) = list.get(r) else { return String::new() };
        match c {
            0 => n.clone(),
            1 => tr(i.kind.label()),
            2 => tr(i.priority.label()),
            3 => i.urls.to_string(),
            _ => crate::overview::percent(i.percent),
        }
    };
    let marks = |r: usize, c: usize| {
        list.get(r).and_then(|(i, _)| match c {
            1 => Some(kind_mark(i.kind)),
            2 => Some(priority_mark(i.priority)),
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
    shell.issue_table = state;
    ui.painter().rect_stroke(table_rect, 0.0, Stroke::new(1.0, Theme::c().border_faint), egui::StrokeKind::Outside);
    let key = |r: usize| list.get(r).map(|(i, _)| (i.tab, i.filter));
    let mut rows = RowSelection { anchor: shell.issues_view.anchor.and_then(|a| (0..list.len()).find(|&r| key(r) == Some(a))), focus: selected, rows: marked };
    // An issue opened from elsewhere is selected, though not by a click here.
    if rows.rows.is_empty() {
        rows.rows.extend(selected);
    }
    if rows.apply(&ev, list.len()) {
        shell.issues_view.selection = rows.rows.iter().filter_map(|&r| key(r)).collect();
        shell.issues_view.anchor = rows.anchor.and_then(key);
        if let Some((tab, filter)) = rows.focus.and_then(key) {
            shell.overview_selected = Some((tab, filter));
            shell.select(tab, filter);
        }
    }
    let picked: Vec<&Issue> = rows.rows.iter().filter_map(|&r| list.get(r)).map(|(i, _)| i).collect();
    let text = || rows_text(rows.rows.iter().copied(), headers.len(), cell);
    if let Some(resp) = &ev.response
        && !picked.is_empty()
    {
        resp.context_menu(|ui| row_menu(shell, ui, &picked, &text));
    }

    // The footer: Copy puts the selected issues' lines on the clipboard.
    let foot = Rect::from_min_max(pos2(area.left() + 6.5, area.bottom() - footer_h + 5.0), pos2(area.right() - 6.5, area.bottom() - 5.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(foot).layout(egui::Layout::left_to_right(egui::Align::Center)));
    if light_button(&mut child, &tr("Copy"), 90.0, Glyph::List, !picked.is_empty()).on_hover_text(tr("Copy the selected issues")).clicked() {
        child.ctx().copy_text(text());
    }
    let shown_n = list.len();
    child.painter().text(
        pos2(foot.right(), foot.center().y),
        Align2::RIGHT_CENTER,
        format!("{} {shown_n}", tr("Shown:")),
        Theme::font(Theme::FONT),
        Theme::c().text_muted,
    );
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
    let mut answer = None;
    egui::Modal::new(egui::Id::unique("issues_reset")).show(ctx, |ui| {
        ui.set_max_width(380.0);
        ui.label(egui::RichText::new(tr("Reset Issues")).strong());
        ui.label(tr("Every issue goes back to its own type and priority, and disabled issues are enabled again."));
        ui.add_space(10.0);
        answer = crate::widgets::ok_cancel(ui, true);
    });
    if answer == Some(true) {
        let mut config = shell.session.config();
        config.issue_changes = IssueChanges::default();
        keep(shell, config);
    }
    if answer.is_some() {
        shell.issues_view.ask_reset = false;
    }
}
