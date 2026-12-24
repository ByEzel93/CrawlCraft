//! The configuration dialog, laid out as in the modelled program: one window with a searchable
//! tree of pages on the left (the Configuration menu's items, in its order) and the chosen page
//! on the right, under its title and a short introduction. OK dispatches `config.set`.
//! Settings this version can't change are drawn disabled, with a note saying so.

use std::collections::HashSet;
use std::sync::Arc;

use crate::Shell;
use crate::i18n::{search_matches, tr};
use crate::page_icons::Icon;
use crate::pages_dialog;
use crate::rule_editor;
use crawlcraft_core::CrawlConfig;
use crawlcraft_core::ai::Target;
use crawlcraft_core::rules::UrlRules;
use crawlcraft_engine::{Command, SpiderState};
use egui::Ui;

/// A page of the configuration dialog.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Page {
    #[default]
    Spider,
    Crawl,
    Extraction,
    Limits,
    Rendering,
    Advanced,
    Preferences,
    Content,
    ContentArea,
    Duplicates,
    Spelling,
    Embeddings,
    Markdown,
    Robots,
    RobotsSettings,
    CustomRobots,
    UrlRewriting,
    Cdns,
    Include,
    Exclude,
    ExcludeUrls,
    ExcludeLinkPaths,
    Speed,
    UserAgent,
    HttpHeader,
    Custom,
    CustomSearch,
    CustomExtraction,
    LinkPositions,
    CustomJavaScript,
    ApiAccess,
    AnalyticsApi,
    SearchConsoleApi,
    PageSpeedApi,
    MajesticApi,
    AhrefsApi,
    MozApi,
    Ai,
    Authentication,
    StandardsAuth,
    FormsAuth,
    Profiles,
    Segments,
    CrawlAnalysis,
}

use Page as P;

/// The tree: each top-level page with its children, in the Configuration menu's order.
pub const TREE: &[(Page, &[Page])] = &[
    (P::Spider, &[P::Crawl, P::Extraction, P::Limits, P::Rendering, P::Advanced, P::Preferences]),
    (P::Content, &[P::ContentArea, P::Duplicates, P::Spelling, P::Embeddings, P::Markdown]),
    (P::Robots, &[P::RobotsSettings, P::CustomRobots]),
    (P::UrlRewriting, &[]),
    (P::Cdns, &[]),
    (P::Include, &[]),
    (P::Exclude, &[P::ExcludeUrls, P::ExcludeLinkPaths]),
    (P::Speed, &[]),
    (P::UserAgent, &[]),
    (P::HttpHeader, &[]),
    (P::Custom, &[P::CustomSearch, P::CustomExtraction, P::LinkPositions, P::CustomJavaScript]),
    (P::ApiAccess, &[P::AnalyticsApi, P::SearchConsoleApi, P::PageSpeedApi, P::MajesticApi, P::AhrefsApi, P::MozApi, P::Ai]),
    (P::Authentication, &[P::StandardsAuth, P::FormsAuth, P::Profiles]),
    (P::Segments, &[]),
    (P::CrawlAnalysis, &[]),
];

impl Page {
    /// Every page, tree order.
    pub fn all() -> Vec<Page> {
        TREE.iter().flat_map(|(p, kids)| std::iter::once(*p).chain(kids.iter().copied())).collect()
    }

