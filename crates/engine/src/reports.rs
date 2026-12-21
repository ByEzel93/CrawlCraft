//! The Reports menu: tables made from the whole crawl (chains, pagination, social images, insecure
//! content, summaries), written as CSV. The window and `crawlcraft-cli` share them.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Write;
use std::path::Path;

use crawlcraft_core::a11y::{self, Outcome};
use crawlcraft_core::columns::{Many, Part};
use crawlcraft_core::crosspage::{HreflangCheck, hreflang_checks};
use crawlcraft_core::page::Hreflang;
use crawlcraft_core::pagespeed::{Audit, PageSpeed, Row, Saved};
use crawlcraft_core::structured::{Finding, Problem, Severity};
use crawlcraft_core::tabs::{Column, near_pairs};
use crawlcraft_core::{Analysis, AnalysisOptions, CrawlConfig, Duplicate, FilterId, Indexability, LinkKind, LinkRecord, PageRecord, TabId, Thresholds};

use crate::LinkRow;
use crate::chains::{self, Follow, Pick};
use crate::export::{BOM, field, shown};
use crate::issues::{self, Priority};
use crate::multi::tab_id;
use crate::overview::FilterCounts;
use crate::session::{CrawlData, replace_file};

/// One report of the Reports menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Report {
    AllRedirects,
    RedirectChains,
    RedirectCanonicalChains,
    RedirectsToError,
    CanonicalChains,
    NonIndexableCanonicals,
    Non200Pagination,
    UnlinkedPagination,
    AllHreflang,
    Non200Hreflang,
    UnlinkedHreflang,
    MissingReturnLinks,
    InconsistentReturnLinks,
    NonCanonicalReturnLinks,
    NoindexReturnLinks,
    StructuredErrorsSummary,
    StructuredErrors,
    StructuredItems,
    StructuredParseErrors,
    RichResultsSummary,
    RichResults,
    Non200OgImages,
    Non200XImages,
    InsecureContent,
    SerpSummary,
    OrphanPages,
    AllIssues,
    ConsoleLogSummary,
    PageSpeedOpportunities,
    CssCoverage,
    JavaScriptCoverage,
    /// What one PageSpeed audit found on the pages that fail it.
    PageSpeed(Audit),
    PageSpeedErrors,
    TargetSize,
    AccessibilitySummary,
    HttpHeaderSummary,
    CookieSummary,
    Segments,
    LanguageErrors,
    LanguageErrorsSummary,
}

impl Report {
    pub const ALL: [Report; 58] = [
        Report::AllRedirects,
        Report::RedirectChains,
        Report::RedirectCanonicalChains,
        Report::RedirectsToError,
        Report::CanonicalChains,
        Report::NonIndexableCanonicals,
        Report::Non200Pagination,
        Report::UnlinkedPagination,
        Report::AllHreflang,
        Report::Non200Hreflang,
        Report::UnlinkedHreflang,
        Report::MissingReturnLinks,
        Report::InconsistentReturnLinks,
        Report::NonCanonicalReturnLinks,
        Report::NoindexReturnLinks,
        Report::StructuredErrorsSummary,
        Report::StructuredErrors,
        Report::StructuredItems,
        Report::StructuredParseErrors,
        Report::RichResultsSummary,
        Report::RichResults,
        Report::Non200OgImages,
        Report::Non200XImages,
        Report::InsecureContent,
        Report::SerpSummary,
        Report::OrphanPages,
        Report::AllIssues,
        Report::ConsoleLogSummary,
        Report::PageSpeedOpportunities,
        Report::CssCoverage,
        Report::JavaScriptCoverage,
        Report::PageSpeed(Audit::MinifyCss),
        Report::PageSpeed(Audit::MinifyJavaScript),
        Report::PageSpeed(Audit::UnusedCss),
        Report::PageSpeed(Audit::UnusedJavaScript),
        Report::PageSpeed(Audit::JavaScriptTime),
        Report::PageSpeed(Audit::MainThread),
        Report::PageSpeed(Audit::NetworkPayload),
        Report::PageSpeed(Audit::LayoutShifts),
        Report::PageSpeed(Audit::DocumentLatency),
        Report::PageSpeed(Audit::DomSize),
        Report::PageSpeed(Audit::FontDisplay),
        Report::PageSpeed(Audit::ImageDelivery),
        Report::PageSpeed(Audit::LegacyJavaScript),
        Report::PageSpeed(Audit::DependencyTree),
        Report::PageSpeed(Audit::RenderBlocking),
        Report::PageSpeed(Audit::CacheLifetimes),
        Report::PageSpeed(Audit::LcpDiscovery),
        Report::PageSpeed(Audit::ForcedReflow),
        Report::PageSpeed(Audit::DuplicatedJavaScript),
        Report::PageSpeedErrors,
        Report::TargetSize,
        Report::AccessibilitySummary,
        Report::HttpHeaderSummary,
        Report::CookieSummary,
        Report::Segments,
        Report::LanguageErrors,
        Report::LanguageErrorsSummary,
    ];

    /// The id used by the CLI, command ids and file names.
    pub fn id(self) -> &'static str {
        match self {
            Report::AllRedirects => "all_redirects",
            Report::RedirectChains => "redirect_chains",
            Report::RedirectCanonicalChains => "redirect_and_canonical_chains",
            Report::RedirectsToError => "redirects_to_error",
            Report::CanonicalChains => "canonical_chains",
            Report::NonIndexableCanonicals => "non_indexable_canonicals",
            Report::Non200Pagination => "non_200_pagination_urls",
            Report::UnlinkedPagination => "unlinked_pagination_urls",
            Report::AllHreflang => "all_hreflang_urls",
            Report::Non200Hreflang => "non_200_hreflang_urls",
            Report::UnlinkedHreflang => "unlinked_hreflang_urls",
            Report::MissingReturnLinks => "hreflang_missing_return_links",
            Report::InconsistentReturnLinks => "hreflang_inconsistent_language_return_links",
            Report::NonCanonicalReturnLinks => "hreflang_non_canonical_return_links",
            Report::NoindexReturnLinks => "hreflang_noindex_return_links",
            Report::StructuredErrorsSummary => "structured_data_validation_summary",
            Report::StructuredErrors => "structured_data_validation",
            Report::StructuredItems => "structured_data_items",
            Report::StructuredParseErrors => "structured_data_parse_errors",
            Report::RichResultsSummary => "rich_result_features_summary",
            Report::RichResults => "rich_result_features",
            Report::Non200OgImages => "non_200_og_image_urls",
            Report::Non200XImages => "non_200_x_card_image_urls",
            Report::InsecureContent => "insecure_content",
            Report::SerpSummary => "serp_summary",
            Report::OrphanPages => "orphan_pages",
            Report::AllIssues => "all_issues",
            Report::ConsoleLogSummary => "javascript_console_log_summary",
            Report::PageSpeedOpportunities => "pagespeed_opportunities_summary",
            Report::CssCoverage => "css_coverage_summary",
            Report::JavaScriptCoverage => "javascript_coverage_summary",
            Report::PageSpeed(a) => a.report(),
            Report::PageSpeedErrors => "pagespeed_request_errors",
            Report::TargetSize => "target_size",
            Report::AccessibilitySummary => "accessibility_violations_summary",
            Report::HttpHeaderSummary => "http_header_summary",
            Report::CookieSummary => "cookie_summary",
            Report::Segments => "segments_overview",
            Report::LanguageErrors => "spelling_and_grammar_errors",
            Report::LanguageErrorsSummary => "spelling_and_grammar_errors_summary",
        }
    }

    /// Whether it needs answers of the PageSpeed API.
    pub fn needs_pagespeed(self) -> bool {
        use Report as R;
        matches!(self, R::PageSpeedOpportunities | R::CssCoverage | R::JavaScriptCoverage | R::PageSpeed(_) | R::PageSpeedErrors)
    }

    pub fn from_id(id: &str) -> Option<Report> {
        Report::ALL.into_iter().find(|r| r.id() == id)
    }

    /// The menu label, in English (the translation key).
    pub fn title(self) -> &'static str {
        match self {
            Report::AllRedirects => "All Redirects",
            Report::RedirectChains => "Redirect Chains",
            Report::RedirectCanonicalChains => "Redirect & Canonical Chains",
            Report::RedirectsToError => "Redirects to Error",
            Report::CanonicalChains => "Canonical Chains",
            Report::NonIndexableCanonicals => "Non-Indexable Canonicals",
            Report::Non200Pagination => "Non-200 Pagination URLs",
            Report::UnlinkedPagination => "Unlinked Pagination URLs",
            Report::AllHreflang => "All hreflang URLs",
            Report::Non200Hreflang => "Non-200 hreflang URLs",
            Report::UnlinkedHreflang => "Unlinked hreflang URLs",
            Report::MissingReturnLinks => "Missing Return Links",
            Report::InconsistentReturnLinks => "Inconsistent Language & Region Return Links",
            Report::NonCanonicalReturnLinks => "Non Canonical Return Links",
            Report::NoindexReturnLinks => "Noindex Return Links",
            Report::StructuredErrorsSummary => "Validation Errors & Warnings Summary",
            Report::StructuredErrors => "Validation Errors & Warnings",
            Report::StructuredItems => "All Items and Properties",
            Report::StructuredParseErrors => "Parse Errors",
            Report::RichResultsSummary => "Rich Result Features Summary",
            Report::RichResults => "Rich Result Features",
            Report::Non200OgImages => "Non-200 OG Image URLs",
            Report::Non200XImages => "Non-200 X Card Image URLs",
            Report::InsecureContent => "Insecure Content",
            Report::SerpSummary => "SERP Summary",
            Report::OrphanPages => "Orphan Pages",
            Report::AllIssues => "All Issues",
            Report::ConsoleLogSummary => "Javascript Console Log Summary",
            Report::PageSpeedOpportunities => "PageSpeed Opportunities Summary",
            Report::CssCoverage => "CSS Coverage Summary",
            Report::JavaScriptCoverage => "JavaScript Coverage Summary",
            Report::PageSpeed(a) => a.label(),
            Report::PageSpeedErrors => "Request Errors",
            Report::TargetSize => "Target Size",
            Report::AccessibilitySummary => "Accessibility Violations Summary",
            Report::HttpHeaderSummary => "HTTP Header Summary",
            Report::CookieSummary => "Cookie Summary",
            Report::Segments => "Segments Overview",
            Report::LanguageErrors => "Spelling & Grammar Errors",
            Report::LanguageErrorsSummary => "Spelling & Grammar Errors Summary",
        }
    }
}

