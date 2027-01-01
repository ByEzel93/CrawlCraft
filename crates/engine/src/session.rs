//! A crawl session: the frontier, the worker threads, and the records they produce.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::hash::{BuildHasher as _, RandomState};
use std::io::Read as _;
use std::io::Write as _;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crawlcraft_core::analytics::PageNumbers;
use crawlcraft_core::changes::ShownChanges;
use crawlcraft_core::config::Credential;
use crawlcraft_core::crawl_analysis::Step;
use crawlcraft_core::crosspage::SitemapFile;
use crawlcraft_core::dom::Dom;
use crawlcraft_core::google::{Known, Numbers};
use crawlcraft_core::page::{FromHeader, LinkOrigin, by_origin};
use crawlcraft_core::rules::{self, UrlRules};
use crawlcraft_core::search_console::SearchNumbers;
use crawlcraft_core::segments::Pick;
use crawlcraft_core::{ConsoleEntry, JsAudit, Rendering};

use crate::comparing::Comparing;
use crate::render::{Rendered, Renderer};
use crawlcraft_core::html::{self, Scanned, ScannedLink};
use crawlcraft_core::tabs::indexability_of;
use crawlcraft_core::{
    Analysis, AnalysisOptions, ArchiveFormat, ContentKind, CrawlConfig, Hreflang, Indexability, LinkKind, LinkList, LinkRecord, PageAudit, PageRecord,
    PathType, SitemapInfo, a11y, custom, image_size, sitemap, structured, urls,
};
use serde::{Deserialize, Serialize};
use url::Url;

use crate::auth;
use crate::cdp::{Gate, Pass};
use crate::charset;
use crate::export_name::CrawlNames;
use crate::fetch::{self, Failure, Fetched};
use crate::frontier::{Frontier, host_of};
use crate::overview::FilterCounts;
use crate::pdf;
use crate::robots::{Robots, Verdict};
use crate::serp_file::Snippet;
use crate::spelling::Checker;
use crate::throttle::{Answer, GaveUp, Throttle, Throttling};
use crate::warc::Warc;

/// How URLs get into the crawl: by following links from a start URL, or from an uploaded list.
/// Or no crawl at all, but titles and descriptions from a file, or a list the services are asked about.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum CrawlMode {
    #[default]
    Spider,
    List,
    Serp,
    Apis,
}

/// How [`Shared::started_at`] and [`Shared::modified_at`] are written.
pub(crate) const STARTED_AT: &str = "%Y-%m-%d %H:%M:%S";

impl CrawlMode {
    pub const ALL: [CrawlMode; 4] = [CrawlMode::Spider, CrawlMode::List, CrawlMode::Serp, CrawlMode::Apis];

    pub fn label(self) -> &'static str {
        match self {
            CrawlMode::Spider => "Spider",
            CrawlMode::List => "List",
            CrawlMode::Serp => "SERP",
            CrawlMode::Apis => "APIs",
        }
    }

    /// Whether the URLs come from an uploaded list.
    pub fn lists(self) -> bool {
        matches!(self, CrawlMode::List | CrawlMode::Apis)
    }
}

/// What reading an uploaded list did.
#[derive(Clone, Debug, Default)]
pub struct ListSummary {
    pub queued: usize,
    pub duplicates: usize,
    pub invalid: usize,
    /// URLs left out by the crawl limit.
    pub over_limit: usize,
}

/// What the spider is doing, as the status bar says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpiderState {
    Idle,
    Active,
    Paused,
}

impl SpiderState {
    pub fn label(self) -> &'static str {
        match self {
            SpiderState::Idle => "Idle",
            SpiderState::Active => "Active",
            SpiderState::Paused => "Paused",
        }
    }
}

/// Everything the crawl has found.
#[derive(Default)]
pub struct CrawlData {
    /// What the crawl found is shared, so the analysis can take a copy under the lock in an instant
    /// and work it out after. A change made meanwhile copies the pages first, or the few links it
    /// touches (see [`Session::analysis`]).
    pub records: Arc<Vec<PageRecord>>,
    pub index: HashMap<String, usize>,
    pub links: LinkList,
    /// Pages crawled but left out of the results by the Respect switches. They're saved with the
    /// crawl, count as crawled, can be crawled again, and their links count toward inlinks.
    pub left_out: Arc<Vec<PageRecord>>,
    /// What the XML sitemaps list (read when `crawl_sitemaps` is on).
    pub sitemaps: Arc<SitemapInfo>,
    /// The pages Google Analytics and Search Console gave numbers for in this session.
    pub visits: Arc<Known<PageNumbers>>,
    pub searches: Arc<Known<SearchNumbers>>,
    /// List mode: the uploaded URLs in upload order (for the order-keeping export).
    pub list_order: Vec<String>,
    /// Bumped on every change, so views can cache what they compute.
    pub generation: u64,
}

impl CrawlData {
    pub fn get(&self, url: &str) -> Option<&PageRecord> {
        self.index.get(url).and_then(|&i| self.records.get(i))
    }

    /// Changes a page, if it's still among the results.
    pub(crate) fn change(&mut self, url: &str, how: impl FnOnce(&mut PageRecord)) {
        let Some(&i) = self.index.get(url) else { return };
        if let Some(r) = Arc::make_mut(&mut self.records).get_mut(i) {
            how(r);
            self.generation += 1;
        }
    }

    /// Adds a page, in place of its earlier row if it has one.
    fn put(&mut self, mut record: PageRecord) {
        self.visits.show(&mut record);
        self.searches.show(&mut record);
        let records = Arc::make_mut(&mut self.records);
        if let Some(old) = self.index.get(&record.address).and_then(|&i| records.get_mut(i)) {
            // A loaded crawl has its numbers only on its rows.
            record.analytics = record.analytics.or_else(|| old.analytics.take());
            record.search = record.search.or_else(|| old.search.take());
            *old = record;
            return;
        }
        self.index.insert(record.address.clone(), records.len());
        records.push(record);
    }

    /// What `known` has about pages that weren't crawled.
    pub(crate) fn elsewhere<N: Numbers>(&self, known: &Known<N>) -> Known<N> {
        known.besides(self.records.iter().map(|r| r.address.as_str()))
    }

    /// Takes out a page's row, if it has one.
    fn drop_row(&mut self, url: &str) {
        if let Some(at) = self.index.remove(url) {
            Arc::make_mut(&mut self.records).remove(at);
            self.index.values_mut().filter(|i| **i > at).for_each(|i| *i -= 1);
        }
    }

    /// [`CrawlData::get`], or a page the Respect switches left out of the results.
    pub fn crawled(&self, url: &str) -> Option<&PageRecord> {
        self.get(url).or_else(|| self.left_out.iter().find(|r| r.address == url))
    }
}

/// Numbers for the status bar and the progress bar.
#[derive(Clone, Copy, Debug, Default)]
pub struct Progress {
    pub completed: usize,
    pub total: usize,
    pub average_rate: f64,
    pub current_rate: f64,
    pub elapsed_secs: u64,
}

impl Progress {
    pub fn remaining(&self) -> usize {
        self.total.saturating_sub(self.completed)
    }

    pub fn percent(&self) -> f32 {
        if self.total == 0 { 0.0 } else { self.completed as f32 * 100.0 / self.total as f32 }
    }
}

/// What a queued URL is fetched for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Role {
    Page,
    /// Read robots.txt for `Sitemap:` lines (or fall back to `/sitemap.xml`); `url` is the start URL.
    Discover,
    Sitemap,
    /// Not fetched at all: the services are asked about it.
    Unrequested,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Job {
    pub(crate) url: String,
    role: Role,
    pub(crate) depth: u32,
    internal: bool,
    /// Follow its links (internal HTML in scope).
    explore: bool,
    /// Redirects followed to reach it.
    hops: u32,
    /// Times it was already asked for without a usable answer.
    tries: u32,
}

#[cfg(test)]
impl Job {
    /// A page to ask for, as the frontier's tests need one.
    pub(crate) fn test_page(url: &str) -> Job {
        Job { url: url.to_string(), role: Role::Page, depth: 0, internal: true, explore: true, hops: 0, tries: 0 }
    }
}

pub(crate) struct Shared {
    pub(crate) data: CrawlData,
    queue: Frontier,
    pub(crate) seen: HashSet<String>,
    /// The URLs being fetched now.
    under_way: Vec<Job>,
    pub(crate) state: SpiderState,
    stop: bool,
    pub(crate) start: Option<Url>,
    pub(crate) mode: CrawlMode,
    pub(crate) config: CrawlConfig,
    /// The settings the crawl runs with, taken when it starts: a change made meanwhile waits for
    /// the next crawl, so one crawl never mixes two sets.
    run: Arc<CrawlConfig>,
    robots: HashMap<String, Arc<Robots>>,
    /// How often each origin failed to send its robots.txt.
    robots_failures: HashMap<String, u32>,
    /// Hosts that sent Strict-Transport-Security; a leading "." covers their subdomains too.
    hsts: HashSet<String>,
    /// Archive Website and Markdown: files that couldn't be saved, and the first reason.
    save_failures: usize,
    save_error: Option<String>,
    /// Which address owns each file saved by Archive Website and by Markdown, so two never share one.
    archive_paths: crawlcraft_core::archive::Paths,
    markdown_paths: crawlcraft_core::archive::Paths,
    /// The crawl's WARC file, once something was written. It has a lock of its own, so writing doesn't hold up the crawl.
    warc: Arc<Mutex<Option<Warc>>>,
    /// The WARC files of this crawl, by name: one more each time it went on after it was opened from a file.
    pub(crate) warc_names: Vec<String>,
    /// The cookies kept and sent back (Cookie Storage).
    cookies: crawlcraft_core::cookies::Jar,
    pub(crate) started: Option<Instant>,
    /// Wall-clock start of the crawl, "YYYY-MM-DD HH:MM:SS".
    pub(crate) started_at: Option<String>,
    /// When its results last changed.
    pub(crate) modified_at: Option<String>,
    /// The library folder and id the crawl is saved as, once it is in the library.
    pub(crate) in_library: Option<(std::path::PathBuf, String)>,
    /// Whether a scheduled task started the crawl.
    pub(crate) by_task: bool,
    /// When the crawl stopped or ran out of URLs; the clock stops there.
    pub(crate) ended: Option<Instant>,
    paused_for: Duration,
    paused_at: Option<Instant>,
    finished: VecDeque<Instant>,
    /// URL Rewriting, Include, Exclude, CDNs and subdomains, compiled when the crawl starts.
    pub(crate) rules: Arc<UrlRules>,
    /// Spelling & Grammar, with the settings and the dictionary of when the crawl started.
    pub(crate) checker: Arc<Checker>,
    /// The settings every page was last checked with, and the round that checks them again.
    pub(crate) checked_with: crawlcraft_core::spelling::SpellingConfig,
    pub(crate) recheck: Option<Arc<crate::proofing::Recheck>>,
    /// URLs queued at each crawl depth and on each host (for the Limits page).
    per_depth: HashMap<u32, u32>,
    per_host: HashMap<String, u32>,
    /// URLs queued per Limit by URL Path rule.
    per_path: HashMap<usize, u32>,
    /// The texts many links share, each kept once.
    pub(crate) texts: crate::links::Texts,
    /// Pages to ask the PageSpeed API about.
    pub(crate) pagespeed: crate::requests::Queue<String>,
    pub(crate) analytics: crate::analytics::Asked,
    pub(crate) search_console: crate::requests::Queue<crate::search_console::Part>,
    pub(crate) inspections: crate::requests::Queue<String>,
    pub(crate) majestic: crate::requests::Queue<String>,
    pub(crate) ahrefs: crate::requests::Queue<String>,
    pub(crate) moz: crate::requests::Queue<String>,
    /// AI prompts to run on pages.
    pub(crate) ai: crate::ai::Queues,
    /// Speed: the earliest the next request may start.
    next_slot: Option<Instant>,
    /// Auto Throttle: the hosts held back.
    throttle: Throttle,
    /// Why the crawl paused itself: every host with URLs left was given up on.
    unavailable: Vec<(String, GaveUp)>,
    /// Sites (as origins) whose password the person is still to be asked for, and all asked about.
    passwords_wanted: VecDeque<String>,
    passwords_asked: HashSet<String>,
    /// The Crawl Analysis steps that ran on these results; `None` before it has run.
    pub(crate) analysed: Option<BTreeSet<Step>>,
    /// URLs found and not crawled when the crawl was stopped; none when a file doesn't say.
    pub(crate) uncrawled: Option<usize>,
    /// URLs queued to be crawled again. Their old rows stay until the new ones are read.
    replacing: HashSet<String>,
}

/// How often a site in trouble is asked for its robots.txt before the crawl goes on without one.
const ROBOTS_TRIES: u32 = 3;

impl Shared {
    /// Counts a failed request for the robots.txt of `origin`; returns how many there were.
    fn robots_failed(&mut self, origin: &str) -> u32 {
        let n = self.robots_failures.entry(origin.to_string()).or_default();
        *n += 1;
        *n
    }

    pub(crate) fn new(config: CrawlConfig) -> Shared {
        Shared {
            data: CrawlData::default(),
            queue: Frontier::default(),
            uncrawled: Some(0),
            seen: HashSet::new(),
            under_way: Vec::new(),
            state: SpiderState::Idle,
            stop: false,
            start: None,
            mode: CrawlMode::Spider,
            config,
            run: Arc::default(),
            robots: HashMap::new(),
            robots_failures: HashMap::new(),
            hsts: HashSet::new(),
            save_failures: 0,
            save_error: None,
            archive_paths: Default::default(),
            warc: Default::default(),
            warc_names: Vec::new(),
            markdown_paths: Default::default(),
            cookies: crawlcraft_core::cookies::Jar::default(),
            started: None,
            started_at: None,
            modified_at: None,
            in_library: None,
            by_task: false,
            ended: None,
            paused_for: Duration::ZERO,
            paused_at: None,
            finished: VecDeque::new(),
            rules: Arc::new(UrlRules::default()),
            checker: Arc::default(),
            checked_with: Default::default(),
            recheck: None,
            per_depth: HashMap::new(),
            per_host: HashMap::new(),
            per_path: HashMap::new(),
            texts: Default::default(),
            pagespeed: Default::default(),
            analytics: Default::default(),
            search_console: Default::default(),
            inspections: Default::default(),
            majestic: Default::default(),
            ahrefs: Default::default(),
            moz: Default::default(),
            ai: Default::default(),
            next_slot: None,
            throttle: Throttle::default(),
            unavailable: Vec::new(),
            passwords_wanted: VecDeque::new(),
            passwords_asked: HashSet::new(),
            analysed: None,
            replacing: HashSet::new(),
        }
    }

    /// Runs Crawl Analysis on the results, with the steps given.
    fn analyse(&mut self, steps: BTreeSet<Step>) {
        self.analysed = Some(steps);
        self.data.generation += 1;
    }

    /// The crawl goes on, so what its analysis found no longer holds.
    fn forget_analysis(&mut self) {
        if self.analysed.take().is_some() {
            self.data.generation += 1;
        }
    }

    /// Has the person asked for the password of `u`'s site, once. What `config` had for it didn't do.
    fn want_password(&mut self, u: &Url, config: &CrawlConfig) {
        let had = |c: &CrawlConfig| auth::credential_for(&c.auth.credentials, u.as_str()).cloned();
        let site = u.origin().ascii_serialization();
        // Another page may have brought the right one while this one was under way.
        if had(config) == had(&self.config) && self.passwords_asked.insert(site.clone()) {
            self.passwords_wanted.push_back(site);
        }
    }

    /// Before going on with a crawl: one still going keeps its own settings, a finished one takes
    /// those set now.
    pub(crate) fn take_settings(&mut self) -> Result<(), String> {
        if self.state == SpiderState::Idle {
            let rules = compile_rules(&self.config)?;
            adopt_settings(self, rules);
        }
        Ok(())
    }

    /// The settings its workers and services start with. APIs mode reads no page, so it has no use for
    /// a browser, and what needs a crawled page or adds others isn't asked (Analytics, AI).
    fn settings_of_run(&self) -> Arc<CrawlConfig> {
        if self.mode != CrawlMode::Apis {
            return self.run.clone();
        }
        let mut c = (*self.run).clone();
        c.render.mode = crawlcraft_core::Rendering::TextOnly;
        c.analytics.enabled = false;
        c.search_console.matching.crawl_new = false;
        c.ai.prompts.clear();
        Arc::new(c)
    }

    /// Makes a finished crawl run again.
    pub(crate) fn reopen(&mut self) {
        if self.state == SpiderState::Idle {
            self.state = SpiderState::Active;
            self.stop = false;
            self.ended = None;
        }
    }

    /// The URLs still to be crawled, those being fetched first.
    pub(crate) fn left(&self) -> impl Iterator<Item = &Job> {
        self.under_way.iter().chain(self.queue.jobs())
    }

