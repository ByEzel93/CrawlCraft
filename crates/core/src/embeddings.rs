//! Embeddings: pages alike in meaning, and pages far from what the site is about, by the numbers
//! an AI prompt gave for each page.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::ai::{AiConfig, Answer, Kind, Prompt};
use crate::page::{Indexability, PageRecord};
use crate::tabs::TabId;

/// Configuration › Content › Embeddings.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EmbeddingChecks {
    pub enabled: bool,
    /// The name of the AI prompt whose numbers are compared.
    pub prompt: String,
    pub similar: SimilarChecks,
    pub relevance: RelevanceChecks,
}

/// Which pages are alike in meaning.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SimilarChecks {
    pub enabled: bool,
    /// Two pages are alike when their score is above this, [`SIMILAR_RANGE`].
    pub above: f64,
    pub indexable_only: bool,
    /// Leaves out page 2 and later of a series.
    pub ignore_paginated: bool,
    /// Which pages are compared: the first rule found in a page's URL says which others, by the
    /// expression found in theirs. A page no rule is about is compared with every other.
    pub rules: Vec<(String, String)>,
}

/// Which pages are far from what the site is about.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RelevanceChecks {
    pub enabled: bool,
    /// A page's relevance is low when its score is below this, [`RELEVANCE_RANGE`].
    pub below: f64,
    pub indexable_only: bool,
    pub ignore_paginated: bool,
}

impl Default for SimilarChecks {
    fn default() -> Self {
        SimilarChecks { enabled: false, above: 0.95, indexable_only: true, ignore_paginated: true, rules: Vec::new() }
    }
}

impl Default for RelevanceChecks {
    fn default() -> Self {
        RelevanceChecks { enabled: false, below: 0.4, indexable_only: true, ignore_paginated: false }
    }
}

pub const SIMILAR_RANGE: std::ops::RangeInclusive<f64> = 0.5..=1.0;
pub const RELEVANCE_RANGE: std::ops::RangeInclusive<f64> = 0.0..=0.9;

/// The most similar pages listed for one page.
pub const MOST_LISTED: usize = 100;

impl EmbeddingChecks {
    pub fn finds_similar(&self) -> bool {
        self.enabled && self.similar.enabled
    }

    pub fn scores_relevance(&self) -> bool {
        self.enabled && self.relevance.enabled
    }

    /// The prompts that can be chosen.
    pub fn prompts(ai: &AiConfig) -> impl Iterator<Item = &Prompt> {
        ai.prompts.iter().filter(|p| p.kind == Kind::Embeddings)
    }

    /// What is wrong with these settings, in English (for `tr`).
    pub fn problem(&self, ai: &AiConfig) -> Option<String> {
        if !self.enabled {
            return None;
        }
        if Self::prompts(ai).next().is_none() {
            return Some("Add a prompt of the kind Embeddings in Configuration > API Access > AI".into());
        }
        if !Self::prompts(ai).any(|p| p.name.trim() == self.prompt.trim()) {
            return Some("Choose an embedding prompt".into());
        }
        if !SIMILAR_RANGE.contains(&self.similar.above) || !RELEVANCE_RANGE.contains(&self.relevance.below) {
            return Some("A threshold is out of its range".into());
        }
        let bad = |x: &String| x.is_empty() || Regex::new(x).is_err();
        let rules = self.similar.rules.iter().position(|(a, b)| bad(a) || bad(b));
        rules.map(|i| format!("Filter rule {} needs two valid regular expressions", i + 1))
    }

