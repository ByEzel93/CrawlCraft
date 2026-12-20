//! The main table's columns: which are shown, in what order and how wide, kept between starts in
//! `columns.json` in the settings folder. The "+" at the end of the header opens a menu with a
//! tick box for each; Arrange Columns opens a window with the hidden and the visible ones side by
//! side.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io;
use std::path::Path;

use crawlcraft_core::{Analysis, Column, FilterId, TabId};
use egui::{Rect, Response, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use serde::{Deserialize, Serialize};

use crate::Shell;
use crate::i18n::{tr, tr_args};
use crate::theme::Theme;
use crate::widgets::{DataTable, MenuPick, RowSelection, TableEvents, TableState, check_menu_with, search_field};

const FILE: &str = "columns.json";

/// Which table the columns are of. Each keeps its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct View {
    pub tab: TabId,
    pub filter: FilterId,
    pub tree: bool,
}

impl View {
    /// The name the table's columns are kept by. Filters that have the tab's usual columns share them.
    pub fn name(self) -> String {
        let own = self.tab.own_columns(self.filter);
        let list = if own { crawlcraft_engine::multi::tab_id(self.tab, self.filter) } else { self.tab.id().to_string() };
        if self.tree { format!("{list} tree") } else { list }
    }

    /// The table's columns now, in their usual order.
    pub fn places(self, a: &Analysis) -> Vec<Place> {
        let mut seen: HashMap<String, usize> = HashMap::new();
        let columns = self.tab.columns_in(self.filter, a);
        columns
            .into_iter()
            .map(|column| {
                // Two searches may have one name; they are told apart by a number.
                let key = column.key(a);
                let n = seen.entry(key.clone()).and_modify(|n| *n += 1).or_insert(1);
                let id = if *n > 1 { format!("{key} #{n}") } else { key };
                Place { column, id, first: column.series().key(a) }
            })
            .collect()
    }
}

/// A column a table has.
#[derive(Clone, Debug)]
pub struct Place {
    pub column: Column,
    /// The name it is kept by.
    pub id: String,
    /// The name of the first of its numbered series (its own when it is in none).
    first: String,
}

/// A column that is shown: where it is in the table's [`Place`]s, and how wide it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shown {
    pub place: usize,
    pub width: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Kept {
    id: String,
    shown: bool,
    /// None: as wide as it usually is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    width: Option<f32>,
}

/// The kept columns with the ones that are new since put in: after the column they usually follow,
/// and hidden when the first of their series is. Columns the table lacks now keep their place.
fn merged(kept: &[Kept], places: &[Place]) -> Vec<Kept> {
    let known: HashMap<&str, bool> = kept.iter().map(|k| (k.id.as_str(), k.shown)).collect();
    let mut new: HashMap<Option<&str>, Vec<Kept>> = HashMap::new();
    let mut after = None;
    for p in places {
        if known.contains_key(p.id.as_str()) {
            after = Some(p.id.as_str());
        } else {
            let shown = known.get(p.first.as_str()).copied().unwrap_or(true);
            new.entry(after).or_default().push(Kept { id: p.id.clone(), shown, width: None });
        }
    }
    let mut out = new.remove(&None).unwrap_or_default();
    for k in kept {
        out.push(k.clone());
        out.extend(new.remove(&Some(k.id.as_str())).unwrap_or_default());
    }
    out
}

/// Puts the columns named in `order` in that order, in the places they hold between them.
fn reorder(kept: &mut [Kept], order: &[String]) {
    let mut by_id: HashMap<String, Kept> = kept.iter().map(|k| (k.id.clone(), k.clone())).collect();
    let named: HashSet<&String> = order.iter().collect();
    let mut next = order.iter().filter_map(|id| by_id.remove(id)).collect::<Vec<_>>().into_iter();
    for k in kept.iter_mut().filter(|k| named.contains(&k.id)) {
        if let Some(n) = next.next() {
            *k = n;
        }
    }
}

