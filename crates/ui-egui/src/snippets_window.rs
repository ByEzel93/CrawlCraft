//! The Custom JavaScript page of the configuration dialog: the snippets, the code of the selected one
//! and a place to try it.

use egui::{RichText, TextEdit, Ui};

use crate::Shell;
use crate::config_pages::{folder, section};
use crate::i18n::{message, tr, tr_args};
use crate::library::Kind;
use crate::pages_dialog::{NamedList, Note, divider, field, note, number};
use crate::theme::Theme;
use crawlcraft_core::Rendering;
use crawlcraft_core::presets::free_name;
use crawlcraft_core::snippets::{FOLDER, MAX_SNIPPETS, MAX_WAIT_SECS, Snippet, SnippetKind, problem, system_presets};
use crawlcraft_engine::snippets::{Trial, try_in_background};

/// The person's snippets, in the settings folder.
const PRESETS: &str = "snippet_presets.json";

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
        shell.config_ui.snippet_trial = Default::default();
    }
}

fn list(shell: &mut Shell, ui: &mut Ui) {
    let (snippets, library) = (&mut shell.config_draft.snippets, &mut shell.config_ui.snippet_library);
    let bad = problem(snippets).map(|p| p.0);
    section(ui, "Snippets", None, |ui| {
        if snippets.is_empty() {
            crate::pages_dialog::empty(ui, crate::page_icons::Icon::Lines, &tr("No snippets yet. Add an empty one, or add one from the library."));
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
                let new = crate::pages_dialog::add_button(ui, room, snippets.is_empty()).then(|| Snippet { name: tr("New Snippet"), ..Snippet::default() });
                library.button(ui, PRESETS, &tr("Add a snippet the program comes with, or one you saved"));
                new
            },
        );
        if let Some(s) = shell.config_ui.row.and_then(|i| snippets.get(i))
            && ui.add_enabled(!s.code.trim().is_empty(), egui::Button::new(tr("Save to the Library..."))).clicked()
        {
            library.save(&s.name, s.clone());
        }
        library.outcome(ui);
    });
    let system = system_presets();
    let full = (snippets.len() >= MAX_SNIPPETS).then(|| tr_args("At most {0} snippets", &[&MAX_SNIPPETS.to_string()]));
    let types = |s: &Snippet| s.content_types.split_whitespace().collect::<Vec<_>>().join(", ");
    let kind = Kind { file: PRESETS, hint: "New Snippet", system: &system, fits: &|_| true, column: ("Content Types", &types), full };
    if let Some(p) = library.show(ui.ctx(), &kind) {
        let name = free_name(&p.name, snippets.iter().map(|s| s.name.as_str()));
        snippets.push(Snippet { name, ..p.item });
        shell.config_ui.row = Some(snippets.len() - 1);
    }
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
    section(ui, "Test", None, |ui| {
        let start = |url: String| try_in_background(shell.config_draft.clone(), s.clone(), url);
        trying.line(ui, &mut shell.config_ui.snippet_url, !s.code.trim().is_empty(), start);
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