    fn pages<'a>(&self, records: &'a [PageRecord], indexable_only: bool, ignore_paginated: bool) -> Vec<Page<'a>> {
        pages(records, &self.prompt, indexable_only, ignore_paginated, |r| TabId::Content.includes(r))
    }

    fn compared<'a>(&self, records: &'a [PageRecord]) -> Vec<Page<'a>> {
        self.pages(records, self.similar.indexable_only, self.similar.ignore_paginated)
    }

    fn judged<'a>(&self, records: &'a [PageRecord]) -> Vec<Page<'a>> {
        self.pages(records, self.relevance.indexable_only, self.relevance.ignore_paginated)
    }

    /// A number that stays the same while [`Semantic::compute`] would find the same; `None` when
    /// there is nothing to compute.
    pub fn fingerprint(&self, records: &[PageRecord]) -> Option<u64> {
        if !self.finds_similar() && !self.scores_relevance() {
            return None;
        }
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (&self.prompt, &self.similar.rules, self.similar.above.to_bits()).hash(&mut h);
        let lists = [(self.finds_similar(), self.compared(records)), (self.scores_relevance(), self.judged(records))];
        for (_, pages) in lists.iter().filter(|l| l.0) {
            pages.len().hash(&mut h);
            for p in pages {
                // A plain fold: the numbers run to hundreds of megabytes.
                let numbers =
                    p.numbers.iter().fold(p.numbers.len() as u64, |n, x| (n.rotate_left(5) ^ u64::from(x.to_bits())).wrapping_mul(0x517c_c1b7_2722_0a95));
                (&p.record.address, numbers).hash(&mut h);
            }
        }
        (self.finds_similar(), self.scores_relevance()).hash(&mut h);
        Some(h.finish())
    }

    /// The pages above the threshold for each of `urls`, the most alike first, at most
    /// [`MOST_LISTED`] each, with their scores.
    pub fn similar_to<'a>(&self, records: &'a [PageRecord], urls: &[String]) -> Vec<(&'a PageRecord, Vec<(&'a PageRecord, f64)>)> {
        if !self.finds_similar() {
            return Vec::new();
        }
        let pages = self.compared(records);
        let wanted: std::collections::HashSet<&str> = urls.iter().map(String::as_str).collect();
        let rows: Vec<usize> = pages.iter().enumerate().filter(|(_, p)| wanted.contains(p.record.address.as_str())).map(|(i, _)| i).collect();
        let found = self.compare(&pages, &rows, true, &AtomicBool::new(false)).unwrap_or_default();
        let mut by_page: HashMap<usize, Vec<usize>> = found.into_iter().map(|f| (f.row, f.above)).collect();
        rows.iter()
            .filter_map(|&i| {
                let page = pages.get(i)?;
                let others = by_page.remove(&i)?;
                let mut others: Vec<_> = others.into_iter().filter_map(|j| pages.get(j)).map(|o| (o.record, page.score(o))).collect();
                others.sort_by(|a, b| b.1.total_cmp(&a.1));
                others.truncate(MOST_LISTED);
                Some((page.record, others))
            })
            .collect()
    }

    /// Compares the pages at `rows` with every page their rule allows, on all but one processor.
    /// `None` once `stop` is set.
    fn compare(&self, pages: &[Page<'_>], rows: &[usize], list: bool, stop: &AtomicBool) -> Option<Vec<Found>> {
        /// Pages compared at once, so that each other page is read from memory once for all of them.
        const TOGETHER: usize = 32;
        let rules: Vec<(Regex, Vec<bool>)> = self
            .similar
            .rules
            .iter()
            .filter_map(|(page, other)| Some((Regex::new(page).ok()?, Regex::new(other).ok()?)))
            .map(|(page, other)| (page, pages.iter().map(|p| other.is_match(&p.record.address)).collect()))
            .collect();
        let above = self.similar.above as f32;
        let work = |rows: &[usize]| -> Vec<Found> {
            let mut each: Vec<(Found, &Page<'_>, Option<&Vec<bool>>)> = rows
                .iter()
                .filter_map(|&row| {
                    let page = pages.get(row)?;
                    let allowed = rules.iter().find(|(x, _)| x.is_match(&page.record.address)).map(|(_, allowed)| allowed);
                    Some((Found { row, ..Found::default() }, page, allowed))
                })
                .collect();
            for (j, other) in pages.iter().enumerate() {
                if j % 1024 == 0 && stop.load(Ordering::Relaxed) {
                    return Vec::new();
                }
                for (found, page, allowed) in &mut each {
                    if found.row == j || allowed.is_some_and(|a| a.get(j) != Some(&true)) {
                        continue;
                    }
                    let score = page.quick_score(other);
                    if score > found.score {
                        (found.score, found.closest) = (score, Some(j));
                    }
                    if score > above {
                        found.count += 1;
                        if list {
                            found.above.push(j);
                        }
                    }
                }
            }
            each.into_iter().map(|e| e.0).collect()
        };
        let next = AtomicUsize::new(0);
        let groups: Vec<&[usize]> = rows.chunks(TOGETHER).collect();
        let worker = || {
            let mut out = Vec::new();
            while let Some(group) = groups.get(next.fetch_add(1, Ordering::Relaxed)).filter(|_| !stop.load(Ordering::Relaxed)) {
                out.extend(work(group));
            }
            out
        };
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get().saturating_sub(1)).clamp(1, groups.len().max(1));
        let found = std::thread::scope(|s| {
            let others: Vec<_> = (1..threads).map(|_| s.spawn(worker)).collect();
            let mut found = worker();
            for o in others {
                found.extend(o.join().ok()?);
            }
            Some(found)
        });
        found.filter(|_| !stop.load(Ordering::Relaxed))
    }
}

