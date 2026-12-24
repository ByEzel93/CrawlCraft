//! Multi-Export: several tabs, bulk exports and reports, the sitemaps and the crawl itself, written
//! to one folder in one go.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crawlcraft_core::a11y::RULES;
use crawlcraft_core::segments::Pick;
use crawlcraft_core::{Analysis, FilterId, TabId, Thresholds};
use serde::{Deserialize, Serialize};

use crate::bulk::Bulk;
use crate::crawl_overview::Column;
use crate::export_name::{self, CrawlNames, NameParts};
use crate::google_sheets::{Sending, Table};
use crate::reports::Report;
use crate::session::Session;
use crate::sheet::{Book, Dest, Format};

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
    /// The Custom Crawl Overview's columns, by [`Column::id`] and in their order; without any it isn't written.
    pub overview_columns: Vec<String>,
    pub sitemap: bool,
    pub images_sitemap: bool,
    pub save_crawl: bool,
    pub folder: String,
    /// Writes into the folder itself, over files of the same name; a new folder named after the time otherwise.
    pub overwrite: bool,
    /// Writes into the folder itself too, but adds to the CSV files or Google spreadsheets there: each crawl's rows go under the earlier ones',
    /// with the time it started in front. Other files are replaced.
    pub append: bool,
    /// How each file is named (see [`export_name::TOKENS`]).
    pub pattern: String,
    /// Leaves out exports without a row.
    pub skip_empty: bool,
    /// The kind of file each table goes to.
    pub format: Format,
    /// With Excel and Google Sheets: every table is a sheet of one workbook.
    pub one_workbook: bool,
    /// With Google Sheets: the folder in Google Drive the spreadsheets go to; `/` parts the folders in it.
    pub drive_folder: String,
}

impl Default for MultiExport {
    fn default() -> Self {
        MultiExport {
            tabs: Vec::new(),
            bulk: Vec::new(),
            reports: Vec::new(),
            overview_columns: Vec::new(),
            sitemap: false,
            images_sitemap: false,
            save_crawl: false,
            folder: String::new(),
            overwrite: false,
            append: false,
            pattern: export_name::DEFAULT.into(),
            skip_empty: false,
            format: Format::Csv,
            one_workbook: false,
            drive_folder: DRIVE_FOLDER.into(),
        }
    }
}

/// The Reports menu's overviews, which aren't a [`Report`].
pub const CRAWL_OVERVIEW: &str = "crawl_overview";
pub const ISSUES_OVERVIEW: &str = "issues_overview";
/// The file name of the overview with chosen columns.
const CUSTOM_OVERVIEW: &str = "custom_crawl_overview";

/// The folder in Google Drive, unless another is chosen.
pub const DRIVE_FOLDER: &str = "CrawlCraft";

/// What the one workbook is called, in place of a report's name.
pub const WORKBOOK: &str = "crawlcraft_exports";

fn report_step(id: &str) -> Option<Step> {
    match id {
        CRAWL_OVERVIEW => Some(Step::CrawlOverview),
        ISSUES_OVERVIEW => Some(Step::IssuesOverview),
        _ => Report::from_id(id).map(Step::Report),
    }
}

/// How long a window can wait for Google between two of its pictures.
const A_GLANCE: Duration = Duration::from_millis(15);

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

/// How a chosen export is named among all of them: its kind and its id.
pub const TAB: &str = "tab/";
pub const BULK: &str = "bulk/";
pub const REPORT: &str = "report/";
/// The Custom Crawl Overview, which has columns and no id.
pub const OVERVIEW: &str = "overview";

/// An export that was written: its name among all, and its file or folder.
pub type Written = (String, PathBuf);

