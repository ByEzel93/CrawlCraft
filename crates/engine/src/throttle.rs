//! Auto Throttle: each host that pushes back (429, 503, dropped connections) is held for a while,
//! then asked again slowly and brought back to full speed as it keeps answering. Other hosts go on
//! untouched. A host that won't recover is given up on. The numbers are in MECHANICS.md ("Speed").

use crate::fetch::FailKind;
use crawlcraft_core::CrawlConfig;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

/// A connection that fails faster than this was refused; a slower one was dropped.
pub(crate) const REFUSED_WITHIN: Duration = Duration::from_secs(1);
/// The longest a host's own Retry-After is waited for.
const LONGEST_RETRY_AFTER: Duration = Duration::from_secs(120);
/// The first hold, how much longer each next one is, and the longest.
const FIRST_HOLD: Duration = Duration::from_secs(5);
const HOLD_GROWTH: u32 = 3;
const LONGEST_HOLD: Duration = Duration::from_secs(60);
/// Holds vary by this share either way, so hosts held together aren't asked together.
const JITTER: f64 = 0.2;
/// The rate a host had is known after this many requests over this long.
const MEASURED_REQUESTS: u32 = 3;
const MEASURED_OVER: Duration = Duration::from_secs(1);
/// After a rate limit: the share of the rate it had, and the least to go on with.
const RATE_AFTER_LIMIT: f64 = 0.5;
const LEAST_SHARE_OF_PEAK: f64 = 0.1;
const LEAST_RATE: f64 = 1.0;
/// Speeding up: one step after this many good answers and this long.
const ANSWERS_PER_STEP: u32 = 5;
const STEP_EVERY: Duration = Duration::from_millis(7500);
const STEP_UP: f64 = 0.1;
/// Near the rate that was too much, steps are half as big.
const CAREFUL_FROM: f64 = 0.75;
/// Giving up: failures in a row at the longest hold, or a silence of this long.
const FAILURES_TO_GIVE_UP: u32 = 10;
const SILENT_FAILURES: u32 = 4;
const SILENT_FOR: Duration = Duration::from_secs(30);
/// A host given up on is tried again this often while others are crawled.
const PROBE_EVERY: Duration = Duration::from_secs(300);
/// How long a recovery stays on show.
const SHOWN_AFTER: Duration = Duration::from_secs(15);

/// What made a host slow down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause {
    RateLimit,
    Connection,
}

/// Why a host isn't asked any more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GaveUp {
    KeptFailing { attempts: u32 },
    LongWait { seconds: u64 },
    Silent,
}

impl GaveUp {
    /// The reason in English, with `{0}` for the number, and that number.
    pub fn text(self) -> (&'static str, String) {
        match self {
            GaveUp::KeptFailing { attempts } => ("still failed after {0} attempts", attempts.to_string()),
            GaveUp::LongWait { seconds } => ("asks for a wait of {0} seconds", seconds.to_string()),
            GaveUp::Silent => ("no longer answers", String::new()),
        }
    }
}

impl std::fmt::Display for GaveUp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (text, n) = self.text();
        f.write_str(&text.replace("{0}", &n))
    }
}

/// When a host may next be asked: now, from a known time (unless its requests change first), or
/// only once one of its requests under way has ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Wake {
    Now,
    At(Instant),
    WhenIdle,
}

/// What the status bar says about the host that is held back most.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Slowed {
    GaveUp { host: String, why: GaveUp },
    Waiting { host: String, seconds: u64, cause: Cause },
    SpeedingUp { host: String, cause: Cause },
    Recovered,
}

/// The whole of it: the state now, the last hold and how many there were.
#[derive(Clone, Debug)]
pub struct Throttling {
    pub now: Slowed,
    pub last_hold: Option<(String, u64)>,
    pub holds: u32,
}

/// What came of a request, as far as the host's health goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Answer {
    Good,
    /// 429 or 503, with the Retry-After it carried.
    RateLimited(Option<Duration>),
    Failed(FailKind),
}

