//! Answering prompts with the person's ChatGPT plan instead of an API key, through OpenAI's "Sign in with ChatGPT" for
//! open-source apps: the person allows it in the browser, and requests go to the Responses API with the pass that gives.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use aws_lc_rs::signature::{RSA_PKCS1_2048_8192_SHA256, RsaPublicKeyComponents};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use crawlcraft_core::CrawlConfig;
use crawlcraft_core::ai::Answer;
use crawlcraft_core::config::{ChatGptAccess, ChatGptAccount, Pass};
use crawlcraft_core::json::Field;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use url::form_urlencoded;

use crate::fetch::{self, Fetched};
use crate::oauth::{self, Callback, Came, Trouble};
use crate::requests::Verdict;

/// Where the person sees how much of the plan is used and sets how much of it this app may use.
pub const USAGE: &str = "https://chatgpt.com/settings/usage";
pub const NOT_SIGNED_IN: &str = "ChatGPT isn't signed in";
pub const SIGNED_OUT: &str = "ChatGPT no longer accepts this sign-in. Sign in again.";
/// OpenAI gives no reason for it. A free account is the usual one: its plan can't be used in other apps.
pub const NOT_COMPLETED: &str = "ChatGPT didn't complete the sign-in. It needs an account with a paid plan; if yours has one, try again.";
pub const NOT_ALLOWED: &str = "CrawlCraft wasn't allowed to use the ChatGPT plan";
const NO_MODEL: &str = "Choose the model that answers";
const NOT_ISSUED: &str = "ChatGPT didn't register this app. Try again.";
const UNPROVEN: &str = "The answer to the sign-in couldn't be verified";
const NOT_TOLD: &str = "You are signed out here, but ChatGPT couldn't be told. Disconnect CrawlCraft in ChatGPT's settings.";
const LIMIT: &str = "The limit of the ChatGPT plan, or the part of it CrawlCraft may use, is reached";
const NOT_ELIGIBLE: &str = "This ChatGPT account can't use its plan in other apps";
const BROKEN_OFF: &str = "The answer broke off";

const ISSUER: &str = "https://auth.openai.com";
const SIGN_IN: &str = "auth.openai.com";
const API: &str = "api.openai.com";
/// What the passes are for.
const RESOURCE: &str = "https://api.openai.com/v1";
/// Stands for an app that isn't registered yet; the sign-in registers it.
const UNREGISTERED: &str = "dynamic_agent_client";
/// The permission to use the plan.
const PLAN: &str = "chatgpt.tokens.use.direct";
const MAX_ANSWER: u64 = 50 * 1024 * 1024;
/// How far this computer's clock may be off, in seconds.
const CLOCK: i64 = 300;

/// What this installation is known by at OpenAI. Kept between runs, so signing in again doesn't register another app;
/// nothing in it lets anyone in.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Registration {
    /// This installation.
    pub host: String,
    /// The app as the account knows it; empty until the first sign-in.
    pub client_id: String,
    /// The account it was registered for.
    pub subject: String,
    /// The plan wasn't allowed the last time, so the person has to be asked anew.
    pub declined: bool,
}

impl Registration {
    /// With a name for this installation, which must be kept before the first sign-in.
    pub fn named(mut self) -> Result<Registration, String> {
        if self.host.is_empty() {
            let mut b = oauth::random::<16>()?;
            // Marks it as a random UUID (version 4).
            (b[6], b[8]) = (b[6] & 0x0f | 0x40, b[8] & 0x3f | 0x80);
            let hex: Vec<String> = b.iter().map(|b| format!("{b:02x}")).collect();
            let part = |r: std::ops::Range<usize>| hex.get(r).unwrap_or_default().concat();
            self.host = format!("urn:uuid:{}-{}-{}-{}-{}", part(0..4), part(4..6), part(6..8), part(8..10), part(10..16));
        }
        Ok(self)
    }

