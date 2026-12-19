//! Configuration › Authentication: passwords for HTTP authentication, sites logged in to in a browser,
//! and the question a crawl asks when a site wants a password it doesn't have.

use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

use crawlcraft_core::config::{Credential, SiteLogin};
use crawlcraft_engine::login::LoginWindow;
use egui::{RichText, Ui};

use crate::Shell;
use crate::i18n::{tr, tr_args};
use crate::theme::Theme;
use crate::{config_pages::section, pages_dialog::switch};

/// A user name and password being typed in.
#[derive(Default)]
pub struct Form {
    credential: Credential,
    error: String,
}

/// Adding a site to Forms Based.
#[derive(Default)]
pub enum Adding {
    #[default]
    No,
    Address(String),
    Opening(Receiver<Result<LoginWindow, String>>),
    Open(LoginWindow),
    Reading(Receiver<Result<Option<SiteLogin>, String>>),
    Failed(String),
}

fn muted(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(tr(text)).color(Theme::c().text_muted));
}

pub fn standards(shell: &mut Shell, ui: &mut Ui) {
    let auth = &mut shell.config_draft.auth;
    section(ui, "", None, |ui| {
        switch(
            ui,
            &mut auth.allow,
            &tr("Allow standards based authentication"),
            &tr("Answer Basic and Digest login requests with the data below, and ask for what is missing."),
        );
    });
    section(ui, "Authentication Data", None, |ui| {
        if auth.credentials.is_empty() {
            muted(ui, "No authentication data");
        }
        let rows = auth.credentials.iter().map(|c| vec![c.target.clone(), c.username.clone(), "••••••".into()]).collect();
        if let Some(i) = removable(ui, "cfg_auth", rows) {
            auth.credentials.remove(i);
        }
        ui.horizontal(|ui| {
            if ui.button(tr("Add")).clicked() {
                shell.config_ui.credential = Some(Form::default());
            }
            if ui.button(tr("Delete All")).clicked() {
                auth.credentials.clear();
            }
        });
    });
    add_credential(shell, ui.ctx());
}

/// A table whose rows can be removed; returns the row to remove.
fn removable(ui: &mut Ui, id: &str, rows: Vec<Vec<String>>) -> Option<usize> {
    let mut remove = None;
    egui::Grid::new(id).num_columns(4).striped(true).spacing([16.0, 4.0]).show(ui, |ui| {
        for (i, row) in rows.into_iter().enumerate() {
            for cell in row {
                ui.label(cell);
            }
            if ui.small_button(tr("Remove")).clicked() {
                remove = Some(i);
            }
            ui.end_row();
        }
    });
    remove
}

/// The fields for a user name and password, and for what they are for unless that is settled.
fn fields(ui: &mut Ui, form: &mut Form, with_target: bool) {
    let c = &mut form.credential;
    egui::Grid::new("cfg_cred").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
        let mut row = |label: &str, value: &mut String, secret: bool| {
            let label = ui.label(tr(label));
            ui.add(egui::TextEdit::singleline(value).password(secret).desired_width(280.0)).labelled_by(label.id);
            ui.end_row();
        };
        if with_target {
            row("URL/Host:", &mut c.target, false);
        }
        row("Username:", &mut c.username, false);
        row("Password:", &mut c.password, true);
    });
    if !form.error.is_empty() {
        ui.colored_label(Theme::c().danger, form.error.as_str());
    }
}

/// The Add Authentication form: URL or host, username, password.
fn add_credential(shell: &mut Shell, ctx: &egui::Context) {
    let Some(form) = shell.config_ui.credential.as_mut() else { return };
    let mut done = None;
    egui::Modal::new(egui::Id::unique("cfg_add_credential")).show(ctx, |ui| {
        ui.label(RichText::new(tr("Add Authentication")).strong());
        fields(ui, form, true);
        done = crate::widgets::ok_cancel(ui, true);
    });
    let credentials = &mut shell.config_draft.auth.credentials;
    match done {
        Some(true) => {
            form.credential.target = form.credential.target.trim().to_string();
            let target = &form.credential.target;
            if target.is_empty() {
                form.error = tr("Enter URL or host");
            } else if credentials.iter().any(|c| c.target.eq_ignore_ascii_case(target)) {
                form.error = tr("Duplicate URL or host specified");
            } else {
                credentials.push(form.credential.clone());
                shell.config_ui.credential = None;
            }
        }
        Some(false) => shell.config_ui.credential = None,
        None => {}
    }
}

