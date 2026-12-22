//! Running the person's prompts on crawled pages through an AI provider: OpenAI (and services that
//! speak its language), Gemini, Anthropic or Ollama.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use crawlcraft_core::ai::{Answer, Connection, Kind, Prompt, Provider, plan_refuses};
use crawlcraft_core::config::{ChatGptAccess, ContentArea};
use crawlcraft_core::json::Field;
use crawlcraft_core::{CrawlConfig, PageRecord, image_size, segments};
use serde_json::{Value, json};

use crate::chatgpt;
use crate::commands::Command;
use crate::fetch::{self, Fetched};
use crate::plan_tools::{self, Runner};
use crate::requests::{self, Api, Progress, Queue, google_error};
use crate::session::{Session, Shared, lock};

const ANTHROPIC_VERSION: &str = "2026-10-21";
const MAX_ANSWER: u64 = 50 * 1024 * 1024;
/// The pause when a provider says "too many requests" but not for how long.
const PAUSE: Duration = Duration::from_secs(20);
/// The longest pause taken at a provider's word.
const LONGEST_PAUSE: Duration = Duration::from_secs(300);
/// No provider is asked more often than this a minute, whatever it allows.
const FASTEST: u32 = 4000;
const NO_PICTURE: &str = "The answer holds no image";
const NO_SOUND: &str = "The answer holds no sound";
pub(crate) const CUT_OFF: &str = "The answer was cut off at the most tokens allowed";

/// A page and the name of the prompt to run on it.
pub(crate) type Job = (String, String);

/// One queue for each provider, so none waits for another.
#[derive(Default)]
pub(crate) struct Queues([Queue<Job>; 4]);

impl Queues {
    pub(crate) fn all(&mut self) -> impl Iterator<Item = &mut Queue<Job>> {
        self.0.iter_mut()
    }

    pub(crate) fn idle(&self) -> bool {
        self.0.iter().all(Queue::idle)
    }

    fn of(&mut self, p: Provider) -> &mut Queue<Job> {
        let [openai, gemini, anthropic, ollama] = &mut self.0;
        match p {
            Provider::OpenAi => openai,
            Provider::Gemini => gemini,
            Provider::Anthropic => anthropic,
            Provider::Ollama => ollama,
        }
    }
}

/// Whether `p` is meant for `r`: a URL of its type that answered with success, in the prompt's segment.
fn suits(p: &Prompt, r: &PageRecord, config: &CrawlConfig) -> bool {
    let page = r.internal && p.content.is(r) && (200..300).contains(&r.status_code);
    let in_segment = || {
        let s = config.segments.iter().find(|s| s.name.trim() == p.segment);
        s.is_some_and(|s| segments::holds(s, r, &segments::basis(config), &config.thresholds) == Some(true))
    };
    page && (p.segment.is_empty() || in_segment())
}

/// Takes a page the crawl has just finished.
pub(crate) fn offer(s: &mut Shared, r: &PageRecord, config: &CrawlConfig) {
    for p in &config.ai.prompts {
        if s.ai.of(p.provider).every_page && suits(p, r, config) {
            s.ai.of(p.provider).add((r.address.clone(), p.name.clone()));
        }
    }
}

/// The key to send. The one in the environment only goes to the provider itself: a configuration
/// that names another server must not get hold of it.
pub fn key(config: &CrawlConfig, p: Provider) -> Option<String> {
    let entered = config.apis.ai_keys.get(&p).map(|k| k.0.as_str()).unwrap_or_default();
    let own = config.ai.of(p).server.trim().is_empty();
    match p.key_variable().filter(|_| own) {
        Some(name) => requests::key(entered, name),
        None => Some(entered.trim().to_string()).filter(|k| !k.is_empty()),
    }
}

/// Why `p` can't be asked; none when it can.
pub fn not_ready(config: &CrawlConfig, p: Provider) -> Option<String> {
    if config.ai.on_plan(p) {
        return if p == Provider::OpenAi { chatgpt::not_ready(config) } else { plan_tools::not_ready(config, p) };
    }
    let elsewhere = !config.ai.of(p).server.trim().is_empty();
    let needs_key = p.key_variable().is_some() && !elsewhere && config.ai.of(p).headers.is_empty();
    (needs_key && key(config, p).is_none()).then(|| format!("No API key is set: {}", p.label()))
}

/// Whether the prompts of `p` run: it is switched on and has what it needs.
pub fn connected(config: &CrawlConfig, p: Provider) -> bool {
    config.ai.of(p).enabled && not_ready(config, p).is_none()
}

/// The providers with prompts to ask now, or why there are none.
fn to_ask(config: &CrawlConfig) -> Result<Vec<Provider>, String> {
    let used: Vec<Provider> = Provider::ALL.into_iter().filter(|p| config.ai.prompts_of(*p).next().is_some()).collect();
    let first = *used.first().ok_or("No AI prompts are set up")?;
    let on: Vec<Provider> = used.iter().copied().filter(|p| connected(config, *p)).collect();
    if on.is_empty() {
        let switched_on = used.iter().copied().find(|p| config.ai.of(*p).enabled);
        return Err(switched_on.and_then(|p| not_ready(config, p)).unwrap_or_else(|| format!("Not connected: {}", first.label())));
    }
    Ok(on)
}

/// A picture as requests hold it.
struct Picture {
    media_type: &'static str,
    base64: String,
}

/// What answers with the person's subscription.
enum Plan {
    ChatGpt(ChatGptAccess),
    Tool(Runner),
}

impl Plan {
    fn new(config: &CrawlConfig, p: Provider) -> Option<Plan> {
        config.ai.on_plan(p).then(|| Runner::new(config, p).map_or_else(|| Plan::ChatGpt(config.apis.chatgpt.clone()), Plan::Tool))
    }
}