    /// For signing in to another account: only the installation stays.
    pub fn without_account(self) -> Registration {
        Registration { host: self.host, ..Registration::default() }
    }
}

/// A model the plan offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Model {
    pub id: String,
    pub name: String,
}

/// What a sign-in gave.
#[derive(Debug)]
pub struct SignedIn {
    pub account: ChatGptAccount,
    pub models: Vec<Model>,
}

/// A sign-in that waits for the browser.
pub struct SignIn {
    /// The page to open.
    pub url: String,
    callback: Callback,
    nonce: String,
    known: Registration,
}

impl SignIn {
    /// Gets ready to be called back. `known` must be [`Registration::named`].
    pub fn new(config: &CrawlConfig, known: Registration) -> Result<SignIn, String> {
        // Only the port may differ from the first sign-in's address.
        let (callback, nonce) = (Callback::new("/auth/callback")?, oauth::word()?);
        let mut query = form_urlencoded::Serializer::new(String::new());
        match known.client_id.as_str() {
            "" => query.append_pair("client_id", UNREGISTERED).append_pair("agent_name_hint", "CrawlCraft"),
            id => query.append_pair("client_id", id),
        };
        query
            .append_pair("ext_agent_host_id", &known.host)
            .append_pair("response_type", "code")
            .append_pair("redirect_uri", &callback.back)
            .append_pair("scope", &format!("openid profile email offline_access resource.invoke {PLAN}"))
            .append_pair("resource", RESOURCE)
            .append_pair("state", &callback.state)
            .append_pair("nonce", &nonce)
            .append_pair("code_challenge_method", "S256")
            .append_pair("code_challenge", &callback.challenge());
        if known.declined {
            query.append_pair("prompt", "consent");
        }
        let url = format!("{}?{}", oauth::address(config.apis.chatgpt.endpoint.as_ref(), SIGN_IN, "api/accounts/authorize"), query.finish());
        Ok(SignIn { url, callback, nonce, known })
    }

    /// Waits for the person to allow it. `thanks` is what the browser then shows. The registration is to be kept even
    /// when the rest failed.
    pub fn wait(self, config: &CrawlConfig, thanks: &str, cancel: &AtomicBool) -> (Registration, Result<SignedIn, String>) {
        let mut now = self.known.clone();
        let got = self.callback.wait(thanks, cancel).and_then(|came| self.finish(config, &came, &mut now));
        (now, got)
    }

    fn finish(&self, config: &CrawlConfig, came: &Came, now: &mut Registration) -> Result<SignedIn, String> {
        if came.get("iss").is_some_and(|iss| iss != ISSUER) {
            return Err(UNPROVEN.into());
        }
        let given = came.get("client_id").filter(|id| !id.is_empty() && *id != UNREGISTERED);
        now.client_id = match (self.known.client_id.as_str(), given) {
            ("", None) => return Err(NOT_ISSUED.into()),
            ("", Some(new)) => new.to_string(),
            (known, Some(other)) if known != other => return Err(UNPROVEN.into()),
            (known, _) => known.to_string(),
        };
        let (agent, access) = (oauth::agent(config)?, &config.apis.chatgpt);
        let form = [
            ("grant_type", "authorization_code"),
            ("client_id", &now.client_id),
            ("code", &came.code),
            ("code_verifier", &self.callback.proof),
            ("redirect_uri", &self.callback.back),
            ("resource", RESOURCE),
        ];
        let answer = oauth::token(&agent, &token_address(access), &form, NOT_COMPLETED).map_err(Trouble::words)?;
        let keys = fetch::get(&agent, &oauth::address(access.endpoint.as_ref(), SIGN_IN, ".well-known/jwks.json"), MAX_ANSWER, &[]).map_err(|e| e.reason)?;
        let keys: Value = serde_json::from_slice(&keys.body).unwrap_or_default();
        let token = answer.field("id_token").as_str().unwrap_or_default();
        let who = identity(token, &keys, &now.client_id, &self.nonce, chrono::Utc::now().timestamp()).ok_or(UNPROVEN)?;
        if !now.subject.is_empty() && now.subject != who.subject {
            return Err("This is another ChatGPT account than the one CrawlCraft was registered for".into());
        }
        now.subject = who.subject;
        now.declined = !answer.field("scope").as_str().unwrap_or_default().split(' ').any(|s| s == PLAN);
        if now.declined {
            return Err(NOT_ALLOWED.into());
        }
        let mut pass = Pass::default();
        if oauth::accept(&mut pass, &answer).is_none() || pass.renewal.0.is_empty() {
            return Err(UNPROVEN.into());
        }
        let account = ChatGptAccount { client_id: now.client_id.clone(), email: who.email, pass: Arc::new(Mutex::new(pass)) };
        let models = list(&agent, &ChatGptAccess { account: Some(account.clone()), ..access.clone() })?;
        Ok(SignedIn { account, models })
    }
}