/// The numbers the prompt gave for `r`.
fn vector<'a>(r: &'a PageRecord, prompt: &str) -> Option<&'a [f32]> {
    match r.ai.get(prompt.trim()) {
        Some(Answer::Embedding(v)) => Some(v),
        _ => None,
    }
}

/// The pages with numbers from `prompt` that `keep` lets through.
pub(crate) fn pages<'a>(
    records: &'a [PageRecord],
    prompt: &str,
    indexable_only: bool,
    ignore_paginated: bool,
    keep: impl Fn(&PageRecord) -> bool,
) -> Vec<Page<'a>> {
    let left_out = |r: &PageRecord| indexable_only && r.indexability == Indexability::NonIndexable || ignore_paginated && !r.rel_prev.is_empty();
    records.iter().filter(|r| !left_out(r) && keep(r)).filter_map(|r| Some(Page::new(r, vector(r, prompt)?))).collect()
}

/// How many pages have an answer to `prompt`, and how many of those are numbers.
pub fn counted(records: &[PageRecord], prompt: &str, keep: impl Fn(&PageRecord) -> bool) -> (usize, usize) {
    let asked = records.iter().filter(|r| r.ai.contains_key(prompt.trim()) && keep(r));
    asked.fold((0, 0), |(all, numbers), r| (all + 1, numbers + usize::from(vector(r, prompt).is_some())))
}

/// What the Semantic Search tab's two views look at and how much they list.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SearchChoices {
    pub most: usize,
    pub indexable_only: bool,
    pub ignore_paginated: bool,
    /// Takes the average of the pages searched from each before it is scored. A search's alone.
    pub mean_centring: bool,
    /// Only pages with a higher score are listed. A search's alone.
    pub above: f64,
}

impl Default for SearchChoices {
    fn default() -> Self {
        SearchChoices { most: 10, indexable_only: false, ignore_paginated: false, mean_centring: false, above: 0.0 }
    }
}

/// A page found, with its score.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub address: String,
    pub title: String,
    pub score: f64,
}

impl Hit {
    fn new(page: &Page<'_>, score: f64) -> Hit {
        Hit { address: page.record.address.clone(), title: page.record.titles.first().cloned().unwrap_or_default(), score }
    }
}

