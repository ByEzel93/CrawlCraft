//! The main area: the tab strip, the filter bar and the table of URLs.

use std::collections::HashSet;
use std::sync::Arc;

use egui::{Align2, Rect, Sense, Stroke, Ui, pos2, vec2};

use crate::Shell;
use crate::column_chooser::{self, View};
use crate::i18n::{tr, tr_args};
use crate::theme::Theme;
use crate::widgets::{
    DataTable, Glyph, RowSelection, TabSpec, TableEvents, TreeCell, check_menu, glyph, light_button, overflow_button, placeholder, separator, tab_strip,
    triangle_down,
};
use crawlcraft_core::segments::Pick;
use crawlcraft_core::url_tree;
use crawlcraft_core::{FilterId, Side, TabId};
use crawlcraft_engine::crawl_comparison::Shown;
use crawlcraft_engine::{Command, Session};

pub fn show(shell: &mut Shell, ui: &mut Ui) {
    ui.painter().rect_filled(ui.max_rect(), 0.0, Theme::c().background);
    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
    let shown = shell.main_tabs();
    let titles: Vec<String> = shown.iter().map(|t| tr(t.title())).collect();
    let specs: Vec<TabSpec<'_>> = shown.iter().zip(&titles).map(|(t, l)| TabSpec { label: l, selected: *t == shell.tab }).collect();
    let (clicked, rest) = tab_strip(ui, "main_tabs", &specs, true, 28.0);
    if let Some(&tab) = clicked.and_then(|i| shown.get(i)) {
        shell.tab = tab;
    }
    // Overflow: every tab with a tick; unticking one takes it out of the strip.
    let more_resp = overflow_button(ui, rest, true, "more_tabs");
    let config = shell.session.config();
    let listed: Vec<TabId> = shell.tabs().filter(|t| !shell.app.focus_mode || t.in_use(&config)).collect();
    let items: Vec<(String, bool)> = listed.iter().map(|t| (tr(t.title()), !shell.hidden_tabs.contains(t))).collect();
    if let Some(t) = check_menu(&more_resp, &items).and_then(|i| listed.get(i).copied()) {
        // The last ticked tab stays: the strip is never empty.
        if !shell.hidden_tabs.remove(&t) && shown.len() > 1 {
            shell.hidden_tabs.insert(t);
            if shell.tab == t
                && let Some(first) = listed.into_iter().find(|x| !shell.hidden_tabs.contains(x))
            {
                shell.tab = first;
            }
        }
    }
    if shell.tab == TabId::Dashboard {
        crate::dashboard::show(shell, ui);
        return;
    }
    filter_bar(shell, ui);
    if !shell.tab.supported() {
        placeholder(ui, &tr("This tab isn't available in this version yet."));
        return;
    }
    if shell.tab == TabId::Analytics && !shell.session.config().analytics.enabled && !shell.session.with_data(|d| d.visits.read) {
        placeholder(ui, &tr("Connect to Google in Configuration › API Access › Google Analytics 4 to fill this tab."));
        return;
    }
    if shell.tab == TabId::SearchConsole && !shell.session.config().search_console.enabled && !shell.session.with_data(|d| d.searches.read) {
        placeholder(ui, &tr("Connect to Google in Configuration › API Access › Google Search Console to fill this tab."));
        return;
    }
    if shell.tab == TabId::PageSpeed && !shell.session.config().pagespeed.enabled && shell.counts().get(TabId::PageSpeed, FilterId::All) == 0 {
        placeholder(ui, &tr("Connect to Google in Configuration › API Access › PageSpeed to fill this tab."));
        return;
    }
    if shell.tab == TabId::Ai && shell.session.config().ai.prompts.is_empty() {
        placeholder(ui, &tr("Write prompts in Configuration › API Access › AI to fill this tab."));
        return;
    }
    table(shell, ui);
}

