//! The record kept for every URL the crawl meets.

use std::cell::RefCell;
use std::sync::Arc;

use crate::rich::Detected;
use crate::structured::{Finding, Severity};

/// What kind of file a URL turned out to be.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum ContentKind {
    Html,
    JavaScript,
    Css,
    Image,
    Media,
    Font,
    Xml,
    Pdf,
    Plugin,
    Other,
    Unknown,
}

impl ContentKind {
    /// From the Content-Type header, falling back to the URL's extension.
    pub fn detect(content_type: &str, url: &str) -> ContentKind {
        let ct = content_type.to_ascii_lowercase();
        let by_type = if ct.contains("html") {
            Some(ContentKind::Html)
        } else if ct.contains("javascript") || ct.contains("ecmascript") {
            Some(ContentKind::JavaScript)
        } else if ct.contains("text/css") {
            Some(ContentKind::Css)
        } else if ct.starts_with("image/") {
            Some(ContentKind::Image)
        } else if ct.starts_with("video/") || ct.starts_with("audio/") {
            Some(ContentKind::Media)
        } else if ct.starts_with("font/") || ct.contains("font-woff") || ct.contains("opentype") || ct.contains("truetype") {
            Some(ContentKind::Font)
        } else if ct.contains("xml") {
            Some(ContentKind::Xml)
        } else if ct.contains("pdf") {
            Some(ContentKind::Pdf)
        } else if ct.contains("shockwave") || ct.contains("java-applet") {
            Some(ContentKind::Plugin)
        } else if ct.is_empty() {
            None
        } else {
            Some(ContentKind::Other)
        };
        by_type.unwrap_or_else(|| Self::from_extension(url))
    }

