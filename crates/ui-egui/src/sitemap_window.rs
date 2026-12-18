//! The Sitemaps menu's two windows: what the pages sitemap and the images one list, then the
//! export. Both edit a [`SitemapExport`] of the crawl configuration, so profiles keep them.

use crate::Shell;
use crate::i18n::{tr, tr_args};
use crate::pages_dialog::{self, PageRow, card, choice, divider, field, number, page_row, switch};
use crate::theme::Theme;
use crawlcraft_core::sitemap_export::{ChangeFrequency, Frequency, LEVELS, LastModified, PRIORITIES, SitemapExport};
use crawlcraft_engine::Command;
use egui::Ui;

/// A page of the windows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SitemapPage {
    #[default]
    Pages,
    LastModified,
    Priority,
    ChangeFrequency,
    Images,
    Hreflang,
    Segments,
}

impl SitemapPage {
    pub const ALL: [SitemapPage; 7] = [
        SitemapPage::Pages,
        SitemapPage::LastModified,
        SitemapPage::Priority,
        SitemapPage::ChangeFrequency,
        SitemapPage::Images,
        SitemapPage::Hreflang,
        SitemapPage::Segments,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SitemapPage::Pages => "Pages",
            SitemapPage::LastModified => "Last Modified",
            SitemapPage::Priority => "Priority",
            SitemapPage::ChangeFrequency => "Change Frequency",
            SitemapPage::Images => "Images",
            SitemapPage::Hreflang => "Hreflang",
            SitemapPage::Segments => "Segments",
        }
    }

    fn description(self) -> &'static str {
        match self {
            SitemapPage::Pages => "Which of the crawled URLs the sitemap lists.",
            SitemapPage::LastModified => "When each URL last changed, written as <lastmod>.",
            SitemapPage::Priority => "How much each URL matters within the site, written as <priority>, by its crawl depth.",
            SitemapPage::ChangeFrequency => "How often each URL is likely to change, written as <changefreq>.",
            SitemapPage::Images => "Which images are listed with the pages that show them.",
            SitemapPage::Hreflang => "The language versions of each page.",
            SitemapPage::Segments => "A sitemap for each segment of the site.",
        }
    }

    pub fn id(self) -> String {
        format!("{self:?}").to_ascii_lowercase()
    }

    /// Why this page's choices can't be used.
    fn error(self, o: &SitemapExport) -> Option<String> {
        match self {
            SitemapPage::Pages => o.response_error(),
            SitemapPage::LastModified => o.date_error(),
            SitemapPage::Images => o.external_patterns().err(),
            _ => None,
        }
    }

    /// Whether this page's choices in `o` aren't the defaults.
    fn changed(self, o: &SitemapExport) -> bool {
        let mut other = o.clone();
        reset(&mut other, self);
        other != *o
    }
}

/// Puts the choices of `page` back to the defaults.
fn reset(o: &mut SitemapExport, page: SitemapPage) {
    let d = SitemapExport::default();
    match page {
        SitemapPage::Pages => {
            *o = SitemapExport {
                last_modified: o.last_modified,
                date: std::mem::take(&mut o.date),
                priority: o.priority,
                priorities: o.priorities,
                change_frequency: o.change_frequency,
                frequencies: o.frequencies,
                images: o.images,
                noindex_images: o.noindex_images,
                relevant_images: o.relevant_images,
                max_image_inlinks: o.max_image_inlinks,
                external_images: std::mem::take(&mut o.external_images),
                hreflang: o.hreflang,
                by_segment: o.by_segment,
                ..d
            }
        }
        SitemapPage::LastModified => (o.last_modified, o.date) = (d.last_modified, d.date),
        SitemapPage::Priority => (o.priority, o.priorities) = (d.priority, d.priorities),
        SitemapPage::ChangeFrequency => (o.change_frequency, o.frequencies) = (d.change_frequency, d.frequencies),
        SitemapPage::Images => {
            (o.images, o.noindex_images) = (d.images, d.noindex_images);
            (o.relevant_images, o.max_image_inlinks) = (d.relevant_images, d.max_image_inlinks);
            o.external_images = d.external_images;
        }
        SitemapPage::Hreflang => o.hreflang = d.hreflang,
        SitemapPage::Segments => o.by_segment = d.by_segment,
    }
}

/// An open window: which sitemap it is for, the page shown and what is being edited.
pub struct SitemapWindow {
    pub images: bool,
    pub page: SitemapPage,
    draft: SitemapExport,
}

