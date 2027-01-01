//! Keywords mode: asks Search Console which words the site was found with, and keeps the answer for the lists.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use chrono::NaiveDate;
use crawlcraft_core::CrawlConfig;
use crawlcraft_core::config::GoogleService;
use crawlcraft_core::keywords::{HEADINGS, Keywords, Limits, List, PAGE_HEADINGS, Row, cells, page_cells, read};
use crawlcraft_core::search_console::PAGE_ROWS;

use crate::google::{self, Account};
use crate::oauth::Trouble;
use crate::search_console::{not_ready, query};
use crate::session::Session;
use crate::sheet::{self, Dest};

const TRIES: u32 = 3;
/// Before a question is asked again; longer each time.
const PAUSE: Duration = Duration::from_secs(1);
const STOPPED: &str = "Stopped";
/// Google gives no words for the results chosen.
pub const NO_WORDS: &str = "Discover and Google News have no keywords. Choose other results in the Search Console settings.";
const NOT_ASKED: &str = "Search Console hasn't been asked about keywords yet";

/// What was asked, and what came of it.
#[derive(Debug, Default)]
struct State {
    found: Option<Arc<Keywords>>,
    asking: bool,
    /// Why there is no newer answer.
    failed: Option<String>,
}

/// The keywords of a session.
#[derive(Debug, Default)]
pub(crate) struct Asking {
    state: Arc<Mutex<State>>,
    /// Of the question under way.
    rows: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
}

impl Asking {
    fn new(state: State) -> Asking {
        Asking { state: Arc::new(Mutex::new(state)), rows: Arc::default(), stop: Arc::default() }
    }
}

impl Drop for Asking {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

/// How far the question is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeywordProgress {
    pub asking: bool,
    /// The rows that came so far.
    pub rows: usize,
    pub failed: Option<String>,
}

/// Why the keywords can't be asked for; none when they can.
pub fn keywords_not_ready(config: &CrawlConfig) -> Option<String> {
    not_ready(config).or_else(|| (!config.search_console.results.searched()).then(|| NO_WORDS.into()))
}

/// Asks for the keywords with the Search Console settings: property, days, device, country, results and query filter.
/// Blocks until all came; `rows` counts them and `stop` ends it.
pub fn ask(config: &CrawlConfig, rows: &AtomicUsize, stop: &AtomicBool) -> Result<Keywords, String> {
    if let Some(why) = keywords_not_ready(config) {
        return Err(why);
    }
    let c = &config.search_console;
    let days = c.period.days(chrono::Local::now().date_naive())?;
    let account = google::account(config, GoogleService::SearchConsole)?;
    let all = |dimensions: &[&str]| every_row(config, &account, dimensions, days, rows, stop);
    let (totals, by_page) = std::thread::scope(|s| {
        let by_page = s.spawn(|| all(&["query", "page"]));
        (all(&["query"]), by_page.join().unwrap_or_else(|_| Err("Internal Error".into())))
    });
    let ((totals, cut), (by_page, pages_cut)) = (totals?, by_page?);
    Ok(Keywords::new(c.property.clone(), days, cut || pages_cut, totals, by_page))
}

/// Every row, up to the settings' limit, and whether that left some out.
fn every_row(
    config: &CrawlConfig,
    account: &Account,
    dimensions: &[&str],
    days: (NaiveDate, NaiveDate),
    count: &AtomicUsize,
    stop: &AtomicBool,
) -> Result<(Vec<Row>, bool), String> {
    let c = &config.search_console;
    let (mut all, mut had) = (Vec::new(), 0);
    while let Some(rows) = c.matching.next_rows(had, u32::MAX, PAGE_ROWS) {
        let body = c.body_by(dimensions, days, None, had, rows);
        let mut tried = 1;
        let answer = loop {
            if stop.load(Ordering::Relaxed) {
                return Err(STOPPED.into());
            }
            match query(account, c, &body) {
                Err(Trouble::Passing(_)) if tried < TRIES => std::thread::sleep(PAUSE * tried),
                answer => break answer.map_err(Trouble::words)?,
            }
            tried += 1;
        };
        let (mut more, came) = read(&answer);
        count.fetch_add(more.len(), Ordering::Relaxed);
        all.append(&mut more);
        // It doesn't say how many rows there are: a full answer may have more after it.
        if came < rows {
            return Ok((all, false));
        }
        had = had.saturating_add(came);
    }
    Ok((all, true))
}

/// Writes a list of keywords, or the pages shown for each of them. Returns how many rows.
pub fn write(k: &Keywords, list: List, limits: &Limits, pages: bool, path: &Path) -> Result<usize, String> {
    let listed = k.list(list, limits);
    let to = Dest::file(path);
    if pages { sheet::write(to, &PAGE_HEADINGS, listed.into_iter().flat_map(page_cells)) } else { sheet::write(to, &HEADINGS, listed.into_iter().map(cells)) }
        .map_err(|e| format!("Couldn't write {}: {e}", path.display()))
}

impl Session {
    /// Asks Search Console for the keywords, next to whatever the crawl does. Those found before stay until new ones came.
    pub fn request_keywords(&mut self) -> Result<(), String> {
        let config = self.config();
        if let Some(why) = keywords_not_ready(&config) {
            return Err(why);
        }
        config.search_console.period.days(chrono::Local::now().date_naive())?;
        if lock(&self.keywords.state).asking {
            return Err("Search Console is still being asked".into());
        }
        let found = lock(&self.keywords.state).found.clone();
        // A stopped question may still wait for its answer: it ends with a state of its own.
        self.keywords = Asking::new(State { found, asking: true, failed: None });
        let (state, rows, stop) = (self.keywords.state.clone(), self.keywords.rows.clone(), self.keywords.stop.clone());
        std::thread::spawn(move || {
            let answer = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| ask(&config, &rows, &stop))).unwrap_or_else(|_| Err("Internal Error".into()));
            let mut s = lock(&state);
            s.asking = false;
            match answer {
                Ok(k) => s.found = Some(Arc::new(k)),
                Err(why) => s.failed = Some(why),
            }
        });
        Ok(())
    }

    /// Stops asking; the keywords found before stay.
    pub fn stop_keywords(&mut self) -> Result<(), String> {
        let found = {
            let s = lock(&self.keywords.state);
            if !s.asking {
                return Err("Search Console isn't being asked about keywords".into());
            }
            s.found.clone()
        };
        self.keywords = Asking::new(State { found, asking: false, failed: Some(STOPPED.into()) });
        Ok(())
    }

    /// The keywords of the last answer.
    pub fn keywords(&self) -> Option<Arc<Keywords>> {
        lock(&self.keywords.state).found.clone()
    }

    /// Shows keywords that were found before, in place of the last answer.
    pub fn show_keywords(&mut self, found: Keywords) {
        self.keywords = Asking::new(State { found: Some(Arc::new(found)), ..State::default() });
    }

    pub fn keyword_progress(&self) -> KeywordProgress {
        let s = lock(&self.keywords.state);
        KeywordProgress { asking: s.asking, rows: self.keywords.rows.load(Ordering::Relaxed), failed: s.failed.clone() }
    }

    pub(crate) fn export_keywords(&self, list: List, limits: &Limits, pages: bool, path: &Path) -> Result<String, String> {
        let n = write(&*self.keywords().ok_or(NOT_ASKED)?, list, limits, pages, path)?;
        Ok(format!("Exported {n} rows to {}", path.display()))
    }
}
