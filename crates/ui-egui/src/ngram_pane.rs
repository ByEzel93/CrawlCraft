//! The lower window's N-grams tab: the words and phrases the selected pages use, and beside them
//! the pages that use the picked ones, or a word cloud.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crawlcraft_core::extraction::Item;
use crawlcraft_core::ngrams::{Counts, MOST_WORDS, Source};
use crawlcraft_core::tabs::Column;
use crawlcraft_engine::ngrams::Count;
use crawlcraft_engine::reports::Table;
use crawlcraft_engine::{Command, SpiderState};
use egui::{Stroke, Ui};

use crate::Shell;
use crate::i18n::{tr, tr_args};
use crate::table_search::{self, Place, RowSearch};
use crate::theme::Theme;
use crate::widgets::{self, DataTable, Glyph, RowSelection, TabSpec, TableState, placeholder};
use crate::word_cloud::{CloudLook, Shown};

/// The time a frame spends on counting.
const FRAME: Duration = Duration::from_millis(12);
/// Up to this many pages are counted again whenever the crawl brings something new.
const FEW: usize = 20;
/// The column of the text's own count: the one the table is first sorted by.
const BODY: usize = 3;

pub const HEADERS: [&str; 9] =
    ["N-gram", "Total", "Density", "Body Text", "Body Text (Unlinked)", "Headings", "Title", "Inlinks Anchor Text", "Inlinks Alt Text"];
const WIDTHS: [f32; HEADERS.len()] = [160.0, 70.0, 80.0, 95.0, 160.0, 85.0, 60.0, 150.0, 170.0];
pub const PAGE_HEADERS: [&str; 15] = [
    "URL",
    "N-gram",
    "Total",
    "Density",
    "Unique Inlinks",
    "Inlinks",
    "Crawl Depth",
    "Link Score",
    "% of Total",
    "Body Text",
    "Body Text (Unlinked)",
    "Headings",
    "Title",
    "Inlinks Anchor Text",
    "Inlinks Alt Text",
];

const PAGE_WIDTHS: [f32; PAGE_HEADERS.len()] = [230.0, 110.0, 70.0, 80.0, 170.0, 120.0, 110.0, 110.0, 100.0, 95.0, 160.0, 85.0, 60.0, 150.0, 170.0];

/// What a count is of: the pages, the words in an n-gram, and the data's generation.
type Key = (Vec<String>, usize, u64);

/// The source filter, the search and the sort.
type Arrangement = (Option<Source>, String, Option<(usize, bool)>);

/// A table's rows as they are shown: each n-gram's or page's cells, after the filter and the sort.
#[derive(Default)]
struct Rows {
    all: Vec<(Vec<String>, Counts)>,
    shown: Vec<usize>,
    /// What `shown` was made for.
    made: Option<Arrangement>,
}

pub struct State {
    share: f32,
    words: usize,
    /// The source whose n-grams are shown, in the table and in the list of pages.
    source: Option<Source>,
    page_source: Option<Source>,
    cloud_open: bool,
    counting: Option<(Key, Count)>,
    counted: Option<Key>,
    /// How many n-grams the pages' text has: what the density is of.
    text: u32,
    grams: Rows,
    selection: RowSelection,
    table: TableState,
    listing: Option<(Key, Vec<String>, Count)>,
    listed: Option<(Key, Vec<String>)>,
    pages: Rows,
    page_selection: RowSelection,
    page_table: TableState,
    cloud: Shown,
    /// The cloud has to be laid out again.
    fresh: bool,
}

impl State {
    /// How many n-grams are picked.
    pub fn picked(&self) -> usize {
        self.selection.rows.len()
    }
}

impl Default for State {
    fn default() -> Self {
        State {
            share: 0.5,
            words: 1,
            source: None,
            page_source: None,
            cloud_open: false,
            counting: None,
            counted: None,
            text: 0,
            grams: Rows::default(),
            selection: RowSelection::default(),
            table: TableState { widths: WIDTHS.to_vec(), sort: Some((BODY, false)), ..TableState::default() },
            listing: None,
            listed: None,
            pages: Rows::default(),
            page_selection: RowSelection::default(),
            page_table: TableState { widths: PAGE_WIDTHS.to_vec(), sort: Some((2, false)), ..TableState::default() },
            cloud: Shown::default(),
            fresh: true,
        }
    }
}

