//! The command registry. Every action the window offers is a command here, so the CLI and any
//! automation can do what a panel does.

use std::path::{Path, PathBuf};

use crawlcraft_core::keywords::{Limits, List};
use crawlcraft_core::{FilterId, Scope, TabId};

use crate::export;
use crate::headless::Pause;
use crate::links::LinkTable;
use crate::reports::DetailTable;
use crate::session::{Session, SpiderState};
use crate::sheet::{Dest, Format};

/// A registered command id with its description.
pub struct CommandInfo {
    pub id: &'static str,
    pub description: &'static str,
}

pub const COMMANDS: &[CommandInfo] = &[
    CommandInfo { id: "crawl.start", description: "Start crawling from a URL" },
    CommandInfo { id: "crawl.list", description: "List mode: crawl only the given URLs (one a line, or a CSV export)" },
    CommandInfo { id: "crawl.sitemap_list", description: "List mode: download XML sitemaps and crawl only the URLs they list" },
    CommandInfo { id: "crawl.serp", description: "SERP mode: show the titles and descriptions in a CSV or Excel file, without crawling" },
    CommandInfo { id: "crawl.apis", description: "APIs mode: ask the connected services about a list of URLs, without requesting the pages" },
    CommandInfo { id: "crawl.apis_sitemap", description: "APIs mode: download XML sitemaps and ask the services about the URLs they list" },
    CommandInfo { id: "crawl.pause", description: "Pause the crawl" },
    CommandInfo { id: "crawl.resume", description: "Resume a paused crawl" },
    CommandInfo { id: "crawl.stop", description: "Stop the crawl and keep what was found" },
    CommandInfo { id: "crawl.analyse", description: "Run Crawl Analysis on a paused or finished crawl" },
    CommandInfo { id: "crawl.clear", description: "Stop and forget the crawl" },
    CommandInfo { id: "crawl.respider", description: "Crawl the given URLs again and replace their results" },
    CommandInfo { id: "crawl.remove", description: "Take the given URLs out of the results" },
    CommandInfo { id: "pagespeed.request", description: "Ask the PageSpeed API about crawled pages" },
    CommandInfo { id: "analytics.request", description: "Ask Google Analytics about the crawled site" },
    CommandInfo { id: "keywords.request", description: "Ask Google Search Console which words the site was found with" },
    CommandInfo { id: "keywords.stop", description: "Stop asking for keywords" },
    CommandInfo { id: "search_console.request", description: "Ask Google Search Console about the crawled site" },
    CommandInfo { id: "ai.request", description: "Run the AI prompts on crawled pages" },
    CommandInfo { id: "spelling.check", description: "Check the spelling and grammar of crawled pages again, with the settings as they are now" },
    CommandInfo { id: "spelling.accept", description: "Accept a word, with this configuration or in every crawl, and take it off the errors found" },
    CommandInfo { id: "spelling.ignore_rule", description: "Switch a grammar rule off and take what it found off the errors" },
    CommandInfo { id: "crawl.save", description: "Save the crawl to a file, to open later" },
    CommandInfo { id: "crawl.open", description: "Open a saved crawl in place of the current one" },
    CommandInfo {
        id: "config.scope",
        description: "Crawl the whole host (subdomain), the start folder only (subfolder), every subdomain, or the start URL alone (exact URL)",
    },
    CommandInfo { id: "config.threads", description: "Set how many requests run at once" },
    CommandInfo { id: "config.max_urls", description: "Set the most URLs to crawl (0 = no limit)" },
    CommandInfo { id: "config.robots", description: "Respect or ignore robots.txt" },
    CommandInfo { id: "config.set", description: "Replace every crawl setting at once (the Configuration window)" },
    CommandInfo { id: "config.load", description: "Load a configuration profile (JSON) from a file" },
    CommandInfo { id: "config.save", description: "Save the configuration as a profile (JSON, without passwords) to a file" },
    CommandInfo { id: "export.csv", description: "Export a tab and filter to a CSV file" },
    CommandInfo { id: "export.rows", description: "Export the given URLs' rows of a tab to a CSV file" },
    CommandInfo { id: "export.bulk", description: "Export the links behind a filter, or what is kept of every page, to a CSV file or a folder" },
    CommandInfo { id: "export.multi", description: "Write several tabs, bulk exports and reports, the sitemaps and the crawl to one folder" },
    CommandInfo { id: "export.links", description: "Export the inlinks, outlinks, images or resources of the given URLs to a CSV file" },
    CommandInfo { id: "export.language_errors", description: "Export the spelling and grammar errors of the given URLs to a CSV file" },
    CommandInfo { id: "export.sitemap", description: "Write an XML sitemap of the internal pages, as the sitemap export settings say" },
    CommandInfo { id: "export.images_sitemap", description: "Write an XML sitemap of the images on the internal pages, as its own export settings say" },
    CommandInfo { id: "export.list", description: "List mode: export the uploaded URLs in upload order" },
    CommandInfo { id: "export.keywords", description: "Write a list of the keywords, or of the pages shown for them, to a CSV or Excel file" },
    CommandInfo { id: "export.issues", description: "Write the Issues list to a CSV file" },
    CommandInfo { id: "export.overview", description: "Write every tab and filter count (the crawl overview) to a CSV file" },
    CommandInfo { id: "segments.show", description: "Show only one segment's URLs in the tables, counts and exports, or the whole crawl" },
    CommandInfo { id: "export.structure", description: "Write the Site Structure, Crawl Depth or Response Times table to a CSV file" },
    CommandInfo { id: "export.semantic_search", description: "Write the results of a Semantic Search, or the outliers of the centroid, to a CSV file" },
    CommandInfo { id: "export.segments", description: "Write one view of the Segments tab to a CSV file" },
    CommandInfo { id: "export.report", description: "Write one of the Reports menu's reports (chains, pagination, summaries...) to a CSV file" },
    CommandInfo { id: "library.save", description: "Save the crawl to the crawl library under an id" },
    CommandInfo { id: "library.open", description: "Open a crawl from the crawl library" },
    CommandInfo { id: "library.pause", description: "Ask a crawl that runs without a window to save itself and pause" },
    CommandInfo { id: "library.rename", description: "Rename a crawl in the crawl library" },
    CommandInfo { id: "library.duplicate", description: "Copy a crawl in the crawl library" },
    CommandInfo { id: "library.export", description: "Write a crawl of the crawl library to a file of its own" },
    CommandInfo { id: "library.move", description: "Put library crawls in a project, or take them out" },
    CommandInfo { id: "library.new_project", description: "Make a project in the crawl library, with crawls in it" },
    CommandInfo { id: "library.rename_project", description: "Rename a project in the crawl library" },
    CommandInfo { id: "library.keep_project", description: "Keep a project's crawls whatever the retention period, or stop keeping them" },
    CommandInfo { id: "library.delete_project", description: "Delete a project and the crawls in it from the crawl library" },
    CommandInfo { id: "library.keep", description: "Keep a library crawl whatever the retention period, or stop keeping it" },
    CommandInfo { id: "library.delete", description: "Delete a crawl from the crawl library" },
    CommandInfo { id: "library.purge", description: "Delete the library crawls older than a number of days, except those kept" },
];

