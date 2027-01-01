//! MCP › Start MCP Server: the window serves the agent tools of [`crawlcraft_mcp`] over HTTP on
//! this computer only (127.0.0.1), at `/mcp`, and they act on the crawl the window shows. Each
//! message is a POST answered with one JSON reply (MCP's streamable HTTP, without its event
//! streams). Connections are read on threads of their own; the calls run on the window's thread,
//! between frames, with the window's session.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crawlcraft_engine::{Session, SpiderState};
use crawlcraft_mcp::{Crawler, Server};
use serde_json::Value;

use crate::Shell;
use crate::app_settings::AppSettings;
use crate::i18n::{tr, tr_args};

/// The port the server opens on unless set otherwise.
pub const DEFAULT_PORT: u16 = 11435;
/// The path the server answers on.
const PATH: &str = "/mcp";
/// The longest header part of a request, in bytes.
const MAX_HEAD: usize = 64 << 10;

/// A message waiting for the window's thread.
struct Call {
    body: String,
    reply: SyncSender<Option<String>>,
}

/// A `crawl_wait` call held until the crawl stops or its time is up.
struct Held {
    call: Call,
    until: Instant,
}

/// The running server.
pub struct McpServer {
    pub port: u16,
    stop: Arc<AtomicBool>,
    calls: Receiver<Call>,
    server: Server<Crawler>,
    held: Vec<Held>,
    thread: Option<JoinHandle<()>>,
}

impl McpServer {
    /// Opens the server on `port` (any free one when 0) with the agent's folders; `wake` is asked
    /// to repaint when a message comes in, so it is answered at once.
    pub fn start(port: u16, read: PathBuf, write: PathBuf, max_response: usize, wake: Option<egui::Context>) -> Result<McpServer, String> {
        let server = crawlcraft_mcp::server(&[read], &[write], max_response)?;
        let listener = TcpListener::bind(("127.0.0.1", port)).map_err(|e| e.to_string())?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        let stop = Arc::new(AtomicBool::new(false));
        let (send, calls) = mpsc::channel();
        let stopped = stop.clone();
        let thread = std::thread::Builder::new()
            .name("mcp-server".into())
            .spawn(move || listen(&listener, port, &stopped, &send, wake.as_ref()))
            .map_err(|e| e.to_string())?;
        Ok(McpServer { port, stop, calls, server, held: Vec::new(), thread: Some(thread) })
    }

    /// Where agents reach it.
    pub fn url(&self) -> String {
        address(self.port)
    }

    /// The next message to answer. A `crawl_wait` call is held while the crawl runs, so that
    /// waiting doesn't hold up the window.
    fn next(&mut self, idle: bool) -> Option<Call> {
        let now = Instant::now();
        if let Some(i) = self.held.iter().position(|h| idle || h.until <= now) {
            return Some(self.held.swap_remove(i).call);
        }
        while let Ok(mut call) = self.calls.try_recv() {
            match without_wait(&call.body) {
                Some((body, seconds)) => {
                    call.body = body;
                    if idle {
                        return Some(call);
                    }
                    self.held.push(Held { call, until: now + Duration::from_secs(seconds) });
                }
                None => return Some(call),
            }
        }
        None
    }

    /// Answers `call` with `session`; returns whether it worked.
    fn answer(&mut self, call: Call, session: &mut Session) -> bool {
        std::mem::swap(session, self.server.tools().session());
        let reply = self.server.handle_line(&call.body);
        std::mem::swap(session, self.server.tools().session());
        let worked = reply
            .as_deref()
            .and_then(|r| serde_json::from_str::<Value>(r).ok())
            .is_some_and(|r| r.get("result").is_some_and(|result| result.get("isError").and_then(Value::as_bool) != Some(true)));
        let _ = call.reply.send(reply);
        worked
    }
}

impl Drop for McpServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // Its port is free again once the thread ends, which takes a moment at most.
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// The server's address on `port`.
pub fn address(port: u16) -> String {
    format!("http://127.0.0.1:{port}{PATH}")
}

