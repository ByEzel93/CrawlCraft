//! Configuration › API Access › AI: the providers, the prompts to run on crawled pages and a place
//! to try them.

use std::collections::BTreeMap;
use std::sync::mpsc::{Receiver, TryRecvError};

use crawlcraft_core::CrawlConfig;
use crawlcraft_core::ai::{Answer, Connection, Content, Extra, Kind, MAX_PROMPTS, Prompt, Provider, Query, Target};
use crawlcraft_core::presets::{Preset, free_name};
use crawlcraft_core::snippets::SnippetKind;
use crawlcraft_engine::ai::{Trial, connected, models, not_ready, try_prompt};
use egui::{RichText, TextEdit, Ui};

use crate::Shell;
use crate::api_account::Connecting;
use crate::config_pages::section;
use crate::custom_window::combo;
use crate::i18n::{problem, tr, tr_args};
use crate::library::{Done, Library};
use crate::pages_dialog::{Note, divider, field, note, number, switch};
use crate::theme::Theme;
use crate::widgets::Glyph;

type Names = Result<Vec<String>, String>;

/// Where the person's own prompt presets are kept, in the settings folder.
const PRESETS: &str = "ai_presets.json";

/// What the page keeps while the dialog is open.
#[derive(Default)]
pub struct State {
    provider: Option<Provider>,
    /// The part in view: account, prompts or advanced.
    part: usize,
    /// The prompt whose settings are open under the list, by its position.
    open: Option<usize>,
    connecting: BTreeMap<Provider, Connecting>,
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
    /// The library window, while it is open.
    library: Option<Library<Prompt>>,
    /// The prompt being saved as a preset: its position, the preset's name and comments.
    saving: Option<(usize, String, String)>,
    /// How saving the last preset went.
    saved: Option<(String, bool)>,
}

impl State {
    /// Opens the page at a provider.
    pub fn show(&mut self, p: Provider) {
        self.provider = Some(p);
        self.open = None;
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

fn text(ui: &mut Ui, value: &mut String, width: f32, name: &str, hint: &str) -> egui::Response {
    let edit = ui.add(TextEdit::singleline(value).desired_width(width).hint_text(hint));
    edit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tr(name)));
    edit
}

fn muted(ui: &mut Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).color(Theme::c().text_muted)).wrap());
}

pub fn page(shell: &mut Shell, ui: &mut Ui) {
    let (st, c) = (&mut shell.config_ui.ai, &mut shell.config_draft);
    st.receive(ui.ctx());
    // Opens at a provider that is in use.
    let p = *st.provider.get_or_insert_with(|| c.ai.prompts.first().map_or(Provider::OpenAi, |p| p.provider));
    ui.horizontal(|ui| {
        for x in Provider::ALL {
            if crate::widgets::toggle_button(ui, x.label(), x == p).clicked() {
                st.show(x);
            }
        }
    });
    ui.add_space(8.0);
    let prompts = match c.ai.prompts_of(p).count() {
        0 => tr("Prompts"),
        n => format!("{} ({n})", tr("Prompts")),
    };
    crate::api_account::parts(ui, "ai_parts", &[tr("Account"), prompts, tr("Advanced")], &mut st.part);
    match st.part {
        0 => account(ui, st, c, p),
        1 => prompts_part(ui, st, c, p),
        _ => advanced(ui, c, p),
    }
}

