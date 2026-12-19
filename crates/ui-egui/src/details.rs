//! The lower window: details of the selected URL, with its tabs along the bottom edge.

use crawlcraft_core::structured::{Problem, Severity};
use egui::{Align2, Rect, Sense, Stroke, Ui, pos2, vec2};

use crate::i18n::tr;
use crate::theme::Theme;
use crate::widgets::{DataTable, Glyph, TabSpec, TableState, light_button, overflow_button, placeholder, search_field, tab_strip};
use crate::{DetailTab, Shell};
use crawlcraft_core::{AnalysisOptions, Duplicate, PageRecord, TabId, Thresholds, pixels};
use crawlcraft_engine::proofing::OnPage;
use crawlcraft_engine::reports::Report;
use crawlcraft_engine::{Command, LINK_HEADERS, LinkRow, LinkTable};

pub fn show(shell: &mut Shell, ui: &mut Ui) {
    ui.painter().rect_filled(ui.max_rect(), 0.0, Theme::c().background);
    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
    let full = ui.available_rect_before_wrap();
    let strip_h = Theme::TAB_HEIGHT + 4.0;
    let bar_h = Theme::FILTER_BAR_HEIGHT;
    let status_h = Theme::TABLE_STATUS_HEIGHT;
    let bar = Rect::from_min_size(full.min, vec2(full.width(), bar_h));
    let content = Rect::from_min_max(pos2(full.min.x, bar.bottom()), pos2(full.max.x, full.max.y - strip_h - status_h));
    let status = Rect::from_min_max(pos2(full.min.x, content.bottom()), pos2(full.max.x, content.bottom() + status_h));
    let strip = Rect::from_min_max(pos2(full.min.x, status.bottom()), full.max);
    {
        let mut child =
            ui.new_child(egui::UiBuilder::new().max_rect(bar.shrink2(vec2(8.5, Theme::BAR_INSET))).layout(egui::Layout::left_to_right(egui::Align::Center)));
        toolbar(shell, &mut child);
    }
    ui.painter().line_segment([pos2(content.left(), content.top() - 0.5), pos2(content.right(), content.top() - 0.5)], Stroke::new(1.0, Theme::c().border));
    let shown = {
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(content));
        body(shell, &mut child)
    };
    ui.painter().rect_filled(status, 0.0, Theme::c().surface);
    ui.painter().line_segment([pos2(status.left(), status.top() + 0.5), pos2(status.right(), status.top() + 0.5)], Stroke::new(1.0, Theme::c().border));
    ui.painter().text(
        pos2(status.right() - 8.0, status.center().y),
        Align2::RIGHT_CENTER,
        format!("{} {}  {} {shown}", tr("Selected Cells:"), shell.detail_selection.rows.len(), tr("Total:")),
        Theme::font(Theme::FONT),
        Theme::c().text,
    );
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(strip));
    let shown = shell.detail_tabs();
    let titles: Vec<String> = shown.iter().map(|t| tr(t.title())).collect();
    let specs: Vec<TabSpec<'_>> = shown.iter().zip(&titles).map(|(t, l)| TabSpec { label: l, selected: *t == shell.detail_tab }).collect();
    let (clicked, rest) = tab_strip(&mut child, "detail_tabs", &specs, false, 28.0);
    if let Some(i) = clicked {
        shell.detail_tab = shown[i];
    }
    let more = overflow_button(&mut child, rest, false, "more_detail_tabs");
    crate::widgets::dropdown(&more, |ui| {
        for t in shown {
            if crate::widgets::dropdown_item(ui, t == shell.detail_tab, &tr(t.title()), None).clicked() {
                shell.detail_tab = t;
            }
        }
    });
    ui.allocate_rect(full, Sense::hover());
}