    /// From the URL's extension alone (for URLs not fetched yet).
    pub fn from_extension(url: &str) -> ContentKind {
        let path = url.split(['?', '#']).next().unwrap_or("");
        let ext = path.rsplit('/').next().and_then(|f| f.rsplit_once('.')).map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
        match ext.as_str() {
            "html" | "htm" | "php" | "asp" | "aspx" | "jsp" | "" => ContentKind::Html,
            "js" | "mjs" => ContentKind::JavaScript,
            "css" => ContentKind::Css,
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "avif" | "ico" | "bmp" => ContentKind::Image,
            "mp4" | "webm" | "mp3" | "ogg" | "wav" | "mov" => ContentKind::Media,
            "woff" | "woff2" | "ttf" | "otf" | "eot" => ContentKind::Font,
            "xml" | "rss" => ContentKind::Xml,
            "pdf" => ContentKind::Pdf,
            "swf" => ContentKind::Plugin,
            _ => ContentKind::Unknown,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Indexability {
    Indexable,
    NonIndexable,
    Unknown,
}

impl Indexability {
    pub fn label(self) -> &'static str {
        match self {
            Indexability::Indexable => "Indexable",
            Indexability::NonIndexable => "Non-Indexable",
            Indexability::Unknown => "",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum LinkKind {
    Hyperlink,
    Image,
    Css,
    /// A font the page preloads.
    Font,
    JavaScript,
    Video,
    Audio,
    /// A Flash file, or another plugin's, in an `<embed>` or a `<param name="movie">`.
    Swf,
    /// The page an `<iframe>` shows.
    Iframe,
    Canonical,
    Redirect,
    /// Where `<meta http-equiv="refresh">` sends to.
    MetaRefresh,
    /// Where a `Refresh` response header sends to.
    HttpRefresh,
    /// Where a script sends the browser while the page is rendered.
    ScriptRedirect,
    /// The page's AMP version (`<link rel="amphtml">`).
    Amp,
    /// The page's version for small screens (`<link rel="alternate" media>`).
    MobileAlternate,
    /// An address a click leads to that isn't in an `<a href>`, so search engines don't follow it.
    Uncrawlable,
    /// `<link rel="next">`. Crawls saved before the two were told apart hold `Pagination`.
    #[serde(alias = "Pagination")]
    RelNext,
    /// `<link rel="prev">`.
    RelPrev,
    /// `<link rel="alternate" hreflang>`.
    Hreflang,
    /// Listed in an XML sitemap (queued only; no link record is kept).
    Sitemap,
    /// A file only the browser asked for, as a stylesheet's background image; fonts have their own kind.
    Misc,
}

impl LinkKind {
    pub fn label(self) -> &'static str {
        match self {
            LinkKind::Hyperlink => "Hyperlink",
            LinkKind::Image => "Image",
            LinkKind::Css => "CSS",
            LinkKind::Font => "Font",
            LinkKind::Video => "Video",
            LinkKind::Audio => "Audio",
            LinkKind::Swf => "SWF",
            LinkKind::Iframe => "Iframe",
            LinkKind::MetaRefresh => "Meta Refresh Redirect",
            LinkKind::HttpRefresh => "HTTP Refresh Redirect",
            LinkKind::ScriptRedirect => "JavaScript Redirect",
            LinkKind::Amp => "AMPHTML",
            LinkKind::MobileAlternate => "Mobile Alternate",
            // Its crawlability tells the two apart.
            LinkKind::Uncrawlable => "Hyperlink",
            LinkKind::JavaScript => "JavaScript",
            LinkKind::Canonical => "HTML Canonical",
            LinkKind::Redirect => "HTTP Redirect",
            LinkKind::RelNext => "HTML Rel Next",
            LinkKind::RelPrev => "HTML Rel Prev",
            LinkKind::Hreflang => "HTML Hreflang",
            LinkKind::Sitemap => "XML Sitemap",
            LinkKind::Misc => "Misc",
        }
    }
}

impl LinkKind {
    /// Whether it sends the visitor on to the URL.
    pub fn redirects(self) -> bool {
        matches!(self, LinkKind::Redirect | LinkKind::MetaRefresh | LinkKind::HttpRefresh | LinkKind::ScriptRedirect)
    }

    /// Whether the page loads the URL to show itself.
    pub fn is_resource(self) -> bool {
        use LinkKind as K;
        matches!(self, K::Image | K::Css | K::Font | K::JavaScript | K::Video | K::Audio | K::Swf | K::Iframe | K::Misc)
    }
}

/// How an address is written in the page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum PathType {
    /// Not written in a page, or not known.
    #[default]
    None,
    /// `https://example.com/page`
    Absolute,
    /// `//example.com/page`
    ProtocolRelative,
    /// `/page`
    RootRelative,
    /// `page`, `../page`, `?q=1` or `#part`
    PathRelative,
}

impl PathType {
    pub fn of(href: &str) -> PathType {
        let href = href.trim();
        // What follows the scheme, when there is one.
        let scheme = href
            .split_once(':')
            .filter(|(s, _)| s.starts_with(|c: char| c.is_ascii_alphabetic()) && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')));
        match scheme {
            Some((_, rest)) if rest.starts_with('/') && !rest.starts_with("//") => PathType::RootRelative,
            Some(_) => PathType::Absolute,
            None if href.starts_with("//") => PathType::ProtocolRelative,
            None if href.starts_with('/') => PathType::RootRelative,
            None => PathType::PathRelative,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            PathType::None => "N/A",
            PathType::Absolute => "Absolute",
            PathType::ProtocolRelative => "Protocol-Relative",
            PathType::RootRelative => "Root-Relative",
            PathType::PathRelative => "Path-Relative",
        }
    }
}

/// Where a link was found.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum LinkOrigin {
    /// In the page as the server sent it; in JavaScript mode, only there.
    #[default]
    Html,
    /// Only in the page as the browser rendered it.
    Rendered,
    /// In both.
    Both,
    /// In the answer's status and headers.
    Http,
    /// Nowhere in the page: the browser loaded it for a stylesheet or a script.
    Dynamic,
    /// In an XML sitemap, in the entry of the page.
    Sitemap,
    /// In a PDF file.
    Pdf,
}

impl LinkOrigin {
    pub const ALL: [LinkOrigin; 7] =
        [LinkOrigin::Html, LinkOrigin::Rendered, LinkOrigin::Both, LinkOrigin::Dynamic, LinkOrigin::Http, LinkOrigin::Sitemap, LinkOrigin::Pdf];

    pub fn label(self) -> &'static str {
        match self {
            LinkOrigin::Html => "HTML",
            LinkOrigin::Rendered => "Rendered HTML",
            LinkOrigin::Both => "HTML & Rendered HTML",
            LinkOrigin::Http => "HTTP",
            LinkOrigin::Dynamic => "Dynamically Loaded",
            LinkOrigin::Sitemap => "Sitemap XML",
            LinkOrigin::Pdf => "PDF",
        }
    }
}

/// How large an image is where a page uses it, as width and height in pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ShownSize {
    /// What its `width` and `height` attributes say.
    pub attributes: Option<(u32, u32)>,
    /// The room it has in the rendered page.
    pub display: Option<(u32, u32)>,
    /// The file's own size, as the browser found it.
    pub natural: Option<(u32, u32)>,
}

/// One link from a crawled page to another URL.
#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct LinkRecord {
    pub from: String,
    pub to: String,
    pub anchor: String,
    pub alt: Option<String>,
    pub kind: LinkKind,
    pub follow: bool,
    pub has_size_attrs: bool,
    /// An image tag with a `title` attribute.
    pub has_title: bool,
    /// The page area the link is in (Custom Link Positions); empty for one that isn't in the
    /// page's content, as a redirect or canonical.
    #[serde(default)]
    pub position: Arc<str>,
    /// The open elements from `html` down to the link's own.
    #[serde(default)]
    pub path: Arc<str>,
    /// The element's `title`, `target` and `rel`; empty without one.
    #[serde(default)]
    pub title: Arc<str>,
    #[serde(default)]
    pub target: Arc<str>,
    #[serde(default)]
    pub rel: Arc<str>,
    #[serde(default)]
    pub path_type: PathType,
    #[serde(default)]
    pub origin: LinkOrigin,
    /// Whether it leads to the crawled site; not known in crawls saved before this was kept.
    #[serde(default)]
    pub internal: Option<bool>,
    /// Set for an image with known sizes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shown: Option<Box<ShownSize>>,
}

