//! The lower window: details of the selected URL, with its tabs along the bottom edge.

use egui::{Align2, Rect, Sense, Stroke, Ui, pos2, vec2};

use crate::compare_lower;
use crate::i18n::{tr, tr_args};
use crate::show_element;
use crate::table_search::{Place, RowSearch};
use crate::theme::Theme;
use crate::widgets::{DataTable, Glyph, TabSpec, TableState, light_button, overflow_button, placeholder, search_field, tab_strip};
use crate::{DetailTab, Shell};
use crawlcraft_core::TabId;
use crawlcraft_core::dom::Sought;
use crawlcraft_core::extraction::Item;
use crawlcraft_engine::proofing::OnPage;
use crawlcraft_engine::reports::{self, DetailTable, Report};
use crawlcraft_engine::{Command, IMAGE_HEADERS, LINK_HEADERS, LinkRow, LinkTable};

pub fn show(shell: &mut Shell, ui: &mut Ui) {
    compare_lower::with_crawl(shell, |shell| pane(shell, ui));
}

fn pane(shell: &mut Shell, ui: &mut Ui) {
    crate::snippet_pane::settle(shell);
    ui.painter().rect_filled(ui.max_rect(), 0.0, Theme::c().background);
    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
    let full = ui.available_rect_before_wrap();
    let strip_h = Theme::TAB_HEIGHT + 4.0;
    // These two are no tables, and bring their own controls.
    let table = !matches!(shell.detail_tab, DetailTab::SerpSnippet | DetailTab::ViewSource);
    let own_bar = shell.detail_tab == DetailTab::ViewSource;
    let bar_h = if table || (compare_lower::has_choices(shell) && !own_bar) { Theme::FILTER_BAR_HEIGHT } else { 0.0 };
    let status_h = if table { Theme::TABLE_STATUS_HEIGHT } else { 0.0 };
    let bar = Rect::from_min_size(full.min, vec2(full.width(), bar_h));
    let content = Rect::from_min_max(pos2(full.min.x, bar.bottom()), pos2(full.max.x, full.max.y - strip_h - status_h));
    let status = Rect::from_min_max(pos2(full.min.x, content.bottom()), pos2(full.max.x, content.bottom() + status_h));
    let strip = Rect::from_min_max(pos2(full.min.x, status.bottom()), full.max);
    if bar_h > 0.0 {
        let mut child =
            ui.new_child(egui::UiBuilder::new().max_rect(bar.shrink2(vec2(8.5, Theme::BAR_INSET))).layout(egui::Layout::left_to_right(egui::Align::Center)));
        compare_lower::toolbar(shell, &mut child);
        if table {
            toolbar(shell, &mut child);
        }
    }
    ui.painter().line_segment([pos2(content.left(), content.top() - 0.5), pos2(content.right(), content.top() - 0.5)], Stroke::new(1.0, Theme::c().border));
    let shown = {
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(content));
        body(shell, &mut child)
    };
    ui.painter().rect_filled(status, 0.0, Theme::c().surface);
    ui.painter().line_segment([pos2(status.left(), status.top() + 0.5), pos2(status.right(), status.top() + 0.5)], Stroke::new(1.0, Theme::c().border));
    if let Some(crawl) = compare_lower::showing(shell).filter(|_| table) {
        let text = tr_args("Showing: {0}", &[&tr(crawl)]);
        ui.painter().text(pos2(status.left() + 8.0, status.center().y), Align2::LEFT_CENTER, text, Theme::font(Theme::FONT), Theme::c().text);
    }
    if table {
        let selected = if shell.detail_tab == DetailTab::Ngrams { shell.ngrams.picked() } else { shell.detail_selection.rows.len() };
        ui.painter().text(
            pos2(status.right() - 8.0, status.center().y),
            Align2::RIGHT_CENTER,
            format!("{} {selected}  {} {shown}", tr("Selected Cells:"), tr("Total:")),
            Theme::font(Theme::FONT),
            Theme::c().text,
        );
    }
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(strip));
    let shown = shell.detail_tabs();
    let titles: Vec<String> = shown.iter().map(|t| tr(t.title())).collect();
    let specs: Vec<TabSpec<'_>> = shown.iter().zip(&titles).map(|(t, l)| TabSpec { label: l, selected: *t == shell.detail_tab }).collect();
    let (clicked, rest) = tab_strip(&mut child, "detail_tabs", &specs, false, 28.0);
    if let Some(&tab) = clicked.and_then(|i| shown.get(i)) {
        shell.detail_tab = tab;
    }
    let more = overflow_button(&mut child, rest, false, "more_detail_tabs");
    crate::widgets::dropdown(&more, |ui| {
        for t in shown {
            if crate::widgets::dropdown_item(ui, t == shell.detail_tab, &tr(t.title()), None).clicked() {
                shell.detail_tab = t;
            }
        }
    });
    ui.allocate_rect(full, Sense::hover());
}

