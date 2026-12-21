//! The Bulk Export menu: the links behind a filter, and what the crawl keeps of every page. One
//! that makes a file per page or per issue writes a folder, the others a CSV file.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crawlcraft_core::a11y::{self, Level};
use crawlcraft_core::ai::{self, Answer};
use crawlcraft_core::config::{ContentArea, MarkdownExport};
use crawlcraft_core::crosspage::{anchor_phrases, is_localhost, is_non_descriptive, link_text, normalise_anchor};
use crawlcraft_core::extraction::Item;
use crawlcraft_core::tabs::{Resp, Side, matches, near_pairs};
use crawlcraft_core::url_inspection::Inspection;
use crawlcraft_core::{
    Analysis, Column, CrawlConfig, FilterId, LinkKind, LinkOrigin, LinkRecord, PageRecord, PathType, TabId, Thresholds, archive, html, markdown, urls,
};

use crate::export;
use crate::issues::{self, IssueKind};
use crate::links::{LinkRow, is_internal};
use crate::overview::FilterCounts;
use crate::reports::{self, Report, Table};
use crate::session::{CrawlData, write_whole};
use crate::sheet::{self, Dest};

/// What [`Bulk::Pages`] writes of each page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PageFile {
    Source,
    Text,
    Markdown,
    Screenshot,
    /// A PDF file as it was served, and its text.
    Pdf,
    PdfText,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Bulk {
    QueuedUrls,
    AllOutlinks,
    AnchorText,
    ExternalLinks,
    /// The links a filter is about: those to its pages, or those on them.
    Links(TabId, FilterId),
    /// Images without an alt attribute or with an empty one.
    ImagesWithoutAlt,
    PathType(PathType),
    Pages(PageFile),
    /// What Archive Website saved of the crawl.
    ArchivedSite,
    /// The pictures AI prompts made, and the texts they read aloud.
    AiImages,
    AiSpeech,
    RequestHeaders,
    ResponseHeaders,
    Cookies,
    /// Every structured data item of a filter's pages.
    Structured(FilterId),
    /// What Google's index holds about the inspected pages.
    RichResults,
    ReferringPages,
    InspectedSitemaps,
    ExactDuplicates,
    NearDuplicates,
    SemanticallySimilar,
    LanguageErrors,
    LanguageSummary,
    BlockedResources,
    JavaScriptIssues,
    /// The accessibility rules broken: all, one level's or one rule's.
    Violations(FilterId),
    /// A file of every issue found, or of one kind.
    Issues(Option<IssueKind>),
}

/// An entry of the Bulk Export menu.
pub enum Node {
    One(Bulk),
    Group(&'static str, Vec<Node>),
}

/// What an export reads.
pub struct Crawl<'a> {
    pub data: &'a CrawlData,
    /// Of the whole crawl, whichever segment is shown.
    pub analysis: &'a Analysis,
    pub counts: &'a FilterCounts,
    pub config: &'a CrawlConfig,
    /// The URLs not crawled yet: depth and address.
    pub queued: &'a [(u32, String)],
    /// Whether a folder that holds files may be written to.
    pub replace: bool,
}

const LINKS: &[&str] = &[
    "Type",
    "Source",
    "Source Segments",
    "Destination",
    "Destination Segments",
    "Size (Bytes)",
    "Alt Text",
    "Title",
    "Anchor Text",
    "Status Code",
    "Status",
    "Link Crawlability",
    "Follow",
    "Target",
    "Rel",
    "Path Type",
    "Link Path",
    "Link Position",
    "Link Origin",
];
const ANCHORS: &[&str] = &[
    "Type",
    "Source",
    "Source Segments",
    "Destination",
    "Destination Segments",
    "Size (Bytes)",
    "Alt Text",
    "Anchor Text",
    "Status Code",
    "Status",
    "Follow",
    "Target",
    "Rel",
    "Path Type",
    "Link Path",
    "Link Position",
    "Link Origin",
];
const PATHS: &[&str] = &["Type", "Source", "Source Segments", "Destination", "Destination Segments", "Anchor Text", "Alt Text", "Path Type"];
const UNCRAWLABLE: &[&str] = &[
    "Type",
    "Source",
    "Source Segments",
    "Destination",
    "Destination Segments",
    "Link Crawlability",
    "Follow",
    "Target",
    "Rel",
    "Path Type",
    "Link Path",
    "Link Position",
    "Link Origin",
];
const MIXED: &[&str] = &["Type", "Source", "Source Segments", "Destination", "Destination Segments"];
const CROSS_ORIGIN: &[&str] = &["Source", "Source Segments", "Destination", "Destination Segments", "Anchor Text", "Alt Text", "Target", "Rel"];
const SCRIPTED: &[&str] = &[
    "Type",
    "Source",
    "Source Segments",
    "Destination",
    "Destination Segments",
    "Anchor Text",
    "Alt Text",
    "Follow",
    "Target",
    "Rel",
    "Status Code",
    "Status",
    "Path Type",
    "Link Path",
    "Link Position",
];
const ALT: &[&str] = &["Source", "Source Segments", "Destination", "Destination Segments", "Alt Text"];
const ALT_LENGTH: &[&str] = &["Type", "Source", "Source Segments", "Destination", "Destination Segments", "Alt Text", "Alt Text Length"];
const IMAGE_SIZE: &[&str] = &["Type", "Source", "Source Segments", "Destination", "Destination Segments", "Size (Bytes)"];
const IMAGE_TITLE: &[&str] = &["Source", "Source Segments", "Destination", "Destination Segments", "Alt Text", "Title"];
const IMAGE_ATTRIBUTES: &[&str] = &[
    "Type",
    "Source",
    "Source Segments",
    "Destination",
    "Destination Segments",
    "Alt Text",
    "Alt Text Length",
    "Path Type",
    "Link Path",
    "Link Position",
    "Link Origin",
];

