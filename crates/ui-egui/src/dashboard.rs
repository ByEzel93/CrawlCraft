//! The Dashboard tab: a board of widgets on a 50 px grid that sum up the crawl. Widgets are moved
//! by their header and resized from their edges, snapping to the grid; each has buttons to
//! configure, duplicate, remove, open its tab and lock it. A toolbar picks and manages layouts;
//! round buttons at the bottom right add a widget and undo. The layouts are kept between starts.
//! The look and the default board follow the modelled program (see MECHANICS.md).

use std::sync::Arc;

use egui::{Align2, Color32, CursorIcon, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};

use crate::dashboard_model::{self as model, Kind, Layout, MAX_ROWS, MIN_COLUMNS, Widget};
use crate::dashboard_widgets::{self as content, Open};
use crate::i18n::tr;
use crate::theme::Theme;
use crate::{OverviewTab, Shell};
use crawlcraft_core::json::Field;

const CELL: f32 = Theme::DASH_CELL;
const HEADER: f32 = 32.0;
const TOOLBAR: f32 = 40.0;
const UNDO_LIMIT: usize = 50;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Edges {
    left: bool,
    right: bool,
    top: bool,
    bottom: bool,
}

#[derive(Clone, Copy, Debug)]
struct Drag {
    id: u64,
    edges: Edges,
    start: (i32, i32, i32, i32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Confirm {
    Clear,
    Restore,
    Delete,
}

/// The buttons in a widget's header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Button {
    Configure,
    Duplicate,
    Remove,
    Open,
    Lock,
}

pub struct Board {
    layouts: Vec<Layout>,
    current: usize,
    undo: Vec<Vec<Widget>>,
    drag: Option<Drag>,
    settings: Option<u64>,
    selected: Option<u64>,
    confirm: Option<Confirm>,
    rename: Option<String>,
    /// A widget whose open button was pressed this frame.
    open: Option<u64>,
    next_id: u64,
    /// Set when a layout or its widgets change; the board is saved at the end of that frame.
    dirty: bool,
    columns: i32,
    /// How wide a grid cell is drawn: the columns in use are stretched or squeezed to the board's
    /// width, so it scrolls sideways only when they would get under half of `CELL` (cells are
    /// always `CELL` tall).
    cell_w: f32,
    /// The board's visible part, for Save Image.
    view: Rect,
    /// The window's picture once it arrives, after Save Image.
    shot: Option<std::sync::Arc<std::sync::Mutex<Option<std::sync::Arc<egui::ColorImage>>>>>,
}

impl Default for Board {
    fn default() -> Self {
        Board {
            layouts: vec![model::default_layout()],
            current: 0,
            undo: Vec::new(),
            drag: None,
            settings: None,
            selected: None,
            confirm: None,
            rename: None,
            open: None,
            next_id: 1000,
            dirty: false,
            columns: 36,
            cell_w: CELL,
            view: Rect::NOTHING,
            shot: None,
        }
    }
}

impl Board {
    /// The saved layouts, or the default board.
    pub fn load() -> Board {
        let mut b = Board::default();
        let saved = crate::i18n::settings_file("dashboard.json")
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok());
        if let Some(v) = saved {
            let layouts: Vec<Layout> = v.field("layouts").as_array().into_iter().flatten().filter_map(|l| model::layout_from(l, &mut b.next_id)).collect();
            if !layouts.is_empty() {
                b.current = v.field("current").as_u64().and_then(|i| usize::try_from(i).ok()).filter(|i| *i < layouts.len()).unwrap_or(0);
                b.layouts = layouts;
            }
        }
        b
    }

    fn save(&self) -> Result<(), String> {
        let path = crate::i18n::settings_file("dashboard.json").ok_or_else(|| "no home folder".to_string())?;
        let v = serde_json::json!({"current": self.current, "layouts": self.layouts.iter().map(model::layout_json).collect::<Vec<_>>()});
        crawlcraft_engine::session::write_whole(&path, v.to_string().as_bytes())
    }

    /// The layout on screen. `load` and `switch_to` keep `current` in range, the list is never empty
    /// (the default board has one, and the last layout cannot be deleted), so the index is valid.
    #[allow(clippy::indexing_slicing, reason = "current is below layouts.len() and layouts is never empty; see load, switch_to and the delete confirmation")]
    fn layout(&self) -> &Layout {
        &self.layouts[self.current]
    }

    #[allow(clippy::indexing_slicing, reason = "current is below layouts.len() and layouts is never empty; see load, switch_to and the delete confirmation")]
    fn layout_mut(&mut self) -> &mut Layout {
        &mut self.layouts[self.current]
    }

    fn widgets(&self) -> &[Widget] {
        self.layout().widgets.as_slice()
    }

    /// The current widgets, as a copy that stays as it was when a change is made to the board.
    fn shared_widgets(&self) -> Arc<Vec<Widget>> {
        Arc::clone(&self.layout().widgets)
    }

