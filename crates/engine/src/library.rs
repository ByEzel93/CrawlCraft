//! The crawl library: crawls kept in a folder (one saved-crawl file each) with an index of their
//! names, start URLs and dates, so File › Crawls can list them without opening every file.
//! A crawl can be in a project, which has a name and can be locked. A comparison of two of its crawls
//! is kept too: which two they are, and what was looked for.
//! Crawls older than the retention period are deleted unless they or their project are locked.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crawlcraft_core::changes::CompareOptions;
use serde::{Deserialize, Serialize};

use crate::headless;
use crate::saved::EXTENSION;
use crate::session::{CrawlMode, Session, SpiderState, replace_file};

/// The index file in the library folder.
const INDEX: &str = "library.json";
/// The projects, in a file of their own: an older CrawlCraft reads the index without them.
const PROJECTS: &str = "projects.json";
/// The comparisons, in a file of their own for the same reason.
const COMPARISONS: &str = "comparisons.json";
/// The crawls of modes CrawlCraft 0.1.10 doesn't know: it couldn't read the index with one of them in it.
const LATER_MODES: &str = "later_modes.json";
/// Locked while the index is changed.
const LOCK: &str = "library.lock";
/// How dates are written in the index (local time).
const DATE: &str = "%Y-%m-%d %H:%M:%S";

/// The folder the app's files are kept in, once [`set_app_folder`] has set one.
static APP_FOLDER: OnceLock<PathBuf> = OnceLock::new();

/// Keeps the app's files (settings, the default crawl library) in `dir` for the rest of the run,
/// instead of the settings folder. Only the first call counts.
pub fn set_app_folder(dir: PathBuf) {
    let _ = APP_FOLDER.set(dir);
}

/// The app's own folder (settings, the default crawl library). On macOS
/// `~/Library/Application Support/CrawlCraft`, on Windows `%APPDATA%\CrawlCraft`, elsewhere
/// `$XDG_CONFIG_HOME/crawlcraft` or `~/.config/crawlcraft`.
pub fn app_folder() -> Option<PathBuf> {
    if let Some(dir) = APP_FOLDER.get() {
        return Some(dir.clone());
    }
    // Windows keeps settings under %APPDATA% and often has no HOME.
    if cfg!(windows) {
        return Some(PathBuf::from(std::env::var_os("APPDATA")?).join("CrawlCraft"));
    }
    let home = PathBuf::from(std::env::var_os("HOME")?);
    Some(if cfg!(target_os = "macos") {
        home.join("Library").join("Application Support").join("CrawlCraft")
    } else if let Some(x) = std::env::var_os("XDG_CONFIG_HOME") {
        PathBuf::from(x).join("crawlcraft")
    } else {
        home.join(".config").join("crawlcraft")
    })
}

/// The library folder used when none is chosen.
pub fn default_folder() -> Option<PathBuf> {
    app_folder().map(|d| d.join("crawls"))
}

/// How far a crawl in the library got.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    /// Being crawled without a window now. Never saved: the run itself says so.
    Running,
    Paused,
    /// Ended before every URL found was crawled.
    Interrupted,
    Finished,
    /// Saved by a CrawlCraft that didn't note it.
    #[default]
    #[serde(other)]
    Unknown,
}

impl Status {
    pub const ALL: [Status; 5] = [Status::Running, Status::Paused, Status::Interrupted, Status::Finished, Status::Unknown];

    pub fn label(self) -> &'static str {
        match self {
            Status::Running => "Running",
            Status::Paused => "Paused",
            Status::Interrupted => "Interrupted",
            Status::Finished => "Finished",
            Status::Unknown => "Unknown",
        }
    }
}

/// What the index knows about one crawl.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub name: String,
    pub start: Option<String>,
    pub mode: CrawlMode,
    /// When it was last saved, local time "YYYY-MM-DD HH:MM:SS".
    pub saved_at: String,
    pub urls: usize,
    /// The file's size in bytes.
    pub bytes: u64,
    /// Locked: kept whatever the retention period.
    pub keep: bool,
    /// The project it is in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    #[serde(default)]
    pub status: Status,
    /// How much of what was found is crawled; unknown for a crawl an older CrawlCraft saved.
    #[serde(default)]
    pub percent: Option<f32>,
    /// The CrawlCraft that saved it.
    #[serde(default)]
    pub version: Option<String>,
    /// Crawled without a window.
    #[serde(default)]
    pub headless: bool,
    /// Whether a scheduled task started it; not kept by an older CrawlCraft ([`Entry::is_scheduled`]).
    #[serde(default)]
    pub scheduled: Option<bool>,
    /// What is compared, when this is a comparison and no crawl.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compared: Option<Compared>,
}

