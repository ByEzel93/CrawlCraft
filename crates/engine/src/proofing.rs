//! What the spelling and grammar check found over a whole crawl, and what a person does about it:
//! accept a word, switch a rule off, or check the crawled pages again with other settings.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use crawlcraft_core::PageRecord;
use crawlcraft_core::spelling::{Accepted, ErrorKind, LanguageError, primary, rule_of};

use crate::reports::Table;
use crate::session::{Session, Shared, SpiderState, lock};
use crate::spelling::{self, Checker};

/// Most threads that check pages again at once.
const THREADS: usize = 8;

/// One error over the crawl.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// The language of the pages it was found on.
    pub language: String,
    /// How often, and on how many pages.
    pub count: usize,
    pub urls: usize,
    /// The first page that has it, and the error as it stands there.
    pub first: String,
    pub error: LanguageError,
}

/// An error on a page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OnPage {
    pub url: String,
    pub language: String,
    pub error: LanguageError,
}

/// How many pages were checked.
pub fn checked(records: &[PageRecord]) -> usize {
    records.iter().filter(|r| r.audit.language.is_some()).count()
}

/// Each different error, those on the most pages first.
pub fn summary(records: &[PageRecord]) -> Vec<Found> {
    let mut at: HashMap<(ErrorKind, &str, &str, &str), (usize, usize)> = HashMap::new();
    let mut found: Vec<Found> = Vec::new();
    for (page, r) in records.iter().enumerate() {
        let Some(l) = r.audit.language.as_deref() else { continue };
        for e in &l.errors {
            let (i, last) = at.entry((e.kind, &e.text, &e.detail, primary(&l.language))).or_insert_with(|| {
                found.push(Found { language: l.language.clone(), count: 0, urls: 0, first: r.address.clone(), error: e.clone() });
                (found.len() - 1, usize::MAX)
            });
            if let Some(entry) = found.get_mut(*i) {
                entry.count += 1;
                if *last != page {
                    entry.urls += 1;
                    *last = page;
                }
            }
        }
    }
    found.sort_by_key(|f| std::cmp::Reverse((f.urls, f.count)));
    found
}

/// The errors of these pages, in the order they stand there.
pub fn on_pages<'a>(records: impl IntoIterator<Item = &'a PageRecord>) -> Vec<OnPage> {
    let of = |r: &'a PageRecord| {
        let l = r.audit.language.as_deref()?;
        Some(l.errors.iter().map(|e| OnPage { url: r.address.clone(), language: l.language.clone(), error: e.clone() }))
    };
    records.into_iter().filter_map(of).flatten().collect()
}

/// What to write instead, the best first.
pub fn corrections(language: &str, e: &LanguageError) -> Vec<String> {
    match e.kind {
        ErrorKind::Spelling => spelling::suggestions(language, &e.text),
        ErrorKind::Grammar => e.suggestions.clone(),
    }
}

/// Looks the corrections of many errors up at once, so that [`corrections`] has them at hand.
pub fn look_up<'a>(errors: impl Iterator<Item = (&'a str, &'a LanguageError)>) {
    let words: HashSet<(&str, &str)> = errors.filter(|(_, e)| e.kind == ErrorKind::Spelling).map(|(l, e)| (l, e.text.as_str())).collect();
    let words: Vec<(&str, &str)> = words.into_iter().collect();
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..threads(words.len()) {
            s.spawn(|| {
                while let Some((language, word)) = words.get(next.fetch_add(1, Ordering::Relaxed)) {
                    spelling::suggestions(language, word);
                }
            });
        }
    });
}

fn threads(jobs: usize) -> usize {
    std::thread::available_parallelism().map_or(1, usize::from).min(THREADS).min(jobs)
}

/// The report of every error on these pages.
pub(crate) fn errors_table<'a>(records: impl IntoIterator<Item = &'a PageRecord>) -> Table {
    let errors = on_pages(records);
    look_up(errors.iter().map(|e| (e.language.as_str(), &e.error)));
    let mut t = Table::new(&["Address", "Checked As", "Type", "Error", "In Context", "Detail", "Suggestions", "Page Section"]);
    for OnPage { url, language, error: e } in errors {
        let suggestions = corrections(&language, &e).join(", ");
        t.rows.push(vec![url, language, e.kind.label().into(), e.text.clone(), e.in_context(), e.detail, suggestions, e.section.label().into()]);
    }
    t
}