    /// Changing the widgets marks the board for saving. Copies from `shared_widgets` are not
    /// touched; the list is copied only if one is still held.
    fn widgets_mut(&mut self) -> &mut Vec<Widget> {
        self.dirty = true;
        Arc::make_mut(&mut self.layout_mut().widgets)
    }

    /// Remembers the board for Undo before a change.
    fn checkpoint(&mut self) {
        let w = self.widgets().to_vec();
        self.undo.push(w);
        if self.undo.len() > UNDO_LIMIT {
            self.undo.remove(0);
        }
    }

    fn fits(&self, id: u64, (col, row, cols, rows): (i32, i32, i32, i32)) -> bool {
        col >= 0 && row >= 0 && row + rows <= MAX_ROWS && !self.widgets().iter().any(|w| w.id != id && w.overlaps(col, row, cols, rows))
    }

    fn add(&mut self, kind: Kind, (cols, rows): (i32, i32)) {
        if let Some((col, row)) = model::free_spot(self.widgets(), cols, rows, self.columns) {
            self.checkpoint();
            self.next_id += 1;
            let id = self.next_id;
            self.widgets_mut().push(Widget { id, kind, title: String::new(), col, row, cols, rows, locked: false });
            self.selected = Some(id);
        }
    }

    fn switch_to(&mut self, i: usize) {
        self.current = i;
        self.dirty = true;
        self.undo.clear();
        self.settings = None;
        self.selected = None;
    }

    fn new_name(&self) -> String {
        if self.layouts.len() == 1 { tr("My Dashboard") } else { tr("New Dashboard") }
    }
}