impl Rows {
    fn set(&mut self, all: Vec<(Vec<String>, Counts)>) {
        (self.all, self.made) = (all, None);
    }

    /// Works out the rows to show, when something changed; tells whether it did.
    fn arrange(&mut self, source: Option<Source>, (text, search): &(String, Arc<RowSearch>), sort: Option<(usize, bool)>) -> bool {
        let now = (source, text.clone(), sort);
        if self.made.as_ref() == Some(&now) {
            return false;
        }
        let fits = |(cells, counts): &(Vec<String>, Counts)| {
            (source.is_none() || counts.uses(source) > 0) && search.wants(|c| cells.get(c).cloned().unwrap_or_default())
        };
        self.shown = (0..self.all.len()).filter(|&i| self.all.get(i).is_some_and(fits)).collect();
        // Equal rows follow the first column.
        self.shown.sort_by(|&a, &b| self.all.get(a).map(|row| &row.0).cmp(&self.all.get(b).map(|row| &row.0)));
        widgets::sort_by_column(&mut self.shown, sort, |&i, col| self.all.get(i).and_then(|row| row.0.get(col)).cloned().unwrap_or_default());
        self.made = Some(now);
        true
    }

    fn cell(&self, row: usize, col: usize) -> String {
        self.shown.get(row).and_then(|&i| self.all.get(i)).and_then(|row| row.0.get(col)).cloned().unwrap_or_default()
    }

    fn export(&self, headers: &[&str]) -> Table {
        Table {
            headers: headers.iter().map(|h| (*h).to_string()).collect(),
            rows: self.shown.iter().filter_map(|&i| self.all.get(i)).map(|row| row.0.clone()).collect(),
        }
    }
}

fn percent(part: u32, whole: u32) -> String {
    format!("{:.2}%", if whole == 0 { 0.0 } else { f64::from(part) * 100.0 / f64::from(whole) })
}

/// The source and length choices beside Export.
pub fn toolbar(shell: &mut Shell, ui: &mut Ui, urls: &[String]) {
    let ready = !urls.is_empty() && !shell.ngrams.grams.shown.is_empty();
    let tip = if urls.is_empty() { "No URL selected" } else { "Export the rows shown to a CSV file in Downloads" };
    if widgets::light_button(ui, &tr("Export"), 94.5, Glyph::Upload, ready).on_hover_text(tr(tip)).clicked() {
        let (table, path) = (shell.ngrams.grams.export(&HEADERS), shell.table_path("ngrams"));
        shell.run(Command::ExportTable { table, path });
    }
    ui.add_space(6.0);
    let s = &mut shell.ngrams;
    source_choice(ui, "ngram_source", &mut s.source);
    let name = |n: usize| tr_args("{0}-gram", &[&n.to_string()]);
    let resp = egui::ComboBox::from_id_salt("ngram_words").width(70.0).selected_text(name(s.words)).show_ui(ui, |ui| {
        for n in 1..=MOST_WORDS {
            if widgets::dropdown_item(ui, n == s.words, &name(n), None).clicked() {
                s.words = n;
            }
        }
    });
    let label = format!("{}: {}", tr("Words in an n-gram"), name(s.words));
    resp.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, label.clone()));
}

fn source_choice(ui: &mut Ui, id: &str, source: &mut Option<Source>) {
    let name = |s: Option<Source>| tr(s.map_or("All", Source::label));
    let resp = egui::ComboBox::from_id_salt(id).width(120.0).selected_text(name(*source)).show_ui(ui, |ui| {
        for s in std::iter::once(None).chain(Source::ALL.map(Some)) {
            if widgets::dropdown_item(ui, s == *source, &name(s), None).clicked() {
                *source = s;
            }
        }
    });
    let label = format!("{}: {}", tr("Source"), name(*source));
    resp.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, label.clone()));
    ui.add_space(4.0);
}

