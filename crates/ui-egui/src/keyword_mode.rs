//! Keywords mode: the words people found the site with in Google, which of them could do better, and the pages shown for
//! them. The top bar says which site and days; the lists and their rules are in the core's `keywords`. The crawl in the
//! window stays as it is, and is there again when the mode is left.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use crawlcraft_core::google::Range;
use crawlcraft_core::keywords::{HEADINGS, Keywords, Limits, List, PAGE_HEADINGS, cells, page_cells};
use crawlcraft_engine::keywords::keywords_not_ready;
use crawlcraft_engine::{Command, SpiderState};
use egui::{Align, Align2, Color32, DragValue, Layout, PopupCloseBehavior, Rect, Sense, Stroke, Ui, UiBuilder, pos2, vec2};

use crate::Shell;
use crate::config_window::Page;
use crate::i18n::{problem, search_matches, tr, tr_args};
use crate::theme::Theme;
use crate::widgets::{
    BarColors, DataTable, Glyph, RowSelection, TabSpec, TableEvents, TableState, bar_button, dropdown, dropdown_item, elide_in, icon_button, light_button,
    open_in_browser, placeholder, primary_button, rows_text, search_field, sort_by_column, tab_strip, toggle_button,
};

const WIDTHS: [f32; 8] = [300.0, 80.0, 95.0, 70.0, 75.0, 110.0, 65.0, 420.0];
const NUMERIC: [bool; 8] = [false, true, true, true, true, true, true, false];
const PAGE_WIDTHS: [f32; 6] = [300.0, 500.0, 80.0, 95.0, 70.0, 75.0];
const PAGE_NUMERIC: [bool; 6] = [false, false, true, true, true, true];
/// The line on what the list is for.
const ABOUT_H: f32 = 22.0;

type Lines = Vec<Vec<String>>;
type Sort = Option<(usize, bool)>;

/// What the lines of the table come from.
#[derive(Clone)]
struct Source {
    found: Arc<Keywords>,
    list: List,
    limits: Limits,
    search: String,
    sort: Sort,
}

impl Source {
    fn same(&self, other: &Source) -> bool {
        Arc::ptr_eq(&self.found, &other.found) && (self.list, self.limits, self.sort) == (other.list, other.limits, other.sort) && self.search == other.search
    }

    fn lines(&self) -> Lines {
        let wanted = |line: &Vec<String>| {
            self.search.trim().is_empty() || [line.first(), line.last()].into_iter().flatten().any(|text| search_matches(text, self.search.trim()))
        };
        let mut lines: Lines = self.found.list(self.list, &self.limits).into_iter().map(cells).filter(wanted).collect();
        sort_by_column(&mut lines, self.sort, |l, c| cell(l, c));
        lines
    }
}

fn cell(line: &[String], col: usize) -> String {
    line.get(col).cloned().unwrap_or_default()
}

/// The lines shown, kept while nothing they come from changes.
struct View {
    source: Source,
    counts: [usize; 4],
    lines: Lines,
    /// The pages of the picked keywords, and for which pick and order they were made.
    pages: Lines,
    pages_for: Option<(RowSelection, Sort)>,
}

#[derive(Default)]
pub struct KeywordMode {
    pub on: bool,
    list: List,
    limits: Limits,
    search: String,
    view: Option<View>,
    table: TableState,
    picked: RowSelection,
    pages_table: TableState,
    pages_picked: RowSelection,
    /// Search Console was being asked in the last frame.
    asking: bool,
}

/// Mode › Keywords. The crawl shown stays in the window's session.
pub fn enter(shell: &mut Shell) {
    if shell.keywords.on {
        return;
    }
    if shell.compare.on {
        crate::compare::leave(shell);
    }
    shell.keywords.on = true;
    shell.list_dialog = None;
    shell.message = Some((format!("{}: {}", tr("Mode"), tr("Keywords")), false));
}

