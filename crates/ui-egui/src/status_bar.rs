//! The bottom status bar: spider state, crawl speed, and progress.

use egui::{Align2, Rect, Sense, Ui, pos2};

use crate::Shell;
use crate::i18n::{decimal, tr};
use crate::theme::Theme;

pub fn show(shell: &mut Shell, ui: &mut Ui) {
    let rect = ui.available_rect_before_wrap();
    let p = shell.session.progress();
    let state = shell.state();
    let throttling = shell.session.throttling();
    let painter = ui.painter();
    let y = rect.center().y;
    painter.text(
        pos2(rect.left() + 8.0, y),
        Align2::LEFT_CENTER,
        format!("{} {}", tr(if shell.mode == crawlcraft_engine::CrawlMode::List { "List Mode:" } else { "Spider Mode:" }), tr(state.label())),
        Theme::font(Theme::FONT_SMALL),
        Theme::c().text_muted,
    );
    let pick = shell.session.pick();
    if pick != crawlcraft_core::segments::Pick::All {
        // Said here too: the list that chose it isn't on the Dashboard.
        let a = shell.analysis();
        let text = format!("{} {}", tr("Segment:"), crate::segments_pane::pick_name(&a, pick));
        painter.with_clip_rect(rect.with_max_x(rect.center().x - 190.0)).text(
            pos2(rect.left() + 180.0, y),
            Align2::LEFT_CENTER,
            text,
            Theme::bold(Theme::FONT_SMALL),
            Theme::c().text,
        );
    }
    // Idle with nothing crawled: only the spider mode, as in the original.
    if p.total == 0 && shell.message.is_none() {
        ui.allocate_rect(rect, Sense::hover());
        return;
    }
    painter.text(
        pos2(rect.center().x - 60.0, y),
        Align2::CENTER_CENTER,
        format!("{} {} {} {} {} {}", tr("Average:"), decimal(p.average_rate, 2), tr("URL/s."), tr("Current:"), decimal(p.current_rate, 2), tr("URL/s.")),
        Theme::font(Theme::FONT_SMALL),
        Theme::c().text_muted,
    );
    // Progress, with the last message to its left.
    let bar = Rect::from_min_max(pos2(rect.right() - 330.0, rect.top() + 5.0), pos2(rect.right() - 8.0, rect.bottom() - 5.0));
    let frac = if p.total == 0 { 0.0 } else { p.completed as f32 / p.total as f32 };
    let label = tr(&format!("Completed {} of {} ({:.0}%) {} Remaining", p.completed, p.total, p.percent(), p.remaining()));
    let apis = crate::api_pane::in_use(shell);
    // Nothing was crawled for some seconds, but API requests still run.
    let asking = apis.iter().find(|(_, api)| p.current_rate == 0.0 && api.running + api.waiting > 0);
    let (label, frac) = match (shell.session.language_progress(), asking) {
        (Some(p), _) => crate::proofing_panes::progress_text(p),
        (None, Some((name, api))) => crate::api_pane::progress_text(name, api),
        (None, None) => (label, frac),
    };
    crate::widgets::paint_progress(painter, bar, frac, &label, [Theme::c().header, Theme::accent_alpha(), Theme::c().text]);
    let archive = shell.session.save_problem().map(|(n, first)| (format!("{} {n}: {}", tr("Files not saved:"), crate::i18n::message(&first)), true));
    let stopped = apis.iter().filter_map(|(name, api)| Some((crate::api_pane::stopped_text(name, api.halted.as_ref()?), true)));
    // All show: the last command's result first, so an old archive failure never hides it.
    let shown: Vec<(String, bool)> = shell.message.iter().map(|(m, e)| (crate::i18n::message(m), *e)).chain(archive).chain(stopped).collect();
    let text = shown.iter().map(|(m, _)| m.as_str()).collect::<Vec<_>>().join("  ·  ");
    if !text.is_empty() {
        let color = if shown.iter().any(|(_, e)| *e) { Theme::c().danger } else { Theme::c().text_muted };
        painter
            .with_clip_rect(Rect::from_min_max(
                pos2(rect.center().x + if throttling.is_some() { 180.0 } else { 110.0 }, rect.top()),
                pos2(bar.left() - 10.0, rect.bottom()),
            ))
            .text(pos2(bar.left() - 10.0, y), Align2::RIGHT_CENTER, &text, Theme::font(11.5), color);
    }
    let bar = ui.allocate_rect(rect, Sense::hover());
    if let Some(t) = &throttling {
        crate::throttle_panes::mark(ui, t, rect.center().x + 70.0, rect);
    }
    if !text.is_empty() {
        // The message is painted, so name it for assistive technology.
        bar.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &text));
    }
}
