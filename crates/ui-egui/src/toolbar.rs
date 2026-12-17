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
fn app_icon(ctx: &egui::Context) -> Option<egui::TextureHandle> {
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
const NAME_W: f32 = 123.5;
const FIELD_X: f32 = 231.5;
/// List mode: where Upload starts, and the wider Start button beside it.
const LIST_X: f32 = 431.5;
const LIST_START_W: f32 = 95.5;

pub fn show(shell: &mut Shell, ui: &mut Ui) {
    let state = shell.state();
    let bar = ui.max_rect();
    let h = Theme::TOOLBAR_CONTROL_HEIGHT;
    let top = bar.top() + (Theme::TOOLBAR_HEIGHT - h) / 2.0;
    mark(ui, Rect::from_min_size(pos2(bar.left() + 12.0, top), vec2(200.0, h)));
    let list = shell.mode == CrawlMode::List;
    let left = if list {
        bar.left() + LIST_X
    } else {
        let right_part = 4.0 + SCOPE_W + 4.5 + START_W + 10.0 + CLEAR_W + 10.0 + PROGRESS_W + NAME_W;
        let field_w = (bar.width() - FIELD_X - right_part).max(160.0);
        let field = Rect::from_min_size(pos2(bar.left() + FIELD_X, top), vec2(field_w, h));
        url_field(shell, ui, field);
        field.right() + 4.0
    };
    let mut child = ui.new_child(
        egui::UiBuilder::new().max_rect(Rect::from_min_max(pos2(left, top), pos2(bar.right(), top + h))).layout(egui::Layout::left_to_right(egui::Align::Min)),
    );
    let ui = &mut child;
    ui.spacing_mut().item_spacing.x = 0.0;
    if list {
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
    let can_start = state != SpiderState::Idle || if list { shell.list_source.is_some() } else { !shell.url_input.trim().is_empty() };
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
    ui.add_space(10.0);
    let p = shell.session.progress();
    let frac = if p.total == 0 { 0.0 } else { p.percent() / 100.0 };
    let label = if p.total == 0 { tr("Crawl") } else { tr(&format!("Crawl {:.0}%", p.percent())) };
    progress_bar(ui, vec2(PROGRESS_W, h), frac, &label, Theme::c().toolbar_control, Theme::accent(), Color32::WHITE);
    let name = Rect::from_min_size(pos2(bar.right() - NAME_W, top), vec2(NAME_W, h));
    let painter = ui.painter();
    let r = painter.text(pos2(name.left() + 22.0, name.center().y), Align2::LEFT_CENTER, "SEO", Theme::font(Theme::FONT_TOOLBAR + 1.0), Theme::accent());
    painter.text(pos2(r.right() + 4.0, name.center().y), Align2::LEFT_CENTER, "Crawler", Theme::font(Theme::FONT_TOOLBAR + 1.0), Color32::WHITE);
}

fn scope_dropdown(shell: &mut Shell, ui: &mut Ui) {
    let scope = shell.scope();
    let label = tr(scope.label());
    let (rect, resp) = ui.allocate_exact_size(vec2(SCOPE_W, Theme::TOOLBAR_CONTROL_HEIGHT), Sense::click());
    let fill = if resp.hovered() { Theme::c().toolbar_control_hover } else { Theme::c().toolbar_control };
    let p = ui.painter();
    p.rect_filled(rect, 0.0, fill);
    glyph(p, Glyph::Scope, pos2(rect.left() + 18.0, rect.center().y), Color32::WHITE);
    p.text(pos2(rect.left() + 36.0, rect.center().y), Align2::LEFT_CENTER, &label, Theme::font(Theme::FONT_TOOLBAR), Color32::WHITE);
    triangle_down(p, pos2(rect.right() - 16.0, rect.center().y), 6.0, Color32::WHITE);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, &label));
    crate::widgets::dropdown(&resp, |ui| {
        for s in Scope::ALL {
            if crate::widgets::dropdown_item(ui, s == scope, &tr(s.label()), None).clicked() {
                shell.run(Command::SetScope(s));
            }
        }
    });
}

/// The arrow at the right of the address field: a list of the start URLs crawled before (newest
/// first); picking one puts it in the field.
fn history(shell: &mut Shell, ui: &mut Ui, rect: Rect, id: egui::Id) {
    let resp = ui.interact(rect, id.with("history"), Sense::click());
    let colour = if resp.hovered() { Color32::WHITE } else { Color32::from_rgb(0xee, 0xee, 0xee) };
    triangle_down(ui.painter(), rect.center(), 5.5, colour);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, tr("Recent URLs")));
    let urls = crate::recent::items(crate::recent::List::StartUrls);
    egui::Popup::menu(&resp.on_hover_cursor(egui::CursorIcon::PointingHand)).width(rect.width().max(360.0)).show(|ui| {
        if urls.is_empty() {
            ui.add_enabled(false, egui::Button::new(tr("No recent URLs")));
            return;
        }
        for url in &urls {
            if ui.selectable_label(*url == shell.url_input, url).clicked() {
                shell.url_input = url.clone();
            }
        }
        ui.separator();
        if ui.button(tr("Clear History")).clicked() {
            crate::recent::clear(crate::recent::List::StartUrls);
        }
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
    history(shell, ui, Rect::from_center_size(pos2(rect.right() - 16.0, rect.center().y), vec2(26.0, rect.height() - 6.0)), id);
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
    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && shell.state() == SpiderState::Idle {
        let url = shell.url_input.clone();
        shell.run(Command::Start(url));
    }
}
