//! Change detection: what a page that is in two crawls of a site can have changed in, and how two
//! pages are judged. Which pages are compared with each other is the engine's part.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::config::{ContentArea, CrawlConfig, UrlRewrite};
use crate::extraction::Item;
use crate::html::{SIGNED_WORDS, ScanRules, scan_with, shared};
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
    /// The text that counts as content, read again from the HTML both crawls kept. Without it pages are
    /// compared by the content area each was crawled with.
    pub content_area: Option<ContentArea>,
    /// Changes made to the previous crawl's URLs, to find them in the current one.
    pub mapping: UrlRewrite,
}

impl Default for CompareOptions {
    fn default() -> Self {
        CompareOptions { checks: BTreeSet::new(), ignore_non_indexable: false, content_change: 10, content_area: None, mapping: UrlRewrite::default() }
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

    /// Whether the page changed in it. How alike the texts are is known only for the content.
    fn changed(self, current: Seen<'_>, previous: Seen<'_>, alike: Option<Alike>, options: &CompareOptions) -> bool {
        if !self.known_about(current) || !self.known_about(previous) {
            return false;
        }
        match self {
            Check::Content => alike.is_some_and(|a| a.differ && 100.0 - a.percent >= f32::from(options.content_change)),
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
#[derive(Clone, Debug, PartialEq)]
pub struct Pair {
    pub at: [usize; 2],
    pub changed: Vec<Check>,
    /// How much of its text is the same, in percent, when the content was looked at and that is known.
    pub similarity: Option<f32>,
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
        let both: Vec<[usize; 2]> = both.into_iter().collect();
        let area = options.content_area.as_ref().map(ContentArea::cleaned);
        let texts = if options.checks.contains(&Check::Content) { all_alike(&crawls, &both, area.as_ref()) } else { vec![None; both.len()] };
        for (at, alike) in both.into_iter().zip(texts) {
            let [Some(current), Some(previous)] = [crawls[0].seen(at[0]), crawls[1].seen(at[1])] else { continue };
            for (places, seen) in places.iter_mut().zip([current, previous]) {
                places.insert(seen.page.address.clone(), pairs.len());
            }
            let changed = options.checks.iter().copied().filter(|c| c.changed(current, previous, alike, options)).collect();
            pairs.push(Pair { at, changed, similarity: alike.map(|a| a.percent) });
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

    /// How much of the page's text is the same, in percent.
    pub(crate) fn similarity(&self, address: &str) -> Option<f32> {
        self.pair(address)?.similarity
    }

    /// The page as the current crawl and the previous one saw it.
    pub(crate) fn both(&self, address: &str) -> Option<[Seen<'_>; 2]> {
        self.changes.both(self.pair(address)?)
    }
}

/// How much a page changed in something that is a number, and that in percent. The content has only a
/// percentage, worked out from how much of the text is the same.
pub fn change(check: Check, [current, previous]: [Seen<'_>; 2], similarity: Option<f32>) -> (Option<i64>, Option<f64>) {
    if check == Check::Content {
        return (None, similarity.map(|s| 100.0 - f64::from(s)));
    }
    match (check.number(current), check.number(previous)) {
        (Some(a), Some(b)) => (Some(i64::from(a) - i64::from(b)), Some(percent(a as usize, b as usize))),
        _ => (None, None),
    }
}

/// How much of the text of two pages is the same.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Alike {
    percent: f32,
    /// The texts aren't the same, however little that is.
    differ: bool,
}

/// What tells a page's text from another's.
struct Text<'a> {
    signature: &'a [u32],
    /// Its words, when they were counted.
    words: Option<usize>,
}

/// Compares the text of two pages, when enough is known of it. With an `area` the HTML kept of both is
/// read again, for the text in that area; without it they are compared as they were crawled.
fn alike(a: &PageRecord, b: &PageRecord, area: Option<&ContentArea>) -> Option<Alike> {
    const SAME: Option<Alike> = Some(Alike { percent: 100.0, differ: false });
    let again = area.zip(kept(a, b));
    // The hash covers all text of a page, but not its images' alt text.
    if a.hash != 0 && a.hash == b.hash && !again.is_some_and(|(area, _)| area.alt_text) {
        return SAME;
    }
    if let Some((area, two)) = again {
        let [a, b] = two.map(|html| scan_with(html, ScanRules { content: Some(area), ..ScanRules::default() }));
        if a.short_text.is_some() && a.short_text == b.short_text {
            return SAME;
        }
        let percent = same(&Text { signature: &a.minhash, words: Some(a.word_count) }, &Text { signature: &b.minhash, words: Some(b.word_count) });
        return percent.map(|percent| Alike { percent, differ: percent < 100.0 });
    }
    // The same signature with other words around it is a change only at 0 percent.
    let hashed = a.hash != 0 && b.hash != 0;
    same(&crawled_text(a), &crawled_text(b)).map(|percent| Alike { percent, differ: hashed || percent < 100.0 })
}

/// A page's text as it was crawled.
fn crawled_text(r: &PageRecord) -> Text<'_> {
    Text { signature: &r.audit.minhash, words: r.has(Item::WordCount).then_some(r.word_count) }
}

/// The HTML kept of both pages: as rendered when both have that, else as served.
fn kept<'a>(a: &'a PageRecord, b: &'a PageRecord) -> Option<[&'a str; 2]> {
    let both = |a: &'a Option<String>, b: &'a Option<String>| Some([a.as_deref()?, b.as_deref()?]);
    both(&a.rendered_source, &b.rendered_source).or_else(|| both(&a.source, &b.source))
}

/// [`alike`] for each of `pairs`, in their order. Reading pages again takes a while, so all processors but one help.
fn all_alike(crawls: &[Crawled; 2], pairs: &[[usize; 2]], area: Option<&ContentArea>) -> Vec<Option<Alike>> {
    let one = |at: &[usize; 2]| alike(crawls[0].records.get(at[0])?, crawls[1].records.get(at[1])?, area);
    let cores = if area.is_some() { std::thread::available_parallelism().map_or(1, |n| n.get().saturating_sub(1)) } else { 1 };
    let part = pairs.len().div_ceil(cores.max(1)).max(1);
    std::thread::scope(|s| {
        let parts: Vec<_> = pairs.chunks(part).map(|part| s.spawn(move || part.iter().map(one).collect::<Vec<_>>())).collect();
        parts.into_iter().flat_map(|p| p.join().unwrap_or_else(|e| std::panic::resume_unwind(e))).collect()
    })
}

/// How much of two texts is the same, in percent.
fn same(a: &Text<'_>, b: &Text<'_>) -> Option<f32> {
    if let Some(same) = shared(a.signature, b.signature) {
        return Some(same as f32 * 100.0 / a.signature.len() as f32);
    }
    // A page of a few words has no signature: next to a longer text nothing is left of it. Two such
    // pages can't be told apart, and one that has words was saved before signatures were kept.
    let short = |t: &Text<'_>| t.signature.is_empty() && t.words.is_some_and(|n| n < SIGNED_WORDS);
    (short(a) != short(b) && a.signature.is_empty() != b.signature.is_empty()).then_some(0.0)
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
        check.changed(seen(a), seen(b), alike(a, b, None), &CompareOptions::default())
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
    fn a_content_area_of_its_own_reads_the_kept_html_of_both_crawls_again() {
        const MENU: [&str; 2] = ["old links to every page of the shop", "a menu with quite other links in it now"];
        const TEXT: &str = "one two three four five six seven eight nine ten eleven twelve";
        let page = |menu: &str, text: &str, keep: bool| {
            let html = format!("<html><body><div class=\"menu\">{menu}</div><p>{text}</p></body></html>");
            let s = crate::html::scan(&html);
            let mut r = page(s.text_hash, s.minhash, s.word_count);
            r.source = keep.then_some(html);
            r
        };
        let area = ContentArea { exclude: crate::config::ElementList { classes: vec!["menu".into()], ..Default::default() }, ..ContentArea::default() };
        let percent = |a: &PageRecord, b: &PageRecord, area: Option<&ContentArea>| alike(a, b, area).expect("enough words");
        let [old, new] = MENU.map(|menu| page(menu, TEXT, true));
        assert!(percent(&new, &old, None).percent < 100.0, "the menu is part of the text they were crawled with");
        assert_eq!(percent(&new, &old, Some(&area)), Alike { percent: 100.0, differ: false });
        assert!(percent(&new, &page(MENU[0], "nothing of what was written on this page before is left", true), Some(&area)).percent < 50.0);
        let bare = page(MENU[0], TEXT, false);
        assert_eq!(percent(&new, &bare, Some(&area)), percent(&new, &bare, None), "without its HTML it is compared as crawled");

        let [cat, dog] = ["a grey cat asleep on the warm roof", "two dogs that run along the beach"]
            .map(|alt| page(MENU[0], &format!("{TEXT} <img src=\"a.png\" alt=\"{alt}\">"), true));
        let alt = ContentArea { alt_text: true, ..area.clone() };
        assert_eq!(cat.hash, dog.hash);
        assert!(!percent(&cat, &dog, Some(&area)).differ && percent(&cat, &dog, Some(&alt)).differ, "alt text counts only where it is content");
        assert!(!percent(&cat, &cat, Some(&alt)).differ);
        let [short, other] = MENU.map(|menu| page(menu, "two words", true));
        assert!(!percent(&short, &other, Some(&area)).differ, "a text too short for a signature can still be the same");

        let of = |r: &PageRecord| Crawled { records: Arc::new(vec![r.clone(); 9]), ..Crawled::default() };
        let options = CompareOptions { checks: [Check::Content].into(), content_area: Some(area), ..CompareOptions::default() };
        let look = |options: &CompareOptions| Changes::look([of(&new), of(&old)], (0..9).map(|i| [i, i]), options);
        assert!(look(&options).pairs.iter().enumerate().all(|(i, p)| p.at == [i, i] && p.changed.is_empty() && p.similarity == Some(100.0)));
        assert_eq!(look(&CompareOptions { content_area: None, ..options }).count(FilterId::Changed(Check::Content)), 9);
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
