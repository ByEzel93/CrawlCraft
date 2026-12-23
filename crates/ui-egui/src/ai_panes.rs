//! Configuration › API Access › AI: the providers, the prompts to run on crawled pages and a place
//! to try them.

use std::collections::BTreeMap;
use std::sync::mpsc::{Receiver, TryRecvError};

use crawlcraft_core::CrawlConfig;
use crawlcraft_core::ai::{Answer, Connection, Content, Extra, Kind, MAX_PROMPTS, Prompt, Provider, Query, Target};
use crawlcraft_core::presets::{Preset, free_name};
use crawlcraft_core::segments::Segment;
use crawlcraft_core::snippets::SnippetKind;
use crawlcraft_engine::ai::{Trial, connected, models, not_ready, try_prompt};
use crawlcraft_engine::plan_tools::tool;
use egui::{RichText, TextEdit, Ui};

use crate::Shell;
use crate::api_account::Connecting;
use crate::config_pages::{section, section_about};
use crate::custom_window::combo;
use crate::i18n::{problem, tr, tr_args};
use crate::library::Shelf;
use crate::page_icons::Icon;
use crate::pages_dialog::{NamedList, Note, add_button, choice, detail, empty, fact, field, note, number, switch};
use crate::row_list::{self, RowList};
use crate::theme::Theme;
use crate::widgets::{Glyph, icon_button, row_icon};

type Names = Result<Vec<String>, String>;

/// Where the person's own prompt presets are kept, in the settings folder.
const PRESETS: &str = "ai_presets.json";

/// What the page keeps while the dialog is open.
#[derive(Default)]
pub struct State {
    provider: Option<Provider>,
    /// The part in view: account, prompts or advanced.
    part: usize,
    /// The prompt whose settings are under the list, by its position among the provider's.
    open: Option<usize>,
    connecting: BTreeMap<Provider, Connecting>,
    chatgpt: crate::chatgpt_account::State,
    tools: crate::tool_account::State,
    url: String,
    /// The prompt being tried, by its position, and how that went.
    trying: Option<(usize, Receiver<Result<Trial, String>>)>,
    tried: Option<(usize, Result<Trial, String>)>,
    /// The picture that prompt made.
    picture: Option<egui::TextureHandle>,
    /// Why what it made couldn't be opened.
    not_opened: Option<String>,
    listing: Option<(Provider, Receiver<Names>)>,
    models: BTreeMap<Provider, Names>,
    /// The library of presets.
    library: Shelf<Prompt>,
}

impl State {
    /// Opens the page at a provider.
    pub fn show(&mut self, p: Provider) {
        self.provider = Some(p);
        // Prompts go by their positions, which are of the other provider's list.
        (self.open, self.trying, self.tried) = (None, None, None);
    }

    /// Asks a provider for its models.
    fn list(&mut self, c: &CrawlConfig, p: Provider) {
        let config = c.clone();
        self.listing = Some((p, crawlcraft_engine::in_background(move || models(&config, p))));
    }

    /// Takes in what has arrived from the threads.
    fn receive(&mut self, ctx: &egui::Context) {
        if let Some((p, from)) = &self.listing {
            match from.try_recv() {
                Ok(list) => {
                    self.models.insert(*p, list);
                    self.listing = None;
                }
                Err(TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(200)),
                Err(TryRecvError::Disconnected) => self.listing = None,
            }
        }
        if let Some((i, from)) = &self.trying {
            match from.try_recv() {
                Ok(t) => {
                    self.picture = match &t {
                        Ok(Trial { answer: Answer::File(f), .. }) => crate::widgets::decode(f, ctx.input(|i| i.max_texture_side))
                            .map(|image| ctx.load_texture("ai_picture", image, egui::TextureOptions::LINEAR)),
                        _ => None,
                    };
                    self.tried = Some((*i, t));
                    self.trying = None;
                }
                Err(TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(200)),
                Err(TryRecvError::Disconnected) => self.trying = None,
            }
        }
    }
}