pub enum Command {
    Start(String),
    StartList(String),
    StartSitemapList(String),
    /// APIs mode: asks the connected services about the URLs in this text.
    AskApis(String),
    /// The same for the URLs of these XML sitemaps.
    AskApisSitemap(String),
    /// SERP mode: shows the titles and descriptions in this file.
    OpenSerp(PathBuf),
    Pause,
    Resume,
    Stop,
    /// Crawl Analysis › Start.
    Analyse,
    Clear,
    Respider(Vec<String>),
    Remove(Vec<String>),
    /// Puts another title and description on a crawled page, as the SERP Snippet tab does.
    SetSnippet {
        url: String,
        title: String,
        description: String,
    },
    /// Asks the PageSpeed API about these crawled pages; none means every one without an answer.
    RequestPageSpeed(Vec<String>),
    /// Asks Majestic about these crawled pages; none means every one without an answer.
    RequestMajestic(Vec<String>),
    /// Asks Ahrefs about these crawled pages; none means every one without an answer.
    RequestAhrefs(Vec<String>),
    /// Asks Moz about these crawled pages; none means every one without an answer.
    RequestMoz(Vec<String>),
    /// Asks Google Analytics again about these crawled pages; none means the whole site.
    RequestAnalytics(Vec<String>),
    /// Asks Search Console again about these crawled pages; none means the whole site.
    RequestSearchConsole(Vec<String>),
    /// Asks Search Console for the keywords of the site.
    RequestKeywords,
    StopKeywords,
    /// Runs the AI prompts, or one provider's, on these crawled pages; none means every one without an answer.
    RequestAi(Vec<String>, Option<crawlcraft_core::ai::Provider>),
    /// Checks the spelling and grammar of these crawled pages again; none means every page.
    CheckLanguage(Vec<String>),
    /// Accepts a word in a language, in every crawl or only with this configuration.
    AcceptWord {
        word: String,
        language: String,
        everywhere: bool,
    },
    /// Switches a grammar rule off in a language.
    IgnoreRule {
        rule: String,
        language: String,
    },
    SaveCrawl(PathBuf),
    OpenCrawl(PathBuf),
    SetScope(Scope),
    SetThreads(usize),
    SetMaxUrls(usize),
    SetRespectRobots(bool),
    SetConfig(Box<crawlcraft_core::CrawlConfig>),
    LoadConfig(PathBuf),
    SaveConfig(PathBuf),
    ExportCsv {
        tab: TabId,
        filter: FilterId,
        path: PathBuf,
    },
    ExportRows {
        tab: TabId,
        filter: FilterId,
        urls: Vec<String>,
        path: PathBuf,
    },
    ExportLinks {
        table: LinkTable,
        urls: Vec<String>,
        /// Which of the links, and whether one by one or by their anchor text.
        view: crate::links::LinkView,
        path: PathBuf,
    },
    ExportLanguageErrors {
        urls: Vec<String>,
        path: PathBuf,
    },
    /// Writes a table of the lower window for these pages.
    ExportDetails {
        table: DetailTable,
        urls: Vec<String>,
        path: PathBuf,
    },
    /// Writes a table worked out for the window.
    ExportTable {
        table: crate::reports::Table,
        path: PathBuf,
    },
    /// Writes a page's HTML, visible content or Markdown, as the View Source tab shows it, or its
    /// screenshot.
    ExportSource {
        url: String,
        rendered: bool,
        what: crate::bulk::PageFile,
        path: PathBuf,
    },
    ExportSitemap(PathBuf),
    ExportImagesSitemap(PathBuf),
    ExportList(PathBuf),
    /// Writes a list of keywords, or with `pages` the pages shown for each of them.
    ExportKeywords {
        list: List,
        limits: Limits,
        pages: bool,
        path: PathBuf,
    },
    ExportIssues(PathBuf),
    ExportOverview(PathBuf),
    ExportReport(crate::reports::Report, PathBuf),
    /// Writes an export of the Bulk Export menu: a CSV file, or a new folder.
    /// The format is for one that writes a folder of tables; a file's ending says its own.
    ExportBulk(crate::bulk::Bulk, PathBuf, Format),
    /// Writes several exports to one folder.
    ExportMulti(Box<crate::multi::MultiExport>),
    /// Shows only one segment's URLs, or the whole crawl (`Pick::All`).
    ShowSegment(crawlcraft_core::segments::Pick),
    /// Writes one view of the Segments tab.
    ExportSegments(crate::segments::View, PathBuf),
    /// Writes a table of the Site Structure or Response Times tab.
    ExportStructure(crate::site_structure::Sheet, PathBuf),
    /// Writes a list of the Semantic Search tab.
    ExportMeaning(crate::semantic_search::Listed, Vec<crawlcraft_core::embeddings::Hit>, PathBuf),
    LibrarySave {
        dir: PathBuf,
        id: String,
        /// Crawled without a window.
        headless: bool,
    },
    LibraryOpen {
        dir: PathBuf,
        id: String,
    },
    /// Asks the headless run of a crawl to save it and pause, with or without the exports and
    /// e-mail of its task. It is done once the crawl isn't running any more.
    LibraryPause {
        dir: PathBuf,
        id: String,
        actions: bool,
    },
    LibraryRename {
        dir: PathBuf,
        id: String,
        name: String,
    },
    LibraryKeep {
        dir: PathBuf,
        id: String,
        keep: bool,
    },
    LibraryDelete {
        dir: PathBuf,
        id: String,
    },
    LibraryDuplicate {
        dir: PathBuf,
        id: String,
    },
    /// Writes a library crawl to a saved-crawl file.
    LibraryExport {
        dir: PathBuf,
        id: String,
        to: PathBuf,
    },
    /// Puts library crawls in a project, or in none.
    LibraryMove {
        dir: PathBuf,
        ids: Vec<String>,
        project: Option<String>,
    },
    LibraryNewProject {
        dir: PathBuf,
        name: String,
        ids: Vec<String>,
    },
    LibraryRenameProject {
        dir: PathBuf,
        from: String,
        to: String,
    },
    LibraryKeepProject {
        dir: PathBuf,
        name: String,
        keep: bool,
    },
    /// Deletes a project and its crawls, except `except` (the one open).
    LibraryDeleteProject {
        dir: PathBuf,
        name: String,
        except: Option<String>,
    },
    /// Deletes crawls older than `days`, except those kept and `except` (the one open).
    LibraryPurge {
        dir: PathBuf,
        days: u32,
        except: Option<String>,
    },
}

