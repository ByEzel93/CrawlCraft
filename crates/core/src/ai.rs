//! Prompts a person writes to be run on crawled pages by an AI provider: what they ask, what of a
//! page they send, and the answers.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::config::ContentArea;
use crate::extraction::Item;
use crate::page::{ContentKind, PageRecord, PdfDetails};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Provider {
    OpenAi,
    Gemini,
    Anthropic,
    Ollama,
}

impl Provider {
    pub const ALL: [Provider; 4] = [Provider::OpenAi, Provider::Gemini, Provider::Anthropic, Provider::Ollama];

    pub fn label(self) -> &'static str {
        match self {
            Provider::OpenAi => "OpenAI",
            Provider::Gemini => "Gemini",
            Provider::Anthropic => "Anthropic",
            Provider::Ollama => "Ollama",
        }
    }

    /// Where it answers, unless another server is set.
    pub fn server(self) -> &'static str {
        match self {
            Provider::OpenAi => "https://api.openai.com",
            Provider::Gemini => "https://generativelanguage.googleapis.com/v1beta",
            Provider::Anthropic => "https://api.anthropic.com",
            Provider::Ollama => "http://localhost:11434",
        }
    }

    /// The environment variable its key is read from when none was entered; none needs no key.
    pub fn key_variable(self) -> Option<&'static str> {
        match self {
            Provider::OpenAi => Some("CRAWLCRAFT_OPENAI_KEY"),
            Provider::Gemini => Some("CRAWLCRAFT_GEMINI_KEY"),
            Provider::Anthropic => Some("CRAWLCRAFT_ANTHROPIC_KEY"),
            Provider::Ollama => None,
        }
    }

    /// Where a person gets a key, or Ollama itself.
    pub fn sign_up(self) -> &'static str {
        match self {
            Provider::OpenAi => "https://platform.openai.com/api-keys",
            Provider::Gemini => "https://aistudio.google.com/apikey",
            Provider::Anthropic => "https://platform.claude.com/settings/keys",
            Provider::Ollama => "https://ollama.com/download",
        }
    }

    pub fn kinds(self) -> &'static [Kind] {
        match self {
            Provider::OpenAi => &[Kind::Text, Kind::Embeddings, Kind::Moderation, Kind::Image, Kind::Speech],
            Provider::Gemini => &[Kind::Text, Kind::Embeddings, Kind::Image, Kind::Speech],
            Provider::Ollama => &[Kind::Text, Kind::Embeddings, Kind::Image],
            Provider::Anthropic => &[Kind::Text],
        }
    }

    /// The model a new prompt starts with.
    pub fn model(self, kind: Kind) -> &'static str {
        match (self, kind) {
            (Provider::OpenAi, Kind::Text) => "gpt-5-mini",
            (Provider::OpenAi, Kind::Embeddings) => "text-embedding-3-small",
            (Provider::OpenAi, Kind::Moderation) => "omni-moderation-latest",
            (Provider::OpenAi, Kind::Image) => "gpt-image-1-mini",
            (Provider::OpenAi, Kind::Speech) => "gpt-4o-mini-tts",
            (Provider::Gemini, Kind::Image) => "gemini-3.1-flash-image",
            (Provider::Gemini, Kind::Speech) => "gemini-3.1-flash-tts-preview",
            (Provider::Ollama, Kind::Image) => "x/z-image-turbo:latest",
            (Provider::Gemini, Kind::Embeddings) => "gemini-embedding-2",
            (Provider::Gemini, _) => "gemini-3.8-flash",
            (Provider::Anthropic, _) => "claude-opus-5-5",
            (Provider::Ollama, Kind::Embeddings) => "mxbai-embed-large",
            (Provider::Ollama, _) => "llama3.1",
        }
    }
}

/// What a model gives back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Kind {
    /// An answer in words.
    Text,
    /// The numbers that place the content's meaning among others.
    Embeddings,
    /// Whether the content is harmful, and how.
    Moderation,
    /// A picture made as the text says.
    Image,
    /// The content read aloud.
    Speech,
}

impl Kind {
    /// Whether the prompt's text says what to do. For the others the content is all there is.
    pub fn instructed(self) -> bool {
        matches!(self, Kind::Text | Kind::Image)
    }

    pub fn label(self) -> &'static str {
        match self {
            Kind::Text => "Text",
            Kind::Embeddings => "Embeddings",
            Kind::Moderation => "Moderation",
            Kind::Image => "Image Generation",
            Kind::Speech => "Text to Speech",
        }
    }
}

/// The type of URLs a prompt runs on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Content {
    #[default]
    Html,
    Pdf,
    Image,
}

impl Content {
    pub const ALL: [Content; 3] = [Content::Html, Content::Pdf, Content::Image];

    pub fn label(self) -> &'static str {
        match self {
            Content::Html => "HTML",
            Content::Pdf => "PDF",
            Content::Image => "Image",
        }
    }

    /// Whether `r` is of this type.
    pub fn is(self, r: &PageRecord) -> bool {
        r.kind
            == match self {
                Content::Html => ContentKind::Html,
                Content::Pdf => ContentKind::Pdf,
                Content::Image => ContentKind::Image,
            }
    }
}

/// A part of a page that a prompt sends.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Target {
    PageText,
    Html,
    Title,
    Description,
    Keywords,
    H1,
    H2,
    Language,
    Address,
    ContentType,
    Indexability,
    IndexabilityStatus,
    MetaRobots,
    XRobotsTag,
    Canonical,
    WordCount,
    ReadingEase,
    Size,
    ResponseTime,
    LastModified,
    CrawlDepth,
    PdfText,
    PdfAuthor,
    PdfSubject,
    /// The picture itself.
    Image,
    /// What a custom extractor found, by its position.
    Extractor(u8),
    /// What a custom JavaScript snippet gave, by its position among the extractions.
    Snippet(u8),
}

