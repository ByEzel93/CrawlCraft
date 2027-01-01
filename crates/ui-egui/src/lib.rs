//! CrawlCraft's egui shell. [`Shell`] owns the session and the view state; each panel module
//! draws one part of the window and asks for changes through [`Shell::run`], which dispatches
//! engine commands.

mod about_window;
pub mod accessibility_pane;
pub mod ahrefs;
pub mod ai_panes;
pub mod api_account;
pub mod api_pane;
pub mod app_settings;
mod browser_sign_in;
mod chatgpt_account;
pub mod cloud_window;
pub mod cluster_chart;
pub mod cluster_window;
pub mod code_view;
pub mod column_chooser;
pub mod compare;
mod compare_lower;
pub mod compare_window;
pub mod config_more;
pub mod config_pages;
pub mod config_window;
pub mod crawls;
pub mod crawls_window;
pub mod custom_window;
pub mod dashboard;
pub mod dashboard_model;
pub mod dashboard_widgets;
pub mod debug_window;
pub mod details;
pub mod duplicate_pane;
pub mod force_chart;
pub mod force_window;
pub mod forces;
pub mod google_account;
pub mod google_analytics;
pub mod google_search_console;
pub mod headers_pane;
mod html_tree;
pub mod i18n;
pub mod issue_details;
pub mod issues_pane;
pub mod keyword_mode;
mod library;
mod link_panes;
pub mod list_mode;
pub mod login_panes;
pub mod main_table;
pub mod majestic;
pub mod markdown;
pub mod mcp_server;
pub mod menu;
pub mod metric_tree;
pub mod moz;
pub mod multi_window;
pub mod ngram_pane;
pub mod notify;
pub mod overview;
pub mod page_graph;
pub mod page_icons;
pub mod pages_dialog;
pub mod pagespeed;
mod pagespeed_pane;
pub mod picture;
pub mod picture_pane;
pub mod proofing_panes;
pub mod recent;
pub mod rendered_pane;
pub mod robots_window;
pub mod row_list;
pub mod rule_editor;
pub mod saved_file;
pub mod scheduling;
pub mod segments_pane;
pub mod segments_window;
pub mod semantic_pane;
pub mod serp_mode;
pub mod settings_window;
pub mod show_element;
mod sign_ins;
pub mod site_pane;
pub mod sitemap_window;
pub mod snippet_pane;
pub mod snippets_window;
pub mod source_pane;
pub mod spelling_window;
pub mod status_bar;
pub mod structured_pane;
pub mod table_search;
#[cfg(test)]
mod test_hand;
pub mod theme;
pub mod throttle_panes;
pub mod tick_rows;
mod tool_account;
pub mod toolbar;
pub mod tree_chart;
pub mod tree_window;
mod try_url;
mod type_marks;
pub mod update_window;
pub mod updates;
pub mod url_menu;
pub mod usage;
mod visual_window;
pub mod visualisations;
pub mod widgets;
mod word_cloud;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crawlcraft_core::extraction::Item;
use crawlcraft_core::tabs::matches;
use crawlcraft_core::{Analysis, CrawlConfig, FilterId, Scope, TabId};
use crawlcraft_engine::{Command, CrawlMode, FilterCounts, Session, SpiderState, export_name};

pub use theme::Theme;
use widgets::TableState;

/// The tabs a mode shows.
#[derive(Clone, Copy)]
pub(crate) struct ModeTabs {
    pub main: &'static [TabId],
    pub lower: &'static [DetailTab],
    pub right: &'static [OverviewTab],
}

/// Lower window tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DetailTab {
    UrlDetails,
    Inlinks,
    Outlinks,
    ImageDetails,
    Resources,
    SerpSnippet,
    RenderedPage,
    ChromeConsoleLog,
    ViewSource,
    HttpHeaders,
    Cookies,
    DuplicateDetails,
    StructuredDataDetails,
    PageSpeedDetails,
    AccessibilityDetails,
    SpellingDetails,
    Ngrams,
}

impl DetailTab {
    /// Whether a crawl with these settings fills the tab.
    fn in_use(self, c: &crawlcraft_core::CrawlConfig) -> bool {
        let rendered = c.render.mode == crawlcraft_core::Rendering::JavaScript;
        match self {
            DetailTab::ImageDetails => c.store_images,
            DetailTab::ViewSource if c.pdf.store => true,
            DetailTab::ViewSource | DetailTab::Ngrams => c.extracts(Item::Html) || (rendered && c.extracts(Item::RenderedHtml)),
            DetailTab::HttpHeaders => c.extracts(Item::HttpHeaders),
            DetailTab::Cookies => c.extracts(Item::Cookies),
            DetailTab::DuplicateDetails => c.extracts(Item::Hash) || c.duplicates.near || c.embeddings.finds_similar(),
            DetailTab::AccessibilityDetails => c.extracts(Item::Accessibility),
            DetailTab::RenderedPage => rendered,
            DetailTab::ChromeConsoleLog => rendered && c.render.console_log,
            DetailTab::StructuredDataDetails => c.structured.on(),
            DetailTab::PageSpeedDetails => c.pagespeed.enabled,
            DetailTab::SpellingDetails => c.spelling.on(),
            _ => true,
        }
    }