/// Leaves the mode for the crawl; true when it was on.
pub fn leave(shell: &mut Shell) -> bool {
    std::mem::take(&mut shell.keywords.on)
}

/// Whether a command may run in this mode. One that opens or starts a crawl leaves it. The crawl behind it can't be seen,
/// so nothing else may change or export it. Clear may: no button or menu entry here does it, only what has to, such as
/// deleting that crawl from the library or going to Compare mode.
pub fn lets(shell: &mut Shell, cmd: &Command) -> bool {
    let id = cmd.id();
    if matches!(id, "crawl.remove" | "crawl.respider" | "crawl.analyse") || id.starts_with("export.") && id != "export.keywords" {
        shell.message = Some((tr("Not available in Keywords mode"), true));
        return false;
    }
    if crate::opens_a_crawl(cmd) {
        leave(shell);
    }
    true
}

/// Each frame: says how asking ended.
pub fn tick(shell: &mut Shell, ctx: &egui::Context) {
    if !shell.keywords.on {
        shell.keywords.asking = false;
        return;
    }
    let p = shell.session.keyword_progress();
    if p.asking {
        ctx.request_repaint_after(Duration::from_millis(250));
    } else if shell.keywords.asking {
        shell.message = Some(match &p.failed {
            Some(why) => (problem(why), true),
            None => (tr_args("{0} keywords found", &[&shell.session.keywords().map_or(0, |k| k.len()).to_string()]), false),
        });
    }
    shell.keywords.asking = p.asking;
}

/// What the status bar says the mode does.
pub fn state(shell: &Shell) -> SpiderState {
    if shell.session.keyword_progress().asking { SpiderState::Active } else { SpiderState::Idle }
}

/// The progress box: how full it is, and what it says.
pub fn progress(shell: &Shell) -> (f32, String) {
    let p = shell.session.keyword_progress();
    match shell.session.keywords() {
        _ if p.asking => (0.0, tr_args("{0} rows so far", &[&p.rows.to_string()])),
        Some(k) => (1.0, tr_args("{0} keywords", &[&k.len().to_string()])),
        None => (0.0, tr("Keywords")),
    }
}

// The top bar's widths.
const SITE_W: f32 = 300.0;
const DAYS_W: f32 = 165.0;
const GET_W: f32 = 130.0;

/// The top bar's part of this mode, up to `right`: the site, the days and the button that asks.
pub fn bar(shell: &mut Shell, ui: &mut Ui, right: f32) {
    let config = shell.session.config();
    let asking = shell.session.keyword_progress().asking;
    let grey = BarColors { fill: Theme::c().toolbar_control, hover: Theme::c().toolbar_control_hover, text: Color32::WHITE };
    let green = BarColors { fill: Theme::accent(), hover: Theme::accent_light(), text: Color32::WHITE };
    let site_w = (right - ui.cursor().left() - DAYS_W - GET_W - 20.0).clamp(110.0, SITE_W);
    let property = &config.search_console.property;
    let site = if property.is_empty() { tr("Select a Property") } else { property.clone() };
    let shown = elide_in(ui.painter(), site.clone(), site_w - 34.0, &Theme::font(Theme::FONT_TOOLBAR));
    let button = bar_button(ui, &shown, site_w, grey, Some(Glyph::Globe), true);
    button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{} {site}", tr("Search Console Property"))));
    if button.on_hover_text(format!("{site}\n{}", tr("Opens the Search Console settings"))).clicked() {
        crate::config_window::open(shell, Page::SearchConsoleApi);
    }
    ui.add_space(8.0);
    let range = config.search_console.period.range;
    let resp = crate::toolbar::bar_list(ui, DAYS_W, None, &tr(range.label()), &tr("Date Range"));
    dropdown(&resp, |ui| {
        // Days of one's own are typed in the settings.
        for r in Range::ALL.into_iter().filter(|r| *r != Range::Custom || *r == range) {
            if dropdown_item(ui, r == range, &tr(r.label()), None).clicked() {
                let mut c = config.clone();
                c.search_console.period.range = r;
                shell.session.set_config(c);
                ui.close();
            }
        }
    });
    ui.add_space(8.0);
    if asking {
        if bar_button(ui, &tr("Stop"), GET_W, grey, Some(Glyph::Cross), true).clicked() {
            shell.run(Command::StopKeywords);
        }
    } else if bar_button(ui, &tr("Get Keywords"), GET_W, green, Some(Glyph::Play), true).clicked() {
        get(shell);
    }
}

