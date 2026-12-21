//! Asking Moz's API about crawled pages, for the Link Metrics tab. What it says of a subdomain or
//! root domain is asked once and shared by its pages.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use crawlcraft_core::json::Field;
use crawlcraft_core::moz::{Account, Ask, Level, Moz, MozConfig};
use crawlcraft_core::{CrawlConfig, PageRecord, TabId};
use serde_json::{Value, json};

use crate::fetch::{self, Fetched};
use crate::requests::{self, Api, Progress, Queue, Verdict};
use crate::session::{Session, Shared, lock};

/// The environment variable that holds the access token when none was entered.
pub const KEY_VARIABLE: &str = "CRAWLCRAFT_MOZ_TOKEN";
pub const NO_KEY: &str = "No Moz access token is set";
const ENDPOINT: &str = "https://api.moz.com/jsonrpc";
const TIMEOUT_SECS: u64 = 120;
const MAX_ANSWER: u64 = 2 * 1024 * 1024;
/// How long to hold off once Moz says too many were sent.
const PAUSE: Duration = Duration::from_secs(60);

/// The rows the account may use, and has.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Units {
    pub used: i64,
    pub limit: i64,
}

/// Takes a page the crawl has just finished.
pub(crate) fn offer(s: &mut Shared, r: &PageRecord) {
    if s.moz.every_page && TabId::LinkMetrics.includes(r) {
        s.moz.add(r.address.clone());
    }
}

/// The token entered in the settings, or the one in [`KEY_VARIABLE`].
pub fn key(config: &CrawlConfig) -> Option<String> {
    requests::key(&config.apis.moz_token.0, KEY_VARIABLE)
}

/// Why the API can't be asked; none when it can.
pub fn not_ready(config: &CrawlConfig) -> Option<String> {
    key(config).is_none().then(|| NO_KEY.into())
}

/// Whether Moz takes the token, and the rows used and allowed. Blocks until it answers.
pub fn check(config: &CrawlConfig) -> Result<Units, String> {
    let asker = Asker::new(config);
    asker.ready()?;
    let answer = asker.call("quota.lookup", json!({"path": "api.limits.data.rows"})).map_err(|v| match v {
        Verdict::Halt(why) | Verdict::Failed(why) | Verdict::Later(why, _) => why,
        Verdict::Done(()) => String::new(),
    })?;
    let quota = answer.get("quota").unwrap_or(&answer);
    let n = |k: &str| {
        let v = quota.field(k);
        v.as_i64().or_else(|| v.as_str().and_then(|s| s.parse().ok())).unwrap_or(0)
    };
    Ok(Units { used: n("used"), limit: n("limit") })
}

struct Asker {
    agent: Result<fetch::Client, String>,
    endpoint: String,
    key: Option<String>,
    settings: MozConfig,
    /// Answers about subdomains and root domains, by request and address.
    shared: Mutex<HashMap<(Ask, String), Value>>,
    sent: AtomicU64,
}

type Failing = Verdict<(), String>;

impl Asker {
    fn new(config: &CrawlConfig) -> Asker {
        // Only how to reach the network is taken from the crawl's settings.
        let own = CrawlConfig { response_timeout_secs: TIMEOUT_SECS, system: config.system.clone(), ..CrawlConfig::default() };
        Asker {
            agent: fetch::agent(&own),
            endpoint: config.apis.moz_endpoint.clone().unwrap_or_else(|| ENDPOINT.into()),
            key: key(config),
            settings: config.moz.clone(),
            shared: Mutex::default(),
            sent: AtomicU64::new(0),
        }
    }

    /// One JSON-RPC call. Its result when Moz did as asked.
    fn call(&self, method: &str, data: Value) -> Result<Value, Failing> {
        let agent = self.agent.as_ref().map_err(|why| Verdict::Halt(why.clone()))?;
        let id = format!("crawlcraft-{}", self.sent.fetch_add(1, Ordering::Relaxed));
        let body = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": {"data": data}});
        let headers = [("x-moz-token".to_string(), self.key.clone().unwrap_or_default()), ("Content-Type".to_string(), "application/json".to_string())];
        let f = fetch::post(agent, &self.endpoint, MAX_ANSWER, &headers, &body.to_string()).map_err(|e| Verdict::Later(e.reason, Duration::ZERO))?;
        verdict(&f)
    }

    /// Moz's metrics for one request of a page, asked or remembered.
    fn metrics(&self, ask: Ask, page: &str) -> Result<Option<Value>, Failing> {
        let (level, scope, method) = match ask {
            Ask::Metrics(level) => (level, "url", "data.site.metrics.fetch"),
            Ask::Brand => (Level::Domain, "domain", "data.site.metrics.brand.authority.fetch"),
        };
        let Some(query) = level.query(page) else { return Ok(None) };
        let held = |q: &String| self.shared.lock().unwrap_or_else(PoisonError::into_inner).get(&(ask, q.clone())).cloned();
        if let Some(known) = level.shared().then(|| held(&query)).flatten() {
            return Ok(Some(known));
        }
        let answer = self.call(method, json!({"site_query": {"query": query, "scope": scope}}))?;
        let found = answer.get("site_metrics").cloned().unwrap_or(answer);
        if level.shared() {
            self.shared.lock().unwrap_or_else(PoisonError::into_inner).insert((ask, query), found.clone());
        }
        Ok(Some(found))
    }

