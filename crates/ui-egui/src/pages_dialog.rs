//! The parts the Settings and Crawl Config dialogs share: the window, a page list on the left, the
//! page on the right (header, notes, cards of settings) and a footer with the status line, Cancel
//! and OK. Each dialog keeps only what its pages hold.

use egui::{Align2, Color32, Margin, Rect, RichText, Sense, Ui, pos2, vec2};

use crate::i18n::tr;
use crate::page_icons::Icon;
use crate::theme::Theme;
use crate::widgets::{CellMark, Glyph, row_icon};

/// The footer lies in the window's lower corners, so it is as round as they are.
const FOOTER_CORNERS: egui::CornerRadius = egui::CornerRadius { nw: 0, ne: 0, sw: Theme::DIALOG_RADIUS, se: Theme::DIALOG_RADIUS };

/// A page dialog's window: centred, with no margin of its own (the panes draw their own).
pub fn window<'a>(title: impl Into<String>, ctx: &egui::Context) -> crate::widgets::Dialog<'a> {
    crate::widgets::dialog(title, ctx).content_margin(Margin::ZERO).resizable(true)
}

/// The dialog's body: the footer strip, the page list on the left and the page on the right.
/// `state` is handed to each part in turn, so all three can change it.
pub fn panes<S>(
    ui: &mut Ui,
    id: &str,
    state: &mut S,
    footer: impl FnOnce(&mut Ui, &mut S),
    list: impl FnOnce(&mut Ui, &mut S),
    page: impl FnOnce(&mut Ui, &mut S),
) {
    egui::Panel::bottom(egui::Id::unique((id, "footer")))
        .frame(egui::Frame::new().fill(Theme::c().dialog_page).corner_radius(FOOTER_CORNERS).inner_margin(Margin::symmetric(16, 10)))
        .show_separator_line(true)
        .show(ui, |ui| footer(ui, state));
    egui::Panel::left(egui::Id::unique((id, "list")))
        .frame(egui::Frame::new().fill(Theme::c().dialog_sidebar).inner_margin(Margin::symmetric(10, 0)))
        .default_size(Theme::CFG_TREE_DEFAULT)
        .size_range(Theme::CFG_TREE_MIN..=Theme::CFG_TREE_MAX)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            list(ui, state);
        });
    egui::CentralPanel::default()
        .frame(egui::Frame::new().fill(Theme::c().dialog_page).inner_margin(Margin { left: 24, right: 12, top: 0, bottom: 0 }))
        .show(ui, |ui| page(ui, state));
}

/// The search field over a page list; returns whether its text changed.
pub fn search(ui: &mut Ui, text: &mut String) -> bool {
    ui.add_space(12.0);
    let width = ui.available_width();
    let changed = crate::widgets::search_field(ui, text, width, "page_search", &tr("Search...")).changed();
    ui.add_space(8.0);
    changed
}

/// One row of a page list.
pub struct PageRow<'a> {
    pub label: &'a str,
    pub icon: Option<Icon>,
    /// How deep in the tree (0 for a top-level page).
    pub depth: usize,
    pub chosen: bool,
    /// The page has something to fix.
    pub error: bool,
    /// The page differs from the defaults.
    pub changed: bool,
    /// A group: `Some(open)` draws its open/closed arrow.
    pub group: Option<bool>,
}

/// What happened to a [`PageRow`].
#[derive(Default)]
pub struct RowClick {
    pub chosen: bool,
    /// The group's arrow was clicked, or its name while it was chosen.
    pub toggled: bool,
}