    pub fn label(self) -> &'static str {
        match self {
            P::Spider => "Spider",
            P::Crawl => "Crawl",
            P::Extraction => "Extraction",
            P::Limits => "Limits",
            P::Rendering => "Rendering",
            P::Advanced => "Advanced",
            P::Preferences => "Preferences",
            P::Content => "Content",
            P::ContentArea => "Content Area",
            P::Duplicates => "Duplicates",
            P::Spelling => "Spelling & Grammar",
            P::Embeddings => "Embeddings",
            P::Markdown => "Markdown",
            P::Robots => "robots.txt",
            P::RobotsSettings => "Settings",
            P::CustomRobots => "Custom Robots",
            P::UrlRewriting => "URL Rewriting",
            P::Cdns => "CDNs",
            P::Include => "Include",
            P::Exclude => "Exclude",
            P::ExcludeUrls => "URLs",
            P::ExcludeLinkPaths => "Link Paths",
            P::Speed => "Speed",
            P::UserAgent => "User-Agent",
            P::HttpHeader => "HTTP Header",
            P::Custom => "Custom",
            P::CustomSearch => "Custom Search",
            P::CustomExtraction => "Custom Extraction",
            P::LinkPositions => "Custom Link Positions",
            P::CustomJavaScript => "Custom JavaScript",
            P::ApiAccess => "API Access",
            P::AnalyticsApi => "Google Analytics 4",
            P::SearchConsoleApi => "Google Search Console",
            P::PageSpeedApi => "PageSpeed",
            P::MajesticApi => "Majestic",
            P::AhrefsApi => "Ahrefs",
            P::MozApi => "Moz",
            P::Ai => "AI",
            P::Authentication => "Authentication",
            P::StandardsAuth => "Standards Based",
            P::FormsAuth => "Forms Based",
            P::Profiles => "Profiles",
            P::Segments => "Segments",
            P::CrawlAnalysis => "Crawl Analysis",
        }
    }

    /// The drawing before a page at the top of the tree.
    fn icon(self) -> Option<Icon> {
        Some(match self {
            P::Spider => Icon::Nodes,
            P::Content => Icon::Document,
            P::Robots => Icon::Shield,
            P::UrlRewriting => Icon::Rewrite,
            P::Cdns => Icon::Server,
            P::Include => Icon::Plus,
            P::Exclude => Icon::Minus,
            P::Speed => Icon::Gauge,
            P::UserAgent => Icon::Person,
            P::HttpHeader => Icon::Lines,
            P::Custom => Icon::Sliders,
            P::ApiAccess => Icon::Plug,
            P::Authentication => Icon::Lock,
            P::Segments => Icon::Pie,
            P::CrawlAnalysis => Icon::Bars,
            _ => return None,
        })
    }

    /// A stable id for menu actions (`config.page.crawl`).
    pub fn id(self) -> String {
        format!("{self:?}").to_ascii_lowercase()
    }

    /// The introduction under the page title (our own words).
    pub fn intro(self) -> &'static str {
        match self {
            P::Spider => "Settings for how the crawler finds, fetches and reads URLs.",
            P::Crawl => "Choose which kinds of links are crawled, and which are only stored.",
            P::Extraction => "Choose what is read from each page.",
            P::Limits => "Limit how much, how deep and how far the crawl goes.",
            P::Rendering => "Read pages as the server sends them, or after running their JavaScript in a browser.",
            P::Advanced => "Settings that change how pages are fetched, followed and reported.",
            P::Preferences => "The thresholds the filters use, such as the longest page title.",
            P::Content => "Settings for content analysis.",
            P::Robots => "How robots.txt files are read and obeyed.",
            P::RobotsSettings => "Choose whether robots.txt is obeyed, and whether the URLs it blocks are shown.",
            P::CustomRobots => "Crawl a site by a robots.txt of your own. Start from the site's file or an empty one.",
            P::UrlRewriting => "Change discovered URLs before they are crawled: normalise them, drop parameters or rewrite them with regular expressions.",
            P::Cdns => "Hosts listed here are treated as internal, as a site's own content delivery network. One host or URL prefix a line.",
            P::Include => {
                "Only internal URLs that match one of these regular expressions are crawled. One expression a line; it is searched for anywhere in the URL."
            }
            P::Exclude => "Keep URLs out of the crawl.",
            P::ExcludeUrls => {
                "URLs that match one of these regular expressions are not crawled. One expression a line; it is searched for anywhere in the URL."
            }
            P::ContentArea => "Choose which parts of a page count as its content. The word count, readability and near duplicates read only those.",
            P::Spelling => "Check the content area, title and meta description of each page. The Content tab shows what's found.",
            P::Duplicates => "Choose what the Content tab reports as duplicate content. A change applies to the results at once, without a new crawl.",
            P::Embeddings => {
                "Compare pages by what they mean, with the embeddings an AI prompt makes of them. The Content tab shows pages that are alike and pages far from the site's subject. A change applies to the results at once, without a new crawl."
            }
            P::Segments => {
                "Group the site's URLs by section, template or anything else the tables show, to see each group's issues on its own. A change applies to the results at once, without a new crawl."
            }
            P::CrawlAnalysis => {
                "Some checks need the whole crawl, so they run when it ends or is paused. Crawl Analysis › Start runs them again; crawling on clears what they found."
            }
            P::Markdown => {
                "Save each page's content as a Markdown file as it's crawled, for notes, search or AI tools. The Content Area settings decide what counts as content."
            }
            P::ExcludeLinkPaths => {
                "Links whose place in the page matches one of these regular expressions, such as those in a menu or footer, are neither followed nor counted. One expression a line; it is searched for anywhere in the path."
            }
            P::ApiAccess => "Add what other services know about the crawled pages.",
            P::Ai => "Have a language model read the crawled pages and answer your own prompts about them. Answers show in the AI tab.",
            P::AnalyticsApi => "Add the visits, engagement and revenue Google Analytics counted for each page. Results show in the Analytics tab.",
            P::SearchConsoleApi => "Add the clicks, impressions and position each page had in Google's results. Results show in the Search Console tab.",
            P::PageSpeedApi => "Have Google's PageSpeed Insights API test the crawled pages. Results show in the PageSpeed tab.",
            P::MajesticApi => "Gather Majestic's link metrics for the crawled pages. They show in the Link Metrics tab.",
            P::AhrefsApi => "Gather Ahrefs' link and search metrics for the crawled pages. They show in the Link Metrics tab.",
            P::MozApi => "Gather Moz's link metrics for the crawled pages. They show in the Link Metrics tab.",
            P::Speed => "How many requests run at once, and how many a second at most.",
            P::UserAgent => "The user-agent sent with each request, and the one robots.txt is read for.",
            P::HttpHeader => "Extra headers sent with each request.",
            P::Custom => "Your own searches and extractions, run on every internal HTML page.",
            P::LinkPositions => "Name the areas of a page, such as its navigation or footer. The Inlinks and Outlinks tables show which one each link is in.",
            P::CustomSearch => "Search the source code or text of internal HTML pages, and the text of PDFs. Results show in the Custom Search tab.",
            P::CustomExtraction => "Extract data from internal HTML pages with XPath, CSS Path or regex. Results show in the Custom Extraction tab.",
            P::CustomJavaScript => "Run your own JavaScript in each rendered page, to read something from it or to change it before it's read.",
            P::Authentication => "Sign in to sites that need it.",
            P::StandardsAuth => {
                "Answer a site's sign-in request (HTTP Basic or Digest) with the credentials entered here. Passwords are kept only while the app is open."
            }
            P::FormsAuth => "Log in to a site in a browser window, and crawl it as you see it there.",
            P::Profiles => "Save the configuration to a file, load one, or make it the default for new crawls. Passwords and keys aren't part of it.",
        }
    }

    /// What of the page can be changed while a crawl is running or loaded: how fast it goes on, and
    /// how its results are read.
    fn while_loaded(self) -> Editable {
        match self {
            P::Speed
            | P::Duplicates
            | P::Embeddings
            | P::Segments
            | P::CrawlAnalysis
            | P::AnalyticsApi
            | P::SearchConsoleApi
            | P::PageSpeedApi
            | P::MajesticApi
            | P::AhrefsApi
            | P::MozApi
            | P::Ai => Editable::All,
            P::Preferences | P::Advanced => Editable::Some,
            _ => Editable::None,
        }
    }

    pub fn parent(self) -> Option<Page> {
        TREE.iter().find(|(_, kids)| kids.contains(&self)).map(|(p, _)| *p)
    }

    pub fn children(self) -> &'static [Page] {
        TREE.iter().find(|(p, _)| *p == self).map_or(&[], |(_, kids)| kids)
    }

    /// The settings (JSON keys) the page edits, to mark it changed from the default.
    fn fields(self) -> &'static [&'static str] {
        match self {
            P::Crawl => &[
                "check_images",
                "store_images",
                "crawl_media",
                "store_media",
                "check_css",
                "store_css",
                "check_javascript",
                "store_javascript",
                "crawl_swf",
                "store_swf",
                "crawl_internal",
                "store_internal",
                "store_external",
                "crawl_canonicals",
                "store_canonicals",
                "store_pagination",
                "store_hreflang",
                "store_amp",
                "crawl_meta_refresh",
                "store_meta_refresh",
                "crawl_iframes",
                "store_iframes",
                "crawl_mobile_alternate",
                "store_mobile_alternate",
                "store_uncrawlable",
                "check_outside_folder",
                "crawl_outside_folder",
                "crawl_all_subdomains",
                "follow_nofollow",
                "follow_external_nofollow",
                "check_external",
                "crawl_invalid_links",
                "crawl_pagination",
                "crawl_hreflang",
                "crawl_amp",
                "crawl_sitemaps",
                "auto_discover_sitemaps",
                "crawl_these_sitemaps",
                "sitemap_urls",
            ],
            P::Extraction => &["not_extracted", "structured", "pdf"],
            P::Limits => &[
                "max_urls",
                "depth_limit",
                "urls_per_depth",
                "folder_depth",
                "query_strings",
                "per_subdomain",
                "max_redirects",
                "max_url_length",
                "max_links_per_url",
                "max_body_bytes",
            ],
            P::Rendering => &["render"],
            P::Advanced => &[
                "always_follow_redirects",
                "always_follow_canonicals",
                "response_timeout_secs",
                "retries_5xx",
                "connection_retries",
                "respect_noindex",
                "respect_canonicals",
                "respect_next_prev",
                "respect_hsts",
                "respect_self_refresh",
                "cookie_storage",
                "ignore_non_indexable_issues",
                "ignore_paginated_duplicates",
                "extract_srcset",
                "crawl_fragments",
                "assume_html",
                "green_hosting",
                "html_validation",
            ],
            P::Preferences => &["thresholds", "soft_404_phrases"],
            P::RobotsSettings => &["respect_robots", "report_robots", "show_blocked_internal", "show_blocked_external"],
            P::CustomRobots => &["custom_robots"],
            P::UrlRewriting => &["rewrite"],
            P::Cdns => &["cdns"],
            P::Include => &["include"],
            P::ExcludeUrls => &["exclude"],
            P::ContentArea => &["content_area"],
            P::Duplicates => &["duplicates"],
            P::Embeddings => &["embeddings"],
            P::CrawlAnalysis => &["crawl_analysis"],
            P::AnalyticsApi => &["analytics"],
            P::SearchConsoleApi => &["search_console"],
            P::PageSpeedApi => &["pagespeed"],
            P::MajesticApi => &["majestic"],
            P::AhrefsApi => &["ahrefs"],
            P::MozApi => &["moz"],
            P::Ai => &["ai"],
            P::Segments => &["segments"],
            P::Markdown => &["markdown"],
            P::Spelling => &["spelling"],
            P::ExcludeLinkPaths => &["exclude_link_paths"],
            P::LinkPositions => &["link_positions"],
            P::Speed => {
                &["max_threads", "limit_rate", "max_urls_per_sec", "auto_throttle", "rate_limit_retries", "pause_on_unreachable", "stop_on_long_retry_after"]
            }
            P::UserAgent => &["user_agent", "robots_user_agent"],
            P::HttpHeader => &["http_headers"],
            P::CustomSearch => &["custom_searches"],
            P::CustomExtraction => &["extractors"],
            P::CustomJavaScript => &["snippets", "snippet_folder"],
            _ => &[],
        }
    }
}

