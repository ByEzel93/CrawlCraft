//! The configuration dialog, laid out as in the modelled program: one window with a searchable
//! tree of pages on the left (the Configuration menu's items, in its order) and the chosen page
//! on the right, under its title and a short introduction. OK dispatches `config.set`.
//! Settings this version can't change are drawn disabled, with a note saying so.

use std::collections::HashSet;

use crate::Shell;
use crate::i18n::tr;
use crate::theme::Theme;
use crawlcraft_core::CrawlConfig;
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
    (P::Robots, &[]),
    (P::UrlRewriting, &[]),
    (P::Cdns, &[]),
    (P::Include, &[]),
    (P::Exclude, &[P::ExcludeUrls, P::ExcludeLinkPaths]),
    (P::Speed, &[]),
    (P::UserAgent, &[]),
    (P::HttpHeader, &[]),
    (P::Custom, &[P::CustomSearch, P::CustomExtraction, P::LinkPositions, P::CustomJavaScript]),
    (P::ApiAccess, &[]),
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
            P::Authentication => "Authentication",
            P::StandardsAuth => "Standards Based",
            P::FormsAuth => "Forms Based",
            P::Profiles => "Profiles",
            P::Segments => "Segments",
            P::CrawlAnalysis => "Crawl Analysis",
        }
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
            P::Robots => "Choose whether robots.txt is obeyed.",
            P::UrlRewriting => "Change discovered URLs before they are crawled: normalise them, drop parameters or rewrite them with regular expressions.",
            P::Cdns => "Hosts listed here are treated as internal, as a site's own content delivery network. One host or URL prefix a line.",
            P::Include => "Only internal URLs that match one of these regular expressions are crawled. One expression a line; it must match the whole URL.",
            P::Exclude => "Keep URLs out of the crawl.",
            P::ExcludeUrls => "URLs that match one of these regular expressions are not crawled. One expression a line; it must match the whole URL.",
            P::Speed => "How many requests run at once, and how many a second at most.",
            P::UserAgent => "The user-agent sent with each request, and the one robots.txt is read for.",
            P::HttpHeader => "Extra headers sent with each request.",
            P::Custom => "Your own searches and extractions, run on every internal HTML page.",
            P::CustomSearch => "Search the source code or text of internal HTML pages. Results show in the Custom Search tab.",
            P::CustomExtraction => "Extract data from internal HTML pages with XPath, CSS Path or regex. Results show in the Custom Extraction tab.",
            P::Authentication => "Sign in to sites that need it.",
            P::StandardsAuth => {
                "Answer a site's sign-in request (HTTP Basic) with the credentials entered here. Passwords are kept only while the app is open."
            }
            P::Profiles => "Save the configuration to a file, load one, or make it the default for new crawls. Passwords are never saved.",
            _ => "Not available in this version yet.",
        }
    }

    /// Whether this version has the page.
    pub fn available(self) -> bool {
        !matches!(
            self,
            P::ContentArea
                | P::Duplicates
                | P::Spelling
                | P::Embeddings
                | P::Markdown
                | P::ExcludeLinkPaths
                | P::LinkPositions
                | P::CustomJavaScript
                | P::ApiAccess
                | P::FormsAuth
                | P::Segments
                | P::CrawlAnalysis
        )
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
                "check_css",
                "check_javascript",
                "check_outside_folder",
                "scope",
                "crawl_all_subdomains",
                "follow_nofollow",
                "follow_external_nofollow",
                "check_external",
                "crawl_pagination",
                "crawl_hreflang",
                "crawl_amp",
                "crawl_sitemaps",
                "auto_discover_sitemaps",
                "crawl_these_sitemaps",
                "sitemap_urls",
            ],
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
            P::Advanced => &["always_follow_redirects", "always_follow_canonicals", "response_timeout_secs", "retries_5xx", "connection_retries"],
            P::Preferences => &["thresholds", "soft_404_phrases"],
            P::Robots => &["respect_robots"],
            P::UrlRewriting => &["rewrite"],
            P::Cdns => &["cdns"],
            P::Include => &["include"],
            P::ExcludeUrls => &["exclude"],
            P::Speed => &["max_threads", "limit_rate", "max_urls_per_sec"],
            P::UserAgent => &["user_agent", "robots_user_agent"],
            P::HttpHeader => &["http_headers"],
            P::CustomSearch => &["custom_searches"],
            P::CustomExtraction => &["extractors"],
            _ => &[],
        }
    }
}

