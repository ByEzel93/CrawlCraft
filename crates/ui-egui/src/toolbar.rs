//! The dark top bar: the app mark, the address field, scope, Start/Pause/Resume, Clear, the crawl
//! progress box and the product name. Positions and sizes follow DESIGN.md.

use egui::{Align2, Color32, Rect, Sense, Stroke, Ui, pos2, vec2};

use crate::Shell;
use crate::i18n::tr;
use crate::list_mode;
use crate::theme::Theme;
use crate::widgets::{BarColors, Glyph, bar_button, glyph, progress_bar, triangle_down};
use crawlcraft_core::Scope;
use crawlcraft_engine::{Command, CrawlMode, SpiderState};

/// Our own mark: the app icon (the engraved toad on its green tile) and the two-tone product name.
fn mark(ui: &mut Ui, rect: Rect) {
    let tile = Rect::from_center_size(pos2(rect.left() + 14.0, rect.center().y), vec2(Theme::LOGO_SIZE, Theme::LOGO_SIZE));
    if let Some(tex) = app_icon(ui.ctx()) {
        ui.painter().image(tex.id(), tile, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    } else {
        ui.painter().rect_filled(tile, Theme::radius(), Theme::accent());
    }
    let p = ui.painter();
    let r = p.text(pos2(tile.right() + 7.0, rect.center().y), Align2::LEFT_CENTER, "Crawl", Theme::font(24.0), Color32::WHITE);
    p.text(pos2(r.right(), rect.center().y), Align2::LEFT_CENTER, "Craft", Theme::font(24.0), Theme::accent());
}

/// The app icon as a texture, decoded once and kept in the context.
pub(crate) fn app_icon(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let key = egui::Id::unique("crawlcraft_app_icon");
    if let Some(t) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(key)) {
        return Some(t);
    }
    let bytes = include_bytes!("../../../assets/app-icon/hicolor/128x128/apps/crawlcraft.png");
    let img = image::load_from_memory_with_format(bytes, image::ImageFormat::Png).ok()?.into_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let tex = ctx.load_texture("crawlcraft_app_icon", egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw()), egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(key, tex.clone()));
    Some(tex)
}

// Fixed widths right of the address field (DESIGN.md).
const SCOPE_W: f32 = 196.5;
const START_W: f32 = 75.0;
const CLEAR_W: f32 = 88.0;
const PROGRESS_W: f32 = 269.5;
/// The least room for the progress box, so that its words fit.
const PROGRESS_MIN: f32 = 130.0;
const NAME_W: f32 = 123.5;
const FIELD_X: f32 = 231.5;
const FIELD_MIN: f32 = 160.0;
/// What stands between the address field and the progress box.
const CONTROLS_W: f32 = 4.0 + SCOPE_W + 4.5 + START_W + 10.0 + CLEAR_W + 10.0;
/// List mode: where Upload starts, and the wider Start button beside it.
const LIST_X: f32 = 431.5;
const LIST_START_W: f32 = 95.5;

pub fn show(shell: &mut Shell, ui: &mut Ui) {
    let bar = ui.max_rect();
    let h = Theme::TOOLBAR_CONTROL_HEIGHT;
    let top = bar.top() + (Theme::TOOLBAR_HEIGHT - h) / 2.0;
    mark(ui, Rect::from_min_size(pos2(bar.left() + 12.0, top), vec2(200.0, h)));
    // List and SERP mode have an upload where the address field is.
    let list = shell.mode != CrawlMode::Spider && !shell.compare.on;
    let compare = shell.compare.on;
    let keywords = shell.keywords.on;
    // In a narrow window the progress box has the product name's place.
    let named = bar.width() >= FIELD_X + FIELD_MIN + CONTROLS_W + PROGRESS_MIN + NAME_W;
    let end = bar.right() - if named { NAME_W } else { 12.0 };
    let left = if compare || keywords {
        bar.left() + FIELD_X
    } else if list {
        bar.left() + LIST_X
    } else {
        let field_w = (bar.width() - FIELD_X - CONTROLS_W - PROGRESS_W - NAME_W).max(FIELD_MIN);
        let field = Rect::from_min_size(pos2(bar.left() + FIELD_X, top), vec2(field_w, h));
        url_field(shell, ui, field);
        field.right() + 4.0
    };
    let mut child = ui.new_child(
        egui::UiBuilder::new().max_rect(Rect::from_min_max(pos2(left, top), pos2(bar.right(), top + h))).layout(egui::Layout::left_to_right(egui::Align::Min)),
    );
    let ui = &mut child;
    ui.spacing_mut().item_spacing.x = 0.0;
    if compare {
        crate::compare::bar(shell, ui, end - 10.0 - PROGRESS_MIN);
    } else if keywords {
        crate::keyword_mode::bar(shell, ui, end - 10.0 - PROGRESS_MIN);
    } else {
        crawl_controls(shell, ui, list);
    }
    ui.add_space(10.0);
    let (frac, label) = match (compare, keywords) {
        (true, _) => shell.compare.progress(),
        (_, true) => crate::keyword_mode::progress(shell),
        _ => progress(shell),
    };
    // What wider buttons take comes off the progress bar.
    let progress_w = (end - ui.cursor().left()).clamp(60.0, PROGRESS_W);
    progress_bar(ui, vec2(progress_w, h), frac, &label, Theme::c().toolbar_control, Theme::accent(), Color32::WHITE);
    if !named {
        return;
    }
    let name = Rect::from_min_size(pos2(bar.right() - NAME_W, top), vec2(NAME_W, h));
    let painter = ui.painter();
    let r = painter.text(pos2(name.left() + 22.0, name.center().y), Align2::LEFT_CENTER, "SEO", Theme::font(Theme::FONT_TOOLBAR + 1.0), Theme::accent());
    painter.text(pos2(r.right() + 4.0, name.center().y), Align2::LEFT_CENTER, "Crawler", Theme::font(Theme::FONT_TOOLBAR + 1.0), Color32::WHITE);
}