impl Command {
    pub fn id(&self) -> &'static str {
        match self {
            Command::Start(_) => "crawl.start",
            Command::StartList(_) => "crawl.list",
            Command::StartSitemapList(_) => "crawl.sitemap_list",
            Command::OpenSerp(_) => "crawl.serp",
            Command::AskApis(_) => "crawl.apis",
            Command::AskApisSitemap(_) => "crawl.apis_sitemap",
            Command::Pause => "crawl.pause",
            Command::Resume => "crawl.resume",
            Command::Stop => "crawl.stop",
            Command::Analyse => "crawl.analyse",
            Command::Clear => "crawl.clear",
            Command::Respider(_) => "crawl.respider",
            Command::Remove(_) => "crawl.remove",
            Command::SetSnippet { .. } => "crawl.snippet",
            Command::RequestPageSpeed(_) => "pagespeed.request",
            Command::RequestMajestic(_) => "majestic.request",
            Command::RequestAhrefs(_) => "ahrefs.request",
            Command::RequestMoz(_) => "moz.request",
            Command::RequestAnalytics(_) => "analytics.request",
            Command::RequestSearchConsole(_) => "search_console.request",
            Command::RequestKeywords => "keywords.request",
            Command::StopKeywords => "keywords.stop",
            Command::RequestAi(..) => "ai.request",
            Command::CheckLanguage(_) => "spelling.check",
            Command::AcceptWord { .. } => "spelling.accept",
            Command::IgnoreRule { .. } => "spelling.ignore_rule",
            Command::SaveCrawl(_) => "crawl.save",
            Command::OpenCrawl(_) => "crawl.open",
            Command::SetScope(_) => "config.scope",
            Command::SetThreads(_) => "config.threads",
            Command::SetMaxUrls(_) => "config.max_urls",
            Command::SetRespectRobots(_) => "config.robots",
            Command::SetConfig(_) => "config.set",
            Command::LoadConfig(_) => "config.load",
            Command::SaveConfig(_) => "config.save",
            Command::ExportCsv { .. } => "export.csv",
            Command::ExportRows { .. } => "export.rows",
            Command::ExportLinks { .. } => "export.links",
            Command::ExportLanguageErrors { .. } => "export.language_errors",
            Command::ExportDetails { .. } => "export.details",
            Command::ExportTable { .. } => "export.table",
            Command::ExportSource { .. } => "export.source",
            Command::ExportSitemap(_) => "export.sitemap",
            Command::ExportImagesSitemap(_) => "export.images_sitemap",
            Command::ExportList(_) => "export.list",
            Command::ExportKeywords { .. } => "export.keywords",
            Command::ExportIssues(_) => "export.issues",
            Command::ExportOverview(_) => "export.overview",
            Command::ExportReport(..) => "export.report",
            Command::ExportBulk(..) => "export.bulk",
            Command::ExportMulti(_) => "export.multi",
            Command::ExportSegments(..) => "export.segments",
            Command::ExportStructure(..) => "export.structure",
            Command::ExportMeaning(..) => "export.semantic_search",
            Command::ShowSegment(_) => "segments.show",
            Command::LibrarySave { .. } => "library.save",
            Command::LibraryOpen { .. } => "library.open",
            Command::LibraryPause { .. } => "library.pause",
            Command::LibraryRename { .. } => "library.rename",
            Command::LibraryKeep { .. } => "library.keep",
            Command::LibraryDelete { .. } => "library.delete",
            Command::LibraryPurge { .. } => "library.purge",
            Command::LibraryDuplicate { .. } => "library.duplicate",
            Command::LibraryExport { .. } => "library.export",
            Command::LibraryMove { .. } => "library.move",
            Command::LibraryNewProject { .. } => "library.new_project",
            Command::LibraryRenameProject { .. } => "library.rename_project",
            Command::LibraryKeepProject { .. } => "library.keep_project",
            Command::LibraryDeleteProject { .. } => "library.delete_project",
        }
    }
}