/// What `filter` still needs before it can list anything.
pub(crate) fn waiting(shell: &mut Shell, tab: TabId, filter: FilterId) -> Option<String> {
    if tab == TabId::ChangeDetection {
        return crate::compare::why_empty(shell, filter);
    }
    let a = shell.analysis();
    let checks = &a.options.embeddings;
    let off = match filter {
        FilterId::SemanticallySimilar if !checks.finds_similar() => Some("Semantic Similarity"),
        FilterId::LowRelevance if !checks.scores_relevance() => Some("Low Relevance"),
        _ => None,
    };
    if let Some(name) = off {
        return Some(tr_args("Turn on {0} in Configuration > Content > Embeddings to fill this filter.", &[&tr(name)]));
    }
    let step = tr(a.waits_for(tab, filter)?.title());
    Some(match shell.session.analysed() {
        false => tr_args("This filter needs {0} from Crawl Analysis, which hasn't run yet.", &[&step]),
        true if a.semantic_pending => tr("Comparing the pages' embeddings..."),
        true => tr_args("{0} is switched off in Crawl Analysis.", &[&step]),
    })
}

const LIST_W: f32 = 142.5;
const EXPORT_W: f32 = 94.5;
/// The least room for the search field: its mark, some letters and its buttons.
const SEARCH_MIN: f32 = 110.0;

/// How wide each of the `lists` drop-downs of the filter bar is in `room`, and whether Export has
/// its word. In a narrow window Export is only its sign first, then the lists get shorter.
fn bar_widths(room: f32, lists: f32) -> (f32, bool) {
    // The separators and the two views, the gap before the search field, and those between the lists.
    let rest = 2.0 * 19.0 + 66.5 + 11.0 + 5.0 * (lists - 1.0) + SEARCH_MIN;
    let worded = room >= rest + EXPORT_W + lists * LIST_W;
    let export = if worded { EXPORT_W } else { 30.0 };
    (((room - rest - export) / lists).clamp(55.0, LIST_W), worded)
}

