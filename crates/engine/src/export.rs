//! CSV export of a tab and filter, as the table shows it.

use std::collections::{BTreeSet, HashMap};
use std::io::Write;
use std::path::Path;

use crawlcraft_core::tabs::matches;
use crawlcraft_core::{Analysis, FilterId, Indexability, LinkKind, PageRecord, TabId, Thresholds};

use crate::issues::Issue;
use crate::overview::FilterCounts;
use crate::session::CrawlData;

pub(crate) fn field(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.to_string() }
}

/// `tab`'s column headers, as the table shows them.
pub fn headers(tab: TabId, a: &Analysis) -> Vec<String> {
    tab.columns_in(a).iter().map(|c| c.header_in(a)).collect()
}

/// One record's cells under `tab`'s columns, as the table shows them.
pub fn cells(r: &PageRecord, tab: TabId, a: &Analysis) -> Vec<String> {
    tab.columns_in(a).iter().map(|c| c.value(r, a)).collect()
}

/// The records `tab`/`filter` shows, in crawl order.
pub fn shown<'a>(data: &'a CrawlData, a: &'a Analysis, th: &'a Thresholds, tab: TabId, filter: FilterId) -> impl Iterator<Item = &'a PageRecord> {
    data.records.iter().filter(move |r| matches(tab, filter, r, a, th))
}

/// Writes `tab`'s headers and then a row for each record to `path`; returns how many rows.
fn write_rows<'a>(tab: TabId, a: &Analysis, records: impl Iterator<Item = &'a PageRecord>, path: &Path) -> std::io::Result<usize> {
    let line = |cells: Vec<String>| cells.iter().map(|c| field(c)).collect::<Vec<_>>().join(",");
    let mut f = std::io::BufWriter::new(std::fs::File::create(path)?);
    writeln!(f, "{}", line(headers(tab, a)))?;
    let mut n = 0;
    for r in records {
        writeln!(f, "{}", line(cells(r, tab, a)))?;
        n += 1;
    }
    f.flush()?;
    Ok(n)
}

/// Writes the rows of `tab`/`filter` to `path` and returns how many were written.
pub fn csv(data: &CrawlData, a: &Analysis, th: &Thresholds, tab: TabId, filter: FilterId, path: &Path) -> std::io::Result<usize> {
    write_rows(tab, a, shown(data, a, th, tab, filter), path)
}

/// Writes the rows of the given URLs, in that order, with `tab`'s columns; returns how many were
/// written. A URL that isn't in the crawl is left out.
pub fn rows_csv(data: &CrawlData, a: &Analysis, tab: TabId, urls: &[String], path: &Path) -> std::io::Result<usize> {
    write_rows(tab, a, urls.iter().filter_map(|u| data.get(u)), path)
}

/// List mode: writes the uploaded URLs in upload order with the Internal tab's columns. A URL not
/// crawled (yet) gets its address and empty cells, so the file lines up with the list; one the
/// Respect switches left out of the results still gets its row.
pub fn list_csv(data: &CrawlData, a: &Analysis, path: &Path) -> std::io::Result<usize> {
    let cols = TabId::Internal.columns();
    let mut f = std::io::BufWriter::new(std::fs::File::create(path)?);
    writeln!(f, "{}", cols.iter().map(|c| field(c.header())).collect::<Vec<_>>().join(","))?;
    for url in &data.list_order {
        let line = match data.crawled(url) {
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

/// The pages an XML sitemap lists: internal HTML that answered 200 and is indexable, by address.
fn sitemap_pages(data: &CrawlData) -> Vec<&str> {
    let mut urls: Vec<&str> = data
        .records
        .iter()
        .filter(|r| r.internal && r.is_html() && r.status_code == 200 && r.indexability == Indexability::Indexable && r.sitemap_entries.is_none())
        .map(|r| r.address.as_str())
        .collect();
    urls.sort_unstable();
    urls.dedup();
    urls
}

/// Writes a `<urlset>` with each page and its images.
fn write_urlset(path: &Path, namespaces: &str, entries: &[(&str, &[&str])]) -> std::io::Result<()> {
    let mut f = std::io::BufWriter::new(std::fs::File::create(path)?);
    writeln!(f, r#"<?xml version="1.0" encoding="UTF-8"?>"#)?;
    writeln!(f, r#"<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9"{namespaces}>"#)?;
    for (page, images) in entries {
        writeln!(f, "  <url>\n    <loc>{}</loc>", xml_escape(page))?;
        for image in *images {
            writeln!(f, "    <image:image>\n      <image:loc>{}</image:loc>\n    </image:image>", xml_escape(image))?;
        }
        writeln!(f, "  </url>")?;
    }
    writeln!(f, "</urlset>")?;
    f.flush()
}

/// Writes an XML sitemap of the internal HTML pages that answered 200 and are indexable; how many.
pub fn xml_sitemap(data: &CrawlData, path: &Path) -> std::io::Result<usize> {
    let entries: Vec<(&str, &[&str])> = sitemap_pages(data).into_iter().map(|u| (u, &[][..])).collect();
    write_urlset(path, "", &entries)?;
    Ok(entries.len())
}

/// Writes an XML sitemap of the images on the same pages, with Google's image extension; how many
/// pages have any. An image on another host counts too. One known to fail, redirect or be blocked
/// by robots.txt is left out; one that wasn't crawled isn't known to, so it's listed.
pub fn images_sitemap(data: &CrawlData, path: &Path) -> std::io::Result<usize> {
    /// The most images one `<url>` may hold; a page with more is listed again with the rest.
    const IMAGES_PER_URL: usize = 1000;
    let mut images: HashMap<&str, BTreeSet<&str>> = HashMap::new();
    for l in data.links.iter().filter(|l| l.kind == LinkKind::Image && (l.to.starts_with("https://") || l.to.starts_with("http://"))) {
        if data.get(&l.to).is_none_or(|r| r.status_code == 200 && r.indexability == Indexability::Indexable) {
            images.entry(&l.from).or_default().insert(&l.to);
        }
    }
    let pages: Vec<(&str, Vec<&str>)> = sitemap_pages(data).into_iter().filter_map(|u| Some((u, images.remove(u)?.into_iter().collect()))).collect();
    let entries: Vec<(&str, &[&str])> = pages.iter().flat_map(|(u, i)| i.chunks(IMAGES_PER_URL).map(|c| (*u, c))).collect();
    write_urlset(path, r#" xmlns:image="http://www.google.com/schemas/sitemap-image/1.1""#, &entries)?;
    Ok(pages.len())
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

/// Writes every tab and filter with its URL count and share of the tab.
pub fn overview_csv(counts: &FilterCounts, a: &Analysis, th: &Thresholds, path: &Path) -> std::io::Result<usize> {
    let mut f = std::io::BufWriter::new(std::fs::File::create(path)?);
    writeln!(f, "Tab,Filter,URLs,% of Total")?;
    writeln!(f, "Summary,Total URLs Encountered,{},", counts.total)?;
    writeln!(f, "Summary,Total Internal URLs,{},", counts.internal)?;
    writeln!(f, "Summary,Total External URLs,{},", counts.external)?;
    writeln!(f, "Summary,Total Internal Indexable URLs,{},", counts.internal_indexable)?;
    writeln!(f, "Summary,Total Internal Non-Indexable URLs,{},", counts.internal_non_indexable)?;
    let lines = overview(counts, a, th);
    for l in &lines {
        writeln!(f, "{},{},{},{:.2}", field(l.tab.title()), field(&l.label), l.urls, l.percent)?;
    }
    f.flush()?;
    Ok(5 + lines.len())
}
