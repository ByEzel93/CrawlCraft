//! How the crawl is laid out: the Site Structure tab's tree and crawl depth, and the Response Times
//! tab.

use crawlcraft_core::extraction::Item;
use crawlcraft_core::url_tree::{Line, Tree};
use crawlcraft_core::{Analysis, Indexability, PageRecord};

use crate::reports::Table;
use crate::segments::{self, DEPTHS, RESPONSES};

/// What the tree counts of each folder, besides its URLs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum View {
    #[default]
    Indexability,
    IndexabilityStatus,
    ResponseCodes,
    CrawlDepth,
}

impl View {
    pub const ALL: [View; 4] = [View::Indexability, View::IndexabilityStatus, View::ResponseCodes, View::CrawlDepth];

    /// The segments' view with the same columns.
    fn shared(self) -> Option<segments::View> {
        match self {
            View::Indexability => None,
            View::IndexabilityStatus => Some(segments::View::IndexabilityStatus),
            View::ResponseCodes => Some(segments::View::ResponseCodes),
            View::CrawlDepth => Some(segments::View::CrawlDepth),
        }
    }

    /// The id file names use.
    pub fn id(self) -> &'static str {
        self.shared().map_or("indexability", segments::View::id)
    }

    pub fn label(self) -> &'static str {
        self.shared().map_or("Indexability", segments::View::label)
    }

    /// The columns after the path and its URLs.
    pub fn columns(self) -> Vec<&'static str> {
        self.shared().map_or_else(|| vec!["Indexable", "Non-Indexable"], segments::View::columns)
    }
}

/// A folder's counts in the view's columns, in their order.
pub type Counts = [u32; 11];

/// The crawl's internal URLs by site and folder, with the counts of `view`.
pub fn tree(records: &[PageRecord], a: &Analysis, view: View) -> Tree<Counts> {
    let urls = records.iter().enumerate().filter(|(_, r)| r.internal && a.picked(r)).map(|(i, r)| (i, r.address.as_str()));
    Tree::new(urls, |counts: &mut Counts, i| {
        let Some(r) = records.get(i) else { return };
        let mut hit = |at: usize| {
            if let Some(n) = counts.get_mut(at) {
                *n += 1;
            }
        };
        match view {
            View::Indexability => match r.indexability {
                Indexability::Indexable => hit(0),
                Indexability::NonIndexable => hit(1),
                Indexability::Unknown => {}
            },
            View::IndexabilityStatus => segments::reasons(r).for_each(hit),
            View::ResponseCodes => segments::response(r).into_iter().for_each(hit),
            View::CrawlDepth => hit(segments::depth(r)),
        }
    })
}

/// The order of folders side by side: by a column (0 the path, 1 the URLs, then the view's), up or
/// down. Most URLs first when no column is chosen.
pub fn order(sort: Option<(usize, bool)>) -> impl Fn(&Line<Counts>, &Line<Counts>) -> std::cmp::Ordering {
    let (col, up) = sort.unwrap_or((1, false));
    move |a, b| {
        let o = match col {
            0 => a.label.cmp(&b.label),
            1 => a.urls.cmp(&b.urls),
            c => a.counts.get(c - 2).cmp(&b.counts.get(c - 2)),
        };
        if up { o } else { o.reverse() }
    }
}

/// URLs by crawl depth (0 to 9, then 10 and deeper), each split as [`RESPONSES`]. Files that were
/// found are left out, as they're no pages; whatever didn't answer with 2xx may have been one.
pub fn depths(records: &[PageRecord], a: &Analysis) -> [[usize; RESPONSES.len()]; DEPTHS.len()] {
    let mut out = [[0; RESPONSES.len()]; DEPTHS.len()];
    for r in records.iter().filter(|r| r.internal && a.picked(r)) {
        if let Some(i) = segments::response(r)
            && (i != 0 || r.is_html())
            && let Some(n) = out.get_mut(segments::depth(r)).and_then(|row| row.get_mut(i))
        {
            *n += 1;
        }
    }
    out
}

/// Internal URLs by response time, in seconds: 0 to 1, up to 9 to 10, then longer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ResponseTimes {
    pub urls: [usize; 11],
    total_ms: u64,
}

impl ResponseTimes {
    pub fn of(records: &[PageRecord], a: &Analysis) -> ResponseTimes {
        let mut t = ResponseTimes::default();
        for r in records.iter().filter(|r| r.internal && r.status_code > 0 && r.has(Item::ResponseTime) && a.picked(r)) {
            if let Some(n) = t.urls.get_mut(((r.response_time_ms / 1000) as usize).min(10)) {
                *n += 1;
            }
            t.total_ms += r.response_time_ms;
        }
        t
    }