/// How much of a page can be changed while a crawl is running or loaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Editable {
    All,
    /// The page greys out the settings that can't be changed itself.
    Some,
    None,
}

/// The dialog's own state: the page shown, the tree search, collapsed groups and page scratch.
#[derive(Default)]
pub struct State {
    /// The configuration as it was when the dialog opened, to tell its edits from changes made elsewhere.
    pub opened_with: CrawlConfig,
    pub page: Page,
    pub search: String,
    /// The groups whose pages the list shows.
    pub unfolded: HashSet<Page>,
    /// Test fields on the Include, Exclude and URL Rewriting pages.
    pub test_include: String,
    pub test_exclude: String,
    pub test_link_path: String,
    pub test_rewrite: String,
    /// The start and the tested URL on the CDNs page.
    pub test_cdn: [String; 2],
    /// The selected row of the page's table (rewrite rules, headers, credentials).
    pub row: Option<usize>,
    /// The Add Authentication form, when open, and how far logging in to a site is.
    pub credential: Option<crate::login_panes::Form>,
    pub login: crate::login_panes::Adding,
    pub confirm_clear: bool,
    /// The page the tree was last scrolled to.
    pub in_view: Option<Page>,
    /// The Segments page: the search in a rule's list of fields, and the last test's result.
    pub field_search: String,
    pub segment_test: Option<Result<(usize, usize), String>>,
    /// The URL to try a segment on, and whether it was in it.
    pub segment_url: String,
    pub segment_trial: crate::try_url::Trying<Result<bool, String>>,
    /// The Custom JavaScript page: the library, the URL to try a snippet on, and how that went.
    pub snippet_library: crate::library::Shelf<crawlcraft_core::snippets::Snippet>,
    pub snippet_url: String,
    pub snippet_trial: crate::try_url::Trying<crawlcraft_engine::snippets::Trial>,
    /// Custom Search's Bulk Add form, when open.
    pub bulk_search: Option<crate::custom_window::Bulk>,
    /// The visual extractor, when open.
    pub visual: Option<Box<crate::visual_window::VisualExtractor>>,
    pub ai: crate::ai_panes::State,
    pub analytics: crate::google_analytics::State,
    pub search_console: crate::google_search_console::State,
    pub pagespeed: crate::pagespeed::State,
    pub majestic: crate::majestic::State,
    pub ahrefs: crate::ahrefs::State,
    pub moz: crate::moz::State,
    pub robots: crate::robots_window::Editing,
    pub spelling: crate::spelling_window::State,
    /// The problems the Custom Search and Custom Extraction lists show, kept while each list is unchanged.
    pub search_problem: crate::custom_window::Kept<crawlcraft_core::custom::CustomSearch, crate::custom_window::Problem>,
    pub extractor_problem: crate::custom_window::Kept<crawlcraft_core::custom::Extractor, crate::custom_window::Problem>,
    /// What the draft gives, kept while the draft is unchanged.
    derived: Option<Arc<DraftValues>>,
}

