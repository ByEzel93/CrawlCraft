//! PageSpeed in the window: its settings page (Configuration › API Access › PageSpeed) and the
//! requests' progress in the API tab on the right.

use crate::Shell;
use crate::config_pages::section;
use crate::details::TextRows;
use crate::i18n::tr;
use crate::pages_dialog::{Note, divider, field, note, number, switch};
use crate::theme::Theme;
use crawlcraft_core::pagespeed::{METRICS, Metric, PageSpeedConfig, Row, Strategy};
use crawlcraft_core::{CrawlConfig, PageRecord};
use crawlcraft_engine::Command;
use crawlcraft_engine::pagespeed::{KEY_VARIABLE, PageSpeedProgress};
use egui::Ui;

const GET_A_KEY: &str = "https://developers.google.com/speed/docs/insights/v5/get-started";

pub fn page(ui: &mut Ui, c: &mut CrawlConfig) {
    if c.pagespeed.enabled && crawlcraft_engine::pagespeed::key(c).is_none() {
        note(ui, Note::Warning, &tr("Enter an API key: without one, Google answers no requests."), |_| {});
        ui.add_space(8.0);
    }
    section(ui, "Connection", None, |ui| {
        switch(
            ui,
            &mut c.pagespeed.enabled,
            &tr("Ask About Every Page"),
            &tr("Google tests each internal HTML page as it's crawled, so their addresses are sent to Google. A test takes up to a minute."),
        );
        divider(ui);
        field(ui, &tr("API Key"), &tr("Kept until CrawlCraft quits; it is never saved."), |ui| {
            let key = ui.add(egui::TextEdit::singleline(&mut c.apis.pagespeed_key.0).password(true).desired_width(260.0));
            key.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tr("API Key")));
        });
        ui.horizontal(|ui| {
            if ui.link(tr("Get a free key from Google")).clicked() {
                crate::widgets::open_in_browser(ui.ctx(), &[GET_A_KEY]);
            }
            ui.label(egui::RichText::new(crate::i18n::tr_args("Or set it in the environment variable {0}.", &[KEY_VARIABLE])).color(Theme::c().text_muted));
        });
    });
    section(ui, "Test", None, |ui| {
        field(ui, &tr("Device"), &tr("Mobile tests with a slower phone and network, as Google ranks pages."), |ui| {
            let now = c.pagespeed.strategy;
            egui::ComboBox::from_id_salt("cfg_pagespeed_device").selected_text(tr(now.label())).width(160.0).show_ui(ui, |ui| {
                for s in Strategy::ALL {
                    if crate::widgets::dropdown_item(ui, s == now, &tr(s.label()), None).clicked() {
                        c.pagespeed.strategy = s;
                    }
                }
            });
        });
        divider(ui);
        number(ui, &tr("Max Requests a Minute"), &mut c.pagespeed.per_minute, 1..=240);
    });
    metrics(ui, &mut c.pagespeed);
}

/// The measurements to show, under their groups.
fn metrics(ui: &mut Ui, c: &mut PageSpeedConfig) {
    let mut groups: Vec<&str> = Vec::new();
    for m in METRICS {
        if !groups.contains(&m.group) {
            groups.push(m.group);
        }
    }
    for group in groups {
        section(ui, group, None, |ui| {
            let all: Vec<Metric> = Metric::all().filter(|m| m.info().group == group).collect();
            ui.horizontal(|ui| {
                for (label, on) in [("Select All", true), ("Select None", false)] {
                    if ui.button(tr(label)).clicked() {
                        all.iter().for_each(|m| set(c, *m, on));
                    }
                }
            });
            ui.add_space(4.0);
            egui::Grid::new(("cfg_pagespeed", group)).num_columns(2).spacing([24.0, 4.0]).show(ui, |ui| {
                for (i, m) in all.iter().enumerate() {
                    let mut on = c.shows(*m);
                    if ui.checkbox(&mut on, tr(m.info().label)).changed() {
                        set(c, *m, on);
                    }
                    if i % 2 == 1 {
                        ui.end_row();
                    }
                }
            });
        });
    }
}

