//! Theme tokens. Every colour and size the panels use comes from here (light theme).
//! The values are recorded in MECHANICS.md with their source.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use egui::{Color32, CornerRadius, FontData, FontFamily, FontId, Stroke, Style, TextStyle, Visuals};

pub struct Theme;

/// The accent colour in use, as 0xRRGGBB.
static ACCENT: AtomicU32 = AtomicU32::new(0x82b544);
/// Whether the dark palette is in use.
static DARK: AtomicBool = AtomicBool::new(false);

impl Theme {
    // Accent and status colours. The accent can be changed in Settings › User Interface.
    pub const DEFAULT_ACCENT: Color32 = Color32::from_rgb(0x82, 0xb5, 0x44);

    // Surfaces (DESIGN.md).
    // The Settings and Crawl Config dialogs: a sidebar with the page list, a lighter page with
    // white cards of settings, and a footer strip.
    // The coloured notes at the top of a dialog page.
    /// Slice colours in order: distinct hues, each at least 3:1 against the graph's background in
    /// both themes, so neighbouring slices and small ones stay easy to tell apart.
    pub const CHART_SERIES: [Color32; 11] = [
        Color32::from_rgb(0x5e, 0x9e, 0x2f),
        Color32::from_rgb(0x3f, 0x7c, 0xc4),
        Color32::from_rgb(0xc4, 0x7f, 0x0a),
        Color32::from_rgb(0x8e, 0x5b, 0xb5),
        Color32::from_rgb(0x1f, 0x93, 0x8a),
        Color32::from_rgb(0xc8, 0x4b, 0x3c),
        Color32::from_rgb(0x8a, 0x8f, 0x1c),
        Color32::from_rgb(0x5f, 0x6f, 0x94),
        Color32::from_rgb(0xc2, 0x4f, 0x8c),
        Color32::from_rgb(0x9c, 0x6b, 0x3c),
        Color32::from_rgb(0x7f, 0x7f, 0x7f),
    ];
    /// Response classes, by meaning: blocked by robots.txt (grey), no response (rose), success
    /// (green), redirect (amber), client error (red-orange), server error (wine).
    pub const RESPONSE_COLOURS: [Color32; 6] = [
        Color32::from_rgb(0x80, 0x80, 0x80),
        Color32::from_rgb(0xd9, 0x6f, 0x86),
        Color32::from_rgb(0x5e, 0x9e, 0x2f),
        Color32::from_rgb(0xc4, 0x7f, 0x0a),
        Color32::from_rgb(0xd9, 0x53, 0x2a),
        Color32::from_rgb(0xb0, 0x46, 0x7a),
    ];
    /// File types, in the order of the Internal tab's filters and in the colours people know them by:
    /// HTML orange, JavaScript yellow and CSS blue as in their logos, images green, media purple, fonts teal, XML indigo,
    /// PDF red, plugins olive, other grey, unknown slate. Neighbours differ for colour-blind people too.
    pub const TYPE_COLOURS: [Color32; 11] = [
        Color32::from_rgb(0xe3, 0x4f, 0x26),
        Color32::from_rgb(0xf7, 0xdf, 0x1e),
        Color32::from_rgb(0x15, 0x72, 0xb6),
        Color32::from_rgb(0x2e, 0x9e, 0x4f),
        Color32::from_rgb(0xa0, 0x4f, 0xc4),
        Color32::from_rgb(0x1f, 0x93, 0x8a),
        Color32::from_rgb(0x6d, 0x6f, 0xc9),
        Color32::from_rgb(0xcf, 0x1f, 0x45),
        Color32::from_rgb(0x8a, 0x8f, 0x1c),
        Color32::from_rgb(0x80, 0x80, 0x80),
        Color32::from_rgb(0x4f, 0x77, 0xb0),
    ];
    /// Drawn around what has the yellow of [`Theme::TYPE_COLOURS`] on a light ground, where it is too pale alone.
    pub const YELLOW_EDGE: Color32 = Color32::from_rgb(0xa0, 0x86, 0x00);
    /// Issue marks besides the theme's danger red: warnings and medium priority (amber),
    /// opportunities (blue), low priority (green). Each is at least 3:1 on a table row.
    pub const MARK_AMBER: Color32 = Color32::from_rgb(0xc4, 0x7f, 0x0a);
    pub const MARK_BLUE: Color32 = Color32::from_rgb(0x3f, 0x7c, 0xc4);
    pub const MARK_GREEN: Color32 = Color32::from_rgb(0x5e, 0x9e, 0x2f);
    pub const FONT_CHART_TITLE: f32 = 17.0;
    /// Dashboard (values read from the original's stylesheet and layout code):
    /// - the grid cell, the board, its dot lattice (every half cell), a widget and its border;
    /// - the add button's fill and the tints for an allowed or blocked drop;
    /// - the smallest size a widget can be resized to.
    pub const DASH_CELL: f32 = 50.0;
    pub const DASH_MIN_W: f32 = 150.0;
    pub const DASH_MIN_H: f32 = 100.0;
    pub const FONT_DASH_TITLE: f32 = 13.0;
    /// The original's 15 chart colours.
    pub const DASH_PALETTE: [Color32; 15] = [
        Color32::from_rgb(0xab, 0xb7, 0xd8),
        Color32::from_rgb(0x6d, 0x7b, 0xba),
        Color32::from_rgb(0x2a, 0x55, 0xb5),
        Color32::from_rgb(0xdc, 0xf9, 0xc2),
        Color32::from_rgb(0xbb, 0xdd, 0x5e),
        Color32::from_rgb(0x73, 0xb7, 0x2b),
        Color32::from_rgb(0xff, 0xeb, 0x99),
        Color32::from_rgb(0xfe, 0xd3, 0x65),
        Color32::from_rgb(0xfc, 0xbb, 0x31),
        Color32::from_rgb(0xff, 0x8d, 0x8d),
        Color32::from_rgb(0xc9, 0x2d, 0x2d),
        Color32::from_rgb(0x7c, 0x14, 0x14),
        Color32::from_rgb(0xff, 0xbc, 0x2b),
        Color32::from_rgb(0x84, 0x84, 0x84),
        Color32::from_rgb(0x44, 0x44, 0x44),
    ];
    /// A row of the tab list with tick boxes, and its type size.
    /// Configuration dialog: tree width range, page insets and spacing, section margins (from the
    /// modelled program's layout), title size (estimated).
    pub const CFG_TREE_MIN: f32 = 140.0;
    pub const CFG_TREE_MAX: f32 = 305.0;
    pub const CFG_TREE_DEFAULT: f32 = 230.0;
    /// The Software Update dialog's width and the most height its release notes take.
    pub const UPDATE_WIDTH: f32 = 520.0;
    pub const UPDATE_NOTES_HEIGHT: f32 = 280.0;
    /// The app icon beside the product name in the top bar.
    pub const LOGO_SIZE: f32 = 26.0;
    /// The Settings dialog's list width (the modelled program's default for settings windows).
    pub const SETTINGS_TREE: f32 = 200.0;
    pub const CFG_INSET: f32 = 10.0;
    pub const PAGE_ROW_HEIGHT: f32 = 32.0;
    pub const ROW_RADIUS: u8 = 6;
    pub const CARD_RADIUS: u8 = 8;
    pub const CARD_PAD: i8 = 16;
    /// The widest a card on a settings page grows, so its rows stay easy to follow.
    pub const CARD_MAX_WIDTH: f32 = 760.0;
    /// Space above and below each row of settings in a card.
    pub const ROW_PAD: f32 = 7.0;
    /// The column of names before the fields of a card.
    pub const ENTRY_LABEL: f32 = 130.0;
    /// The width of one column of a small table of switches (Crawl, Store).
    pub const TABLE_CELL: f32 = 72.0;
    /// The width of a number field in a settings row.
    pub const NUMBER_FIELD: f32 = 90.0;
    /// A dialog's title bar and its close button.
    pub const DIALOG_TITLE_HEIGHT: f32 = 40.0;
    pub const DIALOG_RADIUS: u8 = 10;
    pub const DIALOG_CLOSE: f32 = 26.0;
    /// Space around a dialog's contents, under its title bar.
    pub const DIALOG_PAD: i8 = 18;
    /// The accent line under the selected tab.
    pub const TAB_LINE: f32 = 2.5;
    /// The width of a URL or user-agent field in a settings row.
    pub const URL_FIELD: f32 = 340.0;
    /// The room of a drop-down or text field at the right of a card's row: the same for all, so their edges line up.
    pub const FIELD: f32 = 280.0;
    /// A button at the end of a line of a list: a drawing with no box.
    pub const ROW_ICON: f32 = 24.0;
    pub const FONT_PAGE_TITLE: f32 = 20.0;
    /// Help lines under a setting.
    pub const FONT_SMALL: f32 = 11.5;
    /// The switch that turns a setting on or off.
    pub const TOGGLE: [f32; 2] = [34.0, 20.0];
    /// The least width of a dialog's OK and Cancel buttons.
    pub const DIALOG_BUTTON: f32 = 88.0;
    pub const CFG_GAP: f32 = 15.0;
    pub const CFG_SECTION_TOP: i8 = 15;
    pub const CFG_SECTION_PAD: i8 = 10;
    pub const CFG_SECTION_OUTER: i8 = 5;
    pub const CFG_INDENT: f32 = 24.0;
    pub const CFG_SAMPLE: f32 = 180.0;
    pub const FONT_CFG_TITLE: f32 = 18.0;
    pub const CHECK_MENU_ROW: f32 = 26.5;
    pub const FONT_MENU: f32 = 14.0;
    /// Where a drop-down line's text starts, after the room for its tick.
    pub const DROPDOWN_TEXT_X: f32 = 28.0;
    pub const FONT_LEGEND: f32 = 14.0;
    /// Width of a data table's scroll bars.
    pub const TABLE_SCROLL_BAR: f32 = 12.0;

