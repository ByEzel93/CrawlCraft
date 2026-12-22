//! The Spider pages of the configuration dialog (Crawl, Extraction, Limits, Rendering, Advanced,
//! Preferences), in the modelled program's control order, and the building blocks every page uses.

use crate::Shell;
use crate::config_window::Page;
use crate::i18n::tr;
use crate::theme::Theme;
use crawlcraft_core::config::{Limit, WINDOW_PRESETS};
use crawlcraft_core::{CrawlConfig, RenderWait, Rendering};
use egui::Ui;

/// Draws `page`. `locked`: a crawl is running or loaded, so a page with both kinds of settings greys
/// out those that only a new crawl would follow.
pub fn content(shell: &mut Shell, ui: &mut Ui, page: Page, locked: bool) {
    match page {
        Page::Crawl => crawl(ui, &mut shell.config_draft),
        Page::Extraction => extraction(ui, &mut shell.config_draft),
        Page::Limits => limits(ui, &mut shell.config_draft),
        Page::Rendering => rendering(ui, &mut shell.config_draft),
        Page::Advanced => advanced(ui, &mut shell.config_draft, locked),
        Page::Preferences => preferences(ui, &mut shell.config_draft, locked),
        p if !p.children().is_empty() => group(shell, ui, p),
        p => crate::config_more::content(shell, ui, p),
    }
}

/// A group page: its introduction (above) and a card listing its pages, each with what it is for.
fn group(shell: &mut Shell, ui: &mut Ui, p: Page) {
    section(ui, "Pages", None, |ui| {
        for (i, &k) in p.children().iter().enumerate() {
            if i > 0 {
                crate::pages_dialog::divider(ui);
            }
            let link = ui.add(egui::Label::new(egui::RichText::new(tr(k.label())).color(Theme::accent())).sense(egui::Sense::click()));
            if link.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                crate::config_window::go(&mut shell.config_ui, k);
            }
            ui.label(egui::RichText::new(tr(k.intro())).size(Theme::FONT_SMALL).color(Theme::c().text_muted));
        }
    });
}

/// A section of settings: a card with its title (see [`crate::pages_dialog::card`]).
pub fn section<R>(ui: &mut Ui, title: &str, width: Option<f32>, add: impl FnOnce(&mut Ui) -> R) -> R {
    crate::pages_dialog::card(ui, title, width, add)
}

/// `count` sections, one under another, each as wide as the page. `draw(ui, i)` draws section `i`.
pub fn stack(ui: &mut Ui, count: usize, mut draw: impl FnMut(&mut Ui, usize)) {
    for i in 0..count {
        draw(ui, i);
    }
}

/// A number setting switched on and off: the switch on the right, its value left of it.
fn limit(ui: &mut Ui, label: &str, help: &str, l: &mut Limit, min: u32) {
    use crate::pages_dialog::{field, spin};
    let help = if help.is_empty() { String::new() } else { tr(help) };
    field(ui, &tr(label), &help, |ui| {
        crate::widgets::toggle(ui, &mut l.on, &tr(label));
        ui.add_enabled_ui(l.on, |ui| spin(ui, &mut l.value, min..=u32::MAX));
    });
}

/// A multi-line text box editing one entry a line. Tab moves focus on (no tabs are typed), so the
/// box is no keyboard trap.
pub fn lines(ui: &mut Ui, v: &mut Vec<String>, rows: usize, width: f32, hint: &str) -> egui::Response {
    let mut text = v.join("\n");
    let resp = ui.add(egui::TextEdit::multiline(&mut text).desired_rows(rows).desired_width(width).code_editor().lock_focus(false).hint_text(tr(hint)));
    if resp.changed() {
        *v = if text.is_empty() { Vec::new() } else { text.split('\n').map(str::to_string).collect() };
    }
    resp
}

const CRAWL_STORE: &str = "Crawl requests the URLs these links lead to. Store keeps the links for the link tables and the tabs built on them.";

