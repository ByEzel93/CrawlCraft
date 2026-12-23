//! The right-hand panel's Site Structure tab (the crawl as folders, and its crawl depth) and
//! Response Times tab. While two crawls are compared they have the numbers of both.

use std::collections::HashSet;
use std::sync::Arc;

use egui::{Color32, Rect, Sense, Stroke, Ui, pos2, vec2};

use crate::Shell;
use crate::custom_window::combo;
use crate::dashboard_widgets::{VALUE_ROW, shares};
use crate::i18n::{decimal, tr, tr_args};
use crate::segments_pane::bar;
use crate::theme::Theme;
use crate::widgets::{DataTable, Glyph, TableState, TreeCell, light_button};
use crawlcraft_core::changes::percent;
use crawlcraft_core::url_tree::{Line, Tree};
use crawlcraft_core::{FilterId, TabId};
use crawlcraft_engine::Command;
use crawlcraft_engine::comparison_reports::{self, Structure, in_both};
use crawlcraft_engine::crawl_comparison::{Shown, difference};
use crawlcraft_engine::segments::{DEPTHS, RESPONSES};
use crawlcraft_engine::site_structure::{self, Counts, ResponseTimes, Sheet, View};

/// A response's colour, in the order of [`RESPONSES`].
pub const RESPONSE_COLOURS: [Color32; RESPONSES.len()] = {
    let c = Theme::RESPONSE_COLOURS;
    [c[2], c[3], c[4], c[5], c[1], c[0]]
};

/// The Site Structure tab's choices, and its tree kept between frames.
pub struct SiteView {
    view: View,
    /// How many levels are open.
    level: usize,
    /// Folders opened or closed by hand, against the level.
    toggled: HashSet<String>,
    selected: Option<String>,
    tables: std::collections::HashMap<View, TableState>,
    /// The tree, and the data generation and view it was built for.
    tree: Option<(u64, View, Arc<Tree<Counts>>)>,
    /// The lines shown, and the sort they were listed by.
    lines: Option<(Option<(usize, bool)>, Lines)>,
    depth_as_table: bool,
    /// The crawl depths and the response times, each with the data generation it was counted for.
    depths: Option<(u64, Depths)>,
    times: Option<(u64, ResponseTimes)>,
    /// The layout of the two crawls compared, and its table's widths and order.
    both: Option<Arc<Structure>>,
    compared: TableState,
}

type Lines = Arc<Vec<Line<Counts>>>;

/// URLs by crawl depth, each split as [`RESPONSES`].
type Depths = [[usize; RESPONSES.len()]; DEPTHS.len()];

impl Default for SiteView {
    fn default() -> Self {
        SiteView {
            view: View::default(),
            level: 2,
            toggled: HashSet::new(),
            selected: None,
            tables: Default::default(),
            tree: None,
            lines: None,
            depth_as_table: false,
            depths: None,
            times: None,
            both: None,
            compared: TableState::default(),
        }
    }
}

impl SiteView {
    /// Drops the layout of two compared crawls, and the lines listed of it.
    pub fn forget(&mut self) {
        (self.both, self.lines) = (None, None);
    }

    fn set_level(&mut self, level: usize) {
        self.level = level;
        self.toggled.clear();
        self.lines = None;
    }

    /// The lines shown, sorted by `sort`; `comparing` says that the tree is that of two crawls.
    fn lines(&mut self, tree: &Tree<Counts>, sort: Option<(usize, bool)>, comparing: bool) -> Lines {
        if let Some((by, lines)) = &self.lines
            && *by == sort
        {
            return lines.clone();
        }
        let open = |key: &str, depth: usize| (depth + 1 < self.level) != self.toggled.contains(key);
        let lines = if comparing { tree.lines(&open, &comparison_reports::order(sort)) } else { tree.lines(&open, &site_structure::order(sort)) };
        let lines = Arc::new(lines);
        self.lines = Some((sort, lines.clone()));
        lines
    }
}

/// The tree of the view shown, built again when the results or the view change.
fn tree(shell: &mut Shell) -> Arc<Tree<Counts>> {
    let (g, view) = (shell.session.view_generation(), shell.site_view.view);
    if let Some((at, of, tree)) = &shell.site_view.tree
        && (*at, *of) == (g, view)
    {
        return tree.clone();
    }
    let a = shell.analysis();
    let tree = Arc::new(shell.session.with_data(|d| site_structure::tree(&d.records, &a, view)));
    shell.site_view.tree = Some((g, view, tree.clone()));
    shell.site_view.lines = None;
    tree
}