impl LinkRecord {
    /// Whether search engines can follow it at all.
    pub fn crawlable(&self) -> bool {
        self.kind != LinkKind::Uncrawlable
    }

    /// The link's type, as the link tables name it.
    pub fn type_label(&self) -> &'static str {
        match self.kind {
            LinkKind::Canonical if self.origin == LinkOrigin::Http => "HTTP Canonical",
            LinkKind::RelNext if self.origin == LinkOrigin::Http => "HTTP Rel Next",
            LinkKind::RelPrev if self.origin == LinkOrigin::Http => "HTTP Rel Prev",
            LinkKind::Hreflang if self.origin == LinkOrigin::Http => "HTTP Hreflang",
            LinkKind::Hreflang if self.origin == LinkOrigin::Sitemap => "Sitemap Hreflang",
            kind => kind.label(),
        }
    }

    /// A link the page declares rather than shows: a redirect, canonical, pagination or hreflang.
    pub fn declared(from: &str, to: &str, kind: LinkKind) -> LinkRecord {
        LinkRecord {
            from: from.into(),
            to: to.into(),
            anchor: String::new(),
            alt: None,
            kind,
            follow: true,
            has_size_attrs: true,
            has_title: false,
            position: Default::default(),
            path: Default::default(),
            title: Default::default(),
            target: Default::default(),
            rel: Default::default(),
            path_type: PathType::None,
            origin: if matches!(kind, LinkKind::Redirect | LinkKind::HttpRefresh) { LinkOrigin::Http } else { LinkOrigin::Html },
            internal: None,
            shown: None,
        }
    }
}

/// How many of a page's declared links its `Link` response header named. They are the last of their lists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct FromHeader {
    pub canonicals: usize,
    pub next: usize,
    pub prev: usize,
    pub hreflang: usize,
}

/// The links of the HTML and those of the `Link` header, which named the last `from_header`.
pub fn by_origin<T>(list: &[T], from_header: usize) -> (&[T], &[T]) {
    list.split_at_checked(list.len().saturating_sub(from_header)).unwrap_or((list, &[]))
}

/// One hreflang annotation, of a `<link rel="alternate">`, the `Link` header or the page's entry in a sitemap.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Hreflang {
    pub code: String,
    /// Resolved URL.
    pub url: String,
}

/// The structured data found in a page.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct StructuredData {
    pub jsonld: u32,
    pub microdata: u32,
    pub rdfa: u32,
    /// JSON-LD blocks that can't be read.
    pub parse_errors: u32,
    /// Distinct types named (`Product`, `Organization`...), in order of appearance.
    pub types: Vec<String>,
    /// Types named, repeats included.
    pub total_types: u32,
    /// Why each of `parse_errors` can't be read.
    pub errors: Vec<String>,
    /// What the checks found.
    pub findings: Vec<Finding>,
    /// The rich result features its items ask for.
    pub features: Vec<Detected>,
    /// How the checks took names, for looking at the page again.
    pub case_sensitive: bool,
}

impl StructuredData {
    pub fn any(&self) -> bool {
        self.jsonld + self.microdata + self.rdfa > 0
    }

    /// How many problems of this severity the check against schema.org found, or the `rich` results one.
    pub fn count(&self, severity: Severity, rich: bool) -> u32 {
        self.findings.iter().filter(|f| f.problem.severity() == severity && f.problem.feature().is_some() == rich).map(|f| f.count).sum()
    }
}

pub type Headers = Vec<(String, String)>;

/// What stands in a request header for a value that isn't kept.
pub const NOT_KEPT: &str = "(not kept)";

/// A request's headers as they are kept: passwords, keys and cookies are left out. Requests mostly
/// send the same ones, which are then kept once.
pub fn sent(mut headers: Headers) -> Arc<Headers> {
    thread_local! {
        static LAST: RefCell<Arc<Headers>> = RefCell::default();
    }
    for (name, value) in &mut headers {
        if crate::config::is_secret_header(name) {
            *value = NOT_KEPT.into();
        }
    }
    LAST.with_borrow_mut(|last| {
        if **last != headers {
            *last = Arc::new(headers);
        }
        last.clone()
    })
}

fn read_sent<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Arc<Headers>, D::Error> {
    serde::Deserialize::deserialize(d).map(sent)
}

fn one_or_more<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    #[derive(serde::Deserialize)]
    #[serde(untagged)]
    enum Kept {
        All(Vec<String>),
        First(Option<String>),
    }
    Ok(match serde::Deserialize::deserialize(d)? {
        Kept::All(all) => all,
        Kept::First(first) => first.into_iter().collect(),
    })
}