/// What the dialog works out from the draft: the problems OK is blocked by, the draft as JSON
/// (for the page tree's changed marks), and the Segments page's fields and segment problem.
pub struct DraftValues {
    /// The draft these were worked out from, and the language they were translated into.
    draft: CrawlConfig,
    language: u64,
    pub errors: Vec<(Page, String)>,
    now: serde_json::Value,
    default: serde_json::Value,
    pub fields: rule_editor::Fields,
    pub segments_bad: Option<usize>,
}

/// What the dialog works out from the draft as it is now. The values are worked out again only
/// when the draft or the language differs from the one they were made from, so an edit shows at
/// once and an unchanged frame does no regex compiles or serialising.
pub fn draft_values(shell: &mut Shell) -> Arc<DraftValues> {
    let language = crate::i18n::generation();
    if let Some(v) = &shell.config_ui.derived
        && v.draft == shell.config_draft
        && v.language == language
    {
        return Arc::clone(v);
    }
    let draft = &shell.config_draft;
    let basis = crawlcraft_core::segments::basis(draft);
    let values = Arc::new(DraftValues {
        draft: draft.clone(),
        language,
        errors: errors(draft),
        now: serde_json::to_value(draft).unwrap_or_default(),
        default: serde_json::to_value(CrawlConfig::default()).unwrap_or_default(),
        fields: rule_editor::fields(&basis, &draft.thresholds),
        segments_bad: crawlcraft_core::segments::problem(&draft.segments, &basis).map(|p| p.0),
    });
    shell.config_ui.derived = Some(Arc::clone(&values));
    values
}