pub fn show(shell: &mut Shell, ui: &mut Ui) {
    let mut board = std::mem::take(&mut shell.dashboard);
    let area = ui.available_rect_before_wrap();
    ui.painter().rect_filled(area, 0.0, Theme::c().dash_board);
    let bar = Rect::from_min_size(area.min, vec2(area.width(), TOOLBAR));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(bar.shrink2(vec2(8.0, 6.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
    toolbar(shell, &mut board, &mut child);
    ui.painter().line_segment([pos2(bar.left(), bar.bottom() - 0.5), pos2(bar.right(), bar.bottom() - 0.5)], Stroke::new(1.0, Theme::c().dash_border));
    let view = Rect::from_min_max(pos2(area.left(), bar.bottom()), area.max);
    board.view = view;
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(view));
    canvas(shell, &mut board, &mut child, view);
    floating(&mut board, ui, view);
    dialogs(shell, &mut board, ui.ctx());
    take_picture(shell, &mut board, ui.ctx());
    open_tab(shell, &mut board);
    if std::mem::take(&mut board.dirty)
        && let Err(e) = board.save()
    {
        shell.message = Some((format!("{} {e}", tr("The dashboard couldn't be saved:")), true));
    }
    shell.dashboard = board;
    ui.allocate_rect(area, Sense::hover());
}

/// The open button: the widget's tab and filter, or the Issues list at the right.
fn open_tab(shell: &mut Shell, b: &mut Board) {
    let Some(id) = b.open.take() else { return };
    match b.widgets().iter().find(|w| w.id == id).and_then(|w| content::can_open(&w.kind)) {
        Some(Open::Tab(tab, filter)) => shell.select(tab, filter),
        Some(Open::Issues) => shell.overview_tab = OverviewTab::Issues,
        None => {}
    }
}

fn toolbar(shell: &mut Shell, b: &mut Board, ui: &mut Ui) {
    let names: Vec<String> = b.layouts.iter().map(|l| if l.name == "Default" { tr("Default") } else { l.name.clone() }).collect();
    let mut pick = None;
    egui::ComboBox::from_id_salt("dash_layouts")
        .width(200.0)
        .selected_text(names.get(b.current).map_or("", String::as_str))
        .show_ui(ui, |ui| {
            for (i, n) in names.iter().enumerate() {
                if crate::widgets::dropdown_item(ui, i == b.current, n, None).clicked() {
                    pick = Some(i);
                }
            }
        })
        .response
        .on_hover_text(tr("Choose which dashboard to show"));
    if let Some(i) = pick.filter(|i| *i != b.current) {
        b.switch_to(i);
    }
    let menu = ui.menu_button("☰", |ui| layout_menu(shell, b, ui));
    menu.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Dashboard layouts")));
    ui.add_space(12.0);
    if ui.button(tr("Save Image")).clicked() {
        let slot = std::sync::Arc::new(std::sync::Mutex::new(None));
        b.shot = Some(slot.clone());
        let waker = ui.ctx().clone();
        ui.ctx().request_screenshot(move |img| {
            if let Ok(mut g) = slot.lock() {
                *g = Some(img);
            }
            waker.request_repaint();
        });
    }
    if ui.button(tr("Auto Arrange")).clicked() {
        b.checkpoint();
        let columns = b.columns;
        model::arrange(b.widgets_mut(), columns);
    }
    if ui.button(tr("Clear Widgets")).clicked() {
        b.confirm = Some(Confirm::Clear);
    }
    if ui.button(tr("Restore Default")).clicked() {
        b.confirm = Some(Confirm::Restore);
    }
}

fn layout_menu(shell: &mut Shell, b: &mut Board, ui: &mut Ui) {
    if ui.button(tr("New")).clicked() {
        let name = b.new_name();
        b.layouts.push(Layout { name, widgets: Arc::new(Vec::new()) });
        b.switch_to(b.layouts.len() - 1);
    }
    if ui.button(tr("Duplicate")).clicked() {
        let name = b.new_name();
        let widgets = Arc::new(b.widgets().to_vec());
        b.layouts.push(Layout { name, widgets });
        b.switch_to(b.layouts.len() - 1);
    }
    if ui.button(tr("Rename")).clicked() {
        b.rename = Some(b.layout().name.clone());
    }
    if ui.add_enabled(b.layouts.len() > 1, egui::Button::new(tr("Delete"))).clicked() {
        b.confirm = Some(Confirm::Delete);
    }
    ui.separator();
    if ui.button(tr("Export")).clicked() {
        export(shell, b);
    }
    if ui.button(tr("Import")).clicked() {
        import(shell, b);
    }
}

fn export(shell: &mut Shell, b: &Board) {
    let layout = b.layout();
    let Some(path) = rfd::FileDialog::new().add_filter(tr("Dashboard"), &["json"]).set_file_name(format!("{}.json", layout.name)).save_file() else {
        return;
    };
    let text = serde_json::to_string_pretty(&model::layout_json(layout)).unwrap_or_default();
    shell.message = Some(match std::fs::write(&path, text) {
        Ok(()) => (format!("{} {}", tr("Exported to"), path.display()), false),
        Err(e) => (format!("{} {}: {e}", tr("Could Not Export Dashboard"), path.display()), true),
    });
}

fn import(shell: &mut Shell, b: &mut Board) {
    let Some(path) = rfd::FileDialog::new().add_filter(tr("Dashboard"), &["json"]).pick_file() else { return };
    let read = std::fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| model::layout_from(&v, &mut b.next_id));
    match read {
        Some(l) => {
            b.layouts.push(l);
            b.switch_to(b.layouts.len() - 1);
        }
        None => shell.message = Some((format!("{}: {}", tr("Could Not Import Dashboard"), path.display()), true)),
    }
}

/// The scrolling board: lattice, widgets, and the drag preview.
fn canvas(shell: &mut Shell, b: &mut Board, ui: &mut Ui, view: Rect) {
    // Room left of the vertical scroll bar.
    let width = view.width() - ui.spacing().scroll.allocated_width();
    let last_row = b.widgets().iter().map(|w| w.row + w.rows).max().unwrap_or(0);
    let used_cols = b.widgets().iter().map(|w| w.col + w.cols).max().unwrap_or(0).max(MIN_COLUMNS.max((width / CELL).floor() as i32));
    b.columns = used_cols;
    // Only a very narrow window (cells under half their size) still scrolls sideways.
    b.cell_w = (width / used_cols as f32).max(CELL / 2.0);
    let size = vec2(used_cols as f32 * b.cell_w, (MAX_ROWS.min(last_row + 6) as f32 * CELL).max(view.height()));
    egui::ScrollArea::both().id_salt("dash_board").auto_shrink([false, false]).show(ui, |ui| {
        let (board, _) = ui.allocate_exact_size(size, Sense::hover());
        lattice(ui, board, b.cell_w);
        // A copy of the list: a widget's button may change the board while the list is drawn.
        let widgets = b.shared_widgets();
        for w in widgets.iter() {
            widget(shell, b, ui, board.min, w);
        }
    });
    if b.widgets().is_empty() {
        ui.painter().text(view.center(), Align2::CENTER_CENTER, tr("Add a widget"), Theme::font(Theme::FONT_EMPTY), Theme::c().placeholder_text);
    }
}

/// Dots every half cell, as the original's board background.
fn lattice(ui: &Ui, board: Rect, cell_w: f32) {
    let clip = ui.clip_rect().intersect(board);
    let (step_x, step_y) = (cell_w / 2.0, CELL / 2.0);
    let first = |from: f32, origin: f32, step: f32| origin + step / 2.0 + ((from - origin) / step).floor().max(0.0) * step;
    let p = ui.painter();
    let mut y = first(clip.top(), board.top(), step_y);
    while y < clip.bottom() {
        let mut x = first(clip.left(), board.left(), step_x);
        while x < clip.right() {
            p.circle_filled(pos2(x, y), 1.5, Theme::c().dash_lattice);
            x += step_x;
        }
        y += step_y;
    }
}

fn cell_rect(origin: Pos2, cell_w: f32, (col, row, cols, rows): (i32, i32, i32, i32)) -> Rect {
    Rect::from_min_size(origin + vec2(col as f32 * cell_w, row as f32 * CELL), vec2(cols as f32 * cell_w, rows as f32 * CELL))
}

/// Where a drag would put the widget: moved, or resized from the dragged edges, in whole cells.
fn dragged_to(d: &Drag, delta: egui::Vec2, cell_w: f32) -> (i32, i32, i32, i32) {
    let (dc, dr) = ((delta.x / cell_w).round() as i32, (delta.y / CELL).round() as i32);
    let (col, row, cols, rows) = d.start;
    if d.edges == Edges::default() {
        return (col + dc, row + dr, cols, rows);
    }
    let min_c = (Theme::DASH_MIN_W / cell_w).ceil() as i32;
    let min_r = (Theme::DASH_MIN_H / CELL).ceil() as i32;
    let (mut l, mut t, mut r, mut btm) = (col, row, col + cols, row + rows);
    if d.edges.left {
        l = (col + dc).min(r - min_c);
    }
    if d.edges.right {
        r = (r + dc).max(l + min_c);
    }
    if d.edges.top {
        t = (row + dr).min(btm - min_r);
    }
    if d.edges.bottom {
        btm = (btm + dr).max(t + min_r);
    }
    (l, t, r - l, btm - t)
}

fn widget(shell: &mut Shell, b: &mut Board, ui: &mut Ui, origin: Pos2, w: &Widget) {
    let dragging = b.drag.filter(|d| d.id == w.id);
    let delta = ui.ctx().input(|i| i.pointer.interact_pos().zip(i.pointer.press_origin()).map(|(a, o)| a - o)).unwrap_or_default();
    let target = dragging.map(|d| dragged_to(&d, delta, b.cell_w));
    let rect = cell_rect(origin, b.cell_w, target.unwrap_or((w.col, w.row, w.cols, w.rows)));
    let hovered = ui.rect_contains_pointer(rect);
    frame(ui, rect, hovered || dragging.is_some(), b.selected == Some(w.id));
    let head = Rect::from_min_size(rect.min, vec2(rect.width(), HEADER));
    let th = shell.session.config().thresholds;
    let title = if w.title.trim().is_empty() { content::title(&w.kind, &th) } else { w.title.clone() };
    let buttons = header_buttons(b, ui, w, head, hovered);
    let shown = crate::widgets::elide(ui.painter(), title.clone(), head.width() - 20.0 - buttons);
    ui.painter().text(pos2(head.left() + 10.0, head.center().y), Align2::LEFT_CENTER, shown, Theme::bold(Theme::FONT_DASH_TITLE), Theme::c().text);
    let body = Rect::from_min_max(pos2(rect.left() + 10.0, head.bottom() + 6.0), pos2(rect.right() - 10.0, rect.bottom() - 6.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body).id_salt(("dash_body", w.id)));
    child.set_clip_rect(body.intersect(ui.clip_rect()));
    content::body(shell, &mut child, body, w);
    handles(b, ui, w, rect, head.with_max_x(head.right() - buttons), &title);
    if let (Some(d), Some(t)) = (dragging, target) {
        drop(b, ui, w.id, rect, d, t);
    }
}

/// The widget's card: fill, border, a shadow while hovered or dragged, the selection outline and
/// the rule under the header.
fn frame(ui: &Ui, rect: Rect, raised: bool, selected: bool) {
    let p = ui.painter();
    if raised {
        let shadow = egui::epaint::Shadow { offset: [0, 3], blur: 12, spread: 0, color: Color32::from_black_alpha(64) };
        p.add(shadow.as_shape(rect, 5.0));
    }
    p.rect_filled(rect, 5.0, Theme::c().dash_widget);
    p.rect_stroke(rect, 5.0, Stroke::new(1.0, Theme::c().dash_border), egui::StrokeKind::Inside);
    if selected {
        p.rect_stroke(rect, 5.0, Stroke::new(2.0, Theme::c().dash_accent), egui::StrokeKind::Inside);
    }
    let y = rect.top() + HEADER;
    p.line_segment([pos2(rect.left() + 1.0, y), pos2(rect.right() - 1.0, y)], Stroke::new(1.0, Theme::c().dash_border));
}

/// Tints the dragged widget green where it may land and red where it may not; on release, puts
/// it there if allowed.
fn drop(b: &mut Board, ui: &Ui, id: u64, rect: Rect, d: Drag, t: (i32, i32, i32, i32)) {
    let ok = b.fits(id, t);
    ui.painter().rect_filled(rect, 5.0, if ok { Theme::c().dash_drop_ok } else { Theme::c().dash_drop_blocked });
    if ui.ctx().input(|i| i.pointer.any_down()) {
        return;
    }
    b.drag = None;
    if ok && t != d.start {
        b.checkpoint();
        if let Some(x) = b.widgets_mut().iter_mut().find(|x| x.id == id) {
            (x.col, x.row, x.cols, x.rows) = t;
        }
    }
}

fn button_label(btn: Button, locked: bool) -> &'static str {
    match btn {
        Button::Configure => "Configure widget",
        Button::Duplicate => "Duplicate widget",
        Button::Remove => "Remove widget",
        Button::Open => "Open the tab behind this widget",
        Button::Lock if locked => "Unlock widget",
        Button::Lock => "Lock widget in place",
    }
}

