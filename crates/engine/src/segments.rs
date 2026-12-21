//! What each segment holds: the Segments side tab's tables and the Segments Overview report.

use crawlcraft_core::tabs::NON_INDEXABLE_REASONS;
use crawlcraft_core::{Analysis, CrawlConfig, Indexability, PageRecord, tabs::holds};

use crawlcraft_core::query::Query;
use crawlcraft_core::segments::{Pick, Segment, basis, beyond_a_page, holds as holds_page};
use crawlcraft_core::urls::parse_start;

use crate::issues::{self, IssueKind, Priority};
use crate::session::Session;

/// Why some rules can't be tried on one page; their names follow.
pub const BEYOND_A_PAGE: &str = "These rules are about more than one page, so only a crawl can test them";

/// Gets one page, with the crawl's own settings, and says whether `segment` holds it. Nothing the page loads or
/// links to is fetched, no service is asked and nothing is saved.
pub fn try_on(config: &CrawlConfig, segment: &Segment, url: &str) -> Result<bool, String> {
    let known = basis(config);
    if segment.groups.is_empty() {
        return Err("The segment has no rules yet".into());
    }
    Query::compile(&segment.groups, &known)?;
    let beyond = beyond_a_page(segment, &known);
    if !beyond.is_empty() {
        return Err(format!("{BEYOND_A_PAGE}: {}", beyond.join(", ")));
    }
    // One line only: a list would be crawled whole.
    let page = parse_start(url).filter(|_| url.trim().lines().count() == 1).ok_or("Enter a valid http(s) URL")?;
    let mut s = Session::new(only_the_page(config));
    s.start_list(page.as_str())?;
    s.wait(|_| {});
    let a = s.analysis();
    let found =
        s.with_data(|d| d.list_order.first().and_then(|u| d.get(u)).map(|r| (holds_page(segment, r, &a, &config.thresholds), r.status_code, r.status.clone())));
    match found {
        None => Err("The page couldn't be read".into()),
        Some((_, 0, why)) => Err(why),
        Some((held, ..)) => held.ok_or_else(|| "The page couldn't be read".into()),
    }
}

/// [`try_on`] on a thread of its own; the answer arrives on the channel.
pub fn try_in_background(config: CrawlConfig, segment: Segment, url: String) -> std::sync::mpsc::Receiver<Result<bool, String>> {
    crate::in_background(move || try_on(&config, &segment, &url))
}

fn only_the_page(config: &CrawlConfig) -> CrawlConfig {
    let mut c = CrawlConfig { segments: Vec::new(), snippets: Vec::new(), include: Vec::new(), exclude: Vec::new(), ..config.clone() };
    for off in [
        &mut c.check_images,
        &mut c.crawl_media,
        &mut c.check_css,
        &mut c.check_javascript,
        &mut c.crawl_swf,
        &mut c.check_external,
        &mut c.crawl_canonicals,
        &mut c.crawl_pagination,
        &mut c.crawl_hreflang,
        &mut c.crawl_amp,
        &mut c.crawl_meta_refresh,
        &mut c.crawl_iframes,
        &mut c.crawl_mobile_alternate,
        &mut c.crawl_sitemaps,
        &mut c.always_follow_redirects,
        &mut c.always_follow_canonicals,
        &mut c.respect_noindex,
        &mut c.respect_canonicals,
        &mut c.respect_next_prev,
        &mut c.green_hosting,
        &mut c.markdown.save,
        &mut c.render.archive,
        &mut c.pagespeed.enabled,
        &mut c.analytics.enabled,
        &mut c.search_console.enabled,
        &mut c.majestic.enabled,
        &mut c.ahrefs.enabled,
        &mut c.moz.enabled,
    ] {
        *off = false;
    }
    c.ai = Default::default();
    c
}

/// What the table counts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum View {
    /// How much of the site it is, and how many kinds of issues it has.
    #[default]
    Overview,
    /// How many of its URLs have issues.
    Issues,
    IndexabilityStatus,
    ResponseCodes,
    CrawlDepth,
}

