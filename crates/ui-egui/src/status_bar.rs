//! The bottom status bar: spider state, crawl speed, and progress.

use egui::{Align2, Rect, Sense, Ui, pos2};

use crate::Shell;
use crate::i18n::{decimal, tr};
use crate::theme::Theme;
use crate::widgets::text_width;

/// Between the parts in the middle, and before the progress bar.
const GAP: f32 = 14.0;

/// Where the crawl speed and the progress bar begin. The speed is in the middle. In a narrow window
/// it moves left, though not over what ends at `left`, so that the mark of a throttled crawl after
/// it (`mark` wide) doesn't reach the bar; if that isn't enough, the bar is shorter.
fn places(rect: Rect, left: f32, speed: f32, mark: Option<f32>) -> (f32, f32) {
    let bar = rect.right() - 330.0;
    let taken = speed + mark.map_or(0.0, |w| GAP + w) + GAP;
    let start = (rect.center().x - 60.0 - speed / 2.0).min(bar - taken).max(left);
    (start, bar.max(start + taken))
}

pub fn show(shell: &mut Shell, ui: &mut Ui) {
    let rect = ui.available_rect_before_wrap();
    // The crawl behind Keywords mode has no part in it.
    let p = if shell.keywords.on { Default::default() } else { shell.session.progress() };
    let state = if shell.keywords.on { crate::keyword_mode::state(shell) } else { shell.state() };
    let throttling = shell.session.throttling();
    let painter = ui.painter().clone();
    let y = rect.center().y;
    let mode = match shell.mode {
        _ if shell.compare.on => "Compare Mode:",
        _ if shell.keywords.on => "Keywords Mode:",
        crawlcraft_engine::CrawlMode::List => "List Mode:",
        crawlcraft_engine::CrawlMode::Apis => "APIs Mode:",
        crawlcraft_engine::CrawlMode::Serp => "SERP Mode:",
        crawlcraft_engine::CrawlMode::Spider => "Spider Mode:",
    };
    let mode = format!("{} {}", tr(mode), tr(state.label()));
    let mode_rect = painter.text(pos2(rect.left() + 8.0, y), Align2::LEFT_CENTER, &mode, Theme::font(Theme::FONT), Theme::c().text);
    live(ui, mode_rect, "status_mode", &mode, false);
    let mut left = rect.left() + 180.0;
    if shell.mcp.is_some() {
        let text = tr("MCP Server Active");
        let at = pos2(mode_rect.right() + 16.0, y);
        let r = painter.text(at, Align2::LEFT_CENTER, &text, Theme::font(Theme::FONT), Theme::c().text);
        live(ui, r, "status_mcp", &text, false);
        left = left.max(r.right() + 16.0);
    }
    if shell.keywords.on {
        // Nothing crawls here: no speed and no URLs to count.
        ui.allocate_rect(rect, Sense::hover());
        if let Some((text, error)) = shell.message.as_ref().map(|(m, e)| (crate::i18n::message(m), *e)) {
            let room = Rect::from_min_max(pos2(left, rect.top()), pos2(rect.right() - 8.0, rect.bottom()));
            let color = if error { Theme::c().danger } else { Theme::c().text };
            painter.with_clip_rect(room).text(pos2(room.right(), y), Align2::RIGHT_CENTER, &text, Theme::font(Theme::FONT), color);
            live(ui, room, "status_message", &text, error);
        }
        return;
    }
    // Idle with nothing crawled: only the spider mode, as in the original.
    let idle = p.total == 0 && shell.message.is_none();
    let rate = |rate| format!("{} {}", decimal(rate, 2), tr("URL/s."));
    let speed = if idle { String::new() } else { format!("{} {} {} {}", tr("Average:"), rate(p.average_rate), tr("Current:"), rate(p.current_rate)) };
    let mark = throttling.as_ref().map(|_| crate::throttle_panes::mark_width(&painter));
    let (start, bar) = places(rect, left, text_width(&painter, &speed, &Theme::font(Theme::FONT)), mark);
    // The other parts begin and end where this one leaves room.
    let speed = painter.text(pos2(start, y), Align2::LEFT_CENTER, speed, Theme::font(Theme::FONT), Theme::c().text);
    let pick = shell.session.pick();
    if pick != crawlcraft_core::segments::Pick::All {
        // Said here too: the list that chose it isn't on the Dashboard.
        let a = shell.analysis();
        let text = format!("{} {}", tr("Segment:"), crate::segments_pane::pick_name(&a, pick));
        painter.with_clip_rect(rect.with_max_x(speed.left() - 12.0)).text(pos2(left, y), Align2::LEFT_CENTER, text, Theme::bold(Theme::FONT), Theme::c().text);
    }
    if idle {
        ui.allocate_rect(rect, Sense::hover());
        return;
    }
    // Progress, with the last message to its left.
    let bar = Rect::from_min_max(pos2(bar, rect.top() + 4.0), pos2(rect.right() - 8.0, rect.bottom() - 4.0));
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
    // Smaller where many digits don't fit.
    let size = if text_width(&painter, &label, &Theme::font(Theme::FONT)) > bar.width() - 16.0 { Theme::FONT_SMALL } else { Theme::FONT };
    crate::widgets::paint_progress(&painter, bar, frac, &label, size, [Theme::c().header, Theme::accent_alpha(), Theme::c().text]);
    let archive = shell.session.save_problem().map(|(n, first)| (format!("{} {n}: {}", tr("Files not saved:"), crate::i18n::message(&first)), true));
    let stopped = apis.iter().filter_map(|(name, api)| Some((crate::api_pane::stopped_text(name, api.halted.as_ref()?), true)));
    // All show: the last command's result first, so an old archive failure never hides it.
    let shown: Vec<(String, bool)> = shell.message.iter().map(|(m, e)| (crate::i18n::message(m), *e)).chain(archive).chain(stopped).collect();
    let text = shown.iter().map(|(m, _)| m.as_str()).collect::<Vec<_>>().join("  ·  ");
    let marked = throttling.as_ref().map(|t| crate::throttle_panes::mark(ui, t, speed.right() + GAP, rect));
    let end = bar.left() - 10.0;
    let room = Rect::from_min_max(pos2((marked.unwrap_or(speed.right()) + GAP).min(end), rect.top()), pos2(end, rect.bottom()));
    if !text.is_empty() {
        let color = if shown.iter().any(|(_, e)| *e) { Theme::c().danger } else { Theme::c().text };
        painter.with_clip_rect(room).text(pos2(end, y), Align2::RIGHT_CENTER, &text, Theme::font(Theme::FONT), color);
    }
    ui.allocate_rect(rect, Sense::hover());
    if !text.is_empty() {
        let error = shown.iter().any(|(_, e)| *e);
        live(ui, room, "status_message", &text, error);
    }
}

