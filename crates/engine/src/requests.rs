//! Asking an API about crawled pages. Its answers can take long, so they are asked for next to the
//! crawl, in threads of their own, as fast as the settings allow. The crawl ends when both are
//! through.

use std::collections::{HashMap, VecDeque};
use std::hash::Hash;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::session::{Shared, SpiderState, lock};

/// Requests under way at once.
const AT_ONCE: usize = 10;
/// How often one thing is asked before its failure is reported.
const TRIES: u8 = 3;

/// How far the requests of a crawl are.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub done: usize,
    pub failed: usize,
    /// Being asked now, and waiting for their turn.
    pub running: usize,
    pub waiting: usize,
    /// Never asked, because the requests stopped.
    pub skipped: usize,
    /// Why the requests stopped.
    pub halted: Option<String>,
    /// What went wrong with the one that failed last.
    pub last_error: Option<String>,
}

impl Progress {
    pub fn total(&self) -> usize {
        self.done + self.failed + self.running + self.waiting + self.skipped
    }

    /// This and `other` as one.
    pub(crate) fn with(self, other: Progress) -> Progress {
        Progress {
            done: self.done + other.done,
            failed: self.failed + other.failed,
            running: self.running + other.running,
            waiting: self.waiting + other.waiting,
            skipped: self.skipped + other.skipped,
            halted: self.halted.or(other.halted),
            last_error: self.last_error.or(other.last_error),
        }
    }
}

/// What is still to be asked of one API, and how that went so far.
pub(crate) struct Queue<J> {
    /// The crawl hands over each page it finishes.
    pub(crate) every_page: bool,
    /// Threads are there to ask.
    manned: bool,
    /// Counts the crews put to work. Only the last one takes jobs: an earlier one asks with the key
    /// and settings of its own time.
    crew: u64,
    waiting: VecDeque<J>,
    running: usize,
    tries: HashMap<J, u8>,
    /// The earliest the next request may start.
    next: Option<Instant>,
    done: usize,
    failed: usize,
    skipped: usize,
    halted: Option<String>,
    last_error: Option<String>,
    /// Set when the crawl is stopped or dropped: answers that come later are nobody's.
    cancel: Arc<AtomicBool>,
}

impl<J> Default for Queue<J> {
    fn default() -> Queue<J> {
        Queue {
            every_page: false,
            manned: false,
            crew: 0,
            waiting: VecDeque::new(),
            running: 0,
            tries: HashMap::new(),
            next: None,
            done: 0,
            failed: 0,
            skipped: 0,
            halted: None,
            last_error: None,
            cancel: Arc::default(),
        }
    }
}

impl<J> Queue<J> {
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

    /// Takes what the crawl has just found to ask.
    pub(crate) fn add(&mut self, job: J) {
        if self.halted.is_some() {
            self.skipped += 1;
        } else {
            self.waiting.push_back(job);
        }
    }

    /// Takes what a person asked for. If nothing is under way the numbers shown start anew.
    pub(crate) fn round(&mut self, jobs: Vec<J>) {
        if self.idle() {
            *self = Queue { every_page: self.every_page, manned: self.manned, crew: self.crew, cancel: self.cancel.clone(), ..Queue::default() };
        }
        self.halted = None;
        self.waiting.extend(jobs);
    }

    pub(crate) fn waiting(&self) -> impl Iterator<Item = &J> {
        self.waiting.iter()
    }

    fn halt(&mut self, why: String) {
        self.skipped += self.waiting.len();
        self.waiting.clear();
        self.halted = Some(why);
        self.manned = false;
    }

    pub(crate) fn progress(&self) -> Progress {
        Progress {
            done: self.done,
            failed: self.failed,
            running: self.running,
            waiting: self.waiting.len(),
            skipped: self.skipped,
            halted: self.halted.clone(),
            last_error: self.last_error.clone(),
        }
    }
}

/// What to make of one answer.
#[derive(Debug, PartialEq)]
pub(crate) enum Verdict<T, F> {
    Done(T),
    Failed(F),
    /// Worth asking again, after a pause for every request.
    Later(F, Duration),
    /// Nothing else would fare better: stop, and say why.
    Halt(String),
}

/// An API that is asked about pages.
pub(crate) trait Api: Send + Sync + 'static {
    /// One thing to ask.
    type Job: Clone + Eq + Hash + Send;
    type Answer;
    type Failure;

    /// Why nothing can be asked, such as a missing key.
    fn ready(&self) -> Result<(), String>;
    fn queue<'a>(&self, s: &'a mut Shared) -> &'a mut Queue<Self::Job>;
    /// Asks, without the lock held meanwhile.
    fn ask(&self, shared: &Mutex<Shared>, job: &Self::Job) -> Verdict<Self::Answer, Self::Failure>;
    /// Writes down what came of a job. Its page may have been removed from the results meanwhile.
    fn keep(&self, s: &mut Shared, job: &Self::Job, answer: Result<Self::Answer, Self::Failure>);
    /// A failure in words.
    fn words(why: &Self::Failure) -> String;
    /// The time between the starts of two requests.
    fn gap(&self) -> Duration;
}

/// The time between two requests when so many are allowed a minute.
pub(crate) fn gap(per_minute: u32) -> Duration {
    Duration::from_secs_f64(60.0 / f64::from(per_minute.max(1)))
}

