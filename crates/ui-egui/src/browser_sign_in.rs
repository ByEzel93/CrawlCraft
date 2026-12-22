//! A sign-in that goes on in the person's browser while a dialog waits for it.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use egui::{Label, RichText, Ui};

use crate::google_account::Asked;
use crate::i18n::{problem, tr};
use crate::theme::Theme;
use crate::widgets::{open_in_browser, primary_button};

/// Waits until the browser is through. It's given what ends the wait, and what the browser shows in the end.
type Wait<T> = Box<dyn FnOnce(&AtomicBool, &str) -> Result<T, String> + Send>;

/// A sign-in that can begin: the page to open, and the wait for it.
pub struct Ready<T> {
    pub page: String,
    pub wait: Wait<T>,
}

/// A sign-in under way; given up when the dialog closes.
struct Browser<T> {
    answer: Asked<T>,
    page: String,
    cancel: Arc<AtomicBool>,
}

impl<T> Drop for Browser<T> {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

pub struct BrowserSignIn<T> {
    browser: Option<Browser<T>>,
    /// Why the last one failed.
    failed: Option<String>,
}

impl<T> Default for BrowserSignIn<T> {
    fn default() -> BrowserSignIn<T> {
        BrowserSignIn { browser: None, failed: None }
    }
}

impl<T: Send + 'static> BrowserSignIn<T> {
    /// Tells why it failed after all.
    pub fn fail(&mut self, why: String) {
        self.failed = Some(why);
    }

    /// The button that begins it, with `beside` next to it, or how far the browser is; returns what came of it.
    pub fn show(&mut self, ui: &mut Ui, button: &str, beside: impl FnOnce(&mut Ui), start: impl FnOnce() -> Result<Ready<T>, String>) -> Option<T> {
        let mut came = None;
        if let Some(b) = &mut self.browser {
            b.answer.receive(ui.ctx());
            if let Asked::Got(got) = std::mem::replace(&mut b.answer, Asked::Not) {
                match got {
                    Ok(t) => came = Some(t),
                    Err(why) => self.failed = Some(why),
                }
                self.browser = None;
                ui.ctx().request_repaint();
            }
        }
        let mut cancel = false;
        ui.horizontal(|ui| match &self.browser {
            Some(b) => {
                ui.spinner();
                ui.label(tr("Waiting for you to sign in in the browser…"));
                if ui.link(tr("Open it again")).clicked() {
                    open_in_browser(ui.ctx(), &[&b.page]);
                }
                cancel = ui.button(tr("Cancel")).clicked();
            }
            None => {
                if primary_button(ui, &tr(button), true).clicked() {
                    self.start(ui, start);
                }
                beside(ui);
            }
        });
        if cancel {
            self.browser = None;
        }
        if let Some(why) = self.failed.as_ref().filter(|_| self.browser.is_none()) {
            ui.add(Label::new(RichText::new(problem(why)).color(Theme::c().danger)).wrap());
        }
        came
    }

    fn start(&mut self, ui: &Ui, start: impl FnOnce() -> Result<Ready<T>, String>) {
        self.failed = None;
        match start() {
            Err(why) => self.failed = Some(why),
            Ok(Ready { page, wait }) => {
                open_in_browser(ui.ctx(), &[&page]);
                let cancel = Arc::new(AtomicBool::new(false));
                let (stop, thanks) = (Arc::clone(&cancel), tr("CrawlCraft is signed in. You can close this page."));
                self.browser = Some(Browser { answer: Asked::start(move || wait(&stop, &thanks)), page, cancel });
            }
        }
    }
}
