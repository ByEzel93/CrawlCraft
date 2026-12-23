//! The right-hand panel's Semantic Search tab: the pages nearest in meaning to a search term, or the
//! centroid of the crawl with the pages furthest from it.

use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use crawlcraft_core::CrawlConfig;
use crawlcraft_core::embeddings::{self, Centroid, EmbeddingChecks, Hit, SearchChoices};
use crawlcraft_core::segments::Pick;
use crawlcraft_engine::Command;
use crawlcraft_engine::semantic_search::{Found, Listed};
use egui::{Rect, RichText, Sense, Stroke, Ui, pos2, vec2};

use crate::Shell;
use crate::custom_window::combo;
use crate::i18n::{tr, tr_args};
use crate::pages_dialog::{Note, note, spin};
use crate::segments_pane::{bar, pick_name};
use crate::theme::Theme;
use crate::widgets::{self, DataTable, Glyph, TableState, heading, icon_button, light_button, placeholder, search_field};

/// Work that takes longer than this shows a window to stop it with.
const PATIENCE: Duration = Duration::from_millis(400);

const VIEWS: [Listed; 2] = [Listed::Search, Listed::Outliers];

fn view_label(view: Listed) -> &'static str {
    match view {
        Listed::Search => "Cosine Similarity Search",
        Listed::Outliers => "Centroid",
    }
}

pub struct State {
    view: Listed,
    /// The prompt whose numbers are used; until one is chosen here, the one in the settings.
    prompt: Option<String>,
    term: String,
    search: List,
    outliers: List,
    /// The page nearest the centroid.
    nearest: Option<Hit>,
    running: Option<(Instant, Running)>,
    failed: Option<String>,
    /// How many pages the prompt was run on and how many have numbers, for a data generation.
    counts: Option<(u64, String, (usize, usize))>,
}

impl Default for State {
    fn default() -> Self {
        State {
            view: Listed::Search,
            prompt: None,
            term: String::new(),
            search: List::default(),
            outliers: List::default(),
            nearest: None,
            running: None,
            failed: None,
            counts: None,
        }
    }
}

enum Running {
    Search(Receiver<Found>),
    Centroid(Receiver<Option<Centroid>>),
}

/// The pages one view lists.
struct List {
    choices: SearchChoices,
    /// Whether what is listed is the result of a run.
    ran: bool,
    hits: Vec<Hit>,
    /// The lines of the table, in the order shown.
    rows: Vec<Vec<String>>,
    /// The view's generation `rows` were made in: a page's segments can change.
    made: u64,
    /// The sort `rows` are in.
    sorted: Option<(usize, bool)>,
    ranges: Vec<(String, Vec<usize>)>,
    table: TableState,
    /// The address of the chosen line.
    selected: Option<String>,
    /// The table's share of the height; the chart has the rest.
    share: f32,
}

impl Default for List {
    fn default() -> Self {
        List {
            choices: SearchChoices::default(),
            ran: false,
            hits: Vec::new(),
            rows: Vec::new(),
            made: 0,
            sorted: None,
            ranges: Vec::new(),
            table: TableState::default(),
            selected: None,
            share: 0.6,
        }
    }
}

impl List {
    fn clear(&mut self) {
        (self.ran, self.selected) = (false, None);
        (self.hits, self.rows, self.ranges) = Default::default();
    }

    fn fill(&mut self, of: Listed, hits: Vec<Hit>, a: &crawlcraft_core::Analysis) {
        let scores: Vec<f64> = hits.iter().map(|h| h.score).collect();
        self.ranges = embeddings::score_ranges(&scores).into_iter().map(|(name, n)| (name, vec![n])).collect();
        self.rows = of.table(&hits, a).rows;
        (self.ran, self.selected, self.sorted, self.hits) = (true, None, None, hits);
    }
}

impl State {
    fn list(&mut self, of: Listed) -> &mut List {
        match of {
            Listed::Search => &mut self.search,
            Listed::Outliers => &mut self.outliers,
        }
    }
}

/// The prompt in use, if the settings have it.
pub(crate) fn prompt(shell: &Shell, c: &CrawlConfig) -> Option<String> {
    let has = |name: &&String| EmbeddingChecks::prompts(&c.ai).any(|p| p.name.trim() == name.trim());
    shell.semantic.prompt.as_ref().filter(has).or(Some(&c.embeddings.prompt).filter(has)).map(|p| p.trim().to_string())
}