/// Asks for the password of a site the crawl can't read without one.
pub fn ask_password(shell: &mut Shell, ctx: &egui::Context) {
    if shell.password.is_none() {
        let Some(site) = shell.session.password_wanted() else { return };
        shell.password = Some(Form { credential: Credential { target: site, ..Credential::default() }, error: String::new() });
    }
    let Some(form) = shell.password.as_mut() else { return };
    let mut done = None;
    egui::Modal::new(egui::Id::unique("ask_password")).show(ctx, |ui| {
        ui.set_width(440.0);
        ui.label(RichText::new(tr("Password Needed")).strong());
        ui.add_space(4.0);
        ui.label(tr_args("{0} asks for a user name and password.", &[&form.credential.target]));
        muted(ui, "It is the site being crawled or one it links to. Cancel leaves the protected pages out. The password is kept only while the app is open.");
        ui.add_space(8.0);
        fields(ui, form, false);
        ui.add_space(8.0);
        done = crate::widgets::ok_cancel(ui, !form.credential.username.is_empty());
    });
    if done.is_some()
        && let Some(form) = shell.password.take()
        && done == Some(true)
    {
        shell.message = Some(match shell.session.give_password(form.credential) {
            Ok(n) => (tr_args("Crawling again: {0}", &[&n.to_string()]), false),
            Err(e) => (tr(&e), true),
        });
    }
}

pub fn forms(shell: &mut Shell, ui: &mut Ui) {
    let auth = &mut shell.config_draft.auth;
    section(ui, "Sites Logged In To", None, |ui| {
        if auth.logins.is_empty() {
            muted(ui, "Not logged in to any site");
        }
        let rows = auth.logins.iter().map(|l| {
            let stored = l.local_storage.len() + l.session_storage.len();
            vec![l.site.clone(), tr_args("{0} cookies, {1} stored values", &[&l.cookies.len().to_string(), &stored.to_string()])]
        });
        if let Some(i) = removable(ui, "cfg_logins", rows.collect()) {
            auth.logins.remove(i);
        }
        ui.horizontal(|ui| {
            if ui.button(tr("Add")).clicked() {
                shell.config_ui.login = Adding::Address(String::new());
            }
            if ui.button(tr("Delete All")).clicked() {
                auth.logins.clear();
            }
        });
    });
    section(ui, "Good to know", None, |ui| {
        ui.label(tr("A crawl opens every link it finds, also those that change or delete something. Exclude them first."));
        ui.add_space(4.0);
        muted(ui, "A login lasts until the site ends it. Then log in again. Logins are kept only while the app is open.");
    });
    add_login(shell, ui.ctx());
}

/// What a background task sent, or `None` while it is still under way.
pub fn arrived<T>(from: &Receiver<Result<T, String>>, ctx: &egui::Context) -> Option<Result<T, String>> {
    match from.try_recv() {
        Ok(r) => Some(r),
        Err(TryRecvError::Empty) => {
            ctx.request_repaint_after(Duration::from_millis(200));
            None
        }
        Err(TryRecvError::Disconnected) => Some(Err("The browser stopped".into())),
    }
}

/// Runs `work` on a thread of its own.
pub fn start<T: Send + 'static>(ctx: &egui::Context, work: impl FnOnce() -> Result<T, String> + Send + 'static) -> Receiver<Result<T, String>> {
    let (to, from) = channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let _ = to.send(work());
        ctx.request_repaint();
    });
    from
}