/// The layout of both crawls, while two are compared.
fn both(shell: &mut Shell) -> Option<Arc<Structure>> {
    if shell.site_view.both.is_none() {
        shell.site_view.both = shell.compare.comparison().map(|c| Arc::new(c.structure()));
    }
    shell.site_view.both.clone()
}

/// A count in both crawls, as shown: the numbers now and before, and the change.
fn numbers([now, before]: [usize; 2]) -> [String; 4] {
    [now.to_string(), before.to_string(), difference(now, before).to_string(), crate::overview::percent(percent(now, before) as f32)]
}

/// Counts by name in both crawls, as rows of a table with [`compared_heads`].
fn compared_rows(names: impl Iterator<Item = String>, now: &[usize], before: &[usize]) -> Vec<Vec<String>> {
    names.zip(now.iter().zip(before)).map(|(name, (n, old))| std::iter::once(name).chain(numbers([*n, *old])).collect()).collect()
}

fn compared_heads(name: &str) -> Vec<String> {
    [name, "Current", "Previous", "Change", "Change %"].map(tr).to_vec()
}

fn export(shell: &mut Shell, ui: &mut Ui, sheet: Sheet, enabled: bool) {
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let button = light_button(ui, &tr("Export"), 94.5, Glyph::Upload, enabled);
        if button.on_hover_text(tr("Export this table to a CSV file in Downloads")).clicked() {
            if let Some(both) = both(shell) {
                let name = if let Sheet::Tree(_) = sheet { "site_structure".into() } else { sheet.id() };
                let path = shell.table_path(&format!("comparison_{name}"));
                shell.run(Command::ExportTable { table: both.table(sheet), path });
            } else {
                let path = shell.table_path(&sheet.id());
                shell.run(Command::ExportStructure(sheet, path));
            }
        }
    });
}

pub fn structure(shell: &mut Shell, ui: &mut Ui) {
    let both = both(shell);
    let own = if both.is_none() { Some(tree(shell)) } else { None };
    let Some(tree) = both.as_ref().map(|b| &b.tree).or(own.as_deref()) else { return };
    let levels = tree.levels();
    let mut controls = bar(ui);
    let mut view = shell.site_view.view;
    // The views are counts of one crawl.
    if both.is_none() {
        combo(&mut controls, "site_structure_view", &mut view, &View::ALL, View::label, 150.0);
        shell.site_view.view = view;
    }
    let level = shell.site_view.level.min(levels.max(1));
    for (sign, help, to) in [("−", "Close One Level", level.saturating_sub(1)), ("+", "Open One More Level", level + 1)] {
        let button = controls.add_enabled((1..=levels).contains(&to), egui::Button::new(sign).min_size(vec2(26.0, Theme::CONTROL_HEIGHT)));
        button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr(help)));
        if button.on_hover_text(tr(help)).clicked() {
            shell.site_view.set_level(to);
        }
    }
    controls.label(tr_args("Level: {0} of {1}", &[&level.min(levels).to_string(), &levels.to_string()]));
    export(shell, &mut controls, Sheet::Tree(view), levels > 0);

    let area = ui.available_rect_before_wrap();
    let (top, bottom) = area.split_top_bottom_at_fraction(0.55);
    folders(shell, ui, top, tree, both.as_deref());
    let mut below = ui.new_child(egui::UiBuilder::new().max_rect(bottom));
    crawl_depth(shell, &mut below);
    ui.allocate_rect(area, Sense::hover());
}

