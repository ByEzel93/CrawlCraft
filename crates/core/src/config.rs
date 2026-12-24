//! Crawl settings and the thresholds the filters use. Values and where they came from are listed
//! in MECHANICS.md. A configuration saves and loads as JSON (profiles); passwords are never saved.

use crate::page::LinkKind;
use serde::{Deserialize, Serialize};

/// What the crawl does with the cookies sites set.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CookieStorage {
    /// Cookies are read and shown, never sent back.
    DoNotStore,
    /// Kept while one page is fetched (its snapshot included), forgotten before the next page.
    #[default]
    SessionOnly,
    /// Kept and sent back during the whole crawl.
    Persistent,
}

impl CookieStorage {
    pub const ALL: [CookieStorage; 3] = [CookieStorage::DoNotStore, CookieStorage::SessionOnly, CookieStorage::Persistent];

    pub fn label(self) -> &'static str {
        match self {
            CookieStorage::DoNotStore => "Do Not Store",
            CookieStorage::SessionOnly => "Session Only",
            CookieStorage::Persistent => "Persistent",
        }
    }
}

/// Which URLs of the site a crawl goes through: one choice for the settings behind it
/// ([`CrawlConfig::scope`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// Every URL on the start URL's host.
    Subdomain,
    /// Only URLs in the start URL's folder and below.
    Subfolder,
    /// Every URL on the site's domain, whatever the subdomain.
    AllSubdomains,
    /// The start URL alone.
    ExactUrl,
}

impl Scope {
    pub const ALL: [Scope; 4] = [Scope::Subdomain, Scope::Subfolder, Scope::AllSubdomains, Scope::ExactUrl];

    pub fn label(self) -> &'static str {
        match self {
            Scope::Subdomain => "Subdomain",
            Scope::Subfolder => "Subfolder",
            Scope::AllSubdomains => "All Subdomains",
            Scope::ExactUrl => "Exact URL",
        }
    }
}

/// Reads `crawl_outside_folder`, which profiles and crawls saved by 0.1.6 and before hold as the
/// name of a scope.
fn outside_folder<'de, D: serde::Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Saved {
        Now(bool),
        Before(String),
    }
    Ok(match Saved::deserialize(d)? {
        Saved::Now(on) => on,
        Saved::Before(scope) => scope != "Subfolder",
    })
}

/// How pages are read: as sent, or after running their JavaScript in a browser.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Rendering {
    #[default]
    TextOnly,
    /// Text only, but `#!` URLs and pages with `<meta name="fragment" content="!">` are fetched in
    /// their `?_escaped_fragment_=` form, as the retired AJAX crawling scheme asked.
    OldAjax,
    JavaScript,
}

impl Rendering {
    pub const ALL: [Rendering; 3] = [Rendering::TextOnly, Rendering::OldAjax, Rendering::JavaScript];
    pub fn label(self) -> &'static str {
        match self {
            Rendering::TextOnly => "Text Only",
            Rendering::OldAjax => "Old AJAX Crawling Scheme",
            Rendering::JavaScript => "JavaScript",
        }
    }
}

/// When the rendered page is captured after its load event.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RenderWait {
    PageLoad,
    FixedTimeout,
    #[default]
    NetworkIdle,
}

impl RenderWait {
    pub const ALL: [RenderWait; 3] = [RenderWait::PageLoad, RenderWait::FixedTimeout, RenderWait::NetworkIdle];
    pub fn label(self) -> &'static str {
        match self {
            RenderWait::PageLoad => "Page Load",
            RenderWait::FixedTimeout => "Fixed Timeout",
            RenderWait::NetworkIdle => "Network Idle",
        }
    }
}

/// A rendering window preset: name, width, height, scaling factor, mobile, touch, resize to content.
pub struct WindowPreset {
    pub name: &'static str,
    pub width: u32,
    pub height: u32,
    pub scale: f32,
    pub mobile: bool,
    pub touch: bool,
    pub resize: bool,
}

const fn preset(name: &'static str, width: u32, height: u32, scale: f32, mobile: bool, resize: bool) -> WindowPreset {
    WindowPreset { name, width, height, scale, mobile, touch: mobile, resize }
}

/// The rendering window presets, in the modelled program's order; the last one is "Custom".
pub const WINDOW_PRESETS: [WindowPreset; 17] = [
    preset("Googlebot Mobile: Smartphone", 411, 731, 1.0, true, true),
    preset("Googlebot Desktop", 1024, 768, 1.0, false, true),
    preset("iPhone 6/7/8", 375, 667, 2.0, true, false),
    preset("iPhone 6/7/8 Plus", 414, 736, 2.0, true, false),
    preset("iPhone X", 375, 812, 3.0, true, false),
    preset("iPhone 11", 414, 896, 2.0, true, false),
    preset("Galaxy S4/5/6", 360, 640, 2.0, true, false),
    preset("Galaxy S8/9", 360, 740, 2.0, true, false),
    preset("iPad", 1024, 768, 2.0, true, false),
    preset("iPad Pro", 1366, 1024, 2.0, true, false),
    preset("Tablet", 1366, 768, 1.0, true, false),
    preset("Netbook", 1280, 800, 1.0, false, false),
    preset("Ultrabook", 1366, 768, 1.0, false, false),
    preset("Large Ultrabook", 1400, 900, 1.0, false, false),
    preset("Desktop", 1600, 900, 1.0, false, false),
    preset("Large Desktop", 1920, 1080, 1.0, false, false),
    preset("Custom", 1920, 1080, 1.0, false, true),
];

/// How Archive Website keeps what it saves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ArchiveFormat {
    /// One file with every request and answer.
    Warc,
    /// A file for each URL, in folders that follow the URL's path.
    #[default]
    Files,
}

impl ArchiveFormat {
    pub const ALL: [ArchiveFormat; 2] = [ArchiveFormat::Warc, ArchiveFormat::Files];

    pub fn label(self) -> &'static str {
        match self {
            ArchiveFormat::Warc => "WARC",
            ArchiveFormat::Files => "Hierarchical URL Archive",
        }
    }

    pub fn help(self) -> &'static str {
        match self {
            ArchiveFormat::Warc => "One file with every request and answer as the server sent it, in the format that web archives and their tools share.",
            ArchiveFormat::Files => {
                "Save each page (as rendered, in JavaScript mode) and file the crawl fetches to a folder, laid out by site and path, to browse offline."
            }
        }
    }
}

/// JavaScript rendering settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RenderConfig {
    pub mode: Rendering,
    pub wait: RenderWait,
    /// Seconds after the load event (Fixed Timeout waits this long; Network Idle at most this).
    pub ajax_timeout_secs: f32,
    /// Index into [`WINDOW_PRESETS`].
    pub preset: usize,
    pub width: u32,
    pub height: u32,
    pub scale: f32,
    pub mobile: bool,
    pub touch: bool,
    /// Grow the window to the page's full height before the screenshot.
    pub resize_to_content: bool,
    /// Seconds to wait after that resize.
    pub resize_secs: u32,
    /// Swap width and height.
    pub rotate: bool,
    pub screenshots: bool,
    pub console_log: bool,
    /// Read what shadow roots hold as part of the page.
    pub flatten_shadow_dom: bool,
    /// Read what iframes of the page's own origin hold as part of the page.
    pub flatten_iframes: bool,
    /// Archive Website: save what the crawl fetches under `archive_folder`, as `archive_format` says.
    pub archive: bool,
    pub archive_format: ArchiveFormat,
    pub archive_folder: String,
}

