//! Answering prompts with a subscription through the provider's own tool: Claude Code for Claude, Antigravity CLI for
//! Gemini. The person installed the tool and signed in to it; it is run as it is, and its sign-in is never read.
//!
//! What a crawled page says goes in, so a tool may do nothing but answer: it starts in an empty folder with its own
//! tools taken away, and is ended when it reaches for one all the same.

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use crawlcraft_core::CrawlConfig;
use crawlcraft_core::ai::{Answer, Provider};
use crawlcraft_core::json::Field;
use serde_json::{Value, json};

use crate::requests::Verdict;

/// Runs of a tool at once: each is a program of its own, not a mere request.
pub(crate) const AT_ONCE: usize = 3;
/// Most bytes read from a tool.
const MOST: u64 = 50 * 1024 * 1024;
/// How long a question about the tool itself may take.
const SHORT: Duration = Duration::from_secs(30);
/// How long a tool has to end once it answered.
const ENDING: Duration = Duration::from_secs(5);
const TIMED_OUT: &str = "The tool didn't answer in time";
const NO_ANSWER: &str = "The tool ended without an answer";
const REACHED: &str = "The tool wanted to do more than answer, so it was stopped";
/// What Claude Code is told to be when no system prompt is set, in place of a programmer.
const ROLE: &str = "You answer prompts about web pages. Give only what the prompt asks for.";

/// A provider's tool for the command line.
#[derive(Debug, PartialEq, Eq)]
pub struct Tool {
    pub name: &'static str,
    program: &'static str,
    /// What signs in to it, typed in a terminal.
    pub sign_in: &'static str,
    /// Where it comes from.
    pub page: &'static str,
}

/// The tool that answers with a subscription to `p`; none where that needs no tool or can't be.
pub fn tool(p: Provider) -> Option<&'static Tool> {
    match p {
        Provider::Anthropic => {
            Some(&Tool { name: "Claude Code", program: "claude", sign_in: "claude auth login", page: "https://code.claude.com/docs/en/setup" })
        }
        Provider::Gemini => {
            Some(&Tool { name: "Antigravity CLI", program: "agy", sign_in: "agy login", page: "https://antigravity.google/product/antigravity-cli" })
        }
        Provider::OpenAi | Provider::Ollama => None,
    }
}

/// Where tools are put, besides what `PATH` names: an app opened from the desktop gets a short one.
fn folders() -> Vec<PathBuf> {
    let var = |name: &str| std::env::var_os(name).map(PathBuf::from);
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut all: Vec<PathBuf> = std::env::split_paths(&path).collect();
    if let Some(home) = var(if cfg!(windows) { "USERPROFILE" } else { "HOME" }) {
        all.extend([".local/bin", ".npm-global/bin", ".bun/bin", ".volta/bin"].map(|d| home.join(d)));
    }
    if cfg!(windows) {
        all.extend(var("APPDATA").map(|d| d.join("npm")));
        all.extend(var("LOCALAPPDATA").map(|d| d.join("agy").join("bin")));
    } else {
        all.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
    }
    // A relative one would mean whatever folder the app happens to be in.
    all.retain(|d| d.is_absolute());
    all
}

fn runs(file: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::metadata(file).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    file.is_file()
}

/// The program on this computer that answers with a subscription to `p`.
pub fn installed(config: &CrawlConfig, p: Provider) -> Option<PathBuf> {
    if let Some(own) = config.apis.tools.get(&p) {
        return Some(own.clone()).filter(|f| runs(f));
    }
    let name = tool(p)?.program;
    let names = if cfg!(windows) { vec![format!("{name}.exe"), format!("{name}.cmd")] } else { vec![name.to_string()] };
    folders().iter().flat_map(|d| names.iter().map(move |n| d.join(n))).find(|f| runs(f))
}

/// Why the tool of `p` can't be asked; none when it is there. Whether it's signed in shows only when it's asked.
pub(crate) fn not_ready(config: &CrawlConfig, p: Provider) -> Option<String> {
    let tool = tool(p)?;
    installed(config, p).is_none().then(|| format!("{} isn't installed on this computer", tool.name))
}

