//! Asking Majestic's API about crawled pages, for the Link Metrics tab. What it says of a
//! subdomain or a domain is asked once and shared by its pages.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use crawlcraft_core::majestic::{Found, Level, Majestic, MajesticConfig, Wanted, trouble};
use crawlcraft_core::{CrawlConfig, PageRecord, TabId};
use serde_json::Value;

use crate::fetch;
use crate::requests::{self, Api, Progress, Queue, Verdict};
use crate::session::{Session, Shared, lock};

/// The environment variable that holds the API key when none was entered.
pub const KEY_VARIABLE: &str = "CRAWLCRAFT_MAJESTIC_KEY";
pub const NO_KEY: &str = "No Majestic API key is set";
const ENDPOINT: &str = "https://api.majestic.com/api/json";
const TIMEOUT_SECS: u64 = 120;
const MAX_ANSWER: u64 = 10 * 1024 * 1024;
const PER_MINUTE: u32 = 600;

/// What Majestic leaves for this subscription.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Units {
    pub index_items: i64,
    pub analyses: i64,
    pub retrievals: i64,
}

/// Takes a page the crawl has just finished.
pub(crate) fn offer(s: &mut Shared, r: &PageRecord) {
    if s.majestic.every_page && TabId::LinkMetrics.includes(r) {
        s.majestic.add(r.address.clone());
    }
}

/// The key entered in the settings, or the one in [`KEY_VARIABLE`].
pub fn key(config: &CrawlConfig) -> Option<String> {
    requests::key(&config.apis.majestic_key.0, KEY_VARIABLE)
}

/// Why the API can't be asked; none when it can.
pub fn not_ready(config: &CrawlConfig) -> Option<String> {
    key(config).is_none().then(|| NO_KEY.into())
}

/// Whether Majestic takes the key, and what the subscription has left. Blocks until it answers.
pub fn check(config: &CrawlConfig) -> Result<Units, String> {
    let asker = Asker::new(config);
    asker.ready()?;
    let answer = asker.call("GetSubscriptionInfo", &[]).map_err(|v| match v {
        Verdict::Halt(why) | Verdict::Failed(why) | Verdict::Later(why, _) => why,
        Verdict::Done(()) => String::new(),
    })?;
    let row = answer.get("DataTables").and_then(|t| t.get("Subscriptions")).and_then(|t| t.get("Data")).and_then(|d| d.get(0));
    let n = |key: &str| {
        row.and_then(|r| r.get(key))
            .or_else(|| answer.get("GlobalVars").and_then(|g| g.get(key)))
            .and_then(|v| v.as_i64().or_else(|| v.as_str()?.parse().ok()))
            .unwrap_or(0)
    };
    Ok(Units { index_items: n("IndexItemInfoResUnits"), analyses: n("AnalysisResUnits"), retrievals: n("RetrievalResUnits") })
}

struct Asker {
    agent: Result<fetch::Client, String>,
    endpoint: String,
    key: Option<String>,
    settings: MajesticConfig,
    /// Answers about subdomains and domains, by level and item.
    shared: Mutex<HashMap<(Level, String), Found>>,
}

type Failing = Verdict<(), String>;

impl Asker {
    fn new(config: &CrawlConfig) -> Asker {
        // Only how to reach the network is taken from the crawl's settings.
        let own = CrawlConfig { response_timeout_secs: TIMEOUT_SECS, system: config.system.clone(), ..CrawlConfig::default() };
        Asker {
            agent: fetch::agent(&own),
            endpoint: config.apis.majestic_endpoint.clone().unwrap_or_else(|| ENDPOINT.into()),
            key: key(config),
            settings: config.majestic.clone(),
            shared: Mutex::default(),
        }
    }

    /// One command with its parameters; Majestic's answer when it did as asked.
    fn call(&self, command: &str, params: &[(&str, String)]) -> Result<Value, Failing> {
        let agent = self.agent.as_ref().map_err(|why| Verdict::Halt(why.clone()))?;
        let mut url = url::Url::parse(&self.endpoint).map_err(|_| Verdict::Halt("Invalid API address".into()))?;
        url.query_pairs_mut().append_pair("app_api_key", self.key.as_deref().unwrap_or_default()).append_pair("cmd", command);
        for (name, value) in params {
            url.query_pairs_mut().append_pair(name, value);
        }
        let f = fetch::get(agent, url.as_str(), MAX_ANSWER, &[]).map_err(|e| Verdict::Later(e.reason, Duration::ZERO))?;
        if f.status >= 500 {
            return Err(Verdict::Later(format!("{} {}", f.status, f.reason), Duration::ZERO));
        }
        let answer: Value = serde_json::from_slice(&f.body).map_err(|_| Verdict::Failed(format!("{} {}", f.status, f.reason)))?;
        match trouble(&answer) {
            None => Ok(answer),
            // A key it doesn't take, or units used up: no other page would fare better.
            Some((code, says)) if lasting(&code) => Err(Verdict::Halt(says)),
            Some((_, says)) => Err(Verdict::Failed(says)),
        }
    }

    fn source(&self) -> (&'static str, String) {
        ("datasource", self.settings.source.id().to_string())
    }

