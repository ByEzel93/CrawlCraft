//! Google Analytics 4: which properties an account has, and their numbers for the crawled pages.
//! The numbers of the whole site are asked for at once, as the crawl starts, not page by page.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use crawlcraft_core::CrawlConfig;
use crawlcraft_core::analytics::{AnalyticsConfig, Property, Quota, Report, Request, Visits};
use crawlcraft_core::json::Field;

use crate::google::{Account, SignIn, Trouble};
use crate::requests::{self, Api, Progress, Queue, Verdict};
use crate::session::{Session, Shared, lock};

/// The environment variable that holds a lasting permission, where no window can ask for one.
pub const KEY_VARIABLE: &str = "CRAWLCRAFT_ANALYTICS_TOKEN";
pub const NOT_SIGNED_IN: &str = "Google Analytics isn't signed in";
pub const NO_PROPERTY: &str = "No Google Analytics property is chosen";

const SCOPE: &str = "https://www.googleapis.com/auth/analytics.readonly";
const ADMIN: &str = "analyticsadmin.googleapis.com";
const DATA: &str = "analyticsdata.googleapis.com";
/// The most pages of a list that are read.
const MAX_LISTS: usize = 100;

pub fn sign_in(config: &CrawlConfig) -> Result<SignIn, String> {
    SignIn::new(config, SCOPE)
}

fn permission(config: &CrawlConfig) -> Option<String> {
    requests::key(&config.apis.google.analytics.0, KEY_VARIABLE)
}

pub fn signed_in(config: &CrawlConfig) -> bool {
    permission(config).is_some()
}

/// Why Analytics can't be asked; none when it can.
pub fn not_ready(config: &CrawlConfig) -> Option<String> {
    if !signed_in(config) {
        return Some(NOT_SIGNED_IN.into());
    }
    config.analytics.property.id.is_empty().then(|| NO_PROPERTY.into())
}

fn account(config: &CrawlConfig) -> Result<Account, String> {
    Account::new(config, permission(config).ok_or(NOT_SIGNED_IN)?)
}

/// An Analytics account and its properties, each a name and a title.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Owner {
    pub title: String,
    pub properties: Vec<(String, String)>,
}

/// A website of a property.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stream {
    pub id: String,
    pub title: String,
    pub address: String,
}

/// Reads a list that comes in pages.
fn list<T>(a: &Account, path: &str, key: &str, one: impl Fn(&serde_json::Value) -> Option<T>) -> Result<Vec<T>, String> {
    let (mut all, mut next) = (Vec::new(), String::new());
    for _ in 0..MAX_LISTS {
        let query = url::form_urlencoded::Serializer::new(String::new()).append_pair("pageSize", "200").append_pair("pageToken", &next).finish();
        let answer = a.ask(ADMIN, &format!("v1beta/{path}?{query}"), None).map_err(Trouble::words)?;
        all.extend(answer.field(key).as_array().into_iter().flatten().filter_map(&one));
        next = answer.field("nextPageToken").as_str().unwrap_or_default().to_string();
        if next.is_empty() {
            break;
        }
    }
    Ok(all)
}

fn text(v: &serde_json::Value, key: &str) -> String {
    v.field(key).as_str().unwrap_or_default().to_string()
}

/// What the signed-in person can read. Blocks until Google answers.
pub fn owners(config: &CrawlConfig) -> Result<Vec<Owner>, String> {
    let all = list(&account(config)?, "accountSummaries", "accountSummaries", |v| {
        let properties = v.field("propertySummaries").as_array().into_iter().flatten().map(|p| (text(p, "property"), text(p, "displayName")));
        Some(Owner { title: text(v, "displayName"), properties: properties.collect() })
    })?;
    if all.is_empty() { Err("This Google account has no Google Analytics accounts".into()) } else { Ok(all) }
}

/// The websites of a property. Blocks until Google answers.
pub fn streams(config: &CrawlConfig, property: &str) -> Result<Vec<Stream>, String> {
    // It becomes part of an address, so it must look like one of Google's names.
    let valid = property.strip_prefix("properties/").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    if !valid {
        return Err(NO_PROPERTY.into());
    }
    list(&account(config)?, &format!("{property}/dataStreams"), "dataStreams", |v| {
        // Apps have no pages.
        (v.field("type").as_str() == Some("WEB_DATA_STREAM")).then(|| Stream {
            id: text(v, "name"),
            title: text(v, "displayName"),
            address: text(v.field("webStreamData"), "defaultUri"),
        })
    })
}

/// Finds a property by its number or its title, as `--analytics` takes it.
pub fn find(config: &CrawlConfig, wanted: &str) -> Result<Property, String> {
    let number = wanted.strip_prefix("properties/").unwrap_or(wanted);
    let all = owners(config)?.into_iter().flat_map(|o| o.properties);
    let (id, title) = all
        .into_iter()
        .find(|(id, title)| id.strip_prefix("properties/") == Some(number) || title == wanted)
        .ok_or_else(|| format!("Analytics property {wanted} not found"))?;
    Ok(Property { id, title, ..Property::default() })
}

/// Tries a small question, so that what is missing shows before a crawl. Blocks until Google answers.
pub fn check(config: &CrawlConfig) -> Result<Option<Quota>, String> {
    let c = &config.analytics;
    let days = c.days(chrono::Local::now().date_naive())?;
    let Some(request) = c.requests().into_iter().next() else { return Ok(None) };
    let answer = run(&account(config)?, c, &request.body(c, days, None, 0, 1)).map_err(Trouble::words)?;
    Ok(Report::read(&answer, &request).quota)
}

