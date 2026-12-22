//! Ahrefs' settings page (Configuration › API Access › Ahrefs).

use std::sync::{Arc, Mutex, PoisonError};

use crate::api_account::{Connecting, key, parts};
use crate::config_pages::{section, section_about};
use crate::google_account::muted;
use crate::google_search_console::country;
use crate::i18n::{tr, tr_args};
use crate::metric_tree::MetricTree;
use crate::pages_dialog::{divider, fact, field};
use crate::theme::Theme;
use crawlcraft_core::CrawlConfig;
use crawlcraft_core::ahrefs::{AhrefsConfig, Group, Level, Volume};
use crawlcraft_engine::ahrefs::{KEY_VARIABLE, Units, check, not_ready};
use egui::Ui;

const GET_A_KEY: &str = "https://app.ahrefs.com/account/api-keys";

/// What the page keeps while the dialog is open.
#[derive(Default)]
pub struct State {
    /// The part in view: account, metrics or options.
    part: usize,
    connecting: Connecting,
    /// The subscription and its units, once connected.
    units: Arc<Mutex<Option<Units>>>,
    /// What is typed to find a country.
    typed: String,
}

pub fn page(ui: &mut Ui, c: &mut CrawlConfig, st: &mut State) {
    parts(ui, "ahrefs_parts", &[tr("Account"), tr("Metrics"), tr("Options")], &mut st.part);
    let units = st.units.lock().unwrap_or_else(PoisonError::into_inner).clone();
    match st.part {
        1 => metrics(ui, &mut c.ahrefs, units.as_ref()),
        2 => options(ui, &mut c.ahrefs, &mut st.typed),
        _ => section_about(ui, "", "Each internal HTML page and PDF is asked about as it's crawled. It takes an Ahrefs subscription with API access.", |ui| {
            key(ui, &mut c.apis.ahrefs_key.0, "Ahrefs", GET_A_KEY, KEY_VARIABLE);
            let (missing, config, keep) = (not_ready(c), c.clone(), st.units.clone());
            st.connecting.show(ui, &mut c.ahrefs.enabled, missing, false, move || {
                let found = check(&config)?;
                *keep.lock().unwrap_or_else(PoisonError::into_inner) = Some(found);
                Ok(())
            });
            if let Some(u) = units.filter(|_| c.ahrefs.enabled) {
                divider(ui);
                let rows = [
                    ("Subscription", u.subscription.clone()),
                    ("API Units Limit (Key)", u.key_limit.to_string()),
                    ("API Units Left (Key)", (u.key_limit - u.key_used).max(0).to_string()),
                    ("API Units Limit (Workspace)", u.workspace_limit.to_string()),
                    ("API Units Left (Workspace)", (u.workspace_limit - u.workspace_used).max(0).to_string()),
                ];
                for (label, value) in rows {
                    fact(ui, &tr(label), value);
                }
            }
        }),
    }
}

/// The metrics to show as a tree of their levels, and what a page costs.
fn metrics(ui: &mut Ui, c: &mut AhrefsConfig, units: Option<&Units>) {
    section(ui, "", None, |ui| {
        let groups = Level::ALL.map(Level::label);
        let tree = MetricTree {
            id: "ahrefs_metrics",
            all: &Group::all().collect::<Vec<_>>(),
            groups: &groups,
            group: |g| g.level.label(),
            label: |g| g.metric.label(),
            fixed: |_| false,
            chosen: &mut c.metrics,
        };
        tree.show(ui);
    });
    section(ui, "Cost", None, |ui| {
        let (best, worst) = c.targets();
        ui.label(muted(tr_args("Targets a URL: {0} at best, {1} at worst", &[&best.to_string(), &worst.to_string()])));
        if let Some(u) = units {
            let left = (u.key_limit - u.key_used).max(0);
            ui.label(muted(tr_args("API units left for this key: {0}", &[&left.to_string()])));
        }
        ui.label(muted(tr(
            "At best every URL shares its host, which is asked about once; at worst none does. Ahrefs counts units by the rows and fields it sends back.",
        )));
    });
}

/// The country the search numbers are of, and how volumes are counted.
fn options(ui: &mut Ui, c: &mut AhrefsConfig, typed: &mut String) {
    let about = "The search numbers (traffic, keywords and their value) can be of one country, and of the last month or the average of the last twelve.";
    section_about(ui, "", about, |ui| {
        field(ui, &tr("Country Filter"), "", |ui| country(ui, "ahrefs_country", &mut c.country, typed, |c| c.two));
        field(ui, &tr("Volume Mode"), "", |ui| {
            crate::custom_window::combo(ui, "cfg_ahrefs_volume", &mut c.volume, &Volume::ALL, Volume::label, Theme::FIELD);
        });
    });
}