const IMAGE_SIZES: &[&str] = &[
    "Type",
    "Source",
    "Source Segments",
    "Destination",
    "Destination Segments",
    "Size (Bytes)",
    "Alt Text",
    "Alt Text Length",
    "Path Type",
    "Link Path",
    "Link Position",
    "Link Origin",
    "Real Dimensions (WxH)",
    "Dimensions in Attributes (WxH)",
    "Display Dimensions (WxH)",
    "Potential Savings",
];

type Test<'a> = Box<dyn Fn(&LinkRecord) -> bool + 'a>;

/// Which links an export lists.
struct Rule<'a> {
    /// The filter whose pages it is about; none for every page.
    pages: Option<(TabId, FilterId)>,
    /// The links to those pages, not those on them.
    inlinks: bool,
    columns: &'static [&'static str],
    test: Test<'a>,
}

impl Bulk {
    /// Every export but those of custom searches and extractors, which depend on the settings.
    pub fn all() -> Vec<Bulk> {
        fn flat(nodes: Vec<Node>, out: &mut Vec<Bulk>) {
            for n in nodes {
                match n {
                    Node::One(b) => out.push(b),
                    Node::Group(_, nodes) => flat(nodes, out),
                }
            }
        }
        let mut out = Vec::new();
        flat(menu(0, 0), &mut out);
        out
    }

    /// The export called `id`.
    pub fn from_id(id: &str) -> Option<Bulk> {
        let custom = |tab: TabId, filter: fn(u8) -> FilterId| (0..u8::MAX).map(move |i| Bulk::Links(tab, filter(i)));
        let customs = custom(TabId::CustomSearch, FilterId::CustomSearch).chain(custom(TabId::CustomExtraction, FilterId::Extractor));
        Bulk::all().into_iter().chain(customs).find(|b| b.id() == id)
    }

    /// Its id, which the thresholds and names in the settings don't change.
    pub fn id(self) -> String {
        let of = |tab: TabId, filter: FilterId| match filter {
            FilterId::CustomSearch(i) | FilterId::Extractor(i) => format!("{}.{}", tab.id(), u16::from(i) + 1),
            FilterId::ImageOverKb => "images.over_size".into(),
            FilterId::AltOverChars => "images.alt_text_over_length".into(),
            _ => format!("{}.{}", tab.id(), slug(&filter.label(tab, &Thresholds::default()))),
        };
        match self {
            Bulk::QueuedUrls => "queued_urls".into(),
            Bulk::AllOutlinks => "links.all_outlinks".into(),
            Bulk::AnchorText => "links.anchor_text".into(),
            Bulk::ExternalLinks => "links.external".into(),
            Bulk::Links(TabId::ResponseCodes, FilterId::All) => "links.all_inlinks".into(),
            Bulk::Links(tab, filter) => of(tab, filter),
            Bulk::ImagesWithoutAlt => "images.missing_alt".into(),
            Bulk::PathType(p) => format!("path_type.{}", slug(p.label())),
            Bulk::Pages(p) => match p {
                PageFile::Source => "web.page_source",
                PageFile::Text => "web.page_text",
                PageFile::Markdown => "web.page_markdown",
                PageFile::Screenshot => "web.screenshots",
                PageFile::Pdf => "web.pdf_documents",
                PageFile::PdfText => "web.pdf_content",
            }
            .into(),
            Bulk::ArchivedSite => "web.archived_site".into(),
            Bulk::AiImages => "ai.images".into(),
            Bulk::AiSpeech => "ai.speech".into(),
            Bulk::RequestHeaders => "web.request_headers".into(),
            Bulk::ResponseHeaders => "web.response_headers".into(),
            Bulk::Cookies => "web.cookies".into(),
            Bulk::Structured(filter) => of(TabId::StructuredData, filter),
            Bulk::RichResults => "url_inspection.rich_results".into(),
            Bulk::ReferringPages => "url_inspection.referring_pages".into(),
            Bulk::InspectedSitemaps => "url_inspection.sitemaps".into(),
            Bulk::ExactDuplicates => "content.exact_duplicates".into(),
            Bulk::NearDuplicates => "content.near_duplicates".into(),
            Bulk::SemanticallySimilar => "content.semantically_similar".into(),
            Bulk::LanguageErrors => "content.language_errors".into(),
            Bulk::LanguageSummary => "content.language_errors_summary".into(),
            Bulk::BlockedResources => "javascript.blocked_resources".into(),
            Bulk::JavaScriptIssues => "javascript.issues".into(),
            Bulk::Violations(FilterId::A11yRule(i)) => format!("accessibility.{}", a11y::RULES.get(usize::from(i)).map_or("", |r| r.id)),
            Bulk::Violations(filter) => of(TabId::Accessibility, filter),
            Bulk::Issues(None) => "issues.all".into(),
            Bulk::Issues(Some(k)) => format!("issues.{}", slug(k.label())),
        }
    }

