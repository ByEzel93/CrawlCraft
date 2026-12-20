//! The lower window's Duplicate Details tab: the pages with the same or nearly the same content as
//! the selected ones, or those alike in meaning, and the text of both pages.

use std::sync::Arc;

use crawlcraft_core::PageRecord;
use crawlcraft_core::tabs::{Column, FilterId, TabId};
use crawlcraft_engine::bulk::{PageFile, page_text};
use crawlcraft_engine::reports;
use egui::{Sense, Stroke, Ui, vec2};

use crate::Shell;
use crate::code_view::Comparison;
use crate::details::{Rows, TextRows, table_of};
use crate::i18n::{cell, tr};
use crate::theme::Theme;
use crate::widgets::{self, placeholder};

/// The most rows the table shows; Export writes them all.
const SHOWN: usize = 5000;

pub struct State {
    /// Lists the pages alike in meaning, not the duplicates.
    pub similar: bool,
    /// The table's share of the width.
    share: f32,
    /// The two pages shown and the data's generation; nothing when a text is missing.
    compared: Option<([String; 2], bool, u64, Option<Comparison>)>,
}

impl Default for State {
    fn default() -> Self {
        State { similar: false, share: 0.55, compared: None }
    }
}

/// The most selected pages compared by meaning with every other.
const MOST_SELECTED: usize = 500;

/// The choice of what the tab lists.
pub fn toolbar(shell: &mut Shell, ui: &mut Ui) {
    let name = |similar: bool| tr(if similar { "Semantic Similarity" } else { "Duplicates" });
    let before = shell.duplicates.similar;
    ui.add_space(6.0);
    crate::link_panes::combo(ui, "View", &name(before), 130.0, |ui| {
        for similar in [false, true] {
            if widgets::dropdown_item(ui, similar == before, &name(similar), None).clicked() {
                shell.duplicates.similar = similar;
            }
        }
    });
    if shell.duplicates.similar != before {
        shell.detail_selection.clear();
        shell.detail_table.sort = None;
    }
}

/// Why no page alike in meaning is listed.
pub fn why_none(shell: &mut Shell) -> String {
    crate::main_table::waiting(shell, TabId::Content, FilterId::SemanticallySimilar).unwrap_or_else(|| tr("No semantically similar pages found"))
}

/// Draws the table and the two texts; returns how many duplicates are listed.
pub fn show(shell: &mut Shell, ui: &mut Ui, urls: &[String]) -> usize {
    let rows = rows(shell, urls);
    let area = ui.available_rect_before_wrap();
    let (left, right) = widgets::split(ui, "duplicate_edge", area, &mut shell.duplicates.share, true);
    let shown = table_of(shell, &mut ui.new_child(egui::UiBuilder::new().max_rect(left)), &Rows::Shared(rows.clone()), true);
    ui.painter().vline(right.left(), right.y_range(), Stroke::new(1.0, Theme::c().border));
    let picked: Vec<&Vec<String>> = shell.detail_selection.rows.iter().filter_map(|&r| rows.get(r)).collect();
    let mut side = ui.new_child(egui::UiBuilder::new().max_rect(right));
    match picked.as_slice() {
        [] => placeholder(&mut side, &tr(if shell.duplicates.similar { "No page selected" } else { "No duplicate selected" })),
        [row] => texts(shell, &mut side, [row.first().cloned().unwrap_or_default(), row.get(1).cloned().unwrap_or_default()]),
        _ => placeholder(&mut side, &tr(if shell.duplicates.similar { "Several pages selected" } else { "Several duplicates selected" })),
    }
    shown
}

fn rows(shell: &mut Shell, urls: &[String]) -> Arc<TextRows> {
    let similar = shell.duplicates.similar;
    shell.detail_rows(urls, |d, options| {
        let mut found = match similar {
            true => reports::similar(d, options, urls.get(..MOST_SELECTED).unwrap_or(urls)).rows,
            false => reports::duplicates(d, options, urls, SHOWN).rows,
        };
        found.truncate(SHOWN);
        for row in &mut found {
            if let Some(c) = row.get_mut(3) {
                *c = cell(Column::Indexability, std::mem::take(c));
            }
            if let Some(c) = row.get_mut(4) {
                *c = cell(Column::IndexabilityStatus, std::mem::take(c));
            }
            if let Some(c) = row.get_mut(5) {
                *c = tr(c.as_str());
            }
        }
        found
    })
}

/// The text of both pages, each under its address.
fn texts(shell: &mut Shell, ui: &mut Ui, pages: [String; 2]) {
    let (now, similar) = (shell.session.view_generation(), shell.duplicates.similar);
    if shell.duplicates.compared.as_ref().is_none_or(|(p, s, g, _)| *p != pages || *s != similar || *g != now) {
        let config = shell.session.config();
        // The content that was compared: the rendered page's where there is one.
        let text = |r: &PageRecord| page_text(PageFile::Text, r.rendered_source.is_some(), r, &config).map(|(_, text)| text);
        let [old, new] = shell.session.with_data(|d| pages.each_ref().map(|url| d.get(url).and_then(text)));
        let compared = old.zip(new).map(|(old, new)| if similar { Comparison::beside([&old, &new]) } else { Comparison::of_texts(&old, &new) });
        shell.duplicates.compared = Some((pages.clone(), similar, now, compared));
    }
    let full = ui.available_rect_before_wrap();
    ui.painter().rect_filled(full, 0.0, Theme::c().surface);
    let Some((.., Some(compared))) = &mut shell.duplicates.compared else {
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