fn token_address(access: &ChatGptAccess) -> String {
    oauth::address(access.endpoint.as_ref(), SIGN_IN, "api/accounts/oauth/token")
}

struct Who {
    subject: String,
    email: String,
}

/// Whose `token` it is, if OpenAI signed it for this app and this sign-in.
fn identity(token: &str, keys: &Value, client_id: &str, nonce: &str, now: i64) -> Option<Who> {
    let (signed, signature) = token.rsplit_once('.')?;
    let (head, claims) = signed.split_once('.')?;
    let part = |text: &str| URL_SAFE_NO_PAD.decode(text).ok();
    let read = |text: &str| serde_json::from_slice::<Value>(&part(text)?).ok();
    let (head, claims) = (read(head)?, read(claims)?);
    let key = keys.field("keys").as_array()?.iter().find(|k| k.field("kid") == head.field("kid") && k.field("kty") == "RSA")?;
    let number = |name: &str| part(key.field(name).as_str()?);
    let key = RsaPublicKeyComponents { n: number("n")?, e: number("e")? };
    if head.field("alg") != "RS256" || key.verify(&RSA_PKCS1_2048_8192_SHA256, signed.as_bytes(), &part(signature)?).is_err() {
        return None;
    }
    let audience = claims.field("aud");
    let for_us = audience == client_id || audience.as_array().is_some_and(|a| a.iter().any(|a| a == client_id));
    let lasts = claims.field("exp").as_i64()? + CLOCK > now;
    if !for_us || !lasts || claims.field("iss") != ISSUER || claims.field("nonce") != nonce {
        return None;
    }
    let text = |name: &str| claims.field(name).as_str().unwrap_or_default().to_string();
    Some(Who { subject: text("sub"), email: text("email") }).filter(|w| !w.subject.is_empty())
}

/// Why the plan can't be asked; none when it can.
pub(crate) fn not_ready(config: &CrawlConfig) -> Option<String> {
    let why = match &config.apis.chatgpt.account {
        None => NOT_SIGNED_IN,
        Some(_) if config.ai.openai.plan_model.trim().is_empty() => NO_MODEL,
        Some(_) => return None,
    };
    Some(why.into())
}

/// Asks OpenAI with the account's pass: `body` is sent when there is one.
pub(crate) fn ask(agent: &fetch::Client, access: &ChatGptAccess, path: &str, body: Option<&Value>) -> Result<Fetched, Trouble> {
    let account = access.account.as_ref().ok_or_else(|| Trouble::Lasting(NOT_SIGNED_IN.into()))?;
    let url = oauth::address(access.endpoint.as_ref(), API, path);
    let renew = |renewal: &str| {
        let form = [("grant_type", "refresh_token"), ("client_id", account.client_id.as_str()), ("refresh_token", renewal), ("resource", RESOURCE)];
        oauth::token(agent, &token_address(access), &form, SIGNED_OUT)
    };
    let once = |pass: &str| {
        let mut headers = vec![("Authorization".to_string(), format!("Bearer {pass}"))];
        match body {
            None => fetch::get(agent, &url, MAX_ANSWER, &headers),
            Some(body) => {
                headers.extend([("Content-Type".into(), "application/json".into()), ("Accept".into(), "text/event-stream".into())]);
                fetch::post(agent, &url, MAX_ANSWER, &headers, &body.to_string())
            }
        }
        .map_err(|e| Trouble::Passing(e.reason))
    };
    oauth::ask(&account.pass, SIGNED_OUT, renew, once)
}

