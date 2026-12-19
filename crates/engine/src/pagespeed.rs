//! Asking the PageSpeed API about crawled pages. Its tests take 10 to 60 seconds a page, so they
//! run next to the crawl, in threads of their own, as fast as the settings allow. The crawl ends
//! when both are through.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crawlcraft_core::pagespeed::{Failure, PageSpeed, PageSpeedConfig};
use crawlcraft_core::{CrawlConfig, PageRecord};
use serde_json::Value;

use crate::fetch::{self, Fetched};
use crate::session::{Session, Shared, SpiderState, lock};

/// The environment variable that holds the API key when none was entered.
pub const KEY_VARIABLE: &str = "CRAWLCRAFT_PAGESPEED_KEY";
pub const NO_KEY: &str = "No PageSpeed API key is set";
const OUT_OF_QUOTA: &str = "The PageSpeed API's quota for today is used up";

const ENDPOINT: &str = "https://www.googleapis.com/pagespeedonline/v5/runPagespeed";
/// Pages tested at once.
const AT_ONCE: usize = 10;
/// Longest wait for one answer.
const TIMEOUT_SECS: u64 = 120;
/// How long to hold off once a minute's requests are used up.
const QUOTA_PAUSE: Duration = Duration::from_secs(60);
/// How often one page is asked about before its failure is reported.
const TRIES: u8 = 3;
const MAX_ANSWER: u64 = 50 * 1024 * 1024;

/// How far the PageSpeed requests of a crawl are.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PageSpeedProgress {
    pub done: usize,
    pub failed: usize,
    /// Being tested now, and waiting for their turn.
    pub running: usize,
    pub waiting: usize,
    /// Never asked about, because the requests stopped.
    pub skipped: usize,
    /// Why the requests stopped.
    pub halted: Option<String>,
}

impl PageSpeedProgress {
    pub fn total(&self) -> usize {
        self.done + self.failed + self.running + self.waiting + self.skipped
    }
}

#[derive(Default)]
pub(crate) struct Queue {
    /// The crawl hands over each page it finishes.
    every_page: bool,
    /// Threads are there to ask.
    manned: bool,
    waiting: VecDeque<String>,
    running: usize,
    tries: HashMap<String, u8>,
    /// The earliest the next request may start.
    next: Option<Instant>,
    done: usize,
    failed: usize,
    skipped: usize,
    halted: Option<String>,
    /// Set when the crawl is stopped or dropped: answers that come later are nobody's.
    cancel: Arc<AtomicBool>,
}

impl Queue {
    pub(crate) fn idle(&self) -> bool {
        self.waiting.is_empty() && self.running == 0
    }

    /// Forgets what was still to be asked; requests under way are left to end on their own.
    pub(crate) fn cancel(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        self.skipped += self.waiting.len() + self.running;
        self.waiting.clear();
        self.running = 0;
        self.manned = false;
    }

    /// The crawl is over, so its threads go.
    pub(crate) fn dismiss(&mut self) {
        self.manned = false;
    }

    /// Takes a page the crawl has just finished.
    pub(crate) fn offer(&mut self, r: &PageRecord) {
        if self.every_page && testable(r) {
            self.add(r.address.clone());
        }
    }

    fn add(&mut self, url: String) {
        if self.halted.is_some() {
            self.skipped += 1;
        } else {
            self.waiting.push_back(url);
        }
    }

    fn halt(&mut self, why: String) {
        self.skipped += self.waiting.len();
        self.waiting.clear();
        self.halted = Some(why);
        self.manned = false;
    }

    fn progress(&self) -> PageSpeedProgress {
        PageSpeedProgress {
            done: self.done,
            failed: self.failed,
            running: self.running,
            waiting: self.waiting.len(),
            skipped: self.skipped,
            halted: self.halted.clone(),
        }
    }
}

/// Internal HTML pages that answered with success.
fn testable(r: &PageRecord) -> bool {
    r.internal && r.is_html() && (200..300).contains(&r.status_code)
}

/// The key entered in the settings, or the one in [`KEY_VARIABLE`].
pub fn key(config: &CrawlConfig) -> Option<String> {
    let entered = config.apis.pagespeed_key.0.trim();
    if !entered.is_empty() {
        return Some(entered.to_string());
    }
    std::env::var(KEY_VARIABLE).ok().map(|k| k.trim().to_string()).filter(|k| !k.is_empty())
}

struct Asker {
    agent: fetch::Client,
    endpoint: String,
    key: String,
    settings: PageSpeedConfig,
}

impl Asker {
    fn new(config: &CrawlConfig, key: String) -> Asker {
        // Only how to reach the network is taken from the crawl's settings: its user-agent, headers
        // and sign-ins are for the site.
        let own = CrawlConfig { response_timeout_secs: TIMEOUT_SECS, system: config.system.clone(), ..CrawlConfig::default() };
        Asker {
            agent: fetch::agent(&own),
            endpoint: config.apis.pagespeed_endpoint.clone().unwrap_or_else(|| ENDPOINT.into()),
            key,
            settings: config.pagespeed.clone(),
        }
    }