    pub const ALL: [DetailTab; 17] = [
        DetailTab::UrlDetails,
        DetailTab::Inlinks,
        DetailTab::Outlinks,
        DetailTab::ImageDetails,
        DetailTab::Resources,
        DetailTab::SerpSnippet,
        DetailTab::RenderedPage,
        DetailTab::ChromeConsoleLog,
        DetailTab::ViewSource,
        DetailTab::HttpHeaders,
        DetailTab::Cookies,
        DetailTab::DuplicateDetails,
        DetailTab::StructuredDataDetails,
        DetailTab::PageSpeedDetails,
        DetailTab::AccessibilityDetails,
        DetailTab::SpellingDetails,
        DetailTab::Ngrams,
    ];

    pub fn title(self) -> &'static str {
        match self {
            DetailTab::UrlDetails => "URL Details",
            DetailTab::Inlinks => "Inlinks",
            DetailTab::Outlinks => "Outlinks",
            DetailTab::ImageDetails => "Image Details",
            DetailTab::Resources => "Resources",
            DetailTab::SerpSnippet => "SERP Snippet",
            DetailTab::RenderedPage => "Rendered Page",
            DetailTab::ChromeConsoleLog => "Chrome Console Log",
            DetailTab::ViewSource => "View Source",
            DetailTab::HttpHeaders => "HTTP Headers",
            DetailTab::Cookies => "Cookies",
            DetailTab::DuplicateDetails => "Duplicate Details",
            DetailTab::StructuredDataDetails => "Structured Data Details",
            DetailTab::PageSpeedDetails => "PageSpeed Details",
            DetailTab::AccessibilityDetails => "Accessibility Details",
            DetailTab::SpellingDetails => "Spelling & Grammar Details",
            DetailTab::Ngrams => "N-grams",
        }
    }
}

/// Right-hand panel tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverviewTab {
    Overview,
    Issues,
    SiteStructure,
    Segments,
    ResponseTimes,
    Api,
    Spelling,
    SemanticSearch,
}

impl OverviewTab {
    /// Whether a crawl with these settings fills the tab.
    fn in_use(self, c: &crawlcraft_core::CrawlConfig) -> bool {
        match self {
            OverviewTab::Segments => !c.segments.is_empty(),
            OverviewTab::Spelling => c.spelling.on(),
            OverviewTab::ResponseTimes => c.extracts(Item::ResponseTime),
            OverviewTab::SemanticSearch => c.embeddings.enabled,
            _ => true,
        }
    }

    pub const ALL: [OverviewTab; 8] = [
        OverviewTab::Overview,
        OverviewTab::Issues,
        OverviewTab::SiteStructure,
        OverviewTab::Segments,
        OverviewTab::ResponseTimes,
        OverviewTab::Api,
        OverviewTab::Spelling,
        OverviewTab::SemanticSearch,
    ];

    pub fn title(self) -> &'static str {
        match self {
            OverviewTab::Overview => "Overview",
            OverviewTab::Issues => "Issues",
            OverviewTab::SiteStructure => "Site Structure",
            OverviewTab::Segments => "Segments",
            OverviewTab::ResponseTimes => "Response Times",
            OverviewTab::Api => "API",
            OverviewTab::Spelling => "Spelling & Grammar",
            OverviewTab::SemanticSearch => "Semantic Search",
        }
    }
}

/// What the visible rows depend on: data generation, tab, filter, search text and sort.
type RowKey = (u64, TabId, FilterId, String, Option<(usize, bool)>, Option<crawlcraft_engine::crawl_comparison::Shown>);

/// What a lower tab's lines depend on: tab, view generation, URLs, search and sort.
type DetailRowsKey = (table_search::Place, u64, Vec<String>, String, Option<(usize, bool)>);

/// The rows of the current tab and filter, sorted, cached by data generation.
#[derive(Default)]
struct RowCache {
    key: Option<RowKey>,
    rows: Arc<Vec<usize>>,
}

