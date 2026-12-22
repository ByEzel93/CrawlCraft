//! What the settings pages of Google's services share: the sign-in, what is asked of Google while
//! the dialog is open, the days and the addresses.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};

use crate::custom_window::combo;
use crate::i18n::{problem, tr, tr_args};
use crate::pages_dialog::{divider, entry, field, number, switch};
use crate::theme::Theme;
use crate::widgets::{dropdown_item, open_in_browser, primary_button};
use crawlcraft_core::CrawlConfig;
use crawlcraft_core::config::{GoogleAccess, GoogleService, Secret};
use crawlcraft_core::google::{MOST_ROWS, Matching, Period, Range};
use crawlcraft_engine::google::{self, CLIENT_ID_VARIABLE, CLIENT_SECRET_VARIABLE, has_client};
use egui::{ComboBox, Label, RichText, TextEdit, Ui};

const GET_A_CLIENT: &str = "https://console.cloud.google.com/apis/credentials";

/// Something asked of Google in the background.
pub enum Asked<T> {
    Not,
    Waiting(Receiver<Result<T, String>>),
    Got(Result<T, String>),
}

impl<T: Send + 'static> Asked<T> {
    pub fn start(job: impl FnOnce() -> Result<T, String> + Send + 'static) -> Asked<T> {
        Asked::Waiting(crawlcraft_engine::in_background(job))
    }

    pub fn receive(&mut self, ctx: &egui::Context) {
        let Asked::Waiting(answer) = self else { return };
        match answer.try_recv() {
            Ok(got) => *self = Asked::Got(got),
            Err(TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(200)),
            Err(TryRecvError::Disconnected) => *self = Asked::Not,
        }
    }

    /// What came; while waiting a spinner, and the reason when it failed.
    pub fn show(&self, ui: &mut Ui) -> Option<&T> {
        match self {
            Asked::Not => None,
            Asked::Waiting(_) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(muted(tr("Please wait…")));
                });
                None
            }
            Asked::Got(Ok(t)) => Some(t),
            Asked::Got(Err(why)) => {
                ui.add(Label::new(RichText::new(problem(why)).color(Theme::c().danger)).wrap());
                None
            }
        }
    }
}

/// A sign-in under way in the browser; given up when the dialog closes.
struct Browser {
    answer: Asked<String>,
    page: String,
    cancel: Arc<AtomicBool>,
}

impl Drop for Browser {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// Where the sign-in to a service stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Login {
    Out,
    In,
    /// The person has just signed out.
    JustLeft,
}

/// The sign-in to one service.
pub struct SignIn {
    service: GoogleService,
    browser: Option<Browser>,
    /// Why the last one failed.
    failed: Option<String>,
}

impl SignIn {
    pub fn to(service: GoogleService) -> SignIn {
        SignIn { service, browser: None, failed: None }
    }

    /// The button to sign in, or out again.
    pub fn show(&mut self, ui: &mut Ui, c: &mut CrawlConfig) -> Login {
        if !has_client() {
            client(ui, &mut c.apis.google);
        }
        if !google::signed_in(c, self.service) {
            self.ask(ui, c);
            return Login::Out;
        }
        let mut out = false;
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr("Signed In")).color(Theme::MARK_GREEN));
            // One given by the environment isn't the window's to drop.
            out = c.apis.google.permissions.contains_key(&self.service) && ui.button(tr("Sign Out")).clicked();
        });
        if out {
            c.apis.google.permissions.remove(&self.service);
            return Login::JustLeft;
        }
        Login::In
    }

    /// The button, or how far the sign-in in the browser is.
    fn ask(&mut self, ui: &mut Ui, c: &mut CrawlConfig) {
        if let Some(b) = &mut self.browser {
            b.answer.receive(ui.ctx());
            if let Asked::Got(got) = &b.answer {
                match got {
                    Ok(lasting) => {
                        c.apis.google.permissions.insert(self.service, Secret(lasting.clone()));
                    }
                    Err(why) => self.failed = Some(why.clone()),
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
                if primary_button(ui, &tr("Sign In with Google"), true).clicked() {
                    self.start(ui, c);
                }
                ui.label(muted(tr("Not Signed In")));
            }
        });
        if cancel {
            self.browser = None;
        }
        if let Some(why) = self.failed.as_ref().filter(|_| self.browser.is_none()) {
            ui.add(Label::new(RichText::new(problem(why)).color(Theme::c().danger)).wrap());
        }
    }

    fn start(&mut self, ui: &Ui, c: &CrawlConfig) {
        self.failed = None;
        match google::SignIn::new(c, self.service) {
            Err(why) => self.failed = Some(why),
            Ok(s) => {
                let (page, cancel, config) = (s.url.clone(), Arc::new(AtomicBool::new(false)), c.clone());
                open_in_browser(ui.ctx(), &[&page]);
                let (stop, thanks) = (Arc::clone(&cancel), tr("CrawlCraft is signed in. You can close this page."));
                self.browser = Some(Browser { answer: Asked::start(move || s.wait(&config, &thanks, &stop)), page, cancel });
            }
        }
    }
}

