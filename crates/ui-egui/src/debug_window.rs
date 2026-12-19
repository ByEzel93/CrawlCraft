//! Help › Debug...: what a bug report needs to know about this computer, ready to copy, and the
//! note the app leaves when it crashes.

use std::path::PathBuf;

use egui::RichText;

use crate::Shell;
use crate::i18n::{settings_file, tr};
use crate::theme::Theme;

/// The window's state: what it shows is gathered when it opens.
#[derive(Default)]
pub struct DebugWindow {
    pub open: bool,
    lines: Vec<(&'static str, String)>,
    crash: Option<String>,
}

fn crash_file() -> Option<PathBuf> {
    settings_file("last-crash.txt")
}

/// Has the app write down where it crashed, over the note of the crash before.
pub fn note_crashes() {
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Some(path) = crash_file() {
            let at = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
            let _ = std::fs::write(path, format!("{at}, CrawlCraft {}\n{info}\n", env!("CARGO_PKG_VERSION")));
        }
        usual(info);
    }));
}

/// The text without the home folder, which carries the person's name.
fn without_home(text: &str, home: Option<&str>) -> String {
    match home.filter(|h| h.len() > 1) {
        Some(h) => text.replace(h, "~"),
        None => text.to_string(),
    }
}

fn gather(shell: &Shell) -> (Vec<(&'static str, String)>, Option<String>) {
    let home = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).ok();
    let tidy = |s: String| without_home(&s, home.as_deref());
    let yes_no = |on: bool| if on { "Yes" } else { "No" }.to_string();
    let c = shell.session.config();
    let browser = c.system.browser.clone().map(PathBuf::from).or_else(crawlcraft_engine::render::installed_browser);
    let lines = vec![
        ("Version", env!("CARGO_PKG_VERSION").to_string()),
        ("System", format!("{} ({})", os(), std::env::consts::ARCH)),
        ("Interface language", format!("{:?}", crate::i18n::language())),
        ("Time zone", chrono::Local::now().format("UTC%:z").to_string()),
        ("Browser for JavaScript", browser.map_or_else(|| "None".into(), |b| tidy(b.display().to_string()))),
        ("Settings folder", settings_file("").map(|p| tidy(p.display().to_string())).unwrap_or_default()),
        ("Uses a proxy", yes_no(c.system.proxy.is_some())),
        ("Trusted certificates added", c.system.trusted_certs.len().to_string()),
        ("URLs in this crawl", shell.session.with_data(|d| d.records.len()).to_string()),
    ];
    let crash = crash_file().and_then(|p| std::fs::read_to_string(p).ok()).map(tidy);
    (lines, crash)
}

/// The system's name and version, as it gives them.
fn os() -> String {
    let run = |program: &str, args: &[&str]| {
        let out = std::process::Command::new(program).args(args).output().ok()?;
        Some(String::from_utf8_lossy(&out.stdout).trim().to_string()).filter(|s| !s.is_empty())
    };
    let found = match std::env::consts::OS {
        "macos" => run("sw_vers", &["-productVersion"]).map(|v| format!("macOS {v}")),
        "linux" => std::fs::read_to_string("/etc/os-release")
            .ok()
            .and_then(|t| t.lines().find_map(|l| l.strip_prefix("PRETTY_NAME=").map(|v| v.trim_matches('"').to_string()))),
        _ => None,
    };
    found.unwrap_or_else(|| std::env::consts::OS.to_string())
}

/// Opens the window with the details as they are now.
pub fn open(shell: &mut Shell) {
    let (lines, crash) = gather(shell);
    shell.debug = DebugWindow { open: true, lines, crash };
}

/// What Copy puts on the clipboard: in English, as reports are.
fn report(d: &DebugWindow) -> String {
    let mut text: String = d.lines.iter().map(|(k, v)| format!("{k}: {v}\n")).collect();
    if let Some(c) = &d.crash {
        text.push_str(&format!("\nLast crash:\n{c}"));
    }
    text
}

pub fn show(shell: &mut Shell, ctx: &egui::Context) {
    if !shell.debug.open {
        return;
    }
    let mut open = true;
    let mut failed = None;
    let d = &shell.debug;
    crate::widgets::dialog(tr("Debug"), ctx).open(&mut open).default_width(560.0).show(ctx, |ui| {
        ui.label(
            RichText::new(tr("Details for a problem report. Nothing is sent: you copy them into an issue yourself. Issues are public, so read them first."))
                .color(Theme::c().text_muted),
        );
        ui.add_space(8.0);
        egui::Grid::new("debug").num_columns(2).spacing([24.0, 6.0]).show(ui, |ui| {
            for (name, value) in &d.lines {
                ui.label(RichText::new(tr(name)).color(Theme::c().text_muted));
                ui.add(egui::Label::new(tr(value)).wrap());
                ui.end_row();
            }
        });
        if let Some(c) = &d.crash {
            ui.add_space(8.0);
            ui.label(RichText::new(tr("Last crash")).color(Theme::c().text_muted));
            egui::ScrollArea::vertical().max_height(140.0).show(ui, |ui| ui.add(egui::Label::new(RichText::new(c).monospace()).wrap()));
        }
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if crate::widgets::primary_button(ui, &tr("Copy"), true).clicked() {
                ui.ctx().copy_text(report(d));
            }
            if ui.button(tr("Open Settings Folder")).clicked()
                && let Some(dir) = settings_file("")
                && let Err(e) = crate::updates::open_path(dir)
            {
                failed = Some(format!("{} {e}", tr("The folder couldn't be opened:")));
            }
            if ui.button(tr("Report a Problem")).clicked() {
                crate::widgets::open_in_browser(ui.ctx(), &[crate::menu::HelpLink::Feedback.url()]);
            }
        });
    });
    if let Some(e) = failed {
        shell.message = Some((e, true));
    }
    shell.debug.open = open && !ctx.input(|i| i.key_pressed(egui::Key::Escape));
}

#[cfg(test)]
mod tests {
    use super::without_home;

    #[test]
    fn a_report_leaves_out_the_persons_name_in_their_folders() {
        assert_eq!(without_home("/Users/jo/Library/App, /Users/jo/x", Some("/Users/jo")), "~/Library/App, ~/x");
        assert_eq!(without_home("/opt/x", Some("/")), "/opt/x");
    }
}
