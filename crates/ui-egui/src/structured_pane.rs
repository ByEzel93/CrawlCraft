//! The lower window's Structured Data Details tab: a page's items as a tree, the issues of the
//! picked row beside it, and a window with a JSON-LD block's text.

use std::collections::HashSet;

use crawlcraft_core::PageRecord;
use crawlcraft_core::structured::{self, Problem, Severity};
use egui::{Stroke, Ui};

use crate::Shell;
use crate::code_view::CodeText;
use crate::i18n::{problem, tr, tr_args};
use crate::theme::Theme;
use crate::widgets::{self, CellMark, DataTable, TableState, TreeCell, placeholder, toggle_button};

/// A row of the tree.
struct Line {
    depth: usize,
    name: String,
    value: String,
    problems: Vec<Problem>,
    /// Why the block couldn't be read.
    error: Option<String>,
    /// The JSON-LD block it's from.
    block: Option<usize>,
    /// Something is under it.
    branch: bool,
    /// The worst problem under it.
    under: Option<Severity>,
}

pub struct State {
    /// The tree's share of the width.
    share: f32,
    /// The lines of a page, and the page and data's generation they are from.
    lines: Option<((String, u64), Vec<Line>)>,
    closed: HashSet<usize>,
    picked: Option<usize>,
    tree: TableState,
    issues: TableState,
    window: Option<Window>,
}

impl Default for State {
    fn default() -> Self {
        State { share: 0.6, lines: None, closed: HashSet::new(), picked: None, tree: TableState::default(), issues: TableState::default(), window: None }
    }
}

/// The window with a block's text.
struct Window {
    json: String,
    pretty: bool,
    code: CodeText,
}

impl Window {
    fn new(json: String) -> Self {
        let mut w = Window { json: json.trim().to_string(), pretty: true, code: CodeText::default() };
        w.write();
        w
    }

    fn write(&mut self) {
        self.code.set(if self.pretty { structured::pretty(&self.json) } else { self.json.clone() }, false);
    }
}

/// Draws the tree and the issues; returns how many rows the tree shows.
pub fn show(shell: &mut Shell, ui: &mut Ui, r: &PageRecord) -> usize {
    if shell.selected_urls().len() > 1 {
        placeholder(ui, &tr("Multiple URLs selected"));
        return 0;
    }
    if !r.structured.any() {
        let off = !shell.session.config().structured.on();
        placeholder(ui, &tr(if off { "Structured data is off in Configuration > Crawl > Extraction" } else { "The page has no structured data" }));
        return 0;
    }
    let now = shell.session.view_generation();
    let needle = shell.detail_needle();
    let s = &mut shell.structured;
    if s.lines.as_ref().is_none_or(|((page, g), _)| *page != r.address || *g != now) {
        // During a crawl the data changes all the time; the same page keeps its place.
        if s.lines.as_ref().is_none_or(|((page, _), _)| *page != r.address) {
            (s.closed, s.picked) = (HashSet::new(), None);
        }
        s.lines = Some(((r.address.clone(), now), lines(r)));
    }
    let Some((_, lines)) = &s.lines else { return 0 };
    let area = ui.available_rect_before_wrap();
    let (left, right) = widgets::split(ui, "structured_edge", area, &mut s.share, true);
    let shown = visible(lines, &s.closed, &needle);
    let mut show_block = None;
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(left));
    tree(&mut child, lines, &shown, (&mut s.closed, &mut s.picked, &mut s.tree), &mut show_block);
    ui.painter().vline(right.left(), right.y_range(), Stroke::new(1.0, Theme::c().border));
    let mut side = ui.new_child(egui::UiBuilder::new().max_rect(right));
    match s.picked.and_then(|i| lines.get(i)) {
        None => placeholder(&mut side, &tr("No item selected")),
        Some(Line { error: Some(error), block, .. }) => unread(&mut side, error, *block, &mut show_block),
        Some(line) => issues(&mut side, line, &mut s.issues),
    }
    if let Some(block) = show_block.and_then(|i| structured::blocks(r).into_iter().nth(i)) {
        s.window = Some(Window::new(block.text));
    }
    shown.len()
}

