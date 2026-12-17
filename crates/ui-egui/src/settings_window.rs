//! The Settings dialog (the app's settings, not a crawl's): a list of pages on the left and the
//! chosen page on the right, as the configuration dialog draws them. What it edits is kept in
//! [`crate::app_settings`]; the language has its own file.

use crate::Shell;
use crate::app_settings::{AppSettings, DEFAULT_EXPORT_NAME, NameParts, TOKENS, export_file_name};
use crate::config_pages::section;
use crate::i18n::{Lang, choose_language, choose_system_language, follows_system, language, tr};
use crate::pages_dialog::{self, Note, note};
use crate::theme::Theme;
use egui::{Color32, Rect, Sense, Ui, pos2, vec2};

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
            SettingsPage::StorageMode => "Where the crawl data is kept while you work.",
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
            SettingsPage::UserInterface => &["Theme", "Accent Colour", "Focus mode"],
            SettingsPage::Language => &["System"],
            SettingsPage::Network => &["Proxy", "Port", "IPv4", "Password"],
            SettingsPage::ExportFilename => &["Date", "Domain", "Report Name"],
            SettingsPage::StorageMode => &["Database", "Memory"],
            SettingsPage::CrawlRetention => &["Delete"],
            SettingsPage::EmbeddedBrowser => &["Chrome", "JavaScript"],
            SettingsPage::TrustedCertificates => &["Certificate"],
            SettingsPage::Notifications => &["E-mail"],
            SettingsPage::McpServer => &["MCP", "AI"],
        }
    }

    pub fn id(self) -> String {
        format!("{self:?}").to_ascii_lowercase()
    }

    /// Pages that do something in this version (the rest say they don't yet).
    pub fn available(self) -> bool {
        !matches!(self, SettingsPage::CrawlRetention | SettingsPage::TrustedCertificates | SettingsPage::Notifications | SettingsPage::McpServer)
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
}

/// Opens the dialog at `page`, or at the page shown last.
pub fn open(shell: &mut Shell, page: Option<SettingsPage>) {
    let language = Some(if follows_system() { LangChoice::System } else { LangChoice::Fixed(language()) });
    let page = page.unwrap_or(shell.settings.page);
    shell.settings = SettingsState { open: true, page, search: String::new(), language, draft: shell.app.clone() };
}

pub fn show(shell: &mut Shell, ctx: &egui::Context) {
    if !shell.settings.open {
        return;
    }
    let (mut open, mut ok, mut cancel) = (true, false, false);
    let errors = shell.settings.draft.errors();
    crate::widgets::dialog(tr("Settings"), ctx)
        .id(egui::Id::unique("app_settings"))
        .open(&mut open)
        .resizable(true)
        .default_size([960.0, 640.0])
        .min_size([760.0, 480.0])
        .show(ctx, |ui| {
            egui::Panel::bottom("settings_footer").show_separator_line(true).show(ui, |ui| (ok, cancel) = pages_dialog::footer(ui, &errors));
            egui::Panel::left("settings_list")
                .default_size(Theme::SETTINGS_TREE)
                .size_range(Theme::CFG_TREE_MIN..=Theme::CFG_TREE_MAX)
                .show(ui, |ui| list(shell, ui));
            egui::CentralPanel::default().show(ui, |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| page(shell, ui));
            });
        });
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
        _ => false,
    }
}

