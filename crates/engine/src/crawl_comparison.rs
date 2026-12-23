//! Two crawls of a site next to each other: what each tab's filters show now and showed before,
//! which URLs came into a filter or left it, and what changed on the pages that are in both.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crawlcraft_core::changes::{Changes, Check, CompareOptions, Crawled, ShownChanges, When, change, percent};
use crawlcraft_core::rules::UrlRules;
use crawlcraft_core::tabs::matches;
use crawlcraft_core::{Analysis, CrawlConfig, FilterId, Indexability, PageRecord, TabId, urls};

use crate::comparison_reports::NUMBERS;
use crate::overview::FilterCounts;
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
    /// How many URLs were found, crawled or not.
    pub encountered: usize,
    pub counts: Arc<FilterCounts>,
}

impl Side {
    pub fn of(session: &mut Session) -> Side {
        let (analysis, _) = session.whole();
        Side {
            records: session.with_data(|d| Arc::clone(&d.records)),
            analysis,
            config: session.config(),
            start: session.start_url(),
            encountered: session.progress().total,
            counts: session.filter_counts(),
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

    fn crawled(&self) -> Crawled {
        Crawled { records: Arc::clone(&self.records), analysis: Arc::clone(&self.analysis), config: self.config.clone() }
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

/// A line's numbers, as the overview shows them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Numbers {
    pub now: usize,
    pub before: usize,
    pub change: i64,
    pub percent: f64,
    /// None for the pages that changed, which are in both crawls.
    pub moves: Option<[usize; 4]>,
}

fn map(rules: Option<&UrlRules>, address: &str) -> String {
    match (rules, url::Url::parse(address)) {
        (Some(rules), Ok(u)) => urls::key(&rules.rewrite(&u)),
        _ => address.to_string(),
    }
}

pub struct Comparison {
    pub current: Side,
    pub previous: Side,
    pub options: CompareOptions,
    /// The mapping's rules, when it changes anything.
    rules: Option<UrlRules>,
    /// Where each page of one crawl is in the other.
    before: Vec<Option<usize>>,
    now: Vec<Option<usize>>,
    /// Pages of the previous crawl left out because the mapping gave them the URL of another one.
    pub merged: usize,
    skipped: HashSet<usize>,
    pub lines: Vec<Line>,
    /// The pages looked at for changes, and what was found.
    pub changes: Arc<Changes>,
}

impl Comparison {
    /// Compares two crawls; a mapping that isn't a valid regex is refused.
    pub fn new(current: Side, previous: Side, options: CompareOptions) -> Result<Comparison, String> {
        let rules = (options.mapping != Default::default())
            .then(|| UrlRules::compile(&CrawlConfig { rewrite: options.mapping.clone(), ..CrawlConfig::default() }))
            .transpose()?;
        let places: HashMap<&str, usize> = current.records.iter().enumerate().map(|(i, r)| (r.address.as_str(), i)).collect();
        let mut before = vec![None; current.records.len()];
        let mut now = Vec::with_capacity(previous.records.len());
        let (mut taken, mut skipped) = (HashSet::new(), HashSet::new());
        for (i, r) in previous.records.iter().enumerate() {
            let address = map(rules.as_ref(), &r.address);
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
        let merged = skipped.len();
        let mut c = Comparison { current, previous, options, rules, before, now, merged, skipped, lines: Vec::new(), changes: Arc::default() };
        c.changes = Arc::new(c.look_for_changes());
        c.lines = c.count();
        Ok(c)
    }

    /// A URL of the previous crawl as the mapping makes it.
    pub fn mapped(&self, address: &str) -> String {
        map(self.rules.as_ref(), address)
    }

    /// The page the other crawl has for the one at `place`, of the previous crawl or of the current one.
    pub fn other(&self, place: usize, previous: bool) -> Option<&PageRecord> {
        let (places, there) = if previous { (&self.now, &self.current) } else { (&self.before, &self.previous) };
        there.records.get((*places.get(place)?)?)
    }

    /// Every URL of either crawl once, by its address in the current one: its places in the current and
    /// in the previous crawl.
    pub fn urls(&self) -> Vec<(String, [Option<usize>; 2])> {
        let here = self.current.records.iter().zip(&self.before).enumerate().map(|(i, (r, old))| (r.address.clone(), [Some(i), *old]));
        let gone = self.previous.records.iter().zip(&self.now).enumerate().filter(|(i, (_, new))| new.is_none() && !self.skipped.contains(i));
        here.chain(gone.map(|(i, (r, _))| (self.mapped(&r.address), [None, Some(i)]))).collect()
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
        let changes = TabId::ChangeDetection;
        out.extend(changes.filters().into_iter().map(|f| (changes, self.current.label(changes, f), Some(f), Some(f))));
        out
    }

    /// Calls `found` with every URL `filter` shows or showed: its places, and how it moved if it did.
    fn each(&self, tab: TabId, filter: (Option<FilterId>, Option<FilterId>), mut found: impl FnMut(Option<usize>, Option<usize>, Option<Move>)) {
        if tab == TabId::ChangeDetection {
            // The pages that changed are in both crawls: none of them moved.
            return;
        }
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
        let line = |(tab, label, current, previous): (TabId, String, Option<FilterId>, Option<FilterId>)| {
            let changed = if tab == TabId::ChangeDetection { current.map_or(0, |f| self.changes.count(f)) } else { 0 };
            let (mut now, mut before, mut moves) = (changed, changed, [0; 4]);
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

    /// A line's numbers, when both crawls can tell what the filter shows.
    pub fn numbers(&self, line: &Line) -> Option<Numbers> {
        let &Line { now, before, moves, .. } = line;
        if !self.known(line) {
            None
        } else if line.tab == TabId::ChangeDetection {
            // The change is how many pages changed, out of all that were looked at.
            let changed = if line.current == Some(FilterId::All) { 0 } else { now };
            let all = self.changes.pairs.len();
            let percent = if all == 0 { 0.0 } else { changed as f64 * 100.0 / all as f64 };
            Some(Numbers { now, before, change: changed as i64, percent, moves: None })
        } else {
            Some(Numbers { now, before, change: difference(now, before), percent: percent(now, before), moves: Some(moves) })
        }
    }

    /// Whether both crawls can tell what the filter shows: some need Crawl Analysis to have run, and a change has to have
    /// been looked for.
    fn known(&self, line: &Line) -> bool {
        match (line.tab, line.current) {
            (TabId::ChangeDetection, Some(FilterId::Changed(c))) => return self.options.checks.contains(&c) && self.not_kept(c).is_none(),
            (TabId::ChangeDetection, _) => return !self.options.checks.is_empty(),
            _ => {}
        }
        let waits = |side: &Side, f: Option<FilterId>| f.is_some_and(|f| side.analysis.waits_for(line.tab, f).is_some());
        !waits(&self.current, line.current) && !waits(&self.previous, line.previous)
    }

    /// The internal HTML pages both crawls have, and what changed on them.
    fn look_for_changes(&self) -> Changes {
        if self.options.checks.is_empty() {
            return Changes::default();
        }
        let html = |side: &Side, r: &PageRecord| side.shows(TabId::Internal, Some(FilterId::Html), r);
        let both = self.current.records.iter().zip(&self.before).enumerate().filter_map(|(i, (new, old))| {
            let (o, old) = old.and_then(|o| Some((o, self.previous.records.get(o)?)))?;
            let indexable = [new, old].iter().all(|r| r.indexability == Indexability::Indexable);
            let looked_at = html(&self.current, new) && html(&self.previous, old) && (indexable || !self.options.ignore_non_indexable);
            looked_at.then_some([i, o])
        });
        Changes::look([self.current.crawled(), self.previous.crawled()], both, &self.options)
    }

    /// What was found, for the tables of one of the two crawls. Nothing when nothing was looked for.
    pub fn shown_changes(&self, when: When) -> Option<ShownChanges> {
        (!self.options.checks.is_empty()).then(|| ShownChanges { changes: Arc::clone(&self.changes), when })
    }

    /// The crawl that has nothing kept for a check, so that it finds no change.
    pub fn not_kept(&self, check: Check) -> Option<When> {
        [(&self.current, When::Current), (&self.previous, When::Previous)].into_iter().find(|(side, _)| !check.known_with(&side.config)).map(|(_, when)| when)
    }

    /// The chosen checks one of the crawls has nothing kept for, so that they find no change.
    pub fn unknown(&self) -> Vec<Check> {
        self.options.checks.iter().copied().filter(|c| self.not_kept(*c).is_some()).collect()
    }

    /// Writes the comparison's tables to `folder`: every filter's numbers, the issues, the URLs that
    /// moved, and what changed on the pages. That one is written with no rows too, so that an earlier
    /// comparison's isn't left beside the others.
    pub fn write(&self, folder: &Path, format: Format) -> Result<Vec<PathBuf>, String> {
        std::fs::create_dir_all(folder).map_err(|e| format!("Couldn't create {}: {e}", folder.display()))?;
        let to = Dest { path: folder, format, book: None, add: None };
        let tables = [
            ("comparison_overview", self.overview()),
            ("comparison_issues", self.issues_report()),
            ("comparison_urls", self.moves()),
            ("change_detection", self.changes()),
        ];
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
        let mut t = Table::new(&["Tab", "Filter"]);
        t.headers.extend(NUMBERS.map(String::from));
        t.rows = self.lines.iter().map(|l| [l.tab.title().to_string(), l.label.clone()].into_iter().chain(self.cells(l)).collect()).collect();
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
        for &check in &self.options.checks {
            for pair in self.changes.pairs.iter().filter(|p| p.changed.contains(&check)) {
                let Some(two) = self.changes.both(pair) else { continue };
                let (changed, share) = change(check, two, pair.similarity);
                let mut row = vec![check.label().to_string()];
                row.extend(two.map(|s| s.page.address.clone()));
                row.extend(two.map(|s| check.value(s)));
                row.push(changed.map(|n| n.to_string()).unwrap_or_default());
                row.push(share.map(|n| format!("{n:.2}")).unwrap_or_default());
                t.rows.push(row);
            }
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
