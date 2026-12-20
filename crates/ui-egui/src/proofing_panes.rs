//! Where the spelling and grammar errors are read: the lower window's Spelling & Grammar Details
//! tab (the errors of the selected URLs) and the right-hand Spelling & Grammar tab (each different
//! error of the crawl, with how it stands on the first page that has it).

use std::sync::Arc;

use egui::text::{LayoutJob, TextFormat};
use egui::{Rect, RichText, Sense, Stroke, Ui, pos2, vec2};

use crate::config_window::Page;
use crate::i18n::{decimal, tr, tr_args};
use crate::theme::Theme;
use crate::widgets::{DataTable, Glyph, TableState, light_button, rows_text, search_field, sort_by_column, toggle_button};
use crate::{DetailTab, Shell};
use crawlcraft_core::spelling::{ErrorKind, LanguageError, Section, rule_of};
use crawlcraft_core::{FilterId, TabId};
use crawlcraft_engine::proofing::{self, Found, OnPage, corrections};
use crawlcraft_engine::reports::Report;
use crawlcraft_engine::{Command, SpiderState};

/// The columns of the Spelling & Grammar Details tab.
pub const DETAILS: [&str; 7] = ["Type", "Error", "In Context", "Detail", "Suggestions", "Page Section", "Address"];
/// Most selected URLs whose errors are listed at once; the export writes them all.
const MAX_URLS: usize = 100;
/// Height of the part of the side tab that shows one error.
const SAMPLE: f32 = 190.0;

/// What the error list of the side tab depends on: the results, the kind, the search and the sort.
type ListKey = (u64, Option<ErrorKind>, String, Option<(usize, bool)>);
/// What the details depend on: the results, the URLs, the part of the page and the search.
type DetailsKey = (u64, Vec<String>, Option<Section>, String, Option<(usize, bool)>);

/// The two tabs' choices and what they worked out last.
#[derive(Default)]
pub struct View {
    section: Option<Section>,
    kind: Option<ErrorKind>,
    search: String,
    /// The error picked in the side tab.
    picked: Option<LanguageError>,
    table: TableState,
    details: Option<(DetailsKey, Arc<Vec<OnPage>>)>,
    /// Every different error, and how many pages were checked.
    found: Option<(u64, Arc<Vec<Found>>, usize)>,
    /// Which of them are listed, in order.
    listed: Option<(ListKey, Arc<Vec<usize>>)>,
}

fn has(e: &LanguageError, needle: &str) -> bool {
    needle.is_empty() || [&e.text, &e.detail].into_iter().any(|t| t.to_lowercase().contains(needle))
}

// ---------------------------------------------------------------- the lower tab

/// The errors of the selected URLs, in the chosen part of the page.
pub fn details(shell: &mut Shell, mut urls: Vec<String>) -> Arc<Vec<OnPage>> {
    urls.truncate(MAX_URLS);
    let key = (shell.session.view_generation(), urls, shell.proofing.section, shell.lower_text(shell.lower_place()), shell.detail_table.sort);
    if let Some((k, rows)) = &shell.proofing.details
        && *k == key
    {
        return rows.clone();
    }
    let mut rows = shell.session.with_data(|d| proofing::on_pages(key.1.iter().filter_map(|u| d.get(u))));
    let search = shell.lower_searched(shell.lower_place());
    rows.retain(|r| key.2.is_none_or(|s| r.error.section == s));
    // Suggestions are looked up only when something goes by them.
    if search.reads(4) || key.4.is_some_and(|s| s.0 == 4) {
        proofing::look_up(rows.iter().map(|r| (r.language.as_str(), &r.error)));
    }
    rows.retain(|r| search.wants(|col| cell(r, col)));
    sort_by_column(&mut rows, key.4, cell);
    let rows = Arc::new(rows);
    shell.proofing.details = Some((key, rows.clone()));
    rows
}