/// The steps of logging in: the address, the browser window, and what it holds in the end.
fn add_login(shell: &mut Shell, ctx: &egui::Context) {
    let step = std::mem::take(&mut shell.config_ui.login);
    shell.config_ui.login = match step {
        Adding::No => Adding::No,
        Adding::Address(address) => ask_address(shell, ctx, address),
        Adding::Opening(from) => match arrived(&from, ctx) {
            None if waiting(ctx, "Opening the browser...") => Adding::No,
            None => Adding::Opening(from),
            Some(Ok(window)) => Adding::Open(window),
            Some(Err(e)) => Adding::Failed(e),
        },
        Adding::Open(window) if !window.is_open() => Adding::Failed("The browser was closed before Done was chosen.".into()),
        Adding::Open(window) => match while_open(ctx) {
            Some(true) => Adding::Reading(start(ctx, move || window.finish())),
            Some(false) => Adding::No,
            None => Adding::Open(window),
        },
        Adding::Reading(from) => match arrived(&from, ctx) {
            None if waiting(ctx, "Reading the login...") => Adding::No,
            None => Adding::Reading(from),
            Some(Ok(Some(login))) => {
                let logins = &mut shell.config_draft.auth.logins;
                logins.retain(|l| l.site != login.site);
                logins.push(login);
                Adding::No
            }
            Some(Ok(None)) => Adding::Failed("The site kept nothing in the browser, so there is no login to crawl with.".into()),
            Some(Err(e)) => Adding::Failed(e),
        },
        Adding::Failed(e) => {
            let mut closed = false;
            modal(ctx, |ui| {
                ui.colored_label(Theme::c().danger, tr(&e));
                ui.add_space(8.0);
                closed = crate::widgets::primary_button(ui, &tr("OK"), true).clicked();
            });
            if closed { Adding::No } else { Adding::Failed(e) }
        }
    };
}

fn modal(ctx: &egui::Context, add: impl FnOnce(&mut Ui)) {
    egui::Modal::new(egui::Id::unique("cfg_add_login")).show(ctx, |ui| {
        ui.set_width(440.0);
        ui.label(RichText::new(tr("Log In to a Site")).strong());
        ui.add_space(8.0);
        add(ui);
    });
}

fn ask_address(shell: &Shell, ctx: &egui::Context, mut address: String) -> Adding {
    let mut done = None;
    modal(ctx, |ui| {
        let label = ui.label(tr("Address of the login page"));
        let field =
            ui.add(egui::TextEdit::singleline(&mut address).hint_text("https://www.example.com/login").desired_width(f32::INFINITY)).labelled_by(label.id);
        let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        ui.add_space(8.0);
        let ready = !address.trim().is_empty();
        done = crate::widgets::ok_cancel(ui, ready).or((entered && ready).then_some(true));
    });
    match done {
        None => Adding::Address(address),
        Some(false) => Adding::No,
        Some(true) => {
            let config = shell.config_draft.clone();
            Adding::Opening(start(ctx, move || LoginWindow::open(&address, &config)))
        }
    }
}

/// Says what is under way; true when the person cancels it.
fn waiting(ctx: &egui::Context, what: &str) -> bool {
    let mut cancel = false;
    modal(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(tr(what));
        });
        ui.add_space(8.0);
        cancel = ui.button(tr("Cancel")).clicked();
    });
    cancel
}

/// While the browser window is open: `Some(true)` once the person is logged in, `Some(false)` to give up.
fn while_open(ctx: &egui::Context) -> Option<bool> {
    // Notices when the window is closed.
    ctx.request_repaint_after(Duration::from_millis(500));
    let mut done = None;
    modal(ctx, |ui| {
        ui.label(tr("Log in to the site in the browser window that opened. Come back when you see the page for members, and choose Done."));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if crate::widgets::primary_button(ui, &tr("Done"), true).clicked() {
                done = Some(true);
            }
            if ui.button(tr("Cancel")).clicked() {
                done = Some(false);
            }
        });
    });
    done
}