/// What couldn't be read, then each item with its properties under it.
fn lines(r: &PageRecord) -> Vec<Line> {
    let mut failed = structured::blocks(r).into_iter().enumerate().filter(|(_, b)| b.error.is_some()).map(|(i, _)| i);
    let errors = r.structured.errors.iter().map(|e| Line {
        depth: 0,
        name: "JSON-LD".into(),
        value: tr("Can't be read"),
        problems: Vec::new(),
        error: Some(problem(e)),
        block: failed.next(),
        branch: false,
        under: None,
    });
    let mut out: Vec<Line> = errors.collect();
    out.extend(structured::of_page(r).into_iter().map(|l| {
        let mut problems = l.problems;
        problems.sort_by_key(|p| p.severity() != Severity::Error);
        Line {
            depth: l.depth,
            name: if l.property.is_empty() { l.format.label().to_string() } else { l.property },
            value: if l.id.is_empty() { l.value } else { format!("{} · {}", l.value, l.id) },
            problems,
            error: None,
            block: l.block,
            branch: false,
            under: None,
        }
    }));
    // From the end, so what is under a row is known when it's reached.
    let mut under: Vec<Option<Option<Severity>>> = Vec::new();
    for l in out.iter_mut().rev() {
        let below = under.get_mut(l.depth + 1).and_then(Option::take);
        under.truncate(l.depth + 1);
        (l.branch, l.under) = (below.is_some(), below.flatten());
        let own = l.problems.first().map(Problem::severity);
        under.resize(l.depth + 1, None);
        let beside = under[l.depth].flatten();
        under[l.depth] = Some([own, l.under, beside].into_iter().flatten().min_by_key(|s| *s != Severity::Error));
    }
    out
}

/// The lines on screen: those no closed row hides, or those with `needle` and what they are in.
fn visible(lines: &[Line], closed: &HashSet<usize>, needle: &str) -> Vec<usize> {
    let mut out = Vec::new();
    if !needle.is_empty() {
        let has = |l: &Line| {
            [&l.name, &l.value].into_iter().any(|t| t.to_lowercase().contains(needle)) || l.problems.iter().any(|p| text(p).to_lowercase().contains(needle))
        };
        let mut depth = 0;
        for (i, l) in lines.iter().enumerate().rev() {
            let holds = l.depth < depth;
            if holds || has(l) {
                out.push(i);
                depth = l.depth;
            }
        }
        out.reverse();
        return out;
    }
    let mut hidden = usize::MAX;
    for (i, l) in lines.iter().enumerate() {
        if l.depth > hidden {
            continue;
        }
        hidden = if closed.contains(&i) { l.depth } else { usize::MAX };
        out.push(i);
    }
    out
}

/// The tree, with a mark on each row that has a problem or holds one.
fn tree(ui: &mut Ui, lines: &[Line], shown: &[usize], s: (&mut HashSet<usize>, &mut Option<usize>, &mut TableState), show_block: &mut Option<usize>) {
    let (closed, picked, state) = s;
    state.ensure(&[230.0, 400.0]);
    let headers = ["Property", "Value"].map(tr);
    let line = |row: usize| shown.get(row).map(|&i| &lines[i]);
    let place = |row: usize| {
        let cell = |l: &Line| TreeCell { depth: l.depth, branch: l.branch, open: !closed.contains(&shown[row]), bare: true, ..Default::default() };
        line(row).map(cell).unwrap_or_default()
    };
    let mark = |row: usize, col: usize| {
        let l = line(row).filter(|_| col == 0)?;
        let own = if l.error.is_some() { Some(Severity::Error) } else { l.problems.first().map(Problem::severity) };
        own.map(|s| if s == Severity::Error { CellMark::Issue } else { CellMark::Warning }).or_else(|| l.under.map(|_| CellMark::Inside))
    };
    let ev = DataTable {
        id: "structured_tree",
        name: &tr("Structured Data Details"),
        headers: &headers,
        numeric: &[false, false],
        rows: shown.len(),
        selected: picked.and_then(|p| shown.iter().position(|&i| i == p)),
        marked: None,
        row_numbers: false,
        chooser: false,
        empty: Some(&tr("Nothing matches the search")),
        tree: Some(&place),
        marks: Some(&mark),
    }
    .show(ui, state, |row, col| line(row).map(|l| if col == 0 { l.name.clone() } else { l.value.clone() }).unwrap_or_default());
    if let Some(&i) = ev.toggled_row.and_then(|r| shown.get(r))
        && !closed.remove(&i)
    {
        closed.insert(i);
    }
    if let Some(&i) = ev.clicked_row.or(ev.moved_to).or(ev.secondary_row).and_then(|r| shown.get(r)) {
        *picked = Some(i);
    }
    let menu_cell = state.menu_cell;
    let Some(resp) = &ev.response else { return };
    resp.context_menu(|ui| {
        let cell = menu_cell.and_then(|(row, col)| line(row).map(|l| (l, col)));
        if ui.button(tr("Copy")).clicked() {
            ui.ctx().copy_text(cell.map(|(l, col)| if col == 0 { l.name.clone() } else { l.value.clone() }).unwrap_or_default());
        }
        if let Some(block) = cell.and_then(|(l, _)| l.block)
            && ui.button(tr("Show JSON-LD")).clicked()
        {
            *show_block = Some(block);
        }
    });
}