fn signed_out(tool: &Tool) -> String {
    format!("{} isn't signed in. Type this in a terminal, then try again: {}", tool.name, tool.sign_in)
}

/// What to do after a line a tool wrote.
enum Then {
    GoOn,
    Stop,
}

/// How a run ended.
struct Ended {
    good: bool,
    /// What it wrote for people to read.
    notes: String,
}

/// Runs a program in `folder`, gives it `input` and hands over each line it writes.
fn run(
    program: &Path,
    args: &[String],
    folder: &Path,
    input: String,
    limit: Duration,
    cancel: &AtomicBool,
    mut line: impl FnMut(&str) -> Then,
) -> Result<Ended, String> {
    let mut command = Command::new(program);
    command.args(args).current_dir(folder).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    // Some tools are scripts that need others from the same places.
    if let Ok(path) = std::env::join_paths(program.parent().map(Path::to_path_buf).into_iter().chain(folders())) {
        command.env("PATH", path);
    }
    // Our own keys are none of its business, and it isn't run by an assistant.
    for (name, _) in std::env::vars_os().filter(|(n, _)| n.to_string_lossy().starts_with("CRAWLCRAFT_") || n == "CLAUDECODE") {
        command.env_remove(name);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command.spawn().map_err(|e| format!("{}: {e}", program.display()))?;
    let (Some(mut stdin), Some(stdout), Some(stderr)) = (child.stdin.take(), child.stdout.take(), child.stderr.take()) else {
        return Err(NO_ANSWER.into());
    };
    std::thread::spawn(move || _ = stdin.write_all(input.as_bytes()));
    let (send, lines) = channel();
    std::thread::spawn(move || BufReader::new(stdout.take(MOST)).lines().map_while(Result::ok).try_for_each(|l| send.send(l)));
    let (tell, told) = channel();
    std::thread::spawn(move || {
        let mut notes = Vec::new();
        _ = stderr.take(64 * 1024).read_to_end(&mut notes);
        _ = tell.send(String::from_utf8_lossy(&notes).into_owned());
    });
    let end = Instant::now() + limit;
    let mut why = None;
    loop {
        match lines.recv_timeout(Duration::from_millis(100)) {
            Ok(l) => {
                if matches!(line(&l), Then::Stop) {
                    _ = child.kill();
                    break;
                }
            }
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {}
        }
        if cancel.load(Ordering::Relaxed) || Instant::now() > end {
            why = Some(if cancel.load(Ordering::Relaxed) { "Stopped" } else { TIMED_OUT });
            break;
        }
    }
    let end = Instant::now() + ENDING;
    let good = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.success(),
            Ok(None) if why.is_none() && Instant::now() < end => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                _ = child.kill();
                _ = child.wait();
                break false;
            }
        }
    };
    match why {
        Some(why) => Err(why.into()),
        // A program it started may hold the other end open.
        None => Ok(Ended { good, notes: told.recv_timeout(Duration::from_secs(1)).unwrap_or_default() }),
    }
}

/// A folder of its own for one run, gone afterwards.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Result<Folder, String> {
        crate::private_temp::folder("tool").map(Folder).map_err(|e| e.to_string())
    }

    /// Writes a file for the tool and returns its path.
    fn file(&self, name: &str, text: &str) -> Result<String, String> {
        let path = self.0.join(name);
        std::fs::write(&path, text).map_err(|e| e.to_string())?;
        Ok(path.display().to_string())
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        _ = std::fs::remove_dir_all(&self.0);
    }
}

fn words(args: &[&str]) -> Vec<String> {
    args.iter().map(|a| (*a).to_string()).collect()
}