    /// The URLs the crawl knows of that are neither crawled nor left, such as sitemaps it read.
    pub(crate) fn also_seen(&self) -> Vec<String> {
        let crawled = self.data.records.iter().chain(self.data.left_out.iter()).map(|r| r.address.as_str());
        let known: HashSet<&str> = crawled.chain(self.left().map(|j| j.url.as_str())).collect();
        self.seen.iter().filter(|u| !known.contains(u.as_str())).cloned().collect()
    }

    /// Makes a crawl just read from a file one that is paused with `jobs` left, knowing the URLs
    /// `also_seen` as well. One whose URL rules can't be used stays finished.
    pub(crate) fn pause_with(&mut self, jobs: Vec<Job>, also_seen: Vec<String>) {
        let Ok(rules) = compile_rules(&self.config) else { return };
        adopt_settings(self, rules);
        // The links of the pages say more than the crawl queued: some were left alone.
        self.seen = self.data.records.iter().chain(self.data.left_out.iter()).map(|r| r.address.clone()).chain(also_seen).collect();
        self.uncrawled = self.uncrawled.map(|n| n.saturating_sub(jobs.len()));
        for j in &jobs {
            if !self.seen.insert(j.url.clone()) {
                self.replacing.insert(j.url.clone());
            } else if j.internal && j.role == Role::Page {
                count_queued(self, &j.url, j.depth);
            }
        }
        self.queue.extend(jobs);
        self.state = SpiderState::Paused;
        self.paused_at = self.ended.take();
    }

    fn pause(&mut self) {
        if self.state == SpiderState::Active {
            self.state = SpiderState::Paused;
            self.paused_at = Some(Instant::now());
        }
    }

    /// A URL's turn is over, whatever came of it.
    fn done(&mut self, job: &Job) {
        if let Some(at) = self.under_way.iter().position(|j| j.url == job.url && j.role == job.role) {
            self.under_way.swap_remove(at);
        }
        self.throttle.end(host_of(&job.url));
    }

    /// Queues addresses one of Google's services knows. One written without a scheme gets those the
    /// crawl met its host with.
    pub(crate) fn crawl_known(&mut self, addresses: &[String]) {
        let Some(start) = self.start.clone() else { return };
        let config = self.run.clone();
        let mut schemes: HashMap<String, BTreeSet<String>> = HashMap::new();
        let met = self.data.records.iter().filter_map(|r| Url::parse(&r.address).ok()).chain([start.clone()]);
        for u in met.filter(|u| matches!(u.scheme(), "http" | "https")) {
            let host = u[url::Position::BeforeHost..url::Position::AfterPort].to_string();
            schemes.entry(host).or_default().insert(u.scheme().to_string());
        }
        let https = BTreeSet::from(["https".to_string()]);
        for a in addresses {
            let host = a.split('/').next().unwrap_or_default();
            let full =
                if a.contains("://") { vec![a.clone()] } else { schemes.get(host).unwrap_or(&https).iter().map(|scheme| format!("{scheme}://{a}")).collect() };
            for u in full.iter().filter_map(|a| Url::parse(a).ok()) {
                if self.rules.is_internal(&start, &u) {
                    enqueue(self, Found { url: &u, kind: LinkKind::Sitemap, follow: true, depth: 1, hops: 0 }, &config, &start);
                }
            }
        }
    }

    /// No API is being asked about a page.
    fn apis_idle(&self) -> bool {
        self.pagespeed.idle()
            && self.analytics.queue.idle()
            && self.search_console.idle()
            && self.inspections.idle()
            && self.majestic.idle()
            && self.ahrefs.idle()
            && self.moz.idle()
            && self.ai.idle()
    }

    pub(crate) fn finish_if_done(&mut self) -> bool {
        if self.state == SpiderState::Active && self.under_way.is_empty() && self.queue.is_empty() && self.apis_idle() {
            self.end();
            self.pagespeed.dismiss();
            self.analytics.queue.dismiss();
            self.search_console.dismiss();
            self.inspections.dismiss();
            self.majestic.dismiss();
            self.ahrefs.dismiss();
            self.moz.dismiss();
            self.ai.all().for_each(crate::requests::Queue::dismiss);
            self.replacing.clear();
            self.state = SpiderState::Idle;
        }
        self.state == SpiderState::Idle
    }

    /// Notes that the crawl is over, once.
    fn end(&mut self) {
        if self.ended.is_none() {
            self.ended = Some(Instant::now());
            if self.run.crawl_analysis.auto && !self.data.records.is_empty() {
                let steps = self.run.crawl_analysis.steps();
                self.analyse(steps);
            }
        }
    }
}

/// One crawl and its settings. Cheap to share between threads through its handle.
pub struct Session {
    pub(crate) shared: Arc<Mutex<Shared>>,
    workers: Vec<JoinHandle<()>>,
    /// The browser of the crawl while it runs; stopping the crawl ends its pages' waits. Weak, so that the
    /// browser closes once the workers are gone, as before.
    renderer: Weak<Renderer>,
    /// Ends the requests of the workers at a stop.
    over: Arc<AtomicBool>,
    analysis: (u64, Arc<Analysis>),
    /// When the analysis was last worked out, to space the recounts out during a crawl.
    analysed_at: Option<Instant>,
    comparing: Comparing,
    counts: (u64, Arc<FilterCounts>),
    /// The segment the tables, counts and exports show.
    pick: Pick,
    /// What a comparison with another crawl found.
    changes: Option<ShownChanges>,
    pub(crate) keywords: crate::keywords::Asking,
}

/// During a crawl every finished URL changes the data; the cross-page analysis and the filter
/// counts are worked out again at most this often, so the window stays responsive on big sites.
const RECOUNT_EVERY: Duration = Duration::from_secs(1);

/// What the cross-page analysis is worked out from, as it was at one generation of the data.
/// Taken under the lock and then used without it.
struct AnalysisInput {
    generation: u64,
    config: CrawlConfig,
    options: AnalysisOptions,
    records: Arc<Vec<PageRecord>>,
    left_out: Arc<Vec<PageRecord>>,
    links: LinkList,
    sitemaps: Arc<SitemapInfo>,
    visits_read: bool,
    searches_read: bool,
}

impl AnalysisInput {
    /// The cross-page analysis, with the custom searches and the segments.
    fn compute(self) -> Analysis {
        let mut a = Analysis::compute_with(&self.records, &self.left_out, &self.links, &self.sitemaps, self.options);
        (a.visits_read, a.searches_read) = (self.visits_read, self.searches_read);
        a.with_custom(&self.config).with_segments(&self.records, &self.config.segments, &self.config.thresholds)
    }
}

impl Default for Session {
    fn default() -> Self {
        Session::new(CrawlConfig::default())
    }
}

impl Session {
    pub fn new(config: CrawlConfig) -> Session {
        // Each session counts its generations from a number of its own, so what a view kept about
        // one session is never taken for another's.
        static SESSIONS: AtomicU64 = AtomicU64::new(0);
        let mut shared = Shared::new(config);
        shared.data.generation = SESSIONS.fetch_add(1, Ordering::Relaxed) << 32;
        Session {
            shared: Arc::new(Mutex::new(shared)),
            workers: Vec::new(),
            over: Arc::default(),
            renderer: Weak::new(),
            analysis: (u64::MAX, Arc::new(Analysis::default())),
            analysed_at: None,
            comparing: Comparing::default(),
            counts: (u64::MAX, Arc::new(FilterCounts::default())),
            pick: Pick::All,
            changes: None,
            keywords: Default::default(),
        }
    }

    pub(crate) fn lock(&self) -> MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn config(&self) -> CrawlConfig {
        self.lock().config.clone()
    }

    /// Reads the crawl configuration under the lock, without copying it.
    pub fn with_config<R>(&self, f: impl FnOnce(&CrawlConfig) -> R) -> R {
        f(&self.lock().config)
    }

    pub fn set_config(&mut self, config: CrawlConfig) {
        let mut s = self.shared.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        self.pick = self.pick.carried(&s.config.segments, &config.segments);
        // Settings the reports read: a change makes the views work them out again.
        let reread = s.config.thresholds != config.thresholds
            || s.config.segments != config.segments
            || AnalysisOptions::from(&s.config) != AnalysisOptions::from(&config);
        s.config = config;
        if reread {
            s.data.generation += 1;
            // Also during a crawl: no report may still follow the old options.
            self.analysed_at = None;
        }
    }

    pub fn state(&self) -> SpiderState {
        self.lock().state
    }

    pub fn start_url(&self) -> Option<String> {
        self.lock().start.as_ref().map(|u| u.to_string())
    }

    /// When the crawl started ("YYYY-MM-DD HH:MM:SS"), if one has.
    pub fn started_at(&self) -> Option<String> {
        self.lock().started_at.clone()
    }

    /// What an export's file name can say about the crawl.
    pub fn names(&self) -> CrawlNames {
        let (start, mode, started, saved) = {
            let s = self.lock();
            (s.start.clone(), s.mode, s.started_at.clone(), s.in_library.clone())
        };
        let entry = saved.and_then(|(dir, id)| crate::library::entry(&dir, &id));
        let given = entry.as_ref().filter(|e| e.is_named()).map(|e| e.name.clone());
        CrawlNames {
            domain: match (mode, &start) {
                (CrawlMode::List | CrawlMode::Serp | CrawlMode::Apis, Some(_)) => mode.label().to_lowercase(),
                (_, start) => start.as_ref().and_then(Url::host_str).unwrap_or_default().to_string(),
            },
            name: given.or_else(|| start.map(|u| crate::export_name::crawl_name(u.as_str()))).unwrap_or_default(),
            project: entry.and_then(|e| e.project).unwrap_or_default(),
            started: started.and_then(|t| chrono::NaiveDateTime::parse_from_str(&t, STARTED_AT).ok()).unwrap_or_else(|| chrono::Local::now().naive_local()),
        }
    }

    /// Reads the crawl data under the lock.
    pub fn with_data<R>(&self, f: impl FnOnce(&CrawlData) -> R) -> R {
        f(&self.lock().data)
    }

    pub fn generation(&self) -> u64 {
        self.lock().data.generation
    }

    /// Cross-page analysis, recomputed when the data changed: at once when no crawl runs, and
    /// at most every [`RECOUNT_EVERY`] while one does. The lock is held only to copy the handles
    /// of what it reads (`analysis_input`); the work runs while the workers go on.
    pub fn analysis(&mut self) -> Arc<Analysis> {
        let (mut g, active, settled) = {
            let s = self.lock();
            (s.data.generation, s.state == SpiderState::Active, s.ai.idle())
        };
        if !active && self.comparing.news(settled) {
            let mut s = self.lock();
            s.data.generation += 1;
            g = s.data.generation;
        }
        let due = !active || self.analysed_at.is_none_or(|t| t.elapsed() >= RECOUNT_EVERY);
        if self.analysis.0 != g && due {
            let input = self.analysis_input();
            let wanted = input.options.steps.contains(&Step::Content);
            let (semantic, pending) = if wanted { self.comparing.look(&input.records, &input.options.embeddings, settled) } else { Default::default() };
            let (generation, mut a) = (input.generation, input.compute());
            (a.semantic, a.semantic_pending) = (semantic, pending);
            a.pick = self.pick;
            a.changes = self.changes.clone();
            // Keyed by the generation it was worked out from: once the data has moved on, the next
            // call sees the mismatch and works it out again. Only this thread touches the cache.
            self.analysis = (generation, Arc::new(a));
            self.analysed_at = Some(Instant::now());
        }
        self.analysis.1.clone()
    }

    /// Has the pages' embeddings compared on a thread of their own, as their number may take
    /// minutes. Their filters and columns are empty until then.
    pub fn compare_beside(&mut self) {
        self.comparing.beside = true;
    }

    /// Whether embeddings are being compared.
    pub fn is_comparing(&self) -> bool {
        self.comparing.running()
    }

    /// Copies, under one short lock, what the analysis and the counts read. The pages and links are
    /// only shared here, not copied; a change made while they are in use copies what it touches.
    fn analysis_input(&self) -> AnalysisInput {
        let s = self.lock();
        let config = s.config.clone();
        let steps = s.analysed.clone().unwrap_or_default();
        AnalysisInput {
            generation: s.data.generation,
            options: AnalysisOptions { steps, ..AnalysisOptions::from(&config) },
            records: Arc::clone(&s.data.records),
            left_out: Arc::clone(&s.data.left_out),
            links: s.data.links.clone(),
            sitemaps: Arc::clone(&s.data.sitemaps),
            visits_read: s.data.visits.read,
            searches_read: s.data.searches.read,
            config,
        }
    }

    /// The data generation the views show: the one the current analysis was worked out from.
    /// Views key their caches on it, so during a crawl they refresh with the analysis.
    pub fn view_generation(&mut self) -> u64 {
        self.analysis();
        // The segment shown is part of it: 252 choices at most fit below a generation's step.
        let pick = match self.pick {
            Pick::All => 0,
            Pick::Unsegmented => 1,
            Pick::One(i) => u64::from(i) + 2,
        };
        self.analysis.0.wrapping_mul(256).wrapping_add(pick)
    }

    /// The segment the tables, counts and exports show.
    pub fn pick(&self) -> Pick {
        self.pick
    }

    /// Shows only the URLs of one segment, or the whole crawl again.
    pub fn show_segment(&mut self, pick: Pick) {
        self.analysis();
        self.pick = pick;
        Arc::make_mut(&mut self.analysis.1).pick = pick;
    }

    /// Fills the Change Detection tab with what a comparison found.
    pub fn show_changes(&mut self, changes: Option<ShownChanges>) {
        self.analysis();
        if self.changes.is_some() || changes.is_some() {
            Arc::make_mut(&mut self.analysis.1).changes.clone_from(&changes);
            self.changes = changes;
        }
    }

    /// The analysis and counts of the whole crawl, whichever segment is shown.
    pub fn whole(&mut self) -> (Arc<Analysis>, Arc<FilterCounts>) {
        self.in_segment(Pick::All, |s| (s.analysis(), s.filter_counts()))
    }

    /// What `f` does with `pick` shown; what was shown before is shown again after it.
    pub(crate) fn in_segment<T>(&mut self, pick: Pick, f: impl FnOnce(&mut Session) -> T) -> T {
        let before = self.pick;
        self.show_segment(pick);
        let done = f(self);
        self.show_segment(before);
        done
    }

    /// The names of the custom searches and of the extractors, as configured.
    pub fn custom_names(&self) -> [Vec<String>; 2] {
        let s = self.lock();
        [s.config.custom_searches.iter().map(|c| c.name.clone()).collect(), s.config.extractors.iter().map(|e| e.name.clone()).collect()]
    }

    /// The URLs found and not crawled yet, nearest the start first: depth and address.
    pub fn queued(&self) -> Vec<(u32, String)> {
        let mut urls: Vec<_> = self.lock().queue.jobs().map(|j| (j.depth, j.url.clone())).collect();
        urls.sort_by_key(|(depth, _)| *depth);
        urls
    }

    /// How many records each tab's filters hold, recomputed with the analysis.
    pub fn filter_counts(&mut self) -> Arc<FilterCounts> {
        // The generation first, then the analysis it names: the view generation may work the
        // analysis out again, so taking the analysis first could pair it with a newer generation.
        let g = self.view_generation();
        if self.counts.0 != g {
            let a = Arc::clone(&self.analysis.1);
            let input = self.analysis_input();
            let c = FilterCounts::compute(&input.records, &a, &input.config.thresholds);
            self.counts = (g, Arc::new(c));
        }
        self.counts.1.clone()
    }

    /// How many URLs were found and not crawled when the crawl stopped or paused; unknown for a
    /// crawl opened from a file that doesn't say.
    pub fn uncrawled(&self) -> Option<usize> {
        let s = self.lock();
        s.uncrawled.map(|n| n + s.left().count())
    }

    pub fn progress(&self) -> Progress {
        let mut s = self.lock();
        let clock = s.ended.unwrap_or_else(Instant::now);
        let now = Instant::now();
        while s.finished.front().is_some_and(|t| now.duration_since(*t) > Duration::from_secs(5)) {
            s.finished.pop_front();
        }
        let paused = s.paused_for + s.paused_at.map(|p| clock.duration_since(p)).unwrap_or_default();
        let elapsed = s.started.map(|t| clock.duration_since(t).saturating_sub(paused)).unwrap_or_default();
        let completed = s.data.records.len() + s.data.left_out.len();
        let secs = elapsed.as_secs_f64();
        let active = s.state == SpiderState::Active;
        Progress {
            completed,
            total: s.seen.len().max(completed),
            average_rate: if secs > 0.0 { completed as f64 / secs } else { 0.0 },
            current_rate: if active { s.finished.len() as f64 / 5.0 } else { 0.0 },
            elapsed_secs: elapsed.as_secs(),
        }
    }

