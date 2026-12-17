//! Drawn widgets shared by the panels: the data table, tab strips and small painted controls.

use egui::{Align2, Color32, CornerRadius, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};

use crate::theme::Theme;

/// Draws `text` in Roboto Bold.
pub fn bold_text(painter: &egui::Painter, pos: Pos2, anchor: Align2, text: &str, size: f32, color: Color32) -> Rect {
    painter.text(pos, anchor, text, Theme::bold(size), color)
}

/// One tab in a strip.
pub struct TabSpec<'a> {
    pub label: &'a str,
    pub selected: bool,
}

/// A row of tabs: bold labels, rounded on the side away from the content, grey when idle and
/// filled with the accent when selected. `top` puts the content below (the strip then has a 2 pt
/// gap and a line above the tabs and a line under them). `reserve_right` keeps room at the end for
/// the overflow button. Tabs that don't fit scroll sideways with the mouse wheel or trackpad, and
/// the selected tab is scrolled into view when it changes. Returns the clicked tab and the rect
/// left over to the right.
pub fn tab_strip(ui: &mut Ui, id: &str, tabs: &[TabSpec<'_>], top: bool, reserve_right: f32) -> (Option<usize>, Rect) {
    let width = ui.available_width();
    // top: line(1) gap(2) tabs line(1); bottom: line(1) tabs gap(2) line(1)
    let height = Theme::TAB_HEIGHT + 4.0;
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, Theme::BASE);
    let line = Stroke::new(1.0, Theme::BORDER);
    let (tab_top, content_line_y, outer_line_y) =
        if top { (rect.top() + 3.0, rect.bottom() - 0.5, rect.top() + 0.5) } else { (rect.top() + 1.0, rect.top() + 0.5, rect.bottom() - 0.5) };
    painter.line_segment([pos2(rect.left(), outer_line_y), pos2(rect.right(), outer_line_y)], line);
    let limit = rect.right() - reserve_right;
    painter.line_segment([pos2(rect.left(), content_line_y), pos2(limit.max(rect.left()), content_line_y)], line);
    let widths: Vec<f32> = tabs
        .iter()
        .map(|t| (ui.painter().layout_no_wrap(t.label.to_string(), Theme::bold(Theme::FONT_TAB), Theme::TEXT_TAB).size().x + 2.0 * Theme::TAB_PAD).round())
        .collect();
    let offset = strip_offset(ui, id, rect, limit, &widths, tabs.iter().position(|t| t.selected));
    let mut x = rect.left() + Theme::TAB_PAD - offset;
    let mut clicked = None;
    let r = Theme::RADIUS;
    let radius = if top { CornerRadius { nw: r, ne: r, sw: 0, se: 0 } } else { CornerRadius { nw: 0, ne: 0, sw: r, se: r } };
    for (i, (t, &w)) in tabs.iter().zip(&widths).enumerate() {
        let tab_rect = Rect::from_min_size(pos2(x, tab_top), vec2(w, Theme::TAB_HEIGHT));
        x += w + Theme::TAB_GAP;
        // A tab that doesn't fit is cut at the strip's edges, as the original does.
        let visible = tab_rect.intersect(Rect::from_min_max(rect.min, pos2(limit, rect.max.y)));
        if visible.width() <= 0.0 {
            continue;
        }
        let resp = ui.interact(visible, ui.scope_id().with(id).with(i), Sense::click());
        let fill = if t.selected {
            Theme::ACCENT
        } else if resp.hovered() {
            Theme::TAB_HOVER
        } else {
            Theme::TAB_IDLE
        };
        let clip = painter.with_clip_rect(visible);
        clip.rect_filled(tab_rect, radius, fill);
        let color = if t.selected { Theme::TEXT_ON_ACCENT } else { Theme::TEXT_TAB };
        clip.text(pos2(tab_rect.left() + Theme::TAB_PAD, tab_rect.center().y), Align2::LEFT_CENTER, t.label, Theme::bold(Theme::FONT_TAB), color);
        if resp.clicked() {
            clicked = Some(i);
        }
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, t.selected, t.label));
    }
    let rest = Rect::from_min_max(pos2(limit, rect.top()), rect.max);
    (clicked, rest)
}

