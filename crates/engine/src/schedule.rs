//! Scheduled crawls (File › Scheduling). Each task is a file in the app folder; an entry of the
//! system's scheduler ([`crate::scheduler`]) starts CrawlCraft with it at its time. A headless run
//! crawls without a window, saves the crawl in the library and writes the chosen exports; each
//! run is written down in the history.

use std::path::{Path, PathBuf};

use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, Timelike};
use serde::{Deserialize, Serialize};

use crawlcraft_core::CrawlConfig;
use crawlcraft_core::changes::{Check, CompareOptions};

use crate::library::Compared;

use crate::Command;
use crate::crawl_comparison::{Comparison, Side};
use crate::headless::{self, Going, Note, Pause};
use crate::library::Entry;
use crate::multi::MultiExport;
use crate::session::{CrawlMode, Session, SpiderState};
use crate::sheet::Format;

/// The tasks' folder, in the app folder.
pub const FOLDER: &str = "scheduling";
const HISTORY: &str = "history.json";
const EXTENSION: &str = "json";
/// How a task's start and the history's times are written.
pub const TIME: &str = "%Y-%m-%d %H:%M";
pub const STAMP: &str = "%Y-%m-%d %H:%M:%S";

/// How often a task runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Interval {
    #[default]
    Once,
    Daily,
    Weekly,
    Monthly,
}

impl Interval {
    pub const ALL: [Interval; 4] = [Interval::Once, Interval::Daily, Interval::Weekly, Interval::Monthly];

    pub fn label(self) -> &'static str {
        match self {
            Interval::Once => "Once",
            Interval::Daily => "Daily",
            Interval::Weekly => "Weekly",
            Interval::Monthly => "Monthly",
        }
    }
}

/// What a task crawls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    #[default]
    Spider,
    List,
}

impl Mode {
    pub const ALL: [Mode; 2] = [Mode::Spider, Mode::List];

    pub fn label(self) -> &'static str {
        match self {
            Mode::Spider => "Spider",
            Mode::List => "List",
        }
    }
}

/// Where a list crawl's URLs come from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ListSource {
    #[default]
    File,
    Sitemap,
    GoogleSheet,
}

impl ListSource {
    pub const ALL: [ListSource; 3] = [ListSource::File, ListSource::Sitemap, ListSource::GoogleSheet];

    pub fn label(self) -> &'static str {
        match self {
            ListSource::File => "File",
            ListSource::Sitemap => "Sitemap URL",
            ListSource::GoogleSheet => "Google Sheet",
        }
    }
}

/// An API a task asks about the crawled pages, with the settings of its configuration.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Api {
    Analytics,
    SearchConsole,
    PageSpeed,
    Majestic,
    Ahrefs,
    Moz,
}

impl Api {
    pub const ALL: [Api; 6] = [Api::Analytics, Api::SearchConsole, Api::PageSpeed, Api::Majestic, Api::Ahrefs, Api::Moz];

    pub fn label(self) -> &'static str {
        match self {
            Api::Analytics => "Google Analytics 4",
            Api::SearchConsole => "Google Search Console",
            Api::PageSpeed => "PageSpeed Insights",
            Api::Majestic => "Majestic",
            Api::Ahrefs => "Ahrefs",
            Api::Moz => "Moz",
        }
    }

    /// Switches it on in `c`.
    pub fn switch_on(self, c: &mut CrawlConfig) {
        match self {
            Api::Analytics => c.analytics.enabled = true,
            Api::SearchConsole => c.search_console.enabled = true,
            Api::PageSpeed => c.pagespeed.enabled = true,
            Api::Majestic => c.majestic.enabled = true,
            Api::Ahrefs => c.ahrefs.enabled = true,
            Api::Moz => c.moz.enabled = true,
        }
    }
}

