//! The API tab on the right: every API with how far its requests are, its errors and whether it is
//! connected, and the button that asks for the data.

use crate::Shell;
use crate::config_window::Page;
use crate::i18n::{problem, tr, tr_args};
use crate::theme::Theme;
use crate::widgets::{BarColors, Glyph, glyph};
use crawlcraft_core::CrawlConfig;
use crawlcraft_core::ai::Provider;
use crawlcraft_engine::Command;
use crawlcraft_engine::ai::connected;
use crawlcraft_engine::requests::Progress;
use egui::{Align2, Color32, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

const ROW: f32 = 82.0;
const PICTURE: f32 = 40.0;
const PAD: f32 = 8.0;
const GEAR: f32 = 24.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Api {
    Analytics,
    SearchConsole,
    PageSpeed,
    Majestic,
    Ahrefs,
    Moz,
    Ai(Provider),
}

impl Api {
    const ALL: [Api; 10] = [
        Api::Analytics,
        Api::SearchConsole,
        Api::PageSpeed,
        Api::Majestic,
        Api::Ahrefs,
        Api::Moz,
        Api::Ai(Provider::OpenAi),
        Api::Ai(Provider::Gemini),
        Api::Ai(Provider::Ollama),
        Api::Ai(Provider::Anthropic),
    ];

    fn label(self) -> &'static str {
        match self {
            Api::Analytics => "Google Analytics 4",
            Api::SearchConsole => "Google Search Console",
            Api::PageSpeed => "PageSpeed Insights",
            Api::Majestic => "Majestic",
            Api::Ahrefs => "Ahrefs",
            Api::Moz => "Moz",
            Api::Ai(p) => p.label(),
        }
    }

    fn progress(self, shell: &Shell) -> Progress {
        match self {
            Api::Analytics => shell.session.analytics_progress(),
            Api::SearchConsole => shell.session.search_console_progress(),
            Api::PageSpeed => shell.session.pagespeed_progress(),
            Api::Majestic => shell.session.majestic_progress(),
            Api::Ahrefs => shell.session.ahrefs_progress(),
            Api::Ai(p) => shell.session.ai_progress().into_iter().find(|(q, _)| *q == p).map(|(_, n)| n).unwrap_or_default(),
            _ => Progress::default(),
        }
    }

    /// Whether crawled pages are asked about, or why not; nothing for one this version doesn't have.
    fn connected(self, c: &CrawlConfig) -> Option<bool> {
        match self {
            Api::Analytics => Some(c.analytics.enabled && crawlcraft_engine::analytics::not_ready(c).is_none()),
            Api::SearchConsole => Some(c.search_console.enabled && crawlcraft_engine::search_console::not_ready(c).is_none()),
            Api::PageSpeed => Some(c.pagespeed.enabled && crawlcraft_engine::pagespeed::not_ready(c).is_none()),
            Api::Majestic => Some(c.majestic.enabled && crawlcraft_engine::majestic::not_ready(c).is_none()),
            Api::Ahrefs => Some(c.ahrefs.enabled && crawlcraft_engine::ahrefs::not_ready(c).is_none()),
            Api::Ai(p) => Some(connected(c, p)),
            _ => None,
        }
    }

    fn configure(self, shell: &mut Shell) {
        match self {
            Api::Analytics => crate::config_window::open(shell, Page::AnalyticsApi),
            Api::SearchConsole => crate::config_window::open(shell, Page::SearchConsoleApi),
            Api::PageSpeed => crate::config_window::open(shell, Page::PageSpeedApi),
            Api::Majestic => crate::config_window::open(shell, Page::MajesticApi),
            Api::Ai(p) => {
                crate::config_window::open(shell, Page::Ai);
                shell.config_ui.ai.show(p);
            }
            _ => {}
        }
    }
}