/// How far a tab strip is scrolled: the wheel or trackpad over the strip moves it (a vertical wheel
/// scrolls it sideways too), and a newly selected tab is brought into view. Kept per strip.
fn strip_offset(ui: &Ui, id: &str, rect: Rect, limit: f32, widths: &[f32], selected: Option<usize>) -> f32 {
    let key = egui::Id::unique(("tab_strip_scroll", id));
    let (mut offset, last): (f32, Option<usize>) = ui.data(|d| d.get_temp(key)).unwrap_or((0.0, None));
    let room = (limit - rect.left() - Theme::TAB_PAD).max(0.0);
    let total: f32 = widths.iter().map(|w| w + Theme::TAB_GAP).sum();
    let max = (total - room).max(0.0);
    let hovered = ui.rect_contains_pointer(rect.with_max_x(limit));
    if hovered {
        let d = ui.input(|i| i.smooth_scroll_delta);
        let delta = if d.x.abs() > d.y.abs() { d.x } else { d.y };
        offset -= delta;
    }
    if selected != last
        && let Some(i) = selected
    {
        let start: f32 = widths[..i].iter().map(|w| w + Theme::TAB_GAP).sum();
        let end = start + widths[i];
        if start < offset {
            offset = start;
        } else if end > offset + room {
            offset = end - room;
        }
    }
    let offset = offset.clamp(0.0, max);
    ui.ctx().data_mut(|d| d.insert_temp(key, (offset, selected)));
    offset
}

/// The small "▾" button at the end of a tab strip that lists every tab.
pub fn overflow_button(ui: &mut Ui, rest: Rect, top: bool, id: &str) -> Response {
    let size = vec2(17.5, 15.0);
    let cy = if top { rest.top() + 3.0 + Theme::TAB_HEIGHT / 2.0 } else { rest.top() + 1.0 + Theme::TAB_HEIGHT / 2.0 };
    let r = Rect::from_center_size(pos2(rest.left() + 4.0 + size.x / 2.0, cy), size);
    let resp = ui.interact(r, ui.scope_id().with(id), Sense::click());
    let fill = if resp.hovered() { Theme::CONTROL_HOVER } else { Theme::CONTROL };
    ui.painter().rect_filled(r, Theme::radius(), fill);
    ui.painter().rect_stroke(r, Theme::radius(), Stroke::new(1.0, Color32::from_rgb(0xb4, 0xb4, 0xb4)), StrokeKind::Inside);
    triangle_down(ui.painter(), r.center(), 4.5, Color32::BLACK);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "All tabs"));
    resp
}

/// A list under `button` with a tick box before every item (the strip's tab list). It stays
/// open while items are toggled; returns the item clicked this frame.
pub fn check_menu(button: &Response, items: &[(String, bool)]) -> Option<usize> {
    let mut clicked = None;
    egui::Popup::menu(button).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        let row_h = Theme::CHECK_MENU_ROW;
        let font = Theme::font(Theme::FONT_MENU);
        let text_w = items.iter().map(|(l, _)| ui.painter().layout_no_wrap(l.clone(), font.clone(), Theme::TEXT).size().x).fold(0.0_f32, f32::max);
        let w = text_w + 60.0;
        let max_h = (ui.ctx().content_rect().height() - button.rect.bottom() - 30.0).max(row_h * 4.0);
        egui::ScrollArea::vertical().max_height(max_h).show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            for (i, (label, on)) in items.iter().enumerate() {
                let (r, resp) = ui.allocate_exact_size(vec2(w, row_h), Sense::click());
                if resp.hovered() {
                    ui.painter().rect_filled(r, Theme::radius(), Theme::CONTROL_HOVER);
                }
                let b = Rect::from_center_size(pos2(r.left() + 18.0, r.center().y), vec2(16.0, 16.0));
                if *on {
                    ui.painter().rect_filled(b, Theme::radius(), Theme::ACCENT);
                    let tick = [b.left_top() + vec2(3.5, 8.5), b.left_top() + vec2(6.5, 12.0), b.left_top() + vec2(13.0, 4.0)];
                    ui.painter().line(tick.to_vec(), Stroke::new(1.6, Theme::WHITE));
                } else {
                    ui.painter().rect_filled(b, Theme::radius(), Theme::WHITE);
                    ui.painter().rect_stroke(b, Theme::radius(), Stroke::new(1.0, Theme::CONTROL_BORDER), StrokeKind::Inside);
                }
                ui.painter().text(pos2(r.left() + 34.0, r.center().y), Align2::LEFT_CENTER, label, font.clone(), Theme::TEXT);
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, *on, label));
                if resp.clicked() {
                    clicked = Some(i);
                }
            }
        });
    });
    clicked
}