/// Opens the window of the images sitemap or of the pages one, at `page`.
pub fn open(shell: &mut Shell, images: bool, page: SitemapPage) {
    let c = shell.session.config();
    shell.sitemap = Some(SitemapWindow { images, page, draft: if images { c.images_sitemap_export } else { c.sitemap_export } });
}

/// What the footer's buttons asked for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Done {
    Cancel,
    Ok,
    Export,
}

pub fn show(shell: &mut Shell, ctx: &egui::Context) {
    let Some(w) = shell.sitemap.as_mut() else { return };
    let (mut open, mut done) = (true, None);
    let title = tr(if w.images { "Images Sitemap Export" } else { "XML Sitemap Export" });
    pages_dialog::window(title, ctx).id(egui::Id::unique("sitemap_export")).open(&mut open).default_size([820.0, 640.0]).min_size([680.0, 440.0]).show(
        ctx,
        |ui| {
            pages_dialog::panes(
                ui,
                "sitemap_export",
                w,
                |ui, w| done = footer(ui, &w.draft),
                list,
                |ui, w| {
                    egui::ScrollArea::vertical().id_salt(w.page).auto_shrink([false, false]).show(ui, |ui| page(ui, w));
                },
            );
        },
    );
    if !open || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        done = Some(Done::Cancel);
    }
    match done {
        None => {}
        Some(Done::Cancel) => shell.sitemap = None,
        Some(Done::Ok) => {
            keep(shell);
            shell.sitemap = None;
        }
        Some(Done::Export) => export(shell),
    }
}

/// Puts the choices in the configuration; whether they are for the images sitemap.
fn keep(shell: &mut Shell) -> bool {
    let Some(w) = shell.sitemap.as_ref() else { return false };
    let (images, draft) = (w.images, w.draft.clone());
    let mut c = shell.session.config();
    *if images { &mut c.images_sitemap_export } else { &mut c.sitemap_export } = draft;
    shell.run(Command::SetConfig(Box::new(c)));
    images
}

/// Asks where to, keeps the choices and writes the sitemap. The window stays open when no file
/// was chosen.
fn export(shell: &mut Shell) {
    let images = shell.sitemap.as_ref().is_some_and(|w| w.images);
    let suggested = shell.export_path(if images { "images_sitemap" } else { "sitemap" }, "xml");
    let mut dialog = rfd::FileDialog::new().add_filter("XML", &["xml"]);
    if let Some(name) = suggested.file_name() {
        dialog = dialog.set_file_name(name.to_string_lossy());
    }
    if let Some(folder) = suggested.parent() {
        dialog = dialog.set_directory(folder);
    }
    let Some(path) = dialog.save_file() else { return };
    keep(shell);
    shell.sitemap = None;
    shell.run(if images { Command::ExportImagesSitemap(path) } else { Command::ExportSitemap(path) });
}

fn footer(ui: &mut Ui, draft: &SitemapExport) -> Option<Done> {
    let mut done = None;
    let errors = draft.errors();
    ui.horizontal(|ui| {
        pages_dialog::status(ui, &errors);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if crate::widgets::primary_button(ui, &tr("Export..."), errors.is_empty()).clicked() {
                done = Some(Done::Export);
            }
            let button = |text: &str| egui::Button::new(tr(text)).min_size(egui::vec2(Theme::DIALOG_BUTTON, 0.0));
            if ui.add_enabled(errors.is_empty(), button("OK")).clicked() {
                done = Some(Done::Ok);
            }
            if ui.add(button("Cancel")).clicked() {
                done = Some(Done::Cancel);
            }
        });
    });
    done
}

fn list(ui: &mut Ui, w: &mut SitemapWindow) {
    ui.add_space(12.0);
    for p in SitemapPage::ALL {
        let label = tr(p.label());
        let (error, changed) = (p.error(&w.draft).is_some(), p.changed(&w.draft));
        let row = PageRow { label: &label, depth: 0, chosen: w.page == p, available: true, error, changed, group: None };
        if page_row(ui, &row).chosen {
            w.page = p;
        }
    }
}