/// A scheduled crawl.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Task {
    /// Its file's name, and its system entry's.
    pub id: String,
    pub name: String,
    /// The library project its crawls go in; none when empty.
    pub project: String,
    pub description: String,
    /// The first run, local time.
    pub start: NaiveDateTime,
    pub interval: Interval,
    pub enabled: bool,
    /// Crawls without a window; exports need it.
    pub headless: bool,
    pub mode: Mode,
    pub source: ListSource,
    /// The start URL, the list file, or the sitemap's or the Google Sheet's URL.
    pub seed: String,
    /// A configuration profile saved from the window; the default configuration when empty.
    pub config: String,
    /// Uses the sites' passwords and logins that are remembered.
    pub log_in: bool,
    pub apis: Vec<Api>,
    /// What a headless run writes when it's done; nothing when no folder is set.
    pub exports: MultiExport,
    /// Compares each crawl with the project's one before it; the tables go with the exports.
    pub compare: bool,
    /// The crawl library the crawls are saved in.
    pub library: String,
    /// Who is sent an e-mail when a headless run is done, with commas between them; nobody when empty.
    pub emails: String,
    /// The exports that e-mail brings, by kind and id as [`MultiExport::attachable`] names them.
    pub attachments: Vec<String>,
    /// The program its system entry starts; empty when that isn't known.
    pub program: PathBuf,
}

impl Default for Task {
    fn default() -> Self {
        Task {
            id: String::new(),
            name: String::new(),
            project: String::new(),
            description: String::new(),
            start: NaiveDateTime::default(),
            interval: Interval::default(),
            enabled: true,
            headless: true,
            mode: Mode::default(),
            source: ListSource::default(),
            seed: String::new(),
            config: String::new(),
            log_in: true,
            apis: Vec::new(),
            exports: MultiExport::default(),
            compare: false,
            library: String::new(),
            emails: String::new(),
            attachments: Vec::new(),
            program: PathBuf::new(),
        }
    }
}

impl Task {
    /// A new task, first run at the next whole hour.
    pub fn new(now: NaiveDateTime) -> Task {
        let hour = now.with_minute(0).and_then(|t| t.with_second(0)).and_then(|t| t.with_nanosecond(0)).unwrap_or(now) + Duration::hours(1);
        Task { id: crate::library::new_id(), name: "New Task".into(), start: hour, ..Task::default() }
    }

    /// What is wrong with it, in words; nothing when it can run.
    pub fn problems(&self) -> Vec<String> {
        let mut all = Vec::new();
        if self.name.trim().is_empty() {
            all.push("The task has no name".to_string());
        }
        let seed = self.seed.trim();
        let is_url = url::Url::parse(seed).is_ok_and(|u| matches!(u.scheme(), "http" | "https"));
        match (self.mode, self.source) {
            (Mode::Spider, _) | (Mode::List, ListSource::Sitemap) if !is_url => all.push(format!("Crawl seed: {seed}")),
            (Mode::List, ListSource::GoogleSheet) if !crate::google_sheets::is_address(seed) => all.push(format!("Crawl seed: {seed}")),
            (Mode::List, ListSource::File) if !Path::new(seed).is_file() => all.push(format!("Crawl seed: {seed}")),
            _ => {}
        }
        if !self.config.is_empty() && !Path::new(&self.config).is_file() {
            all.push(format!("Crawl config: {}", self.config));
        }
        if self.exports_wanted() {
            all.extend(self.exports.errors().into_iter().map(|e| format!("Exports: {e}")));
        }
        // The comparison is files, also when the exports go to Google Sheets.
        if self.compare && (self.project.trim().is_empty() || !self.exports_wanted() || self.exports.folder.trim().is_empty()) {
            all.push("Auto Compare Crawls needs a headless task with a project name and a folder for its exports".to_string());
        }
        if self.emails_wanted() {
            match crate::mail::addresses(&self.emails) {
                Err(e) => all.push(format!("Notifications: {e}")),
                Ok(to) if to.is_empty() => all.push(format!("Notifications: {}", self.emails.trim())),
                Ok(_) => {}
            }
        }
        all
    }

    /// Whether its system entry starts a program that is gone, such as a CrawlCraft that was moved.
    pub fn lost(&self) -> bool {
        self.enabled && !self.program.as_os_str().is_empty() && !self.program.exists()
    }