/// Two crawls of the library, by their ids, and how they are compared.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Compared {
    pub current: String,
    pub previous: String,
    #[serde(default)]
    pub options: CompareOptions,
}

/// A folder for crawls in the library.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Project {
    /// Locked: its crawls are kept whatever the retention period.
    #[serde(default)]
    pub keep: bool,
}

/// The index: crawl id (its file name without the extension) to what it holds.
type Index = BTreeMap<String, Entry>;
/// The projects by name.
pub type Projects = BTreeMap<String, Project>;

/// What `file` in `dir` holds: nothing without one, and an error when it can't be read, so that
/// nothing is written over it.
fn read<T: Default + serde::de::DeserializeOwned>(dir: &Path, file: &str) -> Result<T, String> {
    let path = dir.join(file);
    let unreadable = |e: String| format!("The crawl library index {} can't be read: {e}", path.display());
    match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| unreadable(e.to_string())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
        Err(e) => Err(unreadable(e.to_string())),
    }
}

fn write<T: Serialize>(dir: &Path, file: &str, what: &T) -> Result<(), String> {
    let text = serde_json::to_string_pretty(what).map_err(|e| e.to_string())?;
    replace_file(&dir.join(file), |f| f.write_all(text.as_bytes())).map_err(|e| format!("Couldn't write the crawl library index: {e}"))
}

/// The index of `dir`. Ids that aren't ours are left out: they could name a file elsewhere.
fn read_index(dir: &Path) -> Result<Index, String> {
    let mut index: Index = read(dir, INDEX)?;
    index.extend(read::<Index>(dir, LATER_MODES)?);
    index.retain(|id, _| valid_id(id));
    Ok(index)
}

/// The comparisons kept in `dir`.
fn read_comparisons(dir: &Path) -> Result<Index, String> {
    let mut index: Index = read(dir, COMPARISONS)?;
    index.retain(|id, e| valid_id(id) && e.compared.is_some());
    Ok(index)
}

/// Changes the index, with the comparisons in it, and the projects and writes them back, with no other window or program
/// changing them meanwhile. A crawl is never left in a project that isn't there.
fn change_library<T>(dir: &Path, f: impl FnOnce(&mut Index, &mut Projects) -> Result<T, String>) -> Result<T, String> {
    let locked = std::fs::File::create(dir.join(LOCK)).and_then(|lock| lock.lock().map(|()| lock));
    let _lock = locked.map_err(|e| format!("Couldn't lock the crawl library: {e}"))?;
    let (mut index, comparisons) = (read_index(dir)?, read_comparisons(dir)?);
    index.extend(comparisons.clone());
    let mut projects: Projects = read(dir, PROJECTS)?;
    let before = projects.clone();
    let out = f(&mut index, &mut projects)?;
    index.values_mut().for_each(|e| e.project = e.project.take().filter(|p| projects.contains_key(p)));
    if projects != before {
        write(dir, PROJECTS, &projects)?;
    }
    let (compared, crawls): (Index, Index) = index.into_iter().partition(|(_, e)| e.compared.is_some());
    if compared != comparisons {
        write(dir, COMPARISONS, &compared)?;
    }
    let (known, later): (Index, Index) = crawls.into_iter().partition(|(_, e)| matches!(e.mode, CrawlMode::Spider | CrawlMode::List));
    if later != read(dir, LATER_MODES)? {
        write(dir, LATER_MODES, &later)?;
    }
    write(dir, INDEX, &known)?;
    Ok(out)
}

fn change_index<T>(dir: &Path, f: impl FnOnce(&mut Index) -> Result<T, String>) -> Result<T, String> {
    change_library(dir, |index, _| f(index))
}

/// The file of crawl `id`.
pub fn file(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("{id}.{EXTENSION}"))
}

/// A new crawl id: the time, so ids sort by when the crawl began. Asked again within the same
/// millisecond, it is the next one, so ids don't repeat.
pub fn new_id() -> String {
    static LAST: std::sync::Mutex<Option<chrono::NaiveDateTime>> = std::sync::Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let now = chrono::Local::now().naive_local();
    // A clock put back (summer time) isn't followed until it catches up, or ids could repeat then.
    let at = last.map_or(now, |l| now.max(l + chrono::Duration::milliseconds(1)));
    *last = Some(at);
    at.format("%Y%m%d-%H%M%S-%3f").to_string()
}

