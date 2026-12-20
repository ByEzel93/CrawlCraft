//! The crawl library: crawls kept in a folder (one saved-crawl file each) with an index of their
//! names, start URLs and dates, so File › Crawls can list them without opening every file.
//! Crawls older than the retention period are deleted unless marked to keep.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::saved::EXTENSION;
use crate::session::{CrawlMode, Session};

/// The index file in the library folder.
const INDEX: &str = "library.json";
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

/// What the index knows about one crawl.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub name: String,
    pub start: Option<String>,
    pub mode: CrawlMode,
    /// When it was last saved, local time "YYYY-MM-DD HH:MM:SS".
    pub saved_at: String,
    pub urls: usize,
    /// The file's size in bytes.
    pub bytes: u64,
    /// Kept whatever the retention period.
    pub keep: bool,
}

/// The index: crawl id (its file name without the extension) to what it holds.
type Index = BTreeMap<String, Entry>;

/// The index of `dir`: empty without a file, and an error when the file can't be read, so that
/// nothing is written over it. Ids that aren't ours are left out: they could name a file elsewhere.
fn read_index(dir: &Path) -> Result<Index, String> {
    let path = dir.join(INDEX);
    let unreadable = |e: String| format!("The crawl library index {} can't be read: {e}", path.display());
    let mut index: Index = match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| unreadable(e.to_string()))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Index::new(),
        Err(e) => return Err(unreadable(e.to_string())),
    };
    index.retain(|id, _| valid_id(id));
    Ok(index)
}

/// Changes the index and writes it back, with no other window or program changing it meanwhile.
fn change_index<T>(dir: &Path, f: impl FnOnce(&mut Index) -> Result<T, String>) -> Result<T, String> {
    let locked = std::fs::File::create(dir.join(LOCK)).and_then(|lock| lock.lock().map(|()| lock));
    let _lock = locked.map_err(|e| format!("Couldn't lock the crawl library: {e}"))?;
    let mut index = read_index(dir)?;
    let out = f(&mut index)?;
    write_index(dir, &index)?;
    Ok(out)
}

fn write_index(dir: &Path, index: &Index) -> Result<(), String> {
    let text = serde_json::to_string_pretty(index).map_err(|e| e.to_string())?;
    let tmp = dir.join(format!("{INDEX}.part"));
    std::fs::write(&tmp, text).and_then(|()| std::fs::rename(&tmp, dir.join(INDEX))).map_err(|e| format!("Couldn't write the crawl library index: {e}"))
}

/// The file of crawl `id`.
pub fn file(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("{id}.{EXTENSION}"))
}

/// A new crawl id: the time, so ids sort by when the crawl began and don't repeat.
pub fn new_id() -> String {
    chrono::Local::now().format("%Y%m%d-%H%M%S-%3f").to_string()
}

/// Whether `id` could name a file in the library (no folders, nothing hidden).
fn valid_id(id: &str) -> bool {
    !id.is_empty() && !id.starts_with('.') && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// The crawls in the library, newest first. A crawl whose file is gone is left out.
pub fn list(dir: &Path) -> Vec<(String, Entry)> {
    let mut v: Vec<(String, Entry)> = read_index(dir).unwrap_or_default().into_iter().filter(|(id, _)| file(dir, id).is_file()).collect();
    v.sort_by(|a, b| b.1.saved_at.cmp(&a.1.saved_at).then(b.0.cmp(&a.0)));
    v
}

/// A name for a crawl from its start URL: the host, or "Crawl" for a list.
fn default_name(start: Option<&str>) -> String {
    start.and_then(|s| url::Url::parse(s).ok()).and_then(|u| u.host_str().map(str::to_string)).unwrap_or_else(|| "Crawl".into())
}

impl Session {
    /// Saves the crawl as library crawl `id` (replacing an earlier save of it, keeping its name
    /// and mark); returns how many URLs it holds.
    pub fn save_to_library(&mut self, dir: &Path, id: &str) -> Result<usize, String> {
        if !valid_id(id) {
            return Err(format!("`{id}` isn't a crawl id"));
        }
        std::fs::create_dir_all(dir).map_err(|e| format!("Couldn't create {}: {e}", dir.display()))?;
        // Before the crawl is written, so a file no index names isn't left behind.
        read_index(dir)?;
        let path = file(dir, id);
        let urls = self.save_crawl(&path)?;
        let start = self.start_url();
        let mode = self.mode();
        let bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        change_index(dir, |index| {
            let old = index.remove(id);
            let name = old.as_ref().map_or_else(|| default_name(start.as_deref()), |o| o.name.clone());
            let saved_at = chrono::Local::now().format(DATE).to_string();
            index.insert(id.to_string(), Entry { name, start, mode, saved_at, urls, bytes, keep: old.is_some_and(|o| o.keep) });
            Ok(())
        })?;
        Ok(urls)
    }
}

fn change(dir: &Path, id: &str, f: impl FnOnce(&mut Entry)) -> Result<(), String> {
    change_index(dir, |index| {
        f(index.get_mut(id).ok_or_else(|| format!("There is no crawl `{id}` in the library"))?);
        Ok(())
    })
}

/// Gives crawl `id` a new name.
pub fn rename(dir: &Path, id: &str, name: &str) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("A crawl needs a name".into());
    }
    change(dir, id, |e| e.name = name.to_string())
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
    change_index(dir, |index| {
        let path = file(dir, id);
        if index.remove(id).is_none() && !path.exists() {
            return Err(format!("There is no crawl `{id}` in the library"));
        }
        match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("Couldn't delete {}: {e}", path.display())),
            _ => Ok(()),
        }
    })
}

/// Deletes the crawls last saved more than `days` days before `now`, except those marked to keep
/// and `except`; returns how many went.
pub fn purge(dir: &Path, days: u32, except: Option<&str>, now: chrono::NaiveDateTime) -> Result<usize, String> {
    let cutoff = now - chrono::Duration::days(i64::from(days));
    let old: Vec<String> = read_index(dir)?
        .into_iter()
        .filter(|(id, e)| !e.keep && Some(id.as_str()) != except)
        .filter(|(_, e)| chrono::NaiveDateTime::parse_from_str(&e.saved_at, DATE).is_ok_and(|t| t < cutoff))
        .map(|(id, _)| id)
        .collect();
    for id in &old {
        delete(dir, id)?;
    }
    Ok(old.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(saved_at: &str, keep: bool) -> Entry {
        Entry { name: "x".into(), start: None, mode: CrawlMode::Spider, saved_at: saved_at.into(), urls: 1, bytes: 1, keep }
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
        write_index(&dir, &index).expect("index");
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
        assert!(Session::default().save_to_library(&dir, "new").is_err());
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
        write_index(&inside, &Index::from([("../secret".to_string(), entry("2026-01-01 10:00:00", false))])).expect("index");
        assert!(list(&inside).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_id_cannot_reach_outside_the_library() {
        let dir = std::env::temp_dir();
        assert!(delete(&dir, "../settings").is_err());
        assert!(delete(&dir, ".hidden").is_err());
    }
}
