//! The tabs of the main table, their filters, and which records each filter keeps. Their columns are
//! in [`crate::columns`].

use std::collections::{HashMap, HashSet};

pub use crate::columns::{Column, Element};
use crate::columns::{LinkCounts, Many};
use crate::config::Thresholds;
use crate::crawl_analysis::Step;
use crate::crosspage::{self, PageFlags, SitemapInfo};
use crate::extraction::Item;
use crate::page::{ContentKind, Indexability, LinkKind, LinkOrigin, LinkRecord, PageRecord};
use crate::pagespeed::{Audit, Metric};
use crate::snippets::SnippetKind;
use crate::spelling::ErrorKind;
use crate::structured::Severity;
use crate::{codes, pixels, urls};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TabId {
    Dashboard,
    Internal,
    External,
    Security,
    ResponseCodes,
    Url,
    PageTitles,
    MetaDescription,
    MetaKeywords,
    H1,
    H2,
    Content,
    Images,
    Canonicals,
    Pagination,
    Directives,
    Hreflang,
    JavaScript,
    Links,
    Amp,
    StructuredData,
    Social,
    Sitemaps,
    PageSpeed,
    Mobile,
    Accessibility,
    CustomSearch,
    CustomExtraction,
    CustomJavaScript,
    Analytics,
    SearchConsole,
    Validation,
    LinkMetrics,
    Ai,
    /// What changed on the pages of two crawls. Only a comparison has it, so it isn't one of [`TabId::ALL`].
    ChangeDetection,
}

impl TabId {
    /// Whether a crawl with these settings fills the tab. Focus mode shows only these.
    pub fn in_use(self, c: &crate::CrawlConfig) -> bool {
        match self {
            TabId::Dashboard => true,
            TabId::PageTitles => c.extracts(Item::PageTitle),
            TabId::MetaDescription => c.extracts(Item::MetaDescription),
            TabId::MetaKeywords => c.extracts(Item::MetaKeywords),
            TabId::H1 => c.extracts(Item::H1),
            TabId::H2 => c.extracts(Item::H2),
            TabId::Social => c.extracts(Item::SocialTags),
            TabId::Directives => c.extracts(Item::MetaRobots) || c.extracts(Item::XRobotsTag),
            TabId::Accessibility => c.extracts(Item::Accessibility),
            TabId::External => c.check_external,
            TabId::Images => c.store_images,
            TabId::Canonicals => c.store_canonicals,
            TabId::Pagination => c.store_pagination,
            TabId::Hreflang => c.store_hreflang,
            TabId::JavaScript => c.render.mode == crate::Rendering::JavaScript,
            TabId::StructuredData => c.structured.on(),
            TabId::Sitemaps => c.crawl_sitemaps,
            TabId::Analytics => c.analytics.enabled,
            TabId::SearchConsole => c.search_console.enabled,
            TabId::LinkMetrics => c.majestic.enabled || c.ahrefs.enabled || c.moz.enabled,
            TabId::PageSpeed => c.pagespeed.enabled,
            TabId::Ai => !c.ai.prompts.is_empty(),
            TabId::CustomSearch => !c.custom_searches.is_empty(),
            TabId::CustomExtraction => !c.extractors.is_empty(),
            TabId::CustomJavaScript => !c.snippets.is_empty(),
            TabId::Validation => c.html_validation,
            _ => self.supported(),
        }
    }

    /// Every tab of a crawl, in the order of the strip.
    pub const ALL: [TabId; 34] = [
        TabId::Dashboard,
        TabId::Internal,
        TabId::External,
        TabId::Security,
        TabId::ResponseCodes,
        TabId::Url,
        TabId::PageTitles,
        TabId::MetaDescription,
        TabId::MetaKeywords,
        TabId::H1,
        TabId::H2,
        TabId::Content,
        TabId::Images,
        TabId::Canonicals,
        TabId::Pagination,
        TabId::Directives,
        TabId::Hreflang,
        TabId::JavaScript,
        TabId::Links,
        TabId::Amp,
        TabId::StructuredData,
        TabId::Social,
        TabId::Sitemaps,
        TabId::PageSpeed,
        TabId::Mobile,
        TabId::Accessibility,
        TabId::CustomSearch,
        TabId::CustomExtraction,
        TabId::CustomJavaScript,
        TabId::Analytics,
        TabId::SearchConsole,
        TabId::Validation,
        TabId::LinkMetrics,
        TabId::Ai,
    ];