/// Whether `id` could name a file in the library (no folders, nothing hidden).
pub(crate) fn valid_id(id: &str) -> bool {
    !id.is_empty() && !id.starts_with('.') && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// The crawls in the library, newest first, with those being crawled without a window. A crawl
/// whose file is gone is left out.
pub fn list(dir: &Path) -> Vec<(String, Entry)> {
    let mut index: Index = read_index(dir).unwrap_or_default().into_iter().filter(|(id, _)| file(dir, id).is_file()).collect();
    for (id, now) in headless::all_running(dir) {
        // A crawl that was resumed keeps the name and place it was given.
        let entry = index.entry(id).or_insert_with(|| now.clone());
        (entry.status, entry.urls, entry.percent) = (Status::Running, now.urls, now.percent);
    }
    newest_first(index)
}

fn newest_first(entries: impl IntoIterator<Item = (String, Entry)>) -> Vec<(String, Entry)> {
    let mut v: Vec<(String, Entry)> = entries.into_iter().collect();
    v.sort_by(|a, b| b.1.saved_at.cmp(&a.1.saved_at).then(b.0.cmp(&a.0)));
    v
}

/// The crawls in the library and the comparisons of them, newest first.
pub fn everything(dir: &Path) -> Vec<(String, Entry)> {
    newest_first(list(dir).into_iter().chain(read_comparisons(dir).unwrap_or_default()))
}

/// Keeps the comparison of two crawls of the library, in their project when they share one, and returns
/// its id. Compared again, the same two in the same order stay one comparison.
pub fn keep_comparison(dir: &Path, compared: Compared) -> Result<String, String> {
    change_index(dir, |index| {
        let of = |id: &str| index.get(id).filter(|e| e.compared.is_none()).cloned().ok_or_else(|| no_crawl(id));
        let (current, previous) = (of(&compared.current)?, of(&compared.previous)?);
        let same = |e: &Entry| e.compared.as_ref().is_some_and(|c| (&c.current, &c.previous) == (&compared.current, &compared.previous));
        let old = index.iter().find(|(_, e)| same(e)).map(|(id, e)| (id.clone(), e.clone()));
        let (id, old) = old.map_or_else(|| (new_id(), None), |(id, e)| (id, Some(e)));
        let project = current.project.clone().filter(|p| previous.project.as_ref() == Some(p));
        let entry = Entry {
            saved_at: chrono::Local::now().format(DATE).to_string(),
            bytes: 0,
            status: Status::Finished,
            percent: None,
            version: Some(env!("CARGO_PKG_VERSION").into()),
            headless: false,
            scheduled: Some(false),
            name: old.as_ref().map_or_else(|| current.name.clone(), |o| o.name.clone()),
            keep: old.as_ref().is_some_and(|o| o.keep),
            project: old.map_or(project, |o| o.project),
            compared: Some(compared),
            ..current
        };
        index.insert(id.clone(), entry);
        Ok(id)
    })
}

/// The crawls of `project`, the one saved last first. One being crawled now isn't among them.
fn saved_in(dir: &Path, project: &str) -> impl Iterator<Item = String> {
    list(dir).into_iter().filter(move |(_, e)| e.project.as_deref() == Some(project) && e.status != Status::Running).map(|(id, _)| id)
}

/// The crawl of `project` that was saved last, but for crawl `id`.
pub(crate) fn latest_but(dir: &Path, project: &str, id: &str) -> Option<String> {
    saved_in(dir, project).find(|other| other != id)
}

/// The files of the two crawls of `project` that were saved last. One being crawled now isn't among them.
pub fn latest_two(dir: &Path, project: &str) -> Result<[PathBuf; 2], String> {
    let mut files = saved_in(dir, project).map(|id| file(dir, &id));
    files.next().zip(files.next()).map(|(a, b)| [a, b]).ok_or_else(|| format!("The project {project} needs two crawls to compare"))
}

/// What the index says about crawl `id`: how it was last saved.
pub fn entry(dir: &Path, id: &str) -> Option<Entry> {
    read_index(dir).ok()?.remove(id)
}

/// The projects in the library, by name.
pub fn projects(dir: &Path) -> Projects {
    read(dir, PROJECTS).unwrap_or_default()
}

/// The bytes still free where the library is, when the system says.
pub fn free_space(dir: &Path) -> Option<u64> {
    // A library nothing was saved in yet has no folder: its parent is on the same disk.
    dir.ancestors().find(|d| d.is_dir()).and_then(|d| fs4::available_space(d).ok())
}

/// A name for a crawl from its start URL: the host, or "Crawl" for a list.
fn default_name(start: Option<&str>) -> String {
    start.and_then(|s| url::Url::parse(s).ok()).and_then(|u| u.host_str().map(str::to_string)).unwrap_or_else(|| "Crawl".into())
}

impl Entry {
    /// A crawl that begins now, without a window: from `start` (the file of a list) and in `project`.
    pub(crate) fn started(start: &str, mode: CrawlMode, project: &str) -> Entry {
        let start = (mode == CrawlMode::Spider).then(|| start.trim().to_string());
        Entry {
            name: default_name(start.as_deref()),
            start,
            mode,
            saved_at: chrono::Local::now().format(DATE).to_string(),
            urls: 0,
            bytes: 0,
            keep: false,
            project: Some(project.trim().to_string()).filter(|p| !p.is_empty()),
            status: Status::Running,
            percent: None,
            version: Some(env!("CARGO_PKG_VERSION").into()),
            headless: true,
            scheduled: Some(true),
            compared: None,
        }
    }

    /// Whether a scheduled task started the crawl. For one an older CrawlCraft saved, how it was
    /// crawled tells: without a window only tasks crawled.
    pub fn is_scheduled(&self) -> bool {
        self.scheduled.unwrap_or(self.headless)
    }

    /// Whether somebody gave the crawl a name, rather than it having the one it was first saved with.
    pub(crate) fn is_named(&self) -> bool {
        self.name != default_name(self.start.as_deref())
    }
}

impl Session {
    /// Notes that a scheduled task started the crawl there is now.
    pub fn started_by_task(&mut self) {
        self.lock().by_task = true;
    }

    /// Saves the crawl as library crawl `id` (replacing an earlier save of it, keeping its name
    /// and mark); returns how many URLs it holds.
    /// `headless` says that it was crawled without a window.
    pub fn save_to_library(&mut self, dir: &Path, id: &str, headless: bool) -> Result<usize, String> {
        if !valid_id(id) {
            return Err(format!("`{id}` isn't a crawl id"));
        }
        std::fs::create_dir_all(dir).map_err(|e| format!("Couldn't create {}: {e}", dir.display()))?;
        // Before the crawl is written, so a file no index names isn't left behind.
        read_index(dir)?;
        let path = file(dir, id);
        let urls = self.save_crawl(&path)?;
        let (start, mode) = (self.start_url(), self.mode());
        let (status, percent) = self.how_far();
        let scheduled = Some(self.lock().by_task);
        let bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        change_index(dir, |index| {
            let old = index.remove(id);
            let name = old.as_ref().map_or_else(|| default_name(start.as_deref()), |o| o.name.clone());
            let entry = Entry {
                name,
                start,
                mode,
                saved_at: chrono::Local::now().format(DATE).to_string(),
                urls,
                bytes,
                keep: old.as_ref().is_some_and(|o| o.keep),
                project: old.and_then(|o| o.project),
                status,
                percent,
                version: Some(env!("CARGO_PKG_VERSION").into()),
                headless,
                scheduled,
                compared: None,
            };
            index.insert(id.to_string(), entry);
            Ok(())
        })?;
        self.lock().in_library = Some((dir.to_path_buf(), id.to_string()));
        Ok(urls)
    }

    /// How far the crawl got, and how much of what it found is crawled.
    fn how_far(&self) -> (Status, Option<f32>) {
        let Some(left) = self.uncrawled() else { return (Status::Unknown, None) };
        let status = match self.state() {
            SpiderState::Idle if left == 0 => Status::Finished,
            SpiderState::Idle => Status::Interrupted,
            SpiderState::Active | SpiderState::Paused => Status::Paused,
        };
        let done = self.progress().completed;
        (status, (done + left > 0).then(|| done as f32 * 100.0 / (done + left) as f32))
    }
}

fn change(dir: &Path, id: &str, f: impl FnOnce(&mut Entry)) -> Result<(), String> {
    change_index(dir, |index| {
        f(index.get_mut(id).ok_or_else(|| no_crawl(id))?);
        Ok(())
    })
}

/// Gives crawl `id` a new name.
pub fn rename(dir: &Path, id: &str, name: &str) -> Result<(), String> {
    let name = named(name)?;
    change(dir, id, |e| e.name = name)
}

/// A name as it is kept: without the spaces around it, and not empty.
fn named(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() { Err("A name can't be empty".into()) } else { Ok(name.to_string()) }
}

/// Copies crawl `id`, its file and what the index says, into the same project; returns the copy's
/// id. The copy isn't locked.
pub fn duplicate(dir: &Path, id: &str) -> Result<String, String> {
    let copy = new_id();
    change_index(dir, |index| {
        let entry = index.get(id).ok_or_else(|| no_crawl(id))?.clone();
        let (from, to) = (file(dir, id), file(dir, &copy));
        std::fs::copy(&from, &to).map_err(|e| format!("Couldn't copy {}: {e}", from.display()))?;
        index.insert(copy.clone(), Entry { keep: false, ..entry });
        Ok(())
    })?;
    Ok(copy)
}

/// Writes crawl `id` to `to`, a saved-crawl file outside the library.
pub fn export(dir: &Path, id: &str, to: &Path) -> Result<(), String> {
    if !read_index(dir)?.contains_key(id) {
        return Err(no_crawl(id));
    }
    let from = file(dir, id);
    let mut crawl = std::fs::File::open(&from).map_err(|e| format!("Couldn't open {}: {e}", from.display()))?;
    replace_file(to, |f| std::io::copy(&mut crawl, f).map(drop)).map_err(|e| format!("Couldn't write {}: {e}", to.display()))
}

/// Makes a project and puts the crawls `ids` in it.
pub fn new_project(dir: &Path, name: &str, ids: &[String]) -> Result<(), String> {
    let name = named(name)?;
    std::fs::create_dir_all(dir).map_err(|e| format!("Couldn't create {}: {e}", dir.display()))?;
    change_library(dir, |index, projects| {
        if projects.contains_key(&name) {
            return Err(project_exists(&name));
        }
        projects.insert(name.clone(), Project::default());
        put(index, ids, Some(&name))
    })
}

/// Gives a project another name; its crawls stay in it.
pub fn rename_project(dir: &Path, from: &str, to: &str) -> Result<(), String> {
    let to = named(to)?;
    change_library(dir, |index, projects| {
        if from == to {
            return Ok(());
        }
        if projects.contains_key(&to) {
            return Err(project_exists(&to));
        }
        project_still(dir, from)?;
        let project = projects.remove(from).ok_or_else(|| no_project(from))?;
        projects.insert(to.clone(), project);
        index.values_mut().filter(|e| e.project.as_deref() == Some(from)).for_each(|e| e.project = Some(to.clone()));
        Ok(())
    })
}

/// Puts the crawls `ids` in a project, or in none.
pub fn move_crawls(dir: &Path, ids: &[String], project: Option<&str>) -> Result<(), String> {
    change_library(dir, |index, projects| match project {
        Some(p) if !projects.contains_key(p) => Err(no_project(p)),
        _ => put(index, ids, project),
    })
}

/// Locks or unlocks a project: a locked one's crawls are kept whatever the retention period.
pub fn keep_project(dir: &Path, name: &str, keep: bool) -> Result<(), String> {
    change_library(dir, |_, projects| {
        projects.get_mut(name).ok_or_else(|| no_project(name))?.keep = keep;
        Ok(())
    })
}

/// Deletes a project and every crawl in it, except `except` (the one open), which stays outside
/// any project. Returns how many crawls went.
pub fn delete_project(dir: &Path, name: &str, except: Option<&str>) -> Result<usize, String> {
    change_library(dir, |index, projects| {
        projects.remove(name).ok_or_else(|| no_project(name))?;
        let inside = |(id, e): (&String, &Entry)| (e.project.as_deref() == Some(name) && Some(id.as_str()) != except).then(|| id.clone());
        let ids: Vec<String> = index.iter().filter_map(inside).collect();
        // Before anything goes, so the project isn't left half deleted.
        ids.iter().try_for_each(|id| still(dir, id))?;
        project_still(dir, name)?;
        ids.iter().try_for_each(|id| remove(dir, index, id))?;
        Ok(ids.len())
    })
}

fn put(index: &mut Index, ids: &[String], project: Option<&str>) -> Result<(), String> {
    for id in ids {
        index.get_mut(id).ok_or_else(|| no_crawl(id))?.project = project.map(str::to_string);
    }
    Ok(())
}

pub(crate) fn no_crawl(id: &str) -> String {
    format!("There is no crawl `{id}` in the library")
}

fn no_project(name: &str) -> String {
    format!("There is no project `{name}` in the library")
}

fn project_exists(name: &str) -> String {
    format!("There is already a project `{name}`")
}

/// Marks crawl `id` to be kept whatever the retention period, or not.
pub fn keep(dir: &Path, id: &str, keep: bool) -> Result<(), String> {
    change(dir, id, |e| e.keep = keep)
}

/// Deletes crawl `id`: its file and its line in the index.
pub fn delete(dir: &Path, id: &str) -> Result<(), String> {
    if !valid_id(id) {
        return Err(format!("`{id}` isn't a crawl id"));
    }
    change_index(dir, |index| remove(dir, index, id))
}

/// Fails while crawl `id` is being crawled without a window.
pub(crate) fn still(dir: &Path, id: &str) -> Result<(), String> {
    if headless::running(dir, id) { Err("This crawl is running without a window. Pause it first, in File › Crawls".into()) } else { Ok(()) }
}

/// Fails while a crawl of project `name` is being crawled without a window, also one never saved yet:
/// it would make the project again when it is saved.
fn project_still(dir: &Path, name: &str) -> Result<(), String> {
    headless::all_running(dir).iter().filter(|(_, e)| e.project.as_deref() == Some(name)).try_for_each(|(id, _)| still(dir, id))
}

/// Takes crawl `id` out of the index and deletes its file and its marker.
fn remove(dir: &Path, index: &mut Index, id: &str) -> Result<(), String> {
    still(dir, id)?;
    let path = file(dir, id);
    if index.remove(id).is_none() && !path.exists() {
        return Err(no_crawl(id));
    }
    match std::fs::remove_file(&path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("Couldn't delete {}: {e}", path.display())),
        _ => {
            // An empty file nothing reads: one left behind does no harm.
            let _ = std::fs::remove_file(open_marker(dir, id));
            headless::forget(dir, id);
            Ok(())
        }
    }
}

