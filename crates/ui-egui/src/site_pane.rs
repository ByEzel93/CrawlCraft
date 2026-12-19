//! The right-hand panel's Site Structure tab (the crawl as folders, and its crawl depth) and
//! Response Times tab.

use std::collections::HashSet;
use std::sync::Arc;

use egui::{Color32, Rect, Sense, Stroke, Ui, pos2, vec2};

use crate::Shell;
use crate::custom_window::combo;
use crate::dashboard_widgets::VALUE_ROW;
use crate::i18n::{decimal, tr, tr_args};
use crate::segments_pane::bar;
use crate::theme::Theme;
use crate::widgets::{DataTable, Glyph, TableState, TreeCell, light_button};
use crawlcraft_core::url_tree::{Line, Tree};
use crawlcraft_core::{FilterId, TabId};
use crawlcraft_engine::Command;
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
        }
    }
}

impl SiteView {
    fn set_level(&mut self, level: usize) {
        self.level = level;
        self.toggled.clear();
        self.lines = None;
    }

    /// The lines shown, sorted by `sort`.
    fn lines(&mut self, tree: &Tree<Counts>, sort: Option<(usize, bool)>) -> Lines {
        if let Some((by, lines)) = &self.lines
            && *by == sort
        {
            return lines.clone();
        }
        let open = |key: &str, depth: usize| (depth + 1 < self.level) != self.toggled.contains(key);
        let lines = Arc::new(tree.lines(&open, &site_structure::order(sort)));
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

fn export(shell: &mut Shell, ui: &mut Ui, sheet: Sheet, enabled: bool) {
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let button = light_button(ui, &tr("Export"), 94.5, Glyph::Upload, enabled);
        if button.on_hover_text(tr("Export this table to a CSV file in Downloads")).clicked() {
            let path = shell.export_path(&sheet.id(), "csv");
            shell.run(Command::ExportStructure(sheet, path));
        }
    });
}

pub fn structure(shell: &mut Shell, ui: &mut Ui) {
    let tree = tree(shell);
    let levels = tree.levels();
    let mut controls = bar(ui);
    let mut view = shell.site_view.view;
    combo(&mut controls, "site_structure_view", &mut view, &View::ALL, View::label, 150.0);
    shell.site_view.view = view;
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
    folders(shell, ui, top, &tree);
    let mut below = ui.new_child(egui::UiBuilder::new().max_rect(bottom));
    crawl_depth(shell, &mut below);
    ui.allocate_rect(area, Sense::hover());
}

/// The tree of folders. A click on a URL selects it in the main table.
fn folders(shell: &mut Shell, ui: &mut Ui, rect: Rect, tree: &Tree<Counts>) {
    let frame = Rect::from_min_max(pos2(rect.left() + 6.5, rect.top()), pos2(rect.right() - 6.5, rect.bottom()));
    let view = shell.site_view.view;
    let headers: Vec<String> = ["Path", "URLs"].into_iter().chain(view.columns()).map(tr).collect();
    let numeric: Vec<bool> = (0..headers.len()).map(|i| i > 0).collect();
    // Numbers as headings need less room than words.
    let narrow = if view == View::CrawlDepth { 50.0 } else { 130.0 };
    let widths: Vec<f32> = (0..headers.len()).map(|i| [230.0, 60.0].get(i).copied().unwrap_or(narrow)).collect();
    let mut state = shell.site_view.tables.remove(&view).unwrap_or_default();
    state.ensure(&widths);
    let lines = shell.site_view.lines(tree, state.sort);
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
            1 => l.urls.to_string(),
            c => l.counts.get(c - 2).map(u32::to_string).unwrap_or_default(),
        }
    });
    shell.site_view.tables.insert(view, state);
    ui.painter().rect_stroke(frame, 0.0, Stroke::new(1.0, Theme::c().border_faint), egui::StrokeKind::Outside);
    if let Some(l) = ev.toggled_row.and_then(|r| lines.get(r)) {
        if !shell.site_view.toggled.remove(&l.key) {
            shell.site_view.toggled.insert(l.key.clone());
        }
        shell.site_view.lines = None;
    }
    if let Some(l) = ev.clicked_row.or(ev.moved_to).or(ev.secondary_row).and_then(|r| lines.get(r)) {
        shell.site_view.selected = Some(l.key.clone());
        if let Some(url) = l.record.and_then(|i| shell.session.with_data(|d| d.records.get(i).map(|r| r.address.clone()))) {
            select(shell, &url);
        }
    }
    if let Some(resp) = &ev.response {
        resp.context_menu(|ui| {
            let Some(key) = shell.site_view.selected.clone() else { return ui.close() };
            if ui.button(tr("Copy")).clicked() {
                ui.ctx().copy_text(key.clone());
                ui.close();
            }
            if ui.button(tr("Show in the Internal Tab's Tree View")).clicked() {
                shell.select(TabId::Internal, FilterId::All);
                shell.search.clear();
                shell.tree_view = true;
                // The folder and those it sits in are opened.
                shell.tree_collapsed.retain(|closed| !key.starts_with(closed.as_str()));
                select(shell, &key);
                ui.close();
            }
        });
    }
}