impl Answer {
    pub(crate) fn of_status(status: u16, retry_after: Option<&str>) -> Answer {
        if matches!(status, 429 | 503) { Answer::RateLimited(retry_after.and_then(wait_asked)) } else { Answer::Good }
    }
}

/// A Retry-After value: seconds, or a date.
fn wait_asked(value: &str) -> Option<Duration> {
    let v = value.trim();
    if let Ok(secs) = v.parse::<i64>() {
        return Some(Duration::from_secs(secs.max(0).unsigned_abs()));
    }
    let at = chrono::DateTime::parse_from_rfc2822(v).ok()?;
    Some((at.with_timezone(&chrono::Utc) - chrono::Utc::now()).to_std().unwrap_or_default())
}

#[derive(Debug)]
struct Host {
    slowed: Option<Cause>,
    gave_up: Option<GaveUp>,
    /// Held until then.
    until: Instant,
    hold: Duration,
    /// Requests at once, and per second (infinite: no cap).
    at_once: u32,
    rate: f64,
    /// The rate that was too much, and the highest one measured.
    ceiling: f64,
    peak: f64,
    next_slot: Option<Instant>,
    /// Requests since the last hold or step back, to measure the rate by.
    requests: u32,
    since: Option<Instant>,
    /// Failures in a row: how many, the first and the last, and how long we held in between.
    failures: u32,
    first_failure: Option<Instant>,
    last_failure: Instant,
    held: Duration,
    held_from: Option<Instant>,
    /// Good answers since the last step up.
    good: u32,
    stepped: Instant,
}

impl Host {
    fn new(now: Instant) -> Host {
        Host {
            slowed: None,
            gave_up: None,
            until: now,
            hold: Duration::ZERO,
            at_once: u32::MAX,
            rate: f64::INFINITY,
            ceiling: f64::INFINITY,
            peak: 0.0,
            next_slot: None,
            requests: 0,
            since: None,
            failures: 0,
            first_failure: None,
            last_failure: now,
            held: Duration::ZERO,
            held_from: None,
            good: 0,
            stepped: now,
        }
    }

    /// When the host may next be asked, with `running` requests to it under way.
    fn wake(&self, running: u32, now: Instant) -> Wake {
        if self.gave_up.is_some() {
            if running > 0 {
                return Wake::WhenIdle;
            }
            let probe = self.last_failure + PROBE_EVERY;
            return if now >= probe { Wake::Now } else { Wake::At(probe) };
        }
        if self.slowed.is_none() {
            return Wake::Now;
        }
        if running >= self.at_once {
            return Wake::WhenIdle;
        }
        let free = self.next_slot.map_or(self.until, |t| t.max(self.until));
        if now >= free { Wake::Now } else { Wake::At(free) }
    }

    fn measured(&self, now: Instant) -> Option<f64> {
        let over = now.duration_since(self.since?);
        (over >= MEASURED_OVER && self.requests >= MEASURED_REQUESTS).then(|| f64::from(self.requests) / over.as_secs_f64())
    }

    fn measure_anew(&mut self) {
        self.requests = 0;
        self.since = None;
    }

    /// How long of this run of failures was our own waiting.
    fn held_so_far(&self, now: Instant) -> Duration {
        let Some(from) = self.held_from else { return self.held };
        let from = self.first_failure.map_or(from, |f| from.max(f));
        self.held + now.min(self.until).saturating_duration_since(from)
    }

    fn failed(&mut self, now: Instant) {
        self.failures += 1;
        self.last_failure = now;
        if self.first_failure.is_none() {
            self.first_failure = Some(now);
            self.held = Duration::ZERO;
        }
    }

