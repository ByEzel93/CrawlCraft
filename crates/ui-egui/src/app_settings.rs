//! The app's own settings (the Settings dialog), kept in `settings.json` in the settings folder:
//! the accent colour, the network, trusted certificates, the export file names and the rendering browser. The proxy
//! password is never written down: it lasts until the app quits.

use std::path::PathBuf;

use crawlcraft_core::{ProxySettings, SystemSettings};
use serde::{Deserialize, Serialize};

use crate::theme::Theme;

/// Light or dark colours, or whichever the computer uses.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemeChoice {
    System,
    #[default]
    Light,
    Dark,
}

impl ThemeChoice {
    pub const ALL: [ThemeChoice; 3] = [ThemeChoice::System, ThemeChoice::Light, ThemeChoice::Dark];

    pub fn label(self) -> &'static str {
        match self {
            ThemeChoice::System => "System",
            ThemeChoice::Light => "Light",
            ThemeChoice::Dark => "Dark",
        }
    }

    /// Whether this choice means dark colours, given the computer's own theme.
    pub fn dark(self, system: Option<egui::Theme>) -> bool {
        match self {
            ThemeChoice::Light => false,
            ThemeChoice::Dark => true,
            ThemeChoice::System => system == Some(egui::Theme::Dark),
        }
    }
}

/// What the Settings dialog edits, as saved.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub theme: ThemeChoice,
    /// The accent's hue in degrees; `None` keeps the default green.
    pub accent_hue: Option<f32>,
    /// Show only the tabs the configuration fills.
    pub focus_mode: bool,
    pub proxy: bool,
    pub proxy_host: String,
    pub proxy_port: u16,
    pub proxy_credentials: bool,
    pub proxy_user: String,
    /// Kept in memory only.
    #[serde(skip)]
    pub proxy_password: String,
    pub ipv4_only: bool,
    /// The export file name, with tokens (see [`TOKENS`]); the extension is added.
    pub export_name: String,
    /// The browser to render with; empty finds an installed one.
    pub browser: String,
    /// Certificates trusted on top of the usual ones, each its DER bytes in base64.
    pub trusted_certificates: Vec<String>,
    /// Show a desktop notification when a crawl ends while another window is in front.
    pub notify_on_finish: bool,
    /// The folder an AI agent may read files from through `crawlcraft-cli mcp`; empty: Downloads.
    pub mcp_read_root: String,
    /// The folder an AI agent may write files to; empty: Downloads.
    pub mcp_write_root: String,
    /// The longest reply the agent server sends, in bytes.
    pub mcp_max_response: usize,
    /// Whether crawls are also saved to the crawl library when they stop.
    pub storage: StorageChoice,
    /// The crawl library folder; empty: the default one in the app's folder.
    pub library_dir: String,
    /// How long library crawls are kept.
    pub retention: RetentionChoice,
    /// Days kept with [`RetentionChoice::Custom`].
    pub retention_days: u32,
}

/// Where a crawl lives once it stops.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum StorageChoice {
    /// In memory only: gone when the window closes unless exported.
    Memory,
    /// Also saved to the crawl library, to open again from File › Crawls.
    #[default]
    Library,
}

/// How long the crawl library keeps a crawl (unless it is marked to keep).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RetentionChoice {
    #[default]
    Never,
    Days30,
    Days7,
    Custom,
}

impl RetentionChoice {
    pub const ALL: [RetentionChoice; 4] = [RetentionChoice::Never, RetentionChoice::Days30, RetentionChoice::Days7, RetentionChoice::Custom];

    pub fn label(self) -> &'static str {
        match self {
            RetentionChoice::Never => "Never",
            RetentionChoice::Days30 => "30 Days",
            RetentionChoice::Days7 => "7 Days",
            RetentionChoice::Custom => "Custom",
        }
    }
}

impl AppSettings {
    /// The crawl library folder.
    pub fn library_folder(&self) -> Option<PathBuf> {
        let chosen = self.library_dir.trim();
        if chosen.is_empty() { crawlcraft_engine::library::default_folder() } else { Some(PathBuf::from(chosen)) }
    }

    /// After how many days library crawls are deleted; `None` keeps them.
    pub fn retention_days(&self) -> Option<u32> {
        match self.retention {
            RetentionChoice::Never => None,
            RetentionChoice::Days30 => Some(30),
            RetentionChoice::Days7 => Some(7),
            RetentionChoice::Custom => Some(self.retention_days.max(1)),
        }
    }
}

/// The default export file name: the report's own name.
pub const DEFAULT_EXPORT_NAME: &str = "{report}";

/// The tokens an export file name can hold, with what they stand for (in English, for `tr`).
pub const TOKENS: [(&str, &str); 5] =
    [("{date}", "Date"), ("{datetime}", "Date and Time"), ("{domain}", "Domain"), ("{crawl}", "Crawl Name"), ("{report}", "Report Name")];

