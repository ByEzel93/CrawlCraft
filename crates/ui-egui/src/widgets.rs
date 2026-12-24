//! Drawn widgets shared by the panels: the data table, tab strips and small painted controls.

use std::cmp::{Ordering, Reverse};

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

/// A row of tabs: plain labels, a soft rounded highlight under the pointer, and the selected tab
/// in bold with an accent line on the side of the content. `top` puts the content below (the strip then has a 2 pt
/// gap and a line above the tabs and a line under them). `reserve_right` keeps room at the end for
/// the overflow button. Tabs that don't fit scroll sideways with the mouse wheel or trackpad, and
/// the selected tab is scrolled into view when it changes. Returns the clicked tab and the rect
/// left over to the right.
pub fn tab_strip(ui: &mut Ui, id: &str, tabs: &[TabSpec<'_>], top: bool, reserve_right: f32) -> (Option<usize>, Rect) {
    strip(ui, id, tabs, top, reserve_right, true)
}

/// The tabs inside a dialog's page: the same strip without a band of its own, level with the page's text.
pub fn page_tabs(ui: &mut Ui, id: &str, tabs: &[TabSpec<'_>], reserve_right: f32) -> (Option<usize>, Rect) {
    strip(ui, id, tabs, true, reserve_right, false)
}

fn strip(ui: &mut Ui, id: &str, tabs: &[TabSpec<'_>], top: bool, reserve_right: f32, band: bool) -> (Option<usize>, Rect) {
    let width = ui.available_width();
    // top: line(1) gap(2) tabs line(1); bottom: line(1) tabs gap(2) line(1)
    let height = Theme::TAB_HEIGHT + 4.0;
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let painter = ui.painter_at(rect);
    let line = Stroke::new(1.0, Theme::c().border);
    let (tab_top, content_line_y, outer_line_y) =
        if top { (rect.top() + 3.0, rect.bottom() - 0.5, rect.top() + 0.5) } else { (rect.top() + 1.0, rect.top() + 0.5, rect.bottom() - 0.5) };
    let limit = rect.right() - reserve_right;
    if band {
        painter.rect_filled(rect, 0.0, Theme::c().base);
        painter.line_segment([pos2(rect.left(), outer_line_y), pos2(rect.right(), outer_line_y)], line);
    }
    // Without a band, what stands at the end of the row is over the same line.
    let line_end = if band { limit.max(rect.left()) } else { rect.right() };
    painter.line_segment([pos2(rect.left(), content_line_y), pos2(line_end, content_line_y)], line);
    let widths: Vec<f32> = tabs
        .iter()
        .map(|t| (ui.painter().layout_no_wrap(t.label.to_string(), Theme::bold(Theme::FONT_TAB), Theme::c().text_tab).size().x + 2.0 * Theme::TAB_PAD).round())
        .collect();
    let offset = strip_offset(ui, id, rect, limit, &widths, tabs.iter().position(|t| t.selected));
    let mut x = rect.left() + if band { Theme::TAB_PAD } else { 0.0 } - offset;
    let mut clicked = None;
    let radius = Theme::radius();
    for (i, (t, &w)) in tabs.iter().zip(&widths).enumerate() {
        let tab_rect = Rect::from_min_size(pos2(x, tab_top), vec2(w, Theme::TAB_HEIGHT));
        x += w + Theme::TAB_GAP;
        // A tab that doesn't fit is cut at the strip's edges, as the original does.
        let visible = tab_rect.intersect(Rect::from_min_max(rect.min, pos2(limit, rect.max.y)));
        if visible.width() <= 0.0 {
            continue;
        }
        let resp = ui.interact(visible, ui.scope_id().with(id).with(i), Sense::click());
        let clip = painter.with_clip_rect(visible);
        if resp.hovered() && !t.selected {
            clip.rect_filled(tab_rect.shrink2(vec2(0.0, 2.0)), radius, Theme::c().tab_hover);
        }
        if t.selected {
            let y = if top { tab_rect.bottom() - Theme::TAB_LINE / 2.0 } else { tab_rect.top() + Theme::TAB_LINE / 2.0 };
            clip.line_segment([pos2(tab_rect.left() + 2.0, y), pos2(tab_rect.right() - 2.0, y)], Stroke::new(Theme::TAB_LINE, Theme::accent()));
        }
        // The window's own strips are bold throughout; in a page only the chosen tab is. Every label is measured
        // in bold, so choosing a tab doesn't shift the others.
        let (font, color) = match (t.selected, band) {
            (true, _) => (Theme::bold(Theme::FONT_TAB), Theme::c().text),
            (false, true) => (Theme::bold(Theme::FONT_TAB), Theme::c().text_tab),
            (false, false) => (Theme::font(Theme::FONT_TAB), Theme::c().text_muted),
        };
        clip.text(pos2(tab_rect.center().x, tab_rect.center().y), Align2::CENTER_CENTER, t.label, font, color);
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
        let start: f32 = widths.iter().take(i).map(|w| w + Theme::TAB_GAP).sum();
        let end = start + widths.get(i).copied().unwrap_or(0.0);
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
    let size = vec2(22.0, 20.0);
    let cy = if top { rest.top() + 3.0 + Theme::TAB_HEIGHT / 2.0 } else { rest.top() + 1.0 + Theme::TAB_HEIGHT / 2.0 };
    let r = Rect::from_center_size(pos2(rest.left() + 4.0 + size.x / 2.0, cy), size);
    let resp = ui.interact(r, ui.scope_id().with(id), Sense::click());
    let fill = if resp.hovered() { Theme::c().control_hover } else { Theme::c().control };
    ui.painter().rect_filled(r, Theme::radius(), fill);
    ui.painter().rect_stroke(r, Theme::radius(), Stroke::new(1.0, Theme::c().border_strong), StrokeKind::Inside);
    triangle_down(ui.painter(), r.center(), 4.5, Theme::c().text);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, crate::i18n::tr("All tabs")));
    resp
}

/// A list that drops down under `button`, at least as wide as it. Fill it with
/// [`dropdown_item`]s; returns what `add` returns while the list is open.
pub fn dropdown<R>(button: &Response, add: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    egui::Popup::menu(button)
        .width(button.rect.width())
        .show(|ui| {
            ui.set_min_width(button.rect.width() - 12.0);
            ui.spacing_mut().item_spacing = vec2(0.0, 1.0);
            add(ui)
        })
        .map(|r| r.inner)
}

/// One line of a drop-down list, as wide as the list: the chosen line is tinted and ticked,
/// the line under the pointer is shaded, and `right` (a count) sits at the right edge, muted.
pub fn dropdown_item(ui: &mut Ui, selected: bool, label: &str, right: Option<&str>) -> Response {
    let font = Theme::font(Theme::FONT_MENU);
    let p = ui.painter();
    let label_w = p.layout_no_wrap(label.to_string(), font.clone(), Theme::c().text).size().x;
    let right_w = right.map_or(0.0, |r| p.layout_no_wrap(r.to_string(), font.clone(), Theme::c().text_muted).size().x + 24.0);
    let w = ui.available_width().max(label_w + right_w + Theme::DROPDOWN_TEXT_X + 12.0);
    let (r, resp) = ui.allocate_exact_size(vec2(w, Theme::CHECK_MENU_ROW), Sense::click());
    let p = ui.painter();
    let base = ui.visuals().window_fill;
    if selected {
        p.rect_filled(r, Theme::radius(), Theme::selection_on(base));
    } else if resp.hovered() {
        p.rect_filled(r, Theme::radius(), Theme::row_hover(base));
    }
    if selected {
        // A tick: the chosen line doesn't rely on its tint alone.
        let c = pos2(r.left() + 13.0, r.center().y);
        let stroke = Stroke::new(1.8, Theme::c().text);
        p.line_segment([c + vec2(-4.5, 0.0), c + vec2(-1.5, 3.5)], stroke);
        p.line_segment([c + vec2(-1.5, 3.5), c + vec2(4.5, -3.5)], stroke);
    }
    let text_font = if selected { Theme::bold(Theme::FONT_MENU) } else { font.clone() };
    p.text(pos2(r.left() + Theme::DROPDOWN_TEXT_X, r.center().y), Align2::LEFT_CENTER, label, text_font, Theme::c().text);
    if let Some(right) = right {
        p.text(pos2(r.right() - 10.0, r.center().y), Align2::RIGHT_CENTER, right, font, Theme::c().text_muted);
    }
    let name = match right {
        Some(n) => format!("{label} {n}"),
        None => label.to_string(),
    };
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListBoxOption, true, selected, &name));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A list under `button` with a tick box before every item (the strip's tab list). It stays
/// open while items are toggled; returns the item clicked this frame.
pub fn check_menu(button: &Response, items: &[(String, bool)]) -> Option<usize> {
    match check_menu_with(button, &[], items) {
        Some(MenuPick::Item(i)) => Some(i),
        _ => None,
    }
}

/// What was clicked in a [`check_menu_with`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuPick {
    Action(usize),
    Item(usize),
}

/// [`check_menu`] with plain entries and a line above the ticks. A plain entry closes the list.
pub fn check_menu_with(button: &Response, actions: &[String], items: &[(String, bool)]) -> Option<MenuPick> {
    let mut clicked = None;
    egui::Popup::menu(button).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        let row_h = Theme::CHECK_MENU_ROW;
        let font = Theme::font(Theme::FONT_MENU);
        let labels = items.iter().map(|(l, _)| l).chain(actions);
        let text_w = labels.map(|l| ui.painter().layout_no_wrap(l.clone(), font.clone(), Theme::c().text).size().x).fold(0.0_f32, f32::max);
        let w = text_w + 60.0;
        let max_h = (ui.ctx().content_rect().height() - button.rect.bottom() - 30.0).max(row_h * 4.0);
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        for (i, label) in actions.iter().enumerate() {
            let (r, resp) = ui.allocate_exact_size(vec2(w, row_h), Sense::click());
            if resp.hovered() || resp.has_focus() {
                ui.painter().rect_filled(r, Theme::radius(), Theme::c().control_hover);
            }
            ui.painter().text(pos2(r.left() + 34.0, r.center().y), Align2::LEFT_CENTER, label, font.clone(), Theme::c().text);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
            if resp.clicked() {
                clicked = Some(MenuPick::Action(i));
                ui.close();
            }
        }
        if !actions.is_empty() {
            let (r, _) = ui.allocate_exact_size(vec2(w, 9.0), Sense::hover());
            ui.painter().line_segment([r.left_center(), r.right_center()], Stroke::new(1.0, Theme::c().border));
        }
        let max_h = (max_h - row_h * actions.len() as f32).max(row_h * 4.0);
        egui::ScrollArea::vertical().max_height(max_h).min_scrolled_height(max_h).show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            for (i, (label, on)) in items.iter().enumerate() {
                let (r, resp) = ui.allocate_exact_size(vec2(w, row_h), Sense::click());
                if resp.hovered() {
                    ui.painter().rect_filled(r, Theme::radius(), Theme::c().control_hover);
                }
                check_box(ui.painter(), pos2(r.left() + 18.0, r.center().y), *on, Theme::accent());
                ui.painter().text(pos2(r.left() + 34.0, r.center().y), Align2::LEFT_CENTER, label, font.clone(), Theme::c().text);
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, *on, label));
                if resp.clicked() {
                    clicked = Some(MenuPick::Item(i));
                }
            }
        });
    });
    clicked
}

/// The most characters a cell can show; the rest isn't worth measuring.
const LONGEST_LINE: usize = 2000;

/// `text` on one line, for a cell: an answer or a list may hold several, or thousands of numbers.
fn one_line(text: &str) -> String {
    text.chars().take(LONGEST_LINE).map(|c| if matches!(c, '\n' | '\r' | '\t') { ' ' } else { c }).collect()
}

/// `text` cut to fit `max_w` points at the body font, ending in "..." when it was cut.
pub fn elide(painter: &egui::Painter, text: String, max_w: f32) -> String {
    elide_in(painter, text, max_w, &Theme::font(Theme::FONT))
}

/// How wide `text` is drawn on one line.
pub fn text_width(painter: &egui::Painter, text: &str, font: &egui::FontId) -> f32 {
    painter.layout_no_wrap(text.to_owned(), font.clone(), Theme::c().text).size().x
}