    /// The page's saved copy in the website archive, when archiving is on. Only one a browser opens:
    /// a name the site chose (`/setup.command`) can make the system run the file.
    pub fn archived(&self, url: &str) -> Option<std::path::PathBuf> {
        let s = self.lock();
        let r = &s.config.render;
        if !r.archive || r.archive_format != ArchiveFormat::Files || r.archive_folder.trim().is_empty() || !s.data.get(url)?.is_html() {
            return None;
        }
        // A crawl opened from a file doesn't have the paths it was saved under.
        let path = s.archive_paths.of(url).map(Into::into).or_else(|| Some(crawlcraft_core::archive::path_for(&Url::parse(url).ok()?, true)))?;
        let opens = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("html") || e.eq_ignore_ascii_case("htm"));
        let file = std::path::Path::new(&r.archive_folder).join(path);
        (opens && file.is_file()).then_some(file)
    }

    /// Copies what Archive Website saved of this crawl to `folder`; returns how many files. `replace` lets it write
    /// into a folder that holds files.
    pub(crate) fn write_archive(&self, folder: &std::path::Path, replace: bool) -> Result<usize, String> {
        let (from, warc, files) = {
            let s = self.lock();
            let r = &s.config.render;
            if !r.archive || r.archive_folder.trim().is_empty() {
                return Err("This export needs Archive Website: switch it on in Configuration › Spider › Rendering before the crawl".into());
            }
            let files: Vec<PathBuf> = if r.archive_format == ArchiveFormat::Warc {
                s.warc_names.iter().filter(|n| crate::warc::is_name(n)).map(PathBuf::from).collect()
            } else {
                // A crawl opened from a file doesn't have the paths it was saved under: they are given again in the same order.
                let mut paths = s.archive_paths.clone();
                for r in s.data.records.iter().filter(|r| r.status_code / 100 == 2) {
                    if let Ok(url) = Url::parse(&r.address) {
                        paths.claim(url.as_str(), crawlcraft_core::archive::path_for(&url, r.is_html()));
                    }
                }
                paths.all().map(PathBuf::from).collect()
            };
            (PathBuf::from(&r.archive_folder), s.warc.clone(), files)
        };
        // Held, so that nothing is added to a file that is being copied.
        let _writing = lock(&warc);
        let files: Vec<PathBuf> = files.into_iter().filter(|f| from.join(f).is_file()).collect();
        if files.is_empty() {
            return Err(format!("The archive folder {} has nothing of this crawl", from.display()));
        }
        crate::bulk::new_folder(folder, replace)?;
        // A file copied over itself would be emptied.
        if folder.canonicalize().ok() == from.canonicalize().ok() {
            return Err(format!("{} is the archive itself: choose another folder", folder.display()));
        }
        for file in &files {
            let to = folder.join(file);
            let copied = to.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::copy(from.join(file), &to));
            copied.map_err(|e| format!("Couldn't write {}: {e}", to.display()))?;
        }
        Ok(files.len())
    }

    /// Archive Website and Markdown: how many files couldn't be saved in this crawl, and the first
    /// reason.
    pub fn save_problem(&self) -> Option<(usize, String)> {
        let s = self.lock();
        s.save_error.clone().map(|e| (s.save_failures, e))
    }

    /// The mode of the current (or last) crawl.
    pub fn mode(&self) -> CrawlMode {
        self.lock().mode
    }

    /// Whether the settings' patterns all compile. Asked before a command drops results, so a bad
    /// pattern (as in a loaded profile) doesn't cost the crawl that is open.
    fn check_rules(&self) -> Result<UrlRules, String> {
        compile_rules(&self.lock().config)
    }

    /// Starts crawling from `input` (what was typed in the address field).
    pub fn start(&mut self, input: &str) -> Result<(), String> {
        if self.state() == SpiderState::Active {
            return Err("Pause or stop the crawl before starting a new crawl".into());
        }
        let start = urls::parse_start(input).ok_or_else(|| format!("\"{input}\" isn't a web address that can be crawled."))?;
        self.check_rules()?;
        self.clear();
        {
            let mut s = self.lock();
            begin(&mut s, CrawlMode::Spider, &start)?;
            let start = s.rules.rewrite(&start);
            s.start = Some(start.clone());
            let key = urls::key(&start);
            s.seen.insert(key.clone());
            s.queue.push_back(Job { url: key.clone(), role: Role::Page, depth: 0, internal: true, explore: true, hops: 0, tries: 0 });
            if s.config.crawl_sitemaps && s.config.auto_discover_sitemaps {
                s.queue.push_back(Job { url: key, role: Role::Discover, depth: 0, internal: true, explore: false, hops: 0, tries: 0 });
            }
            if s.config.crawl_sitemaps && s.config.crawl_these_sitemaps {
                let listed: Vec<Url> = s.config.sitemap_urls.iter().filter_map(|l| Url::parse(l.trim()).ok()).collect();
                for u in listed {
                    let key = urls::key(&u);
                    if s.seen.insert(key.clone()) {
                        s.queue.push_back(Job { url: key, role: Role::Sitemap, depth: 0, internal: true, explore: false, hops: 0, tries: 0 });
                    }
                }
            }
        }
        self.spawn_workers()?;
        Ok(())
    }

    /// List mode: crawls the URLs in `text` (one a line, or a CSV export) and nothing they link
    /// to: the crawl depth is limited to 0, as the modelled program sets it for a list. Redirects
    /// and canonicals are followed only with `always_follow_redirects`/`always_follow_canonicals`.
    pub fn start_list(&mut self, text: &str) -> Result<ListSummary, String> {
        self.start_listed(text, CrawlMode::List)
    }

    /// APIs mode: puts the URLs in `text` in the results without a request to them, and asks the
    /// connected services about each.
    pub fn ask_apis(&mut self, text: &str) -> Result<ListSummary, String> {
        self.has_service()?;
        self.start_listed(text, CrawlMode::Apis)
    }

    /// [`Session::ask_apis`] for the URLs the XML sitemaps in `text` list; the sitemaps are downloaded.
    pub fn ask_apis_sitemap(&mut self, text: &str) -> Result<usize, String> {
        self.has_service()?;
        self.start_listed_sitemaps(text, CrawlMode::Apis)
    }

    /// Fails when no service that APIs mode asks is on.
    fn has_service(&self) -> Result<(), String> {
        let c = self.config();
        let on = [c.search_console.enabled, c.pagespeed.enabled, c.majestic.enabled, c.ahrefs.enabled, c.moz.enabled];
        if on.contains(&true) { Ok(()) } else { Err("Turn on a service first, under Configuration › API Access".into()) }
    }

    fn start_listed(&mut self, text: &str, mode: CrawlMode) -> Result<ListSummary, String> {
        if self.state() == SpiderState::Active {
            return Err("Pause or stop the crawl before starting a new list crawl".into());
        }
        let list = urls::read_url_list(text);
        let Some(first) = list.urls.first().cloned() else {
            return Err("No valid URLs found".into());
        };
        self.check_rules()?;
        self.clear();
        let mut summary = ListSummary { duplicates: list.duplicates, invalid: list.invalid.len(), ..Default::default() };
        {
            let mut s = self.lock();
            begin(&mut s, mode, &first)?;
            let max = s.config.max_urls;
            for u in &list.urls {
                if max > 0 && s.seen.len() >= max {
                    summary.over_limit += 1;
                    continue;
                }
                queue_listed(&mut s, u);
                summary.queued += 1;
            }
            let config = s.config.clone();
            for entry in sitemap::in_text(text).into_iter().flat_map(|sm| sm.entries) {
                if let Ok(page) = Url::parse(&entry.loc) {
                    note_versions(&mut s, urls::key(&page), &entry.hreflang, &config, &first);
                }
            }
        }
        self.spawn_workers()?;
        Ok(summary)
    }

    /// List mode from XML sitemaps: reads each sitemap in `text` (and the sitemaps an index lists),
    /// then crawls the URLs they list, as [`Session::start_list`] does. Returns how many sitemaps
    /// were queued.
    pub fn start_sitemap_list(&mut self, text: &str) -> Result<usize, String> {
        self.start_listed_sitemaps(text, CrawlMode::List)
    }

    fn start_listed_sitemaps(&mut self, text: &str, mode: CrawlMode) -> Result<usize, String> {
        if self.state() == SpiderState::Active {
            return Err("Pause or stop the crawl before starting a new sitemap crawl".into());
        }
        let list = urls::read_url_list(text);
        let Some(first) = list.urls.first().cloned() else {
            return Err("No valid URLs found".into());
        };
        self.check_rules()?;
        self.clear();
        {
            let mut s = self.lock();
            begin(&mut s, mode, &first)?;
            for u in &list.urls {
                let key = urls::key(u);
                if s.seen.insert(key.clone()) {
                    s.queue.push_back(Job { url: key, role: Role::Sitemap, depth: 0, internal: true, explore: false, hops: 0, tries: 0 });
                }
            }
        }
        self.spawn_workers()?;
        Ok(list.urls.len())
    }

    /// SERP mode: puts the pages of a file, with their titles and descriptions, in the place of the
    /// crawl. Nothing is requested.
    pub fn show_snippets(&mut self, snippets: Vec<Snippet>) {
        self.clear();
        let mut s = self.lock();
        s.mode = CrawlMode::Serp;
        s.start = snippets.first().and_then(|p| Url::parse(&p.url).ok());
        let now = Instant::now();
        (s.started, s.ended) = (Some(now), Some(now));
        s.started_at = Some(chrono::Local::now().format(STARTED_AT).to_string());
        s.modified_at = s.started_at.clone();
        for p in snippets {
            let filled = |text: String| Some(text).filter(|t| !t.is_empty()).into_iter().collect();
            s.seen.insert(p.url.clone());
            s.data.put(PageRecord {
                kind: ContentKind::Html,
                status_code: 200,
                status: "OK".into(),
                indexability: Indexability::Indexable,
                titles: filled(p.title),
                meta_descriptions: filled(p.description),
                ..PageRecord::new(p.url, true, 0)
            });
        }
        s.data.generation += 1;
    }

    fn spawn_workers(&mut self) -> Result<(), String> {
        let config = self.lock().settings_of_run();
        match browser_for(&config) {
            Ok(renderer) => self.man(&config, renderer),
            Err(e) => {
                let mut s = self.lock();
                s.state = SpiderState::Idle;
                s.queue.clear();
                s.replacing.clear();
                s.ended = Some(Instant::now());
                return Err(e);
            }
        }
        Ok(())
    }

    /// Starts the workers of the crawl and of the services it asks.
    fn man(&mut self, config: &CrawlConfig, renderer: Option<Arc<Renderer>>) {
        self.renderer = renderer.as_ref().map_or_else(Weak::new, Arc::downgrade);
        crate::pagespeed::join_crawl(&self.shared, config);
        crate::analytics::join_crawl(&self.shared, config);
        crate::search_console::join_crawl(&self.shared, config);
        crate::url_inspection::join_crawl(&self.shared, config);
        crate::majestic::join_crawl(&self.shared, config);
        crate::ahrefs::join_crawl(&self.shared, config);
        crate::moz::join_crawl(&self.shared, config);
        crate::ai::join_crawl(&self.shared, config);
        // Without a stop in between, a worker of the last run may still be there and take one of the new jobs, so it
        // must hear the next stop too.
        if self.over.load(Ordering::Relaxed) {
            self.over = Arc::default();
        }
        let threads = config.max_threads.clamp(1, 32);
        for _ in 0..threads {
            let shared = self.shared.clone();
            let (renderer, over) = (renderer.clone(), self.over.clone());
            self.workers.push(std::thread::spawn(move || worker(shared, renderer, over)));
        }
    }

    pub fn pause(&self) {
        self.lock().pause();
    }

    /// The hosts that made the crawl pause itself, and why each isn't asked any more.
    pub fn unavailable(&self) -> Vec<(String, GaveUp)> {
        self.lock().unavailable.clone()
    }

    /// What Auto Throttle is doing, if any host is held back (or was until just now).
    pub fn throttling(&self) -> Option<Throttling> {
        let s = self.lock();
        if s.state == SpiderState::Idle { None } else { s.throttle.status(Instant::now()) }
    }

    /// Goes on with a paused crawl. One read from a file needs its workers first; when they can't
    /// start, it stays paused.
    pub fn resume(&mut self) -> Result<(), String> {
        if self.state() == SpiderState::Paused && self.workers.iter().all(JoinHandle::is_finished) {
            let config = {
                let mut s = self.lock();
                // Passwords and keys aren't in the file: they are those given since.
                s.run = Arc::new((*s.run).clone().with_private_of(&s.config));
                s.settings_of_run()
            };
            let renderer = browser_for(&config)?;
            self.workers.clear();
            self.man(&config, renderer);
        }
        let mut s = self.lock();
        if s.state == SpiderState::Paused {
            s.state = SpiderState::Active;
            s.forget_analysis();
            // After a pause the crawl made itself (it had nothing left but hosts given up on), every host
            // gets a fresh start. After a manual pause the holds stay, so a host that asked for a wait still gets it.
            if !s.unavailable.is_empty() {
                s.unavailable.clear();
                s.throttle.forget(None);
            }
            let mut run = (*s.run).clone();
            run.take_speed(&s.config);
            s.run = Arc::new(run);
            if let Some(p) = s.paused_at.take() {
                s.paused_for += p.elapsed();
            }
        }
        Ok(())
    }

    /// Crawl Analysis › Start: fills the filters that need the whole crawl. Returns how many steps
    /// ran. The views work them out when they're next shown.
    pub fn analyse(&mut self) -> Result<usize, String> {
        let mut s = self.lock();
        if s.state == SpiderState::Active {
            return Err("Pause or stop the crawl before analysing it".into());
        }
        if s.data.records.is_empty() {
            return Err("There is no crawl to analyse".into());
        }
        let steps = s.config.crawl_analysis.steps();
        s.analyse(steps);
        Ok(s.analysed.as_ref().map_or(0, BTreeSet::len))
    }

    /// Whether Crawl Analysis has run on these results.
    pub fn analysed(&self) -> bool {
        self.lock().analysed.is_some()
    }

    /// Stops the workers and waits for them.
    pub fn stop(&mut self) {
        {
            let mut s = self.lock();
            s.stop = true;
            s.pagespeed.cancel();
            s.analytics.queue.cancel();
            s.search_console.cancel();
            s.inspections.cancel();
            s.majestic.cancel();
            s.ahrefs.cancel();
            s.moz.cancel();
            s.ai.all().for_each(crate::requests::Queue::cancel);
            if let Some(r) = s.recheck.take() {
                r.cancel();
                s.data.generation += 1;
            }
        }
        if let Some(r) = self.renderer.upgrade() {
            r.cancel();
        }
        // The workers don't wait for the answers under way, so they end soon.
        self.over.store(true, Ordering::Relaxed);
        for w in self.workers.drain(..) {
            let _ = w.join();
        }
        let mut s = self.lock();
        if s.state != SpiderState::Idle {
            s.end();
        }
        // A pause that the stop ends is over at the stop, as resume() would have it.
        let ended = s.ended.unwrap_or_else(Instant::now);
        if let Some(p) = s.paused_at.take() {
            s.paused_for += ended.duration_since(p);
        }
        s.state = SpiderState::Idle;
        let left = s.left().count();
        s.uncrawled = s.uncrawled.map(|n| n + left);
        s.queue.clear();
        s.replacing.clear();
        s.under_way.clear();
    }

    /// Stops and forgets the crawl.
    pub fn clear(&mut self) {
        self.pick = Pick::All;
        self.stop();
        let config = self.lock().config.clone();
        let generation = self.lock().data.generation + 1;
        let mut s = self.lock();
        *s = Shared::new(config);
        s.data.generation = generation;
    }

    /// Takes crawled URLs out of the results, with the links found on them. They stay known, so
    /// the crawl doesn't fetch them again. Returns how many were removed.
    pub fn remove(&mut self, addresses: &[String]) -> Result<usize, String> {
        let mut s = self.lock();
        if s.state == SpiderState::Active {
            return Err("Pause or stop the crawl before removing URLs".into());
        }
        let gone: HashSet<&str> = addresses.iter().map(String::as_str).collect();
        let n = take_out(&mut s.data, &gone);
        Ok(n)
    }

    /// Puts another title and description on a crawled page; the tables and reports then have them.
    pub fn set_snippet(&mut self, url: &str, title: &str, description: &str) {
        let put = |texts: &mut Vec<String>, text: &str| match texts.first_mut() {
            Some(first) => first.replace_range(.., text),
            None if text.is_empty() => {}
            None => texts.push(text.to_string()),
        };
        self.lock().data.change(url, |r| {
            put(&mut r.titles, title);
            put(&mut r.meta_descriptions, description);
        });
    }

    /// The next site (as an origin) the crawl needs a user name and password for. Each is named once.
    pub fn password_wanted(&self) -> Option<String> {
        self.lock().passwords_wanted.pop_front()
    }

    /// Keeps the password for a site the crawl asked about, and crawls the URLs it refused again.
    pub fn give_password(&mut self, login: Credential) -> Result<usize, String> {
        let refused: Vec<String> = {
            let s = &mut *self.lock();
            let site = login.target.clone();
            for c in [&mut s.config, &mut *Arc::make_mut(&mut s.run)] {
                c.auth.credentials.retain(|c| !c.target.trim().eq_ignore_ascii_case(&site));
                c.auth.credentials.push(login.clone());
            }
            // Asked again if it turns out to be wrong.
            s.passwords_asked.remove(&site);
            // Its robots.txt may have been refused too.
            s.robots.remove(&site);
            let of_site = |r: &&PageRecord| r.status_code == 401 && Url::parse(&r.address).is_ok_and(|u| u.origin().ascii_serialization() == site);
            s.data.records.iter().chain(s.data.left_out.iter()).filter(of_site).map(|r| r.address.clone()).collect()
        };
        self.respider(&refused)
    }

    /// Crawls the given URLs again, at the depth they were found at, and replaces their results.
    /// Links found on them that weren't seen yet are crawled too. Returns how many were queued.
    pub fn respider(&mut self, addresses: &[String]) -> Result<usize, String> {
        let (queued, woke) = {
            let mut s = self.lock();
            if s.start.is_none() || matches!(s.mode, CrawlMode::Serp | CrawlMode::Apis) {
                return Err("There is no crawl to crawl URLs again in".into());
            }
            s.take_settings()?;
            let mut jobs: Vec<Job> = Vec::new();
            for a in addresses {
                let Some(r) = s.data.crawled(a) else { continue };
                // A malformed address can't be requested; its row (and the reason) stays as is.
                // One already queued to be crawled again is left to that crawl.
                if Url::parse(&r.address).is_err() || s.replacing.contains(&r.address) {
                    continue;
                }
                let job = Job { url: r.address.clone(), role: Role::Page, depth: r.crawl_depth, internal: r.internal, explore: true, hops: 0, tries: 0 };
                // The old rows stay until the new ones are read, so a stop or a browser that won't start loses nothing.
                s.replacing.insert(job.url.clone());
                jobs.push(job);
            }
            for j in &jobs {
                s.throttle.forget(Some(host_of(&j.url)));
            }
            let n = jobs.len();
            if n > 0 {
                s.forget_analysis();
            }
            s.queue.extend(jobs);
            // While only API requests are left, the state is Active but no worker may be there.
            let woke = n > 0 && (s.state == SpiderState::Idle || self.workers.iter().all(std::thread::JoinHandle::is_finished));
            if woke {
                s.reopen();
            }
            (n, woke)
        };
        if woke {
            // The last crawl's workers have finished (or are about to); start fresh ones.
            self.workers.retain(|w| !w.is_finished());
            self.spawn_workers()?;
        }
        Ok(queued)
    }

    /// Blocks until the crawl finishes (for the CLI). One that paused itself is stopped, since
    /// nobody is there to resume it; [`Session::unavailable`] then says why.
    pub fn wait(&mut self, mut on_tick: impl FnMut(Progress)) {
        let _: Option<()> = self.wait_unless(|p, _| {
            on_tick(p);
            None
        });
    }

    /// As [`Session::wait`], but once `asked` gives something, the crawl is paused and that is
    /// returned. `asked` hears whether URLs are left: without any, the crawl is as good as done, and
    /// goes on to its end.
    pub(crate) fn wait_unless<T>(&mut self, mut asked: impl FnMut(Progress, bool) -> Option<T>) -> Option<T> {
        while self.state() != SpiderState::Idle {
            std::thread::sleep(Duration::from_millis(250));
            let left = |s: &Session| s.lock().left().next().is_some();
            if let Some(t) = asked(self.progress(), left(self)) {
                self.pause();
                if left(self) {
                    return Some(t);
                }
                // Its last URLs came in just then. Its workers are there, so this can't fail.
                let _ = self.resume();
            }
            if !self.unavailable().is_empty() {
                self.stop();
            }
        }
        for w in self.workers.drain(..) {
            let _ = w.join();
        }
        None
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The browser a crawl with these settings needs, if any. Says why it can't start: without its
/// browser in JavaScript mode, or with a proxy that can't be used, rather than going direct.
fn browser_for(config: &CrawlConfig) -> Result<Option<Arc<Renderer>>, String> {
    fetch::agent(config)?;
    match config.render.mode {
        Rendering::JavaScript => Renderer::launch(config).map(|r| Some(Arc::new(r))),
        Rendering::TextOnly | Rendering::OldAjax => Ok(None),
    }
}

fn compile_rules(config: &CrawlConfig) -> Result<UrlRules, String> {
    UrlRules::compile(config).map_err(|e| format!("Invalid regular expression: {e}"))
}

/// Puts the settings and their URL rules in force for a finished crawl, which may have been crawled under
/// others (or opened from a file whose rules didn't compile), and counts anew what the limits by
/// depth, host and URL path have let through.
fn adopt_settings(s: &mut Shared, rules: UrlRules) {
    s.run = Arc::new(s.config.clone());
    s.per_depth.clear();
    s.per_host.clear();
    s.per_path.clear();
    s.robots.clear();
    s.robots_failures.clear();
    s.rules = Arc::new(rules);
    let crawled: Vec<(String, u32)> =
        s.data.records.iter().chain(s.data.left_out.iter()).filter(|r| r.internal).map(|r| (r.address.clone(), r.crawl_depth)).collect();
    crawled.iter().for_each(|(url, depth)| count_queued(s, url, *depth));
    s.cookies.add(s.run.auth.cookies());
    s.checker = Arc::new(Checker::new(&s.run));
}

/// Counts an internal URL toward the limits by depth, host and URL path.
fn count_queued(s: &mut Shared, url: &str, depth: u32) {
    *s.per_depth.entry(depth).or_default() += 1;
    let host = Url::parse(url).ok().and_then(|u| u.host_str().map(str::to_ascii_lowercase)).unwrap_or_default();
    *s.per_host.entry(host).or_default() += 1;
    for (i, _) in s.rules.clone().path_limits_for(url) {
        *s.per_path.entry(i).or_default() += 1;
    }
}

/// Drops the records of `gone` and the links found on them; returns how many records went.
fn take_out(d: &mut CrawlData, gone: &HashSet<&str>) -> usize {
    let before = d.records.len();
    Arc::make_mut(&mut d.records).retain(|r| !gone.contains(r.address.as_str()));
    Arc::make_mut(&mut d.left_out).retain(|r| !gone.contains(r.address.as_str()));
    d.links.retain(|l| !gone.contains(l.from.as_str()));
    d.index = d.records.iter().enumerate().map(|(i, r)| (r.address.clone(), i)).collect();
    d.generation += 1;
    before - d.records.len()
}

/// Marks the crawl as running in `mode` from `start`.
/// Fails, before anything changes, when an Include, Exclude or rewrite pattern is not a valid regex.
fn begin(s: &mut Shared, mode: CrawlMode, start: &Url) -> Result<(), String> {
    s.rules = Arc::new(compile_rules(&s.config)?);
    s.run = Arc::new(s.config.clone());
    s.cookies.add(s.run.auth.cookies());
    s.checker = Arc::new(Checker::new(&s.run));
    s.checked_with = s.run.spelling.clone();
    s.start = Some(start.clone());
    s.mode = mode;
    s.stop = false;
    s.state = SpiderState::Active;
    s.started = Some(Instant::now());
    s.started_at = Some(chrono::Local::now().format(STARTED_AT).to_string());
    s.modified_at = s.started_at.clone();
    s.in_library = None;
    Ok(())
}

/// Queues an uploaded (or sitemap-listed) URL in list mode, at depth 0, keeping the upload order.
fn queue_listed(s: &mut Shared, u: &Url) {
    let key = urls::key(u);
    if s.seen.insert(key.clone()) {
        s.data.list_order.push(key.clone());
        let role = if s.mode == CrawlMode::Apis { Role::Unrequested } else { Role::Page };
        s.queue.push_back(Job { url: key, role, depth: 0, internal: true, explore: true, hops: 0, tries: 0 });
    }
}

pub(crate) fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

enum Next {
    Job(Box<(Job, Arc<CrawlConfig>, Url)>),
    Wait,
    Done,
}

fn next_job(shared: &Mutex<Shared>) -> Next {
    let mut s = lock(shared);
    if s.stop {
        return Next::Done;
    }
    if s.state == SpiderState::Paused {
        return Next::Wait;
    }
    let max = s.run.max_urls;
    if max > 0 && s.data.records.len() + s.data.left_out.len() + s.under_way.len() >= max {
        s.queue.clear();
    }
    let now = Instant::now();
    if s.run.limit_rate && s.next_slot.is_some_and(|t| t > now) {
        return Next::Wait;
    }
    let s = &mut *s;
    if let Some(job) = s.queue.pop(&mut s.throttle, now) {
        if s.run.limit_rate {
            s.next_slot = Some(now + Duration::from_secs_f64(1.0 / f64::from(s.run.max_urls_per_sec.max(0.1))));
        }
        s.throttle.begin(host_of(&job.url), now);
        s.under_way.push(job.clone());
        let (config, start) = (s.run.clone(), s.start.clone());
        return match start {
            Some(start) => Next::Job(Box::new((job, config, start))),
            None => Next::Done,
        };
    }
    if s.under_way.is_empty() && s.apis_idle() {
        s.unavailable = s.queue.given_up(&s.throttle);
        if !s.unavailable.is_empty() {
            s.pause();
            return Next::Wait;
        }
    }
    if s.finish_if_done() { Next::Done } else { Next::Wait }
}

fn worker(shared: Arc<Mutex<Shared>>, renderer: Option<Arc<Renderer>>, over: Arc<AtomicBool>) {
    let mut agent: Option<(String, fetch::Client)> = None;
    loop {
        match next_job(&shared) {
            Next::Done => return,
            Next::Wait => std::thread::sleep(Duration::from_millis(30)),
            Next::Job(boxed) => {
                let (mut job, config, start) = *boxed;
                if agent.as_ref().is_none_or(|(ua, _)| ua != &config.user_agent) {
                    // Built from the same settings as when the crawl started, so this can't fail then.
                    let Ok(client) = fetch::agent_until(&config, over.clone()) else { return };
                    agent = Some((config.user_agent.clone(), client));
                }
                let Some((_, a)) = agent.as_ref() else { return };
                if job.role == Role::Discover {
                    if caught(|| discover(&shared, a, &job, &config, &start)).is_none() {
                        lock(&shared).done(&job);
                    }
                    continue;
                }
                let outcome = caught(|| crawl_one(&shared, a, &job, &config, renderer.as_deref())).unwrap_or_else(|| Some(unreadable(&job, &config)));
                let mut s = lock(&shared);
                s.done(&job);
                match outcome {
                    // Not crawled: stop() counts it with what is left.
                    _ if s.stop => s.queue.push_back(job),
                    Some(outcome) => apply(&mut s, job, outcome, &config, &start),
                    None => {
                        job.tries += 1;
                        s.queue.push_back(job);
                    }
                }
            }
        }
    }
}

/// What `work` gives, or `None` when it panics: one page that trips a fault must not hold up the crawl.
fn caught<T>(work: impl FnOnce() -> T) -> Option<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).ok()
}

