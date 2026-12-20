//! The Spelling & Grammar page of the configuration dialog: what's checked and in which language,
//! the languages to download, and the words to accept.

use std::sync::mpsc::{Receiver, TryRecvError};

use egui::{RichText, TextEdit, Ui};

use crate::Shell;
use crate::config_pages::{lines, section};
use crate::crawls::size;
use crate::i18n::{message, tr, tr_args};
use crate::pages_dialog::{Note, choice, divider, field, note, row, switch};
use crate::theme::Theme;
use crawlcraft_core::spelling::{ErrorKind, SpellingConfig, primary};
use crawlcraft_engine::spelling::{self, Dictionary, Language};

/// Height of the list of languages.
const LIST_HEIGHT: f32 = 210.0;

/// The page's own state.
#[derive(Default)]
pub struct State {
    /// Read from disk when first shown, and again after a download.
    languages: Option<Vec<Language>>,
    search: String,
    downloading: Option<(String, Receiver<Result<(), String>>)>,
    error: Option<String>,
    /// The person's dictionary as it was and as edited here; saved with OK.
    dictionary: Option<(Dictionary, Dictionary)>,
    /// Why it couldn't be read, if it couldn't: then it isn't written, so the file keeps what's in it.
    unreadable: Option<String>,
}
---ENDNEW---

impl State {
    /// Saves the dictionary, if it was changed.
    pub fn save(&mut self) -> Result<(), String> {
        let unreadable = self.unreadable.take();
        match self.dictionary.take() {
            Some((was, mut now)) if was != now => {
                if let Some(e) = unreadable {
                    return Err(e);
                }
                tidy(&mut now);
                spelling::save_dictionary(&now)
            }
            _ => Ok(()),
        }
    }
}

/// Drops the blank lines, and the languages left without a word.
pub fn tidy(words: &mut Dictionary) {
    for list in words.values_mut() {
        list.retain(|w| !w.trim().is_empty());
    }
    words.retain(|_, list| !list.is_empty());
}

pub fn page(shell: &mut Shell, ui: &mut Ui) {
    let c = &mut shell.config_draft.spelling;
    let st = &mut shell.config_ui.spelling;
    follow_download(st, ui);
    let languages = st.languages.get_or_insert_with(spelling::languages).clone();
    section(ui, "", None, |ui| {
        switch(ui, &mut c.spelling, &tr("Enable Spell Check"), &tr("Finds words that aren't in the dictionary of the page's language."));
        switch(
            ui,
            &mut c.grammar,
            &tr("Enable Grammar Check"),
            &tr("Finds repeated words, wrong spacing and other simple mistakes. How much is checked depends on the language."),
        );
    });
    language(ui, c, &languages);
    if c.spelling && !languages.iter().any(|l| l.installed && l.tag == c.language) {
        note(ui, Note::Warning, &tr("The dictionary of the chosen language isn't downloaded yet."), |_| {});
    }
    downloads(ui, st, &languages);
    words(ui, c, st, &languages);
    rules(ui, c, &languages);
}

/// Takes in a download that has ended.
fn follow_download(st: &mut State, ui: &Ui) {
    let Some((_, from)) = &st.downloading else { return };
    let ended = match from.try_recv() {
        Ok(r) => r,
        Err(TryRecvError::Empty) => return ui.ctx().request_repaint_after(std::time::Duration::from_millis(200)),
        Err(TryRecvError::Disconnected) => Err("The download stopped".into()),
    };
    (st.downloading, st.languages, st.error) = (None, None, ended.err());
}

fn name_of(languages: &[Language], tag: &str) -> String {
    languages.iter().find(|l| l.tag == tag).map_or_else(|| tag.to_string(), |l| l.name.clone())
}

fn language(ui: &mut Ui, c: &mut SpellingConfig, languages: &[Language]) {
    section(ui, "Language", None, |ui| {
        if choice(ui, c.auto, &tr("Each page's own"), &tr("The language its lang attribute names. A page without one is checked in the language chosen below."))
            .clicked()
        {
            c.auto = true;
        }
        if choice(ui, !c.auto, &tr("The same for every page"), "").clicked() {
            c.auto = false;
        }
        divider(ui);
        field(ui, &tr("Language"), "", |ui| {
            egui::ComboBox::from_id_salt("cfg_spelling_language").selected_text(name_of(languages, &c.language)).width(220.0).show_ui(ui, |ui| {
                for l in languages.iter().filter(|l| l.installed) {
                    if crate::widgets::dropdown_item(ui, c.language == l.tag, &l.name, Some(&l.tag)).clicked() {
                        c.language = l.tag.clone();
                    }
                }
            });
        });
    });
}