const ISSUE_COLUMNS: [&str; 6] = ["Issues", "Warnings", "Opportunities", "High", "Medium", "Low"];
pub const RESPONSES: [&str; 6] = ["Success (2xx)", "Redirection (3xx)", "Client Error (4xx)", "Server Error (5xx)", "No Response", "Blocked by robots.txt"];
pub const DEPTHS: [&str; 11] = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10+"];

impl View {
    pub const ALL: [View; 5] = [View::Overview, View::Issues, View::IndexabilityStatus, View::ResponseCodes, View::CrawlDepth];

    /// The id automation and file names use.
    pub fn id(self) -> &'static str {
        match self {
            View::Overview => "overview",
            View::Issues => "issues",
            View::IndexabilityStatus => "indexability_status",
            View::ResponseCodes => "response_codes",
            View::CrawlDepth => "crawl_depth",
        }
    }

    pub fn from_id(id: &str) -> Option<View> {
        View::ALL.into_iter().find(|v| v.id() == id)
    }

    pub fn label(self) -> &'static str {
        match self {
            View::Overview => "Overview",
            View::Issues => "Issues",
            View::IndexabilityStatus => "Indexability Status",
            View::ResponseCodes => "Response Codes",
            View::CrawlDepth => "Crawl Depth",
        }
    }

    /// The columns after the segment's name and its URLs.
    pub fn columns(self) -> Vec<&'static str> {
        match self {
            View::Overview => ["% Segmented", "Indexable", "Non-Indexable"].into_iter().chain(ISSUE_COLUMNS).collect(),
            View::Issues => ISSUE_COLUMNS.to_vec(),
            View::IndexabilityStatus => NON_INDEXABLE_REASONS.to_vec(),
            View::ResponseCodes => RESPONSES.to_vec(),
            View::CrawlDepth => DEPTHS.to_vec(),
        }
    }
}

/// One segment's counts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub name: String,
    /// None for the rows of all internal URLs and of those in no segment.
    pub colour: Option<[u8; 3]>,
    pub urls: usize,
    /// Its share of the internal URLs, 0 to 100.
    pub percent: f64,
    pub indexable: usize,
    pub non_indexable: usize,
    /// Kinds of issues found, and URLs that have one: issues, warnings, opportunities, then high,
    /// medium and low priority.
    pub kinds: [usize; 6],
    pub affected: [usize; 6],
    pub statuses: [usize; NON_INDEXABLE_REASONS.len()],
    pub responses: [usize; 6],
    pub depths: [usize; 11],
}

fn add_one(counts: &mut [usize], i: usize) {
    if let Some(n) = counts.get_mut(i) {
        *n += 1;
    }
}

impl Row {
    /// The counts `view` shows, without the share of the site.
    pub fn counts(&self, view: View) -> Vec<usize> {
        match view {
            View::Overview => [self.indexable, self.non_indexable].into_iter().chain(self.kinds).collect(),
            View::Issues => self.affected.to_vec(),
            View::IndexabilityStatus => self.statuses.to_vec(),
            View::ResponseCodes => self.responses.to_vec(),
            View::CrawlDepth => self.depths.to_vec(),
        }
    }

    /// The row's cells: its name, its URLs and [`View::columns`].
    pub fn cells(&self, view: View) -> Vec<String> {
        let mut v = vec![self.name.clone(), self.urls.to_string()];
        if view == View::Overview {
            v.push(format!("{:.2}", self.percent));
        }
        v.extend(self.counts(view).iter().map(usize::to_string));
        v
    }