/// `text` cut to fit `max_w` points at the body font, ending in "..." when it was cut.
pub fn elide(painter: &egui::Painter, text: String, max_w: f32) -> String {
    let font = Theme::font(Theme::FONT);
    let width = |s: &str| painter.layout_no_wrap(s.to_owned(), font.clone(), Theme::TEXT).size().x;
    if width(&text) <= max_w {
        return text;
    }
    let ends: Vec<usize> = text.char_indices().map(|(i, _)| i).skip(1).collect();
    // The longest prefix whose "..." form still fits.
    let (mut lo, mut hi) = (0usize, ends.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if width(&format!("{}...", &text[..ends[mid - 1]])) <= max_w {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    if lo == 0 { "...".to_owned() } else { format!("{}...", &text[..ends[lo - 1]]) }
}

/// What the person did in a [`DataTable`] this frame.
#[derive(Default)]
pub struct TableEvents {
    pub clicked_row: Option<usize>,
    pub double_clicked_row: Option<usize>,
    pub sort_column: Option<usize>,
}

/// Column widths and the sort of one table, kept between frames.
#[derive(Clone, Default)]
pub struct TableState {
    pub widths: Vec<f32>,
    pub sort: Option<(usize, bool)>,
}

impl TableState {
    pub fn ensure(&mut self, defaults: &[f32]) {
        if self.widths.len() != defaults.len() {
            self.widths = defaults.to_vec();
            self.sort = None;
        }
    }
}

/// A virtualised table: a sticky header, rows with cell borders, the accent on the selected row,
/// resizable columns and click-to-sort headers. Only the visible rows are drawn. With
/// `row_numbers` a narrow first column counts the rows; with `chooser` the header ends in a "+"
/// column. An empty table shows `empty` in large grey type.
pub struct DataTable<'a> {
    pub id: &'a str,
    pub headers: &'a [String],
    pub numeric: &'a [bool],
    pub rows: usize,
    pub selected: Option<usize>,
    pub row_numbers: bool,
    pub chooser: bool,
    pub empty: Option<&'a str>,
}

impl DataTable<'_> {
    pub fn show(self, ui: &mut Ui, state: &mut TableState, cell: impl Fn(usize, usize) -> String) -> TableEvents {
        let mut ev = TableEvents::default();
        let widths = state.widths.clone();
        let lead = if self.row_numbers { Theme::ROW_NUMBER_WIDTH } else { 0.0 };
        let total_w: f32 = lead + widths.iter().sum::<f32>();
        let rh = Theme::ROW_HEIGHT;
        let hh = Theme::HEADER_HEIGHT;
        let chooser_w = if self.chooser { 15.0 } else { 0.0 };
        let outer = ui.available_rect_before_wrap();
        ui.painter().rect_filled(outer, 0.0, Theme::WHITE);
        let line = Stroke::new(1.0, Theme::BORDER);
        // Classic bars: always shown, with a visible track and thumb, taking their own space.
        ui.spacing_mut().scroll = Theme::table_scroll();
        let v = ui.visuals_mut();
        v.extreme_bg_color = Theme::SCROLL_TRACK;
        for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active] {
            w.bg_fill = Theme::SCROLL_THUMB;
        }
        egui::ScrollArea::both()
            .id_salt(self.id)
            .auto_shrink([false, false])
            // An empty table shows no bars; a filled one always shows both, as in the original.
            .scroll_bar_visibility(if self.rows == 0 {
                egui::scroll_area::ScrollBarVisibility::AlwaysHidden
            } else {
                egui::scroll_area::ScrollBarVisibility::AlwaysVisible
            })
            .show_viewport(ui, |ui, viewport| {
                let content = vec2((total_w + chooser_w).max(viewport.width()), (hh + rh * self.rows as f32).max(viewport.height()));
                let (rect, resp) = ui.allocate_exact_size(content, Sense::click());
                let painter = ui.painter().clone();
                let origin = rect.min;
                let first = ((viewport.min.y - hh) / rh).floor().max(0.0) as usize;
                let last = (((viewport.max.y - hh) / rh).ceil().max(0.0) as usize + 1).min(self.rows);
                for row in first..last {
                    let y = origin.y + hh + row as f32 * rh;
                    let row_rect = Rect::from_min_size(pos2(origin.x, y), vec2(content.x, rh));
                    let selected = self.selected == Some(row);
                    let bg = if selected {
                        Theme::ACCENT
                    } else if row % 2 == 0 {
                        Theme::TABLE_ROW
                    } else {
                        Theme::TABLE_ROW_ALT
                    };
                    painter.rect_filled(row_rect, 0.0, bg);
                    let border = if selected { Color32::from_rgb(0x9b, 0xc6, 0x68) } else { Theme::CELL_BORDER };
                    painter.line_segment(
                        [pos2(row_rect.left(), row_rect.bottom() - 0.5), pos2(row_rect.right(), row_rect.bottom() - 0.5)],
                        Stroke::new(1.0, border),
                    );
                    let color = if selected { Theme::TEXT_ON_ACCENT } else { Theme::TEXT };
                    let mut x = origin.x;
                    if self.row_numbers {
                        let r = Rect::from_min_size(pos2(x, y), vec2(lead, rh));
                        painter.line_segment([pos2(r.right() - 0.5, y), pos2(r.right() - 0.5, y + rh)], Stroke::new(1.0, border));
                        painter.with_clip_rect(r).text(r.center(), Align2::CENTER_CENTER, (row + 1).to_string(), Theme::bold(Theme::FONT), color);
                        x += lead;
                    }
                    for (c, w) in widths.iter().enumerate() {
                        let cell_rect = Rect::from_min_size(pos2(x, y), vec2(*w, rh));
                        painter.line_segment([pos2(cell_rect.right() - 0.5, y), pos2(cell_rect.right() - 0.5, y + rh)], Stroke::new(1.0, border));
                        let text = cell(row, c);
                        if !text.is_empty() {
                            let p = painter.with_clip_rect(cell_rect.shrink2(vec2(3.0, 0.0)));
                            let text = elide(&p, text, w - 9.0);
                            if self.numeric.get(c).copied().unwrap_or(false) {
                                p.text(pos2(cell_rect.right() - 5.0, cell_rect.center().y), Align2::RIGHT_CENTER, text, Theme::font(Theme::FONT), color);
                            } else {
                                p.text(pos2(cell_rect.left() + 4.0, cell_rect.center().y), Align2::LEFT_CENTER, text, Theme::font(Theme::FONT), color);
                            }
                        }
                        x += w;
                    }
                }
                if self.rows == 0
                    && let Some(msg) = self.empty
                {
                    let body = Rect::from_min_max(
                        pos2(viewport.min.x + origin.x, origin.y + viewport.min.y + hh),
                        pos2(origin.x + viewport.max.x, origin.y + viewport.max.y),
                    );
                    painter.text(body.center(), Align2::CENTER_CENTER, msg, Theme::font(Theme::FONT_EMPTY), Theme::PLACEHOLDER_TEXT);
                }
                // Sticky header.
                let hy = origin.y + viewport.min.y;
                let header_rect = Rect::from_min_size(pos2(origin.x, hy), vec2(content.x, hh));
                painter.rect_filled(header_rect, 0.0, Theme::HEADER);
                painter.line_segment([pos2(header_rect.left(), header_rect.bottom() - 0.5), pos2(header_rect.right(), header_rect.bottom() - 0.5)], line);
                let mut x = origin.x;
                if self.row_numbers {
                    painter.line_segment([pos2(x + lead - 0.5, hy), pos2(x + lead - 0.5, hy + hh)], line);
                    x += lead;
                }
                for (c, w) in widths.iter().enumerate() {
                    let hr = Rect::from_min_size(pos2(x, hy), vec2(*w, hh));
                    painter.line_segment([pos2(hr.right() - 0.5, hy), pos2(hr.right() - 0.5, hy + hh)], line);
                    let p = painter.with_clip_rect(hr.shrink2(vec2(2.0, 0.0)));
                    let label = self.headers.get(c).map(String::as_str).unwrap_or("");
                    p.text(pos2(hr.left() + 5.0, hr.center().y), Align2::LEFT_CENTER, label, Theme::font(Theme::FONT), Theme::TEXT);
                    if let Some((sc, asc)) = state.sort
                        && sc == c
                    {
                        let tip = pos2(hr.right() - 9.0, hr.center().y);
                        if asc {
                            triangle_up(&p, tip, 3.5, Theme::TEXT_MUTED);
                        } else {
                            triangle_down(&p, tip, 3.5, Theme::TEXT_MUTED);
                        }
                    }
                    // Resize handle.
                    let handle = Rect::from_center_size(pos2(hr.right(), hr.center().y), vec2(6.0, hh));
                    let h = ui.interact(handle, ui.scope_id().with(self.id).with("resize").with(c), Sense::drag());
                    if h.hovered() || h.dragged() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeColumn);
                    }
                    if h.dragged()
                        && let Some(width) = state.widths.get_mut(c)
                    {
                        *width = (*width + h.drag_delta().x).max(30.0);
                    }
                    x += w;
                }
                if self.chooser {
                    // The column chooser sits at the right edge of the visible header.
                    let cx = origin.x + viewport.max.x - chooser_w;
                    let cr = Rect::from_min_size(pos2(cx, hy), vec2(chooser_w, hh));
                    painter.rect_filled(cr, 0.0, Theme::HEADER);
                    painter.line_segment([pos2(cr.left() - 2.5, hy), pos2(cr.left() - 2.5, hy + hh)], line);
                    painter.line_segment([pos2(cr.left() - 0.5, hy), pos2(cr.left() - 0.5, hy + hh)], line);
                    let c = cr.center() - vec2(0.0, 1.5);
                    let plus = Color32::from_rgb(0x55, 0x55, 0x55);
                    painter.rect_filled(Rect::from_center_size(c, vec2(7.0, 2.0)), 0.0, plus);
                    painter.rect_filled(Rect::from_center_size(c, vec2(2.0, 7.0)), 0.0, plus);
                    painter.line_segment([pos2(header_rect.left(), header_rect.bottom() - 0.5), pos2(header_rect.right(), header_rect.bottom() - 0.5)], line);
                }
                if let Some(pos) = resp.interact_pointer_pos() {
                    let local = pos - origin;
                    let on_header = pos.y < hy + hh;
                    if resp.clicked() || resp.double_clicked() {
                        if on_header {
                            if local.x >= lead {
                                ev.sort_column = column_at(&widths, local.x - lead);
                            }
                        } else {
                            let row = ((local.y - hh) / rh).floor();
                            if row >= 0.0 && (row as usize) < self.rows {
                                ev.clicked_row = Some(row as usize);
                                if resp.double_clicked() {
                                    ev.double_clicked_row = Some(row as usize);
                                }
                            }
                        }
                    }
                }
            });
        if let Some(c) = ev.sort_column {
            state.sort = match state.sort {
                Some((sc, asc)) if sc == c => Some((c, !asc)),
                _ => Some((c, true)),
            };
        }
        ev
    }
}

