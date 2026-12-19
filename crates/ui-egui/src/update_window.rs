//! The Software Update dialog: the check's result, the new version's notes, and the download and
//! install with its progress.

use crate::Shell;
use crate::i18n::{tr, tr_args};
use crate::theme::Theme;
use crate::updates::{Release, Status, VERSION, open_path};
use egui::Ui;

/// What the person chose in the dialog this frame.
enum Choice {
    None,
    Close,
    Install(Release),
    Skip(String),
    Cancel,
    Page(String),
}

pub fn show(shell: &mut Shell, ctx: &egui::Context) {
    shell.updates.tick(ctx);
    if !shell.updates.open {
        return;
    }
    let status = shell.updates.status();
    if status == Status::Restart {
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        return;
    }
    let crawling = shell.state() != crawlcraft_engine::SpiderState::Idle;
    let mut choice = Choice::None;
    let mut open = true;
    crate::widgets::dialog(tr("Software Update"), ctx)
        .id(egui::Id::unique("software_update"))
        .open(&mut open)
        .resizable(false)
        .default_width(Theme::UPDATE_WIDTH)
        .show(ctx, |ui| {
            ui.set_width(Theme::UPDATE_WIDTH);
            choice = body(ui, &status, crawling);
        });
    if !open {
        choice = Choice::Close;
    }
    match choice {
        Choice::None => {}
        Choice::Close => shell.updates.close(),
        Choice::Install(r) => shell.updates.start_install(r, ctx),
        Choice::Skip(v) => shell.updates.skip(&v),
        Choice::Cancel => shell.updates.cancel_download(),
        Choice::Page(url) => {
            if let Err(e) = open_path(url) {
                shell.message = Some((format!("{} {e}", tr("The page couldn't be opened:")), true));
            }
        }
    }
}

fn body(ui: &mut Ui, status: &Status, crawling: bool) -> Choice {
    match status {
        Status::Idle | Status::Checking => busy(ui, &tr("Checking for updates...")),
        Status::UpToDate => message(ui, &tr("You're up to date"), &tr_args("CrawlCraft {0} is the newest version.", &[VERSION])),
        Status::Available(r) => available(ui, r, crawling),
        Status::Downloading { got, total } => downloading(ui, *got, *total),
        Status::Installing | Status::Restart => busy(ui, &tr("Installing the update...")),
        Status::Manual(folder) => {
            message(ui, &tr("Downloaded"), &tr_args("The update couldn't be installed here, so its file was opened in {0}. Install it from there.", &[folder]))
        }
        Status::Failed(e) => failed(ui, e),
    }
}

fn heading(ui: &mut Ui, text: &str) {
    ui.label(egui::RichText::new(text).font(Theme::bold(Theme::FONT_CFG_TITLE)));
    ui.add_space(6.0);
}

fn buttons(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.add_space(Theme::CFG_GAP);
    // In a row, so the right-to-left layout takes one line and not the dialog's whole height.
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), add);
    });
}

fn busy(ui: &mut Ui, text: &str) -> Choice {
    ui.horizontal(|ui| {
        ui.spinner();
        ui.label(text);
    });
    Choice::None
}

fn message(ui: &mut Ui, title: &str, text: &str) -> Choice {
    heading(ui, title);
    ui.label(text);
    let mut c = Choice::None;
    buttons(ui, |ui| {
        if ui.button(tr("OK")).clicked() {
            c = Choice::Close;
        }
    });
    c
}

fn failed(ui: &mut Ui, error: &str) -> Choice {
    heading(ui, &tr("The update didn't work"));
    ui.label(error);
    let mut c = Choice::None;
    buttons(ui, |ui| {
        if ui.button(tr("Close")).clicked() {
            c = Choice::Close;
        }
        if ui.button(tr("Open the Releases Page")).clicked() {
            c = Choice::Page(format!("https://github.com/{}/releases", crate::updates::REPO));
        }
    });
    c
}

fn available(ui: &mut Ui, r: &Release, crawling: bool) -> Choice {
    heading(ui, &tr("A new version of CrawlCraft is available"));
    ui.label(tr_args("CrawlCraft {0} is out; you have {1}.", &[&r.version, VERSION]));
    ui.add_space(Theme::CFG_INSET);
    if !r.notes.trim().is_empty() {
        ui.label(egui::RichText::new(tr("What's new")).strong());
        egui::Frame::new().stroke(egui::Stroke::new(1.0, Theme::c().border)).inner_margin(8).show(ui, |ui| {
            egui::ScrollArea::vertical().max_height(Theme::UPDATE_NOTES_HEIGHT).show(ui, |ui| {
                ui.set_width(ui.available_width());
                crate::markdown::show(ui, release_notes(&r.notes));
            });
        });
    }
    let installable = crate::updates::platform_asset(r).is_some();
    if crawling && installable {
        ui.add_space(6.0);
        ui.label(egui::RichText::new(tr("Installing restarts CrawlCraft, and the crawl that's running now is lost.")).color(Theme::c().text_muted));
    }
    let mut c = Choice::None;
    buttons(ui, |ui| {
        let label = if installable { tr("Install and Restart") } else { tr("Download") };
        if crate::widgets::primary_button(ui, &label, true).clicked() {
            c = if installable { Choice::Install(r.clone()) } else { Choice::Page(r.page.clone()) };
        }
        if ui.button(tr("Remind Me Later")).clicked() {
            c = Choice::Close;
        }
        if ui.button(tr("Skip This Version")).clicked() {
            c = Choice::Skip(r.version.clone());
        }
    });
    c
}

fn downloading(ui: &mut Ui, got: u64, total: u64) -> Choice {
    heading(ui, &tr("Downloading the update..."));
    let mb = |b: u64| crate::i18n::decimal(b as f64 / 1_048_576.0, 1);
    let (fraction, text) =
        if total > 0 { (got as f32 / total as f32, tr_args("{0} MB of {1} MB", &[&mb(got), &mb(total)])) } else { (0.0, tr_args("{0} MB", &[&mb(got)])) };
    ui.add(egui::ProgressBar::new(fraction).text(text).fill(Theme::accent()));
    let mut c = Choice::None;
    buttons(ui, |ui| {
        if ui.button(tr("Cancel")).clicked() {
            c = Choice::Cancel;
        }
    });
    c
}

/// The release notes without their install steps: this dialog installs the update itself.
fn release_notes(notes: &str) -> &str {
    let notes = notes.trim();
    notes.find("\n## Install").map_or(notes, |at| notes[..at].trim_end())
}