type Tables = BTreeMap<String, Vec<Kept>>;

/// The arrangement of every table that was changed; the others have their usual columns.
#[derive(Debug, Default)]
pub struct Columns {
    tables: Tables,
    /// Tables changed since the file was written.
    changed: HashSet<String>,
    /// Every table was reset since then.
    cleared: bool,
    /// Writing that failed: it is tried again with the next change.
    failed: bool,
}

impl Columns {
    /// The kept arrangement; a file that is missing or can't be read counts as none.
    pub fn load() -> Columns {
        let tables = crate::i18n::settings_file(FILE).and_then(|p| read(&p).ok()).and_then(Result::ok).unwrap_or_default();
        Columns { tables, ..Columns::default() }
    }

    /// The columns to show, in order. There is always one: without any left, the first is shown.
    pub fn shown(&self, table: &str, places: &[Place]) -> Vec<Shown> {
        let all = self.all(table, places);
        let mut shown: Vec<Shown> = all.iter().filter(|(_, on)| *on).map(|(s, _)| *s).collect();
        if shown.is_empty() {
            shown.extend(all.first().map(|(s, _)| *s));
        }
        shown
    }

    /// Every column the table has now, in order, and whether it is shown.
    fn all(&self, table: &str, places: &[Place]) -> Vec<(Shown, bool)> {
        let usual = |place: usize| places.get(place).map(|p| p.column.width()).unwrap_or_default();
        let Some(kept) = self.tables.get(table) else {
            return (0..places.len()).map(|place| (Shown { place, width: usual(place) }, true)).collect();
        };
        let at: HashMap<&str, usize> = places.iter().enumerate().map(|(i, p)| (p.id.as_str(), i)).collect();
        let mut out = Vec::with_capacity(places.len());
        for k in merged(kept, places) {
            if let Some(&place) = at.get(k.id.as_str()) {
                let width = k.width.filter(|w| w.is_finite()).map_or_else(|| usual(place), |w| w.max(30.0));
                out.push((Shown { place, width }, k.shown));
            }
        }
        out
    }

    fn change(&mut self, table: &str, places: &[Place], change: impl FnOnce(&mut Vec<Kept>)) {
        let mut kept = merged(self.tables.get(table).map_or(&[], Vec::as_slice), places);
        change(&mut kept);
        self.restore(table, Some(kept));
    }

    /// Puts back an arrangement as it was (None: the usual one).
    fn restore(&mut self, table: &str, kept: Option<Vec<Kept>>) {
        match kept {
            Some(k) => _ = self.tables.insert(table.into(), k),
            None => _ = self.tables.remove(table),
        }
        self.changed.insert(table.into());
        self.failed = false;
    }

    pub fn set_width(&mut self, table: &str, places: &[Place], id: &str, width: f32) {
        self.change(table, places, |kept| match kept.iter_mut().find(|k| k.id == id) {
            Some(k) => k.width = Some(width),
            // The tree's own columns aren't among the places.
            None => kept.push(Kept { id: id.into(), shown: true, width: Some(width) }),
        });
    }

    /// The kept width of a column the tree adds.
    pub fn width(&self, table: &str, id: &str) -> Option<f32> {
        let width = self.tables.get(table)?.iter().find(|k| k.id == id)?.width?;
        width.is_finite().then(|| width.max(30.0))
    }

    fn set_shown(&mut self, table: &str, places: &[Place], ids: &HashSet<String>, on: bool) {
        self.change(table, places, |kept| kept.iter_mut().filter(|k| ids.contains(&k.id)).for_each(|k| k.shown = on));
    }

    /// Puts the columns named in `order` in that order; the others stay where they are.
    pub fn set_order(&mut self, table: &str, places: &[Place], order: &[String]) {
        self.change(table, places, |kept| reorder(kept, order));
    }

