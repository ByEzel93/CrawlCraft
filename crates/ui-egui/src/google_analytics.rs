//! Google Analytics' settings page (Configuration › API Access › Google Analytics 4).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, Mutex, PoisonError};

use crate::api_account::{Connecting, parts};
use crate::config_pages::section;
use crate::custom_window::combo;
use crate::i18n::{problem, tr, tr_args};
use crate::metric_tree::MetricTree;
use crate::pages_dialog::{divider, field, number, switch};
use crate::theme::Theme;
use crate::widgets::{dropdown_item, open_in_browser, primary_button};
use crawlcraft_core::CrawlConfig;
use crawlcraft_core::analytics::{AnalyticsConfig, Dimension, FilterBy, Group, MOST_ROWS, Metric, Property, Quota, Range};
use crawlcraft_core::config::GoogleAccess;
use crawlcraft_engine::analytics::{self, Owner, Stream};
use crawlcraft_engine::google::{CLIENT_ID_VARIABLE, CLIENT_SECRET_VARIABLE, has_client};
use egui::{ComboBox, Label, RichText, TextEdit, Ui};

const GET_A_CLIENT: &str = "https://console.cloud.google.com/apis/credentials";
const WIDE: f32 = 300.0;

/// Something asked of Google in the background.
enum Asked<T> {
    Not,
    Waiting(Receiver<Result<T, String>>),
    Got(Result<T, String>),
}

impl<T: Send + 'static> Asked<T> {
    fn start(job: impl FnOnce() -> Result<T, String> + Send + 'static) -> Asked<T> {
        Asked::Waiting(crawlcraft_engine::in_background(job))
    }

    fn receive(&mut self, ctx: &egui::Context) {
        let Asked::Waiting(answer) = self else { return };
        match answer.try_recv() {
            Ok(got) => *self = Asked::Got(got),
            Err(TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(200)),
            Err(TryRecvError::Disconnected) => *self = Asked::Not,
        }
    }

    /// What came; while waiting a spinner, and the reason when it failed.
    fn show(&self, ui: &mut Ui) -> Option<&T> {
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

/// What the page keeps while the dialog is open.
pub struct State {
    part: usize,
    browser: Option<Browser>,
    /// Why the last sign-in failed.
    failed: Option<String>,
    owners: Asked<Vec<Owner>>,
    /// The websites of the property they were asked for.
    streams: (String, Asked<Vec<Stream>>),
    connecting: Connecting,
    /// The property's allowance at the last answer.
    left: Arc<Mutex<Option<Quota>>>,
    /// The days of a custom range as they are typed.
    days: Option<[String; 2]>,
}

impl Default for State {
    fn default() -> Self {
        State::new(None)
    }
}

impl State {
    pub fn new(left: Option<Quota>) -> State {
        State {
            part: 0,
            browser: None,
            failed: None,
            owners: Asked::Not,
            streams: (String::new(), Asked::Not),
            connecting: Connecting::default(),
            left: Arc::new(Mutex::new(left)),
            days: None,
        }
    }
}

fn muted(text: String) -> RichText {
    RichText::new(text).color(Theme::c().text_muted)
}

fn explain(ui: &mut Ui, text: &str) {
    ui.add(Label::new(muted(tr(text))).wrap());
    ui.add_space(6.0);
}

pub fn page(ui: &mut Ui, c: &mut CrawlConfig, st: &mut State) {
    let names = ["Account", "Date Range", "Metrics", "Dimensions", "Filters", "General"];
    parts(ui, "analytics_parts", &names.map(tr), &mut st.part);
    match st.part {
        0 => account(ui, c, st),
        1 => section(ui, "Date Range", None, |ui| range(ui, &mut c.analytics, &mut st.days)),
        2 => section(ui, "Metrics", None, |ui| metrics(ui, &mut c.analytics)),
        3 => section(ui, "Dimensions", None, |ui| dimensions(ui, &mut c.analytics)),
        4 => section(ui, "Filters", None, |ui| filters(ui, &mut c.analytics)),
        _ => section(ui, "General", None, |ui| general(ui, &mut c.analytics)),
    }
}

fn account(ui: &mut Ui, c: &mut CrawlConfig, st: &mut State) {
    section(ui, "Account", None, |ui| {
        explain(
            ui,
            "Sign in with a Google account that can read the site's Google Analytics 4 property. CrawlCraft only reads; the sign-in is kept until it quits.",
        );
        if !has_client() {
            client(ui, &mut c.apis.google);
        }
        if analytics::signed_in(c) { signed_in(ui, c, st) } else { signed_out(ui, c, st) }
    });
    if analytics::signed_in(c) {
        ui.add_space(8.0);
        section(ui, "API Usage", None, |ui| usage(ui, *st.left.lock().unwrap_or_else(PoisonError::into_inner)));
    }
}

/// The app registered with Google that people sign in to, for a version that comes without one.
fn client(ui: &mut Ui, g: &mut GoogleAccess) {
    for (label, text, hidden) in [("Client ID", &mut g.client_id, false), ("Client Secret", &mut g.client_secret.0, true)] {
        field(ui, &tr(label), &tr("Kept until CrawlCraft quits; it is never saved."), |ui| {
            let edit = ui.add(TextEdit::singleline(text).password(hidden).desired_width(WIDE));
            edit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tr(label)));
        });
    }
    ui.horizontal_wrapped(|ui| {
        if ui.link(tr("Create one for a desktop app in Google Cloud")).clicked() {
            open_in_browser(ui.ctx(), &[GET_A_CLIENT]);
        }
        ui.label(muted(tr_args("Or set them in the environment variables {0} and {1}.", &[CLIENT_ID_VARIABLE, CLIENT_SECRET_VARIABLE])));
    });
    divider(ui);
}

