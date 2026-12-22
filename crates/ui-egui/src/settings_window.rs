//! The Settings dialog (the app's settings, not a crawl's): a list of pages on the left and the
//! chosen page on the right, as the configuration dialog draws them. What it edits is kept in
//! [`crate::app_settings`]; the language has its own file.

use std::sync::mpsc::{Receiver, TryRecvError, channel};

use crate::Shell;
use crate::app_settings::{AppSettings, ThemeChoice};
use crate::i18n::{Lang, choose_language, choose_system_language, follows_system, language, problem, search_matches, tr, tr_args};
use crate::pages_dialog::{self, Note, card, choice, divider, note, setting};
use crate::theme::Theme;
use crawlcraft_engine::certs::{CertInfo, Shown};
use egui::{Color32, Rect, RichText, Sense, Ui, pos2, vec2};

/// A page of the Settings dialog, in the modelled program's order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SettingsPage {
    #[default]
    UserInterface,
    Language,
    Network,
    ExportFilename,
    StorageMode,
    CrawlRetention,
    EmbeddedBrowser,
    TrustedCertificates,
    Notifications,
    McpServer,
}

impl SettingsPage {
    fn icon(self) -> crate::page_icons::Icon {
        use crate::page_icons::Icon;
        match self {
            SettingsPage::UserInterface => Icon::Sliders,
            SettingsPage::Language => Icon::Globe,
            SettingsPage::Network => Icon::Waves,
            SettingsPage::ExportFilename => Icon::Document,
            SettingsPage::StorageMode => Icon::Cabinet,
            SettingsPage::CrawlRetention => Icon::Clock,
            SettingsPage::EmbeddedBrowser => Icon::Window,
            SettingsPage::TrustedCertificates => Icon::Shield,
            SettingsPage::Notifications => Icon::Bell,
            SettingsPage::McpServer => Icon::Plug,
        }
    }

    /// The dialog's list order.
    pub const ALL: [SettingsPage; 10] = [
        SettingsPage::UserInterface,
        SettingsPage::Language,
        SettingsPage::Network,
        SettingsPage::ExportFilename,
        SettingsPage::StorageMode,
        SettingsPage::CrawlRetention,
        SettingsPage::EmbeddedBrowser,
        SettingsPage::TrustedCertificates,
        SettingsPage::Notifications,
        SettingsPage::McpServer,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SettingsPage::UserInterface => "User Interface",
            SettingsPage::Language => "Language",
            SettingsPage::Network => "Network",
            SettingsPage::ExportFilename => "Export Filename",
            SettingsPage::StorageMode => "Storage Mode",
            SettingsPage::CrawlRetention => "Crawl Retention",
            SettingsPage::EmbeddedBrowser => "Embedded Browser",
            SettingsPage::TrustedCertificates => "Trusted Certificates",
            SettingsPage::Notifications => "Notifications",
            SettingsPage::McpServer => "MCP Server",
        }
    }

    /// One line under the page's title saying what the page is for.
    fn description(self) -> &'static str {
        match self {
            SettingsPage::UserInterface => "How the window looks.",
            SettingsPage::Language => "The language of the menus, tabs and messages.",
            SettingsPage::Network => "How CrawlCraft connects to the sites it crawls.",
            SettingsPage::ExportFilename => "How exported files are named.",
            SettingsPage::StorageMode => "Whether crawls are saved to the crawl library, to open again later.",
            SettingsPage::CrawlRetention => "How long saved crawls are kept.",
            SettingsPage::EmbeddedBrowser => "The browser used to render pages with JavaScript.",
            SettingsPage::TrustedCertificates => "Extra certificates to trust when connecting to sites.",
            SettingsPage::Notifications => "Messages sent when a crawl finishes.",
            SettingsPage::McpServer => "A local server that lets AI assistants use CrawlCraft.",
        }
    }

    /// Words a search finds the page by, beyond its name (English, for `tr`).
    fn keywords(self) -> &'static [&'static str] {
        match self {
            SettingsPage::UserInterface => &["Theme", "Dark", "Light", "Accent Colour", "Focus mode"],
            SettingsPage::Language => &["System"],
            SettingsPage::Network => &["Proxy", "Port", "IPv4", "Password"],
            SettingsPage::ExportFilename => &["Date", "Domain", "Report Name"],
            SettingsPage::StorageMode => &["Crawl library", "Folder", "Memory only"],
            SettingsPage::CrawlRetention => &["Delete crawls automatically after", "Custom number of days"],
            SettingsPage::EmbeddedBrowser => &["Chrome", "JavaScript"],
            SettingsPage::TrustedCertificates => &["Certificate", "HTTPS", "Intranet"],
            SettingsPage::Notifications => &["E-mail", "Notify me when a crawl finishes"],
            SettingsPage::McpServer => &["MCP", "AI", "Agent", "Read folder", "Write folder", "Port"],
        }
    }

    pub fn id(self) -> String {
        format!("{self:?}").to_ascii_lowercase()
    }
}

/// The language choice on the Language page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LangChoice {
    System,
    Fixed(Lang),
}

/// The dialog's state: open or not, the page shown, the search text and what is being edited.
#[derive(Default)]
pub struct SettingsState {
    pub open: bool,
    pub page: SettingsPage,
    pub search: String,
    pub language: Option<LangChoice>,
    pub draft: AppSettings,
    /// What happened to the last certificate file added (shown on its page).
    pub cert_note: Option<(Note, String)>,
    discovery: Discovery,
    /// The test notification's result, filled in when it has been shown.
    pub test_notification: std::sync::Arc<std::sync::Mutex<Option<Result<(), String>>>>,
    /// The test e-mail being sent, then how that went.
    test_email: Option<Receiver<Result<(), String>>>,
    tested_email: Option<Result<(), String>>,
}