/// The page list. A search matches a page's name and the words on it, and picks the first match.
fn list(shell: &mut Shell, ui: &mut Ui) {
    let searched = pages_dialog::search(ui, &mut shell.settings.search);
    let q = shell.settings.search.trim().to_lowercase();
    let matches = |p: SettingsPage| {
        q.is_empty()
            || std::iter::once(p.label()).chain(p.keywords().iter().copied()).any(|w| w.to_lowercase().contains(&q) || tr(w).to_lowercase().contains(&q))
    };
    let shown: Vec<SettingsPage> = SettingsPage::ALL.into_iter().filter(|&p| matches(p)).collect();
    if searched && let Some(&first) = shown.first() {
        shell.settings.page = first;
    }
    ui.spacing_mut().item_spacing.y = 0.0;
    for (index, p) in shown.into_iter().enumerate() {
        let label = tr(p.label());
        let row = pages_dialog::PageRow {
            label: &label,
            index,
            depth: 0,
            chosen: shell.settings.page == p,
            available: p.available(),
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
    pages_dialog::header(ui, &format!("{} › {}", tr("Settings"), tr(p.label())), &tr(p.description()));
    match p {
        SettingsPage::UserInterface => user_interface(shell, ui),
        SettingsPage::Language => language_page(shell, ui),
        SettingsPage::Network => network(shell, ui),
        SettingsPage::ExportFilename => export_name(shell, ui),
        SettingsPage::StorageMode => storage(ui),
        SettingsPage::EmbeddedBrowser => browser(shell, ui),
        SettingsPage::CrawlRetention | SettingsPage::TrustedCertificates | SettingsPage::Notifications | SettingsPage::McpServer => pages_dialog::not_yet(ui),
    }
}

fn user_interface(shell: &mut Shell, ui: &mut Ui) {
    let d = &mut shell.settings.draft;
    section(ui, "Theme", None, |ui| {
        egui::ComboBox::from_id_salt("settings_theme").selected_text(tr("Light")).width(220.0).show_ui(ui, |ui| {
            let _ = ui.selectable_label(true, tr("Light"));
            crate::widgets::not_yet(ui, egui::Button::selectable(false, tr("Dark")));
        });
    });
    section(ui, "Accent Colour", None, |ui| {
        ui.horizontal(|ui| {
            let mut hue = d.accent_hue.unwrap_or_else(Theme::default_hue);
            let (swatch, _) = ui.allocate_exact_size(vec2(26.0, 18.0), Sense::hover());
            ui.painter().rect_filled(swatch, Theme::radius(), Theme::accent_at(hue));
            ui.add_space(8.0);
            hue_slider(ui, &mut hue);
            if (hue - d.accent_hue.unwrap_or_else(Theme::default_hue)).abs() > f32::EPSILON {
                d.accent_hue = Some(hue);
            }
            ui.add_space(8.0);
            if ui.add_enabled(d.accent_hue.is_some(), egui::Button::new(tr("Reset to default"))).clicked() {
                d.accent_hue = None;
            }
        });
    });
    section(ui, "Focus Mode", None, |ui| {
        let mut off = false;
        crate::widgets::not_yet(ui, egui::Checkbox::new(&mut off, tr("Focus mode")));
    });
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
    ui.painter().rect_stroke(rect, 0.0, egui::Stroke::new(1.0, Theme::CONTROL_BORDER), egui::StrokeKind::Inside);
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
    ui.painter().rect_stroke(handle, 2.0, egui::Stroke::new(1.0, Theme::TEXT), egui::StrokeKind::Inside);
    resp.widget_info(|| egui::WidgetInfo::slider(true, f64::from(*hue), tr("Accent Colour")));
}

fn language_page(shell: &mut Shell, ui: &mut Ui) {
    let current = shell.settings.language.unwrap_or(LangChoice::Fixed(language()));
    // Language names stay in their own language, whatever the interface language is.
    let name = |c: LangChoice| match c {
        LangChoice::System => tr("System"),
        LangChoice::Fixed(l) => l.native_name().to_string(),
    };
    ui.horizontal(|ui| {
        ui.label(tr("Language"));
        egui::ComboBox::from_id_salt("settings_language").selected_text(name(current)).width(220.0).show_ui(ui, |ui| {
            for c in std::iter::once(LangChoice::System).chain(Lang::ALL.into_iter().map(LangChoice::Fixed)) {
                if ui.selectable_label(current == c, name(c)).clicked() {
                    shell.settings.language = Some(c);
                }
            }
        });
    });
}

fn network(shell: &mut Shell, ui: &mut Ui) {
    let d = &mut shell.settings.draft;
    section(ui, "Proxy", None, |ui| {
        ui.checkbox(&mut d.proxy, tr("Use proxy server"));
        ui.add_enabled_ui(d.proxy, |ui| {
            egui::Grid::new("proxy_grid").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                ui.label(tr("Address"));
                ui.add(egui::TextEdit::singleline(&mut d.proxy_host).hint_text("proxy.example.com").desired_width(280.0));
                ui.end_row();
                ui.label(tr("Port"));
                ui.add(egui::DragValue::new(&mut d.proxy_port).range(1..=65535));
                ui.end_row();
            });
            ui.add_space(6.0);
            ui.checkbox(&mut d.proxy_credentials, tr("Use proxy credentials"));
            ui.add_enabled_ui(d.proxy_credentials, |ui| {
                egui::Grid::new("proxy_auth_grid").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                    ui.label(tr("User name"));
                    ui.add(egui::TextEdit::singleline(&mut d.proxy_user).desired_width(280.0));
                    ui.end_row();
                    ui.label(tr("Password"));
                    ui.add(egui::TextEdit::singleline(&mut d.proxy_password).password(true).desired_width(280.0));
                    ui.end_row();
                });
                ui.label(egui::RichText::new(tr("The password is kept until CrawlCraft quits; it is never saved.")).color(Theme::TEXT_MUTED));
            });
        });
    });
    section(ui, "Connection", None, |ui| {
        ui.checkbox(&mut d.ipv4_only, tr("Use IPv4 only"));
    });
}

