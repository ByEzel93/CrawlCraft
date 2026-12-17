//! The right-hand panel's Issues tab: a bar with Export, the found or all issues, a search and a
//! reset; a row of type buttons with their counts (Issues, Warnings, Opportunities, Total,
//! Disabled); and the table of issues with their type, priority, URLs and share. A click on an
//! issue opens its tab and filter; the row menu disables an issue or enables it again.

use std::collections::HashSet;

use egui::{Align2, Rect, Sense, Stroke, Ui, pos2, vec2};

use crate::Shell;
use crate::i18n::tr;
use crate::theme::Theme;
use crate::widgets::{CellMark, DataTable, Glyph, glyph, light_button, rows_text, search_field, toggle_button};
use crawlcraft_core::{FilterId, TabId};
use crawlcraft_engine::Command;
use crawlcraft_engine::issues::{self, Issue, IssueKind, Priority};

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
    pub disabled: HashSet<(TabId, FilterId)>,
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
    let th = shell.session.config().thresholds;
    let view = &shell.issues_view;
    let pool = if view.every { issues::all(&counts, &th) } else { issues::list(&counts, &th) };
    let query = view.search.trim().to_lowercase();
    let matching: Vec<(Issue, String)> =
        pool.into_iter().map(|i| (name(&i, &th), i)).map(|(n, i)| (i, n)).filter(|(_, n)| query.is_empty() || n.to_lowercase().contains(&query)).collect();
    let off = |i: &Issue| view.disabled.contains(&(i.tab, i.filter));
    let count = |s: Shown| {
        matching
            .iter()
            .filter(|(i, _)| match s {
                Shown::Kind(k) => !off(i) && i.kind == k,
                Shown::Total => !off(i),
                Shown::Disabled => off(i),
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
            Shown::Kind(k) => !off(i) && i.kind == k,
            Shown::Total => !off(i),
            Shown::Disabled => off(i),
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
    let (r, reset) = child.allocate_exact_size(vec2(30.0, Theme::CONTROL_HEIGHT), Sense::click());
    let fill = if reset.hovered() { Theme::c().danger.gamma_multiply(0.85) } else { Theme::c().danger };
    child.painter().rect_filled(r, Theme::radius(), fill);
    glyph(child.painter(), Glyph::Reset, r.center(), egui::Color32::WHITE);
    let reset_label = tr("Reset the search, the type shown and the disabled issues");
    reset.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &reset_label));
    if reset.on_hover_text(&reset_label).clicked() {
        shell.issues_view = IssuesView::default();
    }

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
        marked: None,
        row_numbers: false,
        chooser: false,
        empty: Some(&empty),
        tree: None,
        marks: Some(&marks),
    }
    .show(&mut child, &mut state, cell);
    let menu_row = state.menu_cell.map(|(r, _)| r);
    shell.issue_table = state;
    ui.painter().rect_stroke(table_rect, 0.0, Stroke::new(1.0, Theme::c().border_faint), egui::StrokeKind::Outside);
    let pick = ev.clicked_row.or(ev.moved_to).and_then(|r| list.get(r));
    if let Some((i, _)) = pick {
        shell.overview_selected = Some((i.tab, i.filter));
        shell.select(i.tab, i.filter);
    }
    if let Some(resp) = &ev.response
        && let Some((i, _)) = menu_row.and_then(|r| list.get(r))
    {
        let key = (i.tab, i.filter);
        resp.context_menu(|ui| {
            let disabled = shell.issues_view.disabled.contains(&key);
            if ui.button(tr(if disabled { "Enable Issue" } else { "Disable Issue" })).clicked() {
                if !shell.issues_view.disabled.remove(&key) {
                    shell.issues_view.disabled.insert(key);
                }
                ui.close();
            }
            if ui.button(tr("Copy")).clicked() {
                ui.ctx().copy_text(rows_text(menu_row, headers.len(), cell));
                ui.close();
            }
        });
    }

    // The footer: Copy puts the selected issue's line on the clipboard.
    let foot = Rect::from_min_max(pos2(area.left() + 6.5, area.bottom() - footer_h + 5.0), pos2(area.right() - 6.5, area.bottom() - 5.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(foot).layout(egui::Layout::left_to_right(egui::Align::Center)));
    if light_button(&mut child, &tr("Copy"), 90.0, Glyph::List, selected.is_some()).on_hover_text(tr("Copy the selected issue's line")).clicked() {
        child.ctx().copy_text(rows_text(selected, headers.len(), cell));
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