    fn ask(&self, page: &str) -> Verdict {
        let Ok(mut url) = url::Url::parse(&self.endpoint) else { return Verdict::Failed(Failure::Connection("Invalid API address".into())) };
        url.query_pairs_mut().append_pair("url", page).append_pair("strategy", self.settings.strategy.id()).append_pair("locale", "en");
        for c in self.settings.categories() {
            url.query_pairs_mut().append_pair("category", c);
        }
        // In a header rather than the address, which errors and proxies write down.
        let headers = [("X-Goog-Api-Key".to_string(), self.key.clone())];
        match fetch::get(&self.agent, url.as_str(), MAX_ANSWER, &headers) {
            Ok(f) => verdict(&f, page, &self.settings),
            Err(e) => Verdict::Later(Failure::Connection(e.reason), Duration::ZERO),
        }
    }

    fn gap(&self) -> Duration {
        Duration::from_secs_f64(60.0 / f64::from(self.settings.per_minute.max(1)))
    }
}

/// What to make of one answer.
#[derive(Debug, PartialEq)]
enum Verdict {
    Done(Box<PageSpeed>),
    Failed(Failure),
    /// Worth asking again, after a pause for every request.
    Later(Failure, Duration),
    /// No other page would fare better: stop, and say why.
    Halt(String),
}

fn verdict(f: &Fetched, page: &str, settings: &PageSpeedConfig) -> Verdict {
    if let Some(e) = &f.body_error {
        return Verdict::Failed(Failure::Connection(e.clone()));
    }
    let text = String::from_utf8_lossy(&f.body);
    if f.status == 200 {
        let read = PageSpeed::read(&text, page, settings.strategy);
        return match read.failure {
            Some(why) => Verdict::Failed(why),
            None => Verdict::Done(Box::new(read)),
        };
    }
    let error = serde_json::from_str::<Value>(&text).map(|v| v["error"].clone()).unwrap_or_default();
    let says = error["message"].as_str().map_or_else(|| format!("{} {}", f.status, f.reason), str::to_string);
    let detail = |key: &str| error["details"].as_array().into_iter().flatten().find_map(|d| d["metadata"][key].as_str().map(str::to_string));
    let about_key = error["details"].as_array().into_iter().flatten().any(|d| {
        let r = d["reason"].as_str().unwrap_or_default();
        r.starts_with("API_KEY") || r == "SERVICE_DISABLED" || r == "CONSUMER_INVALID"
    });
    match f.status {
        // Quotas are counted a minute and a day; only the first one comes back while we wait.
        429 if detail("quota_unit").is_some_and(|u| u.contains("/d/")) => Verdict::Halt(OUT_OF_QUOTA.into()),
        429 => Verdict::Later(Failure::Api(says), QUOTA_PAUSE),
        401 | 403 => Verdict::Halt(says),
        _ if about_key => Verdict::Halt(says),
        500.. => Verdict::Later(Failure::Api(says), Duration::ZERO),
        _ => Verdict::Failed(Failure::Api(says)),
    }
}

enum Next {
    Ask(String),
    Wait,
    Leave,
}

fn next(s: &mut Shared, gap: Duration) -> Next {
    if s.state == SpiderState::Idle || s.pagespeed.halted.is_some() {
        return Next::Leave;
    }
    let now = Instant::now();
    if s.state == SpiderState::Paused || s.pagespeed.next.is_some_and(|t| t > now) {
        return Next::Wait;
    }
    let Some(url) = s.pagespeed.waiting.pop_front() else { return Next::Wait };
    s.pagespeed.running += 1;
    s.pagespeed.next = Some(now + gap);
    Next::Ask(url)
}

fn answered(s: &mut Shared, page: String, verdict: Verdict, settings: &PageSpeedConfig) {
    let q = &mut s.pagespeed;
    q.running = q.running.saturating_sub(1);
    let result = match verdict {
        Verdict::Done(p) => *p,
        Verdict::Failed(why) => PageSpeed::failed(settings.strategy, why),
        Verdict::Later(why, pause) => {
            if !pause.is_zero() {
                q.next = Some(Instant::now() + pause);
            }
            let tries = q.tries.entry(page.clone()).or_default();
            *tries += 1;
            if *tries < TRIES && q.halted.is_none() {
                q.waiting.push_back(page);
                return;
            }
            PageSpeed::failed(settings.strategy, why)
        }
        Verdict::Halt(why) => {
            q.skipped += 1;
            q.halt(why);
            return;
        }
    };
    q.tries.remove(&page);
    if result.failure.is_some() {
        q.failed += 1;
    } else {
        q.done += 1;
    }
    // The page may have been removed from the results meanwhile.
    let d = &mut s.data;
    if let Some(r) = d.index.get(&page).and_then(|&i| d.records.get_mut(i)) {
        r.pagespeed = Some(Box::new(result));
        d.generation += 1;
    }
}