fn column_at(widths: &[f32], x: f32) -> Option<usize> {
    let mut acc = 0.0;
    for (i, w) in widths.iter().enumerate() {
        acc += w;
        if x < acc {
            return Some(i);
        }
    }
    None
}

// ---- Drawn glyphs (our own simple shapes) ----

pub fn triangle_down(p: &egui::Painter, c: Pos2, half: f32, color: Color32) {
    let h = half * 0.6;
    p.add(egui::Shape::convex_polygon(vec![pos2(c.x - half, c.y - h), pos2(c.x + half, c.y - h), pos2(c.x, c.y + h)], color, Stroke::NONE));
}

pub fn triangle_up(p: &egui::Painter, c: Pos2, half: f32, color: Color32) {
    let h = half * 0.6;
    p.add(egui::Shape::convex_polygon(vec![pos2(c.x - half, c.y + h), pos2(c.x + half, c.y + h), pos2(c.x, c.y - h)], color, Stroke::NONE));
}

pub fn triangle_right(p: &egui::Painter, c: Pos2, half: f32, color: Color32) {
    let w = half * 0.6;
    p.add(egui::Shape::convex_polygon(vec![pos2(c.x - w, c.y - half), pos2(c.x + w, c.y), pos2(c.x - w, c.y + half)], color, Stroke::NONE));
}