    // Text.

    // The dark top bar (not affected by theme in the original either).

    // Sizes (points; DESIGN.md).
    pub const RADIUS: u8 = 5;
    pub const FONT: f32 = 13.0;
    pub const FONT_TAB: f32 = 13.0;
    pub const FONT_TOOLBAR: f32 = 15.0;
    pub const FONT_URL: f32 = 15.0;
    pub const FONT_EMPTY: f32 = 20.0;
    /// A data-table row, its rule included (roomier than the original's 20 pt).
    pub const ROW_HEIGHT: f32 = 25.0;
    pub const HEADER_HEIGHT: f32 = 28.0;
    pub const TAB_HEIGHT: f32 = 28.0;
    pub const TAB_PAD: f32 = 10.0;
    pub const TAB_GAP: f32 = 2.0;
    pub const TOOLBAR_HEIGHT: f32 = 50.0;
    pub const TOOLBAR_CONTROL_HEIGHT: f32 = 34.0;
    pub const MENU_HEIGHT: f32 = 22.0;
    pub const STATUS_HEIGHT: f32 = 28.0;
    pub const FILTER_BAR_HEIGHT: f32 = 44.0;
    pub const CONTROL_HEIGHT: f32 = 28.0;
    pub const TABLE_STATUS_HEIGHT: f32 = 24.0;
    pub const ROW_NUMBER_WIDTH: f32 = 40.0;
    /// How far a bar's controls sit from its top: centred in the filter bar.
    pub const BAR_INSET: f32 = (Self::FILTER_BAR_HEIGHT - Self::CONTROL_HEIGHT) / 2.0;
    /// Space between a table cell's edge and its text.
    pub const CELL_PAD: f32 = 10.0;
    pub const SPLITTER: f32 = 7.0;
    pub const RIGHT_PANE: f32 = 612.0;
    pub const LOWER_PANE: f32 = 318.0;

