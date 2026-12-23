//! Signing in to an account in the person's own browser, the way meant for installed apps: the browser comes back to a
//! port of this computer, and a proof made here (PKCE) keeps anyone who sees the answer from using it. What it gives is
//! a pass for a short time and the permission to renew it.

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use crawlcraft_core::CrawlConfig;
use crawlcraft_core::config::{Pass, Secret};
use crawlcraft_core::json::Field;
use serde_json::Value;
use sha2::Digest as _;
use url::form_urlencoded;

use crate::fetch::{self, Fetched};
use crate::requests::Verdict;

const REFUSED: &str = "The sign-in was refused in the browser";
const TOO_LATE: &str = "Nobody signed in within five minutes";

/// How long the browser has.
const PATIENCE: Duration = Duration::from_secs(5 * 60);
/// A pass is renewed this long before it ends.
const EARLY: Duration = Duration::from_secs(60);
const TIMEOUT_SECS: u64 = 120;
const MAX_ANSWER: u64 = 1024 * 1024;
/// The longest request line read from the browser.
const MAX_LINE: u64 = 16 * 1024;

/// The address of a service, or of the tests' `own` server standing in for it.
pub(crate) fn address(own: Option<&String>, service: &str, path: &str) -> String {
    own.map_or_else(|| format!("https://{service}/{path}"), |own| format!("{own}/{service}/{path}"))
}

/// `N` bytes nobody can guess.
pub(crate) fn random<const N: usize>() -> Result<[u8; N], String> {
    let mut bytes = [0u8; N];
    let source = rustls::crypto::aws_lc_rs::default_provider().secure_random;
    source.fill(&mut bytes).map_err(|_| "The system gave no random numbers".to_string())?;
    Ok(bytes)
}

/// A word nobody can guess.
pub(crate) fn word() -> Result<String, String> {
    Ok(URL_SAFE_NO_PAD.encode(random::<32>()?))
}

pub(crate) fn agent(config: &CrawlConfig) -> Result<fetch::Client, String> {
    // Only how to reach the network is taken from the crawl's settings: its user-agent, headers and
    // sign-ins are for the site.
    fetch::agent(&CrawlConfig { response_timeout_secs: TIMEOUT_SECS, system: config.system.clone(), ..CrawlConfig::default() })
}

/// Where the browser comes back to after a sign-in.
pub(crate) struct Callback {
    listener: TcpListener,
    /// Its address.
    pub(crate) back: String,
    pub(crate) state: String,
    pub(crate) proof: String,
}

/// What the browser brought.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Came {
    pub(crate) code: String,
    given: Vec<(String, String)>,
}

impl Came {
    pub(crate) fn get(&self, name: &str) -> Option<&str> {
        self.given.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }
}

impl Callback {
    /// `path` is where on this computer's port the browser is sent.
    pub(crate) fn new(path: &str) -> Result<Callback, String> {
        let failed = |e: std::io::Error| format!("The sign-in couldn't start: {e}");
        let listener = TcpListener::bind("127.0.0.1:0").and_then(|l| l.set_nonblocking(true).map(|()| l)).map_err(failed)?;
        let port = listener.local_addr().map_err(failed)?.port();
        Ok(Callback { listener, back: format!("http://127.0.0.1:{port}{path}"), state: word()?, proof: word()? })
    }

    /// What the page to open is told of the proof.
    pub(crate) fn challenge(&self) -> String {
        URL_SAFE_NO_PAD.encode(sha2::Sha256::digest(self.proof.as_bytes()))
    }

    /// Waits for the person to allow it. `thanks` is what the browser then shows.
    pub(crate) fn wait(&self, thanks: &str, cancel: &AtomicBool) -> Result<Came, String> {
        self.wait_until(thanks, cancel, Instant::now() + PATIENCE)
    }

    fn wait_until(&self, thanks: &str, cancel: &AtomicBool, until: Instant) -> Result<Came, String> {
        while Instant::now() < until {
            if cancel.load(Ordering::Relaxed) {
                return Err("Stopped".into());
            }
            match self.listener.accept() {
                Ok((mut browser, _)) => {
                    if let Some(answer) = self.read(&mut browser, thanks) {
                        return answer;
                    }
                }
                Err(_) => std::thread::sleep(Duration::from_millis(100)),
            }
        }
        Err(TOO_LATE.into())
    }