/// Looking up the certificates a site shows (Trusted Certificates).
#[derive(Default)]
struct Discovery {
    address: String,
    running: Option<Receiver<Result<Shown, String>>>,
    /// What the site showed, with a tick on those to add.
    found: Option<Result<(Shown, Vec<bool>), String>>,
}

/// Opens the dialog at `page`, or at the page shown last.
pub fn open(shell: &mut Shell, page: Option<SettingsPage>) {
    let language = Some(if follows_system() { LangChoice::System } else { LangChoice::Fixed(language()) });
    let page = page.unwrap_or(shell.settings.page);
    // The site being crawled is the likely one to look at.
    let address = Some(shell.url_input.trim().to_string()).filter(|u| u.starts_with("https://")).unwrap_or_default();
    let discovery = Discovery { address, ..Discovery::default() };
    shell.settings = SettingsState { open: true, page, language, draft: shell.app.clone(), discovery, ..SettingsState::default() };
}

pub fn show(shell: &mut Shell, ctx: &egui::Context) {
    if !shell.settings.open {
        return;
    }
    let (mut open, mut ok, mut cancel) = (true, false, false);
    let errors = shell.settings.draft.errors();
    pages_dialog::window(tr("Settings"), ctx).id(egui::Id::unique("app_settings")).open(&mut open).default_size([900.0, 620.0]).min_size([720.0, 480.0]).show(
        ctx,
        |ui| {
            pages_dialog::panes(
                ui,
                "settings",
                shell,
                |ui, _| (ok, cancel) = pages_dialog::footer(ui, &errors),
                list,
                |ui, shell| {
                    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| page(shell, ui));
                },
            );
        },
    );
    // Escape works as Cancel.
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        cancel = true;
    }
    if ok {
        save(shell, ctx);
    }
    if ok || cancel || !open {
        shell.settings.open = false;
    }
}

/// OK: the language, then the rest, saved and put to use.
fn save(shell: &mut Shell, ctx: &egui::Context) {
    let lang = match shell.settings.language {
        Some(LangChoice::System) if !follows_system() => choose_system_language(),
        Some(LangChoice::Fixed(l)) if l != language() || follows_system() => choose_language(l),
        _ => Ok(()),
    };
    if let Err(e) = lang {
        shell.message = Some((format!("{} {e}", tr("The language couldn't be saved:")), true));
    }
    let draft = shell.settings.draft.clone();
    if draft != shell.app
        && let Err(e) = draft.save()
    {
        shell.message = Some((format!("{} {e}", tr("The settings couldn't be saved:")), true));
    }
    shell.use_app_settings(draft, Some(ctx));
}

/// Pages that have a problem to fix before OK.
fn page_errors(draft: &AppSettings, p: SettingsPage) -> bool {
    let e = draft.errors();
    let on = |s: &str| e.iter().any(|x| x.contains(s));
    match p {
        SettingsPage::Network => on("proxy"),
        SettingsPage::ExportFilename => on("export file name"),
        SettingsPage::EmbeddedBrowser => on("browser"),
        SettingsPage::McpServer => on("agent folder") || on("MCP server"),
        SettingsPage::Notifications => on("e-mail"),
        _ => false,
    }
}

/// The page list. A search matches a page's name and the words on it, and picks the first match.
fn list(ui: &mut Ui, shell: &mut Shell) {
    let searched = pages_dialog::search(ui, &mut shell.settings.search);
    let q = shell.settings.search.trim().to_string();
    let matches = |p: SettingsPage| {
        q.is_empty() || std::iter::once(p.label()).chain(p.keywords().iter().copied()).any(|w| search_matches(w, &q) || search_matches(&tr(w), &q))
    };
    let shown: Vec<SettingsPage> = SettingsPage::ALL.into_iter().filter(|&p| matches(p)).collect();
    if searched && let Some(&first) = shown.first() {
        shell.settings.page = first;
    }
    ui.spacing_mut().item_spacing.y = 0.0;
    for p in shown {
        let label = tr(p.label());
        let row = pages_dialog::PageRow {
            label: &label,
            icon: Some(p.icon()),
            depth: 0,
            chosen: shell.settings.page == p,
            error: page_errors(&shell.settings.draft, p),
            changed: false,
            group: None,
        };
        if pages_dialog::page_row(ui, &row).chosen {
            shell.settings.page = p;
        }
    }
}

fn page(shell: &mut Shell, ui: &mut Ui) {
    let p = shell.settings.page;
    pages_dialog::header(ui, None, &tr(p.label()), &tr(p.description()));
    match p {
        SettingsPage::UserInterface => user_interface(shell, ui),
        SettingsPage::Language => language_page(shell, ui),
        SettingsPage::Network => network(shell, ui),
        SettingsPage::ExportFilename => export_name(shell, ui),
        SettingsPage::StorageMode => storage(shell, ui),
        SettingsPage::EmbeddedBrowser => browser(shell, ui),
        SettingsPage::TrustedCertificates => trusted_certificates(shell, ui),
        SettingsPage::Notifications => notifications(shell, ui),
        SettingsPage::McpServer => mcp_server(shell, ui),
        SettingsPage::CrawlRetention => retention(shell, ui),
    }
}

