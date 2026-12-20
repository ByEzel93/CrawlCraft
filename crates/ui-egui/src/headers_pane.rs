//! The lower window's HTTP Headers tab: what the crawler sent beside what the server answered.

use crawlcraft_core::PageRecord;
use crawlcraft_core::extraction::Item;
use crawlcraft_core::page::NOT_KEPT;
use crawlcraft_engine::reports::page_headers;
use egui::{Stroke, Ui};

use crate::Shell;
use crate::i18n::tr;
use crate::theme::Theme;
use crate::widgets::{self, DataTable, TableState, placeholder};

pub const HEADERS: [&str; 2] = ["Header Name", "Header Value"];

pub struct State {
    /// The request's share of the width.
    share: f32,
    /// The page whose rows are picked below.
    page: String,
    sides: [(TableState, Option<usize>); 2],
}

impl Default for State {
    fn default() -> Self {
        State { share: 0.45, page: String::new(), sides: Default::default() }
    }
}

/// Draws both tables; returns how many headers they show.
pub fn show(shell: &mut Shell, ui: &mut Ui, r: &PageRecord) -> usize {
    let why = if shell.selected_urls().len() > 1 {
        Some("Multiple URLs selected")
    } else if !r.has(Item::HttpHeaders) {
        Some("HTTP headers weren't kept. Turn them on in Configuration > Crawl > Extraction.")
    } else {
        None
    };
    if let Some(why) = why {
        placeholder(ui, &tr(why));
        return 0;
    }
    let search = shell.lower_searched(shell.lower_place());
    let s = &mut shell.headers;
    if s.page != r.address {
        s.page.clone_from(&r.address);
        s.sides.iter_mut().for_each(|side| side.1 = None);
    }
    let area = ui.available_rect_before_wrap();
    let (left, right) = widgets::split(ui, "headers_edge", area, &mut s.share, true);
    let mut shown = 0;
    for (i, (rect, title)) in [(left, "HTTP Request Headers"), (right, "HTTP Response Headers")].into_iter().enumerate() {
        let Some(state) = s.sides.get_mut(i) else { continue };
        let mut rows = page_headers(r, i == 1);
        rows.retain(|row| search.wants(|col| cell(row, col)));
        widgets::sort_by_column(&mut rows, state.0.sort, cell);
        shown += rows.len();
        let mut side = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        widgets::heading(&mut side, &tr(title));
        table(&mut side, title, &rows, search.on(), state);
    }
    ui.painter().vline(right.left(), right.y_range(), Stroke::new(1.0, Theme::c().border));
    shown
}

fn cell((name, value): &(String, String), col: usize) -> String {
    match col {
        0 => name.clone(),
        _ if value == NOT_KEPT => tr(value),
        _ => value.clone(),
    }
}

fn table(ui: &mut Ui, title: &str, rows: &[(String, String)], searching: bool, (state, picked): &mut (TableState, Option<usize>)) {
    state.ensure(&[180.0, 420.0]);
    let ev = DataTable {
        id: title,
        name: &tr(title),
        headers: &HEADERS.map(tr),
        numeric: &[false, false],
        rows: rows.len(),
        selected: *picked,
        marked: None,
        row_numbers: false,
        chooser: false,
        empty: Some(&tr(if searching { "Nothing matches the search" } else { "No headers found" })),
        tree: None,
        marks: None,
    }
    .show(ui, state, |row, col| rows.get(row).map(|r| cell(r, col)).unwrap_or_default());
    // Sorting puts another row in the picked one's place.
    *picked = ev.clicked_row.or(ev.moved_to).or(ev.secondary_row).or(picked.filter(|_| ev.sort_column.is_none()));
    let Some((resp, (name, value))) = ev.response.as_ref().zip(picked.and_then(|r| rows.get(r))) else { return };
    resp.context_menu(|ui| {
        for (label, text) in [("Copy Header Name", name), ("Copy Header Value", value)] {
            if ui.button(tr(label)).clicked() {
                ui.ctx().copy_text(text.clone());
            }
        }
    });
}