fn export_name(shell: &mut Shell, ui: &mut Ui) {
    let start = shell.session.start_url();
    let d = &mut shell.settings.draft;
    ui.horizontal(|ui| {
        ui.label(tr("File name"));
        ui.add(egui::TextEdit::singleline(&mut d.export_name).desired_width(320.0));
        egui::ComboBox::from_id_salt("export_token").selected_text(tr("Add token")).width(150.0).show_ui(ui, |ui| {
            for (token, label) in TOKENS {
                if ui.selectable_label(false, tr(label)).clicked() {
                    d.export_name.push_str(token);
                }
            }
        });
        if ui.add_enabled(d.export_name != DEFAULT_EXPORT_NAME, egui::Button::new(tr("Reset to default"))).clicked() {
            d.export_name = DEFAULT_EXPORT_NAME.into();
        }
    });
    ui.add_space(6.0);
    let parts = NameParts { report: "internal_all", start: Some(start.as_deref().unwrap_or("https://www.example.com/")), now: chrono::Local::now() };
    ui.label(egui::RichText::new(format!("{} {}", tr("Example:"), export_file_name(&d.export_name, &parts, "csv"))).color(Theme::TEXT_MUTED));
    ui.add_space(Theme::CFG_INSET);
    note(ui, Note::Info, &tr("Exports are written to the Downloads folder. A file with the same name is replaced."), |_| {});
}

fn storage(ui: &mut Ui) {
    note(
        ui,
        Note::Info,
        &tr("Crawls are kept in memory while CrawlCraft is open. Saving crawls to a database on disk isn't available in this version yet."),
        |_| {},
    );
    let mut memory = true;
    ui.radio_value(&mut memory, true, tr("Memory"));
    crate::widgets::not_yet(ui, egui::RadioButton::new(false, tr("Database")));
}

fn browser(shell: &mut Shell, ui: &mut Ui) {
    let d = &mut shell.settings.draft;
    let found = crawlcraft_engine::render::installed_browser();
    let mut auto = d.browser.is_empty();
    let was = auto;
    ui.radio_value(&mut auto, true, tr("Find an installed Chrome or Chromium"));
    ui.indent("auto_browser", |ui| match &found {
        Some(p) => ui.label(egui::RichText::new(format!("{} {}", tr("Found:"), p.display())).color(Theme::TEXT_MUTED)),
        None => ui.label(egui::RichText::new(tr("None found on this computer.")).color(Theme::DANGER)),
    });
    ui.add_space(6.0);
    ui.radio_value(&mut auto, false, tr("Use this browser"));
    if auto && !was {
        d.browser.clear();
    }
    if !auto && was {
        // Start from the one found, or a space so the choice holds until a path is typed.
        d.browser = found.as_ref().map_or_else(|| " ".into(), |p| p.display().to_string());
    }
    ui.indent("chosen_browser", |ui| {
        ui.add_enabled_ui(!auto, |ui| {
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut d.browser).desired_width(420.0));
                if ui.button(tr("Browse...")).clicked()
                    && let Some(p) = rfd::FileDialog::new().pick_file()
                {
                    d.browser = p.display().to_string();
                }
            });
        });
    });
    ui.add_space(Theme::CFG_INSET);
    note(ui, Note::Info, &tr("The browser is used when Configuration › Spider › Rendering is set to JavaScript."), |_| {});
}