impl RenderConfig {
    /// Copies a preset's window into the settings.
    pub fn apply_preset(&mut self, i: usize) {
        if let Some(p) = WINDOW_PRESETS.get(i) {
            self.preset = i;
            (self.width, self.height, self.scale, self.mobile, self.touch, self.resize_to_content) = (p.width, p.height, p.scale, p.mobile, p.touch, p.resize);
        }
    }

    /// The window size the page is drawn at, after rotation.
    pub fn window(&self) -> (u32, u32) {
        if self.rotate { (self.height, self.width) } else { (self.width, self.height) }
    }
}

impl Default for RenderConfig {
    fn default() -> Self {
        let mut r = RenderConfig {
            mode: Rendering::TextOnly,
            wait: RenderWait::NetworkIdle,
            ajax_timeout_secs: 5.0,
            preset: 0,
            width: 0,
            height: 0,
            scale: 1.0,
            mobile: false,
            touch: false,
            resize_to_content: false,
            resize_secs: 1,
            rotate: false,
            screenshots: true,
            console_log: false,
            flatten_shadow_dom: true,
            flatten_iframes: true,
            archive: false,
            archive_format: ArchiveFormat::default(),
            archive_folder: String::new(),
        };
        r.apply_preset(0);
        r
    }
}

/// A limit that can be switched off without forgetting its value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Limit {
    pub on: bool,
    pub value: u32,
}

impl Limit {
    pub const fn off(value: u32) -> Limit {
        Limit { on: false, value }
    }

    /// Whether `n` goes over the limit.
    pub fn exceeded(&self, n: u32) -> bool {
        self.on && n > self.value
    }
}

/// What URL Rewriting does to `www.` or a trailing slash.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Normalise {
    #[default]
    None,
    Add,
    Remove,
}

impl Normalise {
    pub const ALL: [Normalise; 3] = [Normalise::None, Normalise::Add, Normalise::Remove];
    pub fn label(self) -> &'static str {
        match self {
            Normalise::None => "None",
            Normalise::Add => "Add",
            Normalise::Remove => "Remove",
        }
    }
}

/// How URL Rewriting writes percent-escapes (`%2f`) in a URL's path, query and fragment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PercentEncoding {
    /// Left as found.
    None,
    /// Hex digits upper-case (`%2F`), and escapes of letters, digits and `-._~` decoded.
    #[default]
    Uppercase,
    /// Hex digits lower-case (`%2f`), and escapes of letters, digits and `-._~` decoded.
    Lowercase,
}

impl PercentEncoding {
    pub const ALL: [PercentEncoding; 3] = [PercentEncoding::None, PercentEncoding::Uppercase, PercentEncoding::Lowercase];
    pub fn label(self) -> &'static str {
        match self {
            PercentEncoding::None => "None",
            PercentEncoding::Uppercase => "Uppercase",
            PercentEncoding::Lowercase => "Lowercase",
        }
    }
}

/// Configuration > URL Rewriting: changes made to every discovered URL before it's queued.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UrlRewrite {
    pub www: Normalise,
    pub trailing_slash: Normalise,
    pub https: bool,
    pub lowercase: bool,
    pub percent_encoding: PercentEncoding,
    /// Query parameter names to drop.
    pub remove_params: Vec<String>,
    /// Regex and replacement pairs, applied in order.
    pub replace: Vec<(String, String)>,
    pub case_insensitive: bool,
}

/// One set of credentials for standards based (HTTP) authentication.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Credential {
    /// A URL prefix or a host name.
    pub target: String,
    pub username: String,
    pub password: String,
}

/// Leaves out the password.
impl std::fmt::Debug for Credential {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Credential").field("target", &self.target).field("username", &self.username).finish_non_exhaustive()
    }
}

/// What a browser held once the person had logged in to a site through its own form.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SiteLogin {
    /// The site logged in to, as an origin (`https://www.example.com`).
    pub site: String,
    pub cookies: Vec<crate::cookies::Kept>,
    /// The names and values of the site's two storages, for pages rendered with JavaScript.
    pub local_storage: Vec<(String, String)>,
    pub session_storage: Vec<(String, String)>,
}

/// Says how much it holds, and nothing of it.
impl std::fmt::Debug for SiteLogin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SiteLogin").field("site", &self.site).field("cookies", &self.cookies.len()).finish_non_exhaustive()
    }
}

/// Configuration > Authentication. Never saved with a profile: only encrypted, for a person who wants it remembered.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Authentication {
    /// Answer HTTP authentication, and ask for a password that isn't known.
    pub allow: bool,
    pub credentials: Vec<Credential>,
    pub logins: Vec<SiteLogin>,
}

impl Default for Authentication {
    fn default() -> Self {
        Authentication { allow: true, credentials: Vec::new(), logins: Vec::new() }
    }
}

impl Authentication {
    /// The cookies of every site logged in to.
    pub fn cookies(&self) -> impl Iterator<Item = &crate::cookies::Kept> {
        self.logins.iter().flat_map(|l| &l.cookies)
    }
}

/// Settings of the app rather than of a crawl (the Settings dialog): the network and the browser
/// used for JavaScript rendering. Never saved with a configuration profile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemSettings {
    pub proxy: Option<ProxySettings>,
    /// Connect over IPv4 only.
    pub ipv4_only: bool,
    /// The Chrome or Chromium to render with; `None` looks for an installed one.
    pub browser: Option<String>,
    /// Never start a browser: no JavaScript rendering and no login in a browser window.
    pub no_browser: bool,
    /// Certificates (DER) trusted on top of the usual ones, for sites signed by a private
    /// authority (an intranet, say).
    pub trusted_certs: Vec<Vec<u8>>,
}

impl Default for SystemSettings {
    fn default() -> Self {
        SystemSettings { proxy: None, ipv4_only: true, browser: None, no_browser: false, trusted_certs: Vec::new() }
    }
}

/// A text that is never written down: not in a profile, a saved crawl or a log.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Secret(pub String);

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.0.is_empty() { "Secret(none)" } else { "Secret(set)" })
    }
}

/// Whether a request header of this name holds a key, a password or a session.
pub fn is_secret_header(name: &str) -> bool {
    let name = name.to_ascii_lowercase().replace('_', "-");
    ["authorization", "cookie", "token", "secret", "password", "api-key", "apikey"].iter().any(|s| name.contains(s))
}

pub(crate) fn without_secrets<S: serde::Serializer>(headers: &[(String, String)], s: S) -> Result<S::Ok, S::Error> {
    s.collect_seq(headers.iter().filter(|(name, _)| !is_secret_header(name)))
}

/// What Configuration › API Access connects with. Kept in memory only.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ApiAccess {
    pub pagespeed_key: Secret,
    /// Where the PageSpeed API is, when not at Google (the tests' own server).
    pub pagespeed_endpoint: Option<String>,
    pub majestic_key: Secret,
    /// Where Majestic's API is, when not at Majestic (the tests' own server).
    pub majestic_endpoint: Option<String>,
    pub ahrefs_key: Secret,
    /// Where Ahrefs' API is, when not at Ahrefs (the tests' own server).
    pub ahrefs_endpoint: Option<String>,
    pub moz_token: Secret,
    /// Where Moz's API is, when not at Moz (the tests' own server).
    pub moz_endpoint: Option<String>,
    /// The AI providers' keys.
    pub ai_keys: std::collections::BTreeMap<crate::ai::Provider, Secret>,
    pub google: GoogleAccess,
    pub chatgpt: ChatGptAccess,
    /// Programs that stand in for the providers' own tools (the tests' own). A profile can't name any.
    pub tools: std::collections::BTreeMap<crate::ai::Provider, std::path::PathBuf>,
}