fn signed_out(ui: &mut Ui, c: &mut CrawlConfig, st: &mut State) {
    if let Some(b) = &mut st.browser {
        b.answer.receive(ui.ctx());
        if let Asked::Got(got) = &b.answer {
            match got {
                Ok(lasting) => {
                    c.apis.google.analytics.0.clone_from(lasting);
                    (st.owners, st.failed) = (Asked::Not, None);
                }
                Err(why) => st.failed = Some(why.clone()),
            }
            st.browser = None;
            ui.ctx().request_repaint();
        }
    }
    let mut cancel = false;
    ui.horizontal(|ui| match &st.browser {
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
                start(ui, c, st);
            }
            ui.label(muted(tr("Not Signed In")));
        }
    });
    if cancel {
        st.browser = None;
    }
    if let Some(why) = st.failed.as_ref().filter(|_| st.browser.is_none()) {
        ui.add(Label::new(RichText::new(problem(why)).color(Theme::c().danger)).wrap());
    }
}

fn start(ui: &Ui, c: &CrawlConfig, st: &mut State) {
    st.failed = None;
    match analytics::sign_in(c) {
        Err(why) => st.failed = Some(why),
        Ok(s) => {
            let (page, cancel, config) = (s.url.clone(), Arc::new(AtomicBool::new(false)), c.clone());
            open_in_browser(ui.ctx(), &[&page]);
            let (stop, thanks) = (Arc::clone(&cancel), tr("CrawlCraft is signed in. You can close this page."));
            st.browser = Some(Browser { answer: Asked::start(move || s.wait(&config, &thanks, &stop)), page, cancel });
        }
    }
}

