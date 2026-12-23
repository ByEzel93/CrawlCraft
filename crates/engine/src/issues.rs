//! The Issues list: filters that point at something to fix, with a kind and a priority.

use std::collections::HashMap;
use std::sync::{LazyLock, OnceLock};

use crawlcraft_core::a11y::{self, Impact};
use crawlcraft_core::pagespeed::Audit;
use crawlcraft_core::spelling::ErrorKind;
use crawlcraft_core::tabs::{Resp, Side};
use crawlcraft_core::{CrawlConfig, FilterId, TabId};

use crate::multi::tab_id;
use crate::overview::FilterCounts;
use crate::reports::Table;

pub use crawlcraft_core::issue::{IssueChange, IssueChanges, IssueKind, Priority};

#[derive(Clone, Debug)]
pub struct Issue {
    pub name: String,
    pub kind: IssueKind,
    pub priority: Priority,
    pub urls: usize,
    pub percent: f32,
    pub tab: TabId,
    pub filter: FilterId,
    /// Switched off by the person.
    pub disabled: bool,
    /// Its kind and priority before the person's changes.
    pub default: (IssueKind, Priority),
}

impl Issue {
    /// The name its changes are kept under.
    pub fn key(&self) -> String {
        tab_id(self.tab, self.filter)
    }

    /// What it is about, how to fix it and a page that tells more.
    pub(crate) fn help_cells(&self) -> [&'static str; 3] {
        help(&self.key()).map_or([""; 3], |h| [h.about, h.fix, h.link])
    }
}

/// Every check that counts as an issue, with its usual kind and priority.
static RULES: LazyLock<Vec<(TabId, FilterId, IssueKind, Priority)>> = LazyLock::new(|| {
    let accessibility = a11y::RULES.iter().zip(0..).map(|(r, i)| (TabId::Accessibility, FilterId::A11yRule(i), IssueKind::Issue, rule_priority(r)));
    FIXED.iter().copied().chain(accessibility).collect()
});

/// How urgent a broken accessibility rule is.
fn rule_priority(rule: &a11y::Rule) -> Priority {
    match rule.impact {
        // A page nobody can zoom in on comes before the others of its impact.
        _ if rule.id == "meta-viewport" => Priority::High,
        Impact::Serious | Impact::Critical => Priority::High,
        Impact::Moderate => Priority::Medium,
        Impact::Minor => Priority::Low,
    }
}

