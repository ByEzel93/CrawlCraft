//! JavaScript rendering: pages are opened in an installed Chrome (or Chromium) running without a
//! window, and the HTML is read after their scripts ran.
//!
//! A small script we wrote ([`PROBE`]) measures what only a laid-out page can tell: tap target
//! sizes, font sizes, sideways scrolling and text contrast.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use base64::Engine as _;
use crawlcraft_core::json::Field;
use crawlcraft_core::snippets::Outcome;
use crawlcraft_core::{ConsoleEntry, CrawlConfig, RenderWait, Resource, SystemSettings};
use serde_json::{Value, json};

use crate::cdp::{self, Browser, Gate, Page};

/// What the browser gave back for one page.
#[derive(Debug, Default)]
pub struct Rendered {
    pub html: String,
    /// The bytes the page and everything it loaded took over the network.
    pub weight: u64,
    /// What it loaded, or tried to.
    pub resources: Vec<Resource>,
    /// Of `resources`, those a redirect led to.
    pub redirected: HashSet<String>,
    pub images: Vec<MeasuredImage>,
    /// Where the page sent the browser on to. It wasn't followed, and nothing else was read then.
    pub sent_to: Option<String>,
    pub console: Vec<ConsoleEntry>,
    pub probe: Probe,
    pub screenshot: Option<Vec<u8>>,
    /// What each Custom JavaScript extraction came to, none for those that don't run here.
    pub snippets: Vec<Option<Outcome>>,
    /// The actions that stopped with an error, and why.
    pub failed_actions: Vec<(String, String)>,
}

/// Measurements of the laid-out page.
#[derive(Debug, Default, PartialEq)]
pub struct Probe {
    pub small_targets: u32,
    pub small_text_share: f32,
    pub content_wider: bool,
    pub contrast_fails: u32,
    /// Selectors of those elements, at most [`crawlcraft_core::a11y::MOST_PLACES`] each.
    pub small_target_places: Vec<String>,
    pub contrast_places: Vec<String>,
}

/// An `<img>` of the laid-out page, or a `<source>` with the size of the `<img>` it stands for.
#[derive(Debug, Default, PartialEq, serde::Deserialize)]
pub struct MeasuredImage {
    /// Its attributes as written.
    pub src: String,
    pub srcset: String,
    pub display: (u32, u32),
    /// The size of the file `src` names, if the page shows that one.
    pub natural: Option<(u32, u32)>,
}

/// A browser shared by the crawl's workers; each page gets its own tab.
#[derive(Debug)]
pub struct Renderer {
    pub(crate) browser: Browser,
    /// The bytes each URL took when it was loaded. Pages share the browser's cache, and a file that
    /// comes from there still belongs to the page's weight.
    sizes: Mutex<HashMap<String, u64>>,
    /// Set when the crawl is stopped, which ends the pages' waits.
    cancel: Arc<AtomicBool>,
}

/// The Chrome or Chromium JavaScript rendering finds by itself (the `CRAWLCRAFT_CHROME` or `CHROME`
/// variable, then the usual install places), if any.
pub fn installed_browser() -> Option<std::path::PathBuf> {
    cdp::find_browser()
}

/// The browser to use: the one chosen in Settings, else the one found. Everything that starts a browser asks here.
pub fn browser_for(system: &SystemSettings) -> Result<std::path::PathBuf, String> {
    if system.no_browser {
        return Err("The browser is turned off in Settings › Embedded Browser.".into());
    }
    match system.browser.as_deref().map(str::trim).filter(|p| !p.is_empty()) {
        Some(chosen) => {
            let p = std::path::PathBuf::from(chosen);
            if p.is_file() { Ok(p) } else { Err(format!("The browser chosen in Settings › Embedded Browser wasn't found: {chosen}")) }
        }
        None => installed_browser().ok_or_else(|| "This needs Google Chrome or Chromium, and neither was found on this computer.".to_string()),
    }
}

impl Renderer {
    /// Starts the browser, logged in where the person is, or says why it can't.
    pub fn launch(config: &CrawlConfig) -> Result<Renderer, String> {
        let (width, height) = config.render.window();
        let browser = Browser::launch(&browser_for(&config.system)?, width, height, config.system.proxy.as_ref())?;
        if !config.auth.logins.is_empty() {
            crate::login::give_cookies(&mut browser.new_page(Duration::from_secs(10))?, &config.auth)?;
        }
        Ok(Renderer { browser, sizes: Mutex::default(), cancel: Arc::default() })
    }