/// Which small picture to draw in a control.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Glyph {
    Globe,
    /// A cloud with an up arrow cut out (Upload).
    Cloud,
    Scope,
    Play,
    Pause,
    Eraser,
    Funnel,
    List,
    Hierarchy,
    Upload,
    Ring,
    Sliders,
    Cross,
}

pub fn glyph(p: &egui::Painter, g: Glyph, c: Pos2, color: Color32) {
    let s = Stroke::new(1.3, color);
    match g {
        Glyph::Globe => {
            p.circle_stroke(c, 7.0, s);
            p.line_segment([c - vec2(7.0, 0.0), c + vec2(7.0, 0.0)], Stroke::new(1.0, color));
            p.add(egui::Shape::ellipse_stroke(c, vec2(3.0, 7.0), Stroke::new(1.0, color)));
        }
        Glyph::Scope => {
            let sq = |at: Pos2| Rect::from_center_size(at, vec2(5.0, 5.0));
            let a = c + vec2(-5.0, -4.0);
            let b = c + vec2(6.0, -4.0);
            let d = c + vec2(1.0, 4.5);
            p.line_segment([a, b], s);
            p.line_segment([a, d], s);
            for at in [a, b, d] {
                p.rect_filled(sq(at), 1.0, color);
            }
        }
        Glyph::Play => {
            p.add(egui::Shape::convex_polygon(vec![c + vec2(-5.0, -8.0), c + vec2(8.0, 0.0), c + vec2(-5.0, 8.0)], color, Stroke::NONE));
        }
        Glyph::Pause => {
            p.rect_filled(Rect::from_center_size(c - vec2(3.5, 0.0), vec2(3.5, 14.0)), 0.0, color);
            p.rect_filled(Rect::from_center_size(c + vec2(3.5, 0.0), vec2(3.5, 14.0)), 0.0, color);
        }
        Glyph::Eraser => {
            let pts = vec![c + vec2(-7.0, 2.0), c + vec2(0.0, -6.0), c + vec2(7.0, 0.0), c + vec2(1.0, 6.0), c + vec2(-3.0, 6.0)];
            p.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
            p.line_segment([c + vec2(-1.0, 6.5), c + vec2(8.0, 6.5)], Stroke::new(1.0, color));
        }
        Glyph::Funnel => {
            p.add(egui::Shape::convex_polygon(vec![c + vec2(-6.0, -5.0), c + vec2(6.0, -5.0), c + vec2(1.2, 0.5), c + vec2(-1.2, 0.5)], color, Stroke::NONE));
            p.rect_filled(Rect::from_min_max(c + vec2(-1.2, 0.0), c + vec2(1.2, 6.0)), 0.0, color);
        }
        Glyph::List => {
            for k in 0..4 {
                let y = c.y - 4.5 + k as f32 * 3.0;
                p.rect_filled(Rect::from_min_size(pos2(c.x - 6.5, y - 0.8), vec2(1.8, 1.8)), 0.0, color);
                p.rect_filled(Rect::from_min_size(pos2(c.x - 3.5, y - 0.8), vec2(10.0, 1.8)), 0.0, color);
            }
        }
        Glyph::Hierarchy => {
            p.rect_filled(Rect::from_center_size(c + vec2(0.0, -5.0), vec2(3.5, 3.5)), 0.5, color);
            p.line_segment([c + vec2(0.0, -4.0), c + vec2(0.0, 0.5)], s);
            p.line_segment([c + vec2(-5.0, 0.5), c + vec2(5.0, 0.5)], s);
            for dx in [-5.0, 0.0, 5.0] {
                p.line_segment([c + vec2(dx, 0.5), c + vec2(dx, 3.0)], s);
                p.rect_filled(Rect::from_center_size(c + vec2(dx, 4.5), vec2(3.5, 3.5)), 0.5, color);
            }
        }
        Glyph::Cloud => {
            for (dx, dy, r) in [(-4.0, 1.5, 4.0), (1.0, -1.5, 5.0), (5.0, 1.5, 3.5)] {
                p.circle_filled(c + vec2(dx, dy), r, color);
            }
            p.rect_filled(Rect::from_min_max(c + vec2(-4.0, 1.0), c + vec2(5.0, 5.0)), 0.0, color);
            let cut = Theme::TOOLBAR_CONTROL;
            p.add(egui::Shape::convex_polygon(vec![c + vec2(0.5, -2.5), c + vec2(3.5, 0.5), c + vec2(-2.5, 0.5)], cut, Stroke::NONE));
            p.rect_filled(Rect::from_min_max(c + vec2(-0.5, 0.0), c + vec2(1.5, 4.0)), 0.0, cut);
        }
        Glyph::Upload => {
            p.add(egui::Shape::convex_polygon(vec![c + vec2(0.0, -7.0), c + vec2(4.5, -2.5), c + vec2(-4.5, -2.5)], color, Stroke::NONE));
            p.rect_filled(Rect::from_min_max(c + vec2(-1.5, -3.0), c + vec2(1.5, 2.0)), 0.0, color);
            p.rect_filled(Rect::from_min_max(c + vec2(-7.0, 3.0), c + vec2(7.0, 6.5)), 1.0, color);
        }
        Glyph::Ring => {
            p.circle_stroke(c, 5.0, Stroke::new(1.5, color));
        }
        Glyph::Sliders => {
            for (k, knob) in [(0, 2.0), (1, -2.0), (2, 1.0)] {
                let y = c.y - 4.0 + k as f32 * 4.0;
                p.line_segment([pos2(c.x - 7.0, y), pos2(c.x + 7.0, y)], Stroke::new(1.0, color));
                p.rect_filled(Rect::from_center_size(pos2(c.x + knob, y), vec2(3.0, 3.0)), 0.0, color);
            }
        }
        Glyph::Cross => {
            let st = Stroke::new(2.2, color);
            p.line_segment([c + vec2(-4.0, -4.0), c + vec2(4.0, 4.0)], st);
            p.line_segment([c + vec2(4.0, -4.0), c + vec2(-4.0, 4.0)], st);
        }
    }
}