/// A setting that is typed.
fn typed(ui: &mut Ui, name: &str, help: &str, value: &mut String, hint: &str) {
    let help = if help.is_empty() { String::new() } else { tr(help) };
    field(ui, &tr(name), &help, |ui| _ = row_list::text(ui, value, name, hint));
}

fn muted(ui: &mut Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).color(Theme::c().text_muted)).wrap());
}

pub fn page(shell: &mut Shell, ui: &mut Ui) {
    let (st, c) = (&mut shell.config_ui.ai, &mut shell.config_draft);
    st.receive(ui.ctx());
    // Opens at a provider that is in use.
    let p = *st.provider.get_or_insert_with(|| c.ai.prompts.first().map_or(Provider::OpenAi, |p| p.provider));
    let prompts = match c.ai.prompts_of(p).count() {
        0 => tr("Prompts"),
        n => format!("{} ({n})", tr("Prompts")),
    };
    let (mut picked, mut part) = (p, st.part);
    crate::api_account::parts_with(ui, "ai_parts", &[tr("Account"), prompts, tr("Advanced")], &mut part, PROVIDER, |ui| {
        combo(ui, "ai_provider", &mut picked, &Provider::ALL, Provider::label, PROVIDER);
    });
    st.part = part;
    if picked != p {
        st.show(picked);
    }
    match st.part {
        0 => account(ui, st, c, p),
        1 => prompts_part(ui, st, c, p),
        _ => advanced(ui, c, p),
    }
}

/// Whether a provider answers for a key or with the person's subscription.
fn way_in(ui: &mut Ui, c: &mut CrawlConfig, p: Provider) {
    section(ui, "Connect With", None, |ui| {
        let plan = c.ai.on_plan(p);
        let a = c.ai.of_mut(p);
        let by_key = choice(ui, !plan, &tr("API Key"), &tr("Runs every type of prompt, also in scheduled crawls. You pay for what you use.")).clicked();
        let (name, help) = match tool(p) {
            None => (
                tr("ChatGPT Plan"),
                tr(
                    "Sign in with a ChatGPT account that has a paid plan; no key is needed. Runs prompts of the type Text, not in scheduled crawls or the command line.",
                ),
            ),
            Some(t) => {
                let help = "For subscribers: runs the {0} that is installed on this computer and signed in to your account; no key is needed. Runs prompts of the type Text, also in scheduled crawls.";
                (t.name.to_string(), tr_args(help, &[t.name]))
            }
        };
        let by_plan = choice(ui, plan, &name, &help).clicked();
        if (by_key && plan) || (by_plan && !plan) {
            // The other way hasn't been tried yet.
            (a.use_plan, a.enabled) = (by_plan, false);
        }
    });
}

fn account(ui: &mut Ui, st: &mut State, c: &mut CrawlConfig, p: Provider) {
    if p != Provider::Ollama {
        way_in(ui, c, p);
    }
    let about = match p {
        _ if c.ai.on_plan(p) => tr_args(
            "Runs your prompts on the internal pages, PDFs and images they are for as they're crawled. The content they name is sent to {0} and counts towards your plan's limits.",
            &[p.label()],
        ),
        Provider::Ollama => tr("Runs your prompts on the internal pages, PDFs and images they are for as they're crawled, on your own computer."),
        _ => tr_args(
            "Runs your prompts on the internal pages, PDFs and images they are for as they're crawled. The content they name is sent to {0}, which may charge for it.",
            &[p.label()],
        ),
    };
    section_about(ui, "", &about, |ui| {
        if let Some(t) = tool(p).filter(|_| c.ai.on_plan(p)) {
            if !crate::tool_account::show(ui, &mut st.tools, c, p, t) {
                return;
            }
        } else if c.ai.on_plan(p) {
            crate::chatgpt_account::show(ui, &mut st.chatgpt, c);
            // Signing in connects; until then there is nothing to switch on.
            if c.apis.chatgpt.account.is_none() {
                return;
            }
        } else if let Some(variable) = p.key_variable() {
            crate::api_account::key(ui, &mut c.apis.ai_keys.entry(p).or_default().0, p.label(), p.sign_up(), variable);
        } else if ui.link(tr("Get Ollama")).clicked() {
            crate::widgets::open_in_browser(ui.ctx(), &[p.sign_up()]);
        }
        // Asking for the models needs a key that works, and costs nothing. A server of one's own
        // may answer prompts without having a list of models.
        let (missing, config) = (not_ready(c, p), c.clone());
        let check = move || models(&config, p).map(|_| ());
        st.connecting.entry(p).or_default().show(ui, &mut c.ai.of_mut(p).enabled, missing, true, check);
    });
}

