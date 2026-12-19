//! The right-hand panel: the Overview tree of every tab and filter with counts, the Issues list,
//! site structure and response times, and a chart of the selected element.

use std::collections::HashSet;

use egui::{Align2, Color32, Rect, Sense, Stroke, Ui, pos2, vec2};

use crate::i18n::tr;
use crate::theme::Theme;
use crate::widgets::{
    TabSpec, bold_text, header_background, header_cell, overflow_button, placeholder, row_rule, search_field, tab_strip, triangle_down, triangle_right,
};
use crate::{OverviewTab, Shell};
use crawlcraft_core::extraction::Item;
use crawlcraft_core::{FilterId, Side, TabId};

pub fn show(shell: &mut Shell, ui: &mut Ui) {
    ui.painter().rect_filled(ui.max_rect(), 0.0, Theme::c().background);
    ui.spacing_mut().item_spacing.y = 0.0;
    let shown = shell.overview_tabs();
    let titles: Vec<String> = shown.iter().map(|t| tr(t.title())).collect();
    let specs: Vec<TabSpec<'_>> = shown.iter().zip(&titles).map(|(t, l)| TabSpec { label: l, selected: *t == shell.overview_tab }).collect();
    let (clicked, rest) = tab_strip(ui, "overview_tabs", &specs, true, 28.0);
    if let Some(i) = clicked {
        shell.overview_tab = shown[i];
    }
    let more_resp = overflow_button(ui, rest, true, "more_overview");
    crate::widgets::dropdown(&more_resp, |ui| {
        for t in shown {
            if crate::widgets::dropdown_item(ui, t == shell.overview_tab, &tr(t.title()), None).clicked() {
                shell.overview_tab = t;
            }
        }
    });
    if shell.overview_tab == OverviewTab::Overview {
        search_row(shell, ui);
    }
    match shell.overview_tab {
        OverviewTab::Overview => overview(shell, ui),
        OverviewTab::Issues => crate::issues_pane::show(shell, ui),
        OverviewTab::SiteStructure => depth(shell, ui),
        OverviewTab::ResponseTimes => response_times(shell, ui),
        OverviewTab::Segments => crate::segments_pane::show(shell, ui),
        OverviewTab::Api => crate::api_pane::show(shell, ui),
        OverviewTab::Spelling => crate::proofing_panes::pane(shell, ui),
        OverviewTab::SemanticSearch => placeholder(ui, &tr(crate::widgets::NOT_YET)),
    }
}

struct TreeRow {
    depth: usize,
    label: String,
    urls: Option<usize>,
    percent: Option<f32>,
    group: Option<String>,
    target: Option<(TabId, FilterId)>,
}