    fn add(&mut self, r: &PageRecord, found: &[usize], rules: &[(IssueKind, Priority)]) {
        self.urls += 1;
        match r.indexability {
            Indexability::Indexable => self.indexable += 1,
            Indexability::NonIndexable => self.non_indexable += 1,
            Indexability::Unknown => {}
        }
        for i in reasons(r) {
            add_one(&mut self.statuses, i);
        }
        if let Some(i) = status_bucket(r) {
            add_one(&mut self.responses, i);
        }
        if r.blocked_by_robots || r.robots_disallowed {
            add_one(&mut self.responses, 5);
        }
        add_one(&mut self.depths, depth(r));
        let mut has = [false; 6];
        for (kind, priority) in found.iter().filter_map(|&i| rules.get(i)) {
            for i in slots(*kind, *priority) {
                if let Some(slot) = has.get_mut(i) {
                    *slot = true;
                }
            }
        }
        for (n, _) in self.affected.iter_mut().zip(has).filter(|(_, h)| *h) {
            *n += 1;
        }
    }
}

/// The [`NON_INDEXABLE_REASONS`] of a URL, by position.
pub(crate) fn reasons(r: &PageRecord) -> impl Iterator<Item = usize> + '_ {
    (0..NON_INDEXABLE_REASONS.len()).filter(|&i| NON_INDEXABLE_REASONS.get(i).is_some_and(|reason| r.indexability_status.split(',').any(|s| s == *reason)))
}

/// Where a URL counts among [`RESPONSES`].
pub(crate) fn response(r: &PageRecord) -> Option<usize> {
    if r.blocked_by_robots || r.robots_disallowed { Some(5) } else { status_bucket(r) }
}

/// Where a URL's status counts among [`RESPONSES`], as the Response Codes tab counts it, whether or
/// not robots.txt blocked the URL.
fn status_bucket(r: &PageRecord) -> Option<usize> {
    match r.status_code {
        0 if r.blocked_by_robots => None,
        0 => Some(4),
        200..=299 => Some(0),
        300..=399 => Some(1),
        400..=499 => Some(2),
        500.. => Some(3),
        _ => None,
    }
}

/// Where a URL counts among [`DEPTHS`].
pub(crate) fn depth(r: &PageRecord) -> usize {
    (r.crawl_depth as usize).min(DEPTHS.len() - 1)
}

/// Where an issue counts among [`ISSUE_COLUMNS`].
fn slots(kind: IssueKind, priority: Priority) -> [usize; 2] {
    let kind = match kind {
        IssueKind::Issue => 0,
        IssueKind::Warning => 1,
        IssueKind::Opportunity => 2,
    };
    let priority = match priority {
        Priority::High => 3,
        Priority::Medium => 4,
        Priority::Low => 5,
    };
    [kind, priority]
}

/// A row for all internal URLs, one for those in no segment, then one for each segment; nothing
/// when no segments are set up.
pub fn rows(records: &[PageRecord], a: &Analysis, config: &CrawlConfig) -> Vec<Row> {
    if a.segments.is_empty() {
        return Vec::new();
    }
    let th = &config.thresholds;
    let rules = issues::rules(&config.issue_changes);
    let kinds: Vec<(IssueKind, Priority)> = rules.iter().map(|r| (r.2, r.3)).collect();
    let named = |name: &str| Row { name: name.into(), ..Row::default() };
    let mut rows = vec![named(Pick::ALL_NAME), named(Pick::NONE_NAME)];
    rows.extend(a.segments.iter().map(|s| Row { colour: Some(s.colour), ..named(&s.name) }));
    let mut seen = vec![vec![false; rules.len()]; rows.len()];
    for r in records.iter().filter(|r| r.internal) {
        let found: Vec<usize> = rules.iter().enumerate().filter(|(_, rule)| holds(rule.0, rule.1, r, a, th)).map(|(i, _)| i).collect();
        let of = a.segments_of(&r.address);
        let own = if of.is_empty() { vec![1] } else { of.iter().map(|&i| usize::from(i) + 2).collect() };
        for i in std::iter::once(0).chain(own) {
            if let Some(row) = rows.get_mut(i) {
                row.add(r, &found, &kinds);
            }
            for &f in &found {
                if let Some(cell) = seen.get_mut(i).and_then(|cells| cells.get_mut(f)) {
                    *cell = true;
                }
            }
        }
    }
    let total = rows.first().map_or(0, |row| row.urls);
    for (row, seen) in rows.iter_mut().zip(seen) {
        row.percent = if total == 0 { 0.0 } else { row.urls as f64 * 100.0 / total as f64 };
        for ((kind, priority), _) in kinds.iter().zip(seen).filter(|(_, s)| *s) {
            for i in slots(*kind, *priority) {
                if let Some(n) = row.kinds.get_mut(i) {
                    *n += 1;
                }
            }
        }
    }
    rows
}