/// The progress box: how far the crawl is, and the words in it.
fn progress(shell: &Shell) -> (f32, String) {
    let p = shell.session.progress();
    if p.total == 0 {
        return (0.0, tr("Crawl"));
    }
    (p.percent() / 100.0, tr(&format!("Crawl {:.0}%", p.percent())))
}

/// What starts, pauses and clears a crawl, with the list's own buttons before it in list mode.
fn crawl_controls(shell: &mut Shell, ui: &mut Ui, list: bool) {
    let state = shell.state();
    let serp = crate::serp_mode::on(shell);
    if serp {
        crate::serp_mode::upload_button(shell, ui);
        ui.add_space(36.0);
    } else if list {
        // Upload and the order-keeping Export stand where the address field is (DESIGN.md).
        list_mode::upload_button(shell, ui);
        ui.add_space(10.5);
        list_mode::export_button(shell, ui);
        ui.add_space(36.0);
    } else {
        scope_dropdown(shell, ui);
        ui.add_space(4.5);
    }
    let (label, g, cmd) = match state {
        SpiderState::Idle => (tr("Start"), Glyph::Play, None),
        SpiderState::Active => (tr("Pause"), Glyph::Pause, Some(Command::Pause)),
        SpiderState::Paused => (tr("Resume"), Glyph::Play, Some(Command::Resume)),
    };
    let can_start = state != SpiderState::Idle
        || if serp {
            shell.serp_source.is_some()
        } else if list {
            shell.list_source.is_some()
        } else {
            !shell.url_input.trim().is_empty()
        };
    let start = bar_button(
        ui,
        &label,
        if list { LIST_START_W } else { START_W },
        BarColors { fill: Theme::accent(), hover: Theme::accent_light(), text: Color32::WHITE },
        Some(g),
        true,
    );
    if start.clicked() && can_start {
        match cmd {
            Some(c) => shell.run(c),
            None => shell.start(),
        }
    }
    ui.add_space(10.0);
    let has_data = shell.session.progress().total > 0;
    let clear_ok = has_data && state != SpiderState::Active;
    let (fill, text) = if clear_ok { (Theme::c().toolbar_control, Color32::WHITE) } else { (Theme::c().toolbar_disabled, Theme::c().toolbar_disabled_text) };
    if bar_button(ui, &tr("Clear"), CLEAR_W, BarColors { fill, hover: Theme::c().toolbar_control_hover, text }, Some(Glyph::Eraser), clear_ok).clicked() {
        shell.run(Command::Clear);
    }
}

/// A closed drop-down list in the top bar. `name` is what screen readers call it.
pub(crate) fn bar_list(ui: &mut Ui, width: f32, mark: Option<Glyph>, shown: &str, name: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, Theme::TOOLBAR_CONTROL_HEIGHT), Sense::click());
    let fill = if resp.hovered() { Theme::c().toolbar_control_hover } else { Theme::c().toolbar_control };
    let p = ui.painter();
    p.rect_filled(rect, 0.0, fill);
    let mut x = rect.left() + 12.0;
    if let Some(g) = mark {
        glyph(p, g, pos2(rect.left() + 18.0, rect.center().y), Color32::WHITE);
        x = rect.left() + 36.0;
    }
    p.text(pos2(x, rect.center().y), Align2::LEFT_CENTER, shown, Theme::font(Theme::FONT_TOOLBAR), Color32::WHITE);
    triangle_down(p, pos2(rect.right() - 16.0, rect.center().y), 6.0, Color32::WHITE);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, if name == shown { shown.to_string() } else { format!("{name} {shown}") }));
    resp
}