fn overview(shell: &mut Shell, ui: &mut Ui) {
    let counts = shell.counts();
    let a = shell.analysis();
    let th = shell.session.config().thresholds;
    let progress = shell.session.progress();
    let collapsed_id = ui.scope_id().with("collapsed");
    let mut collapsed: HashSet<String> = ui.data(|d| d.get_temp(collapsed_id)).unwrap_or_default();
    let scroll_to = follow_main_tab(shell, ui, &mut collapsed);
    if scroll_to {
        ui.data_mut(|d| d.insert_temp(collapsed_id, collapsed.clone()));
    }
    // A search looks in the closed groups too.
    let needle = shell.overview_search.trim().to_lowercase();
    let closed = if needle.is_empty() { collapsed.clone() } else { HashSet::new() };
    let mut rows: Vec<TreeRow> = Vec::new();
    let group = |rows: &mut Vec<TreeRow>, depth: usize, label: String, key: &str| {
        rows.push(TreeRow { depth, label, urls: None, percent: None, group: Some(key.to_string()), target: None });
        !closed.contains(key)
    };
    if group(&mut rows, 0, tr("Summary"), "summary") {
        let total = progress.total.max(1) as f32;
        let internal = counts.internal.max(1) as f32;
        // Indexable and non-indexable are shares of the internal URLs; the rest of the total.
        // The summary shows one decimal, the crawl data two (as the original does).
        let summary = [
            ("Total URLs Encountered", progress.total, total),
            ("Total Internal Blocked by robots.txt", counts.blocked_internal, total),
            ("Total External Blocked by robots.txt", counts.blocked_external, total),
            ("Total URLs Crawled", counts.total, total),
            ("Total Internal URLs", counts.internal, total),
            ("Total External URLs", counts.external, total),
            ("Total Internal Indexable URLs", counts.internal_indexable, internal),
            ("Total Internal Non-Indexable URLs", counts.internal_non_indexable, internal),
        ];
        for (label, n, base) in summary {
            rows.push(TreeRow {
                depth: 1,
                label: tr(label),
                urls: Some(n),
                percent: Some((n as f32 * 1000.0 / base).round() / 10.0),
                group: None,
                target: None,
            });
        }
    }
    if group(&mut rows, 0, tr("Crawl Data"), "crawl_data") {
        for tab in TabId::ALL.into_iter().filter(|t| t.supported()) {
            let key = format!("tab_{}", tab.id());
            rows.push(TreeRow { depth: 1, label: tr(tab.title()), urls: None, percent: None, group: Some(key.clone()), target: Some((tab, FilterId::All)) });
            if closed.contains(&key) {
                continue;
            }
            let all = counts.get(tab, FilterId::All);
            let filters = tab.filters_in(&a);
            let row = |f: FilterId, depth: usize| {
                let n = counts.get(tab, f);
                let pct = if all == 0 { 0.0 } else { n as f32 * 100.0 / all as f32 };
                // No count, rather than 0, while the filter waits for Crawl Analysis.
                let known = a.waits_for(tab, f).is_none();
                TreeRow {
                    depth,
                    label: tr(&f.label_in(tab, &th, &a)),
                    urls: known.then_some(n),
                    percent: known.then_some(pct),
                    group: None,
                    target: Some((tab, f)),
                }
            };
            if tab != TabId::ResponseCodes {
                rows.extend(filters.into_iter().map(|f| row(f, 2)));
                continue;
            }
            // Response Codes: one group for both sides, then one for internal and one for external URLs.
            for side in [None, Some(Side::Internal), Some(Side::External)] {
                let key = format!("response_{}", side.map_or("both", Side::label));
                let label = side.map_or_else(|| tr("Internal & External"), |s| tr(s.label()));
                let first = filters.iter().copied().find(|f| f.response_parts().is_some_and(|p| p.0 == side));
                rows.push(TreeRow { depth: 2, label, urls: None, percent: None, group: Some(key.clone()), target: first.map(|f| (tab, f)) });
                if !closed.contains(&key) {
                    rows.extend(filters.iter().filter(|f| f.response_parts().is_some_and(|p| p.0 == side)).map(|&f| row(f, 3)));
                }
            }
        }
    }
    if !needle.is_empty() {
        let lines: Vec<(usize, bool)> = rows.iter().map(|r| (r.depth, r.label.to_lowercase().contains(&needle))).collect();
        let mut keep = in_tree(&lines).into_iter();
        rows.retain(|_| keep.next().unwrap_or_default());
    }
    let avail = ui.available_rect_before_wrap();
    // Tree and chart share the height about evenly, with a 40 pt gap between them.
    let gap = 40.0;
    let tree_h = ((avail.height() - gap) / 2.0).max(120.0);
    let tree_rect = Rect::from_min_max(avail.min, pos2(avail.max.x, avail.min.y + tree_h));
    let chart_rect = Rect::from_min_max(pos2(avail.min.x, tree_rect.max.y + gap), avail.max);
    let mut toggle: Option<String> = None;
    {
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(tree_rect));
        tree(shell, &mut child, &rows, &closed, &mut toggle, scroll_to);
    }
    if let Some(k) = toggle.filter(|_| needle.is_empty()) {
        let mut c = collapsed.clone();
        if !c.remove(&k) {
            c.insert(k);
        }
        ui.data_mut(|d| d.insert_temp(collapsed_id, c));
    }
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(chart_rect));
    if let Some(title) = chart(shell, &mut child) {
        // The graph's title sits in the grey band between the tree and the graph.
        let band = Rect::from_min_max(pos2(avail.min.x, tree_rect.max.y), pos2(avail.max.x, chart_rect.min.y));
        ui.painter().text(band.center(), Align2::CENTER_CENTER, title, Theme::font(Theme::FONT_CHART_TITLE), Theme::c().text);
    }
    ui.allocate_rect(avail, Sense::hover());
}