    pub fn font(size: f32) -> FontId {
        FontId::new(size, FontFamily::Proportional)
    }

    pub fn bold(size: f32) -> FontId {
        FontId::new(size, FontFamily::Name("bold".into()))
    }

    pub fn mono(size: f32) -> FontId {
        FontId::new(size, FontFamily::Monospace)
    }

    /// The plain, always-drawn scroll bars of the original's lists and tables.
    pub fn table_scroll() -> egui::style::ScrollStyle {
        let mut s = egui::style::ScrollStyle::solid();
        s.bar_width = Self::TABLE_SCROLL_BAR;
        s.bar_inner_margin = 1.0;
        s.handle_min_length = 20.0;
        s.dormant_background_opacity = 1.0;
        s.active_background_opacity = 1.0;
        s.interact_background_opacity = 1.0;
        s.dormant_handle_opacity = 0.75;
        s.active_handle_opacity = 0.85;
        s.interact_handle_opacity = 1.0;
        s.fade.strength = 0.0;
        s
    }

    /// The accent colour: the selection, the active tab, the frame of the focused table.
    pub fn accent() -> Color32 {
        let v = ACCENT.load(Ordering::Relaxed);
        Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
    }

    /// The accent at a fifth of its strength, over a light background (progress, highlights).
    pub fn accent_alpha() -> Color32 {
        Self::accent().gamma_multiply(0.2)
    }

    /// A chosen row (table, tree, page list): a soft tint of the accent over `base`, so its text
    /// keeps its own colour and stays readable whatever accent is picked.
    pub fn selection_on(base: Color32) -> Color32 {
        Self::selection_mix(base, Self::accent(), Self::is_dark())
    }

    fn selection_mix(base: Color32, accent: Color32, dark: bool) -> Color32 {
        base.lerp_to_gamma(accent, if dark { 0.32 } else { 0.26 })
    }

    /// A row under the pointer: the faintest step from `base` toward the text colour.
    pub fn row_hover(base: Color32) -> Color32 {
        base.lerp_to_gamma(Self::c().text, if Self::is_dark() { 0.06 } else { 0.04 })
    }

    /// A chosen row over the table's background.
    pub fn selection() -> Color32 {
        Self::selection_on(Self::c().table_row)
    }

    /// The accent lightened (a button under the pointer).
    pub fn accent_light() -> Color32 {
        Self::accent().lerp_to_gamma(Color32::WHITE, 0.25)
    }

