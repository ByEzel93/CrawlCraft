//! Asking an API about crawled pages. Its answers can take long, so they are asked for next to the
//! crawl, in threads of their own, as fast as the settings allow. The crawl ends when both are
//! through.

use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::Hash;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::session::{Shared, SpiderState, lock};

/// Requests under way at once, unless the API says otherwise.
pub(crate) const AT_ONCE: usize = 10;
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
    /// Asked again without others, because the request they shared failed.
    alone: HashSet<J>,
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
            alone: HashSet::new(),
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

    /// Tells when the crawl was stopped.
    pub(crate) fn stopped(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.cancel)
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
    /// Requests under way at once.
    fn at_once(&self) -> usize {
        AT_ONCE
    }
    /// Most jobs one request asks about; 1 when the API takes one at a time.
    fn batch(&self) -> usize {
        1
    }
    /// Asks about several jobs in one request: a verdict for each, in their order.
    fn ask_many(&self, shared: &Mutex<Shared>, jobs: &[Self::Job]) -> Vec<Verdict<Self::Answer, Self::Failure>> {
        jobs.iter().map(|j| self.ask(shared, j)).collect()
    }
}

/// What a failed request means for each page it asked about.
pub(crate) fn each<T>(failing: &Verdict<(), String>) -> Verdict<T, String> {
    match failing {
        Verdict::Halt(why) => Verdict::Halt(why.clone()),
        Verdict::Later(why, wait) => Verdict::Later(why.clone(), *wait),
        Verdict::Failed(why) => Verdict::Failed(why.clone()),
        Verdict::Done(()) => Verdict::Failed(String::new()),
    }
}

/// The time between two requests when so many are allowed a minute.
pub(crate) fn gap(per_minute: u32) -> Duration {
    Duration::from_secs_f64(60.0 / f64::from(per_minute.max(1)))
}

enum Next<J> {
    Ask(Vec<J>),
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
    let together = q.waiting.iter().take(api.batch()).take_while(|j| !q.alone.contains(j)).count();
    let n = together.max(1).min(q.waiting.len());
    if n == 0 {
        return Next::Wait;
    }
    let jobs: Vec<A::Job> = q.waiting.drain(..n).collect();
    q.running += jobs.len();
    q.next = Some(now + api.gap());
    Next::Ask(jobs)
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
    q.alone.remove(&job);
    if let Err(why) = &result {
        q.failed += 1;
        q.last_error = Some(A::words(why));
    } else {
        q.done += 1;
    }
    api.keep(s, &job, result);
}

/// Takes the verdicts on jobs asked about in one request. When the request failed, one of them may be
/// to blame, so each is asked again alone.
fn answered_together<A: Api>(s: &mut Shared, api: &A, jobs: Vec<A::Job>, verdicts: Vec<Verdict<A::Answer, A::Failure>>) {
    let several = jobs.len() > 1;
    let mut verdicts = verdicts.into_iter();
    for job in jobs {
        let q = api.queue(s);
        match verdicts.next() {
            Some(Verdict::Failed(_)) | None if several && q.halted.is_none() => {
                q.running = q.running.saturating_sub(1);
                q.alone.insert(job.clone());
                q.waiting.push_back(job);
            }
            Some(verdict) => answered(s, api, job, verdict),
            None => {
                q.running = q.running.saturating_sub(1);
                q.skipped += 1;
            }
        }
    }
}