/// A connection to one provider.
struct Asker {
    agent: Result<fetch::Client, String>,
    provider: Provider,
    key: Option<String>,
    /// Answers instead of the key.
    plan: Option<Plan>,
    not_ready: Option<String>,
    settings: Connection,
    prompts: Vec<Prompt>,
    area: ContentArea,
    /// Requests a minute, as set or as the answers allow.
    pace: AtomicU32,
    /// How the crawl reaches the site, for its pictures; the connection is made for the first one.
    site: CrawlConfig,
    site_agent: OnceLock<Result<fetch::Client, String>>,
}

type Verdict = requests::Verdict<Answer, String>;

impl Asker {
    fn new(config: &CrawlConfig, provider: Provider) -> Asker {
        let settings = config.ai.of(provider).clone();
        // Only how to reach the network is taken from the crawl's settings: its user-agent, headers
        // and sign-ins are for the site.
        let own = CrawlConfig { response_timeout_secs: settings.timeout_secs.max(1), system: config.system.clone(), ..CrawlConfig::default() };
        Asker {
            agent: fetch::agent(&own),
            provider,
            key: key(config, provider),
            plan: Plan::new(config, provider),
            not_ready: not_ready(config, provider),
            pace: AtomicU32::new(settings.per_minute),
            settings,
            prompts: config.ai.prompts_of(provider).cloned().collect(),
            area: config.content_area.cleaned(),
            site: config.clone(),
            site_agent: OnceLock::new(),
        }
    }

    fn url(&self, own: &str, set: &str) -> String {
        let pick = |set: &str, own: &str| if set.trim().is_empty() { own.to_string() } else { set.trim().to_string() };
        let server = pick(&self.settings.server, self.provider.server());
        format!("{}/{}", server.trim_end_matches('/'), pick(set, own).trim_start_matches('/'))
    }

    fn headers(&self) -> Vec<(String, String)> {
        let h = |k: &str, v: String| (k.to_string(), v);
        let mut out = vec![h("Content-Type", "application/json".into())];
        let key = self.key.clone();
        match self.provider {
            Provider::OpenAi if !self.settings.headers.is_empty() => out.extend(self.settings.headers.iter().cloned()),
            Provider::OpenAi | Provider::Ollama => out.extend(key.map(|k| h("Authorization", format!("Bearer {k}")))),
            Provider::Gemini => out.extend(key.map(|k| h("X-Goog-Api-Key", k))),
            Provider::Anthropic => {
                out.push(h("anthropic-version", ANTHROPIC_VERSION.into()));
                out.extend(key.map(|k| h("x-api-key", k)));
            }
        }
        out
    }

    /// Fetches the picture at `url` from the site: a crawl doesn't keep them.
    fn picture(&self, url: &str) -> Result<Picture, String> {
        let agent = self.site_agent.get_or_init(|| fetch::agent(&self.site)).as_ref().map_err(String::clone)?;
        let (_, f) = crate::download::follow(agent, url, &self.site).map_err(|e| format!("The image couldn't be loaded: {e}"))?;
        let media_type = image_size::media_type(&f.body)
            .ok_or_else(|| format!("Only PNG, JPEG, GIF and WebP images can be sent: {}", header(&f, "content-type").unwrap_or("?")))?;
        Ok(Picture { media_type, base64: STANDARD.encode(&f.body) })
    }

    /// Runs a prompt on `url`, with its picture when the prompt sends it.
    fn send(&self, p: &Prompt, url: &str, message: &str, cancel: &AtomicBool) -> Verdict {
        match p.sends_image().then(|| self.picture(url)).transpose() {
            Ok(picture) => self.run(p, message, picture.as_ref(), cancel),
            Err(why) => Verdict::Failed(why),
        }
    }

