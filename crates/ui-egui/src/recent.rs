//! The recently used lists behind File › Import Recent and Crawl Recent and Configuration ›
//! Profiles › Load Recent, kept in `recent.json` in the settings folder.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

/// Most entries a list keeps.
pub const MAX: usize = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum List {
    /// Saved crawl files, opened or saved.
    SavedCrawls,
    /// Start URLs crawled in spider mode.
    StartUrls,
    /// Configuration profiles, loaded or saved.
    Profiles,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Lists {
    saved_crawls: Vec<String>,
    start_urls: Vec<String>,
    profiles: Vec<String>,
}

impl Lists {
    fn get(&mut self, list: List) -> &mut Vec<String> {
        match list {
            List::SavedCrawls => &mut self.saved_crawls,
            List::StartUrls => &mut self.start_urls,
            List::Profiles => &mut self.profiles,
        }
    }
}

static LISTS: Mutex<Option<Lists>> = Mutex::new(None);
/// Bumped on every change, so the system menu bar is rebuilt with the new entries.
static GENERATION: AtomicU64 = AtomicU64::new(0);

fn with<R>(f: impl FnOnce(&mut Lists) -> R) -> R {
    let mut guard = LISTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let lists = guard.get_or_insert_with(|| {
        crate::i18n::settings_file("recent.json").and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    });
    f(lists)
}

/// The list's entries, the newest first.
pub fn items(list: List) -> Vec<String> {
    with(|l| l.get(list).clone())
}

/// Puts `item` at the top of the list (once) and saves the lists.
pub fn add(list: List, item: &str) {
    let item = item.trim();
    if item.is_empty() {
        return;
    }
    let text = with(|l| {
        let v = l.get(list);
        v.retain(|x| x != item);
        v.insert(0, item.to_string());
        v.truncate(MAX);
        serde_json::to_string_pretty(&*l).unwrap_or_default()
    });
    GENERATION.fetch_add(1, Ordering::Relaxed);
    save(&text);
}

fn save(text: &str) {
    if let Some(path) = crate::i18n::settings_file("recent.json") {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(path, text);
    }
}

/// Takes `item` off the list and saves the lists.
pub fn remove(list: List, item: &str) {
    let text = with(|l| {
        l.get(list).retain(|x| x != item);
        serde_json::to_string_pretty(&*l).unwrap_or_default()
    });
    GENERATION.fetch_add(1, Ordering::Relaxed);
    save(&text);
}

/// Empties the list and saves the lists.
pub fn clear(list: List) {
    let text = with(|l| {
        l.get(list).clear();
        serde_json::to_string_pretty(&*l).unwrap_or_default()
    });
    GENERATION.fetch_add(1, Ordering::Relaxed);
    save(&text);
}

pub fn generation() -> u64 {
    GENERATION.load(Ordering::Relaxed)
}