/// Asks for the keywords, or opens the settings where something is missing for it.
fn get(shell: &mut Shell) {
    let missing = crawlcraft_engine::search_console::not_ready(&shell.session.config()).is_some();
    shell.run(Command::RequestKeywords);
    if missing {
        crate::config_window::open(shell, Page::SearchConsoleApi);
    }
}

/// The lists and the table of keywords.
pub fn show(shell: &mut Shell, ui: &mut Ui) {
    ui.painter().rect_filled(ui.max_rect(), 0.0, Theme::c().background);
    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
    tab_strip(ui, "keyword_tabs", &[TabSpec { label: &tr("Opportunities"), selected: true }], true, 0.0);
    refresh(shell);
    list_bar(shell, ui);
    let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), ABOUT_H), Sense::hover());
    let about = tr(shell.keywords.list.about());
    let font = Theme::font(Theme::FONT);
    let text = elide_in(ui.painter(), about.clone(), line.width() - 18.0, &font);
    ui.painter().text(pos2(line.left() + 9.0, line.center().y - 3.0), Align2::LEFT_CENTER, text, font, Theme::c().text_muted);
    let said = ui.interact(line, ui.scope_id().with("keyword_about"), Sense::hover());
    said.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &about));
    said.on_hover_text(&about);
    if shell.keywords.view.is_none() {
        return nothing_yet(shell, ui);
    }
    table(shell, ui);
}

/// Works the lines out again when something they come from changed.
fn refresh(shell: &mut Shell) {
    let Some(found) = shell.session.keywords() else {
        shell.keywords.view = None;
        return;
    };
    let m = &mut shell.keywords;
    let source = Source { found, list: m.list, limits: m.limits, search: m.search.clone(), sort: m.table.sort };
    if m.view.as_ref().is_some_and(|v| v.source.same(&source)) {
        return;
    }
    let counts = List::ALL.map(|l| source.found.list(l, &source.limits).len());
    let lines = source.lines();
    // Other keywords are in the picked places now.
    m.picked.clear();
    m.view = Some(View { source, counts, lines, pages: Vec::new(), pages_for: None });
}

fn list_bar(shell: &mut Shell, ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), Theme::FILTER_BAR_HEIGHT), Sense::hover());
    let mut child = bar_row(ui, rect);
    let ui = &mut child;
    let counts = shell.keywords.view.as_ref().map(|v| v.counts);
    for (i, l) in List::ALL.into_iter().enumerate() {
        let label = match counts.and_then(|c| c.get(i).copied()) {
            Some(n) => format!("{} ({n})", tr(l.label())),
            None => tr(l.label()),
        };
        if toggle_button(ui, &label, shell.keywords.list == l).on_hover_text(tr(l.about())).clicked() {
            shell.keywords.list = l;
            shell.keywords.table.sort = None;
        }
        ui.add_space(4.0);
    }
    ui.add_space(4.0);
    limits(shell, ui);
    ui.add_space(4.0);
    let some = shell.keywords.view.as_ref().is_some_and(|v| !v.lines.is_empty());
    if light_button(ui, &tr("Export"), 94.5, Glyph::Upload, some).on_hover_text(tr("Export this list")).clicked() {
        export(shell, false);
    }
    ui.add_space(8.0);
    let w = ui.available_width();
    search_field(ui, &mut shell.keywords.search, w, "keyword_search", &tr("Search keywords and pages..."));
}

