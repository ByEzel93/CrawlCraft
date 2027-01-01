//! Google Search Console: which sites an account has, and how their pages did in Google's results.

use std::sync::Mutex;
use std::time::Duration;

use crawlcraft_core::CrawlConfig;
use crawlcraft_core::config::GoogleService;
use crawlcraft_core::google::{Matching, Period};
use crawlcraft_core::json::Field;
use crawlcraft_core::search_console::{PAGE_ROWS, SearchConsoleConfig, SearchNumbers, read};
use crawlcraft_core::url_inspection::DOMAIN;
use serde_json::Value;

use crate::google::{self, Account};
use crate::oauth::Trouble;
use crate::requests::{Api, Progress, Queue, Verdict};
use crate::session::{Session, Shared};
use crate::site_numbers::{self, SiteApi};

pub const NO_PROPERTY: &str = "No Search Console property is chosen";

pub(crate) const SERVICE: &str = "searchconsole.googleapis.com";

/// Why Search Console can't be asked; none when it can.
pub fn not_ready(config: &CrawlConfig) -> Option<String> {
    if !google::signed_in(config, GoogleService::SearchConsole) {
        return Some(google::not_signed_in(GoogleService::SearchConsole).into());
    }
    config.search_console.property.is_empty().then(|| NO_PROPERTY.into())
}

/// The sites the signed-in person has shown to be theirs. Blocks until Google answers.
pub fn properties(config: &CrawlConfig) -> Result<Vec<String>, String> {
    let all = sites(&google::account(config, GoogleService::SearchConsole)?).map_err(Trouble::words)?;
    if all.is_empty() { Err("This Google account has no verified Search Console properties".into()) } else { Ok(all) }
}

pub(crate) fn sites(account: &Account) -> Result<Vec<String>, Trouble> {
    let answer = account.ask(SERVICE, "webmasters/v3/sites", None)?;
    let own = |v: &&Value| v.field("permissionLevel").as_str() != Some("siteUnverifiedUser");
    let mut all: Vec<String> =
        answer.field("siteEntry").as_array().into_iter().flatten().filter(own).filter_map(|v| v.field("siteUrl").as_str().map(Into::into)).collect();
    all.sort();
    Ok(all)
}

/// Finds a property by its address or its domain, as `--search-console` takes it.
pub fn find(config: &CrawlConfig, wanted: &str) -> Result<String, String> {
    let all = properties(config)?;
    let names = [wanted.to_string(), format!("{wanted}/"), format!("{DOMAIN}{wanted}")];
    names.into_iter().find(|n| all.contains(n)).ok_or_else(|| format!("Search Console property {wanted} not found"))
}

/// Tries a small question, so that what is missing shows before a crawl. Blocks until Google answers.
pub fn check(config: &CrawlConfig) -> Result<(), String> {
    let asker = Asker::new(config);
    let account = asker.account.as_ref().map_err(Clone::clone)?;
    query(account, &asker.config, &asker.config.body(asker.days()?, None, 0, 1)).map(|_| ()).map_err(Trouble::words)
}

pub(crate) fn query(account: &Account, c: &SearchConsoleConfig, body: &Value) -> Result<Value, Trouble> {
    let site: String = url::form_urlencoded::byte_serialize(c.property.as_bytes()).collect();
    account.ask(SERVICE, &format!("webmasters/v3/sites/{site}/searchAnalytics/query"), Some(body))
}

/// Some rows of the site, or the one of a page.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Part {
    only: Option<String>,
    from: u32,
    rows: u32,
}

struct Asker {
    config: SearchConsoleConfig,
    crawling: bool,
    account: Result<Account, String>,
}

impl Asker {
    fn new(config: &CrawlConfig) -> Asker {
        let account = not_ready(config).map_or_else(|| google::account(config, GoogleService::SearchConsole), Err);
        Asker { config: config.search_console.clone(), crawling: false, account }
    }
}

impl SiteApi for Asker {
    type Numbers = SearchNumbers;
    const NO_PAGES: &str = "There are no crawled pages to ask Search Console about";

    fn questions(&self, only: Option<&String>) -> Vec<Part> {
        let rows = self.config.matching.next_rows(0, u32::MAX, PAGE_ROWS).unwrap_or_default();
        vec![Part { only: only.cloned(), from: 0, rows }]
    }

    fn matching(&self) -> &Matching {
        &self.config.matching
    }

    fn period(&self) -> &Period {
        &self.config.period
    }

    fn crawling(&self) -> bool {
        self.crawling
    }
}

impl Api for Asker {
    type Job = Part;
    type Answer = (Vec<(String, SearchNumbers)>, u32);
    type Failure = String;

    fn ready(&self) -> Result<(), String> {
        self.account.as_ref().map(|_| ()).map_err(Clone::clone)
    }

    fn queue<'a>(&self, s: &'a mut Shared) -> &'a mut Queue<Part> {
        &mut s.search_console
    }

    fn ask(&self, _: &Mutex<Shared>, part: &Part) -> Verdict<Self::Answer, String> {
        let account = match &self.account {
            Ok(a) => a,
            Err(why) => return Verdict::Halt(why.clone()),
        };
        let days = match self.days() {
            Ok(days) => days,
            Err(why) => return Verdict::Halt(why.into()),
        };
        query(account, &self.config, &self.config.body(days, part.only.as_deref(), part.from, part.rows))
            .map_or_else(Trouble::verdict, |v| Verdict::Done(read(&v)))
    }

    fn keep(&self, s: &mut Shared, part: &Part, answer: Result<Self::Answer, String>) {
        let Ok((rows, came)) = answer else { return };
        self.take(s, rows, part.only.as_deref());
        // It doesn't say how many rows there are: a full answer may have more after it.
        let had = part.from.saturating_add(came);
        if let Some(rows) = self.config.matching.next_rows(had, u32::MAX, PAGE_ROWS).filter(|_| came >= part.rows) {
            s.search_console.add(Part { from: had, rows, ..part.clone() });
        }
    }

    fn words(why: &String) -> String {
        why.clone()
    }

    fn gap(&self) -> Duration {
        Duration::ZERO
    }
}

/// Asks for the whole site's numbers next to a crawl, if its settings say so.
pub(crate) fn join_crawl(shared: &std::sync::Arc<Mutex<Shared>>, config: &CrawlConfig) {
    if config.search_console.enabled {
        site_numbers::join_crawl(shared, Asker { crawling: true, ..Asker::new(config) });
    }
}

impl Session {
    /// How far its numbers and the inspected pages are together.
    pub fn search_console_progress(&self) -> Progress {
        let s = self.lock();
        s.search_console.progress().with(s.inspections.progress())
    }

    /// Asks Search Console about the crawled pages again: those in `urls`, or the whole site. With
    /// URL Inspection on, also about each of them that has no answer yet, or is in `urls`. Returns
    /// how many requests that takes.
    pub fn request_search_console(&mut self, urls: &[String]) -> Result<usize, String> {
        let config = self.config();
        let n = self.request_numbers(Asker::new(&config), urls)?;
        Ok(n + if config.search_console.inspection.enabled { self.request_inspections(urls)? } else { 0 })
    }
}