const FIXED: &[(TabId, FilterId, IssueKind, Priority)] = {
    use FilterId as F;
    use IssueKind as K;
    use Priority as P;
    use TabId as T;
    // Kinds and priorities as the modelled program assigns them (see MECHANICS.md, "Issues").
    &[
        (T::ResponseCodes, F::Response(Some(Side::Internal), Resp::Blocked), K::Warning, P::High),
        (T::ResponseCodes, F::Response(Some(Side::Internal), Resp::BlockedResource), K::Warning, P::High),
        (T::ResponseCodes, F::Response(Some(Side::Internal), Resp::NoResponse), K::Issue, P::High),
        (T::ResponseCodes, F::Response(Some(Side::Internal), Resp::Redirection), K::Warning, P::Low),
        (T::ResponseCodes, F::Response(Some(Side::Internal), Resp::MetaRefresh), K::Warning, P::Low),
        (T::ResponseCodes, F::Response(Some(Side::Internal), Resp::HttpRefresh), K::Warning, P::Low),
        (T::ResponseCodes, F::Response(Some(Side::Internal), Resp::ScriptRedirect), K::Warning, P::Low),
        (T::ResponseCodes, F::Response(Some(Side::Internal), Resp::RedirectChain), K::Warning, P::Medium),
        (T::ResponseCodes, F::Response(Some(Side::Internal), Resp::RedirectLoop), K::Issue, P::High),
        (T::ResponseCodes, F::Response(Some(Side::Internal), Resp::ClientError), K::Issue, P::High),
        (T::ResponseCodes, F::Response(Some(Side::Internal), Resp::ServerError), K::Issue, P::High),
        (T::ResponseCodes, F::Response(Some(Side::External), Resp::BlockedResource), K::Warning, P::Medium),
        (T::ResponseCodes, F::Response(Some(Side::External), Resp::NoResponse), K::Warning, P::Low),
        (T::ResponseCodes, F::Response(Some(Side::External), Resp::ClientError), K::Warning, P::Low),
        (T::ResponseCodes, F::Response(Some(Side::External), Resp::ServerError), K::Warning, P::Low),
        (T::Security, F::HttpUrls, K::Issue, P::High),
        (T::Security, F::MixedContent, K::Issue, P::High),
        (T::Security, F::FormUrlInsecure, K::Issue, P::High),
        (T::Security, F::FormOnHttpUrl, K::Issue, P::High),
        (T::PageTitles, F::Missing, K::Issue, P::High),
        (T::PageTitles, F::Multiple, K::Issue, P::High),
        (T::Content, F::ExactDuplicates, K::Issue, P::High),
        (T::MetaDescription, F::Multiple, K::Issue, P::Medium),
        (T::H1, F::Missing, K::Issue, P::Medium),
        (T::Url, F::MultipleSlashes, K::Issue, P::Low),
        (T::Images, F::MissingAltText, K::Issue, P::Low),
        (T::Images, F::MissingAltAttribute, K::Issue, P::Low),
        (T::Directives, F::Noindex, K::Warning, P::High),
        (T::Directives, F::Nofollow, K::Warning, P::High),
        (T::Directives, F::NoneDirective, K::Warning, P::High),
        (T::Canonicals, F::Canonicalised, K::Warning, P::High),
        (T::H1, F::Multiple, K::Warning, P::Medium),
        (T::Canonicals, F::Missing, K::Warning, P::Medium),
        (T::Directives, F::NoSnippet, K::Warning, P::Low),
        (T::Directives, F::NoImageIndex, K::Warning, P::Low),
        (T::Directives, F::NoOdp, K::Warning, P::Low),
        (T::Directives, F::NoYdir, K::Warning, P::Low),
        (T::Directives, F::NoTranslate, K::Warning, P::Low),
        (T::Directives, F::UnavailableAfter, K::Warning, P::Medium),
        (T::Directives, F::OutsideHead, K::Issue, P::High),
        (T::Canonicals, F::Multiple, K::Warning, P::Low),
        (T::H2, F::Missing, K::Warning, P::Low),
        (T::H2, F::Multiple, K::Warning, P::Low),
        (T::Security, F::MissingHsts, K::Warning, P::Low),
        (T::Security, F::MissingCsp, K::Warning, P::Low),
        (T::Security, F::MissingContentTypeOptions, K::Warning, P::Low),
        (T::Security, F::MissingFrameOptions, K::Warning, P::Low),
        (T::Security, F::MissingReferrerPolicy, K::Warning, P::Low),
        (T::Url, F::NonAscii, K::Warning, P::Low),
        (T::Url, F::Uppercase, K::Warning, P::Low),
        (T::Url, F::Parameters, K::Warning, P::Low),
        (T::PageTitles, F::Duplicate, K::Opportunity, P::Medium),
        (T::PageTitles, F::OverChars, K::Opportunity, P::Medium),
        (T::PageTitles, F::BelowChars, K::Opportunity, P::Medium),
        (T::PageTitles, F::OverPixels, K::Opportunity, P::Medium),
        (T::PageTitles, F::BelowPixels, K::Opportunity, P::Medium),
        (T::Content, F::LowContentPages, K::Opportunity, P::Medium),
        (T::Images, F::ImageOverKb, K::Opportunity, P::Medium),
        (T::PageTitles, F::SameAsH1, K::Opportunity, P::Low),
        (T::MetaDescription, F::Missing, K::Opportunity, P::Low),
        (T::MetaDescription, F::Duplicate, K::Opportunity, P::Low),
        (T::MetaDescription, F::OverChars, K::Opportunity, P::Low),
        (T::MetaDescription, F::BelowChars, K::Opportunity, P::Low),
        (T::MetaDescription, F::OverPixels, K::Opportunity, P::Low),
        (T::MetaDescription, F::BelowPixels, K::Opportunity, P::Low),
        (T::H1, F::Duplicate, K::Opportunity, P::Low),
        (T::H1, F::OverChars, K::Opportunity, P::Low),
        (T::H2, F::Duplicate, K::Opportunity, P::Low),
        (T::H2, F::OverChars, K::Opportunity, P::Low),
        (T::Images, F::AltOverChars, K::Opportunity, P::Low),
        (T::Images, F::MissingSizeAttributes, K::Opportunity, P::Low),
        (T::Images, F::WrongSizeImages, K::Opportunity, P::Low),
        (T::Images, F::BackgroundImages, K::Warning, P::Low),
        (T::Url, F::Underscores, K::Opportunity, P::Low),
        (T::Url, F::UrlOverChars, K::Opportunity, P::Low),
        (T::Pagination, F::PaginationNotInAnchor, K::Issue, P::High),
        (T::Pagination, F::NonOkPagination, K::Issue, P::High),
        (T::Pagination, F::UnlinkedPagination, K::Issue, P::Medium),
        (T::Pagination, F::NonIndexable, K::Warning, P::High),
        (T::Pagination, F::MultiplePagination, K::Issue, P::Low),
        (T::Pagination, F::PaginationLoop, K::Issue, P::Low),
        (T::Pagination, F::SequenceError, K::Issue, P::Low),
        (T::Hreflang, F::NonOkHreflang, K::Issue, P::High),
        (T::Hreflang, F::UnlinkedHreflang, K::Issue, P::Medium),
        (T::Hreflang, F::MissingReturnLinks, K::Issue, P::High),
        (T::Hreflang, F::InconsistentReturnLinks, K::Issue, P::High),
        (T::Hreflang, F::NonCanonicalReturnLinks, K::Issue, P::High),
        (T::Hreflang, F::NoindexReturnLinks, K::Issue, P::High),
        (T::Hreflang, F::IncorrectCodes, K::Issue, P::High),
        (T::Hreflang, F::MultipleEntries, K::Issue, P::High),
        (T::Hreflang, F::MissingSelfReference, K::Warning, P::Low),
        (T::Hreflang, F::SelfReferenceOnly, K::Issue, P::High),
        (T::Hreflang, F::HtmlLangMismatch, K::Warning, P::Medium),
        (T::Hreflang, F::NotUsingCanonical, K::Issue, P::High),
        (T::Hreflang, F::MissingXDefault, K::Warning, P::Low),
        (T::Hreflang, F::HreflangOutsideHead, K::Issue, P::High),
        (T::StructuredData, F::Missing, K::Opportunity, P::Low),
        (T::StructuredData, F::ValidationErrors, K::Issue, P::High),
        (T::StructuredData, F::ValidationWarnings, K::Issue, P::High),
        (T::StructuredData, F::RichResultErrors, K::Issue, P::High),
        (T::StructuredData, F::RichResultWarnings, K::Opportunity, P::Low),
        (T::StructuredData, F::ParseErrors, K::Issue, P::High),
        (T::Sitemaps, F::NotInSitemap, K::Issue, P::Medium),
        (T::Sitemaps, F::OrphanUrls, K::Issue, P::Medium),
        (T::Sitemaps, F::NonIndexableInSitemap, K::Issue, P::Medium),
        (T::Sitemaps, F::InMultipleSitemaps, K::Warning, P::Low),
        (T::Sitemaps, F::SitemapOver50k, K::Issue, P::High),
        (T::Sitemaps, F::SitemapOver50Mb, K::Issue, P::High),
        (T::Analytics, F::HighBounceRate, K::Warning, P::Low),
        (T::Analytics, F::NoAnalytics, K::Warning, P::Low),
        (T::Analytics, F::NonIndexableVisited, K::Warning, P::Low),
        (T::Analytics, F::OrphanUrls, K::Issue, P::Medium),
        (T::SearchConsole, F::NoSearchData, K::Warning, P::Low),
        (T::SearchConsole, F::NonIndexableSearched, K::Warning, P::Low),
        (T::SearchConsole, F::OrphanUrls, K::Issue, P::Medium),
        (T::SearchConsole, F::NotOnGoogle, K::Warning, P::Low),
        (T::SearchConsole, F::IndexableNotOnGoogle, K::Warning, P::High),
        (T::SearchConsole, F::OnGoogleWithIssues, K::Issue, P::Medium),
        (T::SearchConsole, F::OtherCanonicalChosen, K::Warning, P::Medium),
        (T::SearchConsole, F::BadOnMobile, K::Issue, P::High),
        (T::SearchConsole, F::InvalidAmp, K::Issue, P::Medium),
        (T::SearchConsole, F::InvalidRichResult, K::Issue, P::Medium),
        (T::Links, F::HighCrawlDepth, K::Opportunity, P::Medium),
        (T::Links, F::NoInternalOutlinks, K::Warning, P::High),
        (T::Links, F::InternalNofollowOutlinks, K::Warning, P::Low),
        (T::Links, F::NoAnchorTextOutlinks, K::Opportunity, P::Low),
        (T::Links, F::NonDescriptiveAnchors, K::Opportunity, P::Low),
        (T::Links, F::EmptyAnchorTags, K::Issue, P::High),
        (T::Links, F::HighExternalOutlinks, K::Warning, P::Low),
        (T::Links, F::HighInternalOutlinks, K::Warning, P::Low),
        (T::Links, F::FollowNofollowInlinks, K::Warning, P::Low),
        (T::Links, F::NofollowInlinksOnly, K::Warning, P::Low),
        (T::Links, F::LocalhostOutlinks, K::Issue, P::High),
        (T::Links, F::NonIndexableInlinksOnly, K::Warning, P::High),
        (T::Links, F::UncrawlableOutlinks, K::Warning, P::High),
        (T::PageSpeed, F::PageSpeed(Audit::MinifyCss), K::Opportunity, P::Medium),
        (T::PageSpeed, F::PageSpeed(Audit::MinifyJavaScript), K::Opportunity, P::Medium),
        (T::PageSpeed, F::PageSpeed(Audit::UnusedCss), K::Opportunity, P::Medium),
        (T::PageSpeed, F::PageSpeed(Audit::UnusedJavaScript), K::Opportunity, P::Medium),
        (T::PageSpeed, F::PageSpeed(Audit::JavaScriptTime), K::Opportunity, P::Medium),
        (T::PageSpeed, F::PageSpeed(Audit::MainThread), K::Opportunity, P::Medium),
        (T::PageSpeed, F::PageSpeed(Audit::NetworkPayload), K::Opportunity, P::Medium),
        (T::PageSpeed, F::PageSpeed(Audit::LayoutShifts), K::Opportunity, P::Medium),
        (T::PageSpeed, F::PageSpeed(Audit::DocumentLatency), K::Opportunity, P::Medium),
        (T::PageSpeed, F::PageSpeed(Audit::ImageDelivery), K::Opportunity, P::Medium),
        (T::PageSpeed, F::PageSpeed(Audit::LegacyJavaScript), K::Opportunity, P::Medium),
        (T::PageSpeed, F::PageSpeed(Audit::DependencyTree), K::Opportunity, P::Medium),
        (T::PageSpeed, F::PageSpeed(Audit::RenderBlocking), K::Opportunity, P::Medium),
        (T::PageSpeed, F::PageSpeed(Audit::CacheLifetimes), K::Opportunity, P::Medium),
        (T::PageSpeed, F::PageSpeed(Audit::LcpDiscovery), K::Opportunity, P::Medium),
        (T::PageSpeed, F::PageSpeed(Audit::ForcedReflow), K::Opportunity, P::Medium),
        (T::PageSpeed, F::PageSpeed(Audit::DuplicatedJavaScript), K::Opportunity, P::Medium),
        (T::PageSpeed, F::PageSpeed(Audit::DomSize), K::Opportunity, P::Low),
        (T::PageSpeed, F::PageSpeed(Audit::FontDisplay), K::Opportunity, P::Low),
        // The filters below were added from the modelled program's list; their kinds and
        // priorities are estimated.
        (T::Security, F::UnsafeCrossOrigin, K::Warning, P::Low),
        (T::Security, F::ProtocolRelative, K::Warning, P::Low),
        (T::Security, F::BadContentType, K::Warning, P::Low),
        (T::Url, F::RepetitivePath, K::Warning, P::Low),
        (T::Url, F::ContainsSpace, K::Issue, P::Low),
        (T::Url, F::InternalSearch, K::Warning, P::Low),
        (T::Url, F::GaTracking, K::Warning, P::Low),
        (T::Url, F::BrokenBookmark, K::Issue, P::Low),
        (T::PageTitles, F::OutsideHead, K::Issue, P::High),
        (T::MetaDescription, F::OutsideHead, K::Issue, P::Medium),
        (T::H1, F::AltTextInH1, K::Warning, P::Low),
        (T::H1, F::NonSequential, K::Warning, P::Low),
        (T::H2, F::NonSequential, K::Warning, P::Low),
        (T::Images, F::MissingImageTitle, K::Opportunity, P::Low),
        (T::Canonicals, F::NonIndexableCanonical, K::Issue, P::High),
        (T::Canonicals, F::MultipleConflicting, K::Issue, P::High),
        (T::Canonicals, F::CanonicalRelative, K::Warning, P::Low),
        (T::Canonicals, F::UnlinkedCanonical, K::Warning, P::Medium),
        (T::Canonicals, F::InvalidAttribute, K::Issue, P::High),
        (T::Canonicals, F::ContainsFragment, K::Issue, P::High),
        (T::Canonicals, F::OutsideHead, K::Issue, P::High),
        (T::Content, F::NearDuplicates, K::Warning, P::Medium),
        (T::Content, F::SemanticallySimilar, K::Warning, P::Medium),
        (T::Content, F::LowRelevance, K::Warning, P::Low),
        (T::Content, F::ReadabilityDifficult, K::Opportunity, P::Low),
        (T::Content, F::ReadabilityVeryDifficult, K::Opportunity, P::Low),
        (T::Content, F::LoremIpsum, K::Warning, P::High),
        (T::Content, F::Soft404, K::Warning, P::High),
        (T::Content, F::LanguageErrors(ErrorKind::Spelling), K::Issue, P::Medium),
        (T::Content, F::LanguageErrors(ErrorKind::Grammar), K::Issue, P::Medium),
        (T::Social, F::MissingOg, K::Opportunity, P::Low),
        (T::Social, F::IncompleteOg, K::Warning, P::Low),
        (T::Social, F::DuplicateOgTitle, K::Warning, P::Low),
        (T::Social, F::DuplicateOgDescription, K::Warning, P::Low),
        (T::Social, F::MultipleOg, K::Warning, P::Low),
        (T::Social, F::NonCanonicalOgUrl, K::Warning, P::Low),
        (T::Social, F::NonOkOgImage, K::Issue, P::Low),
        (T::Social, F::RelativeOgImage, K::Issue, P::Low),
        (T::Social, F::InvalidOgImage, K::Issue, P::Low),
        (T::Social, F::OgImageOver5Mb, K::Issue, P::Low),
        (T::Social, F::OgImageWrongSize, K::Warning, P::Low),
        (T::Social, F::OgOutsideHead, K::Issue, P::Low),
        (T::Social, F::MissingX, K::Opportunity, P::Low),
        (T::Social, F::IncompleteX, K::Warning, P::Low),
        (T::Social, F::DuplicateXTitle, K::Warning, P::Low),
        (T::Social, F::DuplicateXDescription, K::Warning, P::Low),
        (T::Social, F::MultipleX, K::Warning, P::Low),
        (T::Social, F::XUsingProperty, K::Issue, P::Low),
        (T::Social, F::NonOkXImage, K::Issue, P::Low),
        (T::Social, F::RelativeXImage, K::Issue, P::Low),
        (T::Social, F::InvalidXImage, K::Issue, P::Low),
        (T::Social, F::XImageOver5Mb, K::Issue, P::Low),
        (T::Social, F::XImageWrongSize, K::Warning, P::Low),
        (T::Social, F::XOutsideHead, K::Issue, P::Low),
        (T::Amp, F::AmpNonOk, K::Issue, P::High),
        (T::Amp, F::AmpMissingReturn, K::Issue, P::High),
        (T::Amp, F::AmpMissingCanonicalToNonAmp, K::Issue, P::High),
        (T::Amp, F::AmpNonIndexableCanonical, K::Issue, P::High),
        (T::Amp, F::AmpMissingHtmlTag, K::Issue, P::High),
        (T::Amp, F::AmpDoctype, K::Issue, P::High),
        (T::Amp, F::MissingHeadTag, K::Issue, P::High),
        (T::Amp, F::MissingBodyTag, K::Issue, P::High),
        (T::Amp, F::AmpMissingCanonical, K::Issue, P::High),
        (T::Amp, F::AmpCharset, K::Issue, P::High),
        (T::Amp, F::AmpViewport, K::Issue, P::High),
        (T::Amp, F::AmpScript, K::Issue, P::High),
        (T::Amp, F::AmpBoilerplate, K::Issue, P::High),
        (T::Amp, F::AmpDisallowed, K::Issue, P::High),
        (T::Validation, F::InvalidInHead, K::Warning, P::High),
        (T::Validation, F::HeadNotFirst, K::Warning, P::High),
        (T::Validation, F::MissingHeadTag, K::Issue, P::High),
        (T::Validation, F::MultipleHeads, K::Issue, P::High),
        (T::Validation, F::MissingBodyTag, K::Issue, P::High),
        (T::Validation, F::MultipleBodies, K::Issue, P::High),
        (T::Validation, F::DocumentOver15Mb, K::Issue, P::High),
        (T::Validation, F::ResourceOver15Mb, K::Issue, P::High),
        (T::Validation, F::BodyBeforeHtml, K::Warning, P::High),
        (T::Validation, F::HighCarbon, K::Opportunity, P::Low),
        (T::Mobile, F::ViewportNotSet, K::Issue, P::High),
        (T::Mobile, F::UnsupportedPlugins, K::Issue, P::High),
        (T::Mobile, F::MobileAltLink, K::Warning, P::High),
        (T::Mobile, F::TargetSize, K::Issue, P::Medium),
        (T::Mobile, F::ContentNotSized, K::Issue, P::High),
        (T::Mobile, F::IllegibleFont, K::Issue, P::High),
        (T::JavaScript, F::OldAjaxUrls, K::Issue, P::Medium),
        (T::JavaScript, F::OldAjaxMeta, K::Issue, P::Medium),
        (T::JavaScript, F::TitleJsOnly, K::Warning, P::Medium),
        (T::JavaScript, F::TitleJsUpdated, K::Warning, P::Medium),
        (T::JavaScript, F::H1JsOnly, K::Warning, P::Medium),
        (T::JavaScript, F::H1JsUpdated, K::Warning, P::Medium),
        (T::JavaScript, F::MetaJsOnly, K::Warning, P::Medium),
        (T::JavaScript, F::MetaJsUpdated, K::Warning, P::Medium),
        (T::JavaScript, F::CanonicalJsOnly, K::Warning, P::Low),
        (T::JavaScript, F::CanonicalMismatch, K::Issue, P::High),
        (T::JavaScript, F::NoindexOnlyHtml, K::Issue, P::Medium),
        (T::JavaScript, F::NofollowOnlyHtml, K::Issue, P::High),
        (T::JavaScript, F::ContainsJsLinks, K::Warning, P::Medium),
        (T::JavaScript, F::ContainsJsContent, K::Warning, P::Medium),
        (T::JavaScript, F::BlockedResources, K::Warning, P::High),
        (T::JavaScript, F::JsErrors, K::Warning, P::Low),
    ]
};

