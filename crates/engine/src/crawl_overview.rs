//! The Crawl Overview report: when and what was crawled, how many URLs are in every tab and filter,
//! at each depth and in each range of response times, and the pages with the most inlinks.

use std::io::Write;
use std::path::Path;

use crawlcraft_core::{Analysis, PageRecord, Thresholds};

use crate::export::{BOM, field, overview};
use crate::overview::FilterCounts;
use crate::session::{CrawlMode, Session, replace_file};
use crate::site_structure::{self, Sheet};

/// How many pages the inlinks section lists.
const MOST_LINKED: usize = 20;

/// The report's rows; an empty one sets two sections apart.
type Rows = Vec<Vec<String>>;

fn row<const N: usize>(cells: [&str; N]) -> Vec<String> {
    cells.map(String::from).to_vec()
}

/// A count, its share of `total`, and what the total stands for.
fn share(name: &str, n: usize, total: usize, of: &str) -> Vec<String> {
    let percent = if total == 0 { 0.0 } else { n as f64 * 100.0 / total as f64 };
    vec![name.into(), n.to_string(), format!("{percent:.2}"), total.to_string(), of.into()]
}

/// The URLs in the results, those found, and every tab's filters.
fn counts(c: &FilterCounts, encountered: usize, a: &Analysis, th: &Thresholds) -> Rows {
    let found = |name, n| share(name, n, encountered, "URLs Encountered");
    let shown = |name, n| share(name, n, c.total, "URLs Displayed");
    let mut out = vec![
        row(["Summary", "URLs", "% of Total", "Total URLs", "Total URLs Description"]),
        found("Total URLs Encountered", encountered),
        found("Total URLs Crawled", c.crawled),
        found("Total Internal Blocked by robots.txt", c.blocked_internal),
        found("Total External Blocked by robots.txt", c.blocked_external),
        Vec::new(),
        shown("URLs Displayed", c.total),
        shown("Total Internal URLs", c.internal),
        shown("Total External URLs", c.external),
        shown("Total Internal Indexable URLs", c.internal_indexable),
        shown("Total Internal Non-Indexable URLs", c.internal_non_indexable),
    ];
    let mut tab = None;
    for l in overview(c, a, th) {
        if tab != Some(l.tab) {
            out.extend([Vec::new(), row([l.tab.title()])]);
            tab = Some(l.tab);
        }
        out.push(share(&l.label, l.urls, c.get(l.tab, crawlcraft_core::FilterId::All), &format!("URLs in {}", l.tab.title())));
    }
    out
}

/// Pages by depth, the pages with the most inlinks and the response times.
fn pages(records: &[PageRecord], a: &Analysis) -> Rows {
    const OF: &str = "Internal HTML pages with a 2xx response";
    let depths = site_structure::depths(records, a).map(|answers| answers[0]);
    let pages = depths.iter().sum();
    let mut out = vec![row(["Depth (Clicks from Start URL)"])];
    out.extend(crate::segments::DEPTHS.iter().zip(depths).map(|(d, n)| share(d, n, pages, OF)));

    out.extend([Vec::new(), vec![format!("Inlinks (Top {MOST_LINKED} URLs)")]]);
    let mut linked: Vec<(&str, usize)> = records
        .iter()
        .filter(|r| r.internal && r.is_html() && r.status_code / 100 == 2 && a.picked(r))
        .map(|r| (r.address.as_str(), a.inlinks_of(&r.address).1 as usize))
        .filter(|(_, n)| *n > 0)
        .collect();
    linked.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    out.extend(linked.iter().take(MOST_LINKED).map(|(url, n)| share(url, *n, pages, OF)));

    let times = Sheet::ResponseTimes.table(records, a);
    out.extend([Vec::new(), times.headers]);
    out.extend(times.rows);
    out
}