    pub fn title(self) -> &'static str {
        match self {
            TabId::Internal => "Internal",
            TabId::External => "External",
            TabId::Security => "Security",
            TabId::ResponseCodes => "Response Codes",
            TabId::Url => "URL",
            TabId::PageTitles => "Page Titles",
            TabId::MetaDescription => "Meta Description",
            TabId::MetaKeywords => "Meta Keywords",
            TabId::H1 => "H1",
            TabId::H2 => "H2",
            TabId::Content => "Content",
            TabId::Images => "Images",
            TabId::Canonicals => "Canonicals",
            TabId::Pagination => "Pagination",
            TabId::Directives => "Directives",
            TabId::Hreflang => "Hreflang",
            TabId::JavaScript => "JavaScript",
            TabId::Links => "Links",
            TabId::StructuredData => "Structured Data",
            TabId::Sitemaps => "Sitemaps",
            TabId::PageSpeed => "PageSpeed",
            TabId::Dashboard => "Dashboard",
            TabId::Amp => "AMP",
            TabId::Social => "Social",
            TabId::Mobile => "Mobile",
            TabId::Accessibility => "Accessibility",
            TabId::CustomSearch => "Custom Search",
            TabId::CustomExtraction => "Custom Extraction",
            TabId::CustomJavaScript => "Custom JavaScript",
            TabId::Analytics => "Analytics",
            TabId::SearchConsole => "Search Console",
            TabId::Validation => "Validation",
            TabId::LinkMetrics => "Link Metrics",
            TabId::Ai => "AI",
            TabId::ChangeDetection => "Change Detection",
        }
    }

    /// Stable id for commands (`view.tab.page_titles`).
    pub fn id(self) -> &'static str {
        match self {
            TabId::Internal => "internal",
            TabId::External => "external",
            TabId::Security => "security",
            TabId::ResponseCodes => "response_codes",
            TabId::Url => "url",
            TabId::PageTitles => "page_titles",
            TabId::MetaDescription => "meta_description",
            TabId::MetaKeywords => "meta_keywords",
            TabId::H1 => "h1",
            TabId::H2 => "h2",
            TabId::Content => "content",
            TabId::Images => "images",
            TabId::Canonicals => "canonicals",
            TabId::Pagination => "pagination",
            TabId::Directives => "directives",
            TabId::Hreflang => "hreflang",
            TabId::JavaScript => "javascript",
            TabId::Links => "links",
            TabId::StructuredData => "structured_data",
            TabId::Sitemaps => "sitemaps",
            TabId::PageSpeed => "pagespeed",
            TabId::Dashboard => "dashboard",
            TabId::Amp => "amp",
            TabId::Social => "social",
            TabId::Mobile => "mobile",
            TabId::Accessibility => "accessibility",
            TabId::CustomSearch => "custom_search",
            TabId::CustomExtraction => "custom_extraction",
            TabId::CustomJavaScript => "custom_javascript",
            TabId::Analytics => "analytics",
            TabId::SearchConsole => "search_console",
            TabId::Validation => "validation",
            TabId::LinkMetrics => "link_metrics",
            TabId::Ai => "ai",
            TabId::ChangeDetection => "change_detection",
        }
    }

    pub fn from_id(id: &str) -> Option<TabId> {
        TabId::ALL.into_iter().find(|t| t.id() == id)
    }

    /// Tabs this version doesn't analyse yet: they say so instead of showing an empty table.
    pub fn supported(self) -> bool {
        !matches!(self, TabId::Dashboard)
    }

    pub fn filters(self) -> Vec<FilterId> {
        use FilterId as F;
        let kinds = vec![F::All, F::Html, F::JavaScript, F::Css, F::Images, F::Media, F::Fonts, F::Xml, F::Pdf, F::Plugins, F::Other, F::Unknown];
        match self {
            TabId::Internal | TabId::External => kinds,
            TabId::Security => vec![
                F::All,
                F::HttpUrls,
                F::HttpsUrls,
                F::MixedContent,
                F::FormUrlInsecure,
                F::FormOnHttpUrl,
                F::UnsafeCrossOrigin,
                F::MissingHsts,
                F::BadContentType,
                F::MissingContentTypeOptions,
                F::MissingFrameOptions,
                F::ProtocolRelative,
                F::MissingCsp,
                F::MissingReferrerPolicy,
            ],
            TabId::ResponseCodes => {
                // The original's order.
                use Resp as R;
                let mut v = vec![
                    F::All,
                    F::BlockedByRobots,
                    F::Response(None, R::BlockedResource),
                    F::NoResponse,
                    F::Success,
                    F::Redirection,
                    F::Response(None, R::ScriptRedirect),
                    F::Response(None, R::MetaRefresh),
                    F::Response(None, R::HttpRefresh),
                    F::ClientError,
                    F::ServerError,
                    F::Response(None, R::AllErrors),
                ];
                for side in [Side::Internal, Side::External] {
                    for k in
                        [R::All, R::Blocked, R::BlockedResource, R::NoResponse, R::Success, R::Redirection, R::ScriptRedirect, R::MetaRefresh, R::HttpRefresh]
                    {
                        v.push(F::Response(Some(side), k));
                    }
                    if side == Side::Internal {
                        v.extend([F::Response(Some(side), R::RedirectChain), F::Response(Some(side), R::RedirectLoop)]);
                    }
                    for k in [R::ClientError, R::ServerError, R::AllErrors] {
                        v.push(F::Response(Some(side), k));
                    }
                }
                v
            }
            TabId::Url => vec![
                F::All,
                F::NonAscii,
                F::Underscores,
                F::Uppercase,
                F::Parameters,
                F::UrlOverChars,
                F::MultipleSlashes,
                F::RepetitivePath,
                F::ContainsSpace,
                F::InternalSearch,
                F::GaTracking,
                F::BrokenBookmark,
            ],
            TabId::PageTitles => {
                vec![F::All, F::Missing, F::Duplicate, F::OverChars, F::BelowChars, F::OverPixels, F::BelowPixels, F::SameAsH1, F::Multiple, F::OutsideHead]
            }
            TabId::MetaDescription => {
                vec![F::All, F::Missing, F::Duplicate, F::OverChars, F::BelowChars, F::OverPixels, F::BelowPixels, F::Multiple, F::OutsideHead]
            }
            TabId::MetaKeywords => vec![F::All, F::Missing, F::Duplicate, F::Multiple],
            TabId::H1 => vec![F::All, F::Missing, F::Duplicate, F::OverChars, F::Multiple, F::AltTextInH1, F::NonSequential],
            TabId::H2 => vec![F::All, F::Missing, F::Duplicate, F::OverChars, F::Multiple, F::NonSequential],
            TabId::Content => {
                vec![
                    F::All,
                    F::NearDuplicates,
                    F::SemanticallySimilar,
                    F::LowRelevance,
                    F::ExactDuplicates,
                    F::LowContentPages,
                    F::ReadabilityDifficult,
                    F::ReadabilityVeryDifficult,
                    F::LoremIpsum,
                    F::Soft404,
                    F::LanguageErrors(ErrorKind::Spelling),
                    F::LanguageErrors(ErrorKind::Grammar),
                ]
            }
            TabId::Images => {
                vec![
                    F::All,
                    F::ImageOverKb,
                    F::MissingAltText,
                    F::MissingAltAttribute,
                    F::AltOverChars,
                    F::BackgroundImages,
                    F::WrongSizeImages,
                    F::MissingSizeAttributes,
                    F::MissingImageTitle,
                ]
            }
            TabId::Canonicals => vec![
                F::All,
                F::ContainsCanonical,
                F::SelfReferencing,
                F::Canonicalised,
                F::Missing,
                F::Multiple,
                F::NonIndexableCanonical,
                F::MultipleConflicting,
                F::CanonicalRelative,
                F::UnlinkedCanonical,
                F::InvalidAttribute,
                F::ContainsFragment,
                F::OutsideHead,
            ],
            TabId::Directives => vec![
                F::All,
                F::Index,
                F::Noindex,
                F::Follow,
                F::Nofollow,
                F::NoneDirective,
                F::NoArchive,
                F::NoSnippet,
                F::MaxSnippet,
                F::MaxImagePreview,
                F::MaxVideoPreview,
                F::NoOdp,
                F::NoYdir,
                F::NoImageIndex,
                F::NoTranslate,
                F::UnavailableAfter,
                F::Refresh,
                F::OutsideHead,
            ],
            TabId::Social => vec![
                F::All,
                F::MissingOg,
                F::IncompleteOg,
                F::DuplicateOgTitle,
                F::DuplicateOgDescription,
                F::MultipleOg,
                F::NonCanonicalOgUrl,
                F::NonOkOgImage,
                F::InvalidOgImage,
                F::RelativeOgImage,
                F::OgImageOver5Mb,
                F::OgImageWrongSize,
                F::OgOutsideHead,
                F::MissingX,
                F::IncompleteX,
                F::DuplicateXTitle,
                F::DuplicateXDescription,
                F::MultipleX,
                F::XUsingProperty,
                F::NonOkXImage,
                F::InvalidXImage,
                F::RelativeXImage,
                F::XImageOver5Mb,
                F::XImageWrongSize,
                F::XOutsideHead,
            ],
            TabId::Validation => vec![
                F::All,
                F::InvalidInHead,
                F::HeadNotFirst,
                F::MissingHeadTag,
                F::MultipleHeads,
                F::MissingBodyTag,
                F::MultipleBodies,
                F::DocumentOver15Mb,
                F::ResourceOver15Mb,
                F::BodyBeforeHtml,
                F::HighCarbon,
            ],
            TabId::Mobile => vec![F::All, F::ViewportNotSet, F::TargetSize, F::ContentNotSized, F::IllegibleFont, F::UnsupportedPlugins, F::MobileAltLink],
            TabId::JavaScript => vec![
                F::All,
                F::OldAjaxUrls,
                F::OldAjaxMeta,
                F::TitleJsOnly,
                F::TitleJsUpdated,
                F::H1JsOnly,
                F::H1JsUpdated,
                F::MetaJsOnly,
                F::MetaJsUpdated,
                F::CanonicalJsOnly,
                F::CanonicalMismatch,
                F::NoindexOnlyHtml,
                F::NofollowOnlyHtml,
                F::ContainsJsLinks,
                F::ContainsJsContent,
                F::BlockedResources,
                F::JsErrors,
                F::JsWarnings,
                F::ChromeIssues,
            ],
            TabId::Analytics => vec![F::All, F::Visited, F::HighBounceRate, F::NoAnalytics, F::NonIndexableVisited, F::OrphanUrls],
            TabId::SearchConsole => vec![
                F::All,
                F::Clicked,
                F::NoSearchData,
                F::NonIndexableSearched,
                F::OrphanUrls,
                F::NotOnGoogle,
                F::IndexableNotOnGoogle,
                F::OnGoogleWithIssues,
                F::OtherCanonicalChosen,
                F::BadOnMobile,
                F::InvalidAmp,
                F::InvalidRichResult,
            ],
            TabId::PageSpeed => std::iter::once(F::All).chain(Audit::ALL.into_iter().map(F::PageSpeed)).collect(),
            TabId::Accessibility => {
                let mut v = vec![F::All];
                v.extend(crate::a11y::Level::ALL.into_iter().map(F::A11yLevel));
                v.extend((0..crate::a11y::RULES.len() as u16).map(F::A11yRule));
                v
            }
            TabId::Amp => vec![
                F::All,
                F::AmpNonOk,
                F::AmpMissingReturn,
                F::AmpMissingCanonicalToNonAmp,
                F::AmpNonIndexableCanonical,
                F::AmpIndexable,
                F::AmpNonIndexable,
                F::AmpMissingHtmlTag,
                F::AmpDoctype,
                F::MissingHeadTag,
                F::MissingBodyTag,
                F::AmpMissingCanonical,
                F::AmpCharset,
                F::AmpViewport,
                F::AmpScript,
                F::AmpBoilerplate,
                F::AmpDisallowed,
            ],
            TabId::Pagination => vec![
                F::All,
                F::ContainsPagination,
                F::FirstPage,
                F::PaginatedTwoPlus,
                F::PaginationNotInAnchor,
                F::NonOkPagination,
                F::UnlinkedPagination,
                F::NonIndexable,
                F::MultiplePagination,
                F::PaginationLoop,
                F::SequenceError,
            ],
            TabId::Hreflang => vec![
                F::All,
                F::ContainsHreflang,
                F::NonOkHreflang,
                F::UnlinkedHreflang,
                F::MissingReturnLinks,
                F::InconsistentReturnLinks,
                F::NonCanonicalReturnLinks,
                F::NoindexReturnLinks,
                F::IncorrectCodes,
                F::MultipleEntries,
                F::MissingSelfReference,
                F::SelfReferenceOnly,
                F::HtmlLangMismatch,
                F::NotUsingCanonical,
                F::MissingXDefault,
                F::Missing,
                F::HreflangOutsideHead,
            ],
            TabId::Links => vec![
                F::All,
                F::NoInternalOutlinks,
                F::InternalNofollowOutlinks,
                F::NoAnchorTextOutlinks,
                F::NonDescriptiveAnchors,
                F::HighExternalOutlinks,
                F::HighInternalOutlinks,
                F::FollowNofollowInlinks,
                F::NofollowInlinksOnly,
                F::HighCrawlDepth,
                F::LocalhostOutlinks,
                F::NonIndexableInlinksOnly,
                F::UncrawlableOutlinks,
                F::EmptyAnchorTags,
            ],
            TabId::StructuredData => vec![
                F::All,
                F::ContainsStructuredData,
                F::Missing,
                F::ValidationErrors,
                F::ValidationWarnings,
                F::RichResultErrors,
                F::RichResultWarnings,
                F::ParseErrors,
                F::MicrodataUrls,
                F::JsonLdUrls,
                F::RdfaUrls,
                F::RichResultFeatures,
            ],
            TabId::ChangeDetection => std::iter::once(F::All).chain(crate::changes::Check::ALL.map(F::Changed)).collect(),
            TabId::Sitemaps => vec![
                F::All,
                F::InSitemap,
                F::NotInSitemap,
                F::OrphanUrls,
                F::NonIndexableInSitemap,
                F::InMultipleSitemaps,
                F::SitemapOver50k,
                F::SitemapOver50Mb,
            ],
            _ => vec![F::All],
        }
    }

    /// Whether a record belongs in this tab at all (before the filter).
    pub fn includes(self, r: &PageRecord) -> bool {
        let crawled_html = r.internal && r.is_html() && r.status_code > 0;
        match self {
            TabId::Internal => r.internal,
            TabId::External => !r.internal,
            TabId::Security | TabId::Url => r.internal,
            TabId::ResponseCodes => true,
            TabId::Images => r.kind == ContentKind::Image,
            TabId::PageTitles
            | TabId::MetaDescription
            | TabId::MetaKeywords
            | TabId::H1
            | TabId::H2
            | TabId::Pagination
            | TabId::Hreflang
            | TabId::Links
            | TabId::Social
            | TabId::StructuredData => crawled_html && r.status_code < 300,
            // A PDF has text to search and check, and names its canonical in the `Link` header.
            TabId::Content | TabId::CustomSearch | TabId::Canonicals => {
                r.internal && (r.is_html() || r.kind == ContentKind::Pdf) && (200..300).contains(&r.status_code)
            }
            TabId::Amp => r.internal && r.status_code > 0,
            // Any type of file: an X-Robots-Tag, a snippet or a prompt can be about an image or a PDF.
            TabId::Validation | TabId::Directives | TabId::CustomJavaScript | TabId::Ai => r.internal && (200..300).contains(&r.status_code),
            TabId::Mobile | TabId::Accessibility | TabId::JavaScript | TabId::CustomExtraction => crawled_html && (200..300).contains(&r.status_code),
            TabId::Analytics => crawled_html,
            TabId::SearchConsole | TabId::LinkMetrics => {
                r.internal && (r.blocked_by_robots || r.is_unrequested() || ((r.is_html() || r.kind == ContentKind::Pdf) && r.status_code > 0))
            }
            TabId::PageSpeed => r.pagespeed.is_some(),
            TabId::Sitemaps => r.internal && ((r.is_html() && r.status_code > 0) || r.sitemap_entries.is_some()),
            _ => false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FilterId {
    All,
    Html,
    JavaScript,
    Css,
    Images,
    Media,
    Fonts,
    Xml,
    Pdf,
    Plugins,
    Other,
    Unknown,
    HttpUrls,
    HttpsUrls,
    MixedContent,
    FormUrlInsecure,
    FormOnHttpUrl,
    MissingHsts,
    MissingContentTypeOptions,
    MissingFrameOptions,
    MissingCsp,
    MissingReferrerPolicy,
    BlockedByRobots,
    NoResponse,
    Success,
    Redirection,
    ClientError,
    ServerError,
    NonAscii,
    Underscores,
    Uppercase,
    MultipleSlashes,
    Parameters,
    UrlOverChars,
    Missing,
    Duplicate,
    OverChars,
    BelowChars,
    OverPixels,
    BelowPixels,
    SameAsH1,
    Multiple,
    ExactDuplicates,
    LowContentPages,
    ImageOverKb,
    MissingAltText,
    MissingAltAttribute,
    AltOverChars,
    MissingSizeAttributes,
    ContainsCanonical,
    SelfReferencing,
    Canonicalised,
    Index,
    Noindex,
    Follow,
    Nofollow,
    NoneDirective,
    NoArchive,
    NoSnippet,
    Refresh,
    ContainsPagination,
    FirstPage,
    PaginatedTwoPlus,
    PaginationNotInAnchor,
    NonOkPagination,
    UnlinkedPagination,
    NonIndexable,
    MultiplePagination,
    PaginationLoop,
    SequenceError,
    ContainsHreflang,
    NonOkHreflang,
    UnlinkedHreflang,
    MissingReturnLinks,
    InconsistentReturnLinks,
    NonCanonicalReturnLinks,
    NoindexReturnLinks,
    IncorrectCodes,
    MultipleEntries,
    MissingSelfReference,
    SelfReferenceOnly,
    HtmlLangMismatch,
    NotUsingCanonical,
    MissingXDefault,
    HreflangOutsideHead,
    NoInternalOutlinks,
    InternalNofollowOutlinks,
    NoAnchorTextOutlinks,
    NonDescriptiveAnchors,
    HighExternalOutlinks,
    HighInternalOutlinks,
    FollowNofollowInlinks,
    NofollowInlinksOnly,
    HighCrawlDepth,
    LocalhostOutlinks,
    NonIndexableInlinksOnly,
    UncrawlableOutlinks,
    EmptyAnchorTags,
    ContainsStructuredData,
    ValidationErrors,
    ValidationWarnings,
    RichResultErrors,
    RichResultWarnings,
    /// Some item asks for a rich result feature, eligible or not.
    RichResultFeatures,
    ParseErrors,
    MicrodataUrls,
    JsonLdUrls,
    RdfaUrls,
    InSitemap,
    NotInSitemap,
    OrphanUrls,
    NonIndexableInSitemap,
    /// What Google Analytics says of a page.
    Visited,
    HighBounceRate,
    NoAnalytics,
    NonIndexableVisited,
    /// What Search Console says of a page.
    Clicked,
    NoSearchData,
    NonIndexableSearched,
    /// What URL Inspection says of it.
    NotOnGoogle,
    IndexableNotOnGoogle,
    OnGoogleWithIssues,
    OtherCanonicalChosen,
    BadOnMobile,
    InvalidAmp,
    InvalidRichResult,
    InMultipleSitemaps,
    SitemapOver50k,
    SitemapOver50Mb,
    UnsafeCrossOrigin,
    BadContentType,
    ProtocolRelative,
    /// A Response Codes filter for internal or external URLs only (or, with `None`, the checks
    /// that have no older filter of their own).
    Response(Option<Side>, Resp),
    RepetitivePath,
    ContainsSpace,
    InternalSearch,
    GaTracking,
    OutsideHead,
    AltTextInH1,
    NonSequential,
    MissingImageTitle,
    BackgroundImages,
    WrongSizeImages,
    NonIndexableCanonical,
    MultipleConflicting,
    CanonicalRelative,
    UnlinkedCanonical,
    InvalidAttribute,
    ContainsFragment,
    MaxSnippet,
    MaxImagePreview,
    MaxVideoPreview,
    NoOdp,
    NoYdir,
    NoImageIndex,
    NoTranslate,
    UnavailableAfter,
    LoremIpsum,
    /// Pages with spelling or with grammar errors.
    LanguageErrors(ErrorKind),
    ReadabilityDifficult,
    ReadabilityVeryDifficult,
    Soft404,
    MissingOg,
    IncompleteOg,
    DuplicateOgTitle,
    DuplicateOgDescription,
    MultipleOg,
    NonCanonicalOgUrl,
    RelativeOgImage,
    OgOutsideHead,
    MissingX,
    IncompleteX,
    DuplicateXTitle,
    DuplicateXDescription,
    MultipleX,
    XUsingProperty,
    RelativeXImage,
    XOutsideHead,
    BrokenBookmark,
    NonOkOgImage,
    InvalidOgImage,
    OgImageOver5Mb,
    OgImageWrongSize,
    NonOkXImage,
    InvalidXImage,
    XImageOver5Mb,
    XImageWrongSize,
    NearDuplicates,
    SemanticallySimilar,
    LowRelevance,
    AmpNonOk,
    AmpMissingReturn,
    AmpMissingCanonicalToNonAmp,
    AmpNonIndexableCanonical,
    AmpIndexable,
    AmpNonIndexable,
    AmpMissingHtmlTag,
    AmpDoctype,
    MissingHeadTag,
    MissingBodyTag,
    AmpMissingCanonical,
    AmpCharset,
    AmpViewport,
    AmpScript,
    AmpBoilerplate,
    AmpDisallowed,
    InvalidInHead,
    HeadNotFirst,
    MultipleHeads,
    MultipleBodies,
    DocumentOver15Mb,
    ResourceOver15Mb,
    BodyBeforeHtml,
    HighCarbon,
    ViewportNotSet,
    UnsupportedPlugins,
    MobileAltLink,
    A11yLevel(crate::a11y::Level),
    /// An accessibility rule, by index into [`crate::a11y::RULES`].
    A11yRule(u16),
    /// Pages that fail a PageSpeed audit.
    PageSpeed(Audit),
    TargetSize,
    ContentNotSized,
    IllegibleFont,
    OldAjaxUrls,
    OldAjaxMeta,
    TitleJsOnly,
    TitleJsUpdated,
    H1JsOnly,
    H1JsUpdated,
    MetaJsOnly,
    MetaJsUpdated,
    CanonicalJsOnly,
    CanonicalMismatch,
    NoindexOnlyHtml,
    NofollowOnlyHtml,
    ContainsJsLinks,
    ContainsJsContent,
    BlockedResources,
    JsErrors,
    JsWarnings,
    ChromeIssues,
    /// A configured custom search, by position.
    CustomSearch(u8),
    /// A configured extractor, by position.
    Extractor(u8),
    /// A configured Custom JavaScript extraction, by position among them.
    Snippet(u8),
    /// The pages that changed in something between two crawls.
    Changed(crate::changes::Check),
}

/// Which side of the site a Response Codes filter looks at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Side {
    Internal,
    External,
}

/// The response checks the Response Codes filters repeat for internal and external URLs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Resp {
    All,
    Blocked,
    BlockedResource,
    NoResponse,
    Success,
    Redirection,
    MetaRefresh,
    HttpRefresh,
    ScriptRedirect,
    RedirectChain,
    RedirectLoop,
    ClientError,
    ServerError,
    AllErrors,
}

impl Resp {
    fn label(self) -> &'static str {
        match self {
            Resp::All => "All",
            Resp::Blocked => "Blocked by Robots.txt",
            Resp::BlockedResource => "Blocked Resource",
            Resp::NoResponse => "No Response",
            Resp::Success => "Success (2xx)",
            Resp::Redirection => "Redirection (3xx)",
            Resp::MetaRefresh => "Redirection (Meta Refresh)",
            Resp::HttpRefresh => "Redirection (HTTP Refresh)",
            Resp::ScriptRedirect => "Redirection (JavaScript)",
            Resp::RedirectChain => "Redirect Chain",
            Resp::RedirectLoop => "Redirect Loop",
            Resp::ClientError => "Client Error (4xx)",
            Resp::ServerError => "Server Error (5xx)",
            Resp::AllErrors => "All Error (4xx 5xx & No Response)",
        }
    }
}

impl Side {
    pub fn label(self) -> &'static str {
        match self {
            Side::Internal => "Internal",
            Side::External => "External",
        }
    }
}

impl FilterId {
    /// For a Response Codes filter: the side it looks at (`None`: internal and external) and its
    /// check. `None` for other tabs' filters.
    pub fn response_parts(self) -> Option<(Option<Side>, Resp)> {
        use FilterId as F;
        Some(match self {
            F::All => (None, Resp::All),
            F::BlockedByRobots => (None, Resp::Blocked),
            F::NoResponse => (None, Resp::NoResponse),
            F::Success => (None, Resp::Success),
            F::Redirection => (None, Resp::Redirection),
            F::ClientError => (None, Resp::ClientError),
            F::ServerError => (None, Resp::ServerError),
            F::Response(side, k) => (side, k),
            _ => return None,
        })
    }

    /// The Response Codes filter for `side` and check `k`: [`FilterId::response_parts`] backwards.
    pub fn response(side: Option<Side>, k: Resp) -> FilterId {
        use FilterId as F;
        match (side, k) {
            (None, Resp::All) => F::All,
            (None, Resp::Blocked) => F::BlockedByRobots,
            (None, Resp::NoResponse) => F::NoResponse,
            (None, Resp::Success) => F::Success,
            (None, Resp::Redirection) => F::Redirection,
            (None, Resp::ClientError) => F::ClientError,
            (None, Resp::ServerError) => F::ServerError,
            (s, k) => F::Response(s, k),
        }
    }
}

