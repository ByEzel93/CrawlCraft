//! Change detection: what a page that is in two crawls of a site can have changed in, and how two
//! pages are judged. Which pages are compared with each other is the engine's part.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::config::{CrawlConfig, UrlRewrite};
use crate::extraction::Item;
use crate::html::{SIGNED_WORDS, shared};
use crate::page::PageRecord;
use crate::tabs::{Analysis, FilterId};

/// What a comparison of two crawls looks at, and how it finds a page of one in the other.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CompareOptions {
    /// What pages are looked at for changes; nothing until it is chosen.
    pub checks: BTreeSet<Check>,
    /// Only pages that are indexable in both crawls are looked at.
    pub ignore_non_indexable: bool,
    /// How much of the text must be different for the content to have changed, in percent.
    pub content_change: u8,
    /// Changes made to the previous crawl's URLs, to find them in the current one.
    pub mapping: UrlRewrite,
}

impl Default for CompareOptions {
    fn default() -> Self {
        CompareOptions { checks: BTreeSet::new(), ignore_non_indexable: false, content_change: 10, mapping: UrlRewrite::default() }
    }
}

/// Something a page can have changed in, in the order the original lists them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Check {
    Indexability,
    PageTitles,
    MetaDescription,
    H1,
    WordCount,
    CrawlDepth,
    Inlinks,
    UniqueInlinks,
    InternalOutlinks,
    UniqueInternalOutlinks,
    ExternalOutlinks,
    UniqueExternalOutlinks,
    StructuredDataTypes,
    Content,
}

/// A page as one crawl saw it.
#[derive(Clone, Copy)]
pub struct Seen<'a> {
    pub page: &'a PageRecord,
    pub analysis: &'a Analysis,
    pub config: &'a CrawlConfig,
}

impl Check {
    pub const ALL: [Check; 14] = [
        Check::Indexability,
        Check::PageTitles,
        Check::MetaDescription,
        Check::H1,
        Check::WordCount,
        Check::CrawlDepth,
        Check::Inlinks,
        Check::UniqueInlinks,
        Check::InternalOutlinks,
        Check::UniqueInternalOutlinks,
        Check::ExternalOutlinks,
        Check::UniqueExternalOutlinks,
        Check::StructuredDataTypes,
        Check::Content,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Check::Indexability => "Indexability",
            Check::PageTitles => "Page Titles",
            Check::MetaDescription => "Meta Description",
            Check::H1 => "H1",
            Check::WordCount => "Word Count",
            Check::CrawlDepth => "Crawl Depth",
            Check::Inlinks => "Inlinks",
            Check::UniqueInlinks => "Unique Inlinks",
            Check::InternalOutlinks => "Internal Outlinks",
            Check::UniqueInternalOutlinks => "Unique Internal Outlinks",
            Check::ExternalOutlinks => "External Outlinks",
            Check::UniqueExternalOutlinks => "Unique External Outlinks",
            Check::StructuredDataTypes => "Structured Data Unique Types",
            Check::Content => "Content",
        }
    }

    /// Its name on the command line.
    pub fn id(self) -> String {
        self.label().to_lowercase().replace(' ', "-")
    }

    /// The switch under Extraction it can't be judged without. Content has the texts' signatures too.
    fn item(self) -> Option<Item> {
        match self {
            Check::Indexability => Some(Item::Indexability),
            Check::PageTitles => Some(Item::PageTitle),
            Check::MetaDescription => Some(Item::MetaDescription),
            Check::H1 => Some(Item::H1),
            Check::WordCount => Some(Item::WordCount),
            _ => None,
        }
    }

    /// Whether a crawl with these settings kept what the check needs. A crawl that didn't would
    /// show every page as changed.
    pub fn known_with(self, c: &CrawlConfig) -> bool {
        self.item().is_none_or(|i| c.extracts(i)) && self.links_known_with(c)
    }

    /// Whether it is known about one page: the page says itself what it was crawled without, as
    /// the settings may have been changed since.
    fn known_about(self, s: Seen<'_>) -> bool {
        self.item().is_none_or(|i| s.page.has(i)) && self.links_known_with(s.config)
    }

    fn links_known_with(self, c: &CrawlConfig) -> bool {
        match self {
            Check::Inlinks | Check::UniqueInlinks | Check::InternalOutlinks | Check::UniqueInternalOutlinks => c.store_internal,
            Check::ExternalOutlinks | Check::UniqueExternalOutlinks => c.store_external,
            Check::StructuredDataTypes => c.structured.on(),
            _ => true,
        }
    }

    /// The number a page has for it, when it is one.
    pub fn number(self, s: Seen<'_>) -> Option<u32> {
        let r = s.page;
        Some(match self {
            Check::WordCount => u32::try_from(r.word_count).unwrap_or(u32::MAX),
            Check::CrawlDepth => r.crawl_depth,
            Check::Inlinks => s.analysis.inlinks_of(&r.address).0,
            Check::UniqueInlinks => s.analysis.inlinks_of(&r.address).1,
            Check::InternalOutlinks => r.outlinks,
            Check::UniqueInternalOutlinks => s.analysis.outlinks_of(&r.address).unique,
            Check::ExternalOutlinks => r.external_outlinks,
            Check::UniqueExternalOutlinks => s.analysis.outlinks_of(&r.address).external,
            Check::StructuredDataTypes => u32::try_from(r.structured.types.len()).unwrap_or(u32::MAX),
            Check::Indexability | Check::PageTitles | Check::MetaDescription | Check::H1 | Check::Content => return None,
        })
    }

    /// What a page has for it, as a table shows it. Content has nothing short to show.
    pub fn value(self, s: Seen<'_>) -> String {
        let first = |texts: &[String]| texts.first().cloned().unwrap_or_default();
        match self {
            Check::Indexability if s.page.indexability_status.is_empty() => s.page.indexability.label().into(),
            Check::Indexability => s.page.indexability_status.clone(),
            Check::PageTitles => first(&s.page.titles),
            Check::MetaDescription => first(&s.page.meta_descriptions),
            Check::H1 => first(&s.page.h1),
            _ => self.number(s).map(|n| n.to_string()).unwrap_or_default(),
        }
    }

    /// Whether the page changed in it. `content_change` is the least difference in the text, in
    /// percent, that counts.
    pub fn changed(self, current: Seen<'_>, previous: Seen<'_>, content_change: u8) -> bool {
        if !self.known_about(current) || !self.known_about(previous) {
            return false;
        }
        match self {
            Check::Content => {
                // The same signature with other words around it is a change only at 0 percent.
                let (a, b) = (current.page, previous.page);
                let hashed = a.hash != 0 && b.hash != 0;
                similarity(a, b).is_some_and(|s| (if hashed { a.hash != b.hash } else { s < 100.0 }) && 100.0 - s >= f32::from(content_change))
            }
            _ => match (self.number(current), self.number(previous)) {
                (Some(a), Some(b)) => a != b,
                _ => self.value(current) != self.value(previous),
            },
        }
    }
}

