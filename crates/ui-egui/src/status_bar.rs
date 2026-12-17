//! The bottom status bar: spider state, crawl speed, and progress.

use egui::{Align2, Rect, Sense, Stroke, Ui, pos2, vec2};

use crate::Shell;
use crate::i18n::{decimal, tr};
use crate::theme::Theme;

pub fn show(shell: &mut Shell, ui: &mut Ui) {
    let rect = ui.available_rect_before_wrap();
    let p = shell.session.progress();
    let state = shell.state();
    let painter = ui.painter();
    let y = rect.center().y;
    painter.text(
        pos2(rect.left() + 8.0, y),
        Align2::LEFT_CENTER,
        format!("{} {}", tr(if shell.mode == crawlcraft_engine::CrawlMode::List { "List Mode:" } else { "Spider Mode:" }), tr(state.label())),
        Theme::font(Theme::FONT),
        Theme::c().text,
    );
    // Idle with nothing crawled: only the spider mode, as in the original.
    if p.total == 0 && shell.message.is_none() {
        ui.allocate_rect(rect, Sense::hover());
        return;
    }
    painter.text(
        pos2(rect.center().x - 60.0, y),
        Align2::CENTER_CENTER,
        format!("{} {} {} {} {} {}", tr("Average:"), decimal(p.average_rate, 2), tr("URL/s."), tr("Current:"), decimal(p.current_rate, 2), tr("URL/s.")),
        Theme::font(Theme::FONT),
        Theme::c().text,
    );
    // Progress, with the last message to its left.
    let bar = Rect::from_min_max(pos2(rect.right() - 330.0, rect.top() + 3.0), pos2(rect.right() - 6.0, rect.bottom() - 3.0));
    painter.rect_filled(bar, Theme::radius(), Theme::c().surface);
    painter.rect_stroke(bar, Theme::radius(), Stroke::new(1.0, Theme::c().box_border), egui::StrokeKind::Inside);
    let frac = if p.total == 0 { 0.0 } else { p.completed as f32 / p.total as f32 };
    if frac > 0.0 {
        let fill = Rect::from_min_size(bar.min + vec2(2.0, 2.0), vec2((bar.width() - 4.0) * frac, bar.height() - 4.0));
        painter.rect_filled(fill, Theme::radius(), Theme::accent_alpha());
    }
    painter.text(
        bar.center(),
        Align2::CENTER_CENTER,
        tr(&format!("Completed {} of {} ({:.0}%) {} Remaining", p.completed, p.total, p.percent(), p.remaining())),
        Theme::font(Theme::FONT),
        Theme::c().text,
    );
    if let Some((msg, err)) = &shell.message {
        let color = if *err { Theme::c().danger } else { Theme::c().text_muted };
        painter.with_clip_rect(Rect::from_min_max(pos2(rect.center().x + 110.0, rect.top()), pos2(bar.left() - 10.0, rect.bottom()))).text(
            pos2(bar.left() - 10.0, y),
            Align2::RIGHT_CENTER,
            crate::i18n::message(msg),
            Theme::font(11.5),
            color,
        );
    }
    ui.allocate_rect(rect, Sense::hover());
}