/// Draws a row: a rounded pill tinted with the accent when chosen, a light one on hover, a
/// red "!" when the page has errors and a dot when it was changed.
pub fn page_row(ui: &mut Ui, row: &PageRow<'_>) -> RowClick {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), Theme::PAGE_ROW_HEIGHT), Sense::click());
    let pill = rect.shrink2(vec2(0.0, 1.0));
    let p = ui.painter();
    if row.chosen {
        p.rect_filled(pill, Theme::ROW_RADIUS, Theme::selection_on(Theme::c().dialog_sidebar));
    } else if resp.hovered() {
        p.rect_filled(pill, Theme::ROW_RADIUS, Theme::c().page_row_hover);
    }
    let c = Theme::c();
    // The pages of a group start where its name does, after the room of its icon.
    let mut x = rect.left() + 10.0 + 14.0 * row.depth as f32;
    if let Some(icon) = row.icon {
        icon.paint(p, pos2(x + 8.0, rect.center().y), if row.chosen { c.text } else { c.icon });
        x += 26.0;
    } else if row.depth > 0 {
        x += 12.0;
    }
    let arrow = Rect::from_min_max(pos2(rect.right() - 26.0, rect.top()), rect.max);
    let end = if row.group.is_some() { arrow.left() } else { rect.right() - 6.0 };
    if let Some(open) = row.group {
        fold_arrow(p, arrow.center(), open);
    }
    let text_right = end - if row.error || row.changed { 20.0 } else { 0.0 };
    let font = if row.chosen { Theme::bold(Theme::FONT) } else { Theme::font(Theme::FONT) };
    let color = if row.chosen || row.depth == 0 { c.text } else { c.text_tab };
    p.with_clip_rect(rect.with_max_x(text_right)).text(pos2(x, rect.center().y), Align2::LEFT_CENTER, row.label, font, color);
    let mark = pos2(end - 8.0, rect.center().y);
    if row.error {
        p.circle_filled(mark, 8.0, Theme::c().danger);
        p.text(mark, Align2::CENTER_CENTER, "!", Theme::bold(Theme::FONT), Color32::WHITE);
    } else if row.changed {
        p.circle_filled(mark, 3.5, Theme::accent());
    }
    let state = match (row.error, row.changed) {
        (true, _) => format!("{}, {}", row.label, tr("This page has errors.")),
        (false, true) => format!("{}, {}", row.label, tr("Changed from the default")),
        _ => row.label.to_string(),
    };
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListBoxOption, true, row.chosen, &state));
    let on_arrow = resp.interact_pointer_pos().is_some_and(|q| arrow.expand2(vec2(4.0, 0.0)).contains(q));
    let toggled = resp.clicked() && row.group.is_some() && (on_arrow || row.chosen);
    RowClick { chosen: resp.clicked() && !toggled, toggled }
}

/// The arrow of something that opens: it points down while it is open, and right while it is folded.
pub fn fold_arrow(p: &egui::Painter, at: egui::Pos2, open: bool) {
    let points = if open { [vec2(-3.5, -1.8), vec2(0.0, 1.8), vec2(3.5, -1.8)] } else { [vec2(-1.8, -3.5), vec2(1.8, 0.0), vec2(-1.8, 3.5)] };
    p.add(egui::Shape::line(points.map(|v| at + v).to_vec(), egui::Stroke::new(1.4, Theme::c().text_muted)));
}

/// The page's header: where it sits (the group, if any) in small type, its title, and one line on
/// what it is for.
pub fn header(ui: &mut Ui, group: Option<&str>, title: &str, description: &str) {
    ui.add_space(18.0);
    if let Some(g) = group {
        ui.label(RichText::new(g).color(Theme::c().text_muted));
        ui.add_space(2.0);
    }
    ui.label(RichText::new(title).font(Theme::bold(Theme::FONT_PAGE_TITLE)).color(Theme::c().text));
    ui.add_space(4.0);
    ui.scope(|ui| {
        ui.set_max_width(ui.available_width().min(Theme::CARD_MAX_WIDTH));
        ui.add(egui::Label::new(RichText::new(description).color(Theme::c().text_muted)).wrap());
    });
    ui.add_space(16.0);
}

/// How wide the cards of a page are, from edge to edge.
pub fn card_width(ui: &Ui) -> f32 {
    (ui.available_width() - 8.0).min(Theme::CARD_MAX_WIDTH + 2.0 * (f32::from(Theme::CARD_PAD) + 1.0))
}

/// A white card holding related settings, with its title above it; `width` fixes its width.
pub fn card<R>(ui: &mut Ui, title: &str, width: Option<f32>, add: impl FnOnce(&mut Ui) -> R) -> R {
    card_about(ui, title, "", width, add)
}

/// [`card`] with a line under its title on what it is for.
pub fn card_about<R>(ui: &mut Ui, title: &str, about: &str, width: Option<f32>, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::new()
        .outer_margin(Margin { left: 0, right: 8, top: 0, bottom: 14 })
        .show(ui, |ui| {
            ui.vertical(|ui| {
                if !title.is_empty() {
                    ui.label(RichText::new(tr(title)).font(Theme::bold(Theme::FONT)).color(Theme::c().text));
                }
                if !about.is_empty() {
                    ui.scope(|ui| {
                        ui.set_max_width(ui.available_width().min(Theme::CARD_MAX_WIDTH));
                        ui.add(egui::Label::new(RichText::new(tr(about)).color(Theme::c().text_muted)).wrap());
                    });
                }
                if !title.is_empty() || !about.is_empty() {
                    ui.add_space(6.0);
                }
                frame(ui, width, add)
            })
            .inner
        })
        .inner
}