/// The whole window's state.
pub struct Shell {
    pub session: Session,
    pub url_input: String,
    pub tab: TabId,
    /// Tabs unticked in the strip's tab list: left out of the strip.
    pub hidden_tabs: HashSet<TabId>,
    pub filters: HashMap<TabId, FilterId>,
    pub search: String,
    search_read: table_search::Read,
    pub search_window: Option<table_search::Draft>,
    /// Text in the lower pane's and the right pane's search fields.
    /// The search fields of the lower tables.
    lower_searches: HashMap<table_search::Place, table_search::Lower>,
    pub overview_search: String,
    pub tables: HashMap<TabId, TableState>,
    /// The main table shows its URLs as a tree of sites and folders.
    pub tree_view: bool,
    /// The tree's closed folders (their URL prefixes), and the column widths it keeps per tab.
    pub tree_collapsed: HashSet<String>,
    pub tree_tables: HashMap<TabId, TableState>,
    /// The order, the hidden ones and the widths of the main table's columns.
    pub columns: column_chooser::Columns,
    /// The window that arranges them, when it is open.
    pub arrange: Option<column_chooser::Arrange>,
    /// The focus row's URL: the lower window shows it.
    pub selected_url: Option<String>,
    /// Every selected URL of the main table (the focus row's too when more than one is).
    pub selection: HashSet<String>,
    /// Where a shift selection grows from.
    pub anchor_url: Option<String>,
    pub detail_tab: DetailTab,
    /// The selected rows of the lower table, and what the table showed when they were picked.
    pub detail_selection: widgets::RowSelection,
    detail_context: Option<(DetailTab, Vec<String>, String)>,
    /// The selected pages' addresses in the other crawl, while the lower window shows that one.
    lower_urls: Option<Vec<String>>,
    /// The link tables of the lower window.
    pub links: link_panes::State,
    /// The lines a lower tab shows, kept while nothing they depend on changes.
    detail_rows: Option<(DetailRowsKey, Arc<details::TextRows>)>,
    /// A double-clicked cell shown whole: (column, value).
    pub cell_popup: Option<(String, String)>,
    pub detail_table: TableState,
    pub overview_tab: OverviewTab,
    pub overview_selected: Option<(TabId, FilterId)>,
    pub issue_table: TableState,
    pub issues_view: issues_pane::IssuesView,
    pub message: Option<(String, bool)>,
    pub show_config: bool,
    /// The SERP Snippet tab's choices and edits.
    pub snippet: snippet_pane::State,
    /// The View Source tab's texts and choices.
    pub source: source_pane::State,
    /// The Rendered Page tab's choices and picture.
    pub rendered: rendered_pane::State,
    pub duplicates: duplicate_pane::State,
    pub structured: structured_pane::State,
    pub accessibility: accessibility_pane::State,
    pub shown_element: show_element::State,
    /// What the menus of URLs wait for.
    pub url_menu: url_menu::State,
    pagespeed_details: pagespeed_pane::State,
    pub ngrams: ngram_pane::State,
    pub headers: headers_pane::State,
    /// The Image Details tab's picture.
    pub picture: picture_pane::State,
    pub config_draft: CrawlConfig,
    pub config_ui: config_window::State,
    pub segments_view: segments_pane::SegmentsView,
    pub site_view: site_pane::SiteView,
    pub proofing: proofing_panes::View,
    pub semantic: semantic_pane::State,
    /// Visualisations › Content Cluster Diagram, while open.
    pub clusters: Option<cluster_window::ClusterWindow>,
    pub trees: Vec<tree_window::TreeWindow>,
    /// The word clouds of the Visualisations menu that are open.
    pub clouds: Vec<cloud_window::CloudWindow>,
    /// The force-directed diagrams that are open.
    pub forces: Vec<force_window::ForceWindow>,
    pub settings: settings_window::SettingsState,
    /// The Sitemaps menu's export window, when open.
    pub sitemap: Option<sitemap_window::SitemapWindow>,
    /// The Multi-Export window, when open.
    pub multi: Option<multi_window::MultiWindow>,
    /// The sign-in to Google Sheets, for the windows that need it.
    pub sheets_sign_in: google_account::SignIn,
    pub(crate) remembered: sign_ins::Remembered,
    /// Exports on their way to Google Sheets.
    pub outbox: crawlcraft_engine::google_sheets::Outbox,
    /// File › Scheduling and the windows it opens.
    pub scheduling: scheduling::Scheduling,
    /// The MCP server, while it runs.
    pub mcp: Option<mcp_server::McpServer>,
    /// The e-mail about the crawl that just ended, while it is being sent.
    mailing: Option<std::sync::mpsc::Receiver<Result<(), String>>>,
    pub updates: updates::Updates,
    pub dashboard: dashboard::Board,
    pub show_about: bool,
    pub debug: debug_window::DebugWindow,
    pub usage: usage::Usage,
    /// Spider (follow links from a URL), list (crawl an uploaded list), SERP (titles from a file) or APIs (ask services about a list).
    pub mode: CrawlMode,
    /// Compare mode, which takes the place of the other two while it is on.
    pub compare: compare::Compare,
    /// Keywords mode, with the crawl kept behind it while it is on.
    pub keywords: keyword_mode::KeywordMode,
    /// The Compare settings, when open.
    pub compare_window: Option<compare_window::CompareWindow>,
    /// The last list uploaded in list mode, crawled again by Start.
    pub list_source: Option<list_mode::ListSource>,
    /// The last file opened in SERP mode, read again by Start.
    pub serp_source: Option<std::path::PathBuf>,
    pub list_dialog: Option<list_mode::ListDialog>,
    pub sheet_reading: Option<list_mode::Reading>,
    /// The "Crawl Paused" window was closed for this pause.
    pub hosts_dialog_closed: bool,
    /// The password a site is asking for.
    pub password: Option<login_panes::Form>,
    pub lower_height: f32,
    /// The menus live in the system menu bar (macOS), so the window draws none.
    pub native_menu: bool,
    /// The Settings dialog's saved settings, in use.
    pub app: app_settings::AppSettings,
    /// The crawl library: the crawl shown's id there and the library dialogs.
    pub library: crawls::Library,
    rows: RowCache,
    /// The counts the dashboard's widgets keep between frames.
    dash_cache: dashboard_widgets::Cache,
    /// The main table's lines, kept while the rows and the closed folders are the same.
    lines: main_table::Lines,
    /// The spider state last frame, to notice a crawl ending.
    last_state: SpiderState,
    /// The window title last sent, so it is sent again only when it changes.
    title: String,
}