pub fn cell(r: &OnPage, col: usize) -> String {
    match col {
        0 => tr(r.error.kind.label()),
        1 => r.error.text.clone(),
        2 => r.error.in_context(),
        3 => r.error.detail.clone(),
        4 => corrections(&r.language, &r.error).join(", "),
        5 => tr(r.error.section.label()),
        _ => r.url.clone(),
    }
}

/// Why the details of the selected page are empty.
pub fn why_none(shell: &Shell) -> String {
    let checked = shell.selected_url.as_ref().and_then(|u| shell.session.with_data(|d| d.get(u).map(|r| r.audit.language.as_ref().map(|l| l.no_dictionary))));
    match checked {
        None => tr("No URL selected"),
        Some(None) => tr("The spelling and grammar of this URL weren't checked."),
        Some(Some(true)) => tr("The spelling of this page wasn't checked: there's no dictionary for its language."),
        Some(Some(false)) => tr("No errors found"),
    }
}

/// The lower toolbar's part for this tab: which part of the page, and Check Again.
pub fn toolbar(shell: &mut Shell, ui: &mut Ui, urls: &[String]) {
    ui.add_space(6.0);
    let now = shell.proofing.section;
    let name = |s: Option<Section>| tr(s.map_or("All Sections", Section::label));
    let combo = egui::ComboBox::from_id_salt("proofing_section").width(130.0).selected_text(name(now)).show_ui(ui, |ui| {
        for s in std::iter::once(None).chain(Section::ALL.map(Some)) {
            if crate::widgets::dropdown_item(ui, s == now, &name(s), None).clicked() {
                shell.proofing.section = s;
            }
        }
    });
    combo.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, format!("{}: {}", tr("Page Section"), name(now))));
    ui.add_space(6.0);
    check_again(shell, ui, urls);
}

/// Checks `urls` again, or every page when there are none.
fn check_again(shell: &mut Shell, ui: &mut Ui, urls: &[String]) {
    let ready = shell.state() != SpiderState::Active && shell.session.config().spelling.on() && shell.session.with_data(|d| !d.records.is_empty());
    let tip = match (ready, urls.is_empty()) {
        (false, _) => "Needs a paused or finished crawl, and the check switched on in its settings.",
        (true, true) => "Check every crawled page again with the settings and words as they are now",
        (true, false) => "Check the selected pages again with the settings and words as they are now",
    };
    if light_button(ui, &tr("Check Again"), 136.0, Glyph::Reset, ready).on_hover_text(tr(tip)).clicked() {
        shell.run(Command::CheckLanguage(urls.to_vec()));
    }
}

/// What can be done about the errors picked in the lower table.
pub fn menu(shell: &mut Shell, ui: &mut Ui, picked: &[OnPage]) {
    let of = |kind: ErrorKind| -> Vec<(String, String)> {
        let mut seen = std::collections::HashSet::new();
        picked
            .iter()
            .filter(|p| p.error.kind == kind)
            .map(|p| (p.language.clone(), if kind == ErrorKind::Spelling { p.error.text.clone() } else { rule_of(&p.error.detail) }))
            .filter(|x| seen.insert(x.clone()))
            .collect()
    };
    let (words, rules) = (of(ErrorKind::Spelling), of(ErrorKind::Grammar));
    ui.separator();
    for (label, everywhere) in [("Ignore All", false), ("Add to Dictionary", true)] {
        if ui.add_enabled(!words.is_empty(), egui::Button::new(tr(label))).clicked() {
            for (language, word) in words.clone() {
                shell.run(Command::AcceptWord { word, language, everywhere });
            }
            ui.close();
        }
    }
    if ui.add_enabled(!rules.is_empty(), egui::Button::new(tr("Ignore Grammar Rule"))).clicked() {
        for (language, rule) in rules {
            shell.run(Command::IgnoreRule { rule, language });
        }
        ui.close();
    }
    ui.separator();
    if ui.button(tr("Show in Browser")).clicked() {
        let urls: Vec<String> = picked.iter().map(|p| link_to(&p.url, &p.error)).collect();
        crate::widgets::open_in_browser(ui.ctx(), &urls);
    }
}