/// Deletes the crawls last saved more than `days` days before `now`, except those locked, those
/// in a locked project and `except`; returns how many went.
pub fn purge(dir: &Path, days: u32, except: Option<&str>, now: chrono::NaiveDateTime) -> Result<usize, String> {
    let cutoff = now - chrono::Duration::days(i64::from(days));
    let projects: Projects = read(dir, PROJECTS)?;
    let locked = |e: &Entry| e.keep || e.project.as_ref().and_then(|p| projects.get(p)).is_some_and(|p| p.keep);
    let old: Vec<String> = read_index(dir)?
        .into_iter()
        .chain(read_comparisons(dir)?)
        .filter(|(id, e)| !locked(e) && Some(id.as_str()) != except && !headless::running(dir, id))
        .filter(|(_, e)| chrono::NaiveDateTime::parse_from_str(&e.saved_at, DATE).is_ok_and(|t| t < cutoff))
        .map(|(id, _)| id)
        .collect();
    let mut gone = 0;
    for id in &old {
        // A crawl another window shows is left; the hold is kept until it is deleted, so none opens meanwhile.
        let Some(_free) = try_exclusive(dir, id) else { continue };
        delete(dir, id)?;
        gone += 1;
    }
    Ok(gone)
}

/// The marker file of crawl `id`; the leading dot keeps it from being taken for a crawl.
fn open_marker(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!(".{id}.open"))
}