impl Default for Shell {
    fn default() -> Self {
        let mut session = Session::default();
        session.compare_beside();
        // The default profile (Configuration > Profiles), if one was saved.
        if let Some(c) = config_more::default_profile_path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| CrawlConfig::from_json(&t).ok()) {
            session.set_config(c);
        }
        // The Settings dialog's choices: the accent before anything is drawn, the network and
        // browser in the crawl configuration.
        let (app, problem) = app_settings::AppSettings::load();
        let remembered = sign_ins::Remembered::new(problem.is_none());
        Theme::set_accent(app.accent());
        let mut c = session.config();
        c.system = app.system();
        session.set_config(c);
        let config_draft = session.config();
        Shell {
            session,
            url_input: String::new(),
            tab: TabId::Internal,
            hidden_tabs: HashSet::new(),
            filters: HashMap::new(),
            search: String::new(),
            search_read: table_search::Read::default(),
            search_window: None,
            lower_searches: HashMap::new(),
            overview_search: String::new(),
            tables: HashMap::new(),
            tree_view: false,
            tree_collapsed: HashSet::new(),
            tree_tables: HashMap::new(),
            columns: column_chooser::Columns::load(),
            arrange: None,
            selected_url: None,
            selection: HashSet::new(),
            anchor_url: None,
            detail_selection: widgets::RowSelection::default(),
            detail_context: None,
            lower_urls: None,
            links: Default::default(),
            detail_rows: None,
            cell_popup: None,
            detail_tab: DetailTab::UrlDetails,
            detail_table: TableState::default(),
            overview_tab: OverviewTab::Overview,
            overview_selected: None,
            issue_table: TableState::default(),
            issues_view: issues_pane::IssuesView::default(),
            message: problem.map(|m| (m, true)),
            show_config: false,
            snippet: Default::default(),
            source: Default::default(),
            rendered: Default::default(),
            duplicates: Default::default(),
            structured: Default::default(),
            accessibility: Default::default(),
            shown_element: Default::default(),
            url_menu: Default::default(),
            pagespeed_details: Default::default(),
            ngrams: Default::default(),
            headers: Default::default(),
            picture: Default::default(),
            config_draft,
            config_ui: config_window::State::default(),
            segments_view: Default::default(),
            site_view: Default::default(),
            proofing: Default::default(),
            semantic: Default::default(),
            clusters: None,
            trees: Vec::new(),
            clouds: Vec::new(),
            forces: Vec::new(),
            settings: settings_window::SettingsState::default(),
            sitemap: None,
            multi: None,
            remembered,
            sheets_sign_in: google_account::SignIn::to(crawlcraft_core::config::GoogleService::Sheets),
            outbox: Default::default(),
            scheduling: scheduling::Scheduling::default(),
            mcp: None,
            mailing: None,
            updates: updates::Updates::default(),
            dashboard: dashboard::Board::load(),
            show_about: false,
            debug: debug_window::DebugWindow::default(),
            usage: usage::Usage::default(),
            library: crawls::Library::default(),
            mode: CrawlMode::Spider,
            compare: Default::default(),
            keywords: Default::default(),
            compare_window: None,
            list_source: None,
            serp_source: None,
            list_dialog: None,
            sheet_reading: None,
            hosts_dialog_closed: false,
            password: None,
            lower_height: Theme::LOWER_PANE,
            native_menu: false,
            app,
            rows: RowCache::default(),
            dash_cache: dashboard_widgets::Cache::default(),
            lines: main_table::Lines::default(),
            last_state: SpiderState::Idle,
            title: String::new(),
        }
    }
}

impl Shell {
    /// Dispatches an engine command and keeps its message for the status bar.
    pub fn run(&mut self, cmd: Command) {
        if self.compare.on && !compare::lets(self, &cmd) {
            return;
        }
        if self.keywords.on && !keyword_mode::lets(self, &cmd) {
            return;
        }
        let is_clear = matches!(cmd, Command::Clear) || opens_a_crawl(&cmd);
        let opened = matches!(cmd, Command::OpenCrawl(_) | Command::LibraryOpen { .. });
        let cmd_id = cmd.id();
        let library_id = if let Command::LibraryOpen { id, .. } = &cmd { Some(id.clone()) } else { None };
        // What goes on a recently used list when the command works.
        let remember = match &cmd {
            Command::Start(url) => Some((recent::List::StartUrls, url.clone())),
            Command::SaveCrawl(p) | Command::OpenCrawl(p) => Some((recent::List::SavedCrawls, p.display().to_string())),
            Command::LoadConfig(p) | Command::SaveConfig(p) => Some((recent::List::Profiles, p.display().to_string())),
            _ => None,
        };
        let event = usage::Event::of(&cmd);
        match self.session.dispatch(cmd) {
            Ok(m) => {
                if let Some(e) = event {
                    usage::after_command(self, e);
                }
                self.message = Some((m, false));
                self.send_to_sheets();
                if let Some((list, item)) = remember {
                    // A start URL is remembered as crawled (`kozba.org` as `https://kozba.org/`),
                    // so the same site isn't listed twice.
                    let item = if list == recent::List::StartUrls { self.session.start_url().unwrap_or(item) } else { item };
                    recent::add(list, &item);
                }
                if opened {
                    self.show_as_crawled();
                }
            }
            Err(e) => {
                self.message = Some((e, true));
                self.outbox.discard();
            }
        }
        let ok = !self.message.as_ref().is_some_and(|m| m.1);
        crawls::after_command(self, cmd_id, library_id, ok);
        if is_clear {
            self.forget_picks();
        }
    }

    /// Shows the session's crawl as it was made: its mode, start URL and settings.
    pub(crate) fn show_as_crawled(&mut self) {
        self.mode = self.session.mode();
        self.url_input = self.session.start_url().unwrap_or_default();
        self.config_draft = self.session.config();
        self.leave_unused_tabs();
    }

    /// Another crawl is shown: what was picked in the last one is gone.
    pub(crate) fn forget_picks(&mut self) {
        self.selected_url = None;
        self.selection.clear();
        self.anchor_url = None;
        self.semantic = Default::default();
        self.forget_graphs();
    }

    /// Another crawl is shown: the graphs drawn aren't of it.
    pub(crate) fn forget_graphs(&mut self) {
        if let Some(w) = &mut self.clusters {
            w.forget();
        }
        self.trees.iter_mut().for_each(tree_window::TreeWindow::forget);
        self.clouds.iter_mut().for_each(cloud_window::CloudWindow::forget);
        self.forces.iter_mut().for_each(force_window::ForceWindow::forget);
    }

