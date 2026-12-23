//! The right-hand panel's Segments tab: a list of views, a table of the segments' counts and a
//! graph of the same counts.

use std::sync::Arc;

use egui::{Align2, Color32, Rect, Sense, Stroke, Ui, pos2, vec2};

use crate::Shell;
use crate::config_window::Page;
use crate::i18n::tr;
use crate::theme::Theme;
use crate::widgets::{DataTable, Glyph, TableState, light_button};
use crawlcraft_core::Analysis;
use crawlcraft_core::segments::Pick;
use crawlcraft_engine::issues::IssueChanges;
use crawlcraft_engine::segments::{self, Row, View};

/// The tab's choices and its last counts, kept between frames.
#[derive(Default)]
pub struct SegmentsView {
    pub view: View,
    tables: std::collections::HashMap<View, TableState>,
    /// The counts, and the data generation and issue changes they were worked out from.
    rows: Option<(u64, IssueChanges, Arc<Vec<Row>>)>,
}

/// The segments' counts, worked out again when the results, the segments or the issues'
/// settings change.
pub fn rows(shell: &mut Shell) -> Arc<Vec<Row>> {
    let g = shell.session.view_generation();
    let config = shell.session.config();
    if let Some((at, changes, rows)) = &shell.segments_view.rows
        && *at == g
        && *changes == config.issue_changes
    {
        return rows.clone();
    }
    let a = shell.analysis();
    let rows = Arc::new(shell.session.with_data(|d| segments::rows(&d.records, &a, &config)));
    shell.segments_view.rows = Some((g, config.issue_changes, rows.clone()));
    rows
}

/// The row's name as shown: the two fixed rows are translated, a person's own names aren't.
fn name(r: &Row) -> String {
    if r.colour.is_some() { r.name.clone() } else { tr(&r.name) }
}

/// A choice of segment as shown.
pub fn pick_name(a: &Analysis, pick: Pick) -> String {
    match pick {
        Pick::All => tr(Pick::ALL_NAME),
        Pick::Unsegmented => tr(Pick::NONE_NAME),
        Pick::One(i) => a.segments.get(usize::from(i)).map(|s| s.name.clone()).unwrap_or_default(),
    }
}

pub fn pick_colour(a: &Analysis, pick: Pick) -> Option<Color32> {
    let Pick::One(i) = pick else { return None };
    a.segments.get(usize::from(i)).map(|s| crate::segments_window::colour(s.colour))
}

/// The segments a URL is in, as the tags of a table cell.
pub fn tags(a: &Analysis, url: &str) -> Vec<(String, Color32)> {
    let of = a.segments_of(url).iter().filter_map(|&i| a.segments.get(usize::from(i)));
    of.map(|s| (s.name.clone(), crate::segments_window::colour(s.colour))).collect()
}

/// The strip of controls at the top of a side tab, or of a part of one.
pub fn bar(ui: &mut Ui) -> Ui {
    let bar = ui.allocate_exact_size(vec2(ui.available_width(), Theme::FILTER_BAR_HEIGHT), Sense::hover()).0;
    let row = Rect::from_min_size(pos2(bar.left() + 6.5, bar.top() + Theme::BAR_INSET), vec2(bar.width() - 13.0, Theme::CONTROL_HEIGHT));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(row).layout(egui::Layout::left_to_right(egui::Align::Center)));
    child.spacing_mut().item_spacing = vec2(6.0, 0.0);
    child
}

pub fn show(shell: &mut Shell, ui: &mut Ui) {
    let rows = rows(shell);
    let view = shell.segments_view.view;
    // The bar: which counts, Export, and the way to the settings.
    let mut child = bar(ui);
    egui::ComboBox::from_id_salt("segments_view").width(150.0).selected_text(tr(view.label())).show_ui(&mut child, |ui| {
        for v in View::ALL {
            if crate::widgets::dropdown_item(ui, v == view, &tr(v.label()), None).clicked() {
                shell.segments_view.view = v;
            }
        }
    });
    if light_button(&mut child, &tr("Export"), 94.5, Glyph::Upload, !rows.is_empty())
        .on_hover_text(tr("Export this table to a CSV file in Downloads"))
        .clicked()
    {
        let path = shell.table_path(&format!("segments_{}", view.id()));
        shell.run(crawlcraft_engine::Command::ExportSegments(view, path));
    }
    if light_button(&mut child, &tr("Configure"), 110.0, Glyph::Sliders, true).clicked() {
        crate::config_window::open(shell, Page::Segments);
    }

    let area = ui.available_rect_before_wrap();
    let table_rect = Rect::from_min_max(pos2(area.left() + 6.5, area.top()), pos2(area.right() - 6.5, area.top() + area.height() * 0.5));
    let headers: Vec<String> = ["Segment", "URLs"].into_iter().chain(view.columns()).map(tr).collect();
    let numeric: Vec<bool> = (0..headers.len()).map(|i| i > 0).collect();
    let widths: Vec<f32> = (0..headers.len()).map(|i| if i == 0 { 160.0 } else { 90.0 }).collect();
    let mut state = shell.segments_view.tables.remove(&view).unwrap_or_default();
    state.ensure(&widths);
    let mut order: Vec<usize> = (0..rows.len()).collect();
    if let Some((col, asc)) = state.sort {
        let number = |i: usize| rows.get(i).and_then(|r| r.cells(view).get(col)?.parse::<f64>().ok()).unwrap_or(0.0);
        // Each name is lowercased once, not once per comparison.
        let lower: Vec<String> = if col == 0 { rows.iter().map(|r| name(r).to_lowercase()).collect() } else { Vec::new() };
        order.sort_by(|&x, &y| {
            let o = if col == 0 { lower.get(x).cmp(&lower.get(y)) } else { number(x).total_cmp(&number(y)) };
            if asc { o } else { o.reverse() }
        });
    }
    let empty = tr("No segments yet.");
    let mut table = ui.new_child(egui::UiBuilder::new().max_rect(table_rect));
    let current = shell.session.pick();
    let pick_at = |i: usize| match i {
        0 => Pick::All,
        1 => Pick::Unsegmented,
        i => Pick::One((i - 2) as u8),
    };
    let ev = DataTable {
        id: "segments",
        name: &tr("Segments"),
        headers: &headers,
        numeric: &numeric,
        rows: rows.len(),
        selected: order.iter().position(|&i| pick_at(i) == current),
        marked: None,
        row_numbers: false,
        chooser: false,
        empty: Some(&empty),
        tree: None,
        marks: None,
    }
    .show(&mut table, &mut state, |r, c| {
        let Some(row) = order.get(r).and_then(|&i| rows.get(i)) else { return String::new() };
        match c {
            0 => name(row),
            2 if view == View::Overview => crate::i18n::decimal(row.percent, 2),
            _ => row.cells(view).get(c).cloned().unwrap_or_default(),
        }
    });
    shell.segments_view.tables.insert(view, state);
    if let Some(&i) = ev.clicked_row.or(ev.moved_to).and_then(|r| order.get(r)) {
        shell.run(crawlcraft_engine::Command::ShowSegment(pick_at(i)));
    }
    ui.painter().rect_stroke(table_rect, 0.0, Stroke::new(1.0, Theme::c().border_faint), egui::StrokeKind::Outside);
    if !rows.is_empty() {
        let chart = Rect::from_min_max(pos2(area.left() + 12.0, table_rect.bottom() + 12.0), area.right_bottom() - vec2(12.0, 8.0));
        graph(ui, chart, &rows, view);
    }
    ui.allocate_rect(area, Sense::hover());
}