fn filter_bar(shell: &mut Shell, ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), Theme::FILTER_BAR_HEIGHT), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, Theme::c().background);
    let row = Rect::from_min_max(
        pos2(rect.left() + 8.5, rect.top() + Theme::BAR_INSET),
        pos2(rect.right() - 7.0, rect.top() + Theme::BAR_INSET + Theme::CONTROL_HEIGHT),
    );
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(row).layout(egui::Layout::left_to_right(egui::Align::Center)));
    let ui = &mut child;
    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
    let th = shell.session.config().thresholds;
    let tab = shell.tab;
    let current = shell.filter();
    let a = shell.analysis();
    // Filter drop-down.
    // On Response Codes the scope list names the side, so the filter list leaves it out.
    let name = |f: FilterId| {
        let f = if tab == TabId::ResponseCodes { f.response_parts().map_or(f, |(_, k)| FilterId::response(None, k)) } else { f };
        tr(&f.label_in(tab, &th, &a))
    };
    let label = name(current);
    let second = shell.compare.shown().is_some() || !a.segments.is_empty();
    let lists = 1.0 + f32::from(tab == TabId::ResponseCodes) + f32::from(second);
    let (list_w, worded) = bar_widths(row.width(), lists);
    let (r, resp) = ui.allocate_exact_size(vec2(list_w, Theme::CONTROL_HEIGHT), Sense::click());
    let fill = if resp.hovered() { Theme::c().control_hover } else { Theme::c().control };
    ui.painter().rect_filled(r, Theme::radius(), fill);
    ui.painter().rect_stroke(r, Theme::radius(), Stroke::new(1.0, Theme::c().control_border), egui::StrokeKind::Inside);
    glyph(ui.painter(), Glyph::Funnel, pos2(r.left() + 13.0, r.center().y), Theme::c().text);
    ui.painter().with_clip_rect(r.shrink(1.0).with_max_x(r.right() - 22.0)).text(
        pos2(r.left() + 29.0, r.center().y),
        Align2::LEFT_CENTER,
        &label,
        Theme::font(Theme::FONT),
        Theme::c().text_tab,
    );
    triangle_down(ui.painter(), pos2(r.right() - 12.0, r.center().y), 4.5, Theme::c().icon);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, format!("{} {label}", tr("Filter:"))));
    // A shorter list may cut what is chosen.
    let resp = if list_w < LIST_W { resp.on_hover_text(&label) } else { resp };
    // On Response Codes the list holds one side's filters; the scope list next to it picks the side.
    let side = current.response_parts().map(|p| p.0);
    let listed = |f: &FilterId| tab != TabId::ResponseCodes || f.response_parts().map(|p| p.0) == side;
    crate::widgets::dropdown(&resp, |ui| {
        for f in tab.filters_in(&a).into_iter().filter(listed) {
            let count = tab.supported().then(|| shell.shown_count(tab, f).to_string());
            if crate::widgets::dropdown_item(ui, f == current, &name(f), count.as_deref()).clicked() {
                shell.select(tab, f);
                ui.close();
            }
        }
    });
    if tab == TabId::ResponseCodes {
        ui.add_space(5.0);
        scope_list(shell, ui, list_w, current, &a);
    }
    if let Some(shown) = shell.compare.shown() {
        ui.add_space(5.0);
        kind_list(shell, ui, list_w, shown);
    } else if !a.segments.is_empty() {
        ui.add_space(5.0);
        segment_list(shell, ui, list_w, &a);
    }
    ui.add_space(5.0);
    separator(ui, 26.0);
    ui.add_space(5.0);
    // View toggles: a list of URLs, or a tree of sites and folders.
    for (tree, g, label) in [(false, Glyph::List, "List view"), (true, Glyph::Hierarchy, "Tree view")] {
        let on = shell.tree_view == tree;
        let (r, resp) = ui.allocate_exact_size(vec2(31.5, Theme::CONTROL_HEIGHT), Sense::click());
        if on {
            ui.painter().rect_filled(r, Theme::radius(), Theme::accent());
        } else {
            let fill = if resp.hovered() { Theme::c().control_hover } else { Theme::c().control };
            ui.painter().rect_filled(r, Theme::radius(), fill);
            ui.painter().rect_stroke(r, Theme::radius(), Stroke::new(1.0, Theme::c().control_border), egui::StrokeKind::Inside);
        }
        glyph(ui.painter(), g, r.center(), if on { Theme::c().text_on_accent } else { Theme::c().text });
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, tr(label)));
        if resp.on_hover_text(tr(label)).clicked() {
            shell.tree_view = tree;
        }
        if !tree {
            ui.add_space(3.5);
        }
    }
    ui.add_space(5.0);
    separator(ui, 26.0);
    ui.add_space(5.0);
    let has_rows = shell.shown_count(tab, current) > 0;
    let export = if worded { light_button(ui, &tr("Export"), EXPORT_W, Glyph::Upload, has_rows) } else { light_button(ui, "", 30.0, Glyph::Upload, has_rows) };
    export.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, has_rows, tr("Export")));
    if export.on_hover_text(tr("Export this tab and filter")).clicked() {
        let mut name = format!("{}_{}", tab.id(), current.label_in(tab, &th, &a).to_lowercase().replace([' ', '(', ')', '/'], "_"));
        if let Some(shown) = shell.compare.shown() {
            name = format!("{name}_{}", shown.label().to_lowercase());
        }
        let path = shell.table_path(&name);
        if let Some(Shown::Moved(_)) = shell.compare.shown() {
            let rows = shell.visible_rows();
            let urls = shell.session.with_data(|d| rows.iter().filter_map(|&i| d.records.get(i)).map(|r| r.address.clone()).collect());
            shell.run(Command::ExportRows { tab, filter: current, urls, path });
        } else {
            shell.run(Command::ExportCsv { tab, filter: current, path });
        }
    }
    ui.add_space(11.0);
    let w = ui.available_width();
    crate::table_search::field(shell, ui, w);
}

