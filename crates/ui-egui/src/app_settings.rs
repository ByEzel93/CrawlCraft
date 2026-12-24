//! The app's own settings (the Settings dialog), kept in `settings.json` in the settings folder:
//! the accent colour, the network, trusted certificates, the export file names and the rendering browser. The proxy
//! password is never written down: it lasts until the app quits.

use std::path::PathBuf;

use crawlcraft_core::changes::CompareOptions;
use crawlcraft_core::{ProxySettings, SystemSettings};
use crawlcraft_engine::export_name;
use crawlcraft_engine::mail::Settings as Email;
use crawlcraft_engine::sheet::Format;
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
    /// The export file name, with tokens (see [`export_name::TOKENS`]); the extension is added.
    pub export_name: String,
    /// The kind of file a table is exported to.
    pub export_format: Format,
    /// Tables go to Google Sheets instead. On its own, as 0.1.10 can't read a file with a format it doesn't know.
    pub export_to_sheets: bool,
    /// The browser to render with; empty finds an installed one.
    pub browser: String,
    /// Never start a browser.
    pub no_browser: bool,
    /// Certificates trusted on top of the usual ones, each its DER bytes in base64.
    pub trusted_certificates: Vec<String>,
    /// Show a desktop notification when a crawl ends while another window is in front.
    pub notify_on_finish: bool,
    /// The e-mail settings, kept in a file of their own that the command line reads too.
    #[serde(skip)]
    pub email: Email,
    /// Sign-ins, keys and passwords are remembered between runs, in the engine's vault.
    pub remember_sign_ins: bool,
    /// The SMTP server's password. Kept in memory only.
    #[serde(skip)]
    pub smtp_password: String,
    /// The folder an AI agent may read files from through `crawlcraft-cli mcp`; empty: Downloads.
    pub mcp_read_root: String,
    /// The folder an AI agent may write files to; empty: Downloads.
    pub mcp_write_root: String,
    /// The longest reply the agent server sends, in bytes.
    pub mcp_max_response: usize,
    /// The port the window's MCP server opens on.
    pub mcp_port: u16,
    /// Whether the window starts its MCP server when it opens.
    pub mcp_auto_start: bool,
    /// Whether crawls are also saved to the crawl library when they stop.
    pub storage: StorageChoice,
    /// The crawl library folder; empty: the default one in the app's folder.
    pub library_dir: String,
    /// How long library crawls are kept.
    pub retention: RetentionChoice,
    /// Days kept with [`RetentionChoice::Custom`].
    pub retention_days: u32,
    /// What Mode › Compare looks for, and how it finds a page of one crawl in the other.
    pub compare: CompareOptions,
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
    /// Where an export of a table goes.
    pub fn table_format(&self) -> Format {
        if self.export_to_sheets { Format::Sheets } else { self.export_format }
    }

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
            export_name: export_name::DEFAULT.into(),
            export_format: Format::Csv,
            export_to_sheets: false,
            browser: String::new(),
            no_browser: false,
            trusted_certificates: Vec::new(),
            notify_on_finish: true,
            email: Email::default(),
            remember_sign_ins: false,
            smtp_password: String::new(),
            mcp_read_root: String::new(),
            mcp_write_root: String::new(),
            mcp_max_response: 100_000,
            mcp_port: crate::mcp_server::DEFAULT_PORT,
            mcp_auto_start: false,
            storage: StorageChoice::Library,
            library_dir: String::new(),
            retention: RetentionChoice::Never,
            retention_days: 14,
            compare: CompareOptions::default(),
        }
    }
}

/// The settings as this process last read or wrote them, to tell what it changed from what another window did.
static KNOWN: std::sync::Mutex<Option<serde_json::Value>> = std::sync::Mutex::new(None);

fn remember(v: Option<serde_json::Value>) {
    *KNOWN.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = v;
}

/// The e-mail settings as this process last read or wrote them.
static KNOWN_EMAIL: std::sync::Mutex<Option<Email>> = std::sync::Mutex::new(None);

fn remember_email(email: &Email) {
    *KNOWN_EMAIL.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(email.clone());
}

/// What to write to the e-mail settings' file: nothing unless this window changed something, so
/// neither another window's changes nor a file that couldn't be read is lost to an unrelated save.
fn email_to_save(known: Option<&Email>, on_disk: Option<Email>, mine: &Email) -> Result<Option<Email>, String> {
    if known == Some(mine) {
        return Ok(None);
    }
    let value = |e: &Email| serde_json::to_value(e).map_err(|e| e.to_string());
    let merged = merge(known.map(value).transpose()?.as_ref(), on_disk.as_ref().map(value).transpose()?, &value(mine)?);
    serde_json::from_value(merged).map(Some).map_err(|e| e.to_string())
}

/// The settings in a file's bytes. None when they don't read as settings: merging into those would keep them broken.
fn readable(bytes: &[u8]) -> Option<serde_json::Value> {
    serde_json::from_slice::<AppSettings>(bytes).ok().and_then(|s| serde_json::to_value(s).ok())
}

/// The file's settings with only the fields this window changed (`mine` against `known`) replaced,
/// so a save does not undo what another running window saved meanwhile.
fn merge(known: Option<&serde_json::Value>, on_disk: Option<serde_json::Value>, mine: &serde_json::Value) -> serde_json::Value {
    let (Some(known), Some(serde_json::Value::Object(mut file)), serde_json::Value::Object(now)) = (known, on_disk, mine) else {
        return mine.clone();
    };
    for (k, v) in now {
        if known.get(k) != Some(v) {
            file.insert(k.clone(), v.clone());
        }
    }
    serde_json::Value::Object(file)
}