/// Export on the left and the search field over the right half, as above the main table.
fn toolbar(shell: &mut Shell, ui: &mut Ui) {
    let urls = shell.selected_urls();
    let table = link_table(shell.detail_tab);
    let language = shell.detail_tab == DetailTab::SpellingDetails;
    let exportable = !urls.is_empty() && (table.is_some() || language || shell.detail_tab == DetailTab::UrlDetails);
    let tip = if urls.is_empty() {
        tr("No URL selected")
    } else if exportable {
        tr("Export this table for the selected URLs to a CSV file in Downloads")
    } else {
        tr("Exporting this table isn't available in this version yet.")
    };
    if light_button(ui, &tr("Export"), 94.5, Glyph::Upload, exportable).on_hover_text(tip).clicked() {
        match table {
            Some(table) => {
                let path = shell.export_path(table.id(), "csv");
                let view = shell.links.view(table);
                shell.run(Command::ExportLinks { table, urls: urls.clone(), view, path });
            }
            None if language => {
                let path = shell.export_path(Report::LanguageErrors.id(), "csv");
                shell.run(Command::ExportLanguageErrors { urls: urls.clone(), path });
            }
            None => {
                let path = shell.export_path("url_details", "csv");
                shell.run(Command::ExportRows { tab: TabId::Internal, urls: urls.clone(), path });
            }
        }
    }
    if language {
        crate::proofing_panes::toolbar(shell, ui, &urls);
    }
    if let Some(table) = table {
        crate::link_panes::toolbar(shell, ui, table);
    }
    if matches!(shell.detail_tab, DetailTab::SerpSnippet | DetailTab::RenderedPage | DetailTab::ViewSource) {
        return;
    }
    let half = (ui.max_rect().width() / 2.0 - 8.0).min(ui.available_width() - 6.0).max(80.0);
    ui.add_space((ui.available_width() - half).max(0.0));
    search_field(ui, &mut shell.detail_search, half, "detail_search", &tr("Search..."), true);
}

/// The link table a lower tab shows, if it is one.
fn link_table(tab: DetailTab) -> Option<LinkTable> {
    match tab {
        DetailTab::Inlinks => Some(LinkTable::Inlinks),
        DetailTab::Outlinks => Some(LinkTable::Outlinks),
        DetailTab::ImageDetails => Some(LinkTable::Images),
        DetailTab::Resources => Some(LinkTable::Resources),
        _ => None,
    }
}

/// What the lower table lists: text rows, or the selected URLs' link rows.
pub(crate) type TextRows = Vec<Vec<String>>;

pub(crate) enum Rows {
    Text(Vec<Vec<String>>),
    Shared(std::sync::Arc<TextRows>),
    Links(std::sync::Arc<Vec<LinkRow>>),
    /// Links put together by anchor text.
    Anchors(LinkTable, std::sync::Arc<TextRows>),
    Language(std::sync::Arc<Vec<OnPage>>),
}

impl Rows {
    fn len(&self) -> usize {
        match self {
            Rows::Text(r) => r.len(),
            Rows::Shared(r) | Rows::Anchors(_, r) => r.len(),
            Rows::Links(r) => r.len(),
            Rows::Language(r) => r.len(),
        }
    }

    fn cell(&self, row: usize, col: usize) -> String {
        match self {
            Rows::Text(r) => r.get(row).and_then(|r| r.get(col)).cloned().unwrap_or_default(),
            Rows::Shared(r) | Rows::Anchors(_, r) => r.get(row).and_then(|r| r.get(col)).cloned().unwrap_or_default(),
            Rows::Language(r) => r.get(row).map(|e| crate::proofing_panes::cell(e, col)).unwrap_or_default(),
            Rows::Links(r) => r.get(row).map(|l| crate::link_panes::cell(l, col)).unwrap_or_default(),
        }
    }
}

/// The rows with a cell that contains `needle` (in lower case).
pub(crate) fn containing(mut rows: TextRows, needle: &str) -> TextRows {
    rows.retain(|r| needle.is_empty() || r.iter().any(|c| c.to_lowercase().contains(needle)));
    rows
}