/// The tree of folders. A click on a URL selects it in the main table.
fn folders(shell: &mut Shell, ui: &mut Ui, rect: Rect, tree: &Tree<Counts>, both: Option<&Structure>) {
    let frame = Rect::from_min_max(pos2(rect.left() + 6.5, rect.top()), pos2(rect.right() - 6.5, rect.bottom()));
    let view = shell.site_view.view;
    let headers: Vec<String> = if both.is_some() { compared_heads("Path") } else { ["Path", "URLs"].into_iter().chain(view.columns()).map(tr).collect() };
    let numeric: Vec<bool> = (0..headers.len()).map(|i| i > 0).collect();
    // Numbers as headings need less room than words.
    let narrow = if view == View::CrawlDepth { 50.0 } else { 130.0 };
    let one = |i: usize| [230.0, 60.0].get(i).copied().unwrap_or(narrow);
    let widths: Vec<f32> = (0..headers.len()).map(|i| if both.is_none() { one(i) } else { [200.0, 70.0].get(i).copied().unwrap_or(75.0) }).collect();
    let mut state = if both.is_some() { std::mem::take(&mut shell.site_view.compared) } else { shell.site_view.tables.remove(&view).unwrap_or_default() };
    state.ensure(&widths);
    let lines = shell.site_view.lines(tree, state.sort, both.is_some());
    let empty = tr("No data");
    let name = tr("Site Structure");
    let cell =
        |row: usize| lines.get(row).map(|l| TreeCell { depth: l.depth, folder: l.folder, branch: l.branch, open: l.open, bare: false }).unwrap_or_default();
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(frame));
    let ev = DataTable {
        id: "site_structure",
        name: &name,
        headers: &headers,
        numeric: &numeric,
        rows: lines.len(),
        selected: shell.site_view.selected.as_ref().and_then(|k| lines.iter().position(|l| l.key == *k)),
        marked: None,
        row_numbers: false,
        chooser: false,
        empty: Some(&empty),
        tree: Some(&cell),
        marks: None,
    }
    .show(&mut child, &mut state, |row, col| {
        let Some(l) = lines.get(row) else { return String::new() };
        match col {
            0 => l.label.clone(),
            c if both.is_some() => numbers(in_both(l)).get(c - 1).cloned().unwrap_or_default(),
            1 => l.urls.to_string(),
            c => l.counts.get(c - 2).map(u32::to_string).unwrap_or_default(),
        }
    });
    if both.is_some() {
        shell.site_view.compared = state;
    } else {
        shell.site_view.tables.insert(view, state);
    }
    ui.painter().rect_stroke(frame, 0.0, Stroke::new(1.0, Theme::c().border_faint), egui::StrokeKind::Outside);
    if let Some(l) = ev.toggled_row.and_then(|r| lines.get(r)) {
        if !shell.site_view.toggled.remove(&l.key) {
            shell.site_view.toggled.insert(l.key.clone());
        }
        shell.site_view.lines = None;
    }
    if let Some(l) = ev.clicked_row.or(ev.moved_to).or(ev.secondary_row).and_then(|r| lines.get(r)) {
        shell.site_view.selected = Some(l.key.clone());
        let url = match both {
            // One that only the crawl not shown has can't be selected.
            Some(both) => l.record.and_then(|i| address(shell, both, i, shell.compare.shown()?.previous())),
            None => l.record.and_then(|i| shell.session.with_data(|d| d.records.get(i).map(|r| r.address.clone()))),
        };
        if let Some(url) = url {
            shell.select_url(&url);
        }
    }
    if let Some(resp) = &ev.response {
        resp.context_menu(|ui| {
            let Some(key) = shell.site_view.selected.clone() else { return ui.close() };
            if ui.button(tr("Copy")).clicked() {
                ui.ctx().copy_text(key.clone());
                ui.close();
            }
            let Some(both) = both else {
                if ui.button(tr("Show in the Internal Tab's Tree View")).clicked() {
                    show_in_tree(shell, &key);
                    ui.close();
                }
                return;
            };
            let line = lines.iter().find(|l| l.key == key);
            for (shown, label) in
                [(Shown::Current, "Show in the Internal Tab's Tree View (Current)"), (Shown::Previous, "Show in the Internal Tab's Tree View (Previous)")]
            {
                let there = line.and_then(|l| key_in(shell, both, l, shown.previous()));
                if ui.add_enabled(there.is_some(), egui::Button::new(tr(label))).clicked()
                    && let Some(key) = there
                {
                    crate::compare::turn(shell, shown);
                    show_in_tree(shell, &key);
                    ui.close();
                }
            }
        });
    }
}

/// The address in one of the two crawls of a URL of [`Structure::urls`], if that crawl has it.
fn address(shell: &Shell, both: &Structure, at: usize, previous: bool) -> Option<String> {
    let c = shell.compare.comparison()?;
    let (_, [now, before]) = both.urls.get(at)?;
    let (side, place) = if previous { (&c.previous, before) } else { (&c.current, now) };
    side.records.get((*place)?).map(|r| r.address.clone())
}

