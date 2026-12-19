//! The Custom Search and Custom Extraction pages of the configuration dialog.

use crate::i18n::tr;
use crawlcraft_core::custom::{CustomSearch, ExtractBy, ExtractWhat, Extractor, SearchIn, SearchMode, search_pattern};

pub(crate) fn combo<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    value: &mut T,
    all: &[T],
    label: fn(T) -> &'static str,
    width: f32,
) {
    egui::ComboBox::from_id_salt(id).width(width).selected_text(tr(label(*value))).show_ui(ui, |ui| {
        for &v in all {
            if crate::widgets::dropdown_item(ui, *value == v, &tr(label(v)), None).clicked() {
                *value = v;
            }
        }
    });
}

pub fn searches(ui: &mut egui::Ui, list: &mut Vec<CustomSearch>) {
    let mut remove = None;
    if list.is_empty() {
        ui.weak(tr("No Custom Searches Configured"));
    }
    egui::Grid::new("custom_searches").num_columns(7).spacing([8.0, 6.0]).show(ui, |ui| {
        for (i, s) in list.iter_mut().enumerate() {
            ui.add_sized([110.0, 22.0], egui::TextEdit::singleline(&mut s.name).hint_text(tr("Enter name")));
            combo(ui, ("mode", i), &mut s.mode, &SearchMode::ALL, SearchMode::label, 120.0);
            let mut kind = if s.regex { 1 } else { 0 };
            combo(ui, ("kind", i), &mut kind, &[0, 1], |k| if k == 1 { "Regex" } else { "Text" }, 70.0);
            s.regex = kind == 1;
            let bad = s.regex && !s.query.is_empty() && search_pattern(s).is_none();
            let edit = ui.add_sized([200.0, 22.0], egui::TextEdit::singleline(&mut s.query).hint_text(tr("Enter search query")));
            if bad {
                edit.on_hover_text(tr("Invalid regular expression"));
            }
            ui.add_enabled(!s.regex, egui::Checkbox::new(&mut s.case_sensitive, tr("Case Sensitive")));
            combo(ui, ("in", i), &mut s.search_in, &SearchIn::ALL, SearchIn::label, 150.0);
            if ui.button(tr("Remove")).clicked() {
                remove = Some(i);
            }
            ui.end_row();
        }
    });
    if let Some(i) = remove {
        list.remove(i);
    }
    if ui.button(tr("+ Add")).clicked() {
        list.push(CustomSearch { name: format!("{} {}", tr("Search"), list.len() + 1), ..CustomSearch::default() });
    }
}

pub fn extractors(ui: &mut egui::Ui, list: &mut Vec<Extractor>) {
    let mut remove = None;
    if list.is_empty() {
        ui.weak(tr("No Custom Extractors Configured"));
    }
    egui::Grid::new("extractors").num_columns(6).spacing([8.0, 6.0]).show(ui, |ui| {
        for (i, e) in list.iter_mut().enumerate() {
            ui.add_sized([110.0, 22.0], egui::TextEdit::singleline(&mut e.name).hint_text(tr("Enter name")));
            combo(ui, ("by", i), &mut e.by, &ExtractBy::ALL, ExtractBy::label, 90.0);
            let hint = match e.by {
                ExtractBy::XPath => "Enter XPath",
                ExtractBy::Css => "Enter CSS Path",
                ExtractBy::Regex => "Enter Regular Expression",
            };
            ui.add_sized([230.0, 22.0], egui::TextEdit::singleline(&mut e.expr).hint_text(tr(hint)));
            ui.add_enabled_ui(e.by == ExtractBy::Css, |ui| {
                ui.add_sized([110.0, 22.0], egui::TextEdit::singleline(&mut e.attribute).hint_text(tr("Attribute (optional)")))
            });
            if e.by == ExtractBy::Regex {
                ui.label("");
            } else {
                combo(ui, ("what", i), &mut e.what, &ExtractWhat::ALL, ExtractWhat::label, 160.0);
            }
            if ui.button(tr("Remove")).clicked() {
                remove = Some(i);
            }
            ui.end_row();
        }
    });
    if let Some(i) = remove {
        list.remove(i);
    }
    if ui.button(tr("+ Add")).clicked() {
        list.push(Extractor { name: format!("{} {}", tr("Extractor"), list.len() + 1), ..Extractor::default() });
    }
}