/// [`elide`] at another font. A cut falls between grapheme clusters, so a flag or a combined
/// character stays whole.
pub fn elide_in(painter: &egui::Painter, text: String, max_w: f32, font: &egui::FontId) -> String {
    elide_with(text, max_w, |s| text_width(painter, s, font))
}

/// [`elide_in`] with the width of a string given by `width`.
fn elide_with(text: String, max_w: f32, width: impl Fn(&str) -> f32) -> String {
    if width(&text) <= max_w {
        return text;
    }
    let ends = grapheme_ends(&text);
    // The longest prefix whose "..." form still fits.
    let (mut lo, mut hi) = (0usize, ends.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let fits = ends.get(mid - 1).is_some_and(|&end| width(&format!("{}...", text.get(..end).unwrap_or_default())) <= max_w);
        if fits {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    if lo == 0 { "...".to_owned() } else { format!("{}...", ends.get(lo - 1).and_then(|&end| text.get(..end)).unwrap_or_default()) }
}

/// Byte offsets just after each grapheme cluster in `text`.
fn grapheme_ends(text: &str) -> Vec<usize> {
    use unicode_segmentation::UnicodeSegmentation;
    text.grapheme_indices(true).map(|(i, g)| i + g.len()).collect()
}

/// A dialog window that opens in the middle of the app window.
/// Asks a question over the window. Returns `Some(true)` for OK, `Some(false)` for Cancel.
pub fn confirm(ctx: &egui::Context, title: Option<&str>, text: &str) -> Option<bool> {
    let mut answer = None;
    egui::Modal::new(egui::Id::unique(("confirm", text))).show(ctx, |ui| {
        ui.set_max_width(380.0);
        if let Some(title) = title {
            ui.label(egui::RichText::new(title).strong());
        }
        ui.label(text);
        ui.add_space(10.0);
        answer = ok_cancel(ui, true);
    });
    answer
}

/// Asks a question that is answered with Yes or No; `None` until it is.
pub fn yes_or_no(ctx: &egui::Context, title: &str, text: &str) -> Option<bool> {
    let mut answer = None;
    egui::Modal::new(egui::Id::unique(("yes or no", text))).show(ctx, |ui| {
        ui.set_max_width(420.0);
        ui.label(egui::RichText::new(title).strong());
        ui.label(text);
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if primary_button(ui, &crate::i18n::tr("Yes"), true).clicked() {
                    answer = Some(true);
                }
                if ui.add(egui::Button::new(crate::i18n::tr("No")).min_size(vec2(Theme::DIALOG_BUTTON, 0.0))).clicked() {
                    answer = Some(false);
                }
            });
        });
    });
    answer
}

/// A dialog's OK and Cancel buttons, right-aligned with OK last; OK is off unless `ok_enabled`.
/// Returns `Some(true)` for OK, `Some(false)` for Cancel.
pub fn ok_cancel(ui: &mut egui::Ui, ok_enabled: bool) -> Option<bool> {
    let mut out = None;
    // In a row, so the right-to-left layout takes one line and not the dialog's whole height.
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let size = vec2(Theme::DIALOG_BUTTON, 0.0);
            if primary_button(ui, &crate::i18n::tr("OK"), ok_enabled).clicked() {
                out = Some(true);
            }
            if ui.add(egui::Button::new(crate::i18n::tr("Cancel")).min_size(size)).clicked() {
                out = Some(false);
            }
        })
    });
    out
}

/// Has a screen reader say this text when it changes, without the focus: when there is a pause,
/// or at once when it is `urgent`.
pub fn announce(text: &Response, urgent: bool) {
    let live = if urgent { egui::accesskit::Live::Assertive } else { egui::accesskit::Live::Polite };
    text.ctx.accesskit_node_builder(text.id, |n| n.set_live(live));
}

/// A dialog's main button: white text on the accent.
pub fn primary_button(ui: &mut egui::Ui, text: &str, enabled: bool) -> Response {
    ui.scope(|ui| {
        let w = &mut ui.style_mut().visuals.widgets;
        for (state, darker) in [(&mut w.inactive, 0.0), (&mut w.hovered, 0.08), (&mut w.active, 0.16)] {
            state.weak_bg_fill = Theme::accent().lerp_to_gamma(Color32::BLACK, darker);
            state.bg_stroke = Stroke::new(1.0, state.weak_bg_fill);
        }
        let text = egui::RichText::new(text).font(Theme::bold(Theme::FONT)).color(Theme::c().text_on_accent);
        ui.add_enabled(enabled, egui::Button::new(text).min_size(vec2(Theme::DIALOG_BUTTON, 0.0)))
    })
    .inner
}

/// A switch for a setting that is on or off; clicking it, or Space when focused, flips it.
pub fn toggle(ui: &mut egui::Ui, on: &mut bool, label: &str) -> Response {
    let [w, h] = Theme::TOGGLE;
    let (rect, mut resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui.ctx().animate_bool_responsive(resp.id, *on);
    let enabled = ui.is_enabled();
    let off = if enabled { Theme::c().control_border } else { Theme::c().card_border };
    let track = if enabled { Theme::accent() } else { Theme::accent_alpha() };
    let fill = off.lerp_to_gamma(track, t);
    let p = ui.painter();
    p.rect_filled(rect, h / 2.0, fill);
    let r = h / 2.0 - 2.0;
    let x = egui::lerp((rect.left() + r + 2.0)..=(rect.right() - r - 2.0), t);
    p.circle_filled(pos2(x, rect.center().y + 0.5), r + 0.5, Color32::from_black_alpha(30));
    p.circle_filled(pos2(x, rect.center().y), r, Color32::WHITE);
    if resp.has_focus() {
        p.rect_stroke(rect.expand(2.0), h / 2.0 + 2.0, Stroke::new(1.5, Theme::accent()), StrokeKind::Outside);
    }
    let checked = *on;
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, enabled, checked, label));
    resp
}

/// The most browser tabs one action opens, so a big selection doesn't flood the browser.
pub const MAX_TABS: usize = 50;

/// Whether `url` is a web address. The system would open any other kind with whatever program claims it.
fn is_web(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|u| matches!(u.scheme(), "http" | "https"))
}

/// Opens each web address in a browser tab, at most [`MAX_TABS`].
pub fn open_in_browser<S: AsRef<str>>(ctx: &egui::Context, urls: &[S]) {
    for u in urls.iter().filter(|u| is_web(u.as_ref())).take(MAX_TABS) {
        ctx.open_url(egui::OpenUrl::new_tab(u.as_ref()));
    }
}

/// Opens a page this app has just written, which [`open_in_browser`] would refuse as it is no web address.
pub fn open_own_page(ctx: &egui::Context, page: &std::path::Path) -> Result<(), String> {
    let address = url::Url::from_file_path(page).map_err(|()| page.display().to_string())?;
    ctx.open_url(egui::OpenUrl::new_tab(address));
    Ok(())
}

/// The width of the edge between two parts that is dragged.
const EDGE: f32 = 7.0;

/// Two parts of `area`, `beside` each other or one under the other, with an edge between them that
/// can be dragged. `share` is the first one's part of the room.
pub fn split(ui: &Ui, id: &str, area: Rect, share: &mut f32, beside: bool) -> (Rect, Rect) {
    let (room, cursor) = if beside { (area.width(), egui::CursorIcon::ResizeHorizontal) } else { (area.height(), egui::CursorIcon::ResizeVertical) };
    let parts = |at: f32| {
        if beside {
            let x = area.left() + room * at;
            (area.with_max_x(x - EDGE), Rect::from_x_y_ranges(x - EDGE..=x, area.y_range()), area.with_min_x(x))
        } else {
            let y = area.top() + room * at;
            (area.with_max_y(y - EDGE), Rect::from_x_y_ranges(area.x_range(), y - EDGE..=y), area.with_min_y(y))
        }
    };
    let drag = ui.interact(parts(*share).1, ui.scope_id().with(id), Sense::drag()).on_hover_cursor(cursor);
    let by = if beside { drag.drag_delta().x } else { drag.drag_delta().y };
    *share = (*share + by / room.max(1.0)).clamp(0.2, 0.8);
    let (first, _, second) = parts(*share);
    (first, second)
}

/// A title over the table drawn next.
pub fn heading(ui: &mut Ui, text: &str) {
    let bar = ui.available_rect_before_wrap();
    let bar = bar.with_max_y(bar.top() + Theme::HEADER_HEIGHT);
    ui.painter().rect_filled(bar, 0.0, Theme::c().background);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(bar.shrink2(vec2(8.0, 0.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
    child.add(egui::Label::new(egui::RichText::new(text).font(Theme::bold(Theme::FONT))).truncate());
    ui.painter().hline(bar.x_range(), bar.bottom(), Stroke::new(1.0, Theme::c().border_faint));
    ui.advance_cursor_after_rect(bar);
}

/// A picture file's pixels, at most `most` of them on a side; `None` when it can't be read.
pub fn decode(file: &[u8], most: usize) -> Option<egui::ColorImage> {
    let image = image::load_from_memory(file).ok()?;
    // A longer one is refused by the graphics card, and would close the window.
    let image = if image.width().max(image.height()) as usize > most { image.thumbnail(most as u32, most as u32) } else { image };
    let rgba = image.to_rgba8();
    Some(egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw()))
}

/// Draws a picture in the middle of the room there is, made smaller if it's wider. One that is much
/// taller is scrolled, as it would be too small to see whole.
pub fn fitted(ui: &mut Ui, texture: &egui::TextureHandle) -> Response {
    const MARGIN: f32 = 8.0;
    let room = ui.available_rect_before_wrap();
    ui.painter().rect_filled(room, 0.0, Theme::c().surface);
    let size = texture.resolution_vec2();
    let space = (room.size() - vec2(MARGIN, MARGIN) * 2.0).max(vec2(1.0, 1.0));
    let (wide, high) = ((space.x / size.x).min(1.0), (space.y / size.y).min(1.0));
    // The whole picture, unless that makes it less than half as wide as it could be.
    let scale = if high >= wide / 2.0 { wide.min(high) } else { wide };
    let shown = size * scale;
    let area = egui::ScrollArea::vertical().id_salt((texture.name(), "picture")).auto_shrink(false);
    area.show(ui, |ui| {
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), (shown.y + 2.0 * MARGIN).max(room.height())), Sense::click());
        let at = Rect::from_center_size(rect.center(), shown);
        ui.painter().image(texture.id(), at, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        ui.painter().rect_stroke(at, 0.0, Stroke::new(1.0, Theme::c().border), egui::StrokeKind::Outside);
        resp
    })
    .inner
}

/// What a control, page or item that this version doesn't have says.
pub const NOT_YET: &str = "Not available in this version yet.";

/// Draws `w` greyed out; hovering it says this version doesn't have it.
pub fn not_yet(ui: &mut egui::Ui, w: impl egui::Widget) -> egui::Response {
    ui.add_enabled(false, w).on_disabled_hover_text(crate::i18n::tr(NOT_YET))
}

pub fn dialog<'a>(title: impl Into<String>, ctx: &egui::Context) -> Dialog<'a> {
    let title = title.into();
    let id = egui::Id::unique(("dialog", title.as_str()));
    let window = egui::Window::new(title.as_str())
        .id(id)
        .title_bar(false)
        .movable(false)
        .pivot(Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center())
        .collapsible(false)
        .frame(Theme::dialog_frame());
    Dialog { window, title, id, open: None, margin: egui::Margin::symmetric(Theme::DIALOG_PAD, Theme::DIALOG_PAD - 4), resizable: true }
}

/// A dialog window with our own title bar: the title in the middle and a close button on the
/// right. It moves by its title bar only, and Escape closes it.
pub struct Dialog<'a> {
    window: egui::Window<'a>,
    title: String,
    id: egui::Id,
    open: Option<&'a mut bool>,
    /// Space between the window's edge and its contents, under the title bar.
    margin: egui::Margin,
    /// A resizable dialog's title bar spans the window; a fixed one's spans its contents.
    resizable: bool,
}

impl<'a> Dialog<'a> {
    pub fn id(mut self, id: egui::Id) -> Self {
        self.id = id;
        self.window = self.window.id(id);
        self
    }

    /// Closing the dialog (its button, Escape) sets `open` to false.
    pub fn open(mut self, open: &'a mut bool) -> Self {
        self.open = Some(open);
        self
    }

    pub fn resizable(mut self, on: bool) -> Self {
        self.resizable = on;
        self.window = self.window.resizable(on);
        self
    }

