//! Signing in to a Google account in the person's own browser, and asking Google's services with it.
//! Follows Google's way for installed apps: the browser comes back to a port of this computer, and
//! a proof made here (PKCE) keeps anyone who sees the answer from using it.

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use crawlcraft_core::CrawlConfig;
use crawlcraft_core::config::{GoogleAccess, GoogleService};
use crawlcraft_core::json::Field;
use serde_json::Value;
use sha2::Digest as _;
use url::form_urlencoded;

use crate::fetch::{self, Fetched};
use crate::requests::{self, Verdict};

/// The environment variables that name the app registered with Google.
pub const CLIENT_ID_VARIABLE: &str = "CRAWLCRAFT_GOOGLE_CLIENT_ID";
pub const CLIENT_SECRET_VARIABLE: &str = "CRAWLCRAFT_GOOGLE_CLIENT_SECRET";
/// What this version was built with, if anything.
const BUILT_IN: (Option<&str>, Option<&str>) = (option_env!("CRAWLCRAFT_GOOGLE_CLIENT_ID"), option_env!("CRAWLCRAFT_GOOGLE_CLIENT_SECRET"));

pub const NO_CLIENT: &str = "No Google client ID is set";
pub const SIGNED_OUT: &str = "Google no longer accepts this sign-in. Sign in again.";
const REFUSED: &str = "The sign-in was refused in the browser";
const TOO_LATE: &str = "Nobody signed in within five minutes";

/// How long the browser has.
const PATIENCE: Duration = Duration::from_secs(5 * 60);
/// A pass is renewed this long before it ends.
const EARLY: Duration = Duration::from_secs(60);
const TIMEOUT_SECS: u64 = 120;
const MAX_ANSWER: u64 = 200 * 1024 * 1024;
/// The longest request line read from the browser.
const MAX_LINE: u64 = 16 * 1024;

/// The registered app: what was entered, else the environment's, else this version's own.
fn client(g: &GoogleAccess) -> Option<(String, String)> {
    let id = requests::key(&g.client_id, CLIENT_ID_VARIABLE).or_else(|| BUILT_IN.0.map(str::to_string))?;
    let secret = requests::key(&g.client_secret.0, CLIENT_SECRET_VARIABLE).or_else(|| BUILT_IN.1.map(str::to_string));
    Some((id, secret.unwrap_or_default()))
}

/// Whether there is an app to sign in to without entering one.
pub fn has_client() -> bool {
    client(&GoogleAccess::default()).is_some()
}

/// The environment variable that holds a lasting permission for `service`, where no window can ask
/// for one.
pub fn variable(service: GoogleService) -> &'static str {
    match service {
        GoogleService::Analytics => "CRAWLCRAFT_ANALYTICS_TOKEN",
        GoogleService::SearchConsole => "CRAWLCRAFT_SEARCH_CONSOLE_TOKEN",
    }
}

pub fn not_signed_in(service: GoogleService) -> &'static str {
    match service {
        GoogleService::Analytics => "Google Analytics isn't signed in",
        GoogleService::SearchConsole => "Search Console isn't signed in",
    }
}

fn permission(config: &CrawlConfig, service: GoogleService) -> Option<String> {
    requests::key(config.apis.google.permissions.get(&service).map_or("", |p| p.0.as_str()), variable(service))
}

pub fn signed_in(config: &CrawlConfig, service: GoogleService) -> bool {
    permission(config, service).is_some()
}

/// The person's account, for asking `service`.
pub(crate) fn account(config: &CrawlConfig, service: GoogleService) -> Result<Account, String> {
    Account::new(config, permission(config, service).ok_or_else(|| not_signed_in(service))?)
}

/// The address of one of Google's services, or of the tests' own server.
pub(crate) fn address(g: &GoogleAccess, service: &str, path: &str) -> String {
    g.endpoint.as_ref().map_or_else(|| format!("https://{service}/{path}"), |own| format!("{own}/{service}/{path}"))
}

fn random() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    let source = rustls::crypto::aws_lc_rs::default_provider().secure_random;
    source.fill(&mut bytes).map_err(|_| "The system gave no random numbers".to_string())?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

fn agent(config: &CrawlConfig) -> Result<fetch::Client, String> {
    // Only how to reach the network is taken from the crawl's settings: its user-agent, headers and
    // sign-ins are for the site.
    fetch::agent(&CrawlConfig { response_timeout_secs: TIMEOUT_SECS, system: config.system.clone(), ..CrawlConfig::default() })
}

/// A sign-in that waits for the browser.
pub struct SignIn {
    /// The page to open.
    pub url: String,
    listener: TcpListener,
    back: String,
    state: String,
    proof: String,
}