/// The row of a URL whose reading panicked.
fn unreadable(job: &Job, config: &CrawlConfig) -> Outcome {
    let mut r = PageRecord::new(job.url.clone(), job.internal, job.depth);
    r.crawl_timestamp = chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
    r.status = "Internal Error".into();
    (r.indexability, r.indexability_status) = indexability_of(&r, config);
    Outcome { record: r, scanned: None, sitemap: None }
}

struct Outcome {
    record: PageRecord,
    scanned: Option<Scanned>,
    /// For a sitemap: what it lists.
    sitemap: Option<sitemap::Sitemap>,
}

/// Finds the start host's sitemaps (robots.txt `Sitemap:` lines, else `/sitemap.xml`) and queues them.
fn discover(shared: &Mutex<Shared>, agent: &fetch::Client, job: &Job, config: &CrawlConfig, start: &Url) {
    let Ok(url) = Url::parse(&job.url) else {
        lock(shared).done(job);
        return;
    };
    let robots = robots_for(shared, agent, &url, config);
    let rules = lock(shared).rules.clone();
    let mut found: Vec<Url> = robots.sitemaps.iter().filter_map(|m| Url::parse(m).ok()).filter(|u| rules.is_internal(start, u)).collect();
    if found.is_empty()
        && let Ok(u) = url.join("/sitemap.xml")
    {
        found.push(u);
    }
    let mut s = lock(shared);
    s.done(job);
    for u in found {
        let key = urls::key(&u);
        if s.seen.insert(key.clone()) {
            s.queue.push_back(Job { url: key, role: Role::Sitemap, depth: 0, internal: true, explore: false, hops: 0, tries: 0 });
        }
    }
}

fn robots_for(shared: &Mutex<Shared>, agent: &fetch::Client, url: &Url, config: &CrawlConfig) -> Arc<Robots> {
    let origin = url.origin().ascii_serialization();
    if let Some(r) = lock(shared).robots.get(&origin) {
        return r.clone();
    }
    let own = config.custom_robots.iter().find(|c| c.on && c.origin().as_deref() == Some(origin.as_str()));
    let body = match own {
        Some(c) => c.text.clone(),
        None => match crate::robots::download(agent, &origin, config) {
            Ok(body) => body,
            Err(_) if lock(shared).stop => return Arc::new(Robots::default()),
            // Not kept, so the next URL on this origin asks again. Until an answer comes, this one is allowed.
            Err(e) if e.passing && lock(shared).robots_failed(&origin) < ROBOTS_TRIES => return Arc::new(Robots::default()),
            // There is none, as far as we can tell.
            Err(_) => String::new(),
        },
    };
    let robots = Arc::new(Robots::parse(&body, &config.robots_user_agent));
    lock(shared).robots.insert(origin, robots.clone());
    robots
}

/// Tells Auto Throttle what came of a request. Says whether the URL goes back in the queue.
fn again(shared: &Mutex<Shared>, job: &Job, fetched: &Result<Fetched, Failure>, config: &CrawlConfig) -> bool {
    let (answer, status) = match fetched {
        Ok(f) => {
            let wait = f.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("retry-after")).map(|(_, v)| v.as_str());
            (Answer::of_status(f.status, wait), f.status)
        }
        Err(e) => (Answer::Failed(e.kind), 0),
    };
    let host = host_of(&job.url);
    // Any spread will do for the jitter; the hasher's seed is random already.
    let jitter = (RandomState::new().hash_one(host) % 2001) as f64 / 1000.0 - 1.0;
    let mut s = lock(shared);
    if s.stop {
        // The request was cut off by the stop, which says nothing about the site.
        return true;
    }
    s.throttle.note(host, answer, config, jitter, Instant::now());
    s.throttle.retries(host, answer, status, job.tries, config)
}