    /// Uses `c` as the accent from now on; call [`Theme::apply`] after it for egui's own widgets.
    /// The palette in use: light or dark.
    pub fn c() -> &'static Palette {
        if DARK.load(Ordering::Relaxed) { &Palette::DARK } else { &Palette::LIGHT }
    }

    /// The line around a slice whose own colour is too pale for the ground.
    pub fn slice_edge(fill: Color32, dark: bool) -> Option<Color32> {
        (!dark && Self::TYPE_COLOURS.get(1) == Some(&fill)).then_some(Self::YELLOW_EDGE)
    }

    pub fn is_dark() -> bool {
        DARK.load(Ordering::Relaxed)
    }

    /// Uses the dark palette (or the light one) from now on; call [`Theme::apply`] after it.
    pub fn set_dark(on: bool) {
        DARK.store(on, Ordering::Relaxed);
    }

    pub fn set_accent(c: Color32) {
        ACCENT.store(u32::from(c.r()) << 16 | u32::from(c.g()) << 8 | u32::from(c.b()), Ordering::Relaxed);
    }

    /// The accent of hue `degrees`, as saturated and as bright as the default green.
    pub fn accent_at(degrees: f32) -> Color32 {
        let d = egui::ecolor::Hsva::from(Self::DEFAULT_ACCENT);
        egui::ecolor::Hsva::new(degrees.rem_euclid(360.0) / 360.0, d.s, d.v, 1.0).into()
    }

    /// The hue of the default accent, in degrees.
    pub fn default_hue() -> f32 {
        egui::ecolor::Hsva::from(Self::DEFAULT_ACCENT).h * 360.0
    }

    /// WCAG contrast ratio of two colours.
    pub fn contrast(a: Color32, b: Color32) -> f32 {
        let lum = |c: Color32| {
            let ch = |v: u8| {
                let s = v as f32 / 255.0;
                if s <= 0.039_28 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * ch(c.r()) + 0.7152 * ch(c.g()) + 0.0722 * ch(c.b())
        };
        let (x, y) = (lum(a), lum(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    /// Black or white, whichever reads better on a colour someone chose.
    pub fn text_on(fill: Color32) -> Color32 {
        if Theme::contrast(Color32::BLACK, fill) >= Theme::contrast(Color32::WHITE, fill) { Color32::BLACK } else { Color32::WHITE }
    }

    /// A dialog's window: rounder than the panels, with a wide and faint shadow.
    pub fn dialog_frame() -> egui::Frame {
        let shade = if Self::is_dark() { 140 } else { 60 };
        egui::Frame::new().fill(Self::c().dialog_page).stroke(Stroke::new(1.0, Self::c().box_border)).corner_radius(Self::DIALOG_RADIUS).shadow(egui::Shadow {
            offset: [0, 12],
            blur: 40,
            spread: 0,
            color: Color32::from_black_alpha(shade),
        })
    }

    /// The controls inside a dialog: fields and buttons as high as each other, light with a thin
    /// border so that only what is off looks grey, and slim scroll bars.
    pub fn dialog_style(style: &mut Style) {
        let c = Self::c();
        style.spacing.interact_size.y = Self::CONTROL_HEIGHT;
        style.spacing.button_padding = egui::vec2(10.0, 6.0);
        style.spacing.item_spacing = egui::vec2(8.0, 5.0);
        style.spacing.icon_width = 16.0;
        style.spacing.icon_width_inner = 9.0;
        style.spacing.icon_spacing = 8.0;
        let scroll = &mut style.spacing.scroll;
        *scroll = egui::style::ScrollStyle::floating();
        scroll.floating_width = 5.0;
        scroll.bar_width = 9.0;
        scroll.floating_allocated_width = 9.0;
        scroll.dormant_background_opacity = 0.0;
        scroll.active_background_opacity = 0.0;
        scroll.interact_background_opacity = 0.0;
        // Always there, so a page that goes on below says so.
        scroll.dormant_handle_opacity = 0.25;
        scroll.active_handle_opacity = 0.35;
        scroll.interact_handle_opacity = 0.5;
        scroll.fade.strength = 0.0;
        let v = &mut style.visuals;
        // The outline of the field being typed in, and the selected words in it.
        let strong = Self::accent().lerp_to_gamma(if Self::is_dark() { Color32::WHITE } else { Color32::BLACK }, 0.3);
        v.selection.bg_fill = Self::selection_on(c.surface);
        v.selection.stroke = Stroke::new(1.5, strong);
        let w = &mut v.widgets;
        for state in [&mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
            state.corner_radius = CornerRadius::same(Self::ROW_RADIUS);
            state.weak_bg_fill = c.dialog_control;
            state.expansion = 0.0;
        }
        w.inactive.bg_fill = c.dialog_control;
        w.hovered.weak_bg_fill = c.dialog_control_hover;
        w.hovered.bg_fill = c.dialog_control_hover;
        w.hovered.bg_stroke = Stroke::new(1.0, c.border_strong);
        w.active.weak_bg_fill = c.control_hover;
        w.active.bg_fill = c.control_hover;
        w.active.fg_stroke = Stroke::new(1.5, c.text);
        w.active.bg_stroke = Stroke::new(1.5, Self::accent());
    }

    pub fn radius() -> CornerRadius {
        CornerRadius::same(Self::RADIUS)
    }

    /// egui's own visuals, set from the tokens.
    pub fn apply(ctx: &egui::Context) {
        let mut fonts = egui::FontDefinitions::default();
        // Roboto (Apache-2.0, assets/fonts/PROVENANCE.md) first; egui's own fonts stay as fallbacks for symbols.
        fonts.font_data.insert("roboto".into(), Arc::new(FontData::from_static(include_bytes!("../assets/fonts/Roboto-Regular.ttf"))));
        fonts.font_data.insert("roboto-bold".into(), Arc::new(FontData::from_static(include_bytes!("../assets/fonts/Roboto-Bold.ttf"))));
        let mut prop = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
        prop.insert(0, "roboto".into());
        let mut bold = prop.clone();
        if let Some(first) = bold.first_mut() {
            *first = "roboto-bold".into();
        }
        fonts.families.insert(FontFamily::Proportional, prop);
        fonts.families.insert(FontFamily::Name("bold".into()), bold);
        ctx.set_fonts(fonts);

        let mut style = Style::default();
        let mut v = if Self::is_dark() { Visuals::dark() } else { Visuals::light() };
        v.panel_fill = Self::c().background;
        v.window_fill = Self::c().status_bar;
        v.extreme_bg_color = Self::c().surface;
        v.faint_bg_color = Self::c().inner_alt;
        v.override_text_color = Some(Self::c().text);
        v.selection.bg_fill = Self::accent();
        v.selection.stroke = Stroke::new(1.0, Self::c().text_on_accent);
        v.hyperlink_color = Self::accent();
        v.window_corner_radius = Self::radius();
        v.menu_corner_radius = Self::radius();
        v.window_stroke = Stroke::new(1.0, Self::c().box_border);
        for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open, &mut v.widgets.noninteractive] {
            w.corner_radius = Self::radius();
        }
        v.widgets.noninteractive.bg_fill = Self::c().background;
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, Self::c().border);
        v.widgets.inactive.bg_fill = Self::c().base;
        v.widgets.inactive.weak_bg_fill = Self::c().control;
        v.widgets.inactive.bg_stroke = Stroke::new(1.0, Self::c().control_border);
        v.widgets.hovered.weak_bg_fill = Self::c().control_hover;
        v.widgets.hovered.bg_fill = Self::c().control_hover;
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, Self::accent());
        v.widgets.active.weak_bg_fill = Self::accent();
        v.widgets.active.bg_fill = Self::accent();
        // Also the title bar of the window in front: a quiet grey, not the accent.
        v.widgets.open.weak_bg_fill = Self::c().dialog_sidebar;
        style.visuals = v;
        style.text_styles = [
            (TextStyle::Small, Self::font(10.0)),
            (TextStyle::Body, Self::font(Self::FONT)),
            (TextStyle::Button, Self::font(Self::FONT)),
            (TextStyle::Heading, Self::font(16.0)),
            (TextStyle::Monospace, Self::mono(Self::FONT)),
        ]
        .into();
        style.spacing.item_spacing = egui::vec2(6.0, 4.0);
        style.spacing.button_padding = egui::vec2(8.0, 3.0);
        style.spacing.interact_size.y = 22.0;
        // Solid scroll bars without the edge fade: the original's lists keep a plain bar.
        style.spacing.scroll = Self::table_scroll();
        // Both the light and the dark style: the system setting must not bring egui defaults back.
        ctx.all_styles_mut(|s| *s = style.clone());
    }
}