    pub fn reset_all(&mut self) {
        self.tables.clear();
        self.changed.clear();
        self.cleared = true;
        self.failed = false;
    }

    fn save(&mut self) -> Result<(), String> {
        let path = crate::i18n::settings_file(FILE).ok_or("No home folder to save the settings in.")?;
        self.save_to(&path).inspect_err(|_| self.failed = true).map_err(|e| e.to_string())
    }

    /// Writes what changed; it stays to be written when that fails. The other tables are read
    /// again first, as another window may have changed them, and no other window writes meanwhile.
    fn save_to(&mut self, path: &Path) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let lock = std::fs::File::create(path.with_extension("lock"))?;
        lock.lock()?;
        let mut tables = match read(path)? {
            _ if self.cleared => Tables::new(),
            Ok(tables) => tables,
            Err(_) => {
                // Not ours to throw away: it is put aside.
                std::fs::rename(path, path.with_extension("unreadable.json"))?;
                Tables::new()
            }
        };
        for t in &self.changed {
            match self.tables.get(t) {
                Some(kept) => _ = tables.insert(t.clone(), kept.clone()),
                None => _ = tables.remove(t),
            }
        }
        let part = path.with_extension("part");
        std::fs::write(&part, serde_json::to_string(&tables)?)?;
        std::fs::rename(&part, path)?;
        self.changed.clear();
        self.cleared = false;
        Ok(())
    }
}

/// The kept tables: none without a file, and the inner error when it isn't in our format.
fn read(path: &Path) -> io::Result<serde_json::Result<Tables>> {
    match std::fs::read(path) {
        Ok(text) => Ok(serde_json::from_slice(&text)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Ok(Tables::new())),
        Err(e) => Err(e),
    }
}

/// The menu under the header's "+". A numbered series has one line.
pub fn menu(shell: &mut Shell, button: &Response, view: View, places: &[Place]) {
    if !egui::Popup::is_id_open(&button.ctx, egui::Popup::default_response_id(button)) && !button.clicked() {
        return;
    }
    let a = shell.analysis();
    let table = view.name();
    // Each line's columns, and whether they are shown.
    let mut lines: Vec<(Vec<usize>, bool)> = Vec::new();
    let mut line_of: HashMap<&str, usize> = HashMap::new();
    for (s, on) in shell.columns.all(&table, places) {
        let line = *line_of.entry(places.get(s.place).map_or("", |p| p.first.as_str())).or_insert_with(|| {
            lines.push((Vec::new(), false));
            lines.len() - 1
        });
        if let Some(entry) = lines.get_mut(line) {
            entry.0.push(s.place);
            entry.1 |= on;
        }
    }
    let items: Vec<(String, bool)> = lines
        .iter()
        .map(|(of, on)| {
            let name = |place: Option<&usize>| place.and_then(|&p| places.get(p)).map(|p| tr(&p.column.header_in(&a))).unwrap_or_default();
            let label = if of.len() > 1 { format!("{} – {}", name(of.iter().min()), name(of.iter().max())) } else { name(of.first()) };
            (label, *on)
        })
        .collect();
    match check_menu_with(button, &[tr("Arrange Columns..."), tr("Reset Columns")], &items) {
        Some(MenuPick::Action(0)) => shell.arrange = Some(Arrange::new(view, &shell.columns)),
        Some(MenuPick::Action(_)) => shell.columns.restore(&table, None),
        Some(MenuPick::Item(i)) => {
            let Some((of, on)) = lines.get(i) else { return };
            // The last ticked line stays: the table is never without a column.
            if !on || lines.iter().filter(|l| l.1).count() > 1 {
                let ids = of.iter().filter_map(|&p| places.get(p)).map(|pl| pl.id.clone()).collect();
                shell.columns.set_shown(&table, places, &ids, !on);
            }
        }
        None => {}
    }
}