/// The box of a card. Its rows bring their own space, which counts as the card's at its top and its end, so that a
/// card of rows and one of anything else have the same margin.
fn frame<R>(ui: &mut Ui, width: Option<f32>, add: impl FnOnce(&mut Ui) -> R) -> R {
    let mut card = egui::Frame::new()
        .fill(Theme::c().card)
        .stroke(egui::Stroke::new(1.0, Theme::c().card_border))
        .corner_radius(Theme::CARD_RADIUS)
        .inner_margin(Margin::same(Theme::CARD_PAD))
        .begin(ui);
    let inside = &mut card.content_ui;
    // Every card on a page is as wide as the page, up to a width that keeps its rows easy to follow; `width` asks for a
    // narrower one.
    let full = inside.available_width().min(Theme::CARD_MAX_WIDTH);
    let w = width.map_or(full, |w| w.min(full));
    inside.set_min_width(w);
    inside.set_max_width(w);
    let top = inside.cursor().min;
    inside.data_mut(|d| d.insert_temp(card_top(), top));
    // Controls stack top to bottom, whatever layout the card sits in.
    let shown = inside.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
        let out = add(ui);
        (out, after_row(ui))
    });
    let (out, ends_in_row) = shown.inner;
    if let Some(gap) = ends_in_row {
        card.frame.inner_margin.bottom -= (Theme::ROW_PAD + gap) as i8;
    }
    card.end(ui);
    out
}

/// Where the card being drawn starts.
fn card_top() -> egui::Id {
    egui::Id::unique("pages_dialog_card_top")
}

/// Where the last [`row`] ended.
fn last_row() -> egui::Id {
    egui::Id::unique("pages_dialog_last_row")
}

/// Marks the place reached as the end of a row, for one that has more under it than [`row`] drew.
pub fn end_row(ui: &Ui) {
    let end = ui.cursor().min;
    ui.data_mut(|d| d.insert_temp(last_row(), end));
}

/// When nothing came after the last row, how far under its end the next thing goes: rows drawn in a part of their own,
/// such as one that can be off, end a little higher than the card around them.
fn after_row(ui: &Ui) -> Option<f32> {
    let (end, here) = (ui.data(|d| d.get_temp::<egui::Pos2>(last_row()))?, ui.cursor().min);
    let gap = here.y - end.y;
    (end.x == here.x && (-0.5..=ui.spacing().item_spacing.y + 0.5).contains(&gap)).then_some(gap.max(0.0))
}

/// One setting in a card: its name and a line of help on the left, its control on the right in [`Theme::FIELD`] of room.
/// A control that takes all there is, is as wide as those over and under it.
pub fn setting(ui: &mut Ui, label: &str, help: &str, control: impl FnOnce(&mut Ui)) {
    setting_with(ui, label, help, Theme::FIELD, control);
}

/// [`setting`] whose control takes `room`: a small one leaves more to the text.
pub fn setting_with(ui: &mut Ui, label: &str, help: &str, room: f32, control: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        let text_width = (ui.available_width() - room - ui.spacing().item_spacing.x).max(140.0);
        ui.vertical(|ui| {
            ui.set_min_width(text_width);
            ui.set_max_width(text_width - 16.0);
            if help.is_empty() {
                // A one-line name sits level with the middle of its control.
                let text = ui.text_style_height(&egui::TextStyle::Body);
                ui.add_space(((Theme::CONTROL_HEIGHT - text) / 2.0).max(0.0));
            }
            ui.label(RichText::new(label).color(Theme::c().text));
            if !help.is_empty() {
                ui.label(RichText::new(help).size(Theme::FONT_SMALL).color(Theme::c().text_muted));
            }
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), control);
    });
}

/// A setting that is on or off: its name (and a line of help) on the left, a switch on the right.
pub fn switch(ui: &mut Ui, on: &mut bool, label: &str, help: &str) -> egui::Response {
    let mut resp = None;
    row(ui, |ui| {
        setting_with(ui, label, help, Theme::TOGGLE[0], |ui| resp = Some(crate::widgets::toggle(ui, on, label)));
    });
    resp.unwrap_or_else(|| ui.label(""))
}