impl Session {
    /// Writes the Crawl Overview report; returns how many rows it has.
    pub(crate) fn write_crawl_overview(&mut self, path: &Path) -> Result<usize, String> {
        let th = self.config().thresholds;
        let (c, a, p) = (self.filter_counts(), self.analysis(), self.progress());
        let now = chrono::Local::now().format(crate::session::STARTED_AT).to_string();
        let (start, mode, started, modified) = {
            let s = self.lock();
            (s.start.clone(), s.mode, s.started_at.clone().unwrap_or_default(), s.modified_at.clone().unwrap_or_default())
        };
        let start = start.filter(|_| mode != CrawlMode::List).map_or_else(|| mode.label().to_string(), String::from);
        let mut rows = vec![row(["Site Crawled", &start])];
        for (name, at) in [("Start", &started), ("Last Modified", &modified)] {
            let (date, time) = at.split_once(' ').unwrap_or_default();
            rows.extend([vec![format!("{name} Date"), date.into()], vec![format!("{name} Time"), time.into()]]);
        }
        let (date, time) = now.split_once(' ').unwrap_or_default();
        rows.extend([row(["Elapsed", &clock(p.elapsed_secs)]), row(["Report Date", date]), row(["Report Time", time]), Vec::new()]);
        rows.extend(counts(&c, p.total, &a, &th));
        rows.push(Vec::new());
        rows.extend(self.with_data(|d| pages(&d.records, &a)));
        replace_file(path, |f| {
            f.write_all(BOM)?;
            for r in &rows {
                writeln!(f, "{}", r.iter().map(|c| field(c)).collect::<Vec<_>>().join(","))?;
            }
            Ok(rows.iter().filter(|r| !r.is_empty()).count())
        })
        .map_err(|e| format!("Couldn't write {}: {e}", path.display()))
    }
}

/// A duration as hours, minutes and seconds.
pub fn clock(secs: u64) -> String {
    format!("{:02}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crawlcraft_core::{LinkKind, LinkRecord};

    fn cells<'a>(rows: &'a Rows, name: &str) -> &'a [String] {
        rows.iter().find(|r| r.first().is_some_and(|c| c == name)).map(|r| &r[1..]).expect("the row is there")
    }

    #[test]
    fn a_blocked_url_is_found_but_not_crawled_and_only_pages_have_a_depth() {
        let url = |path: &str| format!("https://a.test/{path}");
        let page =
            |path: &str, depth, status, kind: &str| PageRecord { status_code: status, content_type: kind.into(), ..PageRecord::new(url(path), true, depth) };
        let records = vec![
            page("", 0, 200, "text/html"),
            page("a", 1, 200, "text/html"),
            page("gone", 1, 404, "text/html"),
            page("i.png", 1, 200, "image/png"),
            PageRecord { blocked_by_robots: true, ..page("secret", 1, 0, "") },
        ];
        let link = |from: &str, to: &str| LinkRecord::declared(&url(from), &url(to), LinkKind::Hyperlink);
        let links = [link("", "a"), link("gone", "a"), link("", "gone"), link("a", "")];
        let a = Analysis::compute(&records, &links, &Default::default());
        let th = Thresholds::default();
        let c = FilterCounts::compute(&records, &a, &th);

        let summary = counts(&c, records.len(), &a, &th);
        assert_eq!(cells(&summary, "Total URLs Crawled")[..3], ["4", "80.00", "5"]);
        assert_eq!(cells(&summary, "Total Internal Blocked by robots.txt")[0], "1");

        let pages = pages(&records, &a);
        assert_eq!(cells(&pages, "1")[..3], ["1", "50.00", "2"], "neither the image nor the error counts");
        let from = pages.iter().position(|r| r[..] == ["Inlinks (Top 20 URLs)"]).expect("section");
        let most: Vec<&str> = pages[from + 1..].iter().take_while(|r| !r.is_empty()).map(|r| r[0].as_str()).collect();
        assert_eq!(most, [url("a"), url("")], "most inlinks first, and only pages that answered");
    }
}
