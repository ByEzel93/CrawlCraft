//! Runs Custom JavaScript in the rendered page and does what its snippets ask for: values for the tab,
//! files and downloads.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use crawlcraft_core::snippets::{self, FOLDER, MAX_WAIT_SECS, Outcome, Snippet, SnippetKind, SnippetResult};
use crawlcraft_core::{ConsoleEntry, CrawlConfig, Rendering};
use serde_json::{Value, json};

use crate::cdp::Page;
use crate::fetch;
use crate::render::Renderer;

/// Longest a snippet may keep the page busy before it's cut off, in milliseconds. One that waits for
/// something has as long as the page itself has to load.
const BUSY_MS: u64 = 15_000;
/// Most files one snippet downloads from a page, and redirects followed for each.
const MAX_DOWNLOADS: usize = 200;
const MAX_REDIRECTS: usize = 5;

fn of_kind(config: &CrawlConfig, kind: SnippetKind) -> impl Iterator<Item = &Snippet> {
    config.snippets.iter().filter(move |s| s.kind == kind)
}

/// Runs a snippet's code. An extraction's result is waited for; an action's isn't.
fn run(tab: &mut Page, s: &Snippet) -> Result<Value, String> {
    let result = s.kind == SnippetKind::Extraction;
    let started = Instant::now();
    let ask = json!({
        "expression": snippets::script(&s.code), "returnByValue": result, "awaitPromise": result, "userGesture": true, "timeout": BUSY_MS
    });
    tab.call("Runtime.evaluate", ask).map_err(|e| {
        // Chrome calls a script it cut off an internal error.
        if started.elapsed() >= Duration::from_millis(BUSY_MS) { "The snippet took too long and was stopped.".into() } else { e }
    })
}

/// Starts the actions meant for this type of page and gives them the longest of their waits. Returns
/// those that failed, with the reason.
pub(crate) fn act(tab: &mut Page, content_type: &str, config: &CrawlConfig) -> Vec<(String, String)> {
    let mut failed = Vec::new();
    let mut wait = None;
    for s in of_kind(config, SnippetKind::Action).filter(|s| s.runs_on(content_type)) {
        if let Some(e) = run(tab, s).map_or_else(Some, |a| snippets::failure(&a, &s.code)) {
            failed.push((s.name.clone(), e));
        }
        wait = wait.max(Some(s.wait_secs.min(MAX_WAIT_SECS)));
    }
    if let Some(secs) = wait {
        std::thread::sleep(Duration::from_secs(u64::from(secs)));
    }
    failed
}

/// Runs the extractions one after another; none for those that aren't meant for this type of page.
pub(crate) fn extract(tab: &mut Page, content_type: &str, config: &CrawlConfig) -> Vec<Option<Outcome>> {
    of_kind(config, SnippetKind::Extraction)
        .map(|s| s.runs_on(content_type).then(|| run(tab, s).map_or_else(Outcome::Failed, |a| snippets::read(&a, &s.code))))
        .collect()
}

/// Each extraction's result on a page, after saving what it asked to save.
pub(crate) fn keep(found: Vec<Option<Outcome>>, config: &CrawlConfig) -> Vec<SnippetResult> {
    found.into_iter().map(|o| o.map(|o| settle(o, config)).unwrap_or_default()).collect()
}

/// The same error for every extraction meant for a page that couldn't be opened.
pub(crate) fn all_failed(why: &str, content_type: &str, config: &CrawlConfig) -> Vec<SnippetResult> {
    let of = |s: &Snippet| SnippetResult { error: s.runs_on(content_type).then(|| why.to_string()), ..SnippetResult::default() };
    of_kind(config, SnippetKind::Extraction).map(of).collect()
}

