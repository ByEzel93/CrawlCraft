//! PageSpeed's settings page (Configuration › API Access › PageSpeed).

use crate::api_account::{Connecting, key, parts};
use crate::config_pages::section;
use crate::i18n::tr;
use crate::metric_tree::MetricTree;
use crate::pages_dialog::{divider, field, number};
use crate::theme::Theme;
use crawlcraft_core::CrawlConfig;
use crawlcraft_core::pagespeed::{METRICS, Metric, PageSpeedConfig, Strategy};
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
        let mut groups: Vec<&str> = METRICS.iter().map(|m| m.group).collect();
        groups.dedup();
        let tree = MetricTree {
            id: "pagespeed_metrics",
            all: &Metric::all().collect::<Vec<_>>(),
            groups: &groups,
            group: |m| m.info().group,
            label: |m| m.info().label,
            fixed: |_| false,
            chosen: &mut c.metrics,
        };
        tree.show(ui);
    });
}
