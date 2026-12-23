//! What the settings pages of all APIs share: the strip of their parts, the key, and Connect, which
//! tries the key before a crawl relies on it.

use std::sync::mpsc::{Receiver, TryRecvError};

use crate::i18n::{problem, tr, tr_args};
use crate::pages_dialog::{divider, entry};
use crate::theme::Theme;
use crate::widgets::{CellMark, TabSpec, open_in_browser, page_tabs, primary_button};
use egui::{Label, RichText, TextEdit, Ui};

/// The strip over an API's settings; `shown` is the part in view.
pub fn parts(ui: &mut Ui, id: &str, labels: &[String], shown: &mut usize) {
    parts_with(ui, id, labels, shown, 0.0, |_| {});
}

/// [`parts`] with something at the end of its row, `room` wide.
pub fn parts_with(ui: &mut Ui, id: &str, labels: &[String], shown: &mut usize, room: f32, end: impl FnOnce(&mut Ui)) {
    let tabs: Vec<TabSpec<'_>> = labels.iter().enumerate().map(|(i, label)| TabSpec { label, selected: i == *shown }).collect();
    let (picked, rest) = page_tabs(ui, id, &tabs, room);
    if let Some(i) = picked {
        *shown = i;
    }
    if room > 0.0 {
        ui.scope_builder(egui::UiBuilder::new().max_rect(rest).layout(egui::Layout::right_to_left(egui::Align::Center)), end);
    }
    ui.add_space(14.0);
}

/// The key of an API, where to get one and the environment variable that can hold it.
pub fn key(ui: &mut Ui, key: &mut String, from: &str, page: &str, variable: &str) {
    secret(ui, "API Key", key, from, page, variable);
}

/// [`key`] under another name, such as an access token.
pub fn secret(ui: &mut Ui, name: &str, key: &mut String, from: &str, page: &str, variable: &str) {
    let link = tr_args("Get a key from {0}", &[from]);
    let help = tr_args("Kept until CrawlCraft quits. Set {0} to use it in scheduled crawls and the command line.", &[variable]);
    entry(ui, &tr(name), &help, |ui| {
        let room = crate::widgets::text_width(ui.painter(), &link, &Theme::font(Theme::FONT)) + 2.0 * ui.spacing().item_spacing.x;
        let edit = ui.add(TextEdit::singleline(key).password(true).desired_width(ui.available_width() - room));
        edit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tr(name)));
        if ui.link(&link).clicked() {
            open_in_browser(ui.ctx(), &[page]);
        }
    });
}

/// Whether an API is connected, as a pill with a mark, so it isn't told by colour alone. As high as the button beside it.
fn state(ui: &mut Ui, connected: bool) {
    let c = Theme::c();
    let (text, fill) = if connected { (tr("Connected"), c.note_success) } else { (tr("Not Connected"), c.note_warning) };
    let words = ui.painter().layout_no_wrap(text.clone(), Theme::font(Theme::FONT), c.text);
    let left = 10.0 + CellMark::WIDTH;
    let (at, resp) = ui.allocate_exact_size(egui::vec2(left + words.size().x + 12.0, Theme::CONTROL_HEIGHT), egui::Sense::hover());
    ui.painter().rect_filled(at, at.height() / 2.0, fill);
    let mark = at.left_center() + egui::vec2(10.0 + CellMark::WIDTH / 2.0 - 2.0, 0.0);
    if connected {
        CellMark::Current.paint(ui.painter(), mark);
    } else {
        ui.painter().circle_stroke(mark, 5.0, egui::Stroke::new(1.5, c.text));
    }
    ui.painter().galley(egui::pos2(at.left() + left, at.center().y - words.size().y / 2.0), words, c.text);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &text));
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
            state(ui, connected);
        });
        if let Some(why) = self.failed.as_ref().filter(|_| !connected && self.answer.is_none()) {
            ui.add(Label::new(RichText::new(problem(why)).color(Theme::c().danger)).wrap());
            if force && missing.is_none() && ui.link(tr("Connect anyway")).clicked() {
                *on = true;
            }
        }
    }
}