    /// Where a prompt goes, and the request's body with the prompt's extra parameters in it; a ChatGPT plan has one
    /// place for all.
    fn request(&self, p: &Prompt, message: &str, picture: Option<&Picture>) -> (String, Value) {
        let model = p.model.trim();
        let system = Some(self.settings.system_prompt.trim()).filter(|s| !s.is_empty());
        let paths = &self.settings.paths;
        // The words and the picture, as OpenAI takes them; the words alone stay a plain text.
        let openai = || match picture {
            Some(x) => {
                let shown = json!({"type": "image_url", "image_url": {"url": format!("data:{};base64,{}", x.media_type, x.base64)}});
                with_words(json!({"type": "text", "text": message}), message, shown)
            }
            None => message.into(),
        };
        let (url, mut body, extras) = match (self.provider, p.kind) {
            _ if self.plan.is_some() => {
                let shown = picture.map(|x| (x.media_type, x.base64.as_str()));
                (String::new(), chatgpt::request(self.settings.plan_model.trim(), system, message, shown), "")
            }
            (Provider::OpenAi, Kind::Embeddings) => {
                (self.url("v1/embeddings", &paths.embeddings), json!({"model": model, "input": message, "encoding_format": "float"}), "")
            }
            (Provider::OpenAi, Kind::Moderation) => (self.url("v1/moderations", &paths.moderation), json!({"model": model, "input": openai()}), ""),
            (Provider::OpenAi, Kind::Text) => {
                let said = |role: &str, content: Value| json!({"role": role, "content": content});
                let messages: Vec<Value> = system.map(|s| said("system", s.into())).into_iter().chain([said("user", openai())]).collect();
                (self.url("v1/chat/completions", &paths.text), json!({"model": model, "messages": messages}), "")
            }
            (Provider::OpenAi, Kind::Image) => {
                let mut body = json!({"model": model, "prompt": message, "n": 1});
                // The older models would answer with an address.
                if model.starts_with("dall-e") {
                    set(&mut body, "response_format", "b64_json".into());
                }
                (self.url("v1/images/generations", &paths.image), body, "")
            }
            (Provider::OpenAi, Kind::Speech) => (self.url("v1/audio/speech", &paths.speech), json!({"model": model, "input": message, "voice": "alloy"}), ""),
            (Provider::Gemini, kind) => {
                let named = if model.contains('/') { model.to_string() } else { format!("models/{model}") };
                let words = json!({"text": message});
                let parts = match picture {
                    Some(x) => with_words(words, message, json!({"inline_data": {"mime_type": x.media_type, "data": x.base64}})),
                    None => json!([words]),
                };
                let content = json!({"parts": parts});
                if kind == Kind::Embeddings {
                    (self.url(&format!("{named}:embedContent"), ""), json!({"model": named, "content": content}), "")
                } else if kind == Kind::Image && named.starts_with("models/imagen") {
                    let body = json!({"instances": [{"prompt": message}], "parameters": {"sampleCount": 1}});
                    (self.url(&format!("{named}:predict"), ""), body, "/parameters")
                } else {
                    let url = self.url(&format!("{named}:generateContent"), "");
                    let asks = |config: Value| json!({"contents": [content], "generationConfig": config});
                    match kind {
                        Kind::Image => (url, asks(json!({"responseModalities": ["TEXT", "IMAGE"]})), "/generationConfig"),
                        Kind::Speech => {
                            let voice = json!({"voiceConfig": {"prebuiltVoiceConfig": {"voiceName": "Kore"}}});
                            let body = asks(json!({"responseModalities": ["AUDIO"], "speechConfig": voice}));
                            (url, body, "/generationConfig/speechConfig/voiceConfig/prebuiltVoiceConfig")
                        }
                        _ => {
                            let mut body = asks(json!({}));
                            if let Some(s) = system {
                                set(&mut body, "system_instruction", json!({"parts": [{"text": s}]}));
                            }
                            (url, body, "/generationConfig")
                        }
                    }
                }
            }
            (Provider::Anthropic, _) => {
                let content = match picture {
                    Some(x) => {
                        let shown = json!({"type": "image", "source": {"type": "base64", "media_type": x.media_type, "data": x.base64}});
                        with_words(json!({"type": "text", "text": message}), message, shown)
                    }
                    None => message.into(),
                };
                let mut body = json!({"model": model, "max_tokens": self.settings.max_tokens, "messages": [{"role": "user", "content": content}]});
                if let Some(s) = system {
                    set(&mut body, "system", s.into());
                }
                (self.url("v1/messages", ""), body, "")
            }
            (Provider::Ollama, Kind::Embeddings) => {
                (self.url("api/embeddings", &paths.embeddings), json!({"model": model, "prompt": message, "options": {}}), "/options")
            }
            (Provider::Ollama, Kind::Image) => {
                let body = json!({"model": model, "prompt": message, "stream": false, "width": 1024, "height": 768, "options": {}});
                (self.url("api/generate", &paths.text), body, "/options")
            }
            (Provider::Ollama, _) => {
                let mut body = json!({"model": model, "prompt": message, "stream": false, "options": {}});
                if let Some(x) = picture {
                    set(&mut body, "images", json!([x.base64]));
                }
                if let Some(s) = system {
                    set(&mut body, "system", s.into());
                }
                (self.url("api/generate", &paths.text), body, "/options")
            }
        };
        for (name, value) in p.extra.iter().filter_map(|e| Some((e.name.trim(), e.json()?))) {
            // Ollama takes a picture's size beside the options.
            let beside = p.kind == Kind::Image && matches!(name, "width" | "height") && body.get(name).is_some();
            if let Some(place) = body.pointer_mut(if beside { "" } else { extras }) {
                set(place, name, value);
            }
        }
        (url, body)
    }

    fn run(&self, p: &Prompt, message: &str, picture: Option<&Picture>, cancel: &AtomicBool) -> Verdict {
        if let Some(why) = plan_refuses(p).filter(|_| self.plan.is_some()) {
            return Verdict::Failed(why.into());
        }
        if let Some(Plan::Tool(tool)) = &self.plan {
            return tool.ask(message, picture.map(|x| (x.media_type, x.base64.as_str())), cancel);
        }
        let (url, body) = self.request(p, message, picture);
        let agent = match &self.agent {
            Ok(agent) => agent,
            Err(why) => return Verdict::Halt(why.clone()),
        };
        if let Some(Plan::ChatGpt(plan)) = &self.plan {
            return match chatgpt::ask(agent, plan, "v1/responses", Some(&body)) {
                Ok(f) => chatgpt::verdict(&f, pause(&f, &Value::Null)),
                Err(trouble) => trouble.verdict(),
            };
        }
        match fetch::post(agent, &url, MAX_ANSWER, &self.headers(), &body.to_string()) {
            Ok(f) => {
                self.learn_pace(&f);
                verdict(&f, self.provider, p.kind)
            }
            Err(e) => Verdict::Later(e.reason, Duration::ZERO),
        }
    }

    /// Takes the pace from the answer, where the provider says how many requests a minute it allows.
    fn learn_pace(&self, f: &Fetched) {
        let name = match self.provider {
            Provider::OpenAi => "x-ratelimit-limit-requests",
            Provider::Anthropic => "anthropic-ratelimit-requests-limit",
            _ => return,
        };
        if let Some(n) = header(f, name).and_then(|v| v.parse::<u32>().ok()).filter(|n| self.settings.auto_pace && *n > 0) {
            self.pace.store(n.min(FASTEST), Ordering::Relaxed);
        }
    }

    /// The names of the models the key can use.
    fn models(&self) -> Result<Vec<String>, String> {
        let url = match self.provider {
            Provider::Gemini => self.url("models?pageSize=1000", ""),
            Provider::Anthropic => self.url("v1/models?limit=1000", ""),
            _ => self.url("v1/models", &self.settings.paths.models),
        };
        let agent = self.agent.as_ref().map_err(String::clone)?;
        let f = fetch::get(agent, &url, MAX_ANSWER, &self.headers()).map_err(|e| e.reason)?;
        let v: Value = serde_json::from_slice(&f.body).unwrap_or_default();
        if f.status != 200 {
            return Err(explain(&f, &v, self.provider).0);
        }
        let list = [v.field("data"), v.field("models")].into_iter().find_map(Value::as_array).ok_or("The answer holds no list of models")?;
        let name = |m: &Value| Some(m["id"].as_str().or_else(|| m["name"].as_str())?.trim_start_matches("models/").to_string());
        let mut names: Vec<String> = list.iter().filter_map(name).collect();
        names.sort();
        Ok(names)
    }
}