    /// Its name, and for the links of a filter whether they lead to its pages or are on them.
    pub fn label(self, th: &Thresholds) -> (String, Option<&'static str>) {
        let plain = |s: &str| (s.to_string(), None);
        match self {
            Bulk::QueuedUrls => plain("Queued URLs"),
            Bulk::AllOutlinks => plain("All Outlinks"),
            Bulk::AnchorText => plain("All Anchor Text"),
            Bulk::ExternalLinks => plain("External Links"),
            Bulk::Links(TabId::ResponseCodes, FilterId::All) => plain("All Inlinks"),
            Bulk::Links(TabId::Images, FilterId::All) => plain("All Image Inlinks"),
            Bulk::Links(tab, filter) => (filter.label(tab, th), names_side(tab, filter)),
            Bulk::ImagesWithoutAlt => ("Missing Alt Attribute or Text".into(), Some("Inlinks")),
            Bulk::PathType(p) => (p.label().into(), Some("Outlinks")),
            Bulk::Pages(PageFile::Source) => plain("All Page Source"),
            Bulk::Pages(PageFile::Text) => plain("All Page Text"),
            Bulk::Pages(PageFile::Markdown) => plain("All Page Markdown"),
            Bulk::Pages(PageFile::Screenshot) => plain("Screenshots"),
            Bulk::Pages(PageFile::Pdf) => plain("All PDF Documents"),
            Bulk::Pages(PageFile::PdfText) => plain("All PDF Content"),
            Bulk::ArchivedSite => plain("Archived Website"),
            Bulk::AiImages => plain("Images"),
            Bulk::AiSpeech => plain("Text to Speech Audio"),
            Bulk::RequestHeaders => plain("All HTTP Request Headers"),
            Bulk::ResponseHeaders => plain("All HTTP Response Headers"),
            Bulk::Cookies => plain("All Cookies"),
            Bulk::Structured(filter) => plain(&filter.label(TabId::StructuredData, th)),
            Bulk::RichResults => plain("Rich Results"),
            Bulk::ReferringPages => plain("Referring Pages"),
            Bulk::InspectedSitemaps => plain("Sitemaps"),
            Bulk::ExactDuplicates => plain("Exact Duplicates"),
            Bulk::NearDuplicates => plain("Near Duplicates"),
            Bulk::SemanticallySimilar => plain("Semantically Similar"),
            Bulk::LanguageErrors => plain("Spelling & Grammar Errors"),
            Bulk::LanguageSummary => plain("Spelling & Grammar Errors Summary"),
            Bulk::BlockedResources => plain("Pages with Blocked Resources"),
            Bulk::JavaScriptIssues => plain("Pages with JavaScript Issues"),
            Bulk::Violations(FilterId::All) => plain("All Violations"),
            Bulk::Violations(filter) => plain(&filter.label(TabId::Accessibility, th)),
            Bulk::Issues(None) => plain("All"),
            Bulk::Issues(Some(k)) => plain(k.label()),
        }
    }

    /// It writes a folder of files, not one CSV file.
    pub fn is_folder(self) -> bool {
        matches!(self, Bulk::Issues(_)) || self.is_files()
    }

    /// It writes files as they are, not tables.
    pub(crate) fn is_files(self) -> bool {
        matches!(self, Bulk::Pages(_) | Bulk::ArchivedSite | Bulk::AiImages | Bulk::AiSpeech)
    }

    /// It's made of what Google's URL Inspection answered.
    pub(crate) fn inspects(self) -> bool {
        matches!(self, Bulk::RichResults | Bulk::ReferringPages | Bulk::InspectedSitemaps)
    }

    /// The filters it can't answer for until Crawl Analysis has run.
    pub(crate) fn filter(self) -> Option<(TabId, FilterId)> {
        match self {
            Bulk::Links(tab, filter) => Some((tab, filter)),
            Bulk::NearDuplicates => Some((TabId::Content, FilterId::NearDuplicates)),
            Bulk::SemanticallySimilar => Some((TabId::Content, FilterId::SemanticallySimilar)),
            _ => None,
        }
    }

    /// Writes it to `to` (see [`Bulk::is_folder`]); returns how many rows or files.
    pub(crate) fn write(self, c: &Crawl<'_>, to: Dest<'_>) -> Result<usize, String> {
        match self {
            Bulk::Pages(what) => pages(c, what, to.path),
            Bulk::AiImages | Bulk::AiSpeech => made_files(c, self == Bulk::AiImages, to.path),
            Bulk::Issues(kind) => issue_files(c, kind, to),
            _ => match self.rule(c) {
                Some(rule) => link_rows(c, &rule, to),
                None => reports::write(&self.table(c), to),
            }
            .map_err(|e| format!("Couldn't write {}: {e}", to.path.display())),
        }
    }

    /// Which links it lists; `None` when it doesn't list links as they were recorded.
    fn rule<'a>(self, c: &Crawl<'a>) -> Option<Rule<'a>> {
        let hyperlink = |l: &LinkRecord| l.kind == LinkKind::Hyperlink;
        let d = c.data;
        let rule = |pages, inlinks, columns, test: Test<'a>| Some(Rule { pages, inlinks, columns, test });
        match self {
            Bulk::AllOutlinks => rule(None, false, LINKS, Box::new(|_| true)),
            Bulk::AnchorText => rule(None, true, ANCHORS, Box::new(hyperlink)),
            Bulk::ExternalLinks => rule(None, false, ANCHORS, Box::new(move |l| hyperlink(l) && !is_internal(d, l))),
            Bulk::PathType(p) => rule(None, false, PATHS, Box::new(move |l| l.path_type == p)),
            Bulk::ImagesWithoutAlt => rule(None, true, ALT, Box::new(|l| l.kind == LinkKind::Image && l.alt.as_deref().unwrap_or_default().trim().is_empty())),
            Bulk::Links(TabId::Images, filter) => image_rule(c, filter),
            Bulk::Links(tab, filter) => filter_rule(c, tab, filter),
            _ => None,
        }
    }

    fn table(self, c: &Crawl<'_>) -> Table {
        let d = c.data;
        match self {
            Bulk::QueuedUrls => {
                Table { rows: c.queued.iter().map(|(depth, url)| vec![depth.to_string(), url.clone()]).collect(), ..Table::new(&["Crawl Depth", "Address"]) }
            }
            Bulk::Links(TabId::Security, _) => insecure_forms(c),
            Bulk::Links(TabId::Links, _) => empty_anchors(c),
            Bulk::Links(TabId::Sitemaps, filter) => in_sitemaps(c, filter),
            Bulk::RequestHeaders => headers(d, |r| &r.request_headers),
            Bulk::ResponseHeaders => headers(d, |r| r.shown_headers()),
            Bulk::Cookies => reports::cookies_of(d.records.iter()),
            Bulk::Structured(filter) => reports::structured_items(d, |r| c.shows(TabId::StructuredData, filter, r)),
            Bulk::RichResults => rich_results(c),
            Bulk::ReferringPages => {
                inspected(c, &["Referring Page", "Inspected URL"], |page, i| i.referring.iter().map(|u| vec![u.clone(), page.into()]).collect())
            }
            Bulk::InspectedSitemaps => inspected(c, &["Inspected URL", "Sitemap"], |page, i| i.sitemaps.iter().map(|u| vec![page.into(), u.clone()]).collect()),
            Bulk::ExactDuplicates => exact_duplicates(c),
            Bulk::NearDuplicates => near_duplicates(c),
            Bulk::SemanticallySimilar => {
                let shown = |r: &&PageRecord| c.shows(TabId::Content, FilterId::SemanticallySimilar, r);
                reports::similar(d, &c.analysis.options, &d.records.iter().filter(shown).map(|r| r.address.clone()).collect::<Vec<_>>())
            }
            Bulk::LanguageErrors => reports::build(Report::LanguageErrors, d, c.analysis, c.config, c.counts),
            Bulk::LanguageSummary => reports::build(Report::LanguageErrorsSummary, d, c.analysis, c.config, c.counts),
            Bulk::BlockedResources => {
                let failed = |r: &PageRecord| r.js.iter().flat_map(|j| j.blocked_urls()).map(|u| vec![r.address.clone(), u.clone()]).collect::<Vec<_>>();
                Table { rows: d.records.iter().flat_map(failed).collect(), ..Table::new(&["Source", "Destination"]) }
            }
            Bulk::JavaScriptIssues => reports::console_of(d.records.iter(), true),
            Bulk::Violations(filter) => reports::violations(d, filter, c.config),
            _ => Table::default(),
        }
    }
}