/// Which of the two crawls something is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum When {
    Current,
    Previous,
}

impl When {
    pub const BOTH: [When; 2] = [When::Current, When::Previous];

    pub fn label(self) -> &'static str {
        match self {
            When::Current => "Current",
            When::Previous => "Previous",
        }
    }
}

/// A crawl as it is compared: analysed with its own settings.
#[derive(Clone, Debug, Default)]
pub struct Crawled {
    pub records: Arc<Vec<PageRecord>>,
    pub analysis: Arc<Analysis>,
    pub config: CrawlConfig,
}

impl Crawled {
    fn seen(&self, at: usize) -> Option<Seen<'_>> {
        self.records.get(at).map(|page| Seen { page, analysis: &self.analysis, config: &self.config })
    }
}

/// A page both crawls have, by its places in them (the current one first), and what changed on it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pair {
    pub at: [usize; 2],
    pub changed: Vec<Check>,
}

/// The pages looked at for changes, and what was found.
#[derive(Clone, Debug, Default)]
pub struct Changes {
    pub pairs: Vec<Pair>,
    crawls: [Crawled; 2],
    /// Where the pair of each address is, by its address in the current crawl and in the previous one.
    places: [HashMap<String, usize>; 2],
}

impl Changes {
    /// Looks at the pages at `both` for what `options` names.
    pub fn look(crawls: [Crawled; 2], both: impl IntoIterator<Item = [usize; 2]>, options: &CompareOptions) -> Changes {
        let (mut pairs, mut places) = (Vec::new(), [HashMap::new(), HashMap::new()]);
        for at in both {
            let [Some(current), Some(previous)] = [crawls[0].seen(at[0]), crawls[1].seen(at[1])] else { continue };
            for (places, seen) in places.iter_mut().zip([current, previous]) {
                places.insert(seen.page.address.clone(), pairs.len());
            }
            let changed = options.checks.iter().copied().filter(|c| c.changed(current, previous, options.content_change)).collect();
            pairs.push(Pair { at, changed });
        }
        Changes { pairs, crawls, places }
    }

    /// A page as the current crawl and the previous one saw it.
    pub fn both(&self, pair: &Pair) -> Option<[Seen<'_>; 2]> {
        Some([self.crawls[0].seen(pair.at[0])?, self.crawls[1].seen(pair.at[1])?])
    }

    /// How many pages `filter` of the Change Detection tab lists.
    pub fn count(&self, filter: FilterId) -> usize {
        self.pairs.iter().filter(|p| p.under(filter)).count()
    }
}

impl Pair {
    fn under(&self, filter: FilterId) -> bool {
        match filter {
            FilterId::All => true,
            FilterId::Changed(c) => self.changed.contains(&c),
            _ => false,
        }
    }
}

/// What was found, as the tables of one of the two crawls show it.
#[derive(Clone, Debug)]
pub struct ShownChanges {
    pub changes: Arc<Changes>,
    /// The crawl whose addresses the tables have.
    pub when: When,
}