impl Api for Asker {
    type Job = Job;
    type Answer = Answer;
    type Failure = String;

    fn ready(&self) -> Result<(), String> {
        if let Err(why) = &self.agent {
            return Err(why.clone());
        }
        self.not_ready.clone().map_or(Ok(()), Err)
    }

    fn queue<'a>(&self, s: &'a mut Shared) -> &'a mut Queue<Job> {
        s.ai.of(self.provider)
    }

    fn ask(&self, shared: &Mutex<Shared>, (url, name): &Job) -> Verdict {
        let page = lock(shared).data.get(url).cloned();
        let Some(page) = page else { return Verdict::Failed("The page was removed".into()) };
        let Some(p) = self.prompts.iter().find(|p| p.name == *name) else { return Verdict::Failed("The prompt was removed".into()) };
        match p.message(&page, &self.settings, &self.area) {
            Ok(message) => {
                let stopped = self.queue(&mut lock(shared)).stopped();
                self.send(p, url, &message, &stopped)
            }
            Err(why) => Verdict::Failed(why),
        }
    }

    fn keep(&self, s: &mut Shared, (url, name): &Job, answer: Result<Answer, String>) {
        s.data.change(url, |r| {
            r.ai.insert(name.clone(), answer.unwrap_or_else(Answer::Failed));
        });
    }

    fn words(why: &String) -> String {
        why.clone()
    }

    fn at_once(&self) -> usize {
        if matches!(self.plan, Some(Plan::Tool(_))) { plan_tools::AT_ONCE } else { requests::AT_ONCE }
    }

    fn gap(&self) -> Duration {
        // The runs at once are what holds a tool back.
        if matches!(self.plan, Some(Plan::Tool(_))) {
            return Duration::ZERO;
        }
        requests::gap(self.pace.load(Ordering::Relaxed))
    }
}

fn header<'a>(f: &'a Fetched, name: &str) -> Option<&'a str> {
    f.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.trim())
}

/// What an error says, and whether nothing else would fare better.
fn explain(f: &Fetched, v: &Value, provider: Provider) -> (String, bool) {
    let e = &v["error"];
    let (says, about_key) = google_error(e);
    let says = says.or_else(|| e.as_str().map(str::to_string)).unwrap_or_else(|| format!("{} {}", f.status, f.reason));
    let code = e["code"].as_str().or_else(|| e["type"].as_str()).unwrap_or_default();
    // No key, no right to use it or no money left.
    let hopeless = matches!(f.status, 401..=403) || about_key || code == "insufficient_quota" || says.contains("credit balance is too low");
    (says, hopeless && provider != Provider::Ollama)
}

fn verdict(f: &Fetched, provider: Provider, kind: Kind) -> Verdict {
    if let Some(e) = &f.body_error {
        return Verdict::Failed(e.clone());
    }
    // Speech comes as the file itself.
    if f.status == 200 && (provider, kind) == (Provider::OpenAi, Kind::Speech) {
        return if f.body.is_empty() { Verdict::Failed(NO_SOUND.into()) } else { Verdict::Done(Answer::File(Arc::new(f.body.clone()))) };
    }
    let v: Value = serde_json::from_slice(&f.body).unwrap_or_default();
    if f.status == 200 {
        return match read(&v, provider, kind) {
            Ok(a) => Verdict::Done(a),
            Err(why) => Verdict::Failed(why),
        };
    }
    match explain(f, &v, provider) {
        (says, true) => Verdict::Halt(says),
        (says, _) if f.status == 429 || f.status == 529 => Verdict::Later(says, pause(f, &v)),
        (says, _) if f.status >= 500 => Verdict::Later(says, Duration::ZERO),
        (says, _) => Verdict::Failed(says),
    }
}

/// A picture, and the words that go with it, if there are any.
fn with_words(words: Value, message: &str, picture: Value) -> Value {
    if message.trim().is_empty() { json!([picture]) } else { json!([picture, words]) }
}

/// Sets a key of a request body. A body that is not an object is left as it is.
fn set(body: &mut Value, key: &str, value: Value) {
    if let Some(map) = body.as_object_mut() {
        map.insert(key.to_string(), value);
    }
}

/// How long to hold off: as the header says, or Gemini's answer (`"retryDelay": "37s"`).
fn pause(f: &Fetched, v: &Value) -> Duration {
    let told = v.field("error").field("details").as_array().into_iter().flatten().find_map(|d| d.field("retryDelay").as_str());
    let secs = header(f, "retry-after").or(told).and_then(|s| s.trim_end_matches('s').parse::<f64>().ok()).filter(|s| *s > 0.0);
    secs.and_then(|s| Duration::try_from_secs_f64(s).ok()).unwrap_or(PAUSE).min(LONGEST_PAUSE)
}