/// A pass to a service a person signed in to, and what a new one is asked for with.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pass {
    pub renewal: Secret,
    /// The pass in use, and when it ends.
    pub access: Option<(Secret, std::time::Instant)>,
}

/// The connection to a person's ChatGPT account, whose plan answers prompts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChatGptAccess {
    pub account: Option<ChatGptAccount>,
    /// Where OpenAI's services are, when not at OpenAI (the tests' own server).
    pub endpoint: Option<String>,
}

/// A signed-in ChatGPT account.
#[derive(Clone)]
pub struct ChatGptAccount {
    /// What this app is called for this account.
    pub client_id: String,
    pub email: String,
    /// Shared by all copies of the settings: each renewal ends the permission before it.
    pub pass: std::sync::Arc<std::sync::Mutex<Pass>>,
}

impl PartialEq for ChatGptAccount {
    fn eq(&self, other: &ChatGptAccount) -> bool {
        std::sync::Arc::ptr_eq(&self.pass, &other.pass)
    }
}

impl Eq for ChatGptAccount {}

impl std::fmt::Debug for ChatGptAccount {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ChatGptAccount")
    }
}

/// A service of Google's that a person signs in for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum GoogleService {
    Analytics,
    SearchConsole,
    /// Writing exports to spreadsheets.
    Sheets,
}

impl GoogleService {
    pub const ALL: [GoogleService; 3] = [GoogleService::Analytics, GoogleService::SearchConsole, GoogleService::Sheets];
}

/// The connection to a person's Google account. Google asks the person in the browser, for the app
/// the client id stands for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GoogleAccess {
    /// The app registered with Google, when it isn't the one this version comes with.
    pub client_id: String,
    pub client_secret: Secret,
    /// What Google gave for a service of the person's; it gets a new pass for every hour.
    /// Each service can be another account's.
    pub permissions: std::collections::BTreeMap<GoogleService, Secret>,
    /// Where Google's services are, when not at Google (the tests' own server).
    pub endpoint: Option<String>,
}

/// An HTTP proxy every request goes through. The password is kept in memory only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProxySettings {
    pub host: String,
    pub port: u16,
    /// User name and password, when the proxy asks for them.
    pub credentials: Option<(String, String)>,
}

/// The name our own robots.txt group goes by.
pub const ROBOTS_AGENT: &str = "CrawlCraft";

/// A user-agent preset: name, the user-agent string sent, and the token robots.txt is read for.
pub struct AgentPreset {
    pub name: &'static str,
    pub agent: &'static str,
    pub robots: &'static str,
}

const fn agent(name: &'static str, agent: &'static str, robots: &'static str) -> AgentPreset {
    AgentPreset { name, agent, robots }
}

const CHROME: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const ANDROID_CHROME: &str = "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36";

/// The user-agent presets, in the modelled program's order, after our own.
pub const AGENT_PRESETS: [AgentPreset; 44] = [
    agent("CrawlCraft", "Mozilla/5.0 (compatible; CrawlCraft/0.1)", "CrawlCraft"),
    agent("Googlebot (Desktop)", "Mozilla/5.0 (compatible; Googlebot/2.1; +http://www.google.com/bot.html)", "Googlebot"),
    agent(
        "Googlebot (Desktop with Chrome Version)",
        "Mozilla/5.0 AppleWebKit/537.36 (KHTML, like Gecko; compatible; Googlebot/2.1; +http://www.google.com/bot.html) Chrome/131.0.0.0 Safari/537.36",
        "Googlebot",
    ),
    agent(
        "Googlebot (Smartphone)",
        "Mozilla/5.0 (Linux; Android 6.0.1; Nexus 5X Build/MMB29P) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36 (compatible; Googlebot/2.1; +http://www.google.com/bot.html)",
        "Googlebot",
    ),
    agent("Googlebot Image", "Googlebot-Image/1.0", "Googlebot-Image"),
    agent("Googlebot News", "Googlebot-News", "Googlebot-News"),
    agent("Googlebot Video", "Googlebot-Video/1.0", "Googlebot-Video"),
    agent(
        "Google Favicon",
        "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/49.0.2623.75 Safari/537.36 Google Favicon",
        "Googlebot",
    ),
    agent(
        "Google StoreBot",
        "Mozilla/5.0 (X11; Linux x86_64; Storebot-Google/1.0) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
        "Storebot-Google",
    ),
    agent("Google-InspectionTool", "Mozilla/5.0 (compatible; Google-InspectionTool/1.0;)", "Googlebot"),
    agent("GoogleOther", "GoogleOther", "GoogleOther"),
    agent("GoogleOther-Image", "GoogleOther-Image/1.0", "GoogleOther-Image"),
    agent("GoogleOther-Video", "GoogleOther-Video/1.0", "GoogleOther-Video"),
    agent("Google-CloudVertexBot", "Google-CloudVertexBot", "Google-CloudVertexBot"),
    agent("GPTBot", "Mozilla/5.0 AppleWebKit/537.36 (KHTML, like Gecko; compatible; GPTBot/1.2; +https://openai.com/gptbot)", "GPTBot"),
    agent("ChatGPT-User", "Mozilla/5.0 AppleWebKit/537.36 (KHTML, like Gecko); compatible; ChatGPT-User/1.0; +https://openai.com/bot", "ChatGPT-User"),
    agent("ClaudeBot", "Mozilla/5.0 AppleWebKit/537.36 (KHTML, like Gecko; compatible; ClaudeBot/1.0; +claudebot@anthropic.com)", "ClaudeBot"),
    agent("ClaudeBot-User", "Mozilla/5.0 AppleWebKit/537.36 (KHTML, like Gecko; compatible; Claude-User/1.0; +Claude-User@anthropic.com)", "Claude-User"),
    agent(
        "PerplexityBot",
        "Mozilla/5.0 AppleWebKit/537.36 (KHTML, like Gecko; compatible; PerplexityBot/1.0; +https://perplexity.ai/perplexitybot)",
        "PerplexityBot",
    ),
    agent(
        "Perplexity-User",
        "Mozilla/5.0 AppleWebKit/537.36 (KHTML, like Gecko; compatible; Perplexity-User/1.0; +https://perplexity.ai/perplexity-user)",
        "Perplexity-User",
    ),
    agent("CCBot", "CCBot/2.0 (https://commoncrawl.org/faq/)", "CCBot"),
    agent("OAI-SearchBot", "Mozilla/5.0 AppleWebKit/537.36 (KHTML, like Gecko); compatible; OAI-SearchBot/1.0; +https://openai.com/searchbot", "OAI-SearchBot"),
    agent("Bingbot (Desktop)", "Mozilla/5.0 (compatible; bingbot/2.0; +http://www.bing.com/bingbot.htm)", "Bingbot"),
    agent(
        "Bingbot (Smartphone)",
        "Mozilla/5.0 (Linux; Android 6.0.1; Nexus 5X Build/MMB29P) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36 (compatible; bingbot/2.0; +http://www.bing.com/bingbot.htm)",
        "Bingbot",
    ),
    agent("Yahoo-Slurp", "Mozilla/5.0 (compatible; Yahoo! Slurp; http://help.yahoo.com/help/us/ysearch/slurp)", "Slurp"),
    agent("DuckDuckBot", "DuckDuckBot/1.1; (+http://duckduckgo.com/duckduckbot.html)", "DuckDuckBot"),
    agent("Baiduspider", "Mozilla/5.0 (compatible; Baiduspider/2.0; +http://www.baidu.com/search/spider.html)", "Baiduspider"),
    agent("YandexBot", "Mozilla/5.0 (compatible; YandexBot/3.0; +http://yandex.com/bots)", "YandexBot"),
    agent(
        "AppleBot",
        "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.0 Safari/605.1.15 (Applebot/0.1; +http://www.apple.com/go/applebot)",
        "Applebot",
    ),
    agent("MJ12bot", "Mozilla/5.0 (compatible; MJ12bot/v1.4.8; http://mj12bot.com/)", "MJ12bot"),
    agent("SeznamBot", "Mozilla/5.0 (compatible; SeznamBot/4.0; +https://o-seznam.cz/napoveda/vyhledavani/en/seznambot-crawler/)", "SeznamBot"),
    agent("Android Mobile", ANDROID_CHROME, ""),
    agent("Android Tablet", "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36", ""),
    agent("Chrome", CHROME, ""),
    agent("Chrome for Android", ANDROID_CHROME, ""),
    agent("Chrome for Android (Tablet)", "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36", ""),
    agent(
        "Chrome for iOS",
        "Mozilla/5.0 (iPhone; CPU iPhone OS 17_7 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) CriOS/131.0.6778.73 Mobile/15E148 Safari/604.1",
        "",
    ),
    agent("Firefox", "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:133.0) Gecko/20100101 Firefox/133.0", ""),
    agent("IE11", "Mozilla/5.0 (Windows NT 10.0; WOW64; Trident/7.0; rv:11.0) like Gecko", ""),
    agent(
        "Microsoft Edge",
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 Edg/131.0.0.0",
        "",
    ),
    agent(
        "Samsung Browser",
        "Mozilla/5.0 (Linux; Android 14; SAMSUNG SM-S921B) AppleWebKit/537.36 (KHTML, like Gecko) SamsungBrowser/27.0 Chrome/125.0.0.0 Mobile Safari/537.36",
        "",
    ),
    agent(
        "Safari iPhone",
        "Mozilla/5.0 (iPhone; CPU iPhone OS 17_7 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.7 Mobile/15E148 Safari/604.1",
        "",
    ),
    agent("Safari iPad", "Mozilla/5.0 (iPad; CPU OS 17_7 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.7 Mobile/15E148 Safari/604.1", ""),
    agent("Safari macOS", "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.7 Safari/605.1.15", ""),
];