/// One of the window's two lists.
#[derive(Default)]
struct Side {
    search: String,
    table: TableState,
    rows: RowSelection,
    /// The names `rows` counts in.
    listed: Vec<String>,
    /// The list had the keyboard last frame.
    focused: bool,
}

impl Side {
    /// Draws the list with its search field; returns what was done and the names it shows.
    fn show(&mut self, ui: &mut Ui, id: &str, heading: &str, all: &[(String, String)], size: egui::Vec2) -> TableEvents {
        let needle = self.search.trim().to_lowercase();
        let listed: Vec<&(String, String)> = all.iter().filter(|(_, label)| label.to_lowercase().contains(&needle)).collect();
        // The menu or a dragged heading may have changed the list: the same columns stay selected.
        if !listed.iter().map(|l| &l.0).eq(&self.listed) {
            let row = |old: usize| listed.iter().position(|l| Some(&l.0) == self.listed.get(old));
            let rows = &self.rows;
            self.rows =
                RowSelection { rows: rows.rows.iter().filter_map(|&r| row(r)).collect(), focus: rows.focus.and_then(row), anchor: rows.anchor.and_then(row) };
            self.listed = listed.iter().map(|l| l.0.clone()).collect();
        }
        let ev = ui
            .allocate_ui(size, |ui| {
                ui.vertical(|ui| {
                    search_field(ui, &mut self.search, size.x, id, &tr("Search..."));
                    ui.add_space(6.0);
                    let name = tr(heading);
                    let body = vec2(size.x, ui.available_height());
                    let (rect, _) = ui.allocate_exact_size(body, Sense::hover());
                    ui.painter().rect_stroke(rect, 0.0, Stroke::new(1.0, Theme::c().border), StrokeKind::Inside);
                    // One column as wide as the list, and no order but the columns' own.
                    self.table.widths = vec![(rect.width() - 18.0).max(30.0)];
                    self.table.sort = None;
                    let rows = &self.rows;
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink(1.0)));
                    DataTable {
                        id,
                        name: &name,
                        headers: &[format!("{name} ({})", all.len())],
                        numeric: &[false],
                        rows: listed.len(),
                        selected: rows.focus,
                        marked: Some(&|r| rows.rows.contains(&r)),
                        row_numbers: false,
                        chooser: false,
                        empty: None,
                        tree: None,
                        marks: None,
                    }
                    .show(&mut child, &mut self.table, |r, _| listed.get(r).map(|l| l.1.clone()).unwrap_or_default())
                })
                .inner
            })
            .inner;
        self.rows.apply(&ev, listed.len());
        self.focused = ev.response.as_ref().is_some_and(Response::has_focus);
        ev
    }

    fn picked(&self) -> HashSet<String> {
        self.rows.rows.iter().filter_map(|&r| self.listed.get(r).cloned()).collect()
    }

    /// Selects the named columns in the list as it is now.
    fn pick(&mut self, ids: &HashSet<String>, all: &[(String, String)]) {
        let needle = self.search.trim().to_lowercase();
        self.listed = all.iter().filter(|(_, label)| label.to_lowercase().contains(&needle)).map(|l| l.0.clone()).collect();
        let rows: std::collections::BTreeSet<usize> = self.listed.iter().enumerate().filter(|(_, id)| ids.contains(*id)).map(|(i, _)| i).collect();
        let first = rows.first().copied();
        self.rows = RowSelection { rows, focus: first, anchor: first };
        self.table.scroll_to = first;
    }
}

/// The open window. Its changes count at once.
pub struct Arrange {
    view: View,
    /// The arrangement when the window opened, for Revert.
    before: Option<Vec<Kept>>,
    hidden: Side,
    visible: Side,
}

impl Arrange {
    /// Every table was reset: Revert mustn't bring the old arrangement back.
    pub fn forget(&mut self) {
        self.before = None;
    }