/// What an issue means and what to do about it, in English (for `tr`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Help {
    pub about: &'static str,
    pub fix: &'static str,
    /// A page that tells more; may be empty.
    pub link: &'static str,
}

/// The help for an issue, by [`Issue::key`].
pub fn help(key: &str) -> Option<Help> {
    static HELP: OnceLock<HashMap<&'static str, Help>> = OnceLock::new();
    let read = |line: &'static str| {
        let mut cells = line.split('\t');
        let (key, link) = (cells.next()?, cells.next()?);
        Some((key, Help { about: cells.next()?, fix: cells.next()?, link }))
    };
    HELP.get_or_init(|| include_str!("../data/issue-help.tsv").lines().filter(|l| !l.starts_with('#')).filter_map(read).collect()).get(key).copied()
}

/// The issues as the Issues Overview exports write them.
pub fn table(issues: &[Issue]) -> Table {
    let mut t = Table::new(&["Issue Name", "Issue Type", "Issue Priority", "URLs", "% of Total", "Description", "How To Fix", "Help URL"]);
    for i in issues {
        let [about, fix, link] = i.help_cells();
        let cells = [&i.name, i.kind.label(), i.priority.label(), &i.urls.to_string(), &format!("{:.2}", i.percent), about, fix, link];
        t.rows.push(cells.map(str::to_string).to_vec());
    }
    t
}

