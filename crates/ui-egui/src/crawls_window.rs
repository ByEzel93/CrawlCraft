//! File › Crawls: the crawl library as a tree of projects and crawls, with filters, a search, a row
//! menu and the totals. Crawls are dragged onto projects. The rows and the commands on them are in
//! `crawls.rs` and the engine's library.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use crawlcraft_engine::library::{Entry, Project, Status};
use crawlcraft_engine::{Command, CrawlMode, SpiderState};
use egui::{Context, Ui, vec2};

use crate::Shell;
use crate::app_settings::StorageChoice;
use crate::compare::Slot;
use crate::crawls::{Ask, Listing, listed, run, size};
use crate::i18n::{decimal, search_matches, tr, tr_args};
use crate::theme::Theme;
use crate::widgets::{CellMark, DataTable, Glyph, RowSelection, TableState, TreeCell, icon_button, primary_button, rows_text};

/// A row: a project, or a crawl.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Key {
    Project(String),
    Crawl(String),
}

/// File › Crawls between frames.
#[derive(Default)]
pub struct CrawlsWindow {
    pub open: bool,
    /// The crawl of Compare mode's two that is being picked here, when the window is open for that.
    pub picking: Option<Slot>,
    table: TableState,
    /// The table's width the columns were last made to fill.
    fitted: f32,
    selection: BTreeSet<Key>,
    focus: Option<Key>,
    anchor: Option<Key>,
    /// The projects that are folded.
    closed: BTreeSet<String>,
    filter: Filter,
    search: String,
}

impl CrawlsWindow {
    /// Opens the window to pick a crawl to compare.
    pub fn pick(&mut self, slot: Slot) {
        self.open = true;
        self.picking = Some(slot);
        self.selection.clear();
    }

    /// Forgets rows that are gone.
    fn forget(&mut self, there: impl Fn(&Key) -> bool) {
        self.selection.retain(&there);
        self.focus = self.focus.take().filter(&there);
        self.anchor = self.anchor.take().filter(&there);
    }
}

/// What the Mode column says of a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Crawl(CrawlMode),
    /// No crawl, but a comparison of two.
    Compare,
}

impl Mode {
    const ALL: [Mode; 5] =
        [Mode::Crawl(CrawlMode::Spider), Mode::Crawl(CrawlMode::List), Mode::Crawl(CrawlMode::Serp), Mode::Compare, Mode::Crawl(CrawlMode::Apis)];

    fn of(e: &Entry) -> Mode {
        if e.compared.is_some() { Mode::Compare } else { Mode::Crawl(e.mode) }
    }

    fn label(self) -> &'static str {
        match self {
            Mode::Crawl(m) => m.label(),
            Mode::Compare => "Compare",
        }
    }
}

/// Which crawls the window lists; `None` is All.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Filter {
    mode: Option<Mode>,
    status: Option<Status>,
    headless: Option<bool>,
    scheduled: Option<bool>,
}

impl Filter {
    fn lets(self, e: &Entry) -> bool {
        self.mode.is_none_or(|m| m == Mode::of(e))
            && self.status.is_none_or(|s| s == e.status)
            && self.headless.is_none_or(|h| h == e.headless)
            && self.scheduled.is_none_or(|s| s == e.is_scheduled())
    }
}

/// The columns, with their widths before they are made to fill the table.
const COLUMNS: [(&str, f32); 11] = [
    ("Name", 118.0),
    ("URL", 128.0),
    ("Mode", 58.0),
    ("Status", 82.0),
    ("Headless", 72.0),
    ("URLs", 52.0),
    ("% Complete", 80.0),
    ("Modified", 142.0),
    ("Size", 76.0),
    ("Version", 76.0),
    ("Locked", 60.0),
];
const MODIFIED: usize = 7;
const VERSION: usize = 9;
const LOCKED: usize = 10;

/// What a row shows: a crawl's own data, or a project's, from the crawls in it.
#[derive(Clone, Debug)]
struct Row {
    key: Key,
    name: String,
    crawl: Option<Entry>,
    modified: String,
    bytes: u64,
    locked: bool,
    /// A crawl in a locked project: locked by that.
    by_project: bool,
    /// A project with rows under it.
    branch: bool,
    open: bool,
}

impl Row {
    fn of_crawl(id: &str, e: &Entry, by_project: bool) -> Row {
        Row {
            key: Key::Crawl(id.into()),
            name: e.name.clone(),
            modified: e.saved_at.clone(),
            bytes: e.bytes,
            locked: e.keep || by_project,
            by_project,
            branch: false,
            open: false,
            crawl: Some(e.clone()),
        }
    }

    fn cell(&self, col: usize) -> String {
        let crawl = |f: &dyn Fn(&Entry) -> String| self.crawl.as_ref().map(f).unwrap_or_default();
        match col {
            0 => self.name.clone(),
            1 => crawl(&|e| e.start.clone().unwrap_or_default()),
            2 => crawl(&|e| tr(Mode::of(e).label())),
            3 => crawl(&|e| tr(e.status.label())),
            4 => crawl(&|e| if e.headless { tr("Yes") } else { String::new() }),
            5 => crawl(&|e| e.urls.to_string()),
            6 => crawl(&|e| e.percent.map(percent).unwrap_or_default()),
            MODIFIED => self.modified.clone(),
            8 if self.crawl.as_ref().is_some_and(|e| e.compared.is_some()) => String::new(),
            8 => size(self.bytes),
            VERSION => crawl(&|e| e.version.clone().unwrap_or_else(|| tr("Unknown"))),
            _ => String::new(),
        }
    }