/// Fetches and reads one URL. `None`: nothing usable came, and it is to be tried again later.
fn crawl_one(shared: &Mutex<Shared>, agent: &fetch::Client, job: &Job, config: &CrawlConfig, renderer: Option<&Renderer>) -> Option<Outcome> {
    let mut r = PageRecord::new(job.url.clone(), job.internal, job.depth);
    r.crawl_timestamp = chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
    if job.role == Role::Unrequested {
        let record = PageRecord { crawl_timestamp: r.crawl_timestamp, ..PageRecord::unrequested(r.address) };
        return Some(Outcome { record, scanned: None, sitemap: None });
    }
    let url = match Url::parse(&job.url) {
        Ok(u) => u,
        Err(e) => {
            r.status = format!("Invalid URL ({e})");
            (r.indexability, r.indexability_status) = indexability_of(&r, config);
            return Some(Outcome { record: r, scanned: None, sitemap: None });
        }
    };
    // A host that asked for HTTPS only is reached over it, as a browser does: its http:// URL is
    // reported as a 307 to the https:// one, without a request.
    if config.respect_hsts
        && url.scheme() == "http"
        && let Some(host) = url.host_str()
        && hsts_covers(&lock(shared).hsts, host)
    {
        let mut secure = url.clone();
        if secure.set_scheme("https").is_ok() {
            if secure.port() == Some(80) {
                let _ = secure.set_port(None);
            }
            r.status_code = 307;
            r.status = "HSTS Policy".into();
            r.redirect_url = Some(secure.to_string());
            let (i, s) = indexability_of(&r, config);
            r.indexability = i;
            r.indexability_status = s;
            return Some(Outcome { record: r, scanned: None, sitemap: None });
        }
    }
    // The retired AJAX crawling scheme: a `#!` URL is fetched as its `?_escaped_fragment_=` form,
    // and a page that says it has one (`<meta name="fragment" content="!">`) is fetched again so.
    let ajax = config.render.mode == crawlcraft_core::Rendering::OldAjax && job.role != Role::Sitemap;
    let snapshot = if ajax { urls::escaped_fragment(&url) } else { None };
    // Every host's robots.txt is honoured, external ones too, so a blocked external link is
    // reported as blocked rather than fetched. When it's ignored but reported, a disallowed URL
    // is marked and crawled all the same. The rules are checked against the address requested.
    let check_robots = (config.respect_robots || config.report_robots) && job.role != Role::Sitemap;
    let verdict = check_robots.then(|| robots_verdict(shared, agent, snapshot.as_ref().unwrap_or(&url), config));
    if let Some(Verdict { allowed: false, line }) = verdict {
        r.robots_line = line;
        if !config.respect_robots {
            r.robots_disallowed = true;
        } else {
            r.blocked_by_robots = true;
            r.status = "Blocked by robots.txt".into();
            let (i, s) = indexability_of(&r, config);
            r.indexability = i;
            r.indexability_status = s;
            return Some(Outcome { record: r, scanned: None, sitemap: None });
        }
    }
    let asked = snapshot.as_ref().unwrap_or(&url);
    let mut answered_by = asked.clone();
    let mut page_cookies = crawlcraft_core::cookies::Jar::of(config.auth.cookies());
    let mut fetched = request(agent, asked, config, cookie_header(shared, config, &page_cookies, asked));
    if again(shared, job, &fetched, config) {
        return None;
    }
    if let Ok(f) = &fetched {
        learn(shared, config, &mut page_cookies, asked, f);
    }
    // A page that has a snapshot: only a successful HTML answer is looked at, and the snapshot
    // replaces it only when it succeeds too, so an error keeps the page (and a redirect its target).
    if ajax
        && snapshot.is_none()
        && let Ok(f) = &fetched
        && (200..300).contains(&f.status)
        && f.headers.iter().any(|(k, v)| k.eq_ignore_ascii_case("content-type") && v.to_ascii_lowercase().contains("html"))
        && html::scan(&charset::decode_answer(&f.headers, &f.body)).meta_fragment
    {
        let mut hashbang = url.clone();
        hashbang.set_fragment(Some("!"));
        if let Some(u) = urls::escaped_fragment(&hashbang) {
            let verdict = check_robots.then(|| robots_verdict(shared, agent, &u, config));
            let allowed = verdict.as_ref().is_none_or(|v| v.allowed);
            let snapshot = (allowed || !config.respect_robots).then(|| request(agent, &u, config, cookie_header(shared, config, &page_cookies, &u)));
            if snapshot.as_ref().is_some_and(|g| again(shared, job, g, config)) {
                return None;
            }
            if let Some(Ok(g)) = snapshot {
                learn(shared, config, &mut page_cookies, &u, &g);
                if (200..300).contains(&g.status) {
                    if let Some(Verdict { allowed: false, line }) = verdict {
                        r.robots_disallowed = true;
                        r.robots_line = line;
                    }
                    fetched = Ok(g);
                    answered_by = u;
                }
            }
        }
    }
    if let Ok(f) = &fetched {
        archive_exchange(shared, config, &answered_by, f);
    }
    match fetched {
        Err(e) => {
            r.status = e.reason;
            let (i, s) = indexability_of(&r, config);
            r.indexability = i;
            r.indexability_status = s;
            Some(Outcome { record: r, scanned: None, sitemap: None })
        }
        Ok(f) if job.role == Role::Sitemap => {
            archive(shared, config, &url, false, f.status, body_of(&f));
            Some(sitemap_outcome(r, f, &url, config))
        }
        Ok(f) => {
            // A page is rendered as a search engine sees it: without the files robots.txt keeps from it.
            // What Exclude names isn't loaded either, such as the scripts that count visits.
            let rules = lock(shared).rules.clone();
            let pass = |u: &str| match Url::parse(u) {
                // The page itself was let through already.
                Ok(u) if u == url => Pass::Yes,
                Ok(u) if rules.excluded(&urls::key(&u)).is_some() => Pass::Excluded,
                Ok(u) if config.respect_robots && !robots_verdict(shared, agent, &u, config).allowed => Pass::Disallowed,
                _ => Pass::Yes,
            };
            let gate: Option<Gate<'_>> = if config.respect_robots || rules.has_excludes() { Some(&pass) } else { None };
            Some(fill(shared, r, f, job, &url, config, renderer.map(|rn| (rn, gate))))
        }
    }
}

/// Whether a Strict-Transport-Security policy covers `host`: its own, or a parent's that
/// included subdomains.
fn hsts_covers(hosts: &HashSet<String>, host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    hosts.contains(&host) || host.char_indices().filter(|&(_, c)| c == '.').any(|(i, _)| hosts.contains(&host[i..]))
}

/// GETs a URL with the configured headers, answering a 401 challenge with matching credentials when standards based authentication
/// is allowed.
pub(crate) fn request(agent: &fetch::Client, url: &Url, config: &CrawlConfig, cookie: Option<String>) -> Result<Fetched, Failure> {
    let mut headers = config.http_headers.clone();
    if let Some(c) = cookie {
        headers.push(("Cookie".into(), c));
    }
    let mut fetched = fetch::get(agent, url.as_str(), config.max_body_bytes, &headers);
    if config.auth.allow
        && let Ok(f) = &fetched
        && f.status == 401
        && let Some(c) = auth::credential_for(&config.auth.credentials, url.as_str())
        && let Some(answer) = auth::answer(&f.headers, c, url)
    {
        headers.push(("Authorization".into(), answer));
        fetched = fetch::get(agent, url.as_str(), config.max_body_bytes, &headers);
    }
    fetched
}

/// The answer headers every record keeps.
fn basics(r: &mut PageRecord, f: &mut Fetched, config: &CrawlConfig) {
    r.green_host = config.green_hosting;
    r.status_code = f.status;
    r.status = std::mem::take(&mut f.reason);
    r.headers = std::mem::take(&mut f.headers);
    r.request_headers = crawlcraft_core::page::sent(std::mem::take(&mut f.asked));
    r.response_time_ms = f.elapsed_ms;
    r.http_version = std::mem::take(&mut f.http_version);
    // A compressed answer's Content-Length is the compressed size.
    let announced = if r.header("content-encoding").is_some() { None } else { r.header("content-length").and_then(|v| v.parse().ok()) };
    r.size_bytes = announced.unwrap_or(0).max(f.body.len() as u64);
    r.transferred_bytes = Some(f.transferred);
    r.content_type = r.header("content-type").unwrap_or("").to_string();
    r.kind = ContentKind::detect(&r.content_type, &r.address);
}

fn sitemap_outcome(mut r: PageRecord, mut f: Fetched, url: &Url, config: &CrawlConfig) -> Outcome {
    basics(&mut r, &mut f, config);
    if (300..400).contains(&r.status_code) {
        r.redirect_url = r.header("location").and_then(|l| urls::resolve(url, l)).map(|u| u.to_string());
    }
    r.kind = ContentKind::Xml;
    let parsed = (r.status_code == 200).then(|| sitemap::parse(&charset::decode(&r.content_type, &inflated(&f.body, config.max_body_bytes))));
    r.sitemap_entries = parsed.as_ref().map(|p| p.entries.len());
    r.leave_out(&config.not_extracted);
    let (i, s) = indexability_of(&r, config);
    r.indexability = i;
    r.indexability_status = s;
    Outcome { record: r, scanned: None, sitemap: parsed }
}

/// A sitemap's bytes. A gzip file (`sitemap.xml.gz`, often served without `Content-Encoding`) is inflated
/// first, up to `limit` bytes so a small file can't expand without bound; a damaged stream keeps the
/// text that inflated before the damage.
fn inflated(body: &[u8], limit: u64) -> std::borrow::Cow<'_, [u8]> {
    if !body.starts_with(&[0x1f, 0x8b]) {
        return body.into();
    }
    let mut xml = Vec::new();
    let _ = flate2::read::GzDecoder::new(body).take(limit).read_to_end(&mut xml);
    xml.into()
}

fn fill(
    shared: &Mutex<Shared>,
    mut r: PageRecord,
    mut f: Fetched,
    job: &Job,
    url: &Url,
    config: &CrawlConfig,
    renderer: Option<(&Renderer, Option<Gate<'_>>)>,
) -> Outcome {
    basics(&mut r, &mut f, config);
    r.too_large = f.too_large && r.is_html();
    if r.kind == ContentKind::Image && (200..300).contains(&r.status_code) {
        r.image_size = image_size::read(&f.body);
    }
    if config.assume_html && r.content_type.trim().is_empty() {
        r.kind = ContentKind::Html;
    }
    if !r.is_html() || f.body_error.is_some() {
        archive(shared, config, url, r.is_html(), f.status, body_of(&f));
    }
    let robots: Vec<&str> = r.header_lines("x-robots-tag").collect();
    r.x_robots_tag = (!robots.is_empty()).then(|| robots.join(", "));
    r.last_modified = r.header("last-modified").map(str::to_string);
    if (300..400).contains(&r.status_code) {
        r.redirect_url = r.header("location").and_then(|l| urls::resolve(url, l)).map(|u| u.to_string());
    }
    let mut scanned = None;
    let renderer = renderer.filter(|_| r.internal);
    let mut snippets = Vec::new();
    if let Some((rn, gate)) = renderer
        && !r.is_html()
        && (200..300).contains(&r.status_code)
        && config.snippets.iter().any(|s| s.runs_on(&r.content_type))
    {
        snippets = match rn.run_snippets(&r.address, &r.content_type, config, gate) {
            Ok(found) => crate::snippets::keep(found, config),
            Err(e) => crate::snippets::all_failed(&e, &r.content_type, config),
        };
    }
    if r.is_html() && r.status_code < 300 && !f.body.is_empty() {
        let raw = charset::decode(&r.content_type, &f.body);
        let mut script_redirect = None;
        // In JavaScript mode the rendered HTML is the page; the original is kept to compare.
        let rendered = renderer.map(|(rn, gate)| rn.render(&r.address, &r.content_type, config, gate));
        let (text, original) = match rendered {
            // It never got to show itself, so what the server sent counts.
            Some(Ok(rd)) if rd.sent_to.is_some() => {
                script_redirect = rd.sent_to.and_then(|u| Url::parse(&u).ok()).map(|u| urls::key(&u));
                (raw, None)
            }
            Some(Ok(mut rd)) => {
                r.page_weight = Some(rd.weight);
                snippets = crate::snippets::keep(std::mem::take(&mut rd.snippets), config);
                (std::mem::take(&mut rd.html), Some((raw, rd)))
            }
            Some(Err(e)) => {
                snippets = crate::snippets::all_failed(&e, &r.content_type, config);
                r.js = Some(Box::new(JsAudit {
                    console: vec![ConsoleEntry { level: "error".into(), text: e, count: 1, ..ConsoleEntry::default() }],
                    ..JsAudit::default()
                }));
                (raw, None)
            }
            None => (raw, None),
        };
        // As served, unless the browser rendered it (the served bytes keep their own encoding).
        let saved = if original.is_some() { text.as_bytes() } else { &f.body };
        archive(shared, config, url, true, f.status, Ok(saved));
        let rules = lock(shared).rules.clone();
        let mut s = scan_page(&text, &rules);
        r.titles = s.titles.clone();
        r.meta_descriptions = s.meta_descriptions.clone();
        r.meta_keywords = s.meta_keywords.clone();
        r.meta_robots = s.meta_robots.clone();
        r.meta_refresh = s.meta_refresh.clone();
        r.base_href = s.base_href.clone();
        r.h1 = s.h1.clone();
        r.h2 = s.h2.clone();
        r.language = s.lang.clone();
        r.word_count = s.word_count;
        r.hash = s.text_hash;
        r.empty_hrefs = s.empty_hrefs;
        r.hreflang_outside_head = s.hreflang_outside_head;
        let base = s.base_href.as_deref().and_then(|b| urls::resolve(url, b)).unwrap_or_else(|| url.clone());
        let resolve_all = |v: &[String]| v.iter().filter_map(|h| urls::resolve(&base, h)).map(|u| urls::key(&u)).collect::<Vec<_>>();
        r.rel_next = resolve_all(&s.rel_next);
        r.rel_prev = resolve_all(&s.rel_prev);
        r.hreflang = s.hreflang.iter().filter_map(|(code, h)| urls::resolve(&base, h).map(|u| Hreflang { code: code.clone(), url: urls::key(&u) })).collect();
        r.canonicals = s.canonicals.iter().filter_map(|c| urls::resolve(&base, c)).map(|u| u.to_string()).collect();
        r.audit = audit(&s, &r, &base, &config.soft_404_phrases);
        social_tags(&mut r.audit, &s, &base);
        if r.internal {
            tree_checks(&mut r, &text, &base, config);
            save_markdown(shared, config, rules.content_area(), url, &text, &base, &r);
            let checker = lock(shared).checker.clone();
            r.audit.language = checker.check(&r, &text).map(Box::new);
        }
        if let Some((raw, rd)) = original {
            js_audit(&mut r, &raw, rd, &mut s, &base, &rules, config);
            const CAP: usize = 512 * 1024;
            r.rendered_source = Some(if text.len() > CAP { text.chars().take(CAP).collect() } else { text.clone() });
            r.source = Some(if raw.len() > CAP { raw.chars().take(CAP).collect() } else { raw });
        }
        // A refresh the page or its answer names isn't a script's doing.
        r.script_redirect = script_redirect.filter(|_| r.meta_refresh.is_none() && r.http_refresh().is_none());
        r.insecure_form = s.form_actions.iter().filter_map(|a| urls::resolve(&base, a)).any(|u| u.scheme() == "http");
        r.mixed_content =
            r.https() && s.links.iter().any(|l| l.kind.kind().is_resource() && urls::resolve(&base, &l.href).is_some_and(|u| u.scheme() == "http"));
        const SOURCE_CAP: usize = 512 * 1024;
        if r.source.is_none() {
            r.source = Some(if text.len() > SOURCE_CAP { text.chars().take(SOURCE_CAP).collect() } else { text });
        }
        if job.explore {
            scanned = Some(s);
        }
    }
    if r.internal && r.kind == ContentKind::Pdf && (200..300).contains(&r.status_code) && config.pdf.on() && f.body_error.is_none() {
        scanned = read_pdf(&mut r, std::mem::take(&mut f.body), config).filter(|_| job.explore);
        if let Some(text) = r.pdf_text() {
            let checker = lock(shared).checker.clone();
            let (hits, errors) = (custom::search_pdf(text, &config.custom_searches), checker.check_pdf(&r, text).map(Box::new));
            (r.audit.search_hits, r.audit.language) = (hits, errors);
        }
    }
    r.audit.snippets = snippets;
    from_link_headers(&mut r, url);
    r.leave_out(&config.not_extracted);
    let (i, s) = indexability_of(&r, config);
    r.indexability = i;
    r.indexability_status = s;
    Outcome { record: r, scanned, sitemap: None }
}

/// Fills the record of a PDF file, and gives its links. A file that can't be read stays a record of
/// its answer.
fn read_pdf(r: &mut PageRecord, file: Vec<u8>, config: &CrawlConfig) -> Option<Scanned> {
    let read = pdf::read(&file, config.pdf).ok()?;
    r.titles.extend(Some(read.title).filter(|t| !t.is_empty()));
    r.meta_keywords.extend(Some(read.keywords).filter(|k| !k.is_empty()));
    let mut details = read.details;
    if config.pdf.store {
        let text = html::scan(&format!("<body><p>{}</p>", crate::sitemap_export::escape(&read.text)));
        r.word_count = text.word_count;
        (r.audit.reading_ease, r.audit.sentences, r.audit.words_per_sentence) = readability(&text);
        (details.text, details.file) = (read.text, Some(Arc::new(file)));
    }
    r.pdf = Some(Box::new(details));
    let links = read.links.into_iter().map(|l| ScannedLink {
        // `www.a.example/b` is meant as typed into a browser.
        href: if Url::parse(&l.url) == Err(url::ParseError::RelativeUrlWithoutBase) && !l.url.starts_with(['/', '.', '#', '?']) {
            format!("http://{}", l.url)
        } else {
            l.url
        },
        anchor: l.text,
        path: format!("Page {}", l.page).into(),
        origin: LinkOrigin::Pdf,
        ..ScannedLink::default()
    });
    Some(Scanned { links: links.collect(), ..Scanned::default() })
}

/// Adds the canonical, pagination and hreflang links of the `Link` response header after those of the HTML.
fn from_link_headers(r: &mut PageRecord, url: &Url) {
    if !r.internal || !(200..300).contains(&r.status_code) {
        return;
    }
    let links: Vec<_> = r.header_lines("link").flat_map(crawlcraft_core::link_header::parse).collect();
    let resolved =
        |names: &[&str]| -> Vec<String> { links.iter().filter(|l| l.is(names)).filter_map(|l| urls::resolve(url, &l.target)).map(|u| urls::key(&u)).collect() };
    let (next, prev) = (resolved(&["next"]), resolved(&["prev", "previous"]));
    let hreflang: Vec<Hreflang> = links
        .iter()
        .filter(|l| l.is(&["alternate"]))
        .filter_map(|l| Some(Hreflang { code: l.param("hreflang")?.to_string(), url: urls::key(&urls::resolve(url, &l.target)?) }))
        .collect();
    // Only the first canonical counts, and not when it is about another version of the page.
    let canonical = links.iter().find(|l| l.is(&["canonical"])).and_then(|l| Some((l, urls::resolve(url, &l.target)?)));
    let invalid = canonical.as_ref().is_some_and(|(l, _)| html::CANONICAL_INVALID.iter().any(|a| l.param(a).is_some()));
    r.audit.canonical_invalid_attr |= invalid;
    let canonical = canonical.filter(|_| !invalid).map(|(_, u)| u.to_string());
    r.from_header = FromHeader { canonicals: usize::from(canonical.is_some()), next: next.len(), prev: prev.len(), hreflang: hreflang.len() };
    r.canonicals.extend(canonical);
    r.rel_next.extend(next);
    r.rel_prev.extend(prev);
    r.hreflang.extend(hreflang);
}

/// Reads a page, without the links Exclude Link Paths leaves out, with each link's position and the text of the content area.
fn scan_page(html: &str, rules: &UrlRules) -> Scanned {
    let excluded = |path: &str| rules.link_path_excluded(path).is_some();
    let position = |path: &str| rules.link_position(path);
    html::scan_with(
        html,
        html::ScanRules {
            excluded: rules.has_link_path_excludes().then_some(&excluded),
            position: rules.has_link_positions().then_some(&position),
            content: Some(rules.content_area()),
        },
    )
}

/// Keeps the Open Graph and X Card tags of `s`, and the images they name.
fn social_tags(a: &mut PageAudit, s: &Scanned, base: &Url) {
    let images = |tags: &[(String, String)], name: &str| {
        let mut found: Vec<String> = Vec::new();
        for (_, v) in tags.iter().filter(|(n, _)| n == name) {
            if let Some(u) = urls::resolve(base, v).map(|u| urls::key(&u)).filter(|u| !found.contains(u)) {
                found.push(u);
            }
        }
        found
    };
    a.og_images = images(&s.og, "og:image");
    a.x_images = images(&s.x_cards, "twitter:image");
    (a.og, a.x_cards) = (s.og.clone(), s.x_cards.clone());
    (a.og_outside_head, a.x_cards_outside_head, a.x_cards_by_property) = (s.og_outside_head, s.x_cards_outside_head, s.x_cards_by_property);
}

/// Compares the original HTML with the rendered one and keeps what the browser reported.
fn js_audit(r: &mut PageRecord, raw: &str, mut rd: Rendered, rendered: &mut Scanned, base: &Url, rules: &UrlRules, config: &CrawlConfig) {
    let o = scan_page(raw, rules);
    // Social networks don't run scripts, so the tags count as the server sent them.
    social_tags(&mut r.audit, &o, base);
    let resolve = |v: &[String]| v.iter().filter_map(|h| urls::resolve(base, h)).map(|u| u.to_string()).collect::<Vec<_>>();
    let links = |s: &Scanned| {
        s.links
            .iter()
            .filter(|l| l.kind.kind() == LinkKind::Hyperlink)
            .filter_map(|l| urls::resolve(base, &l.href))
            .map(|u| urls::key(&u))
            .collect::<HashSet<_>>()
    };
    let before = links(&o);
    let mut js_outlinks: Vec<String> = links(rendered).into_iter().filter(|l| !before.contains(l)).collect();
    js_outlinks.sort();
    crate::links::measure(&mut rendered.links, std::mem::take(&mut rd.images));
    crate::links::compare(o.links, &mut rendered.links, base);
    // What the page names but the crawl doesn't read counts as loaded by the browser alone.
    let known = |l: &&html::ScannedLink| (config.extract_srcset || !l.srcset) && config.reads(l.kind.kind(), true);
    let mut named: HashSet<String> = rendered.links.iter().filter(known).filter_map(|l| urls::resolve(base, &l.href)).map(|u| urls::key(&u)).collect();
    named.insert(r.address.clone());
    rendered.links.extend(crate::links::dynamic(&rd.resources, &rd.redirected, &mut named));
    let p = rd.probe;
    for (rule, n) in [("color-contrast", p.contrast_fails), ("target-size", p.small_targets)] {
        let Some(i) = a11y::rule_index(rule).map(|i| i as u16) else { continue };
        if n > 0 {
            r.audit.a11y.push((i, n));
        } else {
            r.audit.a11y_passed.push(i);
        }
    }
    r.js = Some(Box::new(JsAudit {
        raw_titles: o.titles.clone(),
        raw_h1: o.h1.clone(),
        raw_metas: o.meta_descriptions.clone(),
        raw_canonicals: resolve(&o.canonicals),
        raw_meta_robots: o.meta_robots.clone(),
        raw_word_count: o.word_count,
        js_outlinks,
        console: rd.console,
        resources: rd.resources,
        failed_urls: Vec::new(),
        small_targets: p.small_targets,
        small_target_places: p.small_target_places,
        contrast_places: p.contrast_places,
        small_text_share: p.small_text_share,
        content_wider: p.content_wider,
        contrast_fails: p.contrast_fails,
        screenshot: rd.screenshot.map(Arc::new),
    }));
}

/// The checks that read the page as a tree: HTML structure, accessibility, mobile markup, and
/// the configured custom searches and extractors.
fn tree_checks(r: &mut PageRecord, text: &str, base: &Url, config: &CrawlConfig) {
    let dom = Dom::parse(text);
    r.audit.viewport = dom
        .by_tag("meta")
        .find(|&n| dom.attr(n, "name").is_some_and(|v| v.trim().eq_ignore_ascii_case("viewport")))
        .map(|n| dom.attr(n, "content").unwrap_or("").to_string());
    if config.html_validation {
        r.audit.structure = dom.structure.clone();
    }
    r.structured = structured::items(&dom, base, &config.structured).summary(&config.structured, chrono::Local::now().date_naive());
    let found = a11y::check(&dom);
    (r.audit.a11y, r.audit.a11y_passed) = (found.violations, found.passed);
    // Applets, and objects or embeds that load Flash, Silverlight or Java.
    let plugin = |n: usize| {
        let v = ["type", "data", "src", "classid", "codebase"].iter().filter_map(|a| dom.attr(n, a)).collect::<Vec<_>>().join(" ").to_ascii_lowercase();
        ["shockwave", ".swf", "silverlight", "x-java", ".jar", "flash"].iter().any(|k| v.contains(k))
    };
    r.audit.plugins =
        dom.elements().filter(|&n| dom.node(n).tag == "applet" || (matches!(dom.node(n).tag.as_str(), "object" | "embed") && plugin(n))).count() as u32;
    r.audit.mobile_alt = dom
        .by_tag("link")
        .find(|&n| {
            dom.attr(n, "rel").is_some_and(|v| v.split_whitespace().any(|x| x.eq_ignore_ascii_case("alternate")))
                && dom.attr(n, "media").is_some_and(html::is_mobile_media)
        })
        .and_then(|n| dom.attr(n, "href"))
        .and_then(|h| urls::resolve(base, h))
        .map(|u| u.to_string());
    r.audit.ajax_meta_fragment = dom
        .by_tag("meta")
        .any(|n| dom.attr(n, "name").is_some_and(|v| v.eq_ignore_ascii_case("fragment")) && dom.attr(n, "content").is_some_and(|c| c.trim() == "!"));
    r.audit.search_hits = custom::search(text, &dom, &config.content_area, &config.custom_searches);
    r.audit.extracted = config.extractors.iter().map(|e| custom::extract(text, &dom, e).unwrap_or_default()).collect();
}

/// Same-site hyperlinks that point at a bookmark: (target address, fragment). Fragments that are
/// app routes (`#!`, `#/`) and the browser's own `#top` are left out.
fn bookmarks(s: &html::Scanned, own: &str, base: &Url) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for l in s.links.iter().filter(|l| l.kind.kind() == LinkKind::Hyperlink) {
        let h = l.href.trim();
        let Some((_, frag)) = h.split_once('#') else { continue };
        if frag.is_empty() || frag.starts_with('!') || frag.starts_with('/') || frag.eq_ignore_ascii_case("top") {
            continue;
        }
        let target = if h.starts_with('#') {
            own.to_string()
        } else {
            match urls::resolve(base, h) {
                Some(u) if u.host_str() == base.host_str() => urls::key(&u),
                _ => continue,
            }
        };
        let frag = urls_decode(frag);
        if !out.iter().any(|(t, f)| *t == target && *f == frag) {
            out.push((target, frag));
        }
    }
    out
}