    /// Start: crawls from the address field, or in list mode the last upload.
    pub fn start(&mut self) {
        match self.mode {
            CrawlMode::Spider => {
                let url = self.url_input.clone();
                self.run(Command::Start(url));
            }
            CrawlMode::List | CrawlMode::Apis => list_mode::restart(self),
            CrawlMode::Serp => serp_mode::restart(self),
        }
    }

    pub fn filter(&self) -> FilterId {
        self.filters.get(&self.tab).copied().unwrap_or(FilterId::All)
    }

    pub fn select(&mut self, tab: TabId, filter: FilterId) {
        self.tab = tab;
        self.filters.insert(tab, filter);
    }

    /// What the window's crawl is doing. In Compare mode nothing crawls, also when a crawl compared was
    /// saved while it was paused.
    pub fn state(&self) -> SpiderState {
        if self.compare.on { SpiderState::Idle } else { self.session.state() }
    }

    pub fn scope(&self) -> Scope {
        self.session.config().scope()
    }

    pub fn analysis(&mut self) -> Arc<Analysis> {
        self.session.analysis()
    }

    pub fn counts(&mut self) -> Arc<FilterCounts> {
        self.session.filter_counts()
    }

    /// How many URLs the main table lists for a filter.
    pub fn shown_count(&mut self, tab: TabId, filter: FilterId) -> usize {
        self.compare.count(tab, filter).unwrap_or_else(|| self.counts().get(tab, filter))
    }

    /// Record indexes shown in the main table now.
    pub fn visible_rows(&mut self) -> Arc<Vec<usize>> {
        let tab = self.tab;
        let filter = self.filter();
        let state = self.tables.get(&tab);
        let sort = state.and_then(|t| t.sort);
        // The columns differ by filter, so the sort is of a heading, not of a place.
        let heading = state.zip(sort).and_then(|(t, (c, _))| t.headings.get(c).cloned());
        let key = (self.session.view_generation(), tab, filter, self.search.clone(), sort, self.compare.shown());
        if self.rows.key.as_ref() == Some(&key) {
            return self.rows.rows.clone();
        }
        let a = self.analysis();
        let th = self.session.config().thresholds;
        let found = self.searched();
        let query = match &*found {
            table_search::Found::Rules(groups) => crawlcraft_core::query::Query::compile(groups, &a).ok(),
            _ => None,
        };
        let wanted = |r: &crawlcraft_core::PageRecord| match &*found {
            table_search::Found::Text(text) => r.address.to_lowercase().contains(text),
            _ => query.as_ref().is_none_or(|q| q.holds(r, &a, &th)),
        };
        let cols = tab.columns_in(filter, &a);
        let moved = self.compare.places(tab, filter);
        let listed = |i: usize, r: &crawlcraft_core::PageRecord| moved.as_ref().map_or_else(|| matches(tab, filter, r, &a, &th), |m| m.contains(&i));
        let rows = self.session.with_data(|d| {
            let mut v: Vec<usize> = d.records.iter().enumerate().filter(|(i, r)| listed(*i, r)).filter(|(_, r)| wanted(r)).map(|(i, _)| i).collect();
            if let Some((_, asc)) = sort
                && let Some(col) = cols.iter().copied().find(|c| heading.as_ref().is_some_and(|h| *h == i18n::tr(&c.header_in(&a))))
            {
                widgets::sort_by_column(&mut v, Some((0, asc)), |&i, _| d.records.get(i).map(|r| col.sort_value(r, &a)).unwrap_or_default());
            }
            v
        });
        // Another tab, filter or search: the selection keeps only the rows still shown.
        let same_view = self.rows.key.as_ref().is_some_and(|k| (k.1, k.2, &k.3, k.5) == (key.1, key.2, &key.3, key.5));
        if !same_view && !self.selection.is_empty() {
            let sel = &self.selection;
            let kept: HashSet<String> = self
                .session
                .with_data(|d| rows.iter().filter_map(|&i| d.records.get(i)).filter(|r| sel.contains(&r.address)).map(|r| r.address.clone()).collect());
            self.selection = kept;
        }
        self.rows = RowCache { key: Some(key), rows: Arc::new(rows) };
        self.rows.rows.clone()
    }

    /// Puts the app settings to use: the accent, and the network and browser for crawls.
    pub fn use_app_settings(&mut self, app: app_settings::AppSettings, ctx: Option<&egui::Context>) {
        let restyle = app.accent() != Theme::accent() || app.theme != self.app.theme;
        Theme::set_accent(app.accent());
        let mut c = self.session.config();
        c.system = app.system();
        self.config_draft.system = c.system.clone();
        self.session.set_config(c);
        if let Some(own) = self.compare.own() {
            let c = CrawlConfig { system: app.system(), ..own.config() };
            own.set_config(c);
        }
        let focus = app.focus_mode && !self.app.focus_mode;
        self.app = app;
        if focus {
            self.leave_unused_tabs();
        }
        if let Some(ctx) = ctx
            && restyle
        {
            self.apply_theme(ctx, true);
        }
    }

    /// Picks the light or dark palette the Settings ask for (following the computer's theme when
    /// they say System) and restyles the window when it changed, or always when `force`.
    pub fn apply_theme(&self, ctx: &egui::Context, force: bool) {
        let dark = self.app.theme.dark(ctx.system_theme());
        if force || dark != Theme::is_dark() {
            Theme::set_dark(dark);
            ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
            Theme::apply(ctx);
        }
    }

