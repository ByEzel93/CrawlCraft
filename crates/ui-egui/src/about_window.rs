//! Help › About: what the program is, its version and where it comes from.

use egui::text::{LayoutJob, TextFormat};
use egui::{Label, RichText, Ui, vec2};

use crate::Shell;
use crate::i18n::tr;
use crate::pages_dialog::{card, field};
use crate::theme::Theme;
use crate::updates::{REPO, VERSION};
use crate::widgets::open_in_browser;

const WIDTH: f32 = 400.0;
const ICON: f32 = 80.0;

pub fn show(shell: &mut Shell, ctx: &egui::Context) {
    if !shell.show_about {
        return;
    }
    let mut open = true;
    let mut check = false;
    // A card keeps room for a scroll bar at its right; there is none here, so the window's margin gives it.
    let (side, end) = (Theme::DIALOG_PAD, Theme::DIALOG_PAD - 4);
    let margin = egui::Margin { left: side, right: side - 8, top: end, bottom: end };
    crate::widgets::dialog(tr("About CrawlCraft"), ctx).open(&mut open).resizable(false).content_margin(margin).show(ctx, |ui| {
        ui.set_width(WIDTH + 8.0);
        centred(ui, |ui| {
            ui.add_space(8.0);
            who(ui);
            ui.add_space(8.0);
            check = ui.button(tr("Check for Updates")).clicked();
        });
        ui.add_space(16.0);
        let site = format!("https://github.com/{REPO}");
        card(ui, "", None, |ui| {
            let version = format!("{site}/releases/tag/v{VERSION}");
            link(ui, "What's New", &tr("Release Notes"), &version);
            link(ui, "Source Code", &format!("github.com/{REPO}"), &site);
            link(ui, "Licence", &tr("MIT or Apache 2.0"), &format!("{site}/blob/main/LICENSE"));
            link(ui, "Fonts and Data", &tr("Sources and Licences"), &format!("{site}/blob/main/ATTRIBUTION.md"));
        });
        centred(ui, |ui| {
            ui.label(RichText::new(tr("© 2026 The CrawlCraft contributors")).size(Theme::FONT_SMALL).color(Theme::c().text_muted));
        });
    });
    if check {
        shell.updates.check(true, ctx);
    }
    shell.show_about = open && !ctx.input(|i| i.key_pressed(egui::Key::Escape));
}

/// Puts things in the middle over or under the card.
fn centred(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.allocate_ui_with_layout(vec2(WIDTH, 0.0), egui::Layout::top_down(egui::Align::Center), add);
}

/// The icon, the name as the top bar writes it, the version and what the program does.
fn who(ui: &mut Ui) {
    if let Some(icon) = crate::toolbar::app_icon(ui.ctx()) {
        ui.add(egui::Image::new(&icon).fit_to_exact_size(vec2(ICON, ICON)).corner_radius(18.0));
    }
    ui.add_space(6.0);
    let mut name = LayoutJob::default();
    for (part, colour) in [("Crawl", Theme::c().text), ("Craft", Theme::accent())] {
        name.append(part, 0.0, TextFormat::simple(Theme::bold(26.0), colour));
    }
    ui.label(name);
    ui.label(RichText::new(format!("{} {VERSION}", tr("Version"))).color(Theme::c().text_muted));
    ui.add_space(8.0);
    let about = tr("Crawls your website the way a search engine does and shows you what to fix. Free and open source.");
    ui.add(Label::new(RichText::new(about).color(Theme::c().text)).wrap().halign(egui::Align::Center));
}

fn link(ui: &mut Ui, name: &str, shown: &str, address: &str) {
    field(ui, &tr(name), "", |ui| {
        if ui.link(shown).on_hover_text(address).clicked() {
            open_in_browser(ui.ctx(), &[address]);
        }
    });
}