impl SignIn {
    /// Gets ready to be called back with the permission to read `service`.
    pub fn new(config: &CrawlConfig, service: GoogleService) -> Result<SignIn, String> {
        let scope = match service {
            GoogleService::Analytics => "https://www.googleapis.com/auth/analytics.readonly",
            GoogleService::SearchConsole => "https://www.googleapis.com/auth/webmasters.readonly",
        };
        let g = &config.apis.google;
        let (id, _) = client(g).ok_or(NO_CLIENT)?;
        let listener = TcpListener::bind("127.0.0.1:0").and_then(|l| l.set_nonblocking(true).map(|()| l));
        let listener = listener.map_err(|e| format!("The sign-in couldn't start: {e}"))?;
        let port = listener.local_addr().map_err(|e| format!("The sign-in couldn't start: {e}"))?.port();
        let back = format!("http://127.0.0.1:{port}");
        let (state, proof) = (random()?, random()?);
        let query = form_urlencoded::Serializer::new(String::new())
            .append_pair("client_id", &id)
            .append_pair("redirect_uri", &back)
            .append_pair("response_type", "code")
            .append_pair("scope", scope)
            .append_pair("state", &state)
            .append_pair("code_challenge", &URL_SAFE_NO_PAD.encode(sha2::Sha256::digest(proof.as_bytes())))
            .append_pair("code_challenge_method", "S256")
            // Without these Google gives a pass for one hour and nothing to renew it with.
            .append_pair("access_type", "offline")
            .append_pair("prompt", "consent select_account")
            .finish();
        Ok(SignIn { url: format!("{}?{query}", address(g, "accounts.google.com", "o/oauth2/v2/auth")), listener, back, state, proof })
    }

    /// Waits for the person to allow it; returns what new passes are asked for with. `thanks` is
    /// what the browser then shows.
    pub fn wait(&self, config: &CrawlConfig, thanks: &str, cancel: &AtomicBool) -> Result<String, String> {
        let code = self.code(thanks, cancel, Instant::now() + PATIENCE)?;
        let (id, secret) = client(&config.apis.google).ok_or(NO_CLIENT)?;
        let given = [("grant_type", "authorization_code"), ("code", &code), ("redirect_uri", &self.back), ("code_verifier", &self.proof)];
        let answer = token(&agent(config)?, &config.apis.google, &given, &id, &secret).map_err(|e| e.words())?;
        answer.field("refresh_token").as_str().map(str::to_string).ok_or_else(|| "Google gave no lasting permission. Try again.".to_string())
    }