    /// Ends the waits of the pages being rendered, so that stopping a crawl doesn't sit out their sleeps.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    /// Opens `url`, waits as configured, runs the snippets for `content_type`, and reads the rendered
    /// page. Files `gate` refuses aren't loaded.
    pub fn render(&self, url: &str, content_type: &str, config: &CrawlConfig, gate: Option<Gate<'_>>) -> Result<Rendered, String> {
        self.open(url, content_type, config, gate, true)
    }

    /// Opens a URL that isn't a page only to run the snippets for its type.
    pub fn run_snippets(&self, url: &str, content_type: &str, config: &CrawlConfig, gate: Option<Gate<'_>>) -> Result<Vec<Option<Outcome>>, String> {
        self.open(url, content_type, config, gate, false).map(|r| r.snippets)
    }

    fn open(&self, url: &str, content_type: &str, config: &CrawlConfig, gate: Option<Gate<'_>>, read: bool) -> Result<Rendered, String> {
        let r = &config.render;
        let timeout = render_timeout(config);
        let mut tab = self.browser.new_page(timeout)?;
        tab.stop_on(self.cancel.clone());
        let fail = |e: String| format!("JavaScript rendering failed: {e}");
        let mut out = (|| {
            // What the crawl doesn't check isn't loaded either.
            let blocked: Vec<&str> = [
                (config.check_images, "Image"),
                (config.check_css, "Stylesheet"),
                (config.check_css, "Font"),
                (config.check_javascript, "Script"),
                (config.crawl_media, "Media"),
            ]
            .iter()
            .filter_map(|(on, kind)| (!on).then_some(*kind))
            .collect();
            tab.stay = read.then(Default::default);
            introduce(&mut tab, config, &blocked, gate)?;
            let (width, height) = r.window();
            metrics(&mut tab, r, width, height)?;
            if r.touch {
                tab.call("Emulation.setTouchEmulationEnabled", json!({ "enabled": true, "maxTouchPoints": 5 }))?;
            }
            if r.console_log {
                tab.call("Runtime.enable", json!({}))?;
                tab.call("Log.enable", json!({}))?;
                let _ = tab.call("Audits.enable", json!({}));
            }
            visit(&mut tab, url, config)?;
            // Let go of from here on, as an action may click a link.
            if let Some(sent_to) = tab.stay.take().and_then(|s| s.sent_to) {
                return Ok(Rendered { sent_to: Some(sent_to), ..Rendered::default() });
            }
            let failed_actions = crate::snippets::act(&mut tab, content_type, config);
            if !read {
                let snippets = crate::snippets::extract(&mut tab, content_type, config);
                return Ok(Rendered { snippets, failed_actions, ..Rendered::default() });
            }
            let html = page_html(&mut tab, r)?;
            let probe = string(&mut tab, PROBE).map(|j| parse_probe(&j)).unwrap_or_default();
            let images = string(&mut tab, IMAGES).ok().and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default();
            if r.screenshots && r.resize_to_content {
                // Grow the window to the page's height, give the page time to lay out again, then shoot.
                let full = tab
                    .evaluate("Math.max(document.documentElement.scrollHeight, document.body ? document.body.scrollHeight : 0)")
                    .ok()
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0) as u32;
                if full > height {
                    metrics(&mut tab, r, width, full.min(16_000))?;
                    tab.idle(Duration::from_secs(u64::from(r.resize_secs.clamp(1, 300))));
                }
            }
            let screenshot = if r.screenshots {
                tab.call("Page.captureScreenshot", json!({ "format": "png", "fromSurface": true }))
                    .ok()
                    .and_then(|v| v.field("data").as_str().and_then(|d| base64::engine::general_purpose::STANDARD.decode(d).ok()))
            } else {
                None
            };
            let (resources, redirected, weight) =
                resources(tab.events(), tab.received(), &tab.refused, &mut self.sizes.lock().unwrap_or_else(PoisonError::into_inner));
            // Last, so that a snippet can't change what was read.
            let snippets = crate::snippets::extract(&mut tab, content_type, config);
            Ok::<_, String>(Rendered {
                html,
                weight,
                resources,
                redirected,
                images,
                sent_to: None,
                console: Vec::new(),
                probe,
                screenshot,
                snippets,
                failed_actions,
            })
        })()
        .map_err(fail)?;
        if r.console_log {
            out.console = crate::console::entries(&tab.take_events(Duration::from_millis(50)));
        }
        Ok(out)
    }
}