/// A report's rows under its column names.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Table {
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

impl Table {
    pub(crate) fn new(headers: &[&str]) -> Table {
        Table { headers: headers.iter().map(|h| h.to_string()).collect(), rows: Vec::new() }
    }
}

/// A table of the lower window, for the pages it's shown for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DetailTable {
    BlockedResources,
    AllResources,
    Headers,
    Cookies,
    Console,
    Duplicates,
    Similar,
    StructuredData,
    Accessibility,
}

impl DetailTable {
    /// A file name for it.
    pub fn id(self) -> &'static str {
        match self {
            DetailTable::BlockedResources => "blocked_resources",
            DetailTable::AllResources => "all_resources",
            DetailTable::Headers => "http_headers",
            DetailTable::Cookies => "cookies",
            DetailTable::Console => "chrome_console_log",
            DetailTable::Duplicates => "duplicates",
            DetailTable::Similar => "semantic_similarity",
            DetailTable::StructuredData => "structured_data_details",
            DetailTable::Accessibility => "accessibility_details",
        }
    }

    pub fn build(self, d: &CrawlData, options: &AnalysisOptions, urls: &[String]) -> Table {
        let pages = || urls.iter().filter_map(|u| d.get(u));
        match self {
            DetailTable::BlockedResources | DetailTable::AllResources => {
                Table { rows: pages().flat_map(|r| page_resources(r, self == DetailTable::AllResources).rows).collect(), ..Table::new(&RESOURCE_HEADERS) }
            }
            DetailTable::Headers => headers_of(pages()),
            DetailTable::Cookies => cookies_of(pages()),
            DetailTable::Console => console_of(pages(), false),
            DetailTable::Duplicates => duplicates(d, options, urls, usize::MAX),
            DetailTable::Similar => similar(d, options, urls),
            DetailTable::StructuredData => structured_items(d, |r| urls.contains(&r.address)),
            DetailTable::Accessibility => accessibility_of(&pages().collect::<Vec<_>>()),
        }
    }
}

/// What these pages break of the accessibility rules, or what a person has to check, and where.
fn accessibility_of(pages: &[&PageRecord]) -> Table {
    let mut t = Table::new(&["Address", "Result", "Issue", "Guidelines", "Impact", "Location on Page", "Elements Not Listed", "Help"]);
    for (outcome, rules) in a11y::outcomes(pages.iter().copied()).into_iter().filter(|(o, _)| matches!(o, Outcome::Fail | Outcome::Incomplete)) {
        for i in rules {
            let Some(rule) = a11y::RULES.get(usize::from(i)) else { continue };
            t.rows.extend(a11y::places(pages.iter().copied(), outcome, i, usize::MAX).into_iter().map(|p| {
                let more = if p.more > 0 { p.more.to_string() } else { String::new() };
                let [label, level, impact] = [rule.label, rule.level.label(), rule.impact.label()].map(str::to_string);
                vec![p.address, outcome.label().into(), label, level, impact, p.selector.unwrap_or_default(), more, rule.help()]
            }));
        }
    }
    t
}

/// A page's request headers, or its response headers after its status.
pub fn page_headers(r: &PageRecord, response: bool) -> Vec<(String, String)> {
    if !response {
        return r.request_headers.to_vec();
    }
    let shown = r.shown_headers();
    let status = [("Status".into(), r.status.clone()), ("Status Code".into(), r.status_code.to_string())];
    status.into_iter().filter(|_| !shown.is_empty()).chain(shown.iter().cloned()).collect()
}

fn headers_of<'a>(pages: impl Iterator<Item = &'a PageRecord>) -> Table {
    let mut t = Table::new(&["Address", "Message", "Header Name", "Header Value"]);
    for r in pages {
        for (response, message) in [(false, "Request"), (true, "Response")] {
            t.rows.extend(page_headers(r, response).into_iter().map(|(name, value)| vec![r.address.clone(), message.into(), name, value]));
        }
    }
    t
}

/// The column names of [`cookies_of`], in English.
pub const COOKIE_HEADERS: [&str; 9] = ["Address", "Cookie Name", "Cookie Value", "Domain", "Path", "Expiry", "Secure", "HttpOnly", "SameSite"];

/// The cookies the responses of these pages set.
pub fn cookies_of<'a>(pages: impl IntoIterator<Item = &'a PageRecord>) -> Table {
    let mut t = Table::new(&COOKIE_HEADERS);
    for r in pages {
        for k in r.cookies() {
            t.rows.push(vec![r.address.clone(), k.name, k.value, k.domain, k.path, k.expiry, yes_no(k.secure), yes_no(k.http_only), k.same_site]);
        }
    }
    t
}

/// The column names of [`console_of`], in English.
pub const CONSOLE_HEADERS: [&str; 6] = ["Level", "Description", "Occurrences", "Stack Trace", "Issue URL", "Address"];

/// The console entries of these pages, or only those that tell of a problem.
pub fn console_of<'a>(pages: impl IntoIterator<Item = &'a PageRecord>, problems: bool) -> Table {
    let mut t = Table::new(&CONSOLE_HEADERS);
    for r in pages {
        let found = r.js.iter().flat_map(|j| &j.console).filter(|e| !problems || matches!(e.level.as_str(), "error" | "warning" | "issue"));
        t.rows
            .extend(found.map(|e| vec![e.level_name().into(), e.text.clone(), e.occurrences().to_string(), e.stack.clone(), e.url.clone(), r.address.clone()]));
    }
    t
}

/// The column names of [`page_resources`], in English.
pub const RESOURCE_HEADERS: [&str; 6] = ["Resource", "Status Code", "Status", "Size (Bytes)", "Transferred (Bytes)", "Content Type"];

/// The files a page asked for while it was rendered: `all`, or those it did without.
pub fn page_resources(r: &PageRecord, all: bool) -> Table {
    let js = r.js.iter().flat_map(|j| j.resources.iter().filter(move |f| all || f.blocked()));
    let row = |f: &crawlcraft_core::Resource| {
        let n = |n: u64| n.to_string();
        vec![f.url.clone(), n(f.status_code.into()), f.status.clone(), n(f.size), n(f.transferred), f.content_type.clone()]
    };
    // A crawl saved by an earlier version only has the addresses.
    let old = r.js.iter().flat_map(|j| &j.failed_urls).map(|u| [vec![u.clone()], vec![String::new(); 5]].concat());
    Table { rows: js.map(row).chain(old).collect(), ..Table::new(&RESOURCE_HEADERS) }
}

