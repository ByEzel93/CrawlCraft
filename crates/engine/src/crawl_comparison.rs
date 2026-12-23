//! Two crawls of a site next to each other: what each tab's filters show now and showed before,
//! which URLs came into a filter or left it, and what changed on the pages that are in both.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crawlcraft_core::changes::{Check, CompareOptions, Seen, percent, similarity};
use crawlcraft_core::rules::UrlRules;
use crawlcraft_core::tabs::matches;
use crawlcraft_core::{Analysis, CrawlConfig, FilterId, Indexability, PageRecord, TabId, urls};

use crate::reports::Table;
use crate::session::{STARTED_AT, Session};
use crate::sheet::{self, Dest, Format};

/// One of the two crawls, as it was analysed with its own settings.
pub struct Side {
    pub records: Arc<Vec<PageRecord>>,
    pub analysis: Arc<Analysis>,
    pub config: CrawlConfig,
    pub start: Option<String>,
    /// When it started, "YYYY-MM-DD HH:MM:SS".
    pub started: Option<String>,
}

impl Side {
    pub fn of(session: &mut Session) -> Side {
        let (analysis, _) = session.whole();
        Side {
            records: session.with_data(|d| Arc::clone(&d.records)),
            analysis,
            config: session.config(),
            start: session.start_url(),
            // A file can hold any text there: only a time decides which crawl is the later one.
            started: session.started_at().filter(|t| chrono::NaiveDateTime::parse_from_str(t, STARTED_AT).is_ok()),
        }
    }

    fn shows(&self, tab: TabId, filter: Option<FilterId>, r: &PageRecord) -> bool {
        filter.is_some_and(|f| matches(tab, f, r, &self.analysis, &self.config.thresholds))
    }

    fn label(&self, tab: TabId, filter: FilterId) -> String {
        filter.label_in(tab, &self.config.thresholds, &self.analysis)
    }

    fn seen<'a>(&'a self, page: &'a PageRecord) -> Seen<'a> {
        Seen { page, analysis: &self.analysis, config: &self.config }
    }
}

/// How a URL came into a filter or left it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Move {
    /// In both crawls, and only now in the filter.
    Added,
    /// In the filter now, and not in the previous crawl at all.
    New,
    /// In both crawls, and no longer in the filter.
    Removed,
    /// In the filter before, and not in the current crawl at all.
    Missing,
}

impl Move {
    pub const ALL: [Move; 4] = [Move::Added, Move::New, Move::Removed, Move::Missing];

    pub fn label(self) -> &'static str {
        match self {
            Move::Added => "Added",
            Move::New => "New",
            Move::Removed => "Removed",
            Move::Missing => "Missing",
        }
    }
}

/// Which of a filter's URLs a table lists while two crawls are compared.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Shown {
    /// All it shows in the current crawl.
    #[default]
    Current,
    /// All it showed in the previous crawl.
    Previous,
    Moved(Move),
}

impl Shown {
    pub const ALL: [Shown; 6] =
        [Shown::Current, Shown::Previous, Shown::Moved(Move::Added), Shown::Moved(Move::New), Shown::Moved(Move::Removed), Shown::Moved(Move::Missing)];

    pub fn label(self) -> &'static str {
        match self {
            Shown::Current => "Current",
            Shown::Previous => "Previous",
            Shown::Moved(m) => m.label(),
        }
    }

    /// Whether these URLs are shown as the previous crawl saw them.
    pub fn previous(self) -> bool {
        matches!(self, Shown::Previous | Shown::Moved(Move::Removed | Move::Missing))
    }
}

/// A tab's filter in both crawls.
#[derive(Clone, Debug)]
pub struct Line {
    pub tab: TabId,
    pub label: String,
    /// The filter in each crawl: a custom search is found by its name, and one crawl may not have it.
    pub current: Option<FilterId>,
    pub previous: Option<FilterId>,
    /// How many URLs it shows.
    pub now: usize,
    pub before: usize,
    /// How many of each [`Move`], in their order.
    pub moves: [usize; 4],
}

impl Line {
    /// The filter in the previous crawl, or in the current one.
    pub fn filter(&self, previous: bool) -> Option<FilterId> {
        if previous { self.previous } else { self.current }
    }

