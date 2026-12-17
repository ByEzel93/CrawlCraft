//! Theme tokens. Every colour and size the panels use comes from here (light theme).
//! The values are recorded in MECHANICS.md with their source.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use egui::{Color32, CornerRadius, FontData, FontFamily, FontId, Stroke, Style, TextStyle, Visuals};

pub struct Theme;

/// The accent colour in use, as 0xRRGGBB.
static ACCENT: AtomicU32 = AtomicU32::new(0x82b544);

impl Theme {
    // Accent and status colours. The accent can be changed in Settings › User Interface.
    pub const DEFAULT_ACCENT: Color32 = Color32::from_rgb(0x82, 0xb5, 0x44);
    pub const DANGER: Color32 = Color32::from_rgb(0xc9, 0x2d, 0x2d);
    pub const ORANGE: Color32 = Color32::from_rgb(0xff, 0xbc, 0x2b);
    pub const INFO_BLUE: Color32 = Color32::from_rgb(0x6d, 0x7b, 0xba);
    pub const MID_GREY: Color32 = Color32::from_rgb(0x84, 0x84, 0x84);

    // Surfaces (DESIGN.md).
    pub const BASE: Color32 = Color32::from_rgb(0xec, 0xec, 0xec);
    pub const BACKGROUND: Color32 = Color32::from_rgb(0xec, 0xec, 0xec);
    pub const INNER: Color32 = Color32::from_rgb(0xff, 0xff, 0xff);
    pub const INNER_ALT: Color32 = Color32::from_rgb(0xf9, 0xf9, 0xf9);
    // The Settings and Crawl Config dialogs: a sidebar with the page list, a lighter page with
    // white cards of settings, and a footer strip.
    pub const DIALOG_SIDEBAR: Color32 = Color32::from_rgb(0xee, 0xee, 0xee);
    pub const DIALOG_PAGE: Color32 = Color32::from_rgb(0xf7, 0xf7, 0xf7);
    pub const DIALOG_FOOTER: Color32 = Color32::from_rgb(0xf0, 0xf0, 0xf0);
    pub const PAGE_ROW_HOVER: Color32 = Color32::from_rgb(0xe0, 0xe0, 0xe0);
    pub const CARD: Color32 = Color32::WHITE;
    pub const CARD_BORDER: Color32 = Color32::from_rgb(0xe2, 0xe2, 0xe2);
    pub const CARD_DIVIDER: Color32 = Color32::from_rgb(0xec, 0xec, 0xec);
    // The coloured notes at the top of a dialog page.
    pub const NOTE_INFO: Color32 = Color32::from_rgb(0xdf, 0xe1, 0xea);
    pub const NOTE_WARNING: Color32 = Color32::from_rgb(0xf4, 0xe9, 0xd4);
    pub const NOTE_SUCCESS: Color32 = Color32::from_rgb(0xe1, 0xea, 0xd5);
    pub const NOTE_ERROR: Color32 = Color32::from_rgb(0xea, 0xd5, 0xd5);
    pub const TREE_ROW: Color32 = Color32::from_rgb(0xf9, 0xf9, 0xf9);
    pub const TREE_LINE: Color32 = Color32::from_rgb(0xdb, 0xdb, 0xdb);
    pub const CHART_AREA: Color32 = Color32::from_rgb(0xf3, 0xf3, 0xf3);
    /// The chart pane behind a graph.
    pub const CHART_DATA: Color32 = Color32::from_rgb(0xf9, 0xf9, 0xf9);
    /// The legend box beside a graph.
    pub const CHART_LEGEND: Color32 = Color32::from_rgb(0xf4, 0xf4, 0xf4);
    /// Slice colours in order (the first four measured on the original: HTML, JavaScript, CSS,
    /// Images; the rest are ours).
    pub const CHART_SERIES: [Color32; 11] = [
        Color32::from_rgb(0x82, 0xb5, 0x45),
        Color32::from_rgb(0xc2, 0xdc, 0x70),
        Color32::from_rgb(0xe1, 0xf8, 0xc7),
        Color32::from_rgb(0xad, 0xb7, 0xd5),
        Color32::from_rgb(0x7d, 0x8f, 0xc4),
        Color32::from_rgb(0x5a, 0x8f, 0x29),
        Color32::from_rgb(0xd4, 0xe8, 0xa5),
        Color32::from_rgb(0x8c, 0x9b, 0xb8),
        Color32::from_rgb(0xc9, 0xd2, 0xec),
        Color32::from_rgb(0x9d, 0xb9, 0x6c),
        Color32::from_rgb(0xcf, 0xcf, 0xcf),
    ];
    pub const FONT_CHART_TITLE: f32 = 17.0;
    /// Dashboard (values read from the original's stylesheet and layout code):
    /// - the grid cell, the board, its dot lattice (every half cell), a widget and its border;
    /// - the add button's fill and the tints for an allowed or blocked drop;
    /// - the smallest size a widget can be resized to.
    pub const DASH_CELL: f32 = 50.0;
    pub const DASH_BOARD: Color32 = Color32::from_rgb(0xf2, 0xf2, 0xf2);
    pub const DASH_LATTICE: Color32 = Color32::from_rgb(0xdc, 0xdc, 0xdc);
    pub const DASH_WIDGET: Color32 = Color32::from_rgb(0xf9, 0xf9, 0xf9);
    pub const DASH_BORDER: Color32 = Color32::from_rgb(0xd0, 0xd0, 0xd0);
    pub const DASH_ACCENT: Color32 = Color32::from_rgb(0x73, 0xb7, 0x2b);
    pub const DASH_DROP_OK: Color32 = Color32::from_rgba_unmultiplied_const(115, 183, 43, 89);
    pub const DASH_DROP_BLOCKED: Color32 = Color32::from_rgba_unmultiplied_const(201, 45, 45, 89);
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
    pub const UPDATE_WIDTH: f32 = 440.0;
    pub const UPDATE_NOTES_HEIGHT: f32 = 180.0;
    /// The app icon beside the product name in the top bar.
    pub const LOGO_SIZE: f32 = 26.0;
    /// The Settings dialog's list width (the modelled program's default for settings windows).
    pub const SETTINGS_TREE: f32 = 200.0;
    pub const CFG_INSET: f32 = 10.0;
    pub const PAGE_ROW_HEIGHT: f32 = 30.0;
    pub const ROW_RADIUS: u8 = 6;
    pub const CARD_RADIUS: u8 = 8;
    pub const CARD_PAD: i8 = 14;
    pub const FONT_PAGE_TITLE: f32 = 20.0;
    /// Help lines under a setting.
    pub const FONT_SMALL: f32 = 11.5;
    /// The switch that turns a setting on or off.
    pub const TOGGLE: [f32; 2] = [34.0, 20.0];
    /// The least width of a dialog's OK and Cancel buttons.
    pub const DIALOG_BUTTON: f32 = 72.0;
    pub const CFG_GAP: f32 = 15.0;
    pub const CFG_SECTION_TOP: i8 = 15;
    pub const CFG_SECTION_PAD: i8 = 10;
    pub const CFG_SECTION_OUTER: i8 = 5;
    pub const CFG_INDENT: f32 = 24.0;
    pub const CFG_SAMPLE: f32 = 180.0;
    pub const FONT_CFG_TITLE: f32 = 18.0;
    pub const CHECK_MENU_ROW: f32 = 26.5;
    pub const FONT_MENU: f32 = 14.0;
    pub const FONT_LEGEND: f32 = 14.0;
    /// Data-table rows alternate between these two (measured on the original).
    pub const TABLE_ROW: Color32 = Color32::from_rgb(0xf9, 0xf9, 0xf9);
    pub const TABLE_ROW_ALT: Color32 = Color32::from_rgb(0xf4, 0xf4, 0xf4);
    /// A scroll bar's track and thumb.
    pub const SCROLL_TRACK: Color32 = Color32::from_rgb(0xec, 0xec, 0xec);
    pub const SCROLL_THUMB: Color32 = Color32::from_rgb(0xb4, 0xb4, 0xb4);
    /// Width of a data table's scroll bars.
    pub const TABLE_SCROLL_BAR: f32 = 12.0;
    pub const CHART_GLYPH: Color32 = Color32::from_rgb(0xbf, 0xbf, 0xbf);
    pub const STATUS_BAR: Color32 = Color32::from_rgb(0xf2, 0xf2, 0xf2);
    pub const BORDER: Color32 = Color32::from_rgb(0xc8, 0xc8, 0xc8);
    pub const BOX_BORDER: Color32 = Color32::from_rgb(0xc8, 0xc8, 0xc8);
    pub const CONTROL: Color32 = Color32::from_rgb(0xe7, 0xe7, 0xe7);
    pub const CONTROL_HOVER: Color32 = Color32::from_rgb(0xdc, 0xdc, 0xdc);
    pub const CONTROL_BORDER: Color32 = Color32::from_rgb(0xc5, 0xc5, 0xc5);
    pub const CONTROL_DISABLED: Color32 = Color32::from_rgb(0xea, 0xea, 0xea);
    pub const CELL_BORDER: Color32 = Color32::from_rgb(0xdc, 0xdc, 0xdc);
    pub const TAB_IDLE: Color32 = Color32::from_rgb(0xd4, 0xd4, 0xd4);
    pub const TAB_HOVER: Color32 = Color32::from_rgb(0xc8, 0xc8, 0xc8);
    pub const HEADER: Color32 = Color32::from_rgb(0xec, 0xec, 0xec);
    pub const WHITE: Color32 = Color32::WHITE;
    pub const PLACEHOLDER_TEXT: Color32 = Color32::from_rgb(0xbd, 0xbd, 0xbd);

