//! Saved crawls (File › Save and Open): everything a crawl found, its start URL, mode and
//! configuration, in one gzip-compressed JSON file. Passwords and the app's own settings are never
//! written (the configuration skips them).

use std::collections::{BTreeSet, HashMap, HashSet};
use std::io::{BufReader, Read};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crawlcraft_core::analytics::PageNumbers;
use crawlcraft_core::crawl_analysis::Step;
use crawlcraft_core::crosspage::SitemapInfo;
use crawlcraft_core::google::Known;
use crawlcraft_core::search_console::SearchNumbers;
use crawlcraft_core::{CrawlConfig, LinkRecord, PageRecord};
use serde::{Deserialize, Serialize};

use crate::session::{CrawlData, CrawlMode, Job, Session, SpiderState, replace_file};

/// The file extension of a saved crawl.
pub const EXTENSION: &str = "crawlcraft";
/// What the file says it is, so another JSON file isn't taken for a crawl.
const FORMAT: &str = "crawlcraft-crawl";
/// The newest file layout this build writes and reads.
const VERSION: u32 = 1;
/// The most a saved crawl may unpack to, whatever its size, and how many times its size beyond that.
/// A crawl packs about 10 to 20 times; a file made to fill the memory packs up to 1000 times.
const MAX_UNPACKED: u64 = 1 << 30;
const MAX_PACKED: u64 = 100;

#[derive(Serialize, Deserialize)]
struct SavedCrawl {
    format: String,
    version: u32,
    /// The CrawlCraft version that wrote it.
    app_version: String,
    /// When it was saved, local time "YYYY-MM-DD HH:MM:SS".
    saved_at: String,
    started_at: Option<String>,
    /// When its results last changed (absent in older files).
    #[serde(default)]
    modified_at: Option<String>,
    elapsed_secs: u64,
    mode: CrawlMode,
    start: Option<String>,
    config: CrawlConfig,
    records: Vec<PageRecord>,
    links: Vec<LinkRecord>,
    /// Pages the Respect switches left out of the results (absent in older files).
    #[serde(default)]
    left_out: Vec<PageRecord>,
    sitemaps: SitemapInfo,
    list_order: Vec<String>,
    /// What Google Analytics and Search Console know of pages that weren't crawled, and whether
    /// they were asked (absent in older files).
    #[serde(default)]
    visits: Known<PageNumbers>,
    #[serde(default)]
    searches: Known<SearchNumbers>,
    /// The Crawl Analysis steps that ran. Older files don't have it: their analysis always ran.
    #[serde(default = "every_step")]
    analysed: Option<BTreeSet<Step>>,
    /// URLs found and not crawled (absent in older files).
    #[serde(default)]
    uncrawled: Option<usize>,
    /// Of a paused crawl: the URLs still to be crawled, and those it knows besides them and the pages
    /// (absent in older files, which can't be resumed).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    left: Vec<Job>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    also_seen: Vec<String>,
    /// The names of its WARC files in the archive folder (absent in older files).
    #[serde(default)]
    warc_names: Vec<String>,
}

fn every_step() -> Option<BTreeSet<Step>> {
    Some(Step::ALL.into())
}

/// The unpacked bytes of the gzip file at `path`, reading at most `limit` of them. Too large and
/// damaged are told apart, so the user knows whether to look for a smaller file or a new copy.
fn unpack(path: &Path, limit: u64) -> Result<Vec<u8>, String> {
    let file = std::fs::File::open(path).map_err(|e| format!("Couldn't open {}: {e}", path.display()))?;
    let mut text = Vec::new();
    let packed = flate2::read::GzDecoder::new(BufReader::new(file));
    if packed.header().is_none() {
        return Err(format!("{} isn't a saved crawl", path.display()));
    }
    let read = packed.take(limit.saturating_add(1)).read_to_end(&mut text);
    if text.len() as u64 > limit {
        return Err(format!("{} is too large to open: it unpacks to more than {} MB", path.display(), limit >> 20));
    }
    read.map_err(|_| format!("{} is damaged or incomplete", path.display()))?;
    Ok(text)
}

impl Session {
    /// Writes the crawl to `path`; returns how many URLs it holds. A running crawl must be paused
    /// or stopped first, so the file is one moment of it.
    pub fn save_crawl(&mut self, path: &Path) -> Result<usize, String> {
        if self.state() == SpiderState::Active {
            return Err("Pause or stop the crawl before saving it".into());
        }
        let elapsed_secs = self.progress().elapsed_secs;
        let uncrawled = self.uncrawled();
        let saved = {
            let s = self.lock();
            if s.data.records.is_empty() && s.data.left_out.is_empty() {
                return Err("There is no crawl to save".into());
            }
            SavedCrawl {
                format: FORMAT.into(),
                version: VERSION,
                app_version: env!("CARGO_PKG_VERSION").into(),
                saved_at: chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
                started_at: s.started_at.clone(),
                modified_at: s.modified_at.clone(),
                elapsed_secs,
                mode: s.mode,
                start: s.start.as_ref().map(ToString::to_string),
                config: s.config.clone(),
                records: s.data.records.to_vec(),
                links: s.data.links.iter().cloned().collect(),
                left_out: s.data.left_out.to_vec(),
                sitemaps: (*s.data.sitemaps).clone(),
                list_order: s.data.list_order.clone(),
                visits: s.data.elsewhere(&s.data.visits),
                searches: s.data.elsewhere(&s.data.searches),
                analysed: s.analysed.clone(),
                uncrawled,
                also_seen: if s.left().next().is_some() { s.also_seen() } else { Vec::new() },
                left: s.left().cloned().collect(),
                warc_names: s.warc_names.clone(),
            }
        };
        let n = saved.records.len();
        // Written next to the target and moved over it, so a failed save leaves the old file whole.
        replace_file(path, |f| {
            let mut gz = flate2::write::GzEncoder::new(f, flate2::Compression::default());
            serde_json::to_writer(&mut gz, &saved).map_err(std::io::Error::other)?;
            gz.finish()?;
            Ok(())
        })
        .map_err(|e| format!("Couldn't write {}: {e}", path.display()))?;
        Ok(n)
    }