/// A row of a card: the same height and padding whatever it holds, with a thin line between it
/// and the row right above it.
pub fn row(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    let here = ui.cursor().min;
    if let Some(gap) = after_row(ui) {
        ui.add_space(-gap);
        hairline(ui);
    }
    if ui.data(|d| d.get_temp(card_top())) != Some(here) {
        ui.add_space(Theme::ROW_PAD);
    }
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
        ui.set_min_height(Theme::CONTROL_HEIGHT);
        add(ui);
    });
    // The space egui left under the row is part of the row's own.
    ui.add_space((Theme::ROW_PAD - ui.spacing().item_spacing.y).max(0.0));
    end_row(ui);
}

/// One cell of a [`table_row`]: a setting to change, or a fixed state with the reason on hover.
pub enum Cell<'a> {
    Edit(&'a mut bool),
    Never,
    /// The column means nothing for this row.
    Empty,
}

/// The column names over a set of [`table_row`]s, right-aligned over their cells.
pub fn table_header(ui: &mut Ui, columns: &[&str]) {
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            for c in columns.iter().rev() {
                ui.add_sized([Theme::TABLE_CELL, 18.0], egui::Label::new(RichText::new(tr(c)).size(Theme::FONT_SMALL).color(Theme::c().text_muted)));
            }
        });
    });
    divider(ui);
}

/// A row of a small table of switches: its name on the left and a cell under each column (one
/// cell alone says whether a fixed feature is on).
pub fn table_row(ui: &mut Ui, label: &str, cells: Vec<Cell<'_>>) {
    table_row_with(ui, label, "", cells);
}

/// [`table_row`] with a tooltip on its name.
pub fn table_row_with(ui: &mut Ui, label: &str, help: &str, cells: Vec<Cell<'_>>) {
    row(ui, |ui| {
        ui.horizontal(|ui| {
            let name = ui.label(RichText::new(tr(label)).color(Theme::c().text));
            if !help.is_empty() {
                name.on_hover_text(tr(help));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                for cell in cells.into_iter().rev() {
                    ui.allocate_ui_with_layout(
                        vec2(Theme::TABLE_CELL, Theme::TOGGLE[1]),
                        egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
                        |ui| match cell {
                            Cell::Edit(v) => {
                                ui.vertical_centered(|ui| crate::widgets::toggle(ui, v, &tr(label)));
                            }
                            Cell::Empty => {}
                            Cell::Never => {
                                ui.label(RichText::new("—").color(Theme::c().text_disabled)).on_hover_text(tr(crate::widgets::NOT_YET));
                            }
                        },
                    );
                }
            });
        });
    });
}

/// A setting with a number: its name on the left, the field on the right; the field's tooltip
/// gives the range.
pub fn number<T: egui::emath::Numeric>(ui: &mut Ui, label: &str, v: &mut T, range: std::ops::RangeInclusive<T>) -> egui::Response {
    number_with(ui, label, "", v, range)
}

/// [`number`] with a line of help under its label.
pub fn number_with<T: egui::emath::Numeric>(ui: &mut Ui, label: &str, help: &str, v: &mut T, range: std::ops::RangeInclusive<T>) -> egui::Response {
    let mut resp = None;
    row(ui, |ui| {
        setting_with(ui, label, help, Theme::NUMBER_FIELD, |ui| {
            let field = spin(ui, v, range);
            let (enabled, value) = (ui.is_enabled(), v.to_f64());
            field.widget_info(|| egui::WidgetInfo { label: Some(label.to_string()), ..egui::WidgetInfo::drag_value(enabled, value) });
            resp = Some(field);
        })
    });
    resp.unwrap_or_else(|| ui.label(""))
}

/// A number field whose tooltip gives its range.
pub fn spin<T: egui::emath::Numeric>(ui: &mut Ui, v: &mut T, range: std::ops::RangeInclusive<T>) -> egui::Response {
    let tip = tr("Range: {0} to {1}").replace("{0}", &range.start().to_f64().to_string()).replace("{1}", &range.end().to_f64().to_string());
    // A pixel is a hundredth of a range as small as a threshold's, and one of anything else.
    let speed = if range.end().to_f64() - range.start().to_f64() <= 1.0 { 0.01 } else { 1.0 };
    ui.add_sized([Theme::NUMBER_FIELD, Theme::CONTROL_HEIGHT], egui::DragValue::new(v).speed(speed).range(range)).on_hover_text(tip)
}