/// The choice of provider at the end of the strip.
const PROVIDER: f32 = 150.0;

fn prompts_part(ui: &mut Ui, st: &mut State, c: &mut CrawlConfig, p: Provider) {
    let mut own: Vec<Prompt> = c.ai.prompts_of(p).cloned().collect();
    if !own.is_empty() && !connected(c, p) {
        note(ui, Note::Warning, &tr("Not connected: these prompts don't run during a crawl."), |_| {});
    }
    let names = |list: &[Prompt]| list.iter().map(|x| x.name.clone()).collect::<Vec<_>>();
    let before = names(&own);
    list(ui, st, c, p, &mut own);
    if names(&own) != before {
        // What a try found was about a prompt at another position.
        (st.trying, st.tried) = (None, None);
    }
    if let Some(i) = st.open
        && let Some(x) = own.get_mut(i)
    {
        ui.push_id(("ai_prompt", i), |ui| editor(ui, st, c, x, i));
    }
    c.ai.set_prompts_of(p, own);
    library(ui.ctx(), st, c, p);
}

/// Which of the provider's own prompts can't be used as it is, when the first such prompt is one of them.
fn unusable(c: &CrawlConfig, p: Provider) -> Option<usize> {
    let (at, _) = crawlcraft_core::ai::problem(c)?;
    c.ai.prompts.get(at).filter(|x| x.provider == p)?;
    c.ai.prompts.iter().take(at).filter(|x| x.provider == p).count().into()
}

/// The provider's prompts by name, each with what it is, and the buttons that add, order and remove them.
fn list(ui: &mut Ui, st: &mut State, c: &CrawlConfig, p: Provider, own: &mut Vec<Prompt>) {
    let others = c.ai.prompts.len() - own.len();
    let bad = unusable(c, p);
    // One set of names for the prompts of every provider.
    let taken = c.ai.prompts.iter().filter(|x| x.provider != p).map(|x| x.name.clone()).collect();
    let max = MAX_PROMPTS.saturating_sub(others);
    section(ui, "", None, |ui| {
        if own.is_empty() {
            empty(ui, Icon::Lines, &tr("No prompts yet. Each one becomes a column of the AI tab."));
        }
        let State { open, library, .. } = st;
        let picked = open.unwrap_or_default();
        let prompts = NamedList { max, bad, name: |x: &mut Prompt| &mut x.name, indent: 10.0, delete_all: false, taken };
        prompts.show(
            ui,
            own,
            open,
            |painter, r, x| detail(painter, r, &format!("{} · {} · {}", tr(x.kind.label()), c.ai.model_of(x), tr(x.content.label()))),
            |ui, own| {
                let new = add_button(ui, own.len() < max, own.is_empty());
                library.button(ui, PRESETS, &tr("Add a prompt the program comes with, or one you saved"));
                if let Some(x) = own.get(picked)
                    && row_icon(ui, true, Glyph::Save, &tr("Save this prompt as a preset")).clicked()
                {
                    library.save(&x.name, x.clone());
                }
                new.then(|| Prompt::new(tr("Prompt"), p))
            },
        );
        library.outcome(ui);
    });
}