/// What a line of the tree of both crawls is called in one of them. A folder the URL mapping renamed
/// isn't found in the previous crawl.
fn key_in(shell: &Shell, both: &Structure, l: &Line<Counts>, previous: bool) -> Option<String> {
    if let Some(url) = l.record.and_then(|at| address(shell, both, at, previous)) {
        return Some(url);
    }
    let c = shell.compare.comparison()?;
    let side = if previous { &c.previous } else { &c.current };
    (l.folder && side.records.iter().any(|r| r.address.starts_with(&l.key))).then(|| l.key.clone())
}

/// Shows a folder or URL in the main table's tree.
fn show_in_tree(shell: &mut Shell, key: &str) {
    shell.select(TabId::Internal, FilterId::All);
    shell.search.clear();
    shell.tree_view = true;
    // The folder and those it sits in are opened.
    shell.tree_collapsed.retain(|closed| !key.starts_with(closed.as_str()));
    shell.select_url(key);
}

/// How many URLs sit at each depth, each bar split by how they answered.
fn crawl_depth(shell: &mut Shell, ui: &mut Ui) {
    title(ui, "Crawl Depth");
    let mut controls = bar(ui);
    if let Some(both) = both(shell) {
        let [now, before] = &both.depths;
        let any = now.iter().chain(before).any(|n| *n > 0);
        export(shell, &mut controls, Sheet::CrawlDepth, any);
        let body = ui.available_rect_before_wrap().shrink2(vec2(12.0, 4.0));
        let rows = compared_rows(DEPTHS.iter().map(ToString::to_string), now, before);
        return scrolled(ui, body, &compared_heads("Depth (Clicks from Start URL)"), &rows);
    }
    combo(&mut controls, "crawl_depth_view", &mut shell.site_view.depth_as_table, &[false, true], |table| if table { "Table" } else { "Chart" }, 110.0);
    let rows = depth_rows(shell);
    export(shell, &mut controls, Sheet::CrawlDepth, rows.iter().any(|r| r.1.iter().any(|n| *n > 0)));
    let body = ui.available_rect_before_wrap().shrink2(vec2(12.0, 4.0));
    if shell.site_view.depth_as_table {
        let rows: Vec<(String, usize)> = rows.into_iter().map(|(name, n)| (name, n.iter().sum())).collect();
        let total = rows.iter().map(|r| r.1).sum();
        scrolled(ui, body, &["Depth (Clicks from Start URL)", "URLs", "% of Total"].map(tr), &shares(&rows, total));
    } else {
        let names = RESPONSES.map(tr);
        crate::dashboard_widgets::columns(ui, body, &rows, &RESPONSE_COLOURS, &names);
    }
}

/// Each crawl depth's URLs, split as [`RESPONSES`].
pub fn depth_rows(shell: &mut Shell) -> Vec<(String, Vec<usize>)> {
    let g = shell.session.view_generation();
    let depths = match shell.site_view.depths {
        Some((at, depths)) if at == g => depths,
        _ => {
            let a = shell.analysis();
            shell.session.with_data(|d| site_structure::depths(&d.records, &a))
        }
    };
    shell.site_view.depths = Some((g, depths));
    DEPTHS.iter().zip(depths).map(|(name, n)| ((*name).to_string(), n.to_vec())).collect()
}

/// Each range of response times with its URLs, and the average in seconds.
pub fn time_rows(shell: &mut Shell) -> (Vec<(String, usize)>, f64) {
    let g = shell.session.view_generation();
    let times = match shell.site_view.times {
        Some((at, times)) if at == g => times,
        _ => {
            let a = shell.analysis();
            shell.session.with_data(|d| ResponseTimes::of(&d.records, &a))
        }
    };
    shell.site_view.times = Some((g, times));
    (ResponseTimes::ranges().into_iter().zip(times.urls).collect(), times.average())
}

/// A table of names and numbers that scrolls where the rows don't fit.
fn scrolled(ui: &mut Ui, body: Rect, heads: &[String], rows: &[Vec<String>]) {
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body));
    egui::ScrollArea::vertical().id_salt(heads.first()).auto_shrink(false).show(&mut child, |ui| {
        let size = vec2(ui.available_width(), VALUE_ROW * (rows.len() + 1) as f32);
        let rect = ui.allocate_exact_size(size, Sense::hover()).0;
        crate::dashboard_widgets::value_table(ui, rect, heads, rows);
    });
}

fn title(ui: &mut Ui, text: &str) {
    let r = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover()).0;
    crate::widgets::bold_text(ui.painter(), r.center(), egui::Align2::CENTER_CENTER, &tr(text), 14.0, Theme::c().text);
}