/// The status of a page in APIs mode.
const NOT_REQUESTED: &str = "Not Requested";

/// Everything known about one URL.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct PageRecord {
    pub address: String,
    pub internal: bool,
    pub content_type: String,
    pub kind: ContentKind,
    /// 0 when there was no response.
    pub status_code: u16,
    pub status: String,
    pub indexability: Indexability,
    pub indexability_status: String,
    pub titles: Vec<String>,
    pub meta_descriptions: Vec<String>,
    pub meta_keywords: Vec<String>,
    pub h1: Vec<String>,
    pub h2: Vec<String>,
    pub meta_robots: Vec<String>,
    pub x_robots_tag: Option<String>,
    pub meta_refresh: Option<String>,
    /// The page's `<base href>`, against which its relative URLs resolve.
    pub base_href: Option<String>,
    /// Those of the HTML, then the one of the `Link` header.
    pub canonicals: Vec<String>,
    /// How many of the canonicals, next and prev pages and hreflang entries the `Link` header named.
    pub from_header: FromHeader,
    pub redirect_url: Option<String>,
    /// Where a script sent the browser on to while the page was rendered.
    pub script_redirect: Option<String>,
    pub size_bytes: u64,
    /// The body's bytes as they came over the network; none in crawls saved before it was counted.
    pub transferred_bytes: Option<u64>,
    /// An image's pixels across and down (see [`crate::image_size`]).
    pub image_size: Option<(u32, u32)>,
    /// The bytes of the rendered page with everything it loaded (JavaScript rendering only).
    pub page_weight: Option<u64>,
    /// The crawl took the site as hosted on green energy.
    pub green_host: bool,
    pub word_count: usize,
    pub response_time_ms: u64,
    pub crawl_depth: u32,
    pub outlinks: u32,
    pub external_outlinks: u32,
    pub hash: u64,
    pub language: Option<String>,
    pub http_version: String,
    pub headers: Vec<(String, String)>,
    /// What the crawler sent, without what is secret ([`sent`]).
    #[serde(deserialize_with = "read_sent")]
    pub request_headers: Arc<Headers>,
    pub last_modified: Option<String>,
    /// robots.txt disallows the URL, so it wasn't fetched (Respect robots.txt).
    pub blocked_by_robots: bool,
    /// robots.txt disallows the URL, but it was fetched all the same (Ignore robots.txt but report
    /// status): its response is reported as usual and its indexability says it's blocked.
    pub robots_disallowed: bool,
    /// The body is over the Max Page Size, so it wasn't read.
    pub too_large: bool,
    /// The robots.txt line that disallows it, with its number.
    pub robots_line: Option<(u32, String)>,
    pub mixed_content: bool,
    pub insecure_form: bool,
    pub crawl_timestamp: String,
    /// `<link rel="next">` URLs, resolved.
    pub rel_next: Vec<String>,
    /// `<link rel="prev">` URLs, resolved.
    pub rel_prev: Vec<String>,
    /// Those of the HTML, of the `Link` header, then of the sitemaps.
    pub hreflang: Vec<Hreflang>,
    /// How many of them XML sitemaps named.
    #[serde(default)]
    pub sitemap_hreflang: usize,
    /// An hreflang link sat in `<body>`.
    pub hreflang_outside_head: bool,
    pub structured: StructuredData,
    /// `<a>` tags with an empty `href`.
    pub empty_hrefs: u32,
    /// `<a>` tags a crawler can't follow (`javascript:` links).
    pub uncrawlable_links: u32,
    /// For an XML sitemap: how many URLs (or sitemaps) it lists.
    pub sitemap_entries: Option<usize>,
    /// The page's HTML, kept for View Source (HTML pages only, capped).
    pub source: Option<String>,
    /// Page-level checks the scanner answers (outside-head tags, social tags, readability...).
    pub audit: PageAudit,
    /// JavaScript rendering: the original HTML's elements and what the browser reported. In
    /// JavaScript mode the page's own fields hold the rendered HTML's elements.
    pub js: Option<Box<JsAudit>>,
    /// What a PDF file was read for.
    pub pdf: Option<Box<PdfDetails>>,
    /// The rendered HTML, kept for View Source (capped like `source`).
    pub rendered_source: Option<String>,
    /// What the PageSpeed API said, for pages it was asked about.
    pub pagespeed: Option<Box<crate::pagespeed::PageSpeed>>,
    /// The page's numbers in Google Analytics.
    pub analytics: Option<Box<crate::analytics::PageNumbers>>,
    /// How the page did in Google's results, by Search Console.
    pub search: Option<Box<crate::search_console::SearchNumbers>>,
    /// What Google's index holds about the page, when URL Inspection was asked.
    pub inspection: Option<Box<crate::url_inspection::Inspection>>,
    /// What Majestic knows of the links to the page.
    pub majestic: Option<Box<crate::majestic::Majestic>>,
    /// What Ahrefs knows of the links and searches to the page.
    pub ahrefs: Option<Box<crate::ahrefs::Ahrefs>>,
    /// What Moz knows of the links to the page and its site.
    pub moz: Option<Box<crate::moz::Moz>>,
    /// What AI providers answered about the page.
    pub ai: crate::ai::Answers,
    /// What the crawl was told not to read.
    pub left_out: crate::extraction::LeftOut,
}