fn work<A: Api>(shared: &Mutex<Shared>, cancel: &AtomicBool, api: &A, crew: u64) {
    loop {
        let step = next(&mut lock(shared), api, crew);
        let jobs = match step {
            Next::Ask(jobs) => jobs,
            Next::Wait => {
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
            Next::Leave => return,
        };
        let verdicts = match jobs.as_slice() {
            [one] => vec![api.ask(shared, one)],
            many => api.ask_many(shared, many),
        };
        let mut s = lock(shared);
        // Looked at under the lock `cancel` is set under, so a stopped crawl stays as it was.
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        answered_together(&mut s, api, jobs, verdicts);
        s.finish_if_done();
    }
}

/// Answers about what many pages share, such as their domain. Each is asked for once: while one page
/// asks, the others wait for its answer.
pub(crate) struct Answers<K, V> {
    held: Mutex<Held<K, V>>,
    changed: Condvar,
}

struct Held<K, V> {
    known: HashMap<K, V>,
    asking: HashSet<K>,
}

impl<K, V> Default for Answers<K, V> {
    fn default() -> Self {
        Answers { held: Mutex::new(Held { known: HashMap::new(), asking: HashSet::new() }), changed: Condvar::new() }
    }
}

impl<K: Eq + Hash + Clone, V: Clone> Answers<K, V> {
    /// The answers about `keys` there are, after waiting for those being asked for, and a claim on
    /// the others. Another page may ask for them once the claim is dropped.
    pub(crate) fn claim(&self, keys: impl IntoIterator<Item = K>) -> (HashMap<K, V>, Claim<'_, K, V>) {
        let keys: HashSet<K> = keys.into_iter().collect();
        let held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        // All at once or none, so two pages never wait for each other.
        let busy = |h: &mut Held<K, V>| keys.iter().any(|k| h.asking.contains(k) && !h.known.contains_key(k));
        let mut held = self.changed.wait_while(held, busy).unwrap_or_else(PoisonError::into_inner);
        let (answered, open): (Vec<K>, Vec<K>) = keys.iter().cloned().partition(|k| held.known.contains_key(k));
        held.asking.extend(open.iter().cloned());
        let known = answered.into_iter().filter_map(|k| held.known.get(&k).cloned().map(|v| (k, v))).collect();
        (known, Claim { answers: self, open })
    }
}

/// The right to ask about some things, held until it is dropped.
pub(crate) struct Claim<'a, K: Eq + Hash, V> {
    answers: &'a Answers<K, V>,
    open: Vec<K>,
}

impl<K: Eq + Hash, V> Claim<'_, K, V> {
    /// Keeps the answer about one of them.
    pub(crate) fn keep(&self, key: K, answer: V) {
        self.answers.held.lock().unwrap_or_else(PoisonError::into_inner).known.insert(key, answer);
    }
}

impl<K: Eq + Hash, V> Drop for Claim<'_, K, V> {
    fn drop(&mut self) {
        let mut held = self.answers.held.lock().unwrap_or_else(PoisonError::into_inner);
        for k in &self.open {
            held.asking.remove(k);
        }
        self.answers.changed.notify_all();
    }
}

/// What one request for several pages sends: each thing once, and where each page's answers come
/// from.
pub(crate) struct Batch<V> {
    /// The pages' things to send, each named by its page and its place among the page's things.
    pub(crate) open: Vec<(usize, usize)>,
    /// For each page and thing: the place of its answer among those sent, or what was known.
    slots: Vec<Vec<Result<usize, V>>>,
}

impl<V: Clone + Default> Batch<V> {
    /// Plans one request for the things of each page: a key each, and whether pages share it. A
    /// shared thing is sent once, and not at all when it is `known`.
    pub(crate) fn plan<K: Eq + Hash>(pages: &[Vec<(K, bool)>], known: &HashMap<K, V>) -> Batch<V> {
        let mut open = Vec::new();
        let mut sent: HashMap<&K, usize> = HashMap::new();
        let slots = pages
            .iter()
            .enumerate()
            .map(|(page, things)| {
                things
                    .iter()
                    .enumerate()
                    .map(|(at, (key, shared))| match known.get(key).filter(|_| *shared) {
                        Some(v) => Err(v.clone()),
                        None => {
                            let mut add = || {
                                open.push((page, at));
                                open.len() - 1
                            };
                            Ok(if *shared { *sent.entry(key).or_insert_with(add) } else { add() })
                        }
                    })
                    .collect()
            })
            .collect();
        Batch { open, slots }
    }

