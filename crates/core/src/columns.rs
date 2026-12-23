//! The main tables' columns: which ones each tab and filter shows, and what a page's cells say.

use crate::changes::{Check, When, change};
use crate::crawl_analysis::Step;
use crate::page::{Hreflang, LinkKind, PageRecord, by_origin};
use crate::pagespeed::Metric;
use crate::search_console::Measure;
use crate::spelling::ErrorKind;
use crate::structured::Severity;
use crate::tabs::{Analysis, FilterId, Resp, TabId, page_co2, page_rating, readability_band, readability_rank, refresh_target};
use crate::url_inspection::Detail;
use crate::{pixels, urls};

/// Which element an "Occurrences" column counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Element {
    Title,
    Meta,
    Keywords,
    H1,
    H2,
    Canonical,
    Robots,
    Pagination,
    Hreflang,
}

/// What a page can have several of. Each has its own columns: Title 1, Title 2...
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Many {
    Title,
    Meta,
    Keywords,
    H1,
    H2,
    MetaRobots,
    XRobots,
    MetaRefresh,
    Canonical,
    Next,
    Prev,
    Hreflang,
    /// The same four, as the `Link` response header names them.
    HttpCanonical,
    HttpNext,
    HttpPrev,
    HttpHreflang,
    /// The language versions XML sitemaps name.
    SitemapHreflang,
    /// The robots tags of the HTML as sent, and of the rendered page.
    HtmlRobots,
    JsRobots,
    SchemaType,
    RichFeature,
}

/// What a column shows of one of several.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    Text,
    Length,
    Pixels,
    /// The address an hreflang entry names.
    Url,
}

impl Many {
    pub(crate) const ALL: [Many; 21] = [
        Many::Title,
        Many::Meta,
        Many::Keywords,
        Many::H1,
        Many::H2,
        Many::MetaRobots,
        Many::XRobots,
        Many::MetaRefresh,
        Many::Canonical,
        Many::Next,
        Many::Prev,
        Many::Hreflang,
        Many::HttpCanonical,
        Many::HttpNext,
        Many::HttpPrev,
        Many::HttpHreflang,
        Many::SitemapHreflang,
        Many::HtmlRobots,
        Many::JsRobots,
        Many::SchemaType,
        Many::RichFeature,
    ];

    /// How many of them get columns at most.
    fn limit(self) -> usize {
        match self {
            // Only the header's first counts.
            Many::HttpCanonical => 1,
            Many::Title | Many::H1 | Many::H2 | Many::Canonical | Many::Next | Many::Prev | Many::HttpNext | Many::HttpPrev | Many::MetaRefresh => 2,
            Many::Meta | Many::Keywords | Many::MetaRobots | Many::XRobots | Many::HtmlRobots | Many::JsRobots => 20,
            Many::SchemaType | Many::RichFeature => 30,
            Many::Hreflang | Many::HttpHreflang | Many::SitemapHreflang => 500,
        }
    }

    fn list(self, r: &PageRecord) -> &[String] {
        let js = r.js.as_deref();
        match self {
            Many::Title => &r.titles,
            Many::Meta => &r.meta_descriptions,
            Many::Keywords => &r.meta_keywords,
            Many::H1 => &r.h1,
            Many::H2 => &r.h2,
            Many::MetaRobots => &r.meta_robots,
            Many::XRobots => r.x_robots_tag.as_slice(),
            Many::MetaRefresh => r.meta_refresh.as_slice(),
            Many::Canonical => by_origin(&r.canonicals, r.from_header.canonicals).0,
            Many::HttpCanonical => by_origin(&r.canonicals, r.from_header.canonicals).1,
            Many::Next => by_origin(&r.rel_next, r.from_header.next).0,
            Many::HttpNext => by_origin(&r.rel_next, r.from_header.next).1,
            Many::Prev => by_origin(&r.rel_prev, r.from_header.prev).0,
            Many::HttpPrev => by_origin(&r.rel_prev, r.from_header.prev).1,
            Many::HtmlRobots => js.map_or(&r.meta_robots, |j| &j.raw_meta_robots),
            Many::JsRobots => js.map_or(&[], |_| &r.meta_robots),
            Many::SchemaType => &r.structured.types,
            Many::Hreflang | Many::HttpHreflang | Many::SitemapHreflang | Many::RichFeature => &[],
        }
    }

    fn hreflang(self, r: &PageRecord) -> &[Hreflang] {
        let [(html, _), (http, _), (sitemap, _)] = r.hreflang_by_origin();
        match self {
            Many::HttpHreflang => http,
            Many::SitemapHreflang => sitemap,
            _ => html,
        }
    }

    /// How many of them `r` has.
    pub(crate) fn count(self, r: &PageRecord) -> usize {
        match self {
            Many::Hreflang | Many::HttpHreflang | Many::SitemapHreflang => self.hreflang(r).len(),
            Many::RichFeature => r.structured.features.len(),
            _ => self.list(r).len(),
        }
    }

    fn value(self, part: Part, i: usize, r: &PageRecord) -> String {
        let text = match self {
            Many::Hreflang | Many::HttpHreflang | Many::SitemapHreflang => self.hreflang(r).get(i).map(|h| if part == Part::Url { &h.url } else { &h.code }),
            Many::RichFeature => r.structured.features.get(i).map(|f| &f.feature),
            _ => self.list(r).get(i),
        };
        match part {
            Part::Text | Part::Url => text.cloned().unwrap_or_default(),
            // The first is there to be measured even when the page has none.
            Part::Length | Part::Pixels if text.is_none() && i > 0 => String::new(),
            Part::Length => text.map_or(0, |t| t.chars().count()).to_string(),
            Part::Pixels if self == Many::Title => text.map_or(0, |t| pixels::title_width(t)).to_string(),
            Part::Pixels => text.map_or(0, |t| pixels::description_width(t)).to_string(),
        }
    }

    fn header(self, part: Part, n: usize) -> String {
        let name = match self {
            Many::Title => format!("Title {n}"),
            Many::Meta => format!("Meta Description {n}"),
            Many::Keywords => format!("Meta Keywords {n}"),
            Many::H1 => format!("H1-{n}"),
            Many::H2 => format!("H2-{n}"),
            Many::MetaRobots => format!("Meta Robots {n}"),
            Many::XRobots => format!("X-Robots-Tag {n}"),
            Many::MetaRefresh => format!("Meta Refresh {n}"),
            Many::Canonical => format!("Canonical Link Element {n}"),
            Many::Next => format!("rel=\"next\" {n}"),
            Many::Prev => format!("rel=\"prev\" {n}"),
            Many::Hreflang => format!("HTML hreflang {n}"),
            Many::HttpCanonical => "HTTP Canonical".into(),
            Many::HttpNext => format!("HTTP rel=\"next\" {n}"),
            Many::HttpPrev => format!("HTTP rel=\"prev\" {n}"),
            Many::HttpHreflang => format!("HTTP hreflang {n}"),
            Many::SitemapHreflang => format!("Sitemap hreflang {n}"),
            Many::HtmlRobots => format!("HTML Meta Robots {n}"),
            Many::JsRobots => format!("Rendered HTML Meta Robots {n}"),
            Many::SchemaType => format!("Type-{n}"),
            Many::RichFeature => format!("Feature-{n}"),
        };
        match part {
            Part::Text => name,
            Part::Length => format!("{name} Length"),
            Part::Pixels => format!("{name} Pixel Width"),
            Part::Url => format!("{name} URL"),
        }
    }
}

/// How many different pages a page links to, and how many of those only its scripts do.
#[derive(Clone, Copy, Debug, Default)]
pub struct LinkCounts {
    pub unique: u32,
    pub unique_js: u32,
    pub external: u32,
    pub external_js: u32,
}

/// What the Social tab shows of an image.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ImageFact {
    Bytes,
    Dimensions,
    Ratio,
}

impl ImageFact {
    fn of(self, image: crate::crosspage::SocialImage) -> String {
        match self {
            ImageFact::Bytes => image.bytes.map(|b| b.to_string()).unwrap_or_default(),
            ImageFact::Dimensions => pixels(image.size),
            ImageFact::Ratio => image.size.map(|(w, h)| format!("{:.2}:1", crate::crosspage::ratio(w, h))).unwrap_or_default(),
        }
    }
}

fn pixels(size: Option<(u32, u32)>) -> String {
    size.map(|(w, h)| format!("{w}x{h}")).unwrap_or_default()
}

