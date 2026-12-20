//! The URLs still to be fetched. Those on a host that is held back wait aside, so the others'
//! turn comes without going over them again and again. A held host waits in one of two places:
//! `timed` (it may be asked from a known moment) or `waiting` (it may be asked once one of its
//! requests under way ends; there is at most one such host per request, so checking them is cheap).

use crate::session::Job;
use crate::throttle::{GaveUp, Throttle, Wake};
use std::cmp::Reverse;
use std::collections::{BTreeSet, BinaryHeap, HashMap, VecDeque};
use std::time::Instant;

#[derive(Default)]
pub(crate) struct Frontier {
    ready: VecDeque<Job>,
    /// By host; never an empty queue.
    held: HashMap<String, VecDeque<Job>>,
    /// Held hosts due from a moment, earliest first. An entry counts only if `due` still has that moment.
    timed: BinaryHeap<Reverse<(Instant, String)>>,
    due: HashMap<String, Instant>,
    /// Held hosts waiting for one of their requests to end.
    waiting: BTreeSet<String>,
}

/// The host a normalised address is on, with its port if it names one.
pub(crate) fn host_of(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    authority.rsplit_once('@').map_or(authority, |(_, h)| h)
}

impl Frontier {
    pub(crate) fn push_back(&mut self, job: Job) {
        self.ready.push_back(job);
    }

    pub(crate) fn extend(&mut self, jobs: impl IntoIterator<Item = Job>) {
        self.ready.extend(jobs);
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.ready.is_empty() && self.held.is_empty()
    }

    /// Every URL left, those held back last.
    pub(crate) fn jobs(&self) -> impl Iterator<Item = &Job> {
        self.ready.iter().chain(self.held.values().flatten())
    }

    pub(crate) fn clear(&mut self) {
        self.ready.clear();
        self.held.clear();
        self.timed.clear();
        self.due.clear();
        self.waiting.clear();
    }

    /// The next URL whose host may be asked now.
    pub(crate) fn pop(&mut self, throttle: &mut Throttle, now: Instant) -> Option<Job> {
        self.refile(throttle, now);
        loop {
            match self.timed.peek() {
                Some(Reverse((at, _))) if *at <= now => {}
                _ => break,
            }
            let Some(Reverse((at, host))) = self.timed.pop() else { break };
            if self.due.get(&host) == Some(&at)
                && let Some(job) = self.take(&host, throttle, now)
            {
                return Some(job);
            }
        }
        for host in self.waiting.iter().cloned().collect::<Vec<_>>() {
            if let Some(job) = self.take(&host, throttle, now) {
                return Some(job);
            }
        }
        while let Some(job) = self.ready.pop_front() {
            let host = host_of(&job.url);
            if let Some(jobs) = self.held.get_mut(host) {
                jobs.push_back(job);
                continue;
            }
            let wake = throttle.wake(host, now);
            if wake == Wake::Now {
                return Some(job);
            }
            self.file(host, wake, now);
            self.held.insert(host.to_string(), VecDeque::from([job]));
        }
        None
    }

    /// Takes the next URL of a held host if it may be asked now. Otherwise the host is filed where it waits.
    fn take(&mut self, host: &str, throttle: &Throttle, now: Instant) -> Option<Job> {
        let wake = throttle.wake(host, now);
        if wake != Wake::Now {
            self.file(host, wake, now);
            return None;
        }
        self.unfile(host);
        let jobs = self.held.get_mut(host)?;
        let job = jobs.pop_front();
        if jobs.is_empty() {
            self.held.remove(host);
        } else {
            // Its request is counted only once this URL is begun, so the host is looked at again on the next pop.
            self.file(host, Wake::Now, now);
        }
        job
    }

    /// Files again the held hosts whose holds the throttle has changed (every held host, if it says so).
    fn refile(&mut self, throttle: &mut Throttle, now: Instant) {
        let hosts: Vec<String> = match throttle.take_changed() {
            None => self.held.keys().cloned().collect(),
            Some(hosts) => hosts.into_iter().filter(|h| self.held.contains_key(h)).collect(),
        };
        for host in hosts {
            let wake = throttle.wake(&host, now);
            self.file(&host, wake, now);
        }
    }