/// A claim that crawl `id` is shown in a window. It lasts until dropped, or until the program ends.
pub struct OpenHold {
    _file: std::fs::File,
}

/// Marks crawl `id` as shown here, so another window's retention purge leaves it. Several windows may show one crawl.
pub fn hold_open(dir: &Path, id: &str) -> Option<OpenHold> {
    if !valid_id(id) {
        return None;
    }
    let file = std::fs::File::create(open_marker(dir, id)).ok()?;
    file.lock_shared().ok()?;
    Some(OpenHold { _file: file })
}

/// The marker of crawl `id` locked for the caller alone, or `None` while a window shows the crawl.
pub(crate) fn try_exclusive(dir: &Path, id: &str) -> Option<std::fs::File> {
    headless::take(&open_marker(dir, id))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(saved_at: &str, keep: bool) -> Entry {
        Entry {
            name: "x".into(),
            start: None,
            mode: CrawlMode::Spider,
            saved_at: saved_at.into(),
            urls: 1,
            bytes: 1,
            keep,
            project: None,
            status: Status::Finished,
            percent: None,
            version: None,
            headless: false,
            scheduled: None,
            compared: None,
        }
    }

    /// Puts crawls in the index of `dir`, each with a small file.
    fn fill(dir: &Path, crawls: &[(&str, Entry)]) {
        for (id, _) in crawls {
            std::fs::write(file(dir, id), b"x").expect("write");
        }
        write(dir, INDEX, &crawls.iter().map(|(id, e)| (id.to_string(), e.clone())).collect::<Index>()).expect("index");
    }

    #[test]
    fn retention_leaves_a_crawl_another_window_shows() {
        let dir = std::env::temp_dir().join(format!("crawlcraft-library-shown-{}", new_id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let mut index = Index::new();
        for id in ["shown", "idle"] {
            std::fs::write(file(&dir, id), b"x").expect("write");
            index.insert(id.into(), entry("2026-01-01 10:00:00", false));
        }
        write(&dir, INDEX, &index).expect("index");
        let now = chrono::NaiveDateTime::parse_from_str("2026-04-01 10:00:00", DATE).expect("date");
        let hold = hold_open(&dir, "shown").expect("hold");
        assert_eq!(purge(&dir, 30, None, now), Ok(1));
        assert!(file(&dir, "shown").exists() && !file(&dir, "idle").exists());
        drop(hold);
        assert_eq!(purge(&dir, 30, None, now), Ok(1), "once nobody shows it, it goes");
        assert!(!open_marker(&dir, "shown").exists() && !open_marker(&dir, "idle").exists(), "a deleted crawl leaves no marker");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ids_made_at_once_differ_and_sort_in_order() {
        let ids: Vec<String> = (0..50).map(|_| new_id()).collect();
        assert!(ids.windows(2).all(|w| w[0] < w[1]), "{ids:?}");
    }

    #[test]
    fn retention_deletes_only_old_unkept_crawls() {
        let dir = std::env::temp_dir().join(format!("crawlcraft-library-{}", new_id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let mut index = Index::new();
        for (id, at, kept) in [
            ("old", "2026-01-01 10:00:00", false),
            ("kept", "2026-01-01 10:00:00", true),
            ("new", "2026-03-30 10:00:00", false),
            ("open", "2026-01-01 10:00:00", false),
        ] {
            std::fs::write(file(&dir, id), b"x").expect("write");
            index.insert(id.into(), entry(at, kept));
        }
        write(&dir, INDEX, &index).expect("index");
        let now = chrono::NaiveDateTime::parse_from_str("2026-04-01 10:00:00", DATE).expect("date");
        assert_eq!(purge(&dir, 30, Some("open"), now), Ok(1));
        let left: Vec<String> = list(&dir).into_iter().map(|(id, _)| id).collect();
        assert!(!left.contains(&"old".to_string()) && !file(&dir, "old").exists());
        assert!(left.contains(&"kept".to_string()) && left.contains(&"new".to_string()) && left.contains(&"open".to_string()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_set_aside_folder_takes_the_settings_folder_place() {
        let dir = crate::private_temp::folder("settings-test").expect("folder");
        set_app_folder(dir.clone());
        assert_eq!(app_folder(), Some(dir.clone()));
        assert_eq!(default_folder(), Some(dir.join("crawls")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn library_folder() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("crawlcraft-index-{}-{:?}", std::process::id(), std::thread::current().id()));
        std::fs::create_dir_all(&dir).expect("dir");
        dir
    }

    #[test]
    fn an_index_that_cannot_be_read_is_not_written_over() {
        let dir = library_folder();
        std::fs::write(dir.join(INDEX), "{ damaged").expect("write");
        assert!(Session::default().save_to_library(&dir, "new", false).is_err());
        assert!(keep(&dir, "new", true).is_err() && purge(&dir, 1, None, chrono::NaiveDateTime::default()).is_err());
        assert_eq!(std::fs::read_to_string(dir.join(INDEX)).expect("read"), "{ damaged");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn crawls_saved_at_the_same_time_are_all_in_the_index() {
        let dir = library_folder();
        std::thread::scope(|s| {
            for t in 0..4 {
                let dir = &dir;
                s.spawn(move || {
                    (0..10).for_each(|n| change_index(dir, |i| Ok(i.insert(format!("{t}-{n}"), entry("2026-01-01 10:00:00", false)))).map(drop).expect("saved"))
                });
            }
        });
        assert_eq!(read_index(&dir).expect("index").len(), 40);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_index_cannot_name_a_crawl_outside_the_library() {
        let dir = library_folder();
        let inside = dir.join("library");
        std::fs::create_dir_all(&inside).expect("dir");
        std::fs::write(file(&dir, "secret"), b"x").expect("write");
        write(&inside, INDEX, &Index::from([("../secret".to_string(), entry("2026-01-01 10:00:00", false))])).expect("index");
        assert!(list(&inside).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn crawls_move_between_projects_and_a_locked_project_keeps_them() {
        let dir = library_folder().join("projects");
        std::fs::create_dir_all(&dir).expect("dir");
        let old = entry("2026-01-01 10:00:00", false);
        fill(&dir, &[("a", old.clone()), ("b", old.clone()), ("c", old)]);
        let ids = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let place = |id: &str| read_index(&dir).expect("index").remove(id).and_then(|e| e.project);
        new_project(&dir, " Shop ", &ids(&["a"])).expect("project");
        assert!(new_project(&dir, "Shop", &[]).is_err() && new_project(&dir, " ", &[]).is_err(), "a name is there once, and isn't empty");
        assert!(new_project(&dir, "Other", &ids(&["gone"])).is_err() && !projects(&dir).contains_key("Other"), "nothing is half done");
        move_crawls(&dir, &ids(&["b"]), Some("Shop")).expect("move");
        rename_project(&dir, "Shop", "Store").expect("rename");
        assert_eq!((place("a").as_deref(), place("b").as_deref(), place("c")), (Some("Store"), Some("Store"), None));
        move_crawls(&dir, &ids(&["b"]), None).expect("out again");
        assert!(move_crawls(&dir, &ids(&["b"]), Some("Shop")).is_err(), "the old name is gone");
        keep_project(&dir, "Store", true).expect("lock");
        let now = chrono::NaiveDateTime::parse_from_str("2026-04-01 10:00:00", DATE).expect("date");
        assert_eq!(purge(&dir, 30, None, now), Ok(2), "the locked project's crawl stays");
        let copy = duplicate(&dir, "a").expect("copy");
        assert_eq!(place(&copy).as_deref(), Some("Store"));
        assert!(file(&dir, &copy).is_file() && duplicate(&dir, "b").is_err());
        assert_eq!(delete_project(&dir, "Store", Some("a")), Ok(1));
        assert!(file(&dir, "a").is_file() && place("a").is_none(), "the crawl that is open stays, in no project");
        assert!(!file(&dir, &copy).exists() && projects(&dir).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_comparison_is_kept_beside_the_crawls_and_not_among_them() {
        let dir = library_folder();
        let crawl = |at: &str| Entry { project: Some("Shop".into()), ..entry(at, false) };
        let crawls = Index::from([("a".to_string(), crawl("2026-01-01 10:00:00")), ("b".to_string(), crawl("2026-02-01 10:00:00"))]);
        write(&dir, INDEX, &crawls).expect("index");
        write(&dir, PROJECTS, &Projects::from([("Shop".to_string(), Project::default())])).expect("projects");
        for id in ["a", "b"] {
            std::fs::write(file(&dir, id), "").expect("file");
        }
        let two = |options: CompareOptions| Compared { current: "b".into(), previous: "a".into(), options };
        let id = keep_comparison(&dir, two(CompareOptions::default())).expect("kept");
        rename(&dir, &id, "January to February").expect("rename");
        let options = CompareOptions { content_change: 30, ..CompareOptions::default() };
        assert_eq!(keep_comparison(&dir, two(options.clone())), Ok(id.clone()), "the same two crawls");
        assert!(keep_comparison(&dir, Compared { previous: id.clone(), ..two(CompareOptions::default()) }).is_err(), "only crawls are compared");

        let all = everything(&dir);
        assert_eq!((all.len(), all[0].0.as_str()), (3, id.as_str()), "newest first");
        let kept = &all[0].1;
        assert_eq!((kept.name.as_str(), kept.project.as_deref()), ("January to February", Some("Shop")));
        assert_eq!(kept.compared.as_ref().map(|c| &c.options), Some(&options));
        // Nothing that asks for crawls, an older CrawlCraft included, finds it.
        assert_eq!(list(&dir).len(), 2);
        assert!(!std::fs::read_to_string(dir.join(INDEX)).expect("index").contains("compared"));
        assert_eq!(latest_two(&dir, "Shop").map(|two| two[0].clone()), Ok(file(&dir, "b")));

        delete(&dir, &id).expect("delete");
        assert_eq!(everything(&dir), list(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn crawls_of_a_later_mode_are_listed_and_stay_out_of_the_index_older_versions_read() {
        let dir = library_folder().join("later");
        std::fs::create_dir_all(&dir).expect("dir");
        let serp = Entry { mode: CrawlMode::Serp, ..entry("2026-02-01 10:00:00", false) };
        // One in the index itself, as a version in between wrote it, moves at the next change.
        write(&dir, INDEX, &Index::from([("site".to_string(), entry("2026-01-01 10:00:00", false)), ("serp".to_string(), serp)])).expect("index");
        for id in ["site", "serp"] {
            std::fs::write(file(&dir, id), "").expect("file");
        }
        rename(&dir, "serp", "New titles").expect("rename");
        let ids = |v: Vec<(String, Entry)>| v.into_iter().map(|(id, _)| id).collect::<Vec<_>>();
        assert_eq!(ids(list(&dir)), ["serp", "site"]);
        assert_eq!(ids(read::<Index>(&dir, INDEX).expect("index").into_iter().collect()), ["site"]);
        delete(&dir, "serp").expect("delete");
        assert_eq!(ids(list(&dir)), ["site"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_index_an_older_version_wrote_is_read() {
        let dir = library_folder().join("older");
        std::fs::create_dir_all(&dir).expect("dir");
        let text = r#"{"a":{"name":"x","start":null,"mode":"Spider","saved_at":"2026-01-01 10:00:00","urls":1,"bytes":1,"keep":true}}"#;
        std::fs::write(dir.join(INDEX), text).expect("write");
        std::fs::write(file(&dir, "a"), b"x").expect("write");
        let (_, e) = list(&dir).remove(0);
        assert_eq!((e.status, e.percent, e.project, e.keep), (Status::Unknown, None, None, true));
        assert!(free_space(&dir.join("not/made/yet")).is_some_and(|b| b > 0));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_id_cannot_reach_outside_the_library() {
        let dir = std::env::temp_dir();
        assert!(delete(&dir, "../settings").is_err());
        assert!(delete(&dir, ".hidden").is_err());
    }
}