fn user_interface(shell: &mut Shell, ui: &mut Ui) {
    let d = &mut shell.settings.draft;
    card(ui, "Appearance", None, |ui| {
        setting(ui, &tr("Theme"), &tr("Light or dark colours for the whole window. System follows your computer."), |_| {});
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            for t in ThemeChoice::ALL {
                if theme_card(ui, t, d.theme == t).clicked() {
                    d.theme = t;
                }
            }
        });
        divider(ui);
        let hue = d.accent_hue.unwrap_or_else(Theme::default_hue);
        setting(ui, &tr("Accent Colour"), &tr("The colour of buttons, selections and the chosen tab."), |ui| {
            if ui.add_enabled(d.accent_hue.is_some(), egui::Button::new(tr("Reset to default"))).clicked() {
                d.accent_hue = None;
            }
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            for h in std::iter::once(Theme::default_hue()).chain(ACCENT_PRESETS) {
                if swatch(ui, h, (h - hue).abs() < 0.5).clicked() {
                    d.accent_hue = (h != Theme::default_hue()).then_some(h);
                }
            }
            ui.add_space(12.0);
            let mut h = hue;
            hue_slider(ui, &mut h);
            if (h - hue).abs() > f32::EPSILON {
                d.accent_hue = Some(h);
            }
        });
        divider(ui);
        setting(ui, &tr("Focus mode"), &tr("Show only the tabs that the crawl configuration fills."), |ui| {
            crate::widgets::toggle(ui, &mut d.focus_mode, &tr("Focus mode"));
        });
    });
}

/// A choice of theme: a small picture of the window in its colours, its name under it, ringed in
/// the accent when chosen. System shows light and dark side by side.
fn theme_card(ui: &mut Ui, t: ThemeChoice, chosen: bool) -> egui::Response {
    use crate::theme::Palette;
    let (rect, resp) = ui.allocate_exact_size(vec2(132.0, 104.0), Sense::click());
    let shot = Rect::from_min_size(rect.min, vec2(rect.width(), 76.0)).shrink(3.0);
    let p = ui.painter();
    let draw = |clip: Rect, pal: &Palette| {
        let p = p.with_clip_rect(clip);
        p.rect_filled(shot, 6.0, pal.background);
        p.rect_filled(Rect::from_min_size(shot.min, vec2(shot.width(), 12.0)), egui::CornerRadius { nw: 6, ne: 6, sw: 0, se: 0 }, pal.toolbar);
        let side = Rect::from_min_max(shot.min + vec2(0.0, 12.0), pos2(shot.left() + 34.0, shot.bottom()));
        p.rect_filled(side, egui::CornerRadius { sw: 6, ..Default::default() }, pal.dialog_sidebar);
        p.rect_filled(Rect::from_min_size(side.min + vec2(5.0, 7.0), vec2(24.0, 6.0)), 3.0, Theme::accent());
        for i in 0..3 {
            let y = shot.top() + 22.0 + i as f32 * 14.0;
            p.rect_filled(Rect::from_min_size(pos2(side.right() + 8.0, y), vec2(shot.right() - side.right() - 16.0, 8.0)), 3.0, pal.card);
        }
    };
    match t {
        ThemeChoice::Light => draw(shot, &Palette::LIGHT),
        ThemeChoice::Dark => draw(shot, &Palette::DARK),
        ThemeChoice::System => {
            draw(shot.with_max_x(shot.center().x), &Palette::LIGHT);
            draw(shot.with_min_x(shot.center().x), &Palette::DARK);
        }
    }
    let ring = Rect::from_min_size(rect.min, vec2(rect.width(), 76.0));
    let stroke = if chosen {
        egui::Stroke::new(2.0, Theme::accent())
    } else if resp.hovered() {
        egui::Stroke::new(1.0, Theme::c().border_strong)
    } else {
        egui::Stroke::new(1.0, Theme::c().card_border)
    };
    p.rect_stroke(ring, 8.0, stroke, egui::StrokeKind::Inside);
    let label = tr(t.label());
    let color = if chosen { Theme::c().text } else { Theme::c().text_muted };
    p.text(pos2(rect.center().x, rect.bottom() - 12.0), egui::Align2::CENTER_CENTER, &label, Theme::font(Theme::FONT), color);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, chosen, &label));
    resp
}

/// Hues offered as ready-made accent colours, after the default green.
const ACCENT_PRESETS: [f32; 7] = [150.0, 185.0, 210.0, 255.0, 290.0, 330.0, 25.0];

/// A round colour to pick, ringed when chosen.
fn swatch(ui: &mut Ui, hue: f32, chosen: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
    let c = rect.center();
    if chosen {
        ui.painter().circle_stroke(c, 11.5, egui::Stroke::new(2.0, Theme::accent_at(hue)));
    }
    ui.painter().circle_filled(c, if chosen { 8.0 } else { 10.0 }, Theme::accent_at(hue));
    if resp.hovered() && !chosen {
        ui.painter().circle_stroke(c, 10.5, egui::Stroke::new(1.0, Theme::c().control_border));
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, chosen, format!("{}: {hue:.0}°", tr("Accent Colour"))));
    resp
}