/// Draws the tab; returns how many n-grams are listed.
pub fn show(shell: &mut Shell, ui: &mut Ui, urls: &[String]) -> usize {
    count(shell, ui.ctx(), urls);
    let search = searched(shell, shell.lower_place());
    let s = &mut shell.ngrams;
    if s.counted.as_ref().is_none_or(|k| k.0 != urls || k.1 != s.words) {
        let done = s.counting.as_ref().map_or(0.0, |(_, c)| c.progress());
        placeholder(ui, &format!("{} {:.0}%", tr("Counting n-grams..."), done * 100.0));
        return 0;
    }
    if s.grams.all.is_empty() {
        let kept = shell.session.with_data(|d| urls.iter().filter_map(|u| d.get(u)).any(|r| r.html().is_some()));
        let on = shell.session.config().extracts(Item::Html);
        placeholder(
            ui,
            &tr(if kept || on { "No n-grams on these pages" } else { "Only available when HTML is stored. Turn it on in Configuration > Crawl > Extraction." }),
        );
        return 0;
    }
    let before: Vec<String> = s.selection.rows.iter().map(|&r| s.grams.cell(r, 0)).collect();
    if s.grams.arrange(s.source, &search, s.table.sort) {
        // The picked n-grams stay picked wherever they are now.
        let picked: HashSet<&str> = before.iter().map(String::as_str).collect();
        s.selection.rows = (0..s.grams.shown.len()).filter(|&r| picked.contains(s.grams.cell(r, 0).as_str())).collect();
        s.selection.focus = s.selection.rows.first().copied();
        s.selection.anchor = s.selection.focus;
        s.fresh = true;
    }
    let area = ui.available_rect_before_wrap();
    let (left, right) = widgets::split(ui, "ngram_edge", area, &mut s.share, true);
    table(&mut ui.new_child(egui::UiBuilder::new().max_rect(left)), "N-grams", &HEADERS, (&s.grams, &mut s.selection, &mut s.table), 0);
    ui.painter().vline(right.left(), right.y_range(), Stroke::new(1.0, Theme::c().border));
    let shown = s.grams.shown.len();
    side(shell, &mut ui.new_child(egui::UiBuilder::new().max_rect(right)), urls);
    shown
}

/// The text in the search field of one of the two tables, and what it asks for.
fn searched(shell: &mut Shell, place: Place) -> (String, Arc<RowSearch>) {
    (shell.lower_text(place), shell.lower_searched(place))
}

/// Goes on counting, or starts when the pages, the length or the crawl changed.
fn count(shell: &mut Shell, ctx: &egui::Context, urls: &[String]) {
    let key: Key = (urls.to_vec(), shell.ngrams.words, shell.session.view_generation());
    let same = |k: &Key| k.0 == key.0 && k.1 == key.1;
    let may_wait = urls.len() > FEW && shell.session.state() == SpiderState::Active;
    let current = |k: &Key| same(k) && (k.2 == key.2 || may_wait);
    let s = &mut shell.ngrams;
    // A count on its way is finished even if the crawl went on meanwhile.
    if !s.counted.as_ref().is_some_and(current) && !s.counting.as_ref().is_some_and(|(k, _)| same(k)) {
        let area = shell.session.config().content_area;
        let new = shell.session.with_data(|d| Count::new(d, key.0.clone(), key.1, &area));
        s.counting = Some((key, new));
    }
    let Some((_, job)) = &mut s.counting else { return };
    if !shell.session.with_data(|d| job.go_on(d, Instant::now() + FRAME)) {
        return ctx.request_repaint();
    }
    let Some((key, job)) = s.counting.take() else { return };
    s.text = job.found.values().map(|c| c.of(Source::Body)).sum();
    let cells = |gram: String, c: &Counts| {
        let counts = Source::ALL.map(|s| c.of(s).to_string());
        [gram, c.total().to_string(), percent(c.of(Source::Body), s.text)].into_iter().chain(counts).collect()
    };
    s.grams.set(job.found.into_iter().map(|(gram, c)| (cells(gram, &c), c)).collect());
    (s.counted, s.listed) = (Some(key), None);
}