/// What one page's HTML says about the checks that need no other page.
/// One Chrome console entry.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ConsoleEntry {
    /// `error`, `warning`, `issue`, `info` or `debug`.
    pub level: String,
    pub text: String,
    /// How often it came; 0 in crawls saved before this was counted.
    pub count: u32,
    /// The place in the script it came from.
    pub stack: String,
    /// The file it is about.
    pub url: String,
}

impl ConsoleEntry {
    const LEVELS: [(&str, &str); 5] = [
        ("error", "JavaScript Error"),
        ("warning", "JavaScript Warning"),
        ("info", "JavaScript Info"),
        ("debug", "JavaScript Debug"),
        ("issue", "Chrome Issue"),
    ];

    /// Its level's place among the levels, the most serious first.
    pub fn rank(&self) -> usize {
        Self::LEVELS.iter().position(|(l, _)| *l == self.level).unwrap_or(2)
    }

    /// Its level's name.
    pub fn level_name(&self) -> &'static str {
        Self::LEVELS.get(self.rank()).map_or("", |level| level.1)
    }

    pub fn occurrences(&self) -> usize {
        self.count.max(1) as usize
    }
}

/// A file a page asked for while it was rendered.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Resource {
    pub url: String,
    /// 0 when there was no answer; `status` says why.
    pub status_code: u16,
    pub status: String,
    pub content_type: String,
    pub size: u64,
    pub transferred: u64,
}

impl Resource {
    /// The page did without it: it was refused, failed or answered with an error.
    pub fn blocked(&self) -> bool {
        !matches!(self.status_code / 100, 2 | 3)
    }
}

/// What JavaScript rendering found on a page, next to the original HTML.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct JsAudit {
    pub raw_titles: Vec<String>,
    pub raw_h1: Vec<String>,
    pub raw_metas: Vec<String>,
    pub raw_canonicals: Vec<String>,
    pub raw_meta_robots: Vec<String>,
    pub raw_word_count: usize,
    /// Hyperlink targets found only in the rendered HTML.
    pub js_outlinks: Vec<String>,
    pub console: Vec<ConsoleEntry>,
    /// The files the page asked for, each address once.
    pub resources: Vec<Resource>,
    /// Addresses that answered with an error, in crawls saved before `resources` were kept.
    pub failed_urls: Vec<String>,
    /// Tap targets smaller than 24 by 24 CSS pixels.
    pub small_targets: u32,
    /// Selectors of some of them ([`crate::a11y::MOST_PLACES`]), and of the low contrast ones below.
    pub small_target_places: Vec<String>,
    pub contrast_places: Vec<String>,
    /// Share of the visible text (0 to 1) set smaller than 12 CSS pixels.
    pub small_text_share: f32,
    /// The page is wider than the window, so it scrolls sideways.
    pub content_wider: bool,
    /// Text elements below the contrast the WCAG AA level asks for.
    pub contrast_fails: u32,
    /// PNG of the rendered window.
    #[serde(with = "file_bytes")]
    pub screenshot: Option<Arc<Vec<u8>>>,
}

impl JsAudit {
    /// The addresses of the files the page did without.
    pub fn blocked_urls(&self) -> impl Iterator<Item = &String> {
        self.resources.iter().filter(|r| r.blocked()).map(|r| &r.url).chain(&self.failed_urls)
    }