/// The models a subscription to `p` can be asked for by name, if the tool is signed in. Blocks until it answered.
pub fn models(config: &CrawlConfig, p: Provider) -> Result<Vec<String>, String> {
    let tool = tool(p).ok_or(NO_ANSWER)?;
    let program = installed(config, p).ok_or_else(|| not_ready(config, p).unwrap_or_default())?;
    let args = words(if p == Provider::Anthropic { &["auth", "status"] } else { &["models"] });
    let mut said = Vec::new();
    let folder = Folder::new()?;
    let ended = run(&program, &args, &folder.0, String::new(), SHORT, &AtomicBool::new(false), |l| {
        said.push(l.to_string());
        Then::GoOn
    })?;
    if p == Provider::Anthropic {
        // The names Claude Code itself has for the newest of each size, from the smallest.
        return if ended.good { Ok(words(&["haiku", "sonnet", "opus", "fable"])) } else { Err(signed_out(tool)) };
    }
    let names: Vec<String> = said.iter().filter_map(|l| Some(l.split_once('\t')?.0.trim().to_string())).collect();
    if names.is_empty() { Err(signed_out(tool)) } else { Ok(names) }
}

/// A tool ready to answer a crawl's prompts.
pub(crate) struct Runner {
    provider: Provider,
    tool: &'static Tool,
    program: Option<PathBuf>,
    model: String,
    system: String,
    limit: Duration,
}

impl Runner {
    pub(crate) fn new(config: &CrawlConfig, provider: Provider) -> Option<Runner> {
        let settings = config.ai.of(provider);
        Some(Runner {
            provider,
            tool: tool(provider)?,
            program: installed(config, provider),
            model: config.ai.plan_model(provider).to_string(),
            system: settings.system_prompt.trim().to_string(),
            limit: Duration::from_secs(settings.timeout_secs.max(1)),
        })
    }

    /// Runs the tool once on a prompt, with a picture (its format and its bytes in Base64) where it takes one.
    pub(crate) fn ask(&self, message: &str, picture: Option<(&str, &str)>, cancel: &AtomicBool) -> Verdict<Answer, String> {
        let Some(program) = &self.program else { return Verdict::Halt(format!("{} isn't installed on this computer", self.tool.name)) };
        let set_up = Folder::new().and_then(|folder| {
            let how = if self.provider == Provider::Anthropic { self.claude(&folder, message, picture) } else { self.antigravity(&folder, message) };
            Ok((how?, folder))
        });
        let ((args, input), folder) = match set_up {
            Ok(s) => s,
            Err(why) => return Verdict::Halt(why),
        };
        let mut said = Said::default();
        let ended = run(program, &args, &folder.0, format!("{input}\n"), self.limit, cancel, |l| said.take(&serde_json::from_str(l).unwrap_or_default()));
        if !said.conversation.is_empty() {
            // Antigravity keeps every conversation; one for each page would bury the person's own.
            let forget = words(&["conversations", "clean", "-y", &said.conversation]);
            _ = run(program, &forget, &folder.0, String::new(), SHORT, &AtomicBool::new(false), |_| Then::GoOn);
        }
        match ended {
            Ok(ended) => said.verdict(self.tool, &ended.notes),
            Err(why) if why == TIMED_OUT => Verdict::Later(why, Duration::ZERO),
            Err(why) => Verdict::Halt(why),
        }
    }

    fn claude(&self, folder: &Folder, message: &str, picture: Option<(&str, &str)>) -> Result<(Vec<String>, Value), String> {
        let system = folder.file("system.txt", if self.system.is_empty() { ROLE } else { &self.system })?;
        let mut args = words(&["-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--effort", "low"]);
        // None of its tools, none of the person's servers, settings, hooks and skills, and nothing kept.
        args.extend(words(&["--tools", "", "--strict-mcp-config", "--setting-sources", "", "--safe-mode", "--disable-slash-commands"]));
        args.extend(words(&["--permission-mode", "dontAsk", "--no-session-persistence", "--system-prompt-file", &system, "--model", &self.model]));
        let shown = picture.map(|(kind, data)| json!({"type": "image", "source": {"type": "base64", "media_type": kind, "data": data}}));
        let said = (!message.trim().is_empty() || shown.is_none()).then(|| json!({"type": "text", "text": message}));
        let content: Vec<Value> = shown.into_iter().chain(said).collect();
        Ok((args, json!({"type": "user", "message": {"role": "user", "content": content}})))
    }