/// The header buttons while the pointer is over the widget (a locked widget always shows its
/// lock); returns the width they take.
fn header_buttons(b: &mut Board, ui: &mut Ui, w: &Widget, head: Rect, hovered: bool) -> f32 {
    let mut list = vec![Button::Configure, Button::Duplicate, Button::Remove];
    if content::can_open(&w.kind).is_some() {
        list.push(Button::Open);
    }
    list.push(Button::Lock);
    let n = list.len();
    let ids: Vec<_> = list.iter().map(|btn| ui.scope_id().with(("dash_btn", w.id, *btn as u8))).collect();
    // A button the keyboard has reached is drawn, so its focus shows.
    let focused = ids.iter().any(|id| ui.memory(|m| m.has_focus(*id)));
    let show = hovered || b.settings == Some(w.id) || focused;
    let size = 20.0;
    let left = head.right() - 8.0 - size * n as f32 - 2.0 * (n as f32 - 1.0);
    // Every button is registered, drawn or not, so that Tab reaches each one.
    for (k, (btn, id)) in list.into_iter().zip(ids).enumerate() {
        let drawn = show || (w.locked && btn == Button::Lock);
        let r = Rect::from_min_size(pos2(left + k as f32 * (size + 2.0), head.center().y - size / 2.0), vec2(size, size));
        let label = tr(button_label(btn, w.locked));
        let resp = ui.interact(r, id, Sense::click()).on_hover_text(&label);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
        if drawn {
            if resp.hovered() {
                ui.painter().rect_filled(r, 3.0, Theme::c().table_row_alt);
            }
            let colour = if resp.hovered() {
                Theme::c().text
            } else if btn == Button::Lock && w.locked {
                Theme::c().dash_accent
            } else {
                Theme::c().text_muted
            };
            icon(ui.painter(), btn, r.center(), colour, w.locked);
            if resp.has_focus() {
                ui.painter().rect_stroke(r, 3.0, Stroke::new(1.5, Theme::c().dash_accent), egui::StrokeKind::Inside);
            }
        }
        if resp.clicked() {
            press(b, w, btn);
        }
    }
    let lock_left = left + (n - 1) as f32 * (size + 2.0);
    if show {
        head.right() - left
    } else if w.locked {
        head.right() - lock_left
    } else {
        0.0
    }
}