    fn about(&self, page: &str) -> Result<Moz, Failing> {
        let mut moz = Moz::default();
        for ask in self.settings.asks() {
            if let Some(found) = self.metrics(ask, page)? {
                moz.take(ask, &found);
            }
        }
        Ok(moz)
    }
}

/// What to make of Moz's answer: its result, or what went wrong.
fn verdict(f: &Fetched) -> Result<Value, Failing> {
    let answer: Value = serde_json::from_slice(&f.body).unwrap_or_default();
    let error = answer.field("error");
    if (200..300).contains(&f.status) && error.is_null() {
        return Ok(answer.field("result").clone());
    }
    let status = error.field("http_status").as_u64().map_or(f.status, |s| u16::try_from(s).unwrap_or(f.status));
    let says = error.field("message").as_str().map(str::to_string).unwrap_or_else(|| format!("{} {}", f.status, f.reason));
    Err(match status {
        // A token it doesn't take, or no rows left: no other page would fare better.
        401..=403 => Verdict::Halt(says),
        429 => Verdict::Later(says, PAUSE),
        500.. => Verdict::Later(says, Duration::ZERO),
        _ => Verdict::Failed(says),
    })
}

impl Api for Asker {
    type Job = String;
    type Answer = Box<Moz>;
    type Failure = String;

    fn ready(&self) -> Result<(), String> {
        if let Err(why) = &self.agent {
            return Err(why.clone());
        }
        self.key.as_ref().map(|_| ()).ok_or_else(|| NO_KEY.into())
    }

    fn queue<'a>(&self, s: &'a mut Shared) -> &'a mut Queue<String> {
        &mut s.moz
    }

    fn ask(&self, _: &Mutex<Shared>, page: &String) -> Verdict<Box<Moz>, String> {
        match self.about(page) {
            Ok(moz) => Verdict::Done(Box::new(moz)),
            Err(Verdict::Halt(why)) => Verdict::Halt(why),
            Err(Verdict::Later(why, wait)) => Verdict::Later(why, wait),
            Err(Verdict::Failed(why)) => Verdict::Failed(why),
            Err(Verdict::Done(())) => Verdict::Failed(String::new()),
        }
    }

    fn keep(&self, s: &mut Shared, page: &String, answer: Result<Box<Moz>, String>) {
        s.data.change(page, |r| r.moz = Some(answer.unwrap_or_else(|why| Box::new(Moz::failed(why)))));
    }

    fn words(why: &String) -> String {
        why.clone()
    }

    fn gap(&self) -> Duration {
        match self.settings.account {
            Account::Free => Duration::from_secs(10),
            Account::Paid => Duration::from_millis(5),
        }
    }
}

/// Gets ready for a crawl that asks about every page, if its settings say so.
pub(crate) fn join_crawl(shared: &Arc<Mutex<Shared>>, config: &CrawlConfig) {
    lock(shared).moz.every_page = config.moz.enabled;
    if config.moz.enabled {
        requests::man(shared, Asker::new(config));
    }
}

impl Session {
    pub fn moz_progress(&self) -> Progress {
        self.lock().moz.progress()
    }

    /// Asks Moz about crawled pages: those in `urls`, or, when it's empty, every page without an
    /// answer yet. Returns how many.
    pub fn request_moz(&mut self, urls: &[String]) -> Result<usize, String> {
        let config = self.config();
        if key(&config).is_none() {
            return Err(NO_KEY.into());
        }
        let n = {
            let mut s = self.lock();
            let open = |r: &PageRecord| r.moz.as_ref().is_none_or(|m| m.failure.is_some());
            let fits = |r: &PageRecord| TabId::LinkMetrics.includes(r);
            let pages: Vec<String> = if urls.is_empty() {
                let queued: std::collections::HashSet<&String> = s.moz.waiting().collect();
                s.data.records.iter().filter(|r| fits(r) && open(r) && !queued.contains(&r.address)).map(|r| r.address.clone()).collect()
            } else {
                urls.iter().filter(|u| s.data.get(u).is_some_and(fits)).cloned().collect()
            };
            if pages.is_empty() {
                return Err("There are no crawled pages to ask Moz about".into());
            }
            s.take_settings()?;
            let n = pages.len();
            s.moz.round(pages);
            s.reopen();
            n
        };
        requests::man(&self.shared, Asker::new(&config));
        Ok(n)
    }
}
