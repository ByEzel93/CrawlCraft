//! Asking Ahrefs' API (version 3) about crawled pages, for the Link Metrics tab. What it says of
//! a host is asked once and shared by its pages.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use crawlcraft_core::ahrefs::{Ahrefs, AhrefsConfig, Found, Level, read};
use crawlcraft_core::json::Field;
use crawlcraft_core::{CrawlConfig, PageRecord, TabId};
use serde_json::{Value, json};

use crate::fetch::{self, Fetched};
use crate::requests::{self, Api, Progress, Queue, Verdict};
use crate::session::{Session, Shared, lock};

/// The environment variable that holds the API key when none was entered.
pub const KEY_VARIABLE: &str = "CRAWLCRAFT_AHREFS_KEY";
pub const NO_KEY: &str = "No Ahrefs API key is set";
const ENDPOINT: &str = "https://api.ahrefs.com/v3";
const TIMEOUT_SECS: u64 = 120;
const MAX_ANSWER: u64 = 10 * 1024 * 1024;
const PER_MINUTE: u32 = 60;
/// How long to hold off once Ahrefs says too many were sent.
const PAUSE: Duration = Duration::from_secs(60);

/// The subscription, and the units it allows and has used.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Units {
    pub subscription: String,
    pub key_limit: i64,
    pub key_used: i64,
    pub workspace_limit: i64,
    pub workspace_used: i64,
}

/// Takes a page the crawl has just finished.
pub(crate) fn offer(s: &mut Shared, r: &PageRecord) {
    if s.ahrefs.every_page && TabId::LinkMetrics.includes(r) {
        s.ahrefs.add(r.address.clone());
    }
}

/// The key entered in the settings, or the one in [`KEY_VARIABLE`].
pub fn key(config: &CrawlConfig) -> Option<String> {
    requests::key(&config.apis.ahrefs_key.0, KEY_VARIABLE)
}

/// Why the API can't be asked; none when it can.
pub fn not_ready(config: &CrawlConfig) -> Option<String> {
    key(config).is_none().then(|| NO_KEY.into())
}

/// Whether Ahrefs takes the key, and what the subscription allows. Blocks until it answers.
pub fn check(config: &CrawlConfig) -> Result<Units, String> {
    let asker = Asker::new(config);
    asker.ready()?;
    let answer = asker.call("subscription-info/limits-and-usage", None).map_err(|v| match v {
        Verdict::Halt(why) | Verdict::Failed(why) | Verdict::Later(why, _) => why,
        Verdict::Done(()) => String::new(),
    })?;
    let all = answer.field("limits_and_usage");
    let n = |k: &str| all.field(k).as_i64().unwrap_or(0);
    Ok(Units {
        subscription: all.field("subscription").as_str().unwrap_or_default().to_string(),
        key_limit: n("units_limit_api_key"),
        key_used: n("units_usage_api_key"),
        workspace_limit: n("units_limit_workspace"),
        workspace_used: n("units_usage_workspace"),
    })
}

struct Asker {
    agent: Result<fetch::Client, String>,
    endpoint: String,
    key: Option<String>,
    settings: AhrefsConfig,
    /// Answers about hosts, by level and target.
    shared: Mutex<HashMap<(Level, String), Found>>,
}

type Failing = Verdict<(), String>;

impl Asker {
    fn new(config: &CrawlConfig) -> Asker {
        // Only how to reach the network is taken from the crawl's settings.
        let own = CrawlConfig { response_timeout_secs: TIMEOUT_SECS, system: config.system.clone(), ..CrawlConfig::default() };
        Asker {
            agent: fetch::agent(&own),
            endpoint: config.apis.ahrefs_endpoint.clone().unwrap_or_else(|| ENDPOINT.into()),
            key: key(config),
            settings: config.ahrefs.clone(),
            shared: Mutex::default(),
        }
    }

    /// One request: a GET, or a POST of `body`. Ahrefs' answer when it did as asked.
    fn call(&self, path: &str, body: Option<&Value>) -> Result<Value, Failing> {
        let agent = self.agent.as_ref().map_err(|why| Verdict::Halt(why.clone()))?;
        let url = format!("{}/{path}", self.endpoint.trim_end_matches('/'));
        let mut headers = vec![("Authorization".to_string(), format!("Bearer {}", self.key.as_deref().unwrap_or_default()))];
        let sent = match body {
            Some(body) => {
                headers.push(("Content-Type".into(), "application/json".into()));
                fetch::post(agent, &url, MAX_ANSWER, &headers, &body.to_string())
            }
            None => fetch::get(agent, &url, MAX_ANSWER, &headers),
        };
        let f = sent.map_err(|e| Verdict::Later(e.reason, Duration::ZERO))?;
        verdict(&f)
    }