/// Opens the dialog at `page`, editing a copy of the current configuration.
pub fn open(shell: &mut Shell, page: Page) {
    if shell.compare.on {
        crate::compare::refuse(shell);
        return;
    }
    shell.config_draft = shell.session.config();
    shell.config_ui.opened_with = shell.config_draft.clone();
    shell.config_ui.page = page;
    shell.config_ui.row = None;
    shell.config_ui.segment_test = None;
    shell.config_ui.segment_trial = Default::default();
    shell.config_ui.snippet_trial = Default::default();
    shell.config_ui.ai = Default::default();
    shell.config_ui.bulk_search = None;
    shell.config_ui.visual = None;
    shell.config_ui.analytics = crate::google_analytics::State::new(shell.session.analytics_quota());
    shell.config_ui.search_console = crate::google_search_console::State::new(shell.session.inspection_progress());
    shell.config_ui.pagespeed = Default::default();
    shell.config_ui.majestic = Default::default();
    shell.config_ui.ahrefs = Default::default();
    shell.config_ui.moz = Default::default();
    shell.config_ui.robots = Default::default();
    shell.config_ui.spelling = Default::default();
    unfold(&mut shell.config_ui.unfolded, page);
    shell.show_config = true;
}

/// What OK saves: the settings in use now, with the ones edited in the dialog taken from it. A
/// setting changed elsewhere while the dialog was open (a kept sitemap choice, say) stays, unless
/// the dialog edited it too. Settings no file holds (passwords, keys, app settings) come from the dialog.
fn to_save(shell: &Shell) -> CrawlConfig {
    let draft = &shell.config_draft;
    let json = |c: &CrawlConfig| serde_json::to_value(c).unwrap_or_default();
    let (opened, edited, mut out) = (json(&shell.config_ui.opened_with), json(draft), json(&shell.session.config()));
    if let (Some(opened), Some(edited), Some(out)) = (opened.as_object(), edited.as_object(), out.as_object_mut()) {
        for (key, value) in edited.iter().filter(|(k, v)| opened.get(*k) != Some(*v)) {
            out.insert(key.clone(), value.clone());
        }
    }
    match serde_json::from_value::<CrawlConfig>(out) {
        Ok(c) => CrawlConfig { depth_before_exact: draft.depth_before_exact, ..c.with_private_of(draft) },
        Err(_) => draft.clone(),
    }
}