fn read(v: &Value, provider: Provider, kind: Kind) -> Result<Answer, String> {
    match kind {
        Kind::Embeddings => {
            let list =
                [v.field("data").field(0).field("embedding"), v.field("embedding").field("values"), v.field("embedding")].into_iter().find_map(Value::as_array);
            let numbers: Vec<f32> = list.into_iter().flatten().filter_map(Value::as_f64).map(|n| n as f32).collect();
            if numbers.is_empty() { Err("The answer holds no embedding".into()) } else { Ok(Answer::Embedding(numbers)) }
        }
        Kind::Moderation => {
            let found = v.field("results").field(0).field("categories").as_object().ok_or("The answer holds no result")?;
            let named: Vec<&str> = found.iter().filter(|(_, on)| on.as_bool() == Some(true)).map(|(name, _)| name.as_str()).collect();
            Ok(Answer::Text(if named.is_empty() { "Not flagged".into() } else { named.join(", ") }))
        }
        Kind::Text => text(v, provider),
        Kind::Image => {
            let parts = v.field("candidates").field(0).field("content").field("parts");
            let made = [
                v.field("data").field(0).field("b64_json"),
                v.field("predictions").field(0).field("bytesBase64Encoded"),
                v.field("image"),
                inline(parts).field("data"),
            ];
            match made.into_iter().find_map(Value::as_str) {
                Some(data) => STANDARD.decode(data).map(|f| Answer::File(Arc::new(f))).map_err(|_| NO_PICTURE.to_string()),
                None => Err(instead(v, provider, NO_PICTURE)),
            }
        }
        Kind::Speech => {
            let sound = inline(v.field("candidates").field(0).field("content").field("parts"));
            let Some(data) = sound.field("data").as_str().and_then(|d| STANDARD.decode(d).ok()) else { return Err(instead(v, provider, NO_SOUND)) };
            // Bare samples: `audio/L16;codec=pcm;rate=24000`.
            let kind = sound.field("mimeType").as_str().unwrap_or_default().to_ascii_lowercase();
            let rate = kind.split(';').find_map(|p| p.trim().strip_prefix("rate=")?.parse().ok()).unwrap_or(24_000);
            let bare = kind.contains("l16") || kind.contains("pcm");
            Ok(Answer::File(Arc::new(if bare { wav(&data, rate) } else { data })))
        }
    }
}

/// The part of Gemini's answer that is a file.
fn inline(parts: &Value) -> &Value {
    let found = parts.as_array().into_iter().flatten().map(|p| p.field("inlineData")).find(|d| !d.is_null());
    found.unwrap_or(&Value::Null)
}

/// Why an answer has no file: what the model said instead, or why it stopped.
fn instead(v: &Value, provider: Provider, nothing: &str) -> String {
    match text(v, provider) {
        Ok(Answer::Text(said)) => format!("{nothing}: {said}"),
        Err(why) if why.contains(": ") => why,
        _ => nothing.into(),
    }
}

/// Samples of 16 bits on one channel as a WAV file.
fn wav(samples: &[u8], rate: u32) -> Vec<u8> {
    let len = u32::try_from(samples.len()).unwrap_or(u32::MAX - 36);
    let mut out = Vec::with_capacity(samples.len() + 44);
    out.extend(b"RIFF");
    out.extend((len + 36).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16_u32.to_le_bytes());
    // Plain samples, one channel.
    out.extend([1, 0, 1, 0]);
    out.extend(rate.to_le_bytes());
    out.extend(rate.saturating_mul(2).to_le_bytes());
    out.extend([2, 0, 16, 0]);
    out.extend(b"data");
    out.extend(len.to_le_bytes());
    out.extend(samples);
    out
}

/// The words of an answer, or why there are none.
fn text(v: &Value, provider: Provider) -> Result<Answer, String> {
    let parts = |list: &Value, keep: fn(&Value) -> bool| {
        list.as_array().into_iter().flatten().filter(|p| keep(p)).filter_map(|p| p["text"].as_str()).collect::<String>()
    };
    let (text, end, refused) = match provider {
        Provider::OpenAi => {
            let c = v.field("choices").field(0);
            (
                c.field("message").field("content").as_str().unwrap_or_default().to_string(),
                c.field("finish_reason"),
                c.field("message").field("refusal").as_str(),
            )
        }
        Provider::Gemini => {
            let c = v.field("candidates").field(0);
            // Its thoughts come as parts too, when asked for.
            (
                parts(c.field("content").field("parts"), |p| p.field("thought") != true),
                c.field("finishReason"),
                v.field("promptFeedback").field("blockReason").as_str(),
            )
        }
        Provider::Anthropic => {
            let why = v
                .field("stop_details")
                .field("explanation")
                .as_str()
                .or_else(|| v.field("stop_details").field("category").as_str())
                .unwrap_or("no reason given");
            (parts(&v["content"], |p| p["type"] == "text"), &v["stop_reason"], (v["stop_reason"] == "refusal").then_some(why))
        }
        Provider::Ollama => (v["response"].as_str().unwrap_or_default().to_string(), &v["done_reason"], None),
    };
    if let Some(why) = refused {
        return Err(format!("The model refused: {why}"));
    }
    if matches!(end.as_str(), Some("length" | "max_tokens" | "MAX_TOKENS")) {
        return Err(CUT_OFF.into());
    }
    match text.trim() {
        "" => Err(end.as_str().map_or_else(|| "The answer is empty".into(), |e| format!("The answer is empty: {e}"))),
        t => Ok(Answer::Text(t.to_string())),
    }
}

/// Gets ready for a crawl that asks about every page, if its settings say so.
pub(crate) fn join_crawl(shared: &Arc<Mutex<Shared>>, config: &CrawlConfig) {
    for p in Provider::ALL {
        let on = config.ai.of(p).enabled && config.ai.prompts_of(p).next().is_some();
        lock(shared).ai.of(p).every_page = on;
        if on {
            requests::man(shared, Asker::new(config, p));
        }
    }
}

/// The names of the models a provider offers. Blocks until it answers.
pub fn models(config: &CrawlConfig, p: Provider) -> Result<Vec<String>, String> {
    if config.ai.on_plan(p) {
        return if p == Provider::OpenAi { Ok(chatgpt::models(config)?.into_iter().map(|m| m.id).collect()) } else { plan_tools::models(config, p) };
    }
    let asker = Asker::new(config, p);
    asker.ready()?;
    asker.models()
}

/// What trying a prompt on one page came to.
#[derive(Clone, Debug, PartialEq)]
pub struct Trial {
    /// The words that were sent.
    pub sent: String,
    /// Whether the picture went with them.
    pub with_image: bool,
    pub answer: Answer,
}