    /// What the column is sorted by: the size by its bytes, the lock by whether it is on.
    fn sorted_by(&self, col: usize) -> String {
        match col {
            8 => self.bytes.to_string(),
            LOCKED => u8::from(self.locked).to_string(),
            _ => self.cell(col),
        }
    }

    fn mark(&self, col: usize) -> Option<CellMark> {
        match (col, &self.crawl) {
            (VERSION, Some(e)) => Some(match age(e) {
                Some(Ordering::Equal) => CellMark::Current,
                Some(Ordering::Less) => CellMark::Older,
                Some(Ordering::Greater) => CellMark::Issue,
                None => CellMark::Question,
            }),
            (LOCKED, _) => Some(CellMark::Tick { on: self.locked, enabled: !self.by_project }),
            _ => None,
        }
    }

    /// What the pointer over a cell says.
    fn hint(&self, col: usize) -> Option<&'static str> {
        match (col, &self.crawl) {
            (VERSION, Some(e)) => Some(match age(e) {
                Some(Ordering::Equal) => "Saved by this version of CrawlCraft.",
                Some(Ordering::Less) => "Saved by an older version of CrawlCraft.",
                Some(Ordering::Greater) => "Saved by a newer version of CrawlCraft.",
                None => "Saved by an older version of CrawlCraft that didn't note which.",
            }),
            (LOCKED, None) if self.locked => Some("This project is locked: Crawl Retention deletes none of its crawls."),
            (LOCKED, None) => Some("This project isn't locked. Each of its crawls can be locked by itself."),
            (LOCKED, _) if self.by_project => Some("This crawl is locked because its project is."),
            (LOCKED, _) if self.locked => Some("This crawl is locked: Crawl Retention doesn't delete it."),
            (LOCKED, _) => Some("This crawl isn't locked: Crawl Retention deletes it once it is old enough."),
            _ => None,
        }
    }
}

/// How the version that saved a crawl compares with this one.
fn age(e: &Entry) -> Option<Ordering> {
    let of = crate::updates::parse_version;
    Some(of(e.version.as_deref()?)?.cmp(&of(crate::updates::VERSION)?))
}

/// A share with two decimals at most, never rounded up to 100%.
fn percent(p: f32) -> String {
    let text = decimal((f64::from(p) * 100.0).floor() / 100.0, 2);
    let short = text.trim_end_matches('0').trim_end_matches(['.', ',']);
    format!("{short}%")
}

/// The rows in the table's order: projects and the crawls in no project, each project's crawls
/// under it. With a filter or a search only the projects with a crawl to show are there, and a
/// project whose name is found shows all its crawls.
fn rows(list: &Listing, window: &CrawlsWindow) -> Vec<Row> {
    let words = window.search.trim();
    let narrowed = !words.is_empty() || window.filter != Filter::default();
    let found = |text: &str| words.is_empty() || search_matches(text, words);
    let mut inside: BTreeMap<&str, Vec<Row>> = BTreeMap::new();
    let mut top: Vec<Row> = Vec::new();
    for (id, e) in &list.crawls {
        let project = e.project.as_deref().and_then(|p| list.projects.get_key_value(p));
        let named = project.is_some_and(|(p, _)| found(p));
        if !window.filter.lets(e) || !(named || found(&e.name) || e.start.as_deref().is_some_and(found)) {
            continue;
        }
        match project {
            Some((name, p)) => inside.entry(name).or_default().push(Row::of_crawl(id, e, p.keep)),
            None => top.push(Row::of_crawl(id, e, false)),
        }
    }
    for (name, p) in &list.projects {
        let shown = inside.contains_key(name.as_str());
        if narrowed && !shown && (window.filter != Filter::default() || !found(name)) {
            continue;
        }
        top.push(of_project(list, name, p, shown, !window.closed.contains(name)));
    }
    let sort = window.table.sort;
    crate::widgets::sort_by_column(&mut top, sort, Row::sorted_by);
    let mut out = Vec::new();
    for row in top {
        let under = match &row.key {
            Key::Project(name) if row.open => inside.remove(name.as_str()),
            _ => None,
        };
        out.push(row);
        if let Some(mut crawls) = under {
            crate::widgets::sort_by_column(&mut crawls, sort, Row::sorted_by);
            out.extend(crawls);
        }
    }
    out
}

fn of_project(list: &Listing, name: &str, project: &Project, branch: bool, open: bool) -> Row {
    let crawls = || list.crawls.iter().map(|(_, e)| e).filter(|e| e.project.as_deref() == Some(name));
    Row {
        key: Key::Project(name.into()),
        name: name.into(),
        crawl: None,
        modified: crawls().map(|e| e.saved_at.clone()).max().unwrap_or_default(),
        bytes: crawls().map(|e| e.bytes).sum(),
        locked: project.keep,
        by_project: false,
        branch,
        open,
    }
}

