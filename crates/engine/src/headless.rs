//! Headless crawls while they run. Each tells the other CrawlCrafts about itself with files next
//! to the crawls of its library: a note of what it crawls, and a lock it holds until it is done.
//! A window lists it by those, and asks it to pause with a third file, which the run takes away.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::library::{Entry, Status, file, valid_id};
use crate::schedule::Task;
use crate::session::{Progress, replace_file};

/// How often a run writes down how far it got.
const NOTE_EVERY: Duration = Duration::from_secs(2);
/// How the name of a note ends; before it comes a dot and the crawl's id.
const NOTE: &str = ".run.json";

/// Locks the file at `path` for the caller, until it is dropped or the program ends.
pub(crate) fn take(path: &Path) -> Option<File> {
    let file = File::create(path).ok()?;
    // Somebody who looks whether it is free holds it for an instant.
    for _ in 0..20 {
        if file.try_lock().is_ok() {
            return Some(file);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    None
}

/// Whether nobody holds the lock of the file at `path`. When that can't be told, it counts as held.
pub(crate) fn is_free(path: &Path) -> bool {
    match File::open(path) {
        Ok(f) => f.try_lock().is_ok(),
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
    }
}

/// What a paused run does before it ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pause {
    /// Saves the crawl, and nothing else.
    Only,
    /// Also writes the exports and sends the e-mail of its task, from what was crawled.
    WithActions,
}

impl Pause {
    fn word(self) -> &'static str {
        match self {
            Pause::Only => "pause",
            Pause::WithActions => "pause with actions",
        }
    }
}

/// What a run says about itself. It stays with a paused crawl, which is resumed by it.
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Note {
    pub(crate) entry: Entry,
    /// The task it runs for, as it was then, and the folder with that task's history.
    pub(crate) task: Option<Task>,
    pub(crate) tasks: Option<PathBuf>,
    /// The process whose crawl did start; none while it is still being loaded.
    #[serde(default)]
    pub(crate) started: Option<u32>,
}

fn hidden(dir: &Path, id: &str, end: &str) -> PathBuf {
    dir.join(format!(".{id}{end}"))
}

fn lock_file(dir: &Path, id: &str) -> PathBuf {
    hidden(dir, id, ".run")
}

fn request_file(dir: &Path, id: &str) -> PathBuf {
    hidden(dir, id, ".ask")
}

/// What the run of crawl `id`, going on or paused, said about itself.
pub(crate) fn note(dir: &Path, id: &str) -> Option<Note> {
    let text = std::fs::read_to_string(hidden(dir, id, NOTE)).ok()?;
    serde_json::from_str(&text).ok().filter(|_| valid_id(id))
}

/// Forgets what a run said about crawl `id`, which is gone.
pub(crate) fn forget(dir: &Path, id: &str) {
    for end in [NOTE, ".run", ".ask"] {
        let _ = std::fs::remove_file(hidden(dir, id, end));
    }
}

/// The crawls with a note in `dir`.
fn noted(dir: &Path) -> Vec<String> {
    let names = std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|f| f.file_name().into_string().ok());
    names.filter_map(|n| Some(n.strip_prefix('.')?.strip_suffix(NOTE)?.to_string())).filter(|id| valid_id(id)).collect()
}

/// Whether crawl `id` is being crawled without a window now.
pub fn running(dir: &Path, id: &str) -> bool {
    valid_id(id) && !is_free(&lock_file(dir, id))
}

/// Whether the program `process` crawls `id` now: it got past loading and starting it.
pub fn started_by(dir: &Path, id: &str, process: u32) -> bool {
    running(dir, id) && note(dir, id).is_some_and(|n| n.started == Some(process))
}

/// The crawls being crawled without a window now.
pub(crate) fn all_running(dir: &Path) -> Vec<(String, Entry)> {
    noted(dir).into_iter().filter(|id| running(dir, id)).filter_map(|id| note(dir, &id).map(|n| (id, n.entry))).collect()
}

/// Whether the run of crawl `id` was to export or e-mail something when done.
pub fn has_actions(dir: &Path, id: &str) -> bool {
    note(dir, id).and_then(|n| n.task).is_some_and(|t| t.exports_wanted() || t.emails_wanted())
}

