//! Search Console's URL Inspection, asked about each page as it's crawled. Google allows 2,000
//! requests a day for each property.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use crawlcraft_core::config::GoogleService;
use crawlcraft_core::search_console::SearchConsoleConfig;
use crawlcraft_core::url_inspection::{Inspection, most_specific, related};
use crawlcraft_core::{CrawlConfig, Indexability, PageRecord, TabId};
use serde_json::json;

use crate::google::{self, Account};
use crate::oauth::Trouble;
use crate::requests::{self, Api, Progress, Queue, Verdict};
use crate::search_console::{SERVICE, not_ready, sites};
use crate::session::{Session, Shared, lock};

pub const QUOTA_PAGE: &str = "https://developers.google.com/webmaster-tools/limits#url-inspection";
const OUT_OF_QUOTA: &str = "The URL Inspection API's quota for today is used up";
const PER_MINUTE: u32 = 600;
/// How long to hold off once a minute's requests are used up.
const PAUSE: Duration = Duration::from_secs(60);

/// Pages Google can be asked about: internal HTML pages and PDF files, and those robots.txt blocks.
fn suits(r: &PageRecord, c: &SearchConsoleConfig) -> bool {
    TabId::SearchConsole.includes(r) && !(c.inspection.skip_non_indexable && r.indexability == Indexability::NonIndexable)
}

/// Takes a page the crawl has just finished.
pub(crate) fn offer(s: &mut Shared, r: &PageRecord, config: &CrawlConfig) {
    if s.inspections.every_page && suits(r, &config.search_console) {
        s.inspections.add(r.address.clone());
    }
}

struct Asker {
    config: SearchConsoleConfig,
    account: Result<Account, String>,
    /// The properties to share the requests among, asked for once.
    properties: OnceLock<Vec<String>>,
    /// Those whose allowance is used up.
    spent: Mutex<HashSet<String>>,
}

impl Asker {
    fn new(config: &CrawlConfig) -> Asker {
        let account = not_ready(config).map_or_else(|| google::account(config, GoogleService::SearchConsole), Err);
        Asker { config: config.search_console.clone(), account, properties: OnceLock::new(), spent: Mutex::default() }
    }

    /// The properties that still have an allowance. If the list can't be had, the chosen one alone.
    fn open(&self, account: &Account) -> Vec<String> {
        let chosen = || vec![self.config.property.clone()];
        let all = self.properties.get_or_init(|| {
            if !self.config.inspection.many_properties {
                return chosen();
            }
            sites(account).map(|all| related(&all, &self.config.property)).ok().filter(|all| !all.is_empty()).unwrap_or_else(chosen)
        });
        let spent = self.spent.lock().unwrap_or_else(PoisonError::into_inner);
        all.iter().filter(|p| !spent.contains(*p)).cloned().collect()
    }
}

impl Api for Asker {
    type Job = String;
    type Answer = Box<Inspection>;
    type Failure = String;

    fn ready(&self) -> Result<(), String> {
        self.account.as_ref().map(|_| ()).map_err(Clone::clone)
    }

    fn queue<'a>(&self, s: &'a mut Shared) -> &'a mut Queue<String> {
        &mut s.inspections
    }

    fn ask(&self, _: &Mutex<Shared>, page: &String) -> Verdict<Box<Inspection>, String> {
        let account = match &self.account {
            Ok(a) => a,
            Err(why) => return Verdict::Halt(why.clone()),
        };
        loop {
            let open = self.open(account);
            if open.is_empty() {
                return Verdict::Halt(OUT_OF_QUOTA.into());
            }
            // A page none of them holds goes to the chosen one, which says so.
            let Some(site) = most_specific(&open, page).or_else(|| open.iter().find(|p| **p == self.config.property)) else {
                return Verdict::Failed(OUT_OF_QUOTA.into());
            };
            match account.ask(SERVICE, "v1/urlInspection/index:inspect", Some(&json!({"inspectionUrl": page, "siteUrl": site}))) {
                Ok(answer) => {
                    let read = Inspection::read(&answer, chrono::Utc::now());
                    return read.map_or_else(|| Verdict::Failed("No data in the answer".into()), |i| Verdict::Done(Box::new(i)));
                }
                Err(Trouble::Spent(why)) if why.to_lowercase().contains("minute") => return Verdict::Later(why, PAUSE),
                Err(Trouble::Spent(_)) => {
                    self.spent.lock().unwrap_or_else(PoisonError::into_inner).insert(site.clone());
                }
                Err(other) => return other.verdict(),
            }
        }
    }

    fn keep(&self, s: &mut Shared, page: &String, answer: Result<Box<Inspection>, String>) {
        s.data.change(page, |r| r.inspection = Some(answer.unwrap_or_else(|why| Box::new(Inspection::failed(why)))));
    }

    fn words(why: &String) -> String {
        why.clone()
    }

    fn gap(&self) -> Duration {
        requests::gap(PER_MINUTE)
    }
}

/// Puts threads to work next to a crawl, if its settings say so.
pub(crate) fn join_crawl(shared: &Arc<Mutex<Shared>>, config: &CrawlConfig) {
    let on = config.search_console.enabled && config.search_console.inspection.enabled;
    lock(shared).inspections.every_page = on;
    if on {
        requests::man(shared, Asker::new(config));
    }
}

impl Session {
    pub fn inspection_progress(&self) -> Progress {
        self.lock().inspections.progress()
    }

    /// Asks about crawled pages: those in `urls`, or, when it's empty, every page without an answer
    /// yet. Returns how many.
    pub(crate) fn request_inspections(&mut self, urls: &[String]) -> Result<usize, String> {
        let config = self.config();
        let n = {
            let mut s = self.lock();
            let open = |r: &PageRecord| r.inspection.as_ref().is_none_or(|i| i.failure.is_some());
            let queued: HashSet<&String> = s.inspections.waiting().collect();
            let wanted = |r: &&PageRecord| suits(r, &config.search_console) && if urls.is_empty() { open(r) && !queued.contains(&r.address) } else { true };
            let pages: Vec<String> = if urls.is_empty() {
                s.data.records.iter().filter(wanted).map(|r| r.address.clone()).collect()
            } else {
                urls.iter().filter_map(|u| s.data.get(u)).filter(wanted).map(|r| r.address.clone()).collect()
            };
            if pages.is_empty() {
                return Ok(0);
            }
            s.take_settings()?;
            let n = pages.len();
            s.inspections.round(pages);
            s.reopen();
            n
        };
        requests::man(&self.shared, Asker::new(&config));
        Ok(n)
    }
}