    fn new(view: View, columns: &Columns) -> Arrange {
        Arrange { view, before: columns.tables.get(&view.name()).cloned(), hidden: Side::default(), visible: Side::default() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Move {
    Top,
    Up,
    Down,
    Bottom,
}

/// `order` with the picked columns moved; they keep their order among themselves.
fn shifted(order: &[String], picked: &HashSet<String>, to: Move) -> Vec<String> {
    let mut v = order.to_vec();
    match to {
        Move::Top => v.sort_by_key(|id| !picked.contains(id)),
        Move::Bottom => v.sort_by_key(|id| picked.contains(id)),
        Move::Up => {
            for i in 1..v.len() {
                let (Some(prev), Some(cur)) = (v.get(i - 1), v.get(i)) else { continue };
                if picked.contains(cur) && !picked.contains(prev) {
                    v.swap(i, i - 1);
                }
            }
        }
        Move::Down => {
            for i in (1..v.len()).rev() {
                let (Some(prev), Some(cur)) = (v.get(i - 1), v.get(i)) else { continue };
                if picked.contains(prev) && !picked.contains(cur) {
                    v.swap(i, i - 1);
                }
            }
        }
    }
    v
}

/// What a button of the window does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Show,
    ShowAll,
    Hide,
    HideAll,
    Order(Move),
    Revert,
    Reset,
}

impl Act {
    fn tip(self) -> &'static str {
        match self {
            Act::Show => "Show the selected columns",
            Act::ShowAll => "Show every column",
            Act::Hide => "Hide the selected columns",
            Act::HideAll => "Hide every column but the first",
            Act::Order(Move::Top) => "Move the selection to the start",
            Act::Order(Move::Up) => "Move the selection up",
            Act::Order(Move::Down) => "Move the selection down",
            Act::Order(Move::Bottom) => "Move the selection to the end",
            Act::Revert => "Undo the changes made in this window",
            Act::Reset => "Back to the usual columns",
        }
    }

    /// Its picture: an arrow, doubled for every column, with a bar for the start and the end.
    fn paint(self, p: &egui::Painter, r: Rect, color: egui::Color32) {
        let (dir, double, bar) = match self {
            Act::Show => (vec2(1.0, 0.0), false, false),
            Act::ShowAll => (vec2(1.0, 0.0), true, false),
            Act::Hide | Act::Revert => (vec2(-1.0, 0.0), false, false),
            Act::HideAll => (vec2(-1.0, 0.0), true, false),
            Act::Order(Move::Top) => (vec2(0.0, -1.0), false, true),
            Act::Order(Move::Up) => (vec2(0.0, -1.0), false, false),
            Act::Order(Move::Down) => (vec2(0.0, 1.0), false, false),
            Act::Order(Move::Bottom) => (vec2(0.0, 1.0), false, true),
            Act::Reset => return crate::widgets::glyph(p, crate::widgets::Glyph::Reset, r.center(), color),
        };
        let stroke = Stroke::new(1.8, color);
        let side = dir.rot90() * 4.5;
        let chevron = |tip: egui::Pos2| p.line(vec![tip - dir * 4.5 + side, tip, tip - dir * 4.5 - side], stroke);
        let c = r.center();
        if self == Act::Revert {
            // An arrow that turns back.
            chevron(c + vec2(-3.0, -3.0));
            p.line(vec![c + vec2(-6.0, -3.0), c + vec2(3.0, -3.0), c + vec2(6.0, 0.0), c + vec2(6.0, 2.0), c + vec2(3.0, 5.0), c + vec2(-3.0, 5.0)], stroke);
        } else if double {
            chevron(c + dir * 0.0);
            chevron(c + dir * 5.0);
        } else {
            chevron(c + dir * 2.5);
        }
        if bar {
            let at = c + dir * 6.0;
            p.line_segment([at + side, at - side], stroke);
        }
    }

    fn button(self, ui: &mut Ui, enabled: bool) -> bool {
        let sense = if enabled { Sense::click() } else { Sense::hover() };
        let (r, resp) = ui.allocate_exact_size(vec2(34.0, Theme::CONTROL_HEIGHT), sense);
        let c = Theme::c();
        let fill = match (enabled, resp.hovered()) {
            (false, _) => c.control_disabled,
            (_, true) => c.control_hover,
            _ => c.control,
        };
        let border = if resp.has_focus() { Stroke::new(1.5, Theme::accent()) } else { Stroke::new(1.0, c.control_border) };
        ui.painter().rect_filled(r, Theme::radius(), fill);
        ui.painter().rect_stroke(r, Theme::radius(), border, StrokeKind::Inside);
        self.paint(ui.painter(), r, if enabled { c.icon } else { c.text_disabled });
        let name = tr(self.tip());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, &name));
        resp.on_hover_text(name).clicked()
    }
}