/// Every check that counts as an issue: its tab, filter, kind and priority as the person set them,
/// without those switched off.
pub(crate) fn rules(changes: &IssueChanges) -> Vec<(TabId, FilterId, IssueKind, Priority)> {
    let changed = |&(tab, filter, kind, priority): &(TabId, FilterId, IssueKind, Priority)| {
        let c = changes.get(&tab_id(tab, filter));
        (!c.disabled).then_some((tab, filter, c.kind.unwrap_or(kind), c.priority.unwrap_or(priority)))
    };
    RULES.iter().filter_map(changed).collect()
}

/// The first name in `changes` that is no issue.
pub fn unknown(changes: &IssueChanges) -> Option<&str> {
    changes.names().find(|n| !RULES.iter().any(|r| tab_id(r.0, r.1) == *n))
}

/// The issues found so far, issues first, then by priority and size.
pub fn list(counts: &FilterCounts, config: &CrawlConfig) -> Vec<Issue> {
    let mut found = all(counts, config);
    found.retain(|i| i.urls > 0 && !i.disabled);
    found
}

/// Every issue CrawlCraft checks for, found or not and those switched off too, in the same order
/// as [`list`].
pub fn all(counts: &FilterCounts, config: &CrawlConfig) -> Vec<Issue> {
    let mut out: Vec<Issue> = RULES
        .iter()
        .map(|&(tab, filter, kind, priority)| {
            let urls = counts.get(tab, filter);
            // A side's Response Codes issue is a share of the URLs on that side; the rest are a share of all.
            let base = match (tab, filter.response_parts()) {
                (TabId::ResponseCodes, Some((Some(side), _))) => FilterId::response(Some(side), Resp::All),
                _ => FilterId::All,
            };
            let all = counts.get(tab, base).max(1);
            let change = config.issue_changes.get(&tab_id(tab, filter));
            Issue {
                name: format!("{}: {}", tab.title(), filter.label(tab, &config.thresholds)),
                kind: change.kind.unwrap_or(kind),
                priority: change.priority.unwrap_or(priority),
                urls,
                percent: urls as f32 * 100.0 / all as f32,
                tab,
                filter,
                disabled: change.disabled,
                default: (kind, priority),
            }
        })
        .collect();
    out.sort_by(|a, b| a.kind.cmp(&b.kind).then(a.priority.cmp(&b.priority)).then(b.urls.cmp(&a.urls)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crawlcraft_core::{Analysis, PageRecord, SitemapInfo};

    #[test]
    fn changes_count_in_every_list() {
        let page = PageRecord { status_code: 200, content_type: "text/html".into(), ..PageRecord::new("https://s.test/".into(), true, 0) };
        let mut config = CrawlConfig::default();
        let counts = FilterCounts::compute(&[page], &Analysis::default(), &config.thresholds);
        let title = |c: &CrawlConfig| list(&counts, c).into_iter().find(|i| (i.tab, i.filter) == (TabId::PageTitles, FilterId::Missing));
        let before = title(&config).expect("a page without a title");
        assert_eq!((before.kind, before.key().as_str()), (IssueKind::Issue, "page_titles:Missing"));
        config.issue_changes.change(&before.key(), |c| (c.kind, c.priority) = (Some(IssueKind::Opportunity), Some(Priority::Low)));
        let after = title(&config).expect("still listed");
        assert_eq!((after.kind, after.priority, after.default), (IssueKind::Opportunity, Priority::Low, (IssueKind::Issue, Priority::High)));
        config.issue_changes.change(&before.key(), |c| c.disabled = true);
        assert!(title(&config).is_none());
        assert_eq!(rules(&config.issue_changes).len(), RULES.len() - 1);
        assert_eq!(all(&counts, &config).len(), RULES.len(), "a person can find it again");
    }

    #[test]
    fn every_issue_has_its_own_name() {
        let names: std::collections::HashSet<String> = RULES.iter().map(|r| tab_id(r.0, r.1)).collect();
        assert_eq!(names.len(), RULES.len());
        let mut changes = IssueChanges::default();
        changes.change("page_titles:Missing", |c| c.disabled = true);
        assert_eq!(unknown(&changes), None);
        changes.change("page_titles:Nonsense", |c| c.disabled = true);
        assert_eq!(unknown(&changes), Some("page_titles:Nonsense"));
    }

    #[test]
    fn every_issue_says_what_it_means_and_how_to_fix_it() {
        for r in RULES.iter() {
            let key = tab_id(r.0, r.1);
            let h = help(&key).unwrap_or_else(|| panic!("{key} has no help"));
            assert!(h.about.ends_with('.') && h.fix.ends_with('.'), "{key}");
            assert!(h.link.is_empty() || h.link.starts_with("https://"), "{key}");
        }
        let lines = include_str!("../data/issue-help.tsv").lines().filter(|l| !l.starts_with('#')).count();
        assert_eq!(lines, RULES.len(), "help for something that is no issue");
    }

    #[test]
    fn a_sides_redirect_issue_is_a_share_of_that_side() {
        let page = |addr: &str, internal: bool, status_code: u16, redirect: Option<&str>| {
            let mut r = PageRecord::new(addr.into(), internal, 0);
            r.status_code = status_code;
            r.redirect_url = redirect.map(str::to_string);
            r
        };
        let records = [
            page("https://s/x", true, 301, Some("https://s/y")),
            page("https://s/y", true, 301, Some("https://s/x")),
            page("https://s/a", true, 200, None),
            page("https://s/b", true, 200, None),
            page("https://s/e1", false, 200, None),
            page("https://s/e2", false, 200, None),
        ];
        let config = CrawlConfig::default();
        let analysis = Analysis::compute(&records, &[], &SitemapInfo::default());
        let counts = FilterCounts::compute(&records, &analysis, &config.thresholds);
        let loops = all(&counts, &config)
            .into_iter()
            .find(|i| i.filter == FilterId::response(Some(Side::Internal), Resp::RedirectLoop))
            .expect("the internal loop issue");
        assert_eq!((loops.urls, loops.percent), (2, 50.0), "2 of the 4 internal URLs, not of all 6");
    }
}