/// What the person asked for this frame.
enum Action {
    Fold(String),
    Open(String),
    /// One or two crawls to compare.
    Pick(Vec<String>),
    /// Two crawls to compare now.
    Compare(Vec<String>),
    OpenNew(String),
    Duplicate(String),
    Export(String, String),
    Pause(String),
    Resume(String),
    Lock(Vec<Key>, bool),
    Move(Vec<String>, Option<String>),
    Ask(Ask),
}

/// The selected rows, and what can be done with them.
struct Picked<'a> {
    rows: Vec<&'a Row>,
    projects: &'a BTreeMap<String, Project>,
    now: Now<'a>,
}

/// What the window and the headless crawls are doing.
#[derive(Clone, Copy, Default)]
struct Now<'a> {
    /// The window is open to pick crawls to compare.
    picking: bool,
    /// A crawl can be opened in place of the one shown.
    idle: bool,
    /// The library crawl shown, and whether it is being crawled: then it can't be deleted.
    shown: Option<&'a str>,
    crawling: bool,
    /// A headless crawl is being paused or resumed.
    waiting: bool,
}

/// Whether a row is a crawl that runs without a window: until it pauses there is little to do with it.
fn is_running(row: &Row) -> bool {
    row.crawl.as_ref().is_some_and(|e| e.status == Status::Running)
}

/// Whether a row can be one of two crawls to compare.
fn is_comparable(row: &Row) -> bool {
    row.crawl.as_ref().is_some_and(|e| e.status != Status::Running && matches!(e.mode, CrawlMode::Spider | CrawlMode::List) && e.compared.is_none())
}

impl Picked<'_> {
    fn crawls(&self) -> Vec<String> {
        self.rows.iter().filter_map(|r| if let Key::Crawl(id) = &r.key { Some(id.clone()) } else { None }).collect()
    }

    fn keys(&self) -> Vec<Key> {
        self.rows.iter().map(|r| r.key.clone()).collect()
    }

    /// The one crawl that is selected, and nothing else.
    fn crawl(&self) -> Option<(&str, &Entry)> {
        match self.rows.as_slice() {
            [Row { key: Key::Crawl(id), crawl: Some(e), .. }] => Some((id, e)),
            _ => None,
        }
    }

    fn deletable(&self) -> bool {
        let holds_running = |r: &Row| match &r.key {
            Key::Crawl(id) => Some(id.as_str()) == self.now.shown.filter(|_| self.now.crawling) || is_running(r),
            Key::Project(_) => false,
        };
        !self.rows.is_empty() && !self.rows.iter().any(|r| holds_running(r))
    }

    /// What the window's main button is called.
    fn main_label(&self) -> &'static str {
        match (self.now.picking, self.rows.len()) {
            (false, _) => "Open",
            (true, 2) => "Select Crawls",
            (true, _) => "Select Crawl",
        }
    }

    /// Opens the crawl selected, or takes the one or two selected to be compared.
    fn open(&self) -> Option<Action> {
        if self.now.picking {
            let ids = self.crawls();
            let fit = ids.len() == self.rows.len() && matches!(ids.len(), 1 | 2) && self.rows.iter().all(|r| is_comparable(r));
            return fit.then_some(Action::Pick(ids));
        }
        self.crawl().filter(|(_, e)| self.now.idle && e.status != Status::Running).map(|(id, _)| Action::Open(id.into()))
    }

    /// Compares the two crawls selected.
    fn compare(&self) -> Option<Action> {
        let ids = self.crawls();
        let fit = ids.len() == 2 && self.rows.len() == 2 && self.now.idle && self.rows.iter().all(|r| is_comparable(r));
        fit.then_some(Action::Compare(ids))
    }

    /// Pausing the headless crawl selected while it runs, or going on with it once it is paused.
    /// One shown here is resumed here.
    fn pause_or_resume(&self) -> Option<(&'static str, Action)> {
        let (id, e) = self.crawl().filter(|(id, e)| e.headless && self.now.shown != Some(id))?;
        match e.status {
            Status::Running => Some(("Pause Headless Crawl", Action::Pause(id.into()))),
            Status::Paused => Some(("Resume Headless Crawl", Action::Resume(id.into()))),
            _ => None,
        }
    }

    fn rename(&self) -> Option<Action> {
        let [row] = self.rows.as_slice() else { return None };
        if is_running(row) {
            return None;
        }
        Some(Action::Ask(Ask::Rename(row.key.clone(), row.name.clone())))
    }

    fn delete(&self) -> Option<Action> {
        self.deletable().then(|| Action::Ask(Ask::Delete(self.keys())))
    }
}