/// The colours of a [`bar_button`].
#[derive(Clone, Copy)]
pub struct BarColors {
    pub fill: Color32,
    pub hover: Color32,
    pub text: Color32,
}

/// A button in the dark top bar: an optional glyph before the label, centred.
pub fn bar_button(ui: &mut Ui, label: &str, width: f32, colors: BarColors, g: Option<Glyph>, enabled: bool) -> Response {
    let BarColors { fill, hover, text } = colors;
    let size = vec2(width, Theme::TOOLBAR_CONTROL_HEIGHT);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    let fill = if enabled && resp.hovered() { hover } else { fill };
    ui.painter().rect_filled(rect, Theme::radius(), fill);
    let font = Theme::font(Theme::FONT_TOOLBAR);
    let galley = ui.painter().layout_no_wrap(label.to_string(), font.clone(), text);
    let gw = if g.is_some() { 20.0 } else { 0.0 };
    let left = rect.center().x - (galley.size().x + gw) / 2.0;
    if let Some(g) = g {
        glyph(ui.painter(), g, pos2(left + 8.0, rect.center().y), text);
    }
    ui.painter().text(pos2(left + gw, rect.center().y), Align2::LEFT_CENTER, label, font, text);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    resp
}

/// A light, rounded button (Export and the like), with a glyph; greyed when disabled.
pub fn light_button(ui: &mut Ui, label: &str, width: f32, g: Glyph, enabled: bool) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(vec2(width, Theme::CONTROL_HEIGHT), sense);
    let fill = if !enabled {
        Theme::CONTROL_DISABLED
    } else if resp.hovered() {
        Theme::CONTROL_HOVER
    } else {
        Theme::CONTROL
    };
    let text = if enabled { Theme::TEXT } else { Theme::TEXT_DISABLED };
    let border = if enabled { Theme::CONTROL_BORDER } else { Color32::from_rgb(0xd4, 0xd4, 0xd4) };
    ui.painter().rect_filled(rect, Theme::radius(), fill);
    ui.painter().rect_stroke(rect, Theme::radius(), Stroke::new(1.0, border), StrokeKind::Inside);
    glyph(
        ui.painter(),
        g,
        pos2(rect.left() + 15.0, rect.center().y),
        if enabled { Color32::from_rgb(0x55, 0x55, 0x55) } else { Color32::from_rgb(0xc5, 0xc5, 0xc5) },
    );
    ui.painter().text(pos2(rect.left() + 26.0, rect.center().y), Align2::LEFT_CENTER, label, Theme::font(Theme::FONT), text);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    resp
}