/// The settings of the picked prompt: what it is, what it sends, and a place to try it.
fn editor(ui: &mut Ui, st: &mut State, c: &CrawlConfig, x: &mut Prompt, i: usize) {
    let snippets = c.snippets.iter().filter(|s| s.kind == SnippetKind::Extraction).count();
    let known = Target::all(c.extractors.len(), snippets);
    let p = x.provider;
    section(ui, "General", None, |ui| {
        typed(ui, "Name", "", &mut x.name, "Enter name");
        let mut kind = x.kind;
        field(ui, &tr("Type"), &tr(kind_help(kind)), |ui| {
            ui.add_enabled_ui(p.kinds().len() > 1, |ui| combo(ui, "kind", &mut kind, p.kinds(), Kind::label, Theme::FIELD));
        });
        x.set(p, kind);
        if c.ai.on_plan(p) {
            let model = c.ai.model_of(x);
            fact(ui, &tr("Model"), if model.is_empty() { tr("Chosen under Account") } else { model.to_string() });
        } else {
            field(ui, &tr("Model"), "", |ui| {
                models_list(ui, st, c, x);
                row_list::text(ui, &mut x.model, "Model", "");
            });
        }
        let mut content = x.content;
        field(ui, &tr("Runs On"), &tr("The type of URLs to run the prompt on."), |ui| {
            combo(ui, "content", &mut content, &Content::ALL, Content::label, Theme::FIELD);
        });
        x.run_on(content);
        segment(ui, x, &c.segments);
    });
    section(ui, if x.kind.instructed() { "Prompt" } else { "Content" }, None, |ui| what_to_send(ui, x, &known));
    // A tool has no place for them.
    if tool(p).is_none() || !c.ai.on_plan(p) {
        let about = "Added to the request under the names the provider's API gives them.";
        section_about(ui, "Extra Parameters", about, |ui| extras(ui, &mut x.extra));
    }
    if x.kind == Kind::Embeddings {
        search_terms(ui, &mut x.query);
    }
    section(ui, "Test", None, |ui| trial(ui, st, c, x, i));
}

/// The library window: the presets the provider comes with and the person's own.
fn library(ctx: &egui::Context, st: &mut State, c: &mut CrawlConfig, p: Provider) {
    let system: Vec<Preset<Prompt>> = crawlcraft_core::ai::system_presets(p)
        .into_iter()
        .map(|(name, comments, mut item)| {
            item.name = tr(name);
            Preset { name: name.into(), comments: comments.into(), item }
        })
        .collect();
    let full = (c.ai.prompts.len() >= MAX_PROMPTS).then(|| tr_args("At most {0} prompts", &[&MAX_PROMPTS.to_string()]));
    let runs_on = |x: &Prompt| tr(x.content.label());
    let fits = |x: &Prompt| x.provider == p;
    let kind = crate::library::Kind { file: PRESETS, hint: "New prompt", system: &system, fits: &fits, column: ("Runs On", &runs_on), full };
    if let Some(Preset { item: mut x, .. }) = st.library.show(ctx, &kind) {
        x.name = free_name(&x.name, c.ai.prompts.iter().map(|y| y.name.as_str()));
        x.set(p, x.kind);
        x.provider = p;
        c.ai.prompts.push(x);
        st.open = c.ai.prompts_of(p).count().checked_sub(1);
    }
}

/// A button that lists the provider's models under it.
fn models_list(ui: &mut Ui, st: &mut State, c: &CrawlConfig, x: &mut Prompt) {
    let list = icon_button(ui, Glyph::List, &tr("List the Models"));
    if list.clicked() && !st.models.get(&x.provider).is_some_and(Result::is_ok) && st.listing.is_none() {
        st.list(c, x.provider);
    }
    crate::widgets::dropdown(&list, |ui| match st.models.get(&x.provider).filter(|_| st.listing.is_none()) {
        Some(Ok(names)) => {
            egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                for name in names {
                    if crate::widgets::dropdown_item(ui, *name == x.model, name, None).clicked() {
                        x.model.clone_from(name);
                    }
                }
            });
        }
        Some(Err(why)) => {
            ui.label(RichText::new(problem(why)).color(Theme::c().danger));
        }
        None => {
            ui.spinner();
        }
    });
}