    /// What one visitor of the port brought; nothing when it isn't the answer to this sign-in.
    fn read(&self, browser: &mut TcpStream, thanks: &str) -> Option<Result<Came, String>> {
        browser.set_nonblocking(false).ok()?;
        browser.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
        let mut line = String::new();
        BufReader::new(&*browser).take(MAX_LINE).read_line(&mut line).ok()?;
        let answer = self.answer(&line);
        let (status, text) = match &answer {
            None => ("404 Not Found", ""),
            Some(Ok(_)) => ("200 OK", thanks),
            Some(Err(why)) => ("200 OK", why.as_str()),
        };
        let page = format!(
            "<!doctype html><meta charset=utf-8><title>CrawlCraft</title><p style=\"font:18px sans-serif;margin:3em\">{}",
            crate::sitemap_export::escape(text)
        );
        let _ =
            write!(browser, "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}", page.len());
        answer
    }

    fn answer(&self, line: &str) -> Option<Result<Came, String>> {
        let target = line.strip_prefix("GET ")?.split(' ').next()?;
        let given: Vec<(String, String)> = form_urlencoded::parse(target.split_once('?')?.1.as_bytes()).into_owned().collect();
        let find = |name: &str| given.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone());
        if find("state")? != self.state {
            return None;
        }
        Some(match find("code") {
            Some(code) => Ok(Came { code, given }),
            None => Err(find("error").filter(|e| e != "access_denied").map_or_else(|| REFUSED.into(), |e| format!("{REFUSED}: {e}"))),
        })
    }
}

/// Why a question to a service failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Trouble {
    /// There was no answer, or a server was down: it may work later.
    Passing(String),
    /// The sign-in is over, or not for this: nothing else would work either.
    Lasting(String),
    /// The allowance is used up.
    Spent(String),
    /// Only this question is wrong.
    Question(String),
}

impl Trouble {
    pub(crate) fn words(self) -> String {
        match self {
            Trouble::Passing(w) | Trouble::Lasting(w) | Trouble::Spent(w) | Trouble::Question(w) => w,
        }
    }

    /// What it means for the questions still waiting.
    pub(crate) fn verdict<T>(self) -> Verdict<T, String> {
        match self {
            Trouble::Passing(why) => Verdict::Later(why, Duration::ZERO),
            // Allowances are counted by the hour and the day: waiting for them is not worth it.
            Trouble::Lasting(why) | Trouble::Spent(why) => Verdict::Halt(why),
            Trouble::Question(why) => Verdict::Failed(why),
        }
    }
}

/// POSTs a form to `url`.
pub(crate) fn form(agent: &fetch::Client, url: &str, given: &[(&str, &str)]) -> Result<Fetched, Trouble> {
    let body = form_urlencoded::Serializer::new(String::new()).extend_pairs(given).finish();
    let headers = [("Content-Type".to_string(), "application/x-www-form-urlencoded".to_string())];
    fetch::post(agent, url, MAX_ANSWER, &headers, &body).map_err(|e| Trouble::Passing(e.reason))
}

/// Asks for a pass, with a code or the permission to renew one. `over` says that the permission no longer counts.
pub(crate) fn token(agent: &fetch::Client, url: &str, given: &[(&str, &str)], over: &str) -> Result<Value, Trouble> {
    let f = form(agent, url, given)?;
    let answer: Value = serde_json::from_slice(&f.body).unwrap_or_default();
    if f.status == 200 {
        return Ok(answer);
    }
    let error = answer.field("error");
    let name = error.as_str().or_else(|| error.field("code").as_str()).unwrap_or_default();
    let ended = matches!(
        name,
        "invalid_grant" | "invalid_refresh_token" | "token_expired" | "refresh_token_expired" | "refresh_token_invalidated" | "refresh_token_reused"
    );
    let says = answer.field("error_description").as_str().or_else(|| error.field("message").as_str()).unwrap_or(name);
    Err(match f.status {
        _ if ended => Trouble::Lasting(over.into()),
        500.. | 429 => Trouble::Passing(format!("{} {}", f.status, f.reason)),
        _ if says.is_empty() => Trouble::Lasting(format!("{} {}", f.status, f.reason)),
        _ => Trouble::Lasting(says.to_string()),
    })
}

/// Takes the pass out of an answer, and the new permission to renew it when one came along.
pub(crate) fn accept(held: &mut Pass, answer: &Value) -> Option<String> {
    let new = answer.field("access_token").as_str()?.to_string();
    let lasts = Duration::from_secs(answer.field("expires_in").as_u64().unwrap_or(3600).min(24 * 3600)).saturating_sub(EARLY);
    held.access = Some((Secret(new.clone()), Instant::now() + lasts));
    if let Some(renewal) = answer.field("refresh_token").as_str() {
        held.renewal = Secret(renewal.to_string());
    }
    Some(new)
}