/// The folder the run of crawl `id` writes its task's exports to, if it makes any.
pub fn exports_to(dir: &Path, id: &str) -> Option<PathBuf> {
    let task = note(dir, id).and_then(|n| n.task).filter(|t| t.exports_wanted() && !t.exports.folder.trim().is_empty());
    task.map(|t| PathBuf::from(t.exports.folder.trim()))
}

/// Asks the run of crawl `id` to pause. It has once [`running`] says no.
pub fn ask(dir: &Path, id: &str, how: Pause) -> Result<(), String> {
    if !running(dir, id) {
        return Err("This crawl isn't running without a window, so there is nothing to pause".into());
    }
    let path = request_file(dir, id);
    replace_file(&path, |f| std::io::Write::write_all(f, how.word().as_bytes())).map_err(|e| format!("Couldn't write {}: {e}", path.display()))
}

/// Takes back a request to pause. Says whether nobody had taken it.
pub fn take_back(dir: &Path, id: &str) -> bool {
    std::fs::remove_file(request_file(dir, id)).is_ok()
}

/// A headless crawl for as long as it goes on.
pub(crate) struct Going {
    dir: PathBuf,
    id: String,
    note: Note,
    noted: Instant,
    /// The note stays: the crawl can be resumed.
    stays: bool,
    _lock: File,
}

impl Going {
    /// Says that crawl `id` is being crawled from now on.
    pub(crate) fn begin(dir: &Path, id: &str, note: Note) -> Result<Going, String> {
        std::fs::create_dir_all(dir).map_err(|e| format!("Couldn't create {}: {e}", dir.display()))?;
        // Runs that were killed before they had saved anything left only their note.
        noted(dir).iter().filter(|other| !running(dir, other) && !file(dir, other).exists()).for_each(|other| forget(dir, other));
        let lock = take(&lock_file(dir, id)).ok_or("This crawl is already running without a window")?;
        let _ = take_back(dir, id);
        let mut going = Going { dir: dir.into(), id: id.into(), note, noted: Instant::now(), stays: file(dir, id).exists(), _lock: lock };
        (going.note.entry.status, going.note.started) = (Status::Running, None);
        going.write()?;
        Ok(going)
    }

    fn write(&mut self) -> Result<(), String> {
        self.noted = Instant::now();
        let text = serde_json::to_vec(&self.note).map_err(|e| e.to_string())?;
        let path = hidden(&self.dir, &self.id, NOTE);
        replace_file(&path, |f| std::io::Write::write_all(f, &text)).map_err(|e| format!("Couldn't write {}: {e}", path.display()))
    }

    /// The crawl is under way.
    pub(crate) fn started(&mut self) -> Result<(), String> {
        self.note.started = Some(std::process::id());
        self.write()
    }

    /// Writes down now and then how far the crawl got.
    pub(crate) fn progress(&mut self, p: Progress) {
        if self.noted.elapsed() >= NOTE_EVERY {
            (self.note.entry.urls, self.note.entry.percent) = (p.completed, Some(p.percent()));
            // The list only shows older numbers without it.
            let _ = self.write();
        }
    }

    /// What it was asked, once. A request taken back meanwhile doesn't count.
    pub(crate) fn asked(&self) -> Option<Pause> {
        let path = request_file(&self.dir, &self.id);
        let word = std::fs::read_to_string(&path).ok()?;
        std::fs::remove_file(&path).ok()?;
        [Pause::Only, Pause::WithActions].into_iter().find(|p| p.word() == word)
    }

    /// The crawl is saved. `paused`: it can be resumed, so the note stays. It still counts as running
    /// until this is dropped, so nobody resumes it while its exports are written.
    pub(crate) fn saved(&mut self, paused: bool) {
        self.stays = paused;
    }
}

impl Drop for Going {
    fn drop(&mut self) {
        if self.stays {
            let _ = std::fs::remove_file(lock_file(&self.dir, &self.id));
            let _ = take_back(&self.dir, &self.id);
        } else {
            forget(&self.dir, &self.id);
        }
    }
}