pub fn show(shell: &mut Shell, ctx: &Context) {
    if !shell.library.window.open {
        return;
    }
    let mut open = true;
    let picking = shell.library.window.picking;
    let title = tr(if picking.is_some() { "Select Crawl" } else { "Crawls" });
    crate::crawls::look_again(shell, ctx);
    let list = listed();
    let mut window = std::mem::take(&mut shell.library.window);
    window.forget(|k| match k {
        Key::Project(p) => list.projects.contains_key(p),
        Key::Crawl(id) => list.crawls.iter().any(|(i, _)| i == id),
    });
    let mut action = None;
    crate::widgets::dialog(title, ctx).open(&mut open).default_size([976.0, 500.0]).min_size([700.0, 260.0]).show(ctx, |ui| {
        bars(ui, &mut window, &list);
        if shell.app.storage == StorageChoice::Memory {
            let note = tr("Crawls are kept in memory only (Settings › Storage Mode), so new crawls aren't added here.");
            ui.label(egui::RichText::new(note).color(Theme::c().text_muted).size(Theme::FONT_SMALL));
        }
        ui.add_space(3.0);
        let under = 2.0 * Theme::CONTROL_HEIGHT + 24.0;
        let height = (ui.available_height() - under).max(120.0);
        let now = Now {
            picking: picking.is_some(),
            idle: crate::crawls::may_open(shell),
            shown: shell.library.id.as_deref(),
            crawling: shell.state() == SpiderState::Active,
            waiting: crate::crawls::is_waiting(shell),
        };
        let shown = ui.allocate_ui(vec2(ui.available_width(), height), |ui| table(ui, &mut window, &list, now)).inner;
        action = shown.1;
        totals(ui, &shown.0, &list);
        let picked = picked(&window, &shown.0, &list, now);
        action = action.take().or(buttons(ui, &picked));
    });
    window.open = open;
    window.picking = window.picking.filter(|_| open);
    shell.library.window = window;
    if let Some(a) = action {
        act(shell, a, ctx);
    }
}

/// The rows selected, of those shown.
fn picked<'a>(window: &CrawlsWindow, rows: &'a [Row], list: &'a Listing, now: Now<'a>) -> Picked<'a> {
    Picked { rows: rows.iter().filter(|r| window.selection.contains(&r.key)).collect(), projects: &list.projects, now }
}

/// The two bars over the table: folding, reading again and the search, then the filters.
fn bars(ui: &mut Ui, window: &mut CrawlsWindow, list: &Listing) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        if icon_button(ui, Glyph::Minus, &tr("Collapse All")).clicked() {
            window.closed = list.projects.keys().cloned().collect();
        }
        if icon_button(ui, Glyph::Plus, &tr("Expand All")).clicked() {
            window.closed.clear();
        }
        ui.add_space(5.0);
        if icon_button(ui, Glyph::Reset, &tr("Read the library again")).clicked() {
            crate::crawls::changed();
        }
        ui.add_space(5.0);
        crate::widgets::search_field(ui, &mut window.search, 250.0, "crawls_search", &tr("Search"))
            .on_hover_text(tr("Searches the names of projects and crawls, and the URLs"));
    });
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        let now = window.filter;
        let count = |f: Filter| list.crawls.iter().filter(|(_, e)| f.lets(e)).count();
        let modes: Vec<_> = Mode::ALL.iter().map(|m| (m.label(), Some(*m))).collect();
        choice(ui, "Mode:", &modes, &mut window.filter.mode, |mode| count(Filter { mode, ..now }));
        ui.separator();
        let statuses: Vec<_> = Status::ALL.iter().map(|s| (s.label(), Some(*s))).collect();
        choice(ui, "Status:", &statuses, &mut window.filter.status, |status| count(Filter { status, ..now }));
        ui.separator();
        let run_as = [("Headless", Some(true)), ("GUI", Some(false))];
        choice(ui, "Run as:", &run_as, &mut window.filter.headless, |headless| count(Filter { headless, ..now }));
        ui.separator();
        let triggers = [("Scheduled", Some(true)), ("Manual", Some(false))];
        choice(ui, "Trigger:", &triggers, &mut window.filter.scheduled, |scheduled| count(Filter { scheduled, ..now }));
    });
}

/// A filter's drop-down: All and each of `options`, with how many crawls it leaves.
fn choice<T: Copy + PartialEq>(ui: &mut Ui, label: &str, options: &[(&str, Option<T>)], now: &mut Option<T>, count: impl Fn(Option<T>) -> usize) {
    let text = |name: &str, v: Option<T>| format!("{} ({})", tr(name), count(v));
    let all = std::iter::once(("All", None)).chain(options.iter().copied());
    let shown = all.clone().find(|(_, v)| v == now).map(|(name, v)| text(name, v)).unwrap_or_default();
    ui.label(tr(label));
    egui::ComboBox::from_id_salt(("crawls", label)).selected_text(shown).show_ui(ui, |ui| {
        for (name, v) in all {
            ui.selectable_value(now, v, text(name, v));
        }
    });
}