/// Export on the left and the search field over the right half, as above the main table.
fn toolbar(shell: &mut Shell, ui: &mut Ui) {
    let urls = shell.selected_urls();
    let table = link_table(shell.detail_tab);
    let language = shell.detail_tab == DetailTab::SpellingDetails;
    if shell.detail_tab == DetailTab::RenderedPage {
        if compare_lower::seen(shell, shell.detail_tab) == compare_lower::Seen::Both {
            // Two pictures, with nothing to export or search.
            return;
        }
        crate::rendered_pane::toolbar(shell, ui, &urls);
        return search(shell, ui);
    }
    if shell.detail_tab == DetailTab::PageSpeedDetails {
        crate::pagespeed_pane::toolbar(shell, ui);
        return search(shell, ui);
    }
    if shell.detail_tab == DetailTab::Ngrams {
        crate::ngram_pane::toolbar(shell, ui, &urls);
        return search(shell, ui);
    }
    let exportable = !urls.is_empty() && exportable(shell.detail_tab);
    let tip = if urls.is_empty() {
        tr("No URL selected")
    } else if exportable {
        tr("Export this table for the selected URLs to a CSV file in Downloads")
    } else {
        tr("Exporting this table isn't available in this version yet.")
    };
    if light_button(ui, &tr("Export"), 94.5, Glyph::Upload, exportable).on_hover_text(tip).clicked() && !compare_lower::export(shell, &urls) {
        export(shell, shell.detail_tab, &urls);
    }
    if language {
        crate::proofing_panes::toolbar(shell, ui, &urls);
    }
    if shell.detail_tab == DetailTab::DuplicateDetails {
        crate::duplicate_pane::toolbar(shell, ui);
    }
    if let Some(table) = table {
        crate::link_panes::toolbar(shell, ui, table);
    }
    search(shell, ui);
}

/// Whether the tab's table can be exported for the selected URLs.
pub(crate) fn exportable(tab: DetailTab) -> bool {
    matches!(tab, DetailTab::UrlDetails | DetailTab::SpellingDetails) || link_table(tab).is_some() || detail_table(tab).is_some()
}

/// Writes what the tab lists for `urls` to a CSV file.
pub(crate) fn export(shell: &mut Shell, tab: DetailTab, urls: &[String]) {
    let urls = urls.to_vec();
    if let Some(table) = link_table(tab) {
        let path = shell.table_path(table.id());
        let view = shell.links.view(table);
        shell.run(Command::ExportLinks { table, urls, view, path });
    } else if let Some(table) = detail_table(tab) {
        let table = if table == DetailTable::Duplicates && shell.duplicates.similar { DetailTable::Similar } else { table };
        let path = shell.table_path(table.id());
        shell.run(Command::ExportDetails { table, urls, path });
    } else if tab == DetailTab::SpellingDetails {
        let path = shell.table_path(Report::LanguageErrors.id());
        shell.run(Command::ExportLanguageErrors { urls, path });
    } else {
        let path = shell.table_path("url_details");
        shell.run(Command::ExportRows { tab: TabId::Internal, filter: crawlcraft_core::FilterId::All, urls, path });
    }
}