fn press(b: &mut Board, w: &Widget, btn: Button) {
    match btn {
        Button::Configure => {
            b.checkpoint();
            b.settings = Some(w.id);
            b.selected = Some(w.id);
        }
        Button::Duplicate => b.add(w.kind.clone(), (w.cols, w.rows)),
        Button::Remove => {
            b.checkpoint();
            b.widgets_mut().retain(|x| x.id != w.id);
            if b.settings == Some(w.id) {
                b.settings = None;
            }
        }
        Button::Open => b.open = Some(w.id),
        Button::Lock => {
            b.checkpoint();
            if let Some(x) = b.widgets_mut().iter_mut().find(|x| x.id == w.id) {
                x.locked = !x.locked;
            }
        }
    }
}

fn icon(p: &egui::Painter, btn: Button, c: Pos2, colour: Color32, locked: bool) {
    let s = Stroke::new(1.4, colour);
    match btn {
        Button::Configure => crate::widgets::glyph(p, crate::widgets::Glyph::Gear, c, colour),
        Button::Duplicate => {
            p.rect_stroke(Rect::from_min_size(c + vec2(-6.0, -6.0), vec2(8.0, 8.0)), 1.0, s, egui::StrokeKind::Middle);
            p.rect_stroke(Rect::from_min_size(c + vec2(-2.0, -2.0), vec2(8.0, 8.0)), 1.0, s, egui::StrokeKind::Middle);
        }
        Button::Remove => {
            p.line_segment([c + vec2(-5.0, -5.0), c + vec2(5.0, 5.0)], s);
            p.line_segment([c + vec2(5.0, -5.0), c + vec2(-5.0, 5.0)], s);
        }
        Button::Open => {
            p.rect_stroke(Rect::from_min_size(c + vec2(-6.0, -4.0), vec2(10.0, 10.0)), 1.0, s, egui::StrokeKind::Middle);
            p.line_segment([c + vec2(-1.0, 1.0), c + vec2(6.0, -6.0)], s);
            p.line_segment([c + vec2(1.5, -6.0), c + vec2(6.0, -6.0)], s);
            p.line_segment([c + vec2(6.0, -6.0), c + vec2(6.0, -1.5)], s);
        }
        Button::Lock => {
            p.rect_filled(Rect::from_min_size(c + vec2(-5.0, -1.0), vec2(10.0, 7.0)), 1.0, colour);
            // An open lock's shackle is lifted on the right.
            let lift = if locked { 0.0 } else { 2.0 };
            p.line_segment([c + vec2(-3.0, -1.0), c + vec2(-3.0, -5.0)], s);
            p.line_segment([c + vec2(3.0, -1.0 - lift), c + vec2(3.0, -5.0)], s);
            p.line_segment([c + vec2(-3.0, -5.0), c + vec2(3.0, -5.0)], s);
        }
    }
}