fn crawl(ui: &mut Ui, c: &mut CrawlConfig) {
    use crate::pages_dialog::{Cell, table_header, table_row_with};
    let pair = |ui: &mut Ui, label: &str, help: &str, crawl: &mut bool, store: &mut bool| {
        table_row_with(ui, label, help, vec![Cell::Edit(crawl), Cell::Edit(store)]);
    };
    stack(ui, 4, |ui, i| match i {
        1 => section(ui, "Crawl Behaviour", None, |ui| behaviour(ui, c)),
        0 => section(ui, "Resource Links", None, |ui| {
            ui.label(egui::RichText::new(tr(CRAWL_STORE)).color(Theme::c().text_muted));
            table_header(ui, &["Crawl", "Store"]);
            pair(ui, "Images", "From <img> tags. An image linked with <a> is checked either way.", &mut c.check_images, &mut c.store_images);
            pair(ui, "Media", "From <video> and <audio> tags.", &mut c.crawl_media, &mut c.store_media);
            pair(ui, "CSS", "From <link rel=\"stylesheet\"> tags.", &mut c.check_css, &mut c.store_css);
            pair(ui, "JavaScript", "From the src of <script> tags.", &mut c.check_javascript, &mut c.store_javascript);
            pair(ui, "SWF", "From <param> and <embed> tags.", &mut c.crawl_swf, &mut c.store_swf);
        }),
        2 => section(ui, "Page Links", None, |ui| {
            table_header(ui, &["Crawl", "Store"]);
            pair(ui, "Internal Hyperlinks", "Links to other pages of the site.", &mut c.crawl_internal, &mut c.store_internal);
            pair(ui, "External Links", "Links to other sites. Their pages are checked, never read.", &mut c.check_external, &mut c.store_external);
            pair(ui, "Canonicals", "From <link rel=\"canonical\"> tags.", &mut c.crawl_canonicals, &mut c.store_canonicals);
            pair(ui, "Pagination (Rel Next/Prev)", "From <link rel=\"next\"> and <link rel=\"prev\"> tags.", &mut c.crawl_pagination, &mut c.store_pagination);
            pair(ui, "Hreflang", "From <link rel=\"alternate\"> tags that name a language.", &mut c.crawl_hreflang, &mut c.store_hreflang);
            pair(ui, "AMP", "From <link rel=\"amphtml\"> tags.", &mut c.crawl_amp, &mut c.store_amp);
            pair(ui, "Meta Refresh", "From <meta http-equiv=\"refresh\"> tags.", &mut c.crawl_meta_refresh, &mut c.store_meta_refresh);
            pair(ui, "iframes", "From <iframe> tags.", &mut c.crawl_iframes, &mut c.store_iframes);
            pair(
                ui,
                "Mobile Alternate",
                "From <link rel=\"alternate\"> tags for screens up to 640 pixels wide.",
                &mut c.crawl_mobile_alternate,
                &mut c.store_mobile_alternate,
            );
            table_row_with(
                ui,
                "Uncrawlable Links",
                "Links a crawler can't follow, such as javascript: ones.",
                vec![Cell::Empty, Cell::Edit(&mut c.store_uncrawlable)],
            );
        }),
        _ => section(ui, "XML Sitemaps", None, |ui| sitemaps(ui, c)),
    });
}

fn behaviour(ui: &mut Ui, c: &mut CrawlConfig) {
    use crate::pages_dialog::switch;
    switch(
        ui,
        &mut c.check_outside_folder,
        &tr("Check Links Outside of Start Folder"),
        &tr("Fetch links that leave the start folder to see their status, without crawling on from them."),
    );
    switch(ui, &mut c.crawl_outside_folder, &tr("Crawl Outside of Start Folder"), &tr("Crawl the whole host, not only the start folder."));
    switch(ui, &mut c.crawl_all_subdomains, &tr("Crawl All Subdomains"), &tr("Treat other subdomains of the site as internal."));
    switch(ui, &mut c.follow_nofollow, &tr("Follow Internal \"nofollow\""), "");
    switch(ui, &mut c.follow_external_nofollow, &tr("Follow External \"nofollow\""), "");
    switch(
        ui,
        &mut c.crawl_invalid_links,
        &tr("Crawl Invalid Links"),
        &tr("List links whose address isn't a valid URL, with the reason, instead of skipping them."),
    );
}

