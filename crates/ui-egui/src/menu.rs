//! The menus. [`model`] describes every menu once; the in-window menu bar ([`show`]) and the
//! macOS menu bar (in the desktop app) both draw it and run the chosen [`MenuAction`] through
//! [`apply`]. Items this version doesn't have yet are listed disabled.

use std::hash::{Hash, Hasher};

use egui::Ui;

use crate::Shell;
use crate::config_window::Page;
use crate::force_window::Kind;
use crate::i18n::{tr, tr_args};
use crate::recent::{self, List};
use crate::settings_window::SettingsPage;
use crate::theme::Theme;
use crawlcraft_core::changes::When;
use crawlcraft_core::{FilterId, TabId};
use crawlcraft_engine::bulk::{self, Bulk};
use crawlcraft_engine::graphs::Layout;
use crawlcraft_engine::multi;
use crawlcraft_engine::ngrams::Text;
use crawlcraft_engine::reports::Report;
use crawlcraft_engine::{Command, CrawlMode, Session, SpiderState};

/// Something a menu item does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuAction {
    /// File > New: start over with an empty crawl.
    New,
    NewWindow,
    Exit,
    ResetColumns,
    ResetTabs,
    /// View > Focus Mode (ticked when on).
    FocusMode,
    /// Spider or list mode (SERP and APIs aren't there yet).
    Mode(CrawlMode),
    /// Mode › Compare.
    Compare,
    /// Mode › Keywords.
    Keywords,
    /// Opens the configuration dialog at a page.
    Config(Page),
    /// Configuration > Crawl Config: the dialog at the page last shown.
    CrawlConfig,
    /// Opens the Settings dialog at a page.
    /// Settings, at a page or (`None`) at the page shown last.
    Settings(Option<SettingsPage>),
    ProfileLoad,
    ProfileSaveAs,
    ProfileSetDefault,
    ProfileClearDefault,
    /// An item of the Bulk Export or Reports menu: of the crawl shown, or of one of the two compared.
    Write(Output, Option<When>),
    /// Opens the Multi-Export window.
    MultiExport,
    /// Reports › Crawl Overview Comparison, for two compared crawls.
    CompareOverview,
    /// Reports › Issues Comparison.
    CompareIssues,
    XmlSitemap,
    ImagesSitemap,
    /// Visualisations › Content Cluster Diagram.
    ContentClusters,
    /// Visualisations › Crawl Tree Graph and Directory Tree Graph.
    Tree(Layout),
    /// Visualisations › the force-directed diagrams.
    Force(Kind),
    /// Visualisations › Inlink Anchor Text Word Cloud and Body Text Word Cloud.
    Cloud(Text),
    /// Crawl Analysis › Start.
    Analyse,
    RequestApiData,
    About,
    /// Help > Check for Updates.
    CheckUpdates,
    /// Help > Auto Check for Updates (ticked when on).
    AutoUpdates,
    /// Help > Usage Stats: counts kept on this computer.
    UsageStats,
    /// Help > Debug...: details for a problem report.
    Debug,
    /// Help > User Guide, FAQ, Support, Feedback: a page of the project on GitHub.
    Link(HelpLink),
    /// File > Import...: opens a saved crawl.
    Import,
    /// File > Export...: saves the crawl to a file.
    Export,
    /// An entry of a recently used list, by its place in the list.
    Recent(List, usize),
    /// File › Crawls...: the crawl library.
    Crawls,
    /// File › Scheduling: the scheduled crawls.
    Scheduling,
    McpStart,
    McpStop,
    /// File › Open Recent: a library crawl, by its place in the list.
    LibraryRecent(usize),
    /// File › Close: saves (with library storage) and clears the crawl.
    Close,
    /// File › Rename...: renames the crawl shown in the library.
    Rename,
    /// File › Delete: deletes the crawl shown from the library.
    Delete,
}

/// Something a crawl's menus write to files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Output {
    /// Bulk Export › Tabs: every row of a tab.
    Tab(TabId),
    /// Any other item of the Bulk Export menu.
    Bulk(Bulk),
    CrawlOverview,
    IssuesOverview,
    /// A report of the Reports menu, written to a table.
    Report(Report),
}

impl Output {
    fn all() -> Vec<Output> {
        let mut v = vec![Output::CrawlOverview, Output::IssuesOverview];
        v.extend(TabId::ALL.into_iter().filter(|t| t.supported()).map(Output::Tab));
        v.extend(Report::ALL.map(Output::Report));
        v
    }

    fn id(self) -> String {
        match self {
            Output::Tab(t) => format!("export.tab.{}", t.id()),
            Output::Bulk(b) => format!("{BULK}{}", b.id()),
            Output::CrawlOverview => "reports.crawl_overview".into(),
            Output::IssuesOverview => "reports.issues_overview".into(),
            Output::Report(r) => format!("reports.{}", r.id()),
        }
    }

    fn from_id(id: &str) -> Option<Output> {
        // Those of custom searches and extractors aren't in the list: how many there are changes.
        let bulk = || id.strip_prefix(BULK).and_then(Bulk::from_id).map(Output::Bulk);
        Output::all().into_iter().find(|o| o.id() == id).or_else(bulk)
    }

    /// Writes it for the crawl in the window; `of` goes behind the file's name.
    fn write(self, shell: &mut Shell, of: &str) {
        let path = |name: &str| shell.table_path(&format!("{name}{of}"));
        let command = match self {
            Output::Tab(tab) => Command::ExportCsv { tab, filter: FilterId::All, path: path(&format!("{}_all", tab.id())) },
            Output::Bulk(b) => {
                let name = b.id().replace('.', "_");
                let path = match (b.is_folder(), b.is_files()) {
                    (_, true) => shell.export_path(&format!("{name}{of}"), ""),
                    (true, _) => shell.tables_path(&format!("{name}{of}")),
                    _ => path(&name),
                };
                Command::ExportBulk(b, path, shell.app.table_format())
            }
            Output::CrawlOverview => Command::ExportOverview(path("crawl_overview")),
            Output::IssuesOverview => Command::ExportIssues(path("issues_overview")),
            Output::Report(r) => Command::ExportReport(r, path(r.id())),
        };
        shell.run(command);
    }
}