pub fn show(shell: &mut Shell, ui: &mut Ui) {
    egui::Panel::bottom("api_pane_bar").frame(egui::Frame::new().fill(Theme::c().base).inner_margin(6)).show(ui, |ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let ready = crate::menu::enabled(shell, crate::menu::MenuAction::RequestApiData);
            let fill = if ready { Theme::accent() } else { Theme::accent_alpha() };
            let colors = BarColors { fill, hover: Theme::accent().gamma_multiply(0.9), text: Theme::c().text_on_accent };
            let button = crate::widgets::bar_button(ui, &tr("Request API Data"), 0.0, colors, Some(Glyph::CloudDown), ready);
            if button.on_hover_text(tr("Asks the connected APIs about every crawled page that has no answer yet.")).clicked() {
                shell.request_api();
            }
        });
    });
    let config = shell.session.config();
    let mut configure = None;
    egui::ScrollArea::vertical().id_salt("api_pane").auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        for (i, api) in Api::ALL.into_iter().enumerate() {
            let fill = if i % 2 == 0 { Theme::c().surface } else { Theme::c().table_row_alt };
            if row(ui, api, &api.progress(shell), api.connected(&config), fill) {
                configure = Some(api);
            }
        }
    });
    if let Some(api) = configure {
        api.configure(shell);
    }
}

/// One API; returns whether its settings were asked for.
fn row(ui: &mut Ui, api: Api, p: &Progress, connected: Option<bool>, fill: Color32) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
    let there = connected.is_some();
    ui.painter().rect_filled(rect, 0.0, fill);
    let faded = if there { 1.0 } else { 0.45 };
    picture(&ui.painter().with_clip_rect(rect), api, pos2(rect.left() + PAD + PICTURE / 2.0, rect.center().y), faded);
    let body = Rect::from_min_max(pos2(rect.left() + PAD + PICTURE + 10.0, rect.top() + 8.0), pos2(rect.right() - PAD, rect.bottom() - 6.0));
    let text = if there { Theme::c().text } else { Theme::c().text_disabled };
    ui.painter().text(body.left_top(), Align2::LEFT_TOP, api.label(), Theme::bold(Theme::FONT), text);

    let y = body.top() + 22.0;
    let bar = Rect::from_min_max(pos2(body.left(), y), pos2(body.right() - GEAR - 6.0, y + 23.0));
    let (through, total) = (p.done + p.failed, p.total());
    let part = if total == 0 { 0.0 } else { through as f32 / total as f32 };
    ui.painter().rect_filled(bar, Theme::radius(), Theme::c().base);
    if part > 0.0 {
        let inner = bar.shrink(2.0);
        ui.painter().rect_filled(Rect::from_min_size(inner.min, vec2(inner.width() * part, inner.height())), 3.0, Theme::accent());
    }
    ui.painter().rect_stroke(bar, Theme::radius(), Stroke::new(1.0, Theme::c().control_border), StrokeKind::Inside);

    let percent = format!("{:.0}", (part * 100.0).floor());
    let progress = match total {
        0 => tr_args("Progress: {0}%", &[&percent]),
        _ => tr_args("Progress: {0}% ({1} of {2})", &[&percent, &through.to_string(), &total.to_string()]),
    };
    let bar_resp = ui.interact(bar, ui.scope_id().with(("api_bar", api.label())), Sense::hover());
    bar_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ProgressIndicator, true, format!("{}: {progress}", api.label())));

    let status = match connected {
        None => (tr("Not Available Yet"), tr(crate::widgets::NOT_YET)),
        Some(_) if p.halted.is_some() => (tr("Stopped"), problem(p.halted.as_deref().unwrap_or_default())),
        Some(true) => (tr("Connected"), String::new()),
        Some(false) => (tr("Not Connected"), String::new()),
    };
    let last = p.last_error.as_deref().map(|e| tr_args("Last error: {0}", &[&problem(e)])).unwrap_or_default();
    let under = bar.bottom() + 5.0;
    let muted = if there { Theme::c().text_muted } else { Theme::c().text_disabled };
    let error = if p.failed > 0 { Theme::c().danger } else { muted };
    let state = match connected {
        Some(_) if p.halted.is_some() => Theme::c().danger,
        Some(true) => Theme::MARK_GREEN,
        _ => muted,
    };
    let edge = body.right();
    note(ui, pos2(body.left(), under), Align2::LEFT_TOP, &progress, muted, "");
    note(ui, pos2((body.left() + edge) / 2.0, under), Align2::CENTER_TOP, &tr_args("Errors: {0}", &[&p.failed.to_string()]), error, &last);
    note(ui, pos2(edge, under), Align2::RIGHT_TOP, &status.0, state, &status.1);
    gear(ui, Rect::from_min_size(pos2(edge - GEAR, bar.top()), vec2(GEAR, bar.height())), api, there)
}