/// Which lines of a tree to show for a search, from each line's depth and whether it matches: those
/// that match, with the groups they are in and all that is in them.
fn in_tree(lines: &[(usize, bool)]) -> Vec<bool> {
    let mut keep = vec![false; lines.len()];
    for (i, &(depth, matches)) in lines.iter().enumerate() {
        if !matches {
            continue;
        }
        keep[i] = true;
        keep.iter_mut().zip(lines).skip(i + 1).take_while(|(_, l)| l.0 > depth).for_each(|(k, _)| *k = true);
        let mut above = depth;
        for (k, l) in keep.iter_mut().zip(lines).take(i).rev() {
            if l.0 < above {
                (*k, above) = (true, l.0);
            }
        }
    }
    keep
}

/// The search field and back/forward buttons above the right pane's views.
fn search_row(shell: &mut Shell, ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), Theme::FILTER_BAR_HEIGHT), Sense::hover());
    let row = Rect::from_min_size(pos2(rect.left() + 6.5, rect.top() + Theme::BAR_INSET), vec2(rect.width() - 6.5, Theme::CONTROL_HEIGHT));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(row).layout(egui::Layout::left_to_right(egui::Align::Center)));
    let ui = &mut child;
    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
    search_field(ui, &mut shell.overview_search, 277.0, "overview_search", &tr("Search..."), false);
    ui.add_space(4.0);
    // Back and forward through the selected elements: not available yet, so drawn disabled.
    for (k, label) in [(-1.0_f32, "Back"), (1.0, "Forward")] {
        let (r, resp) = ui.allocate_exact_size(vec2(22.0, Theme::CONTROL_HEIGHT), Sense::hover());
        ui.painter().rect_stroke(r, Theme::radius(), Stroke::new(1.0, Theme::c().border_faint), egui::StrokeKind::Inside);
        let c = r.center();
        let col = Theme::c().border_strong;
        ui.painter().line_segment([c + vec2(-k * 2.0, -4.0), c + vec2(k * 2.0, 0.0)], Stroke::new(1.0, col));
        ui.painter().line_segment([c + vec2(k * 2.0, 0.0), c + vec2(-k * 2.0, 4.0)], Stroke::new(1.0, col));
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, false, tr(label)));
        ui.add_space(2.5);
    }
}

/// "0%" for whole numbers, otherwise up to two decimals.
pub(crate) fn percent(pc: f32) -> String {
    let r = (pc * 100.0).round() / 100.0;
    if r.fract() == 0.0 {
        format!("{r:.0}%")
    } else {
        let s = crate::i18n::decimal(r as f64, 2);
        format!("{}%", s.trim_end_matches('0').trim_end_matches(['.', ',']))
    }
}

/// Keeps the tree on the main table's tab and filter: when they change, that filter's row (the
/// tab's "All" row after a tab click) is selected, its groups opened and it's scrolled into view.
/// Returns whether to scroll.
fn follow_main_tab(shell: &mut Shell, ui: &Ui, collapsed: &mut HashSet<String>) -> bool {
    let want = (shell.tab, shell.filter());
    let key = ui.scope_id().with("followed");
    let last: Option<(TabId, FilterId)> = ui.data(|d| d.get_temp(key)).flatten();
    if last == Some(want) {
        return false;
    }
    ui.ctx().data_mut(|d| d.insert_temp(key, Some(want)));
    if !want.0.supported() || want.0 == TabId::Dashboard {
        return false;
    }
    shell.overview_selected = Some(want);
    collapsed.remove("crawl_data");
    collapsed.remove(&format!("tab_{}", want.0.id()));
    if want.0 == TabId::ResponseCodes
        && let Some((side, _)) = want.1.response_parts()
    {
        collapsed.remove(&format!("response_{}", side.map_or("both", Side::label)));
    }
    true
}