/// What the ids of one crawl's items begin with, of two that are compared.
fn of_crawl(when: When) -> &'static str {
    match when {
        When::Current => "current.",
        When::Previous => "previous.",
    }
}

/// The project pages the Help menu opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HelpLink {
    UserGuide,
    Faq,
    Support,
    Feedback,
}

impl HelpLink {
    pub const ALL: [HelpLink; 4] = [HelpLink::UserGuide, HelpLink::Faq, HelpLink::Support, HelpLink::Feedback];

    pub fn url(self) -> &'static str {
        match self {
            HelpLink::UserGuide => "https://github.com/ByEzel93/CrawlCraft#readme",
            HelpLink::Faq => "https://github.com/ByEzel93/CrawlCraft/blob/main/docs/faq.md",
            HelpLink::Support => "https://github.com/ByEzel93/CrawlCraft/issues",
            HelpLink::Feedback => "https://github.com/ByEzel93/CrawlCraft/issues/new/choose",
        }
    }

    fn id(self) -> &'static str {
        match self {
            HelpLink::UserGuide => "user_guide",
            HelpLink::Faq => "faq",
            HelpLink::Support => "support",
            HelpLink::Feedback => "feedback",
        }
    }
}

impl MenuAction {
    /// Every action, for turning an id back into an action.
    pub fn all() -> Vec<MenuAction> {
        use MenuAction as A;
        let mut v = vec![
            A::New,
            A::NewWindow,
            A::CrawlConfig,
            A::Exit,
            A::ResetColumns,
            A::ResetTabs,
            A::FocusMode,
            A::ProfileLoad,
            A::ProfileSaveAs,
            A::ProfileSetDefault,
            A::ProfileClearDefault,
            A::MultiExport,
            A::CompareOverview,
            A::CompareIssues,
            A::XmlSitemap,
            A::ImagesSitemap,
            A::ContentClusters,
            A::Tree(Layout::Crawl),
            A::Tree(Layout::Directory),
            A::Cloud(Text::Anchors),
            A::Cloud(Text::Body),
            A::Force(Kind::ALL[0]),
            A::Force(Kind::ALL[1]),
            A::Force(Kind::ALL[2]),
            A::Force(Kind::ALL[3]),
            A::Analyse,
            A::RequestApiData,
            A::About,
            A::CheckUpdates,
            A::AutoUpdates,
            A::Debug,
            A::UsageStats,
        ];
        v.extend(Page::all().into_iter().map(A::Config));
        v.extend(CrawlMode::ALL.map(A::Mode));
        v.extend([A::Compare, A::Keywords]);
        v.push(A::Settings(None));
        v.extend(SettingsPage::ALL.map(|p| A::Settings(Some(p))));
        v.extend(HelpLink::ALL.map(A::Link));
        v.extend(Output::all().into_iter().map(|o| A::Write(o, None)));
        v.extend([A::Import, A::Export, A::Crawls, A::Scheduling, A::McpStart, A::McpStop, A::Close, A::Rename, A::Delete]);
        v.extend((0..crate::crawls::RECENT).map(A::LibraryRecent));
        for list in [List::SavedCrawls, List::StartUrls, List::Profiles] {
            v.extend((0..recent::MAX).map(|i| A::Recent(list, i)));
        }
        v
    }

    /// A stable id (`file.exit`, `config.page.crawl`, `export.tab.page_titles`).
    pub fn id(self) -> String {
        use MenuAction as A;
        match self {
            A::New => "file.new".into(),
            A::NewWindow => "file.new_window".into(),
            A::CrawlConfig => "config.window".into(),
            A::Settings(Some(p)) => format!("settings.{}", p.id()),
            A::Settings(None) => "settings.open".into(),
            A::Exit => "file.exit".into(),
            A::ResetColumns => "view.reset_columns".into(),
            A::ResetTabs => "view.reset_tabs".into(),
            A::FocusMode => "view.focus_mode".into(),
            A::Mode(m) => format!("mode.{}", m.label().to_ascii_lowercase()),
            A::Compare => "mode.compare".into(),
            A::Keywords => "mode.keywords".into(),
            A::Config(p) => format!("config.page.{}", p.id()),
            A::ProfileLoad => "config.profiles.load".into(),
            A::ProfileSaveAs => "config.profiles.save_as".into(),
            A::ProfileSetDefault => "config.profiles.set_default".into(),
            A::ProfileClearDefault => "config.profiles.clear_default".into(),
            A::Write(o, of) => format!("{}{}", of.map_or("", of_crawl), o.id()),
            A::MultiExport => "export.multi".into(),
            A::CompareOverview => "reports.comparison_overview".into(),
            A::CompareIssues => "reports.comparison_issues".into(),
            A::XmlSitemap => "sitemaps.xml".into(),
            A::ImagesSitemap => "sitemaps.images".into(),
            A::ContentClusters => "visualisations.content_clusters".into(),
            A::Tree(l) => format!("visualisations.{}", crate::tree_window::id(l)),
            A::Force(k) => format!("visualisations.{}", k.id()),
            A::Cloud(t) => format!("visualisations.{}", crate::cloud_window::id(t)),
            A::Analyse => "analysis.start".into(),
            A::RequestApiData => "api.request".into(),
            A::About => "help.about".into(),
            A::Debug => "help.debug".into(),
            A::UsageStats => "help.usage_stats".into(),
            A::CheckUpdates => "help.check_updates".into(),
            A::AutoUpdates => "help.auto_check_updates".into(),
            A::Link(l) => format!("help.{}", l.id()),
            A::Import => "file.import".into(),
            A::Crawls => "file.crawls".into(),
            A::Scheduling => "file.scheduling".into(),
            A::McpStart => "mcp.start".into(),
            A::McpStop => "mcp.stop".into(),
            A::LibraryRecent(i) => format!("file.open_recent.{i}"),
            A::Close => "file.close".into(),
            A::Rename => "file.rename".into(),
            A::Delete => "file.delete".into(),
            A::Export => "file.export".into(),
            A::Recent(List::SavedCrawls, i) => format!("file.import_recent.{i}"),
            A::Recent(List::StartUrls, i) => format!("file.crawl_recent.{i}"),
            A::Recent(List::Profiles, i) => format!("config.profiles.load_recent.{i}"),
        }
    }