/// Colours for the parts of a bar, from good to bad where the view has such an order.
fn parts(view: View) -> Vec<Color32> {
    let (good, muted) = (Theme::accent(), Theme::c().text_muted);
    let (low, mid, high) = (Color32::from_rgb(0x2f, 0x7e, 0xd8), Color32::from_rgb(0xe6, 0x9a, 0x22), Color32::from_rgb(0xd9, 0x4f, 0x45));
    match view {
        View::Overview => vec![],
        // Only the three kinds: the priorities count the same URLs again.
        View::Issues => vec![high, mid, low],
        View::IndexabilityStatus => vec![
            good,
            low,
            Color32::from_rgb(0x7a, 0x5c, 0xc9),
            muted,
            Color32::from_rgb(0x1f, 0x9e, 0xb5),
            mid,
            high,
            high.gamma_multiply(0.6),
            low.gamma_multiply(0.6),
            good.gamma_multiply(0.6),
        ],
        View::ResponseCodes => vec![good, low, mid, high, muted, Color32::from_rgb(0x7a, 0x5c, 0xc9)],
        View::CrawlDepth => (0..11).map(|i| good.gamma_multiply(1.0 - i as f32 * 0.075)).collect(),
    }
}

/// A bar for each segment: its URLs in its colour, or its counts next to each other.
pub fn graph(ui: &mut Ui, rect: Rect, rows: &[Row], view: View) {
    let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let font = Theme::font(Theme::FONT_SMALL);
    let colours = parts(view);
    let mut top = rect.top();
    // What the colours mean.
    let names = view.columns();
    let mut x = rect.left();
    for (c, n) in colours.iter().zip(names) {
        let text = p.layout_no_wrap(tr(n), font.clone(), Theme::c().text);
        if x + text.size().x + 24.0 > rect.right() && x > rect.left() {
            x = rect.left();
            top += 16.0;
        }
        p.rect_filled(Rect::from_min_size(pos2(x, top + 2.0), vec2(10.0, 10.0)), 2.0, *c);
        let w = text.size().x;
        p.galley(pos2(x + 14.0, top), text, Theme::c().text);
        x += w + 26.0;
    }
    if !colours.is_empty() {
        top += 22.0;
    }
    let shown = rows.get(1..).unwrap_or_default();
    let values: Vec<Vec<usize>> =
        shown.iter().map(|r| if colours.is_empty() { vec![r.urls] } else { r.counts(view).into_iter().take(colours.len()).collect() }).collect();
    let max = values.iter().map(|v| v.iter().sum::<usize>()).max().unwrap_or(0).max(1);
    let label_w = (rect.width() * 0.32).min(150.0);
    let room = (rect.width() - label_w - 56.0).max(20.0);
    for (r, v) in shown.iter().zip(&values) {
        if top + 16.0 > rect.bottom() {
            break;
        }
        let y = top + 8.0;
        p.with_clip_rect(Rect::from_min_max(pos2(rect.left(), top), pos2(rect.left() + label_w - 6.0, top + 18.0))).text(
            pos2(rect.left(), y),
            Align2::LEFT_CENTER,
            name(r),
            font.clone(),
            Theme::c().text,
        );
        let mut x = rect.left() + label_w;
        for (i, n) in v.iter().enumerate() {
            let w = room * *n as f32 / max as f32;
            let c = colours.get(i).copied().unwrap_or_else(|| r.colour.map_or(Theme::c().text_muted, crate::segments_window::colour));
            p.rect_filled(Rect::from_min_size(pos2(x, top + 1.0), vec2(w, 14.0)), 0.0, c);
            x += w;
        }
        // A URL can have an issue and a warning: their sum would say more URLs than there are.
        if view != View::Issues {
            p.text(pos2(x + 6.0, y), Align2::LEFT_CENTER, v.iter().sum::<usize>().to_string(), font.clone(), Theme::c().text_muted);
        }
        top += 20.0;
    }
}