/// A setting whose control is a drop-down or anything else: name on the left, `control` right.
pub fn field(ui: &mut Ui, label: &str, help: &str, control: impl FnOnce(&mut Ui)) {
    row(ui, |ui| setting(ui, label, help, control));
}

/// A setting that is typed or picked: its name in a column of its own, with the control right after it and `help`
/// under the control.
pub fn entry(ui: &mut Ui, label: &str, help: &str, control: impl FnOnce(&mut Ui)) {
    row(ui, |ui| {
        ui.horizontal(|ui| {
            ui.allocate_ui_with_layout(vec2(Theme::ENTRY_LABEL, Theme::CONTROL_HEIGHT), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.set_min_width(Theme::ENTRY_LABEL);
                ui.add(egui::Label::new(RichText::new(label).color(Theme::c().text)).truncate());
            });
            control(ui);
        });
        if !help.is_empty() {
            help_line(ui, Theme::ENTRY_LABEL, help);
        }
    });
}

/// Help on the [`entry`]s over it, under their controls.
pub fn help_under(ui: &mut Ui, help: &str) {
    help_line(ui, Theme::ENTRY_LABEL, help);
}

/// Anything else under the controls of the [`entry`]s over it.
pub fn under(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.add_space(Theme::ENTRY_LABEL + ui.spacing().item_spacing.x);
        add(ui);
    });
}

/// Help in small type, `indent` from the left. It wraps at the card's width: a label in a row would
/// otherwise stay on one line and widen the card and the dialog around it.
fn help_line(ui: &mut Ui, indent: f32, help: &str) {
    ui.scope(|ui| {
        // As high as its text, not as a control.
        ui.spacing_mut().interact_size.y = 0.0;
        ui.horizontal(|ui| {
            ui.add_space(indent + ui.spacing().item_spacing.x);
            ui.add(egui::Label::new(RichText::new(help).size(Theme::FONT_SMALL).color(Theme::c().text_muted)).wrap());
        });
    });
}

/// One of a group of choices in a card: a radio button with a line of help under it.
pub fn choice(ui: &mut Ui, selected: bool, label: &str, help: &str) -> egui::Response {
    let resp = ui.radio(selected, RichText::new(label).color(Theme::c().text));
    if !help.is_empty() {
        // Close under its name: the button is higher than its text.
        ui.add_space(-8.0);
        help_line(ui, Theme::CFG_INDENT - ui.spacing().item_spacing.x, help);
    }
    resp
}

/// Something a page tells and can't be changed, such as an allowance: its name on the left, the value on the right.
pub fn fact(ui: &mut Ui, label: &str, value: impl Into<String>) {
    field(ui, label, "", |ui| _ = ui.label(value.into()));
}

/// What [`path_row`] looks for.
#[derive(Clone, Copy, Debug)]
pub enum Browse<'a> {
    Folder,
    /// A file with one of these extensions, called this in the system's window; any file when there are none.
    File(&'a str, &'a [&'a str]),
}

/// A row for a folder or a file: its path and a button that chooses another, which is returned. A `shown` that is a
/// `&str` can be read and copied, not typed in. `extra` puts something between them.
pub fn path_row(ui: &mut Ui, name: &str, help: &str, shown: &mut dyn egui::TextBuffer, browse: Browse<'_>, extra: impl FnOnce(&mut Ui)) -> Option<String> {
    let mut picked = None;
    field(ui, name, help, |ui| {
        if ui.button(tr("Choose...")).clicked() {
            let mut window = rfd::FileDialog::new().set_title(name);
            let now = std::path::Path::new(shown.as_str().trim());
            let start = if matches!(browse, Browse::Folder) { Some(now) } else { now.parent() };
            if let Some(start) = start.filter(|p| p.is_dir()) {
                window = window.set_directory(start);
            }
            picked = match browse {
                Browse::Folder => window.pick_folder(),
                Browse::File(_, []) => window.pick_file(),
                Browse::File(kind, extensions) => window.add_filter(tr(kind), extensions).pick_file(),
            };
        }
        extra(ui);
        let hint = tr(if matches!(browse, Browse::Folder) { "Choose a folder" } else { "Choose a file" });
        let edit = ui.add(egui::TextEdit::singleline(shown).desired_width(f32::INFINITY).hint_text(hint));
        edit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, name));
        if !shown.as_str().is_empty() {
            edit.on_hover_text(shown.as_str());
        }
    });
    picked.map(|p| p.display().to_string())
}