impl Target {
    /// What the target has nothing to send without, where an empty value wouldn't say so itself.
    fn item(self) -> Option<Item> {
        Some(match self {
            Target::Indexability | Target::IndexabilityStatus => Item::Indexability,
            Target::WordCount => Item::WordCount,
            Target::Size => Item::PageSize,
            Target::ResponseTime => Item::ResponseTime,
            _ => return None,
        })
    }

    /// The type of URLs that has it; none when every type does.
    fn content(self) -> Option<Content> {
        Some(match self {
            Target::PageText
            | Target::Html
            | Target::Title
            | Target::Description
            | Target::Keywords
            | Target::H1
            | Target::H2
            | Target::Language
            | Target::Canonical
            | Target::WordCount
            | Target::ReadingEase
            | Target::Extractor(_) => Content::Html,
            Target::PdfText | Target::PdfAuthor | Target::PdfSubject => Content::Pdf,
            Target::Image => Content::Image,
            _ => return None,
        })
    }

    /// Those there always are.
    pub const FIXED: [Target; 25] = [
        Target::PageText,
        Target::Html,
        Target::Title,
        Target::Description,
        Target::Keywords,
        Target::H1,
        Target::H2,
        Target::Language,
        Target::Address,
        Target::ContentType,
        Target::Indexability,
        Target::IndexabilityStatus,
        Target::MetaRobots,
        Target::XRobotsTag,
        Target::Canonical,
        Target::WordCount,
        Target::ReadingEase,
        Target::Size,
        Target::ResponseTime,
        Target::LastModified,
        Target::CrawlDepth,
        Target::PdfText,
        Target::PdfAuthor,
        Target::PdfSubject,
        Target::Image,
    ];

    /// Every one there is with so many extractors and JavaScript extractions set up.
    pub fn all(extractors: usize, snippets: usize) -> Vec<Target> {
        let n = |len: usize| 0..len.min(usize::from(u8::MAX)) as u8;
        Self::FIXED.into_iter().chain(n(extractors).map(Target::Extractor)).chain(n(snippets).map(Target::Snippet)).collect()
    }

    pub fn label(self) -> String {
        match self {
            Target::PageText => "Page Text",
            Target::Html => "HTML",
            Target::Title => "Page Title",
            Target::Description => "Meta Description",
            Target::Keywords => "Meta Keywords",
            Target::H1 => "H1",
            Target::H2 => "H2",
            Target::Language => "Language",
            Target::Address => "Address",
            Target::ContentType => "Content Type",
            Target::Indexability => "Indexability",
            Target::IndexabilityStatus => "Indexability Status",
            Target::MetaRobots => "Meta Robots",
            Target::XRobotsTag => "X-Robots-Tag",
            Target::Canonical => "Canonical",
            Target::WordCount => "Word Count",
            Target::ReadingEase => "Flesch Reading Ease Score",
            Target::Size => "Size (Bytes)",
            Target::ResponseTime => "Response Time",
            Target::LastModified => "Last Modified",
            Target::CrawlDepth => "Crawl Depth",
            Target::PdfText => "PDF Content",
            Target::PdfAuthor => "Author",
            Target::PdfSubject => "Subject",
            Target::Image => "Image",
            Target::Extractor(i) => return format!("Extractor {}", u16::from(i) + 1),
            Target::Snippet(i) => return format!("JavaScript {}", u16::from(i) + 1),
        }
        .into()
    }

    /// How a prompt's text names it, in braces: `page_text`.
    pub fn id(self) -> String {
        let letters = self.label().to_lowercase().replace(|c: char| !c.is_ascii_alphanumeric(), "_");
        letters.split('_').filter(|w| !w.is_empty()).collect::<Vec<_>>().join("_")
    }

    /// What `r` has of it; empty when it has none. A picture is in words only its address: it goes with the request on
    /// its own.
    fn of(self, r: &PageRecord, settings: &Connection, area: &ContentArea) -> String {
        let cut = |text: String| match settings.limit_content {
            true => text.chars().skip(settings.content_start).take(settings.content_max).collect(),
            false => text,
        };
        let html = || r.html().unwrap_or_default();
        let pdf = |part: fn(&PdfDetails) -> &String| r.pdf.as_deref().map(part).cloned().unwrap_or_default();
        if self.item().is_some_and(|i| !r.has(i)) {
            return String::new();
        }
        match self {
            Target::PageText => cut(crate::spelling::plain_text(html(), area)),
            Target::Html => cut(html().to_string()),
            Target::Title => r.titles.join("\n"),
            Target::Description => r.meta_descriptions.join("\n"),
            Target::Keywords => r.meta_keywords.join("\n"),
            Target::H1 => r.h1.join("\n"),
            Target::H2 => r.h2.join("\n"),
            Target::Language => r.language.clone().unwrap_or_default(),
            Target::Address | Target::Image => r.address.clone(),
            Target::ContentType => r.content_type.clone(),
            Target::Indexability => r.indexability.label().into(),
            Target::IndexabilityStatus => r.indexability_status.clone(),
            Target::MetaRobots => r.meta_robots.join("\n"),
            Target::XRobotsTag => r.x_robots_tag.clone().unwrap_or_default(),
            Target::Canonical => r.canonicals.join("\n"),
            Target::WordCount => r.word_count.to_string(),
            Target::ReadingEase => r.audit.reading_ease.map(|n| format!("{n:.1}")).unwrap_or_default(),
            Target::Size => r.size_bytes.to_string(),
            Target::ResponseTime => format!("{:.3}", r.response_time_ms as f64 / 1000.0),
            Target::LastModified => r.last_modified.clone().unwrap_or_default(),
            Target::CrawlDepth => r.crawl_depth.to_string(),
            Target::PdfText => cut(pdf(|d| &d.text)),
            Target::PdfAuthor => pdf(|d| &d.author),
            Target::PdfSubject => pdf(|d| &d.subject),
            Target::Extractor(i) => r.audit.extracted.get(usize::from(i)).map(|v| v.join("\n")).unwrap_or_default(),
            Target::Snippet(i) => r.audit.snippets.get(usize::from(i)).map(|s| s.values.join("\n")).unwrap_or_default(),
        }
    }
}