impl ShownChanges {
    fn pair(&self, address: &str) -> Option<&Pair> {
        let place = self.changes.places.get(self.when as usize)?.get(address)?;
        self.changes.pairs.get(*place)
    }

    /// Whether `filter` lists the page.
    pub(crate) fn lists(&self, filter: FilterId, address: &str) -> bool {
        self.pair(address).is_some_and(|p| p.under(filter))
    }

    /// The page as the current crawl and the previous one saw it.
    pub(crate) fn both(&self, address: &str) -> Option<[Seen<'_>; 2]> {
        self.changes.both(self.pair(address)?)
    }
}

/// How much a page changed in something that is a number, and that in percent. The content has only a percentage.
pub fn change(check: Check, [current, previous]: [Seen<'_>; 2]) -> (Option<i64>, Option<f64>) {
    if check == Check::Content {
        return (None, similarity(current.page, previous.page).map(|s| 100.0 - f64::from(s)));
    }
    match (check.number(current), check.number(previous)) {
        (Some(a), Some(b)) => (Some(i64::from(a) - i64::from(b)), Some(percent(a as usize, b as usize))),
        _ => (None, None),
    }
}

/// How much of two pages' text is the same, in percent, when that is known.
pub fn similarity(a: &PageRecord, b: &PageRecord) -> Option<f32> {
    if a.hash != 0 && a.hash == b.hash {
        return Some(100.0);
    }
    let (x, y) = (&a.audit.minhash, &b.audit.minhash);
    if let Some(same) = shared(x, y) {
        return Some(same as f32 * 100.0 / x.len() as f32);
    }
    // A page of a few words has no signature: next to a longer text nothing is left of it. Two such
    // pages can't be told apart, and one that has words was saved before signatures were kept.
    let short = |r: &PageRecord| r.audit.minhash.is_empty() && r.has(Item::WordCount) && r.word_count < SIGNED_WORDS;
    (short(a) != short(b) && x.is_empty() != y.is_empty()).then_some(0.0)
}

/// The difference between two counts in percent of the earlier one. From nothing to something is 100.
pub fn percent(current: usize, previous: usize) -> f64 {
    match (current, previous) {
        (0, 0) => 0.0,
        (_, 0) => 100.0,
        (c, p) => (c as f64 - p as f64) * 100.0 / p as f64,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::html::MINHASH_LEN;

    fn page(hash: u64, signature: Vec<u32>, words: usize) -> PageRecord {
        let mut r = PageRecord::new("https://a.test/".into(), true, 0);
        (r.hash, r.audit.minhash, r.word_count) = (hash, signature, words);
        r
    }

    fn changed(check: Check, a: &PageRecord, b: &PageRecord) -> bool {
        let (analysis, config) = (Analysis::default(), CrawlConfig::default());
        let seen = |page| Seen { page, analysis: &analysis, config: &config };
        check.changed(seen(a), seen(b), 10)
    }

    #[test]
    fn content_changes_by_its_words_and_not_by_what_was_not_kept() {
        let (text, other) = (vec![1; MINHASH_LEN], vec![2; MINHASH_LEN]);
        let mut touched = text.clone();
        touched.iter_mut().take(1).for_each(|v| *v = 9);
        let c = |a: &PageRecord, b: &PageRecord| changed(Check::Content, a, b);
        assert!(c(&page(1, text.clone(), 50), &page(2, other.clone(), 50)));
        assert!(!c(&page(1, text.clone(), 50), &page(2, touched, 50)), "a word here and there is less than 10%");
        assert!(c(&page(0, text.clone(), 50), &page(0, other, 50)), "without a hash the signatures still tell");
        assert!(!c(&page(0, text.clone(), 50), &page(0, text.clone(), 50)));
        assert!(c(&page(1, Vec::new(), 2), &page(2, text.clone(), 50)), "nearly all of the text is gone");
        assert!(!c(&page(1, Vec::new(), 2), &page(2, Vec::new(), 2)), "two tiny texts can't be told apart");
        assert!(!c(&page(1, Vec::new(), 50), &page(2, text, 50)), "a signature that wasn't kept is no change");
    }

    #[test]
    fn what_a_crawl_did_not_extract_has_not_changed() {
        let mut full = page(1, Vec::new(), 50);
        (full.titles, full.h1) = (vec!["Title".into()], vec!["Heading".into()]);
        let mut without = full.clone();
        without.leave_out(&[Item::PageTitle, Item::WordCount].into());
        without.h1.clear();
        assert!(!changed(Check::PageTitles, &full, &without) && !changed(Check::WordCount, &full, &without));
        assert!(changed(Check::H1, &full, &without), "a heading that was looked for and is gone is a change");
        let config = CrawlConfig { not_extracted: [Item::PageTitle].into(), ..CrawlConfig::default() };
        assert!(!Check::PageTitles.known_with(&config) && Check::H1.known_with(&config));
    }
}