    /// Where an export of `report` goes (a folder when `ext` is empty): the Downloads folder, named as Settings › Export File
    /// Name says.
    pub fn table_path(&self, report: &str) -> std::path::PathBuf {
        let format = self.app.table_format();
        if self.app.export_to_sheets { self.outbox.place(&self.export_name(report, format.extension())) } else { self.export_path(report, format.extension()) }
    }

    /// Where an export of several tables goes: a folder.
    pub fn tables_path(&self, report: &str) -> std::path::PathBuf {
        if self.app.export_to_sheets { self.outbox.place(&self.export_name(report, "")) } else { self.export_path(report, "") }
    }

    /// Where an export that isn't a table is written.
    pub fn export_path(&self, report: &str, ext: &str) -> std::path::PathBuf {
        menu::downloads().join(self.export_name(report, ext))
    }

    fn export_name(&self, report: &str, ext: &str) -> String {
        let mut names = self.session.names();
        if let Some(k) = self.session.keywords().filter(|_| self.keywords.on) {
            names = export_name::CrawlNames::of_site(k.property.trim_start_matches("sc-domain:"));
        }
        export_name::file_name(&self.app.export_name, &export_name::NameParts { report, crawl: &names }, ext)
    }

    /// Sends what a command has just written for Google Sheets.
    fn send_to_sheets(&mut self) {
        if !self.app.export_to_sheets {
            return;
        }
        match self.outbox.collect() {
            Ok(names) if names.is_empty() => {}
            Ok(names) => self.message = Some((i18n::tr_args("Sending {0} to Google Sheets…", &[&names.join(", ")]), false)),
            Err(e) => self.message = Some((e, true)),
        }
    }

    fn sheets_tick(&mut self, ctx: &egui::Context) {
        if !self.outbox.is_busy() {
            return;
        }
        match self.outbox.poll(&self.session.config()) {
            Some(Ok(place)) => self.message = Some((i18n::tr_args("Exported to Google Sheets: {0}", &[&place]), false)),
            Some(Err(why)) if why == crawlcraft_engine::google::not_signed_in(crawlcraft_core::config::GoogleService::Sheets) => {
                self.message = Some((i18n::tr("Sign in to Google Sheets first, in Settings › Export Filename."), true));
            }
            Some(Err(why)) => self.message = Some((format!("Google Sheets: {}", i18n::problem(&why)), true)),
            None => {}
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(200));
    }

    /// The selected URLs in table order; the focus row alone when no more are selected.
    pub fn selected_urls(&mut self) -> Vec<String> {
        if let Some(urls) = &self.lower_urls {
            return urls.clone();
        }
        if self.selection.len() <= 1 {
            // A tree folder that wasn't crawled itself isn't a URL to act on.
            let url = self.selected_url.clone().filter(|u| self.session.with_data(|d| d.index.contains_key(u)));
            return url.into_iter().collect();
        }
        let rows = self.visible_rows();
        let sel = &self.selection;
        self.session.with_data(|d| rows.iter().filter_map(|&i| d.records.get(i)).filter(|r| sel.contains(&r.address)).map(|r| r.address.clone()).collect())
    }

    /// Selects one URL, or a folder of the tree view, in the main table.
    pub(crate) fn select_url(&mut self, key: &str) {
        self.selection = [key.to_string()].into();
        self.anchor_url = Some(key.to_string());
        self.selected_url = Some(key.to_string());
    }

    /// The lower tab's lines about these pages, worked out by `make` again only when they change.
    fn detail_rows(
        &mut self,
        urls: &[String],
        make: impl FnOnce(&crawlcraft_engine::session::CrawlData, &crawlcraft_core::AnalysisOptions) -> details::TextRows,
    ) -> Arc<details::TextRows> {
        let place = self.lower_place();
        let key = (place, self.session.view_generation(), urls.to_vec(), self.lower_text(place), self.detail_table.sort);
        if let Some((k, rows)) = &self.detail_rows
            && *k == key
        {
            return rows.clone();
        }
        let analysis = self.analysis();
        let found = self.session.with_data(|d| make(d, &analysis.options));
        let rows = Arc::new(details::arranged(found, &self.lower_searched(place), key.4));
        self.detail_rows = Some((key, rows.clone()));
        rows
    }

    /// The tabs of a mode that doesn't crawl; nothing for one that may fill them all.
    fn mode_tabs(&self) -> Option<ModeTabs> {
        match self.mode {
            _ if self.compare.on => None,
            CrawlMode::Spider | CrawlMode::List => None,
            CrawlMode::Serp => Some(serp_mode::TABS),
            CrawlMode::Apis => Some(ModeTabs {
                main: &[TabId::Internal, TabId::SearchConsole, TabId::LinkMetrics, TabId::PageSpeed],
                lower: &[DetailTab::UrlDetails, DetailTab::PageSpeedDetails],
                right: &[OverviewTab::Overview, OverviewTab::Api],
            }),
        }
    }

    /// The main tabs there are: a crawl's, and in Compare mode what changed. In the modes
    /// without a crawl only those they fill.
    pub(crate) fn tabs(&self) -> impl Iterator<Item = TabId> + use<> {
        let own = self.mode_tabs().map(|t| t.main);
        TabId::ALL.into_iter().filter(move |t| own.is_none_or(|own| own.contains(t))).chain(self.compare.on.then_some(TabId::ChangeDetection))
    }