fn sitemaps(ui: &mut Ui, c: &mut CrawlConfig) {
    use crate::pages_dialog::switch;
    switch(ui, &mut c.crawl_sitemaps, &tr("Crawl Linked XML Sitemaps"), &tr("Read the site's XML sitemaps and crawl the URLs they list."));
    ui.add_enabled_ui(c.crawl_sitemaps, |ui| {
        ui.indent("cfg_sitemaps", |ui| {
            switch(ui, &mut c.auto_discover_sitemaps, &tr("Auto Discover XML Sitemaps via robots.txt"), "");
            switch(ui, &mut c.crawl_these_sitemaps, &tr("Crawl These Sitemaps:"), "");
            ui.add_enabled_ui(c.crawl_these_sitemaps, |ui| lines(ui, &mut c.sitemap_urls, 6, ui.available_width(), "One URL a line"));
        });
    });
}

/// A switch for each thing read from a URL.
fn extraction(ui: &mut Ui, c: &mut CrawlConfig) {
    use crate::pages_dialog::{Cell, table_row, table_row_with};
    use crawlcraft_core::extraction::GROUPS;
    /// Its place among the groups.
    const STRUCTURED: usize = 3;
    stack(ui, GROUPS.len() + 2, |ui, i| {
        if i == STRUCTURED {
            let s = &mut c.structured;
            return section(ui, "Structured Data", None, |ui| {
                table_row(ui, "JSON-LD", vec![Cell::Edit(&mut s.jsonld)]);
                table_row(ui, "Microdata", vec![Cell::Edit(&mut s.microdata)]);
                table_row(ui, "RDFa", vec![Cell::Edit(&mut s.rdfa)]);
                table_row(ui, "Schema.org Validation", vec![Cell::Edit(&mut s.schema_org)]);
                table_row(ui, "Rich Result Validation", vec![Cell::Edit(&mut s.rich_results)]);
                table_row(ui, "Case-Sensitive", vec![Cell::Edit(&mut s.case_sensitive)]);
            });
        }
        let Some((title, items)) = GROUPS.get(i - usize::from(i > STRUCTURED)) else {
            let p = &mut c.pdf;
            return section(ui, "PDF", None, |ui| {
                table_row_with(
                    ui,
                    "Store PDF",
                    "Keeps each file and its text: for View Source, the exports and the word count.",
                    vec![Cell::Edit(&mut p.store)],
                );
                table_row_with(ui, "Extract PDF Properties", "Subject, author, dates and page count.", vec![Cell::Edit(&mut p.properties)]);
                table_row(ui, "Extract Links", vec![Cell::Edit(&mut p.links)]);
                let text = if p.links { Cell::Edit(&mut p.link_text) } else { Cell::Never };
                table_row_with(ui, "Extract Link Text", "The words each link is on. It takes longer.", vec![text]);
            });
        };
        section(ui, title, None, |ui| {
            for item in *items {
                let mut on = c.extracts(*item);
                table_row_with(ui, item.label(), item.help(), vec![Cell::Edit(&mut on)]);
                if on {
                    c.not_extracted.remove(item);
                } else {
                    c.not_extracted.insert(*item);
                }
            }
        });
    });
}