    // Text.
    pub const TEXT: Color32 = Color32::from_rgb(0x00, 0x00, 0x00);
    pub const TEXT_TAB: Color32 = Color32::from_rgb(0x33, 0x33, 0x33);
    pub const TEXT_MUTED: Color32 = Color32::from_rgb(0x6e, 0x6e, 0x6e);
    pub const TEXT_PROMPT: Color32 = Color32::from_rgb(0x7a, 0x7a, 0x7a);
    pub const TEXT_DISABLED: Color32 = Color32::from_rgb(0xa2, 0xa2, 0xa2);
    pub const TEXT_ON_ACCENT: Color32 = Color32::WHITE;
    pub const LINK_BLUE: Color32 = Color32::from_rgb(0x1a, 0x0d, 0xab);
    pub const SERP_GREEN: Color32 = Color32::from_rgb(0x00, 0x66, 0x21);

    // The dark top bar (not affected by theme in the original either).
    pub const TOOLBAR: Color32 = Color32::from_rgb(0x47, 0x47, 0x47);
    pub const TOOLBAR_FIELD: Color32 = Color32::from_rgb(0x6a, 0x6a, 0x6a);
    pub const TOOLBAR_FIELD_FOCUSED: Color32 = Color32::from_rgb(0x34, 0x34, 0x34);
    pub const TOOLBAR_CONTROL: Color32 = Color32::from_rgb(0x29, 0x29, 0x29);
    pub const TOOLBAR_CONTROL_HOVER: Color32 = Color32::from_rgb(0x3e, 0x3e, 0x3e);
    pub const TOOLBAR_DISABLED: Color32 = Color32::from_rgb(0x3b, 0x3b, 0x3b);
    pub const TOOLBAR_DISABLED_TEXT: Color32 = Color32::from_rgb(0x8a, 0x8a, 0x8a);
    pub const TOOLBAR_PROMPT: Color32 = Color32::from_rgb(0xcc, 0xcc, 0xcc);
    pub const TOOLBAR_SEPARATOR: Color32 = Color32::from_rgb(0x3c, 0x3c, 0x3c);