    /// What Majestic says of each of `items` at `level`, those already known left out.
    fn about(&self, levels: &[(Level, Wanted, String)]) -> Result<Vec<(Level, Found)>, Failing> {
        let known =
            |l: Level, item: &String| l.shared().then(|| self.shared.lock().unwrap_or_else(PoisonError::into_inner).get(&(l, item.clone())).cloned()).flatten();
        let mut found: Vec<(Level, Found)> = Vec::new();
        let open: Vec<&(Level, Wanted, String)> = levels.iter().filter(|(l, _, item)| known(*l, item).is_none()).collect();
        let index: Vec<&&(Level, Wanted, String)> = open.iter().filter(|(_, w, _)| w.index).collect();
        let mut from_index = Vec::new();
        if !index.is_empty() {
            let mut params = vec![("items", index.len().to_string()), self.source(), ("DesiredTopics", crawlcraft_core::majestic::TRUST_TOPICS.to_string())];
            params.extend(ITEMS.iter().zip(&index).map(|(name, (_, _, item))| (*name, item.clone())));
            from_index = Found::index(&self.call("GetIndexItemInfo", &params)?);
        }
        let mut answers =
            index.iter().zip(from_index.into_iter().chain(std::iter::repeat(None))).map(|(x, f)| (x.0, f.unwrap_or_default())).collect::<HashMap<_, _>>();
        for (level, w, item) in &open {
            let mut f = answers.remove(level).unwrap_or_default();
            let ask = |command: &str, count: u8| self.call(command, &[("item", item.clone()), ("Count", count.to_string()), self.source()]);
            if w.anchors {
                f.anchors = Found::anchors(&ask("GetAnchorText", crawlcraft_core::majestic::ANCHORS)?);
            }
            if w.topics {
                f.topics = Found::topics(&ask("GetTopics", crawlcraft_core::majestic::TOPICS)?);
            }
            if level.shared() {
                self.shared.lock().unwrap_or_else(PoisonError::into_inner).insert((*level, item.clone()), f.clone());
            }
            found.push((*level, f));
        }
        for (l, _, item) in levels {
            if let Some(f) = known(*l, item).filter(|_| !found.iter().any(|(x, _)| x == l)) {
                found.push((*l, f));
            }
        }
        found.sort_by_key(|(l, _)| *l);
        Ok(found)
    }
}

/// The names Majestic gives the items of one request; more than four are never asked at once.
const ITEMS: [&str; 4] = ["item0", "item1", "item2", "item3"];

/// Majestic's codes for a key it doesn't take or units that are used up.
fn lasting(code: &str) -> bool {
    let code = code.to_ascii_lowercase();
    ["apikey", "access", "insufficient", "unauthori", "subscription", "units"].iter().any(|w| code.contains(w))
}

impl Api for Asker {
    type Job = String;
    type Answer = Box<Majestic>;
    type Failure = String;

    fn ready(&self) -> Result<(), String> {
        if let Err(why) = &self.agent {
            return Err(why.clone());
        }
        self.key.as_ref().map(|_| ()).ok_or_else(|| NO_KEY.into())
    }

    fn queue<'a>(&self, s: &'a mut Shared) -> &'a mut Queue<String> {
        &mut s.majestic
    }

    fn ask(&self, _: &Mutex<Shared>, page: &String) -> Verdict<Box<Majestic>, String> {
        let levels: Vec<(Level, Wanted, String)> = self.settings.levels().into_iter().filter_map(|(l, w)| Some((l, w, l.item(page)?))).collect();
        match self.about(&levels) {
            Ok(levels) => Verdict::Done(Box::new(Majestic { failure: None, levels })),
            Err(Verdict::Halt(why)) => Verdict::Halt(why),
            Err(Verdict::Later(why, wait)) => Verdict::Later(why, wait),
            Err(Verdict::Failed(why)) => Verdict::Failed(why),
            Err(Verdict::Done(())) => Verdict::Failed(String::new()),
        }
    }

    fn keep(&self, s: &mut Shared, page: &String, answer: Result<Box<Majestic>, String>) {
        s.data.change(page, |r| r.majestic = Some(answer.unwrap_or_else(|why| Box::new(Majestic::failed(why)))));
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
    lock(shared).majestic.every_page = config.majestic.enabled;
    if config.majestic.enabled {
        requests::man(shared, Asker::new(config));
    }
}

impl Session {
    pub fn majestic_progress(&self) -> Progress {
        self.lock().majestic.progress()
    }

    /// Asks Majestic about crawled pages: those in `urls`, or, when it's empty, every page without
    /// an answer yet. Returns how many.
    pub fn request_majestic(&mut self, urls: &[String]) -> Result<usize, String> {
        let config = self.config();
        if key(&config).is_none() {
            return Err(NO_KEY.into());
        }
        let n = {
            let mut s = self.lock();
            let open = |r: &PageRecord| r.majestic.as_ref().is_none_or(|m| m.failure.is_some());
            let fits = |r: &PageRecord| TabId::LinkMetrics.includes(r);
            let pages: Vec<String> = if urls.is_empty() {
                let queued: std::collections::HashSet<&String> = s.majestic.waiting().collect();
                s.data.records.iter().filter(|r| fits(r) && open(r) && !queued.contains(&r.address)).map(|r| r.address.clone()).collect()
            } else {
                urls.iter().filter(|u| s.data.get(u).is_some_and(fits)).cloned().collect()
            };
            if pages.is_empty() {
                return Err("There are no crawled pages to ask Majestic about".into());
            }
            s.take_settings()?;
            let n = pages.len();
            s.majestic.round(pages);
            s.reopen();
            n
        };
        requests::man(&self.shared, Asker::new(&config));
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_majestic_refuses_stops_the_requests() {
        assert!(lasting("InvalidAPIKey") && lasting("InsufficientIndexItemInfoUnits") && !lasting("InvalidItem"));
    }
}