    /// The main tabs to show: the ticked ones, in focus mode only those the configuration fills. The
    /// open tab is always among them, however it was opened.
    pub(crate) fn main_tabs(&self) -> Vec<TabId> {
        if self.mode_tabs().is_some() {
            return self.tabs().collect();
        }
        let c = self.session.config();
        self.tabs().filter(|t| *t == self.tab || !self.hidden_tabs.contains(t) && (!self.app.focus_mode || t.in_use(&c))).collect()
    }

    /// The lower tabs to show.
    pub(crate) fn detail_tabs(&self) -> Vec<DetailTab> {
        if let Some(own) = self.mode_tabs() {
            return own.lower.to_vec();
        }
        let c = self.session.config();
        DetailTab::ALL.into_iter().filter(|t| *t == self.detail_tab || !self.app.focus_mode || t.in_use(&c)).collect()
    }

    /// The right side's tabs to show.
    pub(crate) fn overview_tabs(&self) -> Vec<OverviewTab> {
        if let Some(own) = self.mode_tabs() {
            return own.right.to_vec();
        }
        let c = self.session.config();
        OverviewTab::ALL.into_iter().filter(|t| *t == self.overview_tab || !self.app.focus_mode || t.in_use(&c)).collect()
    }

    /// Switches focus mode and remembers it. An open tab it hides gives way to the first one.
    pub(crate) fn set_focus_mode(&mut self, on: bool) {
        self.app.focus_mode = on;
        if let Err(e) = self.app.save() {
            self.message = Some((format!("{} {e}", i18n::tr("The settings couldn't be saved:")), true));
        }
        self.leave_unused_tabs();
    }

    /// Opens the first tab in the place of one that focus mode or the window's mode hides.
    pub(crate) fn leave_unused_tabs(&mut self) {
        fn stay<T: Copy + PartialEq>(open: &mut T, own: &[T]) {
            if let Some(first) = own.first().filter(|_| !own.contains(open)) {
                *open = *first;
            }
        }
        if let Some(own) = self.mode_tabs() {
            stay(&mut self.tab, own.main);
            stay(&mut self.detail_tab, own.lower);
            stay(&mut self.overview_tab, own.right);
            return;
        }
        if !self.app.focus_mode {
            return;
        }
        let c = self.session.config();
        if !self.tab.in_use(&c) {
            self.tab = TabId::Internal;
        }
        if !self.detail_tab.in_use(&c) {
            self.detail_tab = DetailTab::UrlDetails;
        }
        if !self.overview_tab.in_use(&c) {
            self.overview_tab = OverviewTab::Overview;
        }
    }

    /// The lower table that is open, or the first when a tab has two.
    pub(crate) fn lower_place(&self) -> table_search::Place {
        let tab = self.detail_tab;
        if link_panes::by_anchor(self, tab) {
            table_search::Place::Anchors(tab)
        } else if tab == DetailTab::DuplicateDetails && self.duplicates.similar {
            table_search::Place::Similar
        } else {
            table_search::Place::Tab(tab)
        }
    }

    /// Forgets the lower table's selection when it shows something else.
    pub fn detail_context(&mut self, (tab, urls): (DetailTab, Vec<String>)) {
        let context = (tab, urls, self.lower_text(self.lower_place()));
        if self.detail_context.as_ref() != Some(&context) {
            // Another tab has other columns.
            if self.detail_context.as_ref().is_some_and(|c| c.0 != tab) {
                self.detail_table.sort = None;
            }
            self.detail_selection.clear();
            self.detail_context = Some(context);
        }
    }