/// The tool a message calls, and its arguments.
fn tool(message: &Value) -> Option<(&str, &Value)> {
    let params = message.get("params").filter(|_| message.get("method").and_then(Value::as_str) == Some("tools/call"))?;
    Some((params.get("name")?.as_str()?, params.get("arguments").unwrap_or(&Value::Null)))
}

/// A `crawl_wait` message made not to wait, and the seconds it asked for.
fn without_wait(body: &str) -> Option<(String, u64)> {
    let mut message: Value = serde_json::from_str(body).ok()?;
    let (_, args) = tool(&message).filter(|(name, _)| *name == "crawl_wait")?;
    let seconds = args.get("seconds").map_or(Some(60), Value::as_u64)?.min(crawlcraft_mcp::LONGEST_WAIT);
    message.get_mut("params")?.as_object_mut()?.insert("arguments".into(), serde_json::json!({"seconds": 0}));
    Some((message.to_string(), seconds))
}

/// MCP › Start MCP Server, with `settings`' port and folders.
pub fn start(shell: &mut Shell, settings: &AppSettings, ctx: &egui::Context) {
    shell.mcp = None;
    let (read, write) = (AppSettings::agent_root(&settings.mcp_read_root), AppSettings::agent_root(&settings.mcp_write_root));
    match McpServer::start(settings.mcp_port, read, write, settings.mcp_max_response, Some(ctx.clone())) {
        Ok(server) => {
            shell.message = Some((tr_args("The MCP server is running at {0}", &[&address(server.port)]), false));
            shell.mcp = Some(server);
        }
        Err(e) => shell.message = Some((tr_args("The MCP server couldn't start: {0}", &[&e]), true)),
    }
}

/// MCP › Stop MCP Server.
pub fn stop(shell: &mut Shell) {
    if shell.mcp.take().is_some() {
        shell.message = Some((tr("The MCP server has stopped"), false));
    }
}

/// The most messages answered in one frame, so the window keeps drawing.
const PER_FRAME: usize = 8;

/// Each frame: answers the messages that came in. The window follows a call that replaces its
/// crawl as it does its own commands: the crawl shown is saved first and the new one is shown.
pub fn tick(shell: &mut Shell, ctx: &egui::Context) {
    for _ in 0..PER_FRAME {
        let idle = shell.state() == SpiderState::Idle;
        let Some(server) = &mut shell.mcp else { return };
        let Some(call) = server.next(idle) else {
            if !server.held.is_empty() {
                ctx.request_repaint_after(Duration::from_millis(250));
            }
            return;
        };
        let message: Value = serde_json::from_str(&call.body).unwrap_or_default();
        let replaces = tool(&message).and_then(|(name, args)| crawlcraft_mcp::replaces(name, args));
        if replaces.is_some() {
            if shell.compare.on {
                crate::compare::leave(shell);
            }
            crate::keyword_mode::leave(shell);
            crate::crawls::save_if_changed(shell);
        }
        let Some(server) = &mut shell.mcp else { return };
        // Two crawls being compared aren't an agent's to change: it has the window's own session.
        if server.answer(call, shell.compare.own().unwrap_or(&mut shell.session))
            && let Some(r) = replaces
        {
            // The id counts only in the library the window saves in.
            let ours = shell.app.library_folder().and_then(|f| f.canonicalize().ok());
            let id = r.library.filter(|(folder, _)| folder.canonicalize().is_ok_and(|f| ours == Some(f))).map(|(_, id)| id);
            crate::crawls::after_command(shell, r.command, id, true);
            shell.forget_picks();
            if r.command != "crawl.clear" {
                shell.show_as_crawled();
            }
        }
    }
    ctx.request_repaint();
}

fn listen(listener: &TcpListener, port: u16, stop: &AtomicBool, send: &Sender<Call>, wake: Option<&egui::Context>) {
    while !stop.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((stream, _)) => {
                let (send, wake) = (send.clone(), wake.cloned());
                let _ = std::thread::Builder::new().name("mcp-connection".into()).spawn(move || connection(stream, port, &send, wake.as_ref()));
            }
            Err(_) => std::thread::sleep(Duration::from_millis(50)),
        }
    }
}