impl FilterId {
    /// The label shown in the filter list, with the tab's threshold filled in.
    pub fn label(self, tab: TabId, t: &Thresholds) -> String {
        use FilterId as F;
        match self {
            F::All => "All".into(),
            F::Changed(check) => check.label().into(),
            F::Html => "HTML".into(),
            F::JavaScript => "JavaScript".into(),
            F::Css => "CSS".into(),
            F::Images => "Images".into(),
            F::Media => "Media".into(),
            F::Fonts => "Fonts".into(),
            F::Xml => "XML".into(),
            F::Pdf => "PDF".into(),
            F::Plugins => "Plugins".into(),
            F::Other => "Other".into(),
            F::Unknown => "Unknown".into(),
            F::HttpUrls => "HTTP URLs".into(),
            F::HttpsUrls => "HTTPS URLs".into(),
            F::MixedContent => "Mixed Content".into(),
            F::FormUrlInsecure => "Form URL Insecure".into(),
            F::FormOnHttpUrl => "Form on HTTP URL".into(),
            F::MissingHsts => "Missing HSTS Header".into(),
            F::MissingContentTypeOptions => "Missing X-Content-Type-Options Header".into(),
            F::MissingFrameOptions => "Missing X-Frame-Options Header".into(),
            F::MissingCsp => "Missing Content-Security-Policy Header".into(),
            F::MissingReferrerPolicy => "Missing Secure Referrer-Policy Header".into(),
            F::BlockedByRobots => "Blocked by Robots.txt".into(),
            F::NoResponse => "No Response".into(),
            F::Success => "Success (2xx)".into(),
            F::Redirection => "Redirection (3xx)".into(),
            F::ClientError => "Client Error (4xx)".into(),
            F::ServerError => "Server Error (5xx)".into(),
            F::NonAscii => "Non ASCII Characters".into(),
            F::Underscores => "Underscores".into(),
            F::Uppercase => "Uppercase".into(),
            F::MultipleSlashes => "Multiple Slashes".into(),
            F::Parameters => "Parameters".into(),
            F::UrlOverChars => format!("Over {} Characters", t.url_over_chars),
            F::Missing => "Missing".into(),
            F::Duplicate => "Duplicate".into(),
            F::OverChars => format!("Over {} Characters", over_chars(tab, t)),
            F::BelowChars => format!("Below {} Characters", if tab == TabId::PageTitles { t.title_below_chars } else { t.meta_below_chars }),
            F::OverPixels => format!("Over {} Pixels", if tab == TabId::PageTitles { t.title_over_px } else { t.meta_over_px }),
            F::BelowPixels => format!("Below {} Pixels", if tab == TabId::PageTitles { t.title_below_px } else { t.meta_below_px }),
            F::SameAsH1 => "Same as H1".into(),
            F::Multiple => "Multiple".into(),
            F::ExactDuplicates => "Exact Duplicates".into(),
            F::LowContentPages => "Low Content Pages".into(),
            F::ImageOverKb => format!("Over {} kB", t.image_over_kb),
            F::MissingAltText => "Missing Alt Text".into(),
            F::MissingAltAttribute => "Missing Alt Attribute".into(),
            F::AltOverChars => format!("Alt Text Over {} Characters", t.alt_over_chars),
            F::MissingSizeAttributes => "Missing Size Attributes".into(),
            F::ContainsCanonical => "Contains Canonical".into(),
            F::SelfReferencing => "Self Referencing".into(),
            F::Canonicalised => "Canonicalised".into(),
            F::Index => "Index".into(),
            F::Noindex => "Noindex".into(),
            F::Follow => "Follow".into(),
            F::Nofollow => "Nofollow".into(),
            F::NoneDirective => "None".into(),
            F::NoArchive => "NoArchive".into(),
            F::NoSnippet => "NoSnippet".into(),
            F::Refresh => "Refresh".into(),
            F::ContainsPagination => "Contains Pagination".into(),
            F::FirstPage => "First Page".into(),
            F::PaginatedTwoPlus => "Paginated 2+ Pages".into(),
            F::PaginationNotInAnchor => "Pagination URL Not in Anchor Tag".into(),
            F::NonOkPagination => "Non-200 Pagination URLs".into(),
            F::UnlinkedPagination => "Unlinked Pagination URLs".into(),
            F::NonIndexable => "Non-Indexable".into(),
            F::MultiplePagination => "Multiple Pagination URLs".into(),
            F::PaginationLoop => "Pagination Loop".into(),
            F::SequenceError => "Sequence Error".into(),
            F::ContainsHreflang => "Contains hreflang".into(),
            F::NonOkHreflang => "Non-200 hreflang URLs".into(),
            F::UnlinkedHreflang => "Unlinked hreflang URLs".into(),
            F::MissingReturnLinks => "Missing Return Links".into(),
            F::InconsistentReturnLinks => "Inconsistent Language & Region Return Links".into(),
            F::NonCanonicalReturnLinks => "Non-Canonical Return Links".into(),
            F::NoindexReturnLinks => "Noindex Return Links".into(),
            F::IncorrectCodes => "Incorrect Language & Region Codes".into(),
            F::MultipleEntries => "Multiple Entries".into(),
            F::MissingSelfReference => "Missing Self Reference".into(),
            F::SelfReferenceOnly => "Self Reference Only".into(),
            F::HtmlLangMismatch => "Mismatch with HTML Lang Attribute".into(),
            F::NotUsingCanonical => "Not Using Canonical".into(),
            F::MissingXDefault => "Missing X-Default".into(),
            F::HreflangOutsideHead => "Outside <head>".into(),
            F::NoInternalOutlinks => "Pages Without Internal Outlinks".into(),
            F::InternalNofollowOutlinks => "Internal Nofollow Outlinks".into(),
            F::NoAnchorTextOutlinks => "Internal Outlinks With No Anchor Text".into(),
            F::NonDescriptiveAnchors => "Non-Descriptive Anchor Text In Internal Outlinks".into(),
            F::HighExternalOutlinks => "Pages With High External Outlinks".into(),
            F::HighInternalOutlinks => "Pages With High Internal Outlinks".into(),
            F::FollowNofollowInlinks => "Follow & Nofollow Internal Inlinks To Page".into(),
            F::NofollowInlinksOnly => "Internal Nofollow Inlinks Only".into(),
            F::HighCrawlDepth => "Pages With High Crawl Depth".into(),
            F::LocalhostOutlinks => "Outlinks To Localhost".into(),
            F::NonIndexableInlinksOnly => "Non-Indexable Page Inlinks Only".into(),
            F::UncrawlableOutlinks => "Pages With Uncrawlable Internal Outlinks".into(),
            F::EmptyAnchorTags => "Pages With Empty Anchor Tags".into(),
            F::ContainsStructuredData => "Contains Structured Data".into(),
            F::ValidationErrors => "Validation Errors".into(),
            F::ValidationWarnings => "Validation Warnings".into(),
            F::RichResultErrors => "Rich Result Validation Errors".into(),
            F::RichResultWarnings => "Rich Result Validation Warnings".into(),
            F::RichResultFeatures => "Rich Result Feature Detected".into(),
            F::ParseErrors => "Parse Errors".into(),
            F::MicrodataUrls => "Microdata URLs".into(),
            F::JsonLdUrls => "JSON-LD URLs".into(),
            F::RdfaUrls => "RDFa URLs".into(),
            F::InSitemap => "URLs in Sitemap".into(),
            F::NotInSitemap => "URLs not in Sitemap".into(),
            F::OrphanUrls => "Orphan URLs".into(),
            F::Visited => "Sessions Above 0".into(),
            F::HighBounceRate => "Bounce Rate Above 70%".into(),
            F::NoAnalytics => "No GA Data".into(),
            F::NonIndexableVisited => "Non-Indexable with GA Data".into(),
            F::Clicked => "Clicks Above 0".into(),
            F::NoSearchData => "No Search Analytics Data".into(),
            F::NonIndexableSearched => "Non-Indexable with Search Analytics Data".into(),
            F::NotOnGoogle => "URL is Not on Google".into(),
            F::IndexableNotOnGoogle => "Indexable URL Not Indexed".into(),
            F::OnGoogleWithIssues => "URL is on Google But Has Issues".into(),
            F::OtherCanonicalChosen => "User-Declared Canonical Not Selected".into(),
            F::BadOnMobile => "Page is Not Mobile Friendly".into(),
            F::InvalidAmp => "AMP URL Invalid".into(),
            F::InvalidRichResult => "Rich Result Invalid".into(),
            F::NonIndexableInSitemap => "Non-Indexable URLs in Sitemap".into(),
            F::InMultipleSitemaps => "URLs in Multiple Sitemaps".into(),
            F::SitemapOver50k => "XML Sitemap with over 50k URLs".into(),
            F::SitemapOver50Mb => "XML Sitemap over 50MB".into(),
            F::UnsafeCrossOrigin => "Unsafe Cross-Origin Links".into(),
            F::BadContentType => "Bad Content Type".into(),
            F::ProtocolRelative => "Protocol-Relative Resource Links".into(),
            F::Response(None, k) => k.label().into(),
            F::Response(Some(Side::Internal), k) => format!("Internal {}", k.label()),
            F::Response(Some(Side::External), k) => format!("External {}", k.label()),
            F::RepetitivePath => "Repetitive Path".into(),
            F::ContainsSpace => "Contains Space".into(),
            F::InternalSearch => "Internal Search".into(),
            F::GaTracking => "GA Tracking Parameters".into(),
            F::OutsideHead => "Outside <head>".into(),
            F::AltTextInH1 => "Alt Text in H1".into(),
            F::NonSequential => "Non-Sequential".into(),
            F::MissingImageTitle => "Missing Image Title".into(),
            F::BackgroundImages => "Background Images".into(),
            F::WrongSizeImages => "Incorrectly Sized Images".into(),
            F::NonIndexableCanonical => "Non-Indexable Canonical".into(),
            F::MultipleConflicting => "Multiple Conflicting".into(),
            F::CanonicalRelative => "Canonical Is Relative".into(),
            F::UnlinkedCanonical => "Unlinked".into(),
            F::InvalidAttribute => "Invalid Attribute In Annotation".into(),
            F::ContainsFragment => "Contains Fragment URL".into(),
            F::MaxSnippet => "Max-Snippet".into(),
            F::MaxImagePreview => "Max-Image-Preview".into(),
            F::MaxVideoPreview => "Max-Video-Preview".into(),
            F::NoOdp => "NoODP".into(),
            F::NoYdir => "NoYDIR".into(),
            F::NoImageIndex => "NoImageIndex".into(),
            F::NoTranslate => "NoTranslate".into(),
            F::UnavailableAfter => "Unavailable_After".into(),
            F::LoremIpsum => "Lorem Ipsum Placeholder".into(),
            F::LanguageErrors(k) => k.errors().into(),
            F::ReadabilityDifficult => "Readability Difficult".into(),
            F::ReadabilityVeryDifficult => "Readability Very Difficult".into(),
            F::Soft404 => "Soft 404 Pages".into(),
            F::MissingOg => "Missing OG Tags".into(),
            F::IncompleteOg => "Incomplete OG Tags".into(),
            F::DuplicateOgTitle => "Duplicate OG Title".into(),
            F::DuplicateOgDescription => "Duplicate OG Description".into(),
            F::MultipleOg => "Multiple OG Tags".into(),
            F::NonCanonicalOgUrl => "Non-Canonical OG URL".into(),
            F::RelativeOgImage => "Relative OG Image URL".into(),
            F::OgOutsideHead => "OG Tags Outside <head>".into(),
            F::MissingX => "Missing X Cards".into(),
            F::IncompleteX => "Incomplete X Cards".into(),
            F::DuplicateXTitle => "Duplicate X Card Title".into(),
            F::DuplicateXDescription => "Duplicate X Card Description".into(),
            F::MultipleX => "Multiple X Cards".into(),
            F::XUsingProperty => "X Cards Using Property".into(),
            F::RelativeXImage => "Relative X Card Image URL".into(),
            F::XOutsideHead => "X Cards Outside <head>".into(),
            F::BrokenBookmark => "Broken Bookmark".into(),
            F::NonOkOgImage => "Non-200 OG Image URL".into(),
            F::InvalidOgImage => "Invalid OG Image".into(),
            F::OgImageOver5Mb => "OG Image Over 5MB".into(),
            F::OgImageWrongSize => "OG Image Incorrect Size or Ratio".into(),
            F::NonOkXImage => "Non-200 X Card Image URL".into(),
            F::InvalidXImage => "Invalid X Card Image".into(),
            F::XImageOver5Mb => "X Card Image Over 5MB".into(),
            F::XImageWrongSize => "X Card Image Incorrect Size or Ratio".into(),
            F::NearDuplicates => "Near Duplicates".into(),
            F::SemanticallySimilar => "Semantically Similar".into(),
            F::LowRelevance => "Low Relevance Content".into(),
            F::AmpNonOk => "Non-200 Response".into(),
            F::AmpMissingReturn => "Missing Non-AMP Return Link".into(),
            F::AmpMissingCanonicalToNonAmp => "Missing Canonical to Non-AMP".into(),
            F::AmpNonIndexableCanonical => "Non-Indexable Canonical".into(),
            F::AmpIndexable => "Indexable".into(),
            F::AmpNonIndexable => "Non-Indexable".into(),
            F::AmpMissingHtmlTag => "Missing <html amp> Tag".into(),
            F::AmpDoctype => "Missing/Invalid <!doctype html> Tag".into(),
            F::MissingHeadTag => "Missing <head> Tag".into(),
            F::MissingBodyTag => "Missing <body> Tag".into(),
            F::AmpMissingCanonical => "Missing Canonical".into(),
            F::AmpCharset => "Missing/Invalid <meta charset> Tag".into(),
            F::AmpViewport => "Missing/Invalid <meta viewport> Tag".into(),
            F::AmpScript => "Missing/Invalid AMP Script".into(),
            F::AmpBoilerplate => "Missing/Invalid AMP Boilerplate".into(),
            F::AmpDisallowed => "Contains Disallowed HTML".into(),
            F::InvalidInHead => "Invalid HTML Elements in <head>".into(),
            F::HeadNotFirst => "<head> Not First In <html> Element".into(),
            F::MultipleHeads => "Multiple <head> Tags".into(),
            F::MultipleBodies => "Multiple <body> Tags".into(),
            F::DocumentOver15Mb => format!("HTML Document Over {}MB", t.max_document_mb),
            F::ResourceOver15Mb => format!("Resource Over {}MB", t.max_resource_mb),
            F::BodyBeforeHtml => "<body> Element Preceding <html>".into(),
            F::HighCarbon => "High Carbon Rating".into(),
            F::ViewportNotSet => "Viewport Not Set".into(),
            F::UnsupportedPlugins => "Contains Unsupported Plugins".into(),
            F::MobileAltLink => "Mobile Alternate Link".into(),
            F::TargetSize => "Target Size".into(),
            F::ContentNotSized => "Content Not Sized Correctly".into(),
            F::IllegibleFont => "Illegible Font Size".into(),
            F::OldAjaxUrls => "Uses Old AJAX Crawling Scheme URLs".into(),
            F::OldAjaxMeta => "Uses Old AJAX Crawling Scheme Meta Fragment Tag".into(),
            F::TitleJsOnly => "Page Title Only in Rendered HTML".into(),
            F::TitleJsUpdated => "Page Title Updated by JavaScript".into(),
            F::H1JsOnly => "H1 Only in Rendered HTML".into(),
            F::H1JsUpdated => "H1 Updated by JavaScript".into(),
            F::MetaJsOnly => "Meta Description Only in Rendered HTML".into(),
            F::MetaJsUpdated => "Meta Description Updated by JavaScript".into(),
            F::CanonicalJsOnly => "Canonical Only in Rendered HTML".into(),
            F::CanonicalMismatch => "Canonical Mismatch".into(),
            F::NoindexOnlyHtml => "Noindex Only in Original HTML".into(),
            F::NofollowOnlyHtml => "Nofollow Only in Original HTML".into(),
            F::ContainsJsLinks => "Contains JavaScript Links".into(),
            F::ContainsJsContent => "Contains JavaScript Content".into(),
            F::BlockedResources => "Pages with Blocked Resources".into(),
            F::JsErrors => "Pages with JavaScript Errors".into(),
            F::JsWarnings => "Pages with JavaScript Warnings".into(),
            F::ChromeIssues => "Pages with Chrome Issues".into(),
            F::PageSpeed(a) => a.label().into(),
            F::A11yLevel(l) => format!("{} Violation", l.label()),
            F::A11yRule(i) => crate::a11y::RULES.get(usize::from(i)).map(|r| r.label).unwrap_or_default().into(),
            F::CustomSearch(i) => format!("Filter {}", u16::from(i) + 1),
            F::Extractor(i) => format!("Extractor {}", u16::from(i) + 1),
            F::Snippet(i) => format!("Snippet {}", u16::from(i) + 1),
        }
    }
}

fn over_chars(tab: TabId, t: &Thresholds) -> usize {
    match tab {
        TabId::PageTitles => t.title_over_chars,
        TabId::MetaDescription => t.meta_over_chars,
        TabId::H1 => t.h1_over_chars,
        _ => t.h2_over_chars,
    }
}

