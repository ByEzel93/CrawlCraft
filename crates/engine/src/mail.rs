//! E-mail about a crawl, sent through the person's own SMTP server.

pub use lettre::message::Mailbox;
use lettre::message::MultiPart;
use lettre::transport::smtp::authentication::Credentials;
use lettre::transport::smtp::client::{Tls, TlsParameters};
use lettre::{Message, SmtpTransport, Transport};
use serde::{Deserialize, Serialize};

use crate::session::{CrawlMode, Session};

/// The environment variable the server's password can come from.
pub const PASSWORD_VARIABLE: &str = "CRAWLCRAFT_SMTP_PASSWORD";

/// How the connection to the server is protected.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Encryption {
    /// A plain connection that is upgraded with STARTTLS before anything is sent.
    #[default]
    Tls,
    /// TLS from the first byte.
    Ssl,
}

impl Encryption {
    pub const ALL: [Encryption; 2] = [Encryption::Tls, Encryption::Ssl];

    pub fn label(self) -> &'static str {
        match self {
            Encryption::Tls => "TLS",
            Encryption::Ssl => "SSL",
        }
    }

    /// The port servers usually take this on.
    pub fn port(self) -> u16 {
        match self {
            Encryption::Tls => 587,
            Encryption::Ssl => 465,
        }
    }
}

/// The account e-mails are sent from. The password is never part of it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Account {
    /// The address that signs in, and that e-mails come from.
    pub username: String,
    pub host: String,
    /// 0: the usual port for the encryption.
    pub port: u16,
    pub encryption: Encryption,
}

impl Account {
    /// What keeps it from being used, if anything.
    pub fn problem(&self, password: &str) -> Option<String> {
        if self.username.trim().parse::<Mailbox>().is_err() {
            Some("Enter a valid e-mail address as the user name".into())
        } else if self.host.trim().is_empty() {
            Some("Enter the SMTP host".into())
        } else if password_or_variable(password).is_empty() {
            Some(format!("Enter the password, or set it in the environment variable {PASSWORD_VARIABLE}"))
        } else {
            None
        }
    }

    pub fn port(&self) -> u16 {
        if self.port == 0 { self.encryption.port() } else { self.port }
    }
}

/// How notification e-mails are sent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Method {
    /// No e-mail is sent.
    #[default]
    Off,
    /// Through the person's own SMTP server.
    Smtp,
}

/// The e-mail settings, shared by the window, the command line and scheduled crawls. Kept in
/// `email.json` in the settings folder; the password never is.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub method: Method,
    pub account: Account,
    /// The addresses the window's e-mails go to, as written.
    pub to: String,
    /// Send one when a crawl in the window finishes.
    pub on_finish: bool,
}

const FILE: &str = "email.json";

impl Settings {
    /// The saved settings; the defaults when there are none.
    pub fn load() -> Result<Settings, String> {
        let Some(path) = crate::library::app_folder().map(|d| d.join(FILE)) else { return Ok(Settings::default()) };
        match std::fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Settings::default()),
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }

    pub fn save(&self) -> Result<(), String> {
        let dir = crate::library::app_folder().ok_or("No home folder to save the settings in.")?;
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        crate::session::write_whole(&dir.join(FILE), text.as_bytes())
    }

    /// Sends `mail` to `to` with the saved account.
    pub fn send(&self, password: &str, to: &str, mail: &Mail) -> Result<(), String> {
        if self.method == Method::Off {
            return Err("No account to send e-mail from: set one up in Settings › Notifications".into());
        }
        send(&self.account, password, to, mail)
    }
}

/// The password typed in, or the one in [`PASSWORD_VARIABLE`].
pub fn password_or_variable(typed: &str) -> String {
    if typed.is_empty() { std::env::var(PASSWORD_VARIABLE).unwrap_or_default() } else { typed.to_string() }
}