fn account(ui: &mut Ui, st: &mut State, c: &mut CrawlConfig, p: Provider) {
    section(ui, "Account", None, |ui| {
        muted(
            ui,
            &match p {
                Provider::Ollama => tr("Runs your prompts on the internal pages, PDFs and images they are for as they're crawled, on your own computer."),
                _ => tr_args(
                    "Runs your prompts on the internal pages, PDFs and images they are for as they're crawled. The content they name is sent to {0}, which may charge for it.",
                    &[p.label()],
                ),
            },
        );
        ui.add_space(6.0);
        if let Some(variable) = p.key_variable() {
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

/// The columns of the list of prompts: name, type, model, type of URLs, prompt, content.
const HEADS: [&str; 6] = ["Name", "Type", "Model", "Runs On", "Prompt", "Content"];
const NAME: f32 = 86.0;
const TYPE: f32 = 84.0;
const MODEL: f32 = 92.0;
const RUNS_ON: f32 = 72.0;
const TEXT_MIN: f32 = 96.0;
const CONTENT: f32 = 84.0;
const BUTTON: f32 = 24.0;

fn prompts_part(ui: &mut Ui, st: &mut State, c: &mut CrawlConfig, p: Provider) {
    if !connected(c, p) && c.ai.prompts_of(p).next().is_some() {
        note(ui, Note::Warning, &tr("Not connected: these prompts don't run during a crawl."), |_| {});
    }
    let snippets = c.snippets.iter().filter(|s| s.kind == SnippetKind::Extraction).count();
    let known = Target::all(c.extractors.len(), snippets);
    let mut remove = None;
    section(ui, "Prompts", None, |ui| {
        if c.ai.prompts_of(p).next().is_none() {
            muted(ui, &tr("No prompts yet. Each one becomes a column of the AI tab."));
        } else {
            remove = list(ui, st, c, p, &known);
        }
        ui.add_space(4.0);
        let room = c.ai.prompts.len() < MAX_PROMPTS;
        ui.horizontal(|ui| {
            if ui.add_enabled(room, egui::Button::new(tr("+ Add Prompt"))).clicked() {
                let name = (1..).map(|n| format!("{} {n}", tr("Prompt"))).find(|n| !c.ai.prompts.iter().any(|x| x.name == *n)).unwrap_or_default();
                c.ai.prompts.push(Prompt::new(name, p));
                st.open = Some(c.ai.prompts.len() - 1);
            }
            if ui.button(tr("Add from Library")).on_hover_text(tr("Add a prompt the program comes with, or one you saved")).clicked() {
                st.library = Some(Library::open(PRESETS));
            }
        });
        if let Some((text, bad)) = &st.saved {
            let kind = if *bad { Note::Error } else { Note::Info };
            note(ui, kind, text, |_| {});
        }
    });
    library(ui.ctx(), st, c, p);
    save_preset(ui.ctx(), st, c);
    if let Some(i) = remove {
        c.ai.prompts.remove(i);
        (st.open, st.trying, st.tried) = (None, None, None);
    }
    let Some(i) = st.open.filter(|i| c.ai.prompts.get(*i).is_some_and(|x| x.provider == p)) else { return };
    let segments: Vec<String> = c.segments.iter().map(|s| s.name.trim().to_string()).collect();
    let Some(mut x) = c.ai.prompts.get(i).cloned() else { return };
    section(ui, &x.name.clone(), None, |ui| {
        ui.push_id(("ai_prompt", i), |ui| {
            what_to_send(ui, &mut x, &known);
            segment(ui, &mut x, &segments);
            parameters(ui, &mut x.extra);
            if x.kind == Kind::Embeddings {
                search_terms(ui, &mut x.query);
            }
            divider(ui);
            trial(ui, st, c, &x, i);
        });
    });
    if let Some(slot) = c.ai.prompts.get_mut(i) {
        *slot = x;
    }
}

/// One line a prompt, as a table; returns the prompt to remove.
fn list(ui: &mut Ui, st: &mut State, c: &mut CrawlConfig, p: Provider, known: &[Target]) -> Option<usize> {
    let mut remove = None;
    let gap = 6.0;
    let fixed = NAME + TYPE + MODEL + RUNS_ON + CONTENT + 4.0 * BUTTON + 9.0 * gap;
    let width = (ui.available_width() - fixed).max(TEXT_MIN);
    ui.spacing_mut().item_spacing.x = gap;
    ui.horizontal(|ui| {
        for (head, w) in HEADS.into_iter().zip([NAME, TYPE, MODEL + gap + BUTTON, RUNS_ON, width, CONTENT]) {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(w, 18.0), egui::Sense::hover());
            ui.painter().text(rect.left_center(), egui::Align2::LEFT_CENTER, tr(head), Theme::bold(Theme::FONT_SMALL), Theme::c().text_muted);
        }
    });
    for i in 0..c.ai.prompts.len() {
        let Some(current) = c.ai.prompts.get(i) else { continue };
        if current.provider != p {
            continue;
        }
        let mut x = current.clone();
        ui.push_id(("ai_row", i), |ui| {
            ui.horizontal(|ui| {
                text(ui, &mut x.name, NAME, "Name", &tr("Enter name"));
                let mut kind = x.kind;
                let types = ui.allocate_ui(egui::vec2(TYPE, BUTTON), |ui| {
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                    ui.add_enabled_ui(p.kinds().len() > 1, |ui| combo(ui, "kind", &mut kind, p.kinds(), Kind::label, TYPE));
                });
                types.response.on_hover_text(tr(kind_help(kind)));
                x.set(p, kind);
                text(ui, &mut x.model, MODEL, "Model", "");
                models_list(ui, st, c, &mut x);
                let mut content = x.content;
                let types = ui.allocate_ui(egui::vec2(RUNS_ON, BUTTON), |ui| combo(ui, "content", &mut content, &Content::ALL, Content::label, RUNS_ON));
                types.response.on_hover_text(tr("The type of URLs to run the prompt on."));
                x.run_on(content);
                let hint = if x.kind == Kind::Embeddings { "Prefix (optional)" } else { "What to do with the content" };
                ui.add_enabled_ui(x.kind.instructed() || x.kind == Kind::Embeddings, |ui| text(ui, &mut x.text, width, hint, &tr(hint)));
                ui.add_enabled_ui(!x.advanced, |ui| targets(ui, &mut x, known, CONTENT));
                let open = st.open == Some(i);
                if glyph_button(ui, Glyph::Gear, open, &tr("Edit and Test")).clicked() {
                    st.open = if open { None } else { Some(i) };
                }
                if glyph_button(ui, Glyph::Save, false, &tr("Save this prompt as a preset")).clicked() {
                    (st.saving, st.saved) = (Some((i, x.name.clone(), String::new())), None);
                }
                if glyph_button(ui, Glyph::Cross, false, &tr("Remove")).clicked() {
                    remove = Some(i);
                }
            });
        });
        if let Some(slot) = c.ai.prompts.get_mut(i) {
            *slot = x;
        }
    }
    remove
}

/// The library window: the presets the provider comes with and the person's own.
fn library(ctx: &egui::Context, st: &mut State, c: &mut CrawlConfig, p: Provider) {
    let Some(lib) = st.library.as_mut() else { return };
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
    let kind = crate::library::Kind { title: &tr("Add from Library"), system: &system, fits: &fits, column: ("Runs On", &runs_on), full };
    match lib.show(ctx, &kind) {
        Some(Done::Insert(mut x)) => {
            x.name = free_name(&x.name, c.ai.prompts.iter().map(|y| y.name.as_str()));
            x.set(p, x.kind);
            x.provider = p;
            c.ai.prompts.push(x);
            (st.open, st.library) = (Some(c.ai.prompts.len() - 1), None);
        }
        Some(Done::Close) => st.library = None,
        None => {}
    }
}

/// Asks for the name and comments of a prompt being saved as a preset.
fn save_preset(ctx: &egui::Context, st: &mut State, c: &CrawlConfig) {
    let Some((i, name, comments)) = st.saving.as_mut() else { return };
    let mut done = None;
    egui::Modal::new(egui::Id::unique("ai_save_preset")).show(ctx, |ui| {
        ui.set_width(420.0);
        ui.label(RichText::new(tr("Create Preset")).strong());
        ui.add_space(6.0);
        for (label, value, hint) in [("Name", &mut *name, "New prompt"), ("Comments", &mut *comments, "Enter Comments")] {
            let label = tr(label);
            field(ui, &label, "", |ui| {
                let edit = ui.add(TextEdit::singleline(value).hint_text(tr(hint)).desired_width(280.0));
                edit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, &label));
            });
        }
        ui.add_space(8.0);
        done = crate::widgets::ok_cancel(ui, !name.trim().is_empty());
    });
    match done {
        Some(true) => {
            if let Some(item) = c.ai.prompts.get(*i).cloned() {
                let preset = Preset { name: name.trim().to_string(), comments: comments.trim().to_string(), item };
                st.saved = Some(match crate::library::add(PRESETS, preset) {
                    Ok(name) => (tr_args("Saved the preset {0}. Add from Library lists it under User.", &[&name]), false),
                    Err(e) => (tr_args("Save Preset Failed: {0}", &[&e]), true),
                });
            }
            st.saving = None;
        }
        Some(false) => st.saving = None,
        None => {}
    }
}

/// A small square button with a picture; its name is its tooltip.
fn glyph_button(ui: &mut Ui, g: Glyph, on: bool, name: &str) -> egui::Response {
    let (fill, color) = if on { (Theme::accent(), Theme::c().text_on_accent) } else { (Theme::c().control, Theme::c().icon) };
    let button = ui.add(egui::Button::new("").fill(fill).min_size(egui::vec2(BUTTON, BUTTON)));
    crate::widgets::glyph(ui.painter(), g, button.rect.center(), color);
    button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    button.on_hover_text(name)
}

/// A button that lists the provider's models under it.
fn models_list(ui: &mut Ui, st: &mut State, c: &CrawlConfig, x: &mut Prompt) {
    let list = glyph_button(ui, Glyph::List, false, &tr("List the Models"));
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
fn targets(ui: &mut Ui, x: &mut Prompt, known: &[Target], width: f32) {
    let chosen: Vec<String> = x.targets.iter().map(|t| tr(&t.label())).collect();
    let shown = if chosen.is_empty() { tr("None") } else { chosen.join(", ") };
    let button = ui.add_sized([width, BUTTON], egui::Button::new(RichText::new(&shown)).truncate()).on_hover_text(shown);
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
        ui.label(tr("Prompt"));
        let edit = ui
            .add(TextEdit::multiline(&mut x.text).desired_rows(4).desired_width(f32::INFINITY).lock_focus(false).hint_text(tr("What to do with the content")));
        edit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tr("Prompt")));
        switch(ui, &mut x.advanced, &tr("Place the Content in the Prompt"), &tr("Write its names in braces where they belong, such as {page_title}."));
        if x.advanced {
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
            return;
        }
    } else if x.kind == Kind::Embeddings {
        field(ui, &tr("Prefix"), &tr("Written in front of the content, for models that expect it. Optional."), |ui| {
            text(ui, &mut x.text, 260.0, "Prefix", "");
        });
    }
    divider(ui);
    field(ui, &tr("Content"), &tr("What is sent of each URL."), |ui| targets(ui, x, known, 200.0));
}