pub fn response_times(shell: &mut Shell, ui: &mut Ui) {
    if let Some(both) = both(shell) {
        let [now, before] = &both.times;
        let mut controls = bar(ui);
        let averages = [now, before].map(|t| decimal(t.average(), 2));
        controls.label(tr_args("Average response time: {0} seconds, before {1}", &averages.each_ref().map(String::as_str)));
        export(shell, &mut controls, Sheet::ResponseTimes, now.urls.iter().chain(&before.urls).any(|n| *n > 0));
        let area = ui.available_rect_before_wrap();
        let rows = compared_rows(ResponseTimes::ranges().into_iter(), &now.urls, &before.urls);
        scrolled(ui, area.shrink2(vec2(12.0, 0.0)), &compared_heads("Response Time (Seconds)"), &rows);
        ui.allocate_rect(area, Sense::hover());
        return;
    }
    let (rows, average) = time_rows(shell);
    let total: usize = rows.iter().map(|r| r.1).sum();
    let mut controls = bar(ui);
    controls.label(tr_args("Average response time: {0} seconds", &[&decimal(average, 2)]));
    export(shell, &mut controls, Sheet::ResponseTimes, total > 0);
    let area = ui.available_rect_before_wrap();
    let (top, bottom) = area.split_top_bottom_at_fraction(0.5);
    scrolled(ui, top.shrink2(vec2(12.0, 0.0)), &["Response Time (Seconds)", "URLs", "% of Total"].map(tr), &shares(&rows, total));
    let mut below = ui.new_child(egui::UiBuilder::new().max_rect(bottom));
    title(&mut below, "Response Times");
    let body = below.available_rect_before_wrap().shrink2(vec2(12.0, 4.0));
    let bars: Vec<(String, Vec<usize>)> = rows.into_iter().map(|(name, n)| (name, vec![n])).collect();
    crate::dashboard_widgets::columns(&below, body, &bars, &[Theme::c().dash_accent], &[]);
    ui.allocate_rect(area, Sense::hover());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_site_structure_of_two_compared_crawls_counts_both() {
        let (mut shell, dir) = crate::compare_lower::tests::compared("structure");
        let layout = both(&mut shell).expect("two crawls");
        let lines = layout.tree.lines(&|_, _| true, &comparison_reports::order(None));
        let counts = |label: &str| lines.iter().find(|l| l.label == label).map(in_both);
        assert_eq!(lines.first().map(in_both), Some([3, 2]), "the site");
        assert_eq!((counts("new/"), counts("old/")), (Some([3, 2]), None), "by the mapped URL");
        assert_eq!((counts("stays"), counts("fresh")), (Some([1, 1]), Some([1, 0])));
        assert_eq!(numbers([3, 2])[..3], ["3", "2", "1"]);

        // A page has its own address in each crawl; the folder has another name in the previous one.
        let find = |label: &str| lines.iter().find(|l| l.label == label).expect("a line");
        assert_eq!(key_in(&shell, &layout, find("stays"), true).as_deref(), Some("http://127.0.0.1:1/old/stays"));
        assert_eq!(key_in(&shell, &layout, find("fresh"), true), None);
        assert_eq!(key_in(&shell, &layout, find("new/"), false).as_deref(), Some("http://127.0.0.1:1/new/"));
        assert_eq!(key_in(&shell, &layout, find("new/"), true), None);

        for sheet in [Sheet::Tree(View::default()), Sheet::CrawlDepth, Sheet::ResponseTimes] {
            let table = layout.table(sheet);
            assert!(!table.rows.is_empty() && table.rows.iter().all(|r| r.len() == table.headers.len()), "{sheet:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_layout_of_two_crawls_goes_with_the_comparison() {
        let (mut shell, dir) = crate::compare_lower::tests::compared("layout");
        let listed = |shell: &mut Shell| {
            let both = both(shell);
            let own = tree(shell);
            shell.site_view.lines(both.as_ref().map_or(&*own, |b| &b.tree), None, both.is_some()).len()
        };
        // The cached tree of the window's own crawl doesn't hold on to the lines of the two.
        assert!(listed(&mut shell) > 0);
        crate::compare::leave(&mut shell);
        assert!(both(&mut shell).is_none());
        tree(&mut shell);
        assert_eq!(listed(&mut shell), 0, "the window's own crawl is empty");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