/// The colours of one theme; [`Theme::c`] gives the one in use.
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    /// Small drawn icons and arrows on controls.
    pub icon: Color32,
    /// A border that has to stand out (a drop-down arrow's box).
    pub border_strong: Color32,
    /// A border that has to recede (a disabled control).
    pub border_faint: Color32,
    pub danger: Color32,
    pub orange: Color32,
    pub info_blue: Color32,
    pub mid_grey: Color32,
    pub base: Color32,
    pub background: Color32,
    pub inner: Color32,
    pub inner_alt: Color32,
    pub dialog_sidebar: Color32,
    pub dialog_page: Color32,
    /// A button, a list or a number in a dialog.
    pub dialog_control: Color32,
    pub dialog_control_hover: Color32,
    pub page_row_hover: Color32,
    pub card: Color32,
    pub card_border: Color32,
    pub card_divider: Color32,
    pub note_info: Color32,
    pub note_warning: Color32,
    pub note_success: Color32,
    pub note_error: Color32,
    pub tree_row: Color32,
    pub tree_line: Color32,
    pub chart_area: Color32,
    /// The chart pane behind a graph.
    pub chart_data: Color32,
    /// The legend box beside a graph.
    pub chart_legend: Color32,
    pub dash_board: Color32,
    pub dash_lattice: Color32,
    pub dash_widget: Color32,
    pub dash_border: Color32,
    pub dash_accent: Color32,
    pub dash_drop_ok: Color32,
    pub dash_drop_blocked: Color32,
    /// Data-table rows alternate between these two (measured on the original).
    pub table_row: Color32,
    pub table_row_alt: Color32,
    /// A scroll bar's track and thumb.
    pub scroll_track: Color32,
    pub scroll_thumb: Color32,
    pub chart_glyph: Color32,
    pub status_bar: Color32,
    pub border: Color32,
    pub box_border: Color32,
    pub control: Color32,
    pub control_hover: Color32,
    pub control_border: Color32,
    pub control_disabled: Color32,
    pub cell_border: Color32,
    pub tab_hover: Color32,
    pub header: Color32,
    pub surface: Color32,
    pub placeholder_text: Color32,
    pub text: Color32,
    pub text_tab: Color32,
    pub text_muted: Color32,
    pub text_prompt: Color32,
    pub text_disabled: Color32,
    pub text_on_accent: Color32,
    pub link_blue: Color32,
    pub serp_green: Color32,
    pub toolbar: Color32,
    pub toolbar_field: Color32,
    pub toolbar_field_focused: Color32,
    pub toolbar_control: Color32,
    pub toolbar_control_hover: Color32,
    pub toolbar_disabled: Color32,
    pub toolbar_disabled_text: Color32,
    pub toolbar_prompt: Color32,
    pub toolbar_separator: Color32,
}