fn kept(keep: bool) -> String {
    if keep { "Kept whatever the retention period" } else { "Deleted after the retention period" }.into()
}

const NO_SEGMENTS: &str = "There are no segments: add them under Configuration, Segments";

impl Session {
    /// Runs one command. `Ok` carries a short message for the person.
    pub fn dispatch(&mut self, cmd: Command) -> Result<String, String> {
        match cmd {
            Command::Start(url) => self.start(&url).map(|()| format!("Crawling {url}")),
            Command::AskApis(text) => self.ask_apis(&text).map(|l| format!("URLs to ask about: {}", l.queued)),
            Command::AskApisSitemap(text) => self.ask_apis_sitemap(&text).map(|n| format!("Reading sitemaps: {n}")),
            Command::StartList(text) => self.start_list(&text).map(|l| {
                let mut msg = format!("URLs to crawl: {}", l.queued);
                if l.duplicates > 0 {
                    msg.push_str(&format!(", repeats dropped: {}", l.duplicates));
                }
                if l.invalid > 0 {
                    msg.push_str(&format!(", lines without a URL: {}", l.invalid));
                }
                if l.over_limit > 0 {
                    msg.push_str(&format!(", over the crawl limit: {}", l.over_limit));
                }
                msg
            }),
            Command::OpenSerp(path) => {
                if self.state() == SpiderState::Active {
                    return Err("Pause or stop the crawl before opening a file".into());
                }
                let file = crate::serp_file::read(&path)?;
                let mut msg = format!("URLs read: {}", file.snippets.len());
                if file.repeats > 0 {
                    msg.push_str(&format!(", repeats dropped: {}", file.repeats));
                }
                if file.invalid > 0 {
                    msg.push_str(&format!(", rows without a URL: {}", file.invalid));
                }
                self.show_snippets(file.snippets);
                Ok(msg)
            }
            Command::StartSitemapList(text) => self.start_sitemap_list(&text).map(|n| format!("Reading sitemaps: {n}")),
            Command::Pause => match self.state() {
                SpiderState::Active => {
                    self.pause();
                    Ok("Paused".into())
                }
                state => Err(format!("Nothing to pause: the crawl is {}", state.label().to_lowercase())),
            },
            Command::Resume => match self.state() {
                SpiderState::Paused => {
                    self.resume()?;
                    Ok("Resumed".into())
                }
                state => Err(format!("Nothing to resume: the crawl is {}", state.label().to_lowercase())),
            },
            Command::Stop => {
                self.stop();
                Ok("Stopped".into())
            }
            Command::Analyse => self.analyse().map(|n| format!("Crawl analysis finished: {n} steps")),
            Command::Clear => {
                self.clear();
                Ok("Cleared".into())
            }
            Command::Respider(urls) => self.respider(&urls).map(|n| format!("Crawling again: {n}")),
            Command::Remove(urls) => self.remove(&urls).map(|n| format!("Removed: {n}")),
            Command::SetSnippet { url, title, description } => {
                self.set_snippet(&url, &title, &description);
                Ok("Title and description changed".into())
            }
            Command::RequestAnalytics(urls) => self.request_analytics(&urls).map(|n| format!("Asking Google Analytics: {n}")),
            Command::RequestKeywords => self.request_keywords().map(|()| "Asking Search Console for the keywords".into()),
            Command::StopKeywords => self.stop_keywords().map(|()| "Stopped".into()),
            Command::RequestSearchConsole(urls) => self.request_search_console(&urls).map(|n| format!("Asking Search Console: {n}")),
            Command::RequestAi(urls, only) => self.request_ai(&urls, only).map(|n| format!("AI requests to send: {n}")),
            Command::RequestPageSpeed(urls) => self.request_pagespeed(&urls).map(|n| format!("Asking the PageSpeed API: {n}")),
            Command::RequestMajestic(urls) => self.request_majestic(&urls).map(|n| format!("Asking Majestic: {n}")),
            Command::RequestAhrefs(urls) => self.request_ahrefs(&urls).map(|n| format!("Asking Ahrefs: {n}")),
            Command::RequestMoz(urls) => self.request_moz(&urls).map(|n| format!("Asking Moz: {n}")),
            Command::CheckLanguage(urls) => self.check_language(&urls).map(|n| format!("Checking pages again: {n}")),
            Command::AcceptWord { word, language, everywhere } => {
                self.accept_word(&word, &language, everywhere).map(|n| format!("Word accepted, errors taken off: {n}"))
            }
            Command::IgnoreRule { rule, language } => self.ignore_rule(&rule, &language).map(|n| format!("Switched a grammar rule off, errors taken off: {n}")),
            Command::SaveCrawl(path) => self.save_crawl(&path).map(|n| format!("Saved {n} URLs to {}", path.display())),
            Command::OpenCrawl(path) => self.open_crawl(&path).map(|n| format!("Opened {n} URLs from {}", path.display())),
            Command::SetScope(scope) => self.update(|c| c.set_scope(scope), format!("Scope: {}", scope.label())),
            Command::SetThreads(n) => self.update(|c| c.max_threads = n.clamp(1, 32), format!("Max threads: {}", n.clamp(1, 32))),
            Command::SetMaxUrls(n) => self.update(|c| c.max_urls = n, format!("Crawl limit: {n}")),
            Command::SetRespectRobots(b) => self.update(|c| c.respect_robots = b, format!("Respect robots.txt: {b}")),
            Command::SetConfig(c) => {
                self.set_config(*c);
                Ok("Configuration saved".into())
            }
            Command::LoadConfig(path) => {
                let text = std::fs::read_to_string(&path).map_err(|e| format!("Couldn't read {}: {e}", path.display()))?;
                let c = crawlcraft_core::CrawlConfig::from_json(&text).map_err(|e| format!("{} isn't a configuration profile: {e}", path.display()))?;
                // Passwords and the app's own settings never travel in a profile; keep the current ones.
                let current = self.config();
                self.set_config(c.with_private_of(&current));
                Ok(format!("Loaded the configuration from {}", path.display()))
            }
            Command::SaveConfig(path) => {
                std::fs::write(&path, self.config().to_json()).map_err(|e| format!("Couldn't write {}: {e}", path.display()))?;
                Ok(format!("Saved the configuration to {}", path.display()))
            }
            Command::ExportCsv { tab, filter, path } => {
                self.write_tab(tab, filter, Dest::file(&path)).map(|n| format!("Exported {n} rows to {}", path.display()))
            }
            Command::ExportRows { tab, filter, urls, path } => {
                let a = self.analysis();
                let n = self
                    .with_data(|d| export::url_rows(d, &a, &tab.columns_in(filter, &a), &urls, Dest::file(&path)))
                    .map_err(|e| format!("Couldn't write {}: {e}", path.display()))?;
                Ok(format!("Exported {n} rows to {}", path.display()))
            }
            Command::ExportLinks { table, urls, view, path } => {
                let phrases = self.config().non_descriptive_anchors;
                let t = self.with_data(|d| crate::links::table(d, table, &urls, &view, &phrases));
                write_table(&t, &path)
            }
            Command::ExportLanguageErrors { urls, path } => {
                let table = self.with_data(|d| crate::proofing::errors_table(urls.iter().filter_map(|u| d.get(u))));
                write_table(&table, &path)
            }
            Command::ExportDetails { table, urls, path } => {
                let analysis = self.analysis();
                write_table(&self.with_data(|d| table.build(d, &analysis.options, &urls)), &path)
            }
            Command::ExportTable { table, path } => write_table(&table, &path),
            Command::ExportSource { url, rendered, what, path } => {
                let config = self.config();
                let file = self.with_data(|d| d.get(&url).and_then(|r| crate::bulk::page_bytes(what, rendered, r, &config)));
                std::fs::write(&path, file.ok_or("The page has no such text")?).map_err(|e| format!("Couldn't write {}: {e}", path.display()))?;
                Ok(format!("Saved the page to {}", path.display()))
            }
            Command::ExportSitemap(path) => self.export_sitemap(false, &path),
            Command::ExportImagesSitemap(path) => self.export_sitemap(true, &path),
            Command::ExportList(path) => {
                if !self.mode().lists() {
                    return Err("Export in upload order needs a list-mode crawl".into());
                }
                let a = self.analysis();
                let n = self.with_data(|d| export::list_rows(d, &a, Dest::file(&path))).map_err(|e| format!("Couldn't write {}: {e}", path.display()))?;
                Ok(format!("Exported {n} rows to {}", path.display()))
            }
            Command::ExportKeywords { list, limits, pages, path } => self.export_keywords(list, &limits, pages, &path),
            Command::ExportIssues(path) => self.write_issues_overview(Dest::file(&path)).map(|n| format!("Exported {n} issues to {}", path.display())),
            Command::LibrarySave { dir, id, headless } => {
                crate::library::still(&dir, &id)?;
                let n = self.save_to_library(&dir, &id, headless)?;
                // It isn't the crawl a scheduled run left there any more, so that task has no part in it.
                crate::headless::forget(&dir, &id);
                Ok(format!("Saved {n} URLs to the crawl library"))
            }
            Command::LibraryOpen { dir, id } => {
                crate::library::still(&dir, &id)?;
                let entry = crate::library::list(&dir)
                    .into_iter()
                    .find(|(i, _)| *i == id)
                    .map(|(_, e)| e)
                    .ok_or_else(|| format!("There is no crawl `{id}` in the library"))?;
                let n = self.open_crawl(&crate::library::file(&dir, &id))?;
                let mut s = self.lock();
                (s.by_task, s.in_library) = (entry.is_scheduled(), Some((dir, id)));
                Ok(format!("Opened {} ({n} URLs)", entry.name))
            }
            Command::LibraryPause { dir, id, actions } => {
                let how = if actions { Pause::WithActions } else { Pause::Only };
                crate::headless::ask(&dir, &id, how).map(|()| "Asked the crawl to pause".into())
            }
            Command::LibraryRename { dir, id, name } => crate::library::rename(&dir, &id, &name).map(|()| format!("Renamed to {}", name.trim())),
            Command::LibraryKeep { dir, id, keep } => crate::library::keep(&dir, &id, keep).map(|()| kept(keep)),
            Command::LibraryKeepProject { dir, name, keep } => crate::library::keep_project(&dir, &name, keep).map(|()| kept(keep)),
            Command::LibraryDuplicate { dir, id } => crate::library::duplicate(&dir, &id).map(|copy| format!("Copied the crawl as {copy}")),
            Command::LibraryExport { dir, id, to } => crate::library::export(&dir, &id, &to).map(|()| format!("Saved the crawl to {}", to.display())),
            Command::LibraryMove { dir, ids, project } => crate::library::move_crawls(&dir, &ids, project.as_deref()).map(|()| match project {
                Some(p) => format!("Moved {} crawls to {p}", ids.len()),
                None => format!("Took {} crawls out of their project", ids.len()),
            }),
            Command::LibraryNewProject { dir, name, ids } => {
                crate::library::new_project(&dir, &name, &ids).map(|()| format!("Made the project {}", name.trim()))
            }
            Command::LibraryRenameProject { dir, from, to } => crate::library::rename_project(&dir, &from, &to).map(|()| format!("Renamed to {}", to.trim())),
            Command::LibraryDeleteProject { dir, name, except } => {
                crate::library::delete_project(&dir, &name, except.as_deref()).map(|n| format!("Deleted the project {name} and {n} crawls"))
            }
            Command::LibraryDelete { dir, id } => crate::library::delete(&dir, &id).map(|()| "Deleted the crawl".into()),
            Command::LibraryPurge { dir, days, except } => crate::library::purge(&dir, days, except.as_deref(), chrono::Local::now().naive_local())
                .map(|n| format!("Deleted {n} crawls older than {days} days")),
            Command::ExportOverview(path) => self.write_crawl_overview(Dest::file(&path)).map(|n| format!("Exported {n} rows to {}", path.display())),
            Command::ShowSegment(pick) => {
                self.show_segment(pick);
                Ok(if pick == crawlcraft_core::segments::Pick::All { "Showing the whole crawl" } else { "Showing one segment" }.into())
            }
            Command::ExportSegments(view, path) => {
                let config = self.config();
                let a = self.analysis();
                if a.segments.is_empty() {
                    return Err(NO_SEGMENTS.into());
                }
                let table = self.with_data(|d| crate::segments::table(&d.records, &a, &config, view));
                write_table(&table, &path)
            }
            Command::ExportMeaning(list, hits, path) => write_table(&list.table(&hits, &self.analysis()), &path),
            Command::ExportStructure(sheet, path) => {
                let a = self.analysis();
                let table = self.with_data(|d| sheet.table(&d.records, &a));
                write_table(&table, &path)
            }
            Command::ExportBulk(bulk, path, format) => {
                let format = if bulk.is_folder() { format } else { Format::of(&path) };
                let n = self.write_bulk(bulk, Dest { path: &path, format, book: None, add: None }, false)?;
                let what = if bulk.is_folder() { "files" } else { "rows" };
                Ok(format!("{}: exported {n} {what} to {}", bulk.label(&self.config().thresholds).0, path.display()))
            }
            Command::ExportMulti(m) => self.multi_export(&m),
            Command::ExportReport(report, path) => {
                self.write_report(report, Dest::file(&path)).map(|n| format!("{}: exported {n} rows to {}", report.title(), path.display()))
            }
        }
    }