/// The report of each different error.
pub(crate) fn summary_table(records: &[PageRecord]) -> Table {
    let found = summary(records);
    look_up(found.iter().map(|f| (f.language.as_str(), &f.error)));
    let pages = checked(records).max(1);
    let mut t = Table::new(&["Error", "Type", "Count", "URLs", "% of Checked Pages", "Detail", "Suggestions", "First Found At"]);
    for f in found {
        let suggestions = corrections(&f.language, &f.error).join(", ");
        let share = format!("{:.2}", f.urls as f64 * 100.0 / pages as f64);
        let e = f.error;
        t.rows.push(vec![e.text, e.kind.label().into(), f.count.to_string(), f.urls.to_string(), share, e.detail, suggestions, f.first]);
    }
    t
}

/// Crawled pages being checked again.
#[derive(Default)]
pub(crate) struct Recheck {
    total: usize,
    done: AtomicUsize,
    cancelled: AtomicBool,
}

impl Recheck {
    pub(crate) fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

impl Session {
    /// Checks crawled pages again, with the settings and the dictionary as they are now: those in
    /// `urls`, or all of them when it's empty. It runs in the background, see
    /// [`Session::language_progress`]. Returns how many pages.
    pub fn check_language(&mut self, urls: &[String]) -> Result<usize, String> {
        let mut s = self.lock();
        if s.state == SpiderState::Active {
            return Err("Pause or stop the crawl before checking its pages again".into());
        }
        if !s.config.spelling.on() {
            return Err("Switch the spelling or the grammar check on first".into());
        }
        let wanted: HashSet<&String> = urls.iter().collect();
        let has_text = |r: &&PageRecord| r.internal && (r.is_html() && r.source.is_some() || r.pdf_text().is_some());
        let pages: Vec<String> =
            s.data.records.iter().filter(has_text).filter(|r| urls.is_empty() || wanted.contains(&r.address)).map(|r| r.address.clone()).collect();
        if pages.is_empty() {
            return Err("There are no crawled pages to check".into());
        }
        let checker = Arc::new(Checker::new(&s.config));
        // A paused crawl goes on with the same settings.
        s.checker = checker.clone();
        if urls.is_empty() {
            s.checked_with = s.config.spelling.clone();
        }
        let n = pages.len();
        let state = Arc::new(Recheck { total: n, ..Recheck::default() });
        if let Some(old) = s.recheck.replace(state.clone()) {
            old.cancel();
        }
        drop(s);
        let pages = Arc::new(Mutex::new(pages.into_iter()));
        for _ in 0..threads(n) {
            let (shared, checker, state, pages) = (self.shared.clone(), checker.clone(), state.clone(), pages.clone());
            std::thread::spawn(move || {
                let next = || pages.lock().unwrap_or_else(std::sync::PoisonError::into_inner).next();
                while let Some(url) = next() {
                    if state.cancelled.load(Ordering::Relaxed) {
                        return;
                    }
                    check_again(&shared, &checker, &state, &url);
                }
            });
        }
        Ok(n)
    }

    /// How many crawled pages have been checked again, of how many, while that goes on.
    pub fn language_progress(&self) -> Option<(usize, usize)> {
        let s = self.lock();
        let r = s.recheck.as_ref().filter(|r| !r.cancelled.load(Ordering::Relaxed))?;
        let done = r.done.load(Ordering::Relaxed);
        (done < r.total).then_some((done, r.total))
    }

    /// Whether the crawled pages were checked with other settings than those set now.
    pub fn language_outdated(&self) -> bool {
        let s = self.lock();
        s.config.spelling.on() && !s.data.records.is_empty() && s.checked_with != s.config.spelling
    }