/// A few rows about each page Google's URL Inspection answered for.
fn inspected(c: &Crawl<'_>, headers: &[&str], rows: impl Fn(&str, &Inspection) -> Vec<Vec<String>>) -> Table {
    let mut t = Table::new(headers);
    for r in c.data.records.iter() {
        t.rows.extend(r.inspection.iter().flat_map(|i| rows(&r.address, i)));
    }
    t
}

/// Each problem of a page's rich results; an item without any has one line.
fn rich_results(c: &Crawl<'_>) -> Table {
    let columns = [Column::Address, Column::Segments, Column::Indexability, Column::IndexabilityStatus];
    let columns = columns.into_iter().filter(|col| *col != Column::Segments || !c.analysis.segments.is_empty()).collect::<Vec<_>>();
    let mut t = Table::new(&[]);
    t.headers = columns.iter().map(|col| col.header_in(c.analysis)).collect();
    t.headers.extend(["Rich Results", "Rich Results Type", "Severity", "Item Name", "Rich Results Issue Type"].map(String::from));
    for r in c.data.records.iter() {
        let Some(i) = &r.inspection else { continue };
        let page: Vec<String> = columns.iter().map(|col| col.value(r, c.analysis)).collect();
        for (kind, item) in i.kinds.iter().flat_map(|k| k.items.iter().map(move |item| (k, item))) {
            let mut row = |severity: &str, problem: &str| {
                let more = [i.rich_verdict(), &kind.name, severity, &item.name, problem].map(String::from);
                t.rows.push(page.iter().cloned().chain(more).collect());
            };
            if item.issues.is_empty() {
                row("", "");
            }
            item.issues.iter().for_each(|p| row(p.level(), &p.text));
        }
    }
    t
}

/// "Inlinks" or "Outlinks" for the name of a filter's export; none when the filter says it.
fn names_side(tab: TabId, filter: FilterId) -> Option<&'static str> {
    use FilterId as F;
    match (tab, filter) {
        (TabId::Links, _) | (TabId::JavaScript, _) => None,
        (TabId::Security, F::HttpUrls | F::HttpsUrls) => Some("Inlinks"),
        (TabId::Security, F::ProtocolRelative) => Some("Outlinks"),
        (TabId::Security, _) => None,
        _ => Some("Inlinks"),
    }
}

/// The links a filter is about.
fn filter_rule<'a>(c: &Crawl<'a>, tab: TabId, filter: FilterId) -> Option<Rule<'a>> {
    use FilterId as F;
    let d = c.data;
    let hyperlink = |l: &LinkRecord| l.kind == LinkKind::Hyperlink;
    // A page's links to itself aren't judged, as in the Links tab.
    let onward = move |l: &LinkRecord| hyperlink(l) && l.from != l.to && is_internal(d, l);
    let on = |columns, test: Test<'a>| Some(Rule { pages: Some((tab, filter)), inlinks: false, columns, test });
    let to = |test: Test<'a>| Some(Rule { pages: Some((tab, filter)), inlinks: true, columns: LINKS, test });
    match (tab, filter) {
        (TabId::Links, F::InternalNofollowOutlinks) => on(LINKS, Box::new(move |l| onward(l) && !l.follow)),
        (TabId::Links, F::NoAnchorTextOutlinks) => on(LINKS, Box::new(move |l| onward(l) && normalise_anchor(link_text(l)).is_empty())),
        (TabId::Links, F::NonDescriptiveAnchors) => {
            let phrases = anchor_phrases(&c.config.non_descriptive_anchors);
            on(LINKS, Box::new(move |l| onward(l) && is_non_descriptive(link_text(l), &phrases)))
        }
        (TabId::Links, F::UncrawlableOutlinks) => on(UNCRAWLABLE, Box::new(|l| !l.crawlable())),
        (TabId::Links, F::LocalhostOutlinks) => on(LINKS, Box::new(move |l| hyperlink(l) && is_localhost(&l.to))),
        (TabId::Links, F::EmptyAnchorTags) | (TabId::Security, F::FormUrlInsecure) | (TabId::Sitemaps, _) => None,
        (TabId::Links, _) => to(Box::new(hyperlink)),
        (TabId::Security, F::MixedContent) => on(MIXED, Box::new(|l| l.kind.is_resource() && l.to.starts_with("http://"))),
        (TabId::Security, F::UnsafeCrossOrigin) => on(CROSS_ORIGIN, Box::new(move |l| hyperlink(l) && !is_internal(d, l) && opens_unsafely(l))),
        (TabId::Security, F::ProtocolRelative) => on(PATHS, Box::new(|l| l.path_type == PathType::ProtocolRelative)),
        (TabId::JavaScript, _) => on(SCRIPTED, Box::new(move |l| hyperlink(l) && is_internal(d, l) && l.origin == LinkOrigin::Rendered)),
        _ => to(Box::new(|_| true)),
    }
}