/// A list of the prompts whose numbers can be compared; `chosen` is the name of one.
pub(crate) fn prompt_list(ui: &mut Ui, id: &str, c: &crawlcraft_core::ai::AiConfig, chosen: &mut String) {
    let name = |p: &crawlcraft_core::ai::Prompt| format!("{}: {}", p.provider.label(), p.name.trim());
    let shown = EmbeddingChecks::prompts(c).find(|p| p.name.trim() == *chosen).map(name).unwrap_or_default();
    let list = egui::ComboBox::from_id_salt(id).selected_text(&shown).width(Theme::FIELD).truncate().show_ui(ui, |ui| {
        for p in EmbeddingChecks::prompts(c) {
            if widgets::dropdown_item(ui, p.name.trim() == *chosen, &name(p), None).clicked() {
                *chosen = p.name.trim().to_string();
            }
        }
    });
    let label = format!("{}: {shown}", tr("Embedding Prompt"));
    list.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, &label));
}

pub fn pane(shell: &mut Shell, ui: &mut Ui) {
    let config = shell.session.config();
    receive(shell, ui);
    if !config.embeddings.enabled {
        let steps = [
            "To use Semantic Search:",
            "• Add a prompt of the kind Embeddings to an AI provider",
            "• Connect to the provider",
            "• Turn on Configuration > Content > Embeddings",
            "• Choose the prompt there",
        ];
        return placeholder(ui, &steps.map(tr).join("\n"));
    }
    let Some(name) = prompt(shell, &config) else {
        return placeholder(ui, &tr("Add a prompt of the kind Embeddings in Configuration > API Access > AI"));
    };
    let mut chosen = name.clone();
    let mut row = bar(ui);
    row.label(tr("Embedding Prompt"));
    prompt_list(&mut row, "semantic_prompt", &config.ai, &mut chosen);
    let mut row = bar(ui);
    row.label(tr("Embedding Display"));
    combo(&mut row, "semantic_view", &mut shell.semantic.view, &VIEWS, view_label, 200.0);
    if chosen != name {
        shell.semantic.prompt = Some(chosen.clone());
        run(shell, &chosen);
    }
    let area = ui.available_rect_before_wrap();
    let (body, foot) = area.split_top_bottom_at_y((area.bottom() - Theme::CONTROL_HEIGHT).max(area.top()));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body));
    match shell.semantic.view {
        Listed::Search => search(shell, &mut child, &chosen),
        Listed::Outliers => centroid(shell, &mut child, &chosen),
    }
    status(shell, ui, foot, &config, &chosen);
    ui.allocate_rect(area, Sense::hover());
    windows(shell, ui.ctx());
}

/// Fills the view shown again.
fn run(shell: &mut Shell, prompt: &str) {
    let view = shell.semantic.view;
    shell.semantic.running = None;
    shell.semantic.list(view).clear();
    let choices = shell.semantic.list(view).choices;
    let running = match view {
        Listed::Search => {
            let term = shell.semantic.term.trim().to_string();
            if term.is_empty() {
                return;
            }
            Running::Search(shell.session.search_meaning(prompt.to_string(), term, choices))
        }
        Listed::Outliers => {
            shell.semantic.nearest = None;
            Running::Centroid(shell.session.find_centroid(prompt.to_string(), choices))
        }
    };
    shell.semantic.running = Some((Instant::now(), running));
}

/// Takes in what a run came to.
fn receive(shell: &mut Shell, ui: &Ui) {
    let Some((since, running)) = shell.semantic.running.take() else { return };
    let (view, found) = match &running {
        Running::Search(from) => (Listed::Search, from.try_recv()),
        Running::Centroid(from) => {
            let found = from.try_recv().map(|c| {
                let (nearest, outliers) = c.map(|c| (c.nearest, c.outliers)).unzip();
                shell.semantic.nearest = nearest;
                Ok(outliers.unwrap_or_default())
            });
            (Listed::Outliers, found)
        }
    };
    match found {
        Ok(Ok(hits)) => {
            let a = shell.analysis();
            shell.semantic.list(view).fill(view, hits, &a);
        }
        Ok(Err(why)) => shell.semantic.failed = Some(why),
        Err(TryRecvError::Empty) => {
            shell.semantic.running = Some((since, running));
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }
        Err(TryRecvError::Disconnected) => {}
    }
}