fn segment(ui: &mut Ui, x: &mut Prompt, segments: &[String]) {
    if segments.is_empty() && x.segment.is_empty() {
        return;
    }
    divider(ui);
    field(ui, &tr("Segment"), &tr("Run it only on pages in one segment."), |ui| {
        let shown = if x.segment.is_empty() { tr("All Pages") } else { x.segment.clone() };
        egui::ComboBox::from_id_salt("segment").selected_text(shown).width(200.0).show_ui(ui, |ui| {
            if crate::widgets::dropdown_item(ui, x.segment.is_empty(), &tr("All Pages"), None).clicked() {
                x.segment.clear();
            }
            for s in segments {
                if crate::widgets::dropdown_item(ui, *s == x.segment, s, None).clicked() {
                    x.segment.clone_from(s);
                }
            }
        });
    });
}

/// Fields added to the request as they are.
fn parameters(ui: &mut Ui, list: &mut Vec<Extra>) {
    divider(ui);
    egui::CollapsingHeader::new(tr("Extra Parameters")).id_salt("extra").default_open(!list.is_empty()).show(ui, |ui| {
        muted(ui, &tr("Added to the request under the names the provider's API gives them."));
        extras(ui, list);
    });
}

/// How the terms of a Semantic Search are sent, where that differs from the content.
fn search_terms(ui: &mut Ui, q: &mut Query) {
    divider(ui);
    let used = !q.prefix.is_empty() || !q.extra.is_empty();
    egui::CollapsingHeader::new(tr("Search Query")).id_salt("query").default_open(used).show(ui, |ui| {
        muted(ui, &tr("For models that embed a search term in another way than the content. Left empty, terms are sent like the content."));
        field(ui, &tr("Query Prefix"), &tr("Written in front of a Semantic Search term. Optional."), |ui| {
            text(ui, &mut q.prefix, 260.0, "Query Prefix", "");
        });
        muted(ui, &tr("These parameters take the place of those above with the same name."));
        extras(ui, &mut q.extra);
    });
}