fn work(shared: &Mutex<Shared>, cancel: &AtomicBool, asker: &Asker) {
    while !cancel.load(Ordering::Relaxed) {
        let step = next(&mut lock(shared), asker.gap());
        let page = match step {
            Next::Ask(page) => page,
            Next::Wait => {
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
            Next::Leave => return,
        };
        let verdict = asker.ask(&page);
        let mut s = lock(shared);
        // Looked at under the lock `cancel` is set under, so a stopped crawl stays as it was.
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        answered(&mut s, page, verdict, &asker.settings);
        s.finish_if_done();
    }
}

/// Puts threads to work on the queue, with the settings of `config`.
fn man(shared: &Arc<Mutex<Shared>>, config: &CrawlConfig) {
    let mut s = lock(shared);
    if s.pagespeed.manned {
        return;
    }
    let Some(key) = key(config) else {
        s.pagespeed.halt(NO_KEY.into());
        return;
    };
    let asker = Arc::new(Asker::new(config, key));
    s.pagespeed.halted = None;
    s.pagespeed.manned = true;
    // Threads of an earlier round that haven't noticed its end yet go now. One still waiting for an
    // answer stays until it has handed it in.
    if s.pagespeed.running == 0 {
        s.pagespeed.cancel.store(true, Ordering::Relaxed);
    }
    s.pagespeed.cancel = Arc::default();
    for _ in 0..AT_ONCE {
        let (shared, cancel, asker) = (shared.clone(), s.pagespeed.cancel.clone(), asker.clone());
        std::thread::spawn(move || work(&shared, &cancel, &asker));
    }
}

/// Gets ready for a crawl that asks about every page, if its settings say so.
pub(crate) fn join_crawl(shared: &Arc<Mutex<Shared>>, config: &CrawlConfig) {
    lock(shared).pagespeed.every_page = config.pagespeed.enabled;
    if config.pagespeed.enabled {
        man(shared, config);
    }
}

impl Session {
    pub fn pagespeed_progress(&self) -> PageSpeedProgress {
        self.lock().pagespeed.progress()
    }

    /// Asks the PageSpeed API about crawled pages: those in `urls`, or, when it's empty, every page
    /// without an answer yet. Returns how many.
    pub fn request_pagespeed(&mut self, urls: &[String]) -> Result<usize, String> {
        let config = self.config();
        if key(&config).is_none() {
            return Err(NO_KEY.into());
        }
        let n = {
            let mut s = self.lock();
            let open = |r: &PageRecord| r.pagespeed.as_ref().is_none_or(|p| p.failure.is_some());
            let pages: Vec<String> = if urls.is_empty() {
                let queued: std::collections::HashSet<&String> = s.pagespeed.waiting.iter().collect();
                s.data.records.iter().filter(|r| testable(r) && open(r) && !queued.contains(&r.address)).map(|r| r.address.clone()).collect()
            } else {
                urls.iter().filter(|u| s.data.get(u).is_some_and(testable)).cloned().collect()
            };
            if pages.is_empty() {
                return Err("There are no crawled pages to ask the PageSpeed API about".into());
            }
            s.take_settings()?;
            if s.pagespeed.idle() {
                // A new round: the numbers shown are about it.
                let (every_page, manned, cancel) = (s.pagespeed.every_page, s.pagespeed.manned, s.pagespeed.cancel.clone());
                s.pagespeed = Queue { every_page, manned, cancel, ..Queue::default() };
            }
            s.pagespeed.halted = None;
            let n = pages.len();
            s.pagespeed.waiting.extend(pages);
            s.reopen();
            n
        };
        man(&self.shared, &config);
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(status: u16, body: &str) -> Verdict {
        let f = Fetched {
            status,
            reason: "Reason".into(),
            headers: Vec::new(),
            body: body.as_bytes().to_vec(),
            transferred: 0,
            body_error: None,
            too_large: false,
            elapsed_ms: 0,
            http_version: String::new(),
        };
        verdict(&f, "https://a.test/", &PageSpeedConfig::default())
    }

    #[test]
    fn only_errors_no_other_page_escapes_stop_the_requests() {
        let quota = |unit: &str| format!(r#"{{"error": {{"message": "Quota exceeded", "details": [{{"metadata": {{"quota_unit": "{unit}"}}}}]}}}}"#);
        assert!(matches!(answer(429, &quota("1/d/{project}")), Verdict::Halt(_)));
        assert!(matches!(answer(429, &quota("1/min/{project}")), Verdict::Later(_, pause) if !pause.is_zero()));
        let bad_key = r#"{"error": {"message": "API key not valid.", "details": [{"reason": "API_KEY_INVALID"}]}}"#;
        assert_eq!(answer(400, bad_key), Verdict::Halt("API key not valid.".into()));
        assert!(matches!(answer(400, r#"{"error": {"message": "Invalid value"}}"#), Verdict::Failed(_)));
        assert!(matches!(answer(500, "not json"), Verdict::Later(..)));
        assert!(matches!(answer(200, "{}"), Verdict::Failed(Failure::NoData)));
    }
}