/// A link that opens a new window which can reach back to this one.
fn opens_unsafely(l: &LinkRecord) -> bool {
    let rel = l.rel.to_ascii_lowercase();
    l.target.trim().eq_ignore_ascii_case("_blank") && !rel.contains("noopener") && !rel.contains("noreferrer")
}

/// The images that are at fault themselves, not every use of an image that is at fault somewhere.
fn image_rule<'a>(c: &Crawl<'a>, filter: FilterId) -> Option<Rule<'a>> {
    use FilterId as F;
    let (d, th) = (c.data, &c.config.thresholds);
    let (columns, test): (_, Test<'a>) = match filter {
        F::ImageOverKb => (IMAGE_SIZE, Box::new(move |l| d.get(&l.to).is_some_and(|r| r.size_bytes > th.image_over_kb * 1024))),
        F::MissingAltText => (ALT, Box::new(|l| l.alt.as_deref().is_some_and(|a| a.trim().is_empty()))),
        F::MissingAltAttribute => (ALT, Box::new(|l| l.alt.is_none())),
        F::AltOverChars => (ALT_LENGTH, Box::new(move |l| l.alt.as_deref().is_some_and(|a| a.chars().count() > th.alt_over_chars))),
        F::MissingSizeAttributes => (IMAGE_ATTRIBUTES, Box::new(|l| !l.has_size_attrs)),
        F::MissingImageTitle => (IMAGE_TITLE, Box::new(|l| !l.has_title)),
        F::WrongSizeImages => (IMAGE_SIZES, Box::new(move |l| d.get(&l.to).is_some_and(|r| crawlcraft_core::image_size::is_wrong(r, l)))),
        F::BackgroundImages => {
            return Some(Rule { pages: Some((TabId::Images, filter)), inlinks: true, columns: LINKS, test: Box::new(|l| l.origin == LinkOrigin::Dynamic) });
        }
        _ => (LINKS, Box::new(|_| true)),
    };
    Some(Rule { pages: None, inlinks: true, columns, test: Box::new(move |l| l.kind == LinkKind::Image && test(l)) })
}

impl Crawl<'_> {
    fn shows(&self, tab: TabId, filter: FilterId, r: &PageRecord) -> bool {
        matches(tab, filter, r, self.analysis, &self.config.thresholds)
    }

    /// The columns of `names` to write: those of segments only when there are some.
    fn columns(&self, names: &'static [&'static str]) -> Vec<&'static str> {
        names.iter().copied().filter(|n| !self.analysis.segments.is_empty() || !n.ends_with("Segments")).collect()
    }

    fn link_cell(&self, row: &LinkRow, column: &str) -> String {
        match column {
            "Source" => row.link.from.clone(),
            "Destination" => row.link.to.clone(),
            "Source Segments" => self.analysis.segment_names(&row.link.from),
            "Destination Segments" => self.analysis.segment_names(&row.link.to),
            "Alt Text Length" => row.link.alt.as_deref().unwrap_or_default().chars().count().to_string(),
            _ => row.named(column).to_string(),
        }
    }
}

/// Writes the links of `rule`, page by page in crawl order.
fn link_rows(c: &Crawl<'_>, rule: &Rule<'_>, to: Dest<'_>) -> std::io::Result<usize> {
    let d = c.data;
    let end = |l: &LinkRecord| if rule.inlinks { l.to.clone() } else { l.from.clone() };
    let wanted: Option<HashSet<&str>> =
        rule.pages.map(|(tab, filter)| d.records.iter().filter(|r| c.shows(tab, filter, r)).map(|r| r.address.as_str()).collect());
    let mut links: Vec<&LinkRecord> = d.links.iter().filter(|l| wanted.as_ref().is_none_or(|w| w.contains(end(l).as_str())) && (rule.test)(l)).collect();
    links.sort_by_key(|l| d.index.get(&end(l)).copied().unwrap_or(usize::MAX));
    let columns = c.columns(rule.columns);
    let rows = links.into_iter().map(|l| {
        let row = LinkRow::new(d, l);
        columns.iter().map(|name| c.link_cell(&row, name)).collect::<Vec<_>>()
    });
    sheet::write(to, &columns, rows)
}

/// The form addresses that aren't secure, read again from the kept source.
fn insecure_forms(c: &Crawl<'_>) -> Table {
    let mut t = Table::new(&["Source", "Form Address"]);
    for r in c.data.records.iter().filter(|r| c.shows(TabId::Security, FilterId::FormUrlInsecure, r)) {
        let (Some(source), Some(base)) = (r.html(), r.base()) else { continue };
        let actions = html::scan(source).form_actions;
        let insecure = actions.iter().filter_map(|a| urls::resolve(&base, a)).filter(|u| u.scheme() == "http");
        t.rows.extend(insecure.map(|u| vec![r.address.clone(), u.to_string()]));
    }
    t
}

/// The `<a>` tags with an empty address lead nowhere, so they are counted.
fn empty_anchors(c: &Crawl<'_>) -> Table {
    let pages = c.data.records.iter().filter(|r| c.shows(TabId::Links, FilterId::EmptyAnchorTags, r));
    Table { rows: pages.map(|r| vec![r.address.clone(), r.empty_hrefs.to_string()]).collect(), ..Table::new(&["Source", "Empty Anchor Tags"]) }
}

