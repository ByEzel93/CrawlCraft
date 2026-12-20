//! The lower window's Accessibility Details tab: the rules by what they found on the selected pages,
//! and beside them where on the pages the picked one found it.

use std::collections::HashSet;
use std::sync::mpsc::Receiver;

use crawlcraft_core::a11y::{self, Outcome, RULES};
use crawlcraft_core::extraction::Item;
use crawlcraft_engine::locate::ShownPage;
use egui::{Stroke, Ui, vec2};

use crate::i18n::{tr, tr_args};
use crate::theme::Theme;
use crate::widgets::{self, DataTable, TableState, TreeCell, placeholder};
use crate::{DetailTab, Shell};

/// The most places listed on screen; an export has them all.
const SHOWN: usize = 1000;

/// What the tables are from: the data's generation and the pages.
type Key = (u64, Vec<String>);

/// A row of the tree: an outcome, or a rule under it.
type Line = (Outcome, Option<u16>);

pub struct State {
    /// The tree's share of the width.
    share: f32,
    open: HashSet<Outcome>,
    picked: Option<Line>,
    rules: Option<(Key, a11y::ByOutcome)>,
    /// The places of a picked rule.
    places: Option<(Key, Line, Vec<a11y::Place>)>,
    /// The order the places are in.
    order: Option<(usize, bool)>,
    place: Option<usize>,
    tree: TableState,
    table: TableState,
    opening: Option<Receiver<Result<ShownPage, String>>>,
    /// The browser window opened last.
    shown: Option<ShownPage>,
}

impl Default for State {
    fn default() -> Self {
        State {
            share: 0.55,
            open: HashSet::from([Outcome::Fail, Outcome::Incomplete]),
            picked: None,
            rules: None,
            places: None,
            order: None,
            place: None,
            tree: TableState::default(),
            table: TableState::default(),
            opening: None,
            shown: None,
        }
    }
}

/// What is chosen from the places' menu.
enum Show {
    InBrowser(String, String),
    InHtml(String, String),
}

/// Draws the tree and the places; returns how many rules the tree shows.
pub fn show(shell: &mut Shell, ui: &mut Ui, urls: &[String]) -> usize {
    let key = (shell.session.view_generation(), urls.to_vec());
    if shell.accessibility.rules.as_ref().is_none_or(|(k, _)| *k != key) {
        let found = shell.session.with_data(|d| a11y::outcomes(urls.iter().filter_map(|u| d.get(u))));
        shell.accessibility.rules = Some((key.clone(), found));
    }
    let needle = shell.detail_needle();
    let s = &mut shell.accessibility;
    let rules = s.rules.as_ref().map(|(_, r)| r.as_slice()).unwrap_or_default();
    if rules.is_empty() {
        let off = shell.session.with_data(|d| urls.iter().filter_map(|u| d.get(u)).all(|r| !r.has(Item::Accessibility)));
        let why = if off { "Accessibility wasn't checked. Turn it on in Configuration > Crawl > Extraction." } else { "No accessibility data for these URLs" };
        placeholder(ui, &tr(why));
        return 0;
    }
    let lines = lines(rules, &s.open, &needle, s.tree.sort);
    let area = ui.available_rect_before_wrap();
    let (left, right) = widgets::split(ui, "accessibility_edge", area, &mut s.share, true);
    tree(&mut ui.new_child(egui::UiBuilder::new().max_rect(left)), &lines, s, !needle.is_empty());
    ui.painter().vline(right.left(), right.y_range(), Stroke::new(1.0, Theme::c().border));
    let mut side = ui.new_child(egui::UiBuilder::new().max_rect(right));
    let count = lines.iter().filter(|l| l.1.is_some()).count();
    let Some((outcome, Some(rule))) = s.picked else {
        placeholder(&mut side, &tr("No issue selected"));
        return count;
    };
    let line = (outcome, Some(rule));
    if s.order != s.table.sort || s.places.as_ref().is_none_or(|(k, l, _)| (k, *l) != (&key, line)) {
        // During a crawl the data changes all the time; the same pages keep their place.
        if s.places.as_ref().is_none_or(|(k, l, _)| (&k.1, *l) != (&key.1, line)) {
            s.place = None;
        }
        let limit = if s.table.sort.is_some() { usize::MAX } else { SHOWN };
        let mut found = shell.session.with_data(|d| a11y::places(urls.iter().filter_map(|u| d.get(u)), outcome, rule, limit));
        widgets::sort_by_column(&mut found, s.table.sort, place_cell);
        found.truncate(SHOWN);
        s.order = s.table.sort;
        s.places = Some((key, line, found));
    }
    if let Some(chosen) = places(&mut side, rule, s) {
        act(shell, ui.ctx(), chosen);
    }
    count
}