fn tree(shell: &mut Shell, ui: &mut Ui, rows: &[TreeRow], collapsed: &HashSet<String>, toggle: &mut Option<String>, scroll_to: bool) {
    let rect = ui.available_rect_before_wrap();
    ui.painter().rect_filled(rect, 0.0, Theme::c().tree_row);
    let rh = Theme::ROW_HEIGHT;
    let scroll_w = 15.0;
    let col_w = 120.0;
    // Header.
    let header = Rect::from_min_size(rect.min, vec2(rect.width(), Theme::HEADER_HEIGHT));
    let pct_r = header.right() - scroll_w;
    let url_r = pct_r - col_w;
    let label_r = url_r - col_w;
    header_background(ui.painter(), header);
    header_cell(ui.painter(), Rect::from_x_y_ranges(label_r..=url_r, header.y_range()), &tr("URLs"), true, false);
    header_cell(ui.painter(), Rect::from_x_y_ranges(url_r..=pct_r, header.y_range()), &tr("% of Total"), true, false);
    let body = Rect::from_min_max(pos2(rect.left(), header.bottom()), rect.max);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body));
    child.spacing_mut().item_spacing = vec2(0.0, 0.0);
    child.spacing_mut().scroll.bar_width = 10.0;
    egui::ScrollArea::vertical().id_salt("overview_tree").auto_shrink([false, false]).show(&mut child, |ui| {
        for row in rows {
            let (r, resp) = ui.allocate_exact_size(vec2(body.width() - scroll_w, rh), Sense::click());
            // A tab's heading row isn't highlighted: its "All" row stands for it.
            let selected = row.group.is_none() && row.target.is_some() && row.target == shell.overview_selected;
            if selected && scroll_to {
                resp.scroll_to_me(Some(egui::Align::Center));
            }
            let p = ui.painter();
            let fill = if selected {
                Theme::selection_on(Theme::c().tree_row)
            } else if resp.hovered() {
                Theme::row_hover(Theme::c().tree_row)
            } else {
                Theme::c().tree_row
            };
            p.rect_filled(r, 0.0, fill);
            row_rule(p, r);
            let color = Theme::c().text;
            let d = row.depth as f32;
            let label_x = r.left() + 23.0 + 12.0 * d;
            if let Some(g) = &row.group {
                let c = pos2(r.left() + 10.5 + 12.0 * d, r.center().y);
                if collapsed.contains(g) {
                    triangle_right(p, c, 4.0, color);
                } else {
                    triangle_down(p, c, 4.0, color);
                }
                if resp.clicked() && resp.interact_pointer_pos().is_some_and(|pp| pp.x < label_x) {
                    *toggle = Some(g.clone());
                }
            }
            p.with_clip_rect(r.with_max_x(label_r - 4.0)).text(pos2(label_x, r.center().y), Align2::LEFT_CENTER, &row.label, Theme::font(Theme::FONT), color);
            if let Some(n) = row.urls {
                p.text(pos2(url_r - Theme::CELL_PAD, r.center().y), Align2::RIGHT_CENTER, n.to_string(), Theme::font(Theme::FONT), color);
            }
            if let Some(pc) = row.percent {
                p.text(pos2(pct_r - Theme::CELL_PAD, r.center().y), Align2::RIGHT_CENTER, percent(pc), Theme::font(Theme::FONT), color);
            }
            if row.group.is_some() && resp.double_clicked() {
                if let Some(g) = &row.group {
                    *toggle = Some(g.clone());
                }
            } else if resp.clicked()
                && let Some((tab, f)) = row.target
            {
                shell.overview_selected = Some((tab, f));
                shell.select(tab, f);
            }
        }
    });
    ui.painter().rect_stroke(rect, 0.0, Stroke::new(1.0, Theme::c().border_faint), egui::StrokeKind::Inside);
}