/// The most files kept for a page; one that goes on asking isn't followed for ever.
const MAX_RESOURCES: usize = 2000;

/// The most URLs whose size is remembered for a crawl; when there are more, one is forgotten.
const MAX_SIZES: usize = 5_000;

/// The files a tab's page asked for, and the bytes it took over the network with them, from the
/// tab's events and the bytes each request received. What came from the browser's cache counts as
/// much as when it was loaded, which `sizes` remembers. `refused` are the addresses robots.txt
/// didn't let it load.
fn resources(
    events: &[Value],
    received: &HashMap<String, u64>,
    refused: &HashSet<String>,
    sizes: &mut HashMap<String, u64>,
) -> (Vec<Resource>, HashSet<String>, u64) {
    let mut redirected = HashSet::new();
    let mut all: Vec<Resource> = Vec::new();
    let mut known: HashMap<&str, usize> = HashMap::new();
    // The page's own request, and where its last entry ends: it is no file of its own.
    let (mut page, mut own) = (None, 0);
    let mut weight = 0;
    for e in events {
        let p = &e["params"];
        let Some(id) = p["requestId"].as_str() else { continue };
        let method = e["method"].as_str().unwrap_or_default();
        let answer = match method {
            "Network.requestWillBeSent" => &p["redirectResponse"],
            "Network.responseReceived" => &p["response"],
            _ => &Value::Null,
        };
        if let (Some(status), Some(&i)) = (answer.field("status").as_u64(), known.get(id))
            && let Some(r) = all.get_mut(i)
        {
            r.status_code = status as u16;
            let name = ureq::http::StatusCode::from_u16(r.status_code).ok().and_then(|s| s.canonical_reason()).unwrap_or_default();
            r.status = answer["statusText"].as_str().filter(|t| !t.is_empty()).unwrap_or(name).to_string();
            r.content_type = answer["mimeType"].as_str().unwrap_or_default().to_string();
        }
        if method == "Network.requestWillBeSent" {
            known.insert(id, all.len());
            let url = p.field("request").field("url").as_str().unwrap_or_default().to_string();
            if !p["redirectResponse"].is_null() {
                redirected.insert(url.clone());
            }
            all.push(Resource { url, ..Resource::default() });
            if *page.get_or_insert(id) == id {
                own = all.len();
            }
            continue;
        }
        let Some(r) = known.get(id).and_then(|&i| all.get_mut(i)).filter(|r| r.url.starts_with("http")) else { continue };
        match method {
            "Network.loadingFinished" => {
                let bytes = p["encodedDataLength"].as_f64().unwrap_or(0.0) as u64;
                if bytes > 0 {
                    if sizes.len() >= MAX_SIZES && !sizes.contains_key(&r.url) {
                        // Room is made by forgetting one URL, which may be one that comes from the cache later.
                        if let Some(url) = sizes.keys().next().cloned() {
                            sizes.remove(&url);
                        }
                    }
                    sizes.insert(r.url.clone(), bytes);
                }
                r.transferred = if bytes > 0 { bytes } else { sizes.get(&r.url).copied().unwrap_or(0) };
                weight += r.transferred;
            }
            "Network.loadingFailed" if refused.contains(&r.url) => r.status = "Blocked by robots.txt".into(),
            // The page changed its mind, or the configuration leaves out files of this kind.
            "Network.loadingFailed" if p["canceled"] == true || p["blockedReason"] == "inspector" => {}
            "Network.loadingFailed" if r.status_code == 0 => r.status = p["errorText"].as_str().unwrap_or("Failed").to_string(),
            _ => {}
        }
    }
    for (id, &i) in &known {
        if let Some(r) = all.get_mut(i) {
            r.size = received.get(*id).copied().unwrap_or(0);
        }
    }
    all.drain(..own);
    let mut seen = HashSet::new();
    // Without a status the page stopped waiting for it, or was read before it came.
    all.retain(|r| r.url.starts_with("http") && !(r.status_code == 0 && r.status.is_empty()) && seen.insert(r.url.clone()));
    all.truncate(MAX_RESOURCES);
    (all, redirected, weight)
}