/// The row of controls in a bar above a table.
fn bar_row(ui: &mut Ui, rect: Rect) -> Ui {
    ui.painter().rect_filled(rect, 0.0, Theme::c().background);
    let top = rect.top() + Theme::BAR_INSET;
    let row = Rect::from_min_max(pos2(rect.left() + 8.5, top), pos2(rect.right() - 7.0, top + Theme::CONTROL_HEIGHT));
    let mut child = ui.new_child(UiBuilder::new().max_rect(row).layout(Layout::left_to_right(Align::Center)));
    child.spacing_mut().item_spacing = vec2(0.0, 0.0);
    child
}

/// The button with what the lists leave out.
fn limits(shell: &mut Shell, ui: &mut Ui) {
    let button = icon_button(ui, Glyph::Sliders, &tr("List Limits"));
    egui::Popup::menu(&button).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        let l = &mut shell.keywords.limits;
        egui::Grid::new("keyword_limits").num_columns(2).show(ui, |ui| {
            let name = ui.label(tr("Least Impressions")).id;
            ui.add(DragValue::new(&mut l.impressions).range(0..=1_000_000)).labelled_by(name);
            ui.end_row();
            let name = ui.label(tr("Close to the Top: First Position")).id;
            ui.add(DragValue::new(&mut l.near.0).range(1.0..=l.near.1).fixed_decimals(0)).labelled_by(name);
            ui.end_row();
            let name = ui.label(tr("Close to the Top: Last Position")).id;
            ui.add(DragValue::new(&mut l.near.1).range(l.near.0..=100.0).fixed_decimals(0)).labelled_by(name);
            ui.end_row();
        });
        if ui.add_enabled(*l != Limits::default(), egui::Button::new(tr("Reset"))).clicked() {
            *l = Limits::default();
        }
    });
}

fn export(shell: &mut Shell, pages: bool) {
    let (list, limits) = (shell.keywords.list, shell.keywords.limits);
    let name = format!("keywords_{}{}", list.id().replace('-', "_"), if pages { "_pages" } else { "" });
    let path = shell.table_path(&name);
    shell.run(Command::ExportKeywords { list, limits, pages, path });
}

/// What stands in the table's place before there are keywords, with a button for the next step.
fn nothing_yet(shell: &mut Shell, ui: &mut Ui) {
    let area = ui.available_rect_before_wrap();
    if shell.session.keyword_progress().asking {
        return placeholder(ui, &tr("Asking Search Console..."));
    }
    let missing = keywords_not_ready(&shell.session.config());
    let text = match &missing {
        Some(why) => format!("{}\n{}", tr("See which words people find your site with, from Google Search Console."), problem(why)),
        None => tr("See which words people find your site with, from Google Search Console."),
    };
    placeholder(ui, &text);
    let at = Rect::from_center_size(pos2(area.center().x, area.center().y + 64.0), vec2(260.0, 32.0)).intersect(area);
    let mut child = ui.new_child(UiBuilder::new().max_rect(at).layout(Layout::top_down(Align::Center)));
    let label = if missing.is_some() { "Search Console Settings..." } else { "Get Keywords" };
    if primary_button(&mut child, &tr(label), true).clicked() {
        if missing.is_some() { crate::config_window::open(shell, Page::SearchConsoleApi) } else { get(shell) }
    }
}

fn table(shell: &mut Shell, ui: &mut Ui) {
    let m = &mut shell.keywords;
    let Some(view) = &m.view else { return };
    let empty = if m.search.trim().is_empty() { tr("No keywords in this list") } else { tr("Nothing matches the search") };
    let area = ui.available_rect_before_wrap();
    let g = Grid { id: "keywords", name: &tr("Keywords"), headings: &HEADINGS, widths: &WIDTHS, numeric: &NUMERIC, empty: &empty };
    let ev = grid(ui, area, &g, &view.lines, &mut m.table, &mut m.picked);
    let k = &view.source.found;
    let mut from = format!("{}   {} – {}", k.property, k.days.0, k.days.1);
    if k.cut {
        from = format!("{from}   {}", tr("There are more: the row limit in the Search Console settings was reached"));
    }
    status_line(ui, area, &from, m.picked.rows.len(), view.lines.len());
    if let Some(resp) = &ev.response {
        resp.context_menu(|ui| copy_item(ui, &m.picked, &view.lines));
    }
    double_clicked(&mut shell.cell_popup, &ev, &HEADINGS, &view.lines);
}