    /// Whether a run writes exports.
    pub fn exports_wanted(&self) -> bool {
        let to_google = self.exports.format == Format::Sheets && !self.exports.is_empty();
        self.headless && (to_google || !self.exports.folder.trim().is_empty())
    }

    /// Whether a run sends an e-mail.
    pub fn emails_wanted(&self) -> bool {
        self.headless && !self.emails.trim().is_empty()
    }

    /// When it runs next after `now`; none when it won't again.
    pub fn next_run(&self, now: NaiveDateTime) -> Option<NaiveDateTime> {
        if !self.enabled {
            return None;
        }
        let start = self.start;
        if start > now {
            return Some(start);
        }
        let at = |d: NaiveDate| d.and_time(start.time());
        match self.interval {
            Interval::Once => None,
            Interval::Daily => {
                let today = at(now.date());
                Some(if today > now { today } else { today + Duration::days(1) })
            }
            Interval::Weekly => {
                let ahead = (i64::from(start.weekday().num_days_from_monday()) - i64::from(now.weekday().num_days_from_monday())).rem_euclid(7);
                let day = at(now.date() + Duration::days(ahead));
                Some(if day > now { day } else { day + Duration::days(7) })
            }
            // The months without the start's day are skipped, as the system schedulers do.
            Interval::Monthly => (0..=12).find_map(|n| {
                let first = now.date().with_day(1)?.checked_add_months(chrono::Months::new(n))?;
                let day = at(first.with_day(start.day())?);
                (day > now).then_some(day)
            }),
        }
    }
}

/// The tasks' folder in `app`.
pub fn folder(app: &Path) -> PathBuf {
    app.join(FOLDER)
}

/// Task `id`'s file in `dir`.
pub fn file(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("{id}.{EXTENSION}"))
}

/// The files of the tasks in `dir`.
fn files(dir: &Path) -> impl Iterator<Item = PathBuf> {
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path());
    entries.filter(|p| p.extension().is_some_and(|x| x == EXTENSION) && p.file_name().is_some_and(|n| n != HISTORY))
}

/// The tasks in `dir` that can't be read: the id of each, and why.
pub fn unreadable(dir: &Path) -> Vec<(String, String)> {
    let id = |p: &Path| p.file_stem().and_then(|s| s.to_str()).filter(|s| crate::library::valid_id(s)).map(str::to_string);
    files(dir).filter_map(|p| Some((id(&p)?, read(&p).err()?))).collect()
}

/// Every task in `dir`, by name; files that aren't tasks are left out.
pub fn list(dir: &Path) -> Vec<Task> {
    let mut all: Vec<Task> = files(dir).filter_map(|p| read(&p).ok()).collect();
    all.sort_by_cached_key(|t| (t.name.to_lowercase(), t.id.clone()));
    all
}

/// The task in `path`.
pub fn read(path: &Path) -> Result<Task, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("Couldn't read {}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{} isn't a scheduled task: {e}", path.display()))
}

/// Writes `task` to its file in `dir`; returns the file.
pub fn save(dir: &Path, task: &Task) -> Result<PathBuf, String> {
    if !crate::library::valid_id(&task.id) {
        return Err(format!("`{}` isn't a task id", task.id));
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("Couldn't create {}: {e}", dir.display()))?;
    let path = file(dir, &task.id);
    let text = serde_json::to_string_pretty(task).map_err(|e| e.to_string())?;
    crate::session::replace_file(&path, |f| std::io::Write::write_all(f, text.as_bytes())).map_err(|e| format!("Couldn't write {}: {e}", path.display()))?;
    Ok(path)
}

/// Removes task `id`'s file.
pub fn remove(dir: &Path, id: &str) -> Result<(), String> {
    let path = file(dir, id);
    match std::fs::remove_file(&path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("Couldn't delete {}: {e}", path.display())),
        _ => Ok(()),
    }
}

/// How a run ended, or that it hasn't.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    #[default]
    Running,
    Success,
    /// Done, with something left undone.
    Warning,
    Error,
}