fn scope_dropdown(shell: &mut Shell, ui: &mut Ui) {
    let scope = shell.scope();
    let label = tr(scope.label());
    let resp = bar_list(ui, SCOPE_W, Some(Glyph::Scope), &label, &label);
    crate::widgets::dropdown(&resp, |ui| {
        for s in Scope::ALL {
            if crate::widgets::dropdown_item(ui, s == scope, &tr(s.label()), None).clicked() {
                shell.run(Command::SetScope(s));
            }
        }
    });
}

/// The arrow at the right of the address field: opens, under the field and as wide as it, the
/// start URLs crawled before (newest first). Picking one puts it in the field; each has a button
/// to forget it, and the last line forgets them all. Up, Down and Enter work too; Escape or a
/// click elsewhere closes it.
fn history(shell: &mut Shell, ui: &mut Ui, arrow: Rect, field: Rect, id: egui::Id) {
    let open_id = id.with("history_open");
    let hot_id = id.with("history_hot");
    let mut open = ui.data(|d| d.get_temp::<bool>(open_id).unwrap_or(false));
    let resp = ui.interact(arrow, id.with("history"), Sense::click());
    let colour = if open {
        Theme::accent()
    } else if resp.hovered() {
        Color32::WHITE
    } else {
        Color32::from_rgb(0xee, 0xee, 0xee)
    };
    triangle_down(ui.painter(), arrow.center(), 5.5, colour);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, tr("Recent URLs")));
    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        open = !open;
        ui.data_mut(|d| d.insert_temp(hot_id, None::<usize>));
    }
    if !open {
        ui.data_mut(|d| d.insert_temp(open_id, false));
        return;
    }
    let urls = crate::recent::items(crate::recent::List::StartUrls);
    let row_h = Theme::TOOLBAR_CONTROL_HEIGHT - 2.0;
    // The keyboard's line: one per URL, then Clear All.
    let lines = urls.len() + 1;
    let mut hot: Option<usize> = ui.data(|d| d.get_temp(hot_id).unwrap_or(None));
    // Taken from the field while the list is open, so Enter picks a line instead of starting.
    let (down, up, escape) = ui.input_mut(|i| {
        (
            i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
            i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
            i.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
        )
    });
    let enter = hot.is_some() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
    if down {
        hot = Some(hot.map_or(0, |h| (h + 1).min(lines - 1)));
    }
    if up {
        hot = Some(hot.map_or(0, |h| h.saturating_sub(1)));
    }
    let mut pick: Option<String> = None;
    let mut forget: Option<String> = None;
    let mut clear_all = false;
    let area = egui::Area::new(id.with("history_list")).order(egui::Order::Foreground).fixed_pos(pos2(field.left(), field.bottom())).show(ui.ctx(), |ui| {
        let width = field.width();
        let height = row_h * lines as f32;
        let (frame, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        let p = ui.painter();
        // Square at the top, where it meets the field; rounded below.
        let corners = egui::CornerRadius { nw: 0, ne: 0, sw: Theme::RADIUS, se: Theme::RADIUS };
        p.rect_filled(frame, corners, Theme::c().toolbar_field_focused);
        p.rect_stroke(
            frame,
            egui::CornerRadius { nw: 0, ne: 0, sw: Theme::RADIUS, se: Theme::RADIUS },
            Stroke::new(1.0, Theme::accent()),
            egui::StrokeKind::Inside,
        );
        let font = Theme::font(Theme::FONT_URL);
        for (i, url) in urls.iter().enumerate() {
            let row = Rect::from_min_size(pos2(frame.left(), frame.top() + row_h * i as f32), vec2(width, row_h));
            let x = Rect::from_center_size(pos2(row.right() - 24.0, row.center().y), vec2(22.0, 22.0));
            let r = ui.interact(row, id.with(("history_row", i)), Sense::click());
            let xr = ui.interact(x, id.with(("history_forget", i)), Sense::click());
            if r.hovered() || xr.hovered() {
                hot = Some(i);
            }
            let lit = hot == Some(i);
            if lit {
                ui.painter().rect_filled(row.shrink2(vec2(1.0, 0.0)), 0.0, Theme::accent());
            }
            ui.painter().with_clip_rect(Rect::from_min_max(row.min, pos2(x.left() - 6.0, row.max.y))).text(
                pos2(row.left() + 12.0, row.center().y),
                Align2::LEFT_CENTER,
                url,
                font.clone(),
                Color32::WHITE,
            );
            glyph(ui.painter(), Glyph::Cross, x.center(), if xr.hovered() || lit { Color32::WHITE } else { Theme::c().toolbar_prompt });
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, url));
            let forget_name = format!("{} {url}", tr("Remove from history:"));
            xr.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &forget_name));
            if xr.clicked() {
                forget = Some(url.clone());
            } else if r.clicked() {
                pick = Some(url.clone());
            }
        }
        let row = Rect::from_min_size(pos2(frame.left(), frame.top() + row_h * urls.len() as f32), vec2(width, row_h));
        let label = if urls.is_empty() { tr("No recent URLs") } else { format!("<{}>", tr("Clear All")) };
        let r = ui.interact(row, id.with("history_clear"), if urls.is_empty() { Sense::hover() } else { Sense::click() });
        if r.hovered() && !urls.is_empty() {
            hot = Some(urls.len());
        }
        if hot == Some(urls.len()) && !urls.is_empty() {
            ui.painter().rect_filled(row.shrink2(vec2(1.0, 0.0)), 0.0, Theme::accent());
        }
        ui.painter().text(
            pos2(row.left() + 12.0, row.center().y),
            Align2::LEFT_CENTER,
            &label,
            font,
            if urls.is_empty() { Theme::c().toolbar_prompt } else { Color32::WHITE },
        );
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, !urls.is_empty(), &label));
        if r.clicked() {
            clear_all = true;
        }
    });
    if enter {
        match hot {
            Some(h) if h < urls.len() => pick = urls.get(h).cloned(),
            Some(_) if !urls.is_empty() => clear_all = true,
            _ => {}
        }
    }
    // A click outside the list and the arrow closes it.
    let clicked_outside =
        ui.input(|i| i.pointer.any_click()) && ui.input(|i| i.pointer.interact_pos()).is_some_and(|p| !area.response.rect.contains(p) && !arrow.contains(p));
    if let Some(url) = pick {
        shell.url_input = url;
        open = false;
    }
    if let Some(url) = forget {
        crate::recent::remove(crate::recent::List::StartUrls, &url);
    }
    if clear_all {
        crate::recent::clear(crate::recent::List::StartUrls);
        open = false;
    }
    if escape || clicked_outside {
        open = false;
    }
    ui.data_mut(|d| {
        d.insert_temp(open_id, open);
        d.insert_temp(hot_id, hot);
    });
}

