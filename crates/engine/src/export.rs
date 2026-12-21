//! The rows of a tab and filter as the table shows them, to look at or to write to a file.

use crawlcraft_core::tabs::matches;
use crawlcraft_core::{Analysis, Column, FilterId, PageRecord, TabId, Thresholds};

use crate::overview::FilterCounts;
use crate::session::CrawlData;
use crate::sheet::{self, Dest};

/// The columns' headings, as the table shows them.
pub fn headers(columns: &[Column], a: &Analysis) -> Vec<String> {
    columns.iter().map(|c| c.header_in(a)).collect()
}

/// One record's cells under `columns`, as the table shows them.
pub fn cells(r: &PageRecord, columns: &[Column], a: &Analysis) -> Vec<String> {
    columns.iter().map(|c| c.value(r, a)).collect()
}

/// The records `tab`/`filter` shows, in crawl order.
pub fn shown<'a>(data: &'a CrawlData, a: &'a Analysis, th: &'a Thresholds, tab: TabId, filter: FilterId) -> impl Iterator<Item = &'a PageRecord> {
    data.records.iter().filter(move |r| matches(tab, filter, r, a, th))
}

/// Writes the rows of `tab`/`filter` and returns how many were written.
pub(crate) fn tab_rows(data: &CrawlData, a: &Analysis, th: &Thresholds, tab: TabId, filter: FilterId, to: Dest<'_>) -> std::io::Result<usize> {
    let columns = tab.columns_in(filter, a);
    sheet::write(to, &headers(&columns, a), shown(data, a, th, tab, filter).map(|r| cells(r, &columns, a)))
}

/// Writes the rows of the given URLs, in that order, under `columns`; returns how many were
/// written. A URL that isn't in the crawl is left out.
pub(crate) fn url_rows(data: &CrawlData, a: &Analysis, columns: &[Column], urls: &[String], to: Dest<'_>) -> std::io::Result<usize> {
    sheet::write(to, &headers(columns, a), urls.iter().filter_map(|u| data.get(u)).map(|r| cells(r, columns, a)))
}

/// List mode: writes the uploaded URLs in upload order with the Internal tab's columns. A URL not
/// crawled (yet) gets its address and empty cells, so the file lines up with the list; one the
/// Respect switches left out of the results still gets its row.
pub(crate) fn list_rows(data: &CrawlData, a: &Analysis, to: Dest<'_>) -> std::io::Result<usize> {
    let columns = TabId::Internal.columns_in(FilterId::All, a);
    let row = |url: &String| match data.crawled(url) {
        Some(r) => cells(r, &columns, a),
        None => {
            let mut row = vec![String::new(); columns.len()];
            if let Some(c) = row.first_mut() {
                c.clone_from(url);
            }
            row
        }
    };
    sheet::write(to, &headers(&columns, a), data.list_order.iter().map(row))
}

/// One line of the crawl overview: a tab's filter, its label and how many URLs it shows.
pub struct OverviewLine {
    pub tab: TabId,
    pub filter: FilterId,
    pub label: String,
    pub urls: usize,
    /// Share of the tab's URLs, in percent.
    pub percent: f64,
}

/// Every supported tab's filters with their counts, as the Overview panel lists them.
pub fn overview(counts: &FilterCounts, a: &Analysis, th: &Thresholds) -> Vec<OverviewLine> {
    let mut out = Vec::new();
    for tab in TabId::ALL.into_iter().filter(|t| t.supported()) {
        let all = counts.get(tab, FilterId::All);
        for filter in tab.filters_in(a) {
            let urls = counts.get(tab, filter);
            let percent = if all == 0 { 0.0 } else { urls as f64 * 100.0 / all as f64 };
            out.push(OverviewLine { tab, filter, label: filter.label_in(tab, th, a), urls, percent });
        }
    }
    out
}