/// The table `view` shows, as the report writes it.
pub fn table(records: &[PageRecord], a: &Analysis, config: &CrawlConfig, view: View) -> crate::reports::Table {
    crate::reports::Table {
        headers: ["Segment", "URLs"].into_iter().chain(view.columns()).map(str::to_string).collect(),
        rows: rows(records, a, config).iter().map(|r| r.cells(view)).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crawlcraft_core::query::Rule;
    use crawlcraft_core::segments::Segment;
    use crawlcraft_core::{ContentKind, FilterId, Resp, TabId};

    #[test]
    fn each_segment_counts_its_own_urls_and_issues() {
        let page = |path: &str, title: &str| PageRecord {
            status_code: 200,
            content_type: "text/html".into(),
            titles: vec![title.into()],
            indexability: Indexability::Indexable,
            ..PageRecord::new(format!("https://s/{path}"), true, 1)
        };
        let records = [page("blog/a", ""), page("blog/b", ""), page("about", "A fine title for this page")];
        let blog = Segment { groups: vec![vec![Rule { value: "/blog/".into(), ..Rule::default() }]], ..Segment::new("Blog".into(), 0) };
        let a = Analysis::default().with_segments(&records, &[blog], &CrawlConfig::default().thresholds);
        let rows = rows(&records, &a, &CrawlConfig::default());
        let urls: Vec<usize> = rows.iter().map(|r| r.urls).collect();
        assert_eq!(urls, [3, 1, 2], "all, unsegmented, the blog");
        assert_eq!(rows[2].affected[0], 2, "both blog pages miss a title");
        assert!(rows[2].kinds[0] >= 1 && rows[2].kinds[0] > rows[1].kinds[0]);
        for view in View::ALL {
            let t = table(&records, &a, &CrawlConfig::default(), view);
            assert!(t.rows.iter().all(|r| r.len() == t.headers.len()), "{view:?}");
        }
    }

    #[test]
    fn a_page_blocked_by_robots_counts_by_its_status_as_well() {
        let page = PageRecord { status_code: 200, kind: ContentKind::Html, robots_disallowed: true, ..PageRecord::new("https://s/private".into(), true, 1) };
        let image =
            PageRecord { status_code: 200, kind: ContentKind::Image, robots_disallowed: true, ..PageRecord::new("https://s/img/logo.png".into(), true, 1) };
        let records = [page, image];
        let site = Segment { groups: vec![vec![Rule { value: "/".into(), ..Rule::default() }]], ..Segment::new("Site".into(), 0) };
        let config = CrawlConfig::default();
        let a = Analysis::default().with_segments(&records, &[site], &config.thresholds);
        let rows = rows(&records, &a, &config);
        let on_tab = |k: Resp| records.iter().filter(|r| holds(TabId::ResponseCodes, FilterId::Response(None, k), r, &a, &config.thresholds)).count();
        assert_eq!(rows[0].responses[0], on_tab(Resp::Success), "a disallowed 200 is a success, as on the tab");
        assert_eq!(rows[0].responses[5], on_tab(Resp::Blocked), "and is blocked by robots.txt too");
        assert_eq!(on_tab(Resp::BlockedResource), 1, "only the disallowed image is a blocked resource");
    }
}