/// A slider over the colour wheel: the bar shows every hue, the handle the chosen one.
fn hue_slider(ui: &mut Ui, hue: &mut f32) {
    let (rect, resp) = ui.allocate_exact_size(vec2(260.0, 18.0), Sense::click_and_drag());
    let steps = 48;
    let w = rect.width() / steps as f32;
    for i in 0..steps {
        let r = Rect::from_min_size(pos2(rect.left() + i as f32 * w, rect.top()), vec2(w + 0.5, rect.height()));
        ui.painter().rect_filled(r, 0.0, Theme::accent_at(i as f32 * 360.0 / steps as f32));
    }
    ui.painter().rect_stroke(rect, 0.0, egui::Stroke::new(1.0, Theme::c().control_border), egui::StrokeKind::Inside);
    if let Some(p) = resp.interact_pointer_pos() {
        *hue = ((p.x - rect.left()) / rect.width()).clamp(0.0, 1.0) * 360.0;
    }
    if resp.has_focus() {
        let step = ui.input(|i| f32::from(u8::from(i.key_pressed(egui::Key::ArrowRight))) - f32::from(u8::from(i.key_pressed(egui::Key::ArrowLeft))));
        *hue = (*hue + step * 5.0).rem_euclid(360.0);
    }
    let x = rect.left() + rect.width() * *hue / 360.0;
    let handle = Rect::from_center_size(pos2(x, rect.center().y), vec2(6.0, rect.height() + 6.0));
    ui.painter().rect_filled(handle, 2.0, Color32::WHITE);
    ui.painter().rect_stroke(handle, 2.0, egui::Stroke::new(1.0, Theme::c().text), egui::StrokeKind::Inside);
    resp.widget_info(|| egui::WidgetInfo::slider(true, f64::from(*hue), tr("Accent Colour")));
}

fn language_page(shell: &mut Shell, ui: &mut Ui) {
    let current = shell.settings.language.unwrap_or(LangChoice::Fixed(language()));
    // Language names stay in their own language, whatever the interface language is.
    let name = |c: LangChoice| match c {
        LangChoice::System => tr("System"),
        LangChoice::Fixed(l) => l.native_name().to_string(),
    };
    card(ui, "", None, |ui| {
        setting(ui, &tr("Language"), &tr("System follows your computer's language."), |ui| {
            egui::ComboBox::from_id_salt("settings_language").selected_text(name(current)).width(180.0).show_ui(ui, |ui| {
                for c in std::iter::once(LangChoice::System).chain(Lang::ALL.into_iter().map(LangChoice::Fixed)) {
                    if crate::widgets::dropdown_item(ui, current == c, &name(c), None).clicked() {
                        shell.settings.language = Some(c);
                    }
                }
            });
        });
    });
}

fn network(shell: &mut Shell, ui: &mut Ui) {
    let d = &mut shell.settings.draft;
    let field = |ui: &mut Ui, text: &mut String, name: &str, hint: &str, password: bool| {
        let edit = ui.add(egui::TextEdit::singleline(text).hint_text(hint).password(password).desired_width(260.0));
        edit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, name));
    };
    card(ui, "Proxy", None, |ui| {
        setting(ui, &tr("Use proxy server"), &tr("Send every request through an HTTP proxy."), |ui| {
            crate::widgets::toggle(ui, &mut d.proxy, &tr("Use proxy server"));
        });
        if d.proxy {
            divider(ui);
            setting(ui, &tr("Address"), "", |ui| field(ui, &mut d.proxy_host, &tr("Address"), "proxy.example.com", false));
            divider(ui);
            setting(ui, &tr("Port"), "", |ui| {
                let port = ui.add(egui::DragValue::new(&mut d.proxy_port).range(1..=65535));
                port.widget_info(|| egui::WidgetInfo { label: Some(tr("Port")), ..egui::WidgetInfo::drag_value(true, f64::from(d.proxy_port)) });
            });
            divider(ui);
            setting(ui, &tr("Use proxy credentials"), &tr("The password is kept until CrawlCraft quits; it is never saved."), |ui| {
                crate::widgets::toggle(ui, &mut d.proxy_credentials, &tr("Use proxy credentials"));
            });
            if d.proxy_credentials {
                divider(ui);
                setting(ui, &tr("User name"), "", |ui| field(ui, &mut d.proxy_user, &tr("User name"), "", false));
                divider(ui);
                setting(ui, &tr("Password"), "", |ui| field(ui, &mut d.proxy_password, &tr("Password"), "", true));
            }
        }
    });
    card(ui, "Connection", None, |ui| {
        setting(ui, &tr("Use IPv4 only"), &tr("Connect over IPv4 even when a site also has an IPv6 address."), |ui| {
            crate::widgets::toggle(ui, &mut d.ipv4_only, &tr("Use IPv4 only"));
        });
    });
}

fn export_name(shell: &mut Shell, ui: &mut Ui) {
    let d = &mut shell.settings.draft;
    card(ui, "", None, |ui| {
        crate::multi_window::format(ui, &mut d.export_format);
        divider(ui);
        crate::multi_window::pattern(ui, &mut d.export_name, d.export_format);
    });
    note(ui, Note::Info, &tr("Exports are written to the Downloads folder. A file with the same name is replaced."), |_| {});
}

