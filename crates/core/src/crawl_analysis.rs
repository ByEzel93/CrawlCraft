//! Crawl Analysis: the checks that need the whole crawl, so they run when it is paused or over.
//! Which filters each step fills, and the settings of the Crawl Analysis page.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::tabs::{FilterId, Resp, TabId};

/// One step of the analysis.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Step {
    LinkScore,
    ResponseCodes,
    Canonicals,
    Pagination,
    Hreflang,
    Links,
    Content,
    Sitemaps,
    Analytics,
    SearchConsole,
    Amp,
    Social,
    Images,
}

impl Step {
    pub const ALL: [Step; 13] = [
        Step::LinkScore,
        Step::ResponseCodes,
        Step::Canonicals,
        Step::Pagination,
        Step::Hreflang,
        Step::Links,
        Step::Images,
        Step::Content,
        Step::Sitemaps,
        Step::Analytics,
        Step::SearchConsole,
        Step::Amp,
        Step::Social,
    ];

    /// Its name: the tab it fills, except for the score.
    pub fn title(self) -> &'static str {
        match self {
            Step::LinkScore => "Link Score",
            Step::ResponseCodes => TabId::ResponseCodes.title(),
            Step::Canonicals => TabId::Canonicals.title(),
            Step::Pagination => TabId::Pagination.title(),
            Step::Hreflang => TabId::Hreflang.title(),
            Step::Links => TabId::Links.title(),
            Step::Content => TabId::Content.title(),
            Step::Sitemaps => TabId::Sitemaps.title(),
            Step::Analytics => TabId::Analytics.title(),
            Step::SearchConsole => TabId::SearchConsole.title(),
            Step::Amp => TabId::Amp.title(),
            Step::Social => TabId::Social.title(),
            Step::Images => TabId::Images.title(),
        }
    }

    pub fn help(self) -> &'static str {
        match self {
            Step::LinkScore => "Scores each internal page from 1 to 100 by the links that lead to it.",
            Step::ResponseCodes => "Finds redirects that lead to another redirect, or back to themselves.",
            Step::Canonicals => "Finds canonical URLs no page links to.",
            Step::Pagination => "Finds next and previous pages no page links to, and sequences that loop.",
            Step::Hreflang => "Finds language versions no page links to.",
            Step::Links => "Finds pages deep in the site, and pages reached only through nofollow links or non-indexable pages.",
            Step::Content => "Finds pages with nearly the same content, and compares their embeddings.",
            Step::Sitemaps => "Compares the XML sitemaps with the crawl: orphan pages, missing pages and non-indexable ones.",
            Step::Analytics => "Finds visited pages no page links to.",
            Step::SearchConsole => "Finds pages in Google's results that no page links to.",
            Step::Amp => "Finds AMP pages that fail, or that their main page doesn't name.",
            Step::Social => "Finds Open Graph and X Card images that fail, are too large, or have the wrong format or size.",
            Step::Images => "Finds background images, and images much larger or smaller than they are shown.",
        }
    }

    /// The step that fills `filter` of `tab`, if it isn't filled while crawling.
    pub fn of(tab: TabId, filter: FilterId) -> Option<Step> {
        use FilterId as F;
        Some(match (tab, filter) {
            (TabId::ResponseCodes, F::Response(_, Resp::RedirectChain | Resp::RedirectLoop)) => Step::ResponseCodes,
            (TabId::Canonicals, F::UnlinkedCanonical) => Step::Canonicals,
            (TabId::Pagination, F::UnlinkedPagination | F::PaginationLoop) => Step::Pagination,
            (TabId::Hreflang, F::UnlinkedHreflang) => Step::Hreflang,
            (TabId::Links, F::FollowNofollowInlinks | F::NofollowInlinksOnly | F::HighCrawlDepth | F::NonIndexableInlinksOnly) => Step::Links,
            (TabId::Content, F::NearDuplicates | F::SemanticallySimilar | F::LowRelevance) => Step::Content,
            (TabId::Sitemaps, F::InSitemap | F::NotInSitemap | F::OrphanUrls | F::NonIndexableInSitemap | F::InMultipleSitemaps) => Step::Sitemaps,
            (TabId::Analytics, F::OrphanUrls) => Step::Analytics,
            (TabId::SearchConsole, F::OrphanUrls) => Step::SearchConsole,
            (TabId::Amp, F::AmpNonOk | F::AmpMissingReturn) => Step::Amp,
            (TabId::Images, F::BackgroundImages | F::WrongSizeImages) => Step::Images,
            (TabId::Social, F::NonOkOgImage | F::InvalidOgImage | F::OgImageOver5Mb | F::OgImageWrongSize) => Step::Social,
            (TabId::Social, F::NonOkXImage | F::InvalidXImage | F::XImageOver5Mb | F::XImageWrongSize) => Step::Social,
            _ => return None,
        })
    }
}

/// The Crawl Analysis page's settings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CrawlAnalysis {
    /// Run when a crawl ends, instead of waiting for Crawl Analysis › Start.
    pub auto: bool,
    /// The steps left out.
    pub off: BTreeSet<Step>,
}

impl Default for CrawlAnalysis {
    fn default() -> Self {
        CrawlAnalysis { auto: true, off: BTreeSet::new() }
    }
}

impl CrawlAnalysis {
    /// The steps that run.
    pub fn steps(&self) -> BTreeSet<Step> {
        Step::ALL.into_iter().filter(|s| !self.off.contains(s)).collect()
    }
}