    pub fn default_width(mut self, w: f32) -> Self {
        self.window = self.window.default_width(w);
        self
    }

    pub fn default_size(mut self, size: impl Into<Vec2>) -> Self {
        self.window = self.window.default_size(size);
        self
    }

    pub fn min_size(mut self, size: impl Into<Vec2>) -> Self {
        self.window = self.window.min_size(size);
        self
    }

    /// Space around the contents under the title bar (none for dialogs that draw edge to edge).
    pub fn content_margin(mut self, margin: egui::Margin) -> Self {
        self.margin = margin;
        self
    }

    pub fn show<R>(self, ctx: &egui::Context, add: impl FnOnce(&mut Ui) -> R) -> Option<egui::InnerResponse<Option<R>>> {
        let Dialog { mut window, title, id, open, margin, resizable } = self;
        if open.as_deref() == Some(&false) {
            return None;
        }
        // Where the person dragged it, kept between frames; until then it opens centred.
        let pos_key = id.with("pos");
        if let Some(pos) = ctx.data(|d| d.get_temp::<Pos2>(pos_key)) {
            window = window.current_pos(pos);
        }
        let mut close = false;
        let shown = window.show(ctx, |ui| {
            Theme::dialog_style(ui.style_mut());
            // Room for the bar first; it is drawn once the contents say how wide the window is.
            let top = ui.cursor().min;
            let title_width = ui.fonts_mut(|f| f.layout_no_wrap(title.clone(), Theme::bold(Theme::FONT), Color32::WHITE).size().x);
            ui.allocate_exact_size(vec2(title_width + 2.0 * (Theme::DIALOG_CLOSE + 16.0), Theme::DIALOG_TITLE_HEIGHT), Sense::hover());
            // The contents start right under the bar.
            ui.add_space(-ui.spacing().item_spacing.y);
            let inner = egui::Frame::NONE.inner_margin(margin).show(ui, add).inner;
            let width = if resizable { ui.max_rect().width() } else { ui.min_rect().width() };
            let bar = Rect::from_min_size(top, vec2(width, Theme::DIALOG_TITLE_HEIGHT));
            close = title_bar(ui, bar, &title, id, pos_key);
            inner
        });
        let on_top = shown.as_ref().is_some_and(|r| ctx.top_layer_id() == Some(r.response.layer_id));
        if on_top && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            close = true;
        }
        if close && let Some(open) = open {
            *open = false;
        }
        shown
    }
}

/// A dialog's title bar: the title centred, a close button at the right, the whole bar a handle
/// to move the window by. Returns whether the close button was pressed.
fn title_bar(ui: &mut Ui, bar: Rect, title: &str, id: egui::Id, pos_key: egui::Id) -> bool {
    let drag = ui.interact(bar, id.with("title_bar"), Sense::drag());
    let p = ui.painter();
    let r = Theme::DIALOG_RADIUS;
    p.rect_filled(bar, CornerRadius { nw: r, ne: r, sw: 0, se: 0 }, Theme::c().dialog_page);
    p.hline(bar.x_range(), bar.bottom() - 0.5, Stroke::new(1.0, Theme::c().card_border));
    p.text(bar.center(), Align2::CENTER_CENTER, title, Theme::bold(Theme::FONT), Theme::c().text);
    if drag.dragged() {
        // The window is placed by its centre, so that is what moves.
        let window = ui.ctx().memory(|m| m.area_rect(ui.layer_id().id)).unwrap_or(bar);
        let from = ui.ctx().data(|d| d.get_temp::<Pos2>(pos_key)).unwrap_or_else(|| window.center());
        let to = from + drag.drag_delta();
        ui.ctx().data_mut(|d| d.insert_temp(pos_key, to));
    }
    let size = Theme::DIALOG_CLOSE;
    let button = Rect::from_center_size(pos2(bar.right() - size / 2.0 - 8.0, bar.center().y), vec2(size, size));
    let close = ui.interact(button, id.with("close"), Sense::click());
    let hot = close.hovered() || close.has_focus();
    if hot {
        ui.painter().rect_filled(button, 6.0, Theme::c().control_hover);
    }
    let color = if hot { Theme::c().text } else { Theme::c().text_muted };
    let k = size * 0.18;
    let c = button.center();
    let stroke = Stroke::new(1.5, color);
    ui.painter().line_segment([c + vec2(-k, -k), c + vec2(k, k)], stroke);
    ui.painter().line_segment([c + vec2(-k, k), c + vec2(k, -k)], stroke);
    let name = crate::i18n::tr("Close");
    close.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
    close.on_hover_text(&name).clicked()
}

/// What the person did in a [`DataTable`] this frame.
#[derive(Default)]
pub struct TableEvents {
    /// A row clicked with the primary button, the column under the pointer and the modifier keys
    /// held (shift extends the selection, command adds or takes away one row).
    pub clicked_row: Option<usize>,
    pub clicked_col: Option<usize>,
    pub modifiers: egui::Modifiers,
    pub double_clicked_row: Option<usize>,
    /// A row right-clicked, with its column: the context menu opens on it.
    pub secondary_row: Option<usize>,
    pub secondary_col: Option<usize>,
    /// The row the keyboard moved the focus to (arrows, page keys, Home/End); `modifiers.shift`
    /// says whether the selection grows to it.
    pub moved_to: Option<usize>,
    /// Command+A in the focused table.
    pub select_all: bool,
    pub sort_column: Option<usize>,
    /// A heading dragged to another place, or sent to an end with its menu: the column, and the one
    /// it goes before (the number of columns for the end).
    pub moved_column: Option<(usize, usize)>,
    /// The header's "+", to open the column menu under.
    pub chooser: Option<egui::Response>,
    /// The cell under the pointer (row, column).
    pub hovered: Option<(usize, usize)>,
    /// A row dropped on another (with [`TableState::drags`]): the one dragged, and the one under it.
    pub dropped: Option<(usize, usize)>,
    /// A tree folder opened or closed (its arrow, a double-click, or Left and Right).
    pub toggled_row: Option<usize>,
    /// The table's response, for a context menu.
    pub response: Option<egui::Response>,
}

/// Column widths and the sort of one table, kept between frames.
#[derive(Clone, Default)]
pub struct TableState {
    pub widths: Vec<f32>,
    pub sort: Option<(usize, bool)>,
    /// The sort is the one the table opens with, not one that was clicked.
    pub usual: bool,
    /// The cell the open context menu belongs to (row, column).
    pub menu_cell: Option<(usize, usize)>,
    /// A row to bring into view next frame (after a keyboard move).
    pub scroll_to: Option<usize>,
    /// Rows can be dragged onto others.
    pub drags: bool,
    /// The row being dragged.
    pub dragged: Option<usize>,
    /// The rows have an order of their own: a click on a heading doesn't sort them.
    pub unsorted: bool,
    /// How many of the first columns can't be moved, nor others put before them.
    pub fixed: usize,
    /// The headings the widths and the sort are for ([`TableState::follow`]).
    pub headings: Vec<String>,
}

impl TableState {
    /// Keeps the widths and the sort with their columns in a table whose columns change.
    pub fn follow(&mut self, headings: &[String], defaults: &[f32]) {
        if self.headings == headings && self.widths.len() == defaults.len() {
            return;
        }
        let was = |h: &String| self.headings.iter().position(|o| o == h);
        self.sort = self.sort.and_then(|(c, up)| Some((headings.iter().position(|h| Some(h) == self.headings.get(c))?, up)));
        self.widths = headings.iter().zip(defaults).map(|(h, d)| was(h).and_then(|i| self.widths.get(i)).copied().unwrap_or(*d)).collect();
        self.headings = headings.to_vec();
    }

    /// Sorts by `sort`, the one the table opens with, unless a heading was clicked.
    pub fn open_sorted(&mut self, sort: Option<(usize, bool)>) {
        if self.usual || self.sort.is_none() {
            self.sort = sort;
            self.usual = sort.is_some();
        }
    }

    /// Makes the columns fill `width`, each keeping its share of it.
    pub fn fill(&mut self, width: f32) {
        let now: f32 = self.widths.iter().sum();
        if now > 0.0 && width > 0.0 {
            self.widths.iter_mut().for_each(|w| *w = (*w * width / now).max(30.0));
        }
    }

    pub fn ensure(&mut self, defaults: &[f32]) {
        if self.widths.len() != defaults.len() {
            self.widths = defaults.to_vec();
            self.sort = None;
        }
    }
}

/// A cell's place in a sorted column: empty ones, numbers by value, then texts by their letters.
#[derive(Debug, PartialEq)]
struct SortKey(Option<f64>, String);

impl SortKey {
    fn of(cell: &str) -> SortKey {
        let cell = cell.trim();
        let number = cell.trim_end_matches('%').replacen(',', ".", 1);
        // Words such as "inf" and "nan" would be read as numbers too.
        let number = Some(number).filter(|n| n.starts_with(|c: char| c.is_ascii_digit() || c == '-')).and_then(|n| n.parse().ok());
        SortKey(number, cell.to_lowercase())
    }
}

impl Eq for SortKey {}

impl PartialOrd for SortKey {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for SortKey {
    fn cmp(&self, other: &Self) -> Ordering {
        let by_number = match (self.0, other.0) {
            (Some(a), Some(b)) => a.total_cmp(&b),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => Ordering::Equal,
        };
        let by_number = other.1.is_empty().cmp(&self.1.is_empty()).then(by_number);
        by_number.then_with(|| self.1.cmp(&other.1))
    }
}

/// Puts `rows` in the order of the column a table is sorted by. Equal rows keep their order.
pub fn sort_by_column<T>(rows: &mut [T], sort: Option<(usize, bool)>, cell: impl Fn(&T, usize) -> String) {
    match sort {
        Some((col, true)) => rows.sort_by_cached_key(|r| SortKey::of(&cell(r, col))),
        Some((col, false)) => rows.sort_by_cached_key(|r| Reverse(SortKey::of(&cell(r, col)))),
        None => {}
    }
}

/// Which rows of a table are selected: `rows`, with the keyboard focus on `focus` and shift
/// selections growing from `anchor`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RowSelection {
    pub rows: std::collections::BTreeSet<usize>,
    pub focus: Option<usize>,
    pub anchor: Option<usize>,
}

impl RowSelection {
    /// Applies this frame's clicks and keys; returns whether the selection changed. `total` is
    /// how many rows the table has.
    pub fn apply(&mut self, ev: &TableEvents, total: usize) -> bool {
        let before = self.clone();
        if ev.select_all {
            self.rows = (0..total).collect();
            self.anchor = self.anchor.or(Some(0));
            self.focus = self.focus.or(Some(0));
        }
        if let Some(r) = ev.clicked_row.or(ev.moved_to) {
            let m = ev.modifiers;
            if m.shift {
                let a = self.anchor.unwrap_or(r);
                let range = a.min(r)..=a.max(r);
                if !m.command {
                    self.rows.clear();
                }
                self.rows.extend(range);
                self.anchor = Some(a);
            } else if m.command && ev.clicked_row.is_some() {
                if !self.rows.insert(r) {
                    self.rows.remove(&r);
                }
                self.anchor = Some(r);
            } else {
                self.rows = std::iter::once(r).collect();
                self.anchor = Some(r);
            }
            self.focus = Some(r);
        }
        // A right click on a row outside the selection selects that row alone, so the menu acts on it.
        if let Some(r) = ev.secondary_row
            && !self.rows.contains(&r)
        {
            self.rows = std::iter::once(r).collect();
            self.anchor = Some(r);
            self.focus = Some(r);
        }
        self.rows.retain(|&r| r < total);
        *self != before
    }

    pub fn clear(&mut self) {
        *self = RowSelection::default();
    }
}

/// The text Copy puts on the clipboard for some rows: their cells separated by tabs, one line a
/// row, without the header.
pub fn rows_text(rows: impl IntoIterator<Item = usize>, columns: usize, cell: impl Fn(usize, usize) -> String) -> String {
    rows.into_iter().map(|r| (0..columns).map(|c| cell(r, c)).collect::<Vec<_>>().join("\t")).collect::<Vec<_>>().join("\n")
}