/// The lower pane: the pages shown for the picked keywords.
pub fn pages(shell: &mut Shell, ui: &mut Ui) {
    ui.painter().rect_filled(ui.max_rect(), 0.0, Theme::c().background);
    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
    let full = ui.available_rect_before_wrap();
    let strip_h = Theme::TAB_HEIGHT + 4.0;
    let bar = full.with_max_y(full.top() + Theme::FILTER_BAR_HEIGHT);
    let some = shell.keywords.view.as_ref().is_some_and(|v| !v.lines.is_empty());
    let mut child = bar_row(ui, bar);
    if light_button(&mut child, &tr("Export"), 94.5, Glyph::Upload, some).on_hover_text(tr("Export the pages of every keyword in this list")).clicked() {
        export(shell, true);
    }
    let area = Rect::from_min_max(pos2(full.left(), bar.bottom()), pos2(full.right(), full.bottom() - strip_h));
    let m = &mut shell.keywords;
    if let Some(view) = &mut m.view {
        let want = (m.picked.clone(), m.pages_table.sort);
        if view.pages_for.as_ref() != Some(&want) {
            view.pages = pages_of(view, &want.0, want.1);
            view.pages_for = Some(want);
            m.pages_picked.clear();
        }
    }
    let none = Lines::new();
    let lines = m.view.as_ref().map_or(&none, |v| &v.pages);
    let empty = if m.picked.rows.is_empty() { tr("Pick a keyword to see the pages shown for it") } else { tr("No data") };
    let g = Grid { id: "keyword_pages", name: &tr("Pages"), headings: &PAGE_HEADINGS, widths: &PAGE_WIDTHS, numeric: &PAGE_NUMERIC, empty: &empty };
    let ev = grid(ui, area, &g, lines, &mut m.pages_table, &mut m.pages_picked);
    status_line(ui, area, "", m.pages_picked.rows.len(), lines.len());
    if let Some(resp) = &ev.response {
        resp.context_menu(|ui| {
            let urls: Vec<&String> = m.pages_picked.rows.iter().filter_map(|&r| lines.get(r)?.get(1)).collect();
            if ui.add_enabled(!urls.is_empty(), egui::Button::new(tr("Open in Browser"))).clicked() {
                open_in_browser(ui.ctx(), &urls);
                ui.close();
            }
            copy_item(ui, &m.pages_picked, lines);
        });
    }
    double_clicked(&mut shell.cell_popup, &ev, &PAGE_HEADINGS, lines);
    let strip = Rect::from_min_max(pos2(full.left(), full.bottom() - strip_h), full.max);
    tab_strip(&mut ui.new_child(UiBuilder::new().max_rect(strip)), "keyword_lower_tabs", &[TabSpec { label: &tr("Pages"), selected: true }], false, 0.0);
    ui.allocate_rect(full, Sense::hover());
}

/// The pages of the picked lines' keywords.
fn pages_of(view: &View, picked: &RowSelection, sort: Sort) -> Lines {
    let words: HashSet<&str> = picked.rows.iter().filter_map(|&r| view.lines.get(r)?.first()).map(String::as_str).collect();
    let all = view.source.found.list(view.source.list, &view.source.limits);
    let mut lines: Lines = all.into_iter().filter(|k| words.contains(k.words.as_str())).flat_map(page_cells).collect();
    sort_by_column(&mut lines, sort, |l, c| cell(l, c));
    lines
}

