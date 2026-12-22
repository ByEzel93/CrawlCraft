//! The sign-in to a ChatGPT account whose plan answers prompts, and the model it answers with.

use crawlcraft_core::CrawlConfig;
use crawlcraft_engine::chatgpt::{self, Model, Registration, SignedIn, USAGE};
use egui::Ui;

use crate::browser_sign_in::{BrowserSignIn, Ready};
use crate::google_account::{Asked, muted, pick};
use crate::i18n::{settings_file, tr};
use crate::pages_dialog::{entry, help_under};
use crate::widgets::open_in_browser;

/// What this installation is known by at OpenAI, in the settings folder.
const FILE: &str = "chatgpt.json";

#[derive(Default)]
pub struct State {
    sign_in: BrowserSignIn<(Registration, Result<SignedIn, String>)>,
    /// What the file holds, once it was read.
    kept: Option<Registration>,
    models: Models,
    leaving: Leaving,
}

type Models = Asked<Vec<Model>>;
type Leaving = Asked<()>;

fn save(r: &Registration) -> Result<(), String> {
    let path = settings_file(FILE).ok_or("No home folder to save the settings in.")?;
    crawlcraft_engine::session::write_whole(&path, serde_json::to_string_pretty(r).map_err(|e| e.to_string())?.as_bytes())
}

/// Takes a sign-in into the settings: prompts run from now on, with the model chosen before if the plan has it.
fn accept(c: &mut CrawlConfig, got: SignedIn) -> Vec<Model> {
    let openai = &mut c.ai.openai;
    if !got.models.iter().any(|m| m.id == openai.plan_model) {
        openai.plan_model = got.models.first().map(|m| m.id.clone()).unwrap_or_default();
    }
    openai.enabled = true;
    c.apis.chatgpt.account = Some(got.account);
    got.models
}

/// The button to sign in, or the account with its model.
pub fn show(ui: &mut Ui, st: &mut State, c: &mut CrawlConfig) {
    let Some(account) = c.apis.chatgpt.account.clone() else { return sign_in(ui, st, c) };
    let mut out = false;
    entry(ui, &tr("Account"), "", |ui| {
        ui.label(&account.email);
        out = ui.button(tr("Sign Out")).clicked();
        if ui.link(tr("Manage Usage")).clicked() {
            open_in_browser(ui.ctx(), &[USAGE]);
        }
    });
    if out {
        let config = c.clone();
        c.apis.chatgpt.account = None;
        c.ai.openai.enabled = false;
        (st.models, st.leaving) = (Asked::Not, Asked::start(move || chatgpt::sign_out(&config, &account)));
        return;
    }
    if matches!(st.models, Asked::Not) {
        let config = c.clone();
        st.models = Asked::start(move || chatgpt::models(&config));
    }
    st.models.receive(ui.ctx());
    if let Some(models) = st.models.show(ui) {
        let now = &mut c.ai.openai.plan_model;
        let shown = models.iter().find(|m| m.id == *now).map_or_else(|| now.clone(), |m| m.name.clone());
        if let Some(m) = pick(ui, "Model", shown, models.iter().map(|m| (m.name.as_str(), m.id == *now))).and_then(|i| models.get(i)) {
            now.clone_from(&m.id);
        }
        help_under(ui, &tr("Answers all of OpenAI's prompts. Every page takes some of your ChatGPT plan, so try a prompt on a few pages first."));
    }
}

fn sign_in(ui: &mut Ui, st: &mut State, c: &mut CrawlConfig) {
    st.leaving.receive(ui.ctx());
    if matches!(st.leaving, Asked::Got(Ok(()))) {
        st.leaving = Asked::Not;
    }
    st.leaving.show(ui);
    let kept = st.kept.get_or_insert_with(|| settings_file(FILE).map(|p| crate::saved_file::load_json(&p).0).unwrap_or_default());
    let mut other = false;
    let known = !kept.client_id.is_empty();
    let beside = |ui: &mut Ui| {
        ui.label(muted(tr("Not Signed In")));
        other = known && ui.link(tr("Use another account")).clicked();
    };
    let config = c.clone();
    let start = || {
        // Kept before the first sign-in, so the account sees one installation however often it's tried.
        let known = kept.clone().named()?;
        save(&known)?;
        let wait = chatgpt::SignIn::new(&config, known)?;
        Ok(Ready { page: wait.url.clone(), wait: Box::new(move |stop, thanks| Ok(wait.wait(&config, thanks, stop))) })
    };
    let came = st.sign_in.show(ui, "Continue with ChatGPT", beside, start);
    if other {
        *kept = std::mem::take(kept).without_account();
        if let Err(why) = save(kept) {
            st.sign_in.fail(why);
        }
    }
    if let Some((now, got)) = came {
        let saved = save(&now);
        *kept = now;
        match got {
            Ok(got) => st.models = Asked::Got(Ok(accept(c, got))),
            Err(why) => st.sign_in.fail(why),
        }
        if let Err(why) = saved {
            st.sign_in.fail(why);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use crawlcraft_core::ai::Provider;
    use crawlcraft_core::config::ChatGptAccount;
    use crawlcraft_engine::ai::connected;

    use super::*;

    #[test]
    fn signing_in_connects_with_a_model_the_plan_has() {
        let got = |ids: &[&str]| SignedIn {
            account: ChatGptAccount { client_id: "app".into(), email: "me@a.test".into(), pass: Arc::new(Mutex::default()) },
            models: ids.iter().map(|id| Model { id: (*id).into(), name: id.to_uppercase() }).collect(),
        };
        let mut c = CrawlConfig::default();
        c.ai.openai.use_plan = true;
        assert!(!connected(&c, Provider::OpenAi));
        accept(&mut c, got(&["quick", "deep"]));
        assert_eq!((connected(&c, Provider::OpenAi), c.ai.openai.plan_model.as_str()), (true, "quick"));
        c.ai.openai.plan_model = "deep".into();
        accept(&mut c, got(&["quick", "deep"]));
        assert_eq!(c.ai.openai.plan_model, "deep", "the one chosen stays");
        accept(&mut c, got(&["new"]));
        assert_eq!(c.ai.openai.plan_model, "new");
    }
}
