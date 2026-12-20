//! The robots.txt pages of the configuration dialog: whether the files are obeyed, and files of
//! one's own for single sites, with a path to test.

use std::sync::mpsc::{Receiver, TryRecvError};

use egui::{RichText, TextEdit, Ui};

use crate::Shell;
use crate::config_pages::section;
use crate::i18n::{message, tr, tr_args};
use crate::pages_dialog::{NamedList, field, switch};
use crate::theme::Theme;
use crawlcraft_core::CrawlConfig;
use crawlcraft_core::config::{CustomRobots, custom_robots_problem};
use crawlcraft_engine::robots::{Robots, Verdict, download_in_background};

const MAX_SITES: usize = 500;

/// What the Custom Robots page keeps while the dialog is open.
#[derive(Debug, Default)]
pub struct Editing {
    /// The site being downloaded for, and its answer to come.
    running: Option<(String, Receiver<Result<String, String>>)>,
    /// Why the last download failed, and for which site.
    failed: Option<(String, String)>,
    path: String,
}

pub fn settings(ui: &mut Ui, c: &mut CrawlConfig) {
    section(ui, "", None, |ui| {
        mode(ui, c);
        // Ignored without a report, no URL is ever blocked.
        ui.add_enabled_ui(c.respect_robots || c.report_robots, |ui| {
            let help = tr("Off: they are left out of every tab, filter and export.");
            switch(ui, &mut c.show_blocked_internal, &tr("Show Internal URLs Blocked by robots.txt"), &help);
            switch(ui, &mut c.show_blocked_external, &tr("Show External URLs Blocked by robots.txt"), &help);
        });
    });
}

fn mode(ui: &mut Ui, c: &mut CrawlConfig) {
    field(ui, &tr("robots.txt Settings"), &tr("Whether the crawl keeps out of what a site's robots.txt disallows."), |ui| {
        // (respect, report) for each choice; reporting only matters while robots.txt is ignored.
        let choices = [("Respect robots.txt", true, false), ("Ignore robots.txt", false, false), ("Ignore robots.txt but report status", false, true)];
        let current = if c.respect_robots {
            0
        } else if c.report_robots {
            2
        } else {
            1
        };
        let label = choices.get(current).map_or("", |choice| choice.0);
        egui::ComboBox::from_id_salt("cfg_robots").selected_text(tr(label)).width(260.0).show_ui(ui, |ui| {
            for (l, respect, report) in choices {
                if crate::widgets::dropdown_item(ui, l == label, &tr(l), None).clicked() {
                    c.respect_robots = respect;
                    c.report_robots = report;
                }
            }
        });
    });
}

pub fn custom(shell: &mut Shell, ui: &mut Ui) {
    let c = &mut shell.config_draft;
    if !c.respect_robots && !c.report_robots {
        crate::pages_dialog::note(ui, crate::pages_dialog::Note::Warning, &tr("robots.txt is ignored, so these files aren't read."), |ui| {
            if ui.button(tr("Respect robots.txt")).clicked() {
                c.respect_robots = true;
            }
        });
    }
    let bad = custom_robots_problem(&c.custom_robots).map(|p| p.0);
    section(ui, "Sites", None, |ui| {
        if c.custom_robots.is_empty() {
            ui.label(RichText::new(tr("No sites yet. Each site without a file here is crawled by its own robots.txt.")).color(Theme::c().text_muted));
        }
        NamedList { max: MAX_SITES, bad, name: |s: &mut CustomRobots| &mut s.site, indent: 10.0, delete_all: false }.show(
            ui,
            &mut c.custom_robots,
            &mut shell.config_ui.row,
            |painter, r, s| {
                let at = r.right_center() - egui::vec2(10.0, 0.0);
                let state = tr(if s.on { "On" } else { "Off" });
                painter.text(at, egui::Align2::RIGHT_CENTER, state, Theme::font(Theme::FONT), Theme::c().text_muted);
            },
            |ui, _| ui.button(tr("+ Add")).clicked().then(|| CustomRobots { site: "https://".into(), ..CustomRobots::default() }),
        );
    });
    receive(shell, ui.ctx());
    // Only the user agent is read from the draft here, so the draft is not copied each frame; it
    // is copied once, when a download starts.
    let mut download = None;
    let draft = &mut shell.config_draft;
    if let Some(s) = shell.config_ui.row.and_then(|i| draft.custom_robots.get_mut(i)) {
        download = editor(ui, s, &mut shell.config_ui.robots);
        test(ui, s, &mut shell.config_ui.robots.path, &draft.robots_user_agent);
    }
    if let Some(site) = download {
        let config = shell.config_draft.clone();
        shell.config_ui.robots.running = Some((site.clone(), download_in_background(config, site)));
        ui.ctx().request_repaint();
    }
}