/// Draws the window when it is open, and keeps what changed once the pointer is let go.
pub fn show(shell: &mut Shell, ctx: &egui::Context) {
    if let Some(mut w) = shell.arrange.take() {
        let mut open = true;
        let title = tr_args("Arrange Columns: {0}", &[&tr(w.view.tab.title())]);
        crate::widgets::dialog(title, ctx)
            .id(egui::Id::unique("arrange_columns"))
            .open(&mut open)
            .default_size([740.0, 470.0])
            .min_size([520.0, 360.0])
            .show(ctx, |ui| lists(shell, ui, &mut w));
        if open {
            shell.arrange = Some(w);
        }
    }
    let waiting = !shell.columns.failed && (shell.columns.cleared || !shell.columns.changed.is_empty());
    if waiting
        && !ctx.input(|i| i.pointer.any_down())
        && let Err(e) = shell.columns.save()
    {
        shell.message = Some((format!("{} {}", tr("The settings couldn't be saved:"), tr(&e)), true));
    }
}

fn lists(shell: &mut Shell, ui: &mut Ui, w: &mut Arrange) {
    let a = shell.analysis();
    let table = w.view.name();
    let places = w.view.places(&a);
    // Names and headings of the hidden and the visible columns.
    let split = |columns: &Columns| -> [Vec<(String, String)>; 2] {
        let shown: HashSet<usize> = columns.shown(&table, &places).iter().map(|s| s.place).collect();
        let (visible, hidden) = columns.all(&table, &places).into_iter().map(|(s, _)| s.place).partition::<Vec<_>, _>(|p| shown.contains(p));
        [hidden, visible].map(|v| v.into_iter().filter_map(|p| places.get(p).map(|pl| (pl.id.clone(), tr(&pl.column.header_in(&a))))).collect())
    };
    let [hidden, visible] = split(&shell.columns);
    let mut act = None;
    if w.visible.focused {
        // Before the list takes the arrows to move its focus.
        for (key, to) in [(egui::Key::ArrowUp, Move::Up), (egui::Key::ArrowDown, Move::Down)] {
            if ui.input_mut(|i| i.consume_key(egui::Modifiers::ALT, key)) {
                act = Some(Act::Order(to));
            }
        }
    }
    const BUTTONS: f32 = 34.0;
    const GAP: f32 = 8.0;
    let height = ui.available_height();
    let list = vec2(((ui.available_width() - 2.0 * BUTTONS - 3.0 * GAP) / 2.0).max(120.0), height);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing = vec2(GAP, 5.0);
        let ev = w.hidden.show(ui, "columns_hidden", "Hidden", &hidden, list);
        if ev.double_clicked_row.is_some() {
            act = Some(Act::Show);
        }
        let between = ui.available_rect_before_wrap().min;
        ui.add_space(BUTTONS + GAP);
        let ev = w.visible.show(ui, "columns_visible", "Visible", &visible, list);
        if ev.double_clicked_row.is_some() {
            act = Some(Act::Hide);
        }
        let end = ui.available_rect_before_wrap().min;
        let (to_show, to_hide) = (w.hidden.picked(), w.visible.picked());
        let order: Vec<String> = visible.iter().map(|v| v.0.clone()).collect();
        let usable = |act: Act| match act {
            Act::Show => !to_show.is_empty(),
            Act::ShowAll => !hidden.is_empty(),
            Act::Hide => !to_hide.is_empty() && visible.len() > 1,
            Act::HideAll => visible.len() > 1,
            Act::Order(to) => shifted(&order, &to_hide, to) != order,
            Act::Revert => shell.columns.tables.get(&table) != w.before.as_ref(),
            Act::Reset => shell.columns.tables.contains_key(&table),
        };
        let moves = [Act::Show, Act::Hide, Act::ShowAll, Act::HideAll];
        let orders = [Act::Order(Move::Top), Act::Order(Move::Up), Act::Order(Move::Down), Act::Order(Move::Bottom), Act::Revert, Act::Reset];
        for (at, acts) in [(between, &moves[..]), (end, &orders[..])] {
            let tall = acts.len() as f32 * (Theme::CONTROL_HEIGHT + 5.0);
            let r = Rect::from_min_size(pos2(at.x, at.y + ((height - tall) / 2.0).max(0.0)), vec2(BUTTONS, tall));
            ui.scope_builder(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::top_down(egui::Align::Min)), |ui| {
                for &b in acts {
                    if b.button(ui, usable(b)) {
                        act = Some(b);
                    }
                }
            });
        }
        let Some(act) = act.filter(|a| usable(*a)) else { return };
        let every = |v: &[(String, String)]| v.iter().map(|c| c.0.clone()).collect::<HashSet<_>>();
        let columns = &mut shell.columns;
        let picked = match act {
            Act::Show | Act::ShowAll => {
                let ids = if act == Act::Show { to_show } else { every(&hidden) };
                columns.set_shown(&table, &places, &ids, true);
                // They go to the end of the visible ones.
                let added = hidden.iter().map(|h| &h.0).filter(|id| ids.contains(*id));
                let order: Vec<String> = order.iter().chain(added).cloned().collect();
                columns.set_order(&table, &places, &order);
                ids
            }
            Act::Hide | Act::HideAll => {
                let mut ids = if act == Act::Hide { to_hide } else { every(&visible) };
                if ids.len() == visible.len()
                    && let Some(first) = order.first()
                {
                    ids.remove(first);
                }
                columns.set_shown(&table, &places, &ids, false);
                ids
            }
            Act::Order(to) => {
                columns.set_order(&table, &places, &shifted(&order, &to_hide, to));
                to_hide
            }
            Act::Revert => {
                columns.restore(&table, w.before.clone());
                HashSet::new()
            }
            Act::Reset => {
                columns.restore(&table, None);
                HashSet::new()
            }
        };
        // What moved stays selected, wherever it is now.
        let [hidden, visible] = split(columns);
        w.hidden.pick(&picked, &hidden);
        w.visible.pick(&picked, &visible);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const INTERNAL: View = View { tab: TabId::Internal, filter: FilterId::All, tree: false };

    fn names(columns: &Columns, places: &[Place]) -> Vec<String> {
        columns.shown("t", places).iter().map(|s| places[s.place].id.clone()).collect()
    }

    fn ids(v: &[&str]) -> HashSet<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn columns_that_come_and_go_keep_their_place_and_their_series_choice() {
        let all = INTERNAL.places(&Analysis::default());
        let without: Vec<Place> = all.iter().filter(|p| p.id != "Status Code").cloned().collect();
        let mut c = Columns::default();
        // Moved to the front while Status Code is missing.
        let mut order: Vec<String> = without.iter().map(|p| p.id.clone()).collect();
        let last = order.pop().unwrap();
        order.insert(0, last.clone());
        c.set_order("t", &without, &order);
        let now = names(&c, &all);
        assert_eq!(now[0], last);
        let at = |id: &str| now.iter().position(|n| n == id).unwrap();
        assert_eq!(at("Status Code"), at("Content Type") + 1, "a new column follows the one it usually does");
        // Gone again and back: still there.
        c.set_width("t", &all, "Status Code", 77.0);
        assert!(!names(&c, &without).contains(&"Status Code".to_string()));
        assert!(c.shown("t", &all).iter().any(|s| all[s.place].id == "Status Code" && s.width == 77.0));

        // A second title, in a later crawl, is as hidden as the first.
        c.set_shown("t", &all, &ids(&["Title 1"]), false);
        let mut more = all.clone();
        let title = more.iter().position(|p| p.id == "Title 1").unwrap();
        more.insert(title + 1, Place { id: "Title 2".into(), ..more[title].clone() });
        assert!(!names(&c, &more).contains(&"Title 2".to_string()));
    }

    #[test]
    fn saving_keeps_what_others_wrote_and_what_could_not_be_written() {
        let dir = std::env::temp_dir().join(format!("crawlcraft-columns-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&dir);
        let file = dir.join(FILE);
        let all = INTERNAL.places(&Analysis::default());
        let (mut one, mut two) = (Columns::default(), Columns::default());
        one.set_width("a", &all, "Status", 50.0);
        two.set_width("b", &all, "Status", 60.0);
        one.save_to(&file).unwrap();
        two.save_to(&file).unwrap();
        let kept = || read(&file).unwrap().unwrap().into_keys().collect::<Vec<_>>();
        assert_eq!(kept(), ["a", "b"], "two windows with a table each");

        // A folder in the file's place can't be read: the change waits.
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir(&file).unwrap();
        one.set_width("c", &all, "Status", 70.0);
        assert!(one.save_to(&file).is_err());
        std::fs::remove_dir(&file).unwrap();
        one.save_to(&file).unwrap();
        assert_eq!(kept(), ["c"]);

        std::fs::write(&file, "not ours").unwrap();
        one.set_width("a", &all, "Status", 80.0);
        one.save_to(&file).unwrap();
        assert_eq!(kept(), ["a"]);
        assert_eq!(std::fs::read_to_string(dir.join("columns.unreadable.json")).unwrap(), "not ours");
        _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_table_is_never_without_a_column() {
        let all = INTERNAL.places(&Analysis::default());
        let mut c = Columns::default();
        c.set_shown("t", &all, &all.iter().map(|p| p.id.clone()).collect(), false);
        assert_eq!(names(&c, &all), [all[0].id.clone()]);
    }

    #[test]
    fn picked_columns_move_together() {
        let order: Vec<String> = ["a", "b", "c", "d", "e"].map(String::from).into();
        let after = |picked: &[&str], to| shifted(&order, &ids(picked), to).concat();
        assert_eq!(after(&["b", "d"], Move::Up), "badce");
        assert_eq!(after(&["b", "d"], Move::Down), "acbed");
        assert_eq!(after(&["b", "d"], Move::Top), "bdace");
        assert_eq!(after(&["b", "d"], Move::Bottom), "acebd");
        assert_eq!(after(&["a", "b"], Move::Up), "abcde", "nowhere to go");
        assert_eq!(after(&["d", "e"], Move::Down), "abcde");
    }

    #[test]
    fn filters_share_a_tabs_columns_unless_they_have_their_own() {
        let name = |tab, filter| View { tab, filter, tree: false }.name();
        assert_eq!(name(TabId::PageTitles, FilterId::Missing), name(TabId::PageTitles, FilterId::All));
        let content = TabId::Content.filters().into_iter().map(|f| name(TabId::Content, f)).collect::<HashSet<_>>();
        assert!(content.len() > 1);
        assert_ne!(View { tree: true, ..INTERNAL }.name(), INTERNAL.name());
    }
}