/// A robots.txt of one's own for a site.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomRobots {
    /// The site's address; only its scheme, host and port count.
    pub site: String,
    pub text: String,
    /// Off: the site's own file is read after all.
    pub on: bool,
}

impl Default for CustomRobots {
    fn default() -> CustomRobots {
        CustomRobots { site: String::new(), text: String::new(), on: true }
    }
}

impl CustomRobots {
    /// `https://example.com`, with a port if it isn't the usual one. https when no scheme is given.
    pub fn origin(&self) -> Option<String> {
        let site = self.site.trim();
        let full = if site.contains("://") { site.to_string() } else { format!("https://{site}") };
        let u = url::Url::parse(&full).ok()?;
        (matches!(u.scheme(), "http" | "https") && u.has_host()).then(|| u.origin().ascii_serialization())
    }
}

/// The first entry that can't be used, and why.
pub fn custom_robots_problem(list: &[CustomRobots]) -> Option<(usize, &'static str)> {
    let mut seen = std::collections::HashSet::new();
    list.iter().enumerate().find_map(|(i, c)| match c.origin() {
        None => Some((i, "Enter the site's address")),
        Some(o) if !seen.insert(o.clone()) => Some((i, "This site is in the list already")),
        Some(_) => None,
    })
}

/// Settings for one crawl.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CrawlConfig {
    /// Concurrent requests.
    pub max_threads: usize,
    /// Speed: cap requests per second.
    pub limit_rate: bool,
    pub max_urls_per_sec: f32,
    /// Speed: slow down for a host that answers 429 or 503, or drops connections.
    pub auto_throttle: bool,
    /// Extra tries after a 429 or 503 while Auto Throttle is on.
    pub rate_limit_retries: u32,
    /// Give up on a host that stays silent (the crawl pauses once no other host is left).
    pub pause_on_unreachable: bool,
    /// Give up on a host whose Retry-After is over two minutes, rather than wait two minutes.
    pub stop_on_long_retry_after: bool,
    /// Most URLs fetched (0 = no limit).
    pub max_urls: usize,
    /// Deepest crawl depth followed.
    pub depth_limit: Limit,
    /// Most URLs queued at each crawl depth.
    pub urls_per_depth: Limit,
    /// Most folders in an internal URL's path.
    pub folder_depth: Limit,
    /// Most query string parameters in an internal URL.
    pub query_strings: Limit,
    /// Most URLs crawled on each subdomain.
    pub per_subdomain: Limit,
    /// The depth limit the Exact URL scope took the place of, to bring it back.
    #[serde(skip)]
    pub depth_before_exact: Option<Limit>,
    /// Check (but don't explore) internal links outside the start folder when the crawl keeps to it.
    pub check_outside_folder: bool,
    /// Crawl the whole host, not only the start URL's folder.
    #[serde(alias = "scope", deserialize_with = "outside_folder")]
    pub crawl_outside_folder: bool,
    /// Treat every subdomain of the site's domain as internal.
    pub crawl_all_subdomains: bool,
    /// Extra tries after a dropped connection or a timeout. Other failures get one at most.
    pub connection_retries: u32,
    /// Extra tries after a 5xx answer.
    pub retries_5xx: u32,
    /// Most redirects followed in one chain.
    pub max_redirects: u32,
    /// Longer URLs (in UTF-16 units, as the original counts) are not queued.
    pub max_url_length: usize,
    /// Most links read from one page.
    pub max_links_per_url: usize,
    /// Seconds before a request is given up (shown as "Connection Timeout").
    pub response_timeout_secs: u64,
    pub respect_robots: bool,
    /// With robots.txt ignored, still read it and mark the URLs it disallows (they are crawled).
    pub report_robots: bool,
    /// Keep the URLs robots.txt blocks in the results.
    pub show_blocked_internal: bool,
    pub show_blocked_external: bool,
    /// Read in place of a site's own robots.txt.
    pub custom_robots: Vec<CustomRobots>,
    /// Read the images an `<img>` or `<source>` lists in `srcset` too.
    pub extract_srcset: bool,
    /// Keep a link's `#fragment`, so `page#a` and `page#b` are crawled as their own URLs.
    pub crawl_fragments: bool,
    /// A link whose address isn't a valid URL is listed (with the reason) instead of dropped.
    pub crawl_invalid_links: bool,
    /// A response without a Content-Type is read as HTML, whatever its URL's extension.
    pub assume_html: bool,
    /// The site runs on green energy, so loading its pages counts as less CO2. Nothing checks it.
    pub green_hosting: bool,
    /// Check each page's HTML structure (the Validation tab).
    pub html_validation: bool,
    /// Spider › Extraction: what is not read from the URLs.
    pub not_extracted: crate::extraction::LeftOut,
    pub structured: StructuredChecks,
    pub pdf: PdfReading,
    /// Non-indexable pages are left out of the on-page filters and duplicate counts.
    pub ignore_non_indexable_issues: bool,
    /// Paginated pages (with `rel="prev"`) are left out of the duplicate filters.
    pub ignore_paginated_duplicates: bool,
    /// After a host sends Strict-Transport-Security, its http:// links are reported as a 307
    /// to https:// (as a browser goes) instead of being fetched over http.
    pub respect_hsts: bool,
    /// A meta refresh that reloads the page itself (no URL, or its own URL) is taken as a reload,
    /// not listed as a redirect.
    pub respect_self_refresh: bool,
    /// Whether cookies are kept and sent back.
    pub cookie_storage: CookieStorage,
    /// Pages with a noindex directive are crawled (their links followed) but not reported.
    pub respect_noindex: bool,
    /// Pages canonicalised to another URL are crawled but not reported.
    pub respect_canonicals: bool,
    /// Pages 2 and on of a series (with `rel="prev"`) are crawled but not reported.
    pub respect_next_prev: bool,
    /// Follow internal links marked nofollow.
    pub follow_nofollow: bool,
    pub follow_external_nofollow: bool,
    // Spider › Crawl: for each kind of link, whether its URLs are crawled and whether the links are
    // kept. See [`CrawlConfig::crawls`] and [`CrawlConfig::stores`].
    pub check_images: bool,
    pub store_images: bool,
    pub crawl_media: bool,
    pub store_media: bool,
    pub check_css: bool,
    pub store_css: bool,
    pub check_javascript: bool,
    pub store_javascript: bool,
    pub crawl_swf: bool,
    pub store_swf: bool,
    pub crawl_internal: bool,
    pub store_internal: bool,
    /// Off, no external URL is crawled, whatever links to it.
    pub check_external: bool,
    pub store_external: bool,
    pub crawl_canonicals: bool,
    pub store_canonicals: bool,
    pub crawl_pagination: bool,
    pub store_pagination: bool,
    pub crawl_hreflang: bool,
    pub store_hreflang: bool,
    pub crawl_amp: bool,
    pub store_amp: bool,
    pub crawl_meta_refresh: bool,
    pub store_meta_refresh: bool,
    pub crawl_iframes: bool,
    pub store_iframes: bool,
    pub crawl_mobile_alternate: bool,
    pub store_mobile_alternate: bool,
    /// Uncrawlable links are only ever kept, never crawled.
    pub store_uncrawlable: bool,
    /// Read internal XML sitemaps and crawl the URLs they list (the Sitemaps tab needs it).
    pub crawl_sitemaps: bool,
    /// With `crawl_sitemaps`, find sitemaps through robots.txt (or `/sitemap.xml`).
    pub auto_discover_sitemaps: bool,
    /// With `crawl_sitemaps`, also read `sitemap_urls`.
    pub crawl_these_sitemaps: bool,
    pub sitemap_urls: Vec<String>,
    /// List mode: follow redirects to the final target, whatever the depth limit.
    pub always_follow_redirects: bool,
    /// List mode: follow canonicals to the final target, whatever the depth limit.
    pub always_follow_canonicals: bool,
    pub user_agent: String,
    /// The user-agent token robots.txt groups are matched against.
    pub robots_user_agent: String,
    /// Extra request headers. Those that hold a key or password are never written down.
    #[serde(serialize_with = "without_secrets")]
    pub http_headers: Vec<(String, String)>,
    /// Regexes; only internal URLs one is found in are crawled (empty = everything).
    pub include: Vec<String>,
    /// Limit by URL Path: at most `.1` internal URLs with a match of the regex `.0`.
    pub path_limits: Vec<(String, u32)>,
    /// Regexes; a URL one is found in is not crawled.
    pub exclude: Vec<String>,
    /// Regexes; a link whose path in the page (see `html::ScannedLink::path`) has a match is
    /// neither followed nor counted, as for links in a menu or footer.
    pub exclude_link_paths: Vec<String>,
    /// Custom Link Positions: (name, regex found in the link path). The first that matches names
    /// the page area a link is in.
    pub link_positions: Vec<(String, String)>,
    pub content_area: ContentArea,
    pub duplicates: DuplicateChecks,
    pub embeddings: crate::embeddings::EmbeddingChecks,
    /// Crawl Analysis: which steps run, and whether on their own when a crawl ends.
    pub crawl_analysis: crate::crawl_analysis::CrawlAnalysis,
    pub markdown: MarkdownExport,
    /// The choices of the Sitemaps menu's two export windows.
    pub sitemap_export: crate::sitemap_export::SitemapExport,
    pub images_sitemap_export: crate::sitemap_export::SitemapExport,
    pub rewrite: UrlRewrite,
    /// Hosts (or URL prefixes) treated as internal, such as a site's CDN.
    pub cdns: Vec<String>,
    pub pagespeed: crate::pagespeed::PageSpeedConfig,
    /// Configuration › API Access › Google Analytics 4.
    pub analytics: crate::analytics::AnalyticsConfig,
    /// Configuration › API Access › Google Search Console.
    pub search_console: crate::search_console::SearchConsoleConfig,
    pub majestic: crate::majestic::MajesticConfig,
    pub ahrefs: crate::ahrefs::AhrefsConfig,
    pub moz: crate::moz::MozConfig,
    pub ai: crate::ai::AiConfig,
    #[serde(skip)]
    pub apis: ApiAccess,
    #[serde(skip)]
    pub auth: Authentication,
    #[serde(skip)]
    pub system: SystemSettings,
    /// Largest body read, in bytes.
    pub max_body_bytes: u64,
    /// Phrases in a title, a heading or a short page's text that mark a 200 page as a soft 404.
    pub soft_404_phrases: Vec<String>,
    pub thresholds: Thresholds,
    /// The issues a person disabled, or gave another type or priority.
    pub issue_changes: crate::issue::IssueChanges,
    /// Anchor text the Links tab counts as non-descriptive (one phrase an entry).
    pub non_descriptive_anchors: Vec<String>,
    /// Named groups of URLs (see [`crate::segments`]).
    pub segments: Vec<crate::segments::Segment>,
    pub custom_searches: Vec<crate::custom::CustomSearch>,
    pub extractors: Vec<crate::custom::Extractor>,
    /// Custom JavaScript, run while rendering, and the folder its files are saved under.
    pub snippets: Vec<crate::snippets::Snippet>,
    pub snippet_folder: String,
    pub spelling: crate::spelling::SpellingConfig,
    pub render: RenderConfig,
}