/// One line a parameter, and a button for another.
fn extras(ui: &mut Ui, list: &mut Vec<Extra>) {
    let mut remove = None;
    for (i, e) in list.iter_mut().enumerate() {
        ui.push_id(i, |ui| {
            ui.horizontal(|ui| {
                text(ui, &mut e.name, 160.0, "Name", &tr("Name"));
                text(ui, &mut e.value, 160.0, "Value", &tr("Value"));
                let mut kind = u8::from(e.text);
                combo(ui, "type", &mut kind, &[0, 1], |k| if k == 1 { "Text" } else { "Number" }, 90.0);
                e.text = kind == 1;
                if ui.button(tr("Remove")).clicked() {
                    remove = Some(i);
                }
            });
        });
    }
    if let Some(i) = remove {
        list.remove(i);
    }
    if ui.button(tr("+ Add")).clicked() {
        list.push(Extra::default());
    }
}

/// Runs the prompt on one page, before any crawl.
fn trial(ui: &mut Ui, st: &mut State, c: &CrawlConfig, x: &Prompt, i: usize) {
    ui.horizontal(|ui| {
        let edit = text(ui, &mut st.url, Theme::URL_FIELD, "Enter a URL to try it on", &tr("Enter a URL to try it on"));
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
    let a = c.ai.of_mut(p);
    section(ui, "Advanced", None, |ui| {
        ui.label(tr("System Prompt"));
        let edit = ui.add(
            TextEdit::multiline(&mut a.system_prompt)
                .desired_rows(2)
                .desired_width(f32::INFINITY)
                .lock_focus(false)
                .hint_text(tr("Goes with every prompt that is answered in words")),
        );
        edit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tr("System Prompt")));
        divider(ui);
        switch(ui, &mut a.limit_content, &tr("Limit Page Content"), &tr("Send only a part of the page text and the HTML, for models that can't take it all."));
        ui.add_enabled_ui(a.limit_content, |ui| {
            number(ui, &tr("Characters to Skip"), &mut a.content_start, 0..=10_000_000);
            number(ui, &tr("Most Characters to Send"), &mut a.content_max, 1..=10_000_000);
        });
        divider(ui);
        switch(ui, &mut a.allow_missing, &tr("Send Prompts With Content Missing"), &tr("Otherwise a page that lacks what a prompt names is left out."));
        if a.allow_missing {
            field(ui, &tr("Write Instead"), "", |ui| {
                text(ui, &mut a.missing_text, 260.0, "Write Instead", "");
            });
        }
        divider(ui);
        pace(ui, a, p);
        server(ui, a, p);
    });
}

