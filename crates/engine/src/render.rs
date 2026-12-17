//! JavaScript rendering: pages are opened in an installed Chrome (or Chromium) running without a
//! window, and the HTML is read after their scripts ran.
//!
//! A small script we wrote ([`PROBE`]) measures what only a laid-out page can tell: tap target
//! sizes, font sizes, sideways scrolling and text contrast.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crawlcraft_core::{ConsoleEntry, CrawlConfig, RenderWait};
use headless_chrome::protocol::cdp::types::Event;
use headless_chrome::protocol::cdp::{Audits, Emulation, Log, Page, Runtime};
use headless_chrome::{Browser, LaunchOptions};

/// What the browser gave back for one page.
#[derive(Debug, Default)]
pub struct Rendered {
    pub html: String,
    pub console: Vec<ConsoleEntry>,
    pub probe: Probe,
    pub screenshot: Option<Vec<u8>>,
}

/// Measurements of the laid-out page.
#[derive(Debug, Default, PartialEq)]
pub struct Probe {
    pub small_targets: u32,
    pub small_text_share: f32,
    pub content_wider: bool,
    pub contrast_fails: u32,
    pub failed_resources: u32,
}

/// A browser shared by the crawl's workers; each page gets its own tab.
pub struct Renderer {
    browser: Browser,
}

impl std::fmt::Debug for Renderer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Renderer")
    }
}

impl Renderer {
    /// Starts the browser, or says why it can't.
    pub fn launch(config: &CrawlConfig) -> Result<Renderer, String> {
        let path = headless_chrome::browser::default_executable()
            .map_err(|_| "JavaScript rendering needs Google Chrome or Chromium, and neither was found on this computer.".to_string())?;
        let options = LaunchOptions {
            headless: true,
            path: Some(path),
            window_size: Some(config.render.window()),
            idle_browser_timeout: Duration::from_secs(600),
            ..LaunchOptions::default()
        };
        let browser = Browser::new(options).map_err(|e| format!("Chrome couldn't be started: {e}"))?;
        Ok(Renderer { browser })
    }

    /// Opens `url`, waits as configured, and reads the rendered page.
    pub fn render(&self, url: &str, config: &CrawlConfig) -> Result<Rendered, String> {
        let err = |e: anyhow_like::E| e.0;
        let tab = self.browser.new_tab().map_err(|e| format!("Chrome couldn't open a tab: {e}"))?;
        let console: Arc<Mutex<Vec<ConsoleEntry>>> = Arc::new(Mutex::new(Vec::new()));
        let result = (|| {
            let r = &config.render;
            tab.set_default_timeout(Duration::from_secs(config.response_timeout_secs.max(5) + r.ajax_timeout_secs.ceil() as u64));
            tab.set_user_agent(&config.user_agent, None, None).map_err(anyhow_like::wrap)?;
            let headers: std::collections::HashMap<&str, &str> =
                config.http_headers.iter().filter(|(k, _)| !k.trim().is_empty()).map(|(k, v)| (k.trim(), v.as_str())).collect();
            if !headers.is_empty() {
                tab.set_extra_http_headers(headers).map_err(anyhow_like::wrap)?;
            }
            let (width, height) = r.window();
            metrics(&tab, r, width, height)?;
            if r.touch {
                tab.call_method(Emulation::SetTouchEmulationEnabled { enabled: true, max_touch_points: Some(5) }).map_err(anyhow_like::wrap)?;
            }
            if r.console_log {
                tab.enable_runtime().map_err(anyhow_like::wrap)?;
                tab.enable_log().map_err(anyhow_like::wrap)?;
                let _ = tab.call_method(Audits::Enable(None));
                let sink = console.clone();
                tab.add_event_listener(Arc::new(move |e: &Event| {
                    if let Some(entry) = console_entry(e)
                        && let Ok(mut v) = sink.lock()
                    {
                        v.push(entry);
                    }
                }))
                .map_err(anyhow_like::wrap)?;
            }
            tab.navigate_to(url).map_err(anyhow_like::wrap)?;
            tab.wait_until_navigated().map_err(anyhow_like::wrap)?;
            wait(&tab, r.wait, r.ajax_timeout_secs);
            let html = string(&tab, "document.documentElement ? document.documentElement.outerHTML : ''")?;
            let probe = string(&tab, PROBE).map(|j| parse_probe(&j)).unwrap_or_default();
            if r.screenshots && r.resize_to_content {
                // Grow the window to the page's height, give the page time to lay out again, then shoot.
                let full = tab
                    .evaluate("Math.max(document.documentElement.scrollHeight, document.body ? document.body.scrollHeight : 0)", false)
                    .ok()
                    .and_then(|v| v.value)
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0) as u32;
                if full > height {
                    metrics(&tab, r, width, full.min(16_000))?;
                    std::thread::sleep(Duration::from_secs(u64::from(r.resize_secs.clamp(1, 300))));
                }
            }
            let screenshot = if r.screenshots { tab.capture_screenshot(Page::CaptureScreenshotFormatOption::Png, None, None, true).ok() } else { None };
            Ok::<_, anyhow_like::E>(Rendered { html, console: Vec::new(), probe, screenshot })
        })();
        let _ = tab.close(false);
        let mut out = result.map_err(err)?;
        out.console = console.lock().map(|v| v.clone()).unwrap_or_default();
        Ok(out)
    }
}

