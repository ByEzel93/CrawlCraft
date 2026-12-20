//! The lower window's Rendered Page tab: the files the page asked for while it was rendered, and
//! what it looked like.

use crawlcraft_core::PageRecord;
use crawlcraft_engine::Command;
use crawlcraft_engine::bulk::PageFile;
use crawlcraft_engine::reports::{DetailTable, page_resources};
use egui::{Stroke, Ui};

use crate::Shell;
use crate::details::{Rows, TextRows, table_of};
use crate::i18n::tr;
use crate::theme::Theme;
use crate::widgets::{self, Glyph, dropdown_item, light_button, placeholder};

pub struct State {
    /// Every file, not only those the page did without.
    all: bool,
    /// The table's share of the width.
    share: f32,
    /// The picture on screen: its page and texture.
    shot: Option<(String, egui::TextureHandle)>,
}

impl Default for State {
    fn default() -> Self {
        State { all: false, share: 0.55, shot: None }
    }
}

const KINDS: [(bool, &str); 2] = [(false, "Blocked Resources"), (true, "All Resources")];

/// The choice of files and their export.
pub fn toolbar(shell: &mut Shell, ui: &mut Ui, urls: &[String]) {
    let all = shell.rendered.all;
    egui::ComboBox::from_id_salt("rendered_files").width(170.0).selected_text(tr(KINDS.get(usize::from(all)).map_or("", |kind| kind.1))).show_ui(ui, |ui| {
        for (kind, label) in KINDS {
            if dropdown_item(ui, kind == all, &tr(label), None).clicked() && kind != all {
                shell.rendered.all = kind;
                shell.detail_rows = None;
            }
        }
    });
    ui.add_space(6.0);
    let one = if let [url] = urls { Some(url.clone()) } else { None };
    let tip = tr("Export this table to a CSV file in Downloads");
    if light_button(ui, &tr("Export"), 94.5, Glyph::Upload, one.is_some()).on_hover_text(tip).clicked()
        && let Some(url) = one
    {
        let table = if all { DetailTable::AllResources } else { DetailTable::BlockedResources };
        let path = shell.export_path(table.id(), "csv");
        shell.run(Command::ExportDetails { table, urls: vec![url], path });
    }
}

fn files(r: &PageRecord, all: bool) -> TextRows {
    let mut rows = page_resources(r, all).rows;
    for row in &mut rows {
        if let Some(cell) = row.get_mut(2) {
            *cell = tr(cell.as_str());
        }
    }
    rows
}

/// Why a page wasn't rendered.
pub fn not_rendered(shell: &Shell) -> &'static str {
    if shell.session.config().render.mode == crawlcraft_core::Rendering::JavaScript {
        "Only internal HTML pages that answered with a 2xx status are rendered"
    } else {
        "Only available when JavaScript Rendering is enabled"
    }
}

/// Draws the table and the picture; returns how many files are listed.
pub fn show(shell: &mut Shell, ui: &mut Ui, r: &PageRecord) -> usize {
    let why = if shell.selected_urls().len() > 1 {
        Some("Multiple URLs selected")
    } else if r.js.is_some() {
        None
    } else {
        Some(not_rendered(shell))
    };
    if let Some(why) = why {
        placeholder(ui, &tr(why));
        return 0;
    }
    let area = ui.available_rect_before_wrap();
    let (left, right) = widgets::split(ui, "rendered_edge", area, &mut shell.rendered.share, true);
    let all = shell.rendered.all;
    let rows = Rows::Shared(shell.detail_rows(std::slice::from_ref(&r.address), |d, _| d.get(&r.address).map(|r| files(r, all)).unwrap_or_default()));
    let shown = table_of(shell, &mut ui.new_child(egui::UiBuilder::new().max_rect(left)), &rows, true);
    ui.painter().vline(right.left(), right.y_range(), Stroke::new(1.0, Theme::c().border));
    picture(shell, &mut ui.new_child(egui::UiBuilder::new().max_rect(right)), r);
    shown
}

/// The screenshot, scaled to fit.
fn picture(shell: &mut Shell, ui: &mut Ui, r: &PageRecord) {
    let Some(png) = r.js.as_ref().and_then(|j| j.screenshot.as_ref()) else {
        return placeholder(ui, &tr("Screenshots are off in Configuration > Crawl > Rendering"));
    };
    if shell.rendered.shot.as_ref().is_none_or(|(a, _)| *a != r.address) {
        let image = widgets::decode(png, ui.input(|i| i.max_texture_side));
        let shot = image.map(|i| ui.ctx().load_texture("rendered_page", i, egui::TextureOptions::LINEAR));
        shell.rendered.shot = shot.map(|t| (r.address.clone(), t));
    }
    let Some((_, texture)) = &shell.rendered.shot else { return placeholder(ui, &tr("The screenshot can't be shown")) };
    let resp = widgets::fitted(ui, texture);
    resp.on_hover_text(tr("Right-click to save the screenshot")).context_menu(|ui| {
        if ui.button(tr("Save Screenshot")).clicked() {
            let path = shell.export_path("screenshot", "png");
            shell.run(Command::ExportSource { url: r.address.clone(), rendered: true, what: PageFile::Screenshot, path });
        }
    });
}