/// Draws the graph of the selected element; returns its title (drawn by the caller above it).
fn chart(shell: &mut Shell, ui: &mut Ui) -> Option<String> {
    let rect = ui.available_rect_before_wrap();
    ui.painter().rect_filled(rect, 0.0, Theme::c().chart_area);
    let Some((tab, _)) = shell.overview_selected else {
        // A grey bar-chart picture over the prompt (positions from DESIGN.md, relative to the centre).
        let p = ui.painter();
        let g = Theme::c().chart_glyph;
        let c = rect.center();
        p.rect_filled(Rect::from_min_max(c + vec2(-71.5, -72.5), c + vec2(-62.5, 36.0)), 0.0, g);
        p.rect_filled(Rect::from_min_max(c + vec2(-71.5, 27.5), c + vec2(72.0, 36.0)), 0.0, g);
        for (i, h) in [35.0_f32, 72.0, 53.5, 80.5].iter().enumerate() {
            let x = c.x - 44.5 + i as f32 * 27.0;
            p.rect_filled(Rect::from_min_max(pos2(x, c.y + 17.5 - h), pos2(x + 17.5, c.y + 17.5)), 0.0, g);
        }
        p.text(
            c + vec2(0.0, 76.5),
            Align2::CENTER_CENTER,
            tr("Click on an SEO Element to display a graph."),
            Theme::font(Theme::FONT_EMPTY),
            Theme::c().placeholder_text,
        );
        return None;
    };
    let counts = shell.counts();
    let a = shell.analysis();
    let th = shell.session.config().thresholds;
    // Response Codes graphs only its status classes: its other filters overlap them.
    let graphed: Vec<FilterId> = if tab == TabId::ResponseCodes {
        vec![FilterId::BlockedByRobots, FilterId::NoResponse, FilterId::Success, FilterId::Redirection, FilterId::ClientError, FilterId::ServerError]
    } else if tab == TabId::Accessibility {
        // One bar per conformance level; the rule filters would crowd the graph.
        crawlcraft_core::a11y::Level::ALL.into_iter().map(FilterId::A11yLevel).collect()
    } else {
        tab.filters_in(&a).into_iter().filter(|f| *f != FilterId::All && a.waits_for(tab, *f).is_none()).collect()
    };
    let bars: Vec<(String, usize)> = graphed.iter().map(|&f| (tr(&f.label_in(tab, &th, &a)), counts.get(tab, f))).collect();
    // A slice, a legend line or a bar shows its filter's URLs in the main table.
    let mut pick = |i: usize| {
        if let Some(&f) = graphed.get(i) {
            shell.overview_selected = Some((tab, f));
            shell.select(tab, f);
        }
    };
    let max = bars.iter().map(|b| b.1).max().unwrap_or(0);
    if max == 0 {
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, tr("No data for graph."), Theme::font(Theme::FONT_EMPTY), Theme::c().placeholder_text);
        return None;
    }
    ui.painter().rect_filled(rect, 0.0, Theme::c().chart_data);
    if matches!(tab, TabId::Internal | TabId::External | TabId::ResponseCodes) {
        // These filters split the URLs without overlap, so the graph is a ring of shares.
        let clicked = if tab == TabId::ResponseCodes {
            donut_with(ui, rect, &bars, &|i| Theme::RESPONSE_COLOURS[i % Theme::RESPONSE_COLOURS.len()])
        } else {
            donut(ui, rect, &bars)
        };
        if let Some(i) = clicked {
            pick(i);
        }
        return Some(tr(tab.title()));
    }
    bold_text(ui.painter(), pos2(rect.center().x, rect.top() + 12.0), Align2::CENTER_CENTER, &tr(tab.title()), 12.5, Theme::c().text);
    // The names' column is as wide as the widest name, up to 45% of the graph; a longer name ends
    // in "..." (its line's tooltip gives it whole).
    let font = Theme::font(11.0);
    let widest = bars.iter().map(|(label, _)| ui.painter().layout_no_wrap(label.clone(), font.clone(), Theme::c().text).size().x).fold(0.0, f32::max);
    let names_w = (widest + 16.0).clamp(60.0, rect.width() * 0.45);
    let area = Rect::from_min_max(pos2(rect.left() + names_w, rect.top() + 26.0), pos2(rect.right() - 40.0, rect.bottom() - 8.0));
    let bh = (area.height() / bars.len() as f32).min(18.0);
    for (i, (label, n)) in bars.iter().enumerate() {
        let y = area.top() + i as f32 * bh;
        let w = area.width() * *n as f32 / max as f32;
        let bar = Rect::from_min_size(pos2(area.left(), y + 2.0), vec2(w.max(1.0), bh - 4.0));
        // The whole line (name, bar and count) is the click target.
        let line = Rect::from_min_max(pos2(rect.left(), y), pos2(rect.right(), y + bh));
        let resp = ui.interact(line, ui.scope_id().with(("chart_bar", i)), Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(line, 0.0, Theme::row_hover(Theme::c().chart_data));
        }
        ui.painter().rect_filled(bar, 1.0, Theme::accent());
        let name = format!("{label}: {n}");
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(&name).clicked() {
            pick(i);
        }
        let names = ui.painter().with_clip_rect(Rect::from_min_max(pos2(rect.left(), y), pos2(area.left() - 6.0, y + bh)));
        let shown = crate::widgets::elide_in(&names, label.clone(), names_w - 14.0, &font);
        names.text(pos2(area.left() - 6.0, y + bh / 2.0), Align2::RIGHT_CENTER, shown, font.clone(), Theme::c().text);
        ui.painter().text(pos2(bar.right() + 4.0, y + bh / 2.0), Align2::LEFT_CENTER, n.to_string(), font.clone(), Theme::c().text_muted);
    }
    None
}

