//! Multi-Export: several tabs, bulk exports and reports, the sitemaps and the crawl itself, written
//! to one folder in one go.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};

use crawlcraft_core::a11y::RULES;
use crawlcraft_core::{Analysis, FilterId, TabId, Thresholds};
use serde::{Deserialize, Serialize};

use crate::bulk::Bulk;
use crate::export_name::{self, CrawlNames, NameParts};
use crate::reports::Report;
use crate::session::Session;

/// What to export, and where to. Exports are kept by id, so a list saved by another version opens.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MultiExport {
    /// Tabs and their filters, as [`tab_of`] reads them.
    pub tabs: Vec<String>,
    /// Bulk exports, by [`Bulk::id`].
    pub bulk: Vec<String>,
    /// Reports, by [`Report::id`], and the two overviews.
    pub reports: Vec<String>,
    pub sitemap: bool,
    pub images_sitemap: bool,
    pub save_crawl: bool,
    pub folder: String,
    /// Writes into the folder itself, over files of the same name; a new folder named after the time otherwise.
    pub overwrite: bool,
    /// How each file is named (see [`export_name::TOKENS`]).
    pub pattern: String,
    /// Leaves out exports without a row.
    pub skip_empty: bool,
}

impl Default for MultiExport {
    fn default() -> Self {
        MultiExport {
            tabs: Vec::new(),
            bulk: Vec::new(),
            reports: Vec::new(),
            sitemap: false,
            images_sitemap: false,
            save_crawl: false,
            folder: String::new(),
            overwrite: false,
            pattern: export_name::DEFAULT.into(),
            skip_empty: false,
        }
    }
}

/// The Reports menu's overviews, which aren't a [`Report`].
pub const CRAWL_OVERVIEW: &str = "crawl_overview";
pub const ISSUES_OVERVIEW: &str = "issues_overview";

fn report_step(id: &str) -> Option<Step> {
    match id {
        CRAWL_OVERVIEW => Some(Step::CrawlOverview),
        ISSUES_OVERVIEW => Some(Step::IssuesOverview),
        _ => Report::from_id(id).map(Step::Report),
    }
}

/// Whether `id` can be one of [`MultiExport::reports`].
pub fn is_report(id: &str) -> bool {
    report_step(id).is_some()
}

/// The name a tab's filter is kept by.
pub fn tab_id(tab: TabId, filter: FilterId) -> String {
    // An accessibility rule by its id: its number changes when others are added.
    if let FilterId::A11yRule(i) = filter
        && let Some(rule) = RULES.get(usize::from(i))
    {
        return format!("{}:{}", tab.id(), rule.id);
    }
    format!("{}:{filter:?}", tab.id())
}

/// The tab and filter that `id` names, if they are there: by [`tab_id`], by the filter's label
/// (`page_titles:Missing`), or a tab alone for all of it.
pub fn tab_of(id: &str, a: &Analysis, th: &Thresholds) -> Option<(TabId, FilterId)> {
    let (tab, name) = id.split_once(':').unwrap_or((id, "All"));
    let tab = TabId::from_id(tab).filter(|t| t.supported())?;
    let filters = tab.filters_in(a);
    // 0.1.9 and before kept an accessibility rule by its number.
    let by_id = filters.iter().find(|f| tab_id(tab, **f) == format!("{}:{name}", tab.id()) || format!("{f:?}") == name);
    by_id.or_else(|| filters.iter().find(|f| f.label_in(tab, th, a).eq_ignore_ascii_case(name.trim()))).map(|f| (tab, *f))
}

impl MultiExport {
    /// Whether nothing is chosen.
    pub fn is_empty(&self) -> bool {
        self.tabs.is_empty() && self.bulk.is_empty() && self.reports.is_empty() && !self.sitemap && !self.images_sitemap && !self.save_crawl
    }

    /// Why it can't run (in English, for `tr`).
    pub fn errors(&self) -> Vec<&'static str> {
        let mut e = Vec::new();
        if self.folder.trim().is_empty() {
            e.push("Choose a folder for the exports.");
        }
        let pattern = self.pattern.trim();
        if !pattern.is_empty() && !pattern.to_ascii_lowercase().contains(export_name::REPORT) {
            e.push("The file name must hold {report}, or every export would be written to the same file.");
        }
        if self.is_empty() {
            e.push("Choose something to export.");
        }
        e
    }

    /// Everything chosen, in the order it is written, and the ids this version doesn't know.
    fn steps(&self, a: &Analysis, th: &Thresholds) -> (VecDeque<Step>, Vec<String>) {
        let (mut steps, mut unknown) = (VecDeque::new(), Vec::new());
        steps.extend(self.sitemap.then_some(Step::Sitemap(false)));
        steps.extend(self.images_sitemap.then_some(Step::Sitemap(true)));
        let mut add = |id: &str, step: Option<Step>| match step {
            Some(s) => steps.push_back(s),
            None => unknown.push(id.to_string()),
        };
        for id in &self.tabs {
            add(id, tab_of(id, a, th).map(|(tab, filter)| Step::Tab(tab, filter, tab_file(tab, filter, th, a))));
        }
        // The export of all issues holds those of each kind.
        let every_issue = self.bulk.iter().any(|id| Bulk::from_id(id) == Some(Bulk::Issues(None)));
        let repeated = |id: &str| every_issue && matches!(Bulk::from_id(id), Some(Bulk::Issues(Some(_))));
        for id in self.bulk.iter().filter(|id| !repeated(id)) {
            add(id, Bulk::from_id(id).map(Step::Bulk));
        }
        for id in &self.reports {
            add(id, report_step(id));
        }
        steps.extend(self.save_crawl.then_some(Step::Crawl));
        (steps, unknown)
    }
}