    /// How many URLs `shown` lists.
    pub fn count(&self, shown: Shown) -> usize {
        match shown {
            Shown::Current => self.now,
            Shown::Previous => self.before,
            Shown::Moved(m) => Move::ALL.iter().zip(self.moves).find(|(o, _)| **o == m).map_or(0, |(_, n)| n),
        }
    }
}

/// A page that changed in something, by its places in the two crawls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Changed {
    pub check: Check,
    pub current: usize,
    pub previous: usize,
}

pub struct Comparison {
    pub current: Side,
    pub previous: Side,
    pub options: CompareOptions,
    /// Where each page of one crawl is in the other.
    before: Vec<Option<usize>>,
    now: Vec<Option<usize>>,
    /// Pages of the previous crawl left out because the mapping gave them the URL of another one.
    pub merged: usize,
    skipped: HashSet<usize>,
    pub lines: Vec<Line>,
    /// The pages looked at for changes, and those that changed.
    pub looked_at: usize,
    pub changed: Vec<Changed>,
}

impl Comparison {
    /// Compares two crawls; a mapping that isn't a valid regex is refused.
    pub fn new(current: Side, previous: Side, options: CompareOptions) -> Result<Comparison, String> {
        let rules = (options.mapping != Default::default())
            .then(|| UrlRules::compile(&CrawlConfig { rewrite: options.mapping.clone(), ..CrawlConfig::default() }))
            .transpose()?;
        let mapped = |address: &str| match (&rules, url::Url::parse(address)) {
            (Some(rules), Ok(u)) => urls::key(&rules.rewrite(&u)),
            _ => address.to_string(),
        };
        let places: HashMap<&str, usize> = current.records.iter().enumerate().map(|(i, r)| (r.address.as_str(), i)).collect();
        let mut before = vec![None; current.records.len()];
        let mut now = Vec::with_capacity(previous.records.len());
        let (mut taken, mut skipped) = (HashSet::new(), HashSet::new());
        for (i, r) in previous.records.iter().enumerate() {
            let address = mapped(&r.address);
            let place = places.get(address.as_str()).copied();
            if rules.is_some() && !taken.insert(address) {
                skipped.insert(i);
                now.push(None);
                continue;
            }
            if let Some(slot) = place.and_then(|p| before.get_mut(p)) {
                *slot = Some(i);
            }
            now.push(place);
        }
        let mut c =
            Comparison { current, previous, options, before, now, merged: skipped.len(), skipped, lines: Vec::new(), looked_at: 0, changed: Vec::new() };
        c.lines = c.count();
        (c.looked_at, c.changed) = c.look_for_changes();
        Ok(c)
    }

    /// Compares the crawls saved in two files. The one that started later is the current one; when
    /// either doesn't say, the first is.
    pub fn open(one: &Path, other: &Path, options: CompareOptions) -> Result<Comparison, String> {
        let [a, b] = both(one, other)?;
        let turned = a.started.as_ref().zip(b.started.as_ref()).is_some_and(|(a, b)| a < b);
        if turned { Comparison::new(b, a, options) } else { Comparison::new(a, b, options) }
    }

    /// Compares the crawls saved in two files, whichever of them started later.
    pub fn in_order(current: &Path, previous: &Path, options: CompareOptions) -> Result<Comparison, String> {
        let [a, b] = both(current, previous)?;
        Comparison::new(a, b, options)
    }

    /// The filters of both crawls. Those a crawl names itself are the same when their names are.
    fn filters(&self) -> Vec<(TabId, String, Option<FilterId>, Option<FilterId>)> {
        let mut out = Vec::new();
        for tab in TabId::ALL.into_iter().filter(|t| t.supported()) {
            let fixed = tab.filters();
            out.extend(fixed.iter().map(|&f| (tab, self.current.label(tab, f), Some(f), Some(f))));
            let own = |side: &Side| -> Vec<(String, FilterId)> {
                tab.filters_in(&side.analysis).into_iter().filter(|f| !fixed.contains(f)).map(|f| (side.label(tab, f), f)).collect()
            };
            let mut before = own(&self.previous);
            for (label, f) in own(&self.current) {
                let at = before.iter().position(|(l, _)| *l == label);
                let old = at.map(|at| before.remove(at).1);
                out.push((tab, label, Some(f), old));
            }
            out.extend(before.into_iter().map(|(label, f)| (tab, label, None, Some(f))));
        }
        out
    }

