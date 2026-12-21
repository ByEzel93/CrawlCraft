//! The line that tries something on one URL before any crawl: the URL, a button and a spinner.

use std::sync::mpsc::{Receiver, TryRecvError};

use egui::{TextEdit, Ui};

use crate::i18n::tr;
use crate::theme::Theme;

/// A try that runs, and what came of the last one.
#[derive(Debug)]
pub struct Trying<T> {
    running: Option<Receiver<T>>,
    pub last: Option<T>,
}

impl<T> Default for Trying<T> {
    fn default() -> Self {
        Trying { running: None, last: None }
    }
}

impl<T> Trying<T> {
    /// `can` says whether there is anything to try; `start` runs it in the background.
    pub fn line(&mut self, ui: &mut Ui, url: &mut String, can: bool, start: impl FnOnce(String) -> Receiver<T>) {
        if let Some(from) = &self.running {
            match from.try_recv() {
                Ok(t) => *self = Trying { running: None, last: Some(t) },
                Err(TryRecvError::Empty) => ui.ctx().request_repaint_after(std::time::Duration::from_millis(200)),
                Err(TryRecvError::Disconnected) => self.running = None,
            }
        }
        ui.horizontal(|ui| {
            let edit = ui.add(TextEdit::singleline(url).desired_width(Theme::URL_FIELD).hint_text(tr("Enter a URL to try it on")));
            edit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tr("Enter a URL to try it on")));
            let entered = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let ready = self.running.is_none() && !url.trim().is_empty() && can;
            if (ui.add_enabled(ready, egui::Button::new(tr("Test"))).clicked() || entered) && ready {
                *self = Trying { running: Some(start(url.clone())), last: None };
            }
            if self.running.is_some() {
                ui.spinner();
                ui.label(tr("Opening the page..."));
            }
        });
    }
}