fn signed_in(ui: &mut Ui, c: &mut CrawlConfig, st: &mut State) {
    let mut out = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr("Signed In")).color(Theme::MARK_GREEN));
        // One given by the environment isn't the window's to drop.
        out = !c.apis.google.analytics.0.is_empty() && ui.button(tr("Sign Out")).clicked();
    });
    if out {
        c.apis.google.analytics.0.clear();
        c.analytics.enabled = false;
        *st = State { part: st.part, ..State::default() };
        return;
    }
    if matches!(st.owners, Asked::Not) {
        let config = c.clone();
        st.owners = Asked::start(move || analytics::owners(&config));
    }
    st.owners.receive(ui.ctx());
    divider(ui);
    let before = c.analytics.property.id.clone();
    if let Some(owners) = st.owners.show(ui) {
        properties(ui, owners, &mut c.analytics.property);
    } else if matches!(st.owners, Asked::Got(_)) && ui.button(tr("Try Again")).clicked() {
        st.owners = Asked::Not;
    }
    let p = &c.analytics.property;
    if p.id != before {
        // The other property isn't tried yet, nor is its allowance known.
        c.analytics.enabled = false;
        *st.left.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
    if !p.id.is_empty() {
        if st.streams.0 != p.id {
            let (config, id) = (c.clone(), p.id.clone());
            st.streams = (p.id.clone(), Asked::start(move || analytics::streams(&config, &id)));
        }
        st.streams.1.receive(ui.ctx());
        if let Some(all) = st.streams.1.show(ui) {
            streams(ui, all, &mut c.analytics.property);
        }
    }
    let (missing, config, left) = (analytics::not_ready(c), c.clone(), Arc::clone(&st.left));
    st.connecting.show(ui, &mut c.analytics.enabled, missing, false, move || {
        let quota = analytics::check(&config)?;
        *left.lock().unwrap_or_else(PoisonError::into_inner) = quota;
        Ok(())
    });
}