/// The Response Codes scope list: internal and external URLs, internal only or external only. A
/// pick keeps the check (Client Error stays Client Error) and moves it to the other side.
fn scope_list(shell: &mut Shell, ui: &mut Ui, width: f32, current: FilterId, a: &crawlcraft_core::Analysis) {
    let Some((side, kind)) = current.response_parts() else { return };
    let label = |s: Option<Side>| s.map_or_else(|| tr("Internal & External"), |s| tr(s.label()));
    let shown = label(side);
    let resp = list_button(ui, width, None, &shown, &tr("Scope:"));
    let filters = TabId::ResponseCodes.filters_in(a);
    crate::widgets::dropdown(&resp, |ui| {
        for s in [None, Some(Side::Internal), Some(Side::External)] {
            if crate::widgets::dropdown_item(ui, s == side, &label(s), None).clicked() {
                // A check the side doesn't have (redirect chains outside the site) falls back to All.
                let want = FilterId::response(s, kind);
                let f = if filters.contains(&want) { want } else { FilterId::response(s, crawlcraft_core::Resp::All) };
                shell.select(TabId::ResponseCodes, f);
            }
        }
    });
}

/// A list's closed button in the filter bar: a colour mark when there is one, and what's chosen.
fn list_button(ui: &mut Ui, width: f32, mark: Option<egui::Color32>, shown: &str, name: &str) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(width, Theme::CONTROL_HEIGHT), Sense::click());
    let fill = if resp.hovered() { Theme::c().control_hover } else { Theme::c().control };
    ui.painter().rect_filled(r, Theme::radius(), fill);
    ui.painter().rect_stroke(r, Theme::radius(), Stroke::new(1.0, Theme::c().control_border), egui::StrokeKind::Inside);
    let mut x = r.left() + 9.0;
    if let Some(c) = mark {
        ui.painter().rect_filled(Rect::from_center_size(pos2(x + 5.0, r.center().y), vec2(10.0, 10.0)), 2.0, c);
        x += 16.0;
    }
    ui.painter().with_clip_rect(r.shrink(1.0).with_max_x(r.right() - 22.0)).text(
        pos2(x, r.center().y),
        Align2::LEFT_CENTER,
        shown,
        Theme::font(Theme::FONT),
        Theme::c().text_tab,
    );
    triangle_down(ui.painter(), pos2(r.right() - 12.0, r.center().y), 4.5, Theme::c().icon);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, format!("{name} {shown}")));
    if width < LIST_W { resp.on_hover_text(shown) } else { resp }
}

/// The list of kinds in Compare mode: all the filter shows in one of the crawls, or what moved.
fn kind_list(shell: &mut Shell, ui: &mut Ui, width: f32, shown: Shown) {
    let resp = list_button(ui, width, None, &tr(shown.label()), &tr("Comparison:"));
    crate::widgets::dropdown(&resp, |ui| {
        // A page that changed is in both crawls: none came or went.
        let moves = shell.tab != TabId::ChangeDetection;
        for s in Shown::ALL.into_iter().filter(|s| moves || !matches!(s, Shown::Moved(_))) {
            let line = crate::widgets::dropdown_item(ui, s == shown, &tr(s.label()), None);
            if line.on_hover_text(tr(crate::compare::hint(s))).clicked() {
                crate::compare::turn(shell, s);
                ui.close();
            }
        }
    });
}

/// The segment list: the whole crawl, the URLs in no segment, or one segment. The choice counts
/// for the whole window.
fn segment_list(shell: &mut Shell, ui: &mut Ui, width: f32, a: &crawlcraft_core::Analysis) {
    let current = shell.session.pick();
    let resp = list_button(ui, width, crate::segments_pane::pick_colour(a, current), &crate::segments_pane::pick_name(a, current), &tr("Segment:"));
    crate::widgets::dropdown(&resp, |ui| {
        for (pick, _) in Pick::choices(&a.segments) {
            if crate::widgets::dropdown_item(ui, pick == current, &crate::segments_pane::pick_name(a, pick), None).clicked() {
                shell.run(Command::ShowSegment(pick));
                ui.close();
            }
        }
    });
}