/// What tells the two tables apart.
struct Grid<'a> {
    id: &'a str,
    name: &'a str,
    headings: &'a [&'a str],
    widths: &'a [f32],
    numeric: &'a [bool],
    empty: &'a str,
}

/// One of the two tables, over `area` but for its status line.
fn grid(ui: &mut Ui, area: Rect, g: &Grid<'_>, lines: &Lines, state: &mut TableState, picked: &mut RowSelection) -> TableEvents {
    let Grid { id, name, headings, widths, numeric, empty } = *g;
    let headers: Vec<String> = headings.iter().map(|h| tr(h)).collect();
    state.ensure(widths);
    let frame = area.with_max_y(area.bottom() - Theme::TABLE_STATUS_HEIGHT);
    let now = picked.clone();
    let marked = |r: usize| now.rows.contains(&r);
    let table = DataTable {
        id,
        name,
        headers: &headers,
        numeric,
        rows: lines.len(),
        selected: now.focus,
        marked: Some(&marked),
        row_numbers: true,
        chooser: false,
        empty: Some(empty),
        tree: None,
        marks: None,
    };
    let ev = table.show(&mut ui.new_child(UiBuilder::new().max_rect(frame.shrink(1.0))), state, |r, c| lines.get(r).map(|l| cell(l, c)).unwrap_or_default());
    ui.painter().rect_stroke(frame, 0.0, Stroke::new(1.0, Theme::c().border_faint), egui::StrokeKind::Inside);
    picked.apply(&ev, lines.len());
    ev
}

fn status_line(ui: &Ui, area: Rect, left: &str, picked: usize, all: usize) {
    let line = area.with_min_y(area.bottom() - Theme::TABLE_STATUS_HEIGHT);
    let p = ui.painter();
    p.rect_filled(line, 0.0, Theme::c().surface);
    let (font, colour) = (Theme::font(Theme::FONT), Theme::c().text);
    let counts = format!("{} {picked}  {} {all}", tr("Selected Cells:"), tr("Total:"));
    let right = p.text(pos2(line.right() - 8.0, line.center().y), Align2::RIGHT_CENTER, counts, font.clone(), colour);
    let text = elide_in(p, left.into(), right.left() - line.left() - 24.0, &font);
    p.text(pos2(line.left() + 8.0, line.center().y), Align2::LEFT_CENTER, text, font, colour);
    let said = ui.interact(line, ui.scope_id().with(("keyword_status", area.top() as i32)), Sense::hover());
    said.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, left));
}

fn copy_item(ui: &mut Ui, picked: &RowSelection, lines: &Lines) {
    if ui.add_enabled(!picked.rows.is_empty(), egui::Button::new(tr("Copy"))).clicked() {
        let columns = lines.first().map_or(0, Vec::len);
        ui.ctx().copy_text(rows_text(picked.rows.iter().copied(), columns, |r, c| lines.get(r).map(|l| cell(l, c)).unwrap_or_default()));
        ui.close();
    }
}