/// The problems that keep OK from saving, with the page each is on.
pub fn errors(c: &CrawlConfig) -> Vec<(Page, String)> {
    let mut out = Vec::new();
    let only = |f: &dyn Fn(&mut CrawlConfig)| {
        let mut t = CrawlConfig::default();
        f(&mut t);
        UrlRules::compile(&t).err()
    };
    if let Some(e) = only(&|t| t.include = c.include.clone()) {
        out.push((P::Include, e));
    }
    if let Some(e) = only(&|t| t.exclude = c.exclude.clone()) {
        out.push((P::ExcludeUrls, e));
    }
    if let Some(e) = only(&|t| t.exclude_link_paths = c.exclude_link_paths.clone()) {
        out.push((P::ExcludeLinkPaths, e));
    }
    if let Some(e) = only(&|t| t.link_positions = c.link_positions.clone()) {
        out.push((P::LinkPositions, e));
    }
    if let Some(e) = only(&|t| t.rewrite = c.rewrite.clone()) {
        out.push((P::UrlRewriting, e));
    }
    if let Some((i, e)) = crawlcraft_core::segments::problem(&c.segments, &crawlcraft_core::segments::basis(c)) {
        let name = c.segments.get(i).map(|s| s.name.trim()).unwrap_or_default();
        out.push((P::Segments, format!("{name}: {}", crate::i18n::problem(&e))));
    }
    if let Some((i, e)) = crawlcraft_core::snippets::problem(&c.snippets) {
        let name = c.snippets.get(i).map(|s| s.name.trim()).unwrap_or_default();
        out.push((P::CustomJavaScript, format!("{name}: {}", tr(e))));
    }
    if let Some((i, e)) = crawlcraft_core::custom::searches_problem(&c.custom_searches) {
        let name = c.custom_searches.get(i).map(|s| s.name.trim()).unwrap_or_default();
        out.push((P::CustomSearch, format!("{name}: {}", tr(e))));
    }
    if let Some((i, e)) = crawlcraft_core::custom::extractors_problem(&c.extractors) {
        let name = c.extractors.get(i).map(|s| s.name.trim()).unwrap_or_default();
        out.push((P::CustomExtraction, format!("{name}: {}", tr(e))));
    }
    if let Some((i, e)) = crawlcraft_core::ai::problem(c) {
        let name = c.ai.prompts.get(i).map(|p| p.name.trim()).unwrap_or_default();
        out.push((P::Ai, format!("{name}: {}", crate::i18n::problem(&e))));
    }
    if let Some(e) = c.embeddings.problem(&c.ai) {
        out.push((P::Embeddings, tr(&e)));
    }
    if let Some((i, e)) = crawlcraft_core::config::custom_robots_problem(&c.custom_robots) {
        let site = c.custom_robots.get(i).map(|s| s.site.trim()).unwrap_or_default();
        out.push((P::CustomRobots, format!("{site}: {}", tr(e))));
    }
    for line in c.cdns.iter().map(|l| l.trim()).filter(|l| !l.is_empty() && crawlcraft_core::rules::cdn(l).is_none()) {
        out.push((P::Cdns, tr("{0} is not a valid URL").replace("{0}", line)));
    }
    if c.crawl_sitemaps && c.crawl_these_sitemaps {
        for line in c.sitemap_urls.iter().map(|l| l.trim()).filter(|l| !l.is_empty()) {
            if url::Url::parse(line).is_err() {
                out.push((P::Crawl, tr("{0} is not a valid URL").replace("{0}", line)));
            }
        }
    }
    out
}

fn modified(page: Page, c: &CrawlConfig, now: &serde_json::Value, default: &serde_json::Value) -> bool {
    match page {
        P::StandardsAuth => return !c.auth.allow || !c.auth.credentials.is_empty(),
        P::FormsAuth => return !c.auth.logins.is_empty(),
        _ => {}
    }
    page.fields().iter().any(|f| now.get(f) != default.get(f)) || page.children().iter().any(|k| modified(*k, c, now, default))
}

/// Whether the crawl's settings are locked: a crawl is running or its results are loaded.
fn locked(shell: &Shell) -> bool {
    shell.state() != SpiderState::Idle || shell.session.with_data(|d| !d.records.is_empty())
}