/// A ring of shares with a legend box at the left (sizes measured on the original: outer radius
/// 0.446 of the graph height, ring 47/146 of it; first slice from three o'clock, clockwise; only
/// non-empty shares are listed). A slice or legend line under the pointer stands out and shows
/// its count; returns the index (in `parts`) of the one clicked.
pub(crate) fn donut(ui: &mut Ui, rect: Rect, parts: &[(String, usize)]) -> Option<usize> {
    donut_with(ui, rect, parts, &|i| Theme::CHART_SERIES[i % Theme::CHART_SERIES.len()])
}

/// [`donut`] with the colour of each part given.
pub(crate) fn donut_with(ui: &mut Ui, rect: Rect, parts: &[(String, usize)], colour: &dyn Fn(usize) -> Color32) -> Option<usize> {
    let shown: Vec<(usize, &(String, usize))> = parts.iter().enumerate().filter(|(_, p)| p.1 > 0).collect();
    let total: usize = shown.iter().map(|(_, p)| p.1).sum();
    if total == 0 {
        return None;
    }
    let share = |n: usize| format!("{n} ({})", percent(n as f32 * 100.0 / total as f32));
    let mut hovered: Option<usize> = None;
    let mut clicked: Option<usize> = None;
    let p = ui.painter().clone();
    // Legend: 13 pt dots 21 pt apart in a light box, centred on the ring's height.
    let item_h = 21.0;
    let font = Theme::font(Theme::FONT_LEGEND);
    let text_w = shown.iter().map(|(_, (l, _))| p.layout_no_wrap(l.clone(), font.clone(), Theme::c().text).size().x).fold(0.0_f32, f32::max);
    let legend_size = vec2(text_w + 42.0, item_h * shown.len() as f32 + 10.0);
    // A narrow box (a dashboard card) puts the legend under the ring instead of beside it.
    let stacked = rect.width() < legend_size.x * 2.2;
    let legend = if stacked {
        Rect::from_center_size(pos2(rect.center().x, rect.bottom() - legend_size.y / 2.0), legend_size)
    } else {
        Rect::from_center_size(pos2(rect.left() + 5.0 + legend_size.x / 2.0, rect.center().y), legend_size)
    };
    p.rect_filled(legend, Theme::radius(), Theme::c().chart_legend);
    for (k, (i, (label, n))) in shown.iter().enumerate() {
        let y = legend.top() + 5.0 + item_h * (k as f32 + 0.5);
        let line = Rect::from_center_size(pos2(legend.center().x, y), vec2(legend.width() - 4.0, item_h));
        let resp = ui.interact(line, ui.scope_id().with(("donut_legend", rect.min.x as i32, rect.min.y as i32, *i)), Sense::click());
        if resp.hovered() {
            p.rect_filled(line, Theme::radius(), Theme::row_hover(Theme::c().chart_legend));
            hovered = Some(*i);
        }
        p.circle_filled(pos2(legend.left() + 13.5, y), 6.5, colour(*i));
        p.text(pos2(legend.left() + 27.0, y), Align2::LEFT_CENTER, label, font.clone(), Theme::c().text);
        let name = format!("{label}: {}", share(*n));
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(&name).clicked() {
            clicked = Some(*i);
        }
    }
    let (outer, c) = if stacked {
        let room = Rect::from_min_max(rect.min, pos2(rect.right(), legend.top() - 8.0));
        let outer = (room.height().min(room.width()) * 0.46).max(10.0);
        (outer, room.center())
    } else {
        let room = Rect::from_min_max(pos2(legend.right() + 10.0, rect.top()), rect.max);
        let outer = (rect.height() * 0.446).min(room.width() * 0.45);
        let c = pos2(rect.left() + rect.width() * 0.577, rect.center().y).max(pos2(room.left() + outer, rect.top()));
        (outer, pos2(c.x, rect.center().y))
    };
    let inner = outer * (99.0 / 146.0);
    // Which slice the pointer is on: between the circles, by its angle from three o'clock.
    let ring = Rect::from_center_size(c, vec2(outer * 2.0, outer * 2.0));
    let ring_resp = ui.interact(ring, ui.scope_id().with(("donut_ring", rect.min.x as i32, rect.min.y as i32)), Sense::click());
    let sizes: Vec<(usize, usize)> = shown.iter().map(|(i, (_, n))| (*i, *n)).collect();
    let on_slice = ring_resp.hover_pos().and_then(|pos| slice_at(pos - c, inner, outer, &sizes));
    if let Some(i) = on_slice {
        hovered = Some(i);
        if let Some((label, n)) = parts.get(i) {
            let tip = format!("{label}: {}", share(*n));
            let ring_resp = ring_resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tip);
            if ring_resp.clicked() {
                clicked = Some(i);
            }
        }
    }
    let mut start = 0.0_f32;
    let mut edges = Vec::new();
    for (i, (_, n)) in &shown {
        // The slice under the pointer (or whose legend line is) grows a little.
        let outer = if hovered == Some(*i) { outer + 5.0 } else { outer };
        let sweep = std::f32::consts::TAU * *n as f32 / total as f32;
        let steps = ((sweep / 0.02).ceil() as usize).max(2);
        let mut mesh = egui::Mesh::default();
        for s in 0..=steps {
            let a = start + sweep * s as f32 / steps as f32;
            let (sin, cos) = a.sin_cos();
            mesh.colored_vertex(c + vec2(cos, sin) * outer, colour(*i));
            mesh.colored_vertex(c + vec2(cos, sin) * inner, colour(*i));
            if s > 0 {
                let b = (2 * s) as u32;
                mesh.add_triangle(b - 2, b - 1, b);
                mesh.add_triangle(b - 1, b + 1, b);
            }
        }
        p.add(egui::Shape::mesh(mesh));
        edges.push(start);
        start += sweep;
    }
    if shown.len() > 1 {
        for a in edges {
            let (sin, cos) = a.sin_cos();
            p.line_segment([c + vec2(cos, sin) * (inner - 1.0), c + vec2(cos, sin) * (outer + 6.0)], Stroke::new(2.0, Theme::c().chart_data));
        }
    }
    clicked
}