/// Sets the emulated window: size, scaling factor and whether it's a mobile device.
fn metrics(tab: &headless_chrome::Tab, r: &crawlcraft_core::RenderConfig, width: u32, height: u32) -> Result<(), anyhow_like::E> {
    tab.call_method(Emulation::SetDeviceMetricsOverride {
        width,
        height,
        device_scale_factor: f64::from(r.scale.clamp(0.1, 10.0)),
        mobile: r.mobile,
        scale: None,
        screen_width: None,
        screen_height: None,
        position_x: None,
        position_y: None,
        dont_set_visible_size: None,
        screen_orientation: None,
        viewport: None,
        display_feature: None,
        device_posture: None,
    })
    .map(|_| ())
    .map_err(anyhow_like::wrap)
}

/// Error plumbing: the browser library's errors become our message strings.
mod anyhow_like {
    pub struct E(pub String);
    pub fn wrap(e: impl std::fmt::Display) -> E {
        E(format!("JavaScript rendering failed: {e}"))
    }
}

fn string(tab: &headless_chrome::Tab, js: &str) -> Result<String, anyhow_like::E> {
    let v = tab.evaluate(js, false).map_err(anyhow_like::wrap)?;
    Ok(v.value.and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default())
}

fn wait(tab: &headless_chrome::Tab, how: RenderWait, timeout_secs: f32) {
    let limit = Duration::from_secs_f32(timeout_secs.clamp(0.0, 300.0));
    match how {
        RenderWait::PageLoad => {}
        RenderWait::FixedTimeout => std::thread::sleep(limit),
        RenderWait::NetworkIdle => {
            // Idle: no new resource requests for half a second.
            let start = Instant::now();
            let mut last = (usize::MAX, Instant::now());
            while start.elapsed() < limit {
                let n = tab.evaluate("performance.getEntriesByType('resource').length", false).ok().and_then(|v| v.value).and_then(|v| v.as_u64()).unwrap_or(0)
                    as usize;
                if n != last.0 {
                    last = (n, Instant::now());
                } else if last.1.elapsed() >= Duration::from_millis(500) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }
}

fn console_entry(e: &Event) -> Option<ConsoleEntry> {
    match e {
        Event::RuntimeConsoleAPICalled(c) => {
            use Runtime::ConsoleAPICalledEventTypeOption as T;
            let level = match c.params.Type {
                T::Error | T::Assert => "error",
                T::Warning => "warning",
                T::Debug => "debug",
                _ => "info",
            };
            let text = c
                .params
                .args
                .iter()
                .map(|a| {
                    a.value
                        .as_ref()
                        .map(|v| v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string()))
                        .or_else(|| a.description.clone())
                        .unwrap_or_default()
                })
                .collect::<Vec<_>>()
                .join(" ");
            Some(ConsoleEntry { level: level.into(), text })
        }
        Event::RuntimeExceptionThrown(x) => {
            let d = &x.params.exception_details;
            let text = d.exception.as_ref().and_then(|o| o.description.clone()).unwrap_or_else(|| d.text.clone());
            Some(ConsoleEntry { level: "error".into(), text })
        }
        Event::LogEntryAdded(l) => {
            let level = match l.params.entry.level {
                Log::LogEntryLevel::Error => "error",
                Log::LogEntryLevel::Warning => "warning",
                Log::LogEntryLevel::Info => "info",
                Log::LogEntryLevel::Verbose => "debug",
            };
            Some(ConsoleEntry { level: level.into(), text: l.params.entry.text.clone() })
        }
        Event::AuditsIssueAdded(i) => Some(ConsoleEntry { level: "issue".into(), text: format!("{:?}", i.params.issue.code) }),
        _ => None,
    }
}

fn parse_probe(json: &str) -> Probe {
    let v: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
    let n = |k: &str| v.get(k).and_then(serde_json::Value::as_u64).unwrap_or(0) as u32;
    let total = v.get("totalText").and_then(serde_json::Value::as_f64).unwrap_or(0.0);
    let small = v.get("smallText").and_then(serde_json::Value::as_f64).unwrap_or(0.0);
    Probe {
        small_targets: n("smallTargets"),
        small_text_share: if total > 0.0 { (small / total) as f32 } else { 0.0 },
        content_wider: v.get("wide").and_then(serde_json::Value::as_bool).unwrap_or(false),
        contrast_fails: n("contrast"),
        failed_resources: n("failed"),
    }
}

/// Measures the laid-out page and returns JSON. Our own script; it reads only, changing nothing.
const PROBE: &str = r#"(() => {
  const out = { smallTargets: 0, smallText: 0, totalText: 0, contrast: 0, failed: 0,
    wide: document.documentElement.scrollWidth > window.innerWidth + 1 };
  const shown = (el) => { const s = getComputedStyle(el); return s.display !== 'none' && s.visibility !== 'hidden' && parseFloat(s.opacity) > 0; };
  for (const el of document.querySelectorAll('a[href],button,input:not([type=hidden]),select,textarea,[role=button],[role=link],[onclick]')) {
    const r = el.getBoundingClientRect();
    if (r.width === 0 || r.height === 0 || !shown(el)) continue;
    if (el.tagName === 'A' && getComputedStyle(el).display === 'inline' && el.parentElement && el.parentElement.innerText.trim().length > el.innerText.trim().length) continue;
    if (r.width < 24 || r.height < 24) out.smallTargets++;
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
  out.failed = performance.getEntriesByType('resource').filter((e) => typeof e.responseStatus === 'number' && (e.responseStatus >= 400)).length;
  return JSON.stringify(out);
})()"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_probe_report_turns_into_shares_and_counts() {
        let p = parse_probe(r#"{"smallTargets":3,"smallText":50,"totalText":200,"contrast":2,"failed":1,"wide":true}"#);
        assert!(p.small_targets > 0 && p.contrast_fails > 0 && p.failed_resources > 0 && p.content_wider);
        assert!(p.small_text_share > 0.0 && p.small_text_share < 1.0);
        assert_eq!(parse_probe("not json"), Probe::default());
    }
}