    fn about(&self, page: &str) -> Result<Vec<(Level, Found)>, Failing> {
        let targets: Vec<(Level, (String, &str, &str))> = self.settings.levels().into_iter().filter_map(|l| Some((l, l.target(page)?))).collect();
        let known =
            |l: Level, t: &String| l.shared().then(|| self.shared.lock().unwrap_or_else(PoisonError::into_inner).get(&(l, t.clone())).cloned()).flatten();
        let open: Vec<&(Level, (String, &str, &str))> = targets.iter().filter(|(l, (t, ..))| known(*l, t).is_none()).collect();
        let mut found: Vec<(Level, Found)> = Vec::new();
        if !open.is_empty() {
            let mut body = json!({
                "select": self.settings.fields().into_iter().chain(["index"]).collect::<Vec<_>>(),
                "targets": open.iter().map(|(_, (url, mode, protocol))| json!({"url": url, "mode": mode, "protocol": protocol})).collect::<Vec<_>>(),
                "volume_mode": self.settings.volume.id(),
                "output": "json",
            });
            if let Some(all) = body.as_object_mut().filter(|_| !self.settings.country.is_empty()) {
                all.insert("country".into(), json!(self.settings.country));
            }
            let answer = self.call("batch-analysis/batch-analysis", Some(&body))?;
            let rows: Vec<&Value> = answer.field("targets").as_array().into_iter().flatten().collect();
            for (i, (level, (target, ..))) in open.iter().enumerate() {
                let row = rows.iter().find(|r| r.field("index").as_u64() == Some(i as u64)).or_else(|| rows.get(i));
                let f = row.map(|r| read(r)).unwrap_or_default();
                if level.shared() {
                    self.shared.lock().unwrap_or_else(PoisonError::into_inner).insert((*level, target.clone()), f.clone());
                }
                found.push((*level, f));
            }
        }
        for (l, (t, ..)) in &targets {
            if let Some(f) = known(*l, t).filter(|_| !found.iter().any(|(x, _)| x == l)) {
                found.push((*l, f));
            }
        }
        found.sort_by_key(|(l, _)| *l);
        Ok(found)
    }
}

/// What to make of Ahrefs' answer.
fn verdict(f: &Fetched) -> Result<Value, Failing> {
    let answer: Value = serde_json::from_slice(&f.body).unwrap_or_default();
    let says = answer.field("error").as_str().map(str::to_string).unwrap_or_else(|| format!("{} {}", f.status, f.reason));
    match f.status {
        200..=299 => Ok(answer),
        // A key it doesn't take, or no units left: no other page would fare better.
        401..=403 => Err(Verdict::Halt(says)),
        429 => Err(Verdict::Later(says, PAUSE)),
        500.. => Err(Verdict::Later(says, Duration::ZERO)),
        _ => Err(Verdict::Failed(says)),
    }
}

impl Api for Asker {
    type Job = String;
    type Answer = Box<Ahrefs>;
    type Failure = String;

    fn ready(&self) -> Result<(), String> {
        if let Err(why) = &self.agent {
            return Err(why.clone());
        }
        self.key.as_ref().map(|_| ()).ok_or_else(|| NO_KEY.into())
    }

    fn queue<'a>(&self, s: &'a mut Shared) -> &'a mut Queue<String> {
        &mut s.ahrefs
    }

    fn ask(&self, _: &Mutex<Shared>, page: &String) -> Verdict<Box<Ahrefs>, String> {
        match self.about(page) {
            Ok(levels) => Verdict::Done(Box::new(Ahrefs { failure: None, levels })),
            Err(Verdict::Halt(why)) => Verdict::Halt(why),
            Err(Verdict::Later(why, wait)) => Verdict::Later(why, wait),
            Err(Verdict::Failed(why)) => Verdict::Failed(why),
            Err(Verdict::Done(())) => Verdict::Failed(String::new()),
        }
    }

    fn keep(&self, s: &mut Shared, page: &String, answer: Result<Box<Ahrefs>, String>) {
        s.data.change(page, |r| r.ahrefs = Some(answer.unwrap_or_else(|why| Box::new(Ahrefs::failed(why)))));
    }

    fn words(why: &String) -> String {
        why.clone()
    }

    fn gap(&self) -> Duration {
        requests::gap(PER_MINUTE)
    }
}

/// Gets ready for a crawl that asks about every page, if its settings say so.
pub(crate) fn join_crawl(shared: &Arc<Mutex<Shared>>, config: &CrawlConfig) {
    lock(shared).ahrefs.every_page = config.ahrefs.enabled;
    if config.ahrefs.enabled {
        requests::man(shared, Asker::new(config));
    }
}

impl Session {
    pub fn ahrefs_progress(&self) -> Progress {
        self.lock().ahrefs.progress()
    }

    /// Asks Ahrefs about crawled pages: those in `urls`, or, when it's empty, every page without an
    /// answer yet. Returns how many.
    pub fn request_ahrefs(&mut self, urls: &[String]) -> Result<usize, String> {
        let config = self.config();
        if key(&config).is_none() {
            return Err(NO_KEY.into());
        }
        let n = {
            let mut s = self.lock();
            let open = |r: &PageRecord| r.ahrefs.as_ref().is_none_or(|m| m.failure.is_some());
            let fits = |r: &PageRecord| TabId::LinkMetrics.includes(r);
            let pages: Vec<String> = if urls.is_empty() {
                let queued: std::collections::HashSet<&String> = s.ahrefs.waiting().collect();
                s.data.records.iter().filter(|r| fits(r) && open(r) && !queued.contains(&r.address)).map(|r| r.address.clone()).collect()
            } else {
                urls.iter().filter(|u| s.data.get(u).is_some_and(fits)).cloned().collect()
            };
            if pages.is_empty() {
                return Err("There are no crawled pages to ask Ahrefs about".into());
            }
            s.take_settings()?;
            let n = pages.len();
            s.ahrefs.round(pages);
            s.reopen();
            n
        };
        requests::man(&self.shared, Asker::new(&config));
        Ok(n)
    }
}
