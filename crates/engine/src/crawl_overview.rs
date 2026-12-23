//! The Crawl Overview report: when and what was crawled, how many URLs are in every tab and filter,
//! at each depth and in each range of response times, and the pages with the most inlinks. The Custom
//! Crawl Overview has the numbers chosen among them in one row, so that the rows of several crawls line up.

use crawlcraft_core::{Analysis, FilterId, PageRecord, TabId, Thresholds};

use crate::export::overview;
use crate::issues::{self, IssueKind};
use crate::multi::tab_of;
use crate::overview::FilterCounts;
use crate::segments::DEPTHS;
use crate::session::{CrawlMode, Session};
use crate::sheet::{self, Dest};
use crate::site_structure::{self, ResponseTimes, Sheet};

/// How many pages the inlinks section lists.
const MOST_LINKED: usize = 20;

/// What was crawled, and when.
const ABOUT: [&str; 8] = ["Site Crawled", "Start Date", "Start Time", "Last Modified Date", "Last Modified Time", "Elapsed", "Report Date", "Report Time"];
/// Counts of the URLs found, and of those in the results.
pub(crate) const FOUND: [&str; 4] =
    ["Total URLs Encountered", "Total URLs Crawled", "Total Internal Blocked by robots.txt", "Total External Blocked by robots.txt"];
pub(crate) const SHOWN: [&str; 5] =
    ["URLs Displayed", "Total Internal URLs", "Total External URLs", "Total Internal Indexable URLs", "Total Internal Non-Indexable URLs"];

pub(crate) fn found(c: &FilterCounts, encountered: usize) -> [usize; 4] {
    [encountered, c.crawled, c.blocked_internal, c.blocked_external]
}

pub(crate) fn shown(c: &FilterCounts) -> [usize; 5] {
    [c.total, c.internal, c.external, c.internal_indexable, c.internal_non_indexable]
}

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
    let mut out = vec![row(["Summary", "URLs", "% of Total", "Total URLs", "Total URLs Description"])];
    out.extend(FOUND.iter().zip(found(c, encountered)).map(|(name, n)| share(name, n, encountered, "URLs Encountered")));
    out.push(Vec::new());
    out.extend(SHOWN.iter().zip(shown(c)).map(|(name, n)| share(name, n, c.total, "URLs Displayed")));
    let mut tab = None;
    for l in overview(c, a, th) {
        if tab != Some(l.tab) {
            out.extend([Vec::new(), row([l.tab.title()])]);
            tab = Some(l.tab);
        }
        out.push(share(&l.label, l.urls, c.get(l.tab, FilterId::All), &format!("URLs in {}", l.tab.title())));
    }
    out
}

/// How many pages are at each depth.
fn depths(records: &[PageRecord], a: &Analysis) -> [usize; DEPTHS.len()] {
    site_structure::depths(records, a).map(|answers| answers[0])
}

/// The pages with the most inlinks, and how many each has.
fn most_linked(records: &[PageRecord], a: &Analysis) -> Vec<(String, usize)> {
    let mut linked: Vec<(&str, usize)> = records
        .iter()
        .filter(|r| r.internal && r.is_html() && r.status_code / 100 == 2 && a.picked(r))
        .map(|r| (r.address.as_str(), a.inlinks_of(&r.address).1 as usize))
        .filter(|(_, n)| *n > 0)
        .collect();
    linked.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    linked.into_iter().take(MOST_LINKED).map(|(url, n)| (url.to_string(), n)).collect()
}

/// Pages by depth, the pages with the most inlinks and the response times.
fn pages(records: &[PageRecord], a: &Analysis) -> Rows {
    const OF: &str = "Internal HTML pages with a 2xx response";
    let depths = depths(records, a);
    let pages = depths.iter().sum();
    let mut out = vec![row(["Depth (Clicks from Start URL)"])];
    out.extend(DEPTHS.iter().zip(depths).map(|(d, n)| share(d, n, pages, OF)));

    out.extend([Vec::new(), vec![format!("Inlinks (Top {MOST_LINKED} URLs)")]]);
    out.extend(most_linked(records, a).iter().map(|(url, n)| share(url, *n, pages, OF)));

    let times = Sheet::ResponseTimes.table(records, a);
    out.extend([Vec::new(), times.headers]);
    out.extend(times.rows);
    out
}