/// The thin line between two settings in a card.
pub fn divider(ui: &mut Ui) {
    ui.add_space(6.0);
    hairline(ui);
    ui.add_space(7.0);
}

/// A thin line across a card, at the place reached.
fn hairline(ui: &Ui) {
    let r = ui.available_rect_before_wrap();
    ui.painter().hline(r.x_range(), ui.cursor().top(), egui::Stroke::new(1.0, Theme::c().card_divider));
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
    let (fill, mark) = match kind {
        Note::Info => (Theme::c().note_info, CellMark::Opportunity),
        Note::Warning => (Theme::c().note_warning, CellMark::Warning),
        Note::Success => (Theme::c().note_success, CellMark::Current),
        Note::Error => (Theme::c().note_error, CellMark::Issue),
    };
    egui::Frame::new()
        .fill(fill)
        .corner_radius(Theme::CARD_RADIUS)
        .inner_margin(Margin::symmetric(12, 10))
        .outer_margin(Margin { right: 8, ..Margin::ZERO })
        .show(ui, |ui| {
            // As wide as the cards under it.
            ui.set_width(ui.available_width().min(Theme::CARD_MAX_WIDTH + 2.0 * (f32::from(Theme::CARD_PAD) + 1.0 - 12.0)));
            ui.horizontal_top(|ui| {
                // Level with the first line; the others start under it.
                let (at, _) = ui.allocate_exact_size(vec2(CellMark::WIDTH, ui.text_style_height(&egui::TextStyle::Body)), Sense::hover());
                mark.paint(ui.painter(), at.left_center() + vec2(8.0, 0.0));
                ui.vertical(|ui| {
                    ui.spacing_mut().interact_size.y = 0.0;
                    ui.add(egui::Label::new(RichText::new(text).color(Theme::c().text)).wrap());
                    add(ui);
                });
            });
        });
    ui.add_space(14.0);
}

/// The footer's status line: how many errors there are, listed on hover. Nothing when all is well.
pub fn status<S: AsRef<str>>(ui: &mut Ui, errors: &[S]) {
    if !errors.is_empty() {
        let msg = tr("{n} unresolved error(s)").replace("{n}", &errors.len().to_string());
        let (at, _) = ui.allocate_exact_size(vec2(CellMark::WIDTH - ui.spacing().item_spacing.x, Theme::CONTROL_HEIGHT), Sense::hover());
        CellMark::Issue.paint(ui.painter(), at.left_center() + vec2(8.0, 0.0));
        ui.colored_label(Theme::c().danger, msg).on_hover_text(errors.iter().map(|e| tr(e.as_ref())).collect::<Vec<_>>().join("\n"));
    }
}

/// The footer: the status line on the left (how many errors, listed on hover), Cancel
/// and OK on the right. OK is off while there are errors. Returns (OK, Cancel).
pub fn footer<S: AsRef<str>>(ui: &mut Ui, errors: &[S]) -> (bool, bool) {
    let mut out = (false, false);
    ui.horizontal(|ui| {
        status(ui, errors);
        match crate::widgets::ok_cancel(ui, errors.is_empty()) {
            Some(true) => out.0 = true,
            Some(false) => out.1 = true,
            None => {}
        }
    });
    out
}

/// What a page shows in place of an empty list: what isn't there yet, in the middle, with a drawing over it.
pub fn empty(ui: &mut Ui, icon: Icon, text: &str) {
    ui.add_space(28.0);
    ui.vertical_centered(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(48.0, 48.0), Sense::hover());
        ui.painter().circle_filled(rect.center(), 24.0, Theme::selection_on(Theme::c().dialog_page));
        icon.paint(ui.painter(), rect.center(), Theme::c().icon);
        ui.add_space(6.0);
        ui.label(RichText::new(text).color(Theme::c().text_muted));
    });
    ui.add_space(8.0);
}

/// The button that adds to a list; the page's main one while there is nothing in it.
pub fn add_button(ui: &mut Ui, room: bool, first: bool) -> bool {
    let text = tr("+ Add");
    if first { crate::widgets::primary_button(ui, &text, room).clicked() } else { ui.add_enabled(room, egui::Button::new(text)).clicked() }
}