fn storage(shell: &mut Shell, ui: &mut Ui) {
    use crate::app_settings::StorageChoice;
    let d = &mut shell.settings.draft;
    card(ui, "", None, |ui| {
        if choice(
            ui,
            d.storage == StorageChoice::Library,
            &tr("Crawl library"),
            &tr("Each crawl is saved to the folder below when it stops or pauses, and again when the window closes, so File › Crawls can open it later. Crawls are kept in memory while you work."),
        )
        .clicked()
        {
            d.storage = StorageChoice::Library;
        }
        let on = d.storage == StorageChoice::Library;
        ui.add_space(6.0);
        ui.add_enabled_ui(on, |ui| {
            setting(ui, &tr("Folder"), &tr("A local disk is best; a network or cloud-synced folder can be slow or lose files."), |ui| {
                if ui.button(tr("Reset")).clicked() {
                    d.library_dir.clear();
                }
                if ui.button(tr("Choose...")).clicked()
                    && let Some(p) = rfd::FileDialog::new().pick_folder()
                {
                    d.library_dir = p.display().to_string();
                }
            });
            ui.add_space(4.0);
            let shown = d.library_folder().map(|p| p.display().to_string()).unwrap_or_default();
            ui.add(egui::Label::new(egui::RichText::new(shown).monospace()).truncate());
        });
        divider(ui);
        if choice(
            ui,
            d.storage == StorageChoice::Memory,
            &tr("Memory only"),
            &tr("Crawls are kept in memory while CrawlCraft is open and are gone when it closes, unless you export them (File › Export...)."),
        )
        .clicked()
        {
            d.storage = StorageChoice::Memory;
        }
    });
    note(
        ui,
        Note::Info,
        &tr("Crawls already in the library stay in the old folder when you choose another; move the files yourself to keep them listed."),
        |_| {},
    );
}

fn retention(shell: &mut Shell, ui: &mut Ui) {
    use crate::app_settings::RetentionChoice;
    let d = &mut shell.settings.draft;
    card(ui, "", None, |ui| {
        setting(ui, &tr("Delete crawls automatically after"), &tr("Applies to the crawls already in the library as soon as you press OK."), |ui| {
            egui::ComboBox::from_id_salt("retention").selected_text(tr(d.retention.label())).width(120.0).show_ui(ui, |ui| {
                for c in RetentionChoice::ALL {
                    ui.selectable_value(&mut d.retention, c, tr(c.label()));
                }
            });
        });
        divider(ui);
        ui.add_enabled_ui(d.retention == RetentionChoice::Custom, |ui| {
            setting(ui, &tr("Custom number of days"), "", |ui| {
                pages_dialog::spin(ui, &mut d.retention_days, 1..=3650);
            });
        });
    });
    note(
        ui,
        Note::Info,
        &tr("A crawl locked in File › Crawls, or in a locked project there, is never deleted automatically, and neither is the one open."),
        |_| {},
    );
}

fn browser(shell: &mut Shell, ui: &mut Ui) {
    let d = &mut shell.settings.draft;
    let found = crawlcraft_engine::render::installed_browser();
    let (off, auto) = (d.no_browser, d.browser.is_empty());
    card(ui, "", None, |ui| {
        let help = match &found {
            Some(p) => format!("{} {}", tr("Found:"), p.display()),
            None => tr("None found on this computer."),
        };
        if choice(ui, auto && !off, &tr("Find an installed Chrome or Chromium"), &help).clicked() {
            d.no_browser = false;
            d.browser.clear();
        }
        divider(ui);
        if choice(ui, !auto && !off, &tr("Use this browser"), "").clicked() {
            d.no_browser = false;
            if auto {
                // Start from the one found, or a space so the choice holds until a path is typed.
                d.browser = found.as_ref().map_or_else(|| " ".into(), |p| p.display().to_string());
            }
        }
        if !d.browser.is_empty() && !d.no_browser {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.add_space(24.0);
                ui.add(egui::TextEdit::singleline(&mut d.browser).desired_width(360.0));
                if ui.button(tr("Browse...")).clicked()
                    && let Some(p) = rfd::FileDialog::new().pick_file()
                {
                    d.browser = p.display().to_string();
                }
            });
        }
        divider(ui);
        if choice(ui, off, &tr("Don't use a browser"), &tr("JavaScript rendering and logging in through a browser window aren't available then.")).clicked() {
            d.no_browser = true;
        }
    });
    note(ui, Note::Info, &tr("The browser is used when Configuration › Spider › Rendering is set to JavaScript."), |_| {});
}

fn trusted_certificates(shell: &mut Shell, ui: &mut Ui) {
    let s = &mut shell.settings;
    if let Some((kind, text)) = &s.cert_note {
        note(ui, *kind, text, |_| {});
    }
    let now = chrono::Utc::now();
    let mut remove = None;
    card(ui, "", None, |ui| {
        let certs = s.draft.described_certificates();
        if certs.is_empty() {
            ui.add_space(12.0);
            ui.vertical_centered(|ui| ui.label(egui::RichText::new(tr("No trusted certificates added yet.")).color(Theme::c().text_muted)));
            ui.add_space(12.0);
        }
        for (i, c) in certs.iter().enumerate() {
            if i > 0 {
                divider(ui);
            }
            let (name, help) = match c {
                Ok(c) => (c.subject.clone(), described(c, now)),
                Err(e) => (tr("Unreadable certificate"), e.clone()),
            };
            setting(ui, &name, &help, |ui| {
                if ui.button(tr("Remove")).clicked() {
                    remove = Some(i);
                }
            });
        }
    });
    if let Some(i) = remove {
        s.draft.trusted_certificates.remove(i);
        s.cert_note = None;
    }
    ui.horizontal(|ui| {
        if crate::widgets::primary_button(ui, &tr("Add Certificate..."), true).clicked()
            && let Some(path) = rfd::FileDialog::new().add_filter(tr("Certificates"), &["pem", "crt", "cer", "der"]).pick_file()
        {
            s.cert_note = Some(add_certificates(&mut s.draft, &path));
        }
        let any = !s.draft.trusted_certificates.is_empty();
        if ui.add_enabled(any, egui::Button::new(tr("Remove All"))).clicked() {
            s.draft.trusted_certificates.clear();
            s.cert_note = None;
        }
    });
    ui.add_space(14.0);
    discovery(s, ui);
    note(
        ui,
        Note::Info,
        &tr(
            "Crawls trust these certificates as well as the usual ones, so sites signed by a private authority (an intranet, say) can be crawled over HTTPS. JavaScript rendering uses the browser's own trusted certificates.",
        ),
        |_| {},
    );
}