/// What the crawl knows across pages: duplicates, inlinks and image alt text.
#[derive(Clone, Debug, Default)]
pub struct Analysis {
    pub titles: HashMap<String, usize>,
    pub metas: HashMap<String, usize>,
    pub keywords: HashMap<String, usize>,
    pub h1s: HashMap<String, usize>,
    pub h2s: HashMap<String, usize>,
    pub hashes: HashMap<u64, usize>,
    /// Target URL → (all inlinks, unique linking pages).
    pub inlinks: HashMap<String, (u32, u32)>,
    pub images: HashMap<String, ImageInfo>,
    /// Cross-page facts per address (pagination, hreflang, links, sitemaps).
    pub flags: HashMap<String, PageFlags>,
    /// At least one XML sitemap was read.
    pub sitemaps_read: bool,
    pub og_titles: HashMap<String, usize>,
    pub og_descriptions: HashMap<String, usize>,
    pub x_titles: HashMap<String, usize>,
    pub x_descriptions: HashMap<String, usize>,
    /// Near duplicates per address: (how many other pages, closest similarity 0 to 1).
    pub near: HashMap<String, (u32, f32)>,
    /// What the pages' embeddings say about them, and whether that is still being worked out.
    pub semantic: std::sync::Arc<crate::embeddings::Semantic>,
    pub semantic_pending: bool,
    /// Link Score per address (see [`crate::link_score`]).
    pub link_scores: HashMap<String, u8>,
    /// The configured segments, and the positions of those each URL is in (see
    /// [`Analysis::with_segments`]).
    pub segments: Vec<crate::segments::Segment>,
    pub(crate) segments_of: HashMap<String, Vec<u8>>,
    /// The segment whose URLs are shown.
    pub pick: crate::segments::Pick,
    /// Names of the configured custom searches, extractors and JavaScript extractions (see
    /// [`Analysis::with_custom`]).
    pub searches: Vec<String>,
    pub extractors: Vec<String>,
    pub snippets: Vec<String>,
    /// The names of the AI prompts.
    pub prompts: Vec<String>,
    /// Most values any page has per extractor (one column each).
    pub extract_width: Vec<usize>,
    pub snippet_width: Vec<usize>,
    /// Most of each kind of element any page has, by its place in [`Many`].
    pub(crate) most: Vec<usize>,
    /// What each page links to, and how many pages link to a URL from their scripts alone.
    pub(crate) outlinks: HashMap<String, LinkCounts>,
    pub(crate) js_inlinks: HashMap<String, u32>,
    /// The site's pages that answered 200.
    pub(crate) pages: u32,
    /// A page was rendered, and the PageSpeed API was asked about one.
    pub(crate) rendered: bool,
    /// The properties of a PDF file were read.
    pub(crate) pdf_read: bool,
    pub(crate) speed_read: bool,
    /// URL Inspection was asked about one.
    pub(crate) inspected: bool,
    /// Majestic answered about one.
    pub(crate) majestic_read: bool,
    /// Ahrefs answered about one.
    pub(crate) ahrefs_read: bool,
    /// Moz answered about one.
    pub(crate) moz_read: bool,
    /// Google Analytics gave numbers for some page.
    pub visits_read: bool,
    /// Search Console did.
    pub searches_read: bool,
    /// What changed since the crawl this one is compared with, or until the later one.
    pub changes: Option<crate::changes::ShownChanges>,
    /// What the crawl asked the on-page checks to leave out (see [`AnalysisOptions`]).
    pub options: AnalysisOptions,
}

/// Which pages the on-page checks leave out, and the anchor text counted as non-descriptive.
#[derive(Clone, Debug, PartialEq)]
pub struct AnalysisOptions {
    /// Non-indexable pages are not flagged by the filters [`issue_of_indexable`] names, and don't
    /// count as anyone's duplicate title, description, keywords, heading or social tag.
    pub ignore_non_indexable: bool,
    /// Paginated pages (page 2 on, with a `rel="prev"`) are left out of the duplicate filters.
    pub ignore_paginated: bool,
    /// Phrases a link's anchor text is non-descriptive for (the Links tab filter).
    pub non_descriptive_anchors: Vec<String>,
    /// A meta refresh to the page itself is a reload, not a Redirection (Meta Refresh).
    pub respect_self_refresh: bool,
    /// What counts as a duplicate in the Content tab.
    pub duplicates: crate::config::DuplicateChecks,
    pub embeddings: crate::embeddings::EmbeddingChecks,
    /// The Crawl Analysis steps that have run; the filters of the others stay empty.
    pub steps: std::collections::BTreeSet<Step>,
    /// How many redirects a Link Score is passed through.
    pub max_redirects: u32,
    /// The PageSpeed tab's columns.
    pub pagespeed_metrics: Vec<Metric>,
    /// The Analytics tab's columns.
    pub analytics_metrics: Vec<crate::analytics::Metric>,
    /// Majestic's, in the Link Metrics tab.
    pub majestic_metrics: Vec<crate::majestic::Group>,
    /// Ahrefs', in the Link Metrics tab.
    pub ahrefs_metrics: Vec<crate::ahrefs::Group>,
    /// Moz's, in the Link Metrics tab.
    pub moz_metrics: Vec<crate::moz::Metric>,
}

impl Default for AnalysisOptions {
    fn default() -> Self {
        AnalysisOptions {
            ignore_non_indexable: false,
            ignore_paginated: false,
            non_descriptive_anchors: crosspage::default_non_descriptive_anchors(),
            respect_self_refresh: false,
            duplicates: Default::default(),
            embeddings: Default::default(),
            steps: Step::ALL.into(),
            max_redirects: 10,
            pagespeed_metrics: crate::pagespeed::PageSpeedConfig::default().metrics,
            analytics_metrics: crate::analytics::AnalyticsConfig::default().chosen(),
            majestic_metrics: crate::majestic::MajesticConfig::default().metrics,
            ahrefs_metrics: crate::ahrefs::AhrefsConfig::default().metrics,
            moz_metrics: crate::moz::MozConfig::default().metrics,
        }
    }
}

impl From<&crate::CrawlConfig> for AnalysisOptions {
    fn from(c: &crate::CrawlConfig) -> Self {
        AnalysisOptions {
            ignore_non_indexable: c.ignore_non_indexable_issues,
            ignore_paginated: c.ignore_paginated_duplicates,
            non_descriptive_anchors: c.non_descriptive_anchors.clone(),
            respect_self_refresh: c.respect_self_refresh,
            duplicates: c.duplicates.clone(),
            embeddings: c.embeddings.clone(),
            steps: Step::ALL.into(),
            max_redirects: c.max_redirects,
            pagespeed_metrics: c.pagespeed.metrics.clone(),
            analytics_metrics: c.analytics.chosen(),
            majestic_metrics: c.majestic.metrics.clone(),
            ahrefs_metrics: c.ahrefs.metrics.clone(),
            moz_metrics: c.moz.metrics.clone(),
        }
    }
}

impl AnalysisOptions {
    /// Whether `r` is checked for duplicate content.
    fn checks_content(&self, r: &PageRecord) -> bool {
        r.internal && r.is_html() && (200..300).contains(&r.status_code) && !(self.duplicates.indexable_only && r.indexability == Indexability::NonIndexable)
    }

    /// How many of their [`MINHASH_LEN`](crate::html::MINHASH_LEN) values near duplicates share
    /// at least.
    fn near_needs(&self) -> usize {
        (usize::from(self.duplicates.near_threshold.clamp(1, 100)) * crate::html::MINHASH_LEN).div_ceil(100)
    }

    /// How two pages' content duplicates each other, if it does.
    pub fn duplicate(&self, a: &PageRecord, b: &PageRecord) -> Option<Duplicate> {
        if !self.checks_content(a) || !self.checks_content(b) {
            return None;
        }
        if a.hash != 0 && a.hash == b.hash {
            return Some(Duplicate::Exact);
        }
        if !self.duplicates.near {
            return None;
        }
        let same = crate::html::shared(&a.audit.minhash, &b.audit.minhash)?;
        (same >= self.near_needs()).then(|| Duplicate::Near(same as f32 / crate::html::MINHASH_LEN as f32))
    }

    /// Whether `r` is left out of the duplicate counts of titles, descriptions, keywords, headings
    /// and social tags. The Content tab has its own switch ([`Self::checks_content`]).
    fn skips_duplicate(&self, r: &PageRecord) -> bool {
        (self.ignore_non_indexable && r.indexability == Indexability::NonIndexable) || (self.ignore_paginated && !r.rel_prev.is_empty())
    }
}

/// How one page's content duplicates another's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Duplicate {
    /// The same text.
    Exact,
    /// Nearly the same text: how much of it is shared, 0 to 1.
    Near(f32),
}

/// Alt text and size attributes across every `<img>` that shows an image.
#[derive(Clone, Debug, Default)]
pub struct ImageInfo {
    /// How many `<img>`s show it.
    pub shown: u32,
    pub alt: Option<String>,
    pub missing_alt_attribute: bool,
    pub missing_alt_text: bool,
    pub missing_size: bool,
    pub missing_title: bool,
    /// A stylesheet or script shows it somewhere.
    pub background: bool,
    /// It would be a good deal lighter or heavier at the size it is shown somewhere.
    pub wrong_size: bool,
    /// Its size as the browser found it.
    pub natural: Option<(u32, u32)>,
}

impl Analysis {
    pub fn compute<'a>(records: &'a [PageRecord], links: impl IntoIterator<Item = &'a LinkRecord> + Copy, sitemaps: &SitemapInfo) -> Analysis {
        Self::compute_with(records, &[], links, sitemaps, AnalysisOptions::default())
    }

    /// [`Analysis::compute`], leaving out what `options` asks.
    /// `left_out` are pages crawled but kept out of the results (the Respect switches): only their
    /// links count.
    pub fn compute_with<'a>(
        records: &'a [PageRecord],
        left_out: &'a [PageRecord],
        links: impl IntoIterator<Item = &'a LinkRecord> + Copy,
        sitemaps: &SitemapInfo,
        options: AnalysisOptions,
    ) -> Analysis {
        let flags = crosspage::compute(records, left_out, links, sitemaps, &options.non_descriptive_anchors);
        let mut a = Analysis { flags, sitemaps_read: sitemaps.read, options: options.clone(), ..Analysis::default() };
        for r in records.iter().filter(|r| r.internal && r.is_html() && (200..300).contains(&r.status_code)) {
            if r.hash != 0 && options.checks_content(r) {
                *a.hashes.entry(r.hash).or_default() += 1;
            }
            if options.skips_duplicate(r) {
                continue;
            }
            if let Some(t) = r.titles.first() {
                *a.titles.entry(t.clone()).or_default() += 1;
            }
            if let Some(t) = r.meta_descriptions.first() {
                *a.metas.entry(t.clone()).or_default() += 1;
            }
            if let Some(t) = r.meta_keywords.first() {
                *a.keywords.entry(t.clone()).or_default() += 1;
            }
            if let Some(t) = r.h1.first() {
                *a.h1s.entry(t.clone()).or_default() += 1;
            }
            if let Some(t) = r.h2.first() {
                *a.h2s.entry(t.clone()).or_default() += 1;
            }
            let au = &r.audit;
            for (map, tags, name) in [
                (&mut a.og_titles, &au.og, "og:title"),
                (&mut a.og_descriptions, &au.og, "og:description"),
                (&mut a.x_titles, &au.x_cards, "twitter:title"),
                (&mut a.x_descriptions, &au.x_cards, "twitter:description"),
            ] {
                if let Some(v) = crate::page::PageAudit::tag(tags, name).filter(|v| !v.is_empty()) {
                    *map.entry(v.to_string()).or_default() += 1;
                }
            }
        }
        if options.steps.contains(&Step::Content) {
            a.near = near_duplicates(records, &options);
        }
        if options.steps.contains(&Step::LinkScore) {
            a.link_scores = crate::link_score::compute(records, links, options.max_redirects as usize);
        }
        for r in records {
            widen(&mut a.extract_width, r.audit.extracted.iter().map(Vec::len));
            widen(&mut a.snippet_width, r.audit.snippets.iter().map(|s| s.values.len()));
            widen(&mut a.most, Many::ALL.iter().map(|m| m.count(r)));
            a.rendered |= r.js.is_some();
            a.pdf_read |= r.pdf.as_ref().is_some_and(|p| p.pages > 0);
            a.speed_read |= r.pagespeed.is_some();
            a.inspected |= r.inspection.is_some();
            a.majestic_read |= r.majestic.is_some();
            a.ahrefs_read |= r.ahrefs.is_some();
            a.moz_read |= r.moz.is_some();
            a.pages += u32::from(r.internal && r.is_html() && r.status_code == 200);
        }
        a.count_links(links);
        let judge_images = options.steps.contains(&Step::Images);
        let image_files: HashMap<&str, &PageRecord> =
            records.iter().filter(|r| judge_images && r.kind == ContentKind::Image).map(|r| (r.address.as_str(), r)).collect();
        let mut unique: HashMap<&str, std::collections::HashSet<&str>> = HashMap::new();
        for l in links.into_iter().filter(|l| l.kind != LinkKind::Uncrawlable) {
            let e = a.inlinks.entry(l.to.clone()).or_default();
            e.0 += 1;
            if unique.entry(l.to.as_str()).or_default().insert(l.from.as_str()) {
                e.1 += 1;
            }
            if judge_images && l.kind == LinkKind::Misc && l.origin == LinkOrigin::Dynamic {
                a.images.entry(l.to.clone()).or_default().background = true;
            }
            if l.kind == LinkKind::Image {
                let info = a.images.entry(l.to.clone()).or_default();
                info.shown += 1;
                match &l.alt {
                    None => info.missing_alt_attribute = true,
                    Some(s) if s.trim().is_empty() => info.missing_alt_text = true,
                    Some(s) => {
                        if info.alt.is_none() {
                            info.alt = Some(s.clone());
                        }
                    }
                }
                if !l.has_title {
                    info.missing_title = true;
                }
                if !l.has_size_attrs {
                    info.missing_size = true;
                }
                if let Some(shown) = &l.shown {
                    info.natural = info.natural.or(shown.natural);
                    if judge_images && !info.wrong_size {
                        info.wrong_size = image_files.get(l.to.as_str()).is_some_and(|r| crate::image_size::is_wrong(r, l));
                    }
                }
            }
        }
        a
    }

    /// Counts the different pages each page links to, and those only its rendered HTML links to.
    /// A page's links stand together, as the crawl adds them.
    fn count_links<'a>(&mut self, links: impl IntoIterator<Item = &'a LinkRecord>) {
        let mut seen: HashSet<&str> = HashSet::new();
        let mut page: Vec<&LinkRecord> = Vec::new();
        let mut links = links.into_iter().peekable();
        while let Some(first) = links.next() {
            page.clear();
            page.push(first);
            while let Some(l) = links.next_if(|l| l.from == first.from) {
                page.push(l);
            }
            seen.clear();
            let mut n = LinkCounts::default();
            // The links of the HTML first, so what is left are those the scripts add.
            for js in [false, true] {
                for l in page.iter().filter(|l| l.kind == LinkKind::Hyperlink && (l.origin == LinkOrigin::Rendered) == js) {
                    if !seen.insert(&l.to) {
                        continue;
                    }
                    let (all, added) = if l.internal == Some(false) { (&mut n.external, &mut n.external_js) } else { (&mut n.unique, &mut n.unique_js) };
                    *all += 1;
                    if js {
                        *added += 1;
                        *self.js_inlinks.entry(l.to.clone()).or_default() += 1;
                    }
                }
            }
            if !seen.is_empty() {
                self.outlinks.insert(first.from.clone(), n);
            }
        }
    }

    pub fn outlinks_of(&self, url: &str) -> LinkCounts {
        self.outlinks.get(url).copied().unwrap_or_default()
    }

    /// How many of the site's pages link to `url`, in percent.
    pub fn share_of_pages(&self, url: &str) -> f64 {
        if self.pages == 0 { 0.0 } else { f64::from(self.inlinks_of(url).1) * 100.0 / f64::from(self.pages) }
    }

    fn count(map: &HashMap<String, usize>, v: Option<&String>) -> usize {
        v.and_then(|v| map.get(v)).copied().unwrap_or(0)
    }

    pub fn inlinks_of(&self, url: &str) -> (u32, u32) {
        self.inlinks.get(url).copied().unwrap_or((0, 0))
    }

    /// The Crawl Analysis step that fills `filter` of `tab`, when it hasn't run or is still at it.
    pub fn waits_for(&self, tab: TabId, filter: FilterId) -> Option<Step> {
        let comparing = self.semantic_pending && matches!(filter, FilterId::SemanticallySimilar | FilterId::LowRelevance);
        Step::of(tab, filter).filter(|s| comparing || !self.options.steps.contains(s))
    }

    pub fn flags_of(&self, url: &str) -> PageFlags {
        self.flags.get(url).copied().unwrap_or_default()
    }
}