impl Palette {
    pub const LIGHT: Palette = Palette {
        icon: Color32::from_rgb(0x55, 0x55, 0x55),
        border_strong: Color32::from_rgb(0xb4, 0xb4, 0xb4),
        border_faint: Color32::from_rgb(0xd4, 0xd4, 0xd4),
        danger: Color32::from_rgb(0xc9, 0x2d, 0x2d),
        orange: Color32::from_rgb(0xff, 0xbc, 0x2b),
        info_blue: Color32::from_rgb(0x6d, 0x7b, 0xba),
        mid_grey: Color32::from_rgb(0x84, 0x84, 0x84),
        base: Color32::from_rgb(0xec, 0xec, 0xec),
        background: Color32::from_rgb(0xec, 0xec, 0xec),
        inner: Color32::from_rgb(0xff, 0xff, 0xff),
        inner_alt: Color32::from_rgb(0xf9, 0xf9, 0xf9),
        dialog_sidebar: Color32::from_rgb(0xf0, 0xf0, 0xf0),
        dialog_page: Color32::from_rgb(0xf9, 0xf9, 0xf9),
        dialog_control: Color32::WHITE,
        dialog_control_hover: Color32::from_rgb(0xf2, 0xf2, 0xf2),
        page_row_hover: Color32::from_rgb(0xe5, 0xe5, 0xe5),
        card: Color32::WHITE,
        card_border: Color32::from_rgb(0xe2, 0xe2, 0xe2),
        card_divider: Color32::from_rgb(0xec, 0xec, 0xec),
        note_info: Color32::from_rgb(0xdf, 0xe1, 0xea),
        note_warning: Color32::from_rgb(0xf4, 0xe9, 0xd4),
        note_success: Color32::from_rgb(0xe1, 0xea, 0xd5),
        note_error: Color32::from_rgb(0xea, 0xd5, 0xd5),
        tree_row: Color32::from_rgb(0xf9, 0xf9, 0xf9),
        tree_line: Color32::from_rgb(0xdb, 0xdb, 0xdb),
        chart_area: Color32::from_rgb(0xf3, 0xf3, 0xf3),
        chart_data: Color32::from_rgb(0xf9, 0xf9, 0xf9),
        chart_legend: Color32::from_rgb(0xf4, 0xf4, 0xf4),
        dash_board: Color32::from_rgb(0xf2, 0xf2, 0xf2),
        dash_lattice: Color32::from_rgb(0xdc, 0xdc, 0xdc),
        dash_widget: Color32::from_rgb(0xf9, 0xf9, 0xf9),
        dash_border: Color32::from_rgb(0xd0, 0xd0, 0xd0),
        dash_accent: Color32::from_rgb(0x73, 0xb7, 0x2b),
        dash_drop_ok: Color32::from_rgba_unmultiplied_const(115, 183, 43, 89),
        dash_drop_blocked: Color32::from_rgba_unmultiplied_const(201, 45, 45, 89),
        table_row: Color32::from_rgb(0xf9, 0xf9, 0xf9),
        table_row_alt: Color32::from_rgb(0xf4, 0xf4, 0xf4),
        scroll_track: Color32::from_rgb(0xec, 0xec, 0xec),
        scroll_thumb: Color32::from_rgb(0xb4, 0xb4, 0xb4),
        chart_glyph: Color32::from_rgb(0xbf, 0xbf, 0xbf),
        status_bar: Color32::from_rgb(0xf2, 0xf2, 0xf2),
        border: Color32::from_rgb(0xc8, 0xc8, 0xc8),
        box_border: Color32::from_rgb(0xc8, 0xc8, 0xc8),
        control: Color32::from_rgb(0xe7, 0xe7, 0xe7),
        control_hover: Color32::from_rgb(0xdc, 0xdc, 0xdc),
        control_border: Color32::from_rgb(0xc5, 0xc5, 0xc5),
        control_disabled: Color32::from_rgb(0xea, 0xea, 0xea),
        cell_border: Color32::from_rgb(0xdc, 0xdc, 0xdc),
        tab_hover: Color32::from_rgb(0xc8, 0xc8, 0xc8),
        header: Color32::from_rgb(0xec, 0xec, 0xec),
        surface: Color32::WHITE,
        placeholder_text: Color32::from_rgb(0xbd, 0xbd, 0xbd),
        text: Color32::from_rgb(0x00, 0x00, 0x00),
        text_tab: Color32::from_rgb(0x33, 0x33, 0x33),
        text_muted: Color32::from_rgb(0x66, 0x66, 0x66),
        text_prompt: Color32::from_rgb(0x7a, 0x7a, 0x7a),
        text_disabled: Color32::from_rgb(0xa2, 0xa2, 0xa2),
        text_on_accent: Color32::WHITE,
        link_blue: Color32::from_rgb(0x1a, 0x0d, 0xab),
        serp_green: Color32::from_rgb(0x00, 0x66, 0x21),
        toolbar: Color32::from_rgb(0x47, 0x47, 0x47),
        toolbar_field: Color32::from_rgb(0x6a, 0x6a, 0x6a),
        toolbar_field_focused: Color32::from_rgb(0x34, 0x34, 0x34),
        toolbar_control: Color32::from_rgb(0x29, 0x29, 0x29),
        toolbar_control_hover: Color32::from_rgb(0x3e, 0x3e, 0x3e),
        toolbar_disabled: Color32::from_rgb(0x3b, 0x3b, 0x3b),
        toolbar_disabled_text: Color32::from_rgb(0x8a, 0x8a, 0x8a),
        toolbar_prompt: Color32::from_rgb(0xcc, 0xcc, 0xcc),
        toolbar_separator: Color32::from_rgb(0x3c, 0x3c, 0x3c),
    };

