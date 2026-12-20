//! Google Analytics' settings page (Configuration › API Access › Google Analytics 4).

use std::sync::{Arc, Mutex, PoisonError};

use crate::api_account::{Connecting, parts};
use crate::config_pages::section;
use crate::custom_window::combo;
use crate::google_account::{Asked, Login, SignIn, TypedDays, explain, matching, period, pick};
use crate::i18n::tr;
use crate::metric_tree::MetricTree;
use crate::pages_dialog::{divider, field};
use crawlcraft_core::CrawlConfig;
use crawlcraft_core::analytics::{AnalyticsConfig, Dimension, FilterBy, Group, Metric, Property, Quota};
use crawlcraft_core::config::GoogleService;
use crawlcraft_engine::analytics::{self, Owner, Stream};
use egui::Ui;

/// What the page keeps while the dialog is open.
pub struct State {
    part: usize,
    sign_in: SignIn,
    owners: Asked<Vec<Owner>>,
    /// The websites of the property they were asked for.
    streams: (String, Asked<Vec<Stream>>),
    connecting: Connecting,
    /// The property's allowance at the last answer.
    left: Arc<Mutex<Option<Quota>>>,
    days: TypedDays,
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
            sign_in: SignIn::to(GoogleService::Analytics),
            owners: Asked::Not,
            streams: (String::new(), Asked::Not),
            connecting: Connecting::default(),
            left: Arc::new(Mutex::new(left)),
            days: None,
        }
    }
}

pub fn page(ui: &mut Ui, c: &mut CrawlConfig, st: &mut State) {
    let names = ["Account", "Date Range", "Metrics", "Dimensions", "Filters", "General"];
    parts(ui, "analytics_parts", &names.map(tr), &mut st.part);
    match st.part {
        0 => account(ui, c, st),
        1 => section(ui, "Date Range", None, |ui| period(ui, &mut c.analytics.period, &mut st.days)),
        2 => section(ui, "Metrics", None, |ui| metrics(ui, &mut c.analytics)),
        3 => section(ui, "Dimensions", None, |ui| dimensions(ui, &mut c.analytics)),
        4 => section(ui, "Filters", None, |ui| filters(ui, &mut c.analytics)),
        _ => section(ui, "General", None, |ui| matching(ui, &mut c.analytics.matching, &CRAWL_NEW, "Pages with the most sessions come first.")),
    }
}

const CRAWL_NEW: [&str; 2] =
    ["Crawl New URLs Discovered in Google Analytics", "Pages with visits that no link leads to are crawled too, so that orphan pages show."];

fn account(ui: &mut Ui, c: &mut CrawlConfig, st: &mut State) {
    let mut signed_in = false;
    section(ui, "Account", None, |ui| {
        explain(
            ui,
            "Sign in with a Google account that can read the site's Google Analytics 4 property. CrawlCraft only reads; the sign-in is kept until it quits.",
        );
        match st.sign_in.show(ui, c) {
            Login::Out => {}
            Login::JustLeft => {
                c.analytics.enabled = false;
                *st = State { part: st.part, ..State::default() };
            }
            Login::In => {
                signed_in = true;
                property(ui, c, st);
            }
        }
    });
    if signed_in {
        ui.add_space(8.0);
        section(ui, "API Usage", None, |ui| usage(ui, *st.left.lock().unwrap_or_else(PoisonError::into_inner)));
    }
}

/// Which property the numbers come from, and the connection to it.
fn property(ui: &mut Ui, c: &mut CrawlConfig, st: &mut State) {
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