/// The columns of a lower table, and the one a text is looked for in.
pub(crate) fn columns(shell: &Shell, place: Place) -> (Vec<&'static str>, &'static str) {
    let tab = match place {
        Place::Tab(tab) => tab,
        Place::Similar => return (reports::SIMILAR_HEADERS.to_vec(), "Closest Semantically Similar Address"),
        Place::Anchors(tab) => {
            let table = link_table(tab).unwrap_or(LinkTable::Inlinks);
            return (crawlcraft_engine::links::anchor_headers(table).to_vec(), "Anchor Text");
        }
        Place::NgramPages => return (crate::ngram_pane::PAGE_HEADERS.to_vec(), "URL"),
    };
    match tab {
        DetailTab::Inlinks => (LINK_HEADERS.to_vec(), "From"),
        DetailTab::Outlinks | DetailTab::Resources => (LINK_HEADERS.to_vec(), "To"),
        DetailTab::ImageDetails => (IMAGE_HEADERS.to_vec(), "To"),
        DetailTab::UrlDetails if shell.compare.comparison().is_some() => (compare_lower::DETAILS.to_vec(), "Name"),
        DetailTab::UrlDetails => (vec!["Name", "Value"], "Name"),
        DetailTab::RenderedPage => (reports::RESOURCE_HEADERS.to_vec(), "Resource"),
        DetailTab::ChromeConsoleLog => (reports::CONSOLE_HEADERS.to_vec(), "Description"),
        DetailTab::Cookies => (reports::COOKIE_HEADERS.to_vec(), "Cookie Name"),
        DetailTab::HttpHeaders => (crate::headers_pane::HEADERS.to_vec(), "Header Name"),
        DetailTab::DuplicateDetails => (reports::DUPLICATE_HEADERS.to_vec(), "Duplicate Address"),
        DetailTab::AccessibilityDetails => (crate::accessibility_pane::PLACES.to_vec(), "Address"),
        DetailTab::SpellingDetails => (crate::proofing_panes::DETAILS.to_vec(), "Error"),
        DetailTab::Ngrams => (crate::ngram_pane::HEADERS.to_vec(), "N-gram"),
        DetailTab::PageSpeedDetails => {
            let names = shell.pagespeed_details.columns().0;
            let first = names.first().copied().unwrap_or_default();
            (names, first)
        }
        DetailTab::StructuredDataDetails | DetailTab::SerpSnippet | DetailTab::ViewSource => (Vec::new(), ""),
    }
}

/// The search field over the right half.
fn search(shell: &mut Shell, ui: &mut Ui) {
    let half = (ui.max_rect().width() / 2.0 - 8.0).min(ui.available_width() - 6.0).max(80.0);
    ui.add_space((ui.available_width() - half).max(0.0));
    let place = shell.lower_place();
    if shell.detail_tab == DetailTab::StructuredDataDetails {
        // A tree, with no columns to write rules about.
        search_field(ui, &mut shell.lower_searches.entry(place).or_default().text, half, "structured_search", &tr("Search..."));
        return;
    }
    crate::table_search::lower_field(shell, ui, half, place);
}

/// The table a lower tab exports for the selected URLs, if it isn't one of links.
fn detail_table(tab: DetailTab) -> Option<DetailTable> {
    match tab {
        DetailTab::HttpHeaders => Some(DetailTable::Headers),
        DetailTab::Cookies => Some(DetailTable::Cookies),
        DetailTab::ChromeConsoleLog => Some(DetailTable::Console),
        DetailTab::DuplicateDetails => Some(DetailTable::Duplicates),
        DetailTab::StructuredDataDetails => Some(DetailTable::StructuredData),
        DetailTab::AccessibilityDetails => Some(DetailTable::Accessibility),
        _ => None,
    }
}