/// The rule a table index names. Every index comes from `RULES` itself, so it is in range.
#[allow(clippy::indexing_slicing, reason = "every rule index is built from RULES by this module, so it is in range")]
fn rule_at(i: u16) -> &'static a11y::Rule {
    &RULES[usize::from(i)]
}

/// The rows on screen. A search opens every outcome and leaves the rules that match.
fn lines(rules: &[(Outcome, Vec<u16>)], open: &HashSet<Outcome>, needle: &str, sort: Option<(usize, bool)>) -> Vec<Line> {
    let mut out = Vec::new();
    for (outcome, rules) in rules {
        let fits = |i: &&u16| {
            let r = rule_at(**i);
            needle.is_empty() || [r.label, r.level.label(), r.impact.label()].iter().any(|t| tr(t).to_lowercase().contains(needle))
        };
        let mut found: Vec<u16> = rules.iter().filter(fits).copied().collect();
        widgets::sort_by_column(&mut found, sort, |&i, col| rule_cell(i, col));
        if found.is_empty() {
            continue;
        }
        out.push((*outcome, None));
        if open.contains(outcome) || !needle.is_empty() {
            out.extend(found.into_iter().map(|i| (*outcome, Some(i))));
        }
    }
    out
}

fn rule_cell(i: u16, col: usize) -> String {
    let r = rule_at(i);
    tr(match col {
        0 => r.label,
        1 => r.level.label(),
        _ => r.impact.label(),
    })
}

fn group(outcome: Outcome) -> String {
    tr(match outcome {
        Outcome::Fail => "Fail: the page breaks the rule",
        Outcome::Incomplete => "Incomplete: a person has to check",
        Outcome::NotApplicable => "Not Applicable: the page has nothing to check",
        Outcome::Pass => "Pass: the page keeps to the rule",
    })
}

fn tree(ui: &mut Ui, lines: &[Line], s: &mut State, searching: bool) {
    s.tree.ensure(&[290.0, 105.0, 80.0]);
    let place = |row: usize| match lines.get(row) {
        Some((outcome, None)) => TreeCell { branch: true, open: searching || s.open.contains(outcome), bare: true, ..Default::default() },
        _ => TreeCell { depth: 1, bare: true, ..Default::default() },
    };
    let cell = |(outcome, rule): Line, col: usize| match rule {
        Some(i) => rule_cell(i, col),
        None if col == 0 => group(outcome),
        None => String::new(),
    };
    let ev = DataTable {
        id: "accessibility_tree",
        name: &tr("Accessibility Details"),
        headers: &["Issue", "Guidelines", "Impact"].map(tr),
        numeric: &[false; 3],
        rows: lines.len(),
        selected: s.picked.and_then(|p| lines.iter().position(|l| *l == p)),
        marked: None,
        row_numbers: false,
        chooser: false,
        empty: Some(&tr("Nothing matches the search")),
        tree: Some(&place),
        marks: None,
    }
    .show(ui, &mut s.tree, |row, col| lines.get(row).map(|l| cell(*l, col)).unwrap_or_default());
    if let Some((outcome, None)) = ev.toggled_row.and_then(|r| lines.get(r))
        && !s.open.remove(outcome)
    {
        s.open.insert(*outcome);
    }
    if let Some(line) = ev.clicked_row.or(ev.moved_to).or(ev.secondary_row).and_then(|r| lines.get(r)) {
        s.picked = Some(*line);
    }
    let menu_cell = s.tree.menu_cell;
    let Some(resp) = &ev.response else { return };
    resp.context_menu(|ui| {
        let Some((line, col)) = menu_cell.and_then(|(row, col)| lines.get(row).map(|l| (*l, col))) else { return };
        if ui.button(tr("Copy")).clicked() {
            ui.ctx().copy_text(cell(line, col));
        }
        if let Some(i) = line.1
            && ui.button(tr("Open the Rule's Help in Browser")).clicked()
        {
            widgets::open_in_browser(ui.ctx(), &[rule_at(i).help()]);
        }
    });
}