    /// Accepts a word or phrase in `language`, in every crawl or only with this configuration, and
    /// takes it off the errors found. Returns how many went.
    pub fn accept_word(&mut self, word: &str, language: &str, everywhere: bool) -> Result<usize, String> {
        let word = word.trim().to_string();
        let accepted = Accepted::new([word.as_str()]);
        if accepted.is_empty() {
            return Err("There is no word to accept".into());
        }
        let language = language_of(language)?;
        let add = |list: &mut Vec<String>| {
            if !list.contains(&word) {
                list.push(word.clone());
            }
        };
        if everywhere {
            let mut d = spelling::dictionary()?;
            add(d.entry(language.clone()).or_default());
            spelling::save_dictionary(&d)?;
        }
        let mut s = self.lock();
        if !everywhere {
            let s = &mut *s;
            [&mut s.config.spelling, &mut s.checked_with].into_iter().for_each(|c| add(c.ignored.entry(language.clone()).or_default()));
        }
        Arc::make_mut(&mut s.checker).accept(&language, &word);
        let right = |e: &LanguageError| {
            let at = e.before.len()..e.before.len() + e.text.len();
            e.kind == ErrorKind::Spelling && accepted.spans(&e.in_context()).iter().any(|a| a.start < at.end && at.start < a.end)
        };
        Ok(take_off(&mut s, &language, right))
    }

    /// Switches a grammar rule, named as [`rule_of`] does, off in `language` and takes what it
    /// found off the errors. Returns how many went.
    pub fn ignore_rule(&mut self, rule: &str, language: &str) -> Result<usize, String> {
        let language = language_of(language)?;
        if rule.trim().is_empty() {
            return Err("There is no grammar rule to switch off".into());
        }
        let mut s = self.lock();
        {
            let s = &mut *s;
            for c in [&mut s.config.spelling, &mut s.checked_with] {
                let off = c.rules_off.entry(language.clone()).or_default();
                if !off.iter().any(|r| r == rule) {
                    off.push(rule.to_string());
                }
            }
        }
        Arc::make_mut(&mut s.checker).switch_off(&language, rule);
        Ok(take_off(&mut s, &language, |e| e.kind == ErrorKind::Grammar && rule_of(&e.detail) == rule))
    }
}

fn language_of(tag: &str) -> Result<String, String> {
    let tag = crawlcraft_core::spelling::normal_tag(tag);
    if !crawlcraft_core::spelling::is_tag(&tag) {
        return Err(format!("\"{tag}\" isn't a language tag such as en-gb or tr"));
    }
    Ok(primary(&tag).to_string())
}

/// Takes the errors `right` says aren't any off the pages in `language`; returns how many.
fn take_off(s: &mut Shared, language: &str, right: impl Fn(&LanguageError) -> bool) -> usize {
    let mut gone = 0;
    for l in Arc::make_mut(&mut s.data.records).iter_mut().filter_map(|r| r.audit.language.as_deref_mut()).filter(|l| primary(&l.language) == language) {
        let before = l.errors.len();
        l.errors.retain(|e| !right(e));
        gone += before - l.errors.len();
    }
    if gone > 0 {
        s.data.generation += 1;
    }
    gone
}

fn check_again(shared: &Mutex<Shared>, checker: &Checker, state: &Recheck, url: &str) {
    // Only what the check reads is copied, so the lock is free while it runs.
    let page = lock(shared).data.get(url).map(|r| {
        let page = PageRecord {
            language: r.language.clone(),
            titles: r.titles.clone(),
            meta_descriptions: r.meta_descriptions.clone(),
            ..PageRecord::new(url.to_string(), true, 0)
        };
        match r.pdf_text() {
            Some(text) => (page, text.to_string(), true),
            None => (page, r.rendered_source.clone().or_else(|| r.source.clone()).unwrap_or_default(), false),
        }
    });
    // A page whose check panics counts as checked with nothing found, so the count still ends.
    let found = page.and_then(|(page, text, pdf)| {
        let check = || if pdf { checker.check_pdf(&page, &text) } else { checker.check(&page, &text) };
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(check)).ok().flatten()
    });
    let mut s = lock(shared);
    // The results may be another crawl's by now.
    if state.cancelled.load(Ordering::Relaxed) {
        return;
    }
    if let Some(&i) = s.data.index.get(url)
        && let Some(r) = Arc::make_mut(&mut s.data.records).get_mut(i)
    {
        r.audit.language = found.map(Box::new);
    }
    // The views work everything out again once, at the end.
    if state.done.fetch_add(1, Ordering::Relaxed) + 1 == state.total {
        s.data.generation += 1;
    }
}