/// The page's address, with the part that makes a browser scroll to the error and mark it.
fn link_to(url: &str, e: &LanguageError) -> String {
    if e.section != Section::Body {
        return url.to_string();
    }
    let coded = |t: &str| crate::main_table::encode(t.trim()).replace('+', "%20").replace('-', "%2D");
    let before = if e.before.trim().is_empty() { String::new() } else { format!("{}-,", coded(&e.before)) };
    let after = if e.after.trim().is_empty() { String::new() } else { format!(",-{}", coded(&e.after)) };
    let mark = if url.contains('#') { "" } else { "#" };
    format!("{url}{mark}:~:text={before}{}{after}", coded(&e.text))
}

// ---------------------------------------------------------------- the side tab

fn found(shell: &mut Shell) -> (Arc<Vec<Found>>, usize) {
    let g = shell.session.view_generation();
    if let Some((at, found, pages)) = &shell.proofing.found
        && *at == g
    {
        return (found.clone(), *pages);
    }
    let (found, pages) = shell.session.with_data(|d| (Arc::new(proofing::summary(&d.records)), proofing::checked(&d.records)));
    shell.proofing.found = Some((g, found.clone(), pages));
    (found, pages)
}

fn listed(shell: &mut Shell, found: &[Found]) -> Arc<Vec<usize>> {
    let v = &shell.proofing;
    let key = (v.found.as_ref().map_or(0, |f| f.0), v.kind, v.search.trim().to_lowercase(), v.table.sort);
    if let Some((k, rows)) = &v.listed
        && *k == key
    {
        return rows.clone();
    }
    let mut rows: Vec<usize> =
        (0..found.len()).filter(|&i| found.get(i).is_some_and(|f| key.1.is_none_or(|k| f.error.kind == k) && has(&f.error, &key.2))).collect();
    if let Some((col, asc)) = key.3 {
        match col {
            0 => rows.sort_by_cached_key(|&i| found.get(i).map(|f| f.error.text.to_lowercase())),
            1 => rows.sort_by_key(|&i| found.get(i).map(|f| f.error.kind)),
            2 => rows.sort_by_key(|&i| found.get(i).map(|f| f.count)),
            _ => rows.sort_by_key(|&i| found.get(i).map(|f| f.urls)),
        }
        if !asc {
            rows.reverse();
        }
    }
    let rows = Arc::new(rows);
    shell.proofing.listed = Some((key, rows.clone()));
    rows
}