    /// Writes the Issues list; returns how many issues.
    pub(crate) fn write_issues_overview(&mut self, to: Dest<'_>) -> Result<usize, String> {
        let list = crate::issues::list(&self.filter_counts(), &self.config());
        crate::reports::write(&crate::issues::table(&list), to).map_err(|e| format!("Couldn't write {}: {e}", to.path.display()))
    }

    /// Writes the rows of a tab's filter; returns how many.
    pub(crate) fn write_tab(&mut self, tab: TabId, filter: FilterId, to: Dest<'_>) -> Result<usize, String> {
        let a = self.analysis();
        let th = self.config().thresholds;
        self.with_data(|d| export::tab_rows(d, &a, &th, tab, filter, to)).map_err(|e| format!("Couldn't write {}: {e}", to.path.display()))
    }

    /// Writes a bulk export; returns how many rows or files. `replace` lets it write into a folder that holds files.
    pub(crate) fn write_bulk(&mut self, bulk: crate::bulk::Bulk, to: Dest<'_>, replace: bool) -> Result<usize, String> {
        if bulk == crate::bulk::Bulk::ArchivedSite {
            return self.write_archive(to.path, replace);
        }
        let config = self.config();
        // As with a report, an inlink can come from another segment.
        let (analysis, counts) = self.whole();
        if bulk.filter().is_some_and(|(tab, filter)| analysis.waits_for(tab, filter).is_some()) {
            return Err("This export needs Crawl Analysis: run it first".into());
        }
        if bulk.inspects() && !self.with_data(|d| d.records.iter().any(|r| r.inspection.is_some())) {
            return Err("This export needs URL Inspection: switch it on in Configuration › API Access › Google Search Console".into());
        }
        let queued = self.queued();
        self.with_data(|data| {
            let crawl = crate::bulk::Crawl { data, analysis: &analysis, counts: &counts, config: &config, queued: &queued, replace };
            bulk.write(&crawl, to)
        })
    }