/// A request's parts this server looks at.
#[derive(Debug, Default, PartialEq)]
struct Request {
    method: String,
    path: String,
    host: Option<String>,
    origin: Option<String>,
    body: String,
}

/// Reads one request; `Err` is the status to answer with.
fn read_request(input: &mut impl BufRead) -> Result<Request, u16> {
    let mut head = Vec::new();
    let mut line = String::new();
    let mut lines = Vec::new();
    loop {
        line.clear();
        let n = input.by_ref().take((MAX_HEAD + 1 - head.len().min(MAX_HEAD)) as u64).read_line(&mut line).map_err(|_| 400u16)?;
        head.extend_from_slice(line.as_bytes());
        if head.len() > MAX_HEAD {
            return Err(431);
        }
        if n == 0 || line.trim_end().is_empty() {
            break;
        }
        lines.push(line.trim_end().to_string());
    }
    let mut first = lines.first().ok_or(400u16)?.split_whitespace();
    let (method, target) = (first.next().ok_or(400u16)?.to_string(), first.next().ok_or(400u16)?);
    let path = target.split('?').next().unwrap_or_default().to_string();
    let header = |name: &str| {
        lines.iter().skip(1).find_map(|l| l.split_once(':').filter(|(k, _)| k.trim().eq_ignore_ascii_case(name)).map(|(_, v)| v.trim().to_string()))
    };
    if header("transfer-encoding").is_some() {
        return Err(411);
    }
    let length = match header("content-length") {
        Some(n) => n.parse::<usize>().map_err(|_| 400u16)?,
        None => 0,
    };
    if length > crawlcraft_mcp::MAX_MESSAGE {
        return Err(413);
    }
    let mut body = vec![0; length];
    input.read_exact(&mut body).map_err(|_| 400u16)?;
    let body = String::from_utf8(body).map_err(|_| 400u16)?;
    Ok(Request { method, path, host: header("host"), origin: header("origin"), body })
}

/// Whether a request may be answered: only from pages and tools of this computer, so a web page
/// elsewhere can't reach the server through the browser.
fn allowed(r: &Request, port: u16) -> bool {
    let local = |authority: &str| [format!("127.0.0.1:{port}"), format!("localhost:{port}")].iter().any(|a| a.eq_ignore_ascii_case(authority));
    let host_ok = r.host.as_deref().is_some_and(local);
    let origin_ok = r.origin.as_deref().is_none_or(|o| o.split_once("://").is_some_and(|(scheme, rest)| scheme == "http" && local(rest)));
    host_ok && origin_ok
}

/// What to answer: the status, and a JSON body if any.
fn route(r: Request, port: u16, send: &Sender<Call>, wake: Option<&egui::Context>) -> (u16, Option<String>) {
    if r.path != PATH {
        return (404, None);
    }
    if !allowed(&r, port) {
        return (403, None);
    }
    if r.method != "POST" {
        return (405, None);
    }
    // One message a request: a batch could hide a wait, which would hold up the window.
    if r.body.trim_start().starts_with('[') {
        return (400, None);
    }
    let (reply, answer) = mpsc::sync_channel(1);
    if send.send(Call { body: r.body, reply }).is_err() {
        return (503, None);
    }
    if let Some(ctx) = wake {
        ctx.request_repaint();
    }
    // A held crawl_wait answers within its time; past that the window is gone or stuck.
    match answer.recv_timeout(Duration::from_secs(crawlcraft_mcp::LONGEST_WAIT + 60)) {
        Ok(Some(json)) => (200, Some(json)),
        Ok(None) => (202, None),
        Err(_) => (503, None),
    }
}