    /// Holds the host, unless it already is (an answer to a request sent before the hold). `most`
    /// is the Max URL/s set, `jitter` from -1 to 1. Says whether a new hold began.
    fn slow_down(&mut self, cause: Cause, asked: Option<Duration>, most: f64, jitter: f64, now: Instant) -> bool {
        self.failed(now);
        let asked = asked.filter(|d| !d.is_zero());
        if self.slowed.is_some() && now < self.until {
            if let Some(d) = asked {
                self.until = self.until.max(now + d);
            }
            return false;
        }
        let measured = self.measured(now);
        if let Some(rate) = measured {
            self.peak = self.peak.max(rate);
            self.ceiling = rate;
        }
        self.hold = if self.slowed.is_some() { (self.hold * HOLD_GROWTH).clamp(FIRST_HOLD, LONGEST_HOLD) } else { FIRST_HOLD };
        self.slowed = Some(cause);
        self.at_once = if cause == Cause::RateLimit { 1 } else { 2 };
        if let (Cause::RateLimit, Some(rate)) = (cause, measured) {
            let least = (self.peak * LEAST_SHARE_OF_PEAK).max(LEAST_RATE).min(most);
            self.rate = self.rate.min(rate * RATE_AFTER_LIMIT).max(least);
        }
        self.next_slot = None;
        self.good = 0;
        self.stepped = now;
        self.measure_anew();
        self.held = self.held_so_far(now);
        self.held_from = Some(now);
        self.until = now + asked.unwrap_or_else(|| self.hold.mul_f64(1.0 + jitter * JITTER));
        if self.failures >= FAILURES_TO_GIVE_UP && self.hold >= LONGEST_HOLD {
            self.gave_up = Some(GaveUp::KeptFailing { attempts: self.failures });
        }
        true
    }

    fn silent(&self, now: Instant) -> bool {
        let Some(first) = self.first_failure else { return false };
        self.failures >= SILENT_FAILURES && now.duration_since(first).saturating_sub(self.held_so_far(now)) >= SILENT_FOR
    }

    /// A good answer: the failures are over, and a slowed host goes a step faster now and then.
    fn answered(&mut self, threads: u32, most: f64, now: Instant) {
        self.failures = 0;
        self.first_failure = None;
        if self.gave_up.take().is_some() {
            // Back from silence: carefully, as after a dropped connection.
            self.slowed.get_or_insert(Cause::Connection);
            self.at_once = 2;
            self.hold = FIRST_HOLD;
            self.until = now;
            self.good = 0;
            self.stepped = now;
            self.measure_anew();
            return;
        }
        if self.slowed.is_none() {
            return;
        }
        self.good += 1;
        if self.good < ANSWERS_PER_STEP || now.duration_since(self.stepped) < STEP_EVERY {
            return;
        }
        self.good = 0;
        self.stepped = now;
        self.at_once = self.at_once.saturating_add(1).min(threads);
        if self.rate.is_finite() {
            let step = if self.rate >= self.ceiling * CAREFUL_FROM { STEP_UP / 2.0 } else { STEP_UP };
            self.rate = (self.rate * (1.0 + step)).min(most);
        }
        let full = if most.is_finite() { most } else { self.ceiling };
        if self.at_once >= threads && self.rate >= full {
            self.slowed = None;
        }
    }

    fn seconds_left(&self, now: Instant) -> u64 {
        self.until.saturating_duration_since(now).as_secs_f64().ceil() as u64
    }
}

/// Every host's state, and what to show of it.
#[derive(Debug, Default)]
pub(crate) struct Throttle {
    /// Only hosts in some trouble.
    hosts: HashMap<String, Host>,
    /// Requests under way per host.
    running: HashMap<String, u32>,
    holds: u32,
    last_hold: Option<(String, u64)>,
    recovered: Option<Instant>,
    /// Hosts whose hold may have changed since the frontier last looked (all of them after `forget(None)`).
    changed: HashSet<String>,
    all_changed: bool,
    /// How many hosts `wake` has checked, for the test that a pop does not check them all.
    #[cfg(test)]
    pub(crate) wakes_checked: std::cell::Cell<u64>,
}