fn downloads(ui: &mut Ui, st: &mut State, languages: &[Language]) {
    let muted = |text: String| RichText::new(text).size(Theme::FONT_SMALL).color(Theme::c().text_muted);
    section(ui, "Dictionaries", None, |ui| {
        let help =
            tr("English comes with CrawlCraft. Others are downloaded from GitHub when you choose them, each under its own licence, and stay on this computer.");
        ui.add(egui::Label::new(RichText::new(help).color(Theme::c().text_muted)).wrap());
        ui.add_space(6.0);
        let search = ui.add(TextEdit::singleline(&mut st.search).desired_width(f32::INFINITY).hint_text(format!("🔍 {}", tr("Search..."))));
        search.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tr("Search...")));
        if let Some(e) = &st.error {
            ui.add_space(4.0);
            ui.colored_label(Theme::c().danger, format!("{} {}", tr("The language couldn't be downloaded:"), message(e)));
        }
        ui.add_space(4.0);
        let wanted = st.search.trim().to_lowercase();
        let mut changed = false;
        egui::ScrollArea::vertical().id_salt("cfg_spelling_languages").max_height(LIST_HEIGHT).auto_shrink([false, true]).show(ui, |ui| {
            for l in languages.iter().filter(|l| l.name.to_lowercase().contains(&wanted) || l.tag.starts_with(&wanted)) {
                row(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(&l.name);
                        ui.label(muted(l.tag.clone()));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add_space(10.0);
                            let action = |ui: &mut Ui, on: bool, what: &str| {
                                let b = ui.add_enabled(on, egui::Button::new(tr(what)));
                                b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, on, format!("{} {}", tr(what), l.name)));
                                b.clicked()
                            };
                            if l.bytes == 0 {
                                ui.label(muted(tr("Built in")));
                            } else if l.installed {
                                if action(ui, st.downloading.is_none(), "Remove") {
                                    st.error = spelling::uninstall(&l.tag).err();
                                    changed = true;
                                }
                            } else if st.downloading.as_ref().is_some_and(|(tag, _)| *tag == l.tag) {
                                ui.spinner();
                            } else if action(ui, st.downloading.is_none(), "Download") {
                                st.error = None;
                                st.downloading = Some((l.tag.clone(), spelling::install_in_background(l.tag.clone())));
                            }
                            if l.bytes > 0 {
                                ui.add(egui::Label::new(muted(format!("{} · {}", size(l.bytes), l.licence))).truncate());
                            }
                        });
                    });
                });
            }
        });
        if changed {
            st.languages = None;
        }
    });
}

/// The words to accept, in the language chosen above.
fn words(ui: &mut Ui, c: &mut SpellingConfig, st: &mut State, languages: &[Language]) {
    let tag = primary(&c.language).to_string();
    let name = name_of(languages, &c.language);
    let name = name.split(" (").next().unwrap_or_default();
    if st.dictionary.is_none() {
        let read = spelling::dictionary();
        st.unreadable = read.as_ref().err().cloned();
        let d = read.unwrap_or_default();
        st.dictionary = Some((d.clone(), d));
    }
    section(ui, "Words to Accept", None, |ui| {
        let help = tr_args("Words and phrases in {0}, one a line. Capitals count, except that a word in lower case may also start a sentence.", &[name]);
        ui.add(egui::Label::new(RichText::new(help).color(Theme::c().text_muted)).wrap());
        ui.add_space(6.0);
        if let Some(e) = &st.unreadable {
            ui.colored_label(Theme::c().danger, format!("{} {e}", tr("Your dictionary couldn't be read, so changes to it aren't saved:")));
            ui.add_space(6.0);
        }
        if let Some((_, dictionary)) = st.dictionary.as_mut() {
            for (label, list) in [
                ("In this configuration", c.ignored.entry(tag.clone()).or_default()),
                ("In every crawl (your dictionary)", dictionary.entry(tag.clone()).or_default()),
            ] {
                let label = ui.label(tr(label));
                lines(ui, list, 4, f32::INFINITY, "").labelled_by(label.id);
                ui.add_space(6.0);
            }
        }
    });
    // An empty list is the same as none.
    c.ignored.retain(|_, w| !w.is_empty());
}

/// The grammar rules switched off, to switch them on again.
fn rules(ui: &mut Ui, c: &mut SpellingConfig, languages: &[Language]) {
    if c.rules_off.is_empty() {
        return;
    }
    section(ui, "Grammar Rules Switched Off", None, |ui| {
        for (language, off) in &mut c.rules_off {
            let name = languages.iter().find(|l| primary(&l.tag) == language).map_or(language.as_str(), |l| l.name.split(" (").next().unwrap_or_default());
            off.retain(|rule| {
                let mut kept = true;
                row(ui, |ui| {
                    ui.horizontal(|ui| {
                        let on = ui.button(tr("Switch On"));
                        on.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{} {rule}", tr("Switch On"))));
                        kept = !on.clicked();
                        ui.add(egui::Label::new(format!("{rule} ({name})")).truncate());
                    });
                });
                kept
            });
        }
    });
    c.rules_off.retain(|_, off| !off.is_empty());
}

/// Why the Content tab lists no page with errors of `kind`.
pub fn why_empty(shell: &Shell, kind: ErrorKind) -> String {
    let (pages, checked) = shell.session.with_data(|d| (d.records.len(), d.records.iter().any(|r| r.audit.language.is_some())));
    let c = shell.session.config().spelling;
    let on = if kind == ErrorKind::Spelling { c.spelling } else { c.grammar };
    if !on && !checked {
        return tr("Switch this check on in Configuration › Content › Spelling & Grammar, then crawl.");
    }
    if kind == ErrorKind::Spelling
        && let Some((tag, n, _)) = shell.session.with_data(|d| spelling::missing(&d.records)).first()
    {
        return tr_args("The spelling of {0} pages wasn't checked: there's no dictionary for \"{1}\".", &[&n.to_string(), tag]);
    }
    tr(if pages > 0 && checked { "No errors found" } else { "No data" })
}