/// The card that asks a site for its certificates and adds the ticked ones.
fn discovery(s: &mut SettingsState, ui: &mut Ui) {
    let d = &mut s.discovery;
    if let Some(from) = &d.running {
        match from.try_recv() {
            Err(TryRecvError::Empty) => ui.ctx().request_repaint_after(std::time::Duration::from_millis(200)),
            ended => {
                d.running = None;
                d.found = Some(ended.unwrap_or_else(|_| Err("The search stopped".into())).map(|shown| {
                    let last = shown.chain.len().saturating_sub(1);
                    let ticks = (0..shown.chain.len()).map(|i| i == last && !shown.trusted).collect();
                    (shown, ticks)
                }));
            }
        }
    }
    let mut add = Vec::new();
    card(ui, "Discover", None, |ui| {
        ui.label(
            egui::RichText::new(tr("Connects to a site and lists the certificates it shows. Add one only if you know who issued it."))
                .color(Theme::c().text_muted),
        );
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let field = ui.add(egui::TextEdit::singleline(&mut d.address).hint_text("https://www.example.com/").desired_width(360.0));
            let name = tr("Site address");
            field.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, &name));
            let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let ready = d.running.is_none() && !d.address.trim().is_empty();
            let clicked = ui.add_enabled(ready, egui::Button::new(tr("Discover"))).clicked();
            if ready && (clicked || entered) {
                let (to, from) = channel();
                let (address, system, ctx) = (d.address.clone(), s.draft.system(), ui.ctx().clone());
                std::thread::spawn(move || {
                    let _ = to.send(crawlcraft_engine::certs::discover(&address, &system));
                    ctx.request_repaint();
                });
                (d.running, d.found) = (Some(from), None);
            }
            if d.running.is_some() {
                ui.spinner();
            }
        });
        match &mut d.found {
            None => {}
            Some(Err(e)) => {
                ui.add_space(8.0);
                note(ui, Note::Error, &problem(e), |_| {});
            }
            Some(Ok((shown, ticks))) => {
                ui.add_space(8.0);
                ui.label(tr(if shown.trusted { "Crawls already trust this site." } else { "Crawls don't trust this site yet." }));
                for (level, (c, tick)) in shown.chain.iter().zip(ticks.iter_mut()).rev().enumerate() {
                    ui.horizontal(|ui| {
                        // Each certificate stands under the one that vouches for it.
                        ui.add_space(18.0 * level as f32);
                        ui.checkbox(tick, &c.subject).on_hover_text(described(c, chrono::Utc::now()));
                    });
                }
                ui.add_space(6.0);
                if ui.add_enabled(ticks.contains(&true), egui::Button::new(tr("Add Selected"))).clicked() {
                    add = shown.chain.iter().zip(ticks.iter()).filter(|(_, t)| **t).map(|(c, _)| c.der.clone()).collect();
                }
            }
        }
    });
    if !add.is_empty() {
        s.cert_note = Some(trust(&mut s.draft, add));
        s.discovery.found = None;
    }
}

/// Who issued a certificate and until when it is valid.
fn described(c: &CertInfo, now: chrono::DateTime<chrono::Utc>) -> String {
    let date = c.expires.map(|e| e.format("%Y-%m-%d").to_string()).unwrap_or_default();
    let when = if c.expired(now) { tr_args("Expired on {0}", &[&date]) } else { tr_args("Expires on {0}", &[&date]) };
    format!("{} · {when}", tr_args("Issued by {0}", &[&c.issuer]))
}

/// Adds certificates to the draft; says what happened.
fn trust(draft: &mut AppSettings, ders: Vec<Vec<u8>>) -> (Note, String) {
    match draft.trust(ders) {
        0 => (Note::Info, tr("These certificates are already trusted.")),
        n => (Note::Success, tr_args("{0} certificate(s) added. Press OK to keep them.", &[&n.to_string()])),
    }
}

/// Reads a certificate file into the draft; says what happened.
fn add_certificates(draft: &mut AppSettings, path: &std::path::Path) -> (Note, String) {
    let read = std::fs::read(path).map_err(|e| e.to_string()).and_then(|b| crawlcraft_engine::certs::read(&b));
    match read {
        Err(e) => (Note::Error, format!("{} {e}", tr("The certificate couldn't be added:"))),
        Ok(certs) => trust(draft, certs.into_iter().map(|c| c.der).collect()),
    }
}

fn notifications(shell: &mut Shell, ui: &mut Ui) {
    let s = &mut shell.settings;
    let result = s.test_notification.lock().ok().and_then(|r| r.clone());
    match result {
        Some(Ok(())) => note(
            ui,
            Note::Success,
            &tr("The test notification was sent. If it didn't show, allow notifications for CrawlCraft in your system settings."),
            |_| {},
        ),
        Some(Err(e)) => note(ui, Note::Error, &format!("{} {e}", tr("The notification couldn't be shown:")), |_| {}),
        None => {}
    }
    card(ui, "Desktop", None, |ui| {
        setting(ui, &tr("Notify me when a crawl finishes"), &tr("Shown when CrawlCraft isn't the window you're using."), |ui| {
            crate::widgets::toggle(ui, &mut s.draft.notify_on_finish, &tr("Notify me when a crawl finishes"));
        });
        divider(ui);
        setting(ui, &tr("Try it"), "", |ui| {
            if ui.button(tr("Send a Test Notification")).clicked() {
                let slot = s.test_notification.clone();
                let ctx = ui.ctx().clone();
                let (title, body) = crate::notify::crawl_ended_text("www.example.com", 1234, true);
                crate::notify::send(title, body, move |r| {
                    if let Ok(mut g) = slot.lock() {
                        *g = Some(r);
                    }
                    ctx.request_repaint();
                });
            }
        });
    });
    email(ui, s);
}

