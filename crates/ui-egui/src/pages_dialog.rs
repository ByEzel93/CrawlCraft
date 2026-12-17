//! The parts the Settings and Crawl Config dialogs share: a page list on the left, the page's
//! header and notes on the right, and a footer with the status line, Cancel and OK. Each dialog
//! keeps only what its pages hold.

use egui::{Align2, Color32, Rect, Sense, Ui, pos2, vec2};

use crate::i18n::tr;
use crate::theme::Theme;
use crate::widgets::{triangle_down, triangle_right};

/// The search field over a page list; returns whether its text changed.
pub fn search(ui: &mut Ui, text: &mut String) -> bool {
    ui.add_space(Theme::CFG_INSET);
    let changed = ui.add(egui::TextEdit::singleline(text).hint_text(tr("Search...")).desired_width(f32::INFINITY)).changed();
    ui.add_space(6.0);
    changed
}

/// One row of a page list.
pub struct PageRow<'a> {
    pub label: &'a str,
    /// Its place in the list, for the stripes.
    pub index: usize,
    /// How deep in the tree (0 for a top-level page).
    pub depth: usize,
    pub chosen: bool,
    /// Built in this version; a page that isn't is greyed out.
    pub available: bool,
    /// The page has something to fix.
    pub error: bool,
    /// The page differs from the defaults.
    pub changed: bool,
    /// A group: `Some(open)` draws its open/closed triangle.
    pub group: Option<bool>,
}

/// What happened to a [`PageRow`].
#[derive(Default)]
pub struct RowClick {
    pub chosen: bool,
    /// The group's triangle was clicked.
    pub toggled: bool,
}

/// Draws a 30 pt row: striped, in the accent with white text when chosen, a red "!" when the page
/// has errors and a dot when it was changed.
pub fn page_row(ui: &mut Ui, row: &PageRow<'_>) -> RowClick {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), Theme::PAGE_ROW_HEIGHT), Sense::click());
    let fill = if row.chosen {
        Theme::accent()
    } else if row.index.is_multiple_of(2) {
        Theme::PAGE_ROW
    } else {
        Theme::PAGE_ROW_ALT
    };
    let p = ui.painter();
    p.rect_filled(rect, 0.0, fill);
    let color = if row.chosen {
        Theme::TEXT_ON_ACCENT
    } else if row.available {
        Theme::TEXT
    } else {
        Theme::TEXT_DISABLED
    };
    let x = rect.left() + 8.0 + 14.0 * row.depth as f32;
    let arrow = Rect::from_min_size(pos2(x, rect.top()), vec2(14.0, rect.height()));
    match row.group {
        Some(true) => triangle_down(p, arrow.center(), 4.0, color),
        Some(false) => triangle_right(p, arrow.center(), 4.0, color),
        None => {}
    }
    let text_right = rect.right() - if row.error || row.changed { 26.0 } else { 6.0 };
    p.with_clip_rect(rect.with_max_x(text_right)).text(
        pos2(arrow.right() + 4.0, rect.center().y),
        Align2::LEFT_CENTER,
        row.label,
        Theme::font(Theme::FONT),
        color,
    );
    let mark = pos2(rect.right() - 14.0, rect.center().y);
    if row.error {
        p.circle_filled(mark, 8.0, Theme::DANGER);
        p.text(mark, Align2::CENTER_CENTER, "!", Theme::bold(Theme::FONT), Color32::WHITE);
    } else if row.changed {
        p.circle_filled(mark, 3.5, if row.chosen { Theme::TEXT_ON_ACCENT } else { Theme::accent() });
    }
    let state = match (row.error, row.changed) {
        (true, _) => format!("{}, {}", row.label, tr("This page has errors.")),
        (false, true) => format!("{}, {}", row.label, tr("Changed from the default")),
        _ => row.label.to_string(),
    };
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListBoxOption, true, row.chosen, &state));
    let on_arrow = resp.interact_pointer_pos().is_some_and(|q| arrow.expand2(vec2(4.0, 0.0)).contains(q));
    RowClick { chosen: resp.clicked() && !(row.group.is_some() && on_arrow), toggled: resp.clicked() && row.group.is_some() && on_arrow }
}

/// The page's header: its title ("Settings › Network"), one line on what it is for, a rule.
pub fn header(ui: &mut Ui, title: &str, description: &str) {
    ui.add_space(Theme::CFG_INSET);
    ui.label(egui::RichText::new(title).font(Theme::bold(Theme::FONT_CFG_TITLE)));
    ui.add_space(4.0);
    ui.label(egui::RichText::new(description).color(Theme::TEXT_MUTED));
    ui.add_space(6.0);
    ui.separator();
    ui.add_space(Theme::CFG_INSET);
}

/// The kind of a [`note`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Note {
    Info,
    Warning,
    Success,
    Error,
}

/// A coloured note across the page; `add` puts controls after the text (a button, say).
pub fn note(ui: &mut Ui, kind: Note, text: &str, add: impl FnOnce(&mut Ui)) {
    let fill = match kind {
        Note::Info => Theme::NOTE_INFO,
        Note::Warning => Theme::NOTE_WARNING,
        Note::Success => Theme::NOTE_SUCCESS,
        Note::Error => Theme::NOTE_ERROR,
    };
    egui::Frame::new().fill(fill).corner_radius(Theme::RADIUS).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new(text).color(Theme::TEXT));
            add(ui);
        });
    });
    ui.add_space(Theme::CFG_INSET);
}

/// The note on a page this version doesn't have yet.
pub fn not_yet(ui: &mut Ui) {
    note(ui, Note::Warning, &tr(crate::widgets::NOT_YET), |_| {});
}

/// The footer: the status line on the left (valid, or how many errors, listed on hover), Cancel
/// and OK on the right. OK is off while there are errors. Returns (OK, Cancel).
pub fn footer<S: AsRef<str>>(ui: &mut Ui, errors: &[S]) -> (bool, bool) {
    let mut out = (false, false);
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if errors.is_empty() {
            ui.colored_label(Theme::accent(), format!("✔ {}", tr("Valid configuration")));
        } else {
            let msg = tr("{n} unresolved error(s)").replace("{n}", &errors.len().to_string());
            ui.colored_label(Theme::DANGER, format!("✖ {msg}")).on_hover_text(errors.iter().map(|e| tr(e.as_ref())).collect::<Vec<_>>().join("\n"));
        }
        match crate::widgets::ok_cancel(ui, errors.is_empty()) {
            Some(true) => out.0 = true,
            Some(false) => out.1 = true,
            None => {}
        }
    });
    ui.add_space(4.0);
    out
}