    /// Draws the whole window.
    pub fn ui(&mut self, ui: &mut egui::Ui) {
        // The computer may switch between light and dark while the app runs.
        if self.app.theme == app_settings::ThemeChoice::System {
            self.apply_theme(ui.ctx(), false);
        }
        compare::tick(self, ui.ctx());
        keyword_mode::tick(self, ui.ctx());
        self.sheets_tick(ui.ctx());
        sign_ins::tick(self, ui.ctx());
        scheduling::start_waiting(self);
        list_mode::tick(self, ui.ctx());
        let state = self.state();
        // A crawl that ends clears the last command's message: the progress box says it all,
        // as in the original.
        let ended = state == SpiderState::Idle && self.last_state != SpiderState::Idle;
        if ended && !self.message.as_ref().is_some_and(|m| m.1) {
            self.message = None;
        }
        // Someone working in another window hears that the crawl is over.
        if ended && self.app.notify_on_finish && !ui.ctx().input(|i| i.focused) {
            let p = self.session.progress();
            let start = self.session.start_url().unwrap_or_default();
            let site = url::Url::parse(&start).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or(start);
            let (title, body) = notify::crawl_ended_text(&site, p.completed, p.remaining() == 0);
            notify::send(title, body, |_| {});
        }
        if ended && self.app.email.on_finish && self.app.email.method == crawlcraft_engine::mail::Method::Smtp {
            let mail = crawlcraft_engine::mail::Summary::of(&mut self.session).mail(i18n::tr);
            let (settings, password) = (self.app.email.clone(), self.app.smtp_password.clone());
            let (tx, rx) = std::sync::mpsc::channel();
            let ctx = ui.ctx().clone();
            std::thread::spawn(move || {
                let _ = tx.send(settings.send(&password, &settings.to, &mail));
                ctx.request_repaint();
            });
            self.mailing = Some(rx);
        }
        if let Some(rx) = &self.mailing {
            match rx.try_recv() {
                Ok(sent) => {
                    if let Err(e) = sent {
                        self.message = Some((format!("{} {}", i18n::tr("The e-mail about the crawl wasn't sent:"), i18n::tr(&e)), true));
                    }
                    self.mailing = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => ui.ctx().request_repaint_after(std::time::Duration::from_millis(500)),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.mailing = None,
            }
        }
        if ended {
            usage::crawl_ended(self);
        }
        usage::tab_shown(self);
        self.last_state = state;
        let title = window_title(self.session.start_url().as_deref());
        if title != self.title {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
        if state == SpiderState::Active || self.session.language_progress().is_some() || self.session.is_comparing() {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
        }
        if !self.native_menu {
            egui::Panel::top("menu")
                .exact_size(Theme::MENU_HEIGHT)
                .frame(egui::Frame::new().fill(Theme::c().inner).inner_margin(egui::Margin::symmetric(4, 0)))
                .show(ui, |ui| menu::show(self, ui));
        }
        egui::Panel::top("toolbar").exact_size(Theme::TOOLBAR_HEIGHT).frame(egui::Frame::new().fill(Theme::c().toolbar)).show(ui, |ui| toolbar::show(self, ui));
        egui::Panel::bottom("status")
            .exact_size(Theme::STATUS_HEIGHT)
            .frame(egui::Frame::new().fill(Theme::c().status_bar))
            .show(ui, |ui| status_bar::show(self, ui));
        // The Dashboard has the window to itself: the right pane and the lower pane step aside
        // (keeping their sizes) while it is shown.
        let keywords = self.keywords.on;
        let dashboard = self.tab == TabId::Dashboard;
        if keywords {
            egui::Panel::bottom("keyword_pages")
                .default_size(Theme::LOWER_PANE * 0.7)
                .show_separator_line(false)
                .size_range(120.0..=600.0)
                .frame(egui::Frame::new().fill(Theme::c().background))
                .show(ui, |ui| keyword_mode::pages(self, ui));
        }
        // The 7 pt gap left of the right pane is the splitter (DESIGN.md).
        if !dashboard && !keywords {
            // The table keeps some room in a narrow window.
            let most = (ui.available_width() - 460.0).clamp(260.0, 900.0);
            egui::Panel::right("overview")
                .default_size(Theme::RIGHT_PANE + Theme::SPLITTER)
                .size_range(260.0..=most)
                .show_separator_line(false)
                .frame(egui::Frame::new().fill(Theme::c().background).inner_margin(egui::Margin { left: Theme::SPLITTER as i8, ..Default::default() }))
                .show(ui, |ui| overview::show(self, ui));
            egui::Panel::bottom("details")
                .default_size(self.lower_height)
                .show_separator_line(false)
                .size_range(120.0..=600.0)
                .frame(egui::Frame::new().fill(Theme::c().background))
                .show(ui, |ui| details::show(self, ui));
        }
        egui::CentralPanel::no_frame().show(ui, |ui| if keywords { keyword_mode::show(self, ui) } else { main_table::show(self, ui) });
        config_window::show(self, ui.ctx());
        settings_window::show(self, ui.ctx());
        sitemap_window::show(self, ui.ctx());
        compare_window::show(self, ui.ctx());
        multi_window::show(self, ui.ctx());
        scheduling::show(self, ui.ctx());
        cluster_window::show(self, ui.ctx());
        tree_window::show(self, ui.ctx());
        cloud_window::show(self, ui.ctx());
        force_window::show(self, ui.ctx());
        column_chooser::show(self, ui.ctx());
        table_search::show(self, ui.ctx());
        update_window::show(self, ui.ctx());
        about_window::show(self, ui.ctx());
        debug_window::show(self, ui.ctx());
        usage::show(self, ui.ctx());
        mcp_server::tick(self, ui.ctx());
        crawls::tick(self, ui.ctx());
        list_mode::dialog(self, ui.ctx());
        throttle_panes::dialog(self, ui.ctx());
        login_panes::ask_password(self, ui.ctx());
        cell_popup(self, ui.ctx());
        structured_pane::window(self, ui.ctx());
        show_element::arrive(self, ui.ctx());
        url_menu::tick(self, ui.ctx());
    }
}

/// The value of a double-clicked cell in a small window, whole and selectable.
fn cell_popup(shell: &mut Shell, ctx: &egui::Context) {
    let Some((title, value)) = shell.cell_popup.as_ref() else { return };
    let mut open = true;
    let mut text = value.as_str();
    crate::widgets::dialog(title.as_str(), ctx).resizable(true).default_width(420.0).open(&mut open).show(ctx, |ui| {
        ui.add(egui::TextEdit::multiline(&mut text).desired_width(f32::INFINITY).desired_rows(3));
    });
    if !open || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        shell.cell_popup = None;
    }
}

/// Whether a command puts another crawl in the window.
pub(crate) fn opens_a_crawl(cmd: &Command) -> bool {
    matches!(
        cmd,
        Command::Start(_)
            | Command::StartList(_)
            | Command::StartSitemapList(_)
            | Command::OpenSerp(_)
            | Command::AskApis(_)
            | Command::AskApisSitemap(_)
            | Command::OpenCrawl(_)
            | Command::LibraryOpen { .. }
    )
}

/// "<crawl name> - CrawlCraft <version>", the crawl named after its start address with every
/// run of characters other than letters and digits made one "-" ("https-example-com-").
pub fn window_title(start: Option<&str>) -> String {
    let app = format!("CrawlCraft {}", env!("CARGO_PKG_VERSION"));
    let Some(url) = start.filter(|u| !u.is_empty()) else { return app };
    format!("{} - {app}", export_name::crawl_name(url))
}