/// Settings › Notifications › E-mail: the account, the addresses and a test e-mail.
fn email(ui: &mut Ui, s: &mut SettingsState) {
    use crawlcraft_engine::mail::{Encryption, Method, PASSWORD_VARIABLE, Settings, test_mail};
    if let Some(rx) = &s.test_email {
        match rx.try_recv() {
            Ok(r) => (s.test_email, s.tested_email) = (None, Some(r)),
            Err(TryRecvError::Empty) => ui.ctx().request_repaint_after(std::time::Duration::from_millis(200)),
            Err(TryRecvError::Disconnected) => s.test_email = None,
        }
    }
    let d = &mut s.draft;
    card(ui, "E-mail", None, |ui| {
        ui.label(RichText::new(tr("Sent from:")).color(Theme::c().text));
        if choice(ui, d.email.method == Method::Off, &tr("No account: send no e-mail"), "").clicked() {
            d.email.method = Method::Off;
        }
        let help = tr("Google and Microsoft accounts can't be used directly yet: use their SMTP servers.");
        if choice(ui, d.email.method == Method::Smtp, &tr("Use my own SMTP server"), &help).clicked() {
            d.email.method = Method::Smtp;
        }
        ui.add_enabled_ui(d.email.method == Method::Smtp, |ui| {
            let a = &mut d.email.account;
            divider(ui);
            pages_dialog::field(ui, &tr("Username"), &tr("The e-mail address that signs in; e-mails come from it."), |ui| {
                text_field(ui, &mut a.username, "Username", "me@example.com", false);
            });
            pages_dialog::field(
                ui,
                &tr("Password"),
                &tr_args("Kept until CrawlCraft quits. Set {0} to use it in scheduled crawls and the command line.", &[PASSWORD_VARIABLE]),
                |ui| {
                    text_field(ui, &mut d.smtp_password, "Password", "", true);
                },
            );
            pages_dialog::field(ui, &tr("Host"), "", |ui| text_field(ui, &mut a.host, "Host", "smtp.example.com", false));
            pages_dialog::field(ui, &tr("Encryption"), &tr("TLS starts plain and switches to encryption (STARTTLS); SSL is encrypted from the start."), |ui| {
                crate::custom_window::combo(ui, "smtp_encryption", &mut a.encryption, &Encryption::ALL, Encryption::label, 120.0);
            });
            let usual = a.encryption.port();
            pages_dialog::field(ui, &tr("Port"), &tr_args("0 uses the usual port, {0}.", &[&usual.to_string()]), |ui| {
                pages_dialog::spin(ui, &mut a.port, 0..=65535);
            });
        });
        divider(ui);
        setting(ui, &tr("Send To"), &tr("The addresses e-mails go to, with commas between them."), |ui| {
            text_field(ui, &mut d.email.to, "Send To", &tr("e.g. me@example.com, colleague@example.com"), false);
        });
        divider(ui);
        let ready = d.email.method == Method::Smtp;
        setting(
            ui,
            &tr("Send an e-mail when a crawl finishes"),
            &tr("A summary of the crawl: what was crawled, how long it took and the issues found."),
            |ui| {
                ui.add_enabled_ui(ready, |ui| crate::widgets::toggle(ui, &mut d.email.on_finish, &tr("Send an e-mail when a crawl finishes")));
            },
        );
        divider(ui);
        let sending = s.test_email.is_some();
        setting(ui, &tr("Try it"), "", |ui| {
            let can = ready && !sending && !d.email.to.trim().is_empty();
            if ui.add_enabled(can, egui::Button::new(tr("Send a Test E-mail"))).clicked() {
                let (settings, password, to): (Settings, String, String) = (d.email.clone(), d.smtp_password.clone(), d.email.to.clone());
                let mail = test_mail(tr);
                let ctx = ui.ctx().clone();
                let (tx, rx) = channel();
                std::thread::spawn(move || {
                    let _ = tx.send(settings.send(&password, &to, &mail));
                    ctx.request_repaint();
                });
                (s.test_email, s.tested_email) = (Some(rx), None);
            }
            if sending {
                ui.spinner();
            }
        });
        let said = match &s.tested_email {
            Some(Ok(())) => Some((Note::Success, tr("The test e-mail was sent."))),
            Some(Err(e)) => Some((Note::Error, format!("{} {}", tr("The test e-mail wasn't sent:"), tr(e)))),
            None => None,
        };
        if let Some((kind, text)) = said {
            note(ui, kind, &text, |_| {});
        }
    });
}

/// A one-line text field, named for screen readers.
fn text_field(ui: &mut Ui, value: &mut String, name: &str, hint: &str, password: bool) {
    let edit = ui.add(egui::TextEdit::singleline(value).hint_text(hint).password(password).desired_width(300.0));
    edit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tr(name)));
}

