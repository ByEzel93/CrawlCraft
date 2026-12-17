//! The main area: the tab strip, the filter bar and the table of URLs.

use egui::{Align2, Rect, Sense, Stroke, Ui, pos2, vec2};

use crate::Shell;
use crate::i18n::tr;
use crate::theme::Theme;
use crate::widgets::{
    DataTable, Glyph, TabSpec, check_menu, glyph, light_button, overflow_button, placeholder, search_field, separator, tab_strip, triangle_down,
};
use crawlcraft_core::TabId;
use crawlcraft_engine::Command;

pub fn show(shell: &mut Shell, ui: &mut Ui) {
    ui.painter().rect_filled(ui.max_rect(), 0.0, Theme::BACKGROUND);
    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
    let shown: Vec<TabId> = TabId::ALL.into_iter().filter(|t| !shell.hidden_tabs.contains(t)).collect();
    let titles: Vec<String> = shown.iter().map(|t| tr(t.title())).collect();
    let specs: Vec<TabSpec<'_>> = shown.iter().zip(&titles).map(|(t, l)| TabSpec { label: l, selected: *t == shell.tab }).collect();
    let (clicked, rest) = tab_strip(ui, "main_tabs", &specs, true, 28.0);
    if let Some(i) = clicked {
        shell.tab = shown[i];
    }
    // Overflow: every tab with a tick; unticking one takes it out of the strip.
    let more_resp = overflow_button(ui, rest, true, "more_tabs");
    let items: Vec<(String, bool)> = TabId::ALL.iter().map(|t| (tr(t.title()), !shell.hidden_tabs.contains(t))).collect();
    if let Some(i) = check_menu(&more_resp, &items) {
        let t = TabId::ALL[i];
        // The last ticked tab stays: the strip is never empty.
        if !shell.hidden_tabs.remove(&t) && shown.len() > 1 {
            shell.hidden_tabs.insert(t);
            if shell.tab == t
                && let Some(first) = TabId::ALL.into_iter().find(|x| !shell.hidden_tabs.contains(x))
            {
                shell.tab = first;
            }
        }
    }
    if shell.tab == TabId::Dashboard {
        crate::dashboard::show(shell, ui);
        return;
    }
    filter_bar(shell, ui);
    if !shell.tab.supported() {
        placeholder(ui, &tr("This tab isn't available in this version yet."));
        return;
    }
    table(shell, ui);
}

fn filter_bar(shell: &mut Shell, ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), Theme::FILTER_BAR_HEIGHT), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, Theme::BACKGROUND);
    let row = Rect::from_min_max(pos2(rect.left() + 8.5, rect.top() + 6.0), pos2(rect.right() - 7.0, rect.top() + 6.0 + Theme::CONTROL_HEIGHT));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(row).layout(egui::Layout::left_to_right(egui::Align::Center)));
    let ui = &mut child;
    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
    let th = shell.session.config().thresholds;
    let tab = shell.tab;
    let current = shell.filter();
    let counts = shell.counts();
    let a = shell.analysis();
    // Filter drop-down.
    let label = tr(&current.label_in(tab, &th, &a));
    let (r, resp) = ui.allocate_exact_size(vec2(142.5, Theme::CONTROL_HEIGHT), Sense::click());
    let fill = if resp.hovered() { Theme::CONTROL_HOVER } else { Theme::CONTROL };
    ui.painter().rect_filled(r, Theme::radius(), fill);
    ui.painter().rect_stroke(r, Theme::radius(), Stroke::new(1.0, Theme::CONTROL_BORDER), egui::StrokeKind::Inside);
    glyph(ui.painter(), Glyph::Funnel, pos2(r.left() + 13.0, r.center().y), egui::Color32::BLACK);
    ui.painter().with_clip_rect(r.shrink(1.0).with_max_x(r.right() - 22.0)).text(
        pos2(r.left() + 29.0, r.center().y),
        Align2::LEFT_CENTER,
        &label,
        Theme::font(Theme::FONT),
        Theme::TEXT_TAB,
    );
    triangle_down(ui.painter(), pos2(r.right() - 12.0, r.center().y), 4.5, egui::Color32::from_rgb(0x55, 0x55, 0x55));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, format!("{} {label}", tr("Filter:"))));
    egui::Popup::menu(&resp).show(|ui| {
        for f in tab.filters_in(&a) {
            let label = tr(&f.label_in(tab, &th, &a));
            let text = if tab.supported() { format!("{label}  ({})", counts.get(tab, f)) } else { label };
            if ui.selectable_label(f == current, text).clicked() {
                shell.select(tab, f);
            }
        }
    });
    ui.add_space(5.0);
    separator(ui, 26.0);
    ui.add_space(5.0);
    // View toggles: the list is the only view this version has; the tree view isn't available.
    let (lr, _) = ui.allocate_exact_size(vec2(31.5, Theme::CONTROL_HEIGHT), Sense::hover());
    ui.painter().rect_filled(lr, Theme::radius(), Theme::ACCENT);
    glyph(ui.painter(), Glyph::List, lr.center(), egui::Color32::WHITE);
    ui.add_space(3.5);
    let (tr_rect, tree_resp) = ui.allocate_exact_size(vec2(31.5, Theme::CONTROL_HEIGHT), Sense::hover());
    ui.painter().rect_filled(tr_rect, Theme::radius(), Theme::CONTROL);
    ui.painter().rect_stroke(tr_rect, Theme::radius(), Stroke::new(1.0, Theme::CONTROL_BORDER), egui::StrokeKind::Inside);
    glyph(ui.painter(), Glyph::Hierarchy, tr_rect.center(), egui::Color32::BLACK);
    tree_resp.on_hover_text(tr("The tree view isn't available in this version yet."));
    ui.add_space(5.0);
    separator(ui, 26.0);
    ui.add_space(5.0);
    let has_rows = counts.get(tab, current) > 0;
    let export = light_button(ui, &tr("Export"), 94.5, Glyph::Upload, has_rows);
    if export.on_hover_text(tr("Export this tab and filter to a CSV file in Downloads")).clicked() {
        let dir = std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join("Downloads")).unwrap_or_else(std::env::temp_dir);
        let path = dir.join(format!("{}_{}.csv", tab.id(), current.label_in(tab, &th, &a).to_lowercase().replace([' ', '(', ')', '/'], "_")));
        shell.run(Command::ExportCsv { tab, filter: current, path });
    }
    ui.add_space(11.0);
    let w = ui.available_width();
    search_field(ui, &mut shell.search, w, "main_search", &tr("Search..."), true, true);
}