/// Buttons in the middle of the page, as under [`empty`].
pub fn centred<R>(ui: &mut Ui, id: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    // How wide they are is known once they were drawn.
    let key = ui.scope_id().with(id);
    let width: Option<f32> = ui.data(|d| d.get_temp(key));
    ui.horizontal(|ui| {
        ui.add_space((ui.available_width() - width.unwrap_or_default()).max(0.0) / 2.0);
        let shown = ui.scope(|ui| ui.horizontal(add).inner);
        let now = shown.response.rect.width();
        if width != Some(now) {
            ui.data_mut(|d| d.insert_temp(key, now));
            ui.ctx().request_discard("the width of centred buttons");
        }
        shown.inner
    })
    .inner
}

/// What a row of a [`NamedList`] says at its right end about its item: cut off where the name's half starts.
pub fn detail(p: &egui::Painter, row: Rect, text: &str) {
    let shown = cut(p, text, row.width() * 0.5, Theme::c().text_muted);
    p.galley(pos2(row.right() - 10.0 - shown.size().x, row.center().y - shown.size().y / 2.0), shown, Theme::c().text_muted);
}

/// One line of text, cut off at `width`.
fn cut(p: &egui::Painter, text: &str, width: f32, color: Color32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), Theme::font(Theme::FONT), color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width);
    p.layout_job(job)
}

/// A list of things with a name, one of them picked, and the buttons that add, copy, remove and
/// order them.
pub struct NamedList<T> {
    pub max: usize,
    /// The one that can't be used as it is, shown in red.
    pub bad: Option<usize>,
    pub name: fn(&mut T) -> &mut String,
    /// Where the names start, after what `paint` draws.
    pub indent: f32,
    /// Whether there is a button that empties the list.
    pub delete_all: bool,
    /// Names used elsewhere, which a new one can't have either.
    pub taken: Vec<String>,
}