impl Default for AppSettings {
    fn default() -> Self {
        AppSettings {
            theme: ThemeChoice::Light,
            accent_hue: None,
            focus_mode: false,
            proxy: false,
            proxy_host: String::new(),
            proxy_port: 3128,
            proxy_credentials: false,
            proxy_user: String::new(),
            proxy_password: String::new(),
            ipv4_only: true,
            export_name: DEFAULT_EXPORT_NAME.into(),
            browser: String::new(),
            trusted_certificates: Vec::new(),
            notify_on_finish: true,
            mcp_read_root: String::new(),
            mcp_write_root: String::new(),
            mcp_max_response: 100_000,
            storage: StorageChoice::Library,
            library_dir: String::new(),
            retention: RetentionChoice::Never,
            retention_days: 14,
        }
    }
}

impl AppSettings {
    fn path() -> Option<PathBuf> {
        crate::i18n::settings_file("settings.json")
    }

    /// The saved settings, or the defaults.
    pub fn load() -> AppSettings {
        Self::path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), String> {
        let path = Self::path().ok_or_else(|| "No home folder to save the settings in.".to_string())?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(&path, text).map_err(|e| e.to_string())
    }

    /// The accent colour these settings ask for.
    pub fn accent(&self) -> egui::Color32 {
        self.accent_hue.map_or(Theme::DEFAULT_ACCENT, Theme::accent_at)
    }

    /// The part the crawl engine uses.
    pub fn system(&self) -> SystemSettings {
        let proxy = self.proxy.then(|| ProxySettings {
            host: self.proxy_host.trim().to_string(),
            port: self.proxy_port,
            credentials: self.proxy_credentials.then(|| (self.proxy_user.clone(), self.proxy_password.clone())),
        });
        let browser = Some(self.browser.trim().to_string()).filter(|b| !b.is_empty());
        SystemSettings { proxy, ipv4_only: self.ipv4_only, browser, trusted_certs: self.certificates() }
    }

    /// The trusted certificates' DER bytes (one that can't be decoded is left out).
    pub fn certificates(&self) -> Vec<Vec<u8>> {
        self.trusted_certificates.iter().filter_map(|c| decode(c).ok()).collect()
    }

    /// Each trusted certificate's details, in order, or why it can't be read.
    pub fn described_certificates(&self) -> Vec<Result<crawlcraft_engine::certs::CertInfo, String>> {
        self.trusted_certificates.iter().map(|c| decode(c).and_then(|d| crawlcraft_engine::certs::describe(&d))).collect()
    }

    /// Adds certificates, leaving out any already trusted; returns how many were new.
    pub fn trust(&mut self, ders: impl IntoIterator<Item = Vec<u8>>) -> usize {
        use base64::Engine;
        let mut added = 0;
        for der in ders {
            let text = base64::engine::general_purpose::STANDARD.encode(der);
            if !self.trusted_certificates.contains(&text) {
                self.trusted_certificates.push(text);
                added += 1;
            }
        }
        added
    }

    /// What's wrong with these settings, by field (English, for `tr`); empty when they can be saved.
    pub fn errors(&self) -> Vec<&'static str> {
        let mut e = Vec::new();
        if self.proxy && self.proxy_host.trim().is_empty() {
            e.push("Enter the proxy server's address.");
        }
        if self.proxy && (self.proxy_host.contains("://") || self.proxy_host.contains(char::is_whitespace)) {
            e.push("The proxy address is a host name or IP address only, without a scheme or spaces.");
        }
        if self.proxy && self.proxy_port == 0 {
            e.push("The proxy port must be between 1 and 65535.");
        }
        let name = self.export_name.trim();
        if name.is_empty() {
            e.push("The export file name can't be empty.");
        }
        if name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|']) {
            e.push("The export file name can't hold / \\ : * ? \" < > or |.");
        }
        if !self.browser.trim().is_empty() && !std::path::Path::new(self.browser.trim()).is_file() {
            e.push("The chosen browser wasn't found.");
        }
        for root in [&self.mcp_read_root, &self.mcp_write_root] {
            if !root.trim().is_empty() && !std::path::Path::new(root.trim()).is_dir() {
                e.push("An agent folder doesn't exist.");
                break;
            }
        }
        e
    }
}

/// The command-line tool an AI agent starts: next to this app when it's there, else by name (on
/// the PATH). The flag says whether it was found.
pub fn cli_path() -> (std::path::PathBuf, bool) {
    let name = format!("crawlcraft-cli{}", std::env::consts::EXE_SUFFIX);
    let beside = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join(&name)));
    match beside {
        Some(p) if p.is_file() => (p, true),
        _ => (std::path::PathBuf::from(name), false),
    }
}