    /// Each page's answers, in the order of its things, from `answers` to the things sent.
    pub(crate) fn answers(self, answers: &[V]) -> Vec<Vec<V>> {
        self.slots
            .into_iter()
            .map(|row| row.into_iter().map(|slot| slot.map_or_else(|known| known, |i| answers.get(i).cloned().unwrap_or_default())).collect())
            .collect()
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
    for _ in 0..api.at_once() {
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
    use std::sync::atomic::AtomicUsize;

    use super::*;

    #[test]
    fn what_pages_share_is_asked_for_once_and_again_after_a_failure() {
        let answers: Answers<&str, usize> = Answers::default();
        let asked = AtomicUsize::new(0);
        // The first to ask gets no answer.
        let ask = || {
            let (known, claim) = answers.claim(["a.test"]);
            if known.is_empty() {
                let n = asked.fetch_add(1, Ordering::Relaxed);
                std::thread::sleep(Duration::from_millis(20));
                if n > 0 {
                    claim.keep("a.test", n);
                }
            }
        };
        std::thread::scope(|s| (0..8).for_each(|_| drop(s.spawn(ask))));
        assert_eq!(asked.load(Ordering::Relaxed), 2);
        assert_eq!(answers.claim(["a.test", "b.test"]).0, HashMap::from([("a.test", 1)]));
    }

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

    struct Batches(usize);

    impl Api for Batches {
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
        fn batch(&self) -> usize {
            self.0
        }
    }

    #[test]
    fn waiting_jobs_are_taken_in_batches_no_bigger_than_the_api_takes() {
        let mut s = Shared::new(crawlcraft_core::CrawlConfig::default());
        s.reopen();
        (s.pagespeed.manned, s.pagespeed.crew) = (true, 1);
        s.pagespeed.round((0..7).map(|i| i.to_string()).collect());
        let Next::Ask(first) = next(&mut s, &Batches(3), 1) else { panic!("nothing to ask") };
        assert!(first.len() > 1 && first.len() <= 3);
        assert_eq!(s.pagespeed.progress().running, first.len());
        let Next::Ask(alone) = next(&mut s, &Batches(1), 1) else { panic!("nothing to ask") };
        assert_eq!(alone.len(), 1);
        let Next::Ask(rest) = next(&mut s, &Batches(10), 1) else { panic!("nothing to ask") };
        assert_eq!(first.len() + alone.len() + rest.len(), 7, "every job is asked once");
    }

    #[test]
    fn a_failed_batch_is_asked_again_one_by_one() {
        let mut s = Shared::new(crawlcraft_core::CrawlConfig::default());
        s.reopen();
        (s.pagespeed.manned, s.pagespeed.crew) = (true, 1);
        s.pagespeed.round((0..3).map(|i| i.to_string()).collect());
        let api = Batches(3);
        let Next::Ask(all) = next(&mut s, &api, 1) else { panic!("nothing to ask") };
        let verdicts = all.iter().map(|_| Verdict::Failed("bad address".to_string())).collect();
        answered_together(&mut s, &api, all, verdicts);
        assert_eq!(s.pagespeed.progress().failed, 0, "nobody is blamed yet");
        for verdict in [Verdict::Failed("bad address".into()), Verdict::Done(()), Verdict::Done(())] {
            let Next::Ask(one) = next(&mut s, &api, 1) else { panic!("nothing to ask") };
            assert_eq!(one.len(), 1);
            answered_together(&mut s, &api, one, vec![verdict]);
        }
        let p = s.pagespeed.progress();
        assert_eq!((p.done, p.failed, p.waiting, p.running), (2, 1, 0, 0));
    }

    #[test]
    fn a_batch_sends_what_pages_share_once_and_gives_each_page_its_own_answers() {
        let pages = vec![vec![("a/1", false), ("a", true)], vec![("a/2", false), ("a", true)], vec![("b/1", false), ("b", true)]];
        let known = HashMap::from([("b", 9)]);
        let batch = Batch::plan(&pages, &known);
        let sent: Vec<&str> = batch.open.iter().map(|&(p, at)| pages[p][at].0).collect();
        assert_eq!(sent, ["a/1", "a", "a/2", "b/1"], "the shared host once, the known one not at all");
        let answers: Vec<usize> = sent.iter().map(|k| k.len()).collect();
        assert_eq!(batch.answers(&answers), [vec![3, 1], vec![3, 1], vec![3, 9]]);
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
