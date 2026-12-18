//! The Segments page of the configuration dialog: the list of segments, and the name, colour and
//! rules of the selected one.

use egui::{Color32, RichText, Sense, Ui, vec2};

use crate::Shell;
use crate::config_pages::section;
use crate::i18n::{problem as explain, tr, tr_args};
use crate::pages_dialog::field;
use crate::theme::Theme;
use crawlcraft_core::query::{Field, MAX_RULES, Op, Rule};
use crawlcraft_core::segments::{MAX_SEGMENTS, Segment, basis, count, problem};
use crawlcraft_core::{CrawlConfig, Thresholds};

/// The fields a rule can use, as (id, what the list shows, whether it's a filter).
type Fields = Vec<(String, String, bool)>;

fn fields(c: &CrawlConfig) -> Fields {
    let a = basis(c);
    Field::all(&a)
        .into_iter()
        .map(|f| match f {
            Field::Column(col) => (f.id(&a), tr(&col.header_in(&a)), false),
            Field::Filter(t, filter) => (f.id(&a), format!("{}: {}", tr(t.title()), tr(&filter.label_in(t, &c.thresholds, &a))), true),
        })
        .collect()
}

pub fn page(shell: &mut Shell, ui: &mut Ui) {
    let fields = fields(&shell.config_draft);
    let before = shell.config_draft.segments.clone();
    list(shell, ui);
    let row = shell.config_ui.row;
    if let Some(s) = row.and_then(|i| shell.config_draft.segments.get_mut(i)) {
        editor(ui, s, &fields, &mut shell.config_ui.field_search);
        test(shell, ui);
    }
    if shell.config_draft.segments != before {
        shell.config_ui.segment_test = None;
    }
}

/// The segments, and what can be done with them.
fn list(shell: &mut Shell, ui: &mut Ui) {
    let basis = basis(&shell.config_draft);
    let segments = &mut shell.config_draft.segments;
    let row = &mut shell.config_ui.row;
    if row.is_none_or(|i| i >= segments.len()) {
        *row = segments.len().checked_sub(1).map(|_| 0);
    }
    let bad = problem(segments, &basis).map(|p| p.0);
    let mut picked = *row;
    section(ui, "Segments", None, |ui| {
        if segments.is_empty() {
            ui.label(RichText::new(tr("No segments yet.")).color(Theme::c().text_muted));
        }
        for (i, s) in segments.iter().enumerate() {
            let on = *row == Some(i);
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), Theme::CONTROL_HEIGHT), Sense::click());
            if on {
                ui.painter().rect_filled(r, Theme::radius(), Theme::selection_on(Theme::c().surface));
            } else if resp.hovered() {
                ui.painter().rect_filled(r, Theme::radius(), Theme::row_hover(Theme::c().surface));
            }
            ui.painter().rect_filled(swatch(r.left_center() + vec2(14.0, 0.0)), 3.0, colour(s.colour));
            let name = if s.name.trim().is_empty() { tr("(no name)") } else { s.name.clone() };
            let text = if bad == Some(i) { Theme::c().danger } else { Theme::c().text };
            ui.painter().with_clip_rect(r).text(r.left_center() + vec2(30.0, 0.0), egui::Align2::LEFT_CENTER, &name, Theme::font(Theme::FONT), text);
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListBoxOption, true, on, &name));
            if resp.clicked() {
                picked = Some(i);
            }
        }
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            let n = segments.len();
            let at = picked.filter(|i| *i < n);
            let room = n < MAX_SEGMENTS;
            if ui.add_enabled(room, egui::Button::new(tr("+ Add"))).clicked() {
                segments.push(Segment::new(free_name(segments, &tr("New Segment")), n));
                picked = Some(n);
            }
            if ui.add_enabled(room && at.is_some(), egui::Button::new(tr("Make a Copy"))).clicked()
                && let Some(i) = at
            {
                let mut copy = segments[i].clone();
                copy.name = free_name(segments, &copy.name);
                segments.insert(i + 1, copy);
                picked = Some(i + 1);
            }
            if ui.add_enabled(at.is_some(), egui::Button::new(tr("Remove"))).clicked()
                && let Some(i) = at
            {
                segments.remove(i);
                picked = segments.len().checked_sub(1).map(|last| i.min(last));
            }
            if ui.add_enabled(at.is_some_and(|i| i > 0), egui::Button::new(tr("Move Up"))).clicked()
                && let Some(i) = at
            {
                segments.swap(i, i - 1);
                picked = Some(i - 1);
            }
            if ui.add_enabled(at.is_some_and(|i| i + 1 < n), egui::Button::new(tr("Move Down"))).clicked()
                && let Some(i) = at
            {
                segments.swap(i, i + 1);
                picked = Some(i + 1);
            }
            if ui.add_enabled(n > 1, egui::Button::new(tr("Sort by Name"))).clicked() {
                let name = at.map(|i| segments[i].name.clone());
                segments.sort_by_key(|s| s.name.to_lowercase());
                picked = name.and_then(|name| segments.iter().position(|s| s.name == name));
            }
        });
    });
    *row = picked;
}

/// `base`, with a number when another segment has that name.
fn free_name(segments: &[Segment], base: &str) -> String {
    let taken = |n: &str| segments.iter().any(|s| s.name.trim().eq_ignore_ascii_case(n.trim()));
    (1..).map(|i| if i == 1 { base.to_string() } else { format!("{base} {i}") }).find(|n| !taken(n)).unwrap_or_default()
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
        let total: usize = s.groups.iter().map(Vec::len).sum();
        let alone = s.groups.len() == 1;
        let mut remove_group = None;
        for (g, rules) in s.groups.iter_mut().enumerate() {
            ui.add_space(6.0);
            if g > 0 {
                ui.label(RichText::new(tr("or")).strong());
                ui.add_space(4.0);
            }
            egui::Frame::new().stroke(egui::Stroke::new(1.0, Theme::c().border_faint)).corner_radius(Theme::CARD_RADIUS).inner_margin(8).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let mut remove = None;
                for (i, rule) in rules.iter_mut().enumerate() {
                    ui.push_id((g, i), |ui| {
                        if rule_row(ui, rule, fields, search, i > 0) {
                            remove = Some(i);
                        }
                    });
                }
                if let Some(i) = remove {
                    rules.remove(i);
                }
                ui.horizontal(|ui| {
                    if ui.add_enabled(total < MAX_RULES, egui::Button::new(tr("+ Rule"))).clicked() {
                        rules.push(Rule::default());
                    }
                    if !alone && ui.button(tr("Remove Group")).clicked() {
                        remove_group = Some(g);
                    }
                });
            });
        }
        if let Some(g) = remove_group {
            s.groups.remove(g);
        }
        ui.add_space(6.0);
        if ui.add_enabled(total < MAX_RULES, egui::Button::new(tr("+ Group"))).clicked() {
            s.groups.push(vec![Rule::default()]);
        }
    });
}

/// One rule; true when it's to be removed.
fn rule_row(ui: &mut Ui, rule: &mut Rule, fields: &Fields, search: &mut String, and: bool) -> bool {
    let mut remove = false;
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
            ui.add(egui::TextEdit::singleline(&mut rule.value).hint_text(tr("Value")).desired_width(150.0));
            let aa = ui.toggle_value(&mut rule.case_sensitive, "Aa").on_hover_text(tr("Case Sensitive"));
            aa.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, rule.case_sensitive, tr("Case Sensitive")));
        }
        remove = ui.button("✖").on_hover_text(tr("Remove Rule")).clicked();
    });
    ui.add_space(4.0);
    remove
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