enum Next<J> {
    Ask(J),
    Wait,
    Leave,
}

fn next<A: Api>(s: &mut Shared, api: &A, crew: u64) -> Next<A::Job> {
    let state = s.state;
    let q = api.queue(s);
    if state == SpiderState::Idle || !q.manned || q.crew != crew {
        return Next::Leave;
    }
    let now = Instant::now();
    if state == SpiderState::Paused || q.next.is_some_and(|t| t > now) {
        return Next::Wait;
    }
    let Some(job) = q.waiting.pop_front() else { return Next::Wait };
    q.running += 1;
    q.next = Some(now + api.gap());
    Next::Ask(job)
}

fn answered<A: Api>(s: &mut Shared, api: &A, job: A::Job, verdict: Verdict<A::Answer, A::Failure>) {
    let q = api.queue(s);
    q.running = q.running.saturating_sub(1);
    let result = match verdict {
        Verdict::Done(answer) => Ok(answer),
        Verdict::Failed(why) => Err(why),
        Verdict::Later(why, pause) => {
            if !pause.is_zero() {
                q.next = Some(Instant::now() + pause);
            }
            let tries = q.tries.entry(job.clone()).or_default();
            *tries += 1;
            if *tries < TRIES && q.halted.is_none() {
                q.waiting.push_back(job);
                return;
            }
            Err(why)
        }
        Verdict::Halt(why) => {
            q.skipped += 1;
            q.halt(why);
            return;
        }
    };
    q.tries.remove(&job);
    if let Err(why) = &result {
        q.failed += 1;
        q.last_error = Some(A::words(why));
    } else {
        q.done += 1;
    }
    api.keep(s, &job, result);
}

fn work<A: Api>(shared: &Mutex<Shared>, cancel: &AtomicBool, api: &A, crew: u64) {
    loop {
        let step = next(&mut lock(shared), api, crew);
        let job = match step {
            Next::Ask(job) => job,
            Next::Wait => {
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
            Next::Leave => return,
        };
        let verdict = api.ask(shared, &job);
        let mut s = lock(shared);
        // Looked at under the lock `cancel` is set under, so a stopped crawl stays as it was.
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        answered(&mut s, api, job, verdict);
        s.finish_if_done();
    }
}

/// Puts threads to work on the queue of `api`.
pub(crate) fn man<A: Api>(shared: &Arc<Mutex<Shared>>, api: A) {
    let mut s = lock(shared);
    if api.queue(&mut s).manned {
        return;
    }
    if let Err(why) = api.ready() {
        api.queue(&mut s).halt(why);
        return;
    }
    let api = Arc::new(api);
    let q = api.queue(&mut s);
    q.halted = None;
    q.manned = true;
    // A thread of an earlier crew still waiting for an answer hands it in, and then goes.
    q.crew += 1;
    let crew = q.crew;
    if q.cancel.load(Ordering::Relaxed) {
        q.cancel = Arc::default();
    }
    for _ in 0..AT_ONCE {
        let (shared, cancel, api) = (shared.clone(), q.cancel.clone(), api.clone());
        std::thread::spawn(move || work(&shared, &cancel, &*api, crew));
    }
}

/// The key entered in the settings, or the one in the environment variable `name`.
pub(crate) fn key(entered: &str, name: &str) -> Option<String> {
    let entered = entered.trim();
    if !entered.is_empty() {
        return Some(entered.to_string());
    }
    std::env::var(name).ok().map(|k| k.trim().to_string()).filter(|k| !k.is_empty())
}

/// What one of Google's APIs says about an error: its words, and whether the key is to blame.
pub(crate) fn google_error(error: &Value) -> (Option<String>, bool) {
    let about_key = error["details"].as_array().into_iter().flatten().any(|d| {
        let r = d["reason"].as_str().unwrap_or_default();
        r.starts_with("API_KEY") || r == "SERVICE_DISABLED" || r == "CONSUMER_INVALID"
    });
    (error["message"].as_str().map(str::to_string), about_key)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Echo;

    impl Api for Echo {
        type Job = String;
        type Answer = ();
        type Failure = String;

        fn ready(&self) -> Result<(), String> {
            Ok(())
        }
        fn queue<'a>(&self, s: &'a mut Shared) -> &'a mut Queue<String> {
            &mut s.pagespeed
        }
        fn ask(&self, _: &Mutex<Shared>, _: &String) -> Verdict<(), String> {
            Verdict::Done(())
        }
        fn keep(&self, _: &mut Shared, _: &String, _: Result<(), String>) {}
        fn words(why: &String) -> String {
            why.clone()
        }
        fn gap(&self) -> Duration {
            Duration::ZERO
        }
    }

    #[test]
    fn a_new_round_is_left_to_its_own_threads() {
        let mut s = Shared::new(crawlcraft_core::CrawlConfig::default());
        s.reopen();
        (s.pagespeed.manned, s.pagespeed.crew) = (true, 1);
        s.pagespeed.dismiss();
        s.pagespeed.round(vec!["a".into()]);
        assert!(matches!(next(&mut s, &Echo, 1), Next::Leave), "the last round's thread goes before the new ones are there");
        (s.pagespeed.manned, s.pagespeed.crew) = (true, 2);
        assert!(matches!(next(&mut s, &Echo, 1), Next::Leave), "and after");
        assert!(matches!(next(&mut s, &Echo, 2), Next::Ask(_)));
    }
}