/// Sets the emulated window: size, scaling factor and whether it's a mobile device.
fn metrics(tab: &mut Page, r: &crawlcraft_core::RenderConfig, width: u32, height: u32) -> Result<(), String> {
    tab.call(
        "Emulation.setDeviceMetricsOverride",
        json!({ "width": width, "height": height, "deviceScaleFactor": f64::from(r.scale.clamp(0.1, 10.0)), "mobile": r.mobile }),
    )
    .map(|_| ())
}

/// Has the tab ask for pages as the crawl does: its user-agent, headers and passwords. Files of the `blocked` kinds, and
/// those `gate` refuses, aren't loaded.
pub(crate) fn introduce<'g>(tab: &mut Page<'g>, config: &CrawlConfig, blocked: &[&str], gate: Option<Gate<'g>>) -> Result<(), String> {
    tab.call("Network.enable", json!({}))?;
    tab.call("Network.setUserAgentOverride", json!({ "userAgent": config.user_agent }))?;
    let headers: serde_json::Map<String, Value> =
        config.http_headers.iter().filter(|(k, _)| !k.trim().is_empty()).map(|(k, v)| (k.trim().to_string(), Value::from(v.as_str()))).collect();
    if !headers.is_empty() {
        tab.call("Network.setExtraHTTPHeaders", json!({ "headers": headers }))?;
    }
    let passwords = if config.auth.allow { config.auth.credentials.as_slice() } else { &[] };
    tab.intercept(blocked, gate, passwords, config.system.proxy.as_ref())
}

/// Goes to `url`, logged in where the person is, and waits as configured.
pub(crate) fn visit(tab: &mut Page, url: &str, config: &CrawlConfig) -> Result<(), String> {
    tab.call("Page.enable", json!({}))?;
    for script in config.auth.logins.iter().filter_map(crate::login::storage_script) {
        tab.call("Page.addScriptToEvaluateOnNewDocument", json!({ "source": script }))?;
    }
    tab.forget("Page.loadEventFired");
    let nav = tab.call("Page.navigate", json!({ "url": url }))?;
    if let Some(e) = nav.field("errorText").as_str().filter(|e| !e.is_empty()) {
        return Err(e.to_string());
    }
    if !tab.wait_for("Page.loadEventFired", render_timeout(config))? && !tab.sent_on() {
        return Err("the page didn't finish loading in time".into());
    }
    wait(tab, config.render.wait, config.render.ajax_timeout_secs);
    Ok(())
}

/// The page as it stands now, with what its shadow roots and iframes hold where the settings want that.
pub(crate) fn page_html(tab: &mut Page, r: &crawlcraft_core::RenderConfig) -> Result<String, String> {
    let html = string(tab, "document.documentElement ? document.documentElement.outerHTML : ''")?;
    if (r.flatten_shadow_dom || r.flatten_iframes)
        && let Ok(snapshot) = tab.call("DOMSnapshot.captureSnapshot", json!({ "computedStyles": [] }))
        && let Some(flat) = crawlcraft_core::flatten::flatten(&snapshot, r.flatten_shadow_dom, r.flatten_iframes)
    {
        return Ok(flat);
    }
    Ok(html)
}

pub(crate) fn string(tab: &mut Page, js: &str) -> Result<String, String> {
    Ok(tab.evaluate(js)?.as_str().map(str::to_string).unwrap_or_default())
}

/// How long a page may take: the response timeout, plus the AJAX wait. The wait is held to the
/// five minutes the UI allows (and [`wait`] keeps to), and the sum saturates, so a profile's huge
/// value can't wrap or panic.
pub(crate) fn render_timeout(config: &CrawlConfig) -> Duration {
    let ajax = config.render.ajax_timeout_secs.clamp(0.0, 300.0).ceil() as u64;
    Duration::from_secs(config.response_timeout_secs.max(5).saturating_add(ajax))
}

