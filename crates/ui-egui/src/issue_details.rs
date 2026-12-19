//! The lower part of the Issues tab: what the selected issue means, how to fix it and where to read
//! more, or its tab's graph.

use egui::{Align2, CursorIcon, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};

use crate::Shell;
use crate::i18n::{tr, tr_args};
use crate::segments_pane::bar;
use crate::theme::Theme;
use crate::widgets::{Glyph, light_button, toggle_button};
use crawlcraft_engine::issues::{self, Issue};

/// The pane's choices, kept between frames.
pub struct Details {
    graph: bool,
    /// Its share of the height.
    share: f32,
}

impl Default for Details {
    fn default() -> Self {
        Details { graph: false, share: 0.45 }
    }
}

/// The height of the edge that is dragged.
const EDGE: f32 = 7.0;

/// The list's part of `area` and the pane's, with an edge between them that can be dragged.
pub fn split(shell: &mut Shell, ui: &Ui, area: Rect) -> (Rect, Rect) {
    let share = &mut shell.issues_view.details.share;
    let y = area.bottom() - area.height() * *share;
    let edge = Rect::from_min_max(pos2(area.left(), y - EDGE), pos2(area.right(), y));
    let drag = ui.interact(edge, ui.scope_id().with("issues_edge"), Sense::drag()).on_hover_cursor(CursorIcon::ResizeVertical);
    *share = (*share - drag.drag_delta().y / area.height().max(1.0)).clamp(0.2, 0.75);
    (area.with_max_y(edge.top()), area.with_min_y(y))
}

pub fn show(shell: &mut Shell, ui: &mut Ui, rect: Rect, picked: &[&Issue]) {
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    let one = if let [i] = picked { Some(*i) } else { None };
    let th = shell.session.config().thresholds;
    let name = one.map(|i| crate::issues_pane::name(i, &th)).unwrap_or_default();
    let help = one.and_then(|i| issues::help(&i.key()));
    let sections = |h: issues::Help| [("Description", tr(h.about)), ("How To Fix", tr(h.fix)), ("Further Reading", h.link.to_string())];

    let mut controls = bar(&mut ui);
    let line = controls.max_rect();
    let graph = shell.issues_view.details.graph;
    if !graph && light_button(&mut controls, &tr("Copy"), 90.0, Glyph::List, help.is_some()).on_hover_text(tr("Copy the issue's text")).clicked() {
        let parts = help.into_iter().flat_map(sections).filter(|(_, text)| !text.is_empty()).map(|(title, text)| format!("{}\n{text}", tr(title)));
        let text = std::iter::once(name.clone()).chain(parts).collect::<Vec<_>>().join("\n\n");
        controls.ctx().copy_text(text);
    }
    let left = controls.min_rect().right();
    let right = controls
        .with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            for (on, label) in [(true, "Graph"), (false, "Details")] {
                if toggle_button(ui, &tr(label), graph == on).clicked() {
                    shell.issues_view.details.graph = on;
                }
            }
            ui.label(tr("View:")).rect.left()
        })
        .inner;
    // The issue's name, between the buttons; a name cut short is whole in its tooltip.
    let space = Rect::from_x_y_ranges(left + 10.0..=(right - 10.0).max(left + 10.0), line.y_range());
    let shown = crate::widgets::elide_in(ui.painter(), name.clone(), space.width(), &Theme::bold(16.0));
    ui.painter().text(space.center(), Align2::CENTER_CENTER, &shown, Theme::bold(16.0), Theme::c().text);
    if shown != name {
        ui.interact(space, ui.scope_id().with("issue_name"), Sense::hover()).on_hover_text(&name);
    }
    let body = ui.available_rect_before_wrap().shrink2(vec2(6.5, 0.0));
    let p = ui.painter();
    p.hline(line.x_range(), rect.top(), Stroke::new(1.0, Theme::c().border_faint));
    let placeholder = |text: String| {
        p.text(body.center(), Align2::CENTER_CENTER, text, Theme::font(Theme::FONT_EMPTY), Theme::c().placeholder_text);
    };
    if picked.len() > 1 {
        return placeholder(tr_args("{0} issues selected", &[&picked.len().to_string()]));
    }
    if picked.is_empty() {
        return placeholder(tr("No issue selected"));
    }
    if graph {
        crate::overview::chart(shell, &mut ui.new_child(egui::UiBuilder::new().max_rect(body)));
        return;
    }
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body));
    egui::ScrollArea::vertical().id_salt("issue_details").auto_shrink(false).show(&mut child, |ui| {
        egui::Frame::new().inner_margin(egui::Margin::symmetric(14, 6)).show(ui, |ui| {
            ui.set_max_width(ui.available_width().min(800.0));
            for (title, text) in help.into_iter().flat_map(sections).filter(|(_, text)| !text.is_empty()) {
                ui.add_space(8.0);
                ui.label(RichText::new(tr(title)).font(Theme::bold(14.0)));
                if text.starts_with("https://") {
                    if ui.link(&text).clicked() {
                        crate::widgets::open_in_browser(ui.ctx(), &[&text]);
                    }
                } else {
                    ui.label(text);
                }
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use crate::i18n::{Lang, tr_in};
    use crawlcraft_core::CrawlConfig;
    use crawlcraft_engine::issues;

    #[test]
    fn every_text_is_translated() {
        for i in issues::all(&Default::default(), &CrawlConfig::default()) {
            let h = issues::help(&i.key()).expect("help");
            for text in [h.about, h.fix] {
                assert_ne!(tr_in(Lang::Turkish, text), text, "{}", i.key());
            }
        }
    }
}
