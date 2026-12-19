//! PageSpeed in the window: its settings page (Configuration › API Access › PageSpeed) and the lines
//! of the PageSpeed Details tab.

use crate::api_account::{Connecting, key, parts};
use crate::config_pages::section;
use crate::details::TextRows;
use crate::i18n::tr;
use crate::pages_dialog::{divider, field, number};
use crate::theme::Theme;
use crawlcraft_core::pagespeed::{METRICS, Metric, PageSpeedConfig, Row, Strategy};
use crawlcraft_core::{CrawlConfig, PageRecord};
use crawlcraft_engine::pagespeed::{KEY_VARIABLE, check, not_ready};
use egui::Ui;

const GET_A_KEY: &str = "https://developers.google.com/speed/docs/insights/v5/get-started";

/// What the page keeps while the dialog is open.
#[derive(Default)]
pub struct State {
    /// The part in view: account, metrics or advanced.
    part: usize,
    connecting: Connecting,
}

pub fn page(ui: &mut Ui, c: &mut CrawlConfig, st: &mut State) {
    parts(ui, "pagespeed_parts", &[tr("Account"), tr("Metrics"), tr("Advanced")], &mut st.part);
    match st.part {
        0 => section(ui, "Account", None, |ui| {
            let text = tr("Google tests each internal HTML page as it's crawled, so their addresses are sent to Google. A test takes up to a minute.");
            ui.add(egui::Label::new(egui::RichText::new(text).color(Theme::c().text_muted)).wrap());
            ui.add_space(6.0);
            key(ui, &mut c.apis.pagespeed_key.0, "Google", GET_A_KEY, KEY_VARIABLE);
            let (missing, config) = (not_ready(c), c.clone());
            st.connecting.show(ui, &mut c.pagespeed.enabled, missing, false, move || check(&config));
        }),
        1 => metrics(ui, &mut c.pagespeed),
        _ => section(ui, "Advanced", None, |ui| {
            number(ui, &tr("Max Requests a Minute"), &mut c.pagespeed.per_minute, 1..=240);
        }),
    }
}

/// The device, and the measurements to show as a tree of their groups.
fn metrics(ui: &mut Ui, c: &mut PageSpeedConfig) {
    section(ui, "Metrics", None, |ui| {
        field(ui, &tr("Device"), &tr("Mobile tests with a slower phone and network, as Google ranks pages."), |ui| {
            crate::custom_window::combo(ui, "cfg_pagespeed_device", &mut c.strategy, &Strategy::ALL, Strategy::label, 160.0);
        });
        divider(ui);
        let all: Vec<Metric> = Metric::all().collect();
        let mut groups: Vec<&str> = METRICS.iter().map(|m| m.group).collect();
        groups.dedup();
        branch(ui, c, "All Metric Groups", &all, true, |ui, c| {
            for group in groups {
                let own: Vec<Metric> = all.iter().copied().filter(|m| m.info().group == group).collect();
                branch(ui, c, group, &own, false, |ui, c| {
                    for m in &own {
                        let mut on = c.shows(*m);
                        if ui.checkbox(&mut on, tr(m.info().label)).changed() {
                            set(c, *m, on);
                        }
                    }
                });
            }
        });
    });
}

/// A branch of the tree: its box ticks all of `own`, and shows a dash while only some are.
fn branch(ui: &mut Ui, c: &mut PageSpeedConfig, label: &str, own: &[Metric], open: bool, inside: impl FnOnce(&mut Ui, &mut PageSpeedConfig)) {
    let id = ui.make_persistent_id(("pagespeed_metrics", label));
    let shown = own.iter().filter(|m| c.shows(**m)).count();
    let header = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, open).show_header(ui, |ui| {
        let mut on = shown == own.len();
        let text = format!("{} ({shown}/{})", tr(label), own.len());
        if ui.add(egui::Checkbox::new(&mut on, text).indeterminate(shown > 0 && shown < own.len())).changed() {
            own.iter().for_each(|m| set(c, *m, on));
        }
    });
    header.body(|ui| inside(ui, c));
}

/// Shows or hides a measurement, keeping the list in the table's order.
fn set(c: &mut PageSpeedConfig, m: Metric, on: bool) {
    c.metrics.retain(|x| *x != m);
    if on {
        c.metrics.push(m);
        c.metrics.sort();
    }
}

/// The columns of the PageSpeed Details tab.
pub const DETAILS: [&str; 7] = {
    let [item, size, bytes, ms, time, more] = Row::HEADERS;
    ["Audit", item, size, bytes, ms, time, more]
};

/// What each failed audit found on a page, under the audit's name.
pub fn details(r: &PageRecord) -> TextRows {
    let Some(p) = r.pagespeed.as_deref() else { return Vec::new() };
    if let Some(why) = &p.failure {
        let mut line = vec![String::new(); DETAILS.len()];
        line[0] = tr("PageSpeed Status");
        line[1] = crate::i18n::message(&why.text());
        return vec![line];
    }
    let mut out = Vec::new();
    for a in &p.failed {
        let none = [Row::default()];
        for row in p.rows.get(a).map_or(&none[..], Vec::as_slice) {
            let mut cells = row.cells();
            cells[5] = tr(&cells[5]);
            out.push(std::iter::once(tr(a.label())).chain(cells).collect());
        }
    }
    out
}