/// Percent-decodes a fragment (`%C3%BC` → `ü`), keeping it as written when it isn't valid UTF-8.
fn urls_decode(s: &str) -> String {
    url::form_urlencoded::parse(format!("x={}", s.replace('+', "%2B")).as_bytes()).next().map(|(_, v)| v.into_owned()).unwrap_or_else(|| s.to_string())
}

/// The page-level checks, from the scan and the record filled so far.
fn audit(s: &html::Scanned, r: &PageRecord, base: &Url, soft_404: &[String]) -> PageAudit {
    let levels = &s.heading_levels;
    let first_h1 = levels.iter().position(|&l| l == 1);
    let lower = |t: &str| t.to_lowercase();
    // A page that answers 200 but says it wasn't found: in a title, in a heading, or in its text
    // when it has little; or its address ends in /404.
    let plain = |t: &str| lower(t.trim()).replace('\u{2019}', "'");
    let phrases: Vec<String> = soft_404.iter().map(|p| plain(p)).filter(|p| !p.is_empty()).collect();
    let not_found = |t: &String| {
        let t = plain(t);
        phrases.iter().any(|p| t.contains(p))
    };
    let path = Url::parse(&r.address).map(|u| u.path().trim_end_matches('/').ends_with("/404")).unwrap_or(false);
    let (reading_ease, sentences, words_per_sentence) = readability(s);
    PageAudit {
        title_outside_head: s.title_outside_head,
        meta_outside_head: s.meta_outside_head,
        canonical_outside_head: s.canonical_outside_head,
        robots_outside_head: s.robots_outside_head,
        canonical_invalid_attr: s.canonical_invalid_attr,
        canonical_relative: s.canonicals.iter().any(|c| Url::parse(c.trim()).is_err()),
        canonical_fragment: s.canonicals.iter().any(|c| c.contains('#')),
        h1_alt_text: s.h1_alt_text,
        // An H1 that isn't the page's first heading; an H2 that isn't the next level after the H1
        // (an H2 before any H1, or an H1 followed first by an H3 or lower).
        h1_non_sequential: first_h1.is_some_and(|i| i > 0),
        h2_non_sequential: levels.contains(&2)
            && (levels.iter().position(|&l| l == 2).is_some_and(|i2| first_h1.is_none_or(|i1| i2 < i1))
                || first_h1.and_then(|i1| levels.get(i1 + 1..).unwrap_or_default().iter().find(|&&l| l != 1)).is_some_and(|&l| l > 2)),
        unsafe_cross_origin: s
            .links
            .iter()
            .filter(|l| {
                l.blank_unsafe && urls::resolve(base, &l.href).is_some_and(|u| !u.host_str().unwrap_or("").eq_ignore_ascii_case(base.host_str().unwrap_or("")))
            })
            .count() as u32,
        protocol_relative: s.protocol_relative,
        reading_ease,
        sentences,
        words_per_sentence,
        text_ratio: Some(s.text_ratio),
        lorem_ipsum: s.lorem_ipsum,
        soft_404: path || r.titles.iter().chain(&r.h1).chain(&r.h2).chain(&s.minor_headings).chain(&s.short_text).any(not_found),
        ids: s.ids.clone(),
        bookmarks: bookmarks(s, &r.address, base),
        amphtml: s.amphtml.as_deref().and_then(|v| urls::resolve(base, v)).map(|u| urls::key(&u)),
        amp: s.amp.clone(),
        minhash: s.minhash.clone(),
        ..PageAudit::default()
    }
}

/// A text's reading ease, its sentences, and the words in each on average. The Flesch formula is
/// tuned for English: other languages get no score (estimated).
fn readability(s: &Scanned) -> (Option<f32>, u32, Option<f32>) {
    if s.word_count == 0 {
        return (None, 0, None);
    }
    let words = s.word_count as f32;
    let each = words / s.sentences as f32;
    let english = s.lang.as_deref().is_none_or(|l| l.trim().to_ascii_lowercase().starts_with("en"));
    (english.then(|| 206.835 - 1.015 * each - 84.6 * (s.syllables as f32 / words)), s.sentences as u32, Some(each))
}

/// What one answer links to.
#[derive(Default)]
struct Gathered {
    /// The links to keep.
    links: Vec<LinkRecord>,
    /// Where the page's refreshes send to.
    refreshes: Vec<(Url, LinkKind)>,
    /// The URLs its links lead to, and whether the link may be followed.
    targets: Vec<(Url, LinkKind, bool)>,
    /// Crawl Invalid Links: (address as written, why it isn't a URL).
    invalid: Vec<(String, String)>,
}

/// Reads the links of a fetched URL, the kinds Spider › Crawl asks for, and counts them in its record.
fn gather(record: &mut PageRecord, scanned: Option<&html::Scanned>, config: &CrawlConfig, rules: &UrlRules, start: &Url) -> Gathered {
    let mut out = Gathered::default();
    let from = record.address.clone();
    let is_internal = |u: &Url| rules.is_internal(start, u);
    if let Some(redirect) = &record.redirect_url {
        out.links.push(LinkRecord::declared(&from, redirect, LinkKind::Redirect));
    }
    // Such a page shows nothing of its own, so its other links don't count.
    if let Some(u) = record.script_redirect.as_deref().and_then(|u| Url::parse(u).ok()).map(|u| rules.rewrite(&u)) {
        out.links.push(LinkRecord::declared(&from, &urls::key(&u), LinkKind::ScriptRedirect));
        out.refreshes.push((u, LinkKind::ScriptRedirect));
        return out;
    }
    // A refresh sends on like a redirect does.
    let header = record.http_refresh().map(str::to_string);
    for (value, kind) in [(&record.meta_refresh, LinkKind::MetaRefresh), (&header, LinkKind::HttpRefresh)] {
        let target = value.as_deref().and_then(crawlcraft_core::tabs::refresh_target);
        let Some(u) = target.and_then(|t| record.base().and_then(|b| urls::resolve(&b, t))).map(|u| rules.rewrite(&u)) else { continue };
        if config.stores(kind, is_internal(&u)) {
            out.links.push(LinkRecord::declared(&from, &urls::key(&u), kind));
        }
        out.refreshes.push((u, kind));
    }
    if let (Some(sc), Some(base)) = (scanned, record.base()) {
        let page_nofollow = record.has_directive("nofollow") || record.has_directive("none");
        let read = |l: &&html::ScannedLink| {
            let kind = l.kind.kind();
            (config.extract_srcset || !l.srcset) && (config.reads(kind, true) || config.reads(kind, false))
        };
        for l in sc.links.iter().filter(read).take(config.max_links_per_url) {
            // The AJAX scheme keeps `#!` states, which are pages of their own.
            let keep_fragment = config.crawl_fragments || (config.render.mode == crawlcraft_core::Rendering::OldAjax && l.href.contains("#!"));
            let kind = l.kind.kind();
            let follow = !l.nofollow && !page_nofollow;
            let link = |to: String| LinkRecord {
                from: from.clone(),
                to,
                anchor: l.anchor.clone(),
                alt: l.alt.clone(),
                kind,
                follow,
                has_size_attrs: l.has_size_attrs,
                has_title: l.has_title,
                position: l.position.clone(),
                path: l.path.clone(),
                title: l.title.as_str().into(),
                target: l.target.as_str().into(),
                rel: l.rel.as_str().into(),
                path_type: PathType::of(&l.href),
                origin: l.origin,
                internal: None,
                shown: l.shown.clone(),
            };
            let Some(u) = urls::resolve_link(&base, &l.href, keep_fragment).map(|u| rules.rewrite(&u)) else {
                if config.crawl_invalid_links
                    && kind == LinkKind::Hyperlink
                    && let Some(why) = urls::invalid_reason(&base, &l.href)
                {
                    let to = l.href.trim().to_string();
                    if invalid_is_internal(start, &to) {
                        record.outlinks += 1;
                    } else {
                        record.external_outlinks += 1;
                    }
                    out.links.push(link(to.clone()));
                    out.invalid.push((to, why));
                }
                continue;
            };
            let internal = is_internal(&u);
            if !config.reads(kind, internal) {
                continue;
            }
            match (kind, internal) {
                (LinkKind::Hyperlink, true) => record.outlinks += 1,
                (LinkKind::Hyperlink, false) => record.external_outlinks += 1,
                (LinkKind::Uncrawlable, true) => record.uncrawlable_links += 1,
                _ => {}
            }
            if config.stores(kind, internal) {
                out.links.push(link(urls::key(&u)));
            }
            out.targets.push((u, kind, follow));
        }
        // Social images are fetched like images (to check their answer and size), but don't
        // count as links of the page.
        for img in record.audit.og_images.iter().chain(&record.audit.x_images) {
            if let Ok(u) = Url::parse(img) {
                out.targets.push((u, LinkKind::Image, true));
            }
        }
        let declared = record.audit.amphtml.iter().map(|u| (u, LinkKind::Amp));
        for (to, kind) in declared.chain(record.audit.mobile_alt.iter().map(|u| (u, LinkKind::MobileAlternate))) {
            if let Ok(u) = Url::parse(to) {
                if config.stores(kind, is_internal(&u)) {
                    out.links.push(LinkRecord::declared(&from, to, kind));
                }
                out.targets.push((u, kind, true));
            }
        }
    }
    // Any response can name these in its headers, also one that isn't a page.
    let here = record.from_header;
    let alternates = record.hreflang_by_origin();
    let alternates = alternates.iter().flat_map(|(list, origin)| list.iter().map(|h| (h.url.clone(), h.code.clone(), LinkKind::Hreflang, *origin)));
    let named = [
        (&record.canonicals, here.canonicals, LinkKind::Canonical),
        (&record.rel_next, here.next, LinkKind::RelNext),
        (&record.rel_prev, here.prev, LinkKind::RelPrev),
    ];
    let named = named.into_iter().flat_map(|(list, from_header, kind)| {
        let (html, http) = by_origin(list, from_header);
        let of = move |to: &String, origin| (to.clone(), String::new(), kind, origin);
        html.iter().map(move |to| of(to, LinkOrigin::Html)).chain(http.iter().map(move |to| of(to, LinkOrigin::Http)))
    });
    for (to, anchor, kind, origin) in named.chain(alternates) {
        let Ok(u) = Url::parse(&to) else { continue };
        if config.stores(kind, is_internal(&u)) {
            out.links.push(LinkRecord { anchor, origin, ..LinkRecord::declared(&from, &to, kind) });
        }
        out.targets.push((u, kind, true));
    }
    out
}