pub fn show(shell: &mut Shell, ctx: &egui::Context) {
    if !shell.show_config {
        return;
    }
    let (mut open, mut apply, mut cancel) = (true, false, false);
    let values = draft_values(shell);
    let messages: Vec<&str> = values.errors.iter().map(|(_, e)| e.as_str()).collect();
    pages_dialog::window(tr("Crawl Config"), ctx)
        .id(egui::Id::unique("crawl_config"))
        .open(&mut open)
        .default_size([960.0, 660.0])
        .min_size([700.0, 480.0])
        .show(ctx, |ui| {
            pages_dialog::panes(
                ui,
                "cfg",
                shell,
                |ui, _| (apply, cancel) = pages_dialog::footer(ui, &messages),
                |ui, shell| tree(shell, ui, &values),
                |ui, shell| page(shell, ui),
            );
        });
    clear_prompt(shell, ctx);
    if apply && values.errors.is_empty() {
        let mut c = to_save(shell);
        crate::spelling_window::tidy(&mut c.spelling.ignored);
        shell.run(Command::SetConfig(Box::new(c)));
        if let Err(e) = shell.config_ui.spelling.save() {
            shell.message = Some((format!("{} {e}", tr("Your dictionary couldn't be saved:")), true));
        }
    }
    if (apply && values.errors.is_empty()) || cancel || !open {
        shell.show_config = false;
    }
}

/// The search field and the page tree.
fn tree(shell: &mut Shell, ui: &mut Ui, values: &DraftValues) {
    pages_dialog::search(ui, &mut shell.config_ui.search);
    let (now, default) = (&values.now, &values.default);
    let query = shell.config_ui.search.trim().to_string();
    let matches = |p: Page| query.is_empty() || search_matches(&tr(p.label()), &query) || search_matches(p.label(), &query);
    // The rows to draw: (page, depth, Some(open) for a group).
    let mut rows: Vec<(Page, usize, Option<bool>)> = Vec::new();
    for (top, kids) in TREE {
        let shown: Vec<Page> = kids.iter().copied().filter(|k| matches(*k)).collect();
        if !matches(*top) && shown.is_empty() {
            continue;
        }
        let open = !query.is_empty() || shell.config_ui.unfolded.contains(top);
        rows.push((*top, 0, (!kids.is_empty()).then_some(open)));
        if open {
            rows.extend((if query.is_empty() { kids.to_vec() } else { shown }).into_iter().map(|k| (k, 1, None)));
        }
    }
    egui::ScrollArea::vertical().id_salt("cfg_tree_scroll").auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (p, depth, group) in rows {
            let error = values.errors.iter().any(|(e, _)| *e == p || (depth == 0 && e.parent() == Some(p)));
            let label = tr(p.label());
            let row = pages_dialog::PageRow {
                label: &label,
                icon: p.icon(),
                depth,
                chosen: shell.config_ui.page == p,
                error,
                changed: modified(p, &shell.config_draft, now, default),
                group,
            };
            let top = ui.cursor().min;
            let click = pages_dialog::page_row(ui, &row);
            // The page that opens is shown in the tree, as the tree says where it belongs.
            if row.chosen && shell.config_ui.in_view != Some(p) {
                let at = egui::Rect::from_min_max(top, ui.cursor().min).with_max_x(ui.max_rect().right());
                if ui.clip_rect().y_range().contains(at.top()) && ui.clip_rect().y_range().contains(at.bottom()) {
                    shell.config_ui.in_view = Some(p);
                } else {
                    ui.scroll_to_rect_animation(at, Some(egui::Align::Center), egui::style::ScrollAnimation::none());
                    ui.ctx().request_repaint();
                }
            }
            if click.toggled {
                toggle_group(&mut shell.config_ui.unfolded, p);
            }
            if click.chosen {
                go(&mut shell.config_ui, p);
            }
        }
    });
}

fn toggle_group(unfolded: &mut HashSet<Page>, p: Page) {
    if !unfolded.remove(&p) {
        unfolded.insert(p);
    }
}

/// Shows the pages of the group `p` is, or is in.
fn unfold(unfolded: &mut HashSet<Page>, p: Page) {
    unfolded.insert(p.parent().unwrap_or(p));
}

/// Shows page `p`.
pub fn go(state: &mut State, p: Page) {
    state.page = p;
    state.row = None;
    unfold(&mut state.unfolded, p);
}