    fn code(&self, thanks: &str, cancel: &AtomicBool, until: Instant) -> Result<String, String> {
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
    fn read(&self, browser: &mut TcpStream, thanks: &str) -> Option<Result<String, String>> {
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

    fn answer(&self, line: &str) -> Option<Result<String, String>> {
        let target = line.strip_prefix("GET ")?.split(' ').next()?;
        let query = target.split_once('?')?.1;
        let find = |name: &str| form_urlencoded::parse(query.as_bytes()).find(|(k, _)| k == name).map(|(_, v)| v.into_owned());
        if find("state")? != self.state {
            return None;
        }
        match find("code") {
            Some(code) => Some(Ok(code)),
            None => Some(Err(find("error").filter(|e| e != "access_denied").map_or_else(|| REFUSED.into(), |e| format!("{REFUSED}: {e}")))),
        }
    }
}

/// Why a question to Google failed.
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

fn token(agent: &fetch::Client, g: &GoogleAccess, given: &[(&str, &str)], id: &str, secret: &str) -> Result<Value, Trouble> {
    let mut form = form_urlencoded::Serializer::new(String::new());
    form.append_pair("client_id", id).extend_pairs(given);
    if !secret.is_empty() {
        form.append_pair("client_secret", secret);
    }
    let headers = [("Content-Type".to_string(), "application/x-www-form-urlencoded".to_string())];
    let f = fetch::post(agent, &address(g, "oauth2.googleapis.com", "token"), MAX_ANSWER, &headers, &form.finish()).map_err(|e| Trouble::Passing(e.reason))?;
    let answer: Value = serde_json::from_slice(&f.body).unwrap_or_default();
    if f.status == 200 {
        return Ok(answer);
    }
    let name = answer.field("error").as_str().unwrap_or_default();
    Err(match f.status {
        _ if name == "invalid_grant" => Trouble::Lasting(SIGNED_OUT.into()),
        500.. | 429 => Trouble::Passing(format!("{} {}", f.status, f.reason)),
        _ => Trouble::Lasting(answer.field("error_description").as_str().unwrap_or(name).to_string()),
    })
}

/// A signed-in account that Google's services are asked with.
pub(crate) struct Account {
    agent: fetch::Client,
    google: GoogleAccess,
    client: (String, String),
    refresh: String,
    /// The pass in use, and when it ends.
    pass: Mutex<Option<(String, Instant)>>,
}

impl Account {
    /// `refresh` is what [`SignIn::wait`] gave.
    pub(crate) fn new(config: &CrawlConfig, refresh: String) -> Result<Account, String> {
        let google = config.apis.google.clone();
        let client = client(&google).ok_or(NO_CLIENT)?;
        Ok(Account { agent: agent(config)?, google, client, refresh, pass: Mutex::default() })
    }

    /// The pass in use, or a new one when it ended or is the one just `refused`.
    fn pass(&self, refused: Option<&str>) -> Result<String, Trouble> {
        // Held while asking, so requests that need a pass at once ask for one together.
        let mut pass = self.pass.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((p, _)) = pass.as_ref().filter(|(p, end)| Some(p.as_str()) != refused && Instant::now() < *end) {
            return Ok(p.clone());
        }
        let given = [("grant_type", "refresh_token"), ("refresh_token", self.refresh.as_str())];
        let answer = token(&self.agent, &self.google, &given, &self.client.0, &self.client.1)?;
        let new = answer.field("access_token").as_str().ok_or_else(|| Trouble::Lasting(SIGNED_OUT.into()))?.to_string();
        let lasts = Duration::from_secs(answer.field("expires_in").as_u64().unwrap_or(3600).min(24 * 3600)).saturating_sub(EARLY);
        *pass = Some((new.clone(), Instant::now() + lasts));
        Ok(new)
    }

    /// Asks a service: `body` is sent when there is one.
    pub(crate) fn ask(&self, service: &str, path: &str, body: Option<&Value>) -> Result<Value, Trouble> {
        let url = address(&self.google, service, path);
        let once = |pass: &str| {
            let mut headers = vec![("Authorization".to_string(), format!("Bearer {pass}"))];
            match body {
                None => fetch::get(&self.agent, &url, MAX_ANSWER, &headers),
                Some(body) => {
                    headers.push(("Content-Type".into(), "application/json".into()));
                    fetch::post(&self.agent, &url, MAX_ANSWER, &headers, &body.to_string())
                }
            }
            .map_err(|e| Trouble::Passing(e.reason))
        };
        let pass = self.pass(None)?;
        let mut f = once(&pass)?;
        if f.status == 401 {
            f = once(&self.pass(Some(&pass))?)?;
        }
        read(&f)
    }
}

fn read(f: &Fetched) -> Result<Value, Trouble> {
    if let Some(why) = &f.body_error {
        return Err(Trouble::Passing(why.clone()));
    }
    let answer: Value = serde_json::from_slice(&f.body).unwrap_or_default();
    if f.status == 200 {
        return Ok(answer);
    }
    let says = requests::google_error(answer.field("error")).0.unwrap_or_else(|| format!("{} {}", f.status, f.reason));
    Err(match f.status {
        401 => Trouble::Lasting(SIGNED_OUT.into()),
        403 => Trouble::Lasting(says),
        429 => Trouble::Spent(says),
        500.. => Trouble::Passing(says),
        _ => Trouble::Question(says),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> CrawlConfig {
        let mut c = CrawlConfig::default();
        c.apis.google.client_id = "app".into();
        c
    }

    #[test]
    fn only_the_answer_to_this_sign_in_counts() {
        let s = SignIn::new(&config(), GoogleService::SearchConsole).unwrap();
        let url = url::Url::parse(&s.url).unwrap();
        let given = |name: &str| url.query_pairs().find(|(k, _)| k == name).map(|(_, v)| v.into_owned()).unwrap();
        assert_eq!(
            (given("scope"), given("redirect_uri"), given("code_challenge_method")),
            ("https://www.googleapis.com/auth/webmasters.readonly".into(), s.back.clone(), "S256".into())
        );
        assert!(given("state").len() >= 43 && given("code_challenge") != s.proof && !s.url.contains(&s.proof));
        let line = |query: &str| format!("GET /?{query} HTTP/1.1\r\n");
        assert_eq!(s.answer(&line(&format!("state={}&code=4%2Fabc", s.state))), Some(Ok("4/abc".into())));
        assert_eq!(s.answer(&line("state=other&code=abc")), None);
        assert_eq!(s.answer(&line("code=abc")), None);
        assert_eq!(s.answer("GET /favicon.ico HTTP/1.1\r\n"), None);
        assert_eq!(s.answer(&line(&format!("state={}&error=access_denied", s.state))), Some(Err(REFUSED.into())));
    }

    #[test]
    fn the_browser_is_waited_for_past_other_visitors() {
        let s = SignIn::new(&config(), GoogleService::Analytics).unwrap();
        let (back, state) = (s.back.clone(), s.state.clone());
        let visit = move |path: String| {
            let mut c = TcpStream::connect(back.trim_start_matches("http://")).unwrap();
            write!(c, "GET {path} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
            let mut text = String::new();
            let _ = c.read_to_string(&mut text);
            text
        };
        let browser = std::thread::spawn(move || (visit("/favicon.ico".into()), visit(format!("/?state={state}&code=yes"))));
        let until = Instant::now() + Duration::from_secs(20);
        assert_eq!(s.code("All <done>", &AtomicBool::new(false), until), Ok("yes".into()));
        let (other, mine) = browser.join().unwrap();
        assert!(other.starts_with("HTTP/1.1 404") && mine.contains("All &lt;done&gt;"), "{mine}");
        assert_eq!(s.code("", &AtomicBool::new(true), until), Err("Stopped".into()));
        assert_eq!(s.code("", &AtomicBool::new(false), Instant::now()), Err(TOO_LATE.into()));
    }

    #[test]
    fn signing_in_needs_an_app() {
        if !has_client() {
            assert_eq!(SignIn::new(&CrawlConfig::default(), GoogleService::Analytics).err(), Some(NO_CLIENT.into()));
        }
    }
}