/// A virtualised table: a sticky header, rows with cell borders, the accent on the selected rows,
/// resizable columns and click-to-sort headers. Only the visible rows are drawn. With
/// `row_numbers` a narrow first column counts the rows; with `chooser` the header ends in a "+"
/// button and headings can be dragged to another place. An empty table shows `empty` in large grey type.
///
/// Clicked, the table takes the keyboard focus: the arrows, Page Up/Down and Home/End move the
/// focus row (with shift, the selection grows), Command+A selects every row and Copy puts the
/// selected rows on the clipboard.
pub struct DataTable<'a> {
    pub id: &'a str,
    /// What screen readers call the table (translated).
    pub name: &'a str,
    pub headers: &'a [String],
    pub numeric: &'a [bool],
    pub rows: usize,
    /// The focus row.
    pub selected: Option<usize>,
    /// Other selected rows, drawn like the focus row.
    pub marked: Option<&'a dyn Fn(usize) -> bool>,
    pub row_numbers: bool,
    pub chooser: bool,
    pub empty: Option<&'a str>,
    /// A tree: each row's place in it, drawn in the first column (indent, an arrow to open or
    /// close a folder, a folder or page mark).
    pub tree: Option<&'a dyn Fn(usize) -> TreeCell>,
    /// A mark drawn before a cell's text (row, column).
    pub marks: Option<&'a dyn Fn(usize, usize) -> Option<CellMark>>,
}

/// A row's place in a [`DataTable`] tree.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TreeCell {
    pub depth: usize,
    pub folder: bool,
    /// A folder with something under it: it has an arrow.
    pub branch: bool,
    pub open: bool,
    /// No folder or page mark.
    pub bare: bool,
}

impl TreeCell {
    /// Indent per level and the room for the arrow and the mark.
    const STEP: f32 = 16.0;
    const MARKS: f32 = 38.0;

    /// Where the text starts, from the cell's inner left edge.
    fn text_x(self) -> f32 {
        self.depth as f32 * Self::STEP + if self.bare { Self::STEP } else { Self::MARKS }
    }

    /// Whether `x` (from the cell's inner left edge) is on the folder's arrow.
    fn on_arrow(self, x: f32) -> bool {
        self.branch && x < self.depth as f32 * Self::STEP + 18.0
    }

    fn paint(self, p: &egui::Painter, left: f32, y: f32, color: Color32) {
        let x = left + self.depth as f32 * Self::STEP;
        if self.branch {
            let c = pos2(x + 6.0, y);
            if self.open {
                triangle_down(p, c, 4.0, color);
            } else {
                triangle_right(p, c, 4.0, color);
            }
        }
        if self.bare {
            return;
        }
        let m = pos2(x + 26.0, y);
        let mark = Theme::c().icon;
        if self.folder {
            // A folder: a tab on the top left and the body.
            let body = Rect::from_center_size(m + vec2(0.0, 1.0), vec2(15.0, 10.0));
            p.rect_filled(Rect::from_min_size(body.min - vec2(0.0, 2.5), vec2(6.5, 3.0)), 1.0, mark);
            p.rect_filled(body, 1.5, mark);
        } else {
            // A page: a sheet with a folded corner.
            let r = Rect::from_center_size(m, vec2(10.0, 13.0));
            p.rect_stroke(r, 1.0, Stroke::new(1.3, mark), StrokeKind::Inside);
            p.line_segment([pos2(r.left() + 2.5, r.top() + 5.0), pos2(r.right() - 2.5, r.top() + 5.0)], Stroke::new(1.0, mark));
            p.line_segment([pos2(r.left() + 2.5, r.top() + 8.0), pos2(r.right() - 2.5, r.top() + 8.0)], Stroke::new(1.0, mark));
        }
    }
}

/// A small sign before a cell's text: an issue's type or priority. Each comes with its name in the
/// text, so colour is never the only signal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CellMark {
    /// A filled circle with "!".
    Issue,
    /// A filled triangle with "!".
    Warning,
    /// A ring with a dot: something under this row has a problem.
    Inside,
    /// A filled circle with "i".
    Opportunity,
    /// A ring with an arrow up, a bar or an arrow down.
    High,
    Medium,
    Low,
    /// A filled circle with a tick: this version.
    Current,
    /// A filled circle with a chevron up: an older version.
    Older,
    /// A filled circle with "?".
    Question,
    /// A tick box, in the middle of its cell.
    Tick {
        on: bool,
        enabled: bool,
    },
}

impl CellMark {
    /// Room the mark takes before the text.
    pub const WIDTH: f32 = 20.0;

    pub fn colour(self) -> Color32 {
        match self {
            CellMark::Issue | CellMark::High => Theme::c().danger,
            CellMark::Warning | CellMark::Inside | CellMark::Medium | CellMark::Older => Theme::MARK_AMBER,
            CellMark::Opportunity => Theme::MARK_BLUE,
            CellMark::Low | CellMark::Current => Theme::MARK_GREEN,
            CellMark::Question => Theme::c().text_muted,
            CellMark::Tick { enabled: true, .. } => Theme::accent(),
            CellMark::Tick { enabled: false, .. } => Theme::c().text_disabled,
        }
    }

    pub fn paint(self, p: &egui::Painter, c: Pos2) {
        let col = self.colour();
        let white = Color32::WHITE;
        let bang = |top: f32, bottom: f32| {
            p.line_segment([pos2(c.x, c.y + top), pos2(c.x, c.y + bottom)], Stroke::new(1.8, white));
            p.circle_filled(pos2(c.x, c.y + bottom + 2.6), 1.0, white);
        };
        match self {
            CellMark::Issue => {
                p.circle_filled(c, 7.0, col);
                bang(-4.0, 0.8);
            }
            CellMark::Warning => {
                p.add(egui::Shape::convex_polygon(vec![c + vec2(0.0, -7.5), c + vec2(8.0, 6.5), c + vec2(-8.0, 6.5)], col, Stroke::NONE));
                bang(-2.5, 1.6);
            }
            CellMark::Inside => {
                p.circle_stroke(c, 6.0, Stroke::new(1.5, col));
                p.circle_filled(c, 2.0, col);
            }
            CellMark::Opportunity => {
                p.circle_filled(c, 7.0, col);
                p.circle_filled(c + vec2(0.0, -3.6), 1.1, white);
                p.line_segment([c + vec2(0.0, -1.2), c + vec2(0.0, 4.2)], Stroke::new(1.8, white));
            }
            CellMark::Current => {
                p.circle_filled(c, 7.0, col);
                p.line(vec![c + vec2(-3.5, 0.2), c + vec2(-1.0, 3.0), c + vec2(3.5, -2.6)], Stroke::new(1.8, white));
            }
            CellMark::Older => {
                p.circle_filled(c, 7.0, col);
                p.line(vec![c + vec2(-3.4, 1.4), c + vec2(0.0, -2.2), c + vec2(3.4, 1.4)], Stroke::new(1.8, white));
            }
            CellMark::Question => {
                p.circle_filled(c, 7.0, col);
                p.text(c, Align2::CENTER_CENTER, "?", Theme::bold(Theme::FONT_SMALL), Theme::c().surface);
            }
            CellMark::Tick { on, .. } => check_box(p, c, on, col),
            CellMark::High | CellMark::Medium | CellMark::Low => {
                let st = Stroke::new(1.5, col);
                p.circle_stroke(c, 6.5, st);
                match self {
                    CellMark::High => {
                        p.line_segment([c + vec2(0.0, 3.5), c + vec2(0.0, -3.0)], st);
                        p.line_segment([c + vec2(-3.0, 0.0), c + vec2(0.0, -3.5)], st);
                        p.line_segment([c + vec2(3.0, 0.0), c + vec2(0.0, -3.5)], st);
                    }
                    CellMark::Low => {
                        p.line_segment([c + vec2(0.0, -3.5), c + vec2(0.0, 3.0)], st);
                        p.line_segment([c + vec2(-3.0, 0.0), c + vec2(0.0, 3.5)], st);
                        p.line_segment([c + vec2(3.0, 0.0), c + vec2(0.0, 3.5)], st);
                    }
                    _ => {
                        p.line_segment([c + vec2(-3.0, 0.0), c + vec2(3.0, 0.0)], st);
                    }
                }
            }
        }
    }
}

/// A tick box centred on `c`, filled with `fill` when it is on.
fn check_box(p: &egui::Painter, c: Pos2, on: bool, fill: Color32) {
    let b = Rect::from_center_size(c, vec2(16.0, 16.0));
    if on {
        p.rect_filled(b, Theme::radius(), fill);
        let tick = [b.left_top() + vec2(3.5, 8.5), b.left_top() + vec2(6.5, 12.0), b.left_top() + vec2(13.0, 4.0)];
        p.line(tick.to_vec(), Stroke::new(1.6, Theme::c().text_on_accent));
    } else {
        p.rect_filled(b, Theme::radius(), Theme::c().surface);
        p.rect_stroke(b, Theme::radius(), Stroke::new(1.0, Theme::c().control_border), StrokeKind::Inside);
    }
}

/// Draws a cell's text in its inner rectangle, elided to fit: on the right for a number, else on the left.
fn cell_text(painter: &egui::Painter, inner: Rect, text: String, numeric: bool, colour: egui::Color32) {
    if text.is_empty() {
        return;
    }
    let p = painter.with_clip_rect(inner);
    let text = elide(&p, text, inner.width());
    if numeric {
        p.text(pos2(inner.right(), inner.center().y), Align2::RIGHT_CENTER, text, Theme::font(Theme::FONT), colour);
    } else {
        p.text(pos2(inner.left(), inner.center().y), Align2::LEFT_CENTER, text, Theme::font(Theme::FONT), colour);
    }
}

/// Draws names as tags in their own colours, side by side in a cell's inner rectangle. The first is
/// cut to fit; those there is no room for are counted ("+2"), all of them in a very narrow cell.
fn cell_tags(painter: &egui::Painter, inner: Rect, tags: &[(String, Color32)]) {
    let p = painter.with_clip_rect(inner);
    let font = Theme::font(Theme::FONT_SMALL);
    let (pad, gap) = (6.0, 4.0);
    let mut x = inner.left();
    for (i, (name, colour)) in tags.iter().enumerate() {
        let left = tags.len() - i - 1;
        let room = inner.right() - x - if left > 0 { 24.0 } else { 0.0 } - 2.0 * pad;
        let text = one_line(name);
        let whole = p.layout_no_wrap(text.clone(), font.clone(), *colour).size().x;
        if whole > room && left + i > 0 && (i > 0 || room < 12.0) {
            p.text(pos2(x, inner.center().y), Align2::LEFT_CENTER, format!("+{}", left + 1), font, Theme::c().text_muted);
            return;
        }
        let text = elide_in(&p, text, room.max(0.0), &font);
        let galley = p.layout_no_wrap(text, font.clone(), Theme::text_on(*colour));
        let tag = Rect::from_min_size(pos2(x, inner.center().y - 8.0), vec2(galley.size().x + 2.0 * pad, 16.0));
        p.rect_filled(tag, Theme::radius(), *colour);
        p.galley(pos2(tag.left() + pad, tag.center().y - galley.size().y / 2.0), galley, *colour);
        x = tag.right() + gap;
    }
}