/// A white search field with a ring glyph, a grey prompt and (with `options`) a settings glyph.
pub fn search_field(ui: &mut Ui, text: &mut String, width: f32, id: &str, hint: &str, ring: bool, options: bool) -> Response {
    let (rect, _) = ui.allocate_exact_size(vec2(width, Theme::CONTROL_HEIGHT), Sense::hover());
    let wid = ui.scope_id().with(id);
    let focused = ui.memory(|m| m.has_focus(wid));
    ui.painter().rect_filled(rect, CornerRadius::same(4), Theme::WHITE);
    let border = if focused { Theme::ACCENT } else { Theme::BORDER };
    ui.painter().rect_stroke(rect, CornerRadius::same(4), Stroke::new(1.0, border), StrokeKind::Inside);
    let mut left = rect.left() + 6.0;
    if ring {
        glyph(ui.painter(), Glyph::Ring, pos2(rect.left() + 10.0, rect.center().y), Theme::TEXT_PROMPT);
        left = rect.left() + 20.5;
    }
    let right = if options { rect.right() - 26.0 } else { rect.right() - 4.0 };
    if options {
        glyph(ui.painter(), Glyph::Sliders, pos2(rect.right() - 15.0, rect.center().y), Theme::TEXT_PROMPT);
    }
    let edit = egui::TextEdit::singleline(text)
        .id(wid)
        .hint_text(egui::RichText::new(hint).color(Theme::TEXT_PROMPT))
        .font(Theme::font(Theme::FONT))
        .frame(egui::Frame::NONE)
        .margin(egui::Margin::ZERO)
        .align(Align2::LEFT_CENTER);
    ui.put(Rect::from_min_max(pos2(left, rect.top() + 1.0), pos2(right, rect.bottom() - 1.0)), edit)
}