/// The dialog's own state: the page shown, the tree search, collapsed groups and page scratch.
#[derive(Default)]
pub struct State {
    pub page: Page,
    pub search: String,
    pub collapsed: HashSet<Page>,
    /// Test fields on the Include, Exclude and URL Rewriting pages.
    pub test_include: String,
    pub test_exclude: String,
    pub test_rewrite: String,
    /// The selected row of the page's table (rewrite rules, headers, credentials).
    pub row: Option<usize>,
    /// The Add Authentication form, when open: (URL or host, username, password, error).
    pub credential: Option<(String, String, String, String)>,
    pub confirm_clear: bool,
}

/// Opens the dialog at `page`, editing a copy of the current configuration.
pub fn open(shell: &mut Shell, page: Page) {
    shell.config_draft = shell.session.config();
    shell.config_ui.page = page;
    shell.config_ui.row = None;
    if let Some(parent) = page.parent() {
        shell.config_ui.collapsed.remove(&parent);
    }
    shell.show_config = true;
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
    if let Some(e) = only(&|t| t.rewrite = c.rewrite.clone()) {
        out.push((P::UrlRewriting, e));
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
    if page == P::StandardsAuth {
        return c.auth != Default::default();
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
    let errs = errors(&shell.config_draft);
    egui::Window::new(tr("Crawl Config"))
        .id(egui::Id::unique("crawl_config"))
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_size([960.0, 660.0])
        .min_size([700.0, 480.0])
        .show(ctx, |ui| {
            egui::Panel::bottom("cfg_footer").show_separator_line(true).show(ui, |ui| (apply, cancel) = footer(ui, &errs));
            egui::Panel::left("cfg_tree")
                .default_size(Theme::CFG_TREE_DEFAULT)
                .size_range(Theme::CFG_TREE_MIN..=Theme::CFG_TREE_MAX)
                .show(ui, |ui| tree(shell, ui, &errs));
            egui::CentralPanel::default().show(ui, |ui| page(shell, ui));
        });
    clear_prompt(shell, ctx);
    if apply && errs.is_empty() {
        let c = shell.config_draft.clone();
        shell.run(Command::SetConfig(Box::new(c)));
    }
    if (apply && errs.is_empty()) || cancel || !open {
        shell.show_config = false;
    }
}

/// The validation label on the left; Cancel and OK on the right.
fn footer(ui: &mut Ui, errs: &[(Page, String)]) -> (bool, bool) {
    let mut out = (false, false);
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if errs.is_empty() {
            ui.colored_label(Theme::ACCENT, format!("✔ {}", tr("Valid config")));
        } else {
            let msg = tr("{n} unresolved error(s)").replace("{n}", &errs.len().to_string());
            ui.colored_label(Theme::DANGER, format!("✖ {msg}")).on_hover_text(errs.iter().map(|(_, e)| e.as_str()).collect::<Vec<_>>().join("\n"));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let ok = ui.add_enabled(errs.is_empty(), egui::Button::new(tr("OK")).min_size(egui::vec2(72.0, 0.0)));
            out.0 = ok.on_disabled_hover_text(tr("Fix the errors in the configuration before saving it.")).clicked();
            out.1 = ui.add(egui::Button::new(tr("Cancel")).min_size(egui::vec2(72.0, 0.0))).clicked();
        });
    });
    ui.add_space(4.0);
    out
}