impl DataTable<'_> {
    /// Draws a cell's tree place and mark, if it has them, and returns where its text goes.
    fn cell_signs(&self, painter: &egui::Painter, mut inner: Rect, row: usize, col: usize, color: Color32) -> Rect {
        if col == 0
            && let Some(tree) = self.tree
        {
            let t = tree(row);
            t.paint(&painter.with_clip_rect(inner), inner.left(), inner.center().y, color);
            inner.min.x = (inner.min.x + t.text_x()).min(inner.max.x);
        }
        if let Some(mark) = self.marks.and_then(|m| m(row, col)) {
            let x = if matches!(mark, CellMark::Tick { .. }) { inner.center().x } else { inner.left() + 8.0 };
            mark.paint(&painter.with_clip_rect(inner), pos2(x, inner.center().y));
            inner.min.x = (inner.min.x + CellMark::WIDTH).min(inner.max.x);
        }
        inner
    }

    /// Lets a heading be clicked, to sort, dragged, and sent to an end with its context menu. While
    /// it is dragged, returns where the pointer is and the column it would go before. It is no tab
    /// stop: the window behind the "+" moves columns with the keyboard.
    fn heading(&self, ui: &Ui, r: Rect, col: usize, table: &Response, state: &TableState, ev: &mut TableEvents) -> Option<(f32, usize)> {
        let (widths, fixed) = (state.widths.as_slice(), state.fixed);
        let movable = col >= fixed;
        let h = ui.interact(r, ui.scope_id().with(self.id).with("heading").with(col), if movable { Sense::CLICK | Sense::DRAG } else { Sense::CLICK });
        if h.clicked() {
            ev.sort_column = Some(col);
            table.request_focus();
        }
        if movable {
            h.context_menu(|ui| {
                for (name, to, there) in [("Move to Start", fixed, col == fixed), ("Move to End", widths.len(), col + 1 == widths.len())] {
                    if ui.add_enabled(!there, egui::Button::new(crate::i18n::tr(name))).clicked() {
                        ev.moved_column = Some((col, to));
                        ui.close();
                    }
                }
            });
        }
        let at = h.interact_pointer_pos().filter(|_| h.dragged() || h.drag_stopped())?.x;
        let first = r.left() - widths.iter().take(col).sum::<f32>();
        let to = drop_place(widths, at - first).max(fixed);
        if h.drag_stopped() {
            ev.moved_column = (to != col && to != col + 1).then_some((col, to));
            return None;
        }
        Some((at, to))
    }

    /// Draws a dragged heading under the pointer, and a line down the table where it would go.
    /// `edge` is the left edge of the first column.
    fn drop_mark(&self, ui: &Ui, edge: Rect, widths: &[f32], (col, at, to): (usize, f32, usize)) {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        let w = widths.get(col).copied().unwrap_or(0.0);
        let ghost = Rect::from_min_size(pos2(at - w / 2.0, edge.top()), vec2(w, Theme::HEADER_HEIGHT));
        ui.painter().rect_filled(ghost, 0.0, Theme::selection());
        header_cell(ui.painter(), ghost, self.headers.get(col).map_or("", String::as_str), false, true, false);
        let x = edge.left() + widths.iter().take(to).sum::<f32>();
        ui.painter().line_segment([pos2(x, edge.top()), pos2(x, edge.bottom())], Stroke::new(2.0, Theme::accent()));
    }

    /// The header's "+" button.
    fn plus(&self, ui: &Ui, r: Rect, line: Stroke) -> Response {
        let button = ui.interact(r, ui.scope_id().with(self.id).with("chooser"), Sense::click());
        let name = crate::i18n::tr("Choose columns");
        button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
        let p = ui.painter();
        p.rect_filled(r, 0.0, if button.hovered() { Theme::c().control_hover } else { Theme::c().header });
        if button.has_focus() {
            p.rect_stroke(r, 0.0, Stroke::new(1.5, Theme::accent()), StrokeKind::Inside);
        }
        p.line_segment([pos2(r.left() - 0.5, r.top() + 6.0), pos2(r.left() - 0.5, r.bottom() - 6.0)], line);
        let c = r.center() - vec2(0.0, 1.5);
        p.rect_filled(Rect::from_center_size(c, vec2(7.0, 2.0)), 0.0, Theme::c().icon);
        p.rect_filled(Rect::from_center_size(c, vec2(2.0, 7.0)), 0.0, Theme::c().icon);
        button.on_hover_text(name)
    }

    /// The keys a focused table answers to: arrows, page, home and end, select-all and, in a tree,
    /// the folder keys. `page` is the number of rows one page holds. The table must have rows.
    fn keyboard(&self, ui: &Ui, resp: &Response, page: usize, ev: &mut TableEvents) {
        ui.memory_mut(|m| m.set_focus_lock_filter(resp.id, egui::EventFilter { vertical_arrows: true, ..Default::default() }));
        let at = self.selected;
        let last_row = self.rows - 1;
        ui.input_mut(|i| {
            use egui::{Key, Modifiers};
            let shift = i.modifiers.shift;
            let mods = Modifiers { shift, ..Default::default() };
            let moves = [
                (Key::ArrowDown, at.map_or(0, |r| (r + 1).min(last_row))),
                (Key::ArrowUp, at.map_or(0, |r| r.saturating_sub(1))),
                (Key::PageDown, at.map_or(0, |r| (r + page).min(last_row))),
                (Key::PageUp, at.map_or(0, |r| r.saturating_sub(page))),
                (Key::Home, 0),
                (Key::End, last_row),
            ];
            for (key, to) in moves {
                if i.consume_key(mods, key) {
                    ev.moved_to = Some(to);
                    ev.modifiers = mods;
                }
            }
            if i.consume_key(Modifiers::COMMAND, Key::A) {
                ev.select_all = true;
            }
            // In a tree, Right opens the focused folder and Left closes it.
            if let (Some(tree), Some(r)) = (self.tree, at) {
                let t = tree(r);
                if t.branch && ((!t.open && i.consume_key(Modifiers::NONE, Key::ArrowRight)) || (t.open && i.consume_key(Modifiers::NONE, Key::ArrowLeft))) {
                    ev.toggled_row = Some(r);
                }
            }
        });
    }

    /// Draws the column headings and their resize handles, the first column's top left at `start`.
    /// Returns the column being dragged, with where the pointer is and the column it would go before.
    fn header_cells(&self, ui: &Ui, state: &mut TableState, widths: &[f32], resp: &Response, start: Pos2, ev: &mut TableEvents) -> Option<(usize, f32, usize)> {
        let painter = ui.painter();
        let hh = Theme::HEADER_HEIGHT;
        let mut x = start.x;
        let mut dragged = None;
        for (c, w) in widths.iter().enumerate() {
            let hr = Rect::from_min_size(pos2(x, start.y), vec2(*w, hh));
            let label = self.headers.get(c).map(String::as_str).unwrap_or("");
            let numeric = self.numeric.get(c).copied().unwrap_or(false);
            let sorted = state.sort.filter(|(sorted, _)| *sorted == c);
            // Under the pointer, a fainter arrow shows that a click sorts by the column, and which way.
            let hint = !state.unsorted && ui.rect_contains_pointer(hr) && ui.ctx().dragged_id().is_none();
            header_cell(painter, hr, label, numeric, sorted.is_some(), sorted.is_some() || hint);
            if let Some((_, up)) = sorted {
                sort_arrow(&painter.with_clip_rect(hr), hr, numeric, up, Theme::c().text_muted);
            } else if hint {
                sort_arrow(&painter.with_clip_rect(hr), hr, numeric, true, Theme::c().text_disabled);
            }
            if self.chooser {
                let dragged_to = self.heading(ui, hr, c, resp, state, ev);
                dragged = dragged.or(dragged_to.map(|(at, to)| (c, at, to)));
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
        dragged
    }

    pub fn show(self, ui: &mut Ui, state: &mut TableState, cell: impl Fn(usize, usize) -> String) -> TableEvents {
        self.show_tagged(ui, state, cell, |_, _| Vec::new())
    }

    /// [`DataTable::show`], with cells whose text is drawn as coloured tags (row, column): their
    /// names and colours, or none for a cell of plain text.
    pub fn show_tagged(
        self,
        ui: &mut Ui,
        state: &mut TableState,
        cell: impl Fn(usize, usize) -> String,
        tags: impl Fn(usize, usize) -> Vec<(String, Color32)>,
    ) -> TableEvents {
        let mut ev = TableEvents::default();
        let widths = state.widths.clone();
        // As wide as the last number needs.
        let last = text_width(ui.painter(), &self.rows.to_string(), &Theme::bold(Theme::FONT));
        let lead = if self.row_numbers { (last + 2.0 * Theme::CELL_PAD).max(Theme::ROW_NUMBER_WIDTH) } else { 0.0 };
        let total_w: f32 = lead + widths.iter().sum::<f32>();
        let rh = Theme::ROW_HEIGHT;
        let hh = Theme::HEADER_HEIGHT;
        let chooser_w = if self.chooser { 24.0 } else { 0.0 };
        let outer = ui.available_rect_before_wrap();
        ui.painter().rect_filled(outer, 0.0, Theme::c().surface);
        let line = Stroke::new(1.0, Theme::c().border_faint);
        // Classic bars: always shown, with a visible track and thumb, taking their own space.
        ui.spacing_mut().scroll = Theme::table_scroll();
        let v = ui.visuals_mut();
        v.extreme_bg_color = Theme::c().scroll_track;
        for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active] {
            w.bg_fill = Theme::c().scroll_thumb;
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
                let (rect, resp) = ui.allocate_exact_size(content, if state.drags { Sense::click_and_drag() } else { Sense::click() });
                let painter = ui.painter().clone();
                let origin = rect.min;
                if let Some(r) = state.scroll_to.take().filter(|&r| r < self.rows) {
                    // Keep the row clear of the sticky header.
                    let y = rect.min.y + hh + r as f32 * rh;
                    ui.scroll_to_rect(Rect::from_min_max(pos2(rect.min.x + viewport.min.x, y - hh), pos2(rect.min.x + viewport.min.x + 1.0, y + rh)), None);
                }
                let hover_row = resp
                    .hover_pos()
                    .map(|p| p - origin)
                    .filter(|p| p.y >= viewport.min.y + hh)
                    .map(|p| ((p.y - hh) / rh).floor())
                    .filter(|&r| r >= 0.0 && (r as usize) < self.rows)
                    .map(|r| r as usize);
                let first = ((viewport.min.y - hh) / rh).floor().max(0.0) as usize;
                let last = (((viewport.max.y - hh) / rh).ceil().max(0.0) as usize + 1).min(self.rows);
                for row in first..last {
                    let y = origin.y + hh + row as f32 * rh;
                    let row_rect = Rect::from_min_size(pos2(origin.x, y), vec2(content.x, rh));
                    let selected = self.selected == Some(row) || self.marked.is_some_and(|m| m(row));
                    let bg = if selected {
                        Theme::selection()
                    } else if hover_row == Some(row) {
                        Theme::row_hover(Theme::c().table_row)
                    } else {
                        Theme::c().table_row
                    };
                    painter.rect_filled(row_rect, 0.0, bg);
                    row_rule(&painter, row_rect);
                    let color = Theme::c().text;
                    let mut x = origin.x;
                    if self.row_numbers {
                        let r = Rect::from_min_size(pos2(x, y), vec2(lead, rh));
                        painter.with_clip_rect(r).text(
                            pos2(r.right() - Theme::CELL_PAD, r.center().y),
                            Align2::RIGHT_CENTER,
                            (row + 1).to_string(),
                            Theme::bold(Theme::FONT),
                            Theme::c().text,
                        );
                        x += lead;
                    }
                    for (c, w) in widths.iter().enumerate() {
                        let cell_rect = Rect::from_min_size(pos2(x, y), vec2(*w, rh));
                        let inner = self.cell_signs(&painter, cell_rect.shrink2(vec2(Theme::CELL_PAD, 0.0)), row, c, color);
                        let names = tags(row, c);
                        if names.is_empty() {
                            cell_text(&painter, inner, one_line(&cell(row, c)), self.numeric.get(c).copied().unwrap_or(false), color);
                        } else {
                            cell_tags(&painter, inner, &names);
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
                    painter.text(body.center(), Align2::CENTER_CENTER, msg, Theme::font(Theme::FONT_EMPTY), Theme::c().placeholder_text);
                }
                // Sticky header.
                let hy = origin.y + viewport.min.y;
                let header_rect = Rect::from_min_size(pos2(origin.x, hy), vec2(content.x, hh));
                header_background(&painter, header_rect);
                let dragged = self.header_cells(ui, state, &widths, &resp, pos2(origin.x + lead, hy), &mut ev);
                if let Some((c, at, to)) = dragged {
                    let end = (hh + rh * self.rows as f32).min(viewport.height());
                    self.drop_mark(ui, Rect::from_min_size(pos2(origin.x + lead, hy), vec2(0.0, end)), &widths, (c, at, to));
                }
                if self.chooser {
                    // The column chooser sits at the right edge of the visible header.
                    let cr = Rect::from_min_size(pos2(origin.x + viewport.max.x - chooser_w, hy), vec2(chooser_w, hh));
                    ev.chooser = Some(self.plus(ui, cr, line));
                    painter.line_segment([pos2(header_rect.left(), header_rect.bottom() - 0.5), pos2(header_rect.right(), header_rect.bottom() - 0.5)], line);
                }
                let cell_at = |pos: egui::Pos2| -> Option<(usize, Option<usize>)> {
                    let local = pos - origin;
                    let row = ((local.y - hh) / rh).floor();
                    (row >= 0.0 && (row as usize) < self.rows).then(|| (row as usize, if local.x >= lead { column_at(&widths, local.x - lead) } else { None }))
                };
                ev.hovered = resp.hover_pos().filter(|p| p.y >= hy + hh).and_then(cell_at).and_then(|(r, c)| Some((r, c?)));
                if state.drags {
                    let row_at = |p: egui::Pos2| Some(p).filter(|p| p.y >= hy + hh).and_then(cell_at).map(|(r, _)| r);
                    ev.dropped = drag_row(ui, &resp, &mut state.dragged, row_at, |r| {
                        Rect::from_min_size(pos2(origin.x, origin.y + hh + r as f32 * rh), vec2(content.x, rh))
                    });
                }
                if let Some(pos) = resp.interact_pointer_pos() {
                    let on_header = pos.y < hy + hh;
                    let modifiers = ui.input(|i| i.modifiers);
                    if resp.clicked() || resp.double_clicked() {
                        resp.request_focus();
                        if on_header {
                            let local = pos - origin;
                            if local.x >= lead {
                                ev.sort_column = column_at(&widths, local.x - lead);
                            }
                        } else if let Some((row, col)) = cell_at(pos) {
                            ev.clicked_row = Some(row);
                            ev.clicked_col = col;
                            ev.modifiers = modifiers;
                            if resp.double_clicked() {
                                ev.double_clicked_row = Some(row);
                            }
                            // A folder opens or closes by its arrow, or by a double-click.
                            if let Some(tree) = self.tree {
                                let t = tree(row);
                                let x = pos.x - origin.x - lead - Theme::CELL_PAD;
                                if t.branch && ((col == Some(0) && t.on_arrow(x) && resp.clicked()) || resp.double_clicked()) {
                                    ev.toggled_row = Some(row);
                                }
                            }
                        }
                    }
                }
                if resp.secondary_clicked()
                    && let Some(pos) = resp.interact_pointer_pos()
                    && pos.y >= hy + hh
                    && let Some((row, col)) = cell_at(pos)
                {
                    resp.request_focus();
                    ev.secondary_row = Some(row);
                    ev.secondary_col = col;
                    state.menu_cell = Some((row, col.unwrap_or(0)));
                }
                if resp.has_focus() && self.rows > 0 {
                    let page = ((viewport.height() - hh) / rh).floor().max(1.0) as usize;
                    self.keyboard(ui, &resp, page, &mut ev);
                    if let Some(r) = ev.moved_to {
                        state.scroll_to = Some(r);
                    }
                    // Copy (Command+C): the selected rows, tab-separated.
                    if ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy))) {
                        let picked = (0..self.rows).filter(|&r| self.selected == Some(r) || self.marked.is_some_and(|m| m(r)));
                        ui.ctx().copy_text(rows_text(picked, widths.len(), &cell));
                    }
                }
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Table, true, self.name));
                ev.response = Some(resp);
            });
        if let Some(c) = ev.sort_column.filter(|_| !state.unsorted) {
            state.sort = match state.sort {
                Some((sc, asc)) if sc == c => Some((c, !asc)),
                _ => Some((c, true)),
            };
            state.usual = false;
        }
        ev
    }
}