/// The Max URL/s set, or infinity.
fn most(config: &CrawlConfig) -> f64 {
    if config.limit_rate { f64::from(config.max_urls_per_sec.max(0.1)) } else { f64::INFINITY }
}

impl Throttle {
    /// When a request to the host may start (see `Wake`).
    pub(crate) fn wake(&self, host: &str, now: Instant) -> Wake {
        #[cfg(test)]
        {
            self.wakes_checked.set(self.wakes_checked.get() + 1);
        }
        self.hosts.get(host).map_or(Wake::Now, |h| h.wake(self.running.get(host).copied().unwrap_or(0), now))
    }

    /// The hosts whose hold may have changed since the last call; `None` when any may have.
    pub(crate) fn take_changed(&mut self) -> Option<HashSet<String>> {
        let all = std::mem::take(&mut self.all_changed);
        let hosts = std::mem::take(&mut self.changed);
        (!all).then_some(hosts)
    }

    fn mark(&mut self, host: &str) {
        if !self.all_changed {
            self.changed.insert(host.to_string());
        }
    }

    pub(crate) fn begin(&mut self, host: &str, now: Instant) {
        *self.running.entry(host.to_string()).or_default() += 1;
        if let Some(h) = self.hosts.get_mut(host) {
            h.since.get_or_insert(now);
            h.requests += 1;
            h.next_slot = h.rate.is_finite().then(|| now + Duration::from_secs_f64(1.0 / h.rate));
        }
    }

    pub(crate) fn end(&mut self, host: &str) {
        if let Some(n) = self.running.get_mut(host) {
            *n = n.saturating_sub(1);
            if *n == 0 {
                self.running.remove(host);
            }
        }
    }

    /// Takes in what came of a request. `jitter` is from -1 to 1.
    pub(crate) fn note(&mut self, host: &str, answer: Answer, config: &CrawlConfig, jitter: f64, now: Instant) {
        if !config.auto_throttle {
            return;
        }
        self.mark(host);
        if answer == Answer::Good {
            let Some(h) = self.hosts.get_mut(host) else { return };
            let was_slowed = h.slowed.is_some();
            h.answered(config.max_threads.clamp(1, 32) as u32, most(config), now);
            if h.slowed.is_none() {
                self.hosts.remove(host);
                if was_slowed {
                    self.recovered = Some(now);
                }
            }
            return;
        }
        let h = self.hosts.entry(host.to_string()).or_insert_with(|| Host::new(now));
        let began = match answer {
            Answer::RateLimited(Some(d)) if d > LONGEST_RETRY_AFTER && config.stop_on_long_retry_after => {
                h.failed(now);
                h.gave_up = Some(GaveUp::LongWait { seconds: d.as_secs() });
                false
            }
            Answer::RateLimited(d) => h.slow_down(Cause::RateLimit, d.map(|d| d.min(LONGEST_RETRY_AFTER)), most(config), jitter, now),
            Answer::Failed(FailKind::Dropped) => h.slow_down(Cause::Connection, None, most(config), jitter, now),
            Answer::Failed(_) | Answer::Good => {
                h.failed(now);
                false
            }
        };
        if config.pause_on_unreachable && matches!(answer, Answer::Failed(_)) && h.gave_up.is_none() && h.silent(now) {
            h.gave_up = Some(GaveUp::Silent);
        }
        if began {
            self.holds += 1;
            self.last_hold = Some((host.to_string(), h.seconds_left(now)));
            self.recovered = None;
        }
    }

    /// Whether a URL that came to nothing on its `tries`-th try (from 0) is asked for again.
    pub(crate) fn retries(&self, host: &str, answer: Answer, status: u16, tries: u32, config: &CrawlConfig) -> bool {
        let most = match answer {
            Answer::Failed(FailKind::Dropped) => config.connection_retries,
            Answer::Failed(FailKind::Tls) => 0,
            Answer::Failed(_) => config.connection_retries.min(1),
            Answer::RateLimited(_) if config.auto_throttle => config.rate_limit_retries.max(if status >= 500 { config.retries_5xx } else { 0 }),
            _ if status >= 500 => config.retries_5xx,
            _ => 0,
        };
        tries < most && self.gave_up(host).is_none()
    }