/// Fetches `url` with the crawl's settings and runs one prompt on it. Blocks until it's through.
pub fn try_prompt(config: &CrawlConfig, prompt: &Prompt, url: &str) -> Result<Trial, String> {
    let mut c = config.clone();
    let asker = Asker::new(&c, prompt.provider);
    asker.ready()?;
    // Only the page is wanted: nothing else is asked of anyone, nor written anywhere.
    for p in Provider::ALL {
        c.ai.of_mut(p).enabled = false;
    }
    (c.pagespeed.enabled, c.crawl_analysis.auto, c.spelling.auto, c.snippet_folder) = (false, false, false, String::new());
    (c.markdown.save, c.render.archive) = (false, false);
    let mut s = Session::default();
    s.dispatch(Command::SetConfig(Box::new(c)))?;
    s.dispatch(Command::StartList(url.trim().to_string()))?;
    s.wait(|_| {});
    let page = s.with_data(|d| d.records.first().cloned()).ok_or("The page couldn't be read")?;
    if !(200..300).contains(&page.status_code) {
        return Err(format!("The page didn't load: {} {}", page.status_code, page.status));
    }
    if !prompt.content.is(&page) {
        return Err(format!("The prompt runs on another type of URLs: {}", prompt.content.label()));
    }
    let sent = prompt.message(&page, &asker.settings, &asker.area)?;
    let answer = match asker.send(prompt, &page.address, &sent, &AtomicBool::new(false)) {
        Verdict::Done(a) => a,
        Verdict::Failed(why) | Verdict::Later(why, _) | Verdict::Halt(why) => Answer::Failed(why),
    };
    Ok(Trial { sent, with_image: prompt.sends_image(), answer })
}

/// The numbers of a search term, made the way the prompt's pages were. Blocks until they're here.
pub(crate) fn embed_term(config: &CrawlConfig, prompt: &str, term: &str) -> Result<Vec<f32>, String> {
    let prompt = config.ai.prompts.iter().find(|p| p.kind == Kind::Embeddings && p.name.trim() == prompt.trim());
    let (prompt, text) = prompt.ok_or("Choose an embedding prompt")?.for_term(term);
    let asker = Asker::new(config, prompt.provider);
    asker.ready()?;
    match asker.run(&prompt, &text, None, &AtomicBool::new(false)) {
        Verdict::Done(Answer::Embedding(numbers)) => Ok(numbers),
        Verdict::Done(Answer::Failed(why)) | Verdict::Failed(why) | Verdict::Later(why, _) | Verdict::Halt(why) => Err(why),
        Verdict::Done(Answer::Text(_) | Answer::File(_)) => Err("The answer holds no embedding".into()),
    }
}

impl Session {
    /// How far each provider with prompts is.
    pub fn ai_progress(&self) -> Vec<(Provider, Progress)> {
        let mut s = self.lock();
        let of = |p| (p, s.ai.of(p).progress());
        Provider::ALL.into_iter().map(of).filter(|(_, p)| p.total() > 0 || p.halted.is_some()).collect()
    }