/// The parts of the page to send, as a list to tick.
fn targets(ui: &mut Ui, x: &mut Prompt, known: &[Target]) {
    let chosen: Vec<String> = x.targets.iter().map(|t| tr(&t.label())).collect();
    let shown = if chosen.is_empty() { tr("None") } else { chosen.join(", ") };
    let button = crate::widgets::menu_button(ui, &shown, Theme::FIELD).on_hover_text(shown);
    let known: Vec<Target> = known.iter().copied().filter(|t| x.can_send(*t)).collect();
    let items: Vec<(String, bool)> = known.iter().map(|t| (tr(&t.label()), x.targets.contains(t))).collect();
    if let Some(t) = crate::widgets::check_menu(&button, &items).and_then(|i| known.get(i)) {
        if x.targets.contains(t) {
            x.targets.retain(|o| o != t);
        } else {
            x.targets.push(*t);
        }
    }
}

fn kind_help(k: Kind) -> &'static str {
    match k {
        Kind::Text => "An answer in words.",
        Kind::Embeddings => "Numbers that place the content's meaning, to find pages that are alike.",
        Kind::Moderation => "Whether the content is harmful, and how.",
        Kind::Image => "A picture made as the prompt says.",
        Kind::Speech => "The content read aloud, by the usual voice unless an extra parameter names one: voice (OpenAI) or voiceName (Gemini).",
    }
}

/// The instructions and the parts of the page that go with them.
fn what_to_send(ui: &mut Ui, x: &mut Prompt, known: &[Target]) {
    if x.kind.instructed() {
        let edit = ui
            .add(TextEdit::multiline(&mut x.text).desired_rows(4).desired_width(f32::INFINITY).lock_focus(false).hint_text(tr("What to do with the content")));
        edit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tr("Prompt")));
        ui.add_space(4.0);
        switch(ui, &mut x.advanced, &tr("Place the Content in the Prompt"), &tr("Write its names in braces where they belong, such as {page_title}."));
        if x.advanced {
            field(ui, &tr("Content"), "", |ui| insert(ui, x, known));
            return;
        }
    } else if x.kind == Kind::Embeddings {
        typed(ui, "Prefix", "Written in front of the content, for models that expect it. Optional.", &mut x.text, "");
    }
    field(ui, &tr("Content"), &tr("What is sent of each URL."), |ui| targets(ui, x, known));
}

/// A button that lists the parts of a page and writes the name of one at the prompt's end.
fn insert(ui: &mut Ui, x: &mut Prompt, known: &[Target]) {
    let insert = ui.button(tr("Insert..."));
    let known: Vec<Target> = known.iter().copied().filter(|t| x.can_send(*t)).collect();
    crate::widgets::dropdown(&insert, |ui| {
        egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
            for t in known {
                if crate::widgets::dropdown_item(ui, false, &tr(&t.label()), None).clicked() {
                    x.text.push_str(&format!("{{{}}}", t.id()));
                }
            }
        });
    });
}

fn segment(ui: &mut Ui, x: &mut Prompt, segments: &[Segment]) {
    if segments.is_empty() && x.segment.is_empty() {
        return;
    }
    field(ui, &tr("Segment"), &tr("Run it only on pages in one segment."), |ui| {
        let shown = if x.segment.is_empty() { tr("All Pages") } else { x.segment.clone() };
        egui::ComboBox::from_id_salt("segment").selected_text(shown).width(Theme::FIELD).show_ui(ui, |ui| {
            if crate::widgets::dropdown_item(ui, x.segment.is_empty(), &tr("All Pages"), None).clicked() {
                x.segment.clear();
            }
            for s in segments.iter().map(|s| s.name.trim()) {
                if crate::widgets::dropdown_item(ui, s == x.segment, s, None).clicked() {
                    x.segment = s.to_string();
                }
            }
        });
    });
}

