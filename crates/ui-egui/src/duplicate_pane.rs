//! The lower window's Duplicate Details tab: the pages with the same or nearly the same content as
//! the selected ones, and the text of both pages with their differences.

use std::sync::Arc;

use crawlcraft_core::PageRecord;
use crawlcraft_core::tabs::Column;
use crawlcraft_engine::bulk::{PageFile, page_text};
use crawlcraft_engine::reports;
use egui::{Sense, Stroke, Ui, vec2};

use crate::Shell;
use crate::code_view::Comparison;
use crate::details::{Rows, TextRows, containing, table_of};
use crate::i18n::{cell, tr};
use crate::theme::Theme;
use crate::widgets::{self, placeholder};

/// The most rows the table shows; Export writes them all.
const SHOWN: usize = 5000;

/// What the rows depend on: view generation, URLs and search.
type Key = (u64, Vec<String>, String);

pub struct State {
    /// The table's share of the width.
    share: f32,
    rows: Option<(Key, Arc<TextRows>)>,
    /// The two pages shown and the data's generation; nothing when a text is missing.
    compared: Option<([String; 2], u64, Option<Comparison>)>,
}

impl Default for State {
    fn default() -> Self {
        State { share: 0.55, rows: None, compared: None }
    }
}

/// Draws the table and the two texts; returns how many duplicates are listed.
pub fn show(shell: &mut Shell, ui: &mut Ui, urls: Vec<String>) -> usize {
    let rows = rows(shell, urls);
    let area = ui.available_rect_before_wrap();
    let (left, right) = widgets::split(ui, "duplicate_edge", area, &mut shell.duplicates.share, true);
    let shown = table_of(shell, &mut ui.new_child(egui::UiBuilder::new().max_rect(left)), &Rows::Shared(rows.clone()), true);
    ui.painter().vline(right.left(), right.y_range(), Stroke::new(1.0, Theme::c().border));
    let picked: Vec<&Vec<String>> = shell.detail_selection.rows.iter().filter_map(|&r| rows.get(r)).collect();
    let mut side = ui.new_child(egui::UiBuilder::new().max_rect(right));
    match picked.as_slice() {
        [] => placeholder(&mut side, &tr("No duplicate selected")),
        [row] => texts(shell, &mut side, [row[0].clone(), row[1].clone()]),
        _ => placeholder(&mut side, &tr("Several duplicates selected")),
    }
    shown
}

fn rows(shell: &mut Shell, urls: Vec<String>) -> Arc<TextRows> {
    let key = (shell.session.view_generation(), urls, shell.detail_needle());
    if let Some((k, rows)) = &shell.duplicates.rows
        && *k == key
    {
        return rows.clone();
    }
    let options = &shell.analysis().options;
    let mut found = shell.session.with_data(|d| reports::duplicates(d, options, &key.1, SHOWN)).rows;
    for row in &mut found {
        row[3] = cell(Column::Indexability, std::mem::take(&mut row[3]));
        row[4] = cell(Column::IndexabilityStatus, std::mem::take(&mut row[4]));
        row[5] = tr(&row[5]);
    }
    let found = Arc::new(containing(found, &key.2));
    shell.duplicates.rows = Some((key, found.clone()));
    found
}

/// The text of both pages, each under its address.
fn texts(shell: &mut Shell, ui: &mut Ui, pages: [String; 2]) {
    let now = shell.session.view_generation();
    if shell.duplicates.compared.as_ref().is_none_or(|(p, g, _)| *p != pages || *g != now) {
        let config = shell.session.config();
        // The content that was compared: the rendered page's where there is one.
        let text = |r: &PageRecord| page_text(PageFile::Text, r.rendered_source.is_some(), r, &config).map(|(_, text)| text);
        let [old, new] = shell.session.with_data(|d| pages.each_ref().map(|url| d.get(url).and_then(text)));
        let compared = old.zip(new).map(|(old, new)| Comparison::of_texts(&old, &new));
        shell.duplicates.compared = Some((pages.clone(), now, compared));
    }
    let full = ui.available_rect_before_wrap();
    ui.painter().rect_filled(full, 0.0, Theme::c().surface);
    let Some((_, _, Some(compared))) = &mut shell.duplicates.compared else {
        return placeholder(ui, &tr("The text of these pages wasn't kept. Turn on storing HTML in Configuration > Crawl > Extraction."));
    };
    let bar = full.with_max_y(full.top() + Theme::FILTER_BAR_HEIGHT);
    ui.painter().rect_filled(bar, 0.0, Theme::c().background);
    let half = Comparison::side_width(full.width());
    for (i, url) in pages.iter().enumerate() {
        let room = egui::Rect::from_min_size(bar.min + vec2(half * i as f32, 0.0), vec2(half, bar.height())).shrink2(vec2(6.0, 0.0));
        let link = egui::Label::new(egui::RichText::new(url).color(Theme::c().link_blue)).truncate().sense(Sense::click());
        let mut side = ui.new_child(egui::UiBuilder::new().max_rect(room).layout(egui::Layout::left_to_right(egui::Align::Center)));
        if side.add(link).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(url).clicked() {
            widgets::open_in_browser(ui.ctx(), &[url]);
        }
    }
    ui.painter().hline(full.x_range(), bar.bottom(), Stroke::new(1.0, Theme::c().border_faint));
    compared.show(&mut ui.new_child(egui::UiBuilder::new().max_rect(full.with_min_y(bar.bottom()))));
}