/// A short text with, when there is more to say, a tooltip.
fn note(ui: &Ui, at: Pos2, align: Align2, text: &str, color: Color32, more: &str) {
    let rect = ui.painter().text(at, align, text, Theme::font(Theme::FONT_SMALL), color);
    if !more.is_empty() {
        ui.interact(rect, ui.scope_id().with(("api_note", at.x as i32, at.y as i32)), Sense::hover()).on_hover_text(more);
    }
}

fn gear(ui: &mut Ui, rect: Rect, api: Api, enabled: bool) -> bool {
    let button = ui.interact(rect, ui.scope_id().with(("api_gear", api.label())), if enabled { Sense::click() } else { Sense::hover() });
    let c = Theme::c();
    let fill = match (enabled, button.hovered()) {
        (false, _) => c.control_disabled,
        (true, true) => c.control_hover,
        _ => c.control,
    };
    ui.painter().rect_filled(rect, Theme::radius(), fill);
    ui.painter().rect_stroke(rect, Theme::radius(), Stroke::new(1.0, if enabled { c.control_border } else { c.border_faint }), StrokeKind::Inside);
    glyph(ui.painter(), Glyph::Gear, rect.center(), if enabled { c.icon } else { c.text_disabled });
    let name = tr_args("Configure {0}", &[api.label()]);
    button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, &name));
    button.on_hover_text(if enabled { name } else { tr(crate::widgets::NOT_YET) }).clicked()
}