/// One run of a task, in the history.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Run {
    pub task: String,
    pub name: String,
    pub project: String,
    /// Local time, "YYYY-MM-DD HH:MM:SS".
    pub start: String,
    pub end: Option<String>,
    pub outcome: Outcome,
    pub message: String,
    /// The process that runs it, to tell a run that was cut short.
    pub process: u32,
    /// Its crawl was paused on request, and can be resumed.
    pub paused: bool,
}

/// What the history says of a run whose process ended without a word.
pub const CUT_SHORT: &str = "The task ended unexpectedly";

/// What it says of one that was asked to pause.
pub const PAUSED: &str = "Paused on request, so nothing was exported or e-mailed. File › Crawls can resume the crawl";
pub const PAUSED_WITH_ACTIONS: &str = "Paused on request. What could be exported or e-mailed has what was crawled so far. File › Crawls can resume the crawl";

/// The file a run holds locked for as long as it goes on.
fn run_lock(dir: &Path, run: &Run) -> PathBuf {
    let start: String = run.start.chars().filter(char::is_ascii_digit).collect();
    dir.join(format!(".{}-{start}-{}.run", run.task, run.process))
}

/// Marks `run` as going on, until the file is dropped or its process ends.
fn hold_run(dir: &Path, run: &Run) -> Option<std::fs::File> {
    std::fs::create_dir_all(dir).ok()?;
    headless::take(&run_lock(dir, run))
}

/// Whether nobody holds the lock of `run` any more. When that can't be told, it counts as held.
fn abandoned(dir: &Path, run: &Run) -> bool {
    headless::is_free(&run_lock(dir, run))
}

/// Ends the runs in the history that are written down as running, but whose process is gone.
pub fn end_cut_short(dir: &Path) -> Result<(), String> {
    let cut = |r: &Run| r.outcome == Outcome::Running && abandoned(dir, r);
    if !history(dir).iter().any(cut) {
        return Ok(());
    }
    change_history(dir, |all| {
        for r in all.iter_mut().filter(|r| cut(r)) {
            (r.outcome, r.message) = (Outcome::Error, CUT_SHORT.into());
            let _ = std::fs::remove_file(run_lock(dir, r));
        }
    })
}

/// Whether task `id` is being run now.
pub fn running(dir: &Path, id: &str) -> bool {
    history(dir).iter().any(|r| r.task == id && r.outcome == Outcome::Running && !abandoned(dir, r))
}

/// The runs in `dir`, oldest first.
pub fn history(dir: &Path) -> Vec<Run> {
    std::fs::read_to_string(dir.join(HISTORY)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// Changes the history and writes it back. One process at a time does, so no run is lost.
fn change_history(dir: &Path, f: impl FnOnce(&mut Vec<Run>)) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("Couldn't create {}: {e}", dir.display()))?;
    // Where files can't be locked, the history is written all the same.
    let turn = std::fs::File::create(dir.join(".history.lock"));
    let _ = turn.as_ref().map(std::fs::File::lock);
    let mut all = history(dir);
    f(&mut all);
    let text = serde_json::to_string_pretty(&all).map_err(|e| e.to_string())?;
    let path = dir.join(HISTORY);
    crate::session::replace_file(&path, |file| std::io::Write::write_all(file, text.as_bytes())).map_err(|e| format!("Couldn't write {}: {e}", path.display()))
}

/// Writes down `run`, in place of what was written when it began. One that has ended stays.
pub fn record(dir: &Path, run: &Run) -> Result<(), String> {
    change_history(dir, |all| {
        all.retain(|r| r.end.is_some() || !(r.task == run.task && r.start == run.start && r.process == run.process));
        all.push(run.clone());
    })
}

/// Empties the history.
pub fn clear_history(dir: &Path) -> Result<(), String> {
    change_history(dir, Vec::clear)
}