/// A field added to the request as it is, such as `temperature`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Extra {
    pub name: String,
    pub value: String,
    /// Sent as a text rather than a number, `true`, `false` or other JSON.
    pub text: bool,
}

impl Extra {
    /// The value to send; `None` when it isn't what it says.
    pub fn json(&self) -> Option<serde_json::Value> {
        if self.text { Some(self.value.clone().into()) } else { serde_json::from_str(self.value.trim()).ok() }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prompt {
    /// The heading of its column.
    pub name: String,
    pub provider: Provider,
    pub kind: Kind,
    pub model: String,
    /// The type of URLs it runs on.
    pub content: Content,
    /// What to do with the content; for embeddings, a text written in front of it.
    pub text: String,
    /// Sent after the text. When `advanced`, the text names them in braces instead.
    pub targets: Vec<Target>,
    pub advanced: bool,
    /// Only pages in the segment of this name; empty: every page.
    pub segment: String,
    pub extra: Vec<Extra>,
    /// For models that take a search term in another way than the content it is searched in.
    pub query: Query,
}

/// How the terms of a Semantic Search are embedded.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Query {
    /// Written right in front of the term.
    pub prefix: String,
    /// Sent with the prompt's own parameters, in place of those of the same name.
    pub extra: Vec<Extra>,
}

impl Default for Prompt {
    fn default() -> Prompt {
        Prompt::new(String::new(), Provider::OpenAi)
    }
}

impl Prompt {
    pub fn new(name: String, provider: Provider) -> Prompt {
        Prompt {
            name,
            provider,
            kind: Kind::Text,
            model: provider.model(Kind::Text).into(),
            content: Content::Html,
            text: String::new(),
            targets: vec![Target::PageText],
            advanced: false,
            segment: String::new(),
            extra: Vec::new(),
            query: Query::default(),
        }
    }

    /// What to run, and on which text, to embed a search term. It is sent like the content unless something is set for
    /// terms.
    pub fn for_term(&self, term: &str) -> (Prompt, String) {
        if self.query == Query::default() {
            return (self.clone(), format!("{}{term}", self.text));
        }
        let replaced = |e: &&Extra| !self.query.extra.iter().any(|q| q.name.trim() == e.name.trim());
        let extra = self.extra.iter().filter(replaced).chain(&self.query.extra).cloned().collect();
        (Prompt { extra, ..self.clone() }, format!("{}{term}", self.query.prefix))
    }

    /// Moves it to another provider or kind, with a model that fits.
    pub fn set(&mut self, provider: Provider, kind: Kind) {
        let kind = if provider.kinds().contains(&kind) { kind } else { Kind::Text };
        if (provider, kind) != (self.provider, self.kind) {
            (self.provider, self.kind, self.model) = (provider, kind, provider.model(kind).into());
            self.settle();
        }
    }

    /// Runs it on another type of URLs, and sends what those have.
    pub fn run_on(&mut self, content: Content) {
        if content != self.content {
            self.content = content;
            self.settle();
        }
    }

    /// Lets go of what can't be sent, for something that can.
    fn settle(&mut self) {
        let before = self.targets.len();
        self.targets = self.targets.iter().copied().filter(|t| self.can_send(*t)).collect();
        if self.targets.is_empty() && before > 0 {
            let usual = [Target::PageText, Target::PdfText, Target::Image, Target::Address];
            self.targets.extend(usual.into_iter().find(|t| self.can_send(*t)));
        }
    }

    /// Whether the URLs it runs on can have `t`, and its model can take it. Most kinds of model take words only.
    pub fn can_send(&self, t: Target) -> bool {
        t.content().is_none_or(|c| c == self.content) && (t != Target::Image || matches!(self.kind, Kind::Text | Kind::Moderation))
    }

    /// Whether it sends `t`, chosen or named in the text.
    fn sends(&self, t: Target) -> bool {
        match self.names_targets() {
            true => split(&self.text).any(|x| matches!(x, Part::Named(id) if by_id(id) == Some(t))),
            false => self.targets.contains(&t),
        }
    }

    /// Whether the picture itself goes with the request.
    pub fn sends_image(&self) -> bool {
        self.can_send(Target::Image) && self.sends(Target::Image)
    }

    /// Whether the text itself names what is sent of the page. Only instructions can do that.
    fn names_targets(&self) -> bool {
        self.advanced && self.kind.instructed()
    }