impl AppSettings {
    /// The folder an agent root stands for: the chosen one, or Downloads.
    pub fn agent_root(chosen: &str) -> std::path::PathBuf {
        if chosen.trim().is_empty() { crate::menu::downloads() } else { std::path::PathBuf::from(chosen.trim()) }
    }

    /// The MCP client configuration that starts CrawlCraft's agent server with these settings
    /// (the `mcpServers` shape most clients read).
    pub fn mcp_client_config(&self, cli: &std::path::Path) -> String {
        let read = Self::agent_root(&self.mcp_read_root);
        let write = Self::agent_root(&self.mcp_write_root);
        let quote = |s: &str| serde_json::Value::from(s).to_string();
        let max = self.mcp_max_response.to_string();
        let args = [
            "mcp",
            "--automation-read-root",
            &read.display().to_string(),
            "--automation-write-root",
            &write.display().to_string(),
            "--max-response-bytes",
            &max,
        ]
        .iter()
        .map(|a| format!("        {}", quote(a)))
        .collect::<Vec<_>>()
        .join(",\n");
        // Written out by hand so the command comes before its arguments, as people expect to read it.
        format!(
            "{{\n  \"mcpServers\": {{\n    \"crawlcraft\": {{\n      \"command\": {},\n      \"args\": [\n{args}\n      ]\n    }}\n  }}\n}}",
            quote(&cli.display().to_string())
        )
    }
}

fn decode(text: &str) -> Result<Vec<u8>, String> {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.decode(text).map_err(|e| e.to_string())
}

/// What an export file name's tokens are filled with.
pub struct NameParts<'a> {
    pub report: &'a str,
    /// The crawl's start address, if there is a crawl.
    pub start: Option<&'a str>,
    pub now: chrono::DateTime<chrono::Local>,
}

/// The file name for an export: the pattern with its tokens filled in, and `ext`.
pub fn export_file_name(pattern: &str, parts: &NameParts<'_>, ext: &str) -> String {
    let domain = parts.start.and_then(|s| url::Url::parse(s).ok()).and_then(|u| u.host_str().map(str::to_string)).unwrap_or_default();
    let crawl = parts.start.map(crate::crawl_name).unwrap_or_default();
    let pattern = if pattern.trim().is_empty() { DEFAULT_EXPORT_NAME } else { pattern.trim() };
    let name = pattern
        .replace("{datetime}", &parts.now.format("%Y-%m-%d_%H-%M-%S").to_string())
        .replace("{date}", &parts.now.format("%Y-%m-%d").to_string())
        .replace("{domain}", &domain)
        .replace("{crawl}", &crawl)
        .replace("{report}", parts.report);
    // Nothing a file system refuses, and never an empty name.
    let name: String = name.chars().map(|c| if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') { '_' } else { c }).collect();
    let name = if name.trim().is_empty() { parts.report.to_string() } else { name };
    if ext.is_empty() { name } else { format!("{name}.{ext}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_assistant_config_is_json_that_keeps_odd_paths_whole() {
        let odd = r#"C:\Users\A "quoted" name\exports"#;
        let s = AppSettings { mcp_read_root: odd.into(), mcp_write_root: odd.into(), ..AppSettings::default() };
        let cli = std::path::Path::new(r#"C:\Program Files\Crawl "Craft"\crawlcraft-cli.exe"#);
        let v: serde_json::Value = serde_json::from_str(&s.mcp_client_config(cli)).expect("valid JSON");
        let server = &v["mcpServers"]["crawlcraft"];
        assert_eq!(server["command"].as_str(), cli.to_str());
        let args: Vec<&str> = server["args"].as_array().expect("args").iter().filter_map(|a| a.as_str()).collect();
        let after = |flag: &str| args.iter().position(|a| *a == flag).and_then(|i| args.get(i + 1)).copied();
        assert_eq!(args.first(), Some(&"mcp"));
        assert_eq!(after("--automation-read-root"), Some(odd));
        assert_eq!(after("--automation-write-root"), Some(odd));
    }

    #[test]
    fn export_names_fill_their_tokens_and_keep_the_report() {
        let now = chrono::Local::now();
        let parts = NameParts { report: "internal_all", start: Some("https://www.example.com/blog/"), now };
        let name = export_file_name("{domain}_{date}_{report}", &parts, "csv");
        assert!(name.starts_with("www.example.com_"));
        assert!(name.ends_with("_internal_all.csv"));
        assert!(!name.contains('{'), "every token is filled: {name}");
        assert_eq!(export_file_name("", &parts, "csv"), "internal_all.csv", "an empty pattern falls back to the report name");
    }

    #[test]
    fn a_proxy_without_an_address_is_refused() {
        let s = AppSettings { proxy: true, ..Default::default() };
        assert!(!s.errors().is_empty());
        assert!(AppSettings::default().errors().is_empty());
    }
}