/// Draws the lower table for the selected URL; returns how many rows it shows.
fn body(shell: &mut Shell, ui: &mut Ui) -> usize {
    let selected = shell.selected_url.clone();
    let record = selected.as_ref().and_then(|u| shell.session.with_data(|d| d.get(u).cloned()));
    let a = shell.analysis();
    let tab = shell.detail_tab;
    if let Some(table) = link_table(tab)
        && record.is_some()
    {
        let urls = shell.selected_urls();
        shell.detail_context((tab, urls));
        return crate::link_panes::body(shell, ui, table);
    }
    if tab == DetailTab::SpellingDetails && record.is_some() {
        let urls = shell.selected_urls();
        shell.detail_context((tab, urls.clone()));
        let rows = Rows::Language(crate::proofing_panes::details(shell, urls));
        return table_of(shell, ui, &rows, true);
    }
    shell.detail_context((tab, selected.iter().cloned().collect()));
    let rows: Vec<Vec<String>> = match (shell.detail_tab, &record) {
        (DetailTab::SerpSnippet, Some(r)) => {
            serp(ui, r, &shell.session.config().thresholds);
            return 0;
        }
        (DetailTab::RenderedPage, Some(r)) => {
            rendered_page(shell, ui, r);
            return 0;
        }
        (DetailTab::RenderedPage, None) => {
            placeholder(ui, &tr("No URL selected"));
            return 0;
        }
        (DetailTab::ChromeConsoleLog, Some(r)) => match r.js.as_deref() {
            Some(j) => j.console.iter().map(|c| vec![tr(&level_name(&c.level)), c.text.clone()]).collect(),
            None => {
                placeholder(ui, &tr("Only available when JavaScript Rendering is enabled"));
                return 0;
            }
        },
        (DetailTab::Cookies, Some(r)) => cookies(r),
        (DetailTab::DuplicateDetails, Some(r)) => duplicates(shell, r, &a.options),
        (DetailTab::StructuredDataDetails, Some(r)) => {
            let rows = Rows::Shared(shell.page_rows(r, structured));
            return table_of(shell, ui, &rows, true);
        }
        (DetailTab::PageSpeedDetails, Some(r)) => {
            let rows = Rows::Shared(shell.page_rows(r, crate::pagespeed::details));
            return table_of(shell, ui, &rows, true);
        }
        (DetailTab::AccessibilityDetails, Some(r)) => r
            .audit
            .a11y
            .iter()
            .filter_map(|(i, n)| crawlcraft_core::a11y::RULES.get(usize::from(*i)).map(|rule| (rule, n)))
            .map(|(rule, n)| vec![tr(rule.label), tr(rule.level.label()), n.to_string()])
            .collect(),
        (DetailTab::ViewSource, Some(r)) => {
            source(ui, r);
            return 0;
        }
        (DetailTab::UrlDetails, Some(r)) => TabId::Internal
            .columns()
            .iter()
            .chain(r.robots_line.is_some().then_some(&crawlcraft_core::tabs::Column::RobotsLine))
            .map(|c| vec![tr(c.header()), crate::i18n::cell(*c, c.value(r, &a))])
            .collect(),
        (DetailTab::HttpHeaders, Some(r)) => r.headers.iter().map(|(k, v)| vec![k.clone(), v.clone()]).collect(),
        _ => Vec::new(),
    };
    let rows = Rows::Text(containing(rows, &shell.detail_needle()));
    table_of(shell, ui, &rows, record.is_some())
}