/// Follows a row dragged in a table: outlines the row it would be dropped on, and returns both once
/// it is let go on another. `place` is where a row is drawn.
fn drag_row(
    ui: &Ui,
    resp: &Response,
    dragged: &mut Option<usize>,
    row_at: impl Fn(Pos2) -> Option<usize>,
    place: impl Fn(usize) -> Rect,
) -> Option<(usize, usize)> {
    if resp.drag_started_by(egui::PointerButton::Primary) {
        *dragged = ui.input(|i| i.pointer.press_origin()).and_then(&row_at);
    }
    let from = (*dragged)?;
    let to = ui.input(|i| i.pointer.latest_pos()).and_then(&row_at).filter(|to| *to != from);
    if resp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        if let Some(to) = to {
            ui.painter().rect_stroke(place(to), 0.0, Stroke::new(2.0, Theme::accent()), StrokeKind::Inside);
        }
        return None;
    }
    *dragged = None;
    if resp.drag_stopped() { to.map(|to| (from, to)) } else { None }
}

/// The arrow in the heading of the sorted column, or of the one under the pointer, on the side its text leaves free.
fn sort_arrow(p: &egui::Painter, r: Rect, numeric: bool, up: bool, colour: Color32) {
    let tip = if numeric { pos2(r.left() + 8.0, r.center().y) } else { pos2(r.right() - 10.0, r.center().y) };
    if up {
        triangle_up(p, tip, 3.5, colour);
    } else {
        triangle_down(p, tip, 3.5, colour);
    }
}

/// The column a heading dropped at `x` goes before: past a column's middle, the one after it.
fn drop_place(widths: &[f32], x: f32) -> usize {
    let mut left = 0.0;
    for (i, w) in widths.iter().enumerate() {
        if x < left + w / 2.0 {
            return i;
        }
        left += w;
    }
    widths.len()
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
    /// A cloud with a down arrow cut out, on an accent button.
    CloudDown,
    Gear,
    Scope,
    Play,
    Pause,
    Eraser,
    Funnel,
    List,
    Hierarchy,
    Upload,
    /// A magnifying glass (search fields).
    Search,
    Sliders,
    Cross,
    /// A circling arrow (reset).
    Reset,
    /// Two sheets, one behind the other.
    Copy,
    /// A box with a plus or a minus in it (opening and folding a whole tree).
    Plus,
    Minus,
    /// An i in a circle.
    Info,
    /// A floppy disk.
    Save,
    Up,
    Down,
    /// A dustbin (remove).
    Bin,
    /// Three dots (more to do).
    More,
    ArrowUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    /// Two arrows, one each way.
    Exchange,
}

pub fn glyph(p: &egui::Painter, g: Glyph, c: Pos2, color: Color32) {
    let s = Stroke::new(1.3, color);
    match g {
        Glyph::Info => {
            p.circle_filled(c, 7.5, color);
            let cut = if Theme::is_dark() { Color32::BLACK } else { Color32::WHITE };
            p.circle_filled(c - vec2(0.0, 3.7), 1.2, cut);
            p.rect_filled(Rect::from_center_size(c + vec2(0.0, 1.8), vec2(2.0, 6.0)), 0.0, cut);
        }
        Glyph::Save => {
            let (l, t, r, b) = (c.x - 6.0, c.y - 6.0, c.x + 6.0, c.y + 6.0);
            p.add(egui::Shape::closed_line(vec![pos2(l, t), pos2(r - 3.0, t), pos2(r, t + 3.0), pos2(r, b), pos2(l, b)], s));
            p.rect_filled(Rect::from_min_max(pos2(l + 2.5, t), pos2(r - 4.0, t + 4.0)), 0.0, color);
            p.rect_stroke(Rect::from_min_max(pos2(l + 2.5, b - 5.0), pos2(r - 2.5, b)), 0.0, s, StrokeKind::Middle);
        }
        Glyph::Up => triangle_up(p, c, 5.0, color),
        Glyph::Bin => {
            p.line_segment([c + vec2(-6.0, -4.0), c + vec2(6.0, -4.0)], s);
            p.line_segment([c + vec2(-2.0, -6.0), c + vec2(2.0, -6.0)], s);
            p.add(egui::Shape::line(vec![c + vec2(-4.5, -4.0), c + vec2(-3.8, 6.0), c + vec2(3.8, 6.0), c + vec2(4.5, -4.0)], s));
            for x in [-1.4, 1.4] {
                p.line_segment([c + vec2(x, -1.5), c + vec2(x, 3.5)], s);
            }
        }
        Glyph::More => (-1..=1).for_each(|k| _ = p.circle_filled(c + vec2(4.5 * k as f32, 0.0), 1.5, color)),
        Glyph::ArrowUp | Glyph::ArrowDown | Glyph::ArrowLeft | Glyph::ArrowRight => {
            let way = match g {
                Glyph::ArrowUp => vec2(0.0, -1.0),
                Glyph::ArrowLeft => vec2(-1.0, 0.0),
                Glyph::ArrowRight => vec2(1.0, 0.0),
                _ => vec2(0.0, 1.0),
            };
            let (tip, side) = (c + way * 5.5, way.rot90() * 4.0);
            p.line_segment([c - way * 5.5, tip], s);
            p.add(egui::Shape::line(vec![c + way * 1.5 + side, tip, c + way * 1.5 - side], s));
        }
        Glyph::Exchange => {
            for way in [1.0, -1.0] {
                let (y, tip) = (c.y - 3.5 * way, c.x + 7.0 * way);
                p.line_segment([pos2(c.x - 7.0 * way, y), pos2(tip, y)], s);
                p.line_segment([pos2(tip - 3.5 * way, y - 3.0), pos2(tip, y)], s);
                p.line_segment([pos2(tip - 3.5 * way, y + 3.0), pos2(tip, y)], s);
            }
        }
        Glyph::Down => triangle_down(p, c, 5.0, color),
        Glyph::Plus | Glyph::Minus => {
            p.rect_stroke(Rect::from_center_size(c, vec2(12.0, 12.0)), 1.5, s, StrokeKind::Middle);
            p.line_segment([c - vec2(3.0, 0.0), c + vec2(3.0, 0.0)], s);
            if g == Glyph::Plus {
                p.line_segment([c - vec2(0.0, 3.0), c + vec2(0.0, 3.0)], s);
            }
        }
        Glyph::Copy => {
            let sheet = |at: Vec2| Rect::from_center_size(c + at, vec2(7.0, 8.0));
            let back = sheet(vec2(-2.0, -2.0));
            p.line_segment([back.left_bottom(), back.left_top()], s);
            p.line_segment([back.left_top(), back.right_top()], s);
            p.rect_stroke(sheet(vec2(1.0, 1.0)), 0.0, s, StrokeKind::Middle);
        }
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
        Glyph::Gear => {
            p.circle_stroke(c, 3.6, Stroke::new(2.4, color));
            for k in 0..8 {
                let a = k as f32 * std::f32::consts::TAU / 8.0;
                let d = vec2(a.cos(), a.sin());
                p.line_segment([c + d * 4.5, c + d * 7.2], Stroke::new(2.4, color));
            }
        }
        Glyph::Cloud | Glyph::CloudDown => {
            for (dx, dy, r) in [(-4.0, 1.5, 4.0), (1.0, -1.5, 5.0), (5.0, 1.5, 3.5)] {
                p.circle_filled(c + vec2(dx, dy), r, color);
            }
            p.rect_filled(Rect::from_min_max(c + vec2(-4.0, 1.0), c + vec2(5.0, 5.0)), 0.0, color);
            let down = g == Glyph::CloudDown;
            let cut = if down { Theme::accent() } else { Theme::c().toolbar_control };
            // The arrow's tip, its wings and its tail.
            let (tip, wing, tail) = if down { (4.0, 1.0, -2.5) } else { (-2.5, 0.5, 4.0) };
            p.add(egui::Shape::convex_polygon(vec![c + vec2(0.5, tip), c + vec2(3.5, wing), c + vec2(-2.5, wing)], cut, Stroke::NONE));
            p.rect_filled(Rect::from_two_pos(c + vec2(-0.5, wing), c + vec2(1.5, tail)), 0.0, cut);
        }
        Glyph::Upload => {
            p.add(egui::Shape::convex_polygon(vec![c + vec2(0.0, -7.0), c + vec2(4.5, -2.5), c + vec2(-4.5, -2.5)], color, Stroke::NONE));
            p.rect_filled(Rect::from_min_max(c + vec2(-1.5, -3.0), c + vec2(1.5, 2.0)), 0.0, color);
            p.rect_filled(Rect::from_min_max(c + vec2(-7.0, 3.0), c + vec2(7.0, 6.5)), 1.0, color);
        }
        Glyph::Search => {
            let lens = c - vec2(1.5, 1.5);
            p.circle_stroke(lens, 4.5, Stroke::new(1.5, color));
            p.line_segment([lens + vec2(3.3, 3.3), lens + vec2(7.0, 7.0)], Stroke::new(1.7, color));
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
        Glyph::Reset => {
            // A circle open at the top right, with an arrow head on its end.
            let st = Stroke::new(2.0, color);
            let at = |deg: f32| c + vec2(deg.to_radians().cos(), deg.to_radians().sin()) * 6.0;
            p.add(egui::Shape::line((0..=10).map(|i| at(-50.0 - 28.0 * i as f32)).collect(), st));
            let end = at(-50.0);
            p.add(egui::Shape::convex_polygon(vec![end + vec2(-4.5, -2.0), end + vec2(2.5, -4.5), end + vec2(1.5, 3.0)], color, Stroke::NONE));
        }
    }
}

/// A button that stays down while `on` (filled with the accent): one of a set of choices, such
/// as a view or a filter. Its width fits its label.
pub fn toggle_button(ui: &mut Ui, label: &str, on: bool) -> Response {
    let galley = ui.painter().layout_no_wrap(label.to_owned(), Theme::font(Theme::FONT), Theme::c().text);
    let (rect, resp) = ui.allocate_exact_size(vec2(galley.size().x + 22.0, Theme::CONTROL_HEIGHT), Sense::click());
    let p = ui.painter();
    if on {
        p.rect_filled(rect, Theme::radius(), Theme::accent());
    } else {
        p.rect_filled(rect, Theme::radius(), if resp.hovered() { Theme::c().control_hover } else { Theme::c().control });
        p.rect_stroke(rect, Theme::radius(), Stroke::new(1.0, Theme::c().control_border), StrokeKind::Inside);
    }
    let text = if on { Theme::c().text_on_accent } else { Theme::c().text };
    p.text(rect.center(), Align2::CENTER_CENTER, label, Theme::font(Theme::FONT), text);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, label));
    resp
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
    let font = Theme::font(Theme::FONT_TOOLBAR);
    let gw = if g.is_some() { 20.0 } else { 0.0 };
    let content = text_width(ui.painter(), label, &font) + gw;
    // A long label widens the button.
    let size = vec2(width.max(content + 12.0), Theme::TOOLBAR_CONTROL_HEIGHT);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    let fill = if enabled && resp.hovered() { hover } else { fill };
    ui.painter().rect_filled(rect, Theme::radius(), fill);
    let left = rect.center().x - content / 2.0;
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
        Theme::c().control_disabled
    } else {
        // As the other buttons round it are: a dialog's are lighter than the window's.
        let w = &ui.visuals().widgets;
        if resp.hovered() { w.hovered.weak_bg_fill } else { w.inactive.weak_bg_fill }
    };
    let text = if enabled { Theme::c().text } else { Theme::c().text_disabled };
    let border = if enabled { Theme::c().control_border } else { Theme::c().border_faint };
    ui.painter().rect_filled(rect, Theme::radius(), fill);
    ui.painter().rect_stroke(rect, Theme::radius(), Stroke::new(1.0, border), StrokeKind::Inside);
    glyph(ui.painter(), g, pos2(rect.left() + 15.0, rect.center().y), if enabled { Theme::c().icon } else { Theme::c().text_disabled });
    ui.painter().text(pos2(rect.left() + 26.0, rect.center().y), Align2::LEFT_CENTER, label, Theme::font(Theme::FONT), text);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    resp
}