    // Sizes (points; DESIGN.md).
    pub const RADIUS: u8 = 3;
    pub const FONT: f32 = 13.0;
    pub const FONT_TAB: f32 = 13.0;
    pub const FONT_TOOLBAR: f32 = 15.0;
    pub const FONT_URL: f32 = 15.0;
    pub const FONT_EMPTY: f32 = 20.0;
    /// A data-table row (20 pt on the original, its 1 pt rule included).
    pub const ROW_HEIGHT: f32 = 20.0;
    pub const HEADER_HEIGHT: f32 = 20.0;
    pub const TAB_HEIGHT: f32 = 20.5;
    pub const TAB_PAD: f32 = 6.5;
    pub const TAB_GAP: f32 = 2.5;
    pub const TOOLBAR_HEIGHT: f32 = 42.0;
    pub const TOOLBAR_CONTROL_HEIGHT: f32 = 32.0;
    pub const MENU_HEIGHT: f32 = 22.0;
    pub const STATUS_HEIGHT: f32 = 24.0;
    pub const FILTER_BAR_HEIGHT: f32 = 35.5;
    pub const CONTROL_HEIGHT: f32 = 22.0;
    pub const TABLE_STATUS_HEIGHT: f32 = 17.0;
    pub const ROW_NUMBER_WIDTH: f32 = 30.0;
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

    /// The rule under a selected table row: the accent lightened.
    pub fn accent_light() -> Color32 {
        Self::accent().lerp_to_gamma(Color32::WHITE, 0.25)
    }

    /// Uses `c` as the accent from now on; call [`Theme::apply`] after it for egui's own widgets.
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
        bold[0] = "roboto-bold".into();
        fonts.families.insert(FontFamily::Proportional, prop);
        fonts.families.insert(FontFamily::Name("bold".into()), bold);
        ctx.set_fonts(fonts);

        let mut style = Style::default();
        let mut v = Visuals::light();
        v.panel_fill = Self::BACKGROUND;
        v.window_fill = Self::STATUS_BAR;
        v.extreme_bg_color = Self::WHITE;
        v.faint_bg_color = Self::INNER_ALT;
        v.override_text_color = Some(Self::TEXT);
        v.selection.bg_fill = Self::accent();
        v.selection.stroke = Stroke::new(1.0, Self::TEXT_ON_ACCENT);
        v.hyperlink_color = Self::accent();
        v.window_corner_radius = Self::radius();
        v.menu_corner_radius = Self::radius();
        v.window_stroke = Stroke::new(1.0, Self::BOX_BORDER);
        for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open, &mut v.widgets.noninteractive] {
            w.corner_radius = Self::radius();
        }
        v.widgets.noninteractive.bg_fill = Self::BACKGROUND;
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, Self::BORDER);
        v.widgets.inactive.bg_fill = Self::BASE;
        v.widgets.inactive.weak_bg_fill = Self::CONTROL;
        v.widgets.inactive.bg_stroke = Stroke::new(1.0, Self::CONTROL_BORDER);
        v.widgets.hovered.weak_bg_fill = Self::CONTROL_HOVER;
        v.widgets.hovered.bg_fill = Self::CONTROL_HOVER;
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, Self::accent());
        v.widgets.active.weak_bg_fill = Self::accent();
        v.widgets.active.bg_fill = Self::accent();
        v.widgets.open.weak_bg_fill = Self::accent();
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