    pub const DARK: Palette = Palette {
        icon: Color32::from_rgb(0xb4, 0xb4, 0xb8),
        border_strong: Color32::from_rgb(0x5c, 0x5c, 0x60),
        border_faint: Color32::from_rgb(0x38, 0x38, 0x3b),
        danger: Color32::from_rgb(0xe0, 0x55, 0x55),
        orange: Color32::from_rgb(0xff, 0xbc, 0x2b),
        info_blue: Color32::from_rgb(0x8a, 0x96, 0xd6),
        mid_grey: Color32::from_rgb(0x8c, 0x8c, 0x8c),
        base: Color32::from_rgb(0x2a, 0x2a, 0x2c),
        background: Color32::from_rgb(0x25, 0x25, 0x27),
        inner: Color32::from_rgb(0x1c, 0x1c, 0x1e),
        inner_alt: Color32::from_rgb(0x22, 0x22, 0x24),
        dialog_sidebar: Color32::from_rgb(0x24, 0x24, 0x26),
        dialog_page: Color32::from_rgb(0x1d, 0x1d, 0x1f),
        dialog_control: Color32::from_rgb(0x33, 0x33, 0x36),
        dialog_control_hover: Color32::from_rgb(0x3e, 0x3e, 0x42),
        page_row_hover: Color32::from_rgb(0x34, 0x34, 0x37),
        card: Color32::from_rgb(0x2a, 0x2a, 0x2d),
        card_border: Color32::from_rgb(0x3a, 0x3a, 0x3e),
        card_divider: Color32::from_rgb(0x34, 0x34, 0x37),
        note_info: Color32::from_rgb(0x2c, 0x32, 0x47),
        note_warning: Color32::from_rgb(0x47, 0x3a, 0x20),
        note_success: Color32::from_rgb(0x2b, 0x3a, 0x22),
        note_error: Color32::from_rgb(0x4a, 0x27, 0x27),
        tree_row: Color32::from_rgb(0x22, 0x22, 0x24),
        tree_line: Color32::from_rgb(0x3a, 0x3a, 0x3c),
        chart_area: Color32::from_rgb(0x23, 0x23, 0x25),
        chart_data: Color32::from_rgb(0x1e, 0x1e, 0x20),
        chart_legend: Color32::from_rgb(0x27, 0x27, 0x29),
        dash_board: Color32::from_rgb(0x1e, 0x1e, 0x20),
        dash_lattice: Color32::from_rgb(0x33, 0x33, 0x35),
        dash_widget: Color32::from_rgb(0x27, 0x27, 0x29),
        dash_border: Color32::from_rgb(0x3c, 0x3c, 0x3e),
        dash_accent: Color32::from_rgb(0x73, 0xb7, 0x2b),
        dash_drop_ok: Color32::from_rgba_unmultiplied_const(115, 183, 43, 89),
        dash_drop_blocked: Color32::from_rgba_unmultiplied_const(201, 45, 45, 89),
        table_row: Color32::from_rgb(0x1e, 0x1e, 0x20),
        table_row_alt: Color32::from_rgb(0x24, 0x24, 0x26),
        scroll_track: Color32::from_rgb(0x25, 0x25, 0x27),
        scroll_thumb: Color32::from_rgb(0x4c, 0x4c, 0x50),
        chart_glyph: Color32::from_rgb(0x55, 0x55, 0x58),
        status_bar: Color32::from_rgb(0x20, 0x20, 0x22),
        border: Color32::from_rgb(0x3c, 0x3c, 0x3f),
        box_border: Color32::from_rgb(0x3c, 0x3c, 0x3f),
        control: Color32::from_rgb(0x33, 0x33, 0x36),
        control_hover: Color32::from_rgb(0x3e, 0x3e, 0x42),
        control_border: Color32::from_rgb(0x4c, 0x4c, 0x50),
        control_disabled: Color32::from_rgb(0x2b, 0x2b, 0x2e),
        cell_border: Color32::from_rgb(0x33, 0x33, 0x36),
        tab_hover: Color32::from_rgb(0x3b, 0x3b, 0x3e),
        header: Color32::from_rgb(0x2a, 0x2a, 0x2d),
        surface: Color32::from_rgb(0x1c, 0x1c, 0x1e),
        placeholder_text: Color32::from_rgb(0x6a, 0x6a, 0x6e),
        text: Color32::from_rgb(0xe6, 0xe6, 0xe6),
        text_tab: Color32::from_rgb(0xd2, 0xd2, 0xd2),
        text_muted: Color32::from_rgb(0x9e, 0x9e, 0xa2),
        text_prompt: Color32::from_rgb(0x8c, 0x8c, 0x90),
        text_disabled: Color32::from_rgb(0x6c, 0x6c, 0x70),
        text_on_accent: Color32::WHITE,
        link_blue: Color32::from_rgb(0x8a, 0xb4, 0xf8),
        serp_green: Color32::from_rgb(0x5c, 0xb8, 0x6c),
        toolbar: Color32::from_rgb(0x2d, 0x2d, 0x30),
        toolbar_field: Color32::from_rgb(0x3e, 0x3e, 0x42),
        toolbar_field_focused: Color32::from_rgb(0x1f, 0x1f, 0x21),
        toolbar_control: Color32::from_rgb(0x1e, 0x1e, 0x20),
        toolbar_control_hover: Color32::from_rgb(0x34, 0x34, 0x37),
        toolbar_disabled: Color32::from_rgb(0x2a, 0x2a, 0x2d),
        toolbar_disabled_text: Color32::from_rgb(0x72, 0x72, 0x76),
        toolbar_prompt: Color32::from_rgb(0xb0, 0xb0, 0xb4),
        toolbar_separator: Color32::from_rgb(0x3a, 0x3a, 0x3d),
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contrast(a: Color32, b: Color32) -> f32 {
        Theme::contrast(a, b)
    }

    #[test]
    fn a_tags_text_reads_on_any_colour() {
        for step in 0..=255u8 {
            for c in [Color32::from_gray(step), Color32::from_rgb(step, 0, 255 - step), Color32::from_rgb(0, step, 255 - step)] {
                assert!(contrast(Theme::text_on(c), c) >= 4.5, "{c:?}");
            }
        }
    }

    #[test]
    fn text_stays_readable_on_every_surface_in_both_themes() {
        for (name, p) in [("light", Palette::LIGHT), ("dark", Palette::DARK)] {
            for (what, bg) in [
                ("background", p.background),
                ("inner", p.inner),
                ("table row", p.table_row),
                ("card", p.card),
                ("dialog page", p.dialog_page),
                ("surface", p.surface),
            ] {
                assert!(contrast(p.text, bg) >= 4.5, "{name}: text on {what}");
                assert!(contrast(p.text_muted, bg) >= 4.5, "{name}: muted text on {what}");
            }
            assert!(contrast(Color32::WHITE, p.toolbar) >= 4.5, "{name}: toolbar text");
            for (what, mark) in [("danger", p.danger), ("amber", Theme::MARK_AMBER), ("blue", Theme::MARK_BLUE), ("green", Theme::MARK_GREEN)] {
                assert!(contrast(mark, p.table_row) >= 3.0, "{name}: {what} issue mark on a table row");
            }
            for hue in [0.0, 60.0, 120.0, 200.0, 280.0] {
                for (what, bg) in [("table", p.table_row), ("tree", p.tree_row), ("page list", p.dialog_sidebar)] {
                    let chosen = Theme::selection_mix(bg, Theme::accent_at(hue), name == "dark");
                    assert!(contrast(p.text, chosen) >= 4.5, "{name}: text on a chosen {what} row, hue {hue}");
                }
            }
        }
    }

    #[test]
    fn graph_colours_stand_out_from_the_graph_in_both_themes() {
        for (name, p) in [("light", Palette::LIGHT), ("dark", Palette::DARK)] {
            for (i, c) in Theme::CHART_SERIES.iter().chain(&Theme::RESPONSE_COLOURS).chain(&Theme::TYPE_COLOURS).enumerate() {
                let seen = Theme::slice_edge(*c, name == "dark").unwrap_or(*c);
                assert!(contrast(seen, p.chart_data) >= 3.0, "{name}: graph colour {i} is {:.2}:1", contrast(seen, p.chart_data));
            }
        }
    }
}