fn run(account: &Account, c: &AnalyticsConfig, body: &serde_json::Value) -> Result<serde_json::Value, Trouble> {
    account.ask(DATA, &format!("v1beta/{}:runReport", c.property.id), Some(body))
}

/// Some rows of one request.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Part {
    request: Request,
    /// One page, or the whole site.
    only: Option<String>,
    from: u32,
    rows: u32,
}

/// What is asked of Analytics, and the allowance it last said is left.
#[derive(Default)]
pub(crate) struct Asked {
    pub(crate) queue: Queue<Part>,
    quota: Option<Quota>,
}

struct Asker {
    config: CrawlConfig,
    /// The crawl still takes new addresses.
    crawling: bool,
    account: Result<Account, String>,
}

impl Asker {
    fn new(config: &CrawlConfig) -> Asker {
        Asker { config: config.clone(), crawling: false, account: not_ready(config).map_or_else(|| account(config), Err) }
    }

    /// The first rows of every request.
    fn parts(&self, only: Option<&String>) -> Vec<Part> {
        let c = &self.config.analytics;
        let rows = c.next_rows(0, u32::MAX).unwrap_or_default();
        c.requests().into_iter().map(|request| Part { request, only: only.cloned(), from: 0, rows }).collect()
    }
}

impl Api for Asker {
    type Job = Part;
    type Answer = Report;
    type Failure = String;

    fn ready(&self) -> Result<(), String> {
        self.account.as_ref().map(|_| ()).map_err(Clone::clone)
    }

    fn queue<'a>(&self, s: &'a mut Shared) -> &'a mut Queue<Part> {
        &mut s.analytics.queue
    }

    fn ask(&self, _: &Mutex<Shared>, part: &Part) -> Verdict<Report, String> {
        let c = &self.config.analytics;
        let account = match &self.account {
            Ok(a) => a,
            Err(why) => return Verdict::Halt(why.clone()),
        };
        let days = match c.days(chrono::Local::now().date_naive()) {
            Ok(days) => days,
            Err(why) => return Verdict::Halt(why.into()),
        };
        let body = part.request.body(c, days, part.only.as_deref(), part.from, part.rows);
        match run(account, c, &body) {
            Ok(answer) => Verdict::Done(Report::read(&answer, &part.request)),
            Err(Trouble::Passing(why)) => Verdict::Later(why, Duration::ZERO),
            Err(Trouble::Lasting(why)) => Verdict::Halt(why),
            Err(Trouble::Question(why)) => Verdict::Failed(why),
        }
    }

    fn keep(&self, s: &mut Shared, part: &Part, answer: Result<Report, String>) {
        let Ok(report) = answer else { return };
        s.analytics.quota = report.quota.or(s.analytics.quota);
        let had = part.from.saturating_add(report.came);
        // An answer without rows is the last one, whatever number it names.
        let more = self.config.analytics.next_rows(had, report.there).filter(|_| report.came > 0);
        let new = Arc::make_mut(&mut s.data.visits).take(report);
        match &part.only {
            None => s.data.show_visits(),
            // Pages whose address holds this one's came along; only this one was asked about.
            Some(page) => {
                let numbers = s.data.visits.of(page).cloned().map(Box::new);
                s.data.visits_read = true;
                s.data.change(page, |r| r.analytics = numbers);
            }
        }
        if let Some(rows) = more {
            s.analytics.queue.add(Part { from: had, rows, ..part.clone() });
        }
        if self.crawling && self.config.analytics.crawl_new {
            s.crawl_visited(&new);
        }
    }

    fn words(why: &String) -> String {
        why.clone()
    }

    fn gap(&self) -> Duration {
        Duration::ZERO
    }
}

/// Asks for the whole site's numbers next to a crawl, if its settings say so. A crawl that goes on
/// keeps those it has.
pub(crate) fn join_crawl(shared: &Arc<Mutex<Shared>>, config: &CrawlConfig) {
    if config.analytics.enabled && !lock(shared).data.visits_read {
        let asker = Asker { crawling: true, ..Asker::new(config) };
        {
            let mut s = lock(shared);
            s.data.visits = Arc::new(Visits::new(&config.analytics));
            s.analytics.queue.round(asker.parts(None));
        }
        requests::man(shared, asker);
    }
}

impl Session {
    pub fn analytics_progress(&self) -> Progress {
        self.lock().analytics.queue.progress()
    }

    /// What was left of the property's allowance at the last answer.
    pub fn analytics_quota(&self) -> Option<Quota> {
        self.lock().analytics.quota
    }

    /// Asks Google Analytics about the crawled pages again: the one in `urls`, or the whole site.
    /// Returns how many requests that takes.
    pub fn request_analytics(&mut self, urls: &[String]) -> Result<usize, String> {
        let config = self.config();
        let asker = Asker::new(&config);
        asker.ready()?;
        config.analytics.days(chrono::Local::now().date_naive())?;
        let n = {
            let mut s = self.lock();
            if s.data.records.is_empty() {
                return Err("There are no crawled pages to ask Google Analytics about".into());
            }
            s.take_settings()?;
            let parts: Vec<Part> = if urls.is_empty() { asker.parts(None) } else { urls.iter().flat_map(|u| asker.parts(Some(u))).collect() };
            if urls.is_empty() || s.data.visits.is_empty() {
                s.data.visits = Arc::new(Visits::new(&config.analytics));
            } else {
                urls.iter().for_each(|u| Arc::make_mut(&mut s.data.visits).forget(u));
            }
            let n = parts.len();
            s.analytics.queue.round(parts);
            s.reopen();
            n
        };
        requests::man(&self.shared, asker);
        Ok(n)
    }
}