fn limits(ui: &mut Ui, c: &mut CrawlConfig) {
    use crate::pages_dialog::number;
    section(ui, "Crawl Limits", None, |ui| {
        let mut total = Limit { on: c.max_urls > 0, value: if c.max_urls > 0 { c.max_urls.min(u32::MAX as usize) as u32 } else { 5_000_000 } };
        limit(ui, "Limit Crawl Total", "", &mut total, 1);
        c.max_urls = if total.on { total.value as usize } else { 0 };
        limit(ui, "Limit Crawl Depth", "Depth is the fewest links from the start URL.", &mut c.depth_limit, 0);
        limit(ui, "Limit URLs Per Crawl Depth", "", &mut c.urls_per_depth, 1);
        limit(ui, "Limit Max Folder Depth", "2 leaves out /a/b/c/page.html.", &mut c.folder_depth, 0);
        limit(ui, "Limit Number of Query Strings", "2 leaves out /?a=1&b=2&c=3.", &mut c.query_strings, 0);
        limit(ui, "Limit Crawl Total Per Subdomain", "", &mut c.per_subdomain, 1);
    });
    section(ui, "Per URL", None, |ui| {
        number(ui, &tr("Max Redirects to Follow"), &mut c.max_redirects, 1..=20);
        number(ui, &tr("Max URL Length to Crawl"), &mut c.max_url_length, 0..=10_000);
        number(ui, &tr("Max Links per URL to Crawl"), &mut c.max_links_per_url, 1..=50_000);
        let mut kb = c.max_body_bytes / 1000;
        number(ui, &tr("Max Page Size (KB) to Crawl"), &mut kb, 1..=100_000);
        c.max_body_bytes = kb * 1000;
    });
    section(ui, "Limit by URL Path", None, |ui| {
        ui.label(egui::RichText::new(tr("Set the most URLs to crawl for URLs that match a regular expression.")).color(Theme::c().text_muted));
        ui.add_space(8.0);
        path_limits(ui, &mut c.path_limits);
    });
}

/// The Limit by URL Path rules: a regular expression and the most URLs it may match,
/// with a button to remove each, then Add and Delete All. A pattern that isn't a valid regular
/// expression says so under its row.
fn path_limits(ui: &mut Ui, list: &mut Vec<(String, u32)>) {
    if list.is_empty() {
        ui.label(egui::RichText::new(tr("No URL path limits configured")).color(Theme::c().text_disabled));
    } else {
        let mut gone = None;
        egui::Grid::new("cfg_path_limits").num_columns(3).spacing([8.0, 4.0]).show(ui, |ui| {
            ui.label(egui::RichText::new(tr("Regular Expression")).strong());
            ui.label(egui::RichText::new(tr("Limit")).strong());
            ui.label("");
            ui.end_row();
            for (i, (pattern, most)) in list.iter_mut().enumerate() {
                ui.add_sized([320.0, 22.0], egui::TextEdit::singleline(pattern).hint_text("/blog/"));
                crate::pages_dialog::spin(ui, most, 1..=u32::MAX);
                if ui.button("×").on_hover_text(tr("Remove this limit")).clicked() {
                    gone = Some(i);
                }
                ui.end_row();
                if let Err(e) = Some(pattern.trim()).filter(|p| !p.is_empty()).map_or(Ok(()), crawlcraft_core::rules::check_pattern) {
                    ui.label(egui::RichText::new(format!("{} {e}", tr("Not a valid regular expression:"))).color(Theme::c().danger));
                    ui.end_row();
                }
            }
        });
        if let Some(i) = gone {
            list.remove(i);
        }
    }
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if ui.button(tr("Add")).clicked() {
            list.push((String::new(), 100));
        }
        if ui.add_enabled(!list.is_empty(), egui::Button::new(tr("Delete All"))).clicked() {
            list.clear();
        }
    });
}

/// Archive Website: whether to save each response, and the folder it goes to.
/// A folder to save to: a field to type it in, and a button to choose it.
pub fn folder(ui: &mut Ui, name: &str, path: &mut String) {
    let name = tr(name);
    crate::pages_dialog::field(ui, &name, "", |ui| {
        let edit = ui.add(egui::TextEdit::singleline(path).desired_width(Theme::URL_FIELD).hint_text(tr("Choose a folder")));
        edit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, &name));
        if ui.button(tr("Choose...")).clicked()
            && let Some(p) = rfd::FileDialog::new().set_title(&name).pick_folder()
        {
            *path = p.display().to_string();
        }
    });
}

