//! A sign-in that goes on in the person's browser while a dialog waits for it.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use egui::{Label, RichText, Ui};

use crate::google_account::Asked;
use crate::i18n::{problem, tr};
use crate::theme::Theme;
use crate::widgets::{open_in_browser, primary_button};

const BROKEN_OFF: &str = "The sign-in broke off. Try again.";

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

    /// What came of the sign-in, once the browser is through.
    fn came(&mut self, ctx: &egui::Context) -> Option<T> {
        self.browser.as_mut()?.answer.receive(ctx);
        // One still waited for stays: it is where the answer arrives.
        let answer = self.browser.take_if(|b| !matches!(b.answer, Asked::Waiting(_))).map(|mut b| std::mem::take(&mut b.answer))?;
        ctx.request_repaint();
        match answer {
            Asked::Got(Ok(t)) => return Some(t),
            Asked::Got(Err(why)) => self.failed = Some(why),
            Asked::Not | Asked::Waiting(_) => self.failed = Some(BROKEN_OFF.into()),
        }
        None
    }

    /// The button that begins it, with `beside` next to it, or how far the browser is; returns what came of it.
    pub fn show(&mut self, ui: &mut Ui, button: &str, beside: impl FnOnce(&mut Ui), start: impl FnOnce() -> Result<Ready<T>, String>) -> Option<T> {
        let came = self.came(ui.ctx());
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

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;
    use std::time::{Duration, Instant};

    use super::*;

    /// A sign-in under way, whose answer is what `wait` returns.
    fn under_way(wait: impl FnOnce() -> Result<u8, String> + Send + 'static) -> BrowserSignIn<u8> {
        let browser = Browser { answer: Asked::start(wait), page: String::new(), cancel: Arc::default() };
        BrowserSignIn { browser: Some(browser), failed: None }
    }

    fn frame(sign_in: &mut BrowserSignIn<u8>) -> Option<u8> {
        let mut came = None;
        let mut drawn = egui::Context::default().run_ui(egui::RawInput::default(), |ui| {
            came = came.or(sign_in.show(ui, "Sign In", |_| {}, || Err("it has begun already".into())));
        });
        drawn.textures_delta.clear();
        came
    }

    /// Draws until the sign-in is over.
    fn end(sign_in: &mut BrowserSignIn<u8>) -> Option<u8> {
        let until = Instant::now() + Duration::from_secs(20);
        while Instant::now() < until {
            let came = frame(sign_in);
            if came.is_some() || sign_in.browser.is_none() {
                return came;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("it is waited for forever");
    }

    #[test]
    fn an_answer_that_comes_after_a_while_is_taken() {
        let (send, answer) = channel();
        let mut sign_in = under_way(move || answer.recv().map_err(|e| e.to_string())?);
        for _ in 0..3 {
            assert_eq!(frame(&mut sign_in), None);
            assert!(sign_in.browser.is_some(), "the person is still in the browser");
        }
        send.send(Ok(7)).expect("still waited for");
        assert_eq!(end(&mut sign_in), Some(7));
        assert!(sign_in.browser.is_none() && sign_in.failed.is_none());
    }

    #[test]
    fn a_sign_in_that_failed_or_broke_off_says_so() {
        let mut sign_in = under_way(|| Err("refused".into()));
        assert_eq!((end(&mut sign_in), sign_in.failed.as_deref()), (None, Some("refused")));
        // What waited is gone without a word.
        let mut sign_in = under_way(|| Ok(1));
        if let Some(b) = &mut sign_in.browser {
            b.answer = Asked::Waiting(channel().1);
        }
        assert_eq!((end(&mut sign_in), sign_in.failed.as_deref()), (None, Some(BROKEN_OFF)));
    }
}