/// A table column.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Column {
    Address,
    ContentType,
    StatusCode,
    Status,
    Indexability,
    IndexabilityStatus,
    /// One of several elements, by its place in the page.
    Nth(Many, Part, u16),
    AmpHtml,
    Size,
    Transferred,
    TotalTransferred,
    Co2,
    CarbonRating,
    WordCount,
    SentenceCount,
    WordsPerSentence,
    ReadingEase,
    Readability,
    TextRatio,
    CrawlDepth,
    FolderDepth,
    LinkScore,
    Inlinks,
    UniqueInlinks,
    UniqueJsInlinks,
    ImageInlinks,
    /// The share of the crawl's pages that link to it.
    ShareOfPages,
    Outlinks,
    UniqueOutlinks,
    UniqueJsOutlinks,
    ExternalOutlinks,
    UniqueExternalOutlinks,
    UniqueExternalJsOutlinks,
    ResponseTime,
    RobotsLine,
    RedirectUrl,
    RedirectType,
    Cookies,
    Language,
    HttpVersion,
    LastModified,
    PdfSubject,
    PdfAuthor,
    PdfCreated,
    PdfModified,
    PdfPageCount,
    Hash,
    UrlLength,
    EncodedAddress,
    CrawlTimestamp,
    AltText,
    Occurrences(Element),
    /// All its structured data types in one text, for rules; the table has a column for each.
    AllTypes,
    TotalTypes,
    UniqueTypes,
    SchemaErrors,
    SchemaWarnings,
    RichErrors,
    RichWarnings,
    RichFeatures,
    JsonLd,
    Microdata,
    Rdfa,
    ParseErrors,
    InSitemaps,
    SitemapEntries,
    /// The names of the segments the URL is in.
    Segments,
    /// The first value of an Open Graph or card tag, by its name (`og:title`).
    SocialTag(&'static str),
    /// Facts about the first image a page names for sharing.
    OgImage(ImageFact),
    XImage(ImageFact),
    /// An image's own pixels.
    ImageDimensions,
    ClosestSimilarity,
    NearDuplicateCount,
    ClosestSimilar,
    SimilarScore,
    SimilarCount,
    Relevance,
    Viewport,
    MobileAlt,
    A11yAll,
    A11yLevel(crate::a11y::Level),
    /// Whether the PageSpeed API answered, or why not.
    PageSpeedStatus,
    PageSpeed(Metric),
    /// One of the page's numbers in Google Analytics.
    Analytics(crate::analytics::Metric),
    /// One of its numbers in Search Console.
    Search(crate::search_console::Measure),
    /// A part of URL Inspection's answer about it.
    Inspection(Detail),
    /// One of Majestic's metrics about it.
    Majestic(crate::majestic::Cell),
    /// One of Ahrefs' metrics about it.
    Ahrefs(crate::ahrefs::Cell),
    /// One of Moz's metrics about it.
    Moz(crate::moz::Cell),
    /// Whether the AI prompts were answered, and what failed.
    AiStatus,
    /// An AI prompt's answer.
    Ai(u8),
    HtmlWordCount,
    JsWordCount,
    WordCountChange,
    JsWordPercent,
    HtmlTitle,
    JsTitle,
    HtmlH1,
    JsH1,
    HtmlMeta,
    JsMeta,
    HtmlCanonical,
    JsCanonical,
    /// The `#!` form of an address of the old AJAX crawling scheme, and the one it is fetched by.
    PrettyUrl,
    UglyUrl,
    /// Console entries of one level (`error`, `warning`, `info`, `debug`, `issue`).
    JsConsole(&'static str),
    /// Matches of a custom search, by position.
    SearchHits(u8),
    /// The n-th value of an extractor: (extractor, value).
    Extracted(u8, u8),
    /// The n-th value of a Custom JavaScript extraction: (extraction, value).
    Snippet(u8, u8),
    /// Spelling & Grammar: every error, those of a kind, and the language it was checked in.
    AllLanguageErrors,
    LanguageErrors(ErrorKind),
    CheckedLanguage,
    /// Another column's cell as one of two compared crawls has it.
    Compared(When, &'static Column),
    /// How much a page changed in something that is a number, and that in percent.
    Change(Check),
    ChangePercent(Check),
    /// How much of the text of both crawls' pages is the same.
    SimilarityMatch,
}

use Column as C;

const fn nth(m: Many) -> Column {
    C::Nth(m, Part::Text, 0)
}

const fn length(m: Many) -> Column {
    C::Nth(m, Part::Length, 0)
}

const fn pixels_of(m: Many) -> Column {
    C::Nth(m, Part::Pixels, 0)
}

const RESPONSE: [Column; 3] = [C::ContentType, C::StatusCode, C::Status];
static INDEXABILITY: [Column; 2] = [C::Indexability, C::IndexabilityStatus];
const TITLE: [Column; 3] = [nth(Many::Title), length(Many::Title), pixels_of(Many::Title)];
const META: [Column; 3] = [nth(Many::Meta), length(Many::Meta), pixels_of(Many::Meta)];
const KEYWORDS: [Column; 2] = [nth(Many::Keywords), length(Many::Keywords)];
const H1: [Column; 2] = [nth(Many::H1), length(Many::H1)];
const H2: [Column; 2] = [nth(Many::H2), length(Many::H2)];
const ROBOTS: [Column; 2] = [nth(Many::MetaRobots), nth(Many::XRobots)];
const PAGINATION: [Column; 4] = [nth(Many::Next), nth(Many::Prev), nth(Many::HttpNext), nth(Many::HttpPrev)];
const CANONICALS: [Column; 2] = [nth(Many::Canonical), nth(Many::HttpCanonical)];
const WEIGHT: [Column; 5] = [C::Size, C::Transferred, C::TotalTransferred, C::Co2, C::CarbonRating];
const READING: [Column; 5] = [C::WordCount, C::SentenceCount, C::WordsPerSentence, C::ReadingEase, C::Readability];
const OUTLINKS: [Column; 6] =
    [C::Outlinks, C::UniqueOutlinks, C::UniqueJsOutlinks, C::ExternalOutlinks, C::UniqueExternalOutlinks, C::UniqueExternalJsOutlinks];

/// What the Change Detection tab shows of both crawls under All.
static COMPARED: [Column; 12] = [
    C::Indexability,
    nth(Many::Title),
    nth(Many::Meta),
    nth(Many::H1),
    C::WordCount,
    C::CrawlDepth,
    C::Inlinks,
    C::UniqueInlinks,
    C::Outlinks,
    C::UniqueOutlinks,
    C::ExternalOutlinks,
    C::UniqueExternalOutlinks,
];

/// A column of both crawls.
fn both(c: &'static Column) -> [Column; 2] {
    When::BOTH.map(|when| C::Compared(when, c))
}

/// The columns of a filter of the Change Detection tab: what it is about in both crawls, how much that changed, and
/// for what is on the page itself whether it could be indexed.
fn changes(filter: FilterId) -> Vec<Column> {
    let mut v = vec![C::Address];
    let FilterId::Changed(check) = filter else {
        v.extend(COMPARED.iter().flat_map(both));
        return v;
    };
    let (of, on_page): (&'static Column, bool) = match check {
        Check::Indexability => (&C::Indexability, true),
        Check::PageTitles => (&const { nth(Many::Title) }, true),
        Check::MetaDescription => (&const { nth(Many::Meta) }, true),
        Check::H1 => (&const { nth(Many::H1) }, true),
        Check::WordCount | Check::Content => (&C::WordCount, true),
        Check::CrawlDepth => (&C::CrawlDepth, false),
        Check::Inlinks => (&C::Inlinks, false),
        Check::UniqueInlinks => (&C::UniqueInlinks, false),
        Check::InternalOutlinks => (&C::Outlinks, false),
        Check::UniqueInternalOutlinks => (&C::UniqueOutlinks, false),
        Check::ExternalOutlinks => (&C::ExternalOutlinks, false),
        Check::UniqueExternalOutlinks => (&C::UniqueExternalOutlinks, false),
        Check::StructuredDataTypes => (&C::UniqueTypes, false),
    };
    match check {
        Check::Indexability => v.push(C::StatusCode),
        Check::Content => {
            v.extend([C::SimilarityMatch, C::ChangePercent(check)]);
            v.extend(both(of));
        }
        _ => v.extend(both(of)),
    }
    if check == Check::WordCount || !on_page {
        v.extend([C::Change(check), C::ChangePercent(check)]);
    }
    if on_page {
        v.extend(When::BOTH.iter().flat_map(|&when| INDEXABILITY.iter().map(move |c| C::Compared(when, c))));
    }
    if check == Check::Indexability {
        v.extend(CANONICALS.iter().chain(&ROBOTS));
    }
    v.push(C::CrawlTimestamp);
    v
}

/// One list out of several.
fn join(parts: &[&[Column]]) -> Vec<Column> {
    parts.concat()
}

impl TabId {
    /// The columns of `filter`, with the first of those a page can have several of.
    fn list(self, filter: FilterId) -> Vec<Column> {
        const ADDRESS: &[Column] = &[C::Address];
        let count = |e: Element| [C::Occurrences(e)];
        match self {
            TabId::Internal => join(&[
                ADDRESS,
                &RESPONSE,
                &INDEXABILITY,
                &TITLE,
                &META,
                &KEYWORDS,
                &H1,
                &H2,
                &ROBOTS,
                &[nth(Many::MetaRefresh), nth(Many::Canonical)],
                &PAGINATION,
                &[C::AmpHtml],
                &WEIGHT,
                &READING,
                &[C::TextRatio, C::CrawlDepth, C::FolderDepth, C::LinkScore, C::Inlinks, C::UniqueInlinks, C::UniqueJsInlinks, C::ShareOfPages],
                &OUTLINKS,
                &[
                    C::ClosestSimilarity,
                    C::NearDuplicateCount,
                    C::ClosestSimilar,
                    C::SimilarScore,
                    C::SimilarCount,
                    C::Relevance,
                    C::LanguageErrors(ErrorKind::Spelling),
                    C::LanguageErrors(ErrorKind::Grammar),
                ],
                &[C::Hash, C::ResponseTime, C::LastModified, C::RedirectUrl, C::RedirectType, C::Cookies, C::Language, C::HttpVersion],
                &[C::MobileAlt, C::EncodedAddress, C::CrawlTimestamp],
            ]),
            TabId::External => join(&[ADDRESS, &RESPONSE, &[C::CrawlDepth, C::Inlinks]]),
            TabId::Security => join(&[ADDRESS, &RESPONSE, &[C::HttpVersion], &INDEXABILITY, &[nth(Many::Canonical)], &ROBOTS]),
            TabId::ResponseCodes => match filter {
                FilterId::BlockedByRobots | FilterId::Response(_, Resp::Blocked) => {
                    vec![C::Address, C::StatusCode, C::Status, C::Inlinks, C::RobotsLine]
                }
                _ => join(&[ADDRESS, &RESPONSE, &INDEXABILITY, &[C::Inlinks, C::ResponseTime, C::RedirectUrl, C::RedirectType]]),
            },
            TabId::Url => join(&[ADDRESS, &RESPONSE, &INDEXABILITY, &[C::Hash, C::UrlLength, nth(Many::Canonical), C::EncodedAddress]]),
            TabId::PageTitles => join(&[ADDRESS, &count(Element::Title), &TITLE, &INDEXABILITY]),
            TabId::MetaDescription => join(&[ADDRESS, &count(Element::Meta), &META, &INDEXABILITY]),
            TabId::MetaKeywords => join(&[ADDRESS, &count(Element::Keywords), &KEYWORDS, &INDEXABILITY]),
            TabId::H1 => join(&[ADDRESS, &count(Element::H1), &H1, &INDEXABILITY]),
            TabId::H2 => join(&[ADDRESS, &count(Element::H2), &H2, &INDEXABILITY]),
            TabId::Content => content(filter),
            TabId::Images => join(&[
                ADDRESS,
                &[C::ContentType, C::Size, C::Transferred, C::ImageInlinks],
                &INDEXABILITY,
                &[C::ImageDimensions, C::StatusCode, C::Status, C::AltText],
            ]),
            TabId::Canonicals => join(&[ADDRESS, &count(Element::Canonical), &INDEXABILITY, &CANONICALS, &ROBOTS, &PAGINATION]),
            TabId::Pagination => join(&[ADDRESS, &count(Element::Pagination), &INDEXABILITY, &PAGINATION, &CANONICALS, &ROBOTS]),
            TabId::Directives => join(&[ADDRESS, &count(Element::Robots), &ROBOTS, &[nth(Many::MetaRefresh)], &CANONICALS, &INDEXABILITY]),
            TabId::Hreflang => join(&[
                ADDRESS,
                &[nth(Many::Title), C::Occurrences(Element::Hreflang), C::Language, nth(Many::Hreflang), C::Nth(Many::Hreflang, Part::Url, 0)],
                &[nth(Many::HttpHreflang), C::Nth(Many::HttpHreflang, Part::Url, 0)],
                &[nth(Many::SitemapHreflang), C::Nth(Many::SitemapHreflang, Part::Url, 0)],
                &INDEXABILITY,
            ]),
            TabId::JavaScript => javascript(filter),
            TabId::Links => join(&[ADDRESS, &INDEXABILITY, &[C::CrawlDepth, C::LinkScore, C::Inlinks, C::UniqueInlinks, C::ShareOfPages], &OUTLINKS]),
            TabId::Amp => join(&[
                ADDRESS,
                &RESPONSE,
                &INDEXABILITY,
                &TITLE,
                &H1,
                &[nth(Many::Canonical), C::Size, C::WordCount, C::TextRatio, C::CrawlDepth, C::LinkScore, C::ResponseTime],
            ]),
            TabId::StructuredData => join(&[
                ADDRESS,
                &[C::SchemaErrors, C::SchemaWarnings, C::RichErrors, C::RichWarnings, C::RichFeatures, nth(Many::RichFeature)],
                &[C::TotalTypes, C::UniqueTypes, nth(Many::SchemaType)],
                &INDEXABILITY,
                &[C::ParseErrors, C::JsonLd, C::Microdata, C::Rdfa],
            ]),
            TabId::Social => {
                const TAGS: [Column; 16] = [
                    C::SocialTag("og:url"),
                    C::SocialTag("og:title"),
                    C::SocialTag("og:description"),
                    C::SocialTag("og:image"),
                    C::OgImage(ImageFact::Bytes),
                    C::OgImage(ImageFact::Dimensions),
                    C::OgImage(ImageFact::Ratio),
                    C::SocialTag("twitter:card"),
                    C::SocialTag("twitter:site"),
                    C::SocialTag("twitter:creator"),
                    C::SocialTag("twitter:title"),
                    C::SocialTag("twitter:description"),
                    C::SocialTag("twitter:image"),
                    C::XImage(ImageFact::Bytes),
                    C::XImage(ImageFact::Dimensions),
                    C::XImage(ImageFact::Ratio),
                ];
                join(&[ADDRESS, &TAGS, &CANONICALS, &INDEXABILITY])
            }
            TabId::Sitemaps => join(&[ADDRESS, &RESPONSE, &INDEXABILITY, &[C::InSitemaps, C::SitemapEntries, C::Inlinks]]),
            TabId::Validation => join(&[ADDRESS, &RESPONSE, &INDEXABILITY, &WEIGHT]),
            TabId::Mobile => join(&[ADDRESS, &[C::Viewport, C::MobileAlt], &INDEXABILITY]),
            TabId::Accessibility => {
                let mut v = join(&[ADDRESS, &RESPONSE, &INDEXABILITY, &[C::A11yAll]]);
                v.extend(crate::a11y::Level::ALL.into_iter().map(C::A11yLevel));
                v
            }
            TabId::Ai => join(&[ADDRESS, &[C::AiStatus], &RESPONSE, &INDEXABILITY]),
            TabId::ChangeDetection => changes(filter),
            TabId::Analytics => join(&[&[C::Address, C::StatusCode, C::Nth(Many::Title, Part::Text, 0)], &INDEXABILITY]),
            TabId::SearchConsole => join(&[&[C::Address, C::StatusCode, C::Nth(Many::Title, Part::Text, 0)], &INDEXABILITY, &SEARCH]),
            TabId::PageSpeed => join(&[ADDRESS, &[C::PageSpeedStatus], &INDEXABILITY]),
            TabId::LinkMetrics => join(&[&[C::Address, C::StatusCode, C::Status], &INDEXABILITY]),
            TabId::CustomSearch | TabId::CustomExtraction | TabId::CustomJavaScript => join(&[ADDRESS, &RESPONSE]),
            _ => vec![C::Address, C::StatusCode, C::Status],
        }
    }

    /// The columns the table shows under `filter`: as many of each numbered one as the crawl's
    /// pages fill, and those of the custom searches, extractors, prompts and segments.
    pub fn columns_in(self, filter: FilterId, a: &Analysis) -> Vec<Column> {
        let mut v = numbered(&self.list(filter), a);
        match self {
            TabId::Analytics => v.extend(visits(a)),
            TabId::SearchConsole => v.extend(Detail::ALL.map(C::Inspection)),
            TabId::LinkMetrics => v.extend(links(a)),
            TabId::PageSpeed => insert_after(&mut v, C::PageSpeedStatus, speed(a)),
            TabId::CustomSearch | TabId::CustomExtraction | TabId::CustomJavaScript => v.extend(custom(a, filter).filter(|c| self.owns(*c))),
            TabId::Ai => {
                v.extend(prompts(a));
                v.push(C::CrawlTimestamp);
            }
            TabId::Internal => {
                let mut more: Vec<Column> = custom(a, filter).collect();
                if a.speed_read {
                    more.push(C::PageSpeedStatus);
                    more.extend(speed(a));
                }
                if a.visits_read {
                    more.extend(visits(a));
                }
                if a.searches_read {
                    more.extend(SEARCH);
                }
                if a.inspected {
                    more.extend(Detail::ALL.map(C::Inspection));
                }
                more.extend(links(a));
                more.extend(prompts(a));
                if a.rendered {
                    more.extend(CONSOLE);
                }
                if a.pdf_read {
                    more.extend(PDF);
                }
                insert_after(&mut v, C::HttpVersion, more);
            }
            _ => {}
        }
        if !a.segments.is_empty() && !v.is_empty() {
            v.push(C::Segments);
        }
        v
    }

    /// Whether the tab has other columns under `filter` than under All.
    pub fn own_columns(self, filter: FilterId) -> bool {
        self.list(filter) != self.list(FilterId::All)
    }

    /// The sort the table opens with under `filter`, so that duplicates stand together: the
    /// column, and whether the smallest comes first. The others open in the crawl's order.
    pub fn usual_sort(self, filter: FilterId) -> Option<(Column, bool)> {
        use FilterId as F;
        let column = match (self, filter) {
            (TabId::PageTitles, F::Duplicate) => nth(Many::Title),
            (TabId::MetaDescription, F::Duplicate) => nth(Many::Meta),
            (TabId::MetaKeywords, F::Duplicate) => nth(Many::Keywords),
            (TabId::H1, F::Duplicate) => nth(Many::H1),
            (TabId::H2, F::Duplicate) => nth(Many::H2),
            (TabId::Content, F::ExactDuplicates) => C::Hash,
            (TabId::Content, F::NearDuplicates) => return Some((C::ClosestSimilarity, false)),
            (TabId::Content, F::SemanticallySimilar) => return Some((C::SimilarScore, false)),
            (TabId::Content, F::LowRelevance) => C::Relevance,
            (TabId::Social, F::DuplicateOgTitle) => C::SocialTag("og:title"),
            (TabId::Social, F::DuplicateOgDescription) => C::SocialTag("og:description"),
            (TabId::Social, F::DuplicateXTitle) => C::SocialTag("twitter:title"),
            (TabId::Social, F::DuplicateXDescription) => C::SocialTag("twitter:description"),
            _ => return None,
        };
        Some((column, true))
    }

    /// Whether a custom column is this tab's.
    fn owns(self, c: Column) -> bool {
        matches!((self, c), (TabId::CustomSearch, C::SearchHits(_)) | (TabId::CustomExtraction, C::Extracted(..)) | (TabId::CustomJavaScript, C::Snippet(..)))
    }

    /// Every column the tab has, whatever the filter.
    pub fn every_column(self, a: &Analysis) -> Vec<Column> {
        let mut v = self.columns_in(FilterId::All, a);
        if matches!(self, TabId::ResponseCodes | TabId::Content | TabId::JavaScript) {
            for c in self.filters().into_iter().flat_map(|f| self.columns_in(f, a)) {
                if !v.contains(&c) {
                    v.push(c);
                }
            }
        }
        if self == TabId::StructuredData {
            v.push(C::AllTypes);
        }
        v
    }
}

const CONSOLE: [Column; 5] = [C::JsConsole("error"), C::JsConsole("warning"), C::JsConsole("info"), C::JsConsole("debug"), C::JsConsole("issue")];

const PDF: [Column; 5] = [C::PdfSubject, C::PdfAuthor, C::PdfCreated, C::PdfModified, C::PdfPageCount];

/// The Content tab's columns: what the filter is about.
fn content(filter: FilterId) -> Vec<Column> {
    use FilterId as F;
    let about: Vec<Column> = match filter {
        F::ExactDuplicates => vec![C::Hash],
        F::NearDuplicates => {
            return join(&[&[C::Address, C::ClosestSimilarity, C::NearDuplicateCount], &INDEXABILITY, &[nth(Many::Canonical)]]);
        }
        F::SemanticallySimilar => vec![C::ClosestSimilar, C::SimilarScore, C::SimilarCount],
        F::LowRelevance => vec![C::Relevance],
        F::LowContentPages => vec![C::WordCount],
        F::ReadabilityDifficult | F::ReadabilityVeryDifficult => READING.to_vec(),
        F::Soft404 => join(&[&TITLE, &H1, &H2, &[C::WordCount]]),
        F::LanguageErrors(kind) => vec![C::LanguageErrors(kind), C::CheckedLanguage],
        F::LoremIpsum => vec![C::WordCount],
        _ => join(&[
            &READING,
            &[C::ClosestSimilarity, C::NearDuplicateCount, C::ClosestSimilar, C::SimilarScore, C::SimilarCount, C::Relevance, C::AllLanguageErrors],
            &[C::LanguageErrors(ErrorKind::Spelling), C::LanguageErrors(ErrorKind::Grammar), C::CheckedLanguage, C::Hash],
        ]),
    };
    join(&[&[C::Address], &about, &INDEXABILITY])
}

/// The JavaScript tab's columns: both versions of what the filter is about.
fn javascript(filter: FilterId) -> Vec<Column> {
    use FilterId as F;
    const STATUS: [Column; 2] = [C::StatusCode, C::Status];
    const WORDS: [Column; 4] = [C::HtmlWordCount, C::JsWordCount, C::WordCountChange, C::JsWordPercent];
    const LINKS: [Column; 6] =
        [C::UniqueInlinks, C::UniqueJsInlinks, C::UniqueOutlinks, C::UniqueJsOutlinks, C::UniqueExternalOutlinks, C::UniqueExternalJsOutlinks];
    const ROBOTS: [Column; 2] = [nth(Many::HtmlRobots), nth(Many::JsRobots)];
    const AJAX: [Column; 2] = [C::PrettyUrl, C::UglyUrl];
    let about: &[Column] = match filter {
        F::OldAjaxUrls | F::OldAjaxMeta => return join(&[&[C::Address], &AJAX, &STATUS]),
        F::TitleJsOnly | F::TitleJsUpdated => &[C::HtmlTitle, C::JsTitle],
        F::H1JsOnly | F::H1JsUpdated => &[C::HtmlH1, C::JsH1],
        F::MetaJsOnly | F::MetaJsUpdated => &[C::HtmlMeta, C::JsMeta],
        F::CanonicalJsOnly | F::CanonicalMismatch => &[C::HtmlCanonical, C::JsCanonical],
        F::NoindexOnlyHtml | F::NofollowOnlyHtml => &ROBOTS,
        F::ContainsJsLinks => &LINKS,
        F::ContainsJsContent => &WORDS,
        F::BlockedResources => return TabId::ResponseCodes.list(F::All),
        F::JsErrors | F::JsWarnings | F::ChromeIssues => {
            return join(&[&[C::Address], &INDEXABILITY, &STATUS, &[C::JsConsole("error"), C::JsConsole("warning"), C::JsConsole("issue")]]);
        }
        _ => {
            return join(&[
                &[C::Address],
                &STATUS,
                &WORDS,
                &[C::HtmlTitle, C::JsTitle, C::HtmlH1, C::JsH1, C::HtmlMeta, C::JsMeta, C::HtmlCanonical, C::JsCanonical],
                &LINKS,
                &ROBOTS,
                &AJAX,
                &CONSOLE,
            ]);
        }
    };
    join(&[&[C::Address], about, &INDEXABILITY, &STATUS])
}

/// `list` with each numbered group repeated as often as the crawl's pages need it.
fn numbered(list: &[Column], a: &Analysis) -> Vec<Column> {
    let of = |c: &Column| if let C::Nth(m, ..) = c { Some(*m) } else { None };
    let mut out = Vec::with_capacity(list.len());
    for group in list.chunk_by(|x, y| of(x).is_some() && of(x) == of(y)) {
        match group.first().and_then(of) {
            None => out.extend(group),
            Some(m) => {
                let most = a.most.get(m as usize).copied().unwrap_or(0).clamp(1, m.limit()) as u16;
                out.extend((0..most).flat_map(|i| group.iter().map(move |c| if let C::Nth(m, part, _) = *c { C::Nth(m, part, i) } else { *c })));
            }
        }
    }
    out
}

fn insert_after(v: &mut Vec<Column>, after: Column, more: Vec<Column>) {
    let at = v.iter().position(|c| *c == after).map_or(v.len(), |i| i + 1);
    v.splice(at..at, more);
}

fn small(len: usize) -> std::ops::Range<u8> {
    0..len.min(usize::from(u8::MAX)) as u8
}

fn speed(a: &Analysis) -> Vec<Column> {
    Metric::all().filter(|m| a.options.pagespeed_metrics.contains(m)).map(C::PageSpeed).collect()
}

const SEARCH: [Column; 4] = [C::Search(Measure::Clicks), C::Search(Measure::Impressions), C::Search(Measure::Ctr), C::Search(Measure::Position)];

fn visits(a: &Analysis) -> impl Iterator<Item = Column> {
    a.options.analytics_metrics.iter().copied().map(C::Analytics)
}

/// The link providers' columns, of each that answered about a page.
fn links(a: &Analysis) -> impl Iterator<Item = Column> {
    let majestic = a.majestic_read.then(|| crate::majestic::Cell::chosen(&a.options.majestic_metrics)).into_iter().flatten().map(C::Majestic);
    let ahrefs = a.ahrefs_read.then(|| crate::ahrefs::Cell::chosen(&a.options.ahrefs_metrics)).into_iter().flatten().map(C::Ahrefs);
    let moz = a.moz_read.then(|| crate::moz::Cell::chosen(&a.options.moz_metrics)).into_iter().flatten().map(C::Moz);
    majestic.chain(ahrefs).chain(moz)
}

fn prompts(a: &Analysis) -> impl Iterator<Item = Column> {
    small(a.prompts.len()).map(C::Ai)
}

/// The columns of the custom searches, extractors and JavaScript extractions: one for each value
/// there is, at least one each; a filter that is one of them shows its own alone.
fn custom(a: &Analysis, filter: FilterId) -> impl Iterator<Item = Column> {
    let each = |names: &[String], widths: &[usize], column: fn(u8, u8) -> Column| {
        let width = |i: u8| widths.get(usize::from(i)).copied().unwrap_or(0).max(1);
        small(names.len()).flat_map(|i| small(width(i)).map(move |k| column(i, k))).collect::<Vec<_>>()
    };
    small(a.searches.len())
        .map(C::SearchHits)
        .chain(each(&a.extractors, &a.extract_width, C::Extracted))
        .chain(each(&a.snippets, &a.snippet_width, C::Snippet))
        .filter(move |c| match (filter, *c) {
            (FilterId::CustomSearch(i), C::SearchHits(n)) | (FilterId::Extractor(i), C::Extracted(n, _)) | (FilterId::Snippet(i), C::Snippet(n, _)) => i == n,
            _ => true,
        })
}

impl Column {
    pub fn header(self) -> String {
        if let C::Nth(m, part, i) = self {
            return m.header(part, usize::from(i) + 1);
        }
        if let C::Compared(when, c) = self {
            // Only the first of several is compared, so it needs no number.
            let name = match c {
                C::Nth(Many::Title, ..) => "Page Title".into(),
                C::Nth(Many::Meta, ..) => "Meta Description".into(),
                C::Nth(Many::H1, ..) => "H1".into(),
                c => c.header(),
            };
            return format!("{} {name}", when.label());
        }
        if let C::Majestic(cell) = self {
            return cell.heading();
        }
        if let C::Ahrefs(cell) = self {
            return cell.heading();
        }
        if let C::Moz(cell) = self {
            return cell.heading();
        }
        self.name().into()
    }

    /// The heading of a column there is one of.
    fn name(self) -> &'static str {
        match self {
            C::Address => "Address",
            C::Segments => "Segments",
            C::ContentType => "Content Type",
            C::StatusCode => "Status Code",
            C::Status => "Status",
            C::Indexability => "Indexability",
            C::IndexabilityStatus => "Indexability Status",
            C::Nth(..) => "",
            C::AmpHtml => "amphtml Link Element",
            C::Size => "Size (bytes)",
            C::Transferred => "Transferred (bytes)",
            C::TotalTransferred => "Total Transferred (bytes)",
            C::WordCount => "Word Count",
            C::SentenceCount => "Sentence Count",
            C::WordsPerSentence => "Average Words Per Sentence",
            C::TextRatio => "Text Ratio",
            C::CrawlDepth => "Crawl Depth",
            C::FolderDepth => "Folder Depth",
            C::LinkScore => "Link Score",
            C::Inlinks => "Inlinks",
            C::UniqueInlinks => "Unique Inlinks",
            C::UniqueJsInlinks => "Unique JS Inlinks",
            C::ImageInlinks => "IMG Inlinks",
            C::ShareOfPages => "% of Total",
            C::Outlinks => "Outlinks",
            C::UniqueOutlinks => "Unique Outlinks",
            C::UniqueJsOutlinks => "Unique JS Outlinks",
            C::ExternalOutlinks => "External Outlinks",
            C::UniqueExternalOutlinks => "Unique External Outlinks",
            C::UniqueExternalJsOutlinks => "Unique External JS Outlinks",
            C::ResponseTime => "Response Time",
            C::RobotsLine => "Matched Robots.txt Line",
            C::RedirectUrl => "Redirect URL",
            C::RedirectType => "Redirect Type",
            C::Cookies => "Cookies",
            C::Language => "Language",
            C::HttpVersion => "HTTP Version",
            C::LastModified => "Last Modified",
            C::PdfSubject => "PDF Subject",
            C::PdfAuthor => "PDF Author",
            C::PdfCreated => "PDF Created",
            C::PdfModified => "PDF Modified",
            C::PdfPageCount => "PDF Page Count",
            C::Hash => "Hash",
            C::UrlLength => "Length",
            C::EncodedAddress => "URL Encoded Address",
            C::CrawlTimestamp => "Crawl Timestamp",
            C::AltText => "Alt Text",
            C::Occurrences(_) => "Occurrences",
            C::AllTypes => "Types",
            C::TotalTypes => "Total Types",
            C::UniqueTypes => "Unique Types",
            C::Compared(..) => "",
            C::Change(_) => "Change",
            C::ChangePercent(_) => "Change %",
            C::SimilarityMatch => "Similarity Match %",
            C::SchemaErrors => "Errors",
            C::SchemaWarnings => "Warnings",
            C::RichErrors => "Rich Result Errors",
            C::RichWarnings => "Rich Result Warnings",
            C::RichFeatures => "Rich Result Features",
            C::JsonLd => "JSON-LD",
            C::Microdata => "Microdata",
            C::Rdfa => "RDFa",
            C::ParseErrors => "Parse Errors",
            C::InSitemaps => "Sitemaps",
            C::SitemapEntries => "Sitemap Entries",
            C::SocialTag(name) => name,
            C::OgImage(ImageFact::Bytes) => "OG Image Size (bytes)",
            C::OgImage(ImageFact::Dimensions) => "OG Image Dimensions",
            C::OgImage(ImageFact::Ratio) => "OG Image Ratio",
            C::XImage(ImageFact::Bytes) => "X Card Image Size (bytes)",
            C::XImage(ImageFact::Dimensions) => "X Card Image Dimensions",
            C::XImage(ImageFact::Ratio) => "X Card Image Ratio",
            C::ImageDimensions => "Dimensions",
            C::ReadingEase => "Flesch Reading Ease Score",
            C::Readability => "Readability",
            C::AllLanguageErrors => "Total Language Errors",
            C::LanguageErrors(k) => k.errors(),
            C::CheckedLanguage => "Checked As",
            C::Co2 => "CO2 (mg)",
            C::CarbonRating => "Carbon Rating",
            C::Viewport => "Viewport",
            C::MobileAlt => "Mobile Alternate Link",
            C::PageSpeedStatus => "PageSpeed Status",
            C::AiStatus => "AI Status",
            C::Ai(_) => "Prompt",
            C::PageSpeed(m) => m.info().label,
            C::Analytics(m) => m.info().heading,
            C::Search(m) => m.heading(),
            C::Inspection(d) => d.heading(),
            C::Majestic(_) | C::Ahrefs(_) | C::Moz(_) => "",
            C::A11yAll => "All Violations",
            C::A11yLevel(l) => match l {
                crate::a11y::Level::Wcag2A => "WCAG 2.0 A Violations",
                crate::a11y::Level::Wcag2AA => "WCAG 2.0 AA Violations",
                crate::a11y::Level::Wcag2AAA => "WCAG 2.0 AAA Violations",
                crate::a11y::Level::Wcag21A => "WCAG 2.1 A Violations",
                crate::a11y::Level::Wcag21AA => "WCAG 2.1 AA Violations",
                crate::a11y::Level::Wcag22AA => "WCAG 2.2 AA Violations",
                crate::a11y::Level::BestPractice => "Best Practice Violations",
            },
            C::HtmlWordCount => "HTML Word Count",
            C::JsWordCount => "Rendered HTML Word Count",
            C::WordCountChange => "Word Count Change",
            C::JsWordPercent => "JS Word Count %",
            C::HtmlTitle => "HTML Title",
            C::JsTitle => "Rendered HTML Title",
            C::HtmlH1 => "HTML H1",
            C::JsH1 => "Rendered HTML H1",
            C::HtmlMeta => "HTML Meta Description",
            C::JsMeta => "Rendered HTML Meta Description",
            C::HtmlCanonical => "HTML Canonical",
            C::JsCanonical => "Rendered HTML Canonical",
            C::PrettyUrl => "Pretty URL",
            C::UglyUrl => "Ugly URL",
            C::JsConsole("error") => "JS Error",
            C::JsConsole("warning") => "JS Warning",
            C::JsConsole("info") => "JS Info",
            C::JsConsole("debug") => "JS Debug",
            C::JsConsole(_) => "JS Issue",
            C::SearchHits(_) => "Custom Search",
            C::Extracted(..) => "Extractor",
            C::Snippet(..) => "Snippet",
            C::ClosestSimilarity => "Closest Near Duplicate Match",
            C::NearDuplicateCount => "No. Near Duplicates",
            C::ClosestSimilar => "Closest Semantically Similar Address",
            C::SimilarScore => "Semantic Similarity Score",
            C::SimilarCount => "No. Semantically Similar",
            C::Relevance => "Semantic Relevance Score",
        }
    }

    /// The first column of the numbered series it is in (Title 1 for Title 2), or itself.
    pub fn series(self) -> Column {
        match self {
            C::Nth(m, part, _) => C::Nth(m, part, 0),
            C::Extracted(i, _) => C::Extracted(i, 0),
            C::Snippet(i, _) => C::Snippet(i, 0),
            c => c,
        }
    }

    /// The name a column is kept by in saved settings: its English heading, and for the custom
    /// ones what kind it is, so a search called "Status" isn't taken for the Status column.
    pub fn key(self, a: &Analysis) -> String {
        let kind = match self {
            C::SearchHits(_) => "search",
            C::Extracted(..) => "extractor",
            C::Snippet(..) => "snippet",
            C::Ai(_) => "prompt",
            _ => return self.header(),
        };
        format!("{kind}:{}", self.header_in(a))
    }

    /// The column's heading, with custom searches and extractors named as configured.
    pub fn header_in(self, a: &Analysis) -> String {
        let named = |names: &[String], i: u8, base: &str| {
            names.get(usize::from(i)).filter(|n| !n.trim().is_empty()).cloned().unwrap_or_else(|| format!("{base} {}", u16::from(i) + 1))
        };
        match self {
            C::SearchHits(i) => named(&a.searches, i, "Filter"),
            C::Ai(i) => named(&a.prompts, i, "Prompt"),
            C::Extracted(i, k) => format!("{} {}", named(&a.extractors, i, "Extractor"), u16::from(k) + 1),
            C::Snippet(i, k) => format!("{} {}", named(&a.snippets, i, "Snippet"), u16::from(k) + 1),
            c => c.header(),
        }
    }

    /// Default width in points.
    pub fn width(self) -> f32 {
        match self {
            C::Nth(m, Part::Length, _) => {
                if matches!(m, Many::Meta | Many::Keywords) {
                    150.0
                } else {
                    100.0
                }
            }
            C::Nth(_, Part::Pixels, _) => 110.0,
            C::Nth(Many::Next | Many::Prev, ..) => 500.0,
            C::Nth(Many::Hreflang, Part::Text, _) => 123.0,
            C::Nth(Many::SchemaType, ..) => 100.0,
            C::Nth(Many::RichFeature, ..) => 150.0,
            C::Nth(..) | C::AmpHtml => 400.0,
            C::Address | C::RedirectUrl | C::EncodedAddress | C::MobileAlt | C::PrettyUrl | C::UglyUrl => 500.0,
            C::RobotsLine => 600.0,
            C::AltText | C::SocialTag(_) => 220.0,
            C::Ai(_) => 320.0,
            C::LastModified | C::Hash | C::PdfSubject => 250.0,
            C::ContentType | C::PageSpeedStatus | C::PageSpeed(_) | C::AiStatus | C::WordsPerSentence | C::A11yAll | C::A11yLevel(_) | C::ImageDimensions => {
                200.0
            }
            C::IndexabilityStatus | C::Segments => 156.0,
            C::SentenceCount | C::Readability => 160.0,
            C::UniqueExternalOutlinks | C::UniqueExternalJsOutlinks => 180.0,
            C::CrawlTimestamp | C::ClosestSimilarity | C::ExternalOutlinks | C::Analytics(_) => 150.0,
            C::Indexability | C::Status => 135.0,
            C::Compared(_, C::UniqueTypes) => 190.0,
            C::Compared(_, c) => c.width().max(126.0),
            C::SimilarityMatch | C::ChangePercent(Check::Content) => 112.0,
            C::Change(_) | C::ChangePercent(_) => 66.0,
            C::Majestic(c) if !c.numeric() => 200.0,
            C::Ahrefs(c) if !c.numeric() => 200.0,
            C::Moz(c) if !c.numeric() => 200.0,
            C::Majestic(_) | C::Ahrefs(_) | C::Moz(_) => 150.0,
            C::Inspection(d) => d.width(),
            C::ClosestSimilar => 500.0,
            C::SimilarScore | C::Relevance => 70.0,
            C::SimilarCount => 120.0,
            C::NearDuplicateCount | C::HtmlMeta | C::AllLanguageErrors => 140.0,
            C::JsMeta => 198.0,
            C::JsWordCount | C::JsCanonical => 166.0,
            C::WordCountChange | C::JsWordPercent => 136.0,
            C::HtmlWordCount | C::HtmlTitle | C::HtmlH1 | C::HtmlCanonical | C::JsTitle | C::JsH1 => 128.0,
            C::OgImage(ImageFact::Dimensions) | C::XImage(ImageFact::Dimensions) => 150.0,
            C::OgImage(_) | C::XImage(_) => 120.0,
            C::RedirectType | C::ReadingEase | C::UniqueOutlinks | C::UniqueJsOutlinks | C::RichErrors | C::RichWarnings | C::RichFeatures => 120.0,
            _ => 100.0,
        }
    }

    /// Whether its cells stand on the right, as in the original: the numbers, and Readability.
    pub fn numeric(self) -> bool {
        matches!(
            self,
            C::Nth(_, Part::Length | Part::Pixels, _)
                | C::StatusCode
                | C::PdfPageCount
                | C::Size
                | C::Transferred
                | C::TotalTransferred
                | C::WordCount
                | C::SentenceCount
                | C::WordsPerSentence
                | C::TextRatio
                | C::CrawlDepth
                | C::FolderDepth
                | C::LinkScore
                | C::Inlinks
                | C::UniqueInlinks
                | C::UniqueJsInlinks
                | C::ImageInlinks
                | C::ShareOfPages
                | C::Outlinks
                | C::UniqueOutlinks
                | C::UniqueJsOutlinks
                | C::ExternalOutlinks
                | C::UniqueExternalOutlinks
                | C::UniqueExternalJsOutlinks
                | C::ResponseTime
                | C::Cookies
                | C::UrlLength
                | C::Occurrences(_)
                | C::TotalTypes
                | C::UniqueTypes
                | C::SchemaErrors
                | C::SchemaWarnings
                | C::RichErrors
                | C::RichWarnings
                | C::RichFeatures
                | C::JsonLd
                | C::Microdata
                | C::Rdfa
                | C::ParseErrors
                | C::ReadingEase
                | C::Readability
                | C::AllLanguageErrors
                | C::LanguageErrors(_)
                | C::NearDuplicateCount
                | C::SimilarScore
                | C::SimilarCount
                | C::Relevance
                | C::Co2
                | C::A11yAll
                | C::A11yLevel(_)
                | C::Search(_)
                | C::Inspection(Detail::Days)
                | C::SearchHits(_)
                | C::HtmlWordCount
                | C::JsWordCount
                | C::WordCountChange
                | C::JsWordPercent
                | C::ClosestSimilarity
                | C::JsConsole(_)
                | C::InSitemaps
                | C::SitemapEntries
                | C::OgImage(ImageFact::Bytes | ImageFact::Ratio)
                | C::XImage(ImageFact::Bytes | ImageFact::Ratio)
                | C::Change(_)
                | C::ChangePercent(_)
                | C::SimilarityMatch
        ) || matches!(self, C::Compared(_, c) if c.numeric())
            || matches!(self, C::PageSpeed(m) if m.numeric())
            || matches!(self, C::Analytics(m) if m.numeric())
            || matches!(self, C::Majestic(c) if c.numeric())
            || matches!(self, C::Ahrefs(c) if c.numeric())
            || matches!(self, C::Moz(c) if c.numeric())
    }

    /// What the column sorts record `r` by: its cell, or for Readability the band's place.
    pub fn sort_value(self, r: &PageRecord, a: &Analysis) -> String {
        match (self, r.audit.reading_ease) {
            (C::Readability, Some(score)) if r.shows(self) => readability_rank(score).to_string(),
            _ => self.value(r, a),
        }
    }

    /// The cell text for record `r`.
    pub fn value(self, r: &PageRecord, a: &Analysis) -> String {
        if !r.shows(self) {
            return String::new();
        }
        let language = |of: &dyn Fn(&crate::spelling::PageErrors) -> String| r.audit.language.as_deref().map(of).unwrap_or_default();
        let similar = |of: &dyn Fn(&crate::embeddings::Closest) -> String| a.semantic.similar.get(&r.address).map(of).unwrap_or_default();
        let fetched = r.status_code > 0;
        let some = |v: &Option<String>| v.clone().unwrap_or_default();
        let compared = || a.changes.as_ref().and_then(|c| c.both(&r.address));
        let similarity = || a.changes.as_ref().and_then(|c| c.similarity(&r.address));
        let pdf = |of: &dyn Fn(&crate::page::PdfDetails) -> String| r.pdf.as_deref().map(of).unwrap_or_default();
        match self {
            C::Nth(m, part, i) => m.value(part, usize::from(i), r),
            C::Address => r.address.clone(),
            C::Segments => a.segment_names(&r.address),
            C::ContentType => r.content_type.clone(),
            C::StatusCode => r.status_code.to_string(),
            C::Status => r.status.clone(),
            C::Indexability => r.indexability.label().into(),
            C::IndexabilityStatus => r.indexability_status.clone(),
            C::AmpHtml => some(&r.audit.amphtml),
            C::Size => when(fetched, r.size_bytes),
            C::WordCount => when(r.is_html() && fetched, r.word_count),
            C::SentenceCount => when(r.audit.sentences > 0, r.audit.sentences),
            C::WordsPerSentence => r.audit.words_per_sentence.map(|n| format!("{n:.3}")).unwrap_or_default(),
            C::TextRatio => r.audit.text_ratio.map(|n| format!("{n:.2}")).unwrap_or_default(),
            C::CrawlDepth => r.crawl_depth.to_string(),
            C::FolderDepth => urls::folder_depth(&r.address).to_string(),
            C::LinkScore => a.link_scores.get(&r.address).map(u8::to_string).unwrap_or_default(),
            C::Inlinks | C::UniqueInlinks | C::UniqueJsInlinks | C::ImageInlinks | C::ShareOfPages => inlinks(self, &r.address, a),
            C::Outlinks => r.outlinks.to_string(),
            C::ExternalOutlinks => r.external_outlinks.to_string(),
            C::UniqueOutlinks => a.outlinks_of(&r.address).unique.to_string(),
            C::UniqueJsOutlinks => a.outlinks_of(&r.address).unique_js.to_string(),
            C::UniqueExternalOutlinks => a.outlinks_of(&r.address).external.to_string(),
            C::UniqueExternalJsOutlinks => a.outlinks_of(&r.address).external_js.to_string(),
            C::RobotsLine => r.robots_line.as_ref().map(|(n, line)| format!("{n}: {line}")).unwrap_or_default(),
            C::ResponseTime => {
                if fetched {
                    format!("{:.3}", r.response_time_ms as f64 / 1000.0)
                } else {
                    String::new()
                }
            }
            C::RedirectUrl => redirect(r).map(|(_, to)| to).unwrap_or_default(),
            C::RedirectType => redirect(r).map(|(kind, _)| kind.to_string()).unwrap_or_default(),
            C::Cookies => when(fetched && r.has(crate::extraction::Item::Cookies), r.cookies().len()),
            C::Language => some(&r.language),
            C::HttpVersion => r.http_version.clone(),
            C::LastModified => some(&r.last_modified),
            C::PdfSubject => pdf(&|p| p.subject.clone()),
            C::PdfAuthor => pdf(&|p| p.author.clone()),
            C::PdfCreated => pdf(&|p| p.created.clone()),
            C::PdfModified => pdf(&|p| p.modified.clone()),
            C::PdfPageCount => pdf(&|p| if p.pages > 0 { p.pages.to_string() } else { String::new() }),
            C::Hash => {
                if r.hash != 0 {
                    format!("{:016x}", r.hash)
                } else {
                    String::new()
                }
            }
            C::UrlLength => r.address.chars().count().to_string(),
            C::EncodedAddress => url::Url::parse(&r.address).map_or_else(|_| r.address.clone(), String::from),
            C::CrawlTimestamp => r.crawl_timestamp.clone(),
            C::Compared(when, c) => compared().map(|[a, b]| if when == When::Current { a } else { b }).map(|s| c.value(s.page, s.analysis)).unwrap_or_default(),
            C::Change(check) => compared().and_then(|two| change(check, two, None).0).map(|n| n.to_string()).unwrap_or_default(),
            C::ChangePercent(check) => compared().and_then(|two| change(check, two, similarity()).1).map(|n| format!("{n:.2}")).unwrap_or_default(),
            C::SimilarityMatch => similarity().map(|s| format!("{s:.2}")).unwrap_or_default(),
            C::AltText => a.images.get(&r.address).and_then(|i| i.alt.clone()).unwrap_or_default(),
            C::Occurrences(e) => occurrences(e, r).to_string(),
            C::AllTypes => r.structured.types.join(", "),
            C::TotalTypes => r.structured.total_types.to_string(),
            C::UniqueTypes => r.structured.types.len().to_string(),
            C::SchemaErrors => r.structured.count(Severity::Error, false).to_string(),
            C::SchemaWarnings => r.structured.count(Severity::Warning, false).to_string(),
            C::RichErrors => r.structured.count(Severity::Error, true).to_string(),
            C::RichWarnings => r.structured.count(Severity::Warning, true).to_string(),
            C::RichFeatures => r.structured.features.len().to_string(),
            C::JsonLd => r.structured.jsonld.to_string(),
            C::Microdata => r.structured.microdata.to_string(),
            C::Rdfa => r.structured.rdfa.to_string(),
            C::ParseErrors => r.structured.parse_errors.to_string(),
            C::InSitemaps => a.flags_of(&r.address).in_sitemaps.to_string(),
            C::SitemapEntries => r.sitemap_entries.map(|n| n.to_string()).unwrap_or_default(),
            C::SocialTag(name) => {
                let tags = if name.starts_with("og:") { &r.audit.og } else { &r.audit.x_cards };
                crate::page::PageAudit::tag(tags, name).unwrap_or_default().to_string()
            }
            C::OgImage(fact) => fact.of(a.flags_of(&r.address).og_image),
            C::XImage(fact) => fact.of(a.flags_of(&r.address).x_image),
            C::ImageDimensions => pixels(r.image_size.or_else(|| a.images.get(&r.address)?.natural)),
            C::ReadingEase => r.audit.reading_ease.map(|s| format!("{s:.3}")).unwrap_or_default(),
            C::Transferred => r.transferred_bytes.map(|b| b.to_string()).unwrap_or_default(),
            C::TotalTransferred => r.page_weight.or(r.transferred_bytes).map(|b| b.to_string()).unwrap_or_default(),
            C::Co2 => page_co2(r).map(|mg| format!("{mg:.3}")).unwrap_or_default(),
            C::CarbonRating => page_rating(r).unwrap_or_default().into(),
            C::Viewport => some(&r.audit.viewport),
            C::MobileAlt => some(&r.audit.mobile_alt),
            C::AiStatus => crate::ai::status(&r.ai, &a.prompts),
            C::Ai(i) => a.prompts.get(usize::from(i)).and_then(|n| r.ai.get(n)).map(crate::ai::Answer::text).unwrap_or_default(),
            C::PageSpeedStatus => r.pagespeed.as_ref().map(|p| p.status()).unwrap_or_default(),
            C::Analytics(m) => r.analytics.as_ref().and_then(|n| n.value(m)).map(|v| m.text(v)).unwrap_or_default(),
            C::Inspection(d) => r.inspection.as_ref().map(|i| d.text(i)).unwrap_or_default(),
            C::Majestic(c) => r.majestic.as_ref().map(|m| c.text(m)).unwrap_or_default(),
            C::Ahrefs(c) => r.ahrefs.as_ref().map(|m| c.text(m)).unwrap_or_default(),
            C::Moz(c) => r.moz.as_ref().map(|m| c.text(m)).unwrap_or_default(),
            C::Search(m) => r.search.as_ref().map(|n| m.text(n)).unwrap_or_default(),
            C::PageSpeed(m) => r.pagespeed.as_ref().and_then(|p| p.value(m)).map(|v| m.text(v)).unwrap_or_default(),
            C::A11yAll => r.audit.a11y.iter().map(|(_, n)| n).sum::<u32>().to_string(),
            C::A11yLevel(l) => r
                .audit
                .a11y
                .iter()
                .filter(|(i, _)| crate::a11y::RULES.get(usize::from(*i)).is_some_and(|x| x.level == l))
                .map(|(_, n)| n)
                .sum::<u32>()
                .to_string(),
            C::PrettyUrl => ajax(r).map(|(pretty, _)| pretty).unwrap_or_default(),
            C::UglyUrl => ajax(r).map(|(_, ugly)| ugly).unwrap_or_default(),
            C::HtmlWordCount
            | C::JsWordCount
            | C::WordCountChange
            | C::JsWordPercent
            | C::HtmlTitle
            | C::JsTitle
            | C::HtmlH1
            | C::JsH1
            | C::HtmlMeta
            | C::JsMeta
            | C::HtmlCanonical
            | C::JsCanonical
            | C::JsConsole(_) => js_value(self, r),
            C::SearchHits(i) => r.audit.search_hits.get(usize::from(i)).copied().unwrap_or(0).to_string(),
            C::Extracted(i, k) => r.audit.extracted.get(usize::from(i)).and_then(|v| v.get(usize::from(k))).cloned().unwrap_or_default(),
            // What went wrong stands where the first value would be.
            C::Snippet(i, k) => r
                .audit
                .snippets
                .get(usize::from(i))
                .and_then(|s| s.values.get(usize::from(k)).or(s.error.as_ref().filter(|_| k == 0)))
                .cloned()
                .unwrap_or_default(),
            C::ClosestSimilarity => a.near.get(&r.address).map(|n| format!("{:.0}%", n.1 * 100.0)).unwrap_or_default(),
            C::NearDuplicateCount if !a.options.duplicates.near || a.waits_for(TabId::Content, FilterId::NearDuplicates).is_some() => String::new(),
            C::NearDuplicateCount => a.near.get(&r.address).map(|n| n.0).unwrap_or(0).to_string(),
            C::ClosestSimilar => similar(&|s| s.address.clone()),
            C::SimilarScore => similar(&|s| format!("{:.6}", s.score)),
            C::SimilarCount => similar(&|s| s.count.to_string()),
            C::Relevance => a.semantic.relevance.get(&r.address).map(|s| format!("{s:.6}")).unwrap_or_default(),
            C::Readability => r.audit.reading_ease.map(|s| readability_band(s).to_string()).unwrap_or_default(),
            C::AllLanguageErrors => language(&|l| l.errors.len().to_string()),
            C::LanguageErrors(ErrorKind::Spelling) if r.audit.language.as_ref().is_some_and(|l| l.no_dictionary) => String::new(),
            C::LanguageErrors(k) => language(&|l| l.count(k).to_string()),
            C::CheckedLanguage => language(&|l| if l.no_dictionary { format!("{} (no dictionary)", l.language) } else { l.language.clone() }),
        }
    }

    /// The Crawl Analysis step the column needs, when it hasn't run.
    pub(crate) fn waits_for(self, a: &Analysis) -> Option<Step> {
        match self {
            C::LinkScore => Some(Step::LinkScore).filter(|s| !a.options.steps.contains(s)),
            C::ClosestSimilarity | C::NearDuplicateCount => a.waits_for(TabId::Content, FilterId::NearDuplicates),
            C::ClosestSimilar | C::SimilarScore | C::SimilarCount | C::Relevance => a.waits_for(TabId::Content, FilterId::SemanticallySimilar),
            _ => None,
        }
    }
}

/// `n`, or nothing when it says nothing about the page.
fn when(known: bool, n: impl ToString) -> String {
    if known { n.to_string() } else { String::new() }
}

fn occurrences(e: Element, r: &PageRecord) -> usize {
    match e {
        Element::Title => r.titles.len(),
        Element::Meta => r.meta_descriptions.len(),
        Element::Keywords => r.meta_keywords.len(),
        Element::H1 => r.h1.len(),
        Element::H2 => r.h2.len(),
        Element::Canonical => r.canonicals.len(),
        Element::Robots => r.meta_robots.len() + usize::from(r.x_robots_tag.is_some()),
        Element::Pagination => r.rel_next.len() + r.rel_prev.len(),
        Element::Hreflang => r.hreflang.len(),
    }
}

/// What the links to `url` come to.
fn inlinks(c: Column, url: &str, a: &Analysis) -> String {
    match c {
        C::Inlinks => a.inlinks_of(url).0.to_string(),
        C::UniqueInlinks => a.inlinks_of(url).1.to_string(),
        C::UniqueJsInlinks => a.js_inlinks.get(url).copied().unwrap_or(0).to_string(),
        C::ImageInlinks => a.images.get(url).map_or(0, |i| i.shown).to_string(),
        _ => format!("{:.2}", a.share_of_pages(url)),
    }
}

/// Where `r` sends its visitors, and by what: its answer's status, or a refresh.
pub fn redirect(r: &PageRecord) -> Option<(&'static str, String)> {
    if let Some(to) = &r.redirect_url {
        let kind = if r.status == "HSTS Policy" { "HSTS Redirect" } else { LinkKind::Redirect.label() };
        return Some((kind, to.clone()));
    }
    if let Some(to) = &r.script_redirect {
        return Some((LinkKind::ScriptRedirect.label(), to.clone()));
    }
    let to = |value: &str| urls::resolve(&r.base()?, refresh_target(value)?).map(String::from);
    let header = r.http_refresh().and_then(to).map(|u| (LinkKind::HttpRefresh.label(), u));
    header.or_else(|| r.meta_refresh.as_deref().and_then(to).map(|u| (LinkKind::MetaRefresh.label(), u)))
}

/// The two forms of an address of the old AJAX crawling scheme: with `#!`, and with the parameter
/// it is fetched by. A page that names the scheme in a meta tag has the second form too.
fn ajax(r: &PageRecord) -> Option<(String, String)> {
    let u = url::Url::parse(&r.address).ok()?;
    let mut asked = u.clone();
    if r.audit.ajax_meta_fragment && !asked.fragment().is_some_and(|f| f.starts_with('!')) {
        asked.set_fragment(Some("!"));
    }
    let ugly = urls::escaped_fragment(&asked)?;
    Some((u.into(), ugly.into()))
}

/// The JavaScript tab's cells: the original HTML's values, and (when the page was rendered) the
/// rendered HTML's. Without rendering, the page's own values are the original HTML's.
fn js_value(c: Column, r: &PageRecord) -> String {
    let first = |v: &[String]| v.first().cloned().unwrap_or_default();
    let Some(j) = r.js.as_deref() else {
        return match c {
            C::HtmlWordCount => r.word_count.to_string(),
            C::HtmlTitle => first(&r.titles),
            C::HtmlH1 => first(&r.h1),
            C::HtmlMeta => first(&r.meta_descriptions),
            C::HtmlCanonical => first(Many::Canonical.list(r)),
            _ => String::new(),
        };
    };
    let change = r.word_count as i64 - j.raw_word_count as i64;
    match c {
        C::HtmlWordCount => j.raw_word_count.to_string(),
        C::JsWordCount => r.word_count.to_string(),
        C::WordCountChange => change.to_string(),
        C::JsWordPercent => {
            if r.word_count == 0 {
                "0".into()
            } else {
                format!("{:.2}", change.max(0) as f64 * 100.0 / r.word_count as f64)
            }
        }
        C::HtmlTitle => first(&j.raw_titles),
        C::JsTitle => first(&r.titles),
        C::HtmlH1 => first(&j.raw_h1),
        C::JsH1 => first(&r.h1),
        C::HtmlMeta => first(&j.raw_metas),
        C::JsMeta => first(&r.meta_descriptions),
        C::HtmlCanonical => first(&j.raw_canonicals),
        C::JsCanonical => first(Many::Canonical.list(r)),
        C::JsConsole(level) => j.count(level).to_string(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::page::{ContentKind, LinkOrigin, LinkRecord};
    use crate::{JsAudit, SitemapInfo};

    fn page(path: &str) -> PageRecord {
        PageRecord { status_code: 200, kind: ContentKind::Html, ..PageRecord::new(format!("https://a.test/{path}"), true, 0) }
    }

    fn headings(tab: TabId, filter: FilterId, a: &Analysis) -> Vec<String> {
        tab.columns_in(filter, a).iter().map(|c| c.header_in(a)).collect()
    }

    #[test]
    fn numbered_columns_are_as_many_as_the_pages_need() {
        let two = PageRecord { titles: vec!["One".into(), "Other".into(), "Third".into()], ..page("two") };
        let a = Analysis::compute(&[two.clone(), page("none")], &[], &SitemapInfo::default());
        let shown = headings(TabId::PageTitles, FilterId::All, &a);
        assert_eq!(
            shown[1..8],
            ["Occurrences", "Title 1", "Title 1 Length", "Title 1 Pixel Width", "Title 2", "Title 2 Length", "Title 2 Pixel Width"].map(String::from)
        );
        assert_eq!(shown[8], "Indexability", "a third title has no columns");
        let cell = |r: &PageRecord, i: usize| TabId::PageTitles.columns_in(FilterId::All, &a)[i].value(r, &a);
        assert_eq!([cell(&two, 5), cell(&two, 6)], ["Other", "5"]);
        assert_eq!([cell(&page("none"), 3), cell(&page("none"), 6)], ["0", ""]);
        assert!(headings(TabId::PageTitles, FilterId::All, &Analysis::default()).contains(&"Title 1".to_string()), "there is always a first");
    }

    #[test]
    fn readability_sorts_from_the_easiest_to_the_hardest() {
        let a = Analysis::default();
        let bands = [95.0, 90.0, 85.0, 75.0, 65.0, 55.0, 30.0, 29.9, -5.0].map(|score| {
            let mut r = page("text");
            r.audit.reading_ease = Some(score);
            (C::Readability.value(&r, &a), C::Readability.sort_value(&r, &a))
        });
        let expected = ["Very Easy", "Very Easy", "Easy", "Fairly Easy", "Normal", "Fairly Hard", "Hard", "Very Hard", "Very Hard"];
        assert_eq!(bands.each_ref().map(|b| b.0.as_str()), expected);
        assert_eq!(bands.each_ref().map(|b| b.1.as_str()), ["0", "0", "1", "2", "3", "4", "5", "6", "6"]);
        assert_eq!(C::Readability.sort_value(&page("empty"), &a), "", "a page without a score stays last");
        assert!([C::Readability, C::JsWordPercent, C::ClosestSimilarity].iter().all(|c| c.numeric()));
    }

    #[test]
    fn a_filter_shows_the_columns_it_is_about() {
        let a = Analysis::default();
        assert_eq!(
            headings(TabId::JavaScript, FilterId::TitleJsUpdated, &a),
            ["Address", "HTML Title", "Rendered HTML Title", "Indexability", "Indexability Status", "Status Code", "Status"]
        );
        assert_eq!(headings(TabId::ResponseCodes, FilterId::BlockedByRobots, &a), ["Address", "Status Code", "Status", "Inlinks", "Matched Robots.txt Line"]);
        assert_eq!(headings(TabId::Content, FilterId::ExactDuplicates, &a), ["Address", "Hash", "Indexability", "Indexability Status"]);
        assert!(TabId::ResponseCodes.every_column(&a).contains(&Column::RobotsLine), "a rule can use a filter's own column");
        assert!(crate::query::Field::find("Types", &a).is_some(), "rules saved by earlier versions name it");
        let mut two = Analysis { extractors: vec!["Price".into(), "Colour".into()], ..Analysis::default() };
        two.extract_width = vec![2, 1];
        assert_eq!(headings(TabId::CustomExtraction, FilterId::Extractor(0), &two)[4..], ["Price 1", "Price 2"]);
        assert_eq!(headings(TabId::CustomExtraction, FilterId::All, &two)[4..], ["Price 1", "Price 2", "Colour 1"]);
    }

    #[test]
    fn filters_for_duplicates_open_sorted_by_a_column_they_show() {
        let a = Analysis::default();
        let mut sorted = 0;
        for tab in TabId::ALL {
            for f in tab.filters() {
                if let Some((column, _)) = tab.usual_sort(f) {
                    assert!(tab.columns_in(f, &a).contains(&column), "{tab:?} {f:?}");
                    sorted += 1;
                }
            }
        }
        assert_eq!(sorted, 13);
        assert_eq!(TabId::PageTitles.usual_sort(FilterId::All), None);
    }

    #[test]
    fn no_list_has_a_heading_twice() {
        let a = Analysis { rendered: true, speed_read: true, ..Analysis::default() };
        for tab in TabId::ALL.into_iter().chain([TabId::ChangeDetection]) {
            for filter in tab.filters() {
                let mut all = headings(tab, filter, &a);
                let n = all.len();
                all.sort();
                all.dedup();
                assert_eq!(all.len(), n, "{tab:?} {filter:?}");
            }
        }
    }

    #[test]
    fn links_are_counted_once_a_page_and_apart_when_only_scripts_add_them() {
        let link = |to: &str, origin| LinkRecord {
            origin,
            internal: Some(!to.starts_with("https://b")),
            ..LinkRecord::declared("https://a.test/", to, LinkKind::Hyperlink)
        };
        use LinkOrigin::{Both, Html, Rendered};
        let links = [
            link("https://a.test/x", Rendered),
            link("https://a.test/x", Html),
            link("https://a.test/js", Rendered),
            link("https://a.test/js", Rendered),
            link("https://b.test/", Both),
            link("https://b.test/js", Rendered),
        ];
        let a = Analysis::compute(&[page(""), page("x"), page("js"), page("far")], &links, &SitemapInfo::default());
        let cell = |path: &str, c: Column| c.value(&page(path), &a);
        assert_eq!([cell("", C::UniqueOutlinks), cell("", C::UniqueJsOutlinks)], ["2", "1"], "/x is in the HTML too");
        assert_eq!([cell("", C::UniqueExternalOutlinks), cell("", C::UniqueExternalJsOutlinks)], ["2", "1"]);
        assert_eq!([cell("x", C::UniqueJsInlinks), cell("js", C::UniqueJsInlinks)], ["0", "1"]);
        assert_eq!([cell("js", C::ShareOfPages), cell("far", C::ShareOfPages)], ["25.00", "0.00"]);
    }

    #[test]
    fn a_redirect_says_what_sends_the_visitor_on() {
        let a = Analysis::default();
        let told = |r: &PageRecord| [C::RedirectType.value(r, &a), C::RedirectUrl.value(r, &a)];
        let moved = PageRecord { status_code: 301, redirect_url: Some("https://a.test/new".into()), ..page("old") };
        assert_eq!(told(&moved), ["HTTP Redirect", "https://a.test/new"]);
        assert_eq!(told(&PageRecord { status: "HSTS Policy".into(), ..moved })[0], "HSTS Redirect");
        assert_eq!(told(&PageRecord { meta_refresh: Some("0; url=/new".into()), ..page("old") }), ["Meta Refresh Redirect", "https://a.test/new"]);
        assert_eq!(told(&PageRecord { headers: vec![("Refresh".into(), "5; url=b".into())], ..page("a/") }), ["HTTP Refresh Redirect", "https://a.test/a/b"]);
        assert_eq!(told(&PageRecord { meta_refresh: Some("30".into()), ..page("old") }), ["", ""], "a reload goes nowhere");
    }

    #[test]
    fn the_old_ajax_scheme_has_two_addresses() {
        let a = Analysis::default();
        let forms = |r: &PageRecord| [C::PrettyUrl.value(r, &a), C::UglyUrl.value(r, &a)];
        assert_eq!(forms(&page("p#!s")), ["https://a.test/p#!s", "https://a.test/p?_escaped_fragment_=s"]);
        let mut tagged = page("p");
        assert_eq!(forms(&tagged), ["", ""]);
        tagged.audit.ajax_meta_fragment = true;
        assert_eq!(forms(&tagged), ["https://a.test/p", "https://a.test/p?_escaped_fragment_="]);
    }

    #[test]
    fn robots_of_the_html_and_the_rendered_page_stand_apart() {
        let a = Analysis::default();
        let js = JsAudit { raw_meta_robots: vec!["noindex".into()], ..JsAudit::default() };
        let mut r = PageRecord { meta_robots: vec!["index".into()], ..page("") };
        let both = |r: &PageRecord| [Many::HtmlRobots, Many::JsRobots].map(|m| nth(m).value(r, &a));
        assert_eq!(both(&r), ["index", ""], "never rendered");
        r.js = Some(Box::new(js));
        assert_eq!(both(&r), ["noindex", "index"]);
    }
}