/// The link table a lower tab shows, if it is one.
pub(crate) fn link_table(tab: DetailTab) -> Option<LinkTable> {
    match tab {
        DetailTab::Inlinks => Some(LinkTable::Inlinks),
        DetailTab::Outlinks => Some(LinkTable::Outlinks),
        DetailTab::ImageDetails => Some(LinkTable::Images),
        DetailTab::Resources => Some(LinkTable::Resources),
        _ => None,
    }
}

/// What the lower table lists: text rows, or the selected URLs' link rows.
pub(crate) type TextRows = Vec<Vec<String>>;

pub(crate) enum Rows {
    Text(Vec<Vec<String>>),
    Shared(std::sync::Arc<TextRows>),
    Links(std::sync::Arc<Vec<LinkRow>>, LinkTable),
    /// Links put together by anchor text.
    Anchors(std::sync::Arc<TextRows>),
    Language(std::sync::Arc<Vec<OnPage>>),
}

impl Rows {
    fn len(&self) -> usize {
        match self {
            Rows::Text(r) => r.len(),
            Rows::Shared(r) | Rows::Anchors(r) => r.len(),
            Rows::Links(r, _) => r.len(),
            Rows::Language(r) => r.len(),
        }
    }

    fn cell(&self, row: usize, col: usize) -> String {
        match self {
            Rows::Text(r) => r.get(row).and_then(|r| r.get(col)).cloned().unwrap_or_default(),
            Rows::Shared(r) | Rows::Anchors(r) => r.get(row).and_then(|r| r.get(col)).cloned().unwrap_or_default(),
            Rows::Language(r) => r.get(row).map(|e| crate::proofing_panes::cell(e, col)).unwrap_or_default(),
            Rows::Links(r, table) => r.get(row).map(|l| crate::link_panes::cell(l, *table, col)).unwrap_or_default(),
        }
    }
}

/// The rows the search wants, in the order of the column the table is sorted by.
pub(crate) fn arranged(mut rows: TextRows, search: &RowSearch, sort: Option<(usize, bool)>) -> TextRows {
    rows.retain(|r| search.wants(|c| r.get(c).cloned().unwrap_or_default()));
    crate::widgets::sort_by_column(&mut rows, sort, |r, col| r.get(col).cloned().unwrap_or_default());
    rows
}