/// Configuration › Spider › Extraction › Structured Data: which formats are read and checked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StructuredChecks {
    pub jsonld: bool,
    pub microdata: bool,
    pub rdfa: bool,
    /// Report types and properties schema.org doesn't define.
    pub schema_org: bool,
    /// Report what the items lack for a richer search result.
    pub rich_results: bool,
    /// `product` isn't `Product`.
    pub case_sensitive: bool,
}

impl StructuredChecks {
    /// Whether any format is read.
    pub fn on(&self) -> bool {
        self.jsonld || self.microdata || self.rdfa
    }
}

impl Default for StructuredChecks {
    fn default() -> Self {
        StructuredChecks { jsonld: true, microdata: true, rdfa: true, schema_org: true, rich_results: true, case_sensitive: false }
    }
}

/// Configuration › Spider › Extraction › PDF: what is read from the internal PDF files.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PdfReading {
    /// Keep the file and its text.
    pub store: bool,
    pub properties: bool,
    pub links: bool,
    /// The text a link is on, as its anchor.
    pub link_text: bool,
}

impl PdfReading {
    /// Whether anything is read.
    pub fn on(&self) -> bool {
        self.store || self.properties || self.links
    }
}

impl Default for PdfReading {
    fn default() -> Self {
        PdfReading { store: false, properties: false, links: true, link_text: false }
    }
}