fn archive_website(ui: &mut Ui, r: &mut crawlcraft_core::RenderConfig) {
    use crate::pages_dialog::field;
    use crawlcraft_core::ArchiveFormat;
    let chosen = r.archive.then_some(r.archive_format);
    let label = |f: Option<ArchiveFormat>| tr(f.map_or("Do Not Archive", ArchiveFormat::label));
    let help = tr(chosen.map_or("Keep a copy of every page and file the crawl fetches.", ArchiveFormat::help));
    field(ui, &tr("Archive Website"), &help, |ui| {
        let shown = egui::ComboBox::from_id_salt("cfg_archive").selected_text(label(chosen)).width(220.0).show_ui(ui, |ui| {
            for f in std::iter::once(None).chain(ArchiveFormat::ALL.map(Some)) {
                if crate::widgets::dropdown_item(ui, chosen == f, &label(f), None).clicked() {
                    r.archive = f.is_some();
                    r.archive_format = f.unwrap_or(r.archive_format);
                }
            }
        });
        let name = format!("{}: {}", tr("Archive Website"), label(chosen));
        shown.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, &name));
    });
    if !r.archive {
        return;
    }
    folder(ui, "Archive Folder", &mut r.archive_folder);
    if r.archive_folder.trim().is_empty() {
        crate::pages_dialog::note(ui, crate::pages_dialog::Note::Warning, &tr("Nothing is archived until a folder is chosen."), |_| {});
    }
}

fn rendering(ui: &mut Ui, c: &mut CrawlConfig) {
    use crate::pages_dialog::{field, spin, switch};
    let r = &mut c.render;
    section(ui, "", None, |ui| {
        field(ui, &tr("Rendering"), &tr("See your site as a crawler that reads only the HTML sees it, or as one that runs JavaScript does."), |ui| {
            egui::ComboBox::from_id_salt("cfg_render_mode").selected_text(tr(r.mode.label())).width(220.0).show_ui(ui, |ui| {
                for m in Rendering::ALL {
                    if crate::widgets::dropdown_item(ui, r.mode == m, &tr(m.label()), None).clicked() {
                        r.mode = m;
                    }
                }
            });
        });
    });
    section(ui, "Archive Website", None, |ui| archive_website(ui, r));
    if r.mode != Rendering::JavaScript {
        return;
    }
    crate::pages_dialog::note(ui, crate::pages_dialog::Note::Info, &tr("Needs Google Chrome or Chromium installed on this computer."), |_| {});
    section(ui, "JavaScript", None, |ui| {
        switch(ui, &mut r.screenshots, &tr("Enable Rendered Page Screenshots"), "");
        switch(ui, &mut r.console_log, &tr("Enable JavaScript Error Reporting"), "");
        switch(ui, &mut r.flatten_shadow_dom, &tr("Flatten Shadow DOM"), &tr("Read what web components show (their shadow roots) as part of the page."));
        switch(ui, &mut r.flatten_iframes, &tr("Flatten iframes"), &tr("Read what iframes from the page's own site address show as part of the page."));
        field(ui, &tr("Render Wait"), "", |ui| {
            egui::ComboBox::from_id_salt("cfg_render_wait").selected_text(tr(r.wait.label())).width(220.0).show_ui(ui, |ui| {
                for w in RenderWait::ALL {
                    if crate::widgets::dropdown_item(ui, r.wait == w, &tr(w.label()), None).clicked() {
                        r.wait = w;
                    }
                }
            });
        });
        field(ui, &tr("AJAX Timeout (secs)"), "", |ui| {
            ui.add_enabled_ui(r.wait != RenderWait::PageLoad, |ui| spin(ui, &mut r.ajax_timeout_secs, 1.0..=300.0));
        });
    });
    section(ui, "Window Size", None, |ui| window_size(ui, r));
}