/// A problem without the check that found it.
fn text(p: &Problem) -> String {
    let (message, names) = p.message();
    tr_args(message, &names.iter().map(String::as_str).collect::<Vec<_>>())
}

/// The name of the picked row above its issues, errors first.
fn issues(ui: &mut Ui, line: &Line, state: &mut TableState) {
    heading(ui, &format!("{} {}", tr("Property:"), line.name));
    state.ensure(&[130.0, 90.0, 420.0]);
    let empty = if line.under.is_some() { "No issues here, but a property under it has one" } else { "No issues" };
    let ev = DataTable {
        id: "structured_issues",
        name: &tr("Issues"),
        headers: &["Validation Type", "Issue Severity", "Details"].map(tr),
        numeric: &[false; 3],
        rows: line.problems.len(),
        selected: None,
        marked: None,
        row_numbers: false,
        chooser: false,
        empty: Some(&tr(empty)),
        tree: None,
        marks: None,
    }
    .show(ui, state, |row, col| cell(&line.problems[row], col));
    let menu_cell = state.menu_cell;
    if let Some(resp) = &ev.response {
        resp.context_menu(|ui| {
            if ui.button(tr("Copy")).clicked() {
                ui.ctx().copy_text(menu_cell.and_then(|(row, col)| line.problems.get(row).map(|p| cell(p, col))).unwrap_or_default());
            }
        });
    }
}

fn cell(p: &Problem, col: usize) -> String {
    match col {
        0 => tr(p.check()),
        1 => tr(p.severity().label()),
        _ => text(p),
    }
}