/// The app registered with Google that people sign in to, for a version that comes without one.
fn client(ui: &mut Ui, g: &mut GoogleAccess) {
    for (label, text, hidden) in [("Client ID", &mut g.client_id, false), ("Client Secret", &mut g.client_secret.0, true)] {
        entry(ui, &tr(label), "", |ui| {
            let edit = ui.add(TextEdit::singleline(text).password(hidden).desired_width(f32::INFINITY));
            edit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tr(label)));
        });
    }
    let kept = tr("Kept until CrawlCraft quits; it is never saved.");
    let variables = tr_args("Or set them in the environment variables {0} and {1}.", &[CLIENT_ID_VARIABLE, CLIENT_SECRET_VARIABLE]);
    crate::pages_dialog::help_under(ui, &format!("{kept} {variables}"));
    crate::pages_dialog::under(ui, |ui| {
        if ui.link(tr("Create one for a desktop app in Google Cloud")).clicked() {
            open_in_browser(ui.ctx(), &[GET_A_CLIENT]);
        }
    });
    divider(ui);
}

pub fn muted(text: String) -> RichText {
    RichText::new(text).color(Theme::c().text_muted)
}

/// A choice of names that come from Google; returns the place of a new one.
pub fn pick<'a>(ui: &mut Ui, label: &str, shown: String, names: impl Iterator<Item = (&'a str, bool)>) -> Option<usize> {
    let mut picked = None;
    entry(ui, &tr(label), "", |ui| {
        let list = ComboBox::from_id_salt(("google", label)).width(Theme::FIELD).truncate().selected_text(shown).show_ui(ui, |ui| {
            for (i, (name, on)) in names.enumerate() {
                if dropdown_item(ui, on, name, None).clicked() {
                    picked = Some(i);
                }
            }
        });
        list.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, tr(label)));
    });
    picked
}

/// The days of a custom range as they are typed.
pub type TypedDays = Option<[String; 2]>;

/// The days the numbers are of.
pub fn period(ui: &mut Ui, c: &mut Period, typed: &mut TypedDays) {
    let today = chrono::Local::now().date_naive();
    let before = c.days(today);
    // The days a range means are its line of help.
    let days = before.as_ref().ok().filter(|_| c.range != Range::Custom).map(|(first, last)| format!("{first} – {last}")).unwrap_or_default();
    field(ui, &tr("Date Range"), &days, |ui| combo(ui, "google_range", &mut c.range, &Range::ALL, Range::label, Theme::FIELD));
    if c.range != Range::Custom {
        *typed = None;
        return;
    }
    // A range just made custom starts with the days it had.
    if let (None, None, Ok((first, last))) = (c.first_day, c.last_day, before) {
        (c.first_day, c.last_day) = (Some(first), Some(last));
    }
    let days = typed.get_or_insert_with(|| [c.first_day, c.last_day].map(|d| d.map(|d| d.to_string()).unwrap_or_default()));
    for ((label, text), day) in ["Start Date", "End Date"].into_iter().zip(days).zip([&mut c.first_day, &mut c.last_day]) {
        field(ui, &tr(label), &tr("Year-month-day, such as 2026-01-31."), |ui| {
            let edit = ui.add(TextEdit::singleline(text).desired_width(f32::INFINITY));
            edit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tr(label)));
            if edit.changed() {
                *day = text.trim().parse().ok();
            }
        });
    }
    if let Err(why) = c.days(today) {
        ui.label(RichText::new(tr(why)).color(Theme::c().danger));
    }
}

/// Which addresses are the same page and how many rows are asked for. `crawl_new` is the name and
/// the help of the switch that crawls new addresses; `first` says which rows come first.
pub fn matching(ui: &mut Ui, c: &mut Matching, crawl_new: &[&str; 2], first: &str) {
    switch(
        ui,
        &mut c.any_slash,
        &tr("Match Trailing and Non-Trailing Slash URLs"),
        &tr("An address counts as the same page with and without a slash at its end."),
    );
    switch(ui, &mut c.any_case, &tr("Match Uppercase & Lowercase URLs"), &tr("Capital letters in an address make no difference."));
    let [name, help] = crawl_new.map(tr);
    switch(ui, &mut c.crawl_new, &name, &help);
    switch(ui, &mut c.limited, &tr("Limit Max Results"), &tr(first));
    if c.limited {
        number(ui, &tr("Max Results"), &mut c.most_rows, 1..=MOST_ROWS);
    }
}