impl MultiExport {
    /// The chosen exports an e-mail can bring, by kind and id: those that are CSV tables.
    pub fn attachable(&self) -> Vec<String> {
        if self.format != Format::Csv {
            return Vec::new();
        }
        let of = |kind: &str, ids: &[String]| ids.iter().map(|id| format!("{kind}{id}")).collect::<Vec<_>>();
        let bulk: Vec<String> = self.bulk_once().filter(|id| Bulk::from_id(id).is_none_or(|b| !b.is_files())).cloned().collect();
        let overview = (!self.overview_columns.is_empty()).then(|| OVERVIEW.to_string());
        [of(TAB, &self.tabs), of(BULK, &bulk), of(REPORT, &self.reports)].concat().into_iter().chain(overview).collect()
    }

    /// The bulk exports to write: that of all issues holds those of each kind.
    fn bulk_once(&self) -> impl Iterator<Item = &String> {
        let every_issue = self.bulk.iter().any(|id| Bulk::from_id(id) == Some(Bulk::Issues(None)));
        self.bulk.iter().filter(move |id| !(every_issue && matches!(Bulk::from_id(id), Some(Bulk::Issues(Some(_))))))
    }

    /// Whether nothing is chosen.
    pub fn is_empty(&self) -> bool {
        let lists = [&self.tabs, &self.bulk, &self.reports, &self.overview_columns];
        lists.iter().all(|l| l.is_empty()) && !self.sitemap && !self.images_sitemap && !self.save_crawl
    }

    /// Whether something goes to a folder of this computer. With Google Sheets the tables don't.
    pub fn needs_folder(&self) -> bool {
        let files = self.bulk.iter().any(|id| Bulk::from_id(id).is_some_and(Bulk::is_files));
        self.format != Format::Sheets || files || self.sitemap || self.images_sitemap || self.save_crawl
    }

    fn drive_folders(&self) -> Vec<String> {
        self.drive_folder.split('/').map(str::trim).filter(|f| !f.is_empty()).map(str::to_string).collect()
    }

    /// Why it can't run (in English, for `tr`).
    pub fn errors(&self) -> Vec<&'static str> {
        let mut e = Vec::new();
        if self.folder.trim().is_empty() && self.needs_folder() {
            e.push("Choose a folder for the exports.");
        }
        if self.format == Format::Sheets && self.drive_folders().is_empty() {
            e.push("Name a folder in Google Drive.");
        }
        let pattern = self.pattern.trim();
        if !pattern.is_empty() && !pattern.to_ascii_lowercase().contains(export_name::REPORT) {
            e.push("The file name must hold {report}, or every export would be written to the same file.");
        }
        if self.append && self.format == Format::Xlsx {
            e.push("Rows can't be added to Excel files.");
        }
        if self.append && ["{date}", "{datetime}"].iter().any(|token| pattern.to_ascii_lowercase().contains(token)) {
            e.push("The file name can't hold {date} or {datetime} when rows are added, as every crawl must write to the same file.");
        }
        if self.is_empty() {
            e.push("Choose something to export.");
        }
        e
    }

    /// Everything chosen, by kind and id in the order it is written, and the ids this version doesn't know.
    fn steps(&self, a: &Analysis, th: &Thresholds) -> (VecDeque<(String, Step)>, Vec<String>) {
        let (mut steps, mut unknown) = (VecDeque::new(), Vec::new());
        let other = |step: Step| (String::new(), step);
        steps.extend(self.sitemap.then_some(other(Step::Sitemap(false))));
        steps.extend(self.images_sitemap.then_some(other(Step::Sitemap(true))));
        let mut add = |kind: &str, id: &str, step: Option<Step>| match step {
            Some(s) => steps.push_back((format!("{kind}{id}"), s)),
            None => unknown.push(id.to_string()),
        };
        // Every tab once for the whole crawl, then once for each segment.
        for (pick, segment) in segment_files(a) {
            for id in &self.tabs {
                match tab_of(id, a, th) {
                    Some((tab, filter)) => add(TAB, id, Some(Step::Tab(tab, filter, pick, format!("{}{segment}", tab_file(tab, filter, th, a))))),
                    None if pick == Pick::All => add(TAB, id, None),
                    None => {}
                }
            }
        }
        for id in self.bulk_once() {
            add(BULK, id, Bulk::from_id(id).map(Step::Bulk));
        }
        for id in &self.reports {
            add(REPORT, id, report_step(id));
        }
        let mut columns = Vec::new();
        for id in &self.overview_columns {
            match Column::from_id(id, a, th) {
                Some(c) => columns.push(c),
                None => add(OVERVIEW, id, None),
            }
        }
        steps.extend((!columns.is_empty()).then(|| (OVERVIEW.to_string(), Step::CustomOverview(columns))));
        steps.extend(self.save_crawl.then(|| other(Step::Crawl)));
        (steps, unknown)
    }
}