/// How the terms of a Semantic Search are sent, where that differs from the content.
fn search_terms(ui: &mut Ui, q: &mut Query) {
    let about = "For models that embed a search term in another way than the content. Left empty, terms are sent like the content.";
    section_about(ui, "Search Query", about, |ui| {
        typed(ui, "Query Prefix", "Written in front of a Semantic Search term. Optional.", &mut q.prefix, "");
        muted(ui, &tr("These parameters take the place of those above with the same name."));
        extras(ui, &mut q.extra);
    });
}

/// Fields added to the request as they are.
fn extras(ui: &mut Ui, list: &mut Vec<Extra>) {
    let rows = RowList { columns: &[("Name", 1.0), ("Value", 1.0), ("Type", 0.6)], empty: "No parameters", ordered: false, copied: false };
    let cell = |ui: &mut Ui, column: usize, e: &mut Extra| match column {
        0 => _ = row_list::text(ui, &mut e.name, "Name", "Name"),
        1 => _ = row_list::text(ui, &mut e.value, "Value", "Value"),
        _ => {
            let room = ui.available_width();
            combo(ui, "type", &mut e.text, &[false, true], |text| if text { "Text" } else { "Number" }, room);
        }
    };
    ui.push_id("extra", |ui| rows.show(ui, list, cell, |_| None, |list| Some((list.len(), Extra::default())), |_, _| {}));
}

/// Runs the prompt on one page, before any crawl.
fn trial(ui: &mut Ui, st: &mut State, c: &CrawlConfig, x: &Prompt, i: usize) {
    ui.horizontal(|ui| {
        let edit = ui.add(TextEdit::singleline(&mut st.url).desired_width(Theme::URL_FIELD).hint_text(tr("Enter a URL to try it on")));
        edit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tr("Enter a URL to try it on")));
        let entered = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let ready = st.trying.is_none() && !st.url.trim().is_empty();
        if (ui.add_enabled(ready, egui::Button::new(tr("Test"))).clicked() || entered) && ready {
            let (config, prompt, url) = (c.clone(), x.clone(), st.url.clone());
            (st.tried, st.not_opened) = (None, None);
            st.trying = Some((i, crawlcraft_engine::in_background(move || try_prompt(&config, &prompt, &url))));
        }
        if st.trying.as_ref().is_some_and(|(at, _)| *at == i) {
            ui.spinner();
        }
    });
    let Some((_, result)) = st.tried.as_ref().filter(|(at, _)| *at == i) else { return };
    let failed = |ui: &mut Ui, why: &str| {
        ui.add(egui::Label::new(RichText::new(problem(why)).color(Theme::c().danger)).wrap());
    };
    match result {
        Err(why) => failed(ui, why),
        Ok(t) => {
            match &t.answer {
                Answer::Failed(why) => failed(ui, why),
                Answer::Embedding(v) => {
                    ui.label(tr_args("An embedding of {0} numbers", &[&v.len().to_string()]));
                }
                Answer::File(file) => {
                    if let Some(p) = &st.picture {
                        ui.add(egui::Image::new(p).max_size(egui::vec2(ui.available_width(), 300.0)));
                    }
                    ui.horizontal(|ui| {
                        ui.label(t.answer.text());
                        if crawlcraft_core::ai::ending(file) != "bin" && ui.button(tr("Open")).clicked() {
                            st.not_opened = crate::url_menu::open_made(file).err();
                        }
                    });
                    if let Some(why) = &st.not_opened {
                        failed(ui, why);
                    }
                }
                Answer::Text(answer) => {
                    ui.add(egui::Label::new(answer).wrap());
                }
            }
            egui::CollapsingHeader::new(tr("What was sent")).id_salt("sent").show(ui, |ui| {
                if t.with_image {
                    muted(ui, &tr("The image, and:"));
                }
                egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| muted(ui, &t.sent));
            });
        }
    }
}