/// The slice of a ring under a point `d` from its centre: `slices` are (index, size) from three
/// o'clock clockwise (screen y grows downward), drawn between radii `inner` and `outer`.
fn slice_at(d: egui::Vec2, inner: f32, outer: f32, slices: &[(usize, usize)]) -> Option<usize> {
    let total: usize = slices.iter().map(|s| s.1).sum();
    if total == 0 || d.length() < inner || d.length() > outer {
        return None;
    }
    let angle = d.y.atan2(d.x).rem_euclid(std::f32::consts::TAU);
    let mut start = 0.0_f32;
    slices.iter().find_map(|&(i, n)| {
        let end = start + std::f32::consts::TAU * n as f32 / total as f32;
        let hit = angle >= start && angle < end;
        start = end;
        hit.then_some(i)
    })
}

fn bars_table(ui: &mut Ui, title: &str, rows: &[(String, usize)]) {
    let rect = ui.available_rect_before_wrap();
    ui.painter().rect_filled(rect, 0.0, Theme::c().surface);
    let total: usize = rows.iter().map(|r| r.1).sum();
    let max = rows.iter().map(|r| r.1).max().unwrap_or(0).max(1);
    bold_text(ui.painter(), pos2(rect.left() + 12.0, rect.top() + 14.0), Align2::LEFT_CENTER, title, 12.5, Theme::c().text);
    if total == 0 {
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, tr("No data for graph."), Theme::font(13.0), Theme::c().placeholder_text);
        return;
    }
    let mut y = rect.top() + 34.0;
    for (label, n) in rows {
        ui.painter().text(pos2(rect.left() + 12.0, y), Align2::LEFT_CENTER, label, Theme::font(Theme::FONT), Theme::c().text);
        let bar_x = rect.left() + 120.0;
        let w = (rect.width() - 230.0).max(40.0) * *n as f32 / max as f32;
        ui.painter().rect_filled(Rect::from_min_size(pos2(bar_x, y - 7.0), vec2(w.max(1.0), 14.0)), 1.0, Theme::accent());
        ui.painter().text(pos2(rect.right() - 12.0, y), Align2::RIGHT_CENTER, bar_share(*n, total), Theme::font(Theme::FONT), Theme::c().text_muted);
        y += 22.0;
    }
}

