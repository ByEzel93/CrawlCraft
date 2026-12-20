//! What the settings pages of all APIs share: the strip of their parts, the key, and Connect, which
//! tries the key before a crawl relies on it.

use std::sync::mpsc::{Receiver, TryRecvError};

use crate::i18n::{problem, tr, tr_args};
use crate::pages_dialog::{divider, field};
use crate::theme::Theme;
use crate::widgets::{TabSpec, open_in_browser, primary_button, tab_strip};
use egui::{Label, RichText, TextEdit, Ui};

/// The strip over an API's settings; `shown` is the part in view.
pub fn parts(ui: &mut Ui, id: &str, labels: &[String], shown: &mut usize) {
    let tabs: Vec<TabSpec<'_>> = labels.iter().enumerate().map(|(i, label)| TabSpec { label, selected: i == *shown }).collect();
    if let (Some(i), _) = tab_strip(ui, id, &tabs, true, 0.0) {
        *shown = i;
    }
    ui.add_space(10.0);
}

/// The key of an API, where to get one and the environment variable that can hold it.
pub fn key(ui: &mut Ui, key: &mut String, from: &str, page: &str, variable: &str) {
    secret(ui, "API Key", key, from, page, variable);
}

/// [`key`] under another name, such as an access token.
pub fn secret(ui: &mut Ui, name: &str, key: &mut String, from: &str, page: &str, variable: &str) {
    field(ui, &tr(name), &tr("Kept until CrawlCraft quits; it is never saved."), |ui| {
        let edit = ui.add(TextEdit::singleline(key).password(true).desired_width(260.0));
        edit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tr(name)));
    });
    ui.horizontal(|ui| {
        if ui.link(tr_args("Get a key from {0}", &[from])).clicked() {
            open_in_browser(ui.ctx(), &[page]);
        }
        ui.label(RichText::new(tr_args("Or set it in the environment variable {0}.", &[variable])).color(Theme::c().text_muted));
    });
}

/// How far connecting to an API is.
#[derive(Default)]
pub struct Connecting {
    answer: Option<Receiver<Result<(), String>>>,
    failed: Option<String>,
}

impl Connecting {
    fn receive(&mut self, ctx: &egui::Context, on: &mut bool) {
        match self.answer.as_ref().map(Receiver::try_recv) {
            None => return,
            Some(Err(TryRecvError::Empty)) => return ctx.request_repaint_after(std::time::Duration::from_millis(200)),
            Some(Ok(Ok(()))) => *on = true,
            Some(Ok(Err(why))) => self.failed = Some(why),
            Some(Err(TryRecvError::Disconnected)) => {}
        }
        self.answer = None;
    }

    /// Connect or Disconnect, with how that went. `on` is the setting, `missing` what it lacks to
    /// work, `check` tries it in the background; with `force` it can be switched on although that failed.
    pub fn show(&mut self, ui: &mut Ui, on: &mut bool, missing: Option<String>, force: bool, check: impl FnOnce() -> Result<(), String> + Send + 'static) {
        divider(ui);
        self.receive(ui.ctx(), on);
        let connected = *on && missing.is_none();
        ui.horizontal(|ui| {
            if connected {
                if ui.button(tr("Disconnect")).clicked() {
                    *on = false;
                }
            } else if primary_button(ui, &tr("Connect"), self.answer.is_none()).clicked() {
                self.failed = missing.clone();
                if missing.is_none() {
                    self.answer = Some(crawlcraft_engine::in_background(check));
                }
            }
            if self.answer.is_some() {
                ui.spinner();
                return;
            }
            let (text, color) = if connected { ("Connected", Theme::MARK_GREEN) } else { ("Not Connected", Theme::c().text_muted) };
            ui.label(RichText::new(tr(text)).color(color));
        });
        if let Some(why) = self.failed.as_ref().filter(|_| !connected && self.answer.is_none()) {
            ui.add(Label::new(RichText::new(problem(why)).color(Theme::c().danger)).wrap());
            if force && missing.is_none() && ui.link(tr("Connect anyway")).clicked() {
                *on = true;
            }
        }
    }
}