/// The columns the tree view puts before the tab's own, and how wide they usually are.
const TREE_COLUMNS: [(&str, f32); 2] = [("Path", 300.0), ("URLs", 60.0)];

/// The main table's lines as drawn: each row's record, what identifies it in the selection, and the
/// tree's lines. They are kept until the visible rows, the view or the closed folders change.
#[derive(Default)]
pub(crate) struct Lines {
    /// The visible rows they were made from (a new `Arc` whenever the data, tab, filter, search or
    /// sort change), the tree view flag and the closed folders.
    key: Option<(Arc<Vec<usize>>, bool, HashSet<String>)>,
    tree: Option<Arc<Vec<url_tree::Line>>>,
    /// The record of each row; none for a folder that wasn't crawled itself.
    records: Arc<Vec<Option<usize>>>,
    /// What identifies each row in the selection: its URL, or a folder's prefix.
    keys: Arc<Vec<Option<String>>>,
    /// The focus URL last looked for, and its row.
    selected: Option<(Option<String>, Option<usize>)>,
}

impl Lines {
    fn refresh(&mut self, session: &Session, rows: &Arc<Vec<usize>>, tree_view: bool, collapsed: &HashSet<String>) {
        if self.key.as_ref().is_some_and(|(r, view, c)| Arc::ptr_eq(r, rows) && *view == tree_view && c == collapsed) {
            return;
        }
        let tree = tree_view.then(|| {
            session.with_data(|d| {
                url_tree::Tree::new(rows.iter().filter_map(|&i| d.records.get(i).map(|r| (i, r.address.as_str()))), |(), _| {})
                    .lines(&|key, _| !collapsed.contains(key), &|_, _| std::cmp::Ordering::Equal)
            })
        });
        let records: Vec<Option<usize>> = match &tree {
            Some(t) => t.iter().map(|l| l.record).collect(),
            None => rows.iter().map(|&i| Some(i)).collect(),
        };
        let keys: Vec<Option<String>> = session.with_data(|d| {
            records
                .iter()
                .enumerate()
                .map(|(row, record)| match record {
                    Some(i) => d.records.get(*i).map(|r| r.address.clone()),
                    None => tree.as_ref().and_then(|t| t.get(row)).map(|l| l.key.clone()),
                })
                .collect()
        });
        self.key = Some((rows.clone(), tree_view, collapsed.clone()));
        self.tree = tree.map(Arc::new);
        self.records = Arc::new(records);
        self.keys = Arc::new(keys);
        self.selected = None;
    }

    /// The depth of the line identified by `key`, when it's one that opens and closes.
    pub fn branch(&self, key: &str) -> Option<usize> {
        self.tree.as_ref()?.iter().find(|l| l.branch && l.key == key).map(|l| l.depth)
    }

    /// The row of the focus URL, looked for again only when the URL or the lines change.
    fn selected_row(&mut self, url: Option<&str>) -> Option<usize> {
        if let Some((u, row)) = &self.selected
            && u.as_deref() == url
        {
            return *row;
        }
        let row = url.and_then(|u| self.keys.iter().position(|k| k.as_deref() == Some(u)));
        self.selected = Some((url.map(str::to_string), row));
        row
    }
}