    /// The words sent about `r`, or why nothing is.
    pub fn message(&self, r: &PageRecord, settings: &Connection, area: &ContentArea) -> Result<String, String> {
        let mut missing = Vec::new();
        let mut of = |t: Target| {
            let text = t.of(r, settings, area);
            if !text.trim().is_empty() {
                return text;
            }
            missing.push(t.label());
            settings.missing_text.clone()
        };
        let message = if self.names_targets() {
            split(&self.text)
                .map(|part| match part {
                    Part::Text(t) => t.to_string(),
                    Part::Named(id) => by_id(id).map_or_else(|| format!("{{{id}}}"), &mut of),
                })
                .collect()
        } else {
            let words: Vec<Target> = self.targets.iter().copied().filter(|t| *t != Target::Image).collect();
            let content = match words[..] {
                [one] => of(one),
                _ => words.iter().map(|t| format!("{}: {}", t.label(), of(*t))).collect::<Vec<_>>().join("\n\n"),
            };
            match self.kind {
                Kind::Text | Kind::Image if words.is_empty() => self.text.trim().to_string(),
                Kind::Text | Kind::Image => format!("{}\n\n{content}", self.text.trim()),
                Kind::Embeddings => format!("{}{content}", self.text),
                Kind::Moderation | Kind::Speech => content,
            }
        };
        if !missing.is_empty() && !settings.allow_missing {
            return Err(format!("{NO_CONTENT} {}", missing.join(", ")));
        }
        if message.trim().is_empty() && !self.sends_image() { Err(NOTHING.into()) } else { Ok(message) }
    }
}

const NO_CONTENT: &str = "Missing on the page:";
const NOTHING: &str = "There is nothing to send";

enum Part<'a> {
    Text(&'a str),
    Named(&'a str),
}

/// Keeps the prompts reading the same extractors or JavaScript extractions after their list changed:
/// `{extractor_1}` becomes `{extractor_2}` when the first one moved down, and `{removed}`, which
/// [`problem`] reports, when it's gone. `target` makes the target at a position; the lists hold the
/// names before and after.
pub fn follow(prompts: &mut [Prompt], target: fn(u8) -> Target, before: &[String], after: &[String]) {
    let at = |i: usize| u8::try_from(i).ok().map(target);
    // Where each one that isn't where it was went to; nowhere when it was removed.
    let moved: Vec<(Target, Option<Target>)> = before
        .iter()
        .enumerate()
        .filter(|(i, name)| after.get(*i) != Some(name))
        .map(|(i, name)| (i, after.iter().position(|n| n == name)))
        // Renamed, not moved.
        .filter(|(_, to)| to.is_some() || after.len() < before.len())
        .filter_map(|(i, to)| Some((at(i)?, to.and_then(at))))
        .collect();
    if moved.is_empty() {
        return;
    }
    let to = |t: &Target| moved.iter().find(|(old, _)| old == t).map_or(Some(*t), |(_, new)| *new);
    for p in prompts {
        p.targets = p.targets.iter().filter_map(to).collect();
        let text: String = split(&p.text)
            .map(|x| match x {
                Part::Text(t) => t.to_string(),
                Part::Named(id) => match moved.iter().find(|(old, _)| old.id() == id) {
                    Some((_, new)) => format!("{{{}}}", new.map_or_else(|| "removed".into(), Target::id)),
                    None => format!("{{{id}}}"),
                },
            })
            .collect();
        p.text = text;
    }
}

/// Takes a text apart at the names in braces. Braces around anything else are text, so a prompt can
/// show JSON.
fn split(text: &str) -> impl Iterator<Item = Part<'_>> {
    let mut rest = text;
    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let named = |at: usize| {
            let id = &rest[at + 1..at + rest[at..].find('}')?];
            (!id.is_empty() && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')).then_some(id)
        };
        let at = rest.match_indices('{').map(|(i, _)| i).find(|&i| named(i).is_some()).unwrap_or(rest.len());
        if at > 0 {
            let (text, after) = rest.split_at(at);
            rest = after;
            return Some(Part::Text(text));
        }
        let id = named(0)?;
        rest = &rest[id.len() + 2..];
        Some(Part::Named(id))
    })
}

fn by_id(id: &str) -> Option<Target> {
    Target::all(usize::from(u8::MAX), usize::from(u8::MAX)).into_iter().find(|t| t.id() == id)
}

/// How one provider is reached and paced, and what its prompts have in common. An empty text stands
/// for the provider's own.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Connection {
    /// Ask about every page as it's crawled.
    pub enabled: bool,
    /// Answered with the person's subscription instead of a key, by this model.
    pub use_plan: bool,
    pub plan_model: String,
    pub server: String,
    pub system_prompt: String,
    /// Send only a part of the page text and the HTML.
    pub limit_content: bool,
    /// The first character sent, and how many.
    pub content_start: usize,
    pub content_max: usize,
    /// Send a prompt although the page lacks something it names, with this in its place.
    pub allow_missing: bool,
    pub missing_text: String,
    pub timeout_secs: u64,
    pub per_minute: u32,
    /// Go as fast as the provider's answers say is allowed, where they say it.
    pub auto_pace: bool,
    /// The longest answer, in tokens (Anthropic).
    pub max_tokens: u32,
    /// Sent instead of the key, for services that speak OpenAI's language (OpenAI).
    #[serde(serialize_with = "crate::config::without_secrets")]
    pub headers: Vec<(String, String)>,
    pub paths: Paths,
}

impl Default for Connection {
    fn default() -> Connection {
        Connection {
            enabled: false,
            use_plan: false,
            plan_model: String::new(),
            server: String::new(),
            system_prompt: String::new(),
            limit_content: false,
            content_start: 0,
            content_max: 5000,
            allow_missing: false,
            missing_text: String::new(),
            timeout_secs: 120,
            per_minute: 60,
            auto_pace: true,
            max_tokens: 16_000,
            headers: Vec::new(),
            paths: Paths::default(),
        }
    }
}