/// Puts a downloaded file in its site's editor, wherever the list's selection is by now.
fn receive(shell: &mut Shell, ctx: &egui::Context) {
    let state = &mut shell.config_ui.robots;
    let Some((site, from)) = &state.running else { return };
    match from.try_recv() {
        Err(TryRecvError::Empty) => return ctx.request_repaint_after(std::time::Duration::from_millis(200)),
        Err(TryRecvError::Disconnected) => {}
        Ok(Err(why)) => state.failed = Some((site.clone(), why)),
        Ok(Ok(text)) => {
            if let Some(s) = shell.config_draft.custom_robots.iter_mut().find(|s| s.origin().as_ref() == Some(site)) {
                s.text = text;
            }
        }
    }
    state.running = None;
}

/// Shows the editor of one site's file. Returns the site to download its robots.txt for, when
/// Download was pressed; the caller starts the download.
fn editor(ui: &mut Ui, s: &mut CustomRobots, state: &mut Editing) -> Option<String> {
    let mut download = None;
    section(ui, "robots.txt", None, |ui| {
        field(ui, &tr("Website URL"), "", |ui| {
            let site = ui.add(TextEdit::singleline(&mut s.site).desired_width(Theme::URL_FIELD).hint_text("https://www.example.com"));
            site.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tr("Website URL")));
        });
        switch(ui, &mut s.on, &tr("Use This File"), &tr("Read in place of the site's own robots.txt. An empty file blocks nothing."));
        ui.add_space(8.0);
        let text = ui.add(
            TextEdit::multiline(&mut s.text)
                .desired_rows(8)
                .desired_width(f32::INFINITY)
                .code_editor()
                .lock_focus(false)
                .hint_text("User-agent: *\nDisallow: /private/"),
        );
        text.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, "robots.txt"));
        ui.add_space(6.0);
        let origin = s.origin();
        ui.horizontal(|ui| {
            if ui.add_enabled(origin.is_some() && state.running.is_none(), egui::Button::new(tr("Download robots.txt"))).clicked()
                && let Some(o) = &origin
            {
                state.failed = None;
                download = Some(o.clone());
            }
            if ui.add_enabled(!s.text.is_empty(), egui::Button::new(tr("Clear"))).clicked() {
                s.text.clear();
            }
            if state.running.is_some() {
                ui.spinner();
                ui.label(tr("Downloading..."));
            }
        });
        if let Some((site, why)) = &state.failed
            && Some(site) == origin.as_ref()
        {
            let text = tr_args("Couldn't download robots.txt: {0}", &[&message(why)]);
            ui.add(egui::Label::new(RichText::new(text).color(Theme::c().danger)).wrap());
        }
    });
    download
}

/// What the text says about a path, as it is typed.
fn test(ui: &mut Ui, s: &CustomRobots, path: &mut String, agent: &str) {
    section(ui, "Test", None, |ui| {
        field(ui, &tr("Path"), &tr("A path of the site, or a whole URL."), |ui| {
            let edit = ui.add(TextEdit::singleline(path).desired_width(Theme::URL_FIELD).hint_text("/private/page"));
            edit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tr("Path")));
        });
        let typed = path.trim();
        if typed.is_empty() {
            return;
        }
        let base = s.origin().and_then(|o| url::Url::parse(&o).ok()).or_else(|| url::Url::parse("https://example.com").ok());
        let Some(u) = base.and_then(|b| b.join(typed).ok()) else {
            ui.label(tr("Input URL invalid"));
            return;
        };
        let Verdict { allowed, line } = Robots::parse(&s.text, agent).verdict(&u[url::Position::BeforePath..url::Position::AfterQuery]);
        let mut text = tr(if allowed { "Allowed" } else { "Blocked" });
        if let Some((n, line)) = line {
            text = tr_args("{0} by line {1}: {2}", &[&text, &n.to_string(), &line]);
        }
        let color = if allowed { Theme::c().text } else { Theme::c().danger };
        let shown = ui.add(egui::Label::new(RichText::new(text).strong().color(color)).wrap());
        // Said as it changes, for whoever can't see it.
        crate::widgets::announce(&shown, false);
    });
}