/// How the crawl came to `url`: the links to it from the pages a level above, then the links to
/// those, and so on up to a page the crawl began with. There's an empty row between two levels.
/// A page no such link leads to (one from a sitemap, say) has the links of every page that leads
/// there, whatever their depth.
pub fn crawl_path(d: &CrawlData, url: &str) -> Table {
    let mut inlinks: HashMap<&str, Vec<&LinkRecord>> = HashMap::new();
    for l in d.links.iter().filter(|l| l.crawlable()) {
        inlinks.entry(&l.to).or_default().push(l);
    }
    let to = |page: &str| inlinks.get(page).into_iter().flatten().copied();
    // What a redirect leads to is at the depth of the URL that redirected.
    let above = |l: &LinkRecord| {
        let (Some(from), Some(to)) = (d.crawled(&l.from), d.crawled(&l.to)) else { return false };
        let redirects = l.kind.redirects();
        from.crawl_depth + u32::from(!redirects) == to.crawl_depth
    };
    let orphan = d.crawled(url).is_some_and(|r| r.crawl_depth > 0) && !to(url).any(above);
    let (mut seen, mut pages) = (HashSet::from([url]), vec![url]);
    let mut levels: Vec<Vec<&LinkRecord>> = Vec::new();
    while !pages.is_empty() {
        let links: Vec<&LinkRecord> = pages.iter().flat_map(|page| to(page)).filter(|l| !seen.contains(l.from.as_str()) && (orphan || above(l))).collect();
        pages = links.iter().map(|l| l.from.as_str()).filter(|from| seen.insert(from)).collect();
        if !links.is_empty() {
            levels.push(links);
        }
    }
    let mut table = Table::new(&[
        if orphan { "Orphan Depth" } else { "Crawl Depth" },
        "Type",
        "Source",
        "Destination",
        "Alt Text",
        "Anchor",
        "Status Code",
        "Status",
        "Follow",
    ]);
    let last = levels.len();
    for (i, links) in levels.iter().enumerate() {
        if i > 0 {
            table.rows.push(Vec::new());
        }
        table.rows.extend(links.iter().map(|l| {
            let depth = if orphan { (last - i - 1).to_string() } else { d.crawled(&l.from).map(|r| r.crawl_depth.to_string()).unwrap_or_default() };
            let mut row = vec![depth];
            let shown = LinkRow::new(d, l);
            row.extend(["Type", "From", "To", "Alt Text", "Anchor Text", "Status Code", "Status", "Follow"].map(|c| shown.named(c).to_string()));
            row
        }));
    }
    table
}

/// The column names of [`duplicates`], in English.
pub const DUPLICATE_HEADERS: [&str; 6] = ["Address", "Duplicate Address", "Similarity", "Indexability", "Indexability Status", "Type"];

/// The pages whose content is the same as or close to that of each of `urls`, the closest first, at
/// most `most` of them. The indexability is the duplicate's.
pub fn duplicates(d: &CrawlData, options: &AnalysisOptions, urls: &[String], most: usize) -> Table {
    /// The most pages compared with every other; for more, the pairs are found as for the Content tab.
    const ONE_BY_ONE: usize = 20;
    let chosen: Vec<&PageRecord> = urls.iter().filter_map(|u| d.get(u)).collect();
    let mut same: Vec<[&PageRecord; 2]> = Vec::new();
    let mut near: Vec<(f32, [&PageRecord; 2])> = Vec::new();
    if chosen.len() <= ONE_BY_ONE {
        for a in &chosen {
            for b in d.records.iter().filter(|b| b.address != a.address) {
                match options.duplicate(a, b) {
                    Some(Duplicate::Exact) => same.push([a, b]),
                    Some(Duplicate::Near(alike)) => near.push((alike, [a, b])),
                    None => {}
                }
            }
        }
    } else {
        let mut by_hash: HashMap<u64, Vec<&PageRecord>> = HashMap::new();
        for r in d.records.iter() {
            by_hash.entry(r.hash).or_default().push(r);
        }
        let alike = |a: &PageRecord, b: &PageRecord| a.address != b.address && options.duplicate(a, b) == Some(Duplicate::Exact);
        let pairs = chosen.iter().filter(|a| a.hash != 0).flat_map(|a| by_hash.get(&a.hash).into_iter().flatten().filter(|b| alike(a, b)).map(|b| [*a, *b]));
        same.extend(pairs.take(most));
        let chosen: HashSet<&str> = chosen.iter().map(|r| r.address.as_str()).collect();
        near_pairs(&d.records, options, |a, b, alike| {
            near.extend([[a, b], [b, a]].into_iter().filter(|p| chosen.contains(p[0].address.as_str())).map(|p| (alike, p)));
        });
    }
    near.sort_by(|a, b| b.0.total_cmp(&a.0));
    let row = |[a, b]: [&PageRecord; 2], alike: f32, kind: &str| {
        vec![a.address.clone(), b.address.clone(), format!("{:.0}%", alike * 100.0), b.indexability.label().into(), b.indexability_status.clone(), kind.into()]
    };
    let same = same.into_iter().map(|p| row(p, 1.0, "Exact Duplicates"));
    let near = near.into_iter().map(|(alike, p)| row(p, alike, "Near Duplicates"));
    Table { rows: same.chain(near).take(most).collect(), ..Table::new(&DUPLICATE_HEADERS) }
}

pub const SIMILAR_HEADERS: [&str; 5] = ["Address", "Closest Semantically Similar Address", "Semantic Similarity Score", "Indexability", "Indexability Status"];

/// The pages alike in meaning to each of `urls`, the closest first. The indexability is the other's.
pub fn similar(d: &CrawlData, options: &AnalysisOptions, urls: &[String]) -> Table {
    let mut t = Table::new(&SIMILAR_HEADERS);
    for (page, others) in options.embeddings.similar_to(&d.records, urls) {
        t.rows.extend(others.into_iter().map(|(other, score)| {
            vec![page.address.clone(), other.address.clone(), format!("{score:.6}"), other.indexability.label().into(), other.indexability_status.clone()]
        }));
    }
    t
}

/// Builds `report` from the crawl.
pub fn build(report: Report, d: &CrawlData, a: &Analysis, config: &CrawlConfig, counts: &FilterCounts) -> Table {
    use Report as R;
    let th = &config.thresholds;
    match report {
        R::AllRedirects => chains::table(d, Follow::Redirects, Pick::Any),
        R::RedirectChains => chains::table(d, Follow::Redirects, Pick::Chains),
        R::RedirectCanonicalChains => chains::table(d, Follow::Both, Pick::Chains),
        R::RedirectsToError => chains::table(d, Follow::Redirects, Pick::Errors),
        R::CanonicalChains => chains::table(d, Follow::Canonicals, Pick::Chains),
        R::NonIndexableCanonicals => non_indexable_canonicals(d),
        R::Non200Pagination => pagination(d, false),
        R::UnlinkedPagination => pagination(d, true),
        R::AllHreflang => hreflang(d, &["Source", "hreflang Alternate", "hreflang"], |r, h, _| Some(vec![r.address.clone(), h.url.clone(), h.code.clone()])),
        R::Non200Hreflang => hreflang_targets(d, |c| c.non_200),
        R::UnlinkedHreflang => hreflang_targets(d, |c| c.unlinked),
        R::MissingReturnLinks => {
            let headers = ["URL Missing Return Link", "URL Not Returning Link", "Expected Link", "Response Code", "hreflang"];
            hreflang(d, &headers, |r, h, c| {
                c.missing_return.then(|| vec![r.address.clone(), h.url.clone(), r.canonical_address().into(), r.status_code.to_string(), own_code(r)])
            })
        }
        R::InconsistentReturnLinks => {
            let headers = [
                "URL with Inconsistent Language Return Link",
                "URL Target",
                "URL Returning with Inconsistent Language",
                "Expected Language",
                "Actual Language",
            ];
            hreflang(d, &headers, |r, h, c| {
                c.inconsistent_return.map(|actual| vec![r.address.clone(), r.canonical_address().into(), h.url.clone(), own_code(r), actual.into()])
            })
        }
        R::NonCanonicalReturnLinks => hreflang(d, &["URL", "Non Canonical Return Link URL", "Canonical"], |r, h, c| {
            c.non_canonical_return.then(|| vec![r.address.clone(), h.url.clone(), r.canonical_address().into()])
        }),
        R::NoindexReturnLinks => {
            hreflang(d, &["URL", "Noindex URL", "Language"], |r, h, c| c.noindex_return.then(|| vec![r.address.clone(), h.url.clone(), h.code.clone()]))
        }
        R::StructuredErrorsSummary => structured_summary(d),
        R::StructuredErrors => structured_errors(d),
        R::StructuredItems => structured_items(d, |_| true),
        R::StructuredParseErrors => parse_errors(d),
        R::RichResultsSummary => rich_summary(d),
        R::RichResults => rich_results(d),
        R::Non200OgImages => social_images(d, |r| &r.audit.og_images),
        R::Non200XImages => social_images(d, |r| &r.audit.x_images),
        R::InsecureContent => insecure(d),
        R::SerpSummary => serp(d, a),
        R::OrphanPages => orphans(d, a, th),
        R::AllIssues => all_issues(config, counts),
        R::ConsoleLogSummary => console(d),
        R::PageSpeedOpportunities => opportunities(d),
        R::CssCoverage => coverage(d, Audit::UnusedCss),
        R::JavaScriptCoverage => coverage(d, Audit::UnusedJavaScript),
        R::PageSpeed(audit) => pagespeed_audit(d, audit),
        R::PageSpeedErrors => pagespeed_errors(d),
        R::TargetSize => target_size(d),
        R::AccessibilitySummary => accessibility(d, counts, config),
        R::HttpHeaderSummary => headers(d),
        R::CookieSummary => cookies(d),
        R::LanguageErrors => crate::proofing::errors_table(d.records.iter()),
        R::LanguageErrorsSummary => crate::proofing::summary_table(&d.records),
        R::Segments => crate::segments::table(&d.records, a, config, crate::segments::View::Overview),
    }
}