    /// Writes a report; returns how many rows.
    pub(crate) fn write_report(&mut self, report: crate::reports::Report, to: Dest<'_>) -> Result<usize, String> {
        let config = self.config();
        // A report is about the whole crawl: a chain or a missing link back can cross segments.
        let (a, counts) = self.whole();
        if report == crate::reports::Report::OrphanPages
            && [TabId::Sitemaps, TabId::Analytics, TabId::SearchConsole].iter().all(|t| a.waits_for(*t, FilterId::OrphanUrls).is_some())
        {
            return Err("This report needs Crawl Analysis: run it first".into());
        }
        if report == crate::reports::Report::Segments && a.segments.is_empty() {
            return Err(NO_SEGMENTS.into());
        }
        if report.needs_pagespeed() && !self.with_data(|d| d.records.iter().any(|r| r.pagespeed.is_some())) {
            return Err("This report needs PageSpeed data: set it up in Configuration › API Access › PageSpeed".into());
        }
        let of_language = matches!(report, crate::reports::Report::LanguageErrors | crate::reports::Report::LanguageErrorsSummary);
        if of_language && self.with_data(|d| crate::proofing::checked(&d.records)) == 0 {
            return Err("This report needs the spelling or grammar check: switch it on in Configuration › Content › Spelling & Grammar".into());
        }
        let table = self.with_data(|d| crate::reports::build(report, d, &a, &config, &counts));
        crate::reports::write(&table, to).map_err(|e| format!("Couldn't write {}: {e}", to.path.display()))
    }

