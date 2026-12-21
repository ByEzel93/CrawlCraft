//! Asking Majestic's API about crawled pages, for the Link Metrics tab. What it says of a
//! subdomain or a domain is asked once and shared by its pages.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use crawlcraft_core::majestic::{Found, Level, Majestic, MajesticConfig, Wanted, trouble};
use crawlcraft_core::{CrawlConfig, PageRecord, TabId};
use serde_json::Value;

use crate::fetch;
use crate::requests::{self, Answers, Api, Batch, Progress, Queue, Verdict};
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
    shared: Answers<(Level, String), Found>,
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
            shared: Answers::default(),
        }
    }

    /// One command with its parameters; Majestic's answer when it did as asked.
    fn call(&self, command: &str, params: &[(String, String)]) -> Result<Value, Failing> {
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

    fn source(&self) -> (String, String) {
        ("datasource".into(), self.settings.source.id().to_string())
    }

    /// What Majestic says of each page at its levels: one index request for all of them, the items
    /// already known left out and those the pages share asked once.
    fn about(&self, pages: &[Vec<(Level, Wanted, String)>]) -> Result<Vec<Vec<(Level, Found)>>, Failing> {
        let (known, claim) = self.shared.claim(pages.iter().flatten().filter(|(l, ..)| l.shared()).map(|(l, _, item)| (*l, item.clone())));
        let keys: Vec<Vec<((Level, String), bool)>> = pages.iter().map(|ls| ls.iter().map(|(l, _, item)| ((*l, item.clone()), l.shared())).collect()).collect();
        let batch = Batch::plan(&keys, &known);
        let open: Vec<&(Level, Wanted, String)> = batch.open.iter().filter_map(|&(p, at)| pages.get(p)?.get(at)).collect();
        let index: Vec<&str> = open.iter().filter(|(_, w, _)| w.index).map(|(.., item)| item.as_str()).collect();
        let mut from_index = Vec::new().into_iter();
        if !index.is_empty() {
            let mut params = vec![
                ("items".to_string(), index.len().to_string()),
                self.source(),
                ("DesiredTopics".into(), crawlcraft_core::majestic::TRUST_TOPICS.to_string()),
            ];
            params.extend(index.iter().enumerate().map(|(i, item)| (format!("item{i}"), item.to_string())));
            from_index = Found::index(&self.call("GetIndexItemInfo", &params)?).into_iter();
        }
        let mut answers = Vec::new();
        for (level, w, item) in &open {
            let mut f = if w.index { from_index.next().flatten().unwrap_or_default() } else { Found::default() };
            let ask = |command: &str, count: u8| self.call(command, &[("item".into(), item.clone()), ("Count".into(), count.to_string()), self.source()]);
            if w.anchors {
                f.anchors = Found::anchors(&ask("GetAnchorText", crawlcraft_core::majestic::ANCHORS)?);
            }
            if w.topics {
                f.topics = Found::topics(&ask("GetTopics", crawlcraft_core::majestic::TOPICS)?);
            }
            if level.shared() {
                claim.keep((*level, item.clone()), f.clone());
            }
            answers.push(f);
        }
        Ok(pages
            .iter()
            .zip(batch.answers(&answers))
            .map(|(levels, answers)| {
                let mut found: Vec<(Level, Found)> = levels.iter().map(|(l, ..)| *l).zip(answers).collect();
                found.sort_by_key(|(l, _)| *l);
                found
            })
            .collect())
    }
}

/// Most pages asked about in one request (as the original asks), up to four items each.
const PAGES: usize = 20;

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

    fn ask(&self, shared: &Mutex<Shared>, page: &String) -> Verdict<Box<Majestic>, String> {
        self.ask_many(shared, std::slice::from_ref(page)).pop().unwrap_or(Verdict::Failed(String::new()))
    }

    fn ask_many(&self, _: &Mutex<Shared>, pages: &[String]) -> Vec<Verdict<Box<Majestic>, String>> {
        let levels = self.settings.levels();
        let asks: Vec<Vec<(Level, Wanted, String)>> =
            pages.iter().map(|page| levels.iter().filter_map(|(l, w)| Some((*l, *w, l.item(page)?))).collect()).collect();
        match self.about(&asks) {
            Ok(all) => all.into_iter().map(|levels| Verdict::Done(Box::new(Majestic { failure: None, levels }))).collect(),
            Err(failing) => pages.iter().map(|_| requests::each(&failing)).collect(),
        }
    }

    fn batch(&self) -> usize {
        // Anchors and topics take a request for each page anyway, and a batch that fails halfway
        // would pay for them again.
        let page_by_page = self.settings.levels().iter().any(|(l, w)| !l.shared() && (w.anchors || w.topics));
        if page_by_page { 1 } else { PAGES }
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