fn window_size(ui: &mut Ui, r: &mut crawlcraft_core::RenderConfig) {
    use crate::pages_dialog::{field, number, spin, switch};
    let before = (r.width, r.height, r.scale, r.mobile, r.touch, r.resize_to_content);
    field(ui, &tr("Presets"), "", |ui| {
        let name = |i: usize| WINDOW_PRESETS.get(i).map_or(String::new(), |p| format!("{} ({}×{})", tr(p.name), p.width, p.height));
        egui::ComboBox::from_id_salt("cfg_presets").selected_text(name(r.preset)).width(260.0).show_ui(ui, |ui| {
            for i in 0..WINDOW_PRESETS.len() {
                if crate::widgets::dropdown_item(ui, r.preset == i, &name(i), None).clicked() {
                    r.apply_preset(i);
                }
            }
        });
    });
    number(ui, &tr("Width"), &mut r.width, 1..=10_000);
    number(ui, &tr("Height"), &mut r.height, 1..=10_000);
    number(ui, &tr("Scaling Factor"), &mut r.scale, 0.1..=10.0);
    switch(ui, &mut r.touch, &tr("Touch Enabled"), "");
    switch(ui, &mut r.mobile, &tr("Mobile"), "");
    switch(ui, &mut r.resize_to_content, &tr("Resize to Content"), "");
    field(ui, &tr("Window Resize Time (secs)"), "", |ui| {
        ui.add_enabled_ui(r.resize_to_content, |ui| spin(ui, &mut r.resize_secs, 1..=300));
    });
    switch(ui, &mut r.rotate, &tr("Rotate"), "");
    ui.add_space(Theme::CFG_INSET);
    sample(ui, r.window());
    // Editing a preset's values makes it Custom.
    if before != (r.width, r.height, r.scale, r.mobile, r.touch, r.resize_to_content) && !preset_matches(r) {
        r.preset = WINDOW_PRESETS.len() - 1;
    }
}

/// Whether the window settings are still exactly the chosen preset's.
fn preset_matches(r: &crawlcraft_core::RenderConfig) -> bool {
    WINDOW_PRESETS.get(r.preset).is_some_and(|p| {
        (p.width, p.height, p.mobile, p.touch, p.resize) == (r.width, r.height, r.mobile, r.touch, r.resize_to_content)
            && (p.scale - r.scale).abs() < f32::EPSILON
    })
}

/// The window's shape, drawn to scale in a square, with its size under it.
fn sample(ui: &mut Ui, (w, h): (u32, u32)) {
    ui.vertical(|ui| {
        ui.label(egui::RichText::new(tr("Sample")).color(Theme::c().text_muted));
        let (rect, _) = ui.allocate_exact_size(egui::vec2(Theme::CFG_SAMPLE, Theme::CFG_SAMPLE), egui::Sense::hover());
        let p = ui.painter();
        p.rect_filled(rect, Theme::CARD_RADIUS, Theme::c().inner_alt);
        p.rect_stroke(rect, Theme::CARD_RADIUS, egui::Stroke::new(1.0, Theme::c().card_border), egui::StrokeKind::Inside);
        let k = (Theme::CFG_SAMPLE - 20.0) / w.max(h).max(1) as f32;
        let shape = egui::Rect::from_center_size(rect.center(), egui::vec2(w as f32 * k, h as f32 * k));
        p.rect_filled(shape, 3.0, Theme::c().surface);
        p.rect_stroke(shape, 3.0, egui::Stroke::new(1.5, Theme::c().mid_grey), egui::StrokeKind::Inside);
        ui.label(format!("({w}×{h})"));
    });
}