fn page(ui: &mut Ui, w: &mut SitemapWindow) {
    pages_dialog::header(ui, None, &tr(w.page.label()), &tr(w.page.description()));
    if let Some(e) = w.page.error(&w.draft) {
        pages_dialog::note(ui, pages_dialog::Note::Error, &tr(&e), |_| {});
    }
    let o = &mut w.draft;
    match w.page {
        SitemapPage::Pages => pages(ui, o, w.images),
        SitemapPage::LastModified => last_modified(ui, o),
        SitemapPage::Priority => priority(ui, o),
        SitemapPage::ChangeFrequency => change_frequency(ui, o),
        SitemapPage::Images => images(ui, o, w.images),
        SitemapPage::Hreflang => card(ui, "", None, |ui| {
            switch(ui, &mut o.hreflang, &tr("List Language Versions"), &tr("Adds the hreflang links the crawl found on each page."));
        }),
        SitemapPage::Segments => card(ui, "", None, |ui| {
            let help = "Each segment's pages go to a file named after it, the pages in no segment to another, and the sitemap you save lists them all. Without segments it has no effect.";
            switch(ui, &mut o.by_segment, &tr("One Sitemap for Each Segment"), &tr(help));
        }),
    }
    ui.add_space(8.0);
}

/// Switches in a card, with a line between them: (setting, label, help).
fn switches(ui: &mut Ui, title: &str, rows: Vec<(&mut bool, &str, &str)>) {
    card(ui, title, None, |ui| {
        for (i, (on, label, help)) in rows.into_iter().enumerate() {
            if i > 0 {
                divider(ui);
            }
            switch(ui, on, &tr(label), &tr(help));
        }
    });
}

fn pages(ui: &mut Ui, o: &mut SitemapExport, images: bool) {
    let mut kinds = vec![
        (&mut o.noindex, "Noindex Pages", "Pages that ask search engines not to index them."),
        (&mut o.canonicalised, "Canonicalised Pages", "Pages whose canonical is another URL."),
        (&mut o.paginated, "Paginated Pages", "Page 2 and on of a series (with rel=\"prev\")."),
    ];
    if !images {
        kinds.push((&mut o.pdfs, "PDFs", ""));
    }
    switches(ui, "Also List", kinds);
    switches(
        ui,
        "Response Codes",
        vec![
            (&mut o.no_response, "No Response", "URLs that never answered, or that robots.txt kept from being crawled."),
            (&mut o.blocked_by_robots, "Blocked by robots.txt", "Pages crawled with robots.txt ignored that it disallows."),
            (&mut o.success, "Success (2xx)", ""),
            (&mut o.redirection, "Redirection (3xx)", ""),
            (&mut o.client_error, "Client Error (4xx)", ""),
            (&mut o.server_error, "Server Error (5xx)", ""),
        ],
    );
}

fn last_modified(ui: &mut Ui, o: &mut SitemapExport) {
    let mut on = o.last_modified != LastModified::Omit;
    card(ui, "", None, |ui| {
        if switch(ui, &mut on, &tr("Write Last Modified Dates"), "").changed() {
            o.last_modified = if on { LastModified::Header } else { LastModified::Omit };
        }
    });
    if !on {
        return;
    }
    card(ui, "Date", None, |ui| {
        let header = o.last_modified == LastModified::Header;
        if choice(ui, header, &tr("From the server"), &tr("The Last-Modified header; a URL without one gets the time of the export.")).clicked() {
            o.last_modified = LastModified::Header;
        }
        ui.add_space(6.0);
        if choice(ui, !header, &tr("One date for every URL"), &tr("A date, or a date and time with its time zone.")).clicked() {
            o.last_modified = LastModified::Date;
            if o.date.trim().is_empty() {
                o.date = chrono::Local::now().format("%Y-%m-%d").to_string();
            }
        }
        if o.last_modified == LastModified::Date {
            divider(ui);
            let name = tr("Date");
            field(ui, &name, "", |ui| {
                let edit = ui.add(egui::TextEdit::singleline(&mut o.date).hint_text("2026-01-31").desired_width(220.0));
                edit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, &name));
            });
        }
    });
}

/// The name of a [`SitemapExport::priorities`] or `frequencies` row.
fn depth_label(depth: usize) -> String {
    tr_args(if depth + 1 == LEVELS { "Crawl Depth {0} and deeper" } else { "Crawl Depth {0}" }, &[&depth.to_string()])
}

fn priority(ui: &mut Ui, o: &mut SitemapExport) {
    card(ui, "", None, |ui| {
        switch(ui, &mut o.priority, &tr("Write Priorities"), "");
    });
    if !o.priority {
        return;
    }
    card(ui, "Priority", None, |ui| {
        for (depth, v) in o.priorities.iter_mut().enumerate() {
            if depth > 0 {
                divider(ui);
            }
            field(ui, &depth_label(depth), "", |ui| {
                let value = egui::DragValue::new(v).range(PRIORITIES).speed(0.01).fixed_decimals(1);
                let edit = ui.add_sized([Theme::NUMBER_FIELD, 22.0], value);
                // As written: one decimal.
                if edit.changed() {
                    *v = (*v * 10.0).round() / 10.0;
                }
            });
        }
    });
}