fn advanced(ui: &mut Ui, c: &mut CrawlConfig, p: Provider) {
    let plan = c.ai.on_plan(p);
    let a = c.ai.of_mut(p);
    section_about(ui, "System Prompt", "Goes with every prompt that is answered in words", |ui| {
        let edit = ui.add(TextEdit::multiline(&mut a.system_prompt).desired_rows(3).desired_width(f32::INFINITY).lock_focus(false));
        edit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tr("System Prompt")));
    });
    section(ui, "Content", None, |ui| {
        switch(ui, &mut a.limit_content, &tr("Limit Page Content"), &tr("Send only a part of the page text and the HTML, for models that can't take it all."));
        ui.add_enabled_ui(a.limit_content, |ui| {
            number(ui, &tr("Characters to Skip"), &mut a.content_start, 0..=10_000_000);
            number(ui, &tr("Most Characters to Send"), &mut a.content_max, 1..=10_000_000);
        });
        switch(ui, &mut a.allow_missing, &tr("Send Prompts With Content Missing"), &tr("Otherwise a page that lacks what a prompt names is left out."));
        if a.allow_missing {
            typed(ui, "Write Instead", "", &mut a.missing_text, "");
        }
    });
    section(ui, "Requests", None, |ui| pace(ui, a, p, plan));
    if plan {
        // OpenAI's own server alone gets the account's pass, and a tool knows where to go.
        return;
    }
    section_about(ui, "Server", "Another address that answers as the provider does. The API key is sent there.", |ui| server(ui, a, p));
    if p == Provider::OpenAi {
        let about = "Sent instead of the API key. Those with a key or password aren't saved with a profile or a crawl.";
        section_about(ui, "HTTP Headers", about, |ui| crate::config_more::header_rows(ui, &mut a.headers));
    }
}

fn pace(ui: &mut Ui, a: &mut Connection, p: Provider, plan: bool) {
    number(ui, &tr("Request Timeout (secs)"), &mut a.timeout_secs, 1..=3600);
    if plan && tool(p).is_some() {
        return;
    }
    number(ui, &tr("Max Requests a Minute"), &mut a.per_minute, 1..=10_000);
    if matches!(p, Provider::OpenAi | Provider::Anthropic) && !plan {
        switch(ui, &mut a.auto_pace, &tr("Adjust the Pace on Its Own"), &tr("Goes as fast as the provider's answers say your account may."));
    }
    if p == Provider::Anthropic {
        number(ui, &tr("Longest Answer (Tokens)"), &mut a.max_tokens, 1..=128_000);
    }
}

fn server(ui: &mut Ui, a: &mut Connection, p: Provider) {
    typed(ui, "Address", "", &mut a.server, p.server());
    let paths: &mut [(&str, &mut String, &str)] = match p {
        Provider::OpenAi => &mut [
            ("Text Path", &mut a.paths.text, "/v1/chat/completions"),
            ("Embeddings Path", &mut a.paths.embeddings, "/v1/embeddings"),
            ("Moderation Path", &mut a.paths.moderation, "/v1/moderations"),
            ("Image Path", &mut a.paths.image, "/v1/images/generations"),
            ("Speech Path", &mut a.paths.speech, "/v1/audio/speech"),
            ("Models Path", &mut a.paths.models, "/v1/models"),
        ],
        Provider::Ollama => &mut [("Text Path", &mut a.paths.text, "/api/generate"), ("Embeddings Path", &mut a.paths.embeddings, "/api/embeddings")],
        _ => return,
    };
    for (label, path, own) in paths.iter_mut() {
        typed(ui, label, "", path, own);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_prompt_is_marked_only_on_the_page_of_its_provider() {
        let mut c = CrawlConfig::default();
        let prompt = |name: &str, p: Provider| Prompt { text: "Sum up {page_text}".into(), model: "m".into(), ..Prompt::new(name.into(), p) };
        c.ai.prompts = vec![prompt("a", Provider::OpenAi), prompt("b", Provider::Gemini), prompt("", Provider::Gemini)];
        assert_eq!((unusable(&c, Provider::OpenAi), unusable(&c, Provider::Gemini)), (None, Some(1)), "{:?}", crawlcraft_core::ai::problem(&c));
        c.ai.prompts.pop();
        assert_eq!((unusable(&c, Provider::OpenAi), unusable(&c, Provider::Gemini)), (None, None));
    }
}