/// Draws the lower table for the selected URL; returns how many rows it shows.
fn body(shell: &mut Shell, ui: &mut Ui) -> usize {
    let selected = shell.selected_url.clone();
    let record = selected.as_ref().and_then(|u| shell.session.with_data(|d| d.get(u).cloned()));
    let a = shell.analysis();
    let tab = shell.detail_tab;
    if let Some(table) = link_table(tab)
        && record.is_some()
    {
        let urls = shell.selected_urls();
        shell.detail_context((tab, urls));
        return crate::link_panes::body(shell, ui, table);
    }
    if tab == DetailTab::DuplicateDetails && record.is_some() {
        let urls = shell.selected_urls();
        shell.detail_context((tab, urls.clone()));
        return crate::duplicate_pane::show(shell, ui, &urls);
    }
    if tab == DetailTab::AccessibilityDetails && record.is_some() {
        let urls = shell.selected_urls();
        shell.detail_context((tab, urls.clone()));
        return crate::accessibility_pane::show(shell, ui, &urls);
    }
    if tab == DetailTab::Ngrams && record.is_some() {
        let urls = shell.selected_urls();
        return crate::ngram_pane::show(shell, ui, &urls);
    }
    if matches!(tab, DetailTab::Cookies | DetailTab::ChromeConsoleLog) && record.is_some() {
        let urls = shell.selected_urls();
        shell.detail_context((tab, urls.clone()));
        let rows = Rows::Shared(if tab == DetailTab::Cookies { cookies(shell, &urls) } else { console(shell, &urls) });
        return table_of(shell, ui, &rows, true);
    }
    if tab == DetailTab::SpellingDetails && record.is_some() {
        let urls = shell.selected_urls();
        shell.detail_context((tab, urls.clone()));
        let rows = Rows::Language(crate::proofing_panes::details(shell, urls));
        return table_of(shell, ui, &rows, true);
    }
    shell.detail_context((tab, selected.iter().cloned().collect()));
    if tab == DetailTab::ViewSource {
        crate::source_pane::show(shell, ui, record.as_ref());
        return 0;
    }
    let rows: Vec<Vec<String>> = match (shell.detail_tab, &record) {
        (DetailTab::SerpSnippet, Some(r)) => {
            crate::snippet_pane::show(shell, ui, r);
            return 0;
        }
        (DetailTab::RenderedPage, Some(r)) => return crate::rendered_pane::show(shell, ui, r),
        (
            DetailTab::RenderedPage
            | DetailTab::SerpSnippet
            | DetailTab::StructuredDataDetails
            | DetailTab::HttpHeaders
            | DetailTab::PageSpeedDetails
            | DetailTab::Ngrams,
            None,
        ) => {
            placeholder(ui, &compare_lower::no_page(shell));
            return 0;
        }
        (DetailTab::StructuredDataDetails, Some(r)) => return crate::structured_pane::show(shell, ui, r),
        (DetailTab::PageSpeedDetails, Some(r)) => {
            let pages = shell.selected_urls().len();
            return crate::pagespeed_pane::show(shell, ui, r, pages);
        }
        (DetailTab::UrlDetails, Some(_)) if shell.compare.comparison().is_some() => compare_lower::details(shell),
        (DetailTab::UrlDetails, Some(r)) => TabId::Internal
            .columns_in(crawlcraft_core::FilterId::All, &a)
            .into_iter()
            .chain(r.robots_line.is_some().then_some(crawlcraft_core::Column::RobotsLine))
            .map(|c| vec![tr(&c.header_in(&a)), crate::i18n::cell(c, c.value(r, &a))])
            .collect(),
        (DetailTab::HttpHeaders, Some(r)) => return crate::headers_pane::show(shell, ui, r),
        _ => Vec::new(),
    };
    let rows = Rows::Text(arranged(rows, &shell.lower_searched(shell.lower_place()), shell.detail_table.sort));
    table_of(shell, ui, &rows, record.is_some())
}