fn kind_filter(f: FilterId) -> Option<ContentKind> {
    use FilterId as F;
    Some(match f {
        F::Html => ContentKind::Html,
        F::JavaScript => ContentKind::JavaScript,
        F::Css => ContentKind::Css,
        F::Images => ContentKind::Image,
        F::Media => ContentKind::Media,
        F::Fonts => ContentKind::Font,
        F::Xml => ContentKind::Xml,
        F::Pdf => ContentKind::Pdf,
        F::Plugins => ContentKind::Plugin,
        F::Other => ContentKind::Other,
        F::Unknown => ContentKind::Unknown,
        _ => return None,
    })
}

/// Whether record `r` shows under `tab` with `filter`.
pub fn matches(tab: TabId, filter: FilterId, r: &PageRecord, a: &Analysis, t: &Thresholds) -> bool {
    a.picked(r) && holds(tab, filter, r, a, t)
}

/// Whether a filter reports an issue that only matters on an indexable page (Ignore Non-Indexable
/// URLs for Issues).
fn issue_of_indexable(tab: TabId, filter: FilterId) -> bool {
    use FilterId as F;
    match tab {
        TabId::PageTitles | TabId::MetaDescription | TabId::MetaKeywords | TabId::H1 | TabId::H2 | TabId::Social => true,
        TabId::Content => matches!(filter, F::LowContentPages | F::ReadabilityDifficult | F::ReadabilityVeryDifficult),
        TabId::StructuredData => {
            matches!(filter, F::Missing | F::ValidationErrors | F::ValidationWarnings | F::RichResultErrors | F::RichResultWarnings)
        }
        TabId::Sitemaps => filter == F::OrphanUrls,
        TabId::Links => filter == F::HighCrawlDepth,
        _ => false,
    }
}

/// [`matches`] for the whole crawl, whichever segment is shown.
pub fn holds(tab: TabId, filter: FilterId, r: &PageRecord, a: &Analysis, t: &Thresholds) -> bool {
    if tab == TabId::ChangeDetection {
        return a.changes.as_ref().is_some_and(|c| c.lists(filter, &r.address));
    }
    if !tab.includes(r) {
        return false;
    }
    // The AMP tab holds AMP pages: marked `<html amp>`, or named by another page's amphtml link.
    if tab == TabId::Amp && !(r.audit.amp.html_amp || a.flags_of(&r.address).amp_target) {
        return false;
    }
    if filter == FilterId::All {
        return true;
    }
    if a.waits_for(tab, filter).is_some() || !r.can_answer(tab, filter) {
        return false;
    }
    if let Some(k) = kind_filter(filter) {
        return r.kind == k;
    }
    if a.options.ignore_non_indexable && r.indexability == Indexability::NonIndexable && issue_of_indexable(tab, filter) {
        return false;
    }
    if a.options.ignore_paginated
        && !r.rel_prev.is_empty()
        && matches!(
            filter,
            FilterId::Duplicate | FilterId::DuplicateOgTitle | FilterId::DuplicateOgDescription | FilterId::DuplicateXTitle | FilterId::DuplicateXDescription
        )
    {
        return false;
    }
    match tab {
        TabId::Security => security(filter, r),
        TabId::PageTitles if filter == FilterId::OutsideHead => r.audit.title_outside_head,
        TabId::MetaDescription if filter == FilterId::OutsideHead => r.audit.meta_outside_head,
        TabId::H1 if filter == FilterId::AltTextInH1 => r.audit.h1_alt_text,
        TabId::H1 if filter == FilterId::NonSequential => r.audit.h1_non_sequential,
        TabId::H2 if filter == FilterId::NonSequential => r.audit.h2_non_sequential,
        TabId::ResponseCodes => response(filter, r, a),
        TabId::Url => url_filter(filter, r, t, &a.flags_of(&r.address)),
        TabId::Amp => amp(filter, r, &a.flags_of(&r.address)),
        TabId::Validation => validation(filter, r, t),
        TabId::JavaScript => javascript(filter, r),
        TabId::Mobile => match filter {
            FilterId::ViewportNotSet => r.audit.viewport.is_none(),
            FilterId::UnsupportedPlugins => r.audit.plugins > 0,
            FilterId::MobileAltLink => r.audit.mobile_alt.is_some(),
            // Lighthouse-style limits: any target under 24px; over 40% of the text under 12px.
            FilterId::TargetSize => r.js.as_ref().is_some_and(|j| j.small_targets > 0),
            FilterId::ContentNotSized => r.js.as_ref().is_some_and(|j| j.content_wider),
            FilterId::IllegibleFont => r.js.as_ref().is_some_and(|j| j.small_text_share > 0.4),
            _ => false,
        },
        TabId::Accessibility => match filter {
            FilterId::A11yLevel(l) => r.audit.a11y.iter().any(|(i, _)| crate::a11y::RULES.get(usize::from(*i)).is_some_and(|x| x.level == l)),
            FilterId::A11yRule(k) => r.audit.a11y.iter().any(|(i, _)| *i == k),
            _ => false,
        },
        TabId::CustomSearch => match filter {
            FilterId::CustomSearch(i) => r.audit.search_hits.get(usize::from(i)).is_some_and(|&n| n > 0),
            _ => false,
        },
        TabId::CustomExtraction => match filter {
            FilterId::Extractor(i) => r.audit.extracted.get(usize::from(i)).is_some_and(|v| !v.is_empty()),
            _ => false,
        },
        TabId::CustomJavaScript => match filter {
            FilterId::Snippet(i) => r.audit.snippets.get(usize::from(i)).is_some_and(|s| !s.is_empty()),
            _ => false,
        },
        TabId::PageTitles => text_element(filter, &r.titles, &a.titles, t.title_over_chars, t.title_below_chars, (t.title_over_px, t.title_below_px, true), r),
        TabId::MetaDescription => {
            text_element(filter, &r.meta_descriptions, &a.metas, t.meta_over_chars, t.meta_below_chars, (t.meta_over_px, t.meta_below_px, false), r)
        }
        TabId::MetaKeywords => text_element(filter, &r.meta_keywords, &a.keywords, usize::MAX, 0, (u32::MAX, 0, false), r),
        TabId::H1 => text_element(filter, &r.h1, &a.h1s, t.h1_over_chars, 0, (u32::MAX, 0, false), r),
        TabId::H2 => text_element(filter, &r.h2, &a.h2s, t.h2_over_chars, 0, (u32::MAX, 0, false), r),
        TabId::Content => match filter {
            FilterId::NearDuplicates => a.near.get(&r.address).is_some_and(|n| n.0 > 0),
            FilterId::SemanticallySimilar => a.semantic.similar.get(&r.address).is_some_and(|s| s.count > 0),
            FilterId::LowRelevance => a.semantic.relevance.get(&r.address).is_some_and(|s| *s < a.options.embeddings.relevance.below),
            FilterId::ExactDuplicates => r.hash != 0 && a.options.checks_content(r) && a.hashes.get(&r.hash).copied().unwrap_or(0) > 1,
            // The words of a PDF are only known when its text was read.
            FilterId::LowContentPages => r.word_count < t.low_content_words && (r.is_html() || r.word_count > 0),
            // Flesch bands: 30 to 49 is difficult, under 30 very difficult.
            FilterId::ReadabilityDifficult => r.audit.reading_ease.is_some_and(|s| (30.0..50.0).contains(&s)),
            FilterId::ReadabilityVeryDifficult => r.audit.reading_ease.is_some_and(|s| s < 30.0),
            FilterId::LoremIpsum => r.audit.lorem_ipsum,
            FilterId::LanguageErrors(k) => r.audit.language.as_ref().is_some_and(|l| l.count(k) > 0),
            FilterId::Soft404 => r.status_code == 200 && r.audit.soft_404,
            _ => false,
        },
        TabId::Images => image(filter, r, a, t),
        TabId::Canonicals => canonical(filter, r, &a.flags_of(&r.address)),
        TabId::Social => social(filter, r, a),
        TabId::Directives => directive(filter, r),
        TabId::Pagination => pagination(filter, r, &a.flags_of(&r.address)),
        TabId::Hreflang => hreflang(filter, r, &a.flags_of(&r.address)),
        TabId::Links => links_filter(filter, r, &a.flags_of(&r.address), t),
        TabId::StructuredData => structured(filter, r),
        TabId::Analytics => analytics(filter, r, a),
        TabId::SearchConsole => search_console(filter, r, a),
        TabId::PageSpeed => matches!(filter, FilterId::PageSpeed(x) if r.pagespeed.as_ref().is_some_and(|p| p.failed.contains(&x))),
        TabId::Sitemaps => sitemap_filter(filter, r, a),
        _ => false,
    }
}

fn pagination(f: FilterId, r: &PageRecord, x: &PageFlags) -> bool {
    use FilterId as F;
    let has = !r.rel_next.is_empty() || !r.rel_prev.is_empty();
    match f {
        F::ContainsPagination => has,
        F::FirstPage => !r.rel_next.is_empty() && r.rel_prev.is_empty(),
        F::PaginatedTwoPlus => !r.rel_prev.is_empty(),
        F::PaginationNotInAnchor => x.pagination_not_in_anchor,
        F::NonOkPagination => x.pagination_non_200,
        F::UnlinkedPagination => x.pagination_unlinked,
        F::NonIndexable => has && r.indexability == Indexability::NonIndexable,
        F::MultiplePagination => r.rel_next.len() > 1 || r.rel_prev.len() > 1,
        F::PaginationLoop => x.pagination_loop,
        F::SequenceError => x.pagination_sequence_error,
        _ => false,
    }
}

fn hreflang(f: FilterId, r: &PageRecord, x: &PageFlags) -> bool {
    use FilterId as F;
    let has = !r.hreflang.is_empty();
    match f {
        F::ContainsHreflang => has,
        F::NonOkHreflang => x.hreflang_non_200,
        F::UnlinkedHreflang => x.hreflang_unlinked,
        F::MissingReturnLinks => x.hreflang_missing_return,
        F::InconsistentReturnLinks => x.hreflang_inconsistent_return,
        F::NonCanonicalReturnLinks => x.hreflang_non_canonical_return,
        F::NoindexReturnLinks => x.hreflang_noindex_return,
        F::IncorrectCodes => r.hreflang.iter().any(|h| !codes::valid_hreflang(&h.code)),
        F::MultipleEntries => {
            let mut seen = std::collections::HashSet::new();
            r.hreflang.iter().any(|h| !seen.insert(h.code.to_ascii_lowercase()))
        }
        F::MissingSelfReference => has && r.self_hreflang().next().is_none(),
        F::SelfReferenceOnly => r.hreflang.len() == 1 && r.self_hreflang().next().is_some(),
        F::HtmlLangMismatch => {
            let mut own = r.self_hreflang().filter(|h| !h.code.eq_ignore_ascii_case("x-default")).peekable();
            own.peek().is_some() && r.language.as_ref().is_some_and(|l| own.all(|h| codes::language_of(l) != codes::language_of(&h.code)))
        }
        F::NotUsingCanonical => !r.audit.amp.html_amp && r.canonical_address() != r.address && r.hreflang.iter().any(|h| h.url == r.address),
        F::MissingXDefault => has && !r.hreflang.iter().any(|h| h.code.eq_ignore_ascii_case("x-default")),
        F::Missing => !has,
        F::HreflangOutsideHead => r.hreflang_outside_head,
        _ => false,
    }
}

fn links_filter(f: FilterId, r: &PageRecord, x: &PageFlags, t: &Thresholds) -> bool {
    use FilterId as F;
    match f {
        F::NoInternalOutlinks => r.outlinks == 0,
        F::InternalNofollowOutlinks => x.nofollow_outlinks,
        F::NoAnchorTextOutlinks => x.no_anchor_outlinks,
        F::NonDescriptiveAnchors => x.non_descriptive_outlinks,
        F::HighExternalOutlinks => r.external_outlinks > t.high_external_outlinks,
        F::HighInternalOutlinks => r.outlinks > t.high_internal_outlinks,
        F::FollowNofollowInlinks => x.follow_and_nofollow_inlinks,
        F::NofollowInlinksOnly => x.nofollow_inlinks_only,
        F::HighCrawlDepth => r.crawl_depth > t.high_crawl_depth,
        F::LocalhostOutlinks => x.localhost_outlinks,
        F::NonIndexableInlinksOnly => x.hyperlink_inlinks > 0 && x.non_indexable_inlinks_only,
        F::UncrawlableOutlinks => r.uncrawlable_links > 0,
        F::EmptyAnchorTags => r.empty_hrefs > 0,
        _ => false,
    }
}

fn structured(f: FilterId, r: &PageRecord) -> bool {
    use FilterId as F;
    let d = &r.structured;
    match f {
        F::ContainsStructuredData => d.any(),
        F::Missing => !d.any(),
        F::ValidationErrors => d.count(Severity::Error, false) > 0,
        F::ValidationWarnings => d.count(Severity::Warning, false) > 0,
        F::RichResultErrors => d.count(Severity::Error, true) > 0,
        F::RichResultWarnings => d.count(Severity::Warning, true) > 0,
        F::RichResultFeatures => !d.features.is_empty(),
        F::ParseErrors => d.parse_errors > 0,
        F::MicrodataUrls => d.microdata > 0,
        F::JsonLdUrls => d.jsonld > 0,
        F::RdfaUrls => d.rdfa > 0,
        _ => false,
    }
}

fn analytics(f: FilterId, r: &PageRecord, a: &Analysis) -> bool {
    use FilterId as F;
    let Some(n) = &r.analytics else {
        // Until Analytics has answered, nothing is known to be missing.
        return f == F::NoAnalytics && a.visits_read;
    };
    match f {
        F::Visited => n.visited(),
        F::HighBounceRate => n.bounces(),
        F::NonIndexableVisited => r.indexability == Indexability::NonIndexable,
        F::OrphanUrls => orphan(r, a),
        _ => false,
    }
}

/// A page the crawl didn't start on that no crawled hyperlink points to.
fn orphan(r: &PageRecord, a: &Analysis) -> bool {
    a.flags_of(&r.address).hyperlink_inlinks == 0 && r.crawl_depth > 0
}

fn search_console(f: FilterId, r: &PageRecord, a: &Analysis) -> bool {
    use FilterId as F;
    if matches!(
        f,
        F::NotOnGoogle | F::IndexableNotOnGoogle | F::OnGoogleWithIssues | F::OtherCanonicalChosen | F::BadOnMobile | F::InvalidAmp | F::InvalidRichResult
    ) {
        return r.inspection.as_ref().is_some_and(|i| match f {
            F::NotOnGoogle => i.missing(),
            F::IndexableNotOnGoogle => i.missing() && r.indexability == Indexability::Indexable,
            F::OnGoogleWithIssues => i.with_issues(),
            F::OtherCanonicalChosen => i.other_canonical(),
            F::BadOnMobile => i.bad_on_mobile(),
            F::InvalidAmp => i.bad_amp(),
            _ => i.bad_rich_result(),
        });
    }
    let Some(n) = &r.search else {
        return f == F::NoSearchData && a.searches_read;
    };
    match f {
        F::Clicked => n.clicks.is_some_and(|n| n > 0),
        F::NonIndexableSearched => r.indexability == Indexability::NonIndexable,
        F::OrphanUrls => orphan(r, a),
        _ => false,
    }
}

fn sitemap_filter(f: FilterId, r: &PageRecord, a: &Analysis) -> bool {
    use FilterId as F;
    if !a.sitemaps_read {
        return false;
    }
    let x = a.flags_of(&r.address);
    let page = r.sitemap_entries.is_none() && r.is_html();
    match f {
        F::InSitemap => page && x.in_sitemaps > 0,
        F::NotInSitemap => page && x.in_sitemaps == 0 && r.status_code == 200 && r.indexability == Indexability::Indexable,
        F::OrphanUrls => page && x.in_sitemaps > 0 && orphan(r, a),
        F::NonIndexableInSitemap => page && x.in_sitemaps > 0 && r.indexability == Indexability::NonIndexable,
        F::InMultipleSitemaps => page && x.in_sitemaps > 1,
        F::SitemapOver50k => r.sitemap_entries.is_some_and(|n| n > 50_000),
        F::SitemapOver50Mb => r.sitemap_entries.is_some() && r.size_bytes > 50 * 1024 * 1024,
        _ => false,
    }
}