/// The window to stop a long run with, and the one that says why a search failed.
fn windows(shell: &mut Shell, ctx: &egui::Context) {
    if let Some((since, running)) = &shell.semantic.running
        && since.elapsed() > PATIENCE
    {
        let (title, text) = match running {
            Running::Search(_) => ("Semantic Search", "Searching..."),
            Running::Centroid(_) => ("Centroid", "Calculating the centroid..."),
        };
        let mut open = true;
        let shown = widgets::dialog(tr(title), ctx).id(egui::Id::unique("semantic_running")).resizable(false).open(&mut open).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(tr(text));
            });
            ui.add_space(8.0);
            ui.vertical_centered(|ui| ui.button(tr("Cancel")).clicked()).inner
        });
        if !open || shown.and_then(|s| s.inner) == Some(true) {
            shell.semantic.running = None;
        }
    }
    if let Some(why) = &shell.semantic.failed {
        let mut open = true;
        let shown = widgets::dialog(tr("Error from API"), ctx).id(egui::Id::unique("semantic_failed")).resizable(false).open(&mut open).show(ctx, |ui| {
            ui.set_max_width(380.0);
            ui.label(tr("The search term couldn't be turned into an embedding. Check the settings of the AI provider."));
            ui.add_space(6.0);
            ui.add(egui::Label::new(RichText::new(tr(why)).color(Theme::c().danger)).wrap());
            ui.add_space(8.0);
            ui.vertical_centered(|ui| ui.button(tr("OK")).clicked()).inner
        });
        if !open || shown.and_then(|s| s.inner) == Some(true) {
            shell.semantic.failed = None;
        }
    }
}

/// What a view is about, over the rest of it.
fn about(ui: &mut Ui, text: &str) {
    let room = ui.available_rect_before_wrap().shrink2(vec2(6.5, 0.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(room));
    note(&mut child, Note::Info, &tr(text), |_| {});
    let used = child.min_rect();
    ui.advance_cursor_after_rect(used);
}

fn search(shell: &mut Shell, ui: &mut Ui, prompt: &str) {
    about(ui, "Finds the pages of this crawl that are closest in meaning to a search term. It compares embeddings, so a page needn't contain the words.");
    heading(ui, &tr("Search Query"));
    let mut row = bar(ui);
    let width = row.available_width();
    let field = search_field(&mut row, &mut shell.semantic.term, width, "semantic_term", &tr("Semantic Search..."));
    if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
        run(shell, prompt);
    }
    if field.changed() && shell.semantic.term.is_empty() {
        shell.semantic.running = None;
        shell.semantic.search.clear();
    }
    heading(ui, &tr("Search Results"));
    controls(shell, ui, prompt);
    results(shell, ui);
}

fn centroid(shell: &mut Shell, ui: &mut Ui, prompt: &str) {
    about(
        ui,
        "The centroid is the average of the embeddings of all crawled pages. The page closest to it represents the site best; outliers are the pages furthest from it.",
    );
    heading(ui, &tr("Centroid"));
    let nearest = shell.semantic.nearest.clone();
    let mut row = bar(ui);
    row.label(format!("{}:", tr("Most Representative Page")));
    if let Some(page) = &nearest {
        let link = egui::Label::new(RichText::new(&page.address).color(Theme::c().link_blue)).truncate().sense(Sense::click());
        if row.add(link).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(&page.address).clicked() {
            shell.select_url(&page.address);
        }
    }
    let mut row = bar(ui);
    row.label(format!("{}:", tr("Closeness Score")));
    if let Some(page) = &nearest {
        row.label(format!("{:.6}", page.score));
    }
    heading(ui, &tr("Outliers"));
    controls(shell, ui, prompt);
    results(shell, ui);
}