/// Draws the lower table with its selection, keys and context menu; returns how many rows it has.
pub(crate) fn table_of(shell: &mut Shell, ui: &mut Ui, rows: &Rows, has_url: bool) -> usize {
    let audit_widths = shell.pagespeed_details.columns().1;
    let names = match rows {
        Rows::Links(_, table) => table.headers().to_vec(),
        _ => columns(shell, shell.lower_place()).0,
    };
    let headers: Vec<String> = names.iter().map(|h| tr(h)).collect();
    let widths: Vec<f32> = match names.len() {
        _ if names == LINK_HEADERS => {
            vec![110.0, 300.0, 300.0, 180.0, 140.0, 120.0, 60.0, 70.0, 110.0, 90.0, 100.0, 120.0, 110.0, 300.0, 110.0, 130.0, 90.0, 110.0]
        }
        _ if names == IMAGE_HEADERS => vec![300.0, 300.0, 180.0, 120.0, 160.0, 210.0, 170.0, 130.0, 120.0, 300.0, 110.0, 130.0, 90.0, 110.0],
        _ if matches!(rows, Rows::Anchors(..)) => vec![200.0, 80.0, 130.0, 100.0, 140.0, 110.0, 120.0, 120.0],
        _ if shell.detail_tab == DetailTab::PageSpeedDetails => audit_widths,
        2 => vec![260.0, 900.0],
        _ if shell.detail_tab == DetailTab::SpellingDetails => vec![80.0, 130.0, 330.0, 220.0, 260.0, 120.0, 300.0],
        3 if shell.detail_tab == DetailTab::UrlDetails => vec![260.0, 450.0, 450.0],
        3 => vec![500.0, 160.0, 120.0],
        _ if names == reports::SIMILAR_HEADERS => vec![180.0, 180.0, 150.0, 120.0, 150.0],
        _ if shell.detail_tab == DetailTab::DuplicateDetails => vec![180.0, 180.0, 85.0, 120.0, 150.0, 130.0],
        _ if shell.detail_tab == DetailTab::ChromeConsoleLog => vec![170.0, 380.0, 110.0, 190.0, 240.0, 240.0],
        6 => vec![240.0, 90.0, 170.0, 100.0, 130.0, 170.0],
        _ if shell.detail_tab == DetailTab::Cookies => vec![220.0, 140.0, 200.0, 140.0, 60.0, 190.0, 70.0, 80.0, 80.0],
        n => vec![160.0; n],
    };
    let counts = matches!(rows, Rows::Anchors(..));
    let numeric: Vec<bool> = names
        .iter()
        .enumerate()
        .map(|(i, h)| {
            (counts && (1..7).contains(&i))
                || matches!(
                    *h,
                    "Status Code"
                        | "Similarity"
                        | "Elements"
                        | "Occurrences"
                        | "Size (Bytes)"
                        | "Transferred (Bytes)"
                        | "Savings (Bytes)"
                        | "Potential Savings"
                        | "Savings (ms)"
                        | "Time (ms)"
                )
        })
        .collect();
    let mut state: TableState = std::mem::take(&mut shell.detail_table);
    state.ensure(&widths);
    let id = format!("detail_{:?}_{}", shell.detail_tab, names.len());
    let name = tr(shell.detail_tab.title());
    let empty = why_none(shell, has_url);
    let sel = shell.detail_selection.clone();
    let marked = |r: usize| sel.rows.contains(&r);
    let ev = DataTable {
        id: &id,
        name: &name,
        headers: &headers,
        numeric: &numeric,
        rows: rows.len(),
        selected: sel.focus,
        marked: Some(&marked),
        row_numbers: false,
        chooser: false,
        empty: Some(&empty),
        tree: None,
        marks: None,
    }
    .show(ui, &mut state, |r, c| rows.cell(r, c));
    let menu_cell = state.menu_cell;
    shell.detail_table = state;
    shell.detail_selection.apply(&ev, rows.len());
    if ev.sort_column.is_some() {
        // Other rows are in the picked places now.
        shell.detail_selection.clear();
    }
    if let Some(row) = ev.double_clicked_row
        && let Some(col) = ev.clicked_col
    {
        shell.cell_popup = headers.get(col).map(|h| (h.clone(), rows.cell(row, col)));
    }
    if let Some(resp) = &ev.response {
        resp.context_menu(|ui| link_menu(shell, ui, rows, menu_cell));
    }
    rows.len()
}

/// What an empty lower table says.
fn why_none(shell: &mut Shell, has_url: bool) -> String {
    let reasons = |title: &str, why: &[&str]| why.iter().fold(tr(title), |text, line| format!("{text}\n• {}", tr(line)));
    if !has_url {
        return compare_lower::no_page(shell);
    }
    if shell.lower_searched(shell.lower_place()).on() {
        return tr("Nothing matches the search");
    }
    let urls = shell.selected_urls();
    let not_kept = shell.session.with_data(|d| urls.iter().filter_map(|u| d.get(u)).all(|r| !r.has(Item::Cookies)));
    match shell.detail_tab {
        DetailTab::SpellingDetails => crate::proofing_panes::why_none(shell),
        DetailTab::DuplicateDetails if shell.duplicates.similar => crate::duplicate_pane::why_none(shell),
        DetailTab::DuplicateDetails => tr("No duplicate content found"),
        DetailTab::Cookies if not_kept => tr("Cookies weren't kept. Turn them on in Configuration > Crawl > Extraction."),
        DetailTab::Cookies => tr("No cookies found"),
        DetailTab::ChromeConsoleLog => console_missing(shell, &urls),
        DetailTab::Inlinks | DetailTab::Outlinks | DetailTab::Resources if compare_lower::seen(shell, shell.detail_tab).moved() => {
            tr("Both crawls have the same links here")
        }
        DetailTab::Inlinks => reasons(
            "No inlinks found. Possible reasons:",
            &[
                "It's the first URL of the crawl",
                "It was given in a list or found in a sitemap",
                "The pages that link to it were removed or are being crawled again",
                "Keeping links of this kind is off in the configuration",
                "The types or sources above leave them out",
            ],
        ),
        DetailTab::Outlinks => reasons(
            "No outlinks found. Possible reasons:",
            &["The page has no links, or isn't a page", "Keeping links of this kind is off in the configuration", "The types or sources above leave them out"],
        ),
        _ => tr("No data"),
    }
}