fn security(f: FilterId, r: &PageRecord) -> bool {
    use FilterId as F;
    let html_ok = r.is_html() && r.status_code >= 200 && r.status_code < 300;
    match f {
        F::HttpUrls => !r.https(),
        F::HttpsUrls => r.https(),
        F::MixedContent => r.mixed_content,
        F::FormUrlInsecure => r.insecure_form,
        F::FormOnHttpUrl => !r.https() && r.insecure_form,
        F::MissingHsts => r.https() && html_ok && r.header("strict-transport-security").is_none(),
        F::UnsafeCrossOrigin => r.audit.unsafe_cross_origin > 0,
        F::ProtocolRelative => r.audit.protocol_relative > 0,
        // A 2xx answer whose type is missing or isn't the kind its address names (estimated).
        F::BadContentType => {
            (200..300).contains(&r.status_code) && {
                let named = ContentKind::from_extension(&r.address);
                r.content_type.trim().is_empty() || (!matches!(named, ContentKind::Html | ContentKind::Unknown) && named != r.kind)
            }
        }
        F::MissingContentTypeOptions => html_ok && r.header("x-content-type-options").is_none(),
        F::MissingFrameOptions => html_ok && r.header("x-frame-options").is_none(),
        F::MissingCsp => html_ok && r.header("content-security-policy").is_none(),
        F::MissingReferrerPolicy => {
            html_ok
                && !r.header("referrer-policy").is_some_and(|v| {
                    let v = v.to_ascii_lowercase();
                    ["no-referrer", "strict-origin", "same-origin", "strict-origin-when-cross-origin", "no-referrer-when-downgrade"]
                        .iter()
                        .any(|p| v.contains(p))
                })
        }
        _ => false,
    }
}

fn response(f: FilterId, r: &PageRecord, a: &Analysis) -> bool {
    use FilterId as F;
    if let F::Response(side, k) = f {
        let on_side = match side {
            None => true,
            Some(Side::Internal) => r.internal,
            Some(Side::External) => !r.internal,
        };
        return on_side && response_kind(k, r, a);
    }
    match f {
        F::BlockedByRobots => r.blocked_by_robots || r.robots_disallowed,
        F::NoResponse => r.status_code == 0 && !r.blocked_by_robots && !r.status.is_empty(),
        F::Success => (200..300).contains(&r.status_code),
        F::Redirection => (300..400).contains(&r.status_code),
        F::ClientError => (400..500).contains(&r.status_code),
        F::ServerError => r.status_code >= 500,
        _ => false,
    }
}

/// The URL a refresh value (`"5; url=/next"`) sends to, if it names one.
pub fn refresh_target(value: &str) -> Option<&str> {
    let i = value.to_ascii_lowercase().find("url=")?;
    let target = value[i + 4..].trim().trim_matches(|c| c == '\'' || c == '"').trim();
    (!target.is_empty()).then_some(target)
}

/// Whether `r`'s meta refresh reloads the page itself: no URL, a `#fragment` of it, or a URL that
/// resolves (against its `<base href>`, as a browser goes) to its own.
fn refreshes_itself(r: &PageRecord) -> bool {
    let Some(value) = r.meta_refresh.as_deref() else { return false };
    let Some(target) = refresh_target(value) else { return true };
    let Ok(own) = url::Url::parse(&r.address) else { return false };
    if target.starts_with('#') {
        return true;
    }
    r.base().and_then(|base| urls::resolve(&base, target)).is_some_and(|t| urls::key(&t) == urls::key(&own))
}

fn response_kind(k: Resp, r: &PageRecord, a: &Analysis) -> bool {
    let no_response = r.status_code == 0 && !r.blocked_by_robots && !r.status.is_empty();
    let refresh_url = |v: &str| v.to_ascii_lowercase().contains("url=");
    match k {
        Resp::All => true,
        Resp::Blocked => r.blocked_by_robots || r.robots_disallowed,
        Resp::BlockedResource => (r.blocked_by_robots || r.robots_disallowed) && !r.is_html(),
        Resp::NoResponse => no_response,
        Resp::Success => (200..300).contains(&r.status_code),
        Resp::Redirection => (300..400).contains(&r.status_code),
        Resp::MetaRefresh => r.meta_refresh.as_deref().is_some_and(refresh_url) && !(a.options.respect_self_refresh && refreshes_itself(r)),
        Resp::HttpRefresh => r.header_lines("refresh").any(refresh_url),
        Resp::ScriptRedirect => r.script_redirect.is_some(),
        Resp::RedirectChain => a.flags_of(&r.address).redirect_chain,
        Resp::RedirectLoop => a.flags_of(&r.address).redirect_loop,
        Resp::ClientError => (400..500).contains(&r.status_code),
        Resp::ServerError => r.status_code >= 500,
        Resp::AllErrors => r.status_code >= 400 || no_response,
    }
}

fn url_filter(f: FilterId, r: &PageRecord, t: &Thresholds, x: &PageFlags) -> bool {
    use FilterId as F;
    let s = &r.address;
    match f {
        F::NonAscii => urls::has_non_ascii(s),
        F::Underscores => urls::has_underscores(s),
        F::Uppercase => urls::has_uppercase(s),
        F::MultipleSlashes => urls::has_multiple_slashes(s),
        F::Parameters => urls::has_parameters(s),
        F::UrlOverChars => s.encode_utf16().count() > t.url_over_chars,
        F::RepetitivePath => urls::has_repetitive_path(s),
        F::ContainsSpace => urls::has_space(s),
        F::InternalSearch => urls::is_internal_search(s),
        F::GaTracking => urls::has_ga_tracking(s),
        F::BrokenBookmark => x.broken_bookmark,
        _ => false,
    }
}

fn text_element(f: FilterId, values: &[String], counts: &HashMap<String, usize>, over: usize, below: usize, px: (u32, u32, bool), r: &PageRecord) -> bool {
    use FilterId as F;
    // Each value is checked on its own and any match flags the URL; lengths are UTF-16 units and
    // every comparison is strict (a value equal to a threshold isn't flagged).
    let len = |v: &String| v.encode_utf16().count();
    let width = |v: &String| if px.2 { pixels::title_width(v) } else { pixels::description_width(v) };
    let first = values.first();
    match f {
        F::Missing => values.iter().all(|v| v.is_empty()),
        F::Duplicate => first.is_some_and(|v| !v.is_empty()) && Analysis::count(counts, first) > 1,
        F::OverChars => values.iter().any(|v| len(v) > over),
        F::BelowChars => values.iter().any(|v| !v.is_empty() && len(v) < below),
        F::OverPixels => values.iter().any(|v| width(v) > px.0),
        F::BelowPixels => values.iter().any(|v| !v.is_empty() && width(v) < px.1),
        F::SameAsH1 => values.iter().any(|v| {
            let v = v.trim().to_lowercase();
            !v.is_empty() && r.h1.iter().any(|h| h.trim().to_lowercase() == v)
        }),
        F::Multiple => values.len() > 1,
        _ => false,
    }
}

fn image(f: FilterId, r: &PageRecord, a: &Analysis, t: &Thresholds) -> bool {
    use FilterId as F;
    let info = a.images.get(&r.address);
    let ok = (200..300).contains(&r.status_code);
    match f {
        F::ImageOverKb => r.size_bytes > t.image_over_kb * 1024,
        F::MissingAltText => info.is_some_and(|i| i.missing_alt_text),
        F::MissingAltAttribute => info.is_some_and(|i| i.missing_alt_attribute),
        F::AltOverChars => info.and_then(|i| i.alt.as_ref()).is_some_and(|s| s.chars().count() > t.alt_over_chars),
        F::MissingSizeAttributes => info.is_some_and(|i| i.missing_size),
        F::MissingImageTitle => info.is_some_and(|i| i.missing_title),
        F::BackgroundImages => ok && info.is_some_and(|i| i.background),
        F::WrongSizeImages => ok && info.is_some_and(|i| i.wrong_size),
        _ => false,
    }
}

fn canonical(f: FilterId, r: &PageRecord, x: &PageFlags) -> bool {
    use FilterId as F;
    let first = r.canonicals.first();
    match f {
        F::NonIndexableCanonical => x.canonical_non_indexable,
        F::MultipleConflicting => r.canonicals.iter().any(|c| Some(c) != first),
        F::CanonicalRelative => r.audit.canonical_relative,
        F::UnlinkedCanonical => x.canonical_unlinked,
        F::InvalidAttribute => r.audit.canonical_invalid_attr,
        F::ContainsFragment => r.audit.canonical_fragment,
        F::OutsideHead => r.audit.canonical_outside_head,
        F::ContainsCanonical => first.is_some(),
        F::SelfReferencing => first.is_some_and(|c| c == &r.address),
        F::Canonicalised => first.is_some_and(|c| c != &r.address),
        F::Missing => first.is_none(),
        F::Multiple => r.canonicals.len() > 1,
        _ => false,
    }
}

fn directive(f: FilterId, r: &PageRecord) -> bool {
    use FilterId as F;
    match f {
        F::Index => r.has_directive("index"),
        F::Noindex => r.has_directive("noindex"),
        F::Follow => r.has_directive("follow"),
        F::Nofollow => r.has_directive("nofollow"),
        F::NoneDirective => r.has_directive("none"),
        F::NoArchive => r.has_directive("noarchive"),
        F::NoSnippet => r.has_directive("nosnippet"),
        F::MaxSnippet => r.has_directive("max-snippet"),
        F::MaxImagePreview => r.has_directive("max-image-preview"),
        F::MaxVideoPreview => r.has_directive("max-video-preview"),
        F::NoOdp => r.has_directive("noodp"),
        F::NoYdir => r.has_directive("noydir"),
        F::NoImageIndex => r.has_directive("noimageindex"),
        F::NoTranslate => r.has_directive("notranslate"),
        F::UnavailableAfter => r.has_directive("unavailable_after"),
        F::Refresh => r.meta_refresh.is_some(),
        F::OutsideHead => r.audit.robots_outside_head,
        _ => false,
    }
}

fn javascript(f: FilterId, r: &PageRecord) -> bool {
    use FilterId as F;
    match f {
        F::OldAjaxUrls => r.address.contains("#!") || r.address.contains("_escaped_fragment_"),
        F::OldAjaxMeta => r.audit.ajax_meta_fragment,
        _ => {
            let Some(j) = r.js.as_deref() else { return false };
            let first = |v: &[String]| v.first().map(|s| s.trim().to_string());
            let only = |raw: &[String], now: &[String]| raw.is_empty() && !now.is_empty();
            let updated = |raw: &[String], now: &[String]| matches!((first(raw), first(now)), (Some(a), Some(b)) if a != b);
            let html_canonicals = crate::page::by_origin(&r.canonicals, r.from_header.canonicals).0;
            let robots = |v: &[String], word: &str| v.iter().any(|m| m.to_ascii_lowercase().split([',', ' ']).any(|t| t == word || t == "none"));
            match f {
                F::TitleJsOnly => only(&j.raw_titles, &r.titles),
                F::TitleJsUpdated => updated(&j.raw_titles, &r.titles),
                F::H1JsOnly => only(&j.raw_h1, &r.h1),
                F::H1JsUpdated => updated(&j.raw_h1, &r.h1),
                F::MetaJsOnly => only(&j.raw_metas, &r.meta_descriptions),
                F::MetaJsUpdated => updated(&j.raw_metas, &r.meta_descriptions),
                F::CanonicalJsOnly => only(&j.raw_canonicals, html_canonicals) && r.from_header.canonicals == 0,
                F::CanonicalMismatch => updated(&j.raw_canonicals, html_canonicals),
                F::NoindexOnlyHtml => robots(&j.raw_meta_robots, "noindex") && !robots(&r.meta_robots, "noindex"),
                F::NofollowOnlyHtml => robots(&j.raw_meta_robots, "nofollow") && !robots(&r.meta_robots, "nofollow"),
                F::ContainsJsLinks => !j.js_outlinks.is_empty(),
                F::ContainsJsContent => r.word_count > j.raw_word_count,
                F::BlockedResources => j.blocked_urls().next().is_some(),
                F::JsErrors => j.count("error") > 0,
                F::JsWarnings => j.count("warning") > 0,
                F::ChromeIssues => j.count("issue") > 0,
                _ => false,
            }
        }
    }
}

fn validation(f: FilterId, r: &PageRecord, t: &Thresholds) -> bool {
    use FilterId as F;
    let s = &r.audit.structure;
    let html = r.is_html();
    match f {
        F::InvalidInHead => html && s.invalid_in_head > 0,
        F::HeadNotFirst => html && s.head_not_first,
        F::MissingHeadTag => html && s.head_tags == 0,
        F::MultipleHeads => html && s.head_tags > 1,
        F::MissingBodyTag => html && s.body_tags == 0,
        F::MultipleBodies => html && s.body_tags > 1,
        F::DocumentOver15Mb => html && r.size_bytes > t.max_document_mb * 1_000_000,
        F::ResourceOver15Mb => !html && r.size_bytes > t.max_resource_mb * 1_000_000,
        F::BodyBeforeHtml => html && s.body_before_html,
        F::HighCarbon => page_rating(r) == Some("F"),
        _ => false,
    }
}

/// Estimated CO2 of loading `bytes` once, in milligrams, with the fourth version of the Sustainable
/// Web Design model. Per GB, data centres, networks and devices use 0.055, 0.059 and 0.080 kWh to run
/// and 0.012, 0.013 and 0.081 kWh to be made, at the world's average of 494 g CO2 per kWh. On green
/// hosting the data centres' running share counts as nothing.
pub fn co2_mg(bytes: u64, green_host: bool) -> f64 {
    let data_centres = if green_host { 0.0 } else { 0.055 };
    let kwh_per_gb = data_centres + 0.059 + 0.080 + 0.012 + 0.013 + 0.081;
    bytes as f64 / 1e9 * kwh_per_gb * 494.0 * 1000.0
}

/// A page's estimated CO2: of all it loads when it was rendered, else of its own bytes.
pub(crate) fn page_co2(r: &PageRecord) -> Option<f64> {
    r.page_weight.or(r.transferred_bytes).map(|b| co2_mg(b, r.green_host))
}

/// The rating of a rendered page. HTML alone says nothing about a whole page's weight.
pub(crate) fn page_rating(r: &PageRecord) -> Option<&'static str> {
    r.page_weight.map(|b| carbon_rating(co2_mg(b, r.green_host)))
}

/// The digital carbon rating of a page view (A+ to F) from its CO2 in milligrams.
pub fn carbon_rating(mg: f64) -> &'static str {
    const BANDS: [(f64, &str); 6] = [(95.0, "A+"), (186.0, "A"), (341.0, "B"), (493.0, "C"), (656.0, "D"), (846.0, "E")];
    BANDS.iter().find(|(max, _)| mg <= *max).map(|(_, r)| *r).unwrap_or("F")
}

fn amp(f: FilterId, r: &PageRecord, x: &PageFlags) -> bool {
    use FilterId as F;
    let m = &r.audit.amp;
    // The markup checks need the page's HTML, so they apply to pages that answered 2xx.
    let html = r.is_html() && (200..300).contains(&r.status_code);
    match f {
        F::AmpNonOk => r.status_code != 200,
        F::AmpMissingReturn => x.amp_missing_return,
        F::AmpMissingCanonicalToNonAmp => x.amp_no_canonical_to_non_amp,
        F::AmpNonIndexableCanonical => x.amp_canonical_non_indexable,
        F::AmpIndexable => r.indexability == Indexability::Indexable,
        F::AmpNonIndexable => r.indexability == Indexability::NonIndexable,
        F::AmpMissingHtmlTag => html && !m.html_amp,
        F::AmpDoctype => html && !m.doctype_html,
        F::MissingHeadTag => html && !m.head_tag,
        F::MissingBodyTag => html && !m.body_tag,
        F::AmpMissingCanonical => html && r.canonicals.is_empty(),
        F::AmpCharset => html && !m.meta_charset_utf8,
        F::AmpViewport => html && !m.meta_viewport,
        F::AmpScript => html && !m.amp_script,
        F::AmpBoilerplate => html && !m.amp_boilerplate,
        F::AmpDisallowed => html && m.disallowed > 0,
        _ => false,
    }
}