/// The pages that use the picked n-grams, or the cloud.
fn side(shell: &mut Shell, ui: &mut Ui, urls: &[String]) {
    let s = &mut shell.ngrams;
    let (pages, cloud) = (tr("URLs"), tr("Word Cloud"));
    let tabs = [TabSpec { label: &pages, selected: !s.cloud_open }, TabSpec { label: &cloud, selected: s.cloud_open }];
    if let (Some(i), _) = widgets::tab_strip(ui, "ngram_side", &tabs, true, 0.0) {
        s.cloud_open = i == 1;
    }
    if s.cloud_open {
        return show_cloud(s, ui);
    }
    let bar = ui.available_rect_before_wrap();
    let bar = bar.with_max_y(bar.top() + Theme::FILTER_BAR_HEIGHT);
    ui.allocate_rect(bar, egui::Sense::hover());
    ui.painter().rect_filled(bar, 0.0, Theme::c().background);
    let mut row = ui.new_child(egui::UiBuilder::new().max_rect(bar.shrink2(egui::vec2(6.0, 0.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
    if widgets::light_button(&mut row, &tr("Export"), 94.5, Glyph::Upload, !s.pages.shown.is_empty()).clicked() {
        let (table, path) = (s.pages.export(&PAGE_HEADERS), shell.table_path("ngram_urls"));
        shell.run(Command::ExportTable { table, path });
    }
    row.add_space(6.0);
    source_choice(&mut row, "ngram_page_source", &mut shell.ngrams.page_source);
    let width = (row.available_width() - 2.0).max(80.0);
    table_search::lower_field(shell, &mut row, width, Place::NgramPages);
    list_pages(shell, ui.ctx(), urls);
    let search = searched(shell, Place::NgramPages);
    let s = &mut shell.ngrams;
    if s.selection.rows.is_empty() {
        return placeholder(ui, &tr("No n-gram selected"));
    }
    if s.listed.is_none() {
        return placeholder(ui, &tr("Counting n-grams..."));
    }
    if s.pages.arrange(s.page_source, &search, s.page_table.sort) {
        s.page_selection.clear();
    }
    let opened = table(ui, "URLs", &PAGE_HEADERS, (&s.pages, &mut s.page_selection, &mut s.page_table), 1);
    shell.open_pages(ui.ctx(), opened);
}

/// Finds the pages that use the picked n-grams, again only when those change.
fn list_pages(shell: &mut Shell, ctx: &egui::Context, urls: &[String]) {
    let s = &mut shell.ngrams;
    let Some(key) = s.counted.clone() else { return };
    let picked: Vec<String> = s.selection.rows.iter().map(|&r| s.grams.cell(r, 0)).collect();
    if picked.is_empty() {
        (s.listing, s.listed) = (None, None);
        return;
    }
    let is = |k: &Key, p: &[String]| *k == key && p == picked;
    if s.listed.as_ref().is_some_and(|(k, p)| is(k, p)) {
        return;
    }
    if !s.listing.as_ref().is_some_and(|(k, p, _)| is(k, p)) {
        let area = shell.session.config().content_area;
        let wanted = picked.iter().cloned().collect();
        let new = shell.session.with_data(|d| Count::by_page(d, urls.to_vec(), key.1, &area, wanted));
        s.listing = Some((key, picked, new));
    }
    let Some((_, _, job)) = &mut s.listing else { return };
    if !shell.session.with_data(|d| job.go_on(d, Instant::now() + FRAME)) {
        return ctx.request_repaint();
    }
    let a = shell.analysis();
    let s = &mut shell.ngrams;
    let Some((key, picked, job)) = s.listing.take() else { return };
    let rows = shell.session.with_data(|d| {
        let row = |(url, gram, c): (String, String, Counts)| {
            let of = |column: Column| d.get(&url).map(|r| column.value(r, &a)).unwrap_or_default();
            let links = [Column::UniqueInlinks, Column::Inlinks, Column::CrawlDepth, Column::LinkScore].map(of);
            let share = format!("{:.2}%", a.share_of_pages(&url));
            let start = [url.clone(), gram, c.total().to_string(), percent(c.of(Source::Body), s.text)];
            let cells = start.into_iter().chain(links).chain([share]).chain(Source::ALL.map(|s| c.of(s).to_string())).collect();
            (cells, c)
        };
        job.by_page.into_iter().map(row).collect()
    });
    s.pages.set(rows);
    s.page_selection.clear();
    s.listed = Some((key, picked));
}

fn show_cloud(s: &mut State, ui: &mut Ui) {
    let mut words: Vec<(usize, &str, u32)> = s
        .grams
        .shown
        .iter()
        .enumerate()
        .filter_map(|(row, &i)| s.grams.all.get(i).map(|(cells, counts)| (row, cells.first().map_or("", String::as_str), counts.uses(s.source))))
        .filter(|w| w.2 > 0)
        .collect();
    words.sort_by(|a, b| b.2.cmp(&a.2).then(a.1.cmp(b.1)));
    let look = CloudLook::beside();
    words.truncate(look.words);
    let given: Vec<(&str, u32)> = words.iter().map(|w| (w.1, w.2)).collect();
    if let Some(picked) = s.cloud.show(ui, &given, &look, std::mem::take(&mut s.fresh)).and_then(|i| words.get(i)) {
        s.selection.rows = std::iter::once(picked.0).collect();
        (s.selection.focus, s.selection.anchor) = (Some(picked.0), Some(picked.0));
        s.table.scroll_to = Some(picked.0);
    }
}

/// Draws one of the two tables with its menu. The columns up to `texts` hold no numbers.
/// Returns the pages to open in the browser.
fn table(ui: &mut Ui, title: &str, headers: &[&str], (rows, selection, state): (&Rows, &mut RowSelection, &mut TableState), texts: usize) -> Vec<String> {
    let shown: Vec<String> = headers.iter().map(|h| tr(h)).collect();
    let numeric: Vec<bool> = (0..headers.len()).map(|c| c > texts).collect();
    let picked = selection.clone();
    let marked = |r: usize| picked.rows.contains(&r);
    let ev = DataTable {
        id: title,
        name: &tr(title),
        headers: &shown,
        numeric: &numeric,
        rows: rows.shown.len(),
        selected: picked.focus,
        marked: Some(&marked),
        row_numbers: false,
        chooser: false,
        empty: Some(&tr("Nothing matches the search")),
        tree: None,
        marks: None,
    }
    .show(ui, state, |r, c| rows.cell(r, c));
    selection.apply(&ev, rows.shown.len());
    let at = state.menu_cell;
    let mut opened = Vec::new();
    if let Some(resp) = &ev.response {
        resp.context_menu(|ui| {
            if ui.button(tr("Copy")).clicked() {
                ui.ctx().copy_text(at.map(|(r, c)| rows.cell(r, c)).unwrap_or_default());
            }
            if texts > 0 && ui.button(tr("Open in Browser")).clicked() {
                opened = selection.rows.iter().map(|&r| rows.cell(r, 0)).collect();
            }
        });
    }
    opened
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_are_sorted_by_value_and_filtered_by_source() {
        let row = |name: &str, n: &str| (vec![name.to_string(), n.to_string()], Counts::default());
        let mut rows = Rows::default();
        rows.set(vec![row("b", "9"), row("c", "10"), row("a", "9")]);
        let all = Default::default();
        assert!(rows.arrange(None, &all, Some((1, false))));
        assert_eq!((0..3).map(|r| rows.cell(r, 0)).collect::<String>(), "cab");
        assert!(!rows.arrange(None, &all, Some((1, false))), "nothing changed");
        rows.arrange(Some(Source::Title), &all, None);
        assert!(rows.shown.is_empty(), "none is used in a title");
        assert_eq!((percent(1, 8), percent(1, 0)), ("12.50%".to_string(), "0.00%".to_string()));
    }
}