fn wait(tab: &mut Page, how: RenderWait, timeout_secs: f32) {
    let limit = Duration::from_secs_f32(timeout_secs.clamp(0.0, 300.0));
    match how {
        RenderWait::PageLoad => {}
        RenderWait::FixedTimeout => tab.idle(limit),
        RenderWait::NetworkIdle => {
            // Idle: no new resource requests for half a second.
            let start = Instant::now();
            let mut last = (usize::MAX, Instant::now());
            while start.elapsed() < limit && !tab.cancelled() && !tab.sent_on() {
                let n = tab.evaluate("performance.getEntriesByType('resource').length").ok().and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                if n != last.0 {
                    last = (n, Instant::now());
                } else if last.1.elapsed() >= Duration::from_millis(500) {
                    break;
                }
                tab.idle(Duration::from_millis(100));
            }
        }
    }
}

fn parse_probe(json: &str) -> Probe {
    let v: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
    let n = |k: &str| v.get(k).and_then(serde_json::Value::as_u64).unwrap_or(0) as u32;
    let places =
        |k: &str| v.field(k).as_array().into_iter().flatten().filter_map(|p| p.as_str().map(str::to_string)).take(crawlcraft_core::a11y::MOST_PLACES).collect();
    let total = v.get("totalText").and_then(serde_json::Value::as_f64).unwrap_or(0.0);
    let small = v.get("smallText").and_then(serde_json::Value::as_f64).unwrap_or(0.0);
    Probe {
        small_targets: n("smallTargets"),
        small_text_share: if total > 0.0 { (small / total) as f32 } else { 0.0 },
        content_wider: v.get("wide").and_then(serde_json::Value::as_bool).unwrap_or(false),
        contrast_fails: n("contrast"),
        small_target_places: places("smallTargetPlaces"),
        contrast_places: places("contrastPlaces"),
    }
}

/// Measures the images of the laid-out page and returns JSON, at most 10,000 of them.
const IMAGES: &str = r#"(() => JSON.stringify([...document.querySelectorAll('img, picture > source')].slice(0, 10000).map(el => {
  const written = name => { const v = el.getAttribute(name) || ''; return /^\s*data:/i.test(v) ? '' : v; };
  const image = el.tagName === 'IMG' ? el : [...el.parentElement.querySelectorAll('img')].pop();
  const shown = image === el && el.naturalWidth > 0 && el.naturalHeight > 0 && el.currentSrc === el.src;
  return { src: image === el ? written('src') || written('data-src') : '', srcset: written('srcset'),
    display: image ? [image.clientWidth, image.clientHeight] : [0, 0],
    natural: shown ? [el.naturalWidth, el.naturalHeight] : null };
})))()"#;