/// Draws the lower table with its selection, keys and context menu; returns how many rows it has.
pub(crate) fn table_of(shell: &mut Shell, ui: &mut Ui, rows: &Rows, has_url: bool) -> usize {
    let anchors;
    let names: &[&str] = match shell.detail_tab {
        _ if matches!(rows, Rows::Links(_)) => &LINK_HEADERS,
        _ if let Rows::Anchors(table, _) = rows => {
            anchors = crawlcraft_engine::links::anchor_headers(*table);
            &anchors
        }
        DetailTab::UrlDetails | DetailTab::HttpHeaders | DetailTab::SerpSnippet | DetailTab::ViewSource | DetailTab::RenderedPage => &["Name", "Value"],
        DetailTab::ChromeConsoleLog => &["Type", "Message"],
        DetailTab::Cookies => &["Cookie Name", "Cookie Value", "Domain", "Path", "Expiry", "Secure", "HttpOnly", "SameSite"],
        DetailTab::DuplicateDetails => &["Address", "Similarity", "Type"],
        DetailTab::StructuredDataDetails => &["Property", "Value", "Severity", "Problem"],
        DetailTab::PageSpeedDetails => &crate::pagespeed::DETAILS,
        DetailTab::SpellingDetails => &crate::proofing_panes::DETAILS,
        DetailTab::AccessibilityDetails => &["Rule", "Level", "Elements"],
        _ => &LINK_HEADERS,
    };
    let headers: Vec<String> = names.iter().map(|h| tr(h)).collect();
    let widths: Vec<f32> = match names.len() {
        _ if names == LINK_HEADERS => {
            vec![110.0, 300.0, 300.0, 180.0, 140.0, 120.0, 60.0, 70.0, 110.0, 90.0, 100.0, 120.0, 110.0, 300.0, 110.0, 130.0, 90.0, 110.0]
        }
        _ if matches!(rows, Rows::Anchors(..)) => vec![200.0, 80.0, 130.0, 100.0, 140.0, 110.0, 120.0, 120.0],
        2 => vec![260.0, 900.0],
        _ if shell.detail_tab == DetailTab::StructuredDataDetails => vec![190.0, 190.0, 80.0, 520.0],
        _ if shell.detail_tab == DetailTab::PageSpeedDetails => vec![170.0, 330.0, 90.0, 110.0, 100.0, 80.0, 300.0],
        _ if shell.detail_tab == DetailTab::SpellingDetails => vec![80.0, 130.0, 330.0, 220.0, 260.0, 120.0, 300.0],
        3 => vec![500.0, 160.0, 120.0],
        8 => vec![160.0, 260.0, 160.0, 80.0, 200.0, 70.0, 80.0, 80.0],
        n => vec![160.0; n],
    };
    let counts = matches!(rows, Rows::Anchors(..));
    let numeric: Vec<bool> = names
        .iter()
        .enumerate()
        .map(|(i, h)| {
            (counts && (1..7).contains(&i))
                || matches!(*h, "Status Code" | "Elements" | "Size (Bytes)" | "Transferred (Bytes)" | "Savings (Bytes)" | "Savings (ms)" | "Time (ms)")
        })
        .collect();
    let mut state: TableState = std::mem::take(&mut shell.detail_table);
    state.ensure(&widths);
    let id = format!("detail_{:?}_{}", shell.detail_tab, names.len());
    let name = tr(shell.detail_tab.title());
    let empty = if has_url && !shell.detail_needle().is_empty() {
        tr("Nothing matches the search")
    } else if shell.detail_tab == DetailTab::SpellingDetails {
        crate::proofing_panes::why_none(shell)
    } else if has_url {
        tr("No data")
    } else {
        tr("No URL selected")
    };
    let sel = shell.detail_selection.clone();
    let marked = |r: usize| sel.rows.contains(&r);
    let ev = DataTable {
        id: &id,
        name: &name,
        headers: &headers,
        numeric: &numeric,
        rows: rows.len(),
        selected: sel.focus,
        marked: Some(&marked),
        row_numbers: false,
        chooser: false,
        empty: Some(&empty),
        tree: None,
        marks: None,
    }
    .show(ui, &mut state, |r, c| rows.cell(r, c));
    let menu_cell = state.menu_cell;
    shell.detail_table = state;
    shell.detail_selection.apply(&ev, rows.len());
    if let Some(row) = ev.double_clicked_row
        && let Some(col) = ev.clicked_col
    {
        shell.cell_popup = headers.get(col).map(|h| (h.clone(), rows.cell(row, col)));
    }
    if let Some(resp) = &ev.response {
        resp.context_menu(|ui| link_menu(shell, ui, rows, menu_cell));
    }
    rows.len()
}

/// The lower table's context menu: Copy for every table; for link tables also opening and
/// crawling again the source or the target of the selected links.
fn link_menu(shell: &mut Shell, ui: &mut Ui, rows: &Rows, cell: Option<(usize, usize)>) {
    if ui.button(tr("Copy")).clicked() {
        ui.ctx().copy_text(cell.map(|(r, c)| rows.cell(r, c)).unwrap_or_default());
    }
    if let Rows::Language(errors) = rows {
        let picked: Vec<OnPage> = shell.detail_selection.rows.iter().filter_map(|&r| errors.get(r)).cloned().collect();
        return crate::proofing_panes::menu(shell, ui, &picked);
    }
    let Rows::Links(links) = rows else { return };
    let picked: Vec<&LinkRow> = shell.detail_selection.rows.iter().filter_map(|&r| links.get(r)).collect();
    let ends = |to: bool| -> Vec<String> {
        let mut seen = std::collections::HashSet::new();
        picked.iter().map(|l| if to { l.link.to.clone() } else { l.link.from.clone() }).filter(|u| seen.insert(u.clone())).collect()
    };
    let (sources, targets) = (ends(false), ends(true));
    if ui.button(tr("Open Source in Browser")).clicked() {
        crate::widgets::open_in_browser(ui.ctx(), &sources);
    }
    if ui.button(tr("Open Target in Browser")).clicked() {
        crate::widgets::open_in_browser(ui.ctx(), &targets);
    }
    if ui.button(tr("Crawl Source Again")).clicked() {
        shell.run(Command::Respider(sources));
    }
    if ui.button(tr("Crawl Target Again")).clicked() {
        shell.run(Command::Respider(targets));
    }
}