impl AppSettings {
    fn path() -> Option<PathBuf> {
        crate::i18n::settings_file("settings.json")
    }

    /// The saved settings, or the defaults; the message, if any, says what was wrong with the file.
    pub fn load() -> (AppSettings, Option<String>) {
        match Self::path() {
            Some(p) => {
                let (mut settings, mut problem) = crate::saved_file::load_json::<AppSettings>(&p);
                remember(serde_json::to_value(&settings).ok());
                match Email::load() {
                    Ok(email) => settings.email = email,
                    Err(e) => problem = problem.or(Some(e)),
                }
                remember_email(&settings.email);
                (settings, problem)
            }
            None => (AppSettings::default(), None),
        }
    }

    pub fn save(&self) -> Result<(), String> {
        let path = Self::path().ok_or_else(|| "No home folder to save the settings in.".to_string())?;
        let mine = serde_json::to_value(self).map_err(|e| e.to_string())?;
        let known = KNOWN.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        let on_disk = std::fs::read(&path).ok().and_then(|b| readable(&b));
        let merged = merge(known.as_ref(), on_disk, &mine);
        let text = serde_json::to_string_pretty(&merged).map_err(|e| e.to_string())?;
        crawlcraft_engine::session::write_whole(&path, text.as_bytes())?;
        remember(Some(mine));
        let known = KNOWN_EMAIL.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        if let Some(email) = email_to_save(known.as_ref(), Email::load().ok(), &self.email)? {
            email.save()?;
            remember_email(&self.email);
        }
        Ok(())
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
        SystemSettings { proxy, ipv4_only: self.ipv4_only, browser, no_browser: self.no_browser, trusted_certs: self.certificates() }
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
        if !self.no_browser && !self.browser.trim().is_empty() && !std::path::Path::new(self.browser.trim()).is_file() {
            e.push("The chosen browser wasn't found.");
        }
        for root in [&self.mcp_read_root, &self.mcp_write_root] {
            if !root.trim().is_empty() && !std::path::Path::new(root.trim()).is_dir() {
                e.push("An agent folder doesn't exist.");
                break;
            }
        }
        if self.mcp_port == 0 {
            e.push("The MCP server's port must be between 1 and 65535.");
        }
        let m = &self.email;
        if m.method == crawlcraft_engine::mail::Method::Smtp {
            if m.account.username.trim().parse::<crawlcraft_engine::mail::Mailbox>().is_err() {
                e.push("Enter a valid e-mail address as the e-mail user name.");
            }
            if m.account.host.trim().is_empty() {
                e.push("Enter the e-mail server's host.");
            }
            match crawlcraft_engine::mail::addresses(&m.to) {
                Err(_) => e.push("An e-mail address to send to isn't valid."),
                Ok(to) if to.is_empty() && m.on_finish => e.push("Enter the e-mail addresses to send to."),
                Ok(_) => {}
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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
    fn a_proxy_without_an_address_is_refused() {
        let s = AppSettings { proxy: true, ..Default::default() };
        assert!(!s.errors().is_empty());
        assert!(AppSettings::default().errors().is_empty());
    }

    #[test]
    fn two_windows_that_change_different_fields_keep_both_changes() {
        let known = json!({"retention": "Never", "accent": 1});
        // Another window saved a new retention; this one changed only the accent.
        let on_disk = json!({"retention": "Days", "accent": 1});
        let mine = json!({"retention": "Never", "accent": 2});
        let merged = merge(Some(&known), Some(on_disk), &mine);
        assert_eq!(merged, json!({"retention": "Days", "accent": 2}));
    }

    #[test]
    fn without_a_known_state_or_a_readable_file_this_window_wins() {
        let mine = json!({"a": 1});
        assert_eq!(merge(None, Some(json!({"a": 2})), &mine), mine);
        assert_eq!(merge(Some(&json!({"a": 0})), None, &mine), mine);
    }

    #[test]
    fn addresses_are_checked_only_while_e_mails_are_sent() {
        use crawlcraft_engine::mail::Method;
        let mut s = AppSettings::default();
        s.email.to = "nobody".into();
        s.email.method = Method::Off;
        let before = s.errors().len();
        s.email.method = Method::Smtp;
        assert!(s.errors().contains(&"An e-mail address to send to isn't valid."));
        s.email.method = Method::Off;
        assert_eq!((before, s.errors().len()), (AppSettings::default().errors().len(), before), "the field isn't shown then");
    }

    #[test]
    fn e_mail_settings_are_written_only_when_changed_here() {
        let to = |to: &str, on_finish| Email { to: to.into(), on_finish, ..Email::default() };
        let known = to("a@example.com", false);
        assert_eq!(email_to_save(Some(&known), Some(to("b@example.com", false)), &known), Ok(None), "another window's change stays");
        assert_eq!(email_to_save(Some(&known), None, &known), Ok(None), "a file that can't be read stays");
        let merged = email_to_save(Some(&known), Some(to("b@example.com", false)), &to("a@example.com", true));
        assert_eq!(merged, Ok(Some(to("b@example.com", true))));
    }

    #[test]
    fn a_file_that_will_not_read_as_settings_is_replaced_whole() {
        assert_eq!(readable(br#"{"retention": 5}"#), None);
        let mine = serde_json::to_value(AppSettings::default()).unwrap();
        assert_eq!(readable(mine.to_string().as_bytes()), Some(mine));
    }
}
