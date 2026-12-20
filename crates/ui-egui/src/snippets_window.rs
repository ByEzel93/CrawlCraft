//! The Custom JavaScript page of the configuration dialog: the snippets, the code of the selected one
//! and a place to try it.

use std::sync::mpsc::{Receiver, TryRecvError};

use egui::{RichText, TextEdit, Ui};

use crate::Shell;
use crate::config_pages::{folder, section};
use crate::i18n::{message, tr, tr_args};
use crate::pages_dialog::{NamedList, Note, divider, field, note, number};
use crate::theme::Theme;
use crawlcraft_core::Rendering;
use crawlcraft_core::snippets::{EXAMPLES, FOLDER, MAX_SNIPPETS, MAX_WAIT_SECS, Snippet, SnippetKind, problem};
use crawlcraft_engine::snippets::{Trial, try_in_background};

/// A snippet being tried, and what came of the last try.
#[derive(Debug, Default)]
pub struct Trying {
    running: Option<Receiver<Trial>>,
    last: Option<Trial>,
}

pub fn page(shell: &mut Shell, ui: &mut Ui) {
    let c = &mut shell.config_draft;
    if c.render.mode != Rendering::JavaScript {
        note(ui, Note::Warning, &tr("Snippets run only while pages are rendered."), |ui| {
            if ui.button(tr("Turn On JavaScript Rendering")).clicked() {
                c.render.mode = Rendering::JavaScript;
            }
        });
    }
    let before = (shell.config_ui.row, c.snippets.clone());
    list(shell, ui);
    if let Some(s) = shell.config_ui.row.and_then(|i| shell.config_draft.snippets.get_mut(i)) {
        editor(ui, s);
        test(shell, ui);
    }
    section(ui, "Files", None, |ui| {
        folder(ui, "Folder for Files", &mut shell.config_draft.snippet_folder);
        let text = tr_args("What snippets save goes in a folder named {0} there.", &[FOLDER]);
        ui.label(RichText::new(text).color(Theme::c().text_muted));
    });
    if (shell.config_ui.row, &shell.config_draft.snippets) != (before.0, &before.1) {
        // What a try found is no longer about what's shown.
        shell.config_ui.snippet_trial = Trying::default();
    }
}

fn list(shell: &mut Shell, ui: &mut Ui) {
    let snippets = &mut shell.config_draft.snippets;
    let bad = problem(snippets).map(|p| p.0);
    section(ui, "Snippets", None, |ui| {
        if snippets.is_empty() {
            ui.label(RichText::new(tr("No snippets yet. Add an empty one, or start from an example.")).color(Theme::c().text_muted));
        }
        NamedList { max: MAX_SNIPPETS, bad, name: |s: &mut Snippet| &mut s.name, indent: 10.0, delete_all: false }.show(
            ui,
            snippets,
            &mut shell.config_ui.row,
            |painter, r, s| {
                let at = r.right_center() - egui::vec2(10.0, 0.0);
                painter.text(at, egui::Align2::RIGHT_CENTER, tr(s.kind.label()), Theme::font(Theme::FONT), Theme::c().text_muted);
            },
            |ui, snippets| {
                let room = snippets.len() < MAX_SNIPPETS;
                let mut new = ui.add_enabled(room, egui::Button::new(tr("+ Add"))).clicked().then(|| Snippet { name: tr("New Snippet"), ..Snippet::default() });
                let button = ui.add_enabled(room, egui::Button::new(format!("{} ▾", tr("Add an Example"))));
                crate::widgets::dropdown(&button, |ui| {
                    for (name, kind, wait_secs, code) in EXAMPLES {
                        if crate::widgets::dropdown_item(ui, false, &tr(name), Some(&tr(kind.label()))).clicked() {
                            new = Some(Snippet { name: tr(name), kind, wait_secs, code: code.into(), ..Snippet::default() });
                        }
                    }
                });
                new
            },
        );
    });
}