/// The tree, its keys and its row menu. Returns the rows shown and what was asked for.
fn table(ui: &mut Ui, window: &mut CrawlsWindow, list: &Listing, state: Now<'_>) -> (Vec<Row>, Option<Action>) {
    window.table.ensure(&COLUMNS.map(|c| c.1));
    window.table.open_sorted(Some((MODIFIED, false)));
    window.table.drags = true;
    let width = ui.available_width() - Theme::table_scroll().bar_width - 2.0;
    if (width - window.fitted).abs() > 0.5 {
        window.table.fill(width);
        window.fitted = width;
    }
    let rows = rows(list, window);
    let headers = COLUMNS.map(|c| tr(c.0));
    let numeric = [false, false, false, false, false, true, true, false, true, false, false];
    let marked: BTreeSet<usize> = rows.iter().enumerate().filter(|(_, r)| window.selection.contains(&r.key)).map(|(i, _)| i).collect();
    let at = |k: &Option<Key>| k.as_ref().and_then(|k| rows.iter().position(|r| r.key == *k));
    let mut selection = RowSelection { focus: at(&window.focus), anchor: at(&window.anchor), rows: marked.clone() };
    let empty =
        tr(if list.crawls.is_empty() { "No crawls yet. Crawl a site, or bring a saved crawl in with File › Import..." } else { "No matching crawls" });
    let place = |r: usize| {
        let row = rows.get(r);
        let nested = row.and_then(|r| r.crawl.as_ref()).and_then(|e| e.project.as_ref()).is_some_and(|p| list.projects.contains_key(p));
        TreeCell {
            depth: usize::from(nested),
            folder: row.is_some_and(|r| r.crawl.is_none()),
            branch: row.is_some_and(|r| r.branch),
            open: row.is_some_and(|r| r.open),
            bare: false,
        }
    };
    let cell = |r: usize, c: usize| rows.get(r).map(|r| r.cell(c)).unwrap_or_default();
    let ev = DataTable {
        id: "crawl_library",
        name: &tr("Crawls"),
        headers: &headers,
        numeric: &numeric,
        rows: rows.len(),
        selected: selection.focus.filter(|f| marked.contains(f)),
        marked: Some(&|r| marked.contains(&r)),
        row_numbers: false,
        chooser: false,
        empty: Some(&empty),
        tree: Some(&place),
        marks: Some(&|r, c| rows.get(r).and_then(|r| r.mark(c))),
    }
    .show(ui, &mut window.table, cell);
    let key = |r: usize| rows.get(r).map(|r| r.key.clone());
    if selection.apply(&ev, rows.len()) {
        window.selection = selection.rows.iter().filter_map(|&r| key(r)).collect();
        window.focus = selection.focus.and_then(key);
        window.anchor = selection.anchor.and_then(key);
    }
    if let Some(Key::Project(p)) = ev.toggled_row.and_then(key) {
        fold_project(window, &p);
    }
    let picked = picked(window, &rows, list, state);
    let mut action = None;
    if let Some(resp) = &ev.response {
        let tip = ev.hovered.and_then(|(r, c)| rows.get(r)?.hint(c));
        if let Some(tip) = tip {
            resp.clone().on_hover_text_at_pointer(tr(tip));
        }
        if !picked.rows.is_empty() {
            let text = || rows_text(selection.rows.iter().copied(), COLUMNS.len(), cell);
            resp.context_menu(|ui| action = menu(ui, &picked, &text));
        }
        if resp.has_focus() && ui.ctx().memory(|m| m.focused()) == Some(resp.id) {
            action = action.or(keys(ui, &picked));
        }
    }
    let asked = ev.double_clicked_row.and(picked.open()).or_else(|| lock_click(&rows, &ev)).or_else(|| dropped(&rows, &picked, ev.dropped));
    match action.or(asked) {
        Some(Action::Fold(p)) => {
            fold_project(window, &p);
            (rows, None)
        }
        action => (rows, action),
    }
}

fn fold_project(window: &mut CrawlsWindow, name: &str) {
    if !window.closed.remove(name) {
        window.closed.insert(name.into());
    }
}

/// Enter opens a crawl or folds a project, Delete asks to delete.
fn keys(ui: &Ui, picked: &Picked<'_>) -> Option<Action> {
    let (enter, delete) = ui.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace)));
    match picked.rows.as_slice() {
        [Row { key: Key::Project(p), .. }] if enter => Some(Action::Fold(p.clone())),
        _ if enter => picked.open(),
        _ if delete => picked.delete(),
        _ => None,
    }
}

/// A click on a row's lock box.
fn lock_click(rows: &[Row], ev: &crate::widgets::TableEvents) -> Option<Action> {
    let row = ev.clicked_row.filter(|_| ev.clicked_col == Some(LOCKED)).and_then(|r| rows.get(r))?;
    (!row.by_project && !is_running(row)).then(|| Action::Lock(vec![row.key.clone()], !row.locked))
}

/// Crawls dropped on a row go in its project: the project itself, or the one the crawl there is in.
fn dropped(rows: &[Row], picked: &Picked<'_>, drop: Option<(usize, usize)>) -> Option<Action> {
    let (from, to) = drop?;
    let (source, target) = (rows.get(from)?, rows.get(to)?);
    let Key::Crawl(id) = &source.key else { return None };
    let project = match (&target.key, &target.crawl) {
        (Key::Project(p), _) => Some(p.clone()),
        (_, crawl) => crawl.as_ref().and_then(|e| e.project.clone()).filter(|p| picked.projects.contains_key(p)),
    };
    // A row dragged from outside the selection goes alone.
    let ids = picked.crawls();
    let ids = if ids.contains(id) { ids } else { vec![id.clone()] };
    if rows.iter().any(|r| matches!(&r.key, Key::Crawl(i) if ids.contains(i)) && is_running(r)) {
        return None;
    }
    let moves = rows.iter().any(|r| matches!(&r.key, Key::Crawl(i) if ids.contains(i)) && r.crawl.as_ref().is_some_and(|e| e.project != project));
    moves.then_some(Action::Move(ids, project))
}