/// Where on the server each kind of request goes (OpenAI and Ollama).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Paths {
    pub models: String,
    pub text: String,
    pub embeddings: String,
    pub moderation: String,
    pub image: String,
    pub speech: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AiConfig {
    pub prompts: Vec<Prompt>,
    pub openai: Connection,
    pub gemini: Connection,
    pub anthropic: Connection,
    pub ollama: Connection,
}

impl Default for AiConfig {
    fn default() -> AiConfig {
        let with = |per_minute| Connection { per_minute, ..Connection::default() };
        AiConfig { prompts: Vec::new(), openai: with(60), gemini: with(10), anthropic: with(50), ollama: with(600) }
    }
}

impl AiConfig {
    pub fn of(&self, p: Provider) -> &Connection {
        match p {
            Provider::OpenAi => &self.openai,
            Provider::Gemini => &self.gemini,
            Provider::Anthropic => &self.anthropic,
            Provider::Ollama => &self.ollama,
        }
    }

    /// The server `p` is asked at: the one named, else its own.
    pub fn server(&self, p: Provider) -> &str {
        let named = self.of(p).server.trim().trim_end_matches('/');
        if named.is_empty() { p.server() } else { named }
    }

    pub fn of_mut(&mut self, p: Provider) -> &mut Connection {
        match p {
            Provider::OpenAi => &mut self.openai,
            Provider::Gemini => &mut self.gemini,
            Provider::Anthropic => &mut self.anthropic,
            Provider::Ollama => &mut self.ollama,
        }
    }

    /// Whether the prompts of `p` are answered with the person's subscription instead of a key.
    pub fn on_plan(&self, p: Provider) -> bool {
        p != Provider::Ollama && self.of(p).use_plan
    }

    /// The model a subscription answers with; empty for the one its tool would take.
    pub fn plan_model(&self, p: Provider) -> &str {
        match self.of(p).plan_model.trim() {
            // The smallest: many pages use up a subscription fast.
            "" if p == Provider::Anthropic => "haiku",
            model => model,
        }
    }

    /// The model that answers `x`: a subscription has its own.
    pub fn model_of<'a>(&'a self, x: &'a Prompt) -> &'a str {
        if self.on_plan(x.provider) { self.plan_model(x.provider) } else { x.model.trim() }
    }

    pub fn prompts_of(&self, p: Provider) -> impl Iterator<Item = &Prompt> {
        self.prompts.iter().filter(move |x| x.provider == p)
    }

    /// Puts back the prompts of one provider after an edit of their list. Those of the others keep their places, as the
    /// columns do; one more comes last.
    pub fn set_prompts_of(&mut self, p: Provider, own: Vec<Prompt>) {
        let mut own = own.into_iter();
        let old = std::mem::take(&mut self.prompts);
        self.prompts = old.into_iter().filter_map(|x| if x.provider == p { own.next() } else { Some(x) }).collect();
        self.prompts.extend(own);
    }
}

/// The presets a provider comes with: (name, comments, prompt). Their prompts are our own words.
pub fn system_presets(p: Provider) -> Vec<(&'static str, &'static str, Prompt)> {
    let text = |name: &str, content: Content, ask: &str| {
        let mut x = Prompt::new(name.into(), p);
        x.run_on(content);
        x.text = ask.into();
        x
    };
    let kind = |name: &str, k: Kind, prefix: &str, query: &str| {
        let mut x = Prompt::new(name.into(), p);
        x.set(p, k);
        (x.text, x.query.prefix) = (prefix.into(), query.into());
        x
    };
    let mut list = vec![
        (
            "Sentiment of Page",
            "The tone of the page's text, in one word",
            text("Sentiment of Page", Content::Html, "In one word, is the tone of this text positive, negative or neutral?"),
        ),
        (
            "Language of Page",
            "The main language of the page's text, in one word",
            text("Language of Page", Content::Html, "Which language is most of this text written in? Answer with its English name only."),
        ),
        (
            "Search Intent of Page",
            "Informational, navigational, commercial or transactional",
            text(
                "Search Intent of Page",
                Content::Html,
                "What does someone who lands on this page most likely want? Answer with one word: informational, navigational, commercial or transactional.",
            ),
        ),
        (
            "Alt Text for Images",
            "A short description of each crawled image, to use as its alt text",
            text(
                "Alt Text for Images",
                Content::Image,
                "Describe this image in one plain sentence of at most 20 words, as its alt text would. Answer with the sentence only.",
            ),
        ),
    ];
    if p.kinds().contains(&Kind::Embeddings) {
        let query = if p == Provider::Ollama { "Represent this sentence for searching relevant passages: " } else { "" };
        list.push((
            "Embeddings of Page",
            "The page's text as numbers, for semantic similarity and search",
            kind("Embeddings of Page", Kind::Embeddings, "", query),
        ));
    }
    if p == Provider::OpenAi {
        let mut small = kind("Smaller Embeddings of Page", Kind::Embeddings, "", "");
        small.extra.push(Extra { name: "dimensions".into(), value: "256".into(), text: false });
        list.push(("Smaller Embeddings of Page", "Fewer numbers for each page: less memory, a little less precise", small));
        list.push(("Harmful Content", "Whether the page's text is harmful or unsafe, and in which way", kind("Harmful Content", Kind::Moderation, "", "")));
    }
    if p == Provider::Gemini {
        let task = |t: &str| format!("task: {t} | query: ");
        let search = task("search result");
        list.push((
            "Embeddings of Page for Similarity",
            "Tuned for finding pages that say the same",
            kind("Embeddings of Page for Similarity", Kind::Embeddings, &task("sentence similarity"), &search),
        ));
        list.push((
            "Embeddings of Page for Clusters",
            "Tuned for grouping pages, as the Content Cluster Diagram does",
            kind("Embeddings of Page for Clusters", Kind::Embeddings, &task("clustering"), &search),
        ));
    }
    list
}