/// What tab exports are written for, with what each adds to a file's name: the whole crawl, and when there are
/// segments the URLs in none and those of each.
fn segment_files(a: &Analysis) -> Vec<(Pick, String)> {
    let mut out = vec![(Pick::All, String::new())];
    if a.segments.is_empty() {
        return out;
    }
    for (pick, name) in Pick::choices(&a.segments).into_iter().filter(|(pick, _)| *pick != Pick::All) {
        let words: Vec<String> = name.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect();
        let name = format!("_{}", words.join("_"));
        // "A/B" and "a b" would share a file.
        let taken = |name: &str| out.iter().any(|(_, n)| n == name);
        let free = if taken(&name) || words.is_empty() { (2..).map(|n| format!("{name}_{n}")).find(|n| !taken(n)) } else { None };
        out.push((pick, free.unwrap_or(name)));
    }
    out
}

/// A tab export's file, by the filter's label.
fn tab_file(tab: TabId, filter: FilterId, th: &Thresholds, a: &Analysis) -> String {
    format!("{}_{}", tab.id(), crate::bulk::slug(&filter.label_in(tab, th, a)))
}

enum Step {
    /// The pages sitemap, or the images one.
    Sitemap(bool),
    /// A tab's filter in a segment, and its file.
    Tab(TabId, FilterId, Pick, String),
    Bulk(Bulk),
    Report(Report),
    CrawlOverview,
    IssuesOverview,
    CustomOverview(Vec<Column>),
    Crawl,
}

impl Step {
    /// The export's own name and its file's extension: none for a folder, that of `tables` for a table.
    fn file(&self, tables: Format) -> (String, &'static str) {
        let table = tables.extension();
        match self {
            Step::Sitemap(images) => (if *images { "images_sitemap" } else { "sitemap" }.into(), "xml"),
            Step::Tab(.., name) => (name.clone(), table),
            Step::Bulk(b) => (b.id().replace('.', "_"), if b.is_folder() { "" } else { table }),
            Step::Report(r) => (r.id().into(), table),
            Step::CrawlOverview => (CRAWL_OVERVIEW.into(), table),
            Step::IssuesOverview => (ISSUES_OVERVIEW.into(), table),
            Step::CustomOverview(_) => (CUSTOM_OVERVIEW.into(), table),
            Step::Crawl => ("crawl".into(), crate::saved::EXTENSION),
        }
    }

    /// Whether it is made of tables, and not of pages, sitemaps or the crawl.
    fn is_tables(&self) -> bool {
        match self {
            Step::Bulk(b) => !b.is_files(),
            _ => !matches!(self, Step::Sitemap(_) | Step::Crawl),
        }
    }

    /// The segment it is about.
    fn pick(&self) -> Pick {
        if let Step::Tab(_, _, pick, _) = self { *pick } else { Pick::All }
    }