/// A line of the row menu, greyed out without an action; picked, the action goes to `out`.
fn item(ui: &mut Ui, out: &mut Option<Action>, label: &str, action: Option<Action>) {
    if ui.add_enabled(action.is_some(), egui::Button::new(tr(label))).clicked() {
        *out = action;
        ui.close();
    }
}

/// The row menu, for the rows selected.
fn menu(ui: &mut Ui, picked: &Picked<'_>, text: &dyn Fn() -> String) -> Option<Action> {
    let mut out = None;
    let out = &mut out;
    let crawls = picked.crawls();
    let only_crawls = crawls.len() == picked.rows.len();
    let one = picked.crawl();
    let still = !picked.rows.iter().any(|r| is_running(r));
    if let Some((id, e)) = one {
        item(ui, out, picked.main_label(), picked.open());
        // A comparison has no file of its own.
        let saved = |action: Action| (still && e.compared.is_none()).then_some(action);
        item(ui, out, "Open in New Window...", saved(Action::OpenNew(id.into())));
        item(ui, out, "Rename", picked.rename());
        item(ui, out, "Duplicate Crawl", saved(Action::Duplicate(id.into())));
        item(ui, out, "Export", saved(Action::Export(id.into(), e.name.clone())));
        if ui.button(tr("Copy Crawl Id")).clicked() {
            ui.ctx().copy_text(id.into());
            ui.close();
        }
        if let Some((label, action)) = picked.pause_or_resume() {
            ui.separator();
            item(ui, out, label, (!picked.now.waiting).then_some(action));
        }
        ui.separator();
    } else if !only_crawls {
        if picked.rows.len() == 1 {
            item(ui, out, "Rename", picked.rename());
        }
        item(ui, out, "Delete", picked.delete());
        ui.separator();
    }
    if only_crawls {
        ui.add_enabled_ui(still && !picked.projects.is_empty(), |ui| {
            ui.menu_button(tr("Move to Project"), |ui| {
                egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                    for name in picked.projects.keys() {
                        let there = picked.rows.iter().all(|r| r.crawl.as_ref().is_some_and(|e| e.project.as_ref() == Some(name)));
                        if ui.add_enabled(!there, egui::Button::new(name)).clicked() {
                            *out = Some(Action::Move(crawls.clone(), Some(name.clone())));
                            ui.close();
                        }
                    }
                });
            });
        });
        item(ui, out, "Move to New Project...", still.then(|| Action::Ask(Ask::NewProject(crawls.clone(), String::new()))));
        ui.separator();
    }
    let own: Vec<&&Row> = picked.rows.iter().filter(|r| !r.by_project).collect();
    let lock = |on: bool| (still && own.iter().any(|r| r.locked != on)).then(|| Action::Lock(own.iter().map(|r| r.key.clone()).collect(), on));
    item(ui, out, "Lock", lock(true));
    item(ui, out, "Unlock", lock(false));
    if only_crawls {
        ui.separator();
        item(ui, out, "Delete", picked.delete());
        if picked.rows.iter().any(|r| r.crawl.as_ref().is_some_and(|e| e.project.is_some())) {
            item(ui, out, "Remove from Project", still.then_some(Action::Move(crawls, None)));
        }
        if picked.rows.len() == 2 {
            ui.separator();
            item(ui, out, "Compare", picked.compare());
        }
    }
    ui.separator();
    if ui.button(tr("Copy")).clicked() {
        ui.ctx().copy_text(text());
        ui.close();
    }
    out.take()
}

/// How many crawls are shown of how many, the projects, and the room used and left.
fn totals(ui: &mut Ui, rows: &[Row], list: &Listing) {
    // A folded project's crawls count as shown.
    let shown: usize = rows
        .iter()
        .map(|r| match &r.key {
            Key::Crawl(_) => 1,
            Key::Project(p) if r.branch && !r.open => list.crawls.iter().filter(|(_, e)| e.project.as_ref() == Some(p)).count(),
            Key::Project(_) => 0,
        })
        .sum();
    ui.allocate_ui_with_layout(vec2(ui.available_width(), Theme::CONTROL_HEIGHT), egui::Layout::right_to_left(egui::Align::Center), |ui| {
        if let Some(free) = list.free {
            ui.label(tr_args("Free: {0}", &[&size(free)]));
            ui.separator();
        }
        ui.label(tr_args("Used: {0}", &[&size(list.crawls.iter().map(|(_, e)| e.bytes).sum())]));
        ui.separator();
        ui.label(tr_args("Projects: {0}", &[&list.projects.len().to_string()]));
        ui.separator();
        ui.label(tr_args("Crawls: {0} of {1}", &[&shown.to_string(), &list.crawls.len().to_string()]));
    });
}