/// Writes a table to `path`; returns how many rows.
pub fn csv(t: &Table, path: &Path) -> std::io::Result<usize> {
    csv_rows(&t.headers, t.rows.iter(), path)
}

/// [`csv`] of rows made one at a time, so a long export needn't fit in memory.
pub(crate) fn csv_rows<H: AsRef<str>, R: AsRef<[String]>>(headers: &[H], rows: impl Iterator<Item = R>, path: &Path) -> std::io::Result<usize> {
    replace_file(path, |f| {
        f.write_all(BOM)?;
        writeln!(f, "{}", headers.iter().map(|h| field(h.as_ref())).collect::<Vec<_>>().join(","))?;
        let mut n = 0;
        for r in rows {
            writeln!(f, "{}", r.as_ref().iter().map(|c| field(c)).collect::<Vec<_>>().join(","))?;
            n += 1;
        }
        Ok(n)
    })
}

fn status_text(r: Option<&PageRecord>) -> (String, String) {
    match r {
        Some(r) => (r.status_code.to_string(), r.status.clone()),
        None => (String::new(), "Not Crawled".into()),
    }
}

/// How a report writes whether something is so.
pub(crate) fn yes_no(b: bool) -> String {
    if b { "True" } else { "False" }.into()
}

pub(crate) fn indexability(r: &PageRecord) -> &'static str {
    if r.indexability == Indexability::Indexable { "Indexable" } else { "Non-Indexable" }
}

fn non_indexable_canonicals(d: &CrawlData) -> Table {
    let mut t = Table::new(&["Address", "Canonical Link Element", "Canonical Status Code", "Canonical Status", "Canonical Indexability Status"]);
    for r in d.records.iter() {
        let Some(c) = r.canonicals.first().filter(|c| **c != r.address) else { continue };
        let Some(target) = d.get(c).filter(|t| t.indexability != Indexability::Indexable) else { continue };
        t.rows.push(vec![r.address.clone(), c.clone(), target.status_code.to_string(), target.status.clone(), target.indexability_status.clone()]);
    }
    t
}

// ---------------------------------------------------------------- pagination and social

/// `rel="next"`/`rel="prev"` targets that answered other than 200, or (`unlinked`) that no
/// hyperlink in the crawl points to.
fn pagination(d: &CrawlData, unlinked: bool) -> Table {
    let linked: HashSet<&str> = d.links.iter().filter(|l| l.kind == LinkKind::Hyperlink).map(|l| l.to.as_str()).collect();
    let mut t = Table::new(&["Source", "Type", "Pagination URL", "Status Code", "Status"]);
    for r in d.records.iter() {
        for (kind, list) in [("Next", &r.rel_next), ("Prev", &r.rel_prev)] {
            for url in list {
                let target = d.get(url);
                let pick = if unlinked { !linked.contains(url.as_str()) } else { target.is_some_and(|x| x.status_code != 200) };
                if pick {
                    let (code, status) = status_text(target);
                    t.rows.push(vec![r.address.clone(), kind.into(), url.clone(), code, status]);
                }
            }
        }
    }
    t
}

/// The rows `row` makes of the hreflang annotations of the pages in the Hreflang tab.
fn hreflang(d: &CrawlData, headers: &[&str], row: impl Fn(&PageRecord, &Hreflang, &HreflangCheck) -> Option<Vec<String>>) -> Table {
    let by_addr: HashMap<&str, &PageRecord> = d.records.iter().map(|r| (r.address.as_str(), r)).collect();
    let linked: HashSet<&str> = d.links.iter().filter(|l| l.kind == LinkKind::Hyperlink).map(|l| l.to.as_str()).collect();
    let mut t = Table::new(headers);
    for r in d.records.iter().filter(|r| !r.hreflang.is_empty() && TabId::Hreflang.includes(r)) {
        t.rows.extend(hreflang_checks(r, &by_addr, &linked).into_iter().filter_map(|(h, c)| row(r, h, &c)));
    }
    t
}

/// The hreflang URLs that `keep` picks, with their response.
fn hreflang_targets(d: &CrawlData, keep: impl Fn(&HreflangCheck) -> bool) -> Table {
    hreflang(d, &["Source", "Language Code", "Hreflang URL", "Status Code", "Status"], |r, h, c| {
        let (code, status) = status_text(d.get(&h.url));
        keep(c).then(|| vec![r.address.clone(), h.code.clone(), h.url.clone(), code, status])
    })
}

/// The language code a page gives itself; empty when it doesn't name itself.
fn own_code(r: &PageRecord) -> String {
    r.own_hreflang().map(|h| h.code.clone()).unwrap_or_default()
}

/// Structured data that couldn't be read, with the reason.
fn parse_errors(d: &CrawlData) -> Table {
    let mut t = Table::new(&["Address", "Parse Error"]);
    for r in d.records.iter().filter(|r| r.structured.parse_errors > 0) {
        // A crawl saved by an older version has only their number.
        let unknown = [String::new()];
        let reasons = if r.structured.errors.is_empty() { &unknown } else { r.structured.errors.as_slice() };
        t.rows.extend(reasons.iter().map(|e| vec![r.address.clone(), e.clone()]));
    }
    t
}

/// Every problem the structured data checks found.
fn structured_errors(d: &CrawlData) -> Table {
    let mut t = Table::new(&["Address", "Name", "Format", "Issue Severity", "Validation Type", "Issue Message", "Occurrences"]);
    for r in d.records.iter() {
        for f in &r.structured.findings {
            t.rows.push(vec![
                r.address.clone(),
                f.item.clone(),
                f.format.label().into(),
                f.problem.severity().label().into(),
                f.problem.check().into(),
                f.problem.text(),
                f.count.to_string(),
            ]);
        }
    }
    t
}

/// How many problems of a page stand in the way of a feature: errors, then warnings.
fn in_the_way(r: &PageRecord, feature: &str) -> (u32, u32) {
    let of = |severity| {
        let here = r.structured.findings.iter().filter(|f| f.problem.feature() == Some(feature) && f.problem.severity() == severity);
        here.map(|f| f.count).sum()
    };
    (of(Severity::Error), of(Severity::Warning))
}

/// Every rich result feature of every page.
fn rich_results(d: &CrawlData) -> Table {
    let mut t = Table::new(&["Address", "Feature", "Items", "Eligible Items", "Errors", "Warnings"]);
    for r in d.records.iter() {
        for f in &r.structured.features {
            let (errors, warnings) = in_the_way(r, &f.feature);
            let counts = [f.items, f.eligible, errors, warnings].map(|n| n.to_string());
            t.rows.push([r.address.clone(), f.feature.clone()].into_iter().chain(counts).collect());
        }
    }
    t
}

/// Each rich result feature over the whole crawl; the most used first. A URL is eligible when one
/// of its items is.
fn rich_summary(d: &CrawlData) -> Table {
    #[derive(Default)]
    struct Sum<'a> {
        urls: u32,
        items: u32,
        eligible: u32,
        with_errors: u32,
        with_warnings: u32,
        errors: u32,
        warnings: u32,
        unique: HashSet<(&'a str, &'a Problem)>,
        first: &'a str,
    }
    let mut sums: BTreeMap<&str, Sum> = BTreeMap::new();
    for r in d.records.iter() {
        for f in &r.structured.features {
            let s = sums.entry(&f.feature).or_default();
            if s.urls == 0 {
                s.first = &r.address;
            }
            let (errors, warnings) = in_the_way(r, &f.feature);
            s.urls += 1;
            s.items += f.items;
            s.eligible += u32::from(f.eligible > 0);
            s.with_errors += u32::from(errors > 0);
            s.with_warnings += u32::from(warnings > 0);
            s.errors += errors;
            s.warnings += warnings;
            s.unique.extend(r.structured.findings.iter().filter(|p| p.problem.feature() == Some(&f.feature)).map(|p| (p.item.as_str(), &p.problem)));
        }
    }
    let mut t = Table::new(&[
        "Rich Results Feature",
        "URLs",
        "Occurrences",
        "% Eligible",
        "Eligible URLs",
        "Error URLs",
        "Warning URLs",
        "Unique Errors",
        "Unique Warnings",
        "Total Errors",
        "Total Warnings",
        "Sample URL",
    ]);
    let mut sums: Vec<_> = sums.into_iter().collect();
    sums.sort_by_key(|(_, s)| std::cmp::Reverse(s.urls));
    for (feature, s) in sums {
        let unique_errors = s.unique.iter().filter(|(_, p)| p.severity() == Severity::Error).count() as u32;
        let share = format!("{:.2}", f64::from(s.eligible) * 100.0 / f64::from(s.urls));
        let counts = [s.eligible, s.with_errors, s.with_warnings, unique_errors, s.unique.len() as u32 - unique_errors, s.errors, s.warnings];
        let mut row = vec![feature.to_string(), s.urls.to_string(), s.items.to_string(), share];
        row.extend(counts.map(|n| n.to_string()));
        row.push(s.first.to_string());
        t.rows.push(row);
    }
    t
}

