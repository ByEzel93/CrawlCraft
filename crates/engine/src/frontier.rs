//! The URLs still to be fetched. Those on a host that is held back wait aside, so the others'
//! turn comes without going over them again and again.

use crate::session::Job;
use crate::throttle::{GaveUp, Throttle};
use std::collections::{HashMap, VecDeque};
use std::time::Instant;

#[derive(Default)]
pub(crate) struct Frontier {
    ready: VecDeque<Job>,
    /// By host; never an empty queue.
    held: HashMap<String, VecDeque<Job>>,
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
    }

    /// The next URL whose host may be asked now.
    pub(crate) fn pop(&mut self, throttle: &Throttle, now: Instant) -> Option<Job> {
        if let Some(host) = self.held.keys().find(|h| throttle.lets(h, now)).cloned()
            && let Some(mut jobs) = self.held.remove(&host)
        {
            let job = jobs.pop_front();
            if !jobs.is_empty() {
                self.held.insert(host, jobs);
            }
            return job;
        }
        while let Some(job) = self.ready.pop_front() {
            let host = host_of(&job.url);
            if let Some(jobs) = self.held.get_mut(host) {
                jobs.push_back(job);
            } else if throttle.lets(host, now) {
                return Some(job);
            } else {
                self.held.insert(host.to_string(), VecDeque::from([job]));
            }
        }
        None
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