    /// Calls `found` with every URL `filter` shows or showed: its places, and how it moved if it did.
    fn each(&self, tab: TabId, filter: (Option<FilterId>, Option<FilterId>), mut found: impl FnMut(Option<usize>, Option<usize>, Option<Move>)) {
        for (i, (r, &old)) in self.current.records.iter().zip(&self.before).enumerate() {
            let is = self.current.shows(tab, filter.0, r);
            let was = old.and_then(|o| self.previous.records.get(o)).is_some_and(|r| self.previous.shows(tab, filter.1, r));
            let how = match (is, was) {
                (true, true) => None,
                (true, false) if old.is_none() => Some(Move::New),
                (true, false) => Some(Move::Added),
                (false, true) => Some(Move::Removed),
                (false, false) => continue,
            };
            found(is.then_some(i), old.filter(|_| was), how);
        }
        for (i, (r, new)) in self.previous.records.iter().zip(&self.now).enumerate() {
            if new.is_none() && !self.skipped.contains(&i) && self.previous.shows(tab, filter.1, r) {
                found(None, Some(i), Some(Move::Missing));
            }
        }
    }

    fn count(&self) -> Vec<Line> {
        let line = |(tab, label, current, previous)| {
            let (mut now, mut before, mut moves) = (0, 0, [0; 4]);
            self.each(tab, (current, previous), |is, was, how| {
                now += usize::from(is.is_some());
                before += usize::from(was.is_some());
                if let Some(n) = Move::ALL.iter().position(|m| Some(*m) == how).and_then(|m| moves.get_mut(m)) {
                    *n += 1;
                }
            });
            Line { tab, label, current, previous, now, before, moves }
        };
        self.filters().into_iter().map(line).collect()
    }

    /// The URLs that moved into or out of the filter of `line`: how, and the page as the crawl that
    /// has it in the filter saw it.
    pub fn moved(&self, line: &Line) -> Vec<(Move, &PageRecord)> {
        let mut out = Vec::new();
        self.each(line.tab, (line.current, line.previous), |is, was, how| {
            let page = is.and_then(|i| self.current.records.get(i)).or_else(|| was.and_then(|i| self.previous.records.get(i)));
            out.extend(how.zip(page));
        });
        out
    }

    /// The line of a filter, by its id in the previous crawl or in the current one.
    pub fn line(&self, tab: TabId, filter: FilterId, previous: bool) -> Option<&Line> {
        self.lines.iter().find(|l| l.tab == tab && l.filter(previous) == Some(filter))
    }

    /// Where the URLs that moved so are, in the records of the crawl that shows them.
    pub fn places(&self, line: &Line, how: Move) -> HashSet<usize> {
        let mut out = HashSet::new();
        self.each(line.tab, (line.current, line.previous), |is, was, moved| out.extend(is.or(was).filter(|_| moved == Some(how))));
        out
    }

    /// Whether both crawls can tell what the filter shows: some need Crawl Analysis to have run.
    pub fn known(&self, line: &Line) -> bool {
        let waits = |side: &Side, f: Option<FilterId>| f.is_some_and(|f| side.analysis.waits_for(line.tab, f).is_some());
        !waits(&self.current, line.current) && !waits(&self.previous, line.previous)
    }

    /// The internal HTML pages both crawls have, and what changed on them.
    fn look_for_changes(&self) -> (usize, Vec<Changed>) {
        if self.options.checks.is_empty() {
            return (0, Vec::new());
        }
        let html = |side: &Side, r: &PageRecord| side.shows(TabId::Internal, Some(FilterId::Html), r);
        let (mut looked_at, mut changed) = (0, Vec::new());
        for (i, (new, old)) in self.current.records.iter().zip(&self.before).enumerate() {
            let Some((o, old)) = old.and_then(|o| Some((o, self.previous.records.get(o)?))) else { continue };
            let indexable = [new, old].iter().all(|r| r.indexability == Indexability::Indexable);
            if !html(&self.current, new) || !html(&self.previous, old) || (self.options.ignore_non_indexable && !indexable) {
                continue;
            }
            looked_at += 1;
            let (a, b) = (self.current.seen(new), self.previous.seen(old));
            let found = self.options.checks.iter().filter(|c| c.changed(a, b, self.options.content_change));
            changed.extend(found.map(|&check| Changed { check, current: i, previous: o }));
        }
        changed.sort_by_key(|c| c.check);
        (looked_at, changed)
    }