/// The eight places a widget is resized from, with their cursors.
fn resize_zones(rect: Rect) -> [(Edges, Rect, CursorIcon); 8] {
    let t = 6.0;
    let (l, r, top, btm) = (rect.left(), rect.right(), rect.top(), rect.bottom());
    let e = |left, right, top, bottom| Edges { left, right, top, bottom };
    [
        (e(true, false, false, false), Rect::from_min_max(pos2(l, top + t), pos2(l + t, btm - t)), CursorIcon::ResizeHorizontal),
        (e(false, true, false, false), Rect::from_min_max(pos2(r - t, top + t), pos2(r, btm - t)), CursorIcon::ResizeHorizontal),
        (e(false, false, true, false), Rect::from_min_max(pos2(l + t, top), pos2(r - t, top + t)), CursorIcon::ResizeVertical),
        (e(false, false, false, true), Rect::from_min_max(pos2(l + t, btm - t), pos2(r - t, btm)), CursorIcon::ResizeVertical),
        (e(true, false, true, false), Rect::from_min_size(pos2(l, top), vec2(t, t)), CursorIcon::ResizeNwSe),
        (e(false, true, false, true), Rect::from_min_size(pos2(r - 12.0, btm - 12.0), vec2(12.0, 12.0)), CursorIcon::ResizeNwSe),
        (e(false, true, true, false), Rect::from_min_size(pos2(r - t, top), vec2(t, t)), CursorIcon::ResizeNeSw),
        (e(true, false, false, true), Rect::from_min_size(pos2(l, btm - t), vec2(t, t)), CursorIcon::ResizeNeSw),
    ]
}

/// Drag by the header to move; the edges and corners resize (not while locked). A click selects.
fn handles(b: &mut Board, ui: &mut Ui, w: &Widget, rect: Rect, grip: Rect, title: &str) {
    if w.locked {
        let sel = ui.interact(grip, ui.scope_id().with(("dash_sel", w.id)), Sense::click());
        if sel.clicked() {
            b.selected = Some(w.id);
        }
        return;
    }
    let mv = ui.interact(grip, ui.scope_id().with(("dash_move", w.id)), Sense::click_and_drag()).on_hover_cursor(CursorIcon::Grab);
    mv.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Group, true, title));
    // With the keyboard on the grip, Alt and an arrow move the widget a cell; with Shift too, the
    // arrow grows or shrinks its right and bottom edges.
    if mv.has_focus() {
        let step = ui.input_mut(|i| {
            let resize = i.modifiers.shift;
            let mods = egui::Modifiers { alt: true, shift: resize, ..Default::default() };
            let arrows =
                [(egui::Key::ArrowLeft, -1.0, 0.0), (egui::Key::ArrowRight, 1.0, 0.0), (egui::Key::ArrowUp, 0.0, -1.0), (egui::Key::ArrowDown, 0.0, 1.0)];
            arrows.into_iter().find_map(|(key, dx, dy)| i.consume_key(mods, key).then_some((dx, dy))).map(|d| (d, resize))
        });
        if let Some(((dx, dy), resize)) = step {
            let edges = Edges { right: resize, bottom: resize, ..Default::default() };
            let d = Drag { id: w.id, edges, start: (w.col, w.row, w.cols, w.rows) };
            let t = dragged_to(&d, vec2(dx * b.cell_w, dy * CELL), b.cell_w);
            if t != d.start && b.fits(w.id, t) {
                b.checkpoint();
                if let Some(x) = b.widgets_mut().iter_mut().find(|x| x.id == w.id) {
                    (x.col, x.row, x.cols, x.rows) = t;
                }
            }
            b.selected = Some(w.id);
        }
    }
    if mv.clicked() {
        b.selected = Some(w.id);
    }
    if mv.drag_started() {
        b.drag = Some(Drag { id: w.id, edges: Edges::default(), start: (w.col, w.row, w.cols, w.rows) });
        b.selected = Some(w.id);
    }
    for (k, (edges, zone, cursor)) in resize_zones(rect).into_iter().enumerate() {
        let resp = ui.interact(zone, ui.scope_id().with(("dash_size", w.id, k)), Sense::drag()).on_hover_cursor(cursor);
        if resp.drag_started() {
            b.drag = Some(Drag { id: w.id, edges, start: (w.col, w.row, w.cols, w.rows) });
        }
    }
    let c = rect.right_bottom() - vec2(4.0, 4.0);
    ui.painter().add(egui::Shape::convex_polygon(vec![c, c - vec2(0.0, 8.0), c - vec2(8.0, 0.0)], Theme::c().dash_border, Stroke::NONE));
}

const ADD_KEYS: [(egui::Key, &str); 11] = [
    (egui::Key::Num1, "1"),
    (egui::Key::Num2, "2"),
    (egui::Key::Num3, "3"),
    (egui::Key::Num4, "4"),
    (egui::Key::Num5, "5"),
    (egui::Key::Num6, "6"),
    (egui::Key::Num7, "7"),
    (egui::Key::Num8, "8"),
    (egui::Key::Num9, "9"),
    (egui::Key::Num0, "0"),
    (egui::Key::Minus, "-"),
];

