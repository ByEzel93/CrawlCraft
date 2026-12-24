//! What Auto Throttle shows: the "Throttled" mark in the status bar, and the window that says why
//! the crawl paused itself.

use crawlcraft_engine::throttle::{Cause, GaveUp, Slowed, Throttling};
use crawlcraft_engine::{Command, SpiderState};
use egui::{Align2, Rect, Sense, Ui, pos2, vec2};

use crate::Shell;
use crate::i18n::{tr, tr_args};
use crate::theme::Theme;

fn gave_up(why: GaveUp) -> String {
    let (text, n) = why.text();
    tr_args(text, &[&n])
}

fn describe(t: &Throttling) -> String {
    let now = match &t.now {
        Slowed::GaveUp { host, why } => tr_args("{0}: not asked any more, it {1}", &[host, &gave_up(*why)]),
        Slowed::Waiting { host, seconds, cause: Cause::RateLimit } => tr_args("{0}: rate limited, waiting {1} s", &[host, &seconds.to_string()]),
        Slowed::Waiting { host, seconds, cause: Cause::Connection } => tr_args("{0}: connections fail, waiting {1} s", &[host, &seconds.to_string()]),
        Slowed::SpeedingUp { host, cause: Cause::RateLimit } => tr_args("{0}: getting faster again after a rate limit", &[host]),
        Slowed::SpeedingUp { host, cause: Cause::Connection } => tr_args("{0}: getting faster again after failed connections", &[host]),
        Slowed::Recovered => tr("At full speed again"),
    };
    let last = t.last_hold.as_ref().map(|(host, secs)| tr_args("Last wait: {0}, {1} s", &[host, &secs.to_string()]));
    let count = (t.holds > 0).then(|| tr_args("Waits in this crawl: {0}", &[&t.holds.to_string()]));
    [Some(now), last, count].into_iter().flatten().collect::<Vec<_>>().join("\n")
}

/// How wide [`mark`] is.
pub fn mark_width(p: &egui::Painter) -> f32 {
    12.0 + crate::widgets::text_width(p, &tr("Throttled"), &Theme::font(Theme::FONT))
}

/// The mark, from `left` on; hovering it says which host and why. Returns where it ends.
pub fn mark(ui: &mut Ui, t: &Throttling, left: f32, bar: Rect) -> f32 {
    let text = tr("Throttled");
    let color = if t.now == Slowed::Recovered { Theme::c().text } else { Theme::c().danger };
    let galley = ui.painter().layout_no_wrap(text.clone(), Theme::font(Theme::FONT), color);
    let rect = Rect::from_min_max(pos2(left, bar.top()), pos2(left + 12.0 + galley.size().x, bar.bottom()));
    ui.painter().circle_filled(pos2(left + 4.0, bar.center().y), 4.0, color);
    let at = Align2::LEFT_CENTER.anchor_size(pos2(left + 12.0, bar.center().y), galley.size()).min;
    ui.painter().galley(at, galley, color);
    let about = describe(t);
    let r = ui.interact(rect, ui.scope_id().with("throttled"), Sense::hover());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, format!("{text}. {about}")));
    r.on_hover_text(about);
    rect.right()
}

/// "Crawl Paused": no host is left to ask.
pub fn dialog(shell: &mut Shell, ctx: &egui::Context) {
    let hosts = if shell.state() == SpiderState::Paused { shell.session.unavailable() } else { Vec::new() };
    if hosts.is_empty() {
        shell.hosts_dialog_closed = false;
        return;
    }
    if shell.hosts_dialog_closed {
        return;
    }
    let mut open = true;
    let (mut resume, mut settings) = (false, false);
    crate::widgets::dialog(tr("Crawl Paused"), ctx).open(&mut open).resizable(false).show(ctx, |ui| {
        ui.set_width(460.0);
        ui.label(tr("No host with URLs left can be crawled for now: each one limits requests or doesn't answer. URLs on other hosts are done."));
        ui.add_space(8.0);
        egui::ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
            for (host, why) in &hosts {
                ui.horizontal_wrapped(|ui| {
                    ui.label(egui::RichText::new(host).font(Theme::bold(Theme::FONT)));
                    ui.label(egui::RichText::new(gave_up(*why)).color(Theme::c().text_prompt));
                });
            }
        });
        ui.add_space(8.0);
        ui.label(tr("Resume when they are available again, or change Auto Throttle in the speed settings first."));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                resume = crate::widgets::primary_button(ui, &tr("Resume"), true).clicked();
                settings = ui.add(egui::Button::new(tr("Speed Settings…")).min_size(vec2(Theme::DIALOG_BUTTON, 0.0))).clicked();
            })
        });
    });
    if settings {
        crate::config_window::open(shell, crate::config_window::Page::Speed);
    }
    if resume {
        shell.run(Command::Resume);
    }
    shell.hosts_dialog_closed = !open || settings;
}