/// Runs the task in `path` without a window: crawls, saves the crawl in the library (in the
/// task's project), writes the exports, and writes the run down in the history of the task's
/// folder. A task that runs once is switched off after. Asked to pause, it saves the crawl so
/// that [`resume_headless`] goes on with it.
pub fn run_headless(path: &Path) -> Run {
    let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
    let task = read(path);
    let unread = || Task { name: path.display().to_string(), ..Task::default() };
    let who = task.as_ref().map_or_else(|_| unread(), Task::clone);
    recorded(Some(&dir), &who, || {
        let t = task?;
        let done = crawl(&t, Some(&dir), None);
        // As it is now: a task deleted meanwhile stays deleted.
        if let Some(now) = read(path).ok().filter(|_| t.interval == Interval::Once) {
            let _ = save(&dir, &Task { enabled: false, ..now });
            let _ = crate::scheduler::unregister(&t.id);
        }
        done
    })
}

/// Goes on without a window with the paused crawl `id` of the library in `library`: with the
/// exports and the e-mail of the task it was started for, if any, whose history has this run too.
pub fn resume_headless(library: &Path, id: &str) -> Run {
    let (task, tasks) = headless::note(library, id).map_or((None, None), |n| (n.task, n.tasks));
    let task = Task { library: library.display().to_string(), ..task.unwrap_or_default() };
    recorded(tasks.as_deref(), &task, || crawl(&task, tasks.as_deref(), Some(id)))
}

/// Does `work`, a run of `task`, and writes it down in the history in `dir`, if there is one.
fn recorded(dir: Option<&Path>, task: &Task, work: impl FnOnce() -> Result<Done, String>) -> Run {
    let now = || chrono::Local::now().naive_local();
    let (id, name, project) = (task.id.clone(), task.name.clone(), task.project.clone());
    let mut run = Run { task: id, name, project, start: stamp(now()), process: std::process::id(), ..Run::default() };
    let held = dir.and_then(|dir| {
        let _ = end_cut_short(dir);
        let held = hold_run(dir, &run);
        let _ = record(dir, &run);
        held
    });
    (run.outcome, run.message) = match work() {
        Ok(done) => {
            run.paused = done.paused.is_some();
            let paused = done.paused.map(|how| if how == Pause::Only { PAUSED } else { PAUSED_WITH_ACTIONS });
            let outcome = if done.left.is_empty() { Outcome::Success } else { Outcome::Warning };
            (outcome, paused.map(str::to_string).into_iter().chain(done.left).collect::<Vec<_>>().join("; "))
        }
        Err(why) => (Outcome::Error, why),
    };
    run.end = Some(stamp(now()));
    if let Some(dir) = dir {
        let _ = record(dir, &run);
        if held.is_some() {
            drop(held);
            let _ = std::fs::remove_file(run_lock(dir, &run));
        }
    }
    run
}

/// How a crawl went that didn't fail: what was left undone, and whether it was paused.
#[derive(Default)]
struct Done {
    left: Vec<String>,
    paused: Option<Pause>,
}

/// The configuration `task` crawls with. A saved crawl has its own, but for the APIs.
fn config_of(task: &Task, saved: bool) -> Result<CrawlConfig, String> {
    let mut c = match task.config.as_str() {
        _ if saved => CrawlConfig::default(),
        "" => CrawlConfig::default(),
        file => std::fs::read_to_string(file).map_err(|e| format!("Couldn't read {file}: {e}")).and_then(|t| CrawlConfig::from_json(&t))?,
    };
    for api in &task.apis {
        api.switch_on(&mut c);
    }
    Ok(c)
}

/// Starts the crawl of `task` in `s`.
fn start(s: &mut Session, task: &Task) -> Result<(), String> {
    let seed = task.seed.trim().to_string();
    let start = match (task.mode, task.source) {
        (Mode::Spider, _) => Command::Start(seed),
        (Mode::List, ListSource::Sitemap) => Command::StartSitemapList(seed),
        (Mode::List, ListSource::GoogleSheet) => Command::StartList(crate::google_sheets::read_list(&s.config(), &seed)?),
        (Mode::List, ListSource::File) => Command::StartList(crate::list_file::read(Path::new(&seed)).map_err(|e| format!("Couldn't read {seed}: {e}"))?),
    };
    s.dispatch(start).map(drop)
}