/// A number, date or name the Custom Crawl Overview can have as a column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Column {
    /// By their places among [`ABOUT`], [`FOUND`] and [`SHOWN`].
    About(usize),
    Found(usize),
    Shown(usize),
    /// How many URLs a tab's filter has.
    Filter(TabId, FilterId),
    /// How many pages are this deep.
    Depth(usize),
    /// The page this far down the list of those with the most inlinks, and its number of them.
    Linked(usize),
    Inlinks(usize),
    /// How many URLs answered within this second.
    Time(usize),
    /// How many kinds of issues were found: all, or the issues, warnings or opportunities.
    Issues(Option<IssueKind>),
}

impl Column {
    /// Those that aren't a tab's filter, under the headings a list of them has.
    pub fn groups() -> Vec<(&'static str, Vec<Column>)> {
        let kinds = [None, Some(IssueKind::Issue), Some(IssueKind::Warning), Some(IssueKind::Opportunity)];
        vec![
            ("Crawl", (0..ABOUT.len()).map(Column::About).collect()),
            ("URLs", (0..FOUND.len()).map(Column::Found).chain((0..SHOWN.len()).map(Column::Shown)).collect()),
            ("Crawl Depth", (0..DEPTHS.len()).map(Column::Depth).collect()),
            ("Inlinks", (0..MOST_LINKED).flat_map(|i| [Column::Linked(i), Column::Inlinks(i)]).collect()),
            ("Response Times", (0..=LAST_SECOND).map(Column::Time).collect()),
            ("Issues", kinds.map(Column::Issues).to_vec()),
        ]
    }

    /// Its name in English, with what goes in the places of `{0}` and `{1}`; `None` for a tab's filter.
    pub fn name(self) -> Option<(&'static str, Vec<String>)> {
        let plain = |names: &[&'static str], i: usize| names.get(i).map(|name| (*name, Vec::new()));
        match self {
            Column::About(i) => plain(&ABOUT, i),
            Column::Found(i) => plain(&FOUND, i),
            Column::Shown(i) => plain(&SHOWN, i),
            Column::Filter(..) => None,
            Column::Depth(i) => DEPTHS.get(i).map(|depth| ("Depth {0}", vec![depth.to_string()])),
            Column::Linked(i) => Some(("Top Inlinks {0} URL", vec![(i + 1).to_string()])),
            Column::Inlinks(i) => Some(("Top Inlinks {0} Number of Inlinks", vec![(i + 1).to_string()])),
            Column::Time(LAST_SECOND) => Some(("Response Times {0}s or more", vec![LAST_SECOND.to_string()])),
            Column::Time(i) => Some(("Response Times {0}s to {1}s", vec![i.to_string(), (i + 1).to_string()])),
            Column::Issues(None) => Some(("Issues Total", Vec::new())),
            Column::Issues(Some(IssueKind::Issue)) => Some(("Issues", Vec::new())),
            Column::Issues(Some(IssueKind::Warning)) => Some(("Warnings", Vec::new())),
            Column::Issues(Some(IssueKind::Opportunity)) => Some(("Opportunities", Vec::new())),
        }
    }

    /// What it is called at the top of the table.
    fn heading(self, a: &Analysis, th: &Thresholds) -> String {
        if let Column::Filter(tab, filter) = self {
            return format!("{}:{}", tab.title(), filter.label_in(tab, th, a));
        }
        let (name, values) = self.name().unwrap_or_default();
        values.iter().enumerate().fold(name.to_string(), |text, (i, v)| text.replace(&format!("{{{i}}}"), v))
    }

    /// What it is kept by: its name in lower case with `_` between the words, or a tab's filter as
    /// [`crate::multi::tab_id`] writes it.
    pub fn id(self, a: &Analysis, th: &Thresholds) -> String {
        match self {
            Column::Filter(tab, filter) => crate::multi::tab_id(tab, filter),
            _ => crate::bulk::slug(&self.heading(a, th)),
        }
    }

    /// The one that `id` names, if this version and crawl have it.
    pub fn from_id(id: &str, a: &Analysis, th: &Thresholds) -> Option<Column> {
        let fixed = Column::groups().into_iter().flat_map(|(_, columns)| columns).find(|c| c.id(a, th) == id.trim());
        fixed.or_else(|| tab_of(id, a, th).map(|(tab, filter)| Column::Filter(tab, filter)))
    }
}

/// Where the last range of response times starts, which has no end.
const LAST_SECOND: usize = 10;

impl Session {
    /// What [`ABOUT`] names.
    fn about(&self) -> [String; 8] {
        let now = chrono::Local::now().format(crate::session::STARTED_AT).to_string();
        let (start, mode, started, modified) = {
            let s = self.lock();
            (s.start.clone(), s.mode, s.started_at.clone().unwrap_or_default(), s.modified_at.clone().unwrap_or_default())
        };
        let start = start.filter(|_| mode != CrawlMode::List).map_or_else(|| mode.label().to_string(), String::from);
        let [started, modified, now] = [&started, &modified, &now].map(|at| at.split_once(' ').unwrap_or_default());
        let elapsed = clock(self.progress().elapsed_secs);
        [&start, started.0, started.1, modified.0, modified.1, &elapsed, now.0, now.1].map(String::from)
    }