    fn antigravity(&self, folder: &Folder, message: &str) -> Result<(Vec<String>, Value), String> {
        let denied = ["command", "unsandboxed", "read_file", "write_file", "read_url", "execute_url", "download_url", "mcp"].map(|a| format!("{a}(*)"));
        let settings =
            json!({"agentMode": "", "toolPermission": "strict", "allowNonWorkspaceAccess": false, "permissions": {"allow": [], "ask": [], "deny": denied}});
        let settings = folder.file("settings.json", &settings.to_string())?;
        let mut args = words(&["--input-format", "stream-json", "--output-format", "stream-json", "--disable-slash-commands", "--settings", &settings]);
        if !self.model.is_empty() {
            args.extend(words(&["--model", &self.model]));
        }
        // It has no place for a system prompt.
        let text = if self.system.is_empty() { message.to_string() } else { format!("{}\n\n{message}", self.system) };
        Ok((args, json!({"event": "user", "message": {"content": text}})))
    }
}

/// What came of a run so far.
#[derive(Default)]
struct Said {
    /// Antigravity's name for the conversation.
    conversation: String,
    reached: bool,
    /// The words, or what went wrong with its status.
    end: Option<Result<String, (u64, String)>>,
}

impl Said {
    fn take(&mut self, v: &Value) -> Then {
        // Antigravity says what it's about under `event`, Claude Code under `type`.
        match v.field("event").as_str().or_else(|| v.field("type").as_str()).unwrap_or_default() {
            "init" => self.conversation = v.field("conversation_id").as_str().unwrap_or_default().to_string(),
            "step_update" if matches!(v.field("step_update").field("step_type").as_str(), Some("tool" | "subagent")) => self.reached = true,
            "assistant" => {
                self.reached |= v.field("message").field("content").as_array().into_iter().flatten().any(|c| c.field("type") == "tool_use");
            }
            "result" => {
                let r = if v.field("result").is_object() { v.field("result") } else { v };
                let text = |name: &str| r.field(name).as_str().unwrap_or_default().trim().to_string();
                let status = r.field("api_error_status").as_u64().unwrap_or_default();
                let failed = r.field("is_error") == true || r.field("status").as_str().is_some_and(|s| s != "SUCCESS");
                self.end = Some(match (failed, r.field("stop_reason").as_str()) {
                    (false, Some("max_tokens")) => Err((0, crate::ai::CUT_OFF.into())),
                    (false, Some("refusal")) => Err((0, format!("The model refused: {}", text("result")))),
                    (false, _) => Ok(text("result") + &text("response")),
                    (true, _) => Err((status, text("result") + &text("error"))),
                });
            }
            _ => {}
        }
        if self.reached { Then::Stop } else { Then::GoOn }
    }

