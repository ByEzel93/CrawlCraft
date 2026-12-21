//! A small client for the browser's remote debugging protocol: it starts an installed Chrome or
//! Chromium without a window and drives one page per WebSocket connection. Our own code, with only
//! the commands and events the renderer uses.
//!
//! Each page has a connection of its own, so the crawl's workers never share one: a command is
//! sent, and messages are read until its answer comes; events read on the way are kept for later.

use std::collections::{HashMap, HashSet};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crawlcraft_core::ProxySettings;
use crawlcraft_core::config::Credential;
use crawlcraft_core::json::Field;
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

/// What sends the browser's requests through the proxy, those for this computer too, as our own go.
fn through(proxy: Option<&ProxySettings>) -> Vec<String> {
    let args = |p: &ProxySettings| vec![format!("--proxy-server={}:{}", p.host.trim(), p.port), "--proxy-bypass-list=<-loopback>".to_string()];
    proxy.map(args).unwrap_or_default()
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
    /// Starts `exe` without a window, with a fresh profile.
    pub fn launch(exe: &Path, width: u32, height: u32, proxy: Option<&ProxySettings>) -> Result<Browser, String> {
        let size = format!("--window-size={width},{height}");
        Self::start(exe, &["--headless=new", "--disable-background-networking", "--mute-audio", "--hide-scrollbars", &size], proxy)
    }

    /// Opens a window of `exe` for the person to use, with a fresh profile.
    pub fn open_window(exe: &Path, user_agent: &str, proxy: Option<&ProxySettings>) -> Result<Browser, String> {
        Self::start(exe, &["--window-size=1100,800", &format!("--user-agent={user_agent}")], proxy)
    }

    /// Starts `exe` and waits until it listens.
    fn start(exe: &Path, how: &[&str], proxy: Option<&ProxySettings>) -> Result<Browser, String> {
        // The debugging port is read from it, so nobody else may write there.
        let profile = crate::private_temp::folder("chrome").map_err(|e| format!("Chrome couldn't be started: {e}"))?;
        let mut command = Command::new(exe);
        command
            .args(how)
            .args(through(proxy))
            .arg("--remote-debugging-port=0")
            .arg(format!("--user-data-dir={}", profile.display()))
            .args([
                "--no-first-run",
                "--no-default-browser-check",
                "--disable-extensions",
                "--disable-sync",
                "--disable-component-update",
                // The profile is thrown away, so its cookies need no key from the Mac's keychain. Asking
                // for one stalls every page where the keychain can't be opened.
                "--use-mock-keychain",
                "about:blank",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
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
    pub fn new_page<'g>(&self, timeout: Duration) -> Result<Page<'g>, String> {
        let url = format!("http://127.0.0.1:{}/json/new?about:blank", self.port);
        let text = self.http.put(&url).send_empty().and_then(|mut r| r.body_mut().read_to_string()).map_err(|e| format!("Chrome couldn't open a tab: {e}"))?;
        let target: Value = serde_json::from_str(&text).map_err(|e| format!("Chrome couldn't open a tab: {e}"))?;
        let close = target.field("id").as_str().map(|id| format!("http://127.0.0.1:{}/json/close/{id}", self.port));
        self.connect(&target, close, timeout)
    }

    /// Connects to the tab used last, which stays open.
    pub fn current_page<'g>(&self, timeout: Duration) -> Result<Page<'g>, String> {
        let url = format!("http://127.0.0.1:{}/json/list", self.port);
        let text = self.http.get(&url).call().and_then(|mut r| r.body_mut().read_to_string()).map_err(|e| format!("Chrome doesn't answer: {e}"))?;
        let targets: Vec<Value> = serde_json::from_str(&text).map_err(|e| format!("Chrome doesn't answer: {e}"))?;
        let page = targets.iter().find(|t| t["type"] == "page").ok_or("The browser has no page open.")?;
        self.connect(page, None, timeout)
    }

    /// Whether the browser is still open.
    pub fn running(&self) -> bool {
        self.child.lock().is_ok_and(|mut c| matches!(c.try_wait(), Ok(None)))
    }

    /// Connects to a tab the browser named; `close` is the address that closes it afterwards.
    fn connect<'g>(&self, target: &Value, close: Option<String>, timeout: Duration) -> Result<Page<'g>, String> {
        let ws = target["webSocketDebuggerUrl"].as_str().unwrap_or_default().to_string();
        if !ws.starts_with(&format!("ws://127.0.0.1:{}/", self.port)) {
            return Err("Chrome couldn't open a tab: it gave no address for it.".into());
        }
        let connect = || -> Result<WebSocket<TcpStream>, String> {
            let stream = TcpStream::connect(("127.0.0.1", self.port)).map_err(|e| e.to_string())?;
            stream.set_read_timeout(Some(timeout)).map_err(|e| e.to_string())?;
            stream.set_write_timeout(Some(timeout)).map_err(|e| e.to_string())?;
            let _ = stream.set_nodelay(true);
            let config = WebSocketConfig::default().max_message_size(Some(MAX_MESSAGE)).max_frame_size(Some(MAX_MESSAGE));
            tungstenite::client::client_with_config(ws.as_str(), stream, Some(config)).map(|(s, _)| s).map_err(|e| e.to_string())
        };
        match connect() {
            Ok(ws) => Ok(Page {
                ws,
                next: 0,
                events: Vec::new(),
                received: HashMap::new(),
                timeout,
                close: close.map(|c| (self.http.clone(), c)),
                blocked: Vec::new(),
                gate: None,
                refused: HashSet::new(),
                stay: None,
                credentials: Vec::new(),
                proxy_login: None,
                answered: HashSet::new(),
                cancel: None,
            }),
            Err(e) => {
                if let Some(c) = close {
                    let _ = self.http.get(&c).call();
                }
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

/// The site's icon. The browser asks for it by itself, once for a whole site, so it's no file of the
/// page that happened to be first.
const FAVICON: &str = "/favicon.ico";

/// How often a wait checks whether the crawl was stopped; a stop is noticed within this.
const WAIT_SLICE: Duration = Duration::from_millis(250);

/// Keeps an event the page sent. The bytes of a file's chunks are only added up, per request, since a
/// large download sends thousands of them. Messages that aren't events are dropped.
pub(crate) fn keep_event(events: &mut Vec<Value>, received: &mut HashMap<String, u64>, msg: Value) {
    if msg.get("method").is_none() {
        return;
    }
    if msg.field("method") == "Network.dataReceived" {
        if let Some(id) = msg.field("params").field("requestId").as_str() {
            *received.entry(id.to_string()).or_default() += msg.field("params").field("dataLength").as_u64().unwrap_or(0);
        }
    } else {
        events.push(msg);
    }
}

/// Whether an address may be loaded while a page is rendered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pass {
    Yes,
    /// The configuration leaves it out.
    Excluded,
    /// robots.txt forbids it.
    Disallowed,
}

pub type Gate<'g> = &'g dyn Fn(&str) -> Pass;

/// Keeps a tab at the page it was opened for.
#[derive(Debug, Default)]
pub struct Stay {
    /// The frame and address of the page itself.
    own: Option<(Value, String)>,
    /// Where the page wanted to go first.
    pub sent_to: Option<String>,
}

impl Stay {
    /// Whether this request would replace the page with another one. A server's own redirect, and a
    /// page that loads itself again, may go on.
    fn refuses(&mut self, request: &Value) -> bool {
        let asked = request.field("request");
        let Some(url) = asked.field("url").as_str().filter(|u| u.starts_with("http")) else { return false };
        if request.field("resourceType") != "Document" || asked.field("method") != "GET" {
            return false;
        }
        let frame = request.field("frameId");
        match &mut self.own {
            None => self.own = Some((frame.clone(), url.to_string())),
            Some((own, _)) if own != frame => {}
            Some((_, own)) if request.field("redirectedRequestId").is_string() => *own = url.to_string(),
            Some((_, own)) if own != url => {
                self.sent_to.get_or_insert_with(|| url.to_string());
                return true;
            }
            Some(_) => {}
        }
        false
    }
}

/// One tab, closed when dropped.
pub struct Page<'g> {
    ws: WebSocket<TcpStream>,
    next: u64,
    events: Vec<Value>,
    /// The bytes each request received, summed; their chunks aren't kept one by one.
    received: HashMap<String, u64>,
    timeout: Duration,
    close: Option<(ureq::Agent, String)>,
    /// The resource types that aren't loaded.
    blocked: Vec<String>,
    gate: Option<Gate<'g>>,
    /// The addresses robots.txt didn't let it load.
    pub refused: HashSet<String>,
    /// Set while the page may not lead the tab to another one.
    pub stay: Option<Stay>,
    /// What sites that ask for a password get, and the requests that got it already.
    credentials: Vec<Credential>,
    /// The user name and password of the proxy.
    proxy_login: Option<(String, String)>,
    answered: HashSet<String>,
    /// Set when the crawl is stopped; the waits end then.
    cancel: Option<Arc<AtomicBool>>,
}

impl<'g> Page<'g> {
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
            if msg.field("id").as_u64() == Some(id) {
                if let Some(err) = msg.get("error") {
                    return Err(format!("{method}: {}", err["message"].as_str().unwrap_or("failed")));
                }
                return Ok(msg.get("result").cloned().unwrap_or(Value::Null));
            }
            keep_event(&mut self.events, &mut self.received, msg);
        }
    }

    /// Waits up to `limit` for the event `method`; true when it came. Ends early once the crawl is stopped.
    pub fn wait_for(&mut self, method: &str, limit: Duration) -> Result<bool, String> {
        let is = |e: &Value| e["method"].as_str() == Some(method);
        if self.events.iter().any(is) {
            return Ok(true);
        }
        let deadline = Instant::now() + limit;
        while !self.over() && Instant::now() < deadline {
            let Some(msg) = self.read(deadline.min(Instant::now() + WAIT_SLICE))? else { continue };
            let found = is(&msg);
            keep_event(&mut self.events, &mut self.received, msg);
            if found {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Stops the page from loading resources of these types and those `gate` refuses, and answers
    /// sites and the proxy when they ask for a password.
    pub fn intercept(&mut self, blocked: &[&str], gate: Option<Gate<'g>>, credentials: &[Credential], proxy: Option<&ProxySettings>) -> Result<(), String> {
        self.proxy_login = proxy.and_then(|p| p.credentials.clone());
        let asked = !credentials.is_empty() || self.proxy_login.is_some();
        self.gate = gate;
        self.blocked = blocked.iter().map(ToString::to_string).collect();
        self.credentials = credentials.to_vec();
        // Only a request that was paused says when it needs a password.
        let patterns: Vec<Value> = if asked || gate.is_some() {
            vec![json!({ "urlPattern": "*" })]
        } else {
            let kinds = blocked.iter().map(|t| json!({ "urlPattern": "*", "resourceType": t }));
            let pages = self.stay.is_some().then(|| json!({ "urlPattern": "*", "resourceType": "Document" }));
            kinds.chain([json!({ "urlPattern": format!("*{FAVICON}") })]).chain(pages).collect()
        };
        self.call("Fetch.enable", json!({ "patterns": patterns, "handleAuthRequests": asked })).map(|_| ())
    }

    /// The command that lets an intercepted request go on, or not; `None` for any other event.
    fn decide(&mut self, event: &Value) -> Option<(&'static str, Value)> {
        let p = &event["params"];
        let id = &p["requestId"];
        match event["method"].as_str()? {
            "Fetch.requestPaused" if self.stay.as_mut().is_some_and(|s| s.refuses(p)) => {
                Some(("Fetch.failRequest", json!({ "requestId": id, "errorReason": "Aborted" })))
            }
            "Fetch.requestPaused"
                if self.blocked.iter().any(|b| p.field("resourceType") == b.as_str())
                    || p.field("request").field("url").as_str().is_some_and(|u| u.ends_with(FAVICON)) =>
            {
                Some(("Fetch.failRequest", json!({ "requestId": id, "errorReason": "BlockedByClient" })))
            }
            "Fetch.requestPaused"
                if let Some(url) = p.field("request").field("url").as_str().filter(|u| u.starts_with("http"))
                    && let Some(refusal) = self.gate.map(|pass| pass(url)).filter(|p| *p != Pass::Yes) =>
            {
                if refusal == Pass::Disallowed {
                    self.refused.insert(url.to_string());
                }
                Some(("Fetch.failRequest", json!({ "requestId": id, "errorReason": "BlockedByClient" })))
            }
            "Fetch.requestPaused" => Some(("Fetch.continueRequest", json!({ "requestId": id }))),
            "Fetch.authRequired" => {
                let by_proxy = p.field("authChallenge").field("source") == "Proxy";
                let known = if by_proxy {
                    self.proxy_login.clone()
                } else {
                    let url = p.field("request").field("url").as_str().unwrap_or_default();
                    crate::auth::credential_for(&self.credentials, url).map(|c| (c.username.clone(), c.password.clone()))
                };
                // Asked for the same request again, it was the wrong one.
                let answer = match known {
                    Some((user, password)) if self.answered.insert(format!("{id} {by_proxy}")) => {
                        json!({ "response": "ProvideCredentials", "username": user, "password": password })
                    }
                    _ => json!({ "response": "CancelAuth" }),
                };
                Some(("Fetch.continueWithAuth", json!({ "requestId": id, "authChallengeResponse": answer })))
            }
            _ => None,
        }
    }

    /// Waits for `time` while the page goes on; what it asks meanwhile is answered. Ends early once the crawl is stopped.
    pub fn idle(&mut self, time: Duration) {
        let deadline = Instant::now() + time;
        while !self.over() && Instant::now() < deadline {
            let until = deadline.min(Instant::now() + WAIT_SLICE);
            match self.read(until) {
                Ok(Some(msg)) => keep_event(&mut self.events, &mut self.received, msg),
                _ => std::thread::sleep(until.saturating_duration_since(Instant::now())),
            }
        }
    }

    /// Makes the waits end early once `cancel` is set.
    pub fn stop_on(&mut self, cancel: Arc<AtomicBool>) {
        self.cancel = Some(cancel);
    }

    /// Whether the crawl was stopped, which ends the waits.
    pub fn cancelled(&self) -> bool {
        self.cancel.as_ref().is_some_and(|c| c.load(Ordering::Relaxed))
    }

    /// Whether there is nothing more to wait for.
    fn over(&self) -> bool {
        self.cancelled() || self.sent_on()
    }

    /// Whether the page tried to lead the tab to another one.
    pub fn sent_on(&self) -> bool {
        self.stay.as_ref().is_some_and(|s| s.sent_to.is_some())
    }

    /// Forgets the events of kind `method` read so far.
    pub fn forget(&mut self, method: &str) {
        self.events.retain(|e| e["method"].as_str() != Some(method));
    }

    /// The events read so far and not forgotten or taken.
    pub fn events(&self) -> &[Value] {
        &self.events
    }

    /// The bytes each request received so far, by its id.
    pub fn received(&self) -> &HashMap<String, u64> {
        &self.received
    }

    /// The events read so far, after reading what arrives within `grace`.
    pub fn take_events(&mut self, grace: Duration) -> Vec<Value> {
        self.idle(grace);
        std::mem::take(&mut self.events)
    }

    /// Runs `expression` in the page and returns its value.
    pub fn evaluate(&mut self, expression: &str) -> Result<Value, String> {
        let r = self.call("Runtime.evaluate", json!({ "expression": expression, "returnByValue": true }))?;
        if let Some(d) = r.get("exceptionDetails") {
            let text = d.field("exception").field("description").as_str().or_else(|| d.field("text").as_str()).unwrap_or("script error");
            return Err(format!("Runtime.evaluate: {text}"));
        }
        Ok(r.field("result").field("value").clone())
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
                    let Some((method, params)) = self.decide(&v) else { return Ok(Some(v)) };
                    self.next += 1;
                    let text = json!({ "id": self.next, "method": method, "params": params }).to_string();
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

impl Drop for Page<'_> {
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
    fn only_the_pages_own_frame_is_kept_from_leaving() {
        let asks = |frame: &str, url: &str, method: &str, redirected: Option<&str>| json!({ "frameId": frame, "resourceType": "Document", "redirectedRequestId": redirected, "request": { "url": url, "method": method } });
        let mut stay = Stay::default();
        // The page, the server's redirect to its own address with a slash, and a reload.
        assert!(!stay.refuses(&asks("page", "https://a.test/x", "GET", None)));
        assert!(!stay.refuses(&asks("page", "https://a.test/x/", "GET", Some("1"))));
        assert!(!stay.refuses(&asks("page", "https://a.test/x/", "GET", None)));
        assert!(!stay.refuses(&asks("frame", "https://b.test/", "GET", None)), "an iframe may go where it likes");
        assert!(!stay.refuses(&asks("page", "https://a.test/form", "POST", None)));
        assert_eq!(stay.sent_to, None);
        assert!(stay.refuses(&asks("page", "https://a.test/new", "GET", None)));
        assert!(stay.refuses(&asks("page", "https://a.test/newer", "GET", None)));
        assert_eq!(stay.sent_to.as_deref(), Some("https://a.test/new"));
    }
}