fn editor(ui: &mut Ui, s: &mut Snippet) {
    section(ui, "Snippet", None, |ui| {
        field(ui, &tr("Name"), "", |ui| {
            let name = ui.add(TextEdit::singleline(&mut s.name).desired_width(220.0));
            name.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tr("Name")));
        });
        divider(ui);
        field(ui, &tr("Type"), &tr("An extraction's result is shown in the Custom JavaScript tab. An action changes the page before it's read."), |ui| {
            egui::ComboBox::from_id_salt("cfg_snippet_kind").selected_text(tr(s.kind.label())).width(160.0).show_ui(ui, |ui| {
                for k in SnippetKind::ALL {
                    if crate::widgets::dropdown_item(ui, s.kind == k, &tr(k.label()), None).clicked() {
                        s.kind = k;
                    }
                }
            });
        });
        if s.kind == SnippetKind::Action {
            divider(ui);
            number(ui, &tr("Seconds to Wait After It Starts"), &mut s.wait_secs, 1..=MAX_WAIT_SECS);
        }
        divider(ui);
        field(ui, &tr("Content Types"), &tr("The types of URL it runs on, one a line. Leave empty for all."), |ui| {
            let types = ui.add(TextEdit::multiline(&mut s.content_types).desired_rows(2).desired_width(220.0).code_editor().lock_focus(false));
            types.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tr("Content Types")));
        });
        ui.add_space(8.0);
        let code = ui.add(
            TextEdit::multiline(&mut s.code).desired_rows(12).desired_width(f32::INFINITY).code_editor().lock_focus(false).hint_text("return document.title;"),
        );
        code.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, "JavaScript"));
        ui.add_space(6.0);
        egui::CollapsingHeader::new(tr("What a snippet can use")).id_salt("cfg_snippet_help").show(ui, |ui| {
            for (code, text) in [
                ("return value;", "A text, a number or a list, which gets a column for each item. It can be a promise."),
                ("crawl.error(message)", "Return it to show an error instead of a value."),
                ("crawl.save(name, text, append)", "Return it to write a text file, or to add to its end."),
                ("crawl.download(urls)", "Return it to save files from the web."),
                ("crawl.load(url)", "A promise that loads a script from elsewhere first."),
            ] {
                ui.horizontal_wrapped(|ui| {
                    ui.code(code);
                    ui.label(RichText::new(tr(text)).color(Theme::c().text_muted));
                });
            }
        });
    });
}

/// Runs the selected snippet on one URL, before any crawl.
fn test(shell: &mut Shell, ui: &mut Ui) {
    // Borrowed, not copied: the snippet's code is copied only when a test starts.
    let Some(s) = shell.config_ui.row.and_then(|i| shell.config_draft.snippets.get(i)) else { return };
    let trying = &mut shell.config_ui.snippet_trial;
    if let Some(from) = &trying.running {
        match from.try_recv() {
            Ok(t) => *trying = Trying { running: None, last: Some(t) },
            Err(TryRecvError::Empty) => ui.ctx().request_repaint_after(std::time::Duration::from_millis(200)),
            Err(TryRecvError::Disconnected) => trying.running = None,
        }
    }
    section(ui, "Test", None, |ui| {
        ui.horizontal(|ui| {
            let url = &mut shell.config_ui.snippet_url;
            let edit = ui.add(TextEdit::singleline(url).desired_width(Theme::URL_FIELD).hint_text(tr("Enter a URL to try it on")));
            edit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tr("Enter a URL to try it on")));
            let entered = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let ready = trying.running.is_none() && !url.trim().is_empty() && !s.code.trim().is_empty();
            if (ui.add_enabled(ready, egui::Button::new(tr("Test"))).clicked() || entered) && ready {
                *trying = Trying { running: Some(try_in_background(shell.config_draft.clone(), s.clone(), url.clone())), last: None };
            }
            if trying.running.is_some() {
                ui.spinner();
                ui.label(tr("Opening the page..."));
            }
        });
        if let Some(t) = &trying.last {
            ui.add_space(6.0);
            outcome(ui, t, s.kind);
        }
    });
}

fn outcome(ui: &mut Ui, t: &Trial, kind: SnippetKind) {
    let muted = |text: String| RichText::new(text).color(Theme::c().text_muted);
    if let Some(e) = &t.error {
        ui.add(egui::Label::new(RichText::new(message(e)).color(Theme::c().danger)).wrap());
    } else if let Some(what) = &t.would_save {
        ui.label(tr("It works. During a crawl it saves:"));
        ui.add(egui::Label::new(RichText::new(what).monospace()).wrap());
    } else if kind == SnippetKind::Action {
        ui.label(tr("The action ran without an error."));
    } else if t.values.is_empty() {
        ui.label(tr("It ran, but found nothing on this page."));
    }
    for (i, v) in t.values.iter().enumerate() {
        ui.horizontal_top(|ui| {
            ui.label(muted(format!("{}", i + 1)));
            ui.add(egui::Label::new(RichText::new(v).monospace()).wrap());
        });
    }
    if !t.console.is_empty() {
        egui::CollapsingHeader::new(tr_args("Console Log ({0})", &[&t.console.len().to_string()])).id_salt("cfg_snippet_console").show(ui, |ui| {
            for c in &t.console {
                ui.add(egui::Label::new(muted(format!("{}: {}", c.level, c.text)).monospace()).wrap());
            }
        });
    }
}
