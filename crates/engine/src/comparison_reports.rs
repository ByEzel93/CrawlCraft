//! What a comparison writes to files besides its lists of URLs: the overview of both crawls, laid out
//! as the Crawl Overview report, the issues of both, and the site structure of both.

use crawlcraft_core::changes::percent;

use crate::crawl_comparison::{Comparison, Line, Side, difference};
use crate::crawl_overview::{FOUND, SHOWN, found, shown};
use crate::issues::{self, Issue};
use crate::reports::Table;
use crate::segments::DEPTHS;
use crate::site_structure::{Counts, ResponseTimes, Sheet, depths};
use crawlcraft_core::url_tree::{Line as Folder, Tree};

/// The numbers of a filter in both crawls, and how many URLs moved.
pub const NUMBERS: [&str; 8] = ["Current URLs", "Previous URLs", "Change", "Change %", "Added", "New", "Removed", "Missing"];

/// The headings of a count no URLs moved in or out of: the first of [`NUMBERS`].
pub fn counted_heads() -> &'static [&'static str] {
    NUMBERS.get(..4).unwrap_or_default()
}

/// A count in both crawls, which no URLs moved in or out of.
fn counted(name: &str, now: usize, before: usize) -> Vec<String> {
    vec![name.into(), now.to_string(), before.to_string(), difference(now, before).to_string(), format!("{:.2}", percent(now, before))]
}

fn heading(name: &str, numbers: &[&str]) -> Vec<String> {
    std::iter::once(&name).chain(numbers).map(|h| h.to_string()).collect()
}

/// How both crawls are laid out: the tree of their URLs, and those at each depth and in each range of
/// response times.
pub struct Structure {
    /// Every URL of either crawl, by its address in the current one, with its places in both.
    pub urls: Vec<(String, [Option<usize>; 2])>,
    /// A folder's first two counts are its URLs in the current and in the previous crawl; a line's
    /// record is its place in `urls`.
    pub tree: Tree<Counts>,
    pub depths: [[usize; DEPTHS.len()]; 2],
    pub times: [ResponseTimes; 2],
}

/// A line's URLs in the current and in the previous crawl.
pub fn in_both(l: &Folder<Counts>) -> [usize; 2] {
    let [now, before, ..] = l.counts;
    [now as usize, before as usize]
}

/// The order of folders side by side: by the path (0) or one of the four numbers, up or down. Most
/// URLs in the current crawl first when no column is chosen.
pub fn order(sort: Option<(usize, bool)>) -> impl Fn(&Folder<Counts>, &Folder<Counts>) -> std::cmp::Ordering {
    let (col, up) = sort.unwrap_or((1, false));
    move |a, b| {
        let ([an, ab], [bn, bb]) = (in_both(a), in_both(b));
        let o = match col {
            0 => a.label.cmp(&b.label),
            1 => an.cmp(&bn),
            2 => ab.cmp(&bb),
            3 => difference(an, ab).cmp(&difference(bn, bb)),
            _ => percent(an, ab).total_cmp(&percent(bn, bb)),
        };
        if up { o } else { o.reverse() }
    }
}

impl Structure {
    /// One of its tables, for a file: every folder and file of the tree.
    pub fn table(&self, sheet: Sheet) -> Table {
        let (name, rows): (&str, Vec<Vec<String>>) = match sheet {
            Sheet::Tree(_) => {
                let lines = self.tree.lines(&|_, _| true, &order(None));
                let row = |l: &Folder<Counts>| {
                    let [now, before] = in_both(l);
                    counted(&l.key, now, before)
                };
                ("Path", lines.iter().map(row).collect())
            }
            Sheet::CrawlDepth => {
                let [now, before] = self.depths;
                ("Depth (Clicks from Start URL)", DEPTHS.iter().zip(now).zip(before).map(|((name, n), old)| counted(name, n, old)).collect())
            }
            Sheet::ResponseTimes => {
                let [now, before] = self.times.map(|t| t.urls);
                ("Response Time (Seconds)", Sheet::time_ranges().iter().zip(now).zip(before).map(|((name, n), old)| counted(name, n, old)).collect())
            }
        };
        Table { headers: heading(name, counted_heads()), rows }
    }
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

    /// The site structure of both crawls. It goes through every URL of them.
    pub fn structure(&self) -> Structure {
        let sides = [&self.current, &self.previous];
        let internal = |side: &Side, at: Option<usize>| at.and_then(|i| side.records.get(i)).is_some_and(|r| r.internal && side.analysis.picked(r));
        let is_in = |places: &[Option<usize>; 2]| [internal(&self.current, places[0]), internal(&self.previous, places[1])];
        let mut urls = self.urls();
        urls.retain(|(_, places)| is_in(places).contains(&true));
        let tree = Tree::new(urls.iter().enumerate().map(|(i, (url, _))| (i, url.as_str())), |counts: &mut Counts, i| {
            let is_in = urls.get(i).map(|(_, places)| is_in(places)).unwrap_or_default();
            for (n, _) in counts.iter_mut().zip(is_in).filter(|(_, is_in)| *is_in) {
                *n += 1;
            }
        });
        let depths = sides.map(|side| depths(&side.records, &side.analysis).map(|answers| answers.iter().sum()));
        let times = sides.map(|side| ResponseTimes::of(&side.records, &side.analysis));
        Structure { urls, tree, depths, times }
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
        let structure = self.structure();
        for sheet in [Sheet::CrawlDepth, Sheet::ResponseTimes] {
            let table = structure.table(sheet);
            rows.extend([Vec::new(), table.headers]);
            rows.extend(table.rows);
        }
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
