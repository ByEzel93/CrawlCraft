//! The Settings dialog (application settings, not crawl settings): a list of pages on the left and
//! the chosen page on the right, as the configuration dialog draws them. Only Language is built;
//! the other pages say so.

use crate::Shell;
use crate::i18n::{Lang, choose_language, language, tr};
use crate::theme::Theme;
use egui::Ui;

/// A page of the Settings dialog, in the modelled program's order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SettingsPage {
    #[default]
    Licence,
    UserInterface,
    Language,
    Network,
    ExportFilename,
    StorageMode,
    CrawlRetention,
    MemoryAllocation,
    EmbeddedBrowser,
    TrustedCertificates,
    Notifications,
    McpServer,
}

impl SettingsPage {
    pub const ALL: [SettingsPage; 12] = [
        SettingsPage::Licence,
        SettingsPage::UserInterface,
        SettingsPage::Language,
        SettingsPage::Network,
        SettingsPage::ExportFilename,
        SettingsPage::StorageMode,
        SettingsPage::CrawlRetention,
        SettingsPage::MemoryAllocation,
        SettingsPage::EmbeddedBrowser,
        SettingsPage::TrustedCertificates,
        SettingsPage::Notifications,
        SettingsPage::McpServer,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SettingsPage::Licence => "Licence",
            SettingsPage::UserInterface => "User Interface",
            SettingsPage::Language => "Language",
            SettingsPage::Network => "Network",
            SettingsPage::ExportFilename => "Export Filename",
            SettingsPage::StorageMode => "Storage Mode",
            SettingsPage::CrawlRetention => "Crawl Retention",
            SettingsPage::MemoryAllocation => "Memory Allocation",
            SettingsPage::EmbeddedBrowser => "Embedded Browser",
            SettingsPage::TrustedCertificates => "Trusted Certificates",
            SettingsPage::Notifications => "Notifications",
            SettingsPage::McpServer => "MCP Server",
        }
    }

    pub fn id(self) -> String {
        format!("{self:?}").to_ascii_lowercase()
    }

    pub fn available(self) -> bool {
        self == SettingsPage::Language
    }
}

/// The dialog's state: open or not, the page shown, the search text and the edited language.
#[derive(Default)]
pub struct SettingsState {
    pub open: bool,
    pub page: SettingsPage,
    pub search: String,
    pub language: Option<Lang>,
}

pub fn open(shell: &mut Shell, page: SettingsPage) {
    shell.settings = SettingsState { open: true, page, search: String::new(), language: Some(language()) };
}

pub fn show(shell: &mut Shell, ctx: &egui::Context) {
    if !shell.settings.open {
        return;
    }
    let (mut open, mut ok, mut cancel) = (true, false, false);
    egui::Window::new(tr("Settings"))
        .id(egui::Id::unique("app_settings"))
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_size([760.0, 520.0])
        .min_size([560.0, 380.0])
        .show(ctx, |ui| {
            egui::Panel::bottom("settings_footer").show(ui, |ui| {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ok = ui.add(egui::Button::new(tr("OK")).min_size(egui::vec2(72.0, 0.0))).clicked();
                        cancel = ui.add(egui::Button::new(tr("Cancel")).min_size(egui::vec2(72.0, 0.0))).clicked();
                    });
                });
                ui.add_space(4.0);
            });
            egui::Panel::left("settings_list")
                .default_size(Theme::SETTINGS_TREE)
                .size_range(Theme::CFG_TREE_MIN..=Theme::CFG_TREE_MAX)
                .show(ui, |ui| list(shell, ui));
            egui::CentralPanel::default().show(ui, |ui| page(shell, ui));
        });
    if ok
        && let Some(l) = shell.settings.language
        && l != language()
        && let Err(e) = choose_language(l)
    {
        shell.message = Some((format!("{} {e}", tr("The language couldn't be saved:")), true));
    }
    if ok || cancel || !open {
        shell.settings.open = false;
    }
}

fn list(shell: &mut Shell, ui: &mut Ui) {
    ui.add_space(Theme::CFG_INSET);
    ui.add(egui::TextEdit::singleline(&mut shell.settings.search).hint_text(tr("Search...")).desired_width(f32::INFINITY));
    ui.add_space(6.0);
    let q = shell.settings.search.trim().to_lowercase();
    for p in SettingsPage::ALL {
        if !q.is_empty() && !tr(p.label()).to_lowercase().contains(&q) && !p.label().to_lowercase().contains(&q) {
            continue;
        }
        let mut text = egui::RichText::new(tr(p.label()));
        if !p.available() {
            text = text.color(Theme::TEXT_DISABLED);
        }
        if ui.selectable_label(shell.settings.page == p, text).clicked() {
            shell.settings.page = p;
        }
    }
}

fn page(shell: &mut Shell, ui: &mut Ui) {
    let p = shell.settings.page;
    ui.add_space(Theme::CFG_INSET);
    ui.label(egui::RichText::new(tr(p.label())).font(Theme::bold(Theme::FONT_CFG_TITLE)));
    ui.add_space(6.0);
    ui.separator();
    ui.add_space(Theme::CFG_INSET);
    if !p.available() {
        ui.label(egui::RichText::new(tr("Not available in this version yet.")).color(Theme::TEXT_MUTED));
        return;
    }
    ui.label(tr("The language of the menus, tabs and messages."));
    ui.add_space(Theme::CFG_INSET);
    ui.horizontal(|ui| {
        ui.label(tr("Language"));
        let current = shell.settings.language.unwrap_or_else(language);
        // Language names stay in their own language, whatever the interface language is.
        egui::ComboBox::from_id_salt("settings_language").selected_text(current.native_name()).width(220.0).show_ui(ui, |ui| {
            for l in Lang::ALL {
                if ui.selectable_label(current == l, l.native_name()).clicked() {
                    shell.settings.language = Some(l);
                }
            }
        });
    });
}