/// Selects one URL, or a folder of the tree view, in the main table.
fn select(shell: &mut Shell, key: &str) {
    shell.selection = [key.to_string()].into();
    shell.anchor_url = Some(key.to_string());
    shell.selected_url = Some(key.to_string());
}

/// How many URLs sit at each depth, each bar split by how they answered.
fn crawl_depth(shell: &mut Shell, ui: &mut Ui) {
    title(ui, "Crawl Depth");
    let mut controls = bar(ui);
    combo(&mut controls, "crawl_depth_view", &mut shell.site_view.depth_as_table, &[false, true], |table| if table { "Table" } else { "Chart" }, 110.0);
    let rows = depth_rows(shell);
    export(shell, &mut controls, Sheet::CrawlDepth, rows.iter().any(|r| r.1.iter().any(|n| *n > 0)));
    let body = ui.available_rect_before_wrap().shrink2(vec2(12.0, 4.0));
    if shell.site_view.depth_as_table {
        let rows: Vec<(String, usize)> = rows.into_iter().map(|(name, n)| (name, n.iter().sum())).collect();
        let total = rows.iter().map(|r| r.1).sum();
        value_table(ui, body, &["Depth (Clicks from Start URL)", "URLs", "% of Total"].map(tr), &rows, total);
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

/// Counts and their shares; it scrolls where the rows don't fit.
fn value_table(ui: &mut Ui, body: Rect, heads: &[String; 3], rows: &[(String, usize)], total: usize) {
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body));
    egui::ScrollArea::vertical().id_salt(&heads[0]).auto_shrink(false).show(&mut child, |ui| {
        let size = vec2(ui.available_width(), VALUE_ROW * (rows.len() + 1) as f32);
        let rect = ui.allocate_exact_size(size, Sense::hover()).0;
        crate::dashboard_widgets::value_table(ui, rect, heads, rows, total);
    });
}

fn title(ui: &mut Ui, text: &str) {
    let r = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover()).0;
    crate::widgets::bold_text(ui.painter(), r.center(), egui::Align2::CENTER_CENTER, &tr(text), 14.0, Theme::c().text);
}

pub fn response_times(shell: &mut Shell, ui: &mut Ui) {
    let (rows, average) = time_rows(shell);
    let total: usize = rows.iter().map(|r| r.1).sum();
    let mut controls = bar(ui);
    controls.label(tr_args("Average response time: {0} seconds", &[&decimal(average, 2)]));
    export(shell, &mut controls, Sheet::ResponseTimes, total > 0);
    let area = ui.available_rect_before_wrap();
    let (top, bottom) = area.split_top_bottom_at_fraction(0.5);
    value_table(ui, top.shrink2(vec2(12.0, 0.0)), &["Response Time (Seconds)", "URLs", "% of Total"].map(tr), &rows, total);
    let mut below = ui.new_child(egui::UiBuilder::new().max_rect(bottom));
    title(&mut below, "Response Times");
    let body = below.available_rect_before_wrap().shrink2(vec2(12.0, 4.0));
    let bars: Vec<(String, Vec<usize>)> = rows.into_iter().map(|(name, n)| (name, vec![n])).collect();
    crate::dashboard_widgets::columns(&below, body, &bars, &[Theme::c().dash_accent], &[]);
    ui.allocate_rect(area, Sense::hover());
}
