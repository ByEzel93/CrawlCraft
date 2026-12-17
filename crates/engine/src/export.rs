//! CSV export of a tab and filter, as the table shows it.

use std::io::Write;
use std::path::Path;

use crawlcraft_core::tabs::matches;
use crawlcraft_core::{Analysis, FilterId, Indexability, TabId, Thresholds};

use crate::issues::Issue;
use crate::overview::FilterCounts;
use crate::session::CrawlData;

pub(crate) fn field(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.to_string() }
}

/// Writes the rows of `tab`/`filter` to `path` and returns how many were written.
pub fn csv(data: &CrawlData, a: &Analysis, th: &Thresholds, tab: TabId, filter: FilterId, path: &Path) -> std::io::Result<usize> {
    let cols = tab.columns_in(a);
    let mut f = std::io::BufWriter::new(std::fs::File::create(path)?);
    writeln!(f, "{}", cols.iter().map(|c| field(&c.header_in(a))).collect::<Vec<_>>().join(","))?;
    let mut n = 0;
    for r in data.records.iter().filter(|r| matches(tab, filter, r, a, th)) {
        writeln!(f, "{}", cols.iter().map(|c| field(&c.value(r, a))).collect::<Vec<_>>().join(","))?;
        n += 1;
    }
    f.flush()?;
    Ok(n)
}

/// Writes the rows of the given URLs, in that order, with `tab`'s columns; returns how many were
/// written. A URL that isn't in the crawl is left out.
pub fn rows_csv(data: &CrawlData, a: &Analysis, tab: TabId, urls: &[String], path: &Path) -> std::io::Result<usize> {
    let cols = tab.columns_in(a);
    let mut f = std::io::BufWriter::new(std::fs::File::create(path)?);
    writeln!(f, "{}", cols.iter().map(|c| field(&c.header_in(a))).collect::<Vec<_>>().join(","))?;
    let mut n = 0;
    for r in urls.iter().filter_map(|u| data.get(u)) {
        writeln!(f, "{}", cols.iter().map(|c| field(&c.value(r, a))).collect::<Vec<_>>().join(","))?;
        n += 1;
    }
    f.flush()?;
    Ok(n)
}

/// List mode: writes the uploaded URLs in upload order with the Internal tab's columns. A URL not
/// crawled (yet) gets its address and empty cells, so the file lines up with the list.
pub fn list_csv(data: &CrawlData, a: &Analysis, path: &Path) -> std::io::Result<usize> {
    let cols = TabId::Internal.columns();
    let mut f = std::io::BufWriter::new(std::fs::File::create(path)?);
    writeln!(f, "{}", cols.iter().map(|c| field(c.header())).collect::<Vec<_>>().join(","))?;
    for url in &data.list_order {
        let line = match data.get(url) {
            Some(r) => cols.iter().map(|c| field(&c.value(r, a))).collect::<Vec<_>>(),
            None => {
                let mut cells = vec![String::new(); cols.len()];
                if let Some(c) = cells.first_mut() {
                    *c = field(url);
                }
                cells
            }
        };
        writeln!(f, "{}", line.join(","))?;
    }
    f.flush()?;
    Ok(data.list_order.len())
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&apos;")
}

/// Writes an XML sitemap of the internal HTML pages that answered 200 and are indexable.
pub fn xml_sitemap(data: &CrawlData, path: &Path) -> std::io::Result<usize> {
    let mut urls: Vec<&str> = data
        .records
        .iter()
        .filter(|r| r.internal && r.is_html() && r.status_code == 200 && r.indexability == Indexability::Indexable && r.sitemap_entries.is_none())
        .map(|r| r.address.as_str())
        .collect();
    urls.sort_unstable();
    urls.dedup();
    let mut f = std::io::BufWriter::new(std::fs::File::create(path)?);
    writeln!(f, r#"<?xml version="1.0" encoding="UTF-8"?>"#)?;
    writeln!(f, r#"<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">"#)?;
    for u in &urls {
        writeln!(f, "  <url>\n    <loc>{}</loc>\n  </url>", xml_escape(u))?;
    }
    writeln!(f, "</urlset>")?;
    f.flush()?;
    Ok(urls.len())
}

/// Writes the Issues list (name, kind, priority, URLs, % of total).
pub fn issues_csv(issues: &[Issue], path: &Path) -> std::io::Result<usize> {
    let mut f = std::io::BufWriter::new(std::fs::File::create(path)?);
    writeln!(f, "Issue Name,Issue Type,Issue Priority,URLs,% of Total")?;
    for i in issues {
        writeln!(f, "{},{},{},{},{:.2}", field(&i.name), i.kind.label(), i.priority.label(), i.urls, i.percent)?;
    }
    f.flush()?;
    Ok(issues.len())
}

/// Writes every tab and filter with its URL count and share of the tab.
pub fn overview_csv(counts: &FilterCounts, a: &Analysis, th: &Thresholds, path: &Path) -> std::io::Result<usize> {
    let mut f = std::io::BufWriter::new(std::fs::File::create(path)?);
    writeln!(f, "Tab,Filter,URLs,% of Total")?;
    writeln!(f, "Summary,Total URLs Encountered,{},", counts.total)?;
    writeln!(f, "Summary,Total Internal URLs,{},", counts.internal)?;
    writeln!(f, "Summary,Total External URLs,{},", counts.external)?;
    writeln!(f, "Summary,Total Internal Indexable URLs,{},", counts.internal_indexable)?;
    writeln!(f, "Summary,Total Internal Non-Indexable URLs,{},", counts.internal_non_indexable)?;
    let mut n = 5;
    for tab in TabId::ALL.into_iter().filter(|t| t.supported()) {
        let all = counts.get(tab, FilterId::All);
        for filter in tab.filters_in(a) {
            let c = counts.get(tab, filter);
            let pct = if all == 0 { 0.0 } else { c as f64 * 100.0 / all as f64 };
            writeln!(f, "{},{},{c},{pct:.2}", field(tab.title()), field(&filter.label_in(tab, th, a)))?;
            n += 1;
        }
    }
    f.flush()?;
    Ok(n)
}