/// The strip over a list: Export and how many pages are listed, then the settings and the button
/// that runs it.
fn controls(shell: &mut Shell, ui: &mut Ui, prompt: &str) {
    let view = shell.semantic.view;
    let mut row = bar(ui);
    let list = shell.semantic.list(view);
    let (any, count) = (!list.hits.is_empty(), list.ran.then_some(list.hits.len()));
    let export = light_button(&mut row, &tr("Export"), 94.5, Glyph::Upload, any);
    if export.on_hover_text(tr("Export this table to a CSV file in Downloads")).clicked() {
        let hits = shell.semantic.list(view).hits.clone();
        let path = shell.table_path(view.id());
        shell.run(Command::ExportMeaning(view, hits, path));
    }
    if let Some(n) = count {
        row.label(tr_args("Showing {0} results", &[&n.to_string()])).on_hover_text(tr("All pages were searched"));
    }
    row.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let (glyph, name, about) = match view {
            Listed::Search => (Glyph::Reset, "Search Again", "Settings for the search results"),
            Listed::Outliers => (Glyph::Play, "Search for Outliers", "Settings for the outliers"),
        };
        let button = icon_button(ui, glyph, &tr(name));
        if view == Listed::Outliers {
            ui.painter().rect_filled(button.rect, Theme::radius(), Theme::accent());
            widgets::glyph(ui.painter(), glyph, button.rect.center(), Theme::c().text_on_accent);
        }
        if button.clicked() {
            run(shell, prompt);
        }
        let gear = icon_button(ui, Glyph::Gear, &tr(about));
        egui::Popup::menu(&gear)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| choices(ui, view, &mut shell.semantic.list(view).choices));
    });
}

/// What the list looks at and how long it is. It counts from the next run on.
fn choices(ui: &mut Ui, view: Listed, c: &mut SearchChoices) {
    // A menu draws its fields without edges; these are for filling in.
    ui.set_style(ui.ctx().global_style());
    let search = view == Listed::Search;
    egui::Grid::new("semantic_choices").num_columns(2).spacing(vec2(16.0, 8.0)).show(ui, |ui| {
        let mut line = |name: &str, help: &str, add: &mut dyn FnMut(&mut Ui)| {
            ui.label(tr(name)).on_hover_text(tr(help));
            add(ui);
            ui.end_row();
        };
        let most = if search { 100_000 } else { 1000 };
        line("Max Results", "The most pages listed", &mut |ui| {
            spin(ui, &mut c.most, 1..=most);
        });
        line("Indexable Only", "Leaves out pages that can't be indexed", &mut |ui| {
            ui.checkbox(&mut c.indexable_only, "");
        });
        line("Ignore Paginated", "Leaves out page 2 and later of a series.", &mut |ui| {
            ui.checkbox(&mut c.ignore_paginated, "");
        });
        if search {
            let help = "Takes the average of the pages searched from each page before it is scored. That spreads out scores that lie close together on a site about one subject. Scores come out lower, and pages further from the term than the average aren't listed.";
            line("Mean Centring", help, &mut |ui| {
                ui.checkbox(&mut c.mean_centring, "");
            });
            line("Score Threshold", "Only pages with a higher score are listed", &mut |ui| {
                spin(ui, &mut c.above, 0.0..=1.0);
            });
        }
    });
}

/// The table of pages over a chart of their scores.
fn results(shell: &mut Shell, ui: &mut Ui) {
    let view = shell.semantic.view;
    let area = ui.available_rect_before_wrap().shrink2(vec2(6.5, 0.0));
    if area.height() < 40.0 {
        return;
    }
    let mut share = shell.semantic.list(view).share;
    let (top, bottom) = widgets::split(ui, "semantic_edge", area, &mut share, false);
    shell.semantic.list(view).share = share;
    table(shell, ui, top, view);
    let mut below = ui.new_child(egui::UiBuilder::new().max_rect(bottom));
    heading(&mut below, &tr("Score"));
    let body = below.available_rect_before_wrap().shrink2(vec2(6.0, 4.0));
    crate::dashboard_widgets::columns(&below, body, &shell.semantic.list(view).ranges, &[Theme::c().dash_accent], &[]);
}

