//! The Segments page of the configuration dialog: the list of segments, and the name, colour and
//! rules of the selected one.

use egui::{Color32, RichText, Ui, vec2};

use crate::Shell;
use crate::config_pages::section;
use crate::config_window;
use crate::i18n::{problem as explain, tr, tr_args};
use crate::pages_dialog::{NamedList, field};
use crate::rule_editor::{self, Fields};
use crate::theme::Theme;
use crawlcraft_core::Thresholds;
use crawlcraft_core::query::Rule;
use crawlcraft_core::segments::{MAX_SEGMENTS, Segment, count};

pub fn page(shell: &mut Shell, ui: &mut Ui) {
    let values = config_window::draft_values(shell);
    let before = shell.config_draft.segments.clone();
    list(shell, ui, values.segments_bad);
    let row = shell.config_ui.row;
    if let Some(s) = row.and_then(|i| shell.config_draft.segments.get_mut(i)) {
        editor(ui, s, &values.fields, &mut shell.config_ui.field_search);
        test(shell, ui);
    }
    if shell.config_draft.segments != before {
        shell.config_ui.segment_test = None;
    }
}

/// The segments, and what can be done with them; `bad` is the position of the one with a problem.
fn list(shell: &mut Shell, ui: &mut Ui, bad: Option<usize>) {
    let segments = &mut shell.config_draft.segments;
    section(ui, "Segments", None, |ui| {
        if segments.is_empty() {
            ui.label(RichText::new(tr("No segments yet.")).color(Theme::c().text_muted));
        }
        NamedList { max: MAX_SEGMENTS, bad, name: |s: &mut Segment| &mut s.name, indent: 30.0, delete_all: false }.show(
            ui,
            segments,
            &mut shell.config_ui.row,
            |painter, r, s| _ = painter.rect_filled(swatch(r.left_center() + vec2(14.0, 0.0)), 3.0, colour(s.colour)),
            |ui, segments| {
                let n = segments.len();
                ui.add_enabled(n < MAX_SEGMENTS, egui::Button::new(tr("+ Add"))).clicked().then(|| Segment::new(tr("New Segment"), n))
            },
        );
    });
}

fn swatch(c: egui::Pos2) -> egui::Rect {
    egui::Rect::from_center_size(c, vec2(14.0, 14.0))
}

pub fn colour([r, g, b]: [u8; 3]) -> Color32 {
    Color32::from_rgb(r, g, b)
}

fn editor(ui: &mut Ui, s: &mut Segment, fields: &Fields, search: &mut String) {
    section(ui, "", None, |ui| {
        field(ui, &tr("Segment Name"), "", |ui| {
            ui.add(egui::TextEdit::singleline(&mut s.name).desired_width(220.0));
        });
        field(ui, &tr("Colour"), &tr("Marks the segment in lists and graphs."), |ui| {
            ui.color_edit_button_srgb(&mut s.colour);
        });
    });
    section(ui, "Rules", None, |ui| {
        ui.label(RichText::new(tr("A URL is in the segment when every rule of one group holds.")).color(Theme::c().text_muted));
        rule_editor::show(ui, &mut s.groups, fields, &Rule::default(), search);
    });
}

/// Tries the selected segment on the loaded crawl.
fn test(shell: &mut Shell, ui: &mut Ui) {
    let loaded = shell.session.with_data(|d| d.records.iter().any(|r| r.internal));
    ui.horizontal(|ui| {
        let button = ui.add_enabled(loaded, egui::Button::new(tr("Test on This Crawl")));
        let button = button.on_disabled_hover_text(tr("Crawl a site or open a saved crawl first."));
        if button.clicked()
            && let Some(s) = shell.config_ui.row.and_then(|i| shell.config_draft.segments.get(i)).cloned()
        {
            let th: Thresholds = shell.config_draft.thresholds;
            let a = shell.analysis();
            shell.config_ui.segment_test = Some(shell.session.with_data(|d| count(&d.records, &s, &a, &th)));
        }
        match &shell.config_ui.segment_test {
            Some(Ok((n, all))) => {
                ui.label(tr_args("{0} of {1} internal URLs are in this segment.", &[&n.to_string(), &all.to_string()]));
            }
            Some(Err(e)) => {
                ui.colored_label(Theme::c().danger, explain(e));
            }
            None => {}
        }
    });
}