/// Names painted status text for assistive technology, as a live region so a change is said
/// without moving focus: politely, or at once for an error.
fn live(ui: &Ui, rect: Rect, id: &str, text: &str, error: bool) {
    let resp = ui.interact(rect, ui.scope_id().with(id), Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
    crate::widgets::announce(&resp, error);
}

#[cfg(test)]
mod tests {
    use egui::accesskit::Live;

    /// The status bar's accessibility nodes after one frame: (text, live). egui gives a label's text as its value.
    fn nodes(shell: &mut crate::Shell) -> Vec<(String, Option<Live>)> {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| super::show(shell, ui));
        out.textures_delta.clear();
        let tree = out.platform_output.accesskit_update.expect("an accessibility tree");
        tree.nodes.iter().filter_map(|(_, n)| Some((n.label().or(n.value())?.to_string(), n.live()))).collect()
    }

    #[test]
    fn the_speed_and_the_throttled_mark_stay_clear_of_the_progress_bar() {
        let (left, speed, mark) = (180.0, 310.0, 80.0);
        for (width, left) in [(960.0, left), (960.0, 280.0), (1470.0, left)] {
            let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 26.0));
            for mark in [None, Some(mark)] {
                let (start, bar) = super::places(rect, left, speed, mark);
                assert!(start >= left, "{width}: over what is on the left");
                assert!(start + speed + mark.unwrap_or(0.0) < bar, "{width}: over the bar");
                assert!(bar < rect.right() - 8.0, "{width}: no bar left");
            }
        }
        let wide = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1470.0, 26.0));
        assert_eq!(super::places(wide, left, speed, None), super::places(wide, left, speed, Some(mark)), "nothing moves where there is room");
    }

    #[test]
    fn the_crawl_state_and_messages_are_live_regions() {
        let mut shell = crate::Shell::default();
        let live = |nodes: &[(String, Option<Live>)], text: &str| nodes.iter().find(|(l, _)| l.contains(text)).and_then(|(_, live)| *live);
        assert_eq!(live(&nodes(&mut shell), "Idle"), Some(Live::Polite), "the state is said when it changes");
        shell.message = Some(("Crawl stopped.".into(), false));
        assert_eq!(live(&nodes(&mut shell), "Crawl stopped."), Some(Live::Polite));
        shell.message = Some(("The file couldn't be saved.".into(), true));
        assert_eq!(live(&nodes(&mut shell), "couldn't be saved"), Some(Live::Assertive), "an error is said at once");
    }
}