/// A tab export's file, by the filter's label.
fn tab_file(tab: TabId, filter: FilterId, th: &Thresholds, a: &Analysis) -> String {
    format!("{}_{}", tab.id(), crate::bulk::slug(&filter.label_in(tab, th, a)))
}

enum Step {
    /// The pages sitemap, or the images one.
    Sitemap(bool),
    Tab(TabId, FilterId, String),
    Bulk(Bulk),
    Report(Report),
    CrawlOverview,
    IssuesOverview,
    Crawl,
}

impl Step {
    /// The export's own name and its file's extension (none for a folder).
    fn file(&self) -> (String, &'static str) {
        match self {
            Step::Sitemap(images) => (if *images { "images_sitemap" } else { "sitemap" }.into(), "xml"),
            Step::Tab(_, _, name) => (name.clone(), "csv"),
            Step::Bulk(b) => (b.id().replace('.', "_"), if b.is_folder() { "" } else { "csv" }),
            Step::Report(r) => (r.id().into(), "csv"),
            Step::CrawlOverview => (CRAWL_OVERVIEW.into(), "csv"),
            Step::IssuesOverview => (ISSUES_OVERVIEW.into(), "csv"),
            Step::Crawl => ("crawl".into(), crate::saved::EXTENSION),
        }
    }

    /// Writes it to `path`; returns how many rows, files or URLs.
    fn write(&self, s: &mut Session, path: &Path, overwrite: bool) -> Result<usize, String> {
        match self {
            Step::Sitemap(images) => s.write_sitemap(*images, path).map(|w| w.pages),
            Step::Tab(tab, filter, _) => s.write_tab(*tab, *filter, path),
            Step::Bulk(b) => s.write_bulk(*b, path, overwrite),
            Step::Report(r) => s.write_report(*r, path),
            Step::CrawlOverview => s.write_crawl_overview(path),
            Step::IssuesOverview => s.write_issues_overview(path),
            Step::Crawl => s.save_crawl(path),
        }
    }
}

/// A Multi-Export under way. Each [`Run::step`] writes one export, so a window can show progress.
pub struct Run {
    steps: VecDeque<Step>,
    /// Where the exports go.
    pub folder: PathBuf,
    pattern: String,
    overwrite: bool,
    skip_empty: bool,
    crawl: CrawlNames,
    pub total: usize,
    pub written: usize,
    /// Exports without a row, left out.
    pub empty: usize,
    /// What couldn't be written, each with the reason.
    pub failed: Vec<(String, String)>,
}

impl Run {
    /// Checks `m` and makes its folder.
    pub fn new(s: &mut Session, m: &MultiExport) -> Result<Run, String> {
        if let Some(e) = m.errors().first() {
            return Err((*e).into());
        }
        let now = chrono::Local::now();
        let mut folder = PathBuf::from(m.folder.trim());
        if !m.overwrite {
            folder.push(now.format("%Y.%m.%d.%H.%M.%S").to_string());
        }
        std::fs::create_dir_all(&folder).map_err(|e| format!("Couldn't write {}: {e}", folder.display()))?;
        let (steps, unknown) = m.steps(&s.analysis(), &s.config().thresholds);
        let failed: Vec<_> = unknown.into_iter().map(|id| (id, "This version doesn't have this export".to_string())).collect();
        Ok(Run {
            total: steps.len() + failed.len(),
            steps,
            folder,
            pattern: m.pattern.clone(),
            overwrite: m.overwrite,
            skip_empty: m.skip_empty,
            crawl: s.names(),
            written: 0,
            empty: 0,
            failed,
        })
    }

    /// How many exports are done with, whatever came of them.
    pub fn done(&self) -> usize {
        self.total - self.steps.len()
    }

    /// Writes the next export; false when there is none left.
    pub fn step(&mut self, s: &mut Session) -> bool {
        let Some(step) = self.steps.pop_front() else { return false };
        let (report, ext) = step.file();
        let parts = NameParts { report: &report, crawl: &self.crawl };
        let path = self.folder.join(export_name::file_name(&self.pattern, &parts, ext));
        match step.write(s, &path, self.overwrite) {
            Ok(0) if self.skip_empty => {
                self.empty += 1;
                // What was just written holds headings at most. A folder goes only when nothing is in it.
                let _ = if path.is_dir() { std::fs::remove_dir(&path) } else { std::fs::remove_file(&path) };
            }
            Ok(_) => self.written += 1,
            Err(e) => self.failed.push((report, e)),
        }
        true
    }

    /// What came of it, in a sentence.
    pub fn summary(&self) -> String {
        let mut text = format!("Wrote {} exports to {}", self.written, self.folder.display());
        if self.empty > 0 {
            text.push_str(&format!(", empty ones left out: {}", self.empty));
        }
        if let Some((name, why)) = self.failed.first() {
            text.push_str(&format!(", failed: {} ({name}: {why})", self.failed.len()));
        }
        text
    }
}

impl Session {
    /// Runs the whole of `m`. It fails only when nothing could be written.
    pub fn multi_export(&mut self, m: &MultiExport) -> Result<String, String> {
        let mut run = Run::new(self, m)?;
        while run.step(self) {}
        if run.written == 0 && !run.failed.is_empty() { Err(run.summary()) } else { Ok(run.summary()) }
    }
}