/// Each different problem, with how many URLs have it and the first that does; the most common first.
fn structured_summary(d: &CrawlData) -> Table {
    let mut at: HashMap<_, usize> = HashMap::new();
    let mut found: Vec<(&Finding, usize, &str)> = Vec::new();
    for r in d.records.iter() {
        for f in &r.structured.findings {
            let i = *at.entry((f.format, &f.item, &f.problem)).or_insert_with(|| {
                found.push((f, 0, &r.address));
                found.len() - 1
            });
            if let Some(entry) = found.get_mut(i) {
                entry.1 += 1;
            }
        }
    }
    found.sort_by_key(|(_, urls, _)| std::cmp::Reverse(*urls));
    let mut t = Table::new(&["Name", "Format", "Validation Type", "Issue Severity", "Number of URLs Affected", "Issue Message", "Sample URL Affected"]);
    for (f, urls, first) in found {
        t.rows.push(vec![
            f.item.clone(),
            f.format.label().into(),
            f.problem.check().into(),
            f.problem.severity().label().into(),
            urls.to_string(),
            f.problem.text(),
            first.to_string(),
        ]);
    }
    t
}

/// Every item of every page that `keep` picks with its properties, read again from the pages' kept source.
pub(crate) fn structured_items(d: &CrawlData, keep: impl Fn(&PageRecord) -> bool) -> Table {
    let mut t = Table::new(&["Address", "Format", "Level", "Item", "Property", "Value", "Value's Address", "Problems"]);
    for r in d.records.iter().filter(|r| r.internal && r.structured.any() && keep(r)) {
        for l in crawlcraft_core::structured::of_page(r) {
            let problems = l.problems.iter().map(|p| format!("{}: {}", p.check(), p.text())).collect::<Vec<_>>().join("; ");
            t.rows.push(vec![r.address.clone(), l.format.label().into(), l.depth.to_string(), l.item, l.property, l.value, l.id, problems]);
        }
    }
    t
}

/// Pages whose social image (from `image`) was crawled and answered other than 200.
fn social_images(d: &CrawlData, images: impl Fn(&PageRecord) -> &[String]) -> Table {
    let mut t = Table::new(&["Address", "Image URL", "Status Code", "Status"]);
    for r in d.records.iter() {
        let known = images(r).iter().filter_map(|url| d.get(url));
        for target in known.filter(|x| x.status_code != 200) {
            t.rows.push(vec![r.address.clone(), target.address.clone(), target.status_code.to_string(), target.status.clone()]);
        }
    }
    t
}

/// Links and resources on HTTPS pages that point to plain HTTP.
fn insecure(d: &CrawlData) -> Table {
    let mut t = Table::new(&["Source", "Destination", "Type", "Status Code", "Status"]);
    for l in d.links.iter().filter(|l| l.from.starts_with("https://") && l.to.starts_with("http://")) {
        let (code, status) = status_text(d.get(&l.to));
        t.rows.push(vec![l.from.clone(), l.to.clone(), l.type_label().into(), code, status]);
    }
    t
}

// ---------------------------------------------------------------- page lists

fn columns(cols: &[Column], records: impl Iterator<Item = impl std::ops::Deref<Target = PageRecord>>, a: &Analysis) -> Table {
    let mut t = Table { headers: cols.iter().map(|c| c.header_in(a)).collect(), rows: Vec::new() };
    t.rows.extend(records.map(|r| cols.iter().map(|c| c.value(&r, a)).collect()));
    t
}

/// How each indexable internal page's title and description would read in search results.
fn serp(d: &CrawlData, a: &Analysis) -> Table {
    use Column as C;
    let of = |m: Many| [Part::Text, Part::Length, Part::Pixels].map(|p| C::Nth(m, p, 0));
    let cols: Vec<Column> = std::iter::once(C::Address).chain(of(Many::Title)).chain(of(Many::Meta)).collect();
    columns(&cols, d.records.iter().filter(|r| r.internal && r.is_html() && r.indexability == Indexability::Indexable), a)
}

/// Pages no crawled hyperlink points to, and what knows them: Analytics, Search Console or a
/// sitemap. Those only Google knows are listed as it writes them: Analytics without a scheme.
fn orphans(d: &CrawlData, a: &Analysis, th: &Thresholds) -> Table {
    let mut all: BTreeMap<String, Vec<&str>> = d.elsewhere(&d.visits).addresses().map(|u| (u.to_string(), vec!["GA4"])).collect();
    for u in d.elsewhere(&d.searches).addresses() {
        all.entry(u.to_string()).or_default().push("GSC");
    }
    for (tab, source) in [(TabId::Analytics, "GA4"), (TabId::SearchConsole, "GSC"), (TabId::Sitemaps, "SITEMAP")] {
        shown(d, a, th, tab, FilterId::OrphanUrls).for_each(|r| all.entry(r.address.clone()).or_default().push(source));
    }
    let mut t = Table::new(&["URL", "Source"]);
    t.rows.extend(all.into_iter().map(|(url, sources)| vec![url, sources.join(", ")]));
    t
}

/// Every issue CrawlCraft checks for, also those not found.
fn all_issues(config: &CrawlConfig, counts: &FilterCounts) -> Table {
    let mut all = crate::issues::all(counts, config);
    all.retain(|i| !i.disabled);
    crate::issues::table(&all)
}

fn target_size(d: &CrawlData) -> Table {
    let mut t = Table::new(&["Address", "Small Targets"]);
    for r in d.records.iter() {
        if let Some(n) = r.js.as_ref().map(|j| j.small_targets).filter(|n| *n > 0) {
            t.rows.push(vec![r.address.clone(), n.to_string()]);
        }
    }
    t
}

// ---------------------------------------------------------------- summaries

/// Each different console message: how many pages logged it and the first that did.
fn console(d: &CrawlData) -> Table {
    let mut seen: HashMap<(&str, &str), (usize, &str)> = HashMap::new();
    let mut order = Vec::new();
    for r in d.records.iter() {
        let Some(js) = &r.js else { continue };
        let mine: HashSet<(&str, &str)> = js.console.iter().map(|c| (c.level_name(), c.text.as_str())).collect();
        for key in mine {
            let e = seen.entry(key).or_insert_with(|| {
                order.push(key);
                (0, r.address.as_str())
            });
            e.0 += 1;
        }
    }
    let mut t = Table::new(&["Level", "Description", "Number of URLs Affected", "Sample URL Affected"]);
    order.sort_by_key(|k| std::cmp::Reverse(seen.get(k).map_or(0, |e| e.0)));
    for k in order {
        let Some(&(n, first)) = seen.get(&k) else { continue };
        t.rows.push(vec![k.0.into(), k.1.into(), n.to_string(), first.into()]);
    }
    t
}

/// The pages the PageSpeed API answered about, with its answer.
fn tested(d: &CrawlData) -> impl Iterator<Item = (&PageRecord, &PageSpeed)> {
    d.records.iter().filter_map(|r| r.pagespeed.as_deref().map(|p| (r, p)))
}

fn whole(n: f64) -> String {
    format!("{n:.0}")
}