fn pace(ui: &mut Ui, a: &mut Connection, p: Provider) {
    number(ui, &tr("Request Timeout (secs)"), &mut a.timeout_secs, 1..=3600);
    divider(ui);
    number(ui, &tr("Max Requests a Minute"), &mut a.per_minute, 1..=10_000);
    if matches!(p, Provider::OpenAi | Provider::Anthropic) {
        switch(ui, &mut a.auto_pace, &tr("Adjust the Pace on Its Own"), &tr("Goes as fast as the provider's answers say your account may."));
    }
    if p == Provider::Anthropic {
        divider(ui);
        number(ui, &tr("Longest Answer (Tokens)"), &mut a.max_tokens, 1..=128_000);
    }
    divider(ui);
}

fn server(ui: &mut Ui, a: &mut Connection, p: Provider) {
    field(ui, &tr("Server"), &tr("Another address that answers as the provider does. The API key is sent there."), |ui| {
        text(ui, &mut a.server, 300.0, "Server", p.server());
    });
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
        field(ui, &tr(label), "", |ui| {
            text(ui, path, 300.0, label, own);
        });
    }
    if p == Provider::OpenAi {
        divider(ui);
        ui.label(tr("HTTP Headers"));
        muted(ui, &tr("Sent instead of the API key. Those with a key or password aren't saved with a profile or a crawl."));
        let mut remove = None;
        for (i, (name, value)) in a.headers.iter_mut().enumerate() {
            ui.push_id(("header", i), |ui| {
                ui.horizontal(|ui| {
                    text(ui, name, 200.0, "Header Name", &tr("Header Name"));
                    text(ui, value, 260.0, "Header Value", &tr("Header Value"));
                    if ui.button(tr("Remove")).clicked() {
                        remove = Some(i);
                    }
                });
            });
        }
        if let Some(i) = remove {
            a.headers.remove(i);
        }
        if ui.button(tr("+ Add")).clicked() {
            a.headers.push(Default::default());
        }
    }
}