/// The pages nearest in meaning to the numbers of a search term, the nearest first.
pub fn search(records: &[PageRecord], prompt: &str, term: &[f32], c: &SearchChoices, keep: impl Fn(&PageRecord) -> bool) -> Vec<Hit> {
    let pages = pages(records, prompt, c.indexable_only, c.ignore_paginated, keep);
    let centre = if c.mean_centring { average(&pages) } else { None };
    let term: Vec<f64> = term.iter().map(|&x| f64::from(x)).collect();
    let mut found: Vec<(&Page<'_>, f64)> = pages.iter().map(|p| (p, p.score_from(centre.as_deref(), &term))).filter(|f| f.1 > c.above).collect();
    found.sort_by(|a, b| b.1.total_cmp(&a.1));
    found.into_iter().take(c.most).map(|(p, score)| Hit::new(p, score)).collect()
}

/// The page nearest the average of all, and those furthest from it.
#[derive(Clone, Debug, PartialEq)]
pub struct Centroid {
    pub nearest: Hit,
    /// The furthest first. A page with nothing in common with the average isn't listed, as in the
    /// original.
    pub outliers: Vec<Hit>,
}

impl Centroid {
    /// `None` when no pages have numbers, or not all as many.
    pub fn of(records: &[PageRecord], prompt: &str, c: &SearchChoices, keep: impl Fn(&PageRecord) -> bool) -> Option<Centroid> {
        let pages = pages(records, prompt, c.indexable_only, c.ignore_paginated, keep);
        let centre = average(&pages)?;
        let mut scored: Vec<(&Page<'_>, f64)> = pages.iter().map(|p| (p, p.score_to(&centre))).filter(|f| f.1 > 0.0).collect();
        scored.sort_by(|a, b| a.1.total_cmp(&b.1));
        let (page, score) = *scored.last()?;
        Some(Centroid { nearest: Hit::new(page, score), outliers: scored.iter().take(c.most).map(|(p, score)| Hit::new(p, *score)).collect() })
    }
}

/// The scores in ten ranges for a chart: each range's name and how many scores are in it.
pub fn score_ranges(scores: &[f64]) -> Vec<(String, usize)> {
    const RANGES: usize = 10;
    const WIDTHS: [f64; 8] = [0.001, 0.002, 0.005, 0.01, 0.02, 0.05, 0.1, 0.2];
    let least = scores.iter().copied().fold(f64::INFINITY, f64::min);
    let most = scores.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let (mut width, mut first) = (0.1, 0.0);
    if !scores.is_empty() {
        let needed = (most - least) / (RANGES - 1) as f64;
        width = WIDTHS.into_iter().find(|w| *w >= needed).unwrap_or(0.2);
        first = ((least / width).floor() * width).min(1.0 - RANGES as f64 * width);
    }
    let mut counts = [0; RANGES];
    for s in scores {
        let at = ((s - first) / width).floor().clamp(0.0, (RANGES - 1) as f64) as usize;
        if let Some(n) = counts.get_mut(at) {
            *n += 1;
        }
    }
    let places = if width >= 0.1 {
        1
    } else if width >= 0.01 {
        2
    } else {
        3
    };
    // Never "-0.0".
    let edge = |i: usize| first + width * i as f64 + 0.0;
    counts.into_iter().enumerate().map(|(i, n)| (format!("{:.places$}-{:.places$}", edge(i), edge(i + 1)), n)).collect()
}

/// What comparing one page came to, by the pages' places in the list compared.
#[derive(Default)]
struct Found {
    row: usize,
    closest: Option<usize>,
    score: f32,
    count: u32,
    above: Vec<usize>,
}

/// A page with its numbers and what makes them one long.
pub(crate) struct Page<'a> {
    pub record: &'a PageRecord,
    pub numbers: &'a [f32],
    scale: f32,
}

impl<'a> Page<'a> {
    pub fn new(record: &'a PageRecord, numbers: &'a [f32]) -> Self {
        let length = dot(numbers, numbers).sqrt();
        Page { record, numbers, scale: if length > 0.0 { 1.0 / length } else { 0.0 } }
    }

    /// The cosine of the angle between two pages' numbers: 1 for the same meaning. 0 when they
    /// can't be compared.
    pub fn quick_score(&self, other: &Page<'_>) -> f32 {
        if self.numbers.len() != other.numbers.len() { 0.0 } else { dot(self.numbers, other.numbers) * self.scale * other.scale }
    }

    /// [`Self::quick_score`] to more places, for the scores shown.
    fn score(&self, other: &Page<'_>) -> f64 {
        let other: Vec<f64> = other.numbers.iter().map(|&x| f64::from(x)).collect();
        self.score_to(&other)
    }

    pub fn score_to(&self, other: &[f64]) -> f64 {
        self.score_from(None, other)
    }

    /// The cosine to `other`, with `centre` taken from this page's numbers first.
    fn score_from(&self, centre: Option<&[f64]>, other: &[f64]) -> f64 {
        if self.numbers.len() != other.len() {
            return 0.0;
        }
        let centre = centre.unwrap_or_default().iter().copied().chain(std::iter::repeat(0.0));
        let (mut product, mut a, mut b) = (0.0, 0.0, 0.0);
        for (x, y) in self.numbers.iter().zip(centre).map(|(&x, c)| f64::from(x) - c).zip(other) {
            product += x * y;
            a += x * x;
            b += y * y;
        }
        if a > 0.0 && b > 0.0 { product / (a.sqrt() * b.sqrt()) } else { 0.0 }
    }
}

/// The sum of the products, in steps the processor does several of at a time.
pub(crate) fn dot(a: &[f32], b: &[f32]) -> f32 {
    const WIDE: usize = 32;
    let (a, a_rest) = a.as_chunks::<WIDE>();
    let (b, b_rest) = b.as_chunks::<WIDE>();
    let mut sums = [0.0f32; WIDE];
    for (x, y) in a.iter().zip(b) {
        for ((s, x), y) in sums.iter_mut().zip(x).zip(y) {
            *s += x * y;
        }
    }
    sums.iter().sum::<f32>() + a_rest.iter().zip(b_rest).map(|(x, y)| x * y).sum::<f32>()
}

/// The page most alike another.
#[derive(Clone, Debug, PartialEq)]
pub struct Closest {
    pub address: String,
    pub score: f64,
    /// How many pages are above the threshold.
    pub count: u32,
}

/// What the numbers say about the crawl's pages, by address.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Semantic {
    /// The compared pages that have anything in common with another.
    pub similar: HashMap<String, Closest>,
    /// How near each page is to the average of the site, 1 at most.
    pub relevance: HashMap<String, f64>,
}