/// The round add button and the smaller undo button in the board's bottom-right corner.
fn floating(b: &mut Board, ui: &mut Ui, view: Rect) {
    let add_c = view.right_bottom() - vec2(24.0 + 38.0, 24.0 + 38.0);
    add_button(b, ui, add_c);
    undo_button(b, ui, add_c - vec2(38.0 + 12.0 + 20.0, -18.0));
}

fn add_button(b: &mut Board, ui: &mut Ui, c: Pos2) {
    let catalogue = Kind::catalogue();
    let room: Vec<bool> = catalogue.iter().map(|(_, _, size)| model::free_spot(b.widgets(), size.0, size.1, b.columns).is_some()).collect();
    let any_room = room.iter().any(|r| *r);
    let resp = ui.interact(Rect::from_center_size(c, vec2(76.0, 76.0)), ui.scope_id().with("dash_add"), Sense::click());
    ui.painter().circle_filled(c, 38.0, if any_room { Theme::c().dash_accent } else { Theme::c().dash_accent.gamma_multiply(0.25) });
    let plus = Stroke::new(4.0, Color32::WHITE);
    ui.painter().line_segment([c - vec2(14.0, 0.0), c + vec2(14.0, 0.0)], plus);
    ui.painter().line_segment([c - vec2(0.0, 14.0), c + vec2(0.0, 14.0)], plus);
    let resp = resp.on_hover_text(tr(if any_room { "Add a widget" } else { "No room on the dashboard for this widget" }));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, any_room, tr("Add a widget")));
    let mut chosen = None;
    egui::Popup::menu(&resp).show(|ui| {
        for (i, (label, _, _)) in catalogue.iter().enumerate() {
            let item = ui.add_enabled(room.get(i).copied().unwrap_or(false), egui::Button::new(tr(label)).shortcut_text(ADD_KEYS.get(i).map_or("", |k| k.1)));
            if item.clicked() {
                chosen = Some(i);
            }
        }
        if let Some(i) = ui.input(|inp| ADD_KEYS.iter().position(|(k, _)| inp.key_pressed(*k))).filter(|i| room.get(*i).copied().unwrap_or(false)) {
            chosen = Some(i);
            ui.close();
        }
    });
    if let Some(i) = chosen
        && let Some((_, kind, size)) = catalogue.get(i).cloned()
    {
        b.add(kind, size);
    }
}

fn undo_button(b: &mut Board, ui: &mut Ui, c: Pos2) {
    let can_undo = !b.undo.is_empty();
    let resp =
        ui.interact(Rect::from_center_size(c, vec2(40.0, 40.0)), ui.scope_id().with("dash_undo"), Sense::click()).on_hover_text(tr("Undo the last change"));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, can_undo, tr("Undo the last change")));
    ui.painter().circle_filled(c, 20.0, if can_undo { Theme::c().dash_accent } else { Theme::c().dash_accent.gamma_multiply(0.25) });
    // A curved arrow turning back to the left.
    let s = Stroke::new(2.2, Color32::WHITE);
    let arc: Vec<Pos2> = (0..=12)
        .map(|k| {
            let a = std::f32::consts::PI * (1.0 + k as f32 / 12.0);
            c + vec2(a.cos(), a.sin()) * 8.0 + vec2(0.0, 4.0)
        })
        .collect();
    let tip = arc.first().copied().unwrap_or(c);
    ui.painter().add(egui::Shape::line(arc, s));
    ui.painter().line_segment([tip, tip + vec2(-4.0, -4.0)], s);
    ui.painter().line_segment([tip, tip + vec2(4.0, -4.0)], s);
    if resp.clicked()
        && let Some(prev) = b.undo.pop()
    {
        *b.widgets_mut() = prev;
        b.settings = None;
    }
}

/// The settings window, the confirmations and the rename prompt.
fn dialogs(shell: &mut Shell, b: &mut Board, ctx: &egui::Context) {
    settings(shell, b, ctx);
    confirm(b, ctx);
    rename(b, ctx);
}

fn settings(shell: &mut Shell, b: &mut Board, ctx: &egui::Context) {
    let Some(id) = b.settings else { return };
    let th = shell.session.config().thresholds;
    let a = shell.analysis();
    let mut open = true;
    let mut done = true;
    let mut changed = false;
    // Edited in place: the board is marked for saving only when this widget really changed, not on
    // every frame the dialog is open. The widget is copied to compare it (one widget, only here).
    if let Some(w) = Arc::make_mut(&mut b.layouts[b.current].widgets).iter_mut().find(|w| w.id == id) {
        done = false;
        let before = w.clone();
        crate::widgets::dialog(tr("Configure widget"), ctx).id(egui::Id::unique("dash_settings_win")).open(&mut open).resizable(false).show(ctx, |ui| {
            content::settings(ui, w, &th, &a);
            ui.separator();
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| done = ui.button(tr("OK")).clicked());
        });
        changed = *w != before;
    }
    b.dirty |= changed;
    if done || !open {
        b.settings = None;
    }
}