/// A preview of how the page could show in search results, cut at the pixel limits.
fn serp(ui: &mut Ui, r: &PageRecord, t: &Thresholds) {
    let rect = ui.available_rect_before_wrap();
    ui.painter().rect_filled(rect, 0.0, Theme::c().surface);
    let title = r.titles.first().cloned().unwrap_or_default();
    let desc = r.meta_descriptions.first().cloned().unwrap_or_default();
    // Cut at the pixel limits, back to a word boundary; " ..." marks a cut.
    let cut = |s: &str, max_px: u32, font_px: f32| -> String {
        let kept = pixels::cut(s, max_px, font_px, true);
        if kept.len() == s.len() { s.to_string() } else { format!("{} ...", kept.trim_end()) }
    };
    let x = rect.left() + 24.0;
    let mut y = rect.top() + 20.0;
    let p = ui.painter();
    p.text(pos2(x, y), Align2::LEFT_TOP, &r.address, Theme::font(12.5), Theme::c().serp_green);
    y += 20.0;
    p.text(pos2(x, y), Align2::LEFT_TOP, cut(&title, t.title_over_px, pixels::TITLE_PX), Theme::font(18.0), Theme::c().link_blue);
    y += 28.0;
    let d = cut(&desc, t.meta_over_px, pixels::DESCRIPTION_PX);
    let galley = p.layout(d, Theme::font(13.0), Theme::c().text_muted, 600.0);
    p.galley(pos2(x, y), galley, Theme::c().text_muted);
    let info = format!(
        "{}: {} {} ({} px)    {}: {} {} ({} px)",
        tr("Title"),
        title.chars().count(),
        tr("characters"),
        pixels::title_width(&title),
        tr("Description"),
        desc.chars().count(),
        tr("characters"),
        pixels::description_width(&desc)
    );
    p.text(pos2(x, rect.bottom() - 14.0), Align2::LEFT_BOTTOM, info, Theme::font(11.5), Theme::c().text);
    ui.allocate_rect(rect, Sense::hover());
}

/// The original HTML; with JavaScript rendering, the original and rendered HTML side by side.
fn source(ui: &mut Ui, r: &PageRecord) {
    let rect = ui.available_rect_before_wrap();
    ui.painter().rect_filled(rect, 0.0, Theme::c().surface);
    let panes: Vec<(String, &str)> = match &r.rendered_source {
        Some(rendered) => vec![(tr("Original HTML"), r.source.as_deref().unwrap_or("")), (tr("Rendered HTML"), rendered.as_str())],
        None => vec![(String::new(), r.source.as_deref().unwrap_or(""))],
    };
    let w = rect.width() / panes.len() as f32;
    for (i, (title, text)) in panes.into_iter().enumerate() {
        let pane = Rect::from_min_size(pos2(rect.left() + w * i as f32, rect.top()), vec2(w, rect.height()));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(pane.shrink2(vec2(4.0, 0.0))));
        if !title.is_empty() {
            child.label(egui::RichText::new(title).strong());
        }
        if i > 0 {
            ui.painter().line_segment([pos2(pane.left(), pane.top()), pos2(pane.left(), pane.bottom())], Stroke::new(1.0, Theme::c().border));
        }
        let shown: String = text.chars().take(200_000).collect();
        egui::ScrollArea::both().id_salt(("view_source", i)).auto_shrink([false, false]).show(&mut child, |ui| {
            ui.add_space(4.0);
            ui.label(egui::RichText::new(if shown.is_empty() { tr("No HTML was kept for this URL.") } else { shown }).font(Theme::mono(11.5)));
            ui.allocate_space(vec2(ui.available_width(), 0.0));
        });
    }
    ui.allocate_rect(rect, Sense::hover());
}