/// One list, in the original's order. What only counts while crawling is locked once there are results.
fn advanced(ui: &mut Ui, c: &mut CrawlConfig, locked: bool) {
    use crate::pages_dialog::{field, number, switch};
    section(ui, "", None, |ui| {
        ui.add_enabled_ui(!locked, |ui| {
            field(
                ui,
                &tr("Cookie Storage"),
                &tr("Send back the cookies sites set: never, only while the same page is fetched, or during the whole crawl."),
                |ui| {
                    egui::ComboBox::from_id_salt("cfg_cookies").selected_text(tr(c.cookie_storage.label())).width(220.0).show_ui(ui, |ui| {
                        for k in crawlcraft_core::CookieStorage::ALL {
                            if crate::widgets::dropdown_item(ui, c.cookie_storage == k, &tr(k.label()), None).clicked() {
                                c.cookie_storage = k;
                            }
                        }
                    });
                },
            );
        });
        switch(
            ui,
            &mut c.ignore_non_indexable_issues,
            &tr("Ignore Non-Indexable URLs for Issues"),
            &tr(
                "Don't flag non-indexable pages for their titles, descriptions, headings, social tags, structured data, little or hard to read content, crawl depth or being orphans.",
            ),
        );
        switch(
            ui,
            &mut c.ignore_paginated_duplicates,
            &tr("Ignore Paginated URLs for Duplicate Filters"),
            &tr(
                "Leave pages 2 and on of a series (with rel=\"prev\") out of the duplicate filters of titles, descriptions, keywords, headings and social tags.",
            ),
        );
        ui.add_enabled_ui(!locked, |ui| {
            switch(ui, &mut c.always_follow_redirects, &tr("Always Follow Redirects"), &tr("Follow redirects to the end, also in list mode."));
            switch(ui, &mut c.always_follow_canonicals, &tr("Always Follow Canonicals"), &tr("Crawl canonical targets, also in list mode."));
            switch(
                ui,
                &mut c.respect_noindex,
                &tr("Respect noindex"),
                &tr("Crawl pages with a noindex directive and follow their links, but leave them out of the results."),
            );
            switch(
                ui,
                &mut c.respect_canonicals,
                &tr("Respect Canonicals"),
                &tr("Crawl pages canonicalised to another URL, but leave them out of the results."),
            );
            switch(
                ui,
                &mut c.respect_next_prev,
                &tr("Respect Next/Prev"),
                &tr("Crawl pages 2 and on of a series (with rel=\"prev\"), but leave them out of the results."),
            );
            switch(
                ui,
                &mut c.respect_hsts,
                &tr("Respect HSTS Policy"),
                &tr("After a site sends Strict-Transport-Security, report its http:// links as a 307 to https://, as a browser goes."),
            );
        });
        switch(
            ui,
            &mut c.respect_self_refresh,
            &tr("Respect Self Referencing Meta Refresh"),
            &tr("Take a meta refresh that reloads the page itself as a reload, and leave it out of Redirection (Meta Refresh)."),
        );
        ui.add_enabled_ui(!locked, |ui| {
            switch(
                ui,
                &mut c.extract_srcset,
                &tr("Extract Images from srcset Attribute"),
                &tr("Also read the images an image or picture source lists in srcset, not only its src."),
            );
            switch(
                ui,
                &mut c.crawl_fragments,
                &tr("Crawl Fragment Identifiers"),
                &tr("Keep the part after # in links, so page#a and page#b are crawled as URLs of their own."),
            );
            switch(
                ui,
                &mut c.html_validation,
                &tr("Perform HTML Validation"),
                &tr("Check each page's HTML structure for the Validation tab: head and body, elements outside them, sizes."),
            );
            switch(
                ui,
                &mut c.green_hosting,
                &tr("Green Hosting Carbon Calculation"),
                &tr("Turn on if the site is hosted on green energy: its pages then count as less CO2. This isn't checked."),
            );
            switch(ui, &mut c.assume_html, &tr("Assume Pages are HTML"), &tr("Read an answer with no Content-Type as an HTML page, whatever its URL ends in."));
            number(ui, &tr("Response Timeout (secs)"), &mut c.response_timeout_secs, 1..=u64::from(u32::MAX));
            number(ui, &tr("5xx Response Retries"), &mut c.retries_5xx, 0..=u32::MAX);
            number(ui, &tr("Connection Failure Retries"), &mut c.connection_retries, 0..=20);
        });
    });
}