/// A choice of names that come from Google; returns the place of a new one.
fn pick<'a>(ui: &mut Ui, label: &str, shown: String, names: impl Iterator<Item = (&'a str, bool)>) -> Option<usize> {
    let mut picked = None;
    field(ui, &tr(label), "", |ui| {
        let list = ComboBox::from_id_salt(("analytics", label)).width(WIDE).truncate().selected_text(shown).show_ui(ui, |ui| {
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

fn properties(ui: &mut Ui, owners: &[Owner], p: &mut Property) {
    let own = owners.iter().position(|o| o.properties.iter().any(|(id, _)| *id == p.id));
    let title = own.and_then(|i| owners.get(i)).map_or_else(|| tr("Select an Account"), |o| o.title.clone());
    let choose = |id: &String, title: &String| Property { id: id.clone(), title: title.clone(), ..Property::default() };
    if let Some(o) = pick(ui, "Account", title, owners.iter().enumerate().map(|(i, o)| (o.title.as_str(), own == Some(i)))).and_then(|i| owners.get(i)) {
        *p = o.properties.first().map(|(id, title)| choose(id, title)).unwrap_or_default();
        return;
    }
    let Some(o) = own.and_then(|i| owners.get(i)) else { return };
    let picked = pick(ui, "Analytics Property", p.title.clone(), o.properties.iter().map(|(id, title)| (title.as_str(), *id == p.id)));
    if let Some((id, title)) = picked.and_then(|i| o.properties.get(i)).filter(|(id, _)| *id != p.id) {
        *p = choose(id, title);
    }
}

fn streams(ui: &mut Ui, all: &[Stream], p: &mut Property) {
    let every = tr("All Data Streams");
    let shown = if p.stream.is_empty() { every.clone() } else { p.stream_title.clone() };
    let names: Vec<String> = all.iter().map(|s| format!("{} ({})", s.title, s.address)).collect();
    let items = std::iter::once((every.as_str(), p.stream.is_empty())).chain(names.iter().zip(all).map(|(n, s)| (n.as_str(), s.id == p.stream)));
    match pick(ui, "Data Stream", shown, items) {
        Some(0) => (p.stream, p.stream_title) = Default::default(),
        Some(i) => {
            if let (Some(s), Some(name)) = (all.get(i - 1), names.get(i - 1)) {
                (p.stream, p.stream_title) = (s.id.clone(), name.clone());
            }
        }
        None => {}
    }
}

fn usage(ui: &mut Ui, left: Option<Quota>) {
    explain(ui, "Google gives each property a number of tokens for a day and for an hour. Each request uses some.");
    for (label, n) in [("Daily Remaining", left.map(|q| q.day)), ("Hourly Remaining", left.map(|q| q.hour))] {
        field(ui, &tr(label), "", |ui| {
            ui.label(n.map_or_else(|| tr("Unknown"), |n| crate::i18n::decimal(f64::from(n), 0)));
        });
    }
}

fn range(ui: &mut Ui, c: &mut AnalyticsConfig, typed: &mut Option<[String; 2]>) {
    let today = chrono::Local::now().date_naive();
    let before = c.days(today);
    field(ui, &tr("Date Range"), "", |ui| combo(ui, "analytics_range", &mut c.range, &Range::ALL, Range::label, 200.0));
    if c.range != Range::Custom {
        *typed = None;
        if let Ok((first, last)) = c.days(today) {
            ui.label(muted(format!("{first} – {last}")));
        }
        return;
    }
    // A range just made custom starts with the days it had.
    if let (None, None, Ok((first, last))) = (c.first_day, c.last_day, before) {
        (c.first_day, c.last_day) = (Some(first), Some(last));
    }
    let days = typed.get_or_insert_with(|| [c.first_day, c.last_day].map(|d| d.map(|d| d.to_string()).unwrap_or_default()));
    for ((label, text), day) in ["Start Date", "End Date"].into_iter().zip(days).zip([&mut c.first_day, &mut c.last_day]) {
        field(ui, &tr(label), &tr("Year-month-day, such as 2026-01-31."), |ui| {
            let edit = ui.add(TextEdit::singleline(text).desired_width(120.0));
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

fn metrics(ui: &mut Ui, c: &mut AnalyticsConfig) {
    explain(ui, "Each metric is a column of the Analytics tab. Sessions can't be switched off: the pages are sorted by them.");
    let tree = MetricTree {
        id: "analytics_metrics",
        all: &Metric::all().collect::<Vec<_>>(),
        groups: &Group::ALL.map(Group::label),
        group: |m| m.info().group.label(),
        label: Metric::label,
        fixed: Metric::always,
        chosen: &mut c.metrics,
    };
    tree.show(ui);
}

fn dimensions(ui: &mut Ui, c: &mut AnalyticsConfig) {
    explain(ui, "Which page address each chosen metric is counted by: the page a visit began on, or every page it saw.");
    for m in c.chosen() {
        field(ui, &tr(m.label()), "", |ui| {
            let mut by = c.dimension(m);
            combo(ui, ("analytics_dimension", m), &mut by, m.dimensions(), Dimension::label, 240.0);
            if by == Dimension::default() {
                c.dimensions.remove(&m);
            } else {
                c.dimensions.insert(m, by);
            }
        });
    }
}

fn filters(ui: &mut Ui, c: &mut AnalyticsConfig) {
    explain(ui, "Counts only the visits of one audience or one channel, such as organic search.");
    let before = c.filter;
    field(ui, &tr("Dimension Type"), "", |ui| combo(ui, "analytics_filter", &mut c.filter, &FilterBy::ALL, FilterBy::label, 260.0));
    let values = c.filter.values();
    if c.filter != before {
        c.filter_value = values.first().copied().unwrap_or_default().to_string();
    }
    if !values.is_empty() {
        field(ui, &tr("Dimension Value"), "", |ui| {
            let mut value = values.iter().copied().find(|v| *v == c.filter_value).unwrap_or_default();
            combo(ui, "analytics_filter_value", &mut value, values, |v| v, 260.0);
            c.filter_value = value.to_string();
        });
    }
}

fn general(ui: &mut Ui, c: &mut AnalyticsConfig) {
    switch(
        ui,
        &mut c.any_slash,
        &tr("Match Trailing and Non-Trailing Slash URLs"),
        &tr("An address counts as the same page with and without a slash at its end."),
    );
    switch(ui, &mut c.any_case, &tr("Match Uppercase & Lowercase URLs"), &tr("Capital letters in an address make no difference."));
    switch(
        ui,
        &mut c.crawl_new,
        &tr("Crawl New URLs Discovered in Google Analytics"),
        &tr("Pages with visits that no link leads to are crawled too, so that orphan pages show."),
    );
    switch(ui, &mut c.limited, &tr("Limit Max Results"), &tr("Pages with the most sessions come first."));
    if c.limited {
        number(ui, &tr("Max Results"), &mut c.most_rows, 1..=MOST_ROWS);
    }
}