/// Crawls as `task` says, or goes on with the crawl `resume` of its library. `tasks` is the folder
/// the task is in.
fn crawl(task: &Task, tasks: Option<&Path>, resume: Option<&str>) -> Result<Done, String> {
    if resume.is_none()
        && let Some(problem) = task.problems().into_iter().next()
    {
        return Err(problem);
    }
    let library = match task.library.trim() {
        "" => crate::library::default_folder().ok_or("There is no folder for the crawl library")?,
        dir => PathBuf::from(dir),
    };
    let mut s = Session::default();
    s.dispatch(Command::SetConfig(Box::new(config_of(task, resume.is_some())?)))?;
    let (mut sign_ins, unread) = match crate::vault::unattended() {
        Ok(kept) => (kept, None),
        Err(why) => (Default::default(), Some(format!("Remembered sign-ins: {why}"))),
    };
    if !task.log_in {
        sign_ins.auth = Default::default();
    }
    // Given once the settings are the crawl's own: a key goes only to the server it was entered for.
    let give = |s: &mut Session| {
        let mut c = s.config();
        sign_ins.give(&mut c);
        s.set_config(c);
    };
    let id = resume.map_or_else(crate::library::new_id, str::to_string);
    // Held until the crawl is loaded, so it isn't opened or deleted meanwhile.
    let closed = match resume {
        Some(id) => Some(crate::library::try_exclusive(&library, id).ok_or("This crawl is open in a window")?),
        None => None,
    };
    let entry = match resume {
        Some(id) => crate::library::entry(&library, id).ok_or_else(|| crate::library::no_crawl(id))?,
        None => Entry::started(&task.seed, if task.mode == Mode::List { CrawlMode::List } else { CrawlMode::Spider }, &task.project),
    };
    let task_kept = tasks.is_some().then(|| task.clone());
    let mut going = Going::begin(&library, &id, Note { entry, task: task_kept, tasks: tasks.map(Path::to_path_buf), started: None })?;
    match resume {
        // Only now that no other run can save over it.
        Some(id) => {
            s.open_crawl(&crate::library::file(&library, id))?;
            give(&mut s);
            if s.state() != SpiderState::Paused {
                return Err("This crawl can't be resumed: it is done, or was saved without the URLs that were left".into());
            }
            s.dispatch(Command::Resume)?;
        }
        None => {
            give(&mut s);
            start(&mut s, task)?;
        }
    }
    s.started_by_task();
    drop(closed);
    going.started()?;
    let paused = s.wait_unless(|p, left| {
        going.progress(p);
        // Before its first page there is nothing to save, so nothing to go on with later.
        if left && p.completed > 0 { going.asked() } else { None }
    });
    let apis = [
        ("Google Analytics 4", s.analytics_progress()),
        ("Google Search Console", s.search_console_progress()),
        ("PageSpeed Insights", s.pagespeed_progress()),
        ("Majestic", s.majestic_progress()),
        ("Ahrefs", s.ahrefs_progress()),
        ("Moz", s.moz_progress()),
    ];
    let halted = apis.into_iter().filter_map(|(api, p)| p.halted.map(|why| format!("{api}: {why}")));
    let mut left: Vec<String> = unread.into_iter().chain(halted).collect();
    s.save_to_library(&library, &id, true)?;
    going.saved(paused.is_some());
    if let Some(project) = Some(task.project.trim()).filter(|p| !p.is_empty() && resume.is_none()) {
        let ids = [id.clone()];
        match crate::library::projects(&library).contains_key(project) {
            true => crate::library::move_crawls(&library, &ids, Some(project))?,
            false => crate::library::new_project(&library, project, &ids)?,
        }
    }
    if paused == Some(Pause::Only) {
        return Ok(Done { left, paused });
    }
    let mut written = Vec::new();
    if task.exports_wanted() {
        match s.multi_export_run(&task.exports) {
            Ok(run) => {
                let last = crate::library::latest_but(&library, task.project.trim(), &id).filter(|_| task.compare);
                if let Some(Err(why)) = last.map(|last| compare(&mut s, &library, [id.clone(), last], &run)) {
                    left.push(format!("Comparison: {why}"));
                }
                left.extend(run.failed.iter().map(|(name, why)| format!("{name}: {why}")));
                written = run.files;
            }
            Err(why) => left.push(why),
        }
    }
    if task.emails_wanted() {
        let mut about = crate::mail::Summary::of(&mut s);
        // An export no longer among those chosen isn't sent.
        let chosen: Vec<String> = task.exports.attachable().into_iter().filter(|id| task.attachments.contains(id)).collect();
        match crate::mail::Reports::pack(&written, &chosen) {
            Ok(reports) => about.reports = reports,
            Err(why) => left.push(format!("E-mail: {why}")),
        }
        let mail = about.mail(str::to_string);
        if let Err(why) = crate::mail::Settings::load().and_then(|m| m.send(sign_ins.key(crate::mail::PASSWORD_VARIABLE), &task.emails, &mail)) {
            left.push(format!("E-mail: {why}"));
        }
    }
    Ok(Done { left, paused })
}