/// A width setting: its unit on the left, the Min and Max fields on the right.
fn min_max<T: egui::emath::Numeric>(ui: &mut Ui, unit: &str, min: &mut T, max: &mut T) {
    use crate::pages_dialog::{field, spin};
    field(ui, &tr(unit), "", |ui| {
        spin(ui, max, T::from_f64(0.0)..=T::from_f64(10_000.0));
        ui.label(egui::RichText::new(tr("Max")).color(Theme::c().text_muted));
        ui.add_space(12.0);
        spin(ui, min, T::from_f64(0.0)..=T::from_f64(10_000.0));
        ui.label(egui::RichText::new(tr("Min")).color(Theme::c().text_muted));
    });
}

fn preferences(ui: &mut Ui, c: &mut CrawlConfig, locked: bool) {
    use crate::pages_dialog::number;
    let CrawlConfig { thresholds: t, soft_404_phrases: phrases, non_descriptive_anchors: anchors, .. } = c;
    section(ui, "Page Title Width", None, |ui| {
        min_max(ui, "Pixels", &mut t.title_below_px, &mut t.title_over_px);
        min_max(ui, "Characters", &mut t.title_below_chars, &mut t.title_over_chars);
    });
    section(ui, "Meta Description Width", None, |ui| {
        min_max(ui, "Pixels", &mut t.meta_below_px, &mut t.meta_over_px);
        min_max(ui, "Characters", &mut t.meta_below_chars, &mut t.meta_over_chars);
    });
    section(ui, "Links", None, |ui| {
        number(ui, &tr("High External Outlinks"), &mut t.high_external_outlinks, 0..=10_000);
        number(ui, &tr("High Internal Outlinks"), &mut t.high_internal_outlinks, 0..=100_000);
        number(ui, &tr("High Crawl Depth"), &mut t.high_crawl_depth, 1..=100_000);
        ui.add_space(6.0);
        let label = ui.label(tr("Non-Descriptive Anchor Text:"));
        ui.label(egui::RichText::new(tr("One phrase a line; case, spaces and end punctuation are ignored.")).color(Theme::c().text_muted));
        lines(ui, anchors, 6, f32::INFINITY, "click here").labelled_by(label.id);
        if ui.add_enabled(*anchors != crawlcraft_core::crosspage::default_non_descriptive_anchors(), egui::Button::new(tr("Reset to Default"))).clicked() {
            *anchors = crawlcraft_core::crosspage::default_non_descriptive_anchors();
        }
    });
    section(ui, "Other", None, |ui| {
        number(ui, &tr("Max URL Length Chars"), &mut t.url_over_chars, 0..=10_000);
        number(ui, &tr("Max H1 Length Chars"), &mut t.h1_over_chars, 0..=10_000);
        number(ui, &tr("Max H2 Length Chars"), &mut t.h2_over_chars, 0..=10_000);
        number(ui, &tr("Max Image Alt Text Chars"), &mut t.alt_over_chars, 0..=10_000);
        number(ui, &tr("Max Image Size Kilobytes"), &mut t.image_over_kb, 0..=10_000);
        number(ui, &tr("Low Content Word Count"), &mut t.low_content_words, 0..=10_000);
        number(ui, &tr("Max Valid Document Size (MB)"), &mut t.max_document_mb, 1..=100);
        number(ui, &tr("Max Valid Resource Size (MB)"), &mut t.max_resource_mb, 1..=100);
        ui.add_space(6.0);
        ui.add_enabled_ui(!locked, |ui| {
            let label = ui.label(tr("Soft 404 Phrases:"));
            lines(ui, phrases, 6, f32::INFINITY, "One phrase a line").labelled_by(label.id);
            if ui.add_enabled(*phrases != crawlcraft_core::config::default_soft_404_phrases(), egui::Button::new(tr("Reset to Default"))).clicked() {
                *phrases = crawlcraft_core::config::default_soft_404_phrases();
            }
        });
    });
}