/// Why these pages have no console entries.
fn console_missing(shell: &Shell, urls: &[String]) -> String {
    let config = shell.session.config();
    let rendered = shell.session.with_data(|d| urls.iter().filter_map(|u| d.get(u)).any(|r| r.js.is_some()));
    tr(if !rendered {
        crate::rendered_pane::not_rendered(shell)
    } else if !config.render.console_log {
        "Only available when JavaScript Error Reporting is enabled"
    } else {
        "The console had nothing to say"
    })
}

/// The lower table's context menu: Copy for every table, a cookie's parts, the pages of a duplicate,
/// and for links their two ends and, of a single one, its place on the page.
fn link_menu(shell: &mut Shell, ui: &mut Ui, rows: &Rows, cell: Option<(usize, usize)>) {
    let picked = shell.detail_selection.rows.clone();
    if let (DetailTab::Cookies, Rows::Shared(found), 1, Some((row, _))) = (shell.detail_tab, rows, picked.len(), cell) {
        let parts = ["Cookie Name", "Cookie Value", "Domain", "Path"];
        for (part, text) in parts.iter().filter_map(|p| Some((p, found.get(row)?.get(reports::COOKIE_HEADERS.iter().position(|h| h == p)?)?))) {
            if ui.button(tr_args("Copy {0}", &[&tr(part)])).clicked() {
                ui.ctx().copy_text(text.clone());
            }
        }
        return;
    }
    if ui.button(tr("Copy")).clicked() {
        ui.ctx().copy_text(cell.map(|(r, c)| rows.cell(r, c)).unwrap_or_default());
    }
    if let Rows::Language(errors) = rows {
        let picked: Vec<OnPage> = picked.iter().filter_map(|&r| errors.get(r)).cloned().collect();
        return crate::proofing_panes::menu(shell, ui, &picked);
    }
    if let (DetailTab::DuplicateDetails, Rows::Shared(found)) = (shell.detail_tab, rows) {
        let other = if shell.duplicates.similar { "Open Closest Address in Browser" } else { "Open Duplicate Address in Browser" };
        for (col, label) in [(0, "Open Address in Browser"), (1, other)] {
            if ui.button(tr(label)).clicked() {
                let urls = picked.iter().filter_map(|&r| found.get(r)?.get(col).cloned());
                shell.open_pages(ui.ctx(), distinct(urls));
            }
        }
        return;
    }
    let Rows::Links(links, _) = rows else { return };
    let picked: Vec<&LinkRow> = picked.iter().filter_map(|&r| links.get(r)).collect();
    let (from, to) = (distinct(picked.iter().map(|l| l.link.from.clone())), distinct(picked.iter().map(|l| l.link.to.clone())));
    ui.separator();
    for (urls, label) in [(&from, "Open Source in Browser"), (&to, "Open Target in Browser")] {
        if ui.button(tr(label)).clicked() {
            shell.open_pages(ui.ctx(), urls.clone());
        }
    }
    // An image's table has no entries for its place; a redirect has no element on a page.
    if let [l] = picked.as_slice()
        && shell.detail_tab != DetailTab::ImageDetails
        && !l.link.path.is_empty()
    {
        ui.separator();
        let sought = || Sought::Link { path: l.link.path.to_string(), to: l.link.to.clone() };
        if let Some(chosen) = show_element::buttons(ui, ["Show Link in Browser", "Show Link in View Source"], &l.link.from, sought) {
            show_element::act(shell, ui.ctx(), chosen);
        }
    }
    let known = |urls: Vec<String>| shell.session.with_data(|d| urls.into_iter().filter(|u| d.crawled(u).is_some()).collect::<Vec<_>>());
    let again = [(known(from), "Crawl Source Again"), (known(to), "Crawl Target Again")];
    if again.iter().any(|(urls, _)| !urls.is_empty()) {
        ui.separator();
    }
    for (urls, label) in again {
        if !urls.is_empty() && ui.button(tr(label)).clicked() {
            shell.run(Command::Respider(urls));
        }
    }
}