/// Most prompts in all: each is a column.
pub const MAX_PROMPTS: usize = 100;

/// Why a subscription can't answer `x`; none when it can.
pub fn plan_refuses(x: &Prompt) -> Option<&'static str> {
    match x.kind {
        Kind::Text if x.provider == Provider::Gemini && x.sends_image() => Some("A Gemini subscription can't be sent images; that needs an API key"),
        Kind::Text => None,
        _ => Some("A subscription only runs prompts of the type Text; the others need an API key"),
    }
}

/// What is wrong with the prompts, if anything: (its position, why).
pub fn problem(c: &crate::CrawlConfig) -> Option<(usize, String)> {
    let list = &c.ai.prompts;
    if list.len() > MAX_PROMPTS {
        return Some((MAX_PROMPTS, format!("At most {MAX_PROMPTS} prompts")));
    }
    let snippets = c.snippets.iter().filter(|s| s.kind == crate::snippets::SnippetKind::Extraction).count();
    let known = Target::all(c.extractors.len(), snippets);
    list.iter().enumerate().find_map(|(i, p)| {
        let name = p.name.trim();
        let known: Vec<Target> = known.iter().copied().filter(|t| p.can_send(*t)).collect();
        let named: Vec<&str> = split(&p.text).filter_map(|x| if let Part::Named(id) = x { Some(id) } else { None }).collect();
        let why = if name.is_empty() {
            "Enter a name".into()
        } else if list.iter().take(i).any(|o| o.name.trim().eq_ignore_ascii_case(name)) {
            "Another prompt has this name".into()
        } else if !p.provider.kinds().contains(&p.kind) {
            "The provider has no such models".into()
        } else if let Some(why) = plan_refuses(p).filter(|_| c.ai.on_plan(p.provider)) {
            why.into()
        } else if p.model.trim().is_empty() || p.model.contains(|c: char| c.is_whitespace() || matches!(c, '?' | '#' | '%')) {
            "Enter a model's name".into()
        } else if p.kind.instructed() && p.text.trim().is_empty() {
            "Enter a prompt".into()
        } else if p.names_targets() && named.is_empty() {
            "Name at least one part of the page in the prompt, such as {page_text}".into()
        } else if let Some(id) = named.iter().find(|id| p.names_targets() && !known.iter().any(|t| t.id() == **id)) {
            format!("No part of a page has this name: {{{id}}}")
        } else if !p.names_targets() && (p.targets.is_empty() || p.targets.iter().any(|t| !known.contains(t))) {
            "Choose what to send of the page".into()
        } else if p.sends(Target::PdfText) && !c.pdf.store {
            "Turn on Store PDF in Configuration > Crawl > Extraction to send what PDFs say".into()
        } else if (p.sends(Target::PdfAuthor) || p.sends(Target::PdfSubject)) && !c.pdf.properties {
            "Turn on Extract PDF Properties in Configuration > Crawl > Extraction to send them".into()
        } else if !p.segment.is_empty() && !c.segments.iter().any(|s| s.name.trim() == p.segment) {
            "There is no segment of this name".into()
        } else if p.extra.iter().chain(p.query.extra.iter().filter(|_| p.kind == Kind::Embeddings)).any(|e| e.name.trim().is_empty() || e.json().is_none()) {
            "A parameter has no name, or its value is no number".into()
        } else {
            return None;
        };
        Some((i, why))
    })
}

/// What came of one prompt on one page.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Answer {
    Text(String),
    Embedding(Vec<f32>),
    /// A picture or a sound the model made, as a file.
    File(#[serde(with = "crate::page::file_bytes::whole")] Arc<Vec<u8>>),
    Failed(String),
}

impl Answer {
    /// The cell in the prompt's column; a failure shows in the status column.
    pub fn text(&self) -> String {
        match self {
            Answer::Text(t) => t.clone(),
            Answer::Embedding(v) => v.iter().map(f32::to_string).collect::<Vec<_>>().join(", "),
            Answer::File(f) => format!("{}, {} KB", ending(f).to_uppercase(), f.len().div_ceil(1024)),
            Answer::Failed(_) => String::new(),
        }
    }
}

/// The ending a made file's name gets, from what is in it: `bin` when that isn't known.
pub fn ending(file: &[u8]) -> &'static str {
    match crate::image_size::media_type(file) {
        Some("image/png") => return "png",
        Some("image/gif") => return "gif",
        Some("image/jpeg") => return "jpg",
        Some(_) => return "webp",
        None => {}
    }
    match file {
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'A', b'V', b'E', ..] => "wav",
        [b'I', b'D', b'3', ..] => "mp3",
        [b'O', b'g', b'g', b'S', ..] => "ogg",
        [b'f', b'L', b'a', b'C', ..] => "flac",
        // Both start a frame alike; only MP3 names a layer.
        [0xff, b, ..] if b & 0xf6 == 0xf0 => "aac",
        [0xff, b, ..] if b & 0xe0 == 0xe0 => "mp3",
        _ => "bin",
    }
}

/// Whether a made file is a picture, not a sound.
pub fn is_picture(file: &[u8]) -> bool {
    crate::image_size::media_type(file).is_some()
}

/// A page's answers, by the prompts' names.
pub type Answers = BTreeMap<String, Answer>;