/// The addresses in a list written by hand, split at commas, semicolons or spaces.
pub fn addresses(text: &str) -> Result<Vec<Mailbox>, String> {
    let parts = text.split([',', ';', ' ', '\n', '\t']).map(str::trim).filter(|s| !s.is_empty());
    parts.map(|a| a.parse::<Mailbox>().map_err(|_| format!("{a} is not a valid e-mail address"))).collect()
}

/// An e-mail: its subject, and its body as plain text and as HTML.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mail {
    pub subject: String,
    pub text: String,
    pub html: String,
}

/// Sends `mail` to `to` through the account's server.
pub fn send(account: &Account, password: &str, to: &str, mail: &Mail) -> Result<(), String> {
    let password = password_or_variable(password);
    if let Some(p) = account.problem(&password) {
        return Err(p);
    }
    let to = addresses(to)?;
    if to.is_empty() {
        return Err("Enter the addresses to write to".into());
    }
    let from: Mailbox = account.username.trim().parse().map_err(|_| "Enter a valid e-mail address as the user name".to_string())?;
    let mut message = Message::builder().from(from).subject(mail.subject.clone());
    for t in to {
        message = message.to(t);
    }
    let body = MultiPart::alternative_plain_html(mail.text.clone(), mail.html.clone());
    let message = message.multipart(body).map_err(|e| e.to_string())?;
    let host = account.host.trim();
    let params = TlsParameters::new(host.to_string()).map_err(|e| e.to_string())?;
    let tls = match account.encryption {
        Encryption::Tls => Tls::Required(params),
        Encryption::Ssl => Tls::Wrapper(params),
    };
    let transport = SmtpTransport::builder_dangerous(host)
        .port(account.port())
        .tls(tls)
        .credentials(Credentials::new(account.username.trim().to_string(), password))
        .timeout(Some(std::time::Duration::from_secs(30)))
        .build();
    transport.send(&message).map(|_| ()).map_err(|e| e.to_string())
}

/// What an e-mail says about a crawl.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub site: String,
    pub mode: CrawlMode,
    pub start: String,
    /// It ran to the end; otherwise it was stopped.
    pub complete: bool,
    pub internal_html: usize,
    pub indexable: usize,
    pub non_indexable: usize,
    pub crawled: usize,
    pub seconds: u64,
    pub issues: usize,
    pub warnings: usize,
    pub opportunities: usize,
}

impl Summary {
    pub fn of(session: &mut Session) -> Summary {
        let progress = session.progress();
        let start = session.start_url().unwrap_or_default();
        let site = url::Url::parse(&start).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_else(|| start.clone());
        // The whole crawl, whichever segment is shown.
        let (_, counts) = session.whole();
        let found = crate::issues::list(&counts, &session.config());
        let of = |k: crate::issues::IssueKind| found.iter().filter(|i| i.kind == k).count();
        let html = counts.get(crawlcraft_core::TabId::Internal, crawlcraft_core::FilterId::Html);
        Summary {
            site,
            mode: session.mode(),
            start,
            complete: progress.remaining() == 0,
            internal_html: html,
            indexable: counts.internal_indexable,
            non_indexable: counts.internal_non_indexable,
            crawled: progress.completed,
            seconds: progress.elapsed_secs,
            issues: of(crate::issues::IssueKind::Issue),
            warnings: of(crate::issues::IssueKind::Warning),
            opportunities: of(crate::issues::IssueKind::Opportunity),
        }
    }