fn table(shell: &mut Shell, ui: &mut Ui) {
    let tab = shell.tab;
    let a = shell.analysis();
    let view = View { tab, filter: shell.filter(), tree: shell.tree_view };
    let places = view.places(&a);
    let shown = shell.columns.shown(&view.name(), &places);
    let cols: Vec<crawlcraft_core::Column> = shown.iter().filter_map(|s| places.get(s.place)).map(|p| p.column).collect();
    let headers: Vec<String> = cols.iter().map(|c| tr(&c.header_in(&a))).collect();
    let numeric: Vec<bool> = cols.iter().map(|c| c.numeric()).collect();
    let widths: Vec<f32> = shown.iter().map(|s| s.width).collect();
    if !shell.tree_view {
        let usual = tab.usual_sort(shell.filter()).and_then(|(column, up)| Some((cols.iter().position(|c| *c == column)?, up)));
        let state = shell.tables.entry(tab).or_default();
        state.follow(&headers, &widths);
        state.open_sorted(usual);
    }
    let rows = shell.visible_rows();
    // The tree view: a Path column (the tree) and a URLs column before the tab's own; each line
    // is a record, or a folder that wasn't crawled itself. The lines are kept until the rows or
    // the closed folders change.
    let mut lines = std::mem::take(&mut shell.lines);
    lines.refresh(&shell.session, &rows, shell.tree_view, &shell.tree_collapsed);
    let selected_row = lines.selected_row(shell.selected_url.as_deref());
    let (tree, records, keys) = (lines.tree.clone(), lines.records.clone(), lines.keys.clone());
    shell.lines = lines;
    let lead_cols = if tree.is_some() { TREE_COLUMNS.len() } else { 0 };
    let (headers, numeric, widths) = if tree.is_some() {
        (
            TREE_COLUMNS.iter().map(|(id, _)| tr(id)).chain(headers).collect::<Vec<_>>(),
            [false, true].into_iter().chain(numeric).collect::<Vec<_>>(),
            TREE_COLUMNS.iter().map(|(id, usual)| shell.columns.width(&view.name(), id).unwrap_or(*usual)).chain(widths).collect::<Vec<_>>(),
        )
    } else {
        (headers, numeric, widths)
    };
    // What identifies a row in the selection: its URL, or a folder's prefix (`keys`).
    let status_h = Theme::TABLE_STATUS_HEIGHT;
    let empty = waiting(shell, tab, shell.filter()).unwrap_or_else(|| match shell.filter() {
        FilterId::LanguageErrors(kind) if tab == TabId::Content => crate::spelling_window::why_empty(shell, kind),
        _ => tr("No data"),
    });
    let name = tr(tab.title());
    let area = ui.available_rect_before_wrap();
    // The table sits inside a faint 1 pt frame.
    let frame = area.with_max_y(area.max.y - status_h).with_min_x(area.min.x + 1.0);
    let table_rect = frame.shrink(1.0);
    let tables = if tree.is_some() { &mut shell.tree_tables } else { &mut shell.tables };
    let mut state = tables.remove(&tab).unwrap_or_default();
    state.follow(&headers, &widths);
    state.widths.copy_from_slice(&widths);
    // A tree is in name order, and its own columns stay first.
    (state.unsorted, state.fixed) = (tree.is_some(), lead_cols);
    let value = |d: &crawlcraft_engine::CrawlData, row: usize, col: usize| -> String {
        if let Some(line) = tree.as_ref().and_then(|t| t.get(row)) {
            match col {
                0 => return line.label.clone(),
                1 => return if line.folder { line.urls.to_string() } else { String::new() },
                _ => {}
            }
        }
        let col = col - lead_cols;
        records
            .get(row)
            .copied()
            .flatten()
            .and_then(|i| d.records.get(i))
            .and_then(|r| cols.get(col).map(|c| crate::i18n::cell(*c, c.value(r, &a))))
            .unwrap_or_default()
    };
    let segments = cols.iter().position(|c| *c == crawlcraft_core::Column::Segments).map(|at| at + lead_cols);
    let tags = |d: &crawlcraft_engine::CrawlData, row: usize, col: usize| {
        let record = records.get(row).copied().flatten().filter(|_| Some(col) == segments).and_then(|i| d.records.get(i));
        record.map(|r| crate::segments_pane::tags(&a, &r.address)).unwrap_or_default()
    };
    let tree_cell = |row: usize| {
        tree.as_ref()
            .and_then(|t| t.get(row))
            .map(|l| TreeCell { depth: l.depth, folder: l.folder, branch: l.branch, open: l.open, bare: false })
            .unwrap_or_default()
    };
    let ev = {
        let session = &shell.session;
        let selection = &shell.selection;
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(table_rect));
        session.with_data(|d| {
            let marked = |row: usize| keys.get(row).and_then(Option::as_ref).is_some_and(|k| selection.contains(k));
            DataTable {
                id: if tree.is_some() { "tree" } else { tab.id() },
                name: &name,
                headers: &headers,
                numeric: &numeric,
                rows: records.len(),
                selected: selected_row,
                marked: Some(&marked),
                row_numbers: true,
                chooser: true,
                empty: Some(&empty),
                tree: tree.is_some().then_some(&tree_cell as &dyn Fn(usize) -> TreeCell),
                marks: None,
            }
            .show_tagged(&mut child, &mut state, |row, col| value(d, row, col), |row, col| tags(d, row, col))
        })
    };
    let menu_cell = state.menu_cell;
    let ids = TREE_COLUMNS.iter().map(|c| c.0).take(lead_cols).chain(shown.iter().filter_map(|s| places.get(s.place)).map(|p| p.id.as_str()));
    for (id, (now, before)) in ids.zip(state.widths.iter().zip(&widths)) {
        if now != before {
            shell.columns.set_width(&view.name(), &places, id, *now);
        }
    }
    if let Some((from, to)) = ev.moved_column {
        let mut order: Vec<String> = shown.iter().filter_map(|s| places.get(s.place)).map(|p| p.id.clone()).collect();
        let (from, to) = (from - lead_cols, to - lead_cols);
        let moved = order.remove(from);
        order.insert(if to > from { to - 1 } else { to }, moved);
        shell.columns.set_order(&view.name(), &places, &order);
    }
    if let Some(button) = &ev.chooser {
        column_chooser::menu(shell, button, view, &places);
    }
    if tree.is_some() {
        shell.tree_tables.insert(tab, state);
    } else {
        shell.tables.insert(tab, state);
    }
    ui.painter().rect_stroke(frame, 0.0, Stroke::new(1.0, Theme::c().border_faint), egui::StrokeKind::Inside);
    if let Some(line) = ev.toggled_row.and_then(|r| tree.as_ref().and_then(|t| t.get(r)))
        && !shell.tree_collapsed.remove(&line.key)
    {
        shell.tree_collapsed.insert(line.key.clone());
    }
    pick_rows(shell, &ev, &keys, selected_row);
    if let Some(row) = ev.double_clicked_row
        && let Some(col) = ev.clicked_col
    {
        let text = shell.session.with_data(|d| value(d, row, col));
        shell.cell_popup = headers.get(col).map(|h| (h.clone(), text));
    }
    if let Some(resp) = &ev.response {
        let cell = menu_cell.map(|(r, c)| shell.session.with_data(|d| value(d, r, c))).unwrap_or_default();
        resp.context_menu(|ui| crate::url_menu::show(shell, ui, &cell));
    }
    // Table status line.
    let line = Rect::from_min_max(pos2(area.left(), frame.bottom()), pos2(area.right(), frame.bottom() + status_h));
    ui.painter().rect_filled(line, 0.0, Theme::c().surface);
    if let Some(text) = crate::compare::footer(shell) {
        ui.painter().text(pos2(line.left() + 8.0, line.center().y), Align2::LEFT_CENTER, text, Theme::font(Theme::FONT), Theme::c().text);
    }
    // The original counts selected rows here, whatever the label says.
    let sel = shell.selection.len().max(usize::from(selected_row.is_some()));
    ui.painter().text(
        pos2(line.right() - 8.0, line.center().y),
        Align2::RIGHT_CENTER,
        {
            // The share of the tab's URLs the filter shows, as the original adds it.
            // During a crawl the rows can be a moment ahead of the counts.
            let all = shell.shown_count(shell.tab, crawlcraft_core::FilterId::All).max(rows.len());
            let pct = if all == 0 { 0.0 } else { rows.len() as f64 * 100.0 / all as f64 };
            format!("{} {}  {} {} ({}%)", tr("Selected Cells:"), sel, tr("Filter Total:"), rows.len(), crate::i18n::decimal(pct, 2))
        },
        Theme::font(Theme::FONT),
        Theme::c().text,
    );
    ui.allocate_rect(ui.available_rect_before_wrap(), Sense::hover());
}