/// The sitemaps that list a filter's URLs.
fn in_sitemaps(c: &Crawl<'_>, filter: FilterId) -> Table {
    let mut t = Table::new(&["Source", "Destination", "Indexability", "Indexability Status", "Size (Bytes)", "Status Code", "Status"]);
    for r in c.data.records.iter().filter(|r| c.shows(TabId::Sitemaps, filter, r)) {
        for sitemap in c.data.sitemaps.found_in.get(&r.address).into_iter().flatten() {
            t.rows.push(vec![
                sitemap.to_string(),
                r.address.clone(),
                r.indexability.label().into(),
                r.indexability_status.clone(),
                if r.has(Item::PageSize) { r.size_bytes.to_string() } else { String::new() },
                r.status_code.to_string(),
                r.status.clone(),
            ]);
        }
    }
    t
}

/// Every URL's headers of one side, a column for each name.
fn headers(d: &CrawlData, of: impl Fn(&PageRecord) -> &[(String, String)]) -> Table {
    let mut names: Vec<String> = Vec::new();
    let mut at: HashMap<String, usize> = HashMap::new();
    let mut rows = Vec::new();
    for r in d.records.iter().filter(|r| !of(r).is_empty()) {
        let mut row = vec![r.address.clone()];
        for (name, value) in of(r) {
            let i = *at.entry(name.to_ascii_lowercase()).or_insert_with(|| {
                names.push(name.to_ascii_lowercase());
                names.len()
            });
            row.resize(row.len().max(i + 1), String::new());
            if let Some(cell) = row.get_mut(i) {
                if !cell.is_empty() {
                    cell.push_str(", ");
                }
                cell.push_str(value);
            }
        }
        rows.push(row);
    }
    rows.iter_mut().for_each(|r| r.resize(names.len() + 1, String::new()));
    let mut t = Table::new(&["Address"]);
    t.headers.extend(names);
    Table { rows, ..t }
}

/// Every page with each page that has the same text.
fn exact_duplicates(c: &Crawl<'_>) -> Table {
    let pages: Vec<&PageRecord> = c.data.records.iter().filter(|r| c.shows(TabId::Content, FilterId::ExactDuplicates, r)).collect();
    let mut same: HashMap<u64, Vec<&str>> = HashMap::new();
    for r in &pages {
        same.entry(r.hash).or_default().push(&r.address);
    }
    let mut t = Table::new(&["Address", "Exact Duplicate Address"]);
    for r in pages {
        let others = same.get(&r.hash).into_iter().flatten().filter(|o| **o != r.address);
        t.rows.extend(others.map(|o| vec![r.address.clone(), o.to_string()]));
    }
    t
}

/// Every page with each page that is nearly the same, the closest first.
fn near_duplicates(c: &Crawl<'_>) -> Table {
    let records = &c.data.records;
    let mut near: HashMap<&str, Vec<(f32, &str)>> = HashMap::new();
    near_pairs(records, &c.analysis.options, |a, b, alike| {
        near.entry(&a.address).or_default().push((alike, &b.address));
        near.entry(&b.address).or_default().push((alike, &a.address));
    });
    let mut t = Table::new(&["Address", "Near Duplicate Address", "Similarity"]);
    for r in records.iter() {
        let mut others = near.remove(r.address.as_str()).unwrap_or_default();
        others.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(b.1)));
        t.rows.extend(others.into_iter().map(|(alike, o)| vec![r.address.clone(), o.to_string(), format!("{:.2}", alike * 100.0)]));
    }
    t
}

/// Makes the folder. Unless `replace`, only a new one or an empty one will do: nothing is overwritten.
pub(crate) fn new_folder(path: &Path, replace: bool) -> Result<(), String> {
    let failed = |e: std::io::Error| format!("Couldn't write {}: {e}", path.display());
    std::fs::create_dir_all(path).map_err(failed)?;
    if !replace && std::fs::read_dir(path).map_err(failed)?.next().is_some() {
        return Err(format!("{} isn't empty: choose a new folder", path.display()));
    }
    Ok(())
}

/// Writes a file for each page that has `what`: as served under `original`, as rendered under
/// `rendered`, laid out by host and path.
fn pages(c: &Crawl<'_>, what: PageFile, folder: &Path) -> Result<usize, String> {
    new_folder(folder, c.replace)?;
    let area = c.config.content_area.cleaned();
    let options = &c.config.markdown;
    let mut n = 0;
    let mut paths = archive::Paths::default();
    if matches!(what, PageFile::Pdf | PageFile::PdfText) {
        for r in c.data.records.iter() {
            let (Ok(url), Some(bytes)) = (url::Url::parse(&r.address), page_bytes(what, false, r, c.config)) else { continue };
            let path = paths.claim(url.as_str(), archive::path_for(&url, false));
            // `/report` and `/guide.pdf` alike end in the type of the file written.
            let ending = |e: &str| path.extension().is_some_and(|x| x.eq_ignore_ascii_case(e));
            let ext = if what == PageFile::Pdf { "pdf" } else { "txt" };
            let to = folder.join(if ending(ext) { path.clone() } else { PathBuf::from(format!("{}.{ext}", path.display())) });
            write_whole(&to, &bytes).map_err(|e| format!("Couldn't write {}: {e}", to.display()))?;
            n += 1;
        }
        return Ok(n);
    }
    for r in c.data.records.iter().filter(|r| r.is_html()) {
        let Ok(url) = url::Url::parse(&r.address) else { continue };
        let path = paths.claim(url.as_str(), archive::path_for(&url, true));
        let mut write = |under: &str, ext: &str, bytes: &[u8]| {
            let to = folder.join(under).join(&path);
            // The name's own ending stays before the file type's (`a.html.md`).
            let to = if ext == "html" { to } else { to.with_extension(format!("{}.{ext}", to.extension().and_then(|e| e.to_str()).unwrap_or("html"))) };
            n += 1;
            write_whole(&to, bytes).map_err(|e| format!("Couldn't write {}: {e}", to.display()))
        };
        if what == PageFile::Screenshot {
            if let Some(png) = r.js.as_ref().and_then(|j| j.screenshot.as_ref()) {
                write("", "png", png)?;
            }
            continue;
        }
        for (under, source) in [("original", &r.source), ("rendered", &r.rendered_source)] {
            let Some(source) = source else { continue };
            if let Some((ext, text)) = page_file(what, source, r, &area, options) {
                write(under, ext, text.as_bytes())?;
            }
        }
    }
    Ok(n)
}