fn social(f: FilterId, r: &PageRecord, a: &Analysis) -> bool {
    use crate::page::{OG_TAGS, PageAudit, X_TAGS};
    use FilterId as F;
    let au = &r.audit;
    let tag = |tags: &[(String, String)], n: &str| PageAudit::tag(tags, n).map(str::to_string);
    let missing = |tags: &[(String, String)], known: &[&str]| !tags.iter().any(|(n, _)| known.contains(&n.as_str()));
    // A tag without content counts as missing, but not when it's all the page has.
    let filled = |tags: &[(String, String)], n: &str| tags.iter().any(|(t, v)| t == n && !v.trim().is_empty());
    let complete = |tags: &[(String, String)], known: &[&str]| known.iter().all(|n| filled(tags, n));
    let repeated = |tags: &[(String, String)], known: &[&str]| known.iter().any(|n| tags.iter().filter(|(t, _)| t == n).count() > 1);
    let relative = |tags: &[(String, String)], n: &str| tags.iter().any(|(t, v)| t == n && !v.trim().is_empty() && url::Url::parse(v.trim()).is_err());
    let dup = |map: &HashMap<String, usize>, v: Option<String>| v.is_some_and(|v| !v.is_empty() && map.get(&v).copied().unwrap_or(0) > 1);
    match f {
        F::MissingOg => missing(&au.og, &OG_TAGS),
        F::IncompleteOg => !missing(&au.og, &OG_TAGS) && !complete(&au.og, &OG_TAGS),
        F::DuplicateOgTitle => dup(&a.og_titles, tag(&au.og, "og:title")),
        F::DuplicateOgDescription => dup(&a.og_descriptions, tag(&au.og, "og:description")),
        F::MultipleOg => repeated(&au.og, &OG_TAGS),
        // A page without a canonical has nothing to compare with.
        F::NonCanonicalOgUrl => r.canonicals.first().is_some_and(|canonical| {
            let base = url::Url::parse(&r.address).ok();
            let named = au.og.iter().filter(|(n, _)| n == "og:url").find_map(|(_, v)| crate::urls::resolve(base.as_ref()?, v));
            named.is_some_and(|u| crate::urls::key(&u) != *canonical)
        }),
        F::RelativeOgImage => relative(&au.og, "og:image"),
        F::NonOkOgImage => a.flags_of(&r.address).og_image.non_200,
        F::InvalidOgImage => a.flags_of(&r.address).og_image.invalid,
        F::OgImageOver5Mb => a.flags_of(&r.address).og_image.over_5mb,
        F::OgImageWrongSize => a.flags_of(&r.address).og_image.wrong_size,
        F::NonOkXImage => a.flags_of(&r.address).x_image.non_200,
        F::InvalidXImage => a.flags_of(&r.address).x_image.invalid,
        F::XImageOver5Mb => a.flags_of(&r.address).x_image.over_5mb,
        F::XImageWrongSize => a.flags_of(&r.address).x_image.wrong_size,
        F::OgOutsideHead => au.og_outside_head,
        F::MissingX => missing(&au.x_cards, &X_TAGS),
        // X falls back on the Open Graph tags, so a card type and those are enough.
        F::IncompleteX => {
            let enough = filled(&au.x_cards, "twitter:card") && complete(&au.og, &OG_TAGS);
            !missing(&au.x_cards, &X_TAGS) && !complete(&au.x_cards, &X_TAGS) && !enough
        }
        F::DuplicateXTitle => dup(&a.x_titles, tag(&au.x_cards, "twitter:title")),
        F::DuplicateXDescription => dup(&a.x_descriptions, tag(&au.x_cards, "twitter:description")),
        F::MultipleX => repeated(&au.x_cards, &X_TAGS),
        F::XUsingProperty => au.x_cards_by_property,
        F::RelativeXImage => relative(&au.x_cards, "twitter:image"),
        F::XOutsideHead => au.x_cards_outside_head,
        _ => false,
    }
}

impl TabId {
    /// [`TabId::filters`] plus one filter per configured custom search or extractor.
    pub fn filters_in(self, a: &Analysis) -> Vec<FilterId> {
        let mut v = self.filters();
        let n = |len: usize| 0..len.min(usize::from(u8::MAX)) as u8;
        match self {
            TabId::CustomSearch => v.extend(n(a.searches.len()).map(FilterId::CustomSearch)),
            TabId::CustomExtraction => v.extend(n(a.extractors.len()).map(FilterId::Extractor)),
            TabId::CustomJavaScript => v.extend(n(a.snippets.len()).map(FilterId::Snippet)),
            _ => {}
        }
        v
    }
}

impl FilterId {
    /// The filter's name, with custom searches and extractors named as configured.
    pub fn label_in(self, tab: TabId, t: &Thresholds, a: &Analysis) -> String {
        let named = |names: &[String], i: u8| names.get(usize::from(i)).filter(|n| !n.trim().is_empty()).cloned();
        match self {
            FilterId::CustomSearch(i) => named(&a.searches, i),
            FilterId::Extractor(i) => named(&a.extractors, i),
            FilterId::Snippet(i) => named(&a.snippets, i),
            _ => None,
        }
        .unwrap_or_else(|| self.label(tab, t))
    }
}

impl Analysis {
    /// Records the names of the configured custom searches, extractors and JavaScript extractions.
    pub fn with_custom(mut self, c: &crate::CrawlConfig) -> Analysis {
        self.searches = c.custom_searches.iter().map(|s| s.name.clone()).collect();
        self.extractors = c.extractors.iter().map(|e| e.name.clone()).collect();
        self.snippets = c.snippets.iter().filter(|s| s.kind == SnippetKind::Extraction).map(|s| s.name.clone()).collect();
        self.prompts = c.ai.prompts.iter().map(|p| p.name.clone()).collect();
        self
    }
}

/// Raises each position's width to `lens`' there.
fn widen(widths: &mut Vec<usize>, lens: impl Iterator<Item = usize>) {
    for (i, n) in lens.enumerate() {
        if widths.len() <= i {
            widths.resize(i + 1, 0);
        }
        if let Some(width) = widths.get_mut(i) {
            *width = (*width).max(n);
        }
    }
}

/// The pages that are near duplicates of others: how many, and how alike the closest is.
fn near_duplicates(records: &[PageRecord], options: &AnalysisOptions) -> HashMap<String, (u32, f32)> {
    let mut out: HashMap<String, (u32, f32)> = HashMap::new();
    near_pairs(records, options, |a, b, alike| {
        for p in [a, b] {
            let e = out.entry(p.address.clone()).or_insert((0, 0.0));
            e.0 += 1;
            e.1 = e.1.max(alike);
        }
    });
    out
}

/// Calls `found` with each two pages that are near duplicates ([`AnalysisOptions::duplicate`]) and
/// how alike they are, 0 to 1.
///
/// Only pages that share a band of their MinHash values are compared. The bands are short enough
/// that two pages alike enough always share one, except that a band shared by 500 pages or more
/// is passed over.
pub fn near_pairs<'a>(records: &'a [PageRecord], options: &AnalysisOptions, mut found: impl FnMut(&'a PageRecord, &'a PageRecord, f32)) {
    use crate::html::MINHASH_LEN;
    if !options.duplicates.near {
        return;
    }
    let pages: Vec<&PageRecord> = records.iter().filter(|r| options.checks_content(r) && r.audit.minhash.len() == MINHASH_LEN).collect();
    // With more bands than values that may differ, one band at least has no difference.
    let may_differ = MINHASH_LEN - options.near_needs();
    let rows = [4, 2].into_iter().find(|rows| MINHASH_LEN / rows > may_differ).unwrap_or(1);
    let mut buckets: HashMap<(usize, &[u32]), Vec<usize>> = HashMap::new();
    for (i, p) in pages.iter().enumerate() {
        for band in p.audit.minhash.chunks(rows).enumerate() {
            buckets.entry(band).or_default().push(i);
        }
    }
    // The last page each page was compared with, so no pair is compared twice.
    let mut compared = vec![usize::MAX; pages.len()];
    for (i, p) in pages.iter().enumerate() {
        for band in p.audit.minhash.chunks(rows).enumerate() {
            let Some(group) = buckets.get(&band).filter(|g| g.len() < 500) else { continue };
            for &j in group.iter().filter(|&&j| j > i) {
                if compared.get_mut(j).is_some_and(|last| std::mem::replace(last, i) == i) {
                    continue;
                }
                // Exact duplicates are listed under their own filter.
                let Some(&other) = pages.get(j) else { continue };
                if let Some(Duplicate::Near(alike)) = options.duplicate(p, other) {
                    found(p, other, alike);
                }
            }
        }
    }
}

/// The Flesch band of a reading-ease score.
pub fn readability_band(score: f32) -> &'static str {
    READABILITY.get(readability_rank(score)).map_or("Very Hard", |b| b.1)
}

/// The place of a score's band from the easiest to the hardest, the order the column sorts in.
pub fn readability_rank(score: f32) -> usize {
    READABILITY.iter().take_while(|b| score < b.0).count()
}

/// Each readability band but the hardest, Very Hard, with the lowest score in it.
const READABILITY: [(f32, &str); 6] = [(90.0, "Very Easy"), (80.0, "Easy"), (70.0, "Fairly Easy"), (60.0, "Normal"), (50.0, "Fairly Hard"), (30.0, "Hard")];

/// Every reason an Indexability Status can give. Canonicalised, noindex and Unavailable After can
/// apply together; the status then names each, with a comma between.
pub const NON_INDEXABLE_REASONS: [&str; 10] = [
    "Canonicalised",
    "noindex",
    "Blocked by robots.txt",
    "No Response",
    "Redirected",
    "Client Error",
    "Server Error",
    "Max Page Size Exceeded",
    "Self Referencing Meta Refresh",
    "Unavailable After",
];