impl Semantic {
    /// `None` once `stop` is set. The work grows with the square of the number of pages.
    pub fn compute(records: &[PageRecord], checks: &EmbeddingChecks, stop: &AtomicBool) -> Option<Semantic> {
        let mut out = Semantic::default();
        if checks.finds_similar() {
            let pages = checks.compared(records);
            let rows: Vec<usize> = (0..pages.len()).collect();
            for f in checks.compare(&pages, &rows, false, stop)? {
                if let (Some(page), Some(closest)) = (pages.get(f.row), f.closest.and_then(|j| pages.get(j))) {
                    let found = Closest { address: closest.record.address.clone(), score: page.score(closest), count: f.count };
                    out.similar.insert(page.record.address.clone(), found);
                }
            }
        }
        if checks.scores_relevance() {
            let pages = checks.judged(records);
            if let Some(average) = average(&pages) {
                out.relevance = pages.iter().map(|p| (p.record.address.clone(), p.score_to(&average))).collect();
            }
        }
        Some(out)
    }
}

/// The average of the pages' numbers, when all have as many.
pub(crate) fn average(pages: &[Page<'_>]) -> Option<Vec<f64>> {
    let long = pages.first()?.numbers.len();
    let mut sums = vec![0.0; long];
    for p in pages {
        if p.numbers.len() != long {
            return None;
        }
        for (s, x) in sums.iter_mut().zip(p.numbers) {
            *s += f64::from(*x);
        }
    }
    let n = pages.len() as f64;
    Some(sums.into_iter().map(|s| s / n).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(address: &str, numbers: &[f32]) -> PageRecord {
        let mut r = PageRecord::new(address.into(), true, 0);
        (r.status_code, r.content_type) = (200, "text/html".into());
        r.indexability = Indexability::Indexable;
        r.ai.insert("Meaning".into(), Answer::Embedding(numbers.to_vec()));
        r
    }

    fn checks() -> EmbeddingChecks {
        let mut c = EmbeddingChecks { enabled: true, prompt: "Meaning".into(), ..Default::default() };
        (c.similar.enabled, c.relevance.enabled) = (true, true);
        c
    }

    fn compute(records: &[PageRecord], c: &EmbeddingChecks) -> Semantic {
        Semantic::compute(records, c, &AtomicBool::new(false)).expect("not stopped")
    }

    #[test]
    fn a_page_knows_the_one_most_like_it_and_how_many_are_above_the_threshold() {
        let pages = [page("https://s/a", &[1.0, 0.0]), page("https://s/b", &[2.0, 0.1]), page("https://s/c", &[1.0, 0.2]), page("https://s/d", &[0.0, 1.0])];
        let found = compute(&pages, &checks());
        let a = found.similar.get("https://s/a").expect("compared");
        assert_eq!((a.address.as_str(), a.count), ("https://s/b", 2));
        assert_eq!(format!("{:.6}", a.score), "0.998752");
        let d = found.similar.get("https://s/d").expect("compared");
        assert_eq!((d.address.as_str(), d.count), ("https://s/c", 0), "the closest is known below the threshold too");
        let listed = checks().similar_to(&pages, &["https://s/a".into()]);
        let names: Vec<&str> = listed[0].1.iter().map(|o| o.0.address.as_str()).collect();
        assert_eq!((listed.len(), names), (1, vec!["https://s/b", "https://s/c"]), "the most alike first");
    }

    #[test]
    fn pages_that_dont_count_are_no_ones_match() {
        let mut pages = [page("https://s/a", &[1.0, 0.0]), page("https://s/b", &[1.0, 0.0]), page("https://s/c", &[1.0, 0.1]), page("https://s/x", &[1.0])];
        pages[1].indexability = Indexability::NonIndexable;
        pages[2].rel_prev = vec!["https://s/a".into()];
        let mut c = checks();
        assert!(compute(&pages, &c).similar.is_empty());
        c.similar.ignore_paginated = false;
        assert_eq!(compute(&pages, &c).similar["https://s/a"].address, "https://s/c");
        c.similar.indexable_only = false;
        assert_eq!(compute(&pages, &c).similar["https://s/a"].address, "https://s/b");
        c.prompt = "Another".into();
        assert_eq!(compute(&pages, &c), Semantic::default());
    }

    #[test]
    fn the_first_rule_about_a_page_chooses_the_others() {
        let pages = [page("https://s/en/a", &[1.0, 0.0]), page("https://s/en/b", &[1.0, 0.5]), page("https://s/de/a", &[1.0, 0.0])];
        let mut c = checks();
        c.similar.rules = vec![("/en/".into(), "/en/".into()), ("/en/a".into(), "/de/".into())];
        let found = compute(&pages, &c).similar;
        assert_eq!(found["https://s/en/a"].address, "https://s/en/b");
        assert_eq!(found["https://s/de/a"].address, "https://s/en/a", "no rule: every page");
    }

    #[test]
    fn a_search_lists_the_nearest_pages_first() {
        let mut pages = [page("https://s/a", &[1.0, 0.0]), page("https://s/b", &[1.0, 1.0]), page("https://s/c", &[-1.0, 0.1]), page("https://s/x", &[1.0])];
        pages[0].indexability = Indexability::NonIndexable;
        pages[1].rel_prev = vec!["https://s/a".into()];
        let found = |c: &SearchChoices| search(&pages, "Meaning", &[1.0, 0.0], c, |_| true).into_iter().map(|h| h.address).collect::<Vec<_>>();
        let all = SearchChoices::default();
        assert_eq!(found(&all), ["https://s/a", "https://s/b"], "what points the other way and what can't be compared are left out");
        assert_eq!(found(&SearchChoices { most: 1, ..all }), ["https://s/a"]);
        assert_eq!(found(&SearchChoices { above: 0.8, ..all }), ["https://s/a"]);
        assert_eq!(found(&SearchChoices { indexable_only: true, ..all }), ["https://s/b"]);
        assert_eq!(found(&SearchChoices { ignore_paginated: true, ..all }), ["https://s/a"]);
        assert!(search(&pages, "Meaning", &[1.0, 0.0], &all, |r| r.address == "https://s/c").is_empty());
        assert_eq!(counted(&pages, "Meaning", |r| r.address != "https://s/x"), (3, 3));
    }

    #[test]
    fn mean_centring_spreads_scores_that_are_close_together() {
        let pages = [page("https://s/a", &[10.0, 1.0]), page("https://s/b", &[10.0, -1.0])];
        let c = SearchChoices { mean_centring: true, ..Default::default() };
        let found = search(&pages, "Meaning", &[0.0, 1.0], &c, |_| true);
        assert_eq!(found.iter().map(|h| (h.address.as_str(), h.score)).collect::<Vec<_>>(), [("https://s/a", 1.0)]);
    }

    #[test]
    fn the_centroid_has_a_nearest_page_and_outliers() {
        let pages = [page("https://s/a", &[1.0, 0.1]), page("https://s/b", &[1.0, 0.0]), page("https://s/c", &[0.2, 1.0])];
        let c = Centroid::of(&pages, "Meaning", &SearchChoices { most: 2, ..Default::default() }, |_| true).expect("three pages");
        assert_eq!(c.nearest.address, "https://s/a");
        assert_eq!(c.outliers.iter().map(|h| h.address.as_str()).collect::<Vec<_>>(), ["https://s/c", "https://s/b"]);
        assert_eq!(Centroid::of(&pages, "Another", &SearchChoices::default(), |_| true), None);
    }

    #[test]
    fn scores_fall_into_ten_ranges_as_wide_as_they_need() {
        let named = |scores: &[f64]| score_ranges(scores).into_iter().filter(|r| r.1 > 0).collect::<Vec<_>>();
        assert_eq!((score_ranges(&[]).len(), score_ranges(&[])[0].0.as_str()), (10, "0.0-0.1"));
        assert_eq!(named(&[0.5, 0.514, 0.55]), [("0.50-0.51".into(), 1), ("0.51-0.52".into(), 1), ("0.55-0.56".into(), 1)]);
        assert_eq!(named(&[1.0]), [("0.999-1.000".into(), 1)], "the last range ends at 1");
    }

    #[test]
    fn relevance_is_measured_from_the_average_page() {
        let mut pages = vec![page("https://s/a", &[1.0, 0.0]), page("https://s/b", &[1.0, 0.0]), page("https://s/c", &[0.0, 1.0])];
        let found = compute(&pages, &checks()).relevance;
        let score = |u: &str| format!("{:.6}", found[u]);
        assert_eq!([score("https://s/a"), score("https://s/c")], ["0.894427", "0.447214"]);
        pages.push(page("https://s/d", &[1.0]));
        assert!(compute(&pages, &checks()).relevance.is_empty(), "no average of numbers that don't match");
    }

    #[test]
    fn the_fingerprint_follows_what_the_result_depends_on() {
        let mut pages = [page("https://s/a", &[1.0, 0.0]), page("https://s/b", &[1.0, 0.5])];
        let mut c = checks();
        let first = c.fingerprint(&pages);
        pages[0].word_count = 9;
        assert_eq!(c.fingerprint(&pages), first);
        pages[0].ai.insert("Meaning".into(), Answer::Embedding(vec![1.0, 0.1]));
        let second = c.fingerprint(&pages);
        assert_ne!(second, first);
        c.similar.above = 0.8;
        assert_ne!(c.fingerprint(&pages), second);
        c.enabled = false;
        assert_eq!(c.fingerprint(&pages), None);
    }

    #[test]
    fn a_stopped_comparison_gives_nothing() {
        assert_eq!(Semantic::compute(&[page("https://s/a", &[1.0])], &checks(), &AtomicBool::new(true)), None);
    }

    #[test]
    fn what_cant_be_used_is_named() {
        let mut ai = AiConfig::default();
        let mut c = EmbeddingChecks { enabled: true, ..Default::default() };
        assert!(c.problem(&ai).is_some_and(|p| p.starts_with("Add a prompt")));
        ai.prompts.push(Prompt { name: "Meaning".into(), kind: Kind::Embeddings, ..Prompt::default() });
        assert_eq!(c.problem(&ai).as_deref(), Some("Choose an embedding prompt"));
        c.prompt = "Meaning".into();
        assert_eq!(c.problem(&ai), None);
        c.similar.rules = vec![("/en/".into(), "(".into())];
        assert!(c.problem(&ai).is_some_and(|p| p.starts_with("Filter rule 1 ")));
    }
}
