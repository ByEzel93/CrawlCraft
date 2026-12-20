//! Groups of rules about a URL, to edit: those of a segment and of an advanced search.

use egui::{RichText, Ui};

use crate::i18n::tr;
use crate::theme::Theme;
use crate::widgets::{Glyph, glyph};
use crawlcraft_core::query::{Field, MAX_RULES, Op, Rule};
use crawlcraft_core::{Analysis, Thresholds};

/// The fields a rule can use, as (id, what the list shows, whether it's a filter).
pub type Fields = Vec<(String, String, bool)>;

/// Every field there is.
pub fn fields(a: &Analysis, t: &Thresholds) -> Fields {
    Field::all(a)
        .into_iter()
        .map(|f| match f {
            Field::Column(col) => (f.id(a), tr(&col.header_in(a)), false),
            Field::Filter(tab, filter) => (f.id(a), format!("{}: {}", tr(tab.title()), tr(&filter.label_in(tab, t, a))), true),
        })
        .collect()
}

#[derive(Clone, Copy)]
enum Act {
    Copy,
    Remove,
}

impl Act {
    fn run<T: Clone>(self, list: &mut Vec<T>, i: usize) {
        match self {
            Act::Copy => {
                if let Some(item) = list.get(i).cloned() {
                    list.insert(i + 1, item);
                }
            }
            Act::Remove => {
                if i < list.len() {
                    _ = list.remove(i);
                }
            }
        }
    }
}

/// The groups, each in its own box, and the buttons to add to them; `new` is the rule they add.
/// `search` is what is typed in the list of fields.
pub fn show(ui: &mut Ui, groups: &mut Vec<Vec<Rule>>, fields: &Fields, new: &Rule, search: &mut String) {
    let total: usize = groups.iter().map(Vec::len).sum();
    let alone = groups.len() == 1;
    let mut on_group = None;
    for (g, rules) in groups.iter_mut().enumerate() {
        ui.add_space(6.0);
        if g > 0 {
            ui.label(RichText::new(tr("or")).strong());
            ui.add_space(4.0);
        }
        egui::Frame::new().stroke(egui::Stroke::new(1.0, Theme::c().border_faint)).corner_radius(Theme::CARD_RADIUS).inner_margin(8).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let mut on_rule = None;
            for (i, rule) in rules.iter_mut().enumerate() {
                let act = ui.push_id((g, i), |ui| rule_row(ui, rule, fields, search, i > 0)).inner;
                on_rule = on_rule.or(act.map(|act| (act, i)));
            }
            if let Some((act, i)) = on_rule {
                act.run(rules, i);
            }
            ui.horizontal(|ui| {
                if ui.add_enabled(total < MAX_RULES, egui::Button::new(tr("+ Rule"))).clicked() {
                    rules.push(new.clone());
                }
                if ui.add_enabled(total + rules.len() <= MAX_RULES, egui::Button::new(tr("Duplicate Group"))).clicked() {
                    on_group = Some((Act::Copy, g));
                }
                if !alone && ui.button(tr("Remove Group")).clicked() {
                    on_group = Some((Act::Remove, g));
                }
            });
        });
    }
    if let Some((act, g)) = on_group {
        act.run(groups, g);
    }
    ui.add_space(6.0);
    if ui.add_enabled(total < MAX_RULES, egui::Button::new(tr("+ Group"))).clicked() {
        groups.push(vec![new.clone()]);
    }
}

/// One rule; returns what was asked to be done with it.
fn rule_row(ui: &mut Ui, rule: &mut Rule, fields: &Fields, search: &mut String, and: bool) -> Option<Act> {
    let mut act = None;
    ui.horizontal_wrapped(|ui| {
        if and {
            ui.label(RichText::new(tr("and")).color(Theme::c().text_muted));
        }
        let known = fields.iter().find(|f| f.0.eq_ignore_ascii_case(&rule.field));
        let shown = known.map_or_else(|| rule.field.clone(), |f| f.1.clone());
        let list = egui::ComboBox::from_id_salt("field").width(170.0).height(320.0).truncate().selected_text(&shown);
        let popup = list.show_ui(ui, |ui| {
            ui.set_min_width(300.0);
            ui.add(egui::TextEdit::singleline(search).hint_text(tr("Search...")).desired_width(f32::INFINITY));
            let want = search.trim().to_lowercase();
            for (id, name, filter) in fields.iter().filter(|f| want.is_empty() || f.1.to_lowercase().contains(&want)) {
                if crate::widgets::dropdown_item(ui, *id == rule.field, name, None).clicked() {
                    rule.field = id.clone();
                    if *filter {
                        // "In the filter" is what a person picking one means.
                        (rule.op, rule.not) = (Op::IsEmpty, true);
                        rule.value.clear();
                    } else if rule.op == Op::IsEmpty {
                        (rule.op, rule.not) = (Op::Contains, false);
                    }
                    ui.close();
                }
            }
        });
        if popup.inner.is_none() && popup.response.clicked() {
            search.clear();
        }
        let filter = known.is_some_and(|f| f.2);
        let words = |op: Op, not: bool| match (filter, not) {
            (true, true) => tr("holds the URL"),
            (true, false) => tr("doesn't hold the URL"),
            _ => tr(op.label(not)),
        };
        egui::ComboBox::from_id_salt("op").width(130.0).selected_text(words(rule.op, rule.not)).show_ui(ui, |ui| {
            for op in Op::ALL.into_iter().filter(|op| !filter || *op == Op::IsEmpty) {
                for not in if filter { [true, false] } else { [false, true] } {
                    if crate::widgets::dropdown_item(ui, (rule.op, rule.not) == (op, not), &words(op, not), None).clicked() {
                        (rule.op, rule.not) = (op, not);
                    }
                }
            }
        });
        if rule.op != Op::IsEmpty {
            // What the row has left beside the buttons, or a row of its own.
            let room = ui.available_size_before_wrap().x - 130.0;
            let room = if room < 100.0 { (ui.available_width() - 130.0).max(100.0) } else { room };
            ui.add(egui::TextEdit::singleline(&mut rule.value).hint_text(tr("Value")).desired_width(room));
            let aa = ui.toggle_value(&mut rule.case_sensitive, "Aa").on_hover_text(tr("Case Sensitive"));
            aa.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, rule.case_sensitive, tr("Case Sensitive")));
        }
        for (icon, name, does) in [(Glyph::Copy, "Duplicate Rule", Act::Copy), (Glyph::Cross, "Remove Rule", Act::Remove)] {
            let button = ui.add(egui::Button::new("").min_size(egui::vec2(28.0, 0.0))).on_hover_text(tr(name));
            glyph(ui.painter(), icon, button.rect.center(), Theme::c().icon);
            button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr(name)));
            if button.clicked() {
                act = Some(does);
            }
        }
    });
    ui.add_space(4.0);
    act
}