/// Folds one fetched URL into the crawl and queues what it links to.
fn apply(s: &mut Shared, job: Job, outcome: Outcome, config: &CrawlConfig, start: &Url) {
    if s.replacing.remove(&job.url) {
        // The new row has been read, so the old one's links go now; `put` writes over the row itself.
        s.data.links.retain(|l| l.from != job.url);
        Arc::make_mut(&mut s.data.left_out).retain(|r| r.address != job.url);
    }
    let Outcome { mut record, scanned, sitemap } = outcome;
    let rules = s.rules.clone();
    let from = record.address.clone();
    if let Some(versions) = s.data.sitemaps.hreflang.get(&from) {
        record.add_sitemap_hreflang(versions);
    }
    let mut redirect_target = record.redirect_url.as_deref().and_then(|u| Url::parse(u).ok()).filter(|_| job.hops < config.max_redirects);
    let Gathered { mut links, refreshes, targets, invalid } = gather(&mut record, scanned.as_ref(), config, &rules, start);
    for l in &mut links {
        l.internal = Some(Url::parse(&l.to).map_or_else(|_| invalid_is_internal(start, &l.to), |u| rules.is_internal(start, &u)));
        s.texts.share(l);
    }
    if let Some(sm) = sitemap {
        read_sitemap(s, &record, sm, config, start);
    }
    if job.role == Role::Sitemap
        && let Some(u) = redirect_target.take()
    {
        // A redirected sitemap is still a sitemap.
        let key = urls::key(&u);
        if rules.is_internal(start, &u) && s.seen.insert(key.clone()) {
            s.queue.push_back(Job { url: key, role: Role::Sitemap, depth: 0, internal: true, explore: false, hops: job.hops + 1, tries: 0 });
        }
    }
    if config.always_follow_redirects || Url::parse(&from).is_ok_and(|f| rules.in_scope(start, &f)) {
        // A redirect keeps the depth of the URL that redirected and counts one more hop.
        let refreshes = refreshes.into_iter().filter(|_| job.hops < config.max_redirects);
        for (u, kind) in redirect_target.map(|u| (u, LinkKind::Redirect)).into_iter().chain(refreshes) {
            enqueue(s, Found { url: &u, kind, follow: true, depth: job.depth, hops: job.hops + 1 }, config, start);
        }
    }
    for (u, kind, follow) in targets {
        enqueue(s, Found { url: &u, kind, follow, depth: job.depth + 1, hops: 0 }, config, start);
    }
    s.data.links.extend(links);
    // List mode reports only the uploaded URLs; the links stay, but their targets aren't added.
    for (address, why) in invalid.into_iter().filter(|_| !s.mode.lists()) {
        if (config.max_urls > 0 && s.seen.len() >= config.max_urls) || !s.seen.insert(address.clone()) {
            continue;
        }
        let internal = invalid_is_internal(start, &address);
        let mut r = PageRecord::new(address, internal, job.depth + 1);
        r.status = format!("Invalid URL ({why})");
        let (i, st) = indexability_of(&r, config);
        r.indexability = i;
        r.indexability_status = st;
        s.data.index.insert(r.address.clone(), s.data.records.len());
        Arc::make_mut(&mut s.data.records).push(r);
    }
    let shown = if record.internal { config.show_blocked_internal } else { config.show_blocked_external };
    s.modified_at = Some(chrono::Local::now().format(STARTED_AT).to_string());
    let left_out = respected_away(&record, config) || ((record.blocked_by_robots || record.robots_disallowed) && !shown);
    // What isn't stored was only read to be crawled; the page's indexability is already settled.
    if !config.store_canonicals {
        record.canonicals.clear();
    }
    if !config.store_pagination {
        record.rel_next.clear();
        record.rel_prev.clear();
    }
    if !config.store_hreflang {
        record.hreflang.clear();
    }
    if left_out {
        // Crawled and followed (or blocked), but the settings leave it out of the results.
        s.data.drop_row(&record.address);
        Arc::make_mut(&mut s.data.left_out).push(record);
        s.data.generation += 1;
        s.finished.push_back(Instant::now());
        return;
    }
    crate::pagespeed::offer(s, &record);
    crate::url_inspection::offer(s, &record, config);
    crate::majestic::offer(s, &record);
    crate::ahrefs::offer(s, &record);
    crate::moz::offer(s, &record);
    crate::ai::offer(s, &record, config);
    s.data.put(record);
    s.data.generation += 1;
    s.finished.push_back(Instant::now());
}

/// Whether a malformed link points at the start host: a relative one does; an absolute or
/// protocol-relative one by its host, without user info or port.
fn invalid_is_internal(start: &Url, address: &str) -> bool {
    host_of_text(address).is_none_or(|h| start.host_str().is_some_and(|s| s.eq_ignore_ascii_case(h)))
}

/// The host of an address that may not parse as a URL (`http://user@exa mple.com:x/y` →
/// `exa mple.com`); `None` when it has no authority (a relative address).
fn host_of_text(address: &str) -> Option<&str> {
    let rest = match address.split_once("://") {
        Some((scheme, r)) if !scheme.is_empty() && !scheme.contains(['/', '?', '#']) => r,
        _ => address.strip_prefix("//")?,
    };
    let authority = rest.split(['/', '?', '#', '\\']).next().unwrap_or("");
    let host_port = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    Some(match host_port.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or(v6),
        None => host_port.split(':').next().unwrap_or(host_port),
    })
}

/// Whether robots.txt lets `u` be requested, and the line that decides.
fn robots_verdict(shared: &Mutex<Shared>, agent: &fetch::Client, u: &Url, config: &CrawlConfig) -> Verdict {
    robots_for(shared, agent, u, config).verdict(&u[url::Position::BeforePath..])
}

/// The Cookie header for a request to `u`: from the crawl's jar or from the `page`'s own, as Cookie
/// Storage says. Both start with the cookies of the sites logged in to.
fn cookie_header(shared: &Mutex<Shared>, config: &CrawlConfig, page: &crawlcraft_core::cookies::Jar, u: &Url) -> Option<String> {
    match config.cookie_storage {
        crawlcraft_core::CookieStorage::DoNotStore | crawlcraft_core::CookieStorage::SessionOnly => page.header(u),
        crawlcraft_core::CookieStorage::Persistent => lock(shared).cookies.header(u),
    }
}

/// What a response teaches about its host for later requests: the cookies it sets and its HSTS
/// policy. Learnt from every response, so a snapshot that replaces a page doesn't lose them.
fn learn(shared: &Mutex<Shared>, config: &CrawlConfig, page: &mut crawlcraft_core::cookies::Jar, u: &Url, f: &Fetched) {
    let mut s = lock(shared);
    if f.status == 401 && config.auth.allow && auth::asks_for_password(&f.headers) {
        s.want_password(u, config);
    }
    match config.cookie_storage {
        crawlcraft_core::CookieStorage::DoNotStore => {}
        crawlcraft_core::CookieStorage::SessionOnly => page.store(u, &f.headers, chrono::Utc::now()),
        crawlcraft_core::CookieStorage::Persistent => s.cookies.store(u, &f.headers, chrono::Utc::now()),
    }
    if u.scheme() == "https"
        && let Some(host) = u.host_str()
        && let Some(policy) = f.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("strict-transport-security")).map(|(_, v)| v.to_ascii_lowercase())
        && !policy.replace(' ', "").contains("max-age=0")
    {
        s.hsts.insert(host.to_ascii_lowercase());
        if policy.contains("includesubdomains") {
            s.hsts.insert(format!(".{}", host.to_ascii_lowercase()));
        }
    }
}

/// A response's body, or why it couldn't be read.
fn body_of(f: &Fetched) -> Result<&[u8], &str> {
    f.body_error.as_deref().map_or(Ok(&f.body), Err)
}

/// Archive Website as WARC: adds a request and its answer, whatever its status, to the crawl's file.
fn archive_exchange(shared: &Mutex<Shared>, config: &CrawlConfig, url: &Url, f: &Fetched) {
    let r = &config.render;
    if !r.archive || r.archive_format != ArchiveFormat::Warc || r.archive_folder.trim().is_empty() {
        return;
    }
    let written = body_of(f).map_err(body_unread).and_then(|_| {
        let now = chrono::Utc::now();
        let warc = lock(shared).warc.clone();
        let mut warc = lock(&warc);
        if warc.is_none() {
            let new = Warc::create(std::path::Path::new(&r.archive_folder), now).map_err(|e| e.to_string())?;
            lock(shared).warc_names.push(new.name.clone());
            *warc = Some(new);
        }
        warc.as_mut().map_or(Ok(()), |w| w.write(url, f, now)).map_err(|e| e.to_string())
    });
    note_unsaved(shared, url, written);
}

/// Archive Website as files: saves a 2xx response's bytes under the archive folder.
fn archive(shared: &Mutex<Shared>, config: &CrawlConfig, url: &Url, html: bool, status: u16, body: Result<&[u8], &str>) {
    if config.render.archive && config.render.archive_format == ArchiveFormat::Files && (200..300).contains(&status) {
        let path = lock(shared).archive_paths.claim(url.as_str(), crawlcraft_core::archive::path_for(url, html));
        save_response(shared, &config.render.archive_folder, &path, url, body);
    }
}

/// Content › Markdown: saves a page's content under the Markdown folder, if it has any.
fn save_markdown(shared: &Mutex<Shared>, config: &CrawlConfig, area: &crawlcraft_core::config::ContentArea, url: &Url, html: &str, base: &Url, r: &PageRecord) {
    let options = &config.markdown;
    if !options.save || options.folder.trim().is_empty() {
        return;
    }
    let title = r.titles.first().map(String::as_str).unwrap_or_default();
    if let Some(text) = crawlcraft_core::markdown::page(html, title, &r.address, base, area, options) {
        let path = lock(shared).markdown_paths.claim(url.as_str(), crawlcraft_core::archive::markdown_path_for(url));
        save_response(shared, &options.folder, &path, url, Ok(text.as_bytes()));
    }
}

/// Saves what was made of a response as `path` under `folder`, if one is chosen. A failure (including a body that couldn't be read) is counted and its first reason kept, for
/// the window to show; the crawl goes on.
fn save_response(shared: &Mutex<Shared>, folder: &str, path: &std::path::Path, url: &Url, body: Result<&[u8], &str>) {
    if folder.trim().is_empty() {
        return;
    }
    let written = match body {
        Err(e) => Err(body_unread(e)),
        Ok([]) => return,
        Ok(bytes) => write_whole(&std::path::Path::new(folder).join(path), bytes),
    };
    note_unsaved(shared, url, written);
}

fn body_unread(why: &str) -> String {
    format!("the body couldn't be read ({why})")
}

/// Counts a failure to save and keeps the first reason.
fn note_unsaved(shared: &Mutex<Shared>, url: &Url, written: Result<(), String>) {
    if let Err(e) = written {
        let mut s = lock(shared);
        s.save_failures += 1;
        s.save_error.get_or_insert_with(|| format!("Couldn't save {url}: {e}"));
    }
}

/// Writes a file and the folders it's in. It's written beside its place and then moved there, so an
/// earlier copy stays whole until the new one is.
pub fn write_whole(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| replace_file(path, |f| f.write_all(bytes))).map_err(|e| e.to_string())
}