    /// Writes the pages sitemap, or the images one, as its export settings say.
    pub(crate) fn write_sitemap(&mut self, images: bool, path: &Path) -> Result<crate::sitemap_export::Written, String> {
        let config = self.config();
        let o = if images { &config.images_sitemap_export } else { &config.sitemap_export };
        let a = self.analysis();
        self.with_data(|d| crate::sitemap_export::write(d, &a, o, images, path))
    }

    /// Writes a sitemap and says what it holds.
    fn export_sitemap(&mut self, images: bool, path: &std::path::Path) -> Result<String, String> {
        let config = self.config();
        let o = if images { &config.images_sitemap_export } else { &config.sitemap_export };
        let segments = o.by_segment && !self.analysis().segments.is_empty();
        let w = self.write_sitemap(images, path)?;
        let (pages, files, at) = (w.pages, w.files, path.display());
        let index = files > 1 || segments;
        Ok(match (images, index) {
            (false, false) => format!("Wrote an XML sitemap of {pages} URLs to {at}"),
            (true, false) => format!("Wrote an images sitemap of {pages} pages to {at}"),
            (false, true) => format!("Wrote an XML sitemap of {pages} URLs in {files} files, listed in {at}"),
            (true, true) => format!("Wrote an images sitemap of {pages} pages in {files} files, listed in {at}"),
        })
    }

    fn update(&mut self, f: impl FnOnce(&mut crawlcraft_core::CrawlConfig), msg: String) -> Result<String, String> {
        let mut c = self.config();
        f(&mut c);
        self.set_config(c);
        Ok(msg)
    }
}
/// Writes a table and says how much was written.
fn write_table(table: &crate::reports::Table, path: &std::path::Path) -> Result<String, String> {
    let n = crate::reports::write(table, Dest::file(path)).map_err(|e| format!("Couldn't write {}: {e}", path.display()))?;
    Ok(format!("Exported {n} rows to {}", path.display()))
}