fn confirm(b: &mut Board, ctx: &egui::Context) {
    let Some(c) = b.confirm else { return };
    let text = match c {
        Confirm::Clear => "All widgets will be removed from this dashboard. Undo brings them back.",
        Confirm::Restore => "This dashboard will be replaced with the default widgets. Undo brings yours back.",
        Confirm::Delete => "This dashboard and its widgets will be deleted. This cannot be undone.",
    };
    let mut answer = None;
    egui::Modal::new(egui::Id::unique("dash_confirm")).show(ctx, |ui| {
        ui.set_max_width(380.0);
        ui.label(tr(text));
        ui.add_space(10.0);
        answer = crate::widgets::ok_cancel(ui, true);
    });
    if answer == Some(true) {
        match c {
            Confirm::Clear => {
                b.checkpoint();
                b.widgets_mut().clear();
            }
            Confirm::Restore => {
                b.checkpoint();
                *b.widgets_mut() = model::default_widgets();
            }
            Confirm::Delete => {
                if b.layouts.len() > 1 && b.current < b.layouts.len() {
                    b.layouts.remove(b.current);
                    b.switch_to(b.current.saturating_sub(1));
                }
            }
        }
    }
    if answer.is_some() {
        b.confirm = None;
    }
}

fn rename(b: &mut Board, ctx: &egui::Context) {
    let Some(mut name) = b.rename.take() else { return };
    let mut answer = None;
    egui::Modal::new(egui::Id::unique("dash_rename")).show(ctx, |ui| {
        ui.label(egui::RichText::new(tr("Rename Dashboard")).strong());
        ui.label(tr("Enter a name for this dashboard"));
        let edit = ui.add(egui::TextEdit::singleline(&mut name).desired_width(300.0));
        edit.request_focus();
        ui.add_space(8.0);
        let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        answer = crate::widgets::ok_cancel(ui, !name.trim().is_empty()).or(enter.then_some(true));
    });
    match answer {
        Some(true) if !name.trim().is_empty() => {
            b.layout_mut().name = name.trim().to_string();
            b.dirty = true;
        }
        Some(_) => {}
        None => b.rename = Some(name),
    }
}

/// Save Image: once the window's picture arrives, keeps the board's visible part as a PNG in
/// Downloads.
fn take_picture(shell: &mut Shell, b: &mut Board, ctx: &egui::Context) {
    let Some(slot) = b.shot.clone() else { return };
    let Some(img) = slot.lock().ok().and_then(|mut g| g.take()) else { return };
    b.shot = None;
    let region = img.region(&b.view, Some(ctx.pixels_per_point()));
    let path = shell.export_path("dashboard", "png");
    let raw: Vec<u8> = region.pixels().iter().flat_map(|c| c.to_array()).collect();
    let saved = image::RgbaImage::from_raw(region.resolution()[0] as u32, region.resolution()[1] as u32, raw)
        .ok_or_else(|| "bad image".to_string())
        .and_then(|i| i.save(&path).map_err(|e| e.to_string()));
    shell.message = Some(match saved {
        Ok(()) => (format!("{} {}", tr("Exported to"), path.display()), false),
        Err(e) => (format!("{} {e}", tr("The image couldn't be saved:")), true),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reading_the_board_does_not_mark_it_for_saving() {
        let b = Board::default();
        assert!(!b.widgets().is_empty(), "the default board has widgets to read");
        assert_eq!(b.shared_widgets().len(), b.widgets().len(), "a copy holds the same widgets");
        assert!(!b.dirty, "a frame that only reads the board saves nothing");
    }

    #[test]
    fn a_change_marks_the_board_for_saving() {
        let mut b = Board::default();
        b.add(Kind::Audit(Vec::new()), (4, 3));
        assert!(b.dirty, "adding a widget is a change to save");
        b.dirty = false;
        b.switch_to(0);
        assert!(b.dirty, "switching dashboards is a change to save");
    }

    #[test]
    fn a_copy_taken_before_a_change_keeps_the_widgets_it_had() {
        let mut b = Board::default();
        let before = b.shared_widgets();
        let count = before.len();
        b.add(Kind::Audit(Vec::new()), (4, 3));
        assert_eq!(before.len(), count, "the copy drawn this frame does not gain the new widget");
        assert_eq!(b.widgets().len(), count + 1, "the board does");
    }

    /// The layout menu's button has a name, so a screen reader doesn't read out only its "☰" glyph.
    #[test]
    fn the_layout_menu_is_named() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut shell = crate::Shell::default();
        let mut board = super::Board::default();
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 300.0))), ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| super::toolbar(&mut shell, &mut board, ui));
        out.textures_delta.clear();
        let tree = out.platform_output.accesskit_update.expect("an accessibility tree");
        assert!(tree.nodes.iter().any(|(_, n)| n.label() == Some("Dashboard layouts")), "the layout menu says what it is");
    }
}
