//! Asking the PageSpeed API about crawled pages. Its tests take 10 to 60 seconds a page.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use crawlcraft_core::json::Field;
use crawlcraft_core::pagespeed::{Failure, PageSpeed, PageSpeedConfig};
use crawlcraft_core::{CrawlConfig, PageRecord};
use serde_json::Value;

use crate::fetch::{self, Fetched};
use crate::requests::{self, Api, Progress, Queue};
use crate::session::{Session, Shared, lock};

/// The environment variable that holds the API key when none was entered.
pub const KEY_VARIABLE: &str = "CRAWLCRAFT_PAGESPEED_KEY";
pub const NO_KEY: &str = "No PageSpeed API key is set";
const OUT_OF_QUOTA: &str = "The PageSpeed API's quota for today is used up";

const ENDPOINT: &str = "https://www.googleapis.com/pagespeedonline/v5/runPagespeed";
/// Longest wait for one answer.
const TIMEOUT_SECS: u64 = 120;
/// How long to hold off once a minute's requests are used up.
const QUOTA_PAUSE: Duration = Duration::from_secs(60);
const MAX_ANSWER: u64 = 50 * 1024 * 1024;

/// Takes a page the crawl has just finished.
pub(crate) fn offer(s: &mut Shared, r: &PageRecord) {
    if s.pagespeed.every_page && testable(r) {
        s.pagespeed.add(r.address.clone());
    }
}

/// Internal HTML pages that answered with success.
fn testable(r: &PageRecord) -> bool {
    r.internal && r.is_html() && ((200..300).contains(&r.status_code) || r.is_unrequested())
}

/// The key entered in the settings, or the one in [`KEY_VARIABLE`].
pub fn key(config: &CrawlConfig) -> Option<String> {
    requests::key(&config.apis.pagespeed_key.0, KEY_VARIABLE)
}

/// Why the API can't be asked; none when it can.
pub fn not_ready(config: &CrawlConfig) -> Option<String> {
    key(config).is_none().then(|| NO_KEY.into())
}

/// Whether Google takes the key. Asked about no page, it looks at the key and tests nothing. Blocks
/// until it answers.
pub fn check(config: &CrawlConfig) -> Result<(), String> {
    let asker = Asker::new(config);
    asker.ready()?;
    match asker.test("") {
        Verdict::Halt(why) => Err(why),
        Verdict::Later(why, _) | Verdict::Failed(why @ Failure::Connection(_)) => Err(why.text()),
        // It only misses the page.
        Verdict::Failed(_) | Verdict::Done(_) => Ok(()),
    }
}

struct Asker {
    agent: Result<fetch::Client, String>,
    endpoint: String,
    key: Option<String>,
    settings: PageSpeedConfig,
}

type Verdict = requests::Verdict<Box<PageSpeed>, Failure>;

impl Asker {
    fn new(config: &CrawlConfig) -> Asker {
        // Only how to reach the network is taken from the crawl's settings: its user-agent, headers
        // and sign-ins are for the site.
        let own = CrawlConfig { response_timeout_secs: TIMEOUT_SECS, system: config.system.clone(), ..CrawlConfig::default() };
        Asker {
            agent: fetch::agent(&own),
            endpoint: config.apis.pagespeed_endpoint.clone().unwrap_or_else(|| ENDPOINT.into()),
            key: key(config),
            settings: config.pagespeed.clone(),
        }
    }

    fn test(&self, page: &str) -> Verdict {
        let Ok(mut url) = url::Url::parse(&self.endpoint) else { return Verdict::Failed(Failure::Connection("Invalid API address".into())) };
        url.query_pairs_mut().append_pair("url", page).append_pair("strategy", self.settings.strategy.id()).append_pair("locale", "en");
        for c in self.settings.categories() {
            url.query_pairs_mut().append_pair("category", c);
        }
        // In a header rather than the address, which errors and proxies write down.
        let headers = [("X-Goog-Api-Key".to_string(), self.key.clone().unwrap_or_default())];
        let agent = match &self.agent {
            Ok(agent) => agent,
            Err(why) => return Verdict::Halt(why.clone()),
        };
        match fetch::get(agent, url.as_str(), MAX_ANSWER, &headers) {
            Ok(f) => verdict(&f, page, &self.settings),
            Err(e) => Verdict::Later(Failure::Connection(e.reason), Duration::ZERO),
        }
    }
}

impl Api for Asker {
    type Job = String;
    type Answer = Box<PageSpeed>;
    type Failure = Failure;

    fn ready(&self) -> Result<(), String> {
        if let Err(why) = &self.agent {
            return Err(why.clone());
        }
        self.key.as_ref().map(|_| ()).ok_or_else(|| NO_KEY.into())
    }

    fn queue<'a>(&self, s: &'a mut Shared) -> &'a mut Queue<String> {
        &mut s.pagespeed
    }

    fn ask(&self, _: &Mutex<Shared>, page: &String) -> Verdict {
        self.test(page)
    }

    fn keep(&self, s: &mut Shared, page: &String, answer: Result<Box<PageSpeed>, Failure>) {
        let result = answer.unwrap_or_else(|why| Box::new(PageSpeed::failed(self.settings.strategy, why)));
        s.data.change(page, |r| r.pagespeed = Some(result));
    }

    fn words(why: &Failure) -> String {
        why.text()
    }

    fn gap(&self) -> Duration {
        requests::gap(self.settings.per_minute)
    }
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
    let error = serde_json::from_str::<Value>(&text).map(|v| v.field("error").clone()).unwrap_or_default();
    let (says, about_key) = requests::google_error(&error);
    let says = says.unwrap_or_else(|| format!("{} {}", f.status, f.reason));
    let detail = |key: &str| error.field("details").as_array().into_iter().flatten().find_map(|d| d.field("metadata")[key].as_str().map(str::to_string));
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

/// Gets ready for a crawl that asks about every page, if its settings say so.
pub(crate) fn join_crawl(shared: &Arc<Mutex<Shared>>, config: &CrawlConfig) {
    lock(shared).pagespeed.every_page = config.pagespeed.enabled;
    if config.pagespeed.enabled {
        requests::man(shared, Asker::new(config));
    }
}

impl Session {
    pub fn pagespeed_progress(&self) -> Progress {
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
                let queued: std::collections::HashSet<&String> = s.pagespeed.waiting().collect();
                s.data.records.iter().filter(|r| testable(r) && open(r) && !queued.contains(&r.address)).map(|r| r.address.clone()).collect()
            } else {
                urls.iter().filter(|u| s.data.get(u).is_some_and(testable)).cloned().collect()
            };
            if pages.is_empty() {
                return Err("There are no crawled pages to ask the PageSpeed API about".into());
            }
            s.take_settings()?;
            let n = pages.len();
            s.pagespeed.round(pages);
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

    fn answer(status: u16, body: &str) -> Verdict {
        let f = Fetched {
            status,
            reason: "Reason".into(),
            headers: Vec::new(),
            asked: Vec::new(),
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
