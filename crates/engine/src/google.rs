//! Signing in to a Google account in the person's own browser, and asking Google's services with it.

use std::sync::Mutex;
use std::sync::atomic::AtomicBool;

use crawlcraft_core::CrawlConfig;
use crawlcraft_core::config::{GoogleAccess, GoogleService, Pass, Secret};
use crawlcraft_core::json::Field;
use serde_json::Value;
use url::form_urlencoded;

use crate::fetch::{self, Fetched};
use crate::oauth::{self, Callback, Trouble};
use crate::requests;

/// The environment variables that name the app registered with Google.
pub const CLIENT_ID_VARIABLE: &str = "CRAWLCRAFT_GOOGLE_CLIENT_ID";
pub const CLIENT_SECRET_VARIABLE: &str = "CRAWLCRAFT_GOOGLE_CLIENT_SECRET";
/// What this version was built with, if anything.
const BUILT_IN: (Option<&str>, Option<&str>) = (option_env!("CRAWLCRAFT_GOOGLE_CLIENT_ID"), option_env!("CRAWLCRAFT_GOOGLE_CLIENT_SECRET"));

pub const NO_CLIENT: &str = "No Google client ID is set";
pub const SIGNED_OUT: &str = "Google no longer accepts this sign-in. Sign in again.";

const MAX_ANSWER: u64 = 200 * 1024 * 1024;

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
        GoogleService::Sheets => "CRAWLCRAFT_GOOGLE_SHEETS_TOKEN",
    }
}

/// Whether the environment holds a permission for `service`.
pub fn from_environment(service: GoogleService) -> bool {
    requests::key("", variable(service)).is_some()
}

pub fn not_signed_in(service: GoogleService) -> &'static str {
    match service {
        GoogleService::Analytics => "Google Analytics isn't signed in",
        GoogleService::SearchConsole => "Search Console isn't signed in",
        GoogleService::Sheets => "Google Sheets isn't signed in",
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
    oauth::address(g.endpoint.as_ref(), service, path)
}

/// A sign-in that waits for the browser.
pub struct SignIn {
    /// The page to open.
    pub url: String,
    callback: Callback,
}

impl SignIn {
    /// Gets ready to be called back with the permission for `service`.
    pub fn new(config: &CrawlConfig, service: GoogleService) -> Result<SignIn, String> {
        let scope = match service {
            GoogleService::Analytics => "https://www.googleapis.com/auth/analytics.readonly",
            GoogleService::SearchConsole => "https://www.googleapis.com/auth/webmasters.readonly",
            // Only the files CrawlCraft makes; the rest of the person's Drive stays out of reach.
            GoogleService::Sheets => "https://www.googleapis.com/auth/drive.file",
        };
        let g = &config.apis.google;
        let (id, _) = client(g).ok_or(NO_CLIENT)?;
        let callback = Callback::new("")?;
        let query = form_urlencoded::Serializer::new(String::new())
            .append_pair("client_id", &id)
            .append_pair("redirect_uri", &callback.back)
            .append_pair("response_type", "code")
            .append_pair("scope", scope)
            .append_pair("state", &callback.state)
            .append_pair("code_challenge", &callback.challenge())
            .append_pair("code_challenge_method", "S256")
            // Without these Google gives a pass for one hour and nothing to renew it with.
            .append_pair("access_type", "offline")
            .append_pair("prompt", "consent select_account")
            .finish();
        Ok(SignIn { url: format!("{}?{query}", address(g, "accounts.google.com", "o/oauth2/v2/auth")), callback })
    }

    /// Waits for the person to allow it; returns what new passes are asked for with. `thanks` is
    /// what the browser then shows.
    pub fn wait(&self, config: &CrawlConfig, thanks: &str, cancel: &AtomicBool) -> Result<String, String> {
        let code = self.callback.wait(thanks, cancel)?.code;
        let (id, secret) = client(&config.apis.google).ok_or(NO_CLIENT)?;
        let given = [("grant_type", "authorization_code"), ("code", &code), ("redirect_uri", &self.callback.back), ("code_verifier", &self.callback.proof)];
        let answer = token(&oauth::agent(config)?, &config.apis.google, &given, &id, &secret).map_err(|e| e.words())?;
        answer.field("refresh_token").as_str().map(str::to_string).ok_or_else(|| "Google gave no lasting permission. Try again.".to_string())
    }
}

fn token(agent: &fetch::Client, g: &GoogleAccess, given: &[(&str, &str)], id: &str, secret: &str) -> Result<Value, Trouble> {
    let app = [("client_id", id), ("client_secret", secret)].into_iter().filter(|(_, v)| !v.is_empty());
    let given: Vec<(&str, &str)> = app.chain(given.iter().copied()).collect();
    oauth::token(agent, &address(g, "oauth2.googleapis.com", "token"), &given, SIGNED_OUT)
}

/// A signed-in account that Google's services are asked with.
pub(crate) struct Account {
    agent: fetch::Client,
    google: GoogleAccess,
    client: (String, String),
    pass: Mutex<Pass>,
}

impl Account {
    /// `refresh` is what [`SignIn::wait`] gave.
    pub(crate) fn new(config: &CrawlConfig, refresh: String) -> Result<Account, String> {
        let google = config.apis.google.clone();
        let client = client(&google).ok_or(NO_CLIENT)?;
        Ok(Account { agent: oauth::agent(config)?, google, client, pass: Mutex::new(Pass { renewal: Secret(refresh), access: None }) })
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
        let renew = |renewal: &str| {
            let given = [("grant_type", "refresh_token"), ("refresh_token", renewal)];
            token(&self.agent, &self.google, &given, &self.client.0, &self.client.1)
        };
        read(&oauth::ask(&self.pass, SIGNED_OUT, renew, once)?)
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
    fn the_page_to_open_asks_for_one_service_and_hides_the_proof() {
        let s = SignIn::new(&config(), GoogleService::SearchConsole).unwrap();
        let url = url::Url::parse(&s.url).unwrap();
        let given = |name: &str| url.query_pairs().find(|(k, _)| k == name).map(|(_, v)| v.into_owned()).unwrap();
        assert_eq!(
            (given("scope"), given("redirect_uri"), given("code_challenge_method")),
            ("https://www.googleapis.com/auth/webmasters.readonly".into(), s.callback.back.clone(), "S256".into())
        );
        assert!(given("state").len() >= 43 && given("code_challenge") != s.callback.proof && !s.url.contains(&s.callback.proof));
    }

    #[test]
    fn signing_in_needs_an_app() {
        if !has_client() {
            assert_eq!(SignIn::new(&CrawlConfig::default(), GoogleService::Analytics).err(), Some(NO_CLIENT.into()));
        }
    }
}