    /// The average in seconds; 0 without any URLs.
    pub fn average(&self) -> f64 {
        let n: usize = self.urls.iter().sum();
        if n == 0 { 0.0 } else { self.total_ms as f64 / n as f64 / 1000.0 }
    }

    /// The ranges' names.
    pub fn ranges() -> [String; 11] {
        std::array::from_fn(|i| if i == 10 { "10+".into() } else { format!("{i}-{}", i + 1) })
    }
}

/// A table these tabs show and export.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sheet {
    /// Every folder and file.
    Tree(View),
    CrawlDepth,
    ResponseTimes,
}

impl Sheet {
    /// The file name it's exported under.
    pub fn id(self) -> String {
        match self {
            Sheet::Tree(v) => format!("site_structure_{}", v.id()),
            Sheet::CrawlDepth => "crawl_depth".into(),
            Sheet::ResponseTimes => "response_times".into(),
        }
    }

    /// The ranges of response times as files name them: spreadsheets read "1-2" as a date.
    pub(crate) fn time_ranges() -> [String; 11] {
        ResponseTimes::ranges().map(|r| r.replace('-', " to "))
    }

    pub fn table(self, records: &[PageRecord], a: &Analysis) -> Table {
        match self {
            Sheet::Tree(view) => {
                let columns = view.columns();
                let lines = tree(records, a, view).lines(&|_, _| true, &order(None));
                let row = |l: &Line<Counts>| {
                    let counts = l.counts.iter().take(columns.len()).map(u32::to_string);
                    [l.key.clone(), l.urls.to_string()].into_iter().chain(counts).collect()
                };
                Table { headers: ["Path", "URLs"].iter().chain(&columns).map(|h| h.to_string()).collect(), rows: lines.iter().map(row).collect() }
            }
            Sheet::CrawlDepth => shares("Depth (Clicks from Start URL)", DEPTHS.iter().zip(depths(records, a).map(|d| d.iter().sum()))),
            Sheet::ResponseTimes => shares("Response Time (Seconds)", Sheet::time_ranges().iter().zip(ResponseTimes::of(records, a).urls)),
        }
    }
}

/// A table of counts and their share of them all.
fn shares<N: ToString>(name: &str, rows: impl Iterator<Item = (N, usize)> + Clone) -> Table {
    let total = rows.clone().map(|r| r.1).sum::<usize>().max(1);
    Table {
        headers: [name, "URLs", "% of Total"].map(String::from).to_vec(),
        rows: rows.map(|(n, urls)| vec![n.to_string(), urls.to_string(), format!("{:.2}", urls as f64 * 100.0 / total as f64)]).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(path: &str, status: u16, kind: &str, depth: u32, ms: u64) -> PageRecord {
        PageRecord {
            status_code: status,
            content_type: kind.into(),
            response_time_ms: ms,
            indexability: if status == 200 { Indexability::Indexable } else { Indexability::NonIndexable },
            ..PageRecord::new(format!("https://s.test/{path}"), true, depth)
        }
    }

    fn site() -> Vec<PageRecord> {
        let mut r = vec![
            record("", 200, "text/html", 0, 500),
            record("blog/a", 200, "text/html", 1, 1500),
            record("blog/b", 404, "text/html", 2, 12_000),
            record("i.png", 200, "image/png", 1, 0),
        ];
        r.push(PageRecord { internal: false, ..record("out", 200, "text/html", 1, 100) });
        r
    }

    #[test]
    fn folders_count_the_urls_under_them() {
        let (r, a) = (site(), Analysis::default());
        let t = Sheet::Tree(View::Indexability).table(&r, &a);
        assert_eq!(t.headers, ["Path", "URLs", "Indexable", "Non-Indexable"]);
        assert_eq!(t.rows[0], ["https://s.test/", "4", "3", "1"]);
        assert_eq!(t.rows[1], ["https://s.test/blog/", "2", "1", "1"], "the folder with most URLs comes first");
        for view in View::ALL {
            let t = Sheet::Tree(view).table(&r, &a);
            assert!(t.rows.iter().all(|row| row.len() == t.headers.len()), "{view:?}");
        }
    }

    #[test]
    fn depth_counts_pages_and_response_times_count_every_url() {
        let (r, a) = (site(), Analysis::default());
        let depth: Vec<usize> = depths(&r, &a).iter().map(|d| d.iter().sum()).collect();
        assert_eq!(depth[..4], [1, 1, 1, 0], "the image is no page");
        let t = ResponseTimes::of(&r, &a);
        assert_eq!((t.urls[0], t.urls[1], t.urls[10]), (2, 1, 1));
        assert!((t.average() - 3.5).abs() < 1e-9);
        assert_eq!(Sheet::ResponseTimes.table(&r, &a).rows[10], ["10+", "1", "25.00"]);
        assert_eq!(Sheet::ResponseTimes.table(&r, &a).rows[0][0], "0 to 1");
    }
}