/// The search field and the page tree.
fn tree(shell: &mut Shell, ui: &mut Ui, errs: &[(Page, String)]) {
    ui.add_space(Theme::CFG_INSET);
    ui.add(egui::TextEdit::singleline(&mut shell.config_ui.search).hint_text(tr("Search...")).desired_width(f32::INFINITY));
    ui.add_space(6.0);
    let now = serde_json::to_value(&shell.config_draft).unwrap_or_default();
    let default = serde_json::to_value(CrawlConfig::default()).unwrap_or_default();
    let query = shell.config_ui.search.trim().to_lowercase();
    let matches = |p: Page| query.is_empty() || tr(p.label()).to_lowercase().contains(&query) || p.label().to_lowercase().contains(&query);
    egui::ScrollArea::vertical().id_salt("cfg_tree_scroll").auto_shrink([false, false]).show(ui, |ui| {
        for (top, kids) in TREE {
            let shown: Vec<Page> = kids.iter().copied().filter(|k| matches(*k)).collect();
            if !matches(*top) && shown.is_empty() {
                continue;
            }
            let open = !query.is_empty() || !shell.config_ui.collapsed.contains(top);
            let flags = (modified(*top, &shell.config_draft, &now, &default), errs.iter().any(|(p, _)| p == top || p.parent() == Some(*top)));
            if let Some(toggle) = row(ui, shell, *top, 0.0, (!kids.is_empty()).then_some(open), flags) {
                toggle_group(&mut shell.config_ui.collapsed, toggle);
            }
            if open {
                for k in if query.is_empty() { kids.to_vec() } else { shown } {
                    let flags = (modified(k, &shell.config_draft, &now, &default), errs.iter().any(|(p, _)| *p == k));
                    row(ui, shell, k, 16.0, None, flags);
                }
            }
        }
    });
}

fn toggle_group(collapsed: &mut HashSet<Page>, p: Page) {
    if !collapsed.remove(&p) {
        collapsed.insert(p);
    }
}

/// One tree row: disclosure arrow, label, changed marker and error glyph. Returns the page whose
/// group should open or close.
fn row(ui: &mut Ui, shell: &mut Shell, p: Page, indent: f32, open: Option<bool>, (changed, error): (bool, bool)) -> Option<Page> {
    let mut toggle = None;
    ui.horizontal(|ui| {
        ui.add_space(indent);
        match open {
            Some(o) => {
                if ui.add(egui::Button::new(if o { "▾" } else { "▸" }).frame(false).small()).on_hover_text(tr(if o { "Collapse" } else { "Expand" })).clicked()
                {
                    toggle = Some(p);
                }
            }
            None => ui.add_space(14.0),
        }
        let mut text = egui::RichText::new(tr(p.label()));
        if !p.available() {
            text = text.color(Theme::TEXT_DISABLED);
        }
        let resp = ui.selectable_label(shell.config_ui.page == p, text);
        if resp.clicked() {
            shell.config_ui.page = p;
            shell.config_ui.row = None;
        }
        if error {
            ui.colored_label(Theme::DANGER, "!").on_hover_text(tr("This page has errors."));
        }
        if changed {
            ui.colored_label(Theme::ACCENT, "●").on_hover_text(tr("Changed from the default"));
        }
    });
    toggle
}

/// The page title (with its parent, "Spider › Crawl"), introduction, separator and content.
fn page(shell: &mut Shell, ui: &mut Ui) {
    let p = shell.config_ui.page;
    ui.add_space(Theme::CFG_INSET);
    let title = match p.parent() {
        Some(parent) => format!("{} › {}", tr(parent.label()), tr(p.label())),
        None => tr(p.label()),
    };
    ui.label(egui::RichText::new(title).font(Theme::bold(Theme::FONT_CFG_TITLE)));
    ui.add_space(4.0);
    ui.label(tr(p.intro()));
    ui.add_space(6.0);
    ui.separator();
    let lock = locked(shell) && p != P::Speed && p.available();
    if lock {
        locked_note(shell, ui);
    }
    egui::ScrollArea::both().id_salt(("cfg_page", p)).auto_shrink([false, false]).show(ui, |ui| {
        ui.add_space(Theme::CFG_INSET);
        ui.add_enabled_ui(!lock, |ui| crate::config_pages::content(shell, ui, p));
    });
}

/// The note shown while a crawl is loaded, with the Clear Crawl action.
fn locked_note(shell: &mut Shell, ui: &mut Ui) {
    egui::Frame::new().fill(Theme::INNER_ALT).stroke(egui::Stroke::new(1.0, Theme::BORDER)).inner_margin(8).corner_radius(Theme::RADIUS).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(tr("The configuration can't be changed while a crawl is running or loaded."));
            if ui.button(tr("Clear Crawl")).clicked() {
                shell.config_ui.confirm_clear = true;
            }
        });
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