    pub fn from_id(id: &str) -> Option<MenuAction> {
        let write = || {
            let of = When::BOTH.into_iter().find_map(|w| Some((id.strip_prefix(of_crawl(w))?, Some(w))));
            let (id, of) = of.unwrap_or((id, None));
            Output::from_id(id).map(|o| MenuAction::Write(o, of))
        };
        MenuAction::all().into_iter().find(|a| a.id() == id).or_else(write)
    }
}

/// What the id of a Bulk Export item begins with.
const BULK: &str = "export.bulk.";

/// One menu entry.
pub enum Entry {
    /// Label, action and keyboard shortcut (as the system menu reads it, "CmdOrCtrl+O").
    Action(String, MenuAction, Option<&'static str>),
    /// An action shown with a tick when it's on.
    Check(String, MenuAction),
    /// Not available in this version yet.
    Disabled(String, Option<&'static str>),
    Separator,
    Sub(String, Vec<Entry>),
}

fn act(label: &str, a: MenuAction) -> Entry {
    Entry::Action(tr(label), a, None)
}

fn off(label: &str) -> Entry {
    Entry::Disabled(tr(label), None)
}

fn sub(label: &str, entries: Vec<Entry>) -> Entry {
    Entry::Sub(tr(label), entries)
}

/// A submenu of a recently used list, each entry shown as it is (a path or URL); disabled when
/// the list is empty.
fn recent_sub(label: &str, list: List) -> Entry {
    let items = recent::items(list);
    recent_menu(label, items.into_iter().enumerate().map(|(i, item)| Entry::Action(item, MenuAction::Recent(list, i), None)).collect())
}

/// File › Open Recent: the newest crawls of the library; disabled when it is empty.
fn library_recent() -> Entry {
    let items = crate::crawls::recent();
    recent_menu("Open Recent", items.into_iter().enumerate().map(|(i, (_, label))| Entry::Action(label, MenuAction::LibraryRecent(i), None)).collect())
}

/// A submenu of `entries`, or a disabled entry when there are none.
fn recent_menu(label: &str, entries: Vec<Entry>) -> Entry {
    if entries.is_empty() {
        return off(label);
    }
    sub(label, entries)
}

/// What the menus show changes with the language, the recently used lists and the crawl library;
/// the system menu bar is rebuilt when this does.
pub fn generation(shell: &Shell) -> u64 {
    let mut custom = std::hash::DefaultHasher::new();
    // Two compared crawls have menus of their own.
    match crate::compare::crawls(shell) {
        Some(crawls) => crawls.map(Session::custom_names).hash(&mut custom),
        None => shell.session.custom_names().hash(&mut custom),
    }
    custom.finish().wrapping_add(crate::i18n::generation()).wrapping_add(recent::generation()).wrapping_add(crate::crawls::generation())
}

/// A configuration page item: opens the dialog there, or is disabled when the page isn't built.
fn page(p: Page) -> Entry {
    act(p.label(), MenuAction::Config(p))
}

fn page_sub(p: Page) -> Entry {
    sub(p.label(), p.children().iter().map(|k| page(*k)).collect())
}

/// File > Settings (and, on macOS, the application menu's Settings): the Settings dialog's pages.
pub fn settings_menu() -> Vec<Entry> {
    let mut v = vec![Entry::Action(tr("Settings"), MenuAction::Settings(None), Some("CmdOrCtrl+Comma")), Entry::Separator];
    v.extend(SettingsPage::ALL.into_iter().map(|p| act(p.label(), MenuAction::Settings(Some(p)))));
    v
}

/// File, as the original shows it with database storage (its default). On macOS, Settings and
/// Quit live in the application menu instead.
fn file_menu() -> Vec<Entry> {
    let mut v = vec![
        Entry::Action(tr("New"), MenuAction::New, Some("CmdOrCtrl+N")),
        Entry::Action(tr("New Window"), MenuAction::NewWindow, Some("CmdOrCtrl+Shift+N")),
        Entry::Action(tr("Crawls..."), MenuAction::Crawls, Some("CmdOrCtrl+O")),
        library_recent(),
        Entry::Separator,
        Entry::Action(tr("Close"), MenuAction::Close, Some("CmdOrCtrl+W")),
        act("Rename...", MenuAction::Rename),
        act("Delete", MenuAction::Delete),
        Entry::Separator,
        act("Import...", MenuAction::Import),
        recent_sub("Import Recent", List::SavedCrawls),
        act("Export...", MenuAction::Export),
        Entry::Separator,
        recent_sub("Crawl Recent", List::StartUrls),
        Entry::Separator,
        Entry::Action(tr("Scheduling"), MenuAction::Scheduling, Some("CmdOrCtrl+T")),
    ];
    if !cfg!(target_os = "macos") {
        v.extend([
            Entry::Separator,
            Entry::Sub(tr("Settings"), settings_menu()),
            Entry::Separator,
            Entry::Action(tr("Exit"), MenuAction::Exit, Some("Alt+F4")),
        ]);
    }
    v
}

fn config_menu() -> Vec<Entry> {
    use Page as P;
    vec![
        Entry::Action(tr("Crawl Config"), MenuAction::CrawlConfig, Some("CmdOrCtrl+Semicolon")),
        Entry::Separator,
        page_sub(P::Spider),
        page_sub(P::Content),
        page_sub(P::Robots),
        page(P::UrlRewriting),
        page(P::Cdns),
        page(P::Include),
        page_sub(P::Exclude),
        page(P::Speed),
        page(P::UserAgent),
        page(P::HttpHeader),
        page_sub(P::Custom),
        sub(
            "API Access",
            vec![
                page(P::AnalyticsApi),
                page(P::SearchConsoleApi),
                page(P::PageSpeedApi),
                page(P::MajesticApi),
                page(P::AhrefsApi),
                page(P::MozApi),
                page(P::Ai),
                Entry::Separator,
                act("Request API Data", MenuAction::RequestApiData),
            ],
        ),
        page_sub(P::Authentication),
        page(P::Segments),
        page(P::CrawlAnalysis),
        Entry::Separator,
        sub(
            "Profiles",
            vec![
                act("Load...", MenuAction::ProfileLoad),
                recent_sub("Load Recent", List::Profiles),
                act("Save As...", MenuAction::ProfileSaveAs),
                Entry::Separator,
                act("Save Current Configuration as Default", MenuAction::ProfileSetDefault),
                act("Clear Default Configuration", MenuAction::ProfileClearDefault),
            ],
        ),
    ]
}

fn reports_menu(of: Option<When>) -> Vec<Entry> {
    use Report as R;
    // An entry that writes a report to a file.
    let report = |r: Report| act(r.title(), MenuAction::Write(Output::Report(r), of));
    let group = |label: &str, reports: &[Report]| sub(label, reports.iter().map(|r| report(*r)).collect());
    vec![
        act("Crawl Overview", MenuAction::Write(Output::CrawlOverview, of)),
        sub("Issues Overview", vec![act("Found in Crawl", MenuAction::Write(Output::IssuesOverview, of)), report(R::AllIssues)]),
        report(R::Segments),
        group("Redirects", &[R::AllRedirects, R::RedirectChains, R::RedirectCanonicalChains, R::RedirectsToError]),
        group("Canonicals", &[R::CanonicalChains, R::NonIndexableCanonicals]),
        group("Pagination", &[R::Non200Pagination, R::UnlinkedPagination]),
        group(
            "Hreflang",
            &[
                R::AllHreflang,
                R::Non200Hreflang,
                R::UnlinkedHreflang,
                R::MissingReturnLinks,
                R::InconsistentReturnLinks,
                R::NonCanonicalReturnLinks,
                R::NoindexReturnLinks,
            ],
        ),
        group("Social", &[R::Non200OgImages, R::Non200XImages]),
        report(R::InsecureContent),
        report(R::SerpSummary),
        report(R::OrphanPages),
        sub(
            "Structured Data",
            vec![
                report(R::StructuredErrorsSummary),
                report(R::StructuredErrors),
                report(R::StructuredItems),
                report(R::StructuredParseErrors),
                report(R::RichResultsSummary),
                report(R::RichResults),
            ],
        ),
        group("Javascript", &[R::ConsoleLogSummary]),
        sub("PageSpeed", {
            let mut v: Vec<Entry> = [R::PageSpeedOpportunities, R::CssCoverage, R::JavaScriptCoverage].map(report).into();
            v.push(Entry::Separator);
            v.extend(crawlcraft_core::pagespeed::Audit::ALL.map(|a| report(R::PageSpeed(a))));
            v.extend([Entry::Separator, report(R::PageSpeedErrors)]);
            v
        }),
        group("Mobile", &[R::TargetSize]),
        group("Accessibility", &[R::AccessibilitySummary]),
        group("HTTP Headers", &[R::HttpHeaderSummary]),
        group("Cookies", &[R::CookieSummary]),
    ]
}

fn help_menu() -> Vec<Entry> {
    vec![
        act("User Guide", MenuAction::Link(HelpLink::UserGuide)),
        act("FAQ", MenuAction::Link(HelpLink::Faq)),
        act("Support", MenuAction::Link(HelpLink::Support)),
        act("Feedback", MenuAction::Link(HelpLink::Feedback)),
        Entry::Separator,
        act("Check for Updates", MenuAction::CheckUpdates),
        Entry::Check(tr("Auto Check for Updates"), MenuAction::AutoUpdates),
        act("Usage Stats", MenuAction::UsageStats),
        Entry::Separator,
        act("Debug...", MenuAction::Debug),
        Entry::Separator,
        act("About", MenuAction::About),
    ]
}

/// The Bulk Export menu: every row of a tab, then the engine's exports and those still to come. For
/// two compared crawls it has one of these for each.
fn export_menu(shell: &Shell) -> Vec<Entry> {
    let mut menu = of_each(shell, |session, of| {
        let tabs = TabId::ALL.into_iter().filter(|t| t.supported()).map(|t| act(t.title(), MenuAction::Write(Output::Tab(t), of))).collect();
        std::iter::once(sub("Tabs", tabs)).chain(bulk_entries(session, of)).collect()
    });
    menu.extend([Entry::Separator, act("Multi-Export", MenuAction::MultiExport)]);
    menu
}

/// The engine's exports of the crawl in `session`.
fn bulk_entries(session: &Session, of: Option<When>) -> Vec<Entry> {
    let names = session.custom_names();
    bulk::menu(names[0].len(), names[1].len()).into_iter().map(|node| export_entry(node, &names, of)).collect()
}

/// The Reports menu; for two compared crawls their own reports, then a menu for each.
fn report_menu(shell: &Shell) -> Vec<Entry> {
    let own = shell
        .compare
        .comparison()
        .map(|_| [act("Crawl Overview Comparison", MenuAction::CompareOverview), act("Issues Comparison", MenuAction::CompareIssues), Entry::Separator]);
    own.into_iter().flatten().chain(of_each(shell, |_, of| reports_menu(of))).collect()
}

/// What `entries` makes of the window's crawl, or a submenu of it for each of two compared crawls.
fn of_each(shell: &Shell, entries: impl Fn(&Session, Option<When>) -> Vec<Entry>) -> Vec<Entry> {
    let Some(crawls) = crate::compare::crawls(shell) else { return entries(&shell.session, None) };
    crawls.into_iter().zip(When::BOTH).map(|(session, when)| sub(when.label(), entries(session, Some(when)))).collect()
}

/// An export to pick in the Multi-Export window: its label and id, or a group of them.
pub(crate) enum Pick {
    One(String, String),
    Group(String, Vec<Pick>),
}

impl Pick {
    /// The ids in it, in order.
    pub(crate) fn ids(&self, out: &mut Vec<String>) {
        self.found("", out);
    }

    /// The ids in it that a search for `needle` (lower case) shows: a group whose own name has it shows all of it.
    pub(crate) fn found(&self, needle: &str, out: &mut Vec<String>) {
        match self {
            Pick::One(label, id) => out.extend(label.to_lowercase().contains(needle).then(|| id.clone())),
            Pick::Group(label, picks) => {
                let needle = if label.to_lowercase().contains(needle) { "" } else { needle };
                picks.iter().for_each(|p| p.found(needle, out));
            }
        }
    }

    /// Those of `picks` whose id, with `kind` before it, is in `ids`; they keep that longer id.
    pub(crate) fn only(picks: Vec<Pick>, kind: &str, ids: &[String]) -> Vec<Pick> {
        let kept = |p: Pick| match p {
            Pick::One(label, id) => Some(format!("{kind}{id}")).filter(|id| ids.contains(id)).map(|id| Pick::One(label, id)),
            Pick::Group(label, inside) => Some(Pick::only(inside, kind, ids)).filter(|p| !p.is_empty()).map(|p| Pick::Group(label, p)),
        };
        picks.into_iter().filter_map(kept).collect()
    }

    /// Whether its label, or one in it, has `needle` (lower case).
    pub(crate) fn holds(&self, needle: &str) -> bool {
        let (label, inside): (_, &[Pick]) = match self {
            Pick::One(label, _) => (label, &[]),
            Pick::Group(label, picks) => (label, picks),
        };
        label.to_lowercase().contains(needle) || inside.iter().any(|p| p.holds(needle))
    }
}

/// A menu's entries that are exports: those `id` names.
fn picks(entries: Vec<Entry>, id: fn(MenuAction) -> Option<String>) -> Vec<Pick> {
    let pick = |e: Entry| match e {
        Entry::Action(label, a, _) => id(a).map(|id| Pick::One(label, id)),
        Entry::Sub(label, entries) => Some(picks(entries, id)).filter(|p| !p.is_empty()).map(|p| Pick::Group(label, p)),
        _ => None,
    };
    entries.into_iter().filter_map(pick).collect()
}

/// The Bulk Export menu's exports, without the tabs: once each, also while two crawls are compared.
pub(crate) fn bulk_picks(shell: &Shell) -> Vec<Pick> {
    picks(bulk_entries(&shell.session, None), |a| if let MenuAction::Write(Output::Bulk(b), _) = a { Some(b.id()) } else { None })
}

/// The Reports menu's exports.
pub(crate) fn report_picks() -> Vec<Pick> {
    picks(reports_menu(None), |a| match a {
        MenuAction::Write(Output::Report(r), _) => Some(r.id().into()),
        MenuAction::Write(Output::CrawlOverview, _) => Some(multi::CRAWL_OVERVIEW.into()),
        MenuAction::Write(Output::IssuesOverview, _) => Some(multi::ISSUES_OVERVIEW.into()),
        _ => None,
    })
}

fn export_entry(node: bulk::Node, names: &[Vec<String>; 2], of: Option<When>) -> Entry {
    match node {
        bulk::Node::One(b) => Entry::Action(export_label(b, names), MenuAction::Write(Output::Bulk(b), of), None),
        bulk::Node::Group(label, nodes) => sub(label, nodes.into_iter().map(|n| export_entry(n, names, of)).collect()),
    }
}

fn export_label(b: Bulk, names: &[Vec<String>; 2]) -> String {
    let named = |list: &[String], i: u8| list.get(usize::from(i)).filter(|n| !n.trim().is_empty()).cloned();
    let (label, side) = b.label(&crawlcraft_core::Thresholds::default());
    let custom = match b {
        Bulk::Links(_, FilterId::CustomSearch(i)) => named(&names[0], i),
        Bulk::Links(_, FilterId::Extractor(i)) => named(&names[1], i),
        _ => None,
    };
    let label = custom.unwrap_or_else(|| tr(&label));
    match side {
        Some("Inlinks") => tr_args("{0} Inlinks", &[&label]),
        Some(_) => tr_args("{0} Outlinks", &[&label]),
        None => label,
    }
}

/// The menu bar: each top-level menu with its entries, in the original's order.
pub fn model(shell: &Shell) -> Vec<(String, Vec<Entry>)> {
    use MenuAction as A;
    vec![
        (tr("File"), file_menu()),
        (tr("View"), vec![act("Reset Columns for All Tables", A::ResetColumns), act("Reset Tabs", A::ResetTabs), Entry::Check(tr("Focus Mode"), A::FocusMode)]),
        (tr("Mode"), {
            let mut v: Vec<Entry> = CrawlMode::ALL.into_iter().map(|m| Entry::Check(tr(m.label()), A::Mode(m))).collect();
            v.insert(v.len() - 1, Entry::Check(tr("Compare"), A::Compare));
            v.push(Entry::Check(tr("Keywords"), A::Keywords));
            v
        }),
        (tr("Configuration"), config_menu()),
        (tr("Bulk Export"), export_menu(shell)),
        (tr("Reports"), report_menu(shell)),
        (tr("Sitemaps"), vec![act("XML Sitemap...", A::XmlSitemap), act("Images Sitemap...", A::ImagesSitemap)]),
        (
            tr("Visualisations"),
            [Layout::Crawl, Layout::Directory]
                .into_iter()
                .map(|l| act(crate::tree_window::title(l), A::Tree(l)))
                .chain(Kind::ALL.map(|k| act(k.title(), A::Force(k))))
                .chain(crate::cloud_window::TEXTS.map(|t| act(crate::cloud_window::title(t), A::Cloud(t))))
                .chain([act("Content Cluster Diagram", A::ContentClusters)])
                .collect(),
        ),
        (
            tr("Crawl Analysis"),
            vec![act("Start", A::Analyse), off("Stop"), Entry::Separator, act("Configure", A::Config(crate::config_window::Page::CrawlAnalysis))],
        ),
        (
            tr("MCP"),
            vec![
                act("Start MCP Server", A::McpStart),
                act("Stop MCP Server", A::McpStop),
                Entry::Separator,
                act("Configure", A::Settings(Some(SettingsPage::McpServer))),
            ],
        ),
        (tr("Help"), help_menu()),
    ]
}

/// Whether an action can run now.
pub fn enabled(shell: &Shell, a: MenuAction) -> bool {
    use MenuAction as A;
    let state = shell.state();
    let has_crawl = || shell.session.with_data(|d| !d.records.is_empty());
    let changes_the_crawl = matches!(
        a,
        A::Config(_)
            | A::CrawlConfig
            | A::ProfileLoad
            | A::ProfileSaveAs
            | A::ProfileSetDefault
            | A::ProfileClearDefault
            | A::Recent(List::Profiles, _)
            | A::Analyse
            | A::RequestApiData
            | A::Export
    );
    if shell.compare.on && changes_the_crawl {
        return false;
    }
    // The crawl behind Keywords mode isn't shown, so nothing acts on it.
    if shell.keywords.on
        && matches!(
            a,
            A::New
                | A::Export
                | A::Analyse
                | A::RequestApiData
                | A::MultiExport
                | A::Write(..)
                | A::XmlSitemap
                | A::ImagesSitemap
                | A::ContentClusters
                | A::Tree(_)
                | A::Force(_)
                | A::Cloud(_)
                | A::Close
                | A::Rename
                | A::Delete
        )
    {
        return false;
    }
    // A file of titles and descriptions says nothing about links, sitemaps or what a server answered.
    if crate::serp_mode::on(shell) {
        match a {
            A::Write(Output::Report(Report::SerpSummary), _) => {}
            A::Write(..)
            | A::CrawlConfig
            | A::MultiExport
            | A::XmlSitemap
            | A::ImagesSitemap
            | A::Analyse
            | A::RequestApiData
            | A::ContentClusters
            | A::Tree(_)
            | A::Force(_)
            | A::Cloud(_) => {
                return false;
            }
            _ => {}
        }
    }
    // Of the pages themselves nothing is known where only services are asked.
    if shell.mode == CrawlMode::Apis
        && !shell.compare.on
        && matches!(
            a,
            A::Write(Output::Report(_), _)
                | A::CrawlConfig
                | A::XmlSitemap
                | A::ImagesSitemap
                | A::Analyse
                | A::ContentClusters
                | A::Tree(_)
                | A::Force(_)
                | A::Cloud(_)
        )
    {
        return false;
    }
    match a {
        // These change what the crawl goes by, so one under way or paused keeps them off.
        A::Mode(_) | A::Compare | A::Keywords | A::ProfileLoad | A::ProfileClearDefault | A::Recent(List::Profiles, _) => state == SpiderState::Idle,
        A::Import | A::Recent(..) | A::LibraryRecent(_) => crate::crawls::may_open(shell),
        A::New | A::Crawls | A::XmlSitemap | A::ImagesSitemap => state != SpiderState::Active,
        // These write what a crawl found, once it stands still.
        A::Export | A::Analyse | A::MultiExport | A::Write(..) | A::Close => state != SpiderState::Active && has_crawl(),
        A::CompareOverview | A::CompareIssues => shell.compare.comparison().is_some(),
        A::RequestApiData => has_crawl(),
        A::McpStart => shell.mcp.is_none(),
        A::McpStop => shell.mcp.is_some(),
        A::Rename | A::Delete => state != SpiderState::Active && crate::crawls::in_library(shell),
        _ => true,
    }
}

/// Whether a ticked entry is on.
pub fn checked(shell: &Shell, a: MenuAction) -> bool {
    match a {
        MenuAction::Mode(m) => !shell.compare.on && !shell.keywords.on && shell.mode == m,
        MenuAction::Compare => shell.compare.on,
        MenuAction::Keywords => shell.keywords.on,
        MenuAction::AutoUpdates => shell.updates.prefs.auto,
        MenuAction::FocusMode => shell.app.focus_mode,
        _ => false,
    }
}

pub fn downloads() -> std::path::PathBuf {
    std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join("Downloads")).unwrap_or_else(std::env::temp_dir)
}

/// Opens a saved crawl the system hands the app, under the same rule as Import.
pub fn open_file(shell: &mut Shell, file: std::path::PathBuf) {
    if enabled(shell, MenuAction::Import) {
        shell.run(Command::OpenCrawl(file));
    } else {
        shell.message = Some((crate::i18n::tr_args("Stop the crawl to open {0}", &[&file.display().to_string()]), true));
    }
}

/// Runs a menu action.
pub fn apply(shell: &mut Shell, a: MenuAction, ctx: &egui::Context) {
    use MenuAction as A;
    match a {
        A::Exit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
        A::ResetColumns => {
            shell.tables.clear();
            shell.tree_tables.clear();
            shell.columns.reset_all();
            if let Some(w) = &mut shell.arrange {
                w.forget();
            }
        }
        A::ResetTabs => {
            shell.tab = TabId::Internal;
            shell.filters.clear();
            shell.hidden_tabs.clear();
        }
        A::FocusMode => shell.set_focus_mode(!shell.app.focus_mode),
        A::Mode(m) => crate::list_mode::set_mode(shell, m),
        A::Compare => _ = crate::compare::enter(shell),
        A::Keywords => crate::keyword_mode::enter(shell),
        A::New => shell.run(Command::Clear),
        A::NewWindow => new_window(shell, &[]),
        A::Config(p) => crate::config_window::open(shell, p),
        A::CrawlConfig => {
            let page = shell.config_ui.page;
            crate::config_window::open(shell, page);
        }
        A::Settings(p) => crate::settings_window::open(shell, p),
        A::Crawls => {
            shell.library.window.open = true;
            shell.library.window.picking = None;
        }
        A::Scheduling => crate::scheduling::open(shell),
        A::McpStart => crate::mcp_server::start(shell, &shell.app.clone(), ctx),
        A::McpStop => crate::mcp_server::stop(shell),
        A::LibraryRecent(i) => {
            if let Some(id) = crate::crawls::recent_id(i) {
                crate::crawls::open(shell, id, ctx);
            }
        }
        A::Close => _ = crate::crawls::close(shell),
        A::Rename => crate::crawls::ask_rename(shell),
        A::Delete => crate::crawls::ask_delete(shell),
        A::Import => {
            if let Some(path) = rfd::FileDialog::new().add_filter("CrawlCraft", &[crawlcraft_engine::saved::EXTENSION]).pick_file() {
                shell.run(Command::OpenCrawl(path));
            }
        }
        A::Export => {
            if let Some(path) = ask_where_to_save(&crawlcraft_engine::export_name::crawl_name(&shell.session.start_url().unwrap_or_default())) {
                shell.run(Command::SaveCrawl(path));
            }
        }
        A::Recent(list, i) => {
            if let Some(item) = recent::items(list).get(i).cloned() {
                match list {
                    List::SavedCrawls => shell.run(Command::OpenCrawl(item.into())),
                    List::Profiles => shell.run(Command::LoadConfig(item.into())),
                    List::StartUrls => {
                        shell.mode = CrawlMode::Spider;
                        shell.url_input = item;
                        shell.start();
                    }
                }
            }
        }
        A::ProfileLoad => {
            if let Some(path) = rfd::FileDialog::new().add_filter("JSON", &["json"]).pick_file() {
                shell.run(Command::LoadConfig(path));
            }
        }
        A::ProfileSaveAs => {
            if let Some(path) = rfd::FileDialog::new().add_filter("JSON", &["json"]).set_file_name("crawlcraft-config.json").save_file() {
                shell.run(Command::SaveConfig(path));
            }
        }
        A::ProfileSetDefault => {
            if let Some(path) = crate::config_more::default_profile_path() {
                if let Some(dir) = path.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                shell.run(Command::SaveConfig(path));
            }
        }
        A::ProfileClearDefault => {
            if let Some(path) = crate::config_more::default_profile_path() {
                let _ = std::fs::remove_file(path);
            }
            let blank = crawlcraft_core::CrawlConfig::default().with_private_of(&shell.session.config());
            shell.run(Command::SetConfig(Box::new(blank)));
            shell.message = Some((tr("The default configuration was cleared."), false));
        }
        A::Write(o, None) => o.write(shell, ""),
        A::Write(o, Some(when)) => {
            let of = format!("_{}", when.label().to_lowercase());
            crate::compare_lower::in_crawl(shell, when == When::Previous, |shell| o.write(shell, &of));
        }
        A::MultiExport => crate::multi_window::open(shell),
        A::CompareOverview | A::CompareIssues => {
            let report = shell
                .compare
                .comparison()
                .map(|c| if a == A::CompareIssues { ("comparison_issues", c.issues_report()) } else { ("comparison_overview", c.overview_report()) });
            if let Some((name, table)) = report {
                let path = shell.table_path(name);
                shell.run(Command::ExportTable { table, path });
            }
        }
        A::XmlSitemap => crate::sitemap_window::open(shell, false, Default::default()),
        A::ContentClusters => crate::cluster_window::open(shell),
        A::Tree(l) => crate::tree_window::open(shell, l, None),
        A::Force(k) => crate::force_window::open(shell, k, None),
        A::Cloud(t) => crate::cloud_window::open(shell, t, None),
        A::Analyse => shell.run(Command::Analyse),
        A::RequestApiData => shell.request_api(),
        A::ImagesSitemap => crate::sitemap_window::open(shell, true, Default::default()),
        A::About => shell.show_about = true,
        A::Debug => crate::debug_window::open(shell),
        A::UsageStats => shell.usage.open = true,
        A::CheckUpdates => shell.updates.check(true, ctx),
        A::AutoUpdates => {
            let on = !shell.updates.prefs.auto;
            shell.updates.set_auto(on);
        }
        A::Link(l) => crate::widgets::open_in_browser(ctx, &[l.url()]),
    }
}

/// The in-window menu bar (used where the system has no global menu bar).
pub fn show(shell: &mut Shell, ui: &mut Ui) {
    let menus = model(shell);
    let mut chosen = None;
    egui::MenuBar::new().ui(ui, |ui| {
        ui.style_mut().text_styles.insert(egui::TextStyle::Button, Theme::font(12.5));
        for (title, entries) in &menus {
            ui.menu_button(title.as_str(), |ui| draw(shell, ui, entries, &mut chosen));
        }
    });
    if let Some(a) = chosen {
        apply(shell, a, ui.ctx());
    }
}

fn draw(shell: &Shell, ui: &mut Ui, entries: &[Entry], chosen: &mut Option<MenuAction>) {
    for e in entries {
        match e {
            Entry::Action(label, a, key) => {
                let b = egui::Button::new(label.as_str()).shortcut_text(key.map(shortcut_text).unwrap_or_default());
                if ui.add_enabled(enabled(shell, *a), b).clicked() {
                    *chosen = Some(*a);
                }
            }
            Entry::Check(label, a) => {
                if ui.add_enabled(enabled(shell, *a), egui::Button::selectable(checked(shell, *a), label.as_str())).clicked() {
                    *chosen = Some(*a);
                }
            }
            Entry::Disabled(label, key) => {
                let b = egui::Button::new(label.as_str()).shortcut_text(key.map(shortcut_text).unwrap_or_default());
                crate::widgets::not_yet(ui, b);
            }
            Entry::Separator => {
                ui.separator();
            }
            Entry::Sub(label, children) => {
                ui.menu_button(label.as_str(), |ui| draw(shell, ui, children, chosen));
            }
        }
    }
}

/// "CmdOrCtrl+O" as this system writes it (⌘O on macOS).
fn shortcut_text(key: &str) -> String {
    let mac = cfg!(target_os = "macos");
    let text = key.replace("CmdOrCtrl+", if mac { "⌘" } else { "Ctrl+" }).replace("Shift+", if mac { "⇧" } else { "Shift+" });
    text.replace("Semicolon", ";").replace("Comma", ",")
}

/// Starts the app again, as another window, with these arguments.
pub fn new_window(shell: &mut Shell, args: &[&str]) {
    if let Err(e) = std::env::current_exe().and_then(|exe| std::process::Command::new(exe).args(args).spawn()) {
        shell.message = Some((format!("{} {e}", tr("A new window couldn't be opened:")), true));
    }
}

/// Asks for the file to save a crawl to, offering `name`.
pub fn ask_where_to_save(name: &str) -> Option<std::path::PathBuf> {
    let extension = crawlcraft_engine::saved::EXTENSION;
    let name: String = name.chars().map(|c| if c.is_control() || r#"/\:*?"<>|"#.contains(c) { '_' } else { c }).collect();
    rfd::FileDialog::new().add_filter("CrawlCraft", &[extension]).set_file_name(format!("{name}.{extension}")).save_file()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_recent_list_is_a_disabled_entry() {
        assert!(matches!(recent_menu("Open Recent", Vec::new()), Entry::Disabled(_, None)));
        assert!(matches!(recent_menu("Open Recent", vec![Entry::Separator]), Entry::Sub(..)));
    }

    #[test]
    fn without_a_crawl_there_is_nothing_to_export() {
        let shell = Shell::default();
        let needs_a_crawl = [
            MenuAction::MultiExport,
            MenuAction::Write(Output::CrawlOverview, None),
            MenuAction::Write(Output::Tab(TabId::Internal), None),
            MenuAction::Analyse,
        ];
        assert!(needs_a_crawl.iter().all(|a| !enabled(&shell, *a)));
        assert!([MenuAction::XmlSitemap, MenuAction::ProfileLoad, MenuAction::Import, MenuAction::New].iter().all(|a| enabled(&shell, *a)));
    }

    #[test]
    fn exports_still_to_come_stand_at_their_places() {
        let menu = export_menu(&Shell::default());
        let label = |e: &Entry| match e {
            Entry::Action(l, ..) | Entry::Check(l, _) | Entry::Disabled(l, _) | Entry::Sub(l, _) => l.clone(),
            Entry::Separator => "-".into(),
        };
        let tops: Vec<String> = menu.iter().map(label).collect();
        let last = ["Sitemaps", "URL Inspection", "Accessibility", "Issues", "AI", "-", "Multi-Export"].map(tr);
        assert!(tops.ends_with(&last), "{tops:?}");
        let web = menu.iter().find_map(|e| if let Entry::Sub(l, v) = e { (*l == tr("Web")).then_some(v) } else { None }).unwrap();
        let web: Vec<String> = web.iter().map(label).collect();
        assert_eq!((&web[1], &web[5], &web[7]), (&tr("Archived Website"), &tr("All PDF Documents"), &tr("All HTTP Request Headers")), "{web:?}");
    }

    #[test]
    fn two_compared_crawls_have_menus_of_their_own() {
        fn actions(entries: &[Entry], out: &mut Vec<MenuAction>) {
            for e in entries {
                match e {
                    Entry::Action(_, a, _) | Entry::Check(_, a) => out.push(*a),
                    Entry::Sub(_, entries) => actions(entries, out),
                    _ => {}
                }
            }
        }
        let written = |shell: &Shell| {
            let mut found = Vec::new();
            actions(&report_menu(shell), &mut found);
            actions(&export_menu(shell), &mut found);
            found
        };
        let one = written(&Shell::default());
        assert!(one.iter().all(|a| !matches!(a, MenuAction::Write(_, Some(_)) | MenuAction::CompareOverview)));
        let (shell, dir) = crate::compare_lower::tests::compared("menus");
        assert_ne!(generation(&Shell::default()), generation(&shell), "the system menu bar is made again");
        let both = written(&shell);
        for a in &one {
            let MenuAction::Write(o, None) = *a else { continue };
            assert!(When::BOTH.iter().all(|w| both.contains(&MenuAction::Write(o, Some(*w)))), "{o:?}");
        }
        assert!(both.contains(&MenuAction::CompareOverview) && both.contains(&MenuAction::CompareIssues));
        for a in one.iter().chain(&both) {
            assert_eq!(MenuAction::from_id(&a.id()), Some(*a), "the system menu bar finds it by its id");
        }
        assert!(both.iter().all(|a| enabled(&shell, *a)));
        let mut ids = Vec::new();
        bulk_picks(&shell).iter().for_each(|p| p.ids(&mut ids));
        let once: std::collections::BTreeSet<_> = ids.iter().collect();
        assert!(!ids.is_empty() && once.len() == ids.len(), "Multi-Export offers each export once");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