/// The page title (with its parent, "Spider › Crawl"), introduction, separator and content.
fn page(shell: &mut Shell, ui: &mut Ui) {
    let p = shell.config_ui.page;
    pages_dialog::header(ui, None, &tr(p.label()), &tr(p.intro()));
    let editable = if locked(shell) { p.while_loaded() } else { Editable::All };
    match editable {
        Editable::All => {}
        Editable::Some => {
            locked_note(shell, ui, "Greyed-out settings can't be changed while a crawl is running or loaded. The others apply to its results at once.")
        }
        Editable::None => locked_note(shell, ui, "The configuration can't be changed while a crawl is running or loaded."),
    }
    let before = read_by_prompts(&shell.config_draft);
    egui::ScrollArea::both().id_salt(("cfg_page", p)).auto_shrink([false, false]).show(ui, |ui| {
        ui.add_enabled_ui(editable != Editable::None, |ui| crate::config_pages::content(shell, ui, p, editable != Editable::All));
    });
    let after = read_by_prompts(&shell.config_draft);
    let prompts = &mut shell.config_draft.ai.prompts;
    crawlcraft_core::ai::follow(prompts, Target::Extractor, &before[0], &after[0]);
    crawlcraft_core::ai::follow(prompts, Target::Snippet, &before[1], &after[1]);
}

/// The names of the extractors and of the JavaScript extractions, which AI prompts read by position.
fn read_by_prompts(c: &CrawlConfig) -> [Vec<String>; 2] {
    let snippets = c.snippets.iter().filter(|s| s.kind == crawlcraft_core::snippets::SnippetKind::Extraction);
    [c.extractors.iter().map(|e| e.name.clone()).collect(), snippets.map(|s| s.name.clone()).collect()]
}

/// The note shown while a crawl is loaded, with the Clear Crawl action.
fn locked_note(shell: &mut Shell, ui: &mut Ui, text: &str) {
    pages_dialog::note(ui, pages_dialog::Note::Info, &tr(text), |ui| {
        if ui.button(tr("Clear Crawl")).clicked() {
            shell.config_ui.confirm_clear = true;
        }
    });
}

fn clear_prompt(shell: &mut Shell, ctx: &egui::Context) {
    if !shell.config_ui.confirm_clear {
        return;
    }
    let mut answer = None;
    egui::Modal::new(egui::Id::unique("cfg_clear")).show(ctx, |ui| {
        ui.label(tr("Clear the crawl? Its results will be lost."));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.button(tr("Yes")).clicked() {
                answer = Some(true);
            }
            if ui.button(tr("No")).clicked() {
                answer = Some(false);
            }
        });
    });
    if let Some(yes) = answer {
        shell.config_ui.confirm_clear = false;
        if yes {
            shell.run(Command::Clear);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{Lang, search_matches_in, tr_in};

    #[test]
    fn ok_keeps_a_setting_changed_elsewhere_while_the_dialog_is_open() {
        let mut shell = Shell::default();
        open(&mut shell, Page::default());
        let mut elsewhere = shell.session.config();
        elsewhere.sitemap_export.noindex = !elsewhere.sitemap_export.noindex;
        shell.session.set_config(elsewhere.clone());
        shell.config_draft.max_body_bytes += 1;
        let saved = to_save(&shell);
        assert_eq!(saved.sitemap_export.noindex, elsewhere.sitemap_export.noindex, "the change made elsewhere stays");
        assert_eq!(saved.max_body_bytes, shell.config_draft.max_body_bytes, "and the dialog's edit is saved");
    }

    #[test]
    fn the_values_from_the_draft_are_kept_until_the_draft_changes() {
        let mut shell = Shell::default();
        open(&mut shell, Page::default());
        let first = draft_values(&mut shell);
        assert!(Arc::ptr_eq(&first, &draft_values(&mut shell)), "an unchanged draft keeps its values");
        shell.config_draft.max_body_bytes += 1;
        assert!(!Arc::ptr_eq(&first, &draft_values(&mut shell)), "an edited draft works them out again");
    }

    #[test]
    fn an_edit_shows_its_problem_in_the_same_frame() {
        let mut shell = Shell::default();
        open(&mut shell, Page::default());
        shell.config_draft.crawl_sitemaps = true;
        shell.config_draft.crawl_these_sitemaps = true;
        shell.config_draft.sitemap_urls = vec!["not a url".into()];
        assert!(draft_values(&mut shell).errors.iter().any(|(p, _)| *p == Page::Crawl), "a bad sitemap URL is a problem at once");
        shell.config_draft.sitemap_urls.clear();
        assert!(!draft_values(&mut shell).errors.iter().any(|(p, _)| *p == Page::Crawl), "and goes once it is fixed");
    }

    #[test]
    fn a_turkish_search_finds_the_content_page() {
        let label = tr_in(Lang::Turkish, Page::Content.label());
        assert!(search_matches_in(Lang::Turkish, &label, "içerik"), "{label}");
    }
}