fn connection(stream: TcpStream, port: u16, send: &Sender<Call>, wake: Option<&egui::Context>) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
    let Ok(mut out) = stream.try_clone() else { return };
    let (status, body) = match read_request(&mut BufReader::new(stream)) {
        Ok(r) => route(r, port, send, wake),
        Err(status) => (status, None),
    };
    let reason = match status {
        200 => "OK",
        202 => "Accepted",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        411 => "Length Required",
        413 => "Content Too Large",
        431 => "Request Header Fields Too Large",
        _ => "Service Unavailable",
    };
    let body = body.unwrap_or_default();
    let kind = if body.is_empty() { "" } else { "Content-Type: application/json\r\n" };
    let allow = if status == 405 { "Allow: POST\r\n" } else { "" };
    let head = format!("HTTP/1.1 {status} {reason}\r\n{kind}{allow}Content-Length: {}\r\nConnection: close\r\n\r\n", body.len());
    let _ = out.write_all(head.as_bytes()).and_then(|()| out.write_all(body.as_bytes())).and_then(|()| out.flush());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn post(port: u16, origin: Option<&str>, body: &str) -> (u16, String) {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let origin = origin.map(|o| format!("Origin: {o}\r\n")).unwrap_or_default();
        let req =
            format!("POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{origin}Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len());
        s.write_all(req.as_bytes()).unwrap();
        let mut text = String::new();
        s.read_to_string(&mut text).unwrap();
        let status = text.split_whitespace().nth(1).unwrap().parse().unwrap();
        (status, text.split_once("\r\n\r\n").unwrap().1.to_string())
    }

    /// Runs `client` against a server on a shell that is ticked until it ends.
    fn with_shell<T: Send + 'static>(shell: &mut Shell, client: impl FnOnce(u16) -> T + Send + 'static) -> T {
        let dir = std::env::temp_dir();
        let server = McpServer::start(0, dir.clone(), dir, 100_000, None).unwrap();
        let port = server.port;
        shell.mcp = Some(server);
        let client = std::thread::spawn(move || client(port));
        let started = Instant::now();
        while !client.is_finished() && started.elapsed() < Duration::from_secs(30) {
            tick(shell, &egui::Context::default());
            std::thread::sleep(Duration::from_millis(5));
        }
        shell.mcp = None;
        client.join().unwrap()
    }

    fn call(tool: &str, args: &str) -> String {
        format!(r#"{{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{{"name":"{tool}","arguments":{args}}}}}"#)
    }

    #[test]
    fn only_tools_on_this_computer_are_answered() {
        const LIST: &str = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#;
        let (list, page, local, note, batch) = with_shell(&mut Shell::default(), |port| {
            (
                post(port, None, LIST),
                post(port, Some("http://evil.example"), LIST).0,
                post(port, Some(&format!("http://localhost:{port}")), LIST).0,
                post(port, None, r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).0,
                post(port, None, &format!("[{LIST}]")).0,
            )
        });
        assert!(list.0 == 200 && list.1.contains("crawl_start"), "{list:?}");
        assert_eq!((page, local, note, batch), (403, 200, 202, 400));
        let foreign = Request { host: Some("evil.example:1".into()), ..Request::default() };
        assert!(!allowed(&foreign, 1), "a name that points here from elsewhere");
    }

    #[test]
    fn a_wait_is_held_while_the_crawl_runs_and_a_new_crawl_leaves_the_librarys_one() {
        // A site that answers slowly enough for the wait to come in while it is crawled.
        let site = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", site.local_addr().unwrap());
        std::thread::spawn(move || {
            for s in site.incoming().flatten() {
                std::thread::sleep(Duration::from_millis(300));
                let _ = (&s).write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 15\r\nConnection: close\r\n\r\n<title>A</title");
            }
        });
        let mut shell = Shell::default();
        shell.app.storage = crate::app_settings::StorageChoice::Memory;
        shell.library.id = Some("kept".into());
        let start = url.clone();
        let (started, waited) = with_shell(&mut shell, move |port| {
            let started = post(port, None, &call("crawl_start", &format!(r#"{{"url":"{start}"}}"#)));
            (started, post(port, None, &call("crawl_wait", r#"{"seconds":20}"#)))
        });
        assert_eq!(started.0, 200);
        assert_eq!(shell.state(), SpiderState::Idle, "the wait lasted until the crawl was over: {waited:?}");
        assert_eq!(shell.library.id, None, "the crawl isn't saved over the one shown before");
        assert_eq!(shell.url_input, url);
    }
}