    pub fn count(&self, level: &str) -> usize {
        self.console.iter().filter(|c| c.level == level).map(ConsoleEntry::occurrences).sum()
    }
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct PageAudit {
    pub title_outside_head: bool,
    pub meta_outside_head: bool,
    pub canonical_outside_head: bool,
    pub robots_outside_head: bool,
    pub canonical_invalid_attr: bool,
    /// Canonical hrefs as written were relative.
    pub canonical_relative: bool,
    pub canonical_fragment: bool,
    pub og: Vec<(String, String)>,
    pub og_outside_head: bool,
    pub x_cards: Vec<(String, String)>,
    pub x_cards_by_property: bool,
    pub x_cards_outside_head: bool,
    pub h1_alt_text: bool,
    pub h1_non_sequential: bool,
    pub h2_non_sequential: bool,
    /// `target="_blank"` links to other sites without `noopener`/`noreferrer`.
    pub unsafe_cross_origin: u32,
    pub protocol_relative: u32,
    /// Flesch reading-ease score of the body text (None when it has no words).
    pub reading_ease: Option<f32>,
    /// The sentences of the body text, and the words in one on average.
    pub sentences: u32,
    pub words_per_sentence: Option<f32>,
    /// How much of the HTML is text a visitor reads, in percent.
    pub text_ratio: Option<f32>,
    pub lorem_ipsum: bool,
    pub soft_404: bool,
    /// The page's bookmarks (`id`s and `<a name>`s).
    pub ids: Vec<String>,
    /// Same-site links with a fragment: (target address, fragment).
    pub bookmarks: Vec<(String, String)>,
    /// Every og:image and twitter:image, resolved. Older versions kept only the first, by another name.
    #[serde(alias = "og_image_url", deserialize_with = "one_or_more")]
    pub og_images: Vec<String>,
    #[serde(alias = "x_image_url", deserialize_with = "one_or_more")]
    pub x_images: Vec<String>,
    /// `<link rel="amphtml">`, resolved.
    pub amphtml: Option<String>,
    pub amp: crate::html::AmpMarkup,
    /// Near-duplicate signature of the body text (empty for very short pages).
    pub minhash: Vec<u32>,
    /// What the tree builder saw of `<html>`, `<head>` and `<body>`.
    pub structure: crate::dom::Structure,
    pub a11y: crate::a11y::Violations,
    /// The rules the page has something for and keeps to.
    pub a11y_passed: Vec<u16>,
    /// The `<meta name="viewport">` content.
    pub viewport: Option<String>,
    /// Elements that need a browser plugin (applets, Flash, Silverlight).
    pub plugins: u32,
    /// `<link rel="alternate" media="…">` pointing at a mobile version, resolved.
    pub mobile_alt: Option<String>,
    /// Matches per configured custom search.
    pub search_hits: Vec<u32>,
    /// Values per configured extractor.
    pub extracted: Vec<Vec<String>>,
    /// Results per configured Custom JavaScript extraction.
    pub snippets: Vec<crate::snippets::SnippetResult>,
    /// Spelling & Grammar; `None` when the page wasn't checked.
    pub language: Option<Box<crate::spelling::PageErrors>>,
    /// `<meta name="fragment" content="!">` of the old AJAX crawling scheme.
    pub ajax_meta_fragment: bool,
}

/// The Open Graph tags the Social filters look at.
pub const OG_TAGS: [&str; 4] = ["og:url", "og:title", "og:description", "og:image"];
/// The X Card tags the Social filters look at.
pub const X_TAGS: [&str; 6] = ["twitter:card", "twitter:site", "twitter:creator", "twitter:title", "twitter:description", "twitter:image"];

impl PageAudit {
    /// The first value of an Open Graph or card tag.
    pub fn tag<'a>(tags: &'a [(String, String)], name: &str) -> Option<&'a str> {
        tags.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }
}

/// What a record saved by an older version lacks is filled in from here.
impl Default for PageRecord {
    fn default() -> Self {
        PageRecord::new(String::new(), false, 0)
    }
}

impl PageRecord {
    /// What the page's relative addresses are resolved against: its `<base href>`, else its own address.
    pub fn base(&self) -> Option<url::Url> {
        let own = url::Url::parse(&self.address).ok()?;
        Some(self.base_href.as_deref().and_then(|b| crate::urls::resolve(&own, b)).unwrap_or(own))
    }

    pub fn new(address: String, internal: bool, crawl_depth: u32) -> PageRecord {
        PageRecord {
            kind: ContentKind::from_extension(&address),
            address,
            internal,
            content_type: String::new(),
            status_code: 0,
            status: String::new(),
            indexability: Indexability::Unknown,
            indexability_status: String::new(),
            titles: Vec::new(),
            meta_descriptions: Vec::new(),
            meta_keywords: Vec::new(),
            h1: Vec::new(),
            h2: Vec::new(),
            meta_robots: Vec::new(),
            x_robots_tag: None,
            meta_refresh: None,
            base_href: None,
            canonicals: Vec::new(),
            from_header: FromHeader::default(),
            redirect_url: None,
            script_redirect: None,
            size_bytes: 0,
            transferred_bytes: None,
            image_size: None,
            page_weight: None,
            green_host: false,
            word_count: 0,
            response_time_ms: 0,
            crawl_depth,
            outlinks: 0,
            external_outlinks: 0,
            hash: 0,
            language: None,
            http_version: String::new(),
            headers: Vec::new(),
            request_headers: Arc::default(),
            last_modified: None,
            blocked_by_robots: false,
            robots_disallowed: false,
            too_large: false,
            robots_line: None,
            mixed_content: false,
            insecure_form: false,
            crawl_timestamp: String::new(),
            rel_next: Vec::new(),
            rel_prev: Vec::new(),
            hreflang: Vec::new(),
            sitemap_hreflang: 0,
            hreflang_outside_head: false,
            structured: StructuredData::default(),
            empty_hrefs: 0,
            uncrawlable_links: 0,
            sitemap_entries: None,
            source: None,
            pagespeed: None,
            analytics: None,
            search: None,
            inspection: None,
            majestic: None,
            ahrefs: None,
            moz: None,
            ai: Default::default(),
            left_out: Default::default(),
            js: None,
            pdf: None,
            rendered_source: None,
            audit: PageAudit::default(),
        }
    }