/// Each address once, in the order given.
fn distinct(urls: impl Iterator<Item = String>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    urls.filter(|u| seen.insert(u.clone())).collect()
}

/// What the browser's console said on these pages.
fn console(shell: &mut Shell, urls: &[String]) -> std::sync::Arc<TextRows> {
    shell.detail_rows(urls, |d, _| {
        let mut rows = reports::console_of(urls.iter().filter_map(|u| d.get(u)), false).rows;
        rows.iter_mut().for_each(|row| {
            if let Some(cell) = row.first_mut() {
                *cell = tr(cell.as_str());
            }
        });
        rows
    })
}

/// The cookies the responses of these pages set.
fn cookies(shell: &mut Shell, urls: &[String]) -> std::sync::Arc<TextRows> {
    shell.detail_rows(urls, |d, _| {
        let mut rows = reports::cookies_of(urls.iter().filter_map(|u| d.get(u))).rows;
        rows.iter_mut().flat_map(|row| row.get_mut(5..8).into_iter().flatten()).for_each(|text| *text = tr(text));
        rows
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_lower_table_has_the_column_its_search_looks_in() {
        let mut shell = Shell::default();
        for tab in DetailTab::ALL {
            let (names, column) = columns(&shell, Place::Tab(tab));
            assert!(names.is_empty() || names.contains(&column), "{tab:?}");
        }
        for place in [Place::Anchors(DetailTab::Inlinks), Place::Anchors(DetailTab::Outlinks), Place::NgramPages] {
            let (names, column) = columns(&shell, place);
            assert!(names.contains(&column), "{place:?}");
        }
        shell.lower_searches.entry(Place::Tab(DetailTab::Cookies)).or_default().text = "id".into();
        assert!(shell.lower_searched(Place::Tab(DetailTab::Cookies)).on());
        assert!(!shell.lower_searched(Place::Tab(DetailTab::Inlinks)).on(), "every table has a search of its own");
    }

    #[test]
    fn the_lower_tables_follow_the_column_they_are_sorted_by() {
        let mut shell = Shell::default();
        let rows = || [["b", "10"], ["A", "9"], ["c", ""]].map(|r| r.map(String::from).to_vec()).to_vec();
        let mut first = |sort| {
            shell.detail_table.sort = sort;
            shell.detail_rows(&[], |_, _| rows()).iter().map(|r| r[0].clone()).collect::<String>()
        };
        assert_eq!(first(None), "bAc");
        assert_eq!(first(Some((0, true))), "Abc");
        assert_eq!(first(Some((1, true))), "cAb", "nothing, then numbers by value");
        assert_eq!(first(Some((1, false))), "bAc");
        shell.detail_context((DetailTab::Cookies, Vec::new()));
        shell.detail_context((DetailTab::ChromeConsoleLog, Vec::new()));
        assert_eq!(shell.detail_table.sort, None, "another tab starts unsorted");
    }
}