    pub(crate) fn gave_up(&self, host: &str) -> Option<GaveUp> {
        self.hosts.get(host).and_then(|h| h.gave_up)
    }

    /// Starts over with every host (`None`), or with one.
    pub(crate) fn forget(&mut self, host: Option<&str>) {
        match host {
            Some(h) => {
                self.hosts.remove(h);
                self.mark(h);
            }
            None => {
                self.hosts.clear();
                self.recovered = None;
                self.changed.clear();
                self.all_changed = true;
            }
        }
    }

    pub(crate) fn status(&self, now: Instant) -> Option<Throttling> {
        let state = |(host, h): (&String, &Host)| match (h.gave_up, h.slowed) {
            (Some(why), _) => Slowed::GaveUp { host: host.clone(), why },
            (None, cause) => {
                let (host, cause) = (host.clone(), cause.unwrap_or(Cause::Connection));
                if now < h.until { Slowed::Waiting { host, seconds: h.seconds_left(now), cause } } else { Slowed::SpeedingUp { host, cause } }
            }
        };
        let worst = self.hosts.iter().filter(|(_, h)| h.slowed.is_some() || h.gave_up.is_some()).max_by_key(|(_, h)| (h.gave_up.is_some(), h.until)).map(state);
        let recovered = || self.recovered.filter(|t| now.duration_since(*t) < SHOWN_AFTER).map(|_| Slowed::Recovered);
        Some(Throttling { now: worst.or_else(recovered)?, last_hold: self.last_hold.clone(), holds: self.holds })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOST: &str = "example.com";

    impl Throttle {
        pub(crate) fn lets(&self, host: &str, now: Instant) -> bool {
            self.wake(host, now) == Wake::Now
        }
    }

    fn limited(t: &mut Throttle, c: &CrawlConfig, now: Instant) {
        t.begin(HOST, now);
        t.note(HOST, Answer::RateLimited(None), c, 0.0, now);
        t.end(HOST);
    }

    /// Asks whenever the host may be asked, for as long as `lasts`, and says how many times it was.
    fn asks(t: &mut Throttle, c: &CrawlConfig, answer: Answer, now: &mut Instant, lasts: Duration) -> usize {
        let (end, mut n) = (*now + lasts, 0);
        while *now < end {
            if t.lets(HOST, *now) {
                t.begin(HOST, *now);
                t.note(HOST, answer, c, 0.0, *now);
                t.end(HOST);
                n += 1;
            }
            *now += Duration::from_millis(100);
        }
        n
    }

    #[test]
    fn a_rate_limited_host_waits_and_then_gets_back_to_full_speed() {
        let (mut t, c, mut now) = (Throttle::default(), CrawlConfig::default(), Instant::now());
        limited(&mut t, &c, now);
        assert!(!t.lets(HOST, now) && t.lets("other.com", now), "only that host waits");
        assert!(matches!(t.status(now).map(|s| s.now), Some(Slowed::Waiting { cause: Cause::RateLimit, .. })));
        now += LONGEST_HOLD;
        // One at a time at first.
        assert!(t.lets(HOST, now));
        t.begin(HOST, now);
        assert!(!t.lets(HOST, now));
        t.end(HOST);
        asks(&mut t, &c, Answer::Good, &mut now, Duration::from_secs(120));
        for _ in 0..c.max_threads {
            assert!(t.lets(HOST, now));
            t.begin(HOST, now);
        }
        assert_eq!(t.status(now).map(|s| s.now), None, "the recovery is shown for a moment only");
    }

    #[test]
    fn each_wait_in_a_row_is_longer_and_the_last_gives_up() {
        let (mut t, c, mut now) = (Throttle::default(), CrawlConfig::default(), Instant::now());
        let mut waits = Vec::new();
        while t.gave_up(HOST).is_none() {
            assert!(waits.len() < 50, "never gave up");
            limited(&mut t, &c, now);
            let from = now;
            while t.gave_up(HOST).is_none() && !t.lets(HOST, now) {
                now += Duration::from_millis(100);
            }
            waits.push(now - from);
        }
        assert!(waits[1] > waits[0] && waits[2] > waits[1], "{waits:?}");
        assert!(matches!(t.gave_up(HOST), Some(GaveUp::KeptFailing { .. })));
        assert!(!t.retries(HOST, Answer::RateLimited(None), 429, 0, &c));
        // It is tried again now and then, and an answer brings it back.
        assert!(!t.lets(HOST, now) && t.lets(HOST, now + PROBE_EVERY));
        t.note(HOST, Answer::Good, &c, 0.0, now + PROBE_EVERY);
        assert!(t.gave_up(HOST).is_none());
    }

    #[test]
    fn a_silent_host_is_given_up_on_only_if_the_setting_says_so() {
        let refused = Answer::Failed(FailKind::Refused);
        for pause in [true, false] {
            let c = CrawlConfig { pause_on_unreachable: pause, ..CrawlConfig::default() };
            let (mut t, mut now) = (Throttle::default(), Instant::now());
            asks(&mut t, &c, refused, &mut now, SILENT_FOR / 2);
            assert_eq!(t.gave_up(HOST), None, "too early to tell");
            asks(&mut t, &c, refused, &mut now, SILENT_FOR);
            assert_eq!(t.gave_up(HOST), pause.then_some(GaveUp::Silent));
        }
    }

    #[test]
    fn time_spent_waiting_is_not_silence() {
        let (mut t, c, mut now) = (Throttle::default(), CrawlConfig::default(), Instant::now());
        // Four dropped connections take over 30 seconds, nearly all of it our own waits.
        let n = asks(&mut t, &c, Answer::Failed(FailKind::Dropped), &mut now, Duration::from_secs(70));
        assert!(n >= SILENT_FAILURES as usize);
        assert_eq!(t.gave_up(HOST), None);
    }

    #[test]
    fn a_long_retry_after_stops_the_host_or_is_cut_short() {
        let long = Answer::of_status(429, Some("3600"));
        for stop in [true, false] {
            let c = CrawlConfig { stop_on_long_retry_after: stop, ..CrawlConfig::default() };
            let (mut t, now) = (Throttle::default(), Instant::now());
            t.note(HOST, long, &c, 0.0, now);
            assert_eq!(t.gave_up(HOST), stop.then_some(GaveUp::LongWait { seconds: 3600 }));
            assert_eq!(t.lets(HOST, now + LONGEST_RETRY_AFTER), !stop);
        }
    }

    #[test]
    fn retries_go_by_what_went_wrong() {
        let (t, c) = (Throttle::default(), CrawlConfig { connection_retries: 5, retries_5xx: 1, ..CrawlConfig::default() });
        let tries = |c: &CrawlConfig, a, status| (0..20).take_while(|n| t.retries(HOST, a, status, *n, c)).count() as u32;
        let limited = Answer::RateLimited(None);
        assert_eq!(tries(&c, limited, 429), c.rate_limit_retries);
        assert_eq!(tries(&c, Answer::Good, 500), c.retries_5xx);
        assert_eq!(tries(&c, Answer::Good, 404), 0);
        assert_eq!(tries(&c, Answer::Failed(FailKind::Dropped), 0), c.connection_retries);
        assert!(tries(&c, Answer::Failed(FailKind::Refused), 0) < c.connection_retries);
        let off = CrawlConfig { auto_throttle: false, ..c.clone() };
        assert_eq!((tries(&off, limited, 429), tries(&off, limited, 503)), (0, c.retries_5xx));
    }
}
