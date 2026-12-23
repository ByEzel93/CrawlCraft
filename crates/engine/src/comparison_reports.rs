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

/// An issue in both crawls.
pub struct Compared {
    pub issue: Issue,
    pub found: bool,
    /// The place of its filter among [`Comparison::lines`].
    pub line: Option<usize>,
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

    /// Every issue there is a check for, and whether one of the crawls has it: one switched off in the
    /// crawl that has it doesn't count. Kind and priority are those of the current crawl's settings.
    pub fn issues(&self) -> Vec<Compared> {
        let before = issues::all(&self.previous.counts, &self.previous.config);
        let one = |mut issue: Issue| {
            let was = before.iter().find(|b| (b.tab, b.filter) == (issue.tab, issue.filter));
            let found = [Some(&issue), was].into_iter().flatten().any(|i| i.urls > 0 && !i.disabled);
            issue.disabled = !found && (issue.disabled || was.is_some_and(|w| w.disabled));
            let line = self.lines.iter().position(|l| l.tab == issue.tab && l.current == Some(issue.filter));
            Compared { issue, found, line }
        };
        issues::all(&self.current.counts, &self.current.config).into_iter().map(one).collect()
    }

    /// The issues either crawl has.
    pub fn issues_report(&self) -> Table {
        let mut t = Table::new(&["Issue Name", "Issue Type", "Issue Priority"]);
        t.headers.extend(NUMBERS.iter().chain(&["Description", "How To Fix", "Help URL"]).map(|h| h.to_string()));
        for Compared { issue, line, .. } in self.issues().into_iter().filter(|c| c.found) {
            let mut row = vec![issue.name.clone(), issue.kind.label().into(), issue.priority.label().into()];
            row.extend(line.and_then(|l| self.lines.get(l)).map_or_else(|| vec![String::new(); NUMBERS.len()], |l| self.cells(l)));
            row.extend(issue.help_cells().map(String::from));
            t.rows.push(row);
        }
        t
    }
}