/// A button with a glyph only; `name` is its tip, and what screen readers call it.
pub fn icon_button(ui: &mut Ui, g: Glyph, name: &str) -> Response {
    icon_button_if(ui, true, g, name)
}

/// [`icon_button`] that can be off.
pub fn icon_button_if(ui: &mut Ui, enabled: bool, g: Glyph, name: &str) -> Response {
    let resp = light_button(ui, "", 30.0, g, enabled);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, name));
    resp.on_hover_text(name)
}

/// A button that opens a list of several things to tick: it looks as a drop-down does.
pub fn menu_button(ui: &mut Ui, shown: &str, width: f32) -> Response {
    let padding = ui.spacing().button_padding.x;
    // The text ends before the arrow, which is 10 wide.
    let arrow = egui::Atom::custom(egui::IdSalt::new("arrow"), vec2(10.0, 0.0));
    let text = egui::Button::new((shown, egui::Atom::grow(), arrow)).truncate();
    let resp = ui.add_sized([width, Theme::CONTROL_HEIGHT], text);
    let c = pos2(resp.rect.right() - padding - 5.0, resp.rect.center().y);
    let arrow = vec![c + vec2(-5.0, -3.0), c + vec2(5.0, -3.0), c + vec2(0.0, 3.0)];
    let color = ui.style().interact(&resp).fg_stroke.color;
    ui.painter().add(egui::Shape::convex_polygon(arrow, color, Stroke::NONE));
    resp
}

/// [`icon_button_if`] without a box, for the end of a row where a line of boxes would be louder than the row itself.
pub fn row_icon(ui: &mut Ui, enabled: bool, g: Glyph, name: &str) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(vec2(Theme::ROW_ICON, Theme::CONTROL_HEIGHT), sense);
    if enabled && (resp.hovered() || resp.has_focus()) {
        ui.painter().rect_filled(rect, Theme::radius(), Theme::c().control_hover);
    }
    glyph(ui.painter(), g, rect.center(), if enabled { Theme::c().icon } else { Theme::c().border });
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, name));
    resp.on_hover_text(name)
}

/// A rounded search field with a magnifying glass and a grey prompt; its border takes the accent
/// while it has the focus.
pub fn search_field(ui: &mut Ui, text: &mut String, width: f32, id: &str, hint: &str) -> Response {
    let rect = search_box(ui, width, id);
    glyph(ui.painter(), Glyph::Search, pos2(rect.left() + 14.0, rect.center().y), Theme::c().text_prompt);
    search_text(ui, text, rect, rect.right() - 4.0, id, hint)
}

/// What an [`advanced_search_field`] holds, as the mark at its left says.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SearchMark {
    Empty,
    Text,
    Rules,
    Wrong,
}

/// A search field that takes rules too: `mark` is what it holds and `about` the mark's tooltip.
/// Has a button that empties it and one that opens the rules; returns whether that was clicked.
pub fn advanced_search_field(ui: &mut Ui, text: &mut String, width: f32, id: &str, mark: SearchMark, about: &str) -> bool {
    let rect = search_box(ui, width, id);
    let at = |x: f32| Rect::from_center_size(pos2(x, rect.center().y), vec2(22.0, rect.height() - 4.0));
    let badge = at(rect.left() + 15.0);
    search_mark(ui.painter(), mark, badge.center());
    let said = ui.interact(badge, ui.scope_id().with((id, "mark")), Sense::hover());
    said.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, about));
    said.on_hover_text(about);
    let button = |r: Rect, g: Glyph, label: &str| {
        let label = crate::i18n::tr(label);
        let b = ui.interact(r, ui.scope_id().with((id, g as u8)), Sense::click());
        b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
        if b.hovered() || b.has_focus() {
            ui.painter().rect_filled(r, Theme::radius(), Theme::c().control_hover);
        }
        glyph(ui.painter(), g, r.center(), Theme::c().icon);
        b.on_hover_text(label).clicked()
    };
    let opened = button(at(rect.right() - 15.0), Glyph::Sliders, "Build a search from rules");
    let filled = !text.is_empty();
    if filled && button(at(rect.right() - 39.0), Glyph::Cross, "Clear the search") {
        text.clear();
    }
    search_text(ui, text, rect, rect.right() - if filled { 52.0 } else { 28.0 }, id, &crate::i18n::tr("Search..."));
    opened
}

/// A circle: empty, with a dot, or filled with a tick or a cross.
fn search_mark(p: &egui::Painter, mark: SearchMark, c: Pos2) {
    let line = |color: Color32, points: &[(f32, f32)]| {
        p.add(egui::Shape::line(points.iter().map(|(x, y)| c + vec2(*x, *y)).collect(), Stroke::new(1.6, color)));
    };
    let white = Theme::c().text_on_accent;
    match mark {
        SearchMark::Empty => _ = p.circle_stroke(c, 5.5, Stroke::new(1.3, Theme::c().text_prompt)),
        SearchMark::Text => {
            p.circle_stroke(c, 5.5, Stroke::new(1.3, Theme::accent()));
            p.circle_filled(c, 2.4, Theme::accent());
        }
        SearchMark::Rules => {
            p.circle_filled(c, 6.5, Theme::accent());
            line(white, &[(-3.0, 0.2), (-0.8, 2.4), (3.2, -2.2)]);
        }
        SearchMark::Wrong => {
            p.circle_filled(c, 6.5, Theme::c().danger);
            line(white, &[(-2.4, -2.4), (2.4, 2.4)]);
            line(white, &[(2.4, -2.4), (-2.4, 2.4)]);
        }
    }
}

/// The frame of a search field, which its text's focus lights up.
fn search_box(ui: &mut Ui, width: f32, id: &str) -> Rect {
    let (rect, _) = ui.allocate_exact_size(vec2(width, Theme::CONTROL_HEIGHT), Sense::hover());
    let focused = ui.memory(|m| m.has_focus(ui.scope_id().with(id)));
    ui.painter().rect_filled(rect, Theme::radius(), Theme::c().surface);
    let border = if focused { Stroke::new(1.5, Theme::accent()) } else { Stroke::new(1.0, Theme::c().control_border) };
    ui.painter().rect_stroke(rect, Theme::radius(), border, StrokeKind::Inside);
    rect
}

fn search_text(ui: &mut Ui, text: &mut String, rect: Rect, right: f32, id: &str, hint: &str) -> Response {
    let edit = egui::TextEdit::singleline(text)
        .id(ui.scope_id().with(id))
        .hint_text(egui::RichText::new(hint).color(Theme::c().text_prompt))
        .font(Theme::font(Theme::FONT))
        .frame(egui::Frame::NONE)
        .margin(egui::Margin::ZERO)
        .align(Align2::LEFT_CENTER);
    // In a child, so what follows goes by the whole field and not by the text in it.
    let inner = Rect::from_min_max(pos2(rect.left() + 28.0, rect.top() + 1.0), pos2(right, rect.bottom() - 1.0));
    ui.new_child(egui::UiBuilder::new().max_rect(inner)).put(inner, edit)
}

/// A vertical separator between control groups.
pub fn separator(ui: &mut Ui, height: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(9.0, height), Sense::hover());
    ui.painter().line_segment([pos2(r.center().x, r.top()), pos2(r.center().x, r.bottom())], Stroke::new(1.0, Theme::c().border));
}

/// A thin, round-ended horizontal progress bar with a label on it.
pub fn progress_bar(ui: &mut Ui, size: Vec2, fraction: f32, label: &str, track: Color32, bar: Color32, text: Color32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    paint_progress(ui.painter(), rect, fraction, label, Theme::FONT_SMALL, [track, bar, text]);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ProgressIndicator, true, label));
    resp
}

/// Paints a progress bar in `rect`: the track, the filled part and the label, in `colors`
/// (track, bar, text). Fully rounded ends; a bar shorter than it is tall is drawn as a dot.
pub fn paint_progress(p: &egui::Painter, rect: Rect, fraction: f32, label: &str, size: f32, colors: [Color32; 3]) {
    let [track, bar, text] = colors;
    p.rect_filled(rect, rect.height() / 2.0, track);
    if fraction > 0.0 {
        let inner = rect.shrink(2.0);
        let w = (inner.width() * fraction.clamp(0.0, 1.0)).max(inner.height());
        p.rect_filled(Rect::from_min_size(inner.min, vec2(w, inner.height())), inner.height() / 2.0, bar);
    }
    p.text(rect.center(), Align2::CENTER_CENTER, label, Theme::font(size), text);
}

/// A table header's background: the header colour with a faint rule under it.
pub fn header_background(p: &egui::Painter, rect: Rect) {
    p.rect_filled(rect, 0.0, Theme::c().header);
    row_rule(p, rect);
}

/// One header cell: its name (in bold when the table is sorted by it), aligned like the column's
/// values, with room for a sort arrow if it has one, and a short faint divider on its right.
pub fn header_cell(p: &egui::Painter, rect: Rect, label: &str, numeric: bool, sorted: bool, arrow: bool) {
    let inner = rect.shrink2(vec2(Theme::CELL_PAD - 3.0, 0.0));
    let color = Theme::c().text;
    let font = if sorted { Theme::bold(Theme::FONT) } else { Theme::font(Theme::FONT) };
    let clip = p.with_clip_rect(inner);
    // The arrow is on the side away from the text.
    let room = inner.width() - if arrow { 14.0 } else { 0.0 };
    // A heading of several lines says where they break.
    let label = label.split('\n').map(|l| elide_in(&clip, l.to_string(), room.max(0.0), &font)).collect::<Vec<_>>().join("\n");
    let (x, side) = if numeric { (inner.right(), Align2::RIGHT_CENTER) } else { (inner.left(), Align2::LEFT_CENTER) };
    let halign = side.x();
    let text = clip.layout_job(egui::text::LayoutJob { halign, ..egui::text::LayoutJob::simple(label, font, color, f32::INFINITY) });
    clip.galley(pos2(x, inner.center().y - text.size().y / 2.0), text, color);
    let x = rect.right() - 0.5;
    p.line_segment([pos2(x, rect.top() + 7.0), pos2(x, rect.bottom() - 7.0)], Stroke::new(1.0, Theme::c().border_faint));
}