    pub fn is_html(&self) -> bool {
        self.kind == ContentKind::Html
    }

    /// A page the services are asked about without a request to it.
    pub fn unrequested(address: String) -> PageRecord {
        let mut r = PageRecord { status: NOT_REQUESTED.into(), ..PageRecord::new(address, true, 0) };
        if r.kind != ContentKind::Pdf {
            r.kind = ContentKind::Html;
        }
        r
    }

    /// Whether no request was made to it, so nothing is known of how it answers.
    pub fn is_unrequested(&self) -> bool {
        self.status_code == 0 && self.status == NOT_REQUESTED
    }

    /// The text of a PDF, when the crawl keeps it and there is any.
    pub fn pdf_text(&self) -> Option<&str> {
        self.pdf.as_deref().map(|p| p.text.as_str()).filter(|t| !t.trim().is_empty())
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }

    /// The value of every line of a header sent several times, in order.
    pub fn header_lines<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a str> {
        self.headers.iter().filter(move |(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }

    /// The first `Refresh` line that names a URL.
    pub fn http_refresh(&self) -> Option<&str> {
        self.header_lines("refresh").find(|v| crate::tabs::refresh_target(v).is_some())
    }

    /// The address other pages should use: the page's canonical, or its own when it has none.
    pub fn canonical_address(&self) -> &str {
        self.canonicals.first().unwrap_or(&self.address)
    }

    /// Its hreflang annotations by where they are: the HTML, the `Link` header and the sitemaps.
    pub fn hreflang_by_origin(&self) -> [(&[Hreflang], LinkOrigin); 3] {
        let (page, sitemap) = by_origin(&self.hreflang, self.sitemap_hreflang);
        let (html, http) = by_origin(page, self.from_header.hreflang);
        [(html, LinkOrigin::Html), (http, LinkOrigin::Http), (sitemap, LinkOrigin::Sitemap)]
    }

    /// Adds what sitemaps say of the page's language versions.
    pub fn add_sitemap_hreflang(&mut self, more: &[Hreflang]) {
        self.hreflang.extend_from_slice(more);
        self.sitemap_hreflang += more.len();
    }

    /// The hreflang annotations that name the page itself, by its canonical or its own address.
    pub fn self_hreflang(&self) -> impl Iterator<Item = &Hreflang> {
        self.hreflang.iter().filter(|h| h.url == self.address || h.url == self.canonical_address())
    }

    /// The annotation that says which language the page is in.
    pub fn own_hreflang(&self) -> Option<&Hreflang> {
        self.hreflang.iter().find(|h| h.url == self.canonical_address()).or_else(|| self.self_hreflang().next())
    }

    /// The meta robots and X-Robots-Tag directives, lower-cased and split.
    pub fn directives(&self) -> Vec<String> {
        let mut d: Vec<String> = Vec::new();
        for src in self.meta_robots.iter().chain(self.x_robots_tag.iter()) {
            for part in src.split(',') {
                let p = part.trim().to_ascii_lowercase();
                // `googlebot:` scopes a directive to Google, whose directives are honoured.
                let p = p.strip_prefix("googlebot:").unwrap_or(&p).trim().to_string();
                if !p.is_empty() {
                    d.push(p);
                }
            }
        }
        d
    }

    /// The moment the page asks to leave search results (`unavailable_after`). A day without a time
    /// is over at its end; without a zone it is UTC.
    pub fn unavailable_after(&self) -> Option<chrono::DateTime<chrono::Utc>> {
        const NAME: &str = "unavailable_after:";
        self.meta_robots.iter().chain(self.x_robots_tag.iter()).find_map(|v| {
            let at = v.to_ascii_lowercase().find(NAME)?;
            let mut rest = v[at + NAME.len()..].trim();
            // The date can hold a comma, and other directives can follow it.
            loop {
                if let Some(t) = moment(rest) {
                    return Some(t);
                }
                rest = rest.rsplit_once(',')?.0.trim_end();
            }
        })
    }

    pub fn has_directive(&self, name: &str) -> bool {
        self.directives().iter().any(|d| d == name || d.starts_with(&format!("{name}:")))
    }

    pub fn https(&self) -> bool {
        self.address.starts_with("https://")
    }
}

/// A date in one of the ways robots directives write it: ISO 8601, or day, month name and year with or
/// without a weekday and dashes.
fn moment(text: &str) -> Option<chrono::DateTime<chrono::Utc>> {
    if let Ok(t) = chrono::DateTime::parse_from_rfc3339(text) {
        return Some(t.to_utc());
    }
    if let Ok(t) = chrono::NaiveDateTime::parse_from_str(text, "%Y-%m-%dT%H:%M:%S") {
        return Some(t.and_utc());
    }
    if let Ok(d) = chrono::NaiveDate::parse_from_str(text, "%Y-%m-%d") {
        return Some(d.and_hms_opt(23, 59, 59)?.and_utc());
    }
    let day = text.split_once(',').map_or(text, |(_, rest)| rest).trim().replace('-', " ");
    [day.clone(), format!("{day} GMT")].iter().find_map(|d| chrono::DateTime::parse_from_rfc2822(d).ok()).map(|t| t.to_utc())
}

/// The parts of a PDF file (Spider › Extraction › PDF).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct PdfDetails {
    /// 0 when the properties weren't read.
    pub pages: u32,
    pub subject: String,
    pub author: String,
    /// `2026-01-31T09:30:00`, by this computer's clock.
    pub created: String,
    pub modified: String,
    /// The text, and the file itself, when the crawl keeps them.
    pub text: String,
    #[serde(with = "file_bytes")]
    pub file: Option<Arc<Vec<u8>>>,
}

/// Files inside a saved crawl, as Base64. Older crawls have them as a list of numbers.
pub(crate) mod file_bytes {
    use super::Arc;
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(file: &Option<Arc<Vec<u8>>>, s: S) -> Result<S::Ok, S::Error> {
        file.as_ref().map(|f| STANDARD.encode(f.as_slice())).serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Arc<Vec<u8>>>, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Kept {
            Text(String),
            Numbers(Vec<u8>),
        }
        Ok(match Option::<Kept>::deserialize(d)? {
            Some(Kept::Text(t)) => Some(Arc::new(STANDARD.decode(t).map_err(serde::de::Error::custom)?)),
            Some(Kept::Numbers(n)) => Some(Arc::new(n)),
            None => None,
        })
    }