    /// `notes` is what the tool wrote beside its answer.
    fn verdict(self, tool: &Tool, notes: &str) -> Verdict<Answer, String> {
        if self.reached {
            return Verdict::Failed(REACHED.into());
        }
        // Antigravity explains its errors there, in a line of their own.
        let more: Value = notes.lines().find_map(|l| serde_json::from_str(l.strip_prefix("AGY_ERROR:")?.trim()).ok()).unwrap_or_default();
        let (status, why) = match self.end {
            Some(Ok(text)) if !text.is_empty() => return Verdict::Done(Answer::Text(text)),
            Some(Ok(_)) => (0, "The answer is empty".to_string()),
            Some(Err((status, why))) => (status, if why.is_empty() { NO_ANSWER.into() } else { why }),
            // It didn't get as far as the prompt, so it won't with the next either.
            None => {
                return Verdict::Halt(notes.lines().rfind(|l| !l.trim().is_empty()).map_or_else(|| NO_ANSWER.into(), |l| format!("{NO_ANSWER}: {}", l.trim())));
            }
        };
        let kind = more.field("status").as_str().unwrap_or_default();
        let lower = why.to_lowercase();
        let has = |parts: &[&str]| parts.iter().any(|p| lower.contains(p));
        if status == 401 || kind == "UNAUTHENTICATED" || has(&["/login", "authentication"]) {
            Verdict::Halt(signed_out(tool))
        } else if matches!(status, 403 | 429) || matches!(kind, "RESOURCE_EXHAUSTED" | "PERMISSION_DENIED") || has(&["quota", "resource_exhausted"]) {
            // The subscription's limit lasts for hours; the tool says until when.
            Verdict::Halt(why)
        } else if status >= 500 || more.field("retryable") == true {
            Verdict::Later(why, Duration::ZERO)
        } else {
            Verdict::Failed(why)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(p: Provider, lines: &[Value], notes: &str) -> Verdict<Answer, String> {
        let mut said = Said::default();
        for l in lines {
            if matches!(said.take(l), Then::Stop) {
                break;
            }
        }
        said.verdict(tool(p).unwrap(), notes)
    }

    #[test]
    fn each_tools_answer_is_read() {
        let init = json!({"event": "init", "conversation_id": "c", "init": {"tools": ["run_command"]}});
        let done = json!({"event": "result", "result": {"status": "SUCCESS", "response": "Yes\n"}});
        assert_eq!(of(Provider::Gemini, &[init, done], ""), Verdict::Done(Answer::Text("Yes".into())));
        let done = json!({"type": "result", "is_error": false, "result": "Yes", "stop_reason": "end_turn"});
        assert_eq!(of(Provider::Anthropic, &[json!({"type": "system", "subtype": "init"}), done], ""), Verdict::Done(Answer::Text("Yes".into())));
        let cut = json!({"type": "result", "is_error": false, "result": "Ye", "stop_reason": "max_tokens"});
        assert_eq!(of(Provider::Anthropic, &[cut], ""), Verdict::Failed(crate::ai::CUT_OFF.into()));
    }

    #[test]
    fn an_answer_does_not_count_once_the_tool_reached_for_something() {
        let done = json!({"event": "result", "result": {"status": "SUCCESS", "response": "Yes"}});
        for kind in ["tool", "subagent"] {
            let step = json!({"event": "step_update", "step_update": {"step_type": kind, "tool_name": "search_web", "state": "ACTIVE"}});
            assert_eq!(of(Provider::Gemini, &[step, done.clone()], ""), Verdict::Failed(REACHED.into()), "{kind}");
        }
        let call = json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "name": "Bash"}]}});
        assert_eq!(of(Provider::Anthropic, &[call], ""), Verdict::Failed(REACHED.into()));
    }

    #[test]
    fn a_tool_that_cannot_go_on_stops_the_others_too() {
        let claude = |status: Value, why: &str| {
            of(Provider::Anthropic, &[json!({"type": "result", "subtype": "success", "is_error": true, "api_error_status": status, "result": why})], "")
        };
        assert!(matches!(claude(Value::Null, "Not logged in · Please run /login"), Verdict::Halt(why) if why.ends_with("claude auth login")));
        assert_eq!(claude(json!(429), "Limit until 3pm"), Verdict::Halt("Limit until 3pm".into()));
        assert_eq!(claude(json!(529), "Busy"), Verdict::Later("Busy".into(), Duration::ZERO));
        assert_eq!(claude(json!(400), "Too long"), Verdict::Failed("Too long".into()));
        let agy = |why: &str, notes: &str| of(Provider::Gemini, &[json!({"event": "result", "result": {"status": "ERROR", "error": why}})], notes);
        assert!(matches!(agy("authentication failed or timed out", ""), Verdict::Halt(why) if why.ends_with("agy login")));
        assert_eq!(agy("Over", r#"AGY_ERROR: {"status":"RESOURCE_EXHAUSTED"}"#), Verdict::Halt("Over".into()));
        assert_eq!(agy("Busy", r#"AGY_ERROR: {"status":"UNAVAILABLE","retryable":true}"#), Verdict::Later("Busy".into(), Duration::ZERO));
        assert_eq!(of(Provider::Gemini, &[], "Error: --settings: wrong\n"), Verdict::Halt(format!("{NO_ANSWER}: Error: --settings: wrong")));
    }
}