/// The faint rule under a table or tree row.
pub fn row_rule(p: &egui::Painter, rect: Rect) {
    p.line_segment([pos2(rect.left(), rect.bottom() - 0.5), pos2(rect.right(), rect.bottom() - 0.5)], Stroke::new(1.0, Theme::c().cell_border));
}

/// A centred grey message on white, for empty or unsupported views.
pub fn placeholder(ui: &mut Ui, text: &str) {
    let rect = ui.available_rect_before_wrap();
    ui.painter().rect_filled(rect, 0.0, Theme::c().surface);
    let mut job = egui::text::LayoutJob::simple(text.into(), Theme::font(Theme::FONT_EMPTY), Theme::c().placeholder_text, (rect.width() - 48.0).max(0.0));
    job.halign = egui::Align::Center;
    let lines = ui.painter().layout_job(job);
    ui.painter().galley(pos2(rect.center().x, rect.center().y - lines.size().y / 2.0), lines, Theme::c().placeholder_text);
    // Painted, so named for assistive technology.
    ui.allocate_rect(rect, Sense::hover()).widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
}

#[cfg(test)]
mod tests {
    use super::{RowSelection, TableEvents};

    #[test]
    fn the_overflow_button_is_named() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let rest = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(300.0, 40.0));
        let input = egui::RawInput { screen_rect: Some(rest), ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| {
            super::overflow_button(ui, rest, true, "tabs");
        });
        out.textures_delta.clear();
        let tree = out.platform_output.accesskit_update.expect("an accessibility tree");
        let name = crate::i18n::tr("All tabs");
        assert!(tree.nodes.iter().any(|(_, n)| n.label() == Some(name.as_str())), "{name}");
    }

    fn click(row: usize, shift: bool, command: bool) -> TableEvents {
        TableEvents { clicked_row: Some(row), modifiers: egui::Modifiers { shift, command, ..Default::default() }, ..Default::default() }
    }

    /// Draws a table of three 100 pt columns once for each list of events.
    fn played(frames: Vec<Vec<egui::Event>>) -> Vec<TableEvents> {
        let ctx = egui::Context::default();
        // The fonts are there from the second frame on.
        ctx.run_ui(egui::RawInput::default(), |ui| crate::theme::Theme::apply(ui.ctx())).textures_delta.clear();
        let mut state = super::TableState { widths: vec![100.0; 3], ..Default::default() };
        let mut out = Vec::new();
        for events in frames {
            let input =
                egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(600.0, 300.0))), events, ..Default::default() };
            let mut frame = ctx.run_ui(input, |ui| {
                let table = super::DataTable {
                    id: "t",
                    name: "t",
                    headers: &["A".into(), "B".into(), "C".into()],
                    numeric: &[false; 3],
                    rows: 5,
                    selected: None,
                    marked: None,
                    row_numbers: false,
                    chooser: true,
                    empty: None,
                    tree: None,
                    marks: None,
                };
                out.push(table.show(ui, &mut state, |_, _| String::new()));
            });
            frame.textures_delta.clear();
        }
        out
    }

    #[test]
    fn a_heading_sorts_when_clicked_and_moves_when_dragged() {
        use egui::{Event, PointerButton, pos2};
        let at = |x: f32| pos2(x, 10.0);
        let button = |x: f32, pressed: bool| Event::PointerButton { pos: at(x), button: PointerButton::Primary, pressed, modifiers: Default::default() };
        let to = |x: f32| Event::PointerMoved(at(x));
        let drag = |from: f32, end: f32| {
            let frames = vec![vec![], vec![to(from)], vec![button(from, true)], vec![to((from + end) / 2.0)], vec![to(end)], vec![button(end, false)], vec![]];
            played(frames).iter().fold((None, None), |(m, s), e| (m.or(e.moved_column), s.or(e.sort_column)))
        };
        assert_eq!(drag(150.0, 150.0), (None, Some(1)), "a click");
        assert_eq!(drag(50.0, 270.0), (Some((0, 3)), None), "past the last one's middle");
        assert_eq!(drag(250.0, 120.0), (Some((2, 1)), None));
        assert_eq!(drag(50.0, 140.0), (None, None), "dropped where it was");
        let plus = played(vec![vec![], vec![to(575.0)], vec![button(575.0, true)], vec![button(575.0, false)]]);
        assert!(plus.iter().any(|e| e.chooser.as_ref().is_some_and(egui::Response::clicked)));
        assert!(plus.iter().all(|e| e.sort_column.is_none()));
    }

    #[test]
    fn a_headings_menu_sends_its_column_to_an_end() {
        use egui::{Event, PointerButton, pos2};
        let button =
            |x: f32, y: f32, button: PointerButton, pressed: bool| Event::PointerButton { pos: pos2(x, y), button, pressed, modifiers: Default::default() };
        // Opens the menu of the column at `x`, then clicks in it at `y`.
        let pick = |x: f32, y: f32| {
            let (second, first) = (PointerButton::Secondary, PointerButton::Primary);
            let at = Event::PointerMoved(pos2(x + 20.0, y));
            let open = vec![vec![], vec![Event::PointerMoved(pos2(x, 10.0))], vec![button(x, 10.0, second, true)], vec![button(x, 10.0, second, false)]];
            let click = vec![vec![], vec![at], vec![button(x + 20.0, y, first, true)], vec![button(x + 20.0, y, first, false)], vec![]];
            let events = played(open.into_iter().chain(click).collect());
            assert!(events.iter().all(|e| e.sort_column.is_none()), "the menu doesn't sort");
            events.iter().find_map(|e| e.moved_column)
        };
        let moves = |x: f32| -> std::collections::BTreeSet<(usize, usize)> { (14..100).step_by(6).filter_map(|y| pick(x, y as f32)).collect() };
        assert_eq!(moves(150.0), [(1, 0), (1, 3)].into());
        assert_eq!(moves(50.0), [(0, 3)].into(), "the first one is at the start");
        assert_eq!(moves(250.0), [(2, 0)].into(), "the last one is at the end");
    }

    #[test]
    fn tags_without_room_are_counted() {
        let tags = ["News", "Shop", "Guides"].map(|n| (n.to_string(), egui::Color32::BLUE));
        let drawn = |width: f32, n: usize| -> Vec<String> {
            let ctx = egui::Context::default();
            ctx.run_ui(egui::RawInput::default(), |ui| crate::theme::Theme::apply(ui.ctx())).textures_delta.clear();
            let cell = egui::Rect::from_min_size(egui::pos2(10.0, 10.0), egui::vec2(width, 20.0));
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| super::cell_tags(ui.painter(), cell, &tags[..n]));
            out.textures_delta.clear();
            let texts = out.shapes.iter().filter_map(|s| if let egui::Shape::Text(t) = &s.shape { Some(t) } else { None });
            texts.filter(|t| t.pos.x < cell.right()).map(|t| t.galley.text().to_string()).collect()
        };
        assert_eq!(drawn(400.0, 3), ["News", "Shop", "Guides"]);
        assert_eq!(drawn(90.0, 3), ["News", "+2"]);
        assert_eq!(drawn(10.0, 3), ["+3"]);
        assert_eq!(drawn(10.0, 1).len(), 1);
    }

    #[test]
    fn widths_and_the_sort_stay_with_their_columns() {
        let names = |n: &[&str]| n.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let mut t = super::TableState::default();
        t.follow(&names(&["Address", "Title 1", "Status"]), &[500.0, 400.0, 100.0]);
        t.widths[2] = 80.0;
        t.sort = Some((2, false));
        t.follow(&names(&["Address", "Title 1", "Title 2", "Status"]), &[500.0, 400.0, 400.0, 100.0]);
        assert_eq!((t.widths.as_slice(), t.sort), ([500.0, 400.0, 400.0, 80.0].as_slice(), Some((3, false))));
        t.follow(&names(&["Address", "Hash"]), &[500.0, 250.0]);
        assert_eq!((t.widths.as_slice(), t.sort), ([500.0, 250.0].as_slice(), None), "nothing to sort by any more");
    }

    #[test]
    fn rows_sort_by_value_and_equal_ones_keep_their_order() {
        let sorted = |cells: &[&str], up: bool| {
            let mut rows: Vec<(usize, &str)> = cells.iter().copied().enumerate().collect();
            super::sort_by_column(&mut rows, Some((0, up)), |r, _| r.1.to_string());
            rows.into_iter().map(|r| r.0).collect::<Vec<_>>()
        };
        assert_eq!(sorted(&["10", "9", "-1", "5a", "nan", "Inf", "info"], true), [2, 1, 0, 3, 5, 6, 4]);
        assert_eq!(sorted(&["12,50%", "3.25%", "100%"], true), [1, 0, 2]);
        assert_eq!(sorted(&["a", "b", "A"], false), [1, 0, 2]);
        assert_eq!(sorted(&["2", "", "a"], true), [1, 0, 2]);
        assert_eq!(sorted(&["2", "", "10"], false), [2, 0, 1], "the biggest first, nothing last");
    }

    #[test]
    fn a_clicked_heading_outlasts_the_usual_sort() {
        let mut t = super::TableState::default();
        t.open_sorted(Some((1, false)));
        assert_eq!(t.sort, Some((1, false)));
        t.open_sorted(None);
        assert_eq!(t.sort, None, "it goes with its filter");
        t.sort = Some((2, true));
        t.open_sorted(Some((1, false)));
        assert_eq!(t.sort, Some((2, true)));
    }

    #[test]
    fn eliding_keeps_a_flag_together() {
        // Each scalar is one unit wide, so a cut between the flag's two halves would fit where the
        // whole flag does not. The default test font draws both halves at the same width.
        let width = |s: &str| s.chars().count() as f32;
        let text = "🇹🇷 Türkiye";
        let mut saw_cut = false;
        let mut max_w = width("...");
        while max_w < width(text) {
            let cut = super::elide_with(text.to_owned(), max_w, width);
            if cut != text {
                saw_cut = true;
                assert!(cut.ends_with("..."), "{cut}");
                let shown = cut.trim_end_matches('.');
                let flags = shown.chars().filter(|c| ('\u{1F1E6}'..='\u{1F1FF}').contains(c)).count();
                assert_ne!(flags, 1, "a lone regional indicator before the ellipsis at width {max_w}: {cut}");
            }
            max_w += 1.0;
        }
        assert!(saw_cut, "the flag title was never cut");
    }

    #[test]
    fn only_web_addresses_are_opened() {
        use super::is_web;
        assert!(is_web("https://a.test/") && is_web("HTTP://a.test"));
        assert!(!["file:///etc/passwd", "javascript:alert(1)", "ms-settings:", "/x", ""].into_iter().any(is_web));
    }

    #[test]
    fn shift_selects_a_range_from_the_anchor_and_command_toggles_one_row() {
        let mut s = RowSelection::default();
        s.apply(&click(2, false, false), 10);
        s.apply(&click(5, true, false), 10);
        assert_eq!(s.rows.iter().copied().collect::<Vec<_>>(), [2, 3, 4, 5]);
        s.apply(&click(8, false, true), 10);
        assert!(s.rows.contains(&8) && s.rows.len() == 5);
        s.apply(&click(3, false, true), 10);
        assert!(!s.rows.contains(&3), "a second command-click takes the row away");
        s.apply(&click(1, false, false), 10);
        assert_eq!(s.rows.len(), 1, "a plain click starts over");
    }

    #[test]
    fn a_right_click_keeps_the_selection_it_falls_in() {
        let mut s = RowSelection::default();
        s.apply(&click(0, false, false), 10);
        s.apply(&click(3, true, false), 10);
        s.apply(&TableEvents { secondary_row: Some(2), ..Default::default() }, 10);
        assert_eq!(s.rows.len(), 4, "inside the selection: the menu acts on all of it");
        s.apply(&TableEvents { secondary_row: Some(7), ..Default::default() }, 10);
        assert_eq!(s.rows.iter().copied().collect::<Vec<_>>(), [7]);
    }
}