fn url_field(shell: &mut Shell, ui: &mut Ui, rect: Rect) {
    let id = ui.scope_id().with("url");
    let focused = ui.memory(|m| m.has_focus(id));
    let fill = if focused { Theme::c().toolbar_field_focused } else { Theme::c().toolbar_field };
    ui.painter().rect_filled(rect, Theme::radius(), fill);
    if focused {
        ui.painter().rect_stroke(rect, Theme::radius(), Stroke::new(1.5, Theme::accent()), egui::StrokeKind::Inside);
    }
    let gc = if focused { Color32::WHITE } else { Theme::c().toolbar_prompt };
    glyph(ui.painter(), Glyph::Globe, pos2(rect.left() + 15.5, rect.center().y), gc);
    // Clear-text button and the history drop-down at the right end.
    let clear = Rect::from_center_size(pos2(rect.right() - 41.0, rect.center().y), vec2(20.0, 20.0));
    let cr = ui.interact(clear, id.with("clear"), Sense::click());
    glyph(ui.painter(), Glyph::Cross, clear.center(), if cr.hovered() { Color32::WHITE } else { Color32::from_rgb(0xee, 0xee, 0xee) });
    cr.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Clear address")));
    if cr.clicked() {
        shell.url_input.clear();
    }
    history(shell, ui, Rect::from_center_size(pos2(rect.right() - 16.0, rect.center().y), vec2(26.0, rect.height() - 6.0)), rect, id);
    let edit_rect = Rect::from_min_max(pos2(rect.left() + 32.0, rect.top() + 3.0), pos2(clear.left() - 4.0, rect.bottom() - 3.0));
    let edit = egui::TextEdit::singleline(&mut shell.url_input)
        .id(id)
        .hint_text(egui::RichText::new(tr("Enter URL to spider")).color(Theme::c().toolbar_prompt))
        .font(Theme::font(Theme::FONT_URL))
        .text_color(Color32::WHITE)
        .frame(egui::Frame::NONE)
        .margin(egui::Margin::ZERO)
        .align(Align2::LEFT_CENTER);
    let resp = ui.put(edit_rect, edit);
    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && shell.state() == SpiderState::Idle && !shell.url_input.trim().is_empty() {
        let url = shell.url_input.clone();
        shell.run(Command::Start(url));
    }
}