pub fn pane(shell: &mut Shell, ui: &mut Ui) {
    let (found, pages) = found(shell);
    // The bar: Export, Check Again, the way to the settings, and the search.
    let bar = ui.allocate_exact_size(vec2(ui.available_width(), Theme::FILTER_BAR_HEIGHT), Sense::hover()).0;
    let row = Rect::from_min_size(pos2(bar.left() + 6.5, bar.top() + Theme::BAR_INSET), vec2(bar.width() - 13.0, Theme::CONTROL_HEIGHT));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(row).layout(egui::Layout::left_to_right(egui::Align::Center)));
    child.spacing_mut().item_spacing = vec2(6.0, 0.0);
    if light_button(&mut child, &tr("Export"), 94.5, Glyph::Upload, !found.is_empty())
        .on_hover_text(tr("Export this table to a CSV file in Downloads"))
        .clicked()
    {
        let path = shell.export_path(Report::LanguageErrorsSummary.id(), "csv");
        shell.run(Command::ExportReport(Report::LanguageErrorsSummary, path));
    }
    check_again(shell, &mut child, &[]);
    if light_button(&mut child, &tr("Configure"), 110.0, Glyph::Sliders, true).clicked() {
        crate::config_window::open(shell, Page::Spelling);
    }
    let width = child.available_width().max(60.0);
    search_field(&mut child, &mut shell.proofing.search, width, "proofing_search", &tr("Search..."));

    // Which kind, with how many different errors of it there are.
    let (strip, _) = ui.allocate_exact_size(vec2(ui.available_width(), Theme::CONTROL_HEIGHT + 8.0), Sense::hover());
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(strip.shrink2(vec2(6.5, 4.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
    child.spacing_mut().item_spacing = vec2(3.0, 0.0);
    for kind in [None, Some(ErrorKind::Spelling), Some(ErrorKind::Grammar)] {
        let n = found.iter().filter(|f| kind.is_none_or(|k| f.error.kind == k)).count();
        let label = format!("{}: {n}", tr(kind.map_or("All", ErrorKind::label)));
        if toggle_button(&mut child, &label, shell.proofing.kind == kind).clicked() {
            shell.proofing.kind = kind;
        }
    }
    if shell.session.language_progress().is_none() && shell.session.language_outdated() {
        let text = RichText::new(tr("The settings changed: check again")).size(Theme::FONT_SMALL).color(Theme::c().text_muted);
        child.add_space(6.0);
        child.add(egui::Label::new(text).truncate()).on_hover_text(tr("The crawled pages were checked with other settings than those set now."));
    }

    let rows = listed(shell, &found);
    let picked = shell.proofing.picked.clone();
    let same = |e: &LanguageError| picked.as_ref().is_some_and(|p| (p.kind, &p.text, &p.detail) == (e.kind, &e.text, &e.detail));
    let selected = rows.iter().position(|&i| found.get(i).is_some_and(|f| same(&f.error)));
    let area = ui.available_rect_before_wrap();
    let sample = if selected.is_some() { SAMPLE.min(area.height() * 0.5) } else { 0.0 };
    let table_rect = Rect::from_min_max(pos2(area.left() + 6.5, area.top()), pos2(area.right() - 6.5, area.bottom() - 6.5 - sample));
    table(shell, ui, table_rect, &found, &rows, pages, selected);
    if let Some(f) = selected.and_then(|r| rows.get(r)).and_then(|&i| found.get(i)) {
        let rect = Rect::from_min_max(pos2(table_rect.left(), table_rect.bottom() + 6.5), pos2(table_rect.right(), area.bottom() - 6.5));
        one(shell, ui, rect, f);
    }
    ui.allocate_rect(area, Sense::hover());
}

fn table(shell: &mut Shell, ui: &mut Ui, rect: Rect, found: &[Found], rows: &[usize], pages: usize, selected: Option<usize>) {
    let headers = ["Error", "Type", "Count", "URLs", "% of Checked Pages"].map(tr);
    let mut state = std::mem::take(&mut shell.proofing.table);
    state.ensure(&[200.0, 90.0, 65.0, 65.0, 110.0]);
    let cell = |r: usize, c: usize| {
        let Some(f) = rows.get(r).and_then(|&i| found.get(i)) else { return String::new() };
        match c {
            0 if f.error.kind == ErrorKind::Grammar => format!("{} · {}", f.error.text, f.error.detail),
            0 => f.error.text.clone(),
            1 => tr(f.error.kind.label()),
            2 => f.count.to_string(),
            3 => f.urls.to_string(),
            _ => format!("{}%", decimal(f.urls as f64 * 100.0 / pages.max(1) as f64, 2)),
        }
    };
    let empty = match (found.is_empty(), shell.proofing.kind) {
        (true, kind) => crate::spelling_window::why_empty(shell, kind.unwrap_or(ErrorKind::Spelling)),
        _ => tr("No matching errors"),
    };
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    let ev = DataTable {
        id: "proofing",
        name: &tr("Spelling & Grammar"),
        headers: &headers,
        numeric: &[false, false, true, true, true],
        rows: rows.len(),
        selected,
        marked: None,
        row_numbers: false,
        chooser: false,
        empty: Some(&empty),
        tree: None,
        marks: None,
    }
    .show(&mut child, &mut state, cell);
    let menu_row = state.menu_cell.map(|(r, _)| r);
    shell.proofing.table = state;
    ui.painter().rect_stroke(rect, 0.0, Stroke::new(1.0, Theme::c().border_faint), egui::StrokeKind::Outside);
    if let Some(f) = ev.clicked_row.or(ev.secondary_row).or(ev.moved_to).and_then(|r| rows.get(r)).and_then(|&i| found.get(i)) {
        shell.proofing.picked = Some(f.error.clone());
    }
    if let Some(resp) = &ev.response
        && let Some(f) = menu_row.and_then(|r| rows.get(r)).and_then(|&i| found.get(i))
    {
        resp.context_menu(|ui| {
            if ui.button(tr("Copy")).clicked() {
                ui.ctx().copy_text(rows_text(menu_row, headers.len(), cell));
                ui.close();
            }
            menu(shell, ui, &[OnPage { url: f.first.clone(), language: f.language.clone(), error: f.error.clone() }]);
        });
    }
}

/// One error as it stands on the first page that has it.
fn one(shell: &mut Shell, ui: &mut Ui, rect: Rect, f: &Found) {
    ui.painter().rect_filled(rect, Theme::radius(), Theme::c().surface);
    ui.painter().rect_stroke(rect, Theme::radius(), Stroke::new(1.0, Theme::c().border_faint), egui::StrokeKind::Inside);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(vec2(12.0, 10.0))));
    egui::ScrollArea::vertical().id_salt("proofing_one").auto_shrink([false, false]).show(&mut child, |ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        let muted = |text: String| RichText::new(text).size(Theme::FONT_SMALL).color(Theme::c().text_muted);
        let e = &f.error;
        ui.horizontal(|ui| {
            ui.label(muted(format!("{}:", tr("First Found At"))));
            let link = ui.add(egui::Label::new(RichText::new(&f.first).color(Theme::c().link_blue)).truncate().sense(Sense::click()));
            link.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, &f.first));
            if link.on_hover_text(tr("Show this page's errors")).clicked() {
                shell.select(TabId::Content, FilterId::LanguageErrors(e.kind));
                shell.selected_url = Some(f.first.clone());
                shell.selection = [f.first.clone()].into();
                shell.detail_tab = DetailTab::SpellingDetails;
            }
        });
        let plain = TextFormat::simple(Theme::font(Theme::FONT), Theme::c().text);
        let wrong = TextFormat { underline: Stroke::new(1.5, Theme::c().danger), font_id: Theme::bold(Theme::FONT), ..plain.clone() };
        let mut job = LayoutJob::default();
        for (text, format) in [(&e.before, plain.clone()), (&e.text, wrong), (&e.after, plain)] {
            job.append(text, 0.0, format);
        }
        ui.add(egui::Label::new(job).wrap());
        if !e.detail.is_empty() {
            ui.add(egui::Label::new(&e.detail).wrap());
        }
        let better = corrections(&f.language, e).join(", ");
        let better = if better.is_empty() { tr("None") } else { better };
        ui.add(egui::Label::new(format!("{}: {better}", tr("Suggestions"))).wrap());
        ui.label(muted(format!("{}: {}  ·  {}: {}", tr("Page Section"), tr(e.section.label()), tr("Language"), f.language)));
        ui.horizontal_wrapped(|ui| {
            if e.kind == ErrorKind::Spelling {
                for (label, tip, everywhere) in
                    [("Ignore All", "Accept this word with this configuration", false), ("Add to Dictionary", "Accept this word in every crawl", true)]
                {
                    if ui.button(tr(label)).on_hover_text(tr(tip)).clicked() {
                        shell.run(Command::AcceptWord { word: e.text.clone(), language: f.language.clone(), everywhere });
                    }
                }
            } else if ui.button(tr("Ignore Grammar Rule")).on_hover_text(tr("Don't report this kind of mistake in this language")).clicked() {
                shell.run(Command::IgnoreRule { rule: rule_of(&e.detail), language: f.language.clone() });
            }
        });
    });
}

/// How far checking the crawled pages again is, in a few words, and as a share.
pub fn progress_text((done, total): (usize, usize)) -> (String, f32) {
    let text = tr_args("Spelling & grammar: {0} of {1} pages", &[&done.to_string(), &total.to_string()]);
    (text, done as f32 / total.max(1) as f32)
}