fn settle(outcome: Outcome, config: &CrawlConfig) -> SnippetResult {
    let failed = |e: String| SnippetResult { error: Some(e), ..SnippetResult::default() };
    let folder = || match config.snippet_folder.trim() {
        "" => Err("Choose a folder for files in Configuration › Custom › Custom JavaScript first.".to_string()),
        f => Ok(PathBuf::from(f)),
    };
    let shown = |p: &Path| p.display().to_string();
    match outcome {
        Outcome::Values(values) => SnippetResult { values, error: None },
        Outcome::Failed(e) => failed(e),
        Outcome::Save { name, text, append } => {
            let saved = folder().and_then(|f| {
                let path = f.join(snippets::file_path(&name).ok_or("The file needs a name.")?);
                if append { add(&path, text.as_bytes()) } else { crate::session::write_whole(&path, text.as_bytes()) }.map(|()| path)
            });
            saved.map_or_else(failed, |p| SnippetResult { values: vec![shown(&p)], error: None })
        }
        Outcome::Download(urls) => match folder() {
            Err(e) => failed(e),
            Ok(f) => {
                let agent = fetch::agent(config);
                let mut r = SnippetResult::default();
                for url in urls.iter().take(MAX_DOWNLOADS) {
                    match download(&agent, url, &f.join(FOLDER), config) {
                        Ok(p) => r.values.push(shown(&p)),
                        Err(e) => _ = r.error.get_or_insert_with(|| format!("Couldn't save {url}: {e}")),
                    }
                }
                r
            }
        },
    }
}

/// Adds to the end of a file, in one write so that pages read at the same time don't mix.
fn add(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let open = || {
        path.parent().map_or(Ok(()), std::fs::create_dir_all)?;
        std::fs::OpenOptions::new().create(true).append(true).open(path)?.write_all(bytes)
    };
    open().map_err(|e| e.to_string())
}

/// Fetches `url` and saves it under `folder`, laid out as the website archive is.
fn download(agent: &fetch::Client, url: &str, folder: &Path, config: &CrawlConfig) -> Result<PathBuf, String> {
    let mut at = url::Url::parse(url).map_err(|_| "it isn't a full address".to_string())?;
    for _ in 0..=MAX_REDIRECTS {
        if !matches!(at.scheme(), "http" | "https") {
            return Err("only http and https addresses can be saved".into());
        }
        let f = fetch::get(agent, at.as_str(), config.max_body_bytes, &config.http_headers)?;
        let header = |name: &str| f.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str());
        match f.status {
            200..=299 => {
                if let Some(e) = f.body_error {
                    return Err(e);
                }
                let html = header("content-type").is_some_and(|t| t.trim_start().to_ascii_lowercase().starts_with("text/html"));
                let path = folder.join(crawlcraft_core::archive::path_for(&at, html));
                return crate::session::write_whole(&path, &f.body).map(|()| path);
            }
            300..=399 => at = header("location").and_then(|l| at.join(l).ok()).ok_or("it redirects nowhere")?,
            n => return Err(format!("it answered {n}")),
        }
    }
    Err("it redirects too often".into())
}

/// What trying a snippet on one URL came to.
#[derive(Clone, Debug, Default)]
pub struct Trial {
    pub values: Vec<String>,
    pub error: Option<String>,
    /// What it would save during a crawl; trying it saves nothing.
    pub would_save: Option<String>,
    pub console: Vec<ConsoleEntry>,
}

/// Opens `url` with the crawl's rendering settings and runs one snippet on it, whatever its content
/// types. Blocks until it's through.
pub fn try_snippet(config: &CrawlConfig, snippet: &Snippet, url: &str) -> Trial {
    let mut c = config.clone();
    c.snippets = vec![Snippet { content_types: String::new(), ..snippet.clone() }];
    c.render.mode = Rendering::JavaScript;
    (c.render.screenshots, c.render.console_log) = (false, true);
    let address = url.trim();
    let address = if address.contains("://") { address.to_string() } else { format!("https://{address}") };
    let mut t = Trial::default();
    if !url::Url::parse(&address).is_ok_and(|u| matches!(u.scheme(), "http" | "https")) {
        t.error = Some("Enter a valid http(s) URL".into());
        return t;
    }
    let r = match Renderer::launch(&c).and_then(|rn| rn.render(&address, "", &c)) {
        Ok(r) => r,
        Err(e) => {
            t.error = Some(e);
            return t;
        }
    };
    t.console = r.console;
    t.error = r.failed_actions.into_iter().next().map(|(_, e)| e);
    match r.snippets.into_iter().flatten().next() {
        Some(Outcome::Values(v)) => t.values = v,
        Some(Outcome::Failed(e)) => t.error = Some(e),
        Some(Outcome::Save { name, .. }) => t.would_save = Some(name),
        Some(Outcome::Download(urls)) => t.would_save = Some(urls.join("\n")),
        None => {}
    }
    t
}

/// [`try_snippet`] on a thread of its own; the answer arrives on the channel.
pub fn try_in_background(config: CrawlConfig, snippet: Snippet, url: String) -> mpsc::Receiver<Trial> {
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = send.send(try_snippet(&config, &snippet, &url));
    });
    receive
}