/// Measures the laid-out page and returns JSON. Our own script; it reads only, changing nothing.
const PROBE: &str = r#"(() => {
  const out = { smallTargets: 0, smallText: 0, totalText: 0, contrast: 0, failed: 0,
    wide: document.documentElement.scrollWidth > window.innerWidth + 1 };
  // The same selectors as the rules read from the HTML give.
  const ids = new Map();
  for (const el of document.querySelectorAll('[id]')) ids.set(el.id, (ids.get(el.id) || 0) + 1);
  const place = (el) => {
    const steps = [];
    for (let e = el; e; e = e.parentElement) {
      if (/^[A-Za-z][\w-]*$/.test(e.id) && ids.get(e.id) === 1) { steps.push('#' + e.id); break; }
      const tag = e.tagName.toLowerCase();
      const same = e.parentElement ? [...e.parentElement.children].filter((s) => s.tagName === e.tagName) : [e];
      steps.push(same.length > 1 ? `${tag}:nth-of-type(${same.indexOf(e) + 1})` : tag);
    }
    return steps.reverse().join(' > ');
  };
  const small = [];
  const shown = (el) => { const s = getComputedStyle(el); return s.display !== 'none' && s.visibility !== 'hidden' && parseFloat(s.opacity) > 0; };
  for (const el of document.querySelectorAll('a[href],button,input:not([type=hidden]),select,textarea,[role=button],[role=link],[onclick]')) {
    const r = el.getBoundingClientRect();
    if (r.width === 0 || r.height === 0 || !shown(el)) continue;
    if (el.tagName === 'A' && getComputedStyle(el).display === 'inline' && el.parentElement && el.parentElement.innerText.trim().length > el.innerText.trim().length) continue;
    if (r.width < 24 || r.height < 24) small.push(el);
  }
  const rgba = (c) => { const m = c.match(/rgba?\(([^)]+)\)/); if (!m) return null; const p = m[1].split(/[ ,\/]+/).filter(Boolean).map(Number); return [p[0], p[1], p[2], p.length > 3 ? p[3] : 1]; };
  const lum = (c) => { const f = (v) => { v /= 255; return v <= 0.03928 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4); }; return 0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2]); };
  const background = (el) => {
    for (let e = el; e; e = e.parentElement) {
      const s = getComputedStyle(e);
      if (s.backgroundImage && s.backgroundImage !== 'none') return null;
      const c = rgba(s.backgroundColor);
      if (c && c[3] > 0) return c[3] >= 1 ? c : null;
    }
    return [255, 255, 255, 1];
  };
  const failing = new Set();
  const walker = document.createTreeWalker(document.body || document.documentElement, NodeFilter.SHOW_TEXT);
  let node;
  while ((node = walker.nextNode())) {
    const t = node.textContent.trim();
    const el = node.parentElement;
    if (!t || !el || ['SCRIPT', 'STYLE', 'NOSCRIPT'].includes(el.tagName) || !shown(el)) continue;
    const r = el.getBoundingClientRect();
    if (r.width === 0 || r.height === 0) continue;
    const s = getComputedStyle(el);
    const size = parseFloat(s.fontSize);
    out.totalText += t.length;
    if (size < 12) out.smallText += t.length;
    const fg = rgba(s.color), bg = background(el);
    if (fg && bg && fg[3] >= 1) {
      const a = lum(fg), b = lum(bg);
      const ratio = (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
      const large = size >= 24 || (size >= 18.66 && parseInt(s.fontWeight, 10) >= 700);
      if (ratio < (large ? 3 : 4.5)) failing.add(el);
    }
  }
  out.contrast = failing.size;
  out.smallTargets = small.length;
  out.contrastPlaces = [...failing].slice(0, 100).map(place);
  out.smallTargetPlaces = small.slice(0, 100).map(place);
  return JSON.stringify(out);
})()"#;

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(m: &str, p: Value) -> Value {
        json!({ "method": m, "params": p })
    }

    #[test]
    fn a_probe_report_turns_into_shares_and_counts() {
        let p = parse_probe(r#"{"smallTargets":3,"smallText":50,"totalText":200,"contrast":2,"wide":true}"#);
        assert!(p.small_targets > 0 && p.contrast_fails > 0 && p.content_wider);
        assert!(p.small_text_share > 0.0 && p.small_text_share < 1.0);
        assert_eq!(parse_probe("not json"), Probe::default());
    }

    /// The events of a request answered with `status`.
    fn load(id: &str, url: &str, status: u16, bytes: u32) -> Vec<Value> {
        vec![
            ev("Network.requestWillBeSent", json!({ "requestId": id, "request": { "url": url } })),
            ev("Network.responseReceived", json!({ "requestId": id, "response": { "url": url, "status": status, "statusText": "", "mimeType": "text/css" } })),
            ev("Network.dataReceived", json!({ "requestId": id, "dataLength": 2 * bytes })),
            ev("Network.loadingFinished", json!({ "requestId": id, "encodedDataLength": bytes })),
        ]
    }

    /// The events a tab keeps from these, and the bytes each request received.
    fn kept_events(events: &[Value]) -> (Vec<Value>, HashMap<String, u64>) {
        let (mut kept, mut received) = (Vec::new(), HashMap::new());
        for e in events {
            crate::cdp::keep_event(&mut kept, &mut received, e.clone());
        }
        (kept, received)
    }

    #[test]
    fn a_big_downloads_chunks_are_added_up_not_kept() {
        let chunks: Vec<Value> = (0..10_000).map(|_| ev("Network.dataReceived", json!({ "requestId": "1", "dataLength": 3 }))).collect();
        let (kept, received) = kept_events(&chunks);
        assert!(kept.is_empty());
        assert_eq!(received["1"], 30_000);
    }

    #[test]
    fn the_sizes_remembered_stay_within_their_cap() {
        let events: Vec<Value> = (0..10_000).flat_map(|i| load(&i.to_string(), &format!("https://a.com/{i}.js"), 200, 10)).collect();
        let (kept, received) = kept_events(&events);
        let mut sizes = HashMap::new();
        resources(&kept, &received, &HashSet::new(), &mut sizes);
        assert!(sizes.len() <= MAX_SIZES);
    }

    #[test]
    fn a_file_from_the_browsers_cache_counts_in_every_page_that_uses_it() {
        let css = "https://a.com/s.css";
        let first = [load("1", "https://a.com/", 200, 100), load("2", css, 200, 900)].concat();
        let second = [load("3", "https://a.com/b", 200, 50), load("4", css, 200, 0), load("5", "data:image/png;base64,AA", 200, 70)].concat();
        let mut sizes = HashMap::new();
        let mut weigh = |events: &[Value]| {
            let (kept, got) = kept_events(events);
            resources(&kept, &got, &HashSet::new(), &mut sizes).2
        };
        assert_eq!((weigh(&first), weigh(&second)), (1000, 950));
    }

    #[test]
    fn a_pages_files_are_listed_with_what_came_of_them() {
        let failed = |id: &str, url: &str, more: Value| {
            let mut p = json!({ "requestId": id, "errorText": "net::ERR_NAME_NOT_RESOLVED" });
            p.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            vec![ev("Network.requestWillBeSent", json!({ "requestId": id, "request": { "url": url } })), ev("Network.loadingFailed", p)]
        };
        let moved = |id: &str, from: &str, to: &str| {
            vec![
                ev("Network.requestWillBeSent", json!({ "requestId": id, "request": { "url": from } })),
                ev("Network.requestWillBeSent", json!({ "requestId": id, "request": { "url": to }, "redirectResponse": { "status": 301 } })),
            ]
        };
        let events = [
            moved("1", "https://a.com", "https://a.com/"),
            load("1", "https://a.com/", 200, 100)[1..].to_vec(),
            load("2", "https://a.com/s.css", 200, 900),
            load("3", "https://a.com/gone.png", 404, 10),
            load("4", "https://a.com/s.css", 200, 0),
            moved("5", "https://a.com/old.js", "https://a.com/new.js"),
            failed("6", "https://nowhere.test/x.js", json!({})),
            failed("7", "https://a.com/private/y.js", json!({ "blockedReason": "inspector" })),
            failed("8", "https://a.com/movie.mp4", json!({ "blockedReason": "inspector" })),
            failed("9", "https://a.com/stopped", json!({ "canceled": true })),
        ]
        .concat();
        let refused = HashSet::from(["https://a.com/private/y.js".to_string()]);
        let (kept, got) = kept_events(&events);
        let (found, ..) = resources(&kept, &got, &refused, &mut HashMap::new());
        let short: Vec<_> = found.iter().map(|r| (r.url.rsplit('/').next().unwrap(), r.status_code, r.status.as_str(), r.blocked())).collect();
        assert_eq!(
            short,
            [
                ("s.css", 200, "OK", false),
                ("gone.png", 404, "Not Found", true),
                ("old.js", 301, "Moved Permanently", false),
                ("x.js", 0, "net::ERR_NAME_NOT_RESOLVED", true),
                ("y.js", 0, "Blocked by robots.txt", true),
            ]
        );
        assert_eq!((found[0].size, found[0].transferred, found[0].content_type.as_str()), (1800, 900, "text/css"));
    }

    #[test]
    fn a_huge_ajax_wait_from_a_profile_is_held_to_five_minutes() {
        let c = CrawlConfig::from_json(r#"{"render": {"ajax_timeout_secs": 1e30}}"#).expect("reads");
        assert_eq!(render_timeout(&c), Duration::from_secs(20 + 300));
        let c = CrawlConfig { response_timeout_secs: u64::MAX, ..c };
        assert_eq!(render_timeout(&c), Duration::from_secs(u64::MAX));
    }
}
