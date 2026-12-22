//! Change detection: what a page that is in two crawls of a site can have changed in, and how two
//! pages are judged. Which pages are compared with each other is the engine's part.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::config::{CrawlConfig, UrlRewrite};
use crate::html::{SIGNED_WORDS, shared};
use crate::page::PageRecord;
use crate::tabs::Analysis;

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

    /// Whether a crawl with these settings kept what the check needs. A crawl that didn't would
    /// show every page as changed.
    pub fn known_with(self, c: &CrawlConfig) -> bool {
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
        if !self.known_with(current.config) || !self.known_with(previous.config) {
            return false;
        }
        match self {
            Check::Content => {
                let (a, b) = (current.page, previous.page);
                a.hash != b.hash && similarity(a, b).is_some_and(|s| 100.0 - s >= f32::from(content_change))
            }
            _ => match (self.number(current), self.number(previous)) {
                (Some(a), Some(b)) => a != b,
                _ => self.value(current) != self.value(previous),
            },
        }
    }
}

/// How much of two pages' text is the same, in percent; unknown when either had none to read.
pub fn similarity(a: &PageRecord, b: &PageRecord) -> Option<f32> {
    if a.hash != 0 && a.hash == b.hash {
        return Some(100.0);
    }
    let (x, y) = (&a.audit.minhash, &b.audit.minhash);
    match shared(x, y) {
        Some(same) => Some(same as f32 * 100.0 / x.len() as f32),
        // A page of a few words has no signature: next to any other text nothing is left of it. One
        // that has words and no signature was saved by a CrawlCraft that didn't keep it.
        None => [a, b].iter().all(|r| !r.audit.minhash.is_empty() || r.word_count < SIGNED_WORDS).then_some(0.0),
    }
}

/// The difference between two counts in percent of the earlier one. From nothing to something is 100.
pub fn percent(current: usize, previous: usize) -> f64 {
    match (current, previous) {
        (0, 0) => 0.0,
        (_, 0) => 100.0,
        (c, p) => (c as f64 - p as f64) * 100.0 / p as f64,
    }
}