/// Each PageSpeed audit some page fails: how many pages, how large the files it names are and what
/// fixing it would save, over all of them and per page. Most pages first.
fn opportunities(d: &CrawlData) -> Table {
    let mut t = Table::new(&[
        "Opportunity",
        "Number of URLs Affected",
        "Total Size Bytes",
        "Total Savings ms",
        "Total Savings Size Bytes",
        "Average Savings ms",
        "Average Savings Size Bytes",
    ]);
    let mut rows = Vec::new();
    for audit in Audit::ALL {
        let pages: Vec<&PageSpeed> = tested(d).map(|(_, p)| p).filter(|p| p.failed.contains(&audit)).collect();
        if pages.is_empty() {
            continue;
        }
        // Blank, not 0, where no page's report says.
        let lines = pages.iter().filter_map(|p| p.rows.get(&audit)).flatten().filter(|r| r.depth == 0);
        let size = lines.filter_map(|r| r.bytes).reduce(|a, b| a + b);
        let sum = |of: fn(Saved) -> Option<f64>| pages.iter().filter_map(|p| of(p.saved(audit))).reduce(|a, b| a + b);
        // Each average is over the pages that have a value for it, as the total is over those.
        let average = |of: fn(Saved) -> Option<f64>| {
            let (total, n) = pages.iter().filter_map(|p| of(p.saved(audit))).fold((0.0, 0u32), |(t, n), v| (t + v, n + 1));
            (n > 0).then(|| total / f64::from(n))
        };
        let (bytes, ms) = (sum(|s| s.bytes), sum(|s| s.ms));
        let cell = |v: Option<f64>| v.map(whole).unwrap_or_default();
        rows.push((
            pages.len(),
            vec![audit.label().to_string(), pages.len().to_string(), cell(size), cell(ms), cell(bytes), cell(average(|s| s.ms)), cell(average(|s| s.bytes))],
        ));
    }
    rows.sort_by_key(|(n, _)| std::cmp::Reverse(*n));
    t.rows = rows.into_iter().map(|(_, r)| r).collect();
    t
}

/// Each stylesheet or script with code some page doesn't use: its size, how much goes unused on
/// average, on how many pages, and on how many none of it is used. The largest waste first.
fn coverage(d: &CrawlData, audit: Audit) -> Table {
    #[derive(Default)]
    struct File {
        pages: usize,
        wholly: usize,
        size: f64,
        unused: f64,
        share: f64,
    }
    let mut files: BTreeMap<&str, File> = BTreeMap::new();
    for (_, p) in tested(d) {
        for r in p.rows.get(&audit).into_iter().flatten().filter(|r| r.depth == 0) {
            let (Some(size), Some(unused)) = (r.bytes, r.saved_bytes) else { continue };
            let f = files.entry(r.item.as_str()).or_default();
            let share = if size > 0.0 { (unused / size).min(1.0) } else { 0.0 };
            f.pages += 1;
            f.wholly += usize::from(share >= 0.9995);
            f.size = f.size.max(size);
            f.unused += unused;
            f.share += share;
        }
    }
    let mut rows: Vec<(&str, File)> = files.into_iter().collect();
    rows.sort_by(|a, b| b.1.unused.total_cmp(&a.1.unused));
    let mut t = Table::new(&["Resource", "Total Bytes", "Average Unused Bytes", "Average Unused Percentage", "Affected URLs", "Unused URLs"]);
    for (url, f) in rows {
        let n = f.pages as f64;
        t.rows.push(vec![url.into(), whole(f.size), whole(f.unused / n), format!("{:.1}", f.share * 100.0 / n), f.pages.to_string(), f.wholly.to_string()]);
    }
    t
}

/// What an audit found on each page that fails it, a page without details on a line of its own.
fn pagespeed_audit(d: &CrawlData, audit: Audit) -> Table {
    let mut t = Table::new(&["Source Page"]);
    t.headers.extend(Row::HEADERS.map(String::from));
    for (r, p) in tested(d).filter(|(_, p)| p.failed.contains(&audit)) {
        let nothing = [Row::default()];
        for line in p.rows.get(&audit).map_or(&nothing[..], Vec::as_slice) {
            t.rows.push(std::iter::once(r.address.clone()).chain(line.cells()).collect());
        }
    }
    t
}

/// The pages the PageSpeed API gave no numbers for, and why.
fn pagespeed_errors(d: &CrawlData) -> Table {
    let mut t = Table::new(&["Address", "Error"]);
    t.rows = tested(d).filter_map(|(r, p)| p.failure.as_ref().map(|f| vec![r.address.clone(), f.text()])).collect();
    t
}

/// The accessibility rules some page breaks: how urgent each is, and on what share of the pages. The most common
/// first. A rule whose issue the person switched off is left out.
fn accessibility(d: &CrawlData, counts: &FilterCounts, config: &CrawlConfig) -> Table {
    let mut t = Table::new(&[
        "Issue",
        "Guidelines",
        "User Impact",
        "Priority",
        "Total URLs Crawled",
        "Number of URLs with Violations",
        "% URLs in Violation",
        "Sample Affected URL",
    ]);
    let pages = counts.get(TabId::Accessibility, FilterId::All);
    let mut broken: Vec<_> =
        accessibility_issues(config).map(|(i, rule, priority)| (counts.get(TabId::Accessibility, FilterId::A11yRule(i)), i, rule, priority)).collect();
    broken.retain(|b| b.0 > 0);
    broken.sort_by_key(|b| std::cmp::Reverse(b.0));
    for (urls, i, rule, priority) in broken {
        let sample = d.records.iter().find(|r| TabId::Accessibility.includes(r) && r.audit.a11y.iter().any(|(at, _)| *at == i));
        let share = format!("{:.2}", urls as f64 * 100.0 / pages.max(1) as f64);
        let about = [rule.label, rule.level.label(), rule.impact.label(), priority.label()].map(String::from);
        t.rows.push(about.into_iter().chain([pages.to_string(), urls.to_string(), share, sample.map(|r| r.address.clone()).unwrap_or_default()]).collect());
    }
    t
}

/// The accessibility rules that count as issues, each with its number and the priority the person gave it.
fn accessibility_issues(config: &CrawlConfig) -> impl Iterator<Item = (u16, &'static a11y::Rule, Priority)> {
    issues::rules(&config.issue_changes).into_iter().filter_map(|(_, filter, _, priority)| match filter {
        FilterId::A11yRule(i) => Some((i, a11y::RULES.get(usize::from(i))?, priority)),
        _ => None,
    })
}

/// Every element that breaks an accessibility rule `filter` picks, with what the rule is about and how to keep to it.
pub(crate) fn violations(d: &CrawlData, filter: FilterId, config: &CrawlConfig) -> Table {
    let mut t = Table::new(&[
        "Issue",
        "Address",
        "Location on Page",
        "Guidelines",
        "User Impact",
        "Priority",
        "Issue Description",
        "How To Fix",
        "Help URL",
        "Elements Not Listed",
    ]);
    let wanted = |i: u16, rule: &a11y::Rule| match filter {
        FilterId::A11yLevel(l) => l == rule.level,
        FilterId::A11yRule(one) => one == i,
        _ => true,
    };
    for (i, rule, priority) in accessibility_issues(config).filter(|(i, rule, _)| wanted(*i, rule)) {
        let help = issues::help(&tab_id(TabId::Accessibility, FilterId::A11yRule(i)));
        let (about, fix) = help.map_or(("", ""), |h| (h.about, h.fix));
        let pages = d.records.iter().filter(|r| TabId::Accessibility.includes(r));
        t.rows.extend(a11y::places(pages, rule.broken, i, usize::MAX).into_iter().map(|p| {
            let more = if p.more > 0 { p.more.to_string() } else { String::new() };
            let told = [rule.level.label(), rule.impact.label(), priority.label(), about, fix].map(String::from);
            [rule.label.into(), p.address, p.selector.unwrap_or_default()].into_iter().chain(told).chain([rule.help(), more]).collect()
        }));
    }
    t
}

/// Each response header name: how many URLs sent it, how many different values, and the most
/// common value.
fn headers(d: &CrawlData) -> Table {
    let mut by_name: BTreeMap<String, (usize, HashMap<&str, usize>)> = BTreeMap::new();
    for r in d.records.iter() {
        let mut mine: HashSet<String> = HashSet::new();
        for (k, v) in &r.headers {
            let name = k.to_ascii_lowercase();
            let e = by_name.entry(name.clone()).or_default();
            if mine.insert(name) {
                e.0 += 1;
            }
            *e.1.entry(v.as_str()).or_default() += 1;
        }
    }
    let mut t = Table::new(&["Header", "URLs", "Distinct Values", "Most Common Value"]);
    let mut rows: Vec<_> = by_name.into_iter().collect();
    rows.sort_by_key(|(_, (n, _))| std::cmp::Reverse(*n));
    for (name, (n, values)) in rows {
        let common = values.iter().max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(a.0))).map(|v| v.0.to_string()).unwrap_or_default();
        // A session in a report that is passed around would let others in.
        let common = if crawlcraft_core::config::is_secret_header(&name) { "(not shown)".into() } else { common };
        t.rows.push(vec![name, n.to_string(), values.len().to_string(), common]);
    }
    t
}

