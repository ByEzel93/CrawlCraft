//! Majestic's settings page (Configuration › API Access › Majestic).

use std::sync::{Arc, Mutex, PoisonError};

use crate::api_account::{Connecting, key, parts};
use crate::config_pages::section;
use crate::google_account::{explain, muted};
use crate::i18n::{tr, tr_args};
use crate::metric_tree::MetricTree;
use crate::pages_dialog::{divider, field};
use crawlcraft_core::CrawlConfig;
use crawlcraft_core::majestic::{Group, Level, MajesticConfig, Source};
use crawlcraft_engine::majestic::{KEY_VARIABLE, Units, check, not_ready};
use egui::Ui;

const GET_A_KEY: &str = "https://majestic.com/account/api";

/// What the page keeps while the dialog is open.
#[derive(Default)]
pub struct State {
    /// The part in view: account or metrics.
    part: usize,
    connecting: Connecting,
    /// What the subscription has left, once connected.
    units: Arc<Mutex<Option<Units>>>,
}

pub fn page(ui: &mut Ui, c: &mut CrawlConfig, st: &mut State) {
    parts(ui, "majestic_parts", &[tr("Account"), tr("Metrics")], &mut st.part);
    let units = *st.units.lock().unwrap_or_else(PoisonError::into_inner);
    if st.part == 1 {
        return metrics(ui, &mut c.majestic, units);
    }
    section(ui, "Account", None, |ui| {
        explain(
            ui,
            "Majestic is asked about the links to each internal HTML page and PDF as it's crawled. Its metrics show in the Link Metrics tab. It takes a Majestic subscription with API access.",
        );
        key(ui, &mut c.apis.majestic_key.0, "Majestic", GET_A_KEY, KEY_VARIABLE);
        let (missing, config, keep) = (not_ready(c), c.clone(), st.units.clone());
        st.connecting.show(ui, &mut c.majestic.enabled, missing, false, move || {
            let left = check(&config)?;
            *keep.lock().unwrap_or_else(PoisonError::into_inner) = Some(left);
            Ok(())
        });
        if let Some(u) = units.filter(|_| c.majestic.enabled) {
            divider(ui);
            for (label, n) in [("Index Item Units", u.index_items), ("Analysis Units", u.analyses), ("Retrieval Units", u.retrievals)] {
                field(ui, &tr(label), "", |ui| {
                    ui.label(n.to_string());
                });
            }
        }
    });
}

/// Where the counts come from, and the metrics to show as a tree of their levels.
fn metrics(ui: &mut Ui, c: &mut MajesticConfig, units: Option<Units>) {
    section(ui, "Metrics", None, |ui| {
        field(ui, &tr("Data Source"), &tr("Fresh counts the links Majestic found lately; Historic also those of the last five years."), |ui| {
            crate::custom_window::combo(ui, "cfg_majestic_source", &mut c.source, &Source::ALL, Source::label, 160.0);
        });
        divider(ui);
        let groups = Level::ALL.map(Level::label);
        let tree = MetricTree {
            id: "majestic_metrics",
            all: &Group::all().collect::<Vec<_>>(),
            groups: &groups,
            group: |g| g.level.label(),
            label: |g| g.metric.label(),
            fixed: |_| false,
            chosen: &mut c.metrics,
        };
        tree.show(ui);
        divider(ui);
        let [index, analyses] = c.cost();
        let line = |text: &str, (best, worst): (usize, usize)| tr_args(text, &[&best.to_string(), &worst.to_string()]);
        ui.label(muted(line("Index item units a URL: {0} at best, {1} at worst", index)));
        ui.label(muted(line("Anchor and topic requests a URL: {0} at best, {1} at worst", analyses)));
        if let Some(u) = units.filter(|_| index.1 > 0) {
            let urls = |per: usize| if per == 0 { tr("no limit") } else { (u.index_items / per as i64).max(0).to_string() };
            ui.label(muted(tr_args("The units left are enough for about {0} URLs at best, {1} at worst", &[&urls(index.0), &urls(index.1)])));
        }
        ui.label(muted(tr("At best every URL shares its subdomain and domain, which are asked about once; at worst none does.")));
    });
}