/// A small picture for an API: our own drawing of what it does, or its initials.
fn picture(p: &egui::Painter, api: Api, c: Pos2, faded: f32) {
    let shade = |r, g, b| Color32::from_rgb(r, g, b).gamma_multiply(faded);
    let tile = |color: Color32, letters: &str| {
        p.rect_filled(Rect::from_center_size(c, vec2(PICTURE, PICTURE)), 8.0, color);
        p.text(c, Align2::CENTER_CENTER, letters, Theme::bold(16.0), Color32::WHITE.gamma_multiply(faded));
    };
    match api {
        Api::Analytics => {
            for (dx, h, color) in [(-12.0, 12.0, shade(0xd9, 0x7a, 0x2b)), (0.0, 22.0, shade(0xe3, 0x8f, 0x2f)), (12.0, 34.0, shade(0xef, 0xb0, 0x3c))] {
                p.rect_filled(Rect::from_min_max(c + vec2(dx - 4.5, 17.0 - h), c + vec2(dx + 4.5, 17.0)), 3.0, color);
            }
        }
        Api::SearchConsole => {
            let lens = c - vec2(4.0, 4.0);
            p.circle_stroke(lens, 11.0, Stroke::new(4.0, shade(0x3f, 0x7c, 0xc4)));
            p.line_segment([lens + vec2(9.0, 9.0), lens + vec2(20.0, 20.0)], Stroke::new(5.0, shade(0x3f, 0x7c, 0xc4)));
            p.line_segment([lens + vec2(-5.0, 4.0), lens + vec2(-1.0, -1.0)], Stroke::new(2.0, shade(0x5e, 0x9e, 0x2f)));
            p.line_segment([lens + vec2(-1.0, -1.0), lens + vec2(5.0, -4.0)], Stroke::new(2.0, shade(0x5e, 0x9e, 0x2f)));
        }
        Api::PageSpeed => {
            let at = c + vec2(0.0, 8.0);
            let point = |k: usize, r: f32| {
                let a = std::f32::consts::PI * (1.0 + k as f32 / 24.0);
                at + vec2(a.cos(), a.sin()) * r
            };
            for (from, to, color) in [(0, 8, shade(0xc4, 0x3f, 0x3f)), (8, 16, shade(0xe3, 0x9b, 0x2f)), (16, 24, shade(0x5e, 0x9e, 0x2f))] {
                p.add(egui::Shape::line((from..=to).map(|k| point(k, 17.0)).collect(), Stroke::new(5.0, color)));
            }
            p.line_segment([at, point(17, 12.0)], Stroke::new(2.5, Theme::c().text.gamma_multiply(faded)));
            p.circle_filled(at, 3.5, Theme::c().text.gamma_multiply(faded));
        }
        Api::Majestic => tile(shade(0xb5, 0x4a, 0x3a), "Mj"),
        Api::Ahrefs => tile(shade(0x2d, 0x3a, 0x5c), "Ah"),
        Api::Moz => tile(shade(0x4a, 0x9c, 0xcc), "Mz"),
        Api::Ai(Provider::OpenAi) => tile(shade(0x2b, 0x2b, 0x2e), "OA"),
        Api::Ai(Provider::Gemini) => tile(shade(0x56, 0x72, 0xd1), "Ge"),
        Api::Ai(Provider::Ollama) => tile(shade(0x6a, 0x6a, 0x70), "Ol"),
        Api::Ai(Provider::Anthropic) => tile(shade(0xc2, 0x72, 0x52), "An"),
    }
}

/// An API's progress in a few words ("PageSpeed: 12 of 40 requests"), and how far it is, 0 to 1.
pub fn progress_text(name: &str, p: &Progress) -> (String, f32) {
    let through = p.done + p.failed;
    let text = tr_args("{0}: {1} of {2} requests", &[name, &through.to_string(), &p.total().to_string()]);
    (text, if p.total() == 0 { 0.0 } else { through as f32 / p.total() as f32 })
}

pub fn stopped_text(name: &str, why: &str) -> String {
    format!("{} {}", tr_args("{0} requests stopped:", &[name]), problem(why))
}

/// Every API that was asked about pages, with its name and how far it is.
pub fn in_use(shell: &Shell) -> Vec<(&'static str, Progress)> {
    let all = Api::ALL.into_iter().map(|a| (a.label(), a.progress(shell)));
    all.filter(|(_, p)| p.total() > 0 || p.halted.is_some()).collect()
}

impl Shell {
    /// Asks the connected APIs about every crawled page without an answer.
    pub fn request_api(&mut self) {
        let config = self.session.config();
        let ai = !config.ai.prompts.is_empty();
        let (visits, searches) = (config.analytics.enabled, config.search_console.enabled);
        let links = config.majestic.enabled || config.ahrefs.enabled;
        // With nothing set up, PageSpeed says what is missing.
        if config.pagespeed.enabled || !(ai || visits || searches || links) {
            self.run(Command::RequestPageSpeed(Vec::new()));
        }
        let more = [
            (visits, Command::RequestAnalytics(Vec::new())),
            (searches, Command::RequestSearchConsole(Vec::new())),
            (config.majestic.enabled, Command::RequestMajestic(Vec::new())),
            (config.ahrefs.enabled, Command::RequestAhrefs(Vec::new())),
            (ai, Command::RequestAi(Vec::new(), None)),
        ];
        for (_, command) in more.into_iter().filter(|(wanted, _)| *wanted) {
            let before = self.message.take();
            self.run(command);
            // A failure isn't hidden by the next one's message.
            if let Some((why, true)) = before {
                self.message = Some((why, true));
            }
        }
    }
}