/// A bar's count and its share of the bars, with the interface language's decimal mark.
fn bar_share(n: usize, total: usize) -> String {
    let share = crate::i18n::decimal(f64::from(n as f32 * 100.0 / total as f32), 1);
    format!("{n}  ({share}%)")
}

/// Internal HTML pages by crawl depth (0 to 9, then 10+).
pub(crate) fn depth_buckets(shell: &mut Shell) -> Vec<(String, usize)> {
    let mut buckets: Vec<(String, usize)> = (0..=9).map(|d| (format!("{} {d}", tr("Depth")), 0)).collect();
    buckets.push((tr("Depth 10+"), 0));
    let a = shell.analysis();
    shell.session.with_data(|d| {
        for r in d.records.iter().filter(|r| r.internal && r.is_html() && a.picked(r)) {
            let i = (r.crawl_depth as usize).min(10);
            buckets[i].1 += 1;
        }
    });
    buckets
}

/// Internal HTML pages by response time, in one-second steps.
pub(crate) fn response_buckets(shell: &mut Shell) -> Vec<(String, usize)> {
    let edges = [(0, 1000, "0 - 1s"), (1000, 2000, "1 - 2s"), (2000, 3000, "2 - 3s"), (3000, 4000, "3 - 4s"), (4000, 5000, "4 - 5s"), (5000, u64::MAX, "5s +")];
    let mut buckets: Vec<(String, usize)> = edges.iter().map(|e| (e.2.to_string(), 0)).collect();
    let a = shell.analysis();
    shell.session.with_data(|d| {
        for r in d.records.iter().filter(|r| r.internal && r.is_html() && r.status_code > 0 && r.has(Item::ResponseTime) && a.picked(r)) {
            if let Some(i) = edges.iter().position(|e| r.response_time_ms >= e.0 && r.response_time_ms < e.1) {
                buckets[i].1 += 1;
            }
        }
    });
    buckets
}

fn depth(shell: &mut Shell, ui: &mut Ui) {
    let buckets = depth_buckets(shell);
    bars_table(ui, &tr("Crawl Depth"), &buckets);
}

fn response_times(shell: &mut Shell, ui: &mut Ui) {
    let buckets = response_buckets(shell);
    bars_table(ui, &tr("Response Times (Internal HTML)"), &buckets);
}

#[cfg(test)]
mod tests {
    use super::{in_tree, slice_at};
    use egui::vec2;

    #[test]
    fn a_search_shows_matches_in_their_groups_and_all_of_a_matching_group() {
        // Summary > a; Crawl Data > Titles (matches) > x, y; H1 > z (matches), w.
        let lines = [(0, false), (1, false), (0, false), (1, true), (2, false), (2, false), (1, false), (2, true), (2, false)];
        assert_eq!(in_tree(&lines), [false, false, true, true, true, true, true, true, false]);
    }

    #[test]
    fn a_bar_share_uses_the_interface_decimal_mark() {
        let previous = crate::i18n::language();
        crate::i18n::set_language(crate::i18n::Lang::Turkish);
        let label = super::bar_share(1, 8);
        crate::i18n::set_language(previous);
        assert!(label.contains("12,5%"), "{label}");
        assert!(!label.contains("12.5%"), "{label}");
    }

    #[test]
    fn a_point_on_the_ring_finds_the_slice_drawn_there() {
        // A quarter from three to six o'clock, then three quarters back round to three o'clock.
        let slices = [(4, 1), (7, 3)];
        let at = |x: f32, y: f32| slice_at(vec2(x, y), 50.0, 100.0, &slices);
        assert_eq!(at(55.0, 55.0), Some(4), "between three and six o'clock (screen y grows down)");
        assert_eq!(at(-75.0, 0.0), Some(7), "nine o'clock");
        assert_eq!(at(0.0, -75.0), Some(7), "twelve o'clock");
        assert_eq!(at(10.0, 10.0), None, "inside the hole");
        assert_eq!(at(120.0, 0.0), None, "outside the ring");
    }
}
