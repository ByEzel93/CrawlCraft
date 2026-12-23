//! What a comparison writes to files besides its lists of URLs: the overview of both crawls, laid out
//! as the Crawl Overview report, and the issues of both.

use crawlcraft_core::changes::percent;

use crate::crawl_comparison::{Comparison, Line, difference};
use crate::crawl_overview::{FOUND, SHOWN, found, shown};
use crate::issues::{self, Issue};
use crate::reports::Table;
use crate::segments::DEPTHS;
use crate::site_structure::{ResponseTimes, Sheet, depths};

/// The numbers of a filter in both crawls, and how many URLs moved.
pub(crate) const NUMBERS: [&str; 8] = ["Current URLs", "Previous URLs", "Change", "Change %", "Added", "New", "Removed", "Missing"];

/// A count in both crawls, which no URLs moved in or out of.
fn counted(name: &str, now: usize, before: usize) -> Vec<String> {
    vec![name.into(), now.to_string(), before.to_string(), difference(now, before).to_string(), format!("{:.2}", percent(now, before))]
}

fn heading(name: &str, numbers: &[&str]) -> Vec<String> {
    std::iter::once(&name).chain(numbers).map(|h| h.to_string()).collect()
}

impl Comparison {
    /// A filter's cells under [`NUMBERS`]; empty ones for what a crawl can't tell.
    pub(crate) fn cells(&self, line: &Line) -> Vec<String> {
        let mut cells = Vec::with_capacity(NUMBERS.len());
        if let Some(n) = self.numbers(line) {
            cells.extend([n.now.to_string(), n.before.to_string(), n.change.to_string(), format!("{:.2}", n.percent)]);
            cells.extend(n.moves.iter().flatten().map(ToString::to_string));
        }
        cells.resize(NUMBERS.len(), String::new());
        cells
    }

    /// The Crawl Overview Comparison: the totals, every tab's filters, the depths and the response
    /// times of both crawls. An empty row sets two sections apart.
    pub fn overview_report(&self) -> Table {
        let (now, before) = (&self.current, &self.previous);
        let at = chrono::Local::now();
        let mut rows: Vec<Vec<String>> = vec![
            vec!["Site Crawled".into(), now.start.clone().unwrap_or_default()],
            vec!["Date".into(), at.format("%Y-%m-%d").to_string()],
            vec!["Time".into(), at.format("%H:%M:%S").to_string()],
            Vec::new(),
            heading("Summary", &NUMBERS),
        ];
        let totals = FOUND.iter().zip(found(&now.counts, now.encountered)).zip(found(&before.counts, before.encountered));
        rows.extend(totals.map(|((name, n), old)| counted(name, n, old)));
        rows.extend(SHOWN.iter().zip(shown(&now.counts)).zip(shown(&before.counts)).map(|((name, n), old)| counted(name, n, old)));
        let mut tab = None;
        for l in &self.lines {
            if tab != Some(l.tab) {
                rows.extend([Vec::new(), vec![l.tab.title().into()]]);
                tab = Some(l.tab);
            }
            rows.push(std::iter::once(l.label.clone()).chain(self.cells(l)).collect());
        }
        let numbers = NUMBERS.get(..4).unwrap_or_default();
        rows.extend([Vec::new(), heading("Depth (Clicks from Start URL)", numbers)]);
        let [new, old] = [now, before].map(|side| depths(&side.records, &side.analysis).map(|answers| answers.iter().sum::<usize>()));
        rows.extend(DEPTHS.iter().zip(new).zip(old).map(|((depth, n), old)| counted(depth, n, old)));
        rows.extend([Vec::new(), heading("Response Time (Seconds)", numbers)]);
        let [new, old] = [now, before].map(|side| ResponseTimes::of(&side.records, &side.analysis).urls);
        rows.extend(Sheet::time_ranges().iter().zip(new).zip(old).map(|((range, n), old)| counted(range, n, old)));
        Table { headers: Vec::new(), rows }
    }

    /// The issues found in either crawl, without those switched off in the crawl that has them. Their
    /// kind and priority are those of the current crawl's settings.
    pub fn issues_report(&self) -> Table {
        let mut t = Table::new(&["Issue Name", "Issue Type", "Issue Priority"]);
        t.headers.extend(NUMBERS.iter().chain(&["Description", "How To Fix", "Help URL"]).map(|h| h.to_string()));
        let before = issues::all(&self.previous.counts, &self.previous.config);
        let found = |i: &Issue| i.urls > 0 && !i.disabled;
        for issue in issues::all(&self.current.counts, &self.current.config) {
            let was = before.iter().find(|b| (b.tab, b.filter) == (issue.tab, issue.filter));
            if !found(&issue) && !was.is_some_and(found) {
                continue;
            }
            let numbers = self.line(issue.tab, issue.filter, false).map(|l| self.cells(l));
            let mut row = vec![issue.name.clone(), issue.kind.label().into(), issue.priority.label().into()];
            row.extend(numbers.unwrap_or_else(|| {
                let mut cells = counted("", issue.urls, was.map_or(0, |w| w.urls)).split_off(1);
                cells.resize(NUMBERS.len(), String::new());
                cells
            }));
            row.extend(issue.help_cells().map(String::from));
            t.rows.push(row);
        }
        t
    }
}