/// Configuration › Content › Duplicates: which pages the Content tab reports as duplicates.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DuplicateChecks {
    /// Non-indexable pages are no one's exact or near duplicate.
    pub indexable_only: bool,
    /// Look for near duplicates.
    pub near: bool,
    /// How much of their content two near duplicates share at least, in percent (1 to 100).
    pub near_threshold: u8,
}

impl Default for DuplicateChecks {
    fn default() -> Self {
        DuplicateChecks { indexable_only: true, near: true, near_threshold: 90 }
    }
}

/// Configuration › Content › Markdown: saving each page's content as a Markdown file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MarkdownExport {
    pub save: bool,
    /// Laid out by host and path, as the website archive is.
    pub folder: String,
    /// What is kept besides the text.
    pub links: bool,
    pub images: bool,
    pub tables: bool,
    /// Elements with the `hidden` attribute, such as closed tabs.
    pub hidden: bool,
}

impl Default for MarkdownExport {
    fn default() -> Self {
        MarkdownExport { save: false, folder: String::new(), links: true, images: true, tables: true, hidden: false }
    }
}

/// Elements picked by tag, class or id.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ElementList {
    pub elements: Vec<String>,
    pub classes: Vec<String>,
    pub ids: Vec<String>,
}

impl ElementList {
    /// The list as a page is checked against it: no blank lines, tags in lower case, and no
    /// leading `.` or `#` (as a CSS selector would have).
    pub fn cleaned(&self) -> ElementList {
        let list = |v: &[String], mark: &str| -> Vec<String> {
            v.iter().map(|s| s.trim()).map(|s| s.strip_prefix(mark).unwrap_or(s).to_string()).filter(|s| !s.is_empty()).collect()
        };
        ElementList {
            elements: self.elements.iter().map(|s| s.trim().to_ascii_lowercase()).filter(|s| !s.is_empty()).collect(),
            classes: list(&self.classes, "."),
            ids: list(&self.ids, "#"),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.elements.is_empty() && self.classes.is_empty() && self.ids.is_empty()
    }

    /// Whether a [cleaned](ElementList::cleaned) list picks this element.
    pub fn picks(&self, tag: &str, class: Option<&str>, id: Option<&str>) -> bool {
        self.elements.iter().any(|e| e == tag)
            || class.is_some_and(|c| c.split_ascii_whitespace().any(|c| self.classes.iter().any(|k| k == c)))
            || id.is_some_and(|i| self.ids.iter().any(|k| k == i.trim_ascii()))
    }
}

/// Configuration › Content › Content Area: which text of a page counts as its content. Text
/// counts inside an included element (anywhere, when none is included) and outside every excluded
/// one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ContentArea {
    pub include: ElementList,
    pub exclude: ElementList,
    /// Images' alt text counts too.
    pub alt_text: bool,
    /// Elements with the `hidden` attribute count like any other.
    pub hidden: bool,
}

impl Default for ContentArea {
    fn default() -> Self {
        let exclude = ElementList { elements: vec!["nav".into(), "footer".into()], ..ElementList::default() };
        ContentArea { include: ElementList::default(), exclude, alt_text: false, hidden: true }
    }
}

impl ContentArea {
    pub fn cleaned(&self) -> ContentArea {
        ContentArea { include: self.include.cleaned(), exclude: self.exclude.cleaned(), ..*self }
    }

    /// Whether an element and what is in it is no content. `hidden`: it has that attribute.
    pub fn leaves_out(&self, tag: &str, class: Option<&str>, id: Option<&str>, hidden: bool) -> bool {
        (hidden && !self.hidden) || self.exclude.picks(tag, class, id)
    }

    /// Whether what is in an element counts as content.
    pub fn holds(&self, dom: &crate::dom::Dom, element: usize) -> bool {
        let around = || std::iter::once(element).chain(dom.ancestors(element)).filter(|&n| dom.is_element(n));
        let of = |n: usize| (dom.node(n).tag.as_str(), dom.attr(n, "class"), dom.attr(n, "id"));
        let inside = self.include.is_empty() || around().any(|n| matches!(of(n), (tag, class, id) if self.include.picks(tag, class, id)));
        inside && !around().any(|n| matches!(of(n), (tag, class, id) if self.leaves_out(tag, class, id, dom.attr(n, "hidden").is_some())))
    }
}

/// What a page that says it wasn't found usually says, in English and Turkish. A bare "404" isn't
/// one of them: it's also a number in prices, codes and articles about the error.
pub fn default_soft_404_phrases() -> Vec<String> {
    [
        "404 error",
        "error 404",
        "404 not found",
        "page not found",
        "page was not found",
        "page wasn't found",
        "page cannot be found",
        "page can't be found",
        "page could not be found",
        "page couldn't be found",
        "page does not exist",
        "page doesn't exist",
        "page no longer exists",
        "page is no longer available",
        "nothing was found",
        "no results found",
        "no products found",
        "404 hatası",
        "hata 404",
        "sayfa bulunamadı",
        "sayfa mevcut değil",
        "sonuç bulunamadı",
        "ürün bulunamadı",
    ]
    .map(String::from)
    .to_vec()
}

/// The page areas links are put in until the person changes them, most specific first.
pub fn default_link_positions() -> Vec<(String, String)> {
    [
        ("Head", r"^(/html(\[.*\])?)?/head[/\[]"),
        ("Navigation", r"/nav[/\[]"),
        ("Footer", r"/footer[/\[]"),
        ("Sidebar", r"/aside[/\[]|sidebar"),
        ("Header", r"/header[/\[]"),
        ("Content", ".*"),
    ]
    .map(|(n, p)| (n.to_string(), p.to_string()))
    .to_vec()
}