impl<T: Clone> NamedList<T> {
    /// `paint` draws on a row beside its name; `add` draws the first buttons and returns what to add.
    /// The new one and copies get a number when their name is taken.
    pub fn show(
        &self,
        ui: &mut Ui,
        items: &mut Vec<T>,
        row: &mut Option<usize>,
        paint: impl Fn(&egui::Painter, egui::Rect, &T),
        add: impl FnOnce(&mut Ui, &[T]) -> Option<T>,
    ) {
        let mut picked = Self::picked(items, *row);
        *row = picked;
        for (i, item) in items.iter_mut().enumerate() {
            let on = *row == Some(i);
            let (r, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), Theme::CONTROL_HEIGHT), egui::Sense::click());
            if on {
                ui.painter().rect_filled(r, Theme::radius(), Theme::selection_on(Theme::c().surface));
            } else if resp.hovered() {
                ui.painter().rect_filled(r, Theme::radius(), Theme::row_hover(Theme::c().surface));
            }
            let painter = ui.painter().with_clip_rect(r);
            paint(&painter, r, item);
            let name = (self.name)(item).trim();
            let name = if name.is_empty() { tr("(no name)") } else { name.to_string() };
            let text = if self.bad == Some(i) { Theme::c().danger } else { Theme::c().text };
            let shown = cut(&painter, &name, r.width() * 0.45, text);
            painter.galley(r.left_center() + egui::vec2(self.indent, -shown.size().y / 2.0), shown, text);
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListBoxOption, true, on, &name));
            if resp.clicked() {
                picked = Some(i);
            }
        }
        *row = picked;
        ui.add_space(6.0);
        self.buttons(ui, items, row, add);
    }

    /// The picked row, or the first one when that isn't there.
    fn picked(items: &[T], row: Option<usize>) -> Option<usize> {
        row.filter(|i| *i < items.len()).or_else(|| items.len().checked_sub(1).map(|_| 0))
    }

    /// The buttons under the list, for a page that draws the rows itself; see [`Self::show`]. An
    /// empty list has only those that add to it.
    pub fn buttons(&self, ui: &mut Ui, items: &mut Vec<T>, row: &mut Option<usize>, add: impl FnOnce(&mut Ui, &[T]) -> Option<T>) {
        let mut picked = Self::picked(items, *row);
        if items.is_empty() {
            if let Some(mut new) = centred(ui, "add", |ui| add(ui, items)) {
                self.rename(items, &mut new);
                items.push(new);
                picked = Some(0);
            }
            *row = picked;
            return;
        }
        ui.horizontal_wrapped(|ui| {
            if let Some(mut new) = add(ui, items) {
                self.rename(items, &mut new);
                items.push(new);
                picked = Some(items.len() - 1);
            }
            let n = items.len();
            let at = picked.filter(|i| *i < n);
            ui.add_space(6.0);
            if row_icon(ui, n < self.max && at.is_some(), Glyph::Copy, &tr("Make a Copy")).clicked()
                && let Some(i) = at
                && let Some(mut copy) = items.get(i).cloned()
            {
                self.rename(items, &mut copy);
                items.insert(i + 1, copy);
                picked = Some(i + 1);
            }
            if row_icon(ui, at.is_some(), Glyph::Bin, &tr("Remove")).clicked()
                && let Some(i) = at
            {
                items.remove(i);
                picked = items.len().checked_sub(1).map(|last| i.min(last));
            }
            if row_icon(ui, at.is_some_and(|i| i > 0), Glyph::ArrowUp, &tr("Move Up")).clicked()
                && let Some(i) = at
            {
                items.swap(i, i - 1);
                picked = Some(i - 1);
            }
            if row_icon(ui, at.is_some_and(|i| i + 1 < n), Glyph::ArrowDown, &tr("Move Down")).clicked()
                && let Some(i) = at
            {
                items.swap(i, i + 1);
                picked = Some(i + 1);
            }
            let more = row_icon(ui, true, Glyph::More, &tr("More"));
            let (mut sort, mut delete_all) = (false, false);
            crate::widgets::dropdown(&more, |ui| {
                sort = ui.add_enabled(n > 1, egui::Button::new(tr("Sort by Name")).frame(false)).clicked();
                if self.delete_all {
                    let text = RichText::new(tr("Delete All")).color(Theme::c().danger);
                    delete_all = ui.add(egui::Button::new(text).frame(false)).clicked();
                }
                if sort || delete_all {
                    ui.close();
                }
            });
            if sort {
                let name = at.and_then(|i| items.get_mut(i)).map(|t| (self.name)(t).clone());
                items.sort_by_cached_key(|t| (self.name)(&mut t.clone()).to_lowercase());
                picked = name.and_then(|name| items.iter_mut().position(|t| *(self.name)(t) == name));
            }
            if delete_all {
                items.clear();
                picked = None;
            }
        });
        *row = picked;
    }

    /// Adds a number to a name another one has.
    pub fn rename(&self, items: &mut [T], new: &mut T) {
        let mut taken: Vec<String> = items.iter_mut().map(|t| (self.name)(t).trim().to_lowercase()).collect();
        taken.extend(self.taken.iter().map(|name| name.trim().to_lowercase()));
        let name = (self.name)(new);
        let base = name.trim().to_string();
        for i in 2.. {
            if !taken.contains(&name.trim().to_lowercase()) {
                break;
            }
            *name = format!("{base} {i}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_hand::Hand;

    #[test]
    fn a_list_copies_orders_sorts_and_empties() {
        let hand = Hand::new();
        let (mut items, mut row) = (["b", "c", "a"].map(String::from).to_vec(), Some(0));
        let list = NamedList { max: 4, bad: None, name: |s: &mut String| s, indent: 10.0, delete_all: true, taken: Vec::new() };
        let mut after = |names: &[&str]| {
            for name in names {
                hand.click(name, &mut |ui| list.show(ui, &mut items, &mut row, |_, _, _| {}, |_, _| None));
            }
            (items.join(","), row)
        };
        assert_eq!(after(&["Make a Copy"]), ("b,b 2,c,a".into(), Some(1)), "the copy is the picked one");
        assert_eq!(after(&["Make a Copy"]), ("b,b 2,c,a".into(), Some(1)), "there is no room for another");
        assert_eq!(after(&["a", "Move Up"]), ("b,b 2,a,c".into(), Some(2)));
        assert_eq!(after(&["More", "Sort by Name"]), ("a,b,b 2,c".into(), Some(0)), "the same one stays picked");
        assert_eq!(after(&["c", "Remove"]), ("a,b,b 2".into(), Some(2)));
        assert_eq!(after(&["More", "Delete All"]), (String::new(), None));
    }

    #[test]
    fn a_name_used_elsewhere_is_taken_too() {
        let list = NamedList { max: 9, bad: None, name: |s: &mut String| s, indent: 10.0, delete_all: false, taken: vec!["Prompt".into(), "prompt 3".into()] };
        let mut new = "Prompt".to_string();
        list.rename(&mut ["Prompt 2".to_string()], &mut new);
        assert_eq!(new, "Prompt 4");
    }
}