    /// Runs the connected providers' prompts on crawled pages: those in `urls`, or, when it's empty, every page without
    /// an answer yet. With `only`, that provider's alone. Returns how many requests that takes.
    pub fn request_ai(&mut self, urls: &[String], only: Option<Provider>) -> Result<usize, String> {
        let config = self.config();
        let mut used = to_ask(&config)?;
        used.retain(|p| only.is_none_or(|o| o == *p));
        let n = {
            let mut s = self.lock();
            let queued: HashSet<Job> = s.ai.all().flat_map(|q| q.waiting().cloned().collect::<Vec<_>>()).collect();
            let chosen: HashSet<&String> = urls.iter().collect();
            let mut jobs: Vec<(Provider, Vec<Job>)> = used.iter().map(|p| (*p, Vec::new())).collect();
            for r in s.data.records.iter().filter(|r| chosen.is_empty() || chosen.contains(&r.address)) {
                for p in config.ai.prompts.iter().filter(|p| suits(p, r, &config)) {
                    let answered = r.ai.get(&p.name).is_some_and(|a| !matches!(a, Answer::Failed(_)));
                    let job = (r.address.clone(), p.name.clone());
                    if (answered && chosen.is_empty()) || queued.contains(&job) {
                        continue;
                    }
                    if let Some((_, list)) = jobs.iter_mut().find(|(x, _)| *x == p.provider) {
                        list.push(job);
                    }
                }
            }
            let n: usize = jobs.iter().map(|(_, list)| list.len()).sum();
            if n == 0 {
                return Err("There are no crawled pages to run the AI prompts on".into());
            }
            s.take_settings()?;
            for (p, list) in jobs {
                if !list.is_empty() {
                    s.ai.of(p).round(list);
                }
            }
            s.reopen();
            n
        };
        for p in used {
            requests::man(&self.shared, Asker::new(&config, p));
        }
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(provider: Provider, kind: Kind, status: u16, headers: &[(&str, &str)], body: &str) -> Verdict {
        let f = Fetched {
            status,
            reason: "Reason".into(),
            headers: headers.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
            asked: Vec::new(),
            body: body.as_bytes().to_vec(),
            transferred: 0,
            body_error: None,
            too_large: false,
            elapsed_ms: 0,
            http_version: String::new(),
        };
        verdict(&f, provider, kind)
    }

    #[test]
    fn each_provider_gets_the_request_it_understands() {
        let mut c = CrawlConfig::default();
        for p in Provider::ALL {
            c.ai.of_mut(p).system_prompt = "Be brief".into();
        }
        let extra = vec![crawlcraft_core::ai::Extra { name: "top_k".into(), value: "3".into(), text: false }];
        let body = |p: Provider, kind: Kind| {
            let mut prompt = Prompt { extra: extra.clone(), ..Prompt::default() };
            prompt.set(p, kind);
            Asker::new(&c, p).request(&prompt, "Hi", None)
        };
        let (url, v) = body(Provider::OpenAi, Kind::Text);
        assert_eq!(url, "https://api.openai.com/v1/chat/completions");
        assert_eq!((&v["messages"][0]["content"], &v["messages"][1]["content"], &v["top_k"]), (&json!("Be brief"), &json!("Hi"), &json!(3)));
        let (url, v) = body(Provider::Gemini, Kind::Text);
        assert_eq!(url, "https://generativelanguage.googleapis.com/v1beta/models/gemini-3.8-flash:generateContent");
        assert_eq!((&v["contents"][0]["parts"][0]["text"], &v["generationConfig"]["top_k"]), (&json!("Hi"), &json!(3)));
        let (url, v) = body(Provider::Anthropic, Kind::Text);
        assert_eq!(url, "https://api.anthropic.com/v1/messages");
        assert_eq!((&v["system"], &v["messages"][0]["content"], &v["max_tokens"]), (&json!("Be brief"), &json!("Hi"), &json!(16_000)));
        let (url, v) = body(Provider::Ollama, Kind::Embeddings);
        assert_eq!(url, "http://localhost:11434/api/embeddings");
        assert_eq!((&v["prompt"], &v["options"]["top_k"]), (&json!("Hi"), &json!(3)));
    }

    #[test]
    fn a_picture_goes_to_each_provider_the_way_it_takes_them() {
        let c = CrawlConfig::default();
        let picture = Picture { media_type: "image/png", base64: "QUJD".into() };
        let body = |p: Provider, kind: Kind, words: &str| {
            let mut prompt = Prompt::default();
            prompt.set(p, kind);
            Asker::new(&c, p).request(&prompt, words, Some(&picture)).1
        };
        let v = body(Provider::OpenAi, Kind::Text, "Hi");
        let content = &v["messages"][0]["content"];
        assert_eq!((&content[0]["image_url"]["url"], &content[1]["text"]), (&json!("data:image/png;base64,QUJD"), &json!("Hi")));
        let v = body(Provider::OpenAi, Kind::Moderation, "");
        assert_eq!(v["input"].as_array().map(Vec::len), Some(1), "no empty words beside the picture");
        let v = body(Provider::Gemini, Kind::Text, "Hi");
        assert_eq!(v["contents"][0]["parts"][0]["inline_data"], json!({"mime_type": "image/png", "data": "QUJD"}));
        let v = body(Provider::Anthropic, Kind::Text, "Hi");
        assert_eq!(v["messages"][0]["content"][0]["source"], json!({"type": "base64", "media_type": "image/png", "data": "QUJD"}));
        let v = body(Provider::Ollama, Kind::Text, "Hi");
        assert_eq!((&v["images"], &v["prompt"]), (&json!(["QUJD"]), &json!("Hi")));
    }

    #[test]
    fn pictures_and_speech_are_asked_for_where_they_are_made() {
        let c = CrawlConfig::default();
        let body = |p: Provider, kind: Kind, model: &str, extra: &[(&str, &str)]| {
            let mut prompt = Prompt::default();
            prompt.set(p, kind);
            if !model.is_empty() {
                prompt.model = model.into();
            }
            prompt.extra =
                extra.iter().map(|(n, v)| crawlcraft_core::ai::Extra { name: (*n).into(), value: (*v).into(), text: v.parse::<f64>().is_err() }).collect();
            Asker::new(&c, p).request(&prompt, "Hi", None)
        };
        let (url, v) = body(Provider::OpenAi, Kind::Image, "", &[]);
        assert!(url.ends_with("/v1/images/generations") && v["prompt"] == "Hi" && v.get("response_format").is_none());
        assert_eq!(body(Provider::OpenAi, Kind::Image, "dall-e-3", &[]).1["response_format"], "b64_json");
        let (url, v) = body(Provider::OpenAi, Kind::Speech, "", &[("voice", "nova")]);
        assert!(url.ends_with("/v1/audio/speech"));
        assert_eq!((&v["input"], &v["voice"]), (&json!("Hi"), &json!("nova")), "a parameter takes the place of the usual voice");
        let (url, v) = body(Provider::Gemini, Kind::Speech, "", &[("voiceName", "Puck")]);
        assert!(url.ends_with(":generateContent"));
        assert_eq!(v["generationConfig"]["speechConfig"]["voiceConfig"]["prebuiltVoiceConfig"]["voiceName"], "Puck");
        let (url, v) = body(Provider::Gemini, Kind::Image, "imagen-4.0-generate-001", &[]);
        assert!(url.ends_with(":predict") && v["instances"][0]["prompt"] == "Hi");
        let (_, v) = body(Provider::Ollama, Kind::Image, "", &[("width", "512"), ("steps", "8")]);
        assert_eq!((&v["width"], &v["options"]), (&json!(512), &json!({"steps": 8})));
    }

    #[test]
    fn made_files_are_read_from_each_answer() {
        use Provider as P;
        let file = |v: Verdict| if let Verdict::Done(Answer::File(f)) = v { f.to_vec() } else { panic!("{v:?}") };
        for (p, body) in [
            (P::OpenAi, r#"{"data": [{"b64_json": "QUJD"}]}"#),
            (P::Gemini, r#"{"candidates": [{"content": {"parts": [{"text": "Here"}, {"inlineData": {"mimeType": "image/png", "data": "QUJD"}}]}}]}"#),
            (P::Gemini, r#"{"predictions": [{"bytesBase64Encoded": "QUJD"}]}"#),
            (P::Ollama, r#"{"image": "QUJD", "done": true}"#),
        ] {
            assert_eq!(file(answer(p, Kind::Image, 200, &[], body)), b"ABC");
        }
        assert_eq!(file(answer(P::OpenAi, Kind::Speech, 200, &[], "ID3x")), b"ID3x", "the file itself");
        let sound = r#"{"candidates": [{"content": {"parts": [{"inlineData": {"mimeType": "audio/L16;codec=pcm;rate=16000", "data": "QUJD"}}]}}]}"#;
        let sound = file(answer(P::Gemini, Kind::Speech, 200, &[], sound));
        assert_eq!((crawlcraft_core::ai::ending(&sound), &sound[24..28], &sound[44..]), ("wav", &16_000_u32.to_le_bytes()[..], &b"ABC"[..]));
        let words = r#"{"candidates": [{"content": {"parts": [{"text": "I won't"}]}, "finishReason": "STOP"}]}"#;
        assert_eq!(answer(P::Gemini, Kind::Image, 200, &[], words), Verdict::Failed("The answer holds no image: I won't".into()));
        assert!(matches!(answer(P::OpenAi, Kind::Speech, 401, &[], r#"{"error": {"message": "bad key"}}"#), Verdict::Halt(_)));
    }

    #[test]
    fn answers_are_read_and_those_without_words_say_why() {
        use Provider as P;
        let ok = |t: &str| Verdict::Done(Answer::Text(t.into()));
        let text = |p, body| answer(p, Kind::Text, 200, &[], body);
        assert_eq!(text(P::OpenAi, r#"{"choices": [{"message": {"content": " Fine "}, "finish_reason": "stop"}]}"#), ok("Fine"));
        assert_eq!(text(P::Gemini, r#"{"candidates": [{"content": {"parts": [{"text": "Hm", "thought": true}, {"text": "Fine"}]}}]}"#), ok("Fine"));
        assert_eq!(
            text(P::Anthropic, r#"{"content": [{"type": "thinking", "thinking": ""}, {"type": "text", "text": "Fine"}], "stop_reason": "end_turn"}"#),
            ok("Fine")
        );
        assert_eq!(text(P::Ollama, r#"{"response": "Fine", "done_reason": "stop"}"#), ok("Fine"));
        assert_eq!(
            text(P::Anthropic, r#"{"content": [], "stop_reason": "refusal", "stop_details": {"category": "cyber"}}"#),
            Verdict::Failed("The model refused: cyber".into())
        );
        assert_eq!(text(P::OpenAi, r#"{"choices": [{"message": {"content": "Fi"}, "finish_reason": "length"}]}"#), Verdict::Failed(CUT_OFF.into()));
        assert_eq!(text(P::Ollama, "not json"), Verdict::Failed("The answer is empty".into()));
        for (p, body) in [
            (P::OpenAi, r#"{"data": [{"embedding": [0.5, 1]}]}"#),
            (P::Gemini, r#"{"embedding": {"values": [0.5, 1]}}"#),
            (P::Ollama, r#"{"embedding": [0.5, 1]}"#),
        ] {
            assert_eq!(answer(p, Kind::Embeddings, 200, &[], body), Verdict::Done(Answer::Embedding(vec![0.5, 1.0])));
        }
        let flagged = r#"{"results": [{"flagged": true, "categories": {"hate": true, "violence": false}}]}"#;
        assert_eq!(answer(P::OpenAi, Kind::Moderation, 200, &[], flagged), ok("hate"));
    }

    #[test]
    fn only_errors_no_other_prompt_escapes_stop_the_requests() {
        let says = |body: &str| format!(r#"{{"error": {body}}}"#);
        let of = |p, status, headers: &[(&str, &str)], body: &str| answer(p, Kind::Text, status, headers, &says(body));
        assert_eq!(of(Provider::Anthropic, 401, &[], r#"{"message": "invalid x-api-key"}"#), Verdict::Halt("invalid x-api-key".into()));
        assert!(matches!(of(Provider::OpenAi, 429, &[], r#"{"message": "No money", "code": "insufficient_quota"}"#), Verdict::Halt(_)));
        let slow = of(Provider::OpenAi, 429, &[("Retry-After", "7")], r#"{"message": "Slow down"}"#);
        assert_eq!(slow, Verdict::Later("Slow down".into(), Duration::from_secs(7)));
        let google = of(Provider::Gemini, 429, &[], r#"{"message": "Slow", "details": [{"retryDelay": "37s"}]}"#);
        assert_eq!(google, Verdict::Later("Slow".into(), Duration::from_secs(37)));
        assert!(matches!(of(Provider::Anthropic, 529, &[], r#"{"message": "Overloaded"}"#), Verdict::Later(_, p) if p == PAUSE));
        assert_eq!(of(Provider::Ollama, 404, &[], r#""model not found""#), Verdict::Failed("model not found".into()));
    }

    #[test]
    fn a_provider_that_isnt_connected_holds_up_no_other() {
        let mut c = CrawlConfig::default();
        assert!(to_ask(&c).is_err(), "no prompts");
        // Another server needs no key.
        c.ai.openai.server = "https://elsewhere.test".into();
        c.ai.prompts = vec![Prompt::new("a".into(), Provider::OpenAi), Prompt::new("b".into(), Provider::Ollama)];
        assert_eq!(to_ask(&c), Err("Not connected: OpenAI".into()));
        c.ai.ollama.enabled = true;
        assert_eq!(to_ask(&c), Ok(vec![Provider::Ollama]));
        c.ai.openai.enabled = true;
        assert_eq!(to_ask(&c), Ok(vec![Provider::OpenAi, Provider::Ollama]));
    }

    #[test]
    fn a_key_from_the_environment_never_goes_to_another_server() {
        let mut c = CrawlConfig::default();
        c.ai.openai.server = "https://elsewhere.test".into();
        assert!(Provider::OpenAi.key_variable().is_some());
        // Whatever the environment holds, it isn't looked at.
        assert_eq!(key(&c, Provider::OpenAi), None);
        c.apis.ai_keys.insert(Provider::OpenAi, crawlcraft_core::config::Secret("mine".into()));
        assert_eq!(key(&c, Provider::OpenAi), Some("mine".into()), "one typed in does");
    }
}