/// A double-clicked cell is shown whole.
fn double_clicked(popup: &mut Option<(String, String)>, ev: &TableEvents, headings: &[&str], lines: &Lines) {
    if let Some((row, col)) = ev.double_clicked_row.zip(ev.clicked_col)
        && let Some(heading) = headings.get(col)
    {
        *popup = lines.get(row).map(|l| (tr(heading), cell(l, col)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_hand::Hand;
    use crawlcraft_core::keywords::{Row, Shown};
    use crawlcraft_engine::CrawlMode;

    fn found() -> Keywords {
        let row = |words: &str, page: Option<&str>, impressions, position| Row {
            words: words.into(),
            page: page.map(Into::into),
            shown: Shown { clicks: 1, impressions, position },
        };
        let days = ("2026-12-01".parse().expect("day"), "2026-12-30".parse().expect("day"));
        Keywords::new(
            "https://a.test/".into(),
            days,
            false,
            vec![row("home", None, 90, 1.0), row("red shoes", None, 40, 8.0)],
            vec![row("home", Some("https://a.test/"), 90, 1.0), row("red shoes", Some("https://a.test/shoes"), 40, 8.0)],
        )
    }

    /// The mode with two keywords in it, without asking Google.
    fn shell() -> Shell {
        let mut shell = Shell::default();
        enter(&mut shell);
        shell.session.show_keywords(found());
        shell
    }

    fn words(shell: &mut Shell) -> Vec<String> {
        refresh(shell);
        shell.keywords.view.iter().flat_map(|v| &v.lines).map(|l| cell(l, 0)).collect()
    }

    #[test]
    fn a_list_and_the_search_choose_the_lines_and_a_pick_lists_its_pages() {
        let (mut shell, hand) = (shell(), Hand::new());
        assert_eq!(words(&mut shell).len(), 2);
        hand.click("Close to the Top (1)", &mut |ui| show(&mut shell, ui));
        assert_eq!(words(&mut shell), ["red shoes"]);
        shell.keywords.list = List::All;
        shell.keywords.search = "/SHOES".into();
        assert_eq!(words(&mut shell), ["red shoes"], "the page is searched too");

        shell.keywords.picked.rows.insert(0);
        hand.names(&mut |ui| pages(&mut shell, ui));
        let listed = |shell: &Shell| shell.keywords.view.as_ref().map(|v| v.pages.iter().map(|l| cell(l, 1)).collect::<Vec<_>>());
        assert_eq!(listed(&shell), Some(vec!["https://a.test/shoes".to_string()]));
        shell.keywords.search.clear();
        words(&mut shell);
        assert!(shell.keywords.picked.rows.is_empty(), "another keyword may be in the picked place now");
    }

    #[test]
    fn the_crawl_behind_the_mode_is_neither_changed_nor_lost() {
        let mut shell = Shell::default();
        shell.run(Command::StartList("http://127.0.0.1:1/".into()));
        shell.session.wait(|_| {});
        enter(&mut shell);
        assert!(!crate::menu::enabled(&shell, crate::menu::MenuAction::New), "the crawl can't be seen, so it isn't cleared");
        shell.run(Command::Remove(vec!["http://127.0.0.1:1/".into()]));
        assert!(shell.message.as_ref().is_some_and(|m| m.1), "nor changed");
        let mode = shell.mode;
        crate::list_mode::set_mode(&mut shell, mode);
        assert_eq!((shell.keywords.on, shell.session.progress().total), (false, 1));

        enter(&mut shell);
        assert!(crate::compare::enter(&mut shell) && !shell.keywords.on, "one mode at a time");
        assert_eq!(shell.session.progress().total, 0, "Compare closes the crawl, also from here");
        enter(&mut shell);
        assert!(shell.keywords.on && !shell.compare.on);
        shell.run(Command::StartList("http://127.0.0.1:1/other".into()));
        assert!(!shell.keywords.on, "a new crawl is shown");
        crate::list_mode::set_mode(&mut shell, CrawlMode::Spider);
    }

    #[test]
    fn without_a_sign_in_the_screen_says_what_is_missing() {
        let (mut shell, hand) = (Shell::default(), Hand::new());
        enter(&mut shell);
        hand.click("Search Console Settings...", &mut |ui| show(&mut shell, ui));
        assert!(shell.show_config && shell.config_ui.page == Page::SearchConsoleApi);
    }

    #[test]
    fn every_text_is_translated() {
        use crate::i18n::{Lang, tr_in};
        let texts = List::ALL.into_iter().flat_map(|l| [l.label(), l.about()]).chain(HEADINGS).chain(PAGE_HEADINGS);
        for text in texts.chain([crawlcraft_engine::keywords::NO_WORDS, "Get Keywords", "Keywords Mode:", "Not available in Keywords mode"]) {
            assert_ne!(tr_in(Lang::Turkish, text), text);
        }
    }
}