/// Compares the crawl in `s` with an earlier one of the library, writes the tables next to the exports
/// of `run` and keeps the comparison. Changes are looked for in all there is to compare.
fn compare(s: &mut Session, library: &Path, [current, previous]: [String; 2], run: &crate::multi::Run) -> Result<(), String> {
    let mut before = Session::default();
    before.open_crawl(&crate::library::file(library, &previous))?;
    let options = CompareOptions { checks: Check::ALL.into(), ..CompareOptions::default() };
    // Exports sent to Google leave no folder of their own.
    std::fs::create_dir_all(&run.folder).map_err(|e| format!("Couldn't write {}: {e}", run.folder.display()))?;
    let format = if run.format == Format::Sheets { Format::Csv } else { run.format };
    Comparison::new(Side::of(s), Side::of(&mut before), options.clone())?.write(&run.folder, format)?;
    crate::library::keep_comparison(library, Compared { current, previous, options }).map(drop)
}

/// The local time now, as the history writes it.
pub fn stamp(t: NaiveDateTime) -> String {
    t.format(STAMP).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(text, TIME).unwrap()
    }

    #[test]
    fn exports_to_google_need_no_folder_but_a_comparison_does() {
        let mut t = Task { name: "Weekly".into(), project: "Site".into(), seed: "https://a.test/".into(), ..Task::default() };
        assert!(!t.exports_wanted());
        t.exports.format = Format::Sheets;
        assert!(!t.exports_wanted(), "nothing is chosen");
        t.exports.tabs.push("internal".into());
        assert!(t.exports_wanted() && t.problems().is_empty(), "{:?}", t.problems());
        t.compare = true;
        assert_eq!(t.problems().len(), 1);
        t.exports.folder = "/exports".into();
        assert!(t.problems().is_empty());
        t.exports = MultiExport { tabs: t.exports.tabs, ..MultiExport::default() };
        assert!(!t.exports_wanted(), "files need a folder");
    }

    #[test]
    fn a_google_sheet_is_a_list_to_crawl() {
        let mut t = Task { name: "Weekly".into(), mode: Mode::List, source: ListSource::GoogleSheet, ..Task::default() };
        for (seed, fine) in
            [("https://a.test/", false), ("https://docs.google.com/spreadsheets/d/1BxiMVs0XRA5nFMdKvBdBZjgmUUqptlbs74OgvE2upms/edit#gid=0", true)]
        {
            t.seed = seed.into();
            assert_eq!(t.problems().is_empty(), fine, "{seed}");
        }
    }

    #[test]
    fn the_next_run_follows_the_interval() {
        let mut t = Task { start: at("2026-01-31 09:30"), ..Task::default() };
        let now = at("2026-03-04 10:00");
        assert_eq!(t.next_run(at("2026-01-01 00:00")), Some(t.start));
        assert_eq!(t.next_run(now), None, "once, and past");
        t.interval = Interval::Daily;
        assert_eq!(t.next_run(now), Some(at("2026-03-05 09:30")));
        assert_eq!(t.next_run(at("2026-03-04 08:00")), Some(at("2026-03-04 09:30")));
        t.interval = Interval::Weekly;
        assert_eq!(t.next_run(now), Some(at("2026-03-07 09:30")), "a Saturday, as the start");
        t.interval = Interval::Monthly;
        assert_eq!(t.next_run(now), Some(at("2026-03-31 09:30")));
        assert_eq!(t.next_run(at("2026-04-01 00:00")), Some(at("2026-05-31 09:30")), "April has no 31st");
        t.enabled = false;
        assert_eq!(t.next_run(now), None);
    }

    #[test]
    fn a_run_whose_process_is_gone_is_ended_and_one_going_on_is_not() {
        let dir = crate::private_temp::folder("schedule-cut-short-test").unwrap();
        clear_history(&dir).unwrap();
        let run = |task: &str| Run { task: task.into(), start: "2026-03-04 11:00:00".into(), process: 7, ..Run::default() };
        let held = hold_run(&dir, &run("going"));
        assert!(held.is_some());
        // Its process died: the lock's file is there, and nobody holds it.
        drop(hold_run(&dir, &run("died")));
        for task in ["going", "died"] {
            record(&dir, &run(task)).unwrap();
        }
        assert!(running(&dir, "going") && !running(&dir, "died"));
        end_cut_short(&dir).unwrap();
        let outcomes: Vec<(String, Outcome, bool)> = history(&dir).into_iter().map(|r| (r.task, r.outcome, r.message.is_empty())).collect();
        assert_eq!(outcomes, [("going".to_string(), Outcome::Running, true), ("died".to_string(), Outcome::Error, false)]);
        drop(held);
        assert!(!running(&dir, "going"));
        clear_history(&dir).unwrap();
        let _ = std::fs::remove_file(run_lock(&dir, &run("going")));
    }

    #[test]
    fn a_task_that_cannot_be_read_and_one_whose_program_is_gone_are_found() {
        let dir = crate::private_temp::folder("schedule-invalid-test").unwrap();
        let mut t = Task::new(at("2026-03-04 10:20"));
        assert!(!t.lost(), "an unknown program isn't a missing one");
        t.program = std::env::current_exe().unwrap();
        assert!(!t.lost());
        t.program = dir.join("gone").join("crawlcraft");
        assert!(t.lost());
        t.enabled = false;
        assert!(!t.lost(), "a task that is off has no entry");
        save(&dir, &t).unwrap();
        std::fs::write(file(&dir, "broken"), "{").unwrap();
        clear_history(&dir).unwrap();
        let bad: Vec<String> = unreadable(&dir).into_iter().map(|(id, _)| id).collect();
        assert_eq!(bad, ["broken"]);
        for id in ["broken", &t.id] {
            remove(&dir, id).unwrap();
        }
    }

    #[test]
    fn tasks_and_runs_are_kept_in_files() {
        let dir = crate::private_temp::folder("schedule-test").unwrap();
        let mut t = Task::new(at("2026-03-04 10:20"));
        assert_eq!(t.start, at("2026-03-04 11:00"));
        t.seed = "https://example.com/".into();
        assert!(t.problems().is_empty(), "{:?}", t.problems());
        save(&dir, &t).unwrap();
        assert_eq!(list(&dir), [t.clone()]);
        let mut run = Run { task: t.id.clone(), start: stamp(t.start), process: 7, ..Run::default() };
        record(&dir, &run).unwrap();
        run.outcome = Outcome::Success;
        record(&dir, &run).unwrap();
        assert_eq!(history(&dir), [run]);
        assert_eq!(list(&dir).len(), 1, "the history isn't a task");
        remove(&dir, &t.id).unwrap();
        clear_history(&dir).unwrap();
        assert!(list(&dir).is_empty() && history(&dir).is_empty());
        t.emails = ", ,".into();
        assert_eq!(t.problems().len(), 1, "a list of nobody");
        t.headless = false;
        assert!(t.problems().is_empty(), "only headless runs send e-mail");
        t.seed = "not a url".into();
        assert_eq!(t.problems(), ["Crawl seed: not a url"]);
    }
}