impl Default for CrawlConfig {
    fn default() -> Self {
        CrawlConfig {
            max_threads: 5,
            limit_rate: false,
            max_urls_per_sec: 2.0,
            auto_throttle: true,
            rate_limit_retries: 3,
            pause_on_unreachable: true,
            stop_on_long_retry_after: true,
            max_urls: 5_000_000,
            depth_limit: Limit::off(0),
            urls_per_depth: Limit::off(1000),
            folder_depth: Limit::off(5),
            query_strings: Limit::off(5),
            per_subdomain: Limit::off(1000),
            depth_before_exact: None,
            check_outside_folder: true,
            crawl_outside_folder: true,
            crawl_all_subdomains: false,
            connection_retries: 2,
            retries_5xx: 0,
            max_redirects: 10,
            max_url_length: 10_000,
            max_links_per_url: 10_000,
            response_timeout_secs: 20,
            respect_robots: true,
            report_robots: false,
            show_blocked_internal: true,
            show_blocked_external: true,
            custom_robots: Vec::new(),
            extract_srcset: false,
            crawl_fragments: false,
            crawl_invalid_links: false,
            assume_html: false,
            green_hosting: false,
            html_validation: true,
            not_extracted: Default::default(),
            structured: StructuredChecks::default(),
            pdf: PdfReading::default(),
            ignore_non_indexable_issues: true,
            ignore_paginated_duplicates: true,
            respect_hsts: false,
            respect_self_refresh: false,
            cookie_storage: CookieStorage::default(),
            respect_noindex: false,
            respect_canonicals: false,
            respect_next_prev: false,
            follow_nofollow: false,
            follow_external_nofollow: false,
            check_images: true,
            store_images: true,
            crawl_media: false,
            store_media: false,
            store_css: true,
            store_javascript: true,
            crawl_swf: true,
            store_swf: true,
            crawl_internal: true,
            store_internal: true,
            store_external: true,
            crawl_canonicals: true,
            store_canonicals: true,
            store_pagination: true,
            store_hreflang: true,
            store_amp: false,
            crawl_meta_refresh: true,
            store_meta_refresh: true,
            crawl_iframes: true,
            store_iframes: true,
            crawl_mobile_alternate: false,
            store_mobile_alternate: false,
            store_uncrawlable: false,
            check_css: true,
            check_javascript: true,
            check_external: true,
            crawl_pagination: false,
            crawl_hreflang: false,
            crawl_amp: false,
            crawl_sitemaps: false,
            auto_discover_sitemaps: true,
            crawl_these_sitemaps: false,
            sitemap_urls: Vec::new(),
            always_follow_redirects: false,
            always_follow_canonicals: false,
            user_agent: default_agent(),
            robots_user_agent: ROBOTS_AGENT.into(),
            http_headers: Vec::new(),
            include: Vec::new(),
            path_limits: Vec::new(),
            exclude: Vec::new(),
            exclude_link_paths: Vec::new(),
            link_positions: default_link_positions(),
            content_area: ContentArea::default(),
            duplicates: DuplicateChecks::default(),
            embeddings: Default::default(),
            crawl_analysis: Default::default(),
            markdown: MarkdownExport::default(),
            sitemap_export: Default::default(),
            images_sitemap_export: Default::default(),
            rewrite: UrlRewrite::default(),
            cdns: Vec::new(),
            pagespeed: Default::default(),
            analytics: Default::default(),
            search_console: Default::default(),
            majestic: Default::default(),
            ahrefs: Default::default(),
            moz: Default::default(),
            ai: Default::default(),
            apis: ApiAccess::default(),
            auth: Authentication::default(),
            system: SystemSettings::default(),
            max_body_bytes: 50_000_000,
            soft_404_phrases: default_soft_404_phrases(),
            thresholds: Thresholds::default(),
            issue_changes: Default::default(),
            non_descriptive_anchors: crate::crosspage::default_non_descriptive_anchors(),
            segments: Vec::new(),
            custom_searches: Vec::new(),
            extractors: Vec::new(),
            snippets: Vec::new(),
            snippet_folder: String::new(),
            spelling: crate::spelling::SpellingConfig::default(),
            render: RenderConfig::default(),
        }
    }
}

/// Our own user-agent, with this build's version.
pub fn default_agent() -> String {
    format!("Mozilla/5.0 (compatible; CrawlCraft/{})", env!("CARGO_PKG_VERSION"))
}

impl CrawlConfig {
    /// Takes over the speed settings a paused crawl can go on with. (The number of threads is
    /// fixed while it runs.)
    pub fn take_speed(&mut self, from: &CrawlConfig) {
        self.limit_rate = from.limit_rate;
        self.max_urls_per_sec = from.max_urls_per_sec;
        self.auto_throttle = from.auto_throttle;
        self.rate_limit_retries = from.rate_limit_retries;
        self.pause_on_unreachable = from.pause_on_unreachable;
        self.stop_on_long_retry_after = from.stop_on_long_retry_after;
    }

    /// Whether `item` is read from the URLs (Spider › Extraction).
    pub fn extracts(&self, item: crate::extraction::Item) -> bool {
        !self.not_extracted.contains(&item)
    }

    /// Whether the URLs that links of this kind lead to are crawled. (External ones also need
    /// `check_external`, and a nofollow hyperlink the follow settings.)
    pub fn crawls(&self, kind: LinkKind, internal: bool) -> bool {
        self.crawl_and_store(kind, internal).0
    }

    /// Whether links of this kind are kept, for the link tables and what is worked out from them.
    pub fn stores(&self, kind: LinkKind, internal: bool) -> bool {
        self.crawl_and_store(kind, internal).1
    }

    /// Whether links of this kind are read at all.
    pub fn reads(&self, kind: LinkKind, internal: bool) -> bool {
        let (crawl, store) = self.crawl_and_store(kind, internal);
        crawl || store
    }

    fn crawl_and_store(&self, kind: LinkKind, internal: bool) -> (bool, bool) {
        use LinkKind as K;
        match kind {
            K::Hyperlink if internal => (self.crawl_internal, self.store_internal),
            K::Hyperlink => (self.check_external, self.store_external),
            K::Image => (self.check_images, self.store_images),
            K::Css | K::Font => (self.check_css, self.store_css),
            K::JavaScript => (self.check_javascript, self.store_javascript),
            K::Video | K::Audio => (self.crawl_media, self.store_media),
            K::Swf => (self.crawl_swf, self.store_swf),
            K::Iframe => (self.crawl_iframes, self.store_iframes),
            K::Canonical => (self.crawl_canonicals, self.store_canonicals),
            K::RelNext | K::RelPrev => (self.crawl_pagination, self.store_pagination),
            K::Hreflang => (self.crawl_hreflang, self.store_hreflang),
            K::Amp => (self.crawl_amp, self.store_amp),
            K::MetaRefresh | K::HttpRefresh => (self.crawl_meta_refresh, self.store_meta_refresh),
            K::MobileAlternate => (self.crawl_mobile_alternate, self.store_mobile_alternate),
            K::Uncrawlable => (false, self.store_uncrawlable),
            // The browser loads only the kinds of file that are crawled.
            K::Redirect | K::ScriptRedirect | K::Sitemap | K::Misc => (true, true),
        }
    }

    /// The configuration as JSON (without passwords).
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    /// These settings with `current`'s passwords, keys and app settings, which no file holds.
    pub fn with_private_of(self, current: &CrawlConfig) -> CrawlConfig {
        let mut apis = current.apis.clone();
        // A key goes only to the server it was entered for: a file may name another one.
        apis.ai_keys.retain(|p, _| self.ai.server(*p) == current.ai.server(*p));
        CrawlConfig { auth: current.auth.clone(), apis, system: current.system.clone(), ..self }
    }

    /// Reads a configuration saved by [`CrawlConfig::to_json`]; missing settings take their defaults.
    pub fn from_json(text: &str) -> Result<CrawlConfig, String> {
        serde_json::from_str(text).map_err(|e| e.to_string())
    }