/// Whether a search engine may index `r`, and if not, why. What keeps the page from being read at all
/// is the only reason given.
pub fn indexability_of(r: &PageRecord, config: &crate::CrawlConfig) -> (Indexability, String) {
    let refresh = r.meta_refresh.as_deref().is_some_and(|v| refresh_target(v).is_some());
    let reloads = refresh && refreshes_itself(r);
    let sent_on = (refresh && !reloads) || r.http_refresh().is_some() || r.script_redirect.is_some();
    let barred = match r.status_code {
        _ if r.too_large => Some("Max Page Size Exceeded"),
        _ if r.blocked_by_robots || r.robots_disallowed => Some("Blocked by robots.txt"),
        0 => Some("No Response"),
        300..=399 => Some("Redirected"),
        _ if sent_on => Some("Redirected"),
        _ if reloads && config.respect_self_refresh => Some("Self Referencing Meta Refresh"),
        400..=499 => Some("Client Error"),
        500.. => Some("Server Error"),
        _ => None,
    };
    if let Some(why) = barred {
        return (Indexability::NonIndexable, why.into());
    }
    let reasons = [
        (r.canonicals.first().is_some_and(|c| c != &r.address), "Canonicalised"),
        (r.has_directive("noindex") || r.has_directive("none"), "noindex"),
        (r.unavailable_after().is_some_and(|t| t < chrono::Utc::now()), "Unavailable After"),
    ];
    let why: Vec<&str> = reasons.into_iter().filter(|(on, _)| *on).map(|(_, why)| why).collect();
    (if why.is_empty() { Indexability::Indexable } else { Indexability::NonIndexable }, why.join(","))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(addr: &str, title: &str) -> PageRecord {
        let mut r = PageRecord::new(addr.into(), true, 0);
        r.status_code = 200;
        r.kind = ContentKind::Html;
        r.titles = vec![title.into()];
        r
    }

    #[test]
    fn only_a_rendered_page_is_rated_and_green_hosting_lowers_its_co2() {
        let mut p = page("https://a.com/", "A");
        p.transferred_bytes = Some(40_000);
        assert!(page_rating(&p).is_none() && page_co2(&p).is_some(), "its HTML alone isn't the page's weight");
        // Just over the limit of the lowest rating on ordinary hosting.
        p.page_weight = Some(6_000_000);
        let grey = page_co2(&p);
        assert_eq!(page_rating(&p), Some("F"));
        p.green_host = true;
        assert!(page_co2(&p) < grey && page_rating(&p) != Some("F"));
    }

    #[test]
    fn a_page_says_every_reason_it_is_not_indexable_for() {
        let why = |c: &crate::CrawlConfig, change: &dyn Fn(&mut PageRecord)| {
            let mut r = page("https://a.test/live", "Live");
            change(&mut r);
            indexability_of(&r, c).1
        };
        let (c, mut strict) = (crate::CrawlConfig::default(), crate::CrawlConfig::default());
        strict.respect_self_refresh = true;
        let canonical = |r: &mut PageRecord| r.canonicals = vec!["https://a.test/".into()];
        let both = |r: &mut PageRecord| {
            canonical(r);
            r.meta_robots = vec!["noindex".into()];
        };
        assert_eq!(why(&c, &both), "Canonicalised,noindex");
        let missing = |r: &mut PageRecord| {
            both(r);
            r.status_code = 404;
        };
        assert_eq!(why(&c, &missing), "Client Error", "nothing else matters for a page that isn't there");
        let reload = |r: &mut PageRecord| r.meta_refresh = Some("5; url=/live".into());
        assert_eq!((why(&c, &reload), why(&strict, &reload)), (String::new(), "Self Referencing Meta Refresh".into()));
        assert_eq!(why(&c, &|r| r.meta_refresh = Some("0; url=/new".into())), "Redirected");
        assert_eq!(why(&c, &|r| r.meta_refresh = Some("30".into())), "", "a plain reload names no address");
        assert_eq!(why(&c, &|r| r.x_robots_tag = Some("googlebot: noindex".into())), "noindex", "Google's own directives count too");
        for (value, gone) in [
            ("unavailable_after: 2010-06-25", true),
            ("unavailable_after: 25 Jun 2010 15:00:00 PST", true),
            ("noarchive, unavailable_after: Fri, 25 Jun 2010 15:00:00 GMT, nosnippet", true),
            ("googlebot: unavailable_after: Friday, 25-Jun-10 15:00:00 EST", true),
            ("unavailable_after: 2999-01-01T00:00:00Z", false),
            ("unavailable_after: soon", false),
        ] {
            assert_eq!(why(&c, &|r| r.x_robots_tag = Some(value.into())) == "Unavailable After", gone, "{value}");
        }
    }

    #[test]
    fn a_self_referencing_meta_refresh_is_a_redirect_only_until_respected() {
        let mut reload = page("https://a.test/live", "Live");
        reload.meta_refresh = Some("30; URL='/live'".into());
        let mut away = page("https://a.test/old", "Old");
        away.meta_refresh = Some("0; url=https://a.test/new".into());
        let t = Thresholds::default();
        let redirect = |a: &Analysis, r: &PageRecord| matches(TabId::ResponseCodes, FilterId::Response(None, Resp::MetaRefresh), r, a, &t);
        let plain = Analysis::compute(&[], &[], &SitemapInfo::default());
        assert!(redirect(&plain, &reload) && redirect(&plain, &away), "by default every refresh with a URL is listed");
        let opts = AnalysisOptions { respect_self_refresh: true, ..AnalysisOptions::default() };
        let respected = Analysis::compute_with(&[], &[], &[], &SitemapInfo::default(), opts);
        assert!(!redirect(&respected, &reload), "a reload of the page itself is no longer a redirect");
        assert!(redirect(&respected, &away), "a refresh to another page still is");
        assert!(matches(TabId::Directives, FilterId::Refresh, &reload, &respected, &t), "it's still listed as a refresh");
        let mut part = page("https://a.test/live", "Live");
        part.meta_refresh = Some("10; url=#top".into());
        assert!(!redirect(&respected, &part), "a part of the page itself is a reload too");
        let mut based = page("https://a.test/live", "Live");
        based.meta_refresh = Some("0; url=live".into());
        based.base_href = Some("/other/".into());
        assert!(redirect(&respected, &based), "resolved against the page's base, it goes elsewhere");
    }

    #[test]
    fn files_of_any_type_are_in_the_tabs_that_can_be_about_them() {
        let mut image = page("https://a.test/logo.png", "");
        image.kind = ContentKind::Image;
        image.content_type = "image/png".into();
        image.x_robots_tag = Some("noindex".into());
        let (a, t) = (Analysis::compute(&[], &[], &SitemapInfo::default()), Thresholds::default());
        assert!(matches(TabId::Directives, FilterId::Noindex, &image, &a, &t), "its X-Robots-Tag counts");
        for tab in [TabId::Directives, TabId::CustomJavaScript, TabId::Ai, TabId::Validation] {
            assert!(tab.includes(&image), "{}", tab.title());
        }
        assert!(!TabId::Links.includes(&image) && !TabId::PageTitles.includes(&image), "these are about pages");
        image.status_code = 404;
        assert!(!TabId::Directives.includes(&image), "only what answered 2xx");
    }

    #[test]
    fn the_valid_size_limits_follow_the_preferences() {
        let a = Analysis::compute(&[], &[], &SitemapInfo::default());
        let mut doc = page("https://a.test/", "Big");
        doc.size_bytes = 1_500_000;
        let mut t = Thresholds::default();
        let over = |t: &Thresholds| matches(TabId::Validation, FilterId::DocumentOver15Mb, &doc, &a, t);
        assert!(!over(&t), "1.5 MB is within the usual limit");
        t.max_document_mb = 1;
        assert!(over(&t), "and over a lower one");
        assert!(FilterId::DocumentOver15Mb.label(TabId::Validation, &t).contains('1'), "the filter's name says the limit");
    }

    #[test]
    fn paginated_and_non_indexable_pages_are_left_out_when_asked() {
        let first = page("https://a.test/list", "Shoes");
        let mut second = page("https://a.test/list?page=2", "Shoes");
        second.rel_prev = vec![first.address.clone()];
        let mut hidden = page("https://a.test/old", "Old shoes with a title far longer than sixty characters can ever be");
        hidden.indexability = Indexability::NonIndexable;
        let recs = [first.clone(), second.clone(), hidden.clone()];
        let t = Thresholds::default();
        let dup = |a: &Analysis, r: &PageRecord| matches(TabId::PageTitles, FilterId::Duplicate, r, a, &t);
        let plain = Analysis::compute(&recs, &[], &SitemapInfo::default());
        assert!(dup(&plain, &first) && dup(&plain, &second), "a series' pages share a title");
        assert!(matches(TabId::PageTitles, FilterId::OverChars, &hidden, &plain, &t));
        let opts = AnalysisOptions { ignore_non_indexable: true, ignore_paginated: true, ..AnalysisOptions::default() };
        let asked = Analysis::compute_with(&recs, &[], &[], &SitemapInfo::default(), opts);
        assert!(!dup(&asked, &first) && !dup(&asked, &second), "page 2 no longer makes page 1 a duplicate");
        assert!(!matches(TabId::PageTitles, FilterId::OverChars, &hidden, &asked, &t), "a non-indexable page isn't flagged");
        assert!(matches(TabId::PageTitles, FilterId::All, &hidden, &asked, &t), "but it's still listed");
        let low = |a: &Analysis| matches(TabId::Content, FilterId::LowContentPages, &hidden, a, &t);
        assert!(low(&plain) && !low(&asked), "nor for having little content");
        let mut gone = hidden.clone();
        gone.audit.soft_404 = true;
        assert!(matches(TabId::Content, FilterId::Soft404, &gone, &asked, &t), "a soft 404 is reported all the same");
    }

    #[test]
    fn social_filters_look_at_the_basic_tags_with_content() {
        use FilterId as F;
        let shows = |filter: FilterId, tags: &str| {
            let s = crate::html::scan(&format!("<html><head>{tags}</head><body></body></html>"));
            let mut r = page("https://a.test/", "A");
            (r.audit.og, r.audit.x_cards, r.audit.x_cards_by_property) = (s.og, s.x_cards, s.x_cards_by_property);
            r.canonicals = s.canonicals;
            social(filter, &r, &Analysis::default())
        };
        let meta = |by: &str, tags: &[(&str, &str)]| tags.iter().map(|(n, v)| format!("<meta {by}=\"{n}\" content=\"{v}\">")).collect::<String>();
        let og = [("og:url", "https://a.test/"), ("og:title", "T"), ("og:description", "D"), ("og:image", "https://a.test/i.png")];
        let whole = meta("property", &og);
        assert!(!shows(F::MissingOg, &whole) && !shows(F::IncompleteOg, &whole));
        assert!(!shows(F::IncompleteOg, &meta("name", &og)), "name= counts as well");
        assert!(shows(F::MissingOg, &meta("property", &[("og:type", "website")])), "none of the basic four");
        let empty_title = whole.replace("\"T\"", "\"\"");
        assert!(shows(F::IncompleteOg, &empty_title) && !shows(F::MissingOg, &empty_title));
        assert!(!shows(F::MultipleOg, &(whole.clone() + &meta("property", &[("og:locale:alternate", "tr"), ("og:locale:alternate", "de")]))));

        let card = meta("name", &[("twitter:card", "summary_large_image")]);
        assert!(shows(F::IncompleteX, &card));
        assert!(!shows(F::IncompleteX, &(card + &whole)), "Open Graph fills in for the other card tags");

        assert!(!shows(F::NonCanonicalOgUrl, &whole.replace("https://a.test/\"", "https://b.test/\"")), "no canonical to compare with");
        let canonical = |to: &str| format!("{whole}<link rel=\"canonical\" href=\"{to}\">");
        assert!(!shows(F::NonCanonicalOgUrl, &canonical("https://a.test/")) && shows(F::NonCanonicalOgUrl, &canonical("https://a.test/b")));
    }

    #[test]
    fn javascript_filters_compare_the_original_html_with_the_rendered_one() {
        let a = Analysis::compute(&[], &[], &SitemapInfo::default());
        let t = Thresholds::default();
        let hit = |r: &PageRecord, f| matches(TabId::JavaScript, f, r, &a, &t);
        let mut r = page("https://a.test/", "Rendered title");
        r.meta_robots = vec!["index".into()];
        // Without rendering nothing can differ.
        assert!(!hit(&r, FilterId::TitleJsOnly) && !hit(&r, FilterId::NoindexOnlyHtml));
        r.js = Some(Box::new(crate::JsAudit { raw_meta_robots: vec!["noindex, follow".into()], ..crate::JsAudit::default() }));
        assert!(hit(&r, FilterId::TitleJsOnly) && !hit(&r, FilterId::TitleJsUpdated));
        assert!(hit(&r, FilterId::NoindexOnlyHtml) && !hit(&r, FilterId::NofollowOnlyHtml));
        r.js = Some(Box::new(crate::JsAudit { raw_titles: vec!["Server title".into()], ..crate::JsAudit::default() }));
        assert!(hit(&r, FilterId::TitleJsUpdated) && !hit(&r, FilterId::TitleJsOnly));
    }

    fn with_body(addr: &str, body: &str) -> PageRecord {
        let s = crate::html::scan(&format!("<html><body>{body}</body></html>"));
        let mut r = page(addr, addr);
        r.hash = s.text_hash;
        r.audit.minhash = s.minhash;
        r.audit.ids = s.ids;
        r
    }

    #[test]
    fn pages_that_differ_in_a_word_are_near_duplicates_and_others_are_not() {
        let words: Vec<String> = (0..300).map(|i| format!("word{i}")).collect();
        let text = words.join(" ");
        let changed = text.replace("word150", "other");
        let different: String = (0..300).map(|i| format!("thing{i} ")).collect();
        let recs = vec![with_body("https://a.test/1", &text), with_body("https://a.test/2", &changed), with_body("https://a.test/3", &different)];
        let near = near_duplicates(&recs, &AnalysisOptions::default());
        assert!(near.contains_key("https://a.test/1") && near.contains_key("https://a.test/2"));
        assert!(!near.contains_key("https://a.test/3"));
    }

    #[test]
    fn the_duplicate_settings_decide_what_the_content_filters_show() {
        use crate::config::DuplicateChecks;
        // About half of the two texts' five-word runs are shared.
        let text = |other: usize| (0..300).map(|i| if i < other { format!("other{i} ") } else { format!("word{i} ") }).collect::<String>();
        let mut recs = vec![with_body("https://a.test/1", &text(0)), with_body("https://a.test/2", &text(100)), with_body("https://a.test/copy", &text(0))];
        recs[2].indexability = Indexability::NonIndexable;
        let shown = |filter, duplicates: DuplicateChecks| {
            let a = Analysis::compute_with(&recs, &[], &[], &SitemapInfo::default(), AnalysisOptions { duplicates, ..AnalysisOptions::default() });
            let t = Thresholds::default();
            recs.iter().filter(|r| matches(TabId::Content, filter, r, &a, &t)).map(|r| r.address.trim_start_matches("https://a.test/")).collect::<Vec<_>>()
        };
        let (near, exact) = (FilterId::NearDuplicates, FilterId::ExactDuplicates);
        let checks = DuplicateChecks { indexable_only: false, ..DuplicateChecks::default() };
        let at = |near_threshold| DuplicateChecks { near_threshold, indexable_only: false, ..DuplicateChecks::default() };
        assert_eq!(shown(near, checks.clone()), [""; 0], "too different for 90%");
        assert_eq!(shown(near, at(30)), ["1", "2", "copy"], "but not for 30%");
        assert_eq!(shown(near, DuplicateChecks { near: false, ..at(30) }), [""; 0], "switched off");
        assert_eq!(shown(near, DuplicateChecks { indexable_only: true, ..at(30) }), ["1", "2"]);
        assert_eq!(shown(exact, checks.clone()), ["1", "copy"]);
        assert_eq!(shown(exact, DuplicateChecks { indexable_only: true, ..checks }), [""; 0], "the copy isn't indexable");
    }

    #[test]
    fn no_near_duplicate_is_missed_at_any_threshold() {
        use crate::html::MINHASH_LEN;
        for near_threshold in 1..=100 {
            let duplicates = crate::config::DuplicateChecks { near_threshold, ..Default::default() };
            let options = AnalysisOptions { duplicates, ..AnalysisOptions::default() };
            let mut recs = [page("https://a.test/1", "a"), page("https://a.test/2", "b")];
            for (n, r) in recs.iter_mut().enumerate() {
                r.hash = n as u64 + 1;
                r.audit.minhash = vec![7; MINHASH_LEN];
            }
            // As many different values as allowed, spread over as many bands as they can be.
            let spread = (0..4).flat_map(|first| (first..MINHASH_LEN).step_by(4));
            for k in spread.take(MINHASH_LEN - options.near_needs()) {
                recs[1].audit.minhash[k] = 8;
            }
            assert_eq!(near_duplicates(&recs, &options).len(), 2, "at {near_threshold}%");
            if let Some(v) = recs[1].audit.minhash.iter_mut().find(|v| **v == 7) {
                *v = 8;
            }
            assert!(near_duplicates(&recs, &options).is_empty(), "one value more at {near_threshold}%");
        }
    }

    #[test]
    fn a_link_to_a_missing_bookmark_is_broken() {
        let mut from = with_body("https://a.test/from", "<a href='/to#here'>x</a>");
        from.audit.bookmarks = vec![("https://a.test/to".into(), "here".into()), ("https://a.test/ok".into(), "there".into())];
        let to = with_body("https://a.test/to", "<p id='elsewhere'>y</p>");
        let ok = with_body("https://a.test/ok", "<p id='there'>z</p>");
        let flags = crosspage::compute(&[from, to, ok], &[], &[], &SitemapInfo::default(), &crosspage::default_non_descriptive_anchors());
        assert!(flags["https://a.test/from"].broken_bookmark);
    }

    #[test]
    fn duplicate_titles_show_under_duplicate_only_when_shared() {
        let recs = vec![page("https://a/1", "Same"), page("https://a/2", "Same"), page("https://a/3", "Other")];
        let a = Analysis::compute(&recs, &[], &SitemapInfo::default());
        let t = Thresholds::default();
        let dup: Vec<_> = recs.iter().filter(|r| matches(TabId::PageTitles, FilterId::Duplicate, r, &a, &t)).collect();
        assert_eq!(dup.len(), 2);
    }

    #[test]
    fn a_title_longer_than_the_threshold_is_over() {
        let t = Thresholds::default();
        let long = page("https://a/1", &"x".repeat(t.title_over_chars + 1));
        let short = page("https://a/2", "short");
        let a = Analysis::compute(&[], &[], &SitemapInfo::default());
        assert!(matches(TabId::PageTitles, FilterId::OverChars, &long, &a, &t));
        assert!(!matches(TabId::PageTitles, FilterId::OverChars, &short, &a, &t));
    }

    #[test]
    fn images_are_judged_by_where_they_come_from_and_how_large_they_are_shown() {
        use crate::page::ShownSize;
        let image = |name: &str| {
            let mut r = page(&format!("https://a.test/{name}"), "");
            (r.kind, r.status_code, r.size_bytes, r.image_size) = (ContentKind::Image, 200, 10_000, Some((100, 100)));
            r
        };
        let mut gone = image("gone.png");
        gone.status_code = 404;
        let records = [image("background.png"), image("large.png"), image("close.png"), image("stretched.png"), image("unknown.png"), gone];
        let used = |name: &str, display| LinkRecord {
            shown: Some(Box::new(ShownSize { display, ..Default::default() })),
            ..LinkRecord::declared("https://a.test/", &format!("https://a.test/{name}"), LinkKind::Image)
        };
        let loaded = |name: &str| LinkRecord {
            origin: LinkOrigin::Dynamic,
            ..LinkRecord::declared("https://a.test/", &format!("https://a.test/{name}"), LinkKind::Misc)
        };
        let links = [
            loaded("background.png"),
            loaded("gone.png"),
            // Fine on one page, twice as wide and high as needed on another.
            used("large.png", Some((100, 100))),
            used("large.png", Some((50, 50))),
            used("close.png", Some((90, 90))),
            used("stretched.png", Some((200, 200))),
            used("unknown.png", None),
        ];
        let a = Analysis::compute(&records, &links, &Default::default());
        let shown = |f| -> Vec<&str> {
            let wanted = |r: &&PageRecord| matches(TabId::Images, f, r, &a, &Thresholds::default());
            records.iter().filter(wanted).map(|r| r.address.trim_start_matches("https://a.test/")).collect()
        };
        assert_eq!(shown(FilterId::BackgroundImages), ["background.png"]);
        assert_eq!(shown(FilterId::WrongSizeImages), ["large.png", "stretched.png"]);
        assert!(shown(FilterId::MissingAltAttribute).iter().all(|n| *n != "background.png"), "no img tag, so no alt text to miss");
    }

    #[test]
    fn a_page_a_script_leads_away_from_is_a_redirect_with_its_own_status() {
        let mut r = page("https://a.test/old", "old");
        (r.status_code, r.script_redirect) = (200, Some("https://a.test/new".into()));
        let a = Analysis::compute(std::slice::from_ref(&r), &[], &Default::default());
        let shown = |k| matches(TabId::ResponseCodes, FilterId::Response(None, k), &r, &a, &Thresholds::default());
        assert!(shown(Resp::ScriptRedirect) && !shown(Resp::MetaRefresh));
        assert_eq!(indexability_of(&r, &Default::default()), (Indexability::NonIndexable, "Redirected".into()));
        assert_eq!(
            (crate::Column::RedirectUrl.value(&r, &a), crate::Column::RedirectType.value(&r, &a)),
            ("https://a.test/new".into(), "JavaScript Redirect".into())
        );
    }
}