/// A vertical separator between control groups.
pub fn separator(ui: &mut Ui, height: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(9.0, height), Sense::hover());
    ui.painter().line_segment([pos2(r.center().x, r.top()), pos2(r.center().x, r.bottom())], Stroke::new(1.0, Theme::BORDER));
}

/// A thin horizontal progress bar with a label on it.
pub fn progress_bar(ui: &mut Ui, size: Vec2, fraction: f32, label: &str, track: Color32, bar: Color32, text: Color32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(rect, Theme::radius(), track);
    if fraction > 0.0 {
        let inner = rect.shrink(2.0);
        let w = inner.width() * fraction.clamp(0.0, 1.0);
        ui.painter().rect_filled(Rect::from_min_size(inner.min, vec2(w, inner.height())), Theme::radius(), bar);
    }
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, label, Theme::font(11.0), text);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ProgressIndicator, true, label));
    resp
}

/// A centred grey message on white, for empty or unsupported views.
pub fn placeholder(ui: &mut Ui, text: &str) {
    let rect = ui.available_rect_before_wrap();
    ui.painter().rect_filled(rect, 0.0, Theme::WHITE);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, Theme::font(Theme::FONT_EMPTY), Theme::PLACEHOLDER_TEXT);
    ui.allocate_rect(rect, Sense::hover());
}