fn table(shell: &mut Shell, ui: &mut Ui) {
    let tab = shell.tab;
    let a = shell.analysis();
    let cols = tab.columns_in(&a);
    let headers: Vec<String> = cols.iter().map(|c| tr(&c.header_in(&a))).collect();
    let numeric: Vec<bool> = cols.iter().map(|c| c.numeric()).collect();
    let widths: Vec<f32> = cols.iter().map(|c| c.width()).collect();
    let rows = shell.visible_rows();
    let selected = shell.selected_url.clone();
    let selected_row = selected.as_ref().and_then(|u| shell.session.with_data(|d| d.index.get(u).copied())).and_then(|i| rows.iter().position(|&r| r == i));
    let status_h = Theme::TABLE_STATUS_HEIGHT;
    let empty = tr("No data");
    let area = ui.available_rect_before_wrap();
    // The table sits inside a 1 pt accent frame (the focused table in the original).
    let frame = area.with_max_y(area.max.y - status_h).with_min_x(area.min.x + 1.0);
    let table_rect = frame.shrink(1.0);
    let mut state = shell.tables.remove(&tab).unwrap_or_default();
    state.ensure(&widths);
    let ev = {
        let session = &shell.session;
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(table_rect));
        session.with_data(|d| {
            DataTable {
                id: tab.id(),
                headers: &headers,
                numeric: &numeric,
                rows: rows.len(),
                selected: selected_row,
                row_numbers: true,
                chooser: true,
                empty: Some(&empty),
            }
            .show(&mut child, &mut state, |row, col| {
                rows.get(row).and_then(|&i| d.records.get(i)).and_then(|r| cols.get(col).map(|c| crate::i18n::cell(*c, c.value(r, &a)))).unwrap_or_default()
            })
        })
    };
    shell.tables.insert(tab, state);
    ui.painter().rect_stroke(frame, 0.0, Stroke::new(1.0, Theme::ACCENT), egui::StrokeKind::Inside);
    if let Some(row) = ev.clicked_row
        && let Some(&i) = rows.get(row)
    {
        shell.selected_url = shell.session.with_data(|d| d.records.get(i).map(|r| r.address.clone()));
    }
    if let Some(row) = ev.double_clicked_row
        && let Some(url) = rows.get(row).and_then(|&i| shell.session.with_data(|d| d.records.get(i).map(|r| r.address.clone())))
    {
        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
    }
    // Table status line.
    let line = Rect::from_min_max(pos2(area.left(), frame.bottom()), pos2(area.right(), frame.bottom() + status_h));
    ui.painter().rect_filled(line, 0.0, Theme::WHITE);
    let sel = usize::from(selected_row.is_some());
    ui.painter().text(
        pos2(line.right() - 8.0, line.center().y),
        Align2::RIGHT_CENTER,
        {
            // The share of the tab's URLs the filter shows, as the original adds it.
            let all = shell.counts().get(shell.tab, crawlcraft_core::FilterId::All);
            let pct = if all == 0 { 0.0 } else { rows.len() as f64 * 100.0 / all as f64 };
            format!("{} {}  {} {} ({}%)", tr("Selected Cells:"), sel * cols.len(), tr("Filter Total:"), rows.len(), crate::i18n::decimal(pct, 2))
        },
        Theme::font(Theme::FONT),
        Theme::TEXT,
    );
    ui.allocate_rect(ui.available_rect_before_wrap(), Sense::hover());
}