/// Shows or hides a measurement, keeping the list in the table's order.
fn set(c: &mut PageSpeedConfig, m: Metric, on: bool) {
    c.metrics.retain(|x| *x != m);
    if on {
        c.metrics.push(m);
        c.metrics.sort();
    }
}

/// The columns of the PageSpeed Details tab.
pub const DETAILS: [&str; 7] = {
    let [item, size, bytes, ms, time, more] = Row::HEADERS;
    ["Audit", item, size, bytes, ms, time, more]
};

/// What each failed audit found on a page, under the audit's name.
pub fn details(r: &PageRecord) -> TextRows {
    let Some(p) = r.pagespeed.as_deref() else { return Vec::new() };
    if let Some(why) = &p.failure {
        let mut line = vec![String::new(); DETAILS.len()];
        line[0] = tr("PageSpeed Status");
        line[1] = crate::i18n::message(&why.text());
        return vec![line];
    }
    let mut out = Vec::new();
    for a in &p.failed {
        let none = [Row::default()];
        for row in p.rows.get(a).map_or(&none[..], Vec::as_slice) {
            let mut cells = row.cells();
            cells[5] = tr(&cells[5]);
            out.push(std::iter::once(tr(a.label())).chain(cells).collect());
        }
    }
    out
}

/// The requests' progress in a few words ("PageSpeed: 12 of 40 pages"), and how far it is, 0 to 1.
pub fn progress_text(p: &PageSpeedProgress) -> (String, f32) {
    let through = p.done + p.failed;
    let text = crate::i18n::tr_args("PageSpeed: {0} of {1} pages", &[&through.to_string(), &p.total().to_string()]);
    (text, if p.total() == 0 { 0.0 } else { through as f32 / p.total() as f32 })
}

pub fn stopped_text(why: &str) -> String {
    format!("{} {}", tr("PageSpeed requests stopped:"), crate::i18n::message(why))
}

/// The API tab on the right: how far the PageSpeed requests are, and why they stopped.
pub fn pane(shell: &mut Shell, ui: &mut Ui) {
    let config = shell.session.config();
    let p = shell.session.pagespeed_progress();
    egui::Frame::new().fill(Theme::c().surface).inner_margin(16).show(ui, |ui| {
        ui.set_min_size(ui.available_size());
        ui.spacing_mut().item_spacing.y = 8.0;
        ui.label(egui::RichText::new("PageSpeed").font(Theme::bold(Theme::FONT)));
        if let Some(why) = &p.halted {
            let text = stopped_text(why);
            ui.add(egui::Label::new(egui::RichText::new(text).color(Theme::c().danger)).wrap());
        }
        if p.total() == 0 {
            let text = if config.pagespeed.enabled { "Every page will be asked about as it's crawled." } else { "Not connected." };
            ui.label(egui::RichText::new(tr(text)).color(Theme::c().text_muted));
        } else {
            let (text, frac) = progress_text(&p);
            ui.add(egui::ProgressBar::new(frac).text(text).fill(Theme::accent_alpha()));
            egui::Grid::new("api_pagespeed").num_columns(2).spacing([24.0, 6.0]).show(ui, |ui| {
                for (label, n) in [("Answered", p.done), ("Failed", p.failed), ("Being Tested", p.running), ("Waiting", p.waiting), ("Not Asked", p.skipped)] {
                    ui.label(tr(label));
                    ui.label(n.to_string());
                    ui.end_row();
                }
            });
        }
        ui.horizontal(|ui| {
            if ui.button(tr("Configure")).clicked() {
                crate::config_window::open(shell, crate::config_window::Page::PageSpeedApi);
            }
            let ready = crate::menu::enabled(shell, crate::menu::MenuAction::RequestApiData);
            if ui.add_enabled(ready, egui::Button::new(tr("Request API Data"))).clicked() {
                shell.run(Command::RequestPageSpeed(Vec::new()));
            }
        });
    });
}