    /// The chosen checks one of the crawls has nothing kept for, so that they find no change.
    pub fn unknown(&self) -> Vec<Check> {
        self.options.checks.iter().copied().filter(|c| ![&self.current, &self.previous].iter().all(|s| c.known_with(&s.config))).collect()
    }

    /// Writes the comparison's tables to `folder`: every filter's numbers, the URLs that moved, and
    /// what changed on the pages. That one is written with no rows too, so that an earlier
    /// comparison's isn't left beside the others.
    pub fn write(&self, folder: &Path, format: Format) -> Result<Vec<PathBuf>, String> {
        std::fs::create_dir_all(folder).map_err(|e| format!("Couldn't create {}: {e}", folder.display()))?;
        let to = Dest { path: folder, format, book: None, add: None };
        let tables = [("comparison_overview", self.overview()), ("comparison_urls", self.moves()), ("change_detection", self.changes())];
        let mut written = Vec::new();
        for (name, t) in tables {
            let path = to.table(name);
            sheet::write(Dest { path: &path, ..to }, &t.headers, t.rows.iter()).map_err(|e| format!("Couldn't write {}: {e}", path.display()))?;
            written.push(path);
        }
        Ok(written)
    }

    /// Every filter with its URLs now and before; no numbers for one a crawl can't tell.
    pub fn overview(&self) -> Table {
        let mut t = Table::new(&["Tab", "Filter", "Current URLs", "Previous URLs", "Change", "Change %", "Added", "New", "Removed", "Missing"]);
        t.rows = self
            .lines
            .iter()
            .map(|l| {
                let mut row = vec![l.tab.title().to_string(), l.label.clone()];
                if !self.known(l) {
                    row.resize(t.headers.len(), String::new());
                    return row;
                }
                row.extend([l.now.to_string(), l.before.to_string()]);
                row.push(difference(l.now, l.before).to_string());
                row.push(format!("{:.2}", percent(l.now, l.before)));
                row.extend(l.moves.iter().map(ToString::to_string));
                row
            })
            .collect();
        t
    }

    /// Every URL that came into a filter or left it.
    pub fn moves(&self) -> Table {
        let mut t = Table::new(&["Tab", "Filter", "Comparison", "Address"]);
        for l in &self.lines {
            t.rows.extend(self.moved(l).into_iter().map(|(how, r)| vec![l.tab.title().into(), l.label.clone(), how.label().into(), r.address.clone()]));
        }
        t
    }

    /// What changed on which page.
    pub fn changes(&self) -> Table {
        let mut t = Table::new(&["Change Detection", "Address", "Previous Address", "Current", "Previous", "Change", "Change %"]);
        for c in &self.changed {
            let (Some(new), Some(old)) = (self.current.records.get(c.current), self.previous.records.get(c.previous)) else { continue };
            let (a, b) = (self.current.seen(new), self.previous.seen(old));
            let (change, share) = match (c.check, c.check.number(a), c.check.number(b)) {
                (Check::Content, ..) => (String::new(), similarity(new, old).map(|s| format!("{:.2}", 100.0 - s)).unwrap_or_default()),
                (_, Some(a), Some(b)) => {
                    let (a, b) = (a as usize, b as usize);
                    (difference(a, b).to_string(), format!("{:.2}", percent(a, b)))
                }
                _ => Default::default(),
            };
            let cells = [c.check.label().into(), new.address.clone(), old.address.clone(), c.check.value(a), c.check.value(b), change, share];
            t.rows.push(cells.to_vec());
        }
        t
    }
}

/// Opens two saved crawls, which must be two.
pub fn open_two(one: &Path, other: &Path) -> Result<[Session; 2], String> {
    let same = one == other || one.canonicalize().ok().zip(other.canonicalize().ok()).is_some_and(|(a, b)| a == b);
    if same {
        return Err("A crawl can't be compared with itself".into());
    }
    let mut sessions = [Session::default(), Session::default()];
    for (session, path) in sessions.iter_mut().zip([one, other]) {
        session.open_crawl(path)?;
    }
    Ok(sessions)
}

fn both(one: &Path, other: &Path) -> Result<[Side; 2], String> {
    Ok(open_two(one, other)?.map(|mut s| Side::of(&mut s)))
}

/// How many more URLs there are now than before.
pub fn difference(now: usize, before: usize) -> i64 {
    now as i64 - before as i64
}