fn table(shell: &mut Shell, ui: &mut Ui, rect: Rect, view: Listed) {
    let a = shell.analysis();
    let segments = !a.segments.is_empty();
    let busy = shell.semantic.running.is_some();
    let ran = shell.semantic.list(view).ran;
    let empty = match view {
        _ if busy => tr("Searching..."),
        Listed::Search => tr("No Results"),
        Listed::Outliers if ran => tr("No embeddings for this prompt"),
        Listed::Outliers => ["No results", "Run the search to list outliers"].map(tr).join("\n"),
    };
    let columns = view.headers(segments);
    let headers: Vec<String> = columns.iter().map(|h| tr(h)).collect();
    let numeric: Vec<bool> = columns.iter().map(|h| matches!(*h, "Rank" | "Score")).collect();
    let widths = columns.iter().map(|h| match *h {
        "Rank" => 50.0,
        "Address" => 500.0,
        "Title" => 300.0,
        "Segments" => 136.0,
        _ => 150.0,
    });
    let made = shell.session.view_generation();
    let list = shell.semantic.list(view);
    if list.made != made {
        list.rows = view.table(&list.hits, &a).rows;
        (list.made, list.sorted) = (made, None);
    }
    let mut state = std::mem::take(&mut list.table);
    state.ensure(&widths.collect::<Vec<f32>>());
    if state.sort != list.sorted {
        widgets::sort_by_column(&mut list.rows, state.sort, |r, c| r.get(c).cloned().unwrap_or_default());
        list.sorted = state.sort;
    }
    let place = columns.iter().position(|h| *h == "Address").unwrap_or(0);
    let selected = list.selected.as_ref().and_then(|s| list.rows.iter().position(|r| r.get(place) == Some(s)));
    let cell = |r: usize, c: usize| list.rows.get(r).and_then(|r| r.get(c)).cloned().unwrap_or_default();
    let tagged = columns.iter().position(|h| *h == "Segments");
    let tags = |r: usize, c: usize| if Some(c) == tagged { crate::segments_pane::tags(&a, &cell(r, place)) } else { Vec::new() };
    let name = tr(view_label(view));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    let ev = DataTable {
        id: view.id(),
        name: &name,
        headers: &headers,
        numeric: &numeric,
        rows: list.rows.len(),
        selected,
        marked: None,
        row_numbers: false,
        chooser: false,
        empty: Some(&empty),
        tree: None,
        marks: None,
    }
    .show_tagged(&mut child, &mut state, cell, tags);
    if let Some(resp) = &ev.response
        && let Some((row, col)) = state.menu_cell
    {
        resp.context_menu(|ui| {
            if ui.button(tr("Copy")).clicked() {
                ui.ctx().copy_text(cell(row, col));
                ui.close();
            }
        });
    }
    let picked = ev.clicked_row.or(ev.secondary_row).or(ev.moved_to).map(|r| cell(r, place));
    list.table = state;
    ui.painter().rect_stroke(rect, 0.0, Stroke::new(1.0, Theme::c().border_faint), egui::StrokeKind::Outside);
    if let Some(address) = picked {
        list.selected = Some(address.clone());
        shell.select_url(&address);
    }
}

/// The line under both views: the segment shown, the model and how many pages have numbers.
fn status(shell: &mut Shell, ui: &mut Ui, rect: Rect, config: &CrawlConfig, prompt: &str) {
    let now = shell.session.view_generation();
    let (a, pick) = (shell.analysis(), shell.session.pick());
    let counts = match &shell.semantic.counts {
        Some((at, of, counts)) if *at == now && of == prompt => *counts,
        _ => {
            let counts = shell.session.with_data(|d| embeddings::counted(&d.records, prompt, |r| a.in_segment(r, pick)));
            shell.semantic.counts = Some((now, prompt.to_string(), counts));
            counts
        }
    };
    let model = config.ai.prompts.iter().find(|p| p.name.trim() == prompt).map(|p| p.model.trim().to_string()).unwrap_or_default();
    let segment = (pick != Pick::All).then(|| format!("{} {}", tr("Segment:"), pick_name(&a, pick)));
    let parts = [tr_args("Model: {0}", &[&model]), tr_args("Embeddings: {0}", &[&counts.1.to_string()]), tr_args("Total: {0}", &[&counts.0.to_string()])];
    ui.painter().hline(rect.x_range(), rect.top(), Stroke::new(1.0, Theme::c().border_faint));
    let room = Rect::from_min_max(pos2(rect.left() + 6.5, rect.top()), pos2(rect.right() - 6.5, rect.bottom()));
    let mut row = ui.new_child(egui::UiBuilder::new().max_rect(room).layout(egui::Layout::right_to_left(egui::Align::Center)));
    for (i, text) in segment.into_iter().chain(parts).rev().enumerate() {
        if i > 0 {
            widgets::separator(&mut row, 16.0);
        }
        row.add(egui::Label::new(text).truncate());
    }
}