/// The pass in use, or a new one from `renew` when it ended or is the one just `refused`.
fn pass(held: &Mutex<Pass>, refused: Option<&str>, over: &str, renew: impl FnOnce(&str) -> Result<Value, Trouble>) -> Result<String, Trouble> {
    // Held while asking: requests that need a pass at once ask for one together, and a permission that
    // counts only once isn't used twice.
    let mut held = held.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((p, _)) = held.access.as_ref().filter(|(p, end)| Some(p.0.as_str()) != refused && Instant::now() < *end) {
        return Ok(p.0.clone());
    }
    let answer = renew(&held.renewal.0)?;
    accept(&mut held, &answer).ok_or_else(|| Trouble::Lasting(over.into()))
}

/// Asks `once` with the pass; when it's refused, again with a new one.
pub(crate) fn ask(
    held: &Mutex<Pass>,
    over: &str,
    renew: impl Fn(&str) -> Result<Value, Trouble>,
    once: impl Fn(&str) -> Result<Fetched, Trouble>,
) -> Result<Fetched, Trouble> {
    let first = pass(held, None, over, &renew)?;
    let f = once(&first)?;
    if f.status == 401 { once(&pass(held, Some(&first), over, &renew)?) } else { Ok(f) }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn code(came: Option<Result<Came, String>>) -> Option<Result<String, String>> {
        came.map(|c| c.map(|c| c.code))
    }

    #[test]
    fn only_the_answer_to_this_sign_in_counts() {
        let c = Callback::new("/back").unwrap();
        assert!(c.back.ends_with("/back") && c.state.len() >= 43 && c.challenge() != c.proof);
        let line = |query: &str| format!("GET /back?{query} HTTP/1.1\r\n");
        let came = c.answer(&line(&format!("state={}&code=4%2Fabc&client_id=mine", c.state))).unwrap().unwrap();
        assert_eq!((came.code.as_str(), came.get("client_id"), came.get("iss")), ("4/abc", Some("mine"), None));
        assert_eq!(c.answer(&line("state=other&code=abc")), None);
        assert_eq!(c.answer(&line("code=abc")), None);
        assert_eq!(c.answer("GET /favicon.ico HTTP/1.1\r\n"), None);
        assert_eq!(code(c.answer(&line(&format!("state={}&error=access_denied", c.state)))), Some(Err(REFUSED.into())));
    }

    #[test]
    fn the_browser_is_waited_for_past_other_visitors() {
        let c = Callback::new("").unwrap();
        let (back, state) = (c.back.clone(), c.state.clone());
        let visit = move |path: String| {
            let mut c = TcpStream::connect(back.trim_start_matches("http://")).unwrap();
            write!(c, "GET {path} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
            let mut text = String::new();
            let _ = c.read_to_string(&mut text);
            text
        };
        let browser = std::thread::spawn(move || (visit("/favicon.ico".into()), visit(format!("/?state={state}&code=yes"))));
        let until = Instant::now() + Duration::from_secs(20);
        assert_eq!(c.wait_until("All <done>", &AtomicBool::new(false), until).map(|c| c.code), Ok("yes".into()));
        let (other, mine) = browser.join().unwrap();
        assert!(other.starts_with("HTTP/1.1 404") && mine.contains("All &lt;done&gt;"), "{mine}");
        assert_eq!(c.wait_until("", &AtomicBool::new(true), until), Err("Stopped".into()));
        assert_eq!(c.wait_until("", &AtomicBool::new(false), Instant::now()), Err(TOO_LATE.into()));
    }

    #[test]
    fn a_pass_is_renewed_only_when_it_ended_or_was_refused() {
        let held = Mutex::new(Pass { renewal: Secret("one".into()), access: None });
        let next = |renewal: &str| match renewal {
            "one" => Ok(json!({"access_token": "a", "expires_in": 3600, "refresh_token": "two"})),
            "two" => Ok(json!({"access_token": "b", "expires_in": 0})),
            other => Err(Trouble::Question(other.into())),
        };
        let get = |refused| pass(&held, refused, "over", next);
        assert_eq!((get(None), get(None)), (Ok("a".into()), Ok("a".into())), "one that lasts is used again");
        assert_eq!(get(Some("a")), Ok("b".into()), "renewed with the permission that came last");
        assert_eq!(get(None), Ok("b".into()), "one without a new permission keeps the old, and one that ended is renewed");
        assert_eq!(pass(&held, Some("b"), "over", |_| Ok(json!({}))), Err(Trouble::Lasting("over".into())));
    }
}
