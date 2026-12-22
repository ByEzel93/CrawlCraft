//! A subscription that answers prompts through its provider's own tool: whether the tool is here and signed in, and the
//! model it answers with.

use std::collections::BTreeMap;

use crawlcraft_core::CrawlConfig;
use crawlcraft_core::ai::Provider;
use crawlcraft_engine::plan_tools::{self, Tool};
use egui::Ui;

use crate::google_account::{Asked, muted, pick};
use crate::i18n::{tr, tr_args};
use crate::pages_dialog::{entry, help_under, under};
use crate::widgets::open_in_browser;

/// What each tool said of itself while the dialog is open.
#[derive(Default)]
pub struct State(BTreeMap<Provider, Asked<Vec<String>>>);

/// The tool and its model; whether there is something to connect to.
pub fn show(ui: &mut Ui, st: &mut State, c: &mut CrawlConfig, p: Provider, tool: &Tool) -> bool {
    let asked = st.0.entry(p).or_default();
    let found = plan_tools::installed(c, p);
    let mut again = false;
    entry(ui, tool.name, "", |ui| {
        if found.is_none() {
            ui.label(muted(tr("Not Installed")));
            if ui.link(tr_args("Get {0}", &[tool.name])).clicked() {
                open_in_browser(ui.ctx(), &[tool.page]);
            }
            return;
        }
        match asked {
            Asked::Got(Ok(_)) => _ = ui.label(tr("Signed In")),
            Asked::Got(Err(_)) => {
                ui.label(muted(tr("Not Signed In")));
                again = ui.button(tr("Check Again")).clicked();
            }
            Asked::Not | Asked::Waiting(_) => {}
        }
    });
    if found.is_none() {
        *asked = Asked::Not;
        help_under(ui, &tr_args("Install it and sign in to it with your own account. {0} never sees that sign-in.", &["CrawlCraft"]));
        return false;
    }
    if again || matches!(asked, Asked::Not) {
        let config = c.clone();
        *asked = Asked::start(move || plan_tools::models(&config, p));
    }
    asked.receive(ui.ctx());
    if !matches!(asked, Asked::Got(Ok(_))) {
        under(ui, |ui| _ = ui.vertical(|ui| asked.show(ui).is_some()));
        return false;
    }
    let Some(models) = asked.show(ui) else { return false };
    let now = c.ai.plan_model(p).to_string();
    let own = tr("The Tool's Own Choice");
    // Claude Code has a name for each size; the others' own choice stays open.
    let names: Vec<&str> = (p != Provider::Anthropic).then_some("").into_iter().chain(models.iter().map(String::as_str)).collect();
    let shown = |m: &str| if m.is_empty() { own.clone() } else { m.to_string() };
    let labels: Vec<String> = names.iter().map(|m| shown(m)).collect();
    if let Some(m) = pick(ui, "Model", shown(&now), labels.iter().zip(&names).map(|(l, m)| (l.as_str(), *m == now))).and_then(|i| names.get(i)) {
        c.ai.of_mut(p).plan_model = (*m).to_string();
    }
    let about = "Answers all of {0}'s prompts. Every page counts towards your subscription's limits, so try a prompt on a few pages first.";
    help_under(ui, &tr_args(about, &[p.label()]));
    true
}