    /// Writes it; returns how many rows, files or URLs.
    fn write(&self, s: &mut Session, to: Dest<'_>, overwrite: bool) -> Result<usize, String> {
        match self {
            Step::Sitemap(images) => s.write_sitemap(*images, to.path).map(|w| w.pages),
            Step::Tab(tab, filter, ..) => s.write_tab(*tab, *filter, to),
            Step::Bulk(b) => s.write_bulk(*b, to, overwrite),
            Step::Report(r) => s.write_report(*r, to),
            Step::CrawlOverview => s.write_crawl_overview(to),
            Step::IssuesOverview => s.write_issues_overview(to),
            Step::CustomOverview(columns) => s.write_custom_overview(columns, to),
            Step::Crawl => s.save_crawl(to.path),
        }
    }
}

/// Where in Google Drive the tables go.
struct Drive {
    folders: Vec<String>,
    /// The one spreadsheet all of them go to.
    one: Option<String>,
    /// Whether other exports go to the folder.
    and_folder: bool,
}

/// A Multi-Export under way. Each [`Run::step`] writes one export, so a window can show progress.
pub struct Run {
    steps: VecDeque<(String, Step)>,
    /// Where the exports go.
    pub folder: PathBuf,
    pattern: String,
    overwrite: bool,
    /// When the crawl started, to add rows to the files there are.
    add: Option<String>,
    skip_empty: bool,
    pub(crate) format: Format,
    /// The workbook all tables go to, written after the last export.
    book: Option<RefCell<Book>>,
    /// The tables on their way to Google, and where to.
    sheets: Option<(Sending, Drive)>,
    crawl: CrawlNames,
    pub total: usize,
    pub written: usize,
    /// The files and folders of what was written.
    pub files: Vec<Written>,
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
        let in_place = m.overwrite || m.append;
        let mut drive = Drive { folders: m.drive_folders(), one: None, and_folder: m.needs_folder() };
        if !in_place {
            let new = now.format("%Y.%m.%d.%H.%M.%S").to_string();
            folder.push(&new);
            drive.folders.push(new);
        }
        if m.needs_folder() {
            std::fs::create_dir_all(&folder).map_err(|e| format!("Couldn't write {}: {e}", folder.display()))?;
        }
        let (steps, unknown) = m.steps(&s.analysis(), &s.config().thresholds);
        let crawl = s.names();
        let add = m.append.then(|| crawl.started.format("%Y-%m-%d %H:%M:%S").to_string());
        let sheets = match m.format {
            Format::Sheets => {
                drive.one = m.one_workbook.then(|| export_name::file_name(&m.pattern, &NameParts { report: WORKBOOK, crawl: &crawl }, ""));
                Some((Sending::start(&s.config(), add.clone())?, drive))
            }
            _ => None,
        };
        let failed: Vec<_> = unknown.into_iter().map(|id| (id, "This version doesn't have this export".to_string())).collect();
        Ok(Run {
            total: steps.len() + failed.len(),
            steps,
            folder,
            pattern: m.pattern.clone(),
            overwrite: in_place,
            add,
            skip_empty: m.skip_empty,
            format: m.format,
            book: (m.one_workbook && m.format == Format::Xlsx).then(|| RefCell::new(Book::new(m.skip_empty))),
            sheets,
            crawl,
            written: 0,
            files: Vec::new(),
            empty: 0,
            failed,
        })
    }

    /// How many exports are done with, whatever came of them.
    pub fn done(&self) -> usize {
        self.total - self.steps.len() - self.sheets.as_ref().map_or(0, |(s, _)| s.left)
    }

    /// Writes the next export; false when there is none left and all are sent.
    pub fn step(&mut self, s: &mut Session) -> bool {
        self.hear(if self.steps.is_empty() { A_GLANCE } else { Duration::ZERO });
        let Some((id, step)) = self.steps.pop_front() else { return self.sheets.as_ref().is_some_and(|(s, _)| s.left > 0) };
        let (report, ext) = step.file(self.format);
        let waiting = self.sheets.as_ref().filter(|_| step.is_tables()).map(|(s, _)| s.waiting.clone());
        let path = self.path(waiting.as_ref().unwrap_or(&self.folder), &report, ext);
        // A sheet is named after the export alone.
        let sheet = PathBuf::from(format!("{report}.{ext}"));
        let book = self.book.as_ref().filter(|_| step.is_tables());
        let to = Dest { path: if book.is_some() { &sheet } else { &path }, format: self.format, book, add: self.add.as_deref() };
        // One that only gets no row this time keeps those of the crawls before.
        let kept = to.add.is_some() && path.is_file();
        // Whichever segment is shown.
        match s.in_segment(step.pick(), |s| step.write(s, to, self.overwrite)) {
            Ok(0) if self.skip_empty && (to.book.is_some() || kept) => self.empty += 1,
            Ok(0) if self.skip_empty => {
                self.empty += 1;
                // What was just written holds headings at most. A folder goes only when nothing is in it.
                let _ = if path.is_dir() { std::fs::remove_dir(&path) } else { std::fs::remove_file(&path) };
            }
            Ok(_) if waiting.is_some() => self.send(report, &path),
            Ok(_) => {
                self.written += 1;
                if to.book.is_none() {
                    self.files.push((id, path));
                }
            }
            Err(e) => self.failed.push((report, e)),
        }
        if self.steps.is_empty()
            && let Some(book) = &self.book
        {
            let path = self.path(&self.folder, WORKBOOK, Format::Xlsx.extension());
            if let Err(e) = book.borrow_mut().save(&path) {
                self.failed.push((WORKBOOK.into(), format!("Couldn't write {}: {e}", path.display())));
            }
        }
        true
    }

    /// Sends the table at `path`, or the tables in it, to Google.
    fn send(&mut self, report: String, path: &Path) {
        let Some((sending, drive)) = &mut self.sheets else { return };
        let stem = |p: &Path| p.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let to = |names: &[String]| [&drive.folders[..], drive.one.as_slice(), if drive.one.is_none() { names } else { &[] }].concat();
        let tables = if path.is_dir() {
            let folder = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let mut files: Vec<PathBuf> = std::fs::read_dir(path).into_iter().flatten().flatten().map(|f| f.path()).collect();
            files.sort();
            files.into_iter().map(|file| Table { name: stem(&file), to: to(&[folder.clone(), stem(&file)]), file }).collect()
        } else {
            vec![Table { name: report.clone(), to: to(&[stem(path)]), file: path.into() }]
        };
        sending.send(report, tables);
    }

    /// Takes in what became of the exports sent to Google, waiting for the first at most this long.
    fn hear(&mut self, wait: Duration) {
        let Some((sending, _)) = &mut self.sheets else { return };
        let mut next = sending.next(wait);
        while let Some((report, sent)) = next {
            match sent {
                Ok(()) => self.written += 1,
                Err(why) => self.failed.push((report, why)),
            }
            next = sending.next(Duration::ZERO);
        }
    }

    fn path(&self, folder: &Path, report: &str, ext: &str) -> PathBuf {
        folder.join(export_name::file_name(&self.pattern, &NameParts { report, crawl: &self.crawl }, ext))
    }

    /// What came of it, in a sentence.
    pub fn summary(&self) -> String {
        let folder = self.folder.display();
        let mut text = match &self.sheets {
            // The sitemaps, pages and the crawl went to the folder.
            Some((_, drive)) if drive.and_folder => format!("Wrote {} exports to Google Drive ({}) and {folder}", self.written, drive.folders.join("/")),
            Some((_, drive)) => format!("Wrote {} exports to Google Drive ({})", self.written, drive.folders.join("/")),
            None => format!("Wrote {} exports to {folder}", self.written),
        };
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
        self.multi_export_run(m).map(|run| run.summary())
    }

    /// As [`Session::multi_export`], for who needs to know what was written and what couldn't be.
    pub fn multi_export_run(&mut self, m: &MultiExport) -> Result<Run, String> {
        let mut run = Run::new(self, m)?;
        while run.step(self) {}
        if run.written == 0 && !run.failed.is_empty() { Err(run.summary()) } else { Ok(run) }
    }
}