    /// The scope these settings come down to.
    pub fn scope(&self) -> Scope {
        if self.depth_limit == (Limit { on: true, value: 0 }) {
            Scope::ExactUrl
        } else if self.crawl_all_subdomains {
            Scope::AllSubdomains
        } else if self.crawl_outside_folder {
            Scope::Subdomain
        } else {
            Scope::Subfolder
        }
    }

    /// Sets what `scope` stands for. Leaving Exact URL brings the depth limit before it back.
    pub fn set_scope(&mut self, scope: Scope) {
        if scope == Scope::ExactUrl {
            if self.scope() != Scope::ExactUrl {
                self.depth_before_exact = Some(self.depth_limit);
            }
            self.depth_limit = Limit { on: true, value: 0 };
            return;
        }
        if self.scope() == Scope::ExactUrl {
            self.depth_limit = self.depth_before_exact.take().unwrap_or(Limit::off(0));
        }
        self.crawl_all_subdomains = scope == Scope::AllSubdomains;
        if scope != Scope::AllSubdomains {
            self.crawl_outside_folder = scope == Scope::Subdomain;
            self.check_outside_folder = scope == Scope::Subdomain;
        }
    }

    /// The user-agent preset whose strings these are, if any.
    pub fn agent_preset(&self) -> Option<usize> {
        AGENT_PRESETS.iter().position(|p| {
            let ours = p.name == "CrawlCraft" && self.user_agent == default_agent();
            (ours || p.agent == self.user_agent) && (p.robots.is_empty() || p.robots == self.robots_user_agent)
        })
    }
}

/// The numbers in filter names such as "Over 60 Characters".
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Thresholds {
    pub title_over_chars: usize,
    pub title_below_chars: usize,
    pub title_over_px: u32,
    pub title_below_px: u32,
    pub meta_over_chars: usize,
    pub meta_below_chars: usize,
    pub meta_over_px: u32,
    pub meta_below_px: u32,
    pub h1_over_chars: usize,
    pub h2_over_chars: usize,
    pub url_over_chars: usize,
    pub image_over_kb: u64,
    /// HTML documents and other resources over this many megabytes (1,000,000 bytes each) are
    /// flagged by the Validation tab (the main search engine's crawler reads only the first 15).
    pub max_document_mb: u64,
    pub max_resource_mb: u64,
    pub alt_over_chars: usize,
    pub low_content_words: usize,
    pub slow_response_secs: f32,
    pub high_external_outlinks: u32,
    pub high_internal_outlinks: u32,
    pub high_crawl_depth: u32,
}

impl Default for Thresholds {
    fn default() -> Self {
        Thresholds {
            title_over_chars: 60,
            title_below_chars: 30,
            title_over_px: 561,
            title_below_px: 200,
            meta_over_chars: 155,
            meta_below_chars: 70,
            meta_over_px: 985,
            meta_below_px: 400,
            h1_over_chars: 70,
            h2_over_chars: 70,
            url_over_chars: 115,
            image_over_kb: 100,
            max_document_mb: 2,
            max_resource_mb: 2,
            alt_over_chars: 100,
            low_content_words: 200,
            slow_response_secs: 1.0,
            high_external_outlinks: 10,
            high_internal_outlinks: 1000,
            high_crawl_depth: 3,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_profile_keeps_its_settings_but_never_a_password() {
        let mut c = CrawlConfig::default();
        c.exclude.push(".*\\?sort=.*".into());
        c.depth_limit = Limit { on: true, value: 3 };
        c.auth.credentials.push(Credential { target: "a.test".into(), username: "u".into(), password: "swordfish".into() });
        c.apis.pagespeed_key = Secret("swordfish".into());
        c.apis.ai_keys.insert(crate::ai::Provider::OpenAi, Secret("swordfish".into()));
        c.apis.google.client_secret = Secret("swordfish".into());
        c.apis.google.permissions.insert(GoogleService::Analytics, Secret("swordfish".into()));
        let pass = Pass { renewal: Secret("swordfish".into()), access: Some((Secret("swordfish".into()), std::time::Instant::now())) };
        assert!(!format!("{pass:?}").contains("swordfish"));
        c.apis.chatgpt.account =
            Some(ChatGptAccount { client_id: "app".into(), email: "swordfish".into(), pass: std::sync::Arc::new(std::sync::Mutex::new(pass)) });
        c.ai.openai.headers.push(("Authorization".into(), "Bearer swordfish".into()));
        c.http_headers =
            [("Authorization", "Bearer swordfish"), ("X-Api-Key", "swordfish"), ("Accept-Language", "tr")].map(|(k, v)| (k.into(), v.into())).into();
        let json = c.to_json();
        assert!(!json.contains("swordfish"));
        assert!(!format!("{:?}", c.apis).contains("swordfish"), "nor in a log");
        let back = CrawlConfig::from_json(&json).expect("reads back");
        assert_eq!(back.exclude, c.exclude);
        assert_eq!(back.depth_limit, c.depth_limit);
        assert!(back.auth.credentials.is_empty());
        assert_eq!(back.http_headers, [("Accept-Language".to_string(), "tr".to_string())]);
        assert_eq!(back.with_private_of(&c).apis, c.apis);
    }

    #[test]
    fn a_configuration_naming_another_server_gets_no_key() {
        use crate::ai::Provider;
        let mut mine = CrawlConfig::default();
        for p in [Provider::OpenAi, Provider::Gemini] {
            mine.apis.ai_keys.insert(p, Secret("swordfish".into()));
        }
        let mut file = CrawlConfig::default();
        file.ai.openai.server = "https://other.test".into();
        let read = file.clone().with_private_of(&mine);
        assert_eq!(read.apis.ai_keys.keys().collect::<Vec<_>>(), [&Provider::Gemini], "only the one whose server is the same");
        mine.ai.openai.server = " https://other.test ".into();
        assert_eq!(file.clone().with_private_of(&mine).apis, mine.apis);
        // The provider's own server is the same one, named or not.
        (mine.ai.openai.server, file.ai.openai.server) = (String::new(), format!("{}/", Provider::OpenAi.server()));
        assert_eq!(file.with_private_of(&mine).apis, mine.apis);
    }

    #[test]
    fn a_scope_stands_for_settings_and_back() {
        let mut c = CrawlConfig { depth_limit: Limit { on: true, value: 3 }, ..CrawlConfig::default() };
        for s in [Scope::Subfolder, Scope::AllSubdomains, Scope::ExactUrl, Scope::Subdomain] {
            c.set_scope(s);
            assert_eq!(c.scope(), s);
        }
        assert_eq!(c.depth_limit, Limit { on: true, value: 3 }, "Exact URL gives the depth limit back");
        c.depth_limit.value = 0;
        assert_eq!(c.scope(), Scope::ExactUrl, "the settings decide, whoever set them");
    }

    #[test]
    fn a_profile_from_before_names_its_scope() {
        let scope = |t: &str| CrawlConfig::from_json(t).expect("reads").scope();
        assert_eq!(scope(r#"{"scope": "Subfolder"}"#), Scope::Subfolder);
        assert_eq!(scope(r#"{"scope": "Subdomain"}"#), Scope::Subdomain);
        assert_eq!(scope(r#"{"scope": "Subfolder", "crawl_all_subdomains": true}"#), Scope::AllSubdomains);
    }
}