/// Turns this frame's clicks and keys into the selected URLs and the focus row. `keys` are the
/// rows' URLs (a tree folder's prefix).
fn pick_rows(shell: &mut Shell, ev: &TableEvents, keys: &[Option<String>], focus: Option<usize>) {
    if ev.clicked_row.is_none() && ev.moved_to.is_none() && ev.secondary_row.is_none() && !ev.select_all {
        return;
    }
    let (selection, anchor) = (&shell.selection, &shell.anchor_url);
    let address = |row: usize| keys.get(row).and_then(Option::as_ref);
    let mut sel = RowSelection {
        rows: (0..keys.len()).filter(|&r| address(r).is_some_and(|a| selection.contains(a))).collect(),
        focus,
        anchor: anchor.as_ref().and_then(|u| (0..keys.len()).find(|&r| address(r) == Some(u))),
    };
    if sel.rows.is_empty()
        && let Some(f) = focus
    {
        sel.rows.insert(f);
    }
    if !sel.apply(ev, keys.len()) {
        return;
    }
    shell.selection = sel.rows.iter().filter_map(|&r| address(r).cloned()).collect();
    shell.selected_url = sel.focus.and_then(|r| address(r).cloned());
    shell.anchor_url = sel.anchor.and_then(|r| address(r).cloned());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_filter_bar_fits_a_narrow_window() {
        use super::{EXPORT_W, LIST_W, SEARCH_MIN, bar_widths};
        assert_eq!(bar_widths(700.0, 1.0), (LIST_W, true), "nothing changes where there is room");
        // As narrow as the table gets in the smallest window, with every number of lists.
        for lists in [1.0, 2.0, 3.0] {
            let (list, worded) = bar_widths(444.0, lists);
            assert!(!worded, "Export is only its sign");
            let taken = lists * list + 5.0 * (lists - 1.0) + 2.0 * 19.0 + 66.5 + 30.0 + 11.0;
            assert!(444.0 - taken >= SEARCH_MIN, "{lists} lists leave the search field {}", 444.0 - taken);
        }
        let all = |room: f32| if bar_widths(room, 1.0).1 { EXPORT_W } else { 30.0 } + bar_widths(room, 1.0).0;
        assert!(all(400.0) < all(500.0), "a wider table shows more");
        assert!(bar_widths(444.0, 1.0).0 + 145.5 + SEARCH_MIN <= 444.0, "the search field keeps its room");
    }

    #[test]
    fn the_lines_are_kept_until_the_rows_or_the_closed_folders_change() {
        let shell = Shell::default();
        let rows = Arc::new(Vec::new());
        let none = HashSet::new();
        let mut lines = Lines::default();
        lines.refresh(&shell.session, &rows, true, &none);
        let first = lines.keys.clone();
        lines.refresh(&shell.session, &rows, true, &none);
        assert!(Arc::ptr_eq(&first, &lines.keys), "the same rows and folders aren't worked out again");
        let closed = HashSet::from(["https://a.test/".to_string()]);
        lines.refresh(&shell.session, &rows, true, &closed);
        assert!(!Arc::ptr_eq(&first, &lines.keys), "a closed folder changes the lines");
        let second = lines.keys.clone();
        let again = Arc::new(Vec::new());
        lines.refresh(&shell.session, &again, true, &closed);
        assert!(!Arc::ptr_eq(&second, &lines.keys), "new rows are worked out again");
    }
}