    /// Puts a held host where it waits for `wake`: `timed` from that moment, or `waiting`.
    fn file(&mut self, host: &str, wake: Wake, now: Instant) {
        self.unfile(host);
        let at = match wake {
            Wake::Now => now,
            Wake::At(at) => at,
            Wake::WhenIdle => {
                self.waiting.insert(host.to_string());
                return;
            }
        };
        self.due.insert(host.to_string(), at);
        self.timed.push(Reverse((at, host.to_string())));
    }

    /// Takes a host out of `timed` and `waiting`; a heap entry left behind no longer counts.
    fn unfile(&mut self, host: &str) {
        self.due.remove(host);
        self.waiting.remove(host);
    }

    /// The hosts with URLs left, when all of them were given up on (else none).
    pub(crate) fn given_up(&self, throttle: &Throttle) -> Vec<(String, GaveUp)> {
        if !self.ready.is_empty() {
            return Vec::new();
        }
        let hosts: Option<Vec<_>> = self.held.keys().map(|h| Some((h.clone(), throttle.gave_up(h)?))).collect();
        let mut hosts = hosts.unwrap_or_default();
        hosts.sort_by(|a, b| a.0.cmp(&b.0));
        hosts
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::throttle::Answer;
    use crawlcraft_core::CrawlConfig;
    use std::time::Duration;

    const A: &str = "a.example";
    const B: &str = "b.example";
    const STEP: Duration = Duration::from_millis(100);

    fn url(host: &str, n: u32) -> String {
        format!("https://{host}/{n}")
    }

    fn page(host: &str, n: u32) -> Job {
        Job::test_page(&url(host, n))
    }

    /// A throttle in which `host` was just rate limited, so it is held for a while.
    fn limited(host: &str, now: Instant) -> Throttle {
        let mut t = Throttle::default();
        t.note(host, Answer::RateLimited(None), &CrawlConfig::default(), 0.0, now);
        t
    }

    fn lets(t: &Throttle, host: &str, now: Instant) -> bool {
        t.wake(host, now) == Wake::Now
    }

    /// Steps time on from `from` until the throttle lets `host` be asked; returns that moment.
    fn until_it_lets(t: &Throttle, host: &str, from: Instant) -> Instant {
        let mut now = from;
        while !lets(t, host, now) {
            now += STEP;
            assert!(now < from + Duration::from_secs(3600), "{host} is never let");
        }
        now
    }

    fn pop_url(q: &mut Frontier, t: &mut Throttle, now: Instant) -> Option<String> {
        q.pop(t, now).map(|j| j.url)
    }

    #[test]
    fn with_no_host_held_the_urls_come_out_in_order() {
        let (mut q, mut t, now) = (Frontier::default(), Throttle::default(), Instant::now());
        q.extend([page(A, 1), page(B, 1), page(A, 2)]);
        let got: Vec<_> = std::iter::from_fn(|| pop_url(&mut q, &mut t, now)).collect();
        assert_eq!(got, [url(A, 1), url(B, 1), url(A, 2)]);
    }

    #[test]
    fn a_held_host_does_not_hold_up_the_others_and_keeps_its_own_order() {
        let now = Instant::now();
        let mut t = limited(A, now);
        let mut q = Frontier::default();
        q.extend([page(A, 1), page(A, 2), page(B, 1)]);
        assert_eq!(pop_url(&mut q, &mut t, now), Some(url(B, 1)));
        assert_eq!(pop_url(&mut q, &mut t, now), None);
        let when = until_it_lets(&t, A, now);
        assert_eq!(pop_url(&mut q, &mut t, when), Some(url(A, 1)));
        t.begin(A, when);
        assert_eq!(pop_url(&mut q, &mut t, when), None, "one request at a time");
        t.end(A);
        assert_eq!(pop_url(&mut q, &mut t, when), Some(url(A, 2)));
    }

    #[test]
    fn a_held_host_is_not_popped_before_it_may_be_asked() {
        let now = Instant::now();
        let mut t = limited(A, now);
        let mut q = Frontier::default();
        q.push_back(page(A, 1));
        let mut s = now;
        while !lets(&t, A, s) {
            assert_eq!(pop_url(&mut q, &mut t, s), None, "popped at {s:?}, before it may be asked");
            s += STEP;
        }
        assert!(s > now, "the host was held");
        assert_eq!(pop_url(&mut q, &mut t, s), Some(url(A, 1)));
    }

    #[test]
    fn a_host_held_by_its_own_request_is_asked_again_as_soon_as_that_request_ends() {
        let now = Instant::now();
        let mut t = limited(A, now);
        let mut q = Frontier::default();
        q.extend([page(A, 1), page(A, 2)]);
        let when = until_it_lets(&t, A, now);
        assert_eq!(pop_url(&mut q, &mut t, when), Some(url(A, 1)));
        t.begin(A, when);
        assert_eq!(pop_url(&mut q, &mut t, when), None);
        t.end(A);
        assert_eq!(pop_url(&mut q, &mut t, when), Some(url(A, 2)), "no time has passed since the request ended");
    }

    #[test]
    fn a_given_up_host_is_probed_only_when_idle_and_after_its_probe_interval() {
        let now = Instant::now();
        let mut t = Throttle::default();
        t.note(A, Answer::of_status(429, Some("3600")), &CrawlConfig::default(), 0.0, now);
        assert!(t.gave_up(A).is_some());
        let mut q = Frontier::default();
        q.push_back(page(A, 1));
        assert_eq!(pop_url(&mut q, &mut t, now), None);
        let probe = until_it_lets(&t, A, now);
        assert!(probe > now);
        t.begin(A, probe);
        assert_eq!(pop_url(&mut q, &mut t, probe), None, "not probed while a request is under way");
        t.end(A);
        assert_eq!(pop_url(&mut q, &mut t, probe), Some(url(A, 1)));
    }

    #[test]
    fn a_good_answer_that_ends_a_give_up_frees_the_held_urls_at_once() {
        let now = Instant::now();
        let mut t = Throttle::default();
        t.note(A, Answer::of_status(429, Some("3600")), &CrawlConfig::default(), 0.0, now);
        let mut q = Frontier::default();
        q.push_back(page(A, 1));
        assert_eq!(pop_url(&mut q, &mut t, now), None);
        t.note(A, Answer::Good, &CrawlConfig::default(), 0.0, now);
        assert_eq!(pop_url(&mut q, &mut t, now), Some(url(A, 1)));
    }

    #[test]
    fn forgetting_a_host_frees_its_held_urls_at_once() {
        let now = Instant::now();
        let mut t = limited(A, now);
        let mut q = Frontier::default();
        q.extend([page(A, 1), page(A, 2)]);
        assert_eq!(pop_url(&mut q, &mut t, now), None);
        t.forget(Some(A));
        assert_eq!(pop_url(&mut q, &mut t, now), Some(url(A, 1)));
    }

    #[test]
    fn a_held_host_due_earlier_is_asked_first_though_queued_later() {
        let now = Instant::now();
        let mut t = limited(B, now);
        t.note(A, Answer::RateLimited(None), &CrawlConfig::default(), 0.0, now + STEP);
        let mut q = Frontier::default();
        q.extend([page(A, 1), page(B, 1)]);
        assert_eq!(pop_url(&mut q, &mut t, now), None);
        let late = now + Duration::from_secs(60);
        assert_eq!(pop_url(&mut q, &mut t, late), Some(url(B, 1)), "B is due first, though A was queued first");
        assert_eq!(pop_url(&mut q, &mut t, late), Some(url(A, 1)));
    }

    #[test]
    fn a_pop_does_not_check_every_held_host() {
        const HOSTS: usize = 10_000;
        let now = Instant::now();
        let mut t = Throttle::default();
        let names: Vec<String> = (0..HOSTS).map(|i| format!("h{i}.example")).collect();
        for host in &names {
            t.note(host, Answer::RateLimited(None), &CrawlConfig::default(), 0.0, now);
        }
        let mut q = Frontier::default();
        q.extend(names.iter().map(|host| page(host, 1)));
        assert_eq!(pop_url(&mut q, &mut t, now), None);
        let before = t.wakes_checked.get();
        assert_eq!(pop_url(&mut q, &mut t, now), None);
        let checks = t.wakes_checked.get() - before;
        assert!(checks < HOSTS as u64 / 100, "one pop checked {checks} of {HOSTS} held hosts");

        let when = until_it_lets(&t, &names[0], now);
        let before = t.wakes_checked.get();
        let mut popped = 0;
        while let Some(job) = q.pop(&mut t, when) {
            let host = host_of(&job.url).to_string();
            t.begin(&host, when);
            t.end(&host);
            popped += 1;
        }
        assert_eq!(popped, HOSTS);
        let checks = t.wakes_checked.get() - before;
        assert!(checks < 10 * HOSTS as u64, "releasing them checked {checks} hosts");
    }
}
