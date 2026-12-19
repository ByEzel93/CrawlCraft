//! A small client for the browser's remote debugging protocol: it starts an installed Chrome or
//! Chromium without a window and drives one page per WebSocket connection. Our own code, with only
//! the commands and events the renderer uses.
//!
//! Each page has a connection of its own, so the crawl's workers never share one: a command is
//! sent, and messages are read until its answer comes; events read on the way are kept for later.

use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crawlcraft_core::ProxySettings;
use serde_json::{Value, json};
use tungstenite::protocol::WebSocketConfig;
use tungstenite::{Message, WebSocket};

/// How long the browser has to start and say which port it listens on.
const START_TIMEOUT: Duration = Duration::from_secs(20);
/// The largest message read: a full-page screenshot arrives as one base64 text.
const MAX_MESSAGE: usize = 256 << 20;

/// Where Chrome or Chromium is usually installed, newest-first by how common it is.
pub fn find_browser() -> Option<PathBuf> {
    for var in ["CRAWLCRAFT_CHROME", "CHROME"] {
        if let Some(p) = std::env::var_os(var).map(PathBuf::from)
            && p.is_file()
        {
            return Some(p);
        }
    }
    candidates().into_iter().find(|p| p.is_file())
}

#[cfg(target_os = "macos")]
fn candidates() -> Vec<PathBuf> {
    let apps = [
        "Google Chrome.app/Contents/MacOS/Google Chrome",
        "Chromium.app/Contents/MacOS/Chromium",
        "Google Chrome Canary.app/Contents/MacOS/Google Chrome Canary",
    ];
    let mut roots = vec![PathBuf::from("/Applications")];
    if let Some(home) = std::env::var_os("HOME") {
        roots.push(PathBuf::from(home).join("Applications"));
    }
    roots.iter().flat_map(|r| apps.iter().map(move |a| r.join(a))).collect()
}

#[cfg(windows)]
fn candidates() -> Vec<PathBuf> {
    let exes = ["Google\\Chrome\\Application\\chrome.exe", "Chromium\\Application\\chrome.exe"];
    ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"]
        .iter()
        .filter_map(|v| std::env::var_os(v).map(PathBuf::from))
        .flat_map(|root| exes.iter().map(move |e| root.join(e)))
        .collect()
}

#[cfg(not(any(target_os = "macos", windows)))]
fn candidates() -> Vec<PathBuf> {
    let names = ["google-chrome", "google-chrome-stable", "chromium", "chromium-browser"];
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path).flat_map(|dir| names.iter().map(move |n| dir.join(n))).collect()
}

/// The `--proxy-server` value for the Settings' proxy. Credentials are not passed: Chrome would ask
/// for them and nothing answers, so a page fails instead of going direct.
fn proxy_server(proxy: &ProxySettings) -> String {
    format!("{}:{}", proxy.host.trim(), proxy.port)
}

/// A running browser, ended (and its temporary profile removed) when dropped.
pub struct Browser {
    child: Mutex<Child>,
    port: u16,
    profile: PathBuf,
    http: ureq::Agent,
}

impl std::fmt::Debug for Browser {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Browser").field("port", &self.port).finish_non_exhaustive()
    }
}

