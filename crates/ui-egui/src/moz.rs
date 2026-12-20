//! Moz's settings page (Configuration › API Access › Moz).

use std::sync::{Arc, Mutex, PoisonError};

use crate::api_account::{Connecting, parts, secret};
use crate::config_pages::section;
use crate::google_account::{explain, muted};
use crate::i18n::{tr, tr_args};
use crate::metric_tree::MetricTree;
use crate::pages_dialog::{divider, field};
use crawlcraft_core::CrawlConfig;
use crawlcraft_core::moz::{Account, Level, Metric, MozConfig};
use crawlcraft_engine::moz::{KEY_VARIABLE, Units, check, not_ready};
use egui::Ui;

const GET_A_KEY: &str = "https://moz.com/products/api/keys";

/// What the page keeps while the dialog is open.
#[derive(Default)]
pub struct State {
    /// The part in view: account or metrics.
    part: usize,
    connecting: Connecting,
    /// The rows used and allowed, once connected.
    units: Arc<Mutex<Option<Units>>>,
}

pub fn page(ui: &mut Ui, c: &mut CrawlConfig, st: &mut State) {
    parts(ui, "moz_parts", &[tr("Account"), tr("Metrics")], &mut st.part);
    if st.part == 1 {
        return metrics(ui, &mut c.moz);
    }
    let units = st.units.lock().unwrap_or_else(PoisonError::into_inner).clone();
    section(ui, "Account", None, |ui| {
        explain(ui, "Moz is asked about the links to each internal HTML page and PDF as it's crawled. Its metrics show in the Link Metrics tab.");
        explain(
            ui,
            "Moz's free API takes a Moz account and allows one request every ten seconds. The paid API is a subscription of its own: choose Paid only with one.",
        );
        secret(ui, "Access Token", &mut c.apis.moz_token.0, "Moz", GET_A_KEY, KEY_VARIABLE);
        field(ui, &tr("Account Type"), "", |ui| {
            crate::custom_window::combo(ui, "cfg_moz_account", &mut c.moz.account, &Account::ALL, Account::label, 160.0);
        });
        let (missing, config, keep) = (not_ready(c), c.clone(), st.units.clone());
        st.connecting.show(ui, &mut c.moz.enabled, missing, false, move || {
            let found = check(&config)?;
            *keep.lock().unwrap_or_else(PoisonError::into_inner) = Some(found);
            Ok(())
        });
        if let Some(u) = units.filter(|_| c.moz.enabled) {
            divider(ui);
            for (label, n) in [("Rows Used", u.used), ("Rows Limit", u.limit)] {
                field(ui, &tr(label), "", |ui| {
                    ui.label(n.to_string());
                });
            }
        }
    });
}

/// The metrics to show as a tree of their levels, and what a page costs.
fn metrics(ui: &mut Ui, c: &mut MozConfig) {
    section(ui, "Metrics", None, |ui| {
        let groups = Level::ALL.map(Level::label);
        let tree = MetricTree {
            id: "moz_metrics",
            all: &Metric::ALL,
            groups: &groups,
            group: |m| m.level().label(),
            label: Metric::label,
            fixed: Metric::fixed,
            chosen: &mut c.metrics,
        };
        tree.show(ui);
        divider(ui);
        let (best, worst) = c.cost();
        ui.label(muted(tr_args("Requests a URL: {0} at best, {1} at worst", &[&best.to_string(), &worst.to_string()])));
        ui.label(muted(tr(
            "At best every URL shares its subdomain and root domain, which are asked about once; at worst none does. Moz's API dashboard shows the quota left.",
        )));
    });
}