/// Writes the pictures or the sounds AI prompts made, in a folder for each prompt.
fn made_files(c: &Crawl<'_>, pictures: bool, folder: &Path) -> Result<usize, String> {
    let made = c.data.records.iter().flat_map(|r| {
        let files = r.ai.iter().filter_map(|(name, a)| if let Answer::File(f) = a { Some((name, f)) } else { None });
        files.filter(|(_, f)| ai::is_picture(f) == pictures).map(move |(name, f)| (r, name, f))
    });
    let mut made = made.peekable();
    if made.peek().is_none() {
        return Err(match pictures {
            true => "This export needs an AI prompt that makes images: add one in Configuration › API Access › AI".into(),
            false => "This export needs an AI prompt that makes speech: add one in Configuration › API Access › AI".into(),
        });
    }
    new_folder(folder, c.replace)?;
    let mut n = 0;
    let mut paths = archive::Paths::default();
    for (r, name, file) in made {
        let Ok(url) = url::Url::parse(&r.address) else { continue };
        let to = folder.join(paths.claim(&format!("{name}\n{url}"), archive::made_path_for(name, &url, r.is_html(), ai::ending(file))));
        write_whole(&to, file).map_err(|e| format!("Couldn't write {}: {e}", to.display()))?;
        n += 1;
    }
    Ok(n)
}

/// `what` of a page as served or as rendered, with a file's ending for it; `None` when there is
/// nothing.
pub fn page_text(what: PageFile, rendered: bool, r: &PageRecord, config: &CrawlConfig) -> Option<(&'static str, String)> {
    if let Some(pdf) = &r.pdf {
        let text = matches!(what, PageFile::Text | PageFile::PdfText) && !rendered && !pdf.text.is_empty();
        return text.then(|| ("txt", pdf.text.clone()));
    }
    let source = if rendered { r.rendered_source.as_deref() } else { r.source.as_deref() }?;
    page_file(what, source, r, &config.content_area.cleaned(), &config.markdown)
}

/// `what` of a page as a file's content: its text as [`page_text`] has it, or its screenshot.
pub fn page_bytes(what: PageFile, rendered: bool, r: &PageRecord, config: &CrawlConfig) -> Option<Vec<u8>> {
    match what {
        PageFile::Pdf => r.pdf.as_ref()?.file.as_ref().map(|f| f.to_vec()),
        PageFile::Screenshot => r.js.as_ref()?.screenshot.as_ref().map(|png| png.to_vec()),
        _ => page_text(what, rendered, r, config).map(|(_, text)| text.into_bytes()),
    }
}

/// `what` of a page's `source`, with the file's ending; `None` when there is nothing to write. The
/// options of the Markdown page say what to keep, whether or not it saves pages too.
fn page_file(what: PageFile, source: &str, r: &PageRecord, area: &ContentArea, options: &MarkdownExport) -> Option<(&'static str, String)> {
    match what {
        PageFile::Source => Some(("html", source.to_string())),
        PageFile::Text => {
            let text = crawlcraft_core::spelling::plain_text(source, area);
            (!text.is_empty()).then(|| ("txt", text + "\n"))
        }
        PageFile::Markdown => {
            let title = r.titles.first().map(String::as_str).unwrap_or_default();
            markdown::page(source, title, &r.address, &r.base()?, area, options).map(|text| ("md", text))
        }
        PageFile::Screenshot | PageFile::Pdf | PageFile::PdfText => None,
    }
}

/// Writes the pages of every issue found, a file or sheet for each, and a list of the issues.
fn issue_files(c: &Crawl<'_>, kind: Option<IssueKind>, to: Dest<'_>) -> Result<usize, String> {
    if to.book.is_none() {
        new_folder(to.path, c.replace)?;
    }
    let th = &c.config.thresholds;
    let mut found = issues::list(c.counts, c.config);
    found.retain(|i| kind.is_none_or(|k| k == i.kind));
    let failed = |path: &Path, e: std::io::Error| format!("Couldn't write {}: {e}", path.display());
    let list = to.table("issues_overview");
    reports::write(&issues::table(&found), Dest { path: &list, ..to }).map_err(|e| failed(&list, e))?;
    for i in &found {
        let path = to.table(&format!("{}_{}", i.tab.id(), slug(&i.filter.label(i.tab, th))));
        export::tab_rows(c.data, c.analysis, th, i.tab, i.filter, Dest { path: &path, ..to }).map_err(|e| failed(&path, e))?;
    }
    Ok(found.len() + 1)
}

/// `name` in lower case with `_` between its words.
pub(crate) fn slug(name: &str) -> String {
    name.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_ascii_lowercase).collect::<Vec<_>>().join("_")
}