/// The buttons at the bottom: Delete and Rename at the left, the rest at the right.
fn buttons(ui: &mut Ui, picked: &Picked<'_>) -> Option<Action> {
    let mut out = None;
    ui.horizontal(|ui| {
        if ui.add_enabled(picked.deletable(), egui::Button::new(tr("Delete"))).clicked() {
            out = picked.delete();
        }
        if ui.add_enabled(picked.rows.len() == 1, egui::Button::new(tr("Rename"))).clicked() {
            out = picked.rename();
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if primary_button(ui, &tr(picked.main_label()), picked.open().is_some()).clicked() {
                out = picked.open();
            }
            if ui.button(tr("New Project")).clicked() {
                out = Some(Action::Ask(Ask::NewProject(Vec::new(), String::new())));
            }
            let hint = tr("Select two crawls to compare them");
            if ui.add_enabled(picked.compare().is_some(), egui::Button::new(tr("Compare"))).on_disabled_hover_text(hint).clicked() {
                out = picked.compare();
            }
        });
    });
    out
}

fn act(shell: &mut Shell, action: Action, ctx: &Context) {
    match action {
        Action::Open(id) => {
            crate::crawls::open(shell, id, ctx);
            if !shell.message.as_ref().is_some_and(|m| m.1) {
                shell.library.window.open = false;
            }
        }
        Action::Pick(ids) => {
            crate::compare::chosen(shell, &ids);
            shell.library.window.open = false;
        }
        Action::Compare(ids) => {
            crate::compare::compare_saved(shell, &ids, ctx);
            shell.library.window.open = !shell.compare.on;
        }
        Action::OpenNew(id) => crate::menu::new_window(shell, &["--library-crawl", &id]),
        Action::Duplicate(id) => {
            run(shell, |dir| Command::LibraryDuplicate { dir, id });
        }
        Action::Export(id, name) => {
            if let Some(to) = crate::menu::ask_where_to_save(&name) {
                run(shell, |dir| Command::LibraryExport { dir, id, to });
            }
        }
        Action::Pause(id) => crate::crawls::ask_pause(shell, id),
        Action::Resume(id) => crate::crawls::resume_headless(shell, id),
        Action::Lock(keys, keep) => {
            for key in keys {
                run(shell, |dir| match key {
                    Key::Crawl(id) => Command::LibraryKeep { dir, id, keep },
                    Key::Project(name) => Command::LibraryKeepProject { dir, name, keep },
                });
            }
        }
        Action::Move(ids, project) => {
            run(shell, |dir| Command::LibraryMove { dir, ids, project });
        }
        Action::Ask(ask) => shell.library.ask = Some(ask),
        Action::Fold(p) => fold_project(&mut shell.library.window, &p),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, at: &str, project: Option<&str>) -> Entry {
        Entry {
            name: name.into(),
            start: Some(format!("https://{name}/")),
            mode: CrawlMode::Spider,
            saved_at: at.into(),
            urls: 3,
            bytes: 2048,
            keep: false,
            project: project.map(str::to_string),
            status: Status::Finished,
            percent: Some(100.0),
            version: Some(crate::updates::VERSION.into()),
            headless: false,
            scheduled: None,
            compared: None,
        }
    }

    fn library() -> Listing {
        let crawls = [
            ("1", entry("one.example", "2026-01-03", Some("Shops"))),
            ("2", entry("two.example", "2026-01-01", None)),
            ("3", Entry { status: Status::Paused, mode: CrawlMode::List, ..entry("three.example", "2026-01-05", Some("Shops")) }),
            ("4", entry("four.example", "2026-01-04", Some("gone"))),
        ];
        Listing {
            crawls: crawls.into_iter().map(|(id, e)| (id.to_string(), e)).collect(),
            projects: [("Shops".to_string(), Project { keep: true }), ("Empty".to_string(), Project::default())].into(),
            ..Listing::default()
        }
    }

    fn names(list: &Listing, window: &CrawlsWindow) -> Vec<String> {
        rows(list, window).into_iter().map(|r| r.name).collect()
    }

    fn window() -> CrawlsWindow {
        let mut w = CrawlsWindow::default();
        w.table.open_sorted(Some((MODIFIED, false)));
        w
    }

    #[test]
    fn crawls_are_under_their_project_newest_first() {
        let (list, mut w) = (library(), window());
        assert_eq!(names(&list, &w), ["Shops", "three.example", "one.example", "four.example", "two.example", "Empty"]);
        let all = rows(&list, &w);
        assert!(all[1].locked && all[1].by_project && !all[3].locked, "a locked project locks its crawls");
        assert_eq!((all[0].modified.as_str(), all[0].bytes), ("2026-01-05", 4096));
        fold_project(&mut w, "Shops");
        assert_eq!(names(&list, &w), ["Shops", "four.example", "two.example", "Empty"]);
    }

    #[test]
    fn the_trigger_filter_parts_scheduled_crawls_from_manual_ones() {
        let old = entry("x", "2026-01-01", None);
        let crawls = [
            Entry { scheduled: Some(true), ..old.clone() },
            Entry { scheduled: Some(false), headless: true, ..old.clone() },
            Entry { headless: true, ..old.clone() },
            old,
        ];
        let left = |scheduled| crawls.iter().map(|e| Filter { scheduled, ..Filter::default() }.lets(e)).collect::<Vec<_>>();
        assert_eq!(left(Some(true)), [true, false, true, false], "an older one tells by how it was crawled");
        assert_eq!(left(Some(false)), left(Some(true)).iter().map(|l| !l).collect::<Vec<_>>());
        assert_eq!(left(None), [true; 4]);
    }

    #[test]
    fn filters_and_the_search_leave_only_projects_with_a_match() {
        let (list, mut w) = (library(), window());
        w.filter.status = Some(Status::Paused);
        assert_eq!(names(&list, &w), ["Shops", "three.example"]);
        w.filter.mode = Some(Mode::Crawl(CrawlMode::Spider));
        assert!(names(&list, &w).is_empty());
        w.filter = Filter::default();
        w.search = "two.ex".into();
        assert_eq!(names(&list, &w), ["two.example"]);
        w.search = "shops".into();
        assert_eq!(names(&list, &w), ["Shops", "three.example", "one.example"], "a project found by its name shows its crawls");
        w.search = "empty".into();
        assert_eq!(names(&list, &w), ["Empty"]);
    }

    #[test]
    fn a_dropped_crawl_goes_where_the_row_under_it_is() {
        let (list, mut w) = (library(), window());
        let rows = rows(&list, &w);
        let to = |w: &CrawlsWindow, from, to| match dropped(&rows, &picked(w, &rows, &list, Now::default()), Some((from, to))) {
            Some(Action::Move(ids, project)) => Some((ids, project)),
            _ => None,
        };
        assert_eq!(to(&w, 4, 1), Some((vec!["2".into()], Some("Shops".into()))), "on a crawl: its project");
        assert_eq!(to(&w, 1, 4), Some((vec!["3".into()], None)), "on one without a project: out of it");
        assert_eq!(to(&w, 1, 0), None, "it is there already");
        assert_eq!(to(&w, 0, 5), None, "projects don't go in projects");
        w.selection = [Key::Crawl("2".into()), Key::Crawl("4".into())].into();
        assert_eq!(to(&w, 4, 5), Some((vec!["4".into(), "2".into()], Some("Empty".into()))), "the selection goes together");
    }

    #[test]
    fn a_headless_crawl_is_paused_while_it_runs_and_resumed_after() {
        let mut list = library();
        for (i, status) in [(1, Status::Running), (2, Status::Paused)] {
            let (_, e) = &mut list.crawls[i];
            (e.status, e.headless) = (status, true);
        }
        let mut w = window();
        let rows = rows(&list, &w);
        let mut offered = |id: &str, now: Now<'_>| {
            w.selection = [Key::Crawl(id.into())].into();
            let p = picked(&w, &rows, &list, Now { idle: true, ..now });
            (p.pause_or_resume().map(|(label, _)| label), p.open().is_some(), p.deletable())
        };
        assert_eq!(offered("2", Now::default()), (Some("Pause Headless Crawl"), false, false));
        assert_eq!(offered("3", Now::default()), (Some("Resume Headless Crawl"), true, true));
        assert_eq!(offered("3", Now { shown: Some("3"), ..Now::default() }).0, None, "the one shown is resumed in the window");
        assert_eq!(offered("1", Now::default()), (None, true, true));
    }

    #[test]
    fn two_crawls_that_stand_still_can_be_compared() {
        let mut list = library();
        let offered = |list: &Listing, keys: &[Key], idle: bool| {
            let mut w = window();
            w.selection = keys.iter().cloned().collect();
            let rows = rows(list, &w);
            matches!(picked(&w, &rows, list, Now { idle, ..Now::default() }).compare(), Some(Action::Compare(ids)) if ids.len() == 2)
        };
        let crawl = |id: &str| Key::Crawl(id.into());
        let two = [crawl("1"), crawl("2")];
        assert!(offered(&list, &two, true));
        assert!(!offered(&list, &two, false), "not while the window crawls");
        assert!(!offered(&list, &two[..1], true) && !offered(&list, &[crawl("1"), crawl("2"), crawl("3")], true));
        assert!(!offered(&list, &[crawl("1"), Key::Project("Shops".into())], true));
        // A comparison is opened, not compared.
        let two_crawls = crawlcraft_engine::library::Compared { current: "1".into(), previous: "3".into(), options: Default::default() };
        list.crawls[1].1.compared = Some(two_crawls);
        assert!(!offered(&list, &two, true));
        let mut w = window();
        w.filter.mode = Some(Mode::Compare);
        let rows = rows(&list, &w);
        assert_eq!(rows.iter().map(|r| (r.name.as_str(), r.cell(2))).collect::<Vec<_>>(), [("two.example", tr("Compare"))]);
        w.selection = [crawl("2")].into();
        let there = |picking| picked(&w, &rows, &list, Now { idle: true, picking, ..Now::default() }).open();
        assert!(matches!(there(false), Some(Action::Open(id)) if id == "2") && there(true).is_none());
        list.crawls[1].1.compared = None;
        for (_, e) in &mut list.crawls {
            e.status = Status::Running;
        }
        assert!(!offered(&list, &two, true), "not while they are being crawled");
    }

    #[test]
    fn a_share_is_never_rounded_up() {
        assert_eq!([100.0, 99.999, 50.5, 0.0].map(percent), ["100%", "99.99%", "50.5%", "0%"]);
    }
}