/// Whether the prompts in `names` were answered, in one line; what failed is named.
pub fn status(answers: &Answers, names: &[String]) -> String {
    let of: Vec<(&String, &Answer)> = names.iter().filter_map(|n| Some((n, answers.get(n)?))).collect();
    let failed: Vec<String> = of.iter().filter_map(|(n, a)| if let Answer::Failed(why) = a { Some(format!("{n}: {why}")) } else { None }).collect();
    match (of.is_empty(), failed.is_empty()) {
        (true, _) => String::new(),
        (_, true) => "Success".into(),
        _ => failed.join("; "),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_system_preset_can_be_used_as_it_is() {
        for p in Provider::ALL {
            let presets = system_presets(p);
            assert!(!presets.is_empty());
            for (name, _, x) in presets {
                let c = crate::CrawlConfig { ai: AiConfig { prompts: vec![x.clone()], ..AiConfig::default() }, ..crate::CrawlConfig::default() };
                assert_eq!(problem(&c), None, "{p:?} {name}");
                assert_eq!(x.provider, p);
            }
        }
    }

    use super::*;

    fn page() -> PageRecord {
        let mut r = PageRecord::new("https://a.test/shoes".into(), true, 1);
        r.titles = vec!["Shoes".into()];
        r.source = Some("<html><head><title>Shoes</title></head><body><p>Red shoes.</p><p>Blue ones.</p></body></html>".into());
        r
    }

    fn sent(p: &Prompt, c: &Connection) -> Result<String, String> {
        p.message(&page(), c, &ContentArea::default())
    }

    #[test]
    fn a_search_term_has_a_prefix_and_parameters_of_its_own() {
        let e = |name: &str, value: &str| Extra { name: name.into(), value: value.into(), text: true };
        let mut p = Prompt { text: "passage: ".into(), extra: vec![e("task", "document"), e("size", "big")], ..Prompt::default() };
        assert_eq!(p.for_term("shoes"), (p.clone(), "passage: shoes".into()), "nothing set: like the content");
        p.query = Query { prefix: "query: ".into(), extra: vec![e("task", "query")] };
        let (run, text) = p.for_term("shoes");
        assert_eq!((run.extra, text.as_str()), (vec![e("size", "big"), e("task", "query")], "query: shoes"));
    }

    #[test]
    fn a_prompt_follows_the_extractors_it_reads() {
        let prompt =
            Prompt { text: r#"{extractor_1} and {extractor_2}, {"ok": 1}"#.into(), targets: vec![Target::Extractor(0), Target::Title], ..Prompt::default() };
        let after = |before: &[&str], after: &[&str]| {
            let names = |l: &[&str]| l.iter().map(|n| (*n).to_string()).collect::<Vec<_>>();
            let mut p = [prompt.clone()];
            follow(&mut p, Target::Extractor, &names(before), &names(after));
            let [p] = p;
            (p.text, p.targets)
        };
        let same = (prompt.text.clone(), prompt.targets.clone());
        assert_eq!(after(&["a", "b"], &["a", "b", "c"]), same);
        assert_eq!(after(&["a", "b"], &["new", "b"]), same, "a new name is the same extractor");
        let swapped = (r#"{extractor_2} and {extractor_1}, {"ok": 1}"#.to_string(), vec![Target::Extractor(1), Target::Title]);
        assert_eq!(after(&["a", "b"], &["b", "a"]), swapped);
        let gone = (r#"{removed} and {extractor_1}, {"ok": 1}"#.to_string(), vec![Target::Title]);
        assert_eq!(after(&["a", "b"], &["b"]), gone);
    }

    #[test]
    fn a_prompt_is_sent_with_the_parts_of_the_page_it_names() {
        let c = Connection::default();
        let simple = Prompt { text: "Sum up".into(), ..Prompt::default() };
        assert_eq!(sent(&simple, &c).expect("a message"), "Sum up\n\nRed shoes.\nBlue ones.");
        let two = Prompt { targets: vec![Target::Title, Target::Address], ..simple.clone() };
        assert_eq!(sent(&two, &c).expect("a message"), "Sum up\n\nPage Title: Shoes\n\nAddress: https://a.test/shoes");
        let advanced = Prompt { text: r#"Is "{page_title}" good? Say {"ok": true} {or}"#.into(), advanced: true, ..simple.clone() };
        assert_eq!(sent(&advanced, &c).expect("a message"), r#"Is "Shoes" good? Say {"ok": true} {or}"#);
        let prefix = Prompt { text: "query: ".into(), kind: Kind::Embeddings, targets: vec![Target::Title], ..simple };
        assert_eq!(sent(&prefix, &c).expect("a message"), "query: Shoes");
    }

    #[test]
    fn a_prompt_sends_only_what_its_type_of_urls_has() {
        let mut p = Prompt { targets: vec![Target::Title, Target::Address], text: "Say".into(), ..Prompt::default() };
        p.run_on(Content::Pdf);
        assert_eq!(p.targets, [Target::Address], "a PDF is no page, but has an address");
        p.targets = vec![Target::PdfText];
        p.run_on(Content::Image);
        assert_eq!((&p.targets[..], p.sends_image()), (&[Target::Image][..], true));
        assert_eq!(sent(&p, &Connection::default()).expect("a message"), "Say", "the picture goes beside the words");
        let named = Prompt { text: "Is {image} fine?".into(), advanced: true, targets: Vec::new(), ..p.clone() };
        assert!(named.sends_image());
        p.set(Provider::OpenAi, Kind::Embeddings);
        assert!(!p.sends_image() && !p.targets.is_empty(), "embeddings are made of words");
    }

    #[test]
    fn what_a_pdf_says_is_sent_only_when_the_crawl_keeps_it() {
        let mut p = Prompt { name: "a".into(), text: "Sum up".into(), ..Prompt::default() };
        p.run_on(Content::Pdf);
        let mut c = crate::CrawlConfig::default();
        c.ai.prompts = vec![p.clone()];
        c.pdf.store = false;
        assert!(problem(&c).is_some_and(|(_, why)| why.contains("Store PDF")));
        c.pdf.store = true;
        assert_eq!(problem(&c), None);
        let mut r = PageRecord::new("https://a.test/a.pdf".into(), true, 1);
        r.pdf = Some(Box::new(PdfDetails { text: "A manual".into(), ..PdfDetails::default() }));
        assert_eq!(p.message(&r, &Connection::default(), &ContentArea::default()).expect("a message"), "Sum up\n\nA manual");
    }

    #[test]
    fn a_page_without_the_content_is_left_out_unless_allowed() {
        let p = Prompt { text: "Sum up".into(), targets: vec![Target::H1], ..Prompt::default() };
        assert_eq!(sent(&p, &Connection::default()), Err("Missing on the page: H1".into()));
        let allowed = Connection { allow_missing: true, missing_text: "none".into(), ..Connection::default() };
        assert_eq!(sent(&p, &allowed).expect("a message"), "Sum up\n\nnone");
        let moderation = Prompt { kind: Kind::Moderation, ..p };
        let empty = Connection { allow_missing: true, ..Connection::default() };
        assert_eq!(sent(&moderation, &empty), Err(NOTHING.into()), "the content is all there is to it");
    }

    #[test]
    fn long_content_is_cut_where_the_settings_say() {
        let p = Prompt { kind: Kind::Moderation, ..Prompt::default() };
        let c = Connection { limit_content: true, content_start: 4, content_max: 5, ..Connection::default() };
        assert_eq!(sent(&p, &c).expect("a message"), "shoes");
    }

    #[test]
    fn the_prompts_of_a_provider_are_put_back_between_those_of_others() {
        let prompt = |name: &str, p: Provider| Prompt::new(name.into(), p);
        let after = |own: &[&str]| {
            let prompts = vec![prompt("a", Provider::OpenAi), prompt("other", Provider::Gemini), prompt("b", Provider::OpenAi)];
            let mut ai = AiConfig { prompts, ..AiConfig::default() };
            ai.set_prompts_of(Provider::OpenAi, own.iter().map(|n| prompt(n, Provider::OpenAi)).collect());
            ai.prompts.into_iter().map(|x| x.name).collect::<Vec<_>>()
        };
        assert_eq!(after(&["a", "b"]), ["a", "other", "b"], "nothing changed");
        assert_eq!(after(&["b", "a"]), ["b", "other", "a"]);
        assert_eq!(after(&["b"]), ["b", "other"]);
        assert_eq!(after(&["a", "b", "c"]), ["a", "other", "b", "c"]);
    }

    #[test]
    fn prompts_that_cannot_run_are_named() {
        let good = Prompt { name: "Sum".into(), text: "Sum up".into(), ..Prompt::default() };
        let why = |change: fn(&mut Prompt)| {
            let mut p = good.clone();
            change(&mut p);
            let ai = AiConfig { prompts: vec![Prompt { name: "First".into(), ..good.clone() }, p], ..AiConfig::default() };
            problem(&crate::CrawlConfig { ai, ..Default::default() }).map(|(i, why)| (i, why.split(' ').take(3).collect::<Vec<_>>().join(" ")))
        };
        assert_eq!(why(|_| ()), None);
        for (change, says) in [
            ((|p| p.name = "first".into()) as fn(&mut Prompt), "Another prompt has"),
            (|p| p.model = "a b".into(), "Enter a model's"),
            (|p| p.text.clear(), "Enter a prompt"),
            (|p| p.advanced = true, "Name at least"),
            (|p| (p.advanced, p.text) = (true, "{extractor_1}".into()), "No part of"),
            (|p| p.targets.clear(), "Choose what to"),
            (|p| p.segment = "Blog".into(), "There is no"),
            (|p| p.extra.push(Extra { name: "temperature".into(), value: "warm".into(), text: false }), "A parameter has"),
        ] {
            assert_eq!(why(change), Some((1, says.into())));
        }
    }

    #[test]
    fn a_made_file_is_known_by_what_is_in_it_and_kept_in_a_saved_crawl() {
        for (start, is) in [
            (&b"\x89PNG\r\n"[..], "png"),
            (b"RIFF\0\0\0\0WAVEfmt ", "wav"),
            (b"RIFF\0\0\0\0WEBPVP8 ", "webp"),
            (&[0xff, 0xfb, 0x90], "mp3"),
            (&[0xff, 0xf1, 0x50], "aac"),
            (&[0xff, 0xd8, 0xff], "jpg"),
            (b"hello", "bin"),
        ] {
            assert_eq!(ending(start), is);
        }
        let made = Answer::File(Arc::new(vec![0xff, 0xfb, 0, 200]));
        let saved = serde_json::to_string(&made).expect("saved");
        assert_eq!(serde_json::from_str::<Answer>(&saved).expect("read"), made);
    }

    #[test]
    fn the_status_names_the_prompts_that_failed() {
        let names = ["A".to_string(), "B".to_string()];
        let mut answers = Answers::from([("A".to_string(), Answer::Text("x".into()))]);
        assert_eq!(status(&answers, &names), "Success");
        answers.insert("B".into(), Answer::Failed("Overloaded".into()));
        assert_eq!(status(&answers, &names), "B: Overloaded");
        assert_eq!(status(&answers, &["C".to_string()]), "", "nobody asked");
    }
}