/// Each different cookie (name, domain and path) the crawl was sent, with its attributes as first
/// seen, how many URLs set it and the first that did.
fn cookies(d: &CrawlData) -> Table {
    let mut seen: HashMap<(String, String, String), (crawlcraft_core::cookies::Cookie, usize, &str)> = HashMap::new();
    let mut order = Vec::new();
    for r in d.records.iter() {
        for c in r.cookies() {
            let key = (c.name.clone(), c.domain.clone(), c.path.clone());
            let e = seen.entry(key.clone()).or_insert_with(|| {
                order.push(key);
                (c, 0, r.address.as_str())
            });
            e.1 += 1;
        }
    }
    let mut t = Table::new(&["Cookie Name", "Domain", "Path", "Expiration Time", "Secure", "HttpOnly", "SameSite", "Occurrences", "Sample URL"]);
    for key in order {
        let Some((c, n, first)) = seen.get(&key) else { continue };
        t.rows.push(vec![
            key.0.clone(),
            key.1.clone(),
            key.2.clone(),
            c.expiry.clone(),
            yes_no(c.secure),
            yes_no(c.http_only),
            c.same_site.clone(),
            n.to_string(),
            first.to_string(),
        ]);
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn data(pages: Vec<PageRecord>) -> CrawlData {
        let mut d = CrawlData::default();
        for r in pages {
            d.index.insert(r.address.clone(), d.records.len());
            Arc::make_mut(&mut d.records).push(r);
        }
        d
    }

    fn page(addr: &str, status: u16, redirect: Option<&str>, canonical: Option<&str>) -> PageRecord {
        let mut r = PageRecord::new(addr.into(), true, 0);
        r.status_code = status;
        r.content_type = "text/html".into();
        r.redirect_url = redirect.map(str::to_string);
        r.canonicals = canonical.map(|c| vec![c.to_string()]).unwrap_or_default();
        r
    }

    fn table(report: Report, d: &CrawlData) -> Table {
        build(report, d, &Analysis::default(), &CrawlConfig::default(), &FilterCounts::default())
    }

    #[test]
    fn a_csv_file_opens_with_a_byte_order_mark_so_spreadsheets_read_it_as_utf8() {
        let path = std::env::temp_dir().join(format!("crawlcraft-bom-{}.csv", std::process::id()));
        csv_rows(&["Title"], std::iter::once(vec!["Şehir rehberi".to_string()]), &path).expect("write");
        let bytes = std::fs::read(&path).expect("read");
        let _ = std::fs::remove_file(&path);
        assert!(bytes.starts_with(BOM), "{bytes:?}");
        assert_eq!(String::from_utf8_lossy(&bytes).trim_start_matches('\u{feff}').lines().collect::<Vec<_>>(), ["Title", "Şehir rehberi"]);
    }

    #[test]
    fn a_return_link_report_names_the_expected_address_and_both_languages() {
        let entry = |code: &str, url: &str| Hreflang { code: code.into(), url: url.into() };
        let mut copy = page("/copy", 200, None, Some("/en"));
        copy.hreflang = vec![entry("en", "/en"), entry("de", "/de"), entry("fr", "/fr")];
        let mut de = page("/de", 200, None, None);
        de.hreflang = vec![entry("de", "/de"), entry("en-gb", "/en")];
        let d = data(vec![copy, de, page("/fr", 200, None, None)]);
        // /en wasn't crawled, so nothing is known about its side.
        assert_eq!(table(Report::MissingReturnLinks, &d).rows, [["/copy", "/fr", "/en", "200", "en"]]);
        assert_eq!(table(Report::InconsistentReturnLinks, &d).rows, [["/copy", "/en", "/de", "en", "en-gb"]]);
    }

    #[test]
    fn the_crawl_path_goes_up_one_level_at_a_time() {
        let at = |address: &str, depth: u32| PageRecord { crawl_depth: depth, ..page(address, 200, None, None) };
        let link = |from: &str, to: &str, kind: LinkKind| LinkRecord::declared(from, to, kind);
        let mut d = data(vec![at("/", 0), at("/a", 1), at("/b", 1), at("/old", 2), at("/new", 2), at("/lost", 1), at("/leads", 3)]);
        d.links = vec![
            link("/", "/a", LinkKind::Hyperlink),
            link("/", "/b", LinkKind::Hyperlink),
            link("/a", "/old", LinkKind::Hyperlink),
            link("/b", "/old", LinkKind::Uncrawlable),
            link("/old", "/new", LinkKind::Redirect),
            link("/leads", "/new", LinkKind::Hyperlink),
            link("/new", "/leads", LinkKind::Hyperlink),
            link("/leads", "/lost", LinkKind::Hyperlink),
        ]
        .into();
        let path = |url: &str| {
            let t = crawl_path(&d, url);
            let rows: Vec<String> = t.rows.iter().map(|r| r.iter().take(4).map(String::as_str).collect::<Vec<_>>().join(" ")).collect();
            (t.headers.first().cloned().unwrap_or_default(), rows)
        };
        let (head, rows) = path("/new");
        assert_eq!(
            (head.as_str(), rows.as_slice()),
            ("Crawl Depth", ["2 HTTP Redirect /old /new", "", "1 Hyperlink /a /old", "", "0 Hyperlink / /a"].map(String::from).as_slice())
        );
        let (head, rows) = path("/lost");
        assert_eq!(head, "Orphan Depth", "no page a level above it links to it");
        assert_eq!(rows.first().map(String::as_str), Some("4 Hyperlink /leads /lost"));
        assert_eq!(rows.last().map(String::as_str), Some("0 Hyperlink / /a"));
        assert!(path("/").1.is_empty(), "the crawl began there");
    }

    #[test]
    fn a_pages_duplicates_are_listed_the_closest_first_however_many_pages_are_chosen() {
        let values = |changed: u32| (0..64).map(|i| if i < changed { 1000 + i } else { i }).collect::<Vec<u32>>();
        let html = |name: &str, hash, changed| {
            let mut r = page(&format!("https://a.com/{name}"), 200, None, None);
            (r.hash, r.audit.minhash, r.indexability) = (hash, values(changed), Indexability::Indexable);
            r
        };
        let mut pages = vec![html("a", 1, 0), html("far", 2, 4), html("near", 3, 1), html("copy", 1, 0), html("other", 4, 40)];
        // Enough unlike pages that the pairs are found the other way.
        pages.extend((0..30u32).map(|i| {
            let mut r = html(&format!("x{i}"), 100 + u64::from(i), 0);
            r.audit.minhash = (0..64).map(|n| 10_000 * (i + 1) + n).collect();
            r
        }));
        let d = data(pages);
        let options = AnalysisOptions::default();
        let every: Vec<String> = d.records.iter().map(|r| r.address.clone()).collect();
        let of_a = |urls: &[String], most| -> Vec<(String, String)> {
            let found = duplicates(&d, &options, urls, most).rows;
            found.into_iter().filter(|r| r[0] == "https://a.com/a").map(|r| (r[1].trim_start_matches("https://a.com/").to_string(), r[2].clone())).collect()
        };
        let expected = [("copy", "100%"), ("near", "98%"), ("far", "94%")].map(|(a, b)| (a.to_string(), b.to_string()));
        assert_eq!(of_a(&every[..1], usize::MAX), expected);
        assert_eq!(of_a(&every, usize::MAX), expected);
        assert_eq!(of_a(&every[..1], 2), expected[..2]);
        assert_eq!(duplicates(&d, &options, &every[..1], 1).rows[0][3..], ["Indexable", "", "Exact Duplicates"]);
    }

    #[test]
    fn a_pages_files_are_those_it_did_without_or_all() {
        let file = |url: &str, status_code| crawlcraft_core::Resource { url: url.into(), status_code, ..Default::default() };
        let mut r = PageRecord::new("https://a.com/".into(), true, 0);
        let js = crawlcraft_core::JsAudit { resources: vec![file("a", 200), file("b", 301), file("c", 404), file("d", 0)], ..Default::default() };
        r.js = Some(Box::new(js));
        let names = |r: &PageRecord, all| page_resources(r, all).rows.iter().map(|row| row[0].clone()).collect::<String>();
        assert_eq!((names(&r, true), names(&r, false)), ("abcd".into(), "cd".into()));
        // Crawls saved before the files were kept.
        r.js = Some(Box::new(crawlcraft_core::JsAudit { failed_urls: vec!["x".into()], ..Default::default() }));
        let old = page_resources(&r, false);
        assert!(old.rows.len() == 1 && old.rows[0].len() == old.headers.len());
    }

    #[test]
    fn accessibility_reports_follow_the_persons_issue_changes() {
        let rule = |id: &str| a11y::RULES.iter().position(|r| r.id == id).expect("a rule") as u16;
        let broken = |addr: &str, ids: &[&str]| {
            let mut r = page(addr, 200, None, None);
            r.audit.a11y = ids.iter().map(|id| (rule(id), 1)).collect();
            r
        };
        let d = data(vec![broken("https://s/a", &["image-alt", "link-name"]), broken("https://s/b", &["image-alt", "tabindex"])]);
        let mut config = CrawlConfig::default();
        config.issue_changes.change("accessibility:tabindex", |c| c.disabled = true);
        config.issue_changes.change("accessibility:link-name", |c| c.priority = Some(Priority::Low));
        let counts = FilterCounts::compute(&d.records, &Analysis::default(), &config.thresholds);
        let t = build(Report::AccessibilitySummary, &d, &Analysis::default(), &config, &counts);
        assert_eq!(t.rows.len(), 2, "one is switched off");
        assert_eq!((cell(&t, 0, "Number of URLs with Violations"), cell(&t, 0, "% URLs in Violation")), ("2", "100.00"), "the most common first");
        assert_eq!((cell(&t, 1, "Priority"), cell(&t, 1, "Sample Affected URL")), ("Low", "https://s/a"));
        let all = violations(&d, FilterId::All, &config);
        assert_eq!(all.rows.len(), 3, "a row for each place");
        assert!(!cell(&all, 0, "How To Fix").is_empty());
        assert_eq!(violations(&d, FilterId::A11yRule(rule("link-name")), &config).rows.len(), 1);
    }

    /// The value under a heading of a row.
    fn cell<'t>(t: &'t Table, row: usize, header: &str) -> &'t str {
        let at = t.headers.iter().position(|h| h == header).unwrap_or_else(|| panic!("no column {header}"));
        &t.rows[row][at]
    }

    #[test]
    fn a_chain_is_listed_from_its_first_url_and_a_loop_is_marked() {
        let d = data(vec![
            page("https://s/a", 301, Some("https://s/b"), None),
            page("https://s/b", 302, Some("https://s/c"), None),
            page("https://s/c", 404, None, None),
            page("https://s/single", 301, Some("https://s/ok"), None),
            page("https://s/ok", 200, None, None),
            page("https://s/y", 301, Some("https://s/x"), None),
            page("https://s/x", 301, Some("https://s/y"), None),
            page("https://s/out", 301, Some("https://s/uncrawled"), None),
        ]);
        let starts = |r: Report| {
            let t = table(r, &d);
            (0..t.rows.len()).map(|i| cell(&t, i, "Address").rsplit('/').next().unwrap_or_default().to_string()).collect::<Vec<_>>()
        };
        assert_eq!(starts(Report::RedirectChains), ["a", "x"], "one redirect isn't a chain, and a loop is there once");
        assert_eq!(starts(Report::AllRedirects), ["a", "single", "x", "out"]);
        assert_eq!(starts(Report::RedirectsToError), ["a"], "nothing is known about a URL that wasn't crawled");
        let t = table(Report::RedirectChains, &d);
        assert_eq!((cell(&t, 0, "Temp Redirect in Chain"), cell(&t, 0, "Final Status Code"), cell(&t, 0, "Loop")), ("True", "404", "False"));
        assert_eq!((cell(&t, 0, "Redirect URL 2"), cell(&t, 0, "Status Code 3"), cell(&t, 0, "Redirect URL 3")), ("https://s/c", "404", ""));
        assert_eq!((cell(&t, 1, "Loop"), cell(&t, 1, "Content 3")), ("True", "Loop Detected"));
    }

    #[test]
    fn a_chain_is_listed_for_each_link_to_it_and_in_list_mode_for_each_uploaded_url() {
        let mut d = data(vec![page("https://s/", 200, None, None), page("https://s/a", 301, Some("https://s/"), None)]);
        let to_a = |from: &str| LinkRecord { anchor: from.into(), ..LinkRecord::declared(from, "https://s/a", LinkKind::Hyperlink) };
        d.links = vec![to_a("https://s/"), to_a("https://s/p")].into();
        let t = table(Report::AllRedirects, &d);
        assert_eq!([cell(&t, 0, "Source"), cell(&t, 1, "Anchor Text")], ["https://s/", "https://s/p"]);
        d.list_order = vec!["https://s/a".into(), "https://s/".into()];
        let t = table(Report::RedirectChains, &d);
        assert!(!t.headers.iter().any(|h| h == "Source"));
        assert_eq!((t.rows.len(), cell(&t, 0, "Number of Redirects"), cell(&t, 1, "Number of Redirects")), (2, "1", "0"));
    }

    #[test]
    fn redirect_and_canonical_chains_follow_both_kinds_of_step() {
        let d = data(vec![
            page("https://s/old", 301, Some("https://s/new"), None),
            page("https://s/new", 200, None, Some("https://s/main")),
            page("https://s/main", 200, None, Some("https://s/main")),
        ]);
        assert!(table(Report::RedirectChains, &d).rows.is_empty(), "one redirect only");
        let both = table(Report::RedirectCanonicalChains, &d);
        assert_eq!(both.rows.len(), 1);
        assert_eq!((cell(&both, 0, "Chain Type"), cell(&both, 0, "Final Address")), ("Mixed", "https://s/main"));
    }

    #[test]
    fn unused_code_is_averaged_over_the_pages_that_load_it() {
        let with = |addr: &str, lines: &[(&str, f64, f64)]| {
            let mut r = page(addr, 200, None, None);
            let rows = lines.iter().map(|l| Row { item: l.0.into(), bytes: Some(l.1), saved_bytes: Some(l.2), ..Row::default() }).collect();
            let p = PageSpeed { failed: vec![Audit::UnusedCss], rows: [(Audit::UnusedCss, rows)].into(), ..PageSpeed::default() };
            r.pagespeed = Some(Box::new(p));
            r
        };
        let d = data(vec![
            with("https://s/a", &[("https://s/all.css", 1000.0, 1000.0), ("https://s/small.css", 100.0, 50.0)]),
            with("https://s/b", &[("https://s/all.css", 1000.0, 500.0)]),
            page("https://s/untested", 200, None, None),
        ]);
        let t = table(Report::CssCoverage, &d);
        assert_eq!(t.rows[0], ["https://s/all.css", "1000", "750", "75.0", "2", "1"], "the largest waste comes first");
        assert_eq!(t.rows[1][4..], ["1", "0"]);
        assert!(table(Report::JavaScriptCoverage, &d).rows.is_empty());
        let o = table(Report::PageSpeedOpportunities, &d);
        assert_eq!((o.rows.len(), o.rows[0][1].as_str(), o.rows[0][2].as_str()), (1, "2", "2100"));
        assert_eq!(table(Report::PageSpeed(Audit::UnusedCss), &d).rows.len(), 3);
    }

    #[test]
    fn average_savings_are_over_the_pages_that_report_one() {
        let failing = |addr: &str, ms: Option<f64>| {
            let mut r = page(addr, 200, None, None);
            let values = ms.into_iter().map(|v| ("minify_css_ms".to_string(), v)).collect();
            r.pagespeed = Some(Box::new(PageSpeed { failed: vec![Audit::MinifyCss], values, ..PageSpeed::default() }));
            r
        };
        let d =
            data(vec![failing("https://s/a", Some(100.0)), failing("https://s/b", Some(300.0)), failing("https://s/c", None), failing("https://s/d", None)]);
        let o = table(Report::PageSpeedOpportunities, &d);
        assert_eq!(o.rows.len(), 1);
        assert_eq!(
            (o.rows[0][1].as_str(), o.rows[0][3].as_str(), o.rows[0][5].as_str()),
            ("4", "400", "200"),
            "the average is over the two that report a saving"
        );
        assert_eq!(o.rows[0][6], "", "no page reports bytes");
    }

    #[test]
    fn summaries_count_each_url_once_per_header_and_cookie() {
        let mut a = page("https://s/a", 200, None, None);
        a.headers = vec![("Set-Cookie".into(), "id=1; Path=/".into()), ("set-cookie".into(), "id=2; Path=/".into()), ("Server".into(), "x".into())];
        let mut b = page("https://s/b", 200, None, None);
        b.headers = vec![("Set-Cookie".into(), "id=3; Path=/".into()), ("SERVER".into(), "y".into())];
        let d = data(vec![a, b]);
        let cookies = table(Report::CookieSummary, &d);
        assert_eq!(cookies.rows.len(), 1, "one cookie by name, domain and path");
        assert_eq!(cookies.rows[0][7], "3", "each Set-Cookie of it counts");
        let headers = table(Report::HttpHeaderSummary, &d);
        let server = headers.rows.iter().find(|r| r[0] == "server").expect("names are put together whatever their case");
        assert_eq!((server[1].as_str(), server[2].as_str()), ("2", "2"));
    }
}