/// The menu, with the links behind each of `searches` custom searches and `extractors` custom
/// extractors.
pub fn menu(searches: usize, extractors: usize) -> Vec<Node> {
    use FilterId as F;
    let one = Node::One;
    let links = |tab: TabId, filters: &[FilterId]| filters.iter().map(|f| one(Bulk::Links(tab, *f))).collect::<Vec<_>>();
    let but_all = |tab: TabId| tab.filters().into_iter().filter(|f| *f != F::All).collect::<Vec<_>>();
    let nth = |n: usize| 0..n.min(usize::from(u8::MAX)) as u8;
    let codes = |side: Option<Side>| {
        let of_side =
            TabId::ResponseCodes.filters().into_iter().filter(|f| f.response_parts().is_some_and(|(s, k)| s == side && (side.is_some() || k != Resp::All)));
        links(TabId::ResponseCodes, &of_side.collect::<Vec<_>>())
    };
    let mut all_links = vec![one(Bulk::Links(TabId::ResponseCodes, F::All)), one(Bulk::AllOutlinks), one(Bulk::AnchorText), one(Bulk::ExternalLinks)];
    all_links.extend(links(
        TabId::Links,
        &[
            F::UncrawlableOutlinks,
            F::InternalNofollowOutlinks,
            F::NoAnchorTextOutlinks,
            F::NonDescriptiveAnchors,
            F::EmptyAnchorTags,
            F::FollowNofollowInlinks,
            F::NofollowInlinksOnly,
            F::LocalhostOutlinks,
            F::NonIndexableInlinksOnly,
        ],
    ));
    let mut images = links(TabId::Images, &[F::All, F::MissingAltText, F::MissingAltAttribute]);
    images.push(one(Bulk::ImagesWithoutAlt));
    images.extend(links(
        TabId::Images,
        &[F::ImageOverKb, F::AltOverChars, F::BackgroundImages, F::WrongSizeImages, F::MissingSizeAttributes, F::MissingImageTitle],
    ));
    let mut javascript = vec![one(Bulk::BlockedResources)];
    javascript.extend(links(TabId::JavaScript, &[F::ContainsJsLinks]));
    javascript.push(one(Bulk::JavaScriptIssues));
    let mut accessibility = vec![one(Bulk::Violations(F::All))];
    accessibility.extend(Level::ALL.into_iter().map(|level| {
        let rules = a11y::RULES.iter().enumerate().filter(|(_, r)| r.level == level).map(|(i, _)| one(Bulk::Violations(F::A11yRule(i as u16))));
        Node::Group(level.label(), std::iter::once(one(Bulk::Violations(F::A11yLevel(level)))).chain(rules).collect())
    }));
    let mut menu = vec![
        one(Bulk::QueuedUrls),
        Node::Group("Links", all_links),
        Node::Group(
            "Web",
            vec![
                one(Bulk::Pages(PageFile::Screenshot)),
                one(Bulk::ArchivedSite),
                one(Bulk::Pages(PageFile::Source)),
                one(Bulk::Pages(PageFile::Text)),
                one(Bulk::Pages(PageFile::Markdown)),
                one(Bulk::Pages(PageFile::Pdf)),
                one(Bulk::Pages(PageFile::PdfText)),
                one(Bulk::RequestHeaders),
                one(Bulk::ResponseHeaders),
                one(Bulk::Cookies),
            ],
        ),
        Node::Group(
            "Path Type",
            [PathType::Absolute, PathType::ProtocolRelative, PathType::RootRelative, PathType::PathRelative].map(|p| one(Bulk::PathType(p))).into(),
        ),
        Node::Group(
            "Security",
            links(TabId::Security, &[F::HttpUrls, F::HttpsUrls, F::MixedContent, F::FormUrlInsecure, F::UnsafeCrossOrigin, F::ProtocolRelative]),
        ),
        Node::Group(
            "Response Codes",
            vec![
                Node::Group("Internal & External", codes(None)),
                Node::Group("Internal", codes(Some(Side::Internal))),
                Node::Group("External", codes(Some(Side::External))),
            ],
        ),
        Node::Group("Content", {
            let mut v = vec![one(Bulk::ExactDuplicates), one(Bulk::NearDuplicates), one(Bulk::SemanticallySimilar)];
            v.extend(links(TabId::Content, &[F::Soft404]));
            v.extend([one(Bulk::LanguageErrors), one(Bulk::LanguageSummary)]);
            v
        }),
        Node::Group("Images", images),
        Node::Group("Canonicals", links(TabId::Canonicals, &but_all(TabId::Canonicals))),
        Node::Group("Directives", links(TabId::Directives, &but_all(TabId::Directives))),
        Node::Group("JavaScript", javascript),
        Node::Group("AMP", links(TabId::Amp, &but_all(TabId::Amp))),
        Node::Group("Structured Data", but_all(TabId::StructuredData).into_iter().filter(|f| *f != F::Missing).map(|f| one(Bulk::Structured(f))).collect()),
        Node::Group("Sitemaps", links(TabId::Sitemaps, &[F::InSitemap, F::OrphanUrls, F::NonIndexableInSitemap, F::InMultipleSitemaps])),
    ];
    if searches > 0 {
        menu.push(Node::Group("Custom Search", links(TabId::CustomSearch, &nth(searches).map(F::CustomSearch).collect::<Vec<_>>())));
    }
    if extractors > 0 {
        menu.push(Node::Group("Custom Extraction", links(TabId::CustomExtraction, &nth(extractors).map(F::Extractor).collect::<Vec<_>>())));
    }
    menu.extend([
        Node::Group("URL Inspection", [Bulk::RichResults, Bulk::ReferringPages, Bulk::InspectedSitemaps].map(one).into()),
        Node::Group("Accessibility", accessibility),
        Node::Group("Issues", [None, Some(IssueKind::Issue), Some(IssueKind::Warning), Some(IssueKind::Opportunity)].map(|k| one(Bulk::Issues(k))).into()),
        Node::Group("AI", vec![one(Bulk::AiImages), one(Bulk::AiSpeech)]),
    ]);
    menu
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_export_is_found_by_an_id_of_its_own() {
        let all = Bulk::all();
        let ids: HashSet<String> = all.iter().map(|b| b.id()).collect();
        assert_eq!(ids.len(), all.len());
        assert!(all.iter().all(|b| Bulk::from_id(&b.id()) == Some(*b)));
        let third = Bulk::Links(TabId::CustomSearch, FilterId::CustomSearch(2));
        assert_eq!(Bulk::from_id(&third.id()), Some(third));
    }
}