/// The screenshot taken after rendering, scaled to fit.
fn rendered_page(shell: &mut Shell, ui: &mut Ui, r: &PageRecord) {
    let Some(png) = r.js.as_ref().and_then(|j| j.screenshot.clone()) else {
        placeholder(ui, &tr("Only available when JavaScript Rendering is enabled and configured to take screenshots"));
        return;
    };
    if shell.screenshot.as_ref().is_none_or(|(a, _)| *a != r.address) {
        shell.screenshot = image::load_from_memory(&png).ok().map(|img| {
            let rgba = img.to_rgba8();
            let size = [rgba.width() as usize, rgba.height() as usize];
            let tex = ui.ctx().load_texture("rendered_page", egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()), egui::TextureOptions::LINEAR);
            (r.address.clone(), tex)
        });
    }
    let rect = ui.available_rect_before_wrap();
    ui.painter().rect_filled(rect, 0.0, Theme::c().surface);
    if let Some((_, tex)) = &shell.screenshot {
        let s = tex.resolution_vec2();
        let scale = ((rect.height() - 16.0) / s.y).min((rect.width() - 16.0) / s.x).min(1.0);
        let img = Rect::from_center_size(rect.center(), s * scale);
        ui.painter().image(tex.id(), img, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), egui::Color32::WHITE);
        ui.painter().rect_stroke(img, 0.0, Stroke::new(1.0, Theme::c().border), egui::StrokeKind::Outside);
    }
    ui.allocate_rect(rect, Sense::hover());
}

fn level_name(level: &str) -> String {
    match level {
        "error" => "Error",
        "warning" => "Warning",
        "issue" => "Issue",
        "debug" => "Debug",
        _ => "Info",
    }
    .to_string()
}

/// The cookies the page's response set.
fn cookies(r: &PageRecord) -> Vec<Vec<String>> {
    let yes_no = |b: bool| tr(if b { "True" } else { "False" });
    crawlcraft_core::cookies::from_headers(&r.headers)
        .into_iter()
        .map(|c| vec![c.name, c.value, c.domain, c.path, c.expiry, yes_no(c.secure), yes_no(c.http_only), c.same_site])
        .collect()
}

/// Pages with the same content or nearly the same, by the rule of the Content filters. Every page is
/// compared, so it also finds those the filters miss among 500 nearly identical pages or more.
fn duplicates(shell: &Shell, r: &PageRecord, options: &AnalysisOptions) -> Vec<Vec<String>> {
    shell.session.with_data(|d| {
        let mut out: Vec<(f32, Vec<String>)> = Vec::new();
        for o in d.records.iter().filter(|o| o.address != r.address) {
            match options.duplicate(r, o) {
                Some(Duplicate::Exact) => out.push((1.1, vec![o.address.clone(), "100%".into(), tr("Exact Duplicates")])),
                Some(Duplicate::Near(alike)) => out.push((alike, vec![o.address.clone(), format!("{:.0}%", alike * 100.0), tr("Near Duplicates")])),
                None => {}
            }
        }
        out.sort_by(|a, b| b.0.total_cmp(&a.0));
        out.into_iter().map(|(_, row)| row).collect()
    })
}

/// A problem, after the rich result feature it stands in the way of.
fn problem_text(p: &Problem) -> String {
    let (message, names) = p.message();
    let text = crate::i18n::tr_args(message, &names.iter().map(String::as_str).collect::<Vec<_>>());
    p.feature().map_or(text.clone(), |f| format!("{}: {text}", tr(f)))
}

/// The tree of a page's structured data: what couldn't be read, then each item with its properties
/// set in under it.
pub(crate) fn structured(r: &PageRecord) -> TextRows {
    let error = tr("Error");
    let mut rows: TextRows =
        r.structured.errors.iter().map(|e| vec!["JSON-LD".to_string(), tr("Can't be read"), error.clone(), crate::i18n::problem(e)]).collect();
    for l in crawlcraft_core::structured::of_page(r) {
        let name = if l.property.is_empty() { l.format.label() } else { &l.property };
        let value = if l.id.is_empty() { l.value } else { format!("{} · {}", l.value, l.id) };
        let mut line = vec![format!("{}{name}", "\u{2003}".repeat(l.depth)), value];
        // Each problem has a line of its own, errors first.
        let mut problems = l.problems;
        problems.sort_by_key(|p| p.severity() != Severity::Error);
        for p in &problems {
            line.extend([tr(p.severity().label()), problem_text(p)]);
            rows.push(std::mem::replace(&mut line, vec![String::new(); 2]));
        }
        if problems.is_empty() {
            line.resize(4, String::new());
            rows.push(line);
        }
    }
    rows
}