fn mcp_server(shell: &mut Shell, ui: &mut Ui) {
    let d = &mut shell.settings.draft;
    note(
        ui,
        Note::Info,
        &tr(
            "An AI assistant that speaks MCP (Model Context Protocol) can crawl sites and read the results, in this window or with CrawlCraft's command-line tool. Any program on this computer can use the server while it runs, and what the assistant reads goes to its provider.",
        ),
        |_| {},
    );
    let (mut start, mut stop) = (false, false);
    let running = shell.mcp.as_ref().map(|m| m.url());
    card(ui, "Server in this window", None, |ui| {
        let state = tr(if running.is_some() { "Running" } else { "Stopped" });
        setting(ui, &state, &tr("The assistant works on the crawl this window shows."), |ui| {
            if running.is_some() {
                stop = ui.button(tr("Stop MCP Server")).clicked();
            } else {
                start = ui.add_enabled(d.errors().is_empty(), egui::Button::new(tr("Start MCP Server"))).clicked();
            }
        });
        divider(ui);
        let url = running.clone().unwrap_or_else(|| crate::mcp_server::address(d.mcp_port));
        setting(ui, &tr("Address"), &tr("Give it to the assistant as an HTTP server."), |ui| {
            if ui.button(tr("Copy")).clicked() {
                ui.ctx().copy_text(url.clone());
            }
            let shown = ui.add(egui::TextEdit::singleline(&mut url.as_str()).desired_width(230.0));
            shown.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tr("Address")));
        });
        divider(ui);
        pages_dialog::number_with(ui, "Port", &tr("A running server keeps its port and folders until it is started again."), &mut d.mcp_port, 1..=65535);
        divider(ui);
        pages_dialog::switch(ui, &mut d.mcp_auto_start, &tr("Start with CrawlCraft"), &tr("The server starts when the window opens."));
    });
    card(ui, "Files", None, |ui| {
        let folder = |ui: &mut Ui, label: &str, help: &str, value: &mut String| {
            setting(ui, &tr(label), &tr(help), |ui| {
                if ui.button(tr("Choose...")).clicked()
                    && let Some(p) = rfd::FileDialog::new().set_directory(AppSettings::agent_root(value)).pick_folder()
                {
                    *value = p.display().to_string();
                }
            });
            ui.add_space(4.0);
            ui.add(egui::Label::new(egui::RichText::new(AppSettings::agent_root(value).display().to_string()).monospace()).truncate());
        };
        folder(ui, "Read folder", "The only folder the assistant may open files in (configuration profiles).", &mut d.mcp_read_root);
        divider(ui);
        folder(ui, "Write folder", "The only folder the assistant may save files to (exports and profiles).", &mut d.mcp_write_root);
        divider(ui);
        setting(ui, &tr("Longest reply"), &tr("Bigger replies are refused, and the assistant is told to ask for fewer rows."), |ui| {
            ui.add(egui::DragValue::new(&mut d.mcp_max_response).range(10_000..=10_000_000).speed(1000.0).suffix(format!(" {}", tr("bytes"))));
        });
    });
    let (cli, found) = crate::app_settings::cli_path();
    let config = d.mcp_client_config(&cli);
    card(ui, "Without the window", None, |ui| {
        ui.label(tr("The assistant starts the command-line tool itself, and its crawls don't show here. Add this to its MCP settings:"));
        ui.add_space(6.0);
        let mut shown = config.as_str();
        ui.add(egui::TextEdit::multiline(&mut shown).code_editor().desired_width(f32::INFINITY).desired_rows(10));
        ui.add_space(6.0);
        if ui.button(tr("Copy")).clicked() {
            ui.ctx().copy_text(config.clone());
        }
    });
    if !found {
        note(
            ui,
            Note::Warning,
            &tr(
                "crawlcraft-cli wasn't found next to CrawlCraft. Download it from the Releases page, put it in a folder on your PATH or next to CrawlCraft, and set the command above to where it is.",
            ),
            |ui| {
                if ui.link(tr("Open the Releases page")).clicked() {
                    crate::widgets::open_in_browser(ui.ctx(), &[format!("https://github.com/{}/releases/latest", crate::updates::REPO)]);
                }
            },
        );
    }
    if start {
        let settings = shell.settings.draft.clone();
        crate::mcp_server::start(shell, &settings, ui.ctx());
    }
    if stop {
        crate::mcp_server::stop(shell);
    }
}

#[cfg(test)]
mod tests {
    /// Each accent swatch has its own name, so a screen reader can tell them apart.
    #[test]
    fn each_accent_swatch_is_named_by_its_hue() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(600.0, 300.0))), ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| {
            for hue in super::ACCENT_PRESETS {
                super::swatch(ui, hue, false);
            }
        });
        out.textures_delta.clear();
        let tree = out.platform_output.accesskit_update.expect("an accessibility tree");
        let names: Vec<&str> = tree.nodes.iter().filter_map(|(_, n)| n.label()).filter(|l| l.starts_with("Accent Colour")).collect();
        assert_eq!(names.len(), super::ACCENT_PRESETS.len(), "{names:?}");
        let distinct: std::collections::HashSet<&str> = names.iter().copied().collect();
        assert_eq!(distinct.len(), names.len(), "no two swatches share a name: {names:?}");
    }

    /// The proxy's fields are named, so a screen reader says what the focused field is for.
    #[test]
    fn the_proxy_fields_are_named() {
        let mut shell = crate::Shell::default();
        shell.settings.draft.proxy = true;
        shell.settings.draft.proxy_credentials = true;
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0))), ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| super::network(&mut shell, ui));
        out.textures_delta.clear();
        let tree = out.platform_output.accesskit_update.expect("an accessibility tree");
        let labels: Vec<&str> = tree.nodes.iter().filter_map(|(_, n)| n.label()).collect();
        for name in ["Address", "Port", "User name", "Password"] {
            assert!(labels.contains(&name), "{name} is named: {labels:?}");
        }
    }
}