/// Writes `path` through `write`, which gets a buffered writer for a file beside it. The file is
/// synced and then moved over `path`, so an earlier copy stays whole until the new one is complete.
/// A failed write removes the file beside it.
pub(crate) fn replace_file<T>(path: &std::path::Path, write: impl FnOnce(&mut std::io::BufWriter<std::fs::File>) -> std::io::Result<T>) -> std::io::Result<T> {
    let part = path.with_extension(format!("{}.part", path.extension().and_then(|e| e.to_str()).unwrap_or("")));
    let result = (|| -> std::io::Result<T> {
        let mut f = std::io::BufWriter::new(std::fs::File::create(&part)?);
        let out = write(&mut f)?;
        f.flush()?;
        f.get_ref().sync_all()?;
        std::fs::rename(&part, path)?;
        Ok(out)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result
}

/// Whether the Respect noindex, Canonicals or Next/Prev switches leave this page out of the
/// results (it is still crawled and its links followed).
fn respected_away(r: &PageRecord, config: &CrawlConfig) -> bool {
    if !r.is_html() || !(200..300).contains(&r.status_code) {
        return false;
    }
    (config.respect_noindex && (r.has_directive("noindex") || r.has_directive("none")))
        || (config.respect_canonicals && r.canonicals.first().is_some_and(|c| c != &r.address))
        || (config.respect_next_prev && !r.rel_prev.is_empty())
}

/// Notes that the sitemap `file` lists `url`.
fn note_listed(sitemaps: &mut SitemapInfo, url: String, file: &Arc<str>) {
    let files = sitemaps.found_in.entry(url.clone()).or_default();
    if !files.contains(file) {
        files.push(file.clone());
    }
    *sitemaps.listed.entry(url).or_default() += 1;
}

/// Notes the language versions a sitemap names for `page`, which get them now if it was crawled before, and queues them.
fn note_versions(s: &mut Shared, page: String, named: &[Hreflang], config: &CrawlConfig, start: &Url) {
    if named.is_empty() || !config.store_hreflang {
        return;
    }
    let rules = s.rules.clone();
    // An address that can't be read is shown as written.
    let read = |h: &Hreflang| Url::parse(&h.url).map(|u| rules.rewrite(&u));
    let versions: Vec<Hreflang> =
        named.iter().map(|h| Hreflang { code: h.code.clone(), url: read(h).map_or_else(|_| h.url.clone(), |u| urls::key(&u)) }).collect();
    if let Some(&at) = s.data.index.get(&page)
        && let Some(record) = Arc::make_mut(&mut s.data.records).get_mut(at)
    {
        record.add_sitemap_hreflang(&versions);
        for h in &versions {
            let Ok(to) = Url::parse(&h.url) else { continue };
            let internal = rules.is_internal(start, &to);
            if config.stores(LinkKind::Hreflang, internal) {
                let mut link = LinkRecord { anchor: h.code.clone(), origin: LinkOrigin::Sitemap, ..LinkRecord::declared(&page, &h.url, LinkKind::Hreflang) };
                link.internal = Some(internal);
                s.texts.share(&mut link);
                s.data.links.extend([link]);
            }
        }
    }
    for u in named.iter().filter_map(|h| Url::parse(&h.url).ok()) {
        enqueue(s, Found { url: &u, kind: LinkKind::Hreflang, follow: true, depth: 1, hops: 0 }, config, start);
    }
    Arc::make_mut(&mut s.data.sitemaps).hreflang.entry(page).or_default().extend(versions);
}

/// Notes what a sitemap lists and queues it: child sitemaps of an index, or the internal URLs of a
/// `<urlset>` (at depth 1, as if the start page linked to them).
fn read_sitemap(s: &mut Shared, record: &PageRecord, sm: sitemap::Sitemap, config: &CrawlConfig, start: &Url) {
    let file: Arc<str> = record.address.as_str().into();
    let sitemaps = Arc::make_mut(&mut s.data.sitemaps);
    sitemaps.read = true;
    sitemaps.files.insert(record.address.clone(), SitemapFile { entries: sm.entries.len(), bytes: record.size_bytes });
    if s.mode.lists() {
        // Downloaded sitemaps in list mode: what they list becomes the list, whatever its host.
        for entry in &sm.entries {
            let Ok(u) = Url::parse(&entry.loc) else { continue };
            if sm.index {
                let key = urls::key(&u);
                if s.seen.insert(key.clone()) {
                    s.queue.push_back(Job { url: key, role: Role::Sitemap, depth: 0, internal: true, explore: false, hops: 0, tries: 0 });
                }
            } else if config.max_urls == 0 || s.seen.len() < config.max_urls {
                note_listed(Arc::make_mut(&mut s.data.sitemaps), urls::key(&u), &file);
                queue_listed(s, &u);
                note_versions(s, urls::key(&u), &entry.hreflang, config, start);
            }
        }
        return;
    }
    let rules = s.rules.clone();
    for entry in &sm.entries {
        let Ok(u) = Url::parse(&entry.loc) else { continue };
        if !rules.is_internal(start, &u) {
            continue;
        }
        let key = urls::key(&u);
        if sm.index {
            if s.seen.insert(key.clone()) {
                s.queue.push_back(Job { url: key, role: Role::Sitemap, depth: 0, internal: true, explore: false, hops: 0, tries: 0 });
            }
        } else {
            // Listed under the URL as it is crawled, after URL Rewriting.
            let page = urls::key(&rules.rewrite(&u));
            note_listed(Arc::make_mut(&mut s.data.sitemaps), page.clone(), &file);
            enqueue(s, Found { url: &u, kind: LinkKind::Sitemap, follow: true, depth: 1, hops: 0 }, config, start);
            note_versions(s, page, &entry.hreflang, config, start);
        }
    }
}

/// A URL found while crawling, before it's queued.
struct Found<'a> {
    url: &'a Url,
    kind: LinkKind,
    follow: bool,
    depth: u32,
    hops: u32,
}

fn enqueue(s: &mut Shared, found: Found<'_>, config: &CrawlConfig, start: &Url) {
    let Found { url: u, kind, follow, depth, hops } = found;
    let rules = s.rules.clone();
    let rewritten = rules.rewrite(u);
    let u = &rewritten;
    let key = urls::key(u);
    if key.encode_utf16().count() > config.max_url_length {
        return;
    }
    if s.seen.contains(&key) {
        return;
    }
    if config.max_urls > 0 && s.seen.len() >= config.max_urls {
        return;
    }
    if s.mode.lists() {
        // Depth is limited to 0 in list mode: only the chains the person asked for are followed.
        let follow = match kind {
            k if k.redirects() => config.always_follow_redirects,
            LinkKind::Canonical => config.always_follow_canonicals,
            _ => false,
        };
        if follow {
            s.seen.insert(key.clone());
            let internal = rules.is_internal(start, u);
            s.queue.push_back(Job { url: key, role: Role::Page, depth, internal, explore: false, hops, tries: 0 });
        }
        return;
    }
    let internal = rules.is_internal(start, u);
    let follows = kind != LinkKind::Hyperlink || follow || if internal { config.follow_nofollow } else { config.follow_external_nofollow };
    let wanted = follows && config.crawls(kind, internal);
    if !wanted || (!internal && !config.check_external) || rules.excluded(&key).is_some() {
        return;
    }
    // A page at the deepest level still crawled hands on none of its links, external ones included.
    let too_deep = match kind {
        k if k.redirects() => !config.always_follow_redirects && config.depth_limit.exceeded(depth + 1),
        LinkKind::Canonical => !config.always_follow_canonicals && config.depth_limit.exceeded(depth),
        _ => config.depth_limit.exceeded(depth),
    };
    if too_deep {
        return;
    }
    let in_scope = rules.in_scope(start, u);
    if internal && !in_scope && kind == LinkKind::Hyperlink && !config.check_outside_folder {
        return;
    }
    if internal && !within_limits(s, u, &key, depth, config) {
        return;
    }
    let explore = internal && in_scope && (kind == LinkKind::Iframe || !kind.is_resource());
    s.seen.insert(key.clone());
    s.queue.push_back(Job { url: key, role: Role::Page, depth, internal, explore, hops, tries: 0 });
}

/// Include and the Limits page, for an internal URL about to be queued; counts it when it passes.
fn within_limits(s: &mut Shared, u: &Url, key: &str, depth: u32, config: &CrawlConfig) -> bool {
    let host = u.host_str().unwrap_or("").to_ascii_lowercase();
    let at_depth = s.per_depth.get(&depth).copied().unwrap_or(0);
    let on_host = s.per_host.get(&host).copied().unwrap_or(0);
    let refused = s.rules.included(key).is_none()
        || config.folder_depth.exceeded(rules::folder_depth(u))
        || config.query_strings.exceeded(rules::query_count(u))
        || config.urls_per_depth.exceeded(at_depth + 1)
        || config.per_subdomain.exceeded(on_host + 1);
    let rules = s.rules.clone();
    let refused = refused || rules.path_limits_for(key).any(|(i, most)| s.per_path.get(&i).copied().unwrap_or(0) >= most);
    if !refused {
        count_queued(s, key, depth);
    }
    !refused
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_write_leaves_the_earlier_file_whole() {
        use std::io::Write as _;
        let path = std::env::temp_dir().join(format!("crawlcraft-replace-{}.csv", std::process::id()));
        std::fs::write(&path, "old\n").expect("write");
        let failed: std::io::Result<()> = replace_file(&path, |f| {
            writeln!(f, "new")?;
            Err(std::io::Error::other("disk full"))
        });
        assert!(failed.is_err());
        assert_eq!(std::fs::read_to_string(&path).expect("read"), "old\n");
        assert!(!path.with_extension("csv.part").exists());
        assert!(replace_file(&path, |f| writeln!(f, "new")).is_ok());
        assert_eq!(std::fs::read_to_string(&path).expect("read"), "new\n");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_changed_report_setting_counts_at_once_during_a_crawl() {
        let mut s = Session::default();
        s.lock().state = SpiderState::Active;
        s.lock().data.generation += 1;
        assert!(s.analysis().options.duplicates.near);
        let mut c = s.config();
        c.duplicates.near = false;
        s.set_config(c);
        assert!(!s.analysis().options.duplicates.near);
    }

    #[test]
    fn a_link_outside_the_folder_does_not_use_up_a_depth_limit() {
        use crawlcraft_core::config::Limit;
        let c =
            CrawlConfig { check_outside_folder: false, crawl_outside_folder: false, urls_per_depth: Limit { on: true, value: 1 }, ..CrawlConfig::default() };
        let mut s = Shared::new(c.clone());
        s.rules = Arc::new(UrlRules::compile(&c).expect("rules"));
        let start = Url::parse("https://a.test/blog/").expect("url");
        let other = Url::parse("https://a.test/other/x").expect("url");
        let blog = Url::parse("https://a.test/blog/y").expect("url");
        enqueue(&mut s, Found { url: &other, kind: LinkKind::Hyperlink, follow: true, depth: 1, hops: 0 }, &c, &start);
        enqueue(&mut s, Found { url: &blog, kind: LinkKind::Hyperlink, follow: true, depth: 1, hops: 0 }, &c, &start);
        assert!(s.seen.contains(&urls::key(&blog)), "a link outside the folder must not take the slot");
    }

    #[test]
    fn a_title_changed_in_the_snippet_shows_in_the_filters() {
        use crawlcraft_core::{FilterId, TabId};
        let mut s = Session::default();
        let mut r = PageRecord::new("https://a.test/".into(), true, 0);
        (r.status_code, r.content_type) = (200, "text/html".into());
        {
            let d = &mut s.lock().data;
            d.index.insert(r.address.clone(), 0);
            Arc::make_mut(&mut d.records).push(r);
            d.generation += 1;
        }
        assert_eq!(s.filter_counts().get(TabId::PageTitles, FilterId::Missing), 1);
        s.set_snippet("https://a.test/", "Home", "");
        assert_eq!(s.filter_counts().get(TabId::PageTitles, FilterId::Missing), 0);
        assert!(s.with_data(|d| d.records[0].titles == ["Home"] && d.records[0].meta_descriptions.is_empty()));
        s.set_snippet("https://a.test/", "", "");
        assert_eq!(s.filter_counts().get(TabId::PageTitles, FilterId::Missing), 1);
    }

    #[test]
    fn resuming_after_a_manual_pause_keeps_the_holds() {
        let (mut s, host, now) = (Session::default(), "a.test", Instant::now());
        s.lock().throttle.note(host, Answer::RateLimited(Some(Duration::from_secs(60))), &CrawlConfig::default(), 0.0, now);
        s.lock().state = SpiderState::Paused;
        s.resume().expect("resume");
        assert!(!s.lock().throttle.lets(host, now), "a manual pause keeps the wait the host asked for");
        s.lock().state = SpiderState::Paused;
        s.lock().unavailable = vec![(host.to_string(), GaveUp::Silent)];
        s.resume().expect("resume");
        assert!(s.lock().throttle.lets(host, now), "after a pause the crawl made itself, every host is tried again");
    }

    #[test]
    fn a_url_whose_reading_panics_is_listed_as_an_error() {
        assert_eq!(caught(|| 1), Some(1));
        assert!(caught(|| -> u8 { panic!("a fault in a parser") }).is_none());
        let job = Job { url: "https://a.test/x".into(), role: Role::Page, depth: 2, internal: true, explore: true, hops: 0, tries: 0 };
        let r = unreadable(&job, &CrawlConfig::default()).record;
        assert_eq!((r.address.as_str(), r.status_code, r.status.as_str()), ("https://a.test/x", 0, "Internal Error"));
    }

    #[test]
    fn a_reopened_crawl_counts_its_depth_limit_from_what_it_holds() {
        use crawlcraft_core::config::Limit;
        let mut s = Session::default();
        let mut c = s.config();
        c.urls_per_depth = Limit { on: true, value: 1 };
        s.set_config(c.clone());
        let mut r = PageRecord::new("https://a.test/deep".into(), true, 2);
        (r.status_code, r.content_type) = (200, "text/html".into());
        Arc::make_mut(&mut s.lock().data.records).push(r);
        s.lock().take_settings().expect("the settings compile");
        let mut g = s.lock();
        let (page, new) = (Url::parse("https://a.test/page").expect("url"), Url::parse("https://a.test/new").expect("url"));
        assert!(within_limits(&mut g, &page, "https://a.test/page", 1, &c), "depth 1 is under the limit");
        assert!(!within_limits(&mut g, &new, "https://a.test/new", 2, &c), "depth 2 is already full");
    }

    #[test]
    fn a_crawl_runs_the_analysis_its_settings_had_when_it_started() {
        let mut s = Session::default();
        let mut c = s.config();
        c.crawl_analysis.auto = false;
        s.set_config(c.clone());
        begin(&mut s.lock(), CrawlMode::Spider, &Url::parse("https://a.test/").expect("url")).expect("the crawl starts");
        Arc::make_mut(&mut s.lock().data.records).push(PageRecord::new("https://a.test/".into(), true, 0));
        c.crawl_analysis.auto = true;
        s.set_config(c);
        s.lock().end();
        assert!(s.lock().ended.is_some());
        assert!(!s.analysed(), "a setting switched on mid-crawl waits for the next crawl");
    }

    #[test]
    fn a_soft_404_says_so_in_a_heading_a_short_text_or_its_address() {
        let phrases = crawlcraft_core::config::default_soft_404_phrases();
        let soft = |address: &str, body: &str| {
            let s = html::scan(&format!("<html><body>{body}</body></html>"));
            let mut r = PageRecord::new(address.into(), true, 0);
            (r.titles, r.h1, r.h2) = (s.titles.clone(), s.h1.clone(), s.h2.clone());
            audit(&s, &r, &Url::parse(address).expect("url"), &phrases).soft_404
        };
        let page = "https://a.test/x";
        let long = "word ".repeat(600);
        assert!(soft(page, &format!("<h3>Page <b>Not</b> Found</h3>{long}")));
        assert!(soft(page, "<p>Sorry, this page doesn\u{2019}t\n exist.</p>"), "a short text, whatever its apostrophe and line breaks");
        assert!(!soft(page, &format!("<p>When a page doesn't exist, answer 404.</p>{long}")), "a long text may be about it");
        assert!(!soft(page, "<h1>Room 404</h1>"), "the number alone says nothing");
        assert!(soft("https://a.test/404/", "<p>hello</p>"));
    }

    #[test]
    fn a_changed_threshold_counts_again() {
        use crawlcraft_core::{FilterId, TabId};
        let mut s = Session::default();
        let mut r = PageRecord::new("https://a.test/".into(), true, 0);
        r.status_code = 200;
        r.kind = crawlcraft_core::ContentKind::Html;
        r.titles = vec!["A title of thirty-five characters..".into()];
        Arc::make_mut(&mut s.lock().data.records).push(r);
        s.lock().data.generation += 1;
        let over = |s: &mut Session| s.filter_counts().get(TabId::PageTitles, FilterId::OverChars);
        assert_eq!(over(&mut s), 0);
        let (before, mut c) = (s.view_generation(), s.config());
        c.thresholds.title_over_chars = 20;
        s.set_config(c);
        assert_eq!(over(&mut s), 1);
        assert_ne!(s.view_generation(), before, "so the tables filter again too");
    }

    /// Adds a 200 page and, when `from` is given, a link to it from that page.
    fn add_page(s: &Session, address: &str, from: Option<&str>) {
        let mut d = s.lock();
        let mut r = PageRecord::new(address.into(), true, 0);
        r.status_code = 200;
        r.kind = crawlcraft_core::ContentKind::Html;
        let i = d.data.records.len();
        d.data.index.insert(address.into(), i);
        Arc::make_mut(&mut d.data.records).push(r);
        if let Some(from) = from {
            d.data.links.push(LinkRecord::declared(from, address, LinkKind::Hyperlink));
        }
        d.data.generation += 1;
    }

    #[test]
    fn the_analysis_is_worked_out_from_the_same_data_as_before() {
        let mut s = Session::default();
        add_page(&s, "https://a.test/", None);
        add_page(&s, "https://a.test/b", Some("https://a.test/"));
        add_page(&s, "https://a.test/c", Some("https://a.test/b"));
        let config = s.config();
        let options = AnalysisOptions { steps: Default::default(), ..AnalysisOptions::from(&config) };
        let direct = s.with_data(|d| Analysis::compute_with(&d.records, &d.left_out, &d.links, &d.sitemaps, options.clone()));
        let a = s.analysis();
        for url in ["https://a.test/", "https://a.test/b", "https://a.test/c"] {
            assert_eq!(a.inlinks_of(url), direct.inlinks_of(url), "{url}");
        }
        assert!(a.inlinks_of("https://a.test/c").0 > 0);
    }

    #[test]
    fn a_change_made_while_the_analysis_is_worked_out_neither_corrupts_nor_loses_it() {
        let mut s = Session::default();
        add_page(&s, "https://a.test/", None);
        add_page(&s, "https://a.test/b", Some("https://a.test/"));
        // The inputs the work starts from, then a worker records a link to a new page meanwhile.
        let input = s.analysis_input();
        add_page(&s, "https://a.test/c", Some("https://a.test/"));
        let during = input.compute();
        assert_eq!(during.inlinks_of("https://a.test/c"), (0, 0), "the work sees the data it started from");
        assert_eq!(s.with_data(|d| d.records.len()), 3, "the change itself is kept");
        // The stale result is not served once the data has moved on: the next call works it out again.
        let after = s.analysis();
        assert!(after.inlinks_of("https://a.test/c").0 > during.inlinks_of("https://a.test/c").0);
        assert_eq!(after.inlinks_of("https://a.test/b"), during.inlinks_of("https://a.test/b"));
    }

    #[test]
    fn a_crawl_stopped_while_paused_keeps_its_clock_on_a_re_spider() {
        let mut s = Session::default();
        {
            let mut g = s.lock();
            g.state = SpiderState::Active;
            g.started = Some(Instant::now() - Duration::from_secs(30));
        }
        s.pause();
        s.lock().paused_at = Some(Instant::now() - Duration::from_secs(10));
        s.stop();
        s.lock().reopen();
        assert!(s.lock().paused_at.is_none(), "the pause ended with the stop");
        let before = s.progress().elapsed_secs;
        assert!(before >= 20, "the 10 seconds paused are not counted");
        std::thread::sleep(Duration::from_millis(1100));
        assert!(s.progress().elapsed_secs > before, "the clock runs on in the next run");
    }
}