    /// Writes the Custom Crawl Overview: `columns`, in that order, over one row.
    pub(crate) fn write_custom_overview(&mut self, columns: &[Column], to: Dest<'_>) -> Result<usize, String> {
        let config = self.config();
        let (c, a, about) = (self.filter_counts(), self.analysis(), self.about());
        let (found, shown) = (found(&c, self.progress().total), shown(&c));
        let (depths, linked, times) = self.with_data(|d| (depths(&d.records, &a), most_linked(&d.records, &a), ResponseTimes::of(&d.records, &a).urls));
        let issues = issues::list(&c, &config);
        let nth = |counts: &[usize], i: usize| counts.get(i).map(usize::to_string).unwrap_or_default();
        let value = |column: &Column| match *column {
            Column::About(i) => about.get(i).cloned().unwrap_or_default(),
            Column::Found(i) => nth(&found, i),
            Column::Shown(i) => nth(&shown, i),
            Column::Filter(tab, filter) => c.get(tab, filter).to_string(),
            Column::Depth(i) => nth(&depths, i),
            Column::Linked(i) => linked.get(i).map(|(url, _)| url.clone()).unwrap_or_default(),
            Column::Inlinks(i) => linked.get(i).map(|(_, n)| n.to_string()).unwrap_or_default(),
            Column::Time(i) => nth(&times, i),
            Column::Issues(kind) => issues.iter().filter(|i| kind.is_none_or(|k| i.kind == k)).count().to_string(),
        };
        let headings: Vec<String> = columns.iter().map(|column| column.heading(&a, &config.thresholds)).collect();
        let cells: Vec<String> = columns.iter().map(value).collect();
        sheet::write(to, &headings, [cells].iter()).map(|_| 1).map_err(|e| format!("Couldn't write {}: {e}", to.path.display()))
    }

    /// Writes the Crawl Overview report; returns how many rows it has.
    pub(crate) fn write_crawl_overview(&mut self, to: Dest<'_>) -> Result<usize, String> {
        let th = self.config().thresholds;
        let (c, a, encountered) = (self.filter_counts(), self.analysis(), self.progress().total);
        let mut rows: Rows = ABOUT.iter().zip(self.about()).map(|(name, value)| vec![name.to_string(), value]).collect();
        rows.push(Vec::new());
        rows.extend(counts(&c, encountered, &a, &th));
        rows.push(Vec::new());
        rows.extend(self.with_data(|d| pages(&d.records, &a)));
        // The empty rows that part its blocks aren't counted.
        let n = rows.iter().filter(|r| !r.is_empty()).count();
        sheet::write::<&str, _>(to, &[], rows.iter()).map(|_| n).map_err(|e| format!("Couldn't write {}: {e}", to.path.display()))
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