/// The models the plan offers, the best suited first. Blocks until they're here.
pub fn models(config: &CrawlConfig) -> Result<Vec<Model>, String> {
    list(&oauth::agent(config)?, &config.apis.chatgpt)
}

fn list(agent: &fetch::Client, access: &ChatGptAccess) -> Result<Vec<Model>, String> {
    let f = ask(agent, access, "v1/models", None).map_err(Trouble::words)?;
    if f.status != 200 {
        return match verdict(&f, Duration::ZERO) {
            Verdict::Halt(why) | Verdict::Later(why, _) | Verdict::Failed(why) => Err(why),
            Verdict::Done(_) => Err(BROKEN_OFF.into()),
        };
    }
    let v: Value = serde_json::from_slice(&f.body).unwrap_or_default();
    let model = |m: &Value| {
        let id = m.field("slug").as_str().filter(|_| m.field("visibility") == "list")?;
        Some(Model { id: id.into(), name: m.field("display_name").as_str().unwrap_or(id).into() })
    };
    let models: Vec<Model> = v.field("models").as_array().into_iter().flatten().filter_map(model).collect();
    if models.is_empty() { Err("The ChatGPT plan offers no models".into()) } else { Ok(models) }
}

/// Ends the sign-in at OpenAI too. Blocks until that is through.
pub fn sign_out(config: &CrawlConfig, account: &ChatGptAccount) -> Result<(), String> {
    let agent = oauth::agent(config)?;
    let url = oauth::address(config.apis.chatgpt.endpoint.as_ref(), SIGN_IN, "api/accounts/oauth/revoke");
    // Taken out, so nothing under way can renew it meanwhile.
    let pass = std::mem::take(&mut *account.pass.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
    let form = [("token", pass.renewal.0.as_str()), ("token_type_hint", "refresh_token"), ("client_id", account.client_id.as_str())];
    for wait in [0, 1, 3] {
        std::thread::sleep(Duration::from_secs(wait));
        match oauth::form(&agent, &url, &form) {
            Ok(f) if f.status == 200 => return Ok(()),
            Ok(f) if f.status < 500 => break,
            _ => {}
        }
    }
    Err(NOT_TOLD.into())
}

/// A picture's format and its bytes in Base64, as a request holds them.
pub(crate) type Shown<'a> = (&'a str, &'a str);

/// The body of a request for an answer in words.
pub(crate) fn request(model: &str, system: Option<&str>, message: &str, picture: Option<Shown<'_>>) -> Value {
    let words = (!message.trim().is_empty() || picture.is_none()).then(|| json!({"type": "input_text", "text": message}));
    let picture = picture.map(|(kind, base64)| json!({"type": "input_image", "image_url": format!("data:{kind};base64,{base64}")}));
    let content: Vec<Value> = picture.into_iter().chain(words).collect();
    let mut body = json!({"model": model, "input": [{"role": "user", "content": content}], "store": false, "stream": true});
    if let (Some(system), Some(map)) = (system, body.as_object_mut()) {
        map.insert("instructions".into(), system.into());
    }
    body
}

/// What to make of an answer; `pause` is how long it asks to hold off.
pub(crate) fn verdict(f: &Fetched, pause: Duration) -> Verdict<Answer, String> {
    if let Some(e) = &f.body_error {
        return Verdict::Later(e.clone(), Duration::ZERO);
    }
    if f.status == 200 {
        return match read(&f.body) {
            Ok(text) => Verdict::Done(Answer::Text(text)),
            Err(error) => judge(200, &error, String::new(), pause),
        };
    }
    let v: Value = serde_json::from_slice(&f.body).unwrap_or_default();
    // Refused before the API itself was reached, it has only a line of text.
    let error = if v.field("detail").is_string() { json!({"message": v.field("detail")}) } else { v.field("error").clone() };
    judge(f.status, &error, format!("{} {}", f.status, f.reason), pause)
}

fn judge(status: u16, error: &Value, otherwise: String, pause: Duration) -> Verdict<Answer, String> {
    let says = error.field("message").as_str().or_else(|| error.as_str()).map_or(otherwise, str::to_string);
    match error.field("code").as_str().unwrap_or_default() {
        "subscription_sharing_usage_limit_exceeded" => Verdict::Halt(LIMIT.into()),
        "subscription_sharing_user_not_eligible" => Verdict::Halt(NOT_ELIGIBLE.into()),
        "subscription_sharing_usage_unavailable" | "subscription_sharing_user_unavailable" | "server_error" | "rate_limit_exceeded" | BROKEN_OFF => {
            Verdict::Later(says, pause)
        }
        _ => match status {
            401 | 403 => Verdict::Halt(says),
            429 => Verdict::Later(says, pause),
            500.. => Verdict::Later(says, Duration::ZERO),
            _ => Verdict::Failed(says),
        },
    }
}

/// The words of an answer that came as a stream of events, or the error in it.
fn read(body: &[u8]) -> Result<String, Value> {
    let failed = |why: String| json!({"message": why});
    let (mut said, mut whole, mut refused) = (String::new(), String::new(), String::new());
    for line in String::from_utf8_lossy(body).lines() {
        let Some(event) = line.strip_prefix("data:").and_then(|d| serde_json::from_str::<Value>(d.trim()).ok()) else { continue };
        match event.field("type").as_str().unwrap_or_default() {
            "response.output_text.delta" => said.push_str(event.field("delta").as_str().unwrap_or_default()),
            "response.output_item.done" => {
                let item = event.field("item");
                // What the model says on the way isn't the answer.
                for part in item.field("content").as_array().into_iter().flatten().filter(|_| item.field("phase") != "commentary") {
                    whole.push_str(part.field("text").as_str().unwrap_or_default());
                    refused.push_str(part.field("refusal").as_str().unwrap_or_default());
                }
            }
            "response.completed" => {
                let text = if whole.trim().is_empty() { said.trim() } else { whole.trim() };
                return match (refused.is_empty(), text) {
                    (false, _) => Err(failed(format!("The model refused: {refused}"))),
                    (true, "") => Err(failed("The answer is empty".into())),
                    (true, text) => Ok(text.to_string()),
                };
            }
            "response.incomplete" => {
                let why = event.field("response").field("incomplete_details").field("reason").as_str().unwrap_or_default();
                return Err(failed(if why == "max_output_tokens" { crate::ai::CUT_OFF.into() } else { format!("{BROKEN_OFF}: {why}") }));
            }
            "response.failed" => return Err(event.field("response").field("error").clone()),
            "error" => return Err(if event.field("error").is_object() { event.field("error").clone() } else { event }),
            _ => {}
        }
    }
    Err(json!({"code": BROKEN_OFF, "message": BROKEN_OFF}))
}

#[cfg(test)]
mod tests {
    use aws_lc_rs::rsa::{KeyPair, KeySize};
    use aws_lc_rs::signature::{KeyPair as _, RSA_PKCS1_SHA256};

    use super::*;

    const NOW: i64 = 1_790_000_000;

    /// A token with `claims` signed by `key`, and the list its public half is in.
    fn signed(key: &KeyPair, claims: &Value) -> (String, Value) {
        let part = |v: &Value| URL_SAFE_NO_PAD.encode(v.to_string());
        let text = format!("{}.{}", part(&json!({"alg": "RS256", "kid": "k"})), part(claims));
        let mut signature = vec![0; key.public_modulus_len()];
        key.sign(&RSA_PKCS1_SHA256, &aws_lc_rs::rand::SystemRandom::new(), text.as_bytes(), &mut signature).unwrap();
        let public = key.public_key();
        let (n, e) = (public.modulus().big_endian_without_leading_zero().to_vec(), public.exponent().big_endian_without_leading_zero().to_vec());
        let keys = json!({"keys": [{"kty": "RSA", "kid": "k", "n": URL_SAFE_NO_PAD.encode(n), "e": URL_SAFE_NO_PAD.encode(e)}]});
        (format!("{text}.{}", URL_SAFE_NO_PAD.encode(signature)), keys)
    }

    #[test]
    fn only_a_token_openai_signed_for_this_sign_in_names_the_account() {
        let (key, other) = (KeyPair::generate(KeySize::Rsa2048).unwrap(), KeyPair::generate(KeySize::Rsa2048).unwrap());
        let good = json!({"iss": ISSUER, "aud": "app", "exp": NOW + 60, "nonce": "n", "sub": "me", "email": "me@a.test"});
        let (token, keys) = signed(&key, &good);
        let who = |token: &str, keys: &Value| identity(token, keys, "app", "n", NOW).map(|w| (w.subject, w.email));
        assert_eq!(who(&token, &keys), Some(("me".into(), "me@a.test".into())));
        assert_eq!(who(&token, &signed(&other, &good).1), None, "signed by someone else");
        assert_eq!(who(&token, &json!({})), None);
        assert_eq!(who("", &keys), None);
        for (name, wrong) in [("iss", json!("https://a.test")), ("aud", json!("b")), ("exp", json!(NOW - 3600)), ("nonce", json!("m")), ("sub", json!(""))] {
            let mut claims = good.clone();
            claims[name] = wrong;
            assert_eq!(who(&signed(&key, &claims).0, &keys), None, "{name}");
        }
        let (head, rest) = token.split_once('.').unwrap();
        let signature = rest.split_once('.').unwrap().1;
        let forged = URL_SAFE_NO_PAD.encode(json!({"iss": ISSUER, "aud": "app", "exp": NOW + 60, "nonce": "n", "sub": "you"}).to_string());
        assert_eq!(who(&format!("{head}.{forged}.{signature}"), &keys), None, "changed after it was signed");
    }

    #[test]
    fn an_installation_is_registered_once() {
        let query = |known: Registration| {
            let url = url::Url::parse(&SignIn::new(&CrawlConfig::default(), known).unwrap().url).unwrap();
            assert!(url.as_str().starts_with("https://auth.openai.com/api/accounts/authorize?"));
            url.query_pairs().into_owned().collect::<std::collections::HashMap<_, _>>()
        };
        let new = Registration::default().named().unwrap();
        assert_eq!((new.host.len(), new.host.as_bytes()[23], new.clone().named().unwrap()), ("urn:uuid:".len() + 36, b'4', new.clone()));
        let first = query(new.clone());
        assert_eq!((first["client_id"].as_str(), first["agent_name_hint"].as_str(), &first["ext_agent_host_id"]), (UNREGISTERED, "CrawlCraft", &new.host));
        assert!(first["redirect_uri"].starts_with("http://127.0.0.1:") && first["redirect_uri"].ends_with("/auth/callback"));
        assert!(first["scope"].contains(PLAN) && !first.contains_key("prompt"));
        let again = query(Registration { client_id: "mine".into(), declined: true, ..new.clone() });
        assert_eq!((again["client_id"].as_str(), again["prompt"].as_str(), again.contains_key("agent_name_hint")), ("mine", "consent", false));
        assert_eq!(Registration { client_id: "mine".into(), subject: "me".into(), declined: true, ..new.clone() }.without_account(), new);
    }

    fn stream(events: &[Value]) -> Fetched {
        let body = events.iter().map(|e| format!("event: x\ndata: {e}\n\n")).collect::<String>().into_bytes();
        answer(200, body)
    }

    fn answer(status: u16, body: Vec<u8>) -> Fetched {
        Fetched {
            status,
            reason: "Reason".into(),
            headers: Vec::new(),
            asked: Vec::new(),
            body,
            transferred: 0,
            body_error: None,
            too_large: false,
            elapsed_ms: 0,
            http_version: String::new(),
        }
    }

    #[test]
    fn an_answer_counts_only_when_it_is_complete() {
        let pause = Duration::from_secs(20);
        let of = |events: &[Value]| verdict(&stream(events), pause);
        let (delta, done) = (json!({"type": "response.output_text.delta", "delta": "Hi "}), json!({"type": "response.completed"}));
        let item = |phase: &str, text: &str| json!({"type": "response.output_item.done", "item": {"phase": phase, "content": [{"type": "output_text", "text": text}]}});
        assert_eq!(of(&[delta.clone(), done.clone()]), Verdict::Done(Answer::Text("Hi".into())));
        assert_eq!(of(&[delta.clone(), item("commentary", "Hm"), item("final_answer", "Yes"), done.clone()]), Verdict::Done(Answer::Text("Yes".into())));
        assert_eq!(of(std::slice::from_ref(&delta)), Verdict::Later(BROKEN_OFF.into(), pause));
        assert!(matches!(of(&[done]), Verdict::Failed(_)), "nothing was said");
        let cut = json!({"type": "response.incomplete", "response": {"incomplete_details": {"reason": "max_output_tokens"}}});
        assert_eq!(of(&[delta, cut]), Verdict::Failed(crate::ai::CUT_OFF.into()));
        let failed = |code: &str| json!({"type": "response.failed", "response": {"error": {"code": code, "message": "m"}}});
        assert_eq!(of(&[failed("subscription_sharing_usage_limit_exceeded")]), Verdict::Halt(LIMIT.into()), "it can come once the answer has begun");
        assert_eq!(of(&[failed("subscription_sharing_usage_unavailable")]), Verdict::Later("m".into(), pause));
    }

    #[test]
    fn an_error_says_whether_anything_else_would_fare_better() {
        let of = |status: u16, body: Value| verdict(&answer(status, body.to_string().into_bytes()), Duration::ZERO);
        let error = |code: &str| json!({"error": {"code": code, "message": "m"}});
        assert_eq!(of(429, error("subscription_sharing_usage_limit_exceeded")), Verdict::Halt(LIMIT.into()));
        assert_eq!(of(403, error("subscription_sharing_user_not_eligible")), Verdict::Halt(NOT_ELIGIBLE.into()));
        assert_eq!(of(400, error("subscription_sharing_unsupported_capability")), Verdict::Failed("m".into()));
        assert_eq!(of(403, json!({"detail": "Not here"})), Verdict::Halt("Not here".into()));
        assert_eq!(of(503, json!({"detail": "Busy"})), Verdict::Later("Busy".into(), Duration::ZERO));
        assert_eq!(of(502, json!("<html>")), Verdict::Later("502 Reason".into(), Duration::ZERO));
    }

    #[test]
    fn a_request_keeps_to_what_a_plan_answers() {
        let v = request("m", Some("Be brief"), "Hi", Some(("image/png", "QUJD")));
        assert_eq!((&v["model"], &v["store"], &v["stream"], &v["instructions"]), (&json!("m"), &json!(false), &json!(true), &json!("Be brief")));
        let content = &v["input"][0]["content"];
        assert_eq!((&content[0]["image_url"], &content[1]["text"]), (&json!("data:image/png;base64,QUJD"), &json!("Hi")));
        let v = request("m", None, "Hi", None);
        assert_eq!((v.get("instructions"), v["input"][0]["content"].as_array().map(Vec::len)), (None, Some(1)));
        assert_eq!(request("m", None, "", Some(("image/png", "QUJD")))["input"][0]["content"].as_array().map(Vec::len), Some(1));
    }
}