fn change_frequency(ui: &mut Ui, o: &mut SitemapExport) {
    let mut on = o.change_frequency != ChangeFrequency::Omit;
    card(ui, "", None, |ui| {
        if switch(ui, &mut on, &tr("Write Change Frequencies"), "").changed() {
            o.change_frequency = if on { ChangeFrequency::Header } else { ChangeFrequency::Omit };
        }
    });
    if !on {
        return;
    }
    card(ui, "Frequency", None, |ui| {
        let header = o.change_frequency == ChangeFrequency::Header;
        let help = tr("Monthly for a URL whose Last-Modified header is over 24 hours old, daily for the others.");
        if choice(ui, header, &tr("From the Last-Modified header"), &help).clicked() {
            o.change_frequency = ChangeFrequency::Header;
        }
        ui.add_space(6.0);
        if choice(ui, !header, &tr("By crawl depth"), "").clicked() {
            o.change_frequency = ChangeFrequency::Depth;
        }
    });
    if o.change_frequency != ChangeFrequency::Depth {
        return;
    }
    card(ui, "By crawl depth", None, |ui| {
        for (depth, v) in o.frequencies.iter_mut().enumerate() {
            if depth > 0 {
                divider(ui);
            }
            field(ui, &depth_label(depth), "", |ui| {
                egui::ComboBox::from_id_salt(("frequency", depth)).selected_text(tr(v.label())).width(140.0).show_ui(ui, |ui| {
                    for f in Frequency::ALL {
                        if crate::widgets::dropdown_item(ui, *v == f, &tr(f.label()), None).clicked() {
                            *v = f;
                        }
                    }
                });
            });
        }
    });
}

fn images(ui: &mut Ui, o: &mut SitemapExport, images: bool) {
    // The images sitemap always lists them.
    if !images {
        card(ui, "", None, |ui| {
            switch(ui, &mut o.images, &tr("List Images"), &tr("Adds each page's images that the crawl found working."));
        });
        if !o.images {
            return;
        }
    }
    card(ui, "Images", None, |ui| {
        switch(ui, &mut o.noindex_images, &tr("Noindex Images"), &tr("Images whose response asks search engines not to index them."));
        divider(ui);
        let help = tr("Leaves out images linked from all over the site, such as logos and icons.");
        switch(ui, &mut o.relevant_images, &tr("Only Relevant Images"), &help);
        if o.relevant_images {
            divider(ui);
            number(ui, &tr("Most inlinks to an image"), &mut o.max_image_inlinks, 0..=1_000_000);
        }
    });
    card(ui, "Images on Other Hosts", None, |ui| {
        let help = tr("Only the site's own images are listed, and those whose whole address matches one of these regexes (one per line), such as a CDN's.");
        ui.add(egui::Label::new(egui::RichText::new(help).size(Theme::FONT_SMALL).color(Theme::c().text_muted)).wrap());
        ui.add_space(6.0);
        let width = ui.available_width();
        let edit = crate::config_pages::lines(ui, &mut o.external_images, 4, width, "https://cdn\\.example\\.com/.*");
        edit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tr("Images on Other Hosts")));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_changed_setting_marks_its_own_page_only() {
        let default = SitemapExport::default();
        type Change = fn(&mut SitemapExport);
        let cases: [(SitemapPage, Change); 6] = [
            (SitemapPage::Pages, |o| o.redirection = true),
            (SitemapPage::LastModified, |o| o.date = "2026-01-31".into()),
            (SitemapPage::Priority, |o| o.priorities[2] = 0.3),
            (SitemapPage::ChangeFrequency, |o| o.change_frequency = ChangeFrequency::Depth),
            (SitemapPage::Images, |o| o.max_image_inlinks += 1),
            (SitemapPage::Hreflang, |o| o.hreflang = true),
        ];
        for (page, change) in cases {
            let mut o = default.clone();
            change(&mut o);
            let marked: Vec<SitemapPage> = SitemapPage::ALL.into_iter().filter(|p| p.changed(&o)).collect();
            assert_eq!(marked, [page]);
        }
    }
}