    /// The e-mail, with its words put through `tr` (English is the key).
    pub fn mail(&self, tr: impl Fn(&str) -> String) -> Mail {
        let (subject, lead) = if self.complete {
            ("Crawl Completed: {0}", "Your crawl has finished.")
        } else {
            ("Crawl Stopped: {0}", "Your crawl was stopped before it finished. What follows is about the part that was crawled.")
        };
        let mode = match self.mode {
            CrawlMode::Spider => "Spider",
            CrawlMode::List => "List",
        };
        let n = |v: usize| v.to_string();
        let rows = [
            ("Crawl Name", self.site.clone()),
            ("Crawl Mode", tr(mode)),
            ("Start URL", self.start.clone()),
            ("Internal HTML", n(self.internal_html)),
            ("Internal Indexable", n(self.indexable)),
            ("Internal Non-Indexable", n(self.non_indexable)),
            ("URLs Crawled", n(self.crawled)),
            ("Crawl Duration", duration(self.seconds)),
            ("Issues", n(self.issues)),
            ("Warnings", n(self.warnings)),
            ("Opportunities", n(self.opportunities)),
        ];
        let subject = tr(subject).replace("{0}", &self.site);
        let lead = tr(lead);
        let sign = tr("Sent by CrawlCraft");
        let text = format!("{lead}\n\n{}\n\n{sign}\n", rows.iter().map(|(k, v)| format!("{}: {v}", tr(k))).collect::<Vec<_>>().join("\n"));
        let cells: String = rows
            .iter()
            .map(|(k, v)| {
                format!("<tr><td style=\"padding:4px 16px 4px 0;color:#555\">{}</td><td style=\"padding:4px 0\"><b>{}</b></td></tr>", escape(&tr(k)), escape(v))
            })
            .collect();
        let html = format!(
            "<div style=\"font-family:-apple-system,Segoe UI,Roboto,Arial,sans-serif;font-size:14px;color:#111\"><h2 style=\"margin:0 0 12px\">{}</h2><p>{}</p><table style=\"border-collapse:collapse\">{cells}</table><p style=\"color:#777;margin-top:16px\">{}</p></div>",
            escape(&subject),
            escape(&lead),
            escape(&sign)
        );
        Mail { subject, text, html }
    }
}

/// The e-mail that checks the account works.
pub fn test_mail(tr: impl Fn(&str) -> String) -> Mail {
    let subject = tr("CrawlCraft Test E-mail");
    let lead = tr("If you are reading this, CrawlCraft can send e-mail with this account.");
    Mail { text: format!("{lead}\n"), html: format!("<p style=\"font-family:-apple-system,Segoe UI,Roboto,Arial,sans-serif\">{}</p>", escape(&lead)), subject }
}

/// "1:02:03" for hours, minutes and seconds.
fn duration(seconds: u64) -> String {
    format!("{}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60)
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_of_addresses_is_split_and_a_bad_one_is_named() {
        let ok = addresses("a@example.com, b@example.org;c@example.net").unwrap();
        assert_eq!(ok.len(), 3);
        let bad = addresses("a@example.com, not an address").unwrap_err();
        assert!(bad.contains("not"));
        assert!(addresses("  ").unwrap().is_empty());
    }

    #[test]
    fn an_account_needs_an_address_a_host_and_a_password() {
        let mut a = Account { username: "me@example.com".into(), host: "smtp.example.com".into(), ..Account::default() };
        assert_eq!(a.problem("secret"), None);
        // Without one typed in, the environment variable decides.
        assert_eq!(a.problem("").is_some(), password_or_variable("").is_empty());
        a.host.clear();
        assert!(a.problem("secret").is_some());
        a.host = "smtp.example.com".into();
        a.username = "me".into();
        assert!(a.problem("secret").is_some());
    }

    #[test]
    fn the_mail_shows_what_the_page_holds_without_letting_it_write_html() {
        let s = Summary { site: "<b>x</b>.example".into(), start: "https://x.example/".into(), complete: true, crawled: 12, ..Summary::default() };
        let mail = s.mail(str::to_string);
        assert!(mail.subject.contains("x</b>.example") && mail.text.contains("12"));
        assert!(!mail.html.contains("<b>x</b>"));
        let stopped = Summary { complete: false, ..s }.mail(str::to_string);
        assert_ne!(stopped.subject, mail.subject);
    }
}