    /// The same for a file that is always there.
    pub(crate) mod whole {
        use super::{Arc, Deserializer, Serializer};

        pub fn serialize<S: Serializer>(file: &Arc<Vec<u8>>, s: S) -> Result<S::Ok, S::Error> {
            super::serialize(&Some(file.clone()), s)
        }

        pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Arc<Vec<u8>>, D::Error> {
            super::deserialize(d)?.ok_or_else(|| serde::de::Error::custom("the file is missing"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    /// Every object in `v`, as paths of keys.
    fn objects(v: &Value, at: &mut Vec<String>, out: &mut Vec<Vec<String>>) {
        if let Value::Object(o) = v {
            out.push(at.clone());
            for (k, inner) in o {
                at.push(k.clone());
                objects(inner, at, out);
                at.pop();
            }
        }
    }

    #[test]
    fn a_file_in_a_crawl_is_kept_as_base64_and_an_older_list_of_numbers_is_still_read() {
        let audit = JsAudit { screenshot: Some(Arc::new(vec![0, 200, 255])), ..JsAudit::default() };
        let mut saved = serde_json::to_value(&audit).expect("saved");
        assert_eq!(saved.get("screenshot"), Some(&Value::from("AMj/")));
        let file = |v: &Value| serde_json::from_value::<JsAudit>(v.clone()).expect("read").screenshot.map(|f| f.to_vec());
        assert_eq!(file(&saved), Some(vec![0, 200, 255]));
        let fields = saved.as_object_mut().expect("an object");
        fields.insert("screenshot".into(), serde_json::json!([0, 200, 255]));
        assert_eq!(file(&Value::Object(fields.clone())), Some(vec![0, 200, 255]));
        fields.remove("screenshot");
        assert_eq!(file(&Value::Object(fields.clone())), None);
    }

    #[test]
    fn the_social_image_of_an_older_crawl_is_still_read() {
        let kept = |json: &str| serde_json::from_str::<PageAudit>(json).map(|a| (a.og_images, a.x_images)).ok();
        let one = vec!["https://a.test/i.png".to_string()];
        assert_eq!(kept(r#"{"og_image_url":"https://a.test/i.png","x_image_url":null}"#), Some((one.clone(), vec![])));
        assert_eq!(kept(r#"{"x_images":["https://a.test/i.png"]}"#), Some((vec![], one)));
    }

    #[test]
    fn a_record_saved_before_a_field_was_added_still_opens() {
        let record = PageRecord { js: Some(Box::default()), ..PageRecord::default() };
        let whole = serde_json::to_value(&record).expect("a record is saved");
        let mut found = Vec::new();
        objects(&whole, &mut Vec::new(), &mut found);
        for path in found {
            let mut older = whole.clone();
            let Some(Value::Object(o)) = path.iter().try_fold(&mut older, |v, k| v.get_mut(k)) else { panic!("{path:?}") };
            o.clear();
            let read = serde_json::from_value::<PageRecord>(older);
            assert!(read.is_ok(), "without the fields of {path:?}: {:?}", read.err());
        }
    }
}