fn heading(ui: &mut Ui, text: &str) {
    let bar = ui.available_rect_before_wrap();
    let bar = bar.with_max_y(bar.top() + Theme::HEADER_HEIGHT);
    ui.painter().rect_filled(bar, 0.0, Theme::c().background);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(bar.shrink2(egui::vec2(8.0, 0.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
    child.add(egui::Label::new(egui::RichText::new(text).font(Theme::bold(Theme::FONT))).truncate());
    ui.painter().hline(bar.x_range(), bar.bottom(), Stroke::new(1.0, Theme::c().border_faint));
    ui.advance_cursor_after_rect(bar);
}

/// Why a block couldn't be read, and a button that shows it.
fn unread(ui: &mut Ui, error: &str, block: Option<usize>, show_block: &mut Option<usize>) {
    ui.painter().rect_filled(ui.available_rect_before_wrap(), 0.0, Theme::c().surface);
    heading(ui, &tr("Can't Be Read"));
    egui::Frame::new().inner_margin(10).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 10.0;
        ui.label(error);
        ui.label(tr("Because this JSON-LD can't be read, it hasn't been checked."));
        if let Some(block) = block
            && toggle_button(ui, &tr("Show JSON-LD"), false).clicked()
        {
            *show_block = Some(block);
        }
    });
}

/// The longest block the playground is opened with, in bytes: browsers refuse longer addresses.
const PLAYGROUND_MOST: usize = 100_000;

/// The window with a block's text, if it's open.
pub fn window(shell: &mut Shell, ctx: &egui::Context) {
    let Some(w) = &mut shell.structured.window else { return };
    let mut open = true;
    widgets::dialog("JSON-LD", ctx).resizable(true).default_size([640.0, 460.0]).min_size([360.0, 200.0]).open(&mut open).show(ctx, |ui| {
        ui.horizontal(|ui| {
            if toggle_button(ui, &tr("Prettify"), w.pretty).on_hover_text(tr("A line for each property")).clicked() {
                w.pretty = !w.pretty;
                w.write();
            }
            if toggle_button(ui, &tr("Copy"), false).clicked() {
                ui.ctx().copy_text(w.code.text().to_string());
            }
            let playground = ui.add_enabled_ui(w.json.len() <= PLAYGROUND_MOST, |ui| toggle_button(ui, &tr("Open in JSON-LD Playground"), false)).inner;
            let tip = tr("Opens the JSON-LD project's own test page in the browser, with this text in the address");
            if playground.on_hover_text(tip).on_disabled_hover_text(tr("Too long to open in the browser: copy it instead")).clicked() {
                widgets::open_in_browser(ui.ctx(), &[structured::playground(&w.json)]);
            }
        });
        ui.add_space(6.0);
        egui::Frame::new()
            .fill(Theme::c().surface)
            .stroke(Stroke::new(1.0, Theme::c().border_faint))
            .inner_margin(6)
            .show(ui, |ui| w.code.show(ui, "jsonld_text"));
    });
    if !open {
        shell.structured.window = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(depth: usize, name: &str, problems: Vec<Problem>) -> Line {
        Line { depth, name: name.into(), value: String::new(), problems, error: None, block: None, branch: false, under: None }
    }

    #[test]
    fn closed_rows_hide_what_is_under_them_and_a_search_keeps_what_holds_a_hit() {
        let lines = [(0, "a"), (1, "b"), (2, "c"), (1, "d"), (0, "e"), (1, "c2")].map(|(d, n)| line(d, n, Vec::new()));
        assert_eq!(visible(&lines, &HashSet::new(), ""), [0, 1, 2, 3, 4, 5]);
        assert_eq!(visible(&lines, &HashSet::from([1, 4]), ""), [0, 1, 3, 4]);
        assert_eq!(visible(&lines, &HashSet::from([0]), "c"), [0, 1, 2, 4, 5]);
        assert_eq!(visible(&lines, &HashSet::new(), "d"), [0, 3]);
    }

    #[test]
    fn a_row_knows_what_is_wrong_under_it() {
        let html = r#"<script type="application/ld+json">{"@context":"https://schema.org","@type":"Product","name":"x",
            "brand":{"@type":"Brand","colour":"y"}}</script><script type="application/ld+json">{"@type":</script>"#;
        let base = url::Url::parse("https://a.test/").unwrap();
        let mut r = PageRecord::new(base.to_string(), true, 0);
        let checks = crawlcraft_core::config::StructuredChecks { jsonld: true, schema_org: true, rich_results: false, ..Default::default() };
        let items = structured::items(&crawlcraft_core::dom::Dom::parse(html), &base, &checks);
        r.structured = items.summary(&checks, Default::default());
        r.source = Some(html.into());
        let found = lines(&r);
        let short: Vec<_> = found.iter().map(|l| (l.depth, l.name.as_str(), l.branch, l.problems.len(), l.under.is_some(), l.block)).collect();
        assert_eq!(
            short,
            [
                (0, "JSON-LD", false, 0, false, Some(1)),
                (0, "JSON-LD", true, 0, true, Some(0)),
                (1, "brand", true, 0, true, Some(0)),
                (2, "colour", false, 1, false, Some(0)),
                (1, "name", false, 0, false, Some(0)),
            ]
        );
    }
}