    /// Replaces the current crawl with the one saved in `path`; returns how many URLs it holds.
    /// Its configuration comes back too, keeping the current passwords and app settings. One that was
    /// paused is paused again, so it can be resumed.
    pub fn open_crawl(&mut self, path: &Path) -> Result<usize, String> {
        if self.state() == SpiderState::Active {
            return Err("Pause or stop the crawl before opening a saved crawl".into());
        }
        let size = std::fs::metadata(path).map_or(0, |m| m.len());
        let text = unpack(path, MAX_UNPACKED.max(size.saturating_mul(MAX_PACKED)))?;
        let head: serde_json::Value = serde_json::from_slice(&text).map_err(|_| format!("{} isn't a saved crawl", path.display()))?;
        if head.get("format").and_then(|f| f.as_str()) != Some(FORMAT) {
            return Err(format!("{} isn't a saved crawl", path.display()));
        }
        match head.get("version").and_then(serde_json::Value::as_u64) {
            None => return Err(format!("{} is damaged or incomplete: it has no version", path.display())),
            Some(v) if v > u64::from(VERSION) => return Err(format!("{} was saved by a newer CrawlCraft; update to open it", path.display())),
            Some(_) => {}
        }
        let saved: SavedCrawl = serde_json::from_value(head).map_err(|e| format!("{} is damaged: {e}", path.display()))?;
        let current = self.config();
        self.clear();
        let mut s = self.lock();
        let config = saved.config.with_private_of(&current);
        s.rules = Arc::new(crawlcraft_core::rules::UrlRules::compile(&config).unwrap_or_default());
        s.checked_with = config.spelling.clone();
        s.config = config;
        s.mode = saved.mode;
        s.start = saved.start.as_deref().and_then(|u| url::Url::parse(u).ok());
        s.started_at = saved.started_at;
        s.modified_at = saved.modified_at.or(Some(saved.saved_at));
        // The clock shows the crawl's own duration, stopped.
        let now = Instant::now();
        s.started = now.checked_sub(Duration::from_secs(saved.elapsed_secs)).or(Some(now));
        s.ended = Some(now);
        // Everything found counts as seen, so crawling URLs again doesn't fetch the rest anew.
        let mut seen: HashSet<String> = saved.records.iter().chain(&saved.left_out).map(|r| r.address.clone()).collect();
        seen.extend(saved.links.iter().map(|l| l.to.clone()));
        let mut links = saved.links;
        s.texts = Default::default();
        links.iter_mut().for_each(|l| s.texts.share(l));
        s.seen = seen;
        s.analysed = saved.analysed;
        s.uncrawled = saved.uncrawled;
        s.warc_names = saved.warc_names;
        let generation = s.data.generation + 1;
        let index: HashMap<String, usize> = saved.records.iter().enumerate().map(|(i, r)| (r.address.clone(), i)).collect();
        let n = saved.records.len();
        s.data = CrawlData {
            records: Arc::new(saved.records),
            index,
            links: links.into(),
            left_out: Arc::new(saved.left_out),
            sitemaps: Arc::new(saved.sitemaps),
            list_order: saved.list_order,
            visits: Arc::new(saved.visits),
            searches: Arc::new(saved.searches),
            generation,
        };
        if !saved.left.is_empty() {
            s.pause_with(saved.left, saved.also_seen);
        }
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unpacking_stops_at_the_limit_and_damage_is_named() {
        let path = std::env::temp_dir().join(format!("crawlcraft-unpack-{}.crawlcraft", std::process::id()));
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        std::io::Write::write_all(&mut gz, &[0u8; 4096]).expect("compress");
        let packed = gz.finish().expect("compress");
        std::fs::write(&path, &packed).expect("write");
        let err = unpack(&path, 1024).expect_err("4 KB is over a 1 KB limit");
        assert!(err.contains("too large"), "a bomb is refused as too large: {err}");
        assert_eq!(unpack(&path, 4096).expect("fits").len(), 4096, "a file exactly at the limit is allowed");
        std::fs::write(&path, &packed[..packed.len() / 2]).expect("write");
        let err = unpack(&path, 1 << 20).expect_err("a cut-off file");
        assert!(err.contains("damaged or incomplete") && !err.contains("too large"), "a truncated file is damaged: {err}");
        std::fs::write(&path, "just some text, not packed at all").expect("write");
        assert!(unpack(&path, 1024).expect_err("another file").contains("isn't a saved crawl"));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_file_without_a_version_is_damaged_not_newer() {
        let path = std::env::temp_dir().join(format!("crawlcraft-version-{}.crawlcraft", std::process::id()));
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        std::io::Write::write_all(&mut gz, format!(r#"{{"format":"{FORMAT}"}}"#).as_bytes()).expect("compress");
        std::fs::write(&path, gz.finish().expect("compress")).expect("write");
        let err = Session::default().open_crawl(&path).expect_err("no version to read");
        assert!(err.contains("damaged") && !err.contains("newer"), "no version is not a newer CrawlCraft: {err}");
        let _ = std::fs::remove_file(&path);
    }
}