impl Browser {
    /// Starts `exe` without a window, with a fresh profile, and waits until it listens.
    pub fn launch(exe: &Path, width: u32, height: u32, proxy: Option<&ProxySettings>) -> Result<Browser, String> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let profile = std::env::temp_dir().join(format!("crawlcraft-chrome-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        let _ = std::fs::remove_dir_all(&profile);
        std::fs::create_dir_all(&profile).map_err(|e| format!("Chrome couldn't be started: {e}"))?;
        let mut command = Command::new(exe);
        command
            .arg("--headless=new")
            .arg("--remote-debugging-port=0")
            .arg(format!("--user-data-dir={}", profile.display()))
            .arg(format!("--window-size={width},{height}"))
            .args([
                "--no-first-run",
                "--no-default-browser-check",
                "--disable-extensions",
                "--disable-sync",
                "--disable-background-networking",
                "--disable-component-update",
                // The profile is thrown away, so its cookies need no key from the Mac's keychain. Asking
                // for one stalls every page where the keychain can't be opened.
                "--use-mock-keychain",
                "--mute-audio",
                "--hide-scrollbars",
                "about:blank",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if let Some(p) = proxy {
            command.arg(format!("--proxy-server={}", proxy_server(p)));
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let child = command.spawn().map_err(|e| format!("Chrome couldn't be started: {e}"))?;
        let http: ureq::Agent = ureq::Agent::config_builder().proxy(None).timeout_global(Some(Duration::from_secs(10))).build().into();
        let mut browser = Browser { child: Mutex::new(child), port: 0, profile, http };
        browser.port = browser.wait_for_port()?;
        Ok(browser)
    }

    /// The browser writes the port it chose into `DevToolsActivePort` in its profile.
    fn wait_for_port(&self) -> Result<u16, String> {
        let file = self.profile.join("DevToolsActivePort");
        let start = Instant::now();
        while start.elapsed() < START_TIMEOUT {
            if let Some(port) = std::fs::read_to_string(&file).ok().and_then(|t| t.lines().next().and_then(|l| l.trim().parse().ok())) {
                return Ok(port);
            }
            if let Ok(mut c) = self.child.lock()
                && let Ok(Some(status)) = c.try_wait()
            {
                return Err(format!("Chrome couldn't be started: it stopped at once ({status})."));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        Err("Chrome couldn't be started: it didn't open its debugging port in time.".into())
    }

    /// Opens a blank tab and connects to it. Every command on it may take up to `timeout`.
    pub fn new_page(&self, timeout: Duration) -> Result<Page, String> {
        let url = format!("http://127.0.0.1:{}/json/new?about:blank", self.port);
        let text = self.http.put(&url).send_empty().and_then(|mut r| r.body_mut().read_to_string()).map_err(|e| format!("Chrome couldn't open a tab: {e}"))?;
        let target: Value = serde_json::from_str(&text).map_err(|e| format!("Chrome couldn't open a tab: {e}"))?;
        let id = target["id"].as_str().unwrap_or_default().to_string();
        let ws = target["webSocketDebuggerUrl"].as_str().unwrap_or_default().to_string();
        if id.is_empty() || !ws.starts_with(&format!("ws://127.0.0.1:{}/", self.port)) {
            return Err("Chrome couldn't open a tab: it gave no address for it.".into());
        }
        let close = format!("http://127.0.0.1:{}/json/close/{id}", self.port);
        let connect = || -> Result<WebSocket<TcpStream>, String> {
            let stream = TcpStream::connect(("127.0.0.1", self.port)).map_err(|e| e.to_string())?;
            stream.set_read_timeout(Some(timeout)).map_err(|e| e.to_string())?;
            stream.set_write_timeout(Some(timeout)).map_err(|e| e.to_string())?;
            let _ = stream.set_nodelay(true);
            let config = WebSocketConfig::default().max_message_size(Some(MAX_MESSAGE)).max_frame_size(Some(MAX_MESSAGE));
            tungstenite::client::client_with_config(ws.as_str(), stream, Some(config)).map(|(s, _)| s).map_err(|e| e.to_string())
        };
        match connect() {
            Ok(ws) => Ok(Page { ws, next: 0, events: Vec::new(), timeout, close: Some((self.http.clone(), close)) }),
            Err(e) => {
                let _ = self.http.get(&close).call();
                Err(format!("Chrome couldn't open a tab: {e}"))
            }
        }
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        if let Ok(mut c) = self.child.lock() {
            let _ = c.kill();
            let _ = c.wait();
        }
        let _ = std::fs::remove_dir_all(&self.profile);
    }
}

/// One tab, closed when dropped.
pub struct Page {
    ws: WebSocket<TcpStream>,
    next: u64,
    events: Vec<Value>,
    timeout: Duration,
    close: Option<(ureq::Agent, String)>,
}

impl Page {
    /// Sends `method` and waits for its answer; events that arrive meanwhile are kept.
    pub fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.next += 1;
        let id = self.next;
        let text = json!({ "id": id, "method": method, "params": params }).to_string();
        self.ws.send(Message::text(text)).map_err(|e| format!("{method}: {e}"))?;
        let deadline = Instant::now() + self.timeout;
        loop {
            let Some(msg) = self.read(deadline).map_err(|e| format!("{method}: {e}"))? else {
                return Err(format!("{method}: Chrome didn't answer in time"));
            };
            if msg["id"].as_u64() == Some(id) {
                if let Some(err) = msg.get("error") {
                    return Err(format!("{method}: {}", err["message"].as_str().unwrap_or("failed")));
                }
                return Ok(msg.get("result").cloned().unwrap_or(Value::Null));
            }
            if msg.get("method").is_some() {
                self.events.push(msg);
            }
        }
    }

    /// Waits up to `limit` for the event `method`; true when it came.
    pub fn wait_for(&mut self, method: &str, limit: Duration) -> Result<bool, String> {
        let is = |e: &Value| e["method"].as_str() == Some(method);
        if self.events.iter().any(is) {
            return Ok(true);
        }
        let deadline = Instant::now() + limit;
        while let Some(msg) = self.read(deadline)? {
            let found = is(&msg);
            if msg.get("method").is_some() {
                self.events.push(msg);
            }
            if found {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Stops the page from loading resources of these types.
    pub fn block(&mut self, types: &[&str]) -> Result<(), String> {
        let patterns: Vec<Value> = types.iter().map(|t| json!({ "urlPattern": "*", "resourceType": t })).collect();
        self.call("Fetch.enable", json!({ "patterns": patterns })).map(|_| ())
    }

    /// Forgets the events of kind `method` read so far.
    pub fn forget(&mut self, method: &str) {
        self.events.retain(|e| e["method"].as_str() != Some(method));
    }

    /// The events read so far and not forgotten or taken.
    pub fn events(&self) -> &[Value] {
        &self.events
    }

    /// The events read so far, after reading what arrives within `grace`.
    pub fn take_events(&mut self, grace: Duration) -> Vec<Value> {
        let deadline = Instant::now() + grace;
        while let Ok(Some(msg)) = self.read(deadline) {
            if msg.get("method").is_some() {
                self.events.push(msg);
            }
        }
        std::mem::take(&mut self.events)
    }

    /// Runs `expression` in the page and returns its value.
    pub fn evaluate(&mut self, expression: &str) -> Result<Value, String> {
        let r = self.call("Runtime.evaluate", json!({ "expression": expression, "returnByValue": true }))?;
        if let Some(d) = r.get("exceptionDetails") {
            let text = d["exception"]["description"].as_str().or_else(|| d["text"].as_str()).unwrap_or("script error");
            return Err(format!("Runtime.evaluate: {text}"));
        }
        Ok(r["result"]["value"].clone())
    }

    /// The next JSON message, or `None` once `deadline` passed.
    fn read(&mut self, deadline: Instant) -> Result<Option<Value>, String> {
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(None);
            }
            self.ws.get_mut().set_read_timeout(Some(left.max(Duration::from_millis(1)))).map_err(|e| e.to_string())?;
            match self.ws.read() {
                Ok(Message::Text(t)) => {
                    let Ok(v) = serde_json::from_str::<Value>(t.as_str()) else { continue };
                    if v["method"].as_str() != Some("Fetch.requestPaused") {
                        return Ok(Some(v));
                    }
                    // Only what [`Self::block`] named is ever paused.
                    self.next += 1;
                    let params = json!({ "requestId": v["params"]["requestId"], "errorReason": "BlockedByClient" });
                    let text = json!({ "id": self.next, "method": "Fetch.failRequest", "params": params }).to_string();
                    self.ws.send(Message::text(text)).map_err(|e| e.to_string())?;
                }
                Ok(Message::Close(_)) => return Err("Chrome closed the tab".into()),
                Ok(_) => {}
                Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => return Ok(None),
                Err(e) => return Err(e.to_string()),
            }
        }
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        let _ = self.ws.close(None);
        if let Some((http, url)) = self.close.take() {
            let _ = http.get(&url).call();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_proxy_is_given_to_the_browser_as_its_host_and_port() {
        let p = ProxySettings { host: " proxy.corp ".into(), port: 3128, credentials: None };
        assert_eq!(proxy_server(&p), "proxy.corp:3128");
        let with_login = ProxySettings { credentials: Some(("user".into(), "secret".into())), ..p };
        assert_eq!(proxy_server(&with_login), proxy_server(&p));
    }
}