/// The rule with a link to its help, above the places.
fn header(ui: &mut Ui, rule: &a11y::Rule) {
    let bar = ui.available_rect_before_wrap();
    let bar = bar.with_max_y(bar.top() + Theme::HEADER_HEIGHT);
    widgets::heading(ui, &tr(rule.label));
    let link = egui::Rect::from_min_max(egui::pos2(bar.right() - 70.0, bar.top() + 1.0), bar.max - vec2(8.0, 1.0));
    ui.painter().rect_filled(link.expand2(vec2(6.0, 0.0)), 0.0, Theme::c().background);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(link).layout(egui::Layout::right_to_left(egui::Align::Center)));
    if child.link(tr("Help")).on_hover_text(rule.help()).clicked() {
        widgets::open_in_browser(child.ctx(), &[rule.help()]);
    }
}

fn place_cell(p: &a11y::Place, col: usize) -> String {
    match (col, &p.selector, p.more) {
        (0, ..) => p.address.clone(),
        (_, Some(selector), _) => selector.clone(),
        (_, None, 0) => String::new(),
        (_, None, n) => tr_args("{0} elements not listed", &[&n.to_string()]),
    }
}

fn places(ui: &mut Ui, rule: u16, s: &mut State) -> Option<Show> {
    header(ui, rule_at(rule));
    let found = s.places.as_ref().map(|(_, _, p)| p.as_slice()).unwrap_or_default();
    s.table.ensure(&[230.0, 420.0]);
    let ev = DataTable {
        id: "accessibility_places",
        name: &tr("Location on Page"),
        headers: &["Address", "Location on Page"].map(tr),
        numeric: &[false; 2],
        rows: found.len(),
        selected: s.place,
        marked: None,
        row_numbers: false,
        chooser: false,
        empty: None,
        tree: None,
        marks: None,
    }
    .show(ui, &mut s.table, |row, col| found.get(row).map_or_else(String::new, |p| place_cell(p, col)));
    s.place = ev.clicked_row.or(ev.moved_to).or(ev.secondary_row).or(s.place.filter(|_| ev.sort_column.is_none()));
    let menu_cell = s.table.menu_cell;
    let mut chosen = None;
    ev.response.as_ref()?.context_menu(|ui| {
        let Some((p, col)) = menu_cell.and_then(|(row, col)| found.get(row).map(|p| (p, col))) else { return };
        if ui.button(tr("Copy")).clicked() {
            ui.ctx().copy_text(place_cell(p, col));
        }
        let Some(selector) = &p.selector else { return };
        ui.separator();
        if ui.button(tr("Show Element in Browser")).clicked() {
            chosen = Some(Show::InBrowser(p.address.clone(), selector.clone()));
        }
        if ui.button(tr("Show Element in View Source")).clicked() {
            chosen = Some(Show::InHtml(p.address.clone(), selector.clone()));
        }
    });
    chosen
}

fn act(shell: &mut Shell, ctx: &egui::Context, chosen: Show) {
    match chosen {
        Show::InBrowser(url, selector) => {
            let config = shell.session.config();
            shell.accessibility.shown = None;
            shell.accessibility.opening = Some(crate::login_panes::start(ctx, move || ShownPage::open(&url, &selector, &config)));
            shell.message = Some(("Opening the page in a browser...".into(), false));
        }
        Show::InHtml(url, selector) => {
            shell.selection = std::iter::once(url.clone()).collect();
            shell.selected_url = Some(url.clone());
            shell.source.point_at(url, selector);
            shell.detail_tab = DetailTab::ViewSource;
        }
    }
}

/// Takes the browser window that was being opened, whichever tab is shown.
pub fn arrive(shell: &mut Shell, ctx: &egui::Context) {
    let Some(result) = shell.accessibility.opening.as_ref().and_then(|from| crate::login_panes::arrived(from, ctx)) else { return };
    shell.accessibility.opening = None;
    shell.message = Some(match &result {
        Ok(page) if page.found => ("The element has a frame around it in the browser".into(), false),
        Ok(_) => ("The element can't be seen on the page as it is now".into(), true),
        Err(e) => (e.clone(), true),
    });
    shell.accessibility.shown = result.ok();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closed_outcomes_hide_their_rules_until_a_search_finds_them() {
        let rules = [(Outcome::Fail, vec![0, 1]), (Outcome::Pass, vec![2])];
        let open = HashSet::from([Outcome::Fail]);
        assert_eq!(lines(&rules, &open, "", None), [(Outcome::Fail, None), (Outcome::Fail, Some(0)), (Outcome::Fail, Some(1)), (Outcome::Pass, None)]);
        let needle = RULES[2].label.to_lowercase();
        assert_eq!(lines(&rules, &open, &needle, None), [(Outcome::Pass, None), (Outcome::Pass, Some(2))]);
    }
}
