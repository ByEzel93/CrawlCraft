//! The Spider pages of the configuration dialog (Crawl, Extraction, Limits, Rendering, Advanced,
//! Preferences), in the modelled program's control order, and the building blocks every page uses.

use crate::Shell;
use crate::config_window::Page;
use crate::i18n::tr;
use crate::theme::Theme;
use crawlcraft_core::config::{Limit, WINDOW_PRESETS};
use crawlcraft_core::{CrawlConfig, RenderWait, Rendering, Scope};
use egui::Ui;

/// Draws a page's content.
pub fn content(shell: &mut Shell, ui: &mut Ui, page: Page) {
    match page {
        Page::Crawl => crawl(ui, &mut shell.config_draft),
        Page::Extraction => extraction(ui),
        Page::Limits => limits(ui, &mut shell.config_draft),
        Page::Rendering => rendering(ui, &mut shell.config_draft),
        Page::Advanced => advanced(ui, &mut shell.config_draft),
        Page::Preferences => preferences(ui, &mut shell.config_draft),
        p if !p.children().is_empty() => group(shell, ui, p),
        p if !p.available() => {
            ui.label(egui::RichText::new(tr("Not available in this version yet.")).color(Theme::TEXT_MUTED));
        }
        p => crate::config_more::content(shell, ui, p),
    }
}

/// A group page: its introduction (above) and links to its pages.
fn group(shell: &mut Shell, ui: &mut Ui, p: Page) {
    ui.label(egui::RichText::new(tr("Pages")).strong());
    ui.add_space(4.0);
    for &k in p.children() {
        let mut text = egui::RichText::new(tr(k.label())).color(Theme::LINK_BLUE);
        if !k.available() {
            text = text.color(Theme::TEXT_DISABLED);
        }
        if ui.add(egui::Label::new(text).sense(egui::Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            shell.config_ui.page = k;
        }
    }
}

/// A bordered section with its title on the top border; `width` fixes its width.
pub fn section<R>(ui: &mut Ui, title: &str, width: Option<f32>, add: impl FnOnce(&mut Ui) -> R) -> R {
    let frame = egui::Frame::new()
        .stroke(egui::Stroke::new(1.0, Theme::BOX_BORDER))
        .corner_radius(Theme::RADIUS)
        .inner_margin(egui::Margin { left: Theme::CFG_SECTION_PAD, right: Theme::CFG_SECTION_PAD, top: Theme::CFG_SECTION_TOP, bottom: Theme::CFG_SECTION_PAD })
        .outer_margin(Theme::CFG_SECTION_OUTER);
    let shown = frame.show(ui, |ui| {
        if let Some(w) = width {
            ui.set_min_width(w);
            ui.set_max_width(w);
        }
        // Controls stack top to bottom, whatever layout the section sits in.
        ui.with_layout(egui::Layout::top_down(egui::Align::Min), add).inner
    });
    if !title.is_empty() {
        let rect = shown.response.rect.shrink(f32::from(Theme::CFG_SECTION_OUTER));
        let galley = ui.painter().layout_no_wrap(tr(title), Theme::bold(Theme::FONT), Theme::TEXT);
        let at = egui::pos2(rect.left() + 8.0, rect.top() - galley.size().y / 2.0);
        let behind = egui::Rect::from_min_size(at, galley.size()).expand2(egui::vec2(3.0, 0.0));
        ui.painter().rect_filled(behind, 0.0, ui.visuals().panel_fill);
        ui.painter().galley(at, galley, Theme::TEXT);
    }
    shown.inner
}

/// `count` sections side by side, wrapping into rows as the window narrows. `draw(ui, i)` draws
/// section `i`; each section's width is measured as it's drawn and used to break the rows on the
/// next frame.
pub fn flow(ui: &mut Ui, id: &str, count: usize, mut draw: impl FnMut(&mut Ui, usize)) {
    let key = egui::Id::unique(("cfg_flow", id));
    let widths: Vec<f32> = ui.data(|d| d.get_temp(key)).unwrap_or_else(|| vec![0.0; count]);
    let room = ui.available_width();
    let mut rows: Vec<Vec<usize>> = vec![Vec::new()];
    let mut used = 0.0;
    for i in 0..count {
        let w = widths.get(i).copied().unwrap_or(0.0);
        if let Some(row) = rows.last_mut()
            && !row.is_empty()
            && used + w > room
        {
            rows.push(Vec::new());
            used = 0.0;
        }
        used += w + Theme::CFG_INSET;
        if let Some(row) = rows.last_mut() {
            row.push(i);
        }
    }
    let mut measured = vec![0.0; count];
    for row in rows {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = Theme::CFG_INSET;
            for i in row {
                let before = ui.cursor().left();
                draw(ui, i);
                measured[i] = ui.cursor().left() - before;
            }
        });
    }
    if measured != widths {
        ui.data_mut(|d| d.insert_temp(key, measured));
        ui.ctx().request_repaint();
    }
}

/// A setting this version can't change: drawn disabled, with its fixed state and a note.
pub fn fixed(ui: &mut Ui, on: bool, label: &str) {
    let mut v = on;
    let text = if label.is_empty() { String::new() } else { tr(label) };
    ui.add_enabled(false, egui::Checkbox::new(&mut v, text)).on_disabled_hover_text(tr(if on {
        "Always on in this version."
    } else {
        "Not available in this version yet."
    }));
}

/// A number field; its tooltip gives the range.
pub fn spin<T: egui::emath::Numeric>(ui: &mut Ui, v: &mut T, range: std::ops::RangeInclusive<T>) -> egui::Response {
    let tip = tr("Range: {0} to {1}").replace("{0}", &range.start().to_f64().to_string()).replace("{1}", &range.end().to_f64().to_string());
    ui.add(egui::DragValue::new(v).range(range)).on_hover_text(tip)
}

/// A label and a number field, as one grid row.
pub fn number<T: egui::emath::Numeric>(ui: &mut Ui, label: &str, v: &mut T, range: std::ops::RangeInclusive<T>) {
    ui.label(tr(label));
    spin(ui, v, range);
    ui.end_row();
}

/// A checkbox and the number field it enables, as one grid row.
fn limit(ui: &mut Ui, label: &str, l: &mut Limit, min: u32) {
    ui.checkbox(&mut l.on, tr(label));
    ui.add_enabled_ui(l.on, |ui| spin(ui, &mut l.value, min..=u32::MAX));
    ui.end_row();
}

/// A multi-line text box editing one entry a line.
pub fn lines(ui: &mut Ui, v: &mut Vec<String>, rows: usize, width: f32, hint: &str) -> egui::Response {
    let mut text = v.join("\n");
    let resp = ui.add(egui::TextEdit::multiline(&mut text).desired_rows(rows).desired_width(width).code_editor().hint_text(tr(hint)));
    if resp.changed() {
        *v = if text.is_empty() { Vec::new() } else { text.split('\n').map(str::to_string).collect() };
    }
    resp
}

/// A Crawl/Store row: the Crawl box is the setting; Store is always on (links are always kept).
fn crawl_store(ui: &mut Ui, label: &str, crawl: Option<&mut bool>) {
    ui.label(tr(label));
    match crawl {
        Some(v) => {
            ui.checkbox(v, "");
            fixed(ui, true, "");
        }
        None => {
            fixed(ui, false, "");
            fixed(ui, false, "");
        }
    }
    ui.end_row();
}

fn crawl_store_header(ui: &mut Ui) {
    ui.label("");
    ui.label(egui::RichText::new(tr("Crawl")).strong());
    ui.label(egui::RichText::new(tr("Store")).strong());
    ui.end_row();
}

fn crawl(ui: &mut Ui, c: &mut CrawlConfig) {
    flow(ui, "crawl", 4, |ui, i| match i {
        0 => section(ui, "Resource Links", None, |ui| {
            egui::Grid::new("cfg_resources").num_columns(3).spacing([20.0, 6.0]).show(ui, |ui| {
                crawl_store_header(ui);
                crawl_store(ui, "Images", Some(&mut c.check_images));
                crawl_store(ui, "Media", None);
                crawl_store(ui, "CSS", Some(&mut c.check_css));
                crawl_store(ui, "JavaScript", Some(&mut c.check_javascript));
                crawl_store(ui, "SWF", None);
            });
        }),
        1 => section(ui, "Crawl Behaviour", None, |ui| behaviour(ui, c)),
        2 => section(ui, "Page Links", None, |ui| page_links(ui, c)),
        _ => section(ui, "XML Sitemaps", None, |ui| sitemaps(ui, c)),
    });
}

fn behaviour(ui: &mut Ui, c: &mut CrawlConfig) {
    ui.spacing_mut().item_spacing.y = Theme::CFG_INSET;
    ui.checkbox(&mut c.check_outside_folder, tr("Check Links Outside of Start Folder"));
    let mut outside = c.scope == Scope::Subdomain;
    if ui.checkbox(&mut outside, tr("Crawl Outside of Start Folder")).changed() {
        c.scope = if outside { Scope::Subdomain } else { Scope::Subfolder };
    }
    ui.checkbox(&mut c.crawl_all_subdomains, tr("Crawl All Subdomains"));
    ui.checkbox(&mut c.follow_nofollow, tr("Follow Internal \"nofollow\""));
    ui.checkbox(&mut c.follow_external_nofollow, tr("Follow External \"nofollow\""));
    fixed(ui, false, "Crawl Invalid Links");
}

fn page_links(ui: &mut Ui, c: &mut CrawlConfig) {
    egui::Grid::new("cfg_pagelinks").num_columns(3).spacing([20.0, 6.0]).show(ui, |ui| {
        crawl_store_header(ui);
        ui.label(tr("Internal Hyperlinks"));
        fixed(ui, true, "");
        fixed(ui, true, "");
        ui.end_row();
        crawl_store(ui, "External Links", Some(&mut c.check_external));
        ui.label(tr("Canonicals"));
        fixed(ui, true, "");
        fixed(ui, true, "");
        ui.end_row();
        crawl_store(ui, "Pagination (Rel Next/Prev)", Some(&mut c.crawl_pagination));
        crawl_store(ui, "Hreflang", Some(&mut c.crawl_hreflang));
        crawl_store(ui, "AMP", Some(&mut c.crawl_amp));
        crawl_store(ui, "Meta Refresh", None);
        crawl_store(ui, "iframes", None);
        crawl_store(ui, "Mobile Alternate", None);
        ui.label(tr("Uncrawlable Links"));
        ui.label("");
        fixed(ui, false, "");
        ui.end_row();
    });
}

fn sitemaps(ui: &mut Ui, c: &mut CrawlConfig) {
    ui.checkbox(&mut c.crawl_sitemaps, tr("Crawl Linked XML Sitemaps"));
    ui.add_space(6.0);
    ui.add_enabled_ui(c.crawl_sitemaps, |ui| {
        ui.horizontal(|ui| {
            ui.add_space(Theme::CFG_INDENT);
            ui.vertical(|ui| {
                ui.label(tr("Additionally:"));
                ui.checkbox(&mut c.auto_discover_sitemaps, tr("Auto Discover XML Sitemaps via robots.txt"));
                ui.checkbox(&mut c.crawl_these_sitemaps, tr("Crawl These Sitemaps:"));
                ui.add_enabled_ui(c.crawl_these_sitemaps, |ui| lines(ui, &mut c.sitemap_urls, 8, 200.0, "One URL a line"));
            });
        });
    });
}

/// Everything here is read from every page in this version, or not read at all.
fn extraction(ui: &mut Ui) {
    const GROUPS: [(&str, &[(&str, bool)]); 6] = [
        (
            "Page Details",
            &[
                ("Page Title", true),
                ("Meta Description", true),
                ("Meta Keywords", true),
                ("H1", true),
                ("H2", true),
                ("Indexability", true),
                ("Word Count", true),
                ("Readability", true),
                ("Text to Code Ratio", true),
                ("Hash Value", true),
                ("Page Size", true),
                ("Forms", true),
                ("Social Meta Tags", true),
                ("Accessibility", true),
            ],
        ),
        ("URL Details", &[("Response Time", true), ("Last Modified", true), ("HTTP Headers", true), ("Cookies", true)]),
        ("Directives", &[("Meta Robots", true), ("X-Robots-Tag", true)]),
        (
            "Structured Data",
            &[
                ("JSON-LD", true),
                ("Microdata", true),
                ("RDFa", true),
                ("Schema.org Validation", false),
                ("Google Rich Result Feature Validation", false),
                ("Case-Sensitive", false),
            ],
        ),
        ("HTML", &[("Store HTML", true), ("Store Rendered HTML", true)]),
        ("PDF", &[("Store PDF", false), ("Extract PDF Properties", false), ("Extract Links", false), ("Extract Link Text", false)]),
    ];
    flow(ui, "extraction", GROUPS.len(), |ui, i| {
        let (title, items) = GROUPS[i];
        section(ui, title, Some(240.0), |ui| {
            for (item, on) in items {
                fixed(ui, *on, item);
            }
        });
    });
}

fn limits(ui: &mut Ui, c: &mut CrawlConfig) {
    egui::Grid::new("cfg_limits").num_columns(2).spacing([24.0, 8.0]).show(ui, |ui| {
        let mut total = Limit { on: c.max_urls > 0, value: if c.max_urls > 0 { c.max_urls.min(u32::MAX as usize) as u32 } else { 5_000_000 } };
        limit(ui, "Limit Crawl Total", &mut total, 1);
        c.max_urls = if total.on { total.value as usize } else { 0 };
        limit(ui, "Limit Crawl Depth", &mut c.depth_limit, 0);
        limit(ui, "Limit URLs Per Crawl Depth", &mut c.urls_per_depth, 1);
        limit(ui, "Limit Max Folder Depth", &mut c.folder_depth, 0);
        limit(ui, "Limit Number of Query Strings", &mut c.query_strings, 0);
        limit(ui, "Limit Crawl Total Per Subdomain", &mut c.per_subdomain, 1);
        number(ui, "Max Redirects to Follow", &mut c.max_redirects, 1..=20);
        number(ui, "Max URL Length to Crawl", &mut c.max_url_length, 0..=10_000);
        number(ui, "Max Links per URL to Crawl", &mut c.max_links_per_url, 1..=50_000);
        let mut kb = c.max_body_bytes / 1000;
        number(ui, "Max Page Size (KB) to Crawl", &mut kb, 1..=100_000);
        c.max_body_bytes = kb * 1000;
    });
    ui.add_space(Theme::CFG_GAP);
    section(ui, "Limit by URL Path", None, |ui| {
        ui.label(tr("Set the most URLs to crawl for URLs that match a regular expression."));
        ui.add_space(6.0);
        ui.label(egui::RichText::new(tr("No URL path limits configured")).color(Theme::TEXT_MUTED));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            for b in ["Add", "Delete All"] {
                ui.add_enabled(false, egui::Button::new(tr(b))).on_disabled_hover_text(tr("Not available in this version yet."));
            }
        });
    });
}

fn rendering(ui: &mut Ui, c: &mut CrawlConfig) {
    let r = &mut c.render;
    ui.horizontal(|ui| {
        ui.label(tr("Rendering"));
        egui::ComboBox::from_id_salt("cfg_render_mode")
            .selected_text(tr(r.mode.label()))
            .width(260.0)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut r.mode, Rendering::TextOnly, tr(Rendering::TextOnly.label()));
                ui.add_enabled(false, egui::Button::selectable(false, tr("Old AJAX Crawling Scheme")))
                    .on_disabled_hover_text(tr("Not available in this version yet."));
                ui.selectable_value(&mut r.mode, Rendering::JavaScript, tr(Rendering::JavaScript.label()));
            })
            .response
            .on_hover_text(tr("See your site as a crawler that reads only the HTML sees it, or as one that runs JavaScript does."));
    });
    ui.add_space(Theme::CFG_INSET);
    if r.mode != Rendering::JavaScript {
        return;
    }
    ui.label(egui::RichText::new(tr("Needs Google Chrome or Chromium installed on this computer.")).color(Theme::TEXT_MUTED));
    section(ui, "", None, |ui| {
        ui.spacing_mut().item_spacing.y = Theme::CFG_INSET;
        ui.checkbox(&mut r.screenshots, tr("Enable Rendered Page Screenshots"));
        ui.checkbox(&mut r.console_log, tr("Enable JavaScript Error Reporting"));
        fixed(ui, false, "Flatten Shadow DOM");
        fixed(ui, false, "Flatten iframes");
        egui::Grid::new("cfg_render").num_columns(2).spacing([24.0, 8.0]).show(ui, |ui| {
            ui.label(tr("Archive Website"));
            ui.add_enabled_ui(false, |ui| egui::ComboBox::from_id_salt("cfg_archive").selected_text(tr("Do Not Archive")).show_ui(ui, |_| {}))
                .response
                .on_disabled_hover_text(tr("Not available in this version yet."));
            ui.end_row();
            ui.label(tr("Render Wait"));
            egui::ComboBox::from_id_salt("cfg_render_wait").selected_text(tr(r.wait.label())).show_ui(ui, |ui| {
                for w in RenderWait::ALL {
                    ui.selectable_value(&mut r.wait, w, tr(w.label()));
                }
            });
            ui.end_row();
            ui.label(tr("AJAX Timeout (secs)"));
            ui.add_enabled_ui(r.wait != RenderWait::PageLoad, |ui| spin(ui, &mut r.ajax_timeout_secs, 1.0..=300.0));
            ui.end_row();
        });
        section(ui, "Window Size", None, |ui| window_size(ui, r));
    });
}

fn window_size(ui: &mut Ui, r: &mut crawlcraft_core::RenderConfig) {
    let before = (r.width, r.height, r.scale, r.mobile, r.touch, r.resize_to_content);
    {
        egui::Grid::new("cfg_window").num_columns(2).spacing([24.0, 8.0]).show(ui, |ui| {
            ui.label(tr("Presets"));
            let name = |i: usize| WINDOW_PRESETS.get(i).map_or(String::new(), |p| format!("{} ({}×{})", tr(p.name), p.width, p.height));
            egui::ComboBox::from_id_salt("cfg_presets").selected_text(name(r.preset)).width(300.0).show_ui(ui, |ui| {
                for i in 0..WINDOW_PRESETS.len() {
                    if ui.selectable_label(r.preset == i, name(i)).clicked() {
                        r.apply_preset(i);
                    }
                }
            });
            ui.end_row();
            number(ui, "Width", &mut r.width, 1..=10_000);
            number(ui, "Height", &mut r.height, 1..=10_000);
            number(ui, "Scaling Factor", &mut r.scale, 0.1..=10.0);
            ui.checkbox(&mut r.touch, tr("Touch Enabled"));
            ui.end_row();
            ui.checkbox(&mut r.mobile, tr("Mobile"));
            ui.end_row();
            ui.checkbox(&mut r.resize_to_content, tr("Resize to Content"));
            ui.end_row();
            ui.label(tr("Window Resize Time (secs)"));
            ui.add_enabled_ui(r.resize_to_content, |ui| spin(ui, &mut r.resize_secs, 1..=300));
            ui.end_row();
            ui.checkbox(&mut r.rotate, tr("Rotate"));
            ui.end_row();
        });
        ui.add_space(Theme::CFG_INSET);
        sample(ui, r.window());
    }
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
        ui.label(tr("Sample"));
        let (rect, _) = ui.allocate_exact_size(egui::vec2(Theme::CFG_SAMPLE, Theme::CFG_SAMPLE), egui::Sense::hover());
        let p = ui.painter();
        p.rect_filled(rect, 0.0, Theme::INNER_ALT);
        p.rect_stroke(rect, 0.0, egui::Stroke::new(1.0, Theme::BORDER), egui::StrokeKind::Inside);
        let k = (Theme::CFG_SAMPLE - 20.0) / w.max(h).max(1) as f32;
        let shape = egui::Rect::from_center_size(rect.center(), egui::vec2(w as f32 * k, h as f32 * k));
        p.rect_filled(shape, 2.0, Theme::WHITE);
        p.rect_stroke(shape, 2.0, egui::Stroke::new(1.5, Theme::MID_GREY), egui::StrokeKind::Inside);
        ui.label(format!("({w}×{h})"));
    });
}

fn advanced(ui: &mut Ui, c: &mut CrawlConfig) {
    egui::Grid::new("cfg_advanced").num_columns(2).spacing([24.0, 8.0]).show(ui, |ui| {
        ui.label(tr("Cookie Storage"));
        ui.add_enabled_ui(false, |ui| egui::ComboBox::from_id_salt("cfg_cookies").selected_text(tr("Do Not Store")).show_ui(ui, |_| {}))
            .response
            .on_disabled_hover_text(tr("Not available in this version yet."));
        ui.end_row();
        let row = |ui: &mut Ui, f: &dyn Fn(&mut Ui)| {
            f(ui);
            ui.end_row();
        };
        row(ui, &|ui| fixed(ui, false, "Ignore Non-Indexable URLs for Issues"));
        row(ui, &|ui| fixed(ui, false, "Ignore Paginated URLs for Duplicate Filters"));
        ui.checkbox(&mut c.always_follow_redirects, tr("Always Follow Redirects"));
        ui.end_row();
        ui.checkbox(&mut c.always_follow_canonicals, tr("Always Follow Canonicals"));
        ui.end_row();
        for label in [
            "Respect noindex",
            "Respect Canonicals",
            "Respect Next/Prev",
            "Respect HSTS Policy",
            "Respect Self Referencing Meta Refresh",
            "Extract Images from srcset Attribute",
            "Crawl Fragment Identifiers",
        ] {
            row(ui, &|ui| fixed(ui, false, label));
        }
        row(ui, &|ui| fixed(ui, true, "Perform HTML Validation"));
        row(ui, &|ui| fixed(ui, false, "Green Hosting Carbon Calculation"));
        row(ui, &|ui| fixed(ui, false, "Assume Pages are HTML"));
        number(ui, "Response Timeout (secs)", &mut c.response_timeout_secs, 1..=u64::from(u32::MAX));
        number(ui, "5xx Response Retries", &mut c.retries_5xx, 0..=u32::MAX);
        number(ui, "Connection Failure Retries", &mut c.connection_retries, 0..=20);
    });
}

/// One Min/Max row of a width section.
fn min_max<T: egui::emath::Numeric>(ui: &mut Ui, unit: &str, min: &mut T, max: &mut T) {
    spin(ui, min, T::from_f64(0.0)..=T::from_f64(10_000.0));
    spin(ui, max, T::from_f64(0.0)..=T::from_f64(10_000.0));
    ui.label(tr(unit));
    ui.end_row();
}

fn preferences(ui: &mut Ui, c: &mut CrawlConfig) {
    let CrawlConfig { thresholds: t, soft_404_phrases: phrases, .. } = c;
    flow(ui, "preferences", 4, |ui, i| match i {
        0 | 1 => {
            let (title, id) = if i == 0 { ("Page Title Width", 0) } else { ("Meta Description Width", 1) };
            section(ui, title, None, |ui| {
                egui::Grid::new(("cfg_width", id)).num_columns(3).spacing([16.0, 8.0]).show(ui, |ui| {
                    ui.label(egui::RichText::new(tr("Min")).strong());
                    ui.label(egui::RichText::new(tr("Max")).strong());
                    ui.end_row();
                    if id == 0 {
                        min_max(ui, "Pixels", &mut t.title_below_px, &mut t.title_over_px);
                        min_max(ui, "Characters", &mut t.title_below_chars, &mut t.title_over_chars);
                    } else {
                        min_max(ui, "Pixels", &mut t.meta_below_px, &mut t.meta_over_px);
                        min_max(ui, "Characters", &mut t.meta_below_chars, &mut t.meta_over_chars);
                    }
                });
            });
        }
        2 => section(ui, "Links", None, |ui| {
            egui::Grid::new("cfg_links").num_columns(2).spacing([24.0, 8.0]).show(ui, |ui| {
                number(ui, "High External Outlinks", &mut t.high_external_outlinks, 0..=10_000);
                number(ui, "High Internal Outlinks", &mut t.high_internal_outlinks, 0..=100_000);
                number(ui, "High Crawl Depth", &mut t.high_crawl_depth, 1..=100_000);
            });
            ui.label(tr("Non-Descriptive Anchor Text:"));
            let mut words = crawlcraft_core::crosspage::NON_DESCRIPTIVE_ANCHORS.join("\n");
            ui.add_enabled(false, egui::TextEdit::multiline(&mut words).desired_rows(8).desired_width(150.0))
                .on_disabled_hover_text(tr("This list can't be changed in this version yet."));
        }),
        _ => section(ui, "Other", None, |ui| {
            egui::Grid::new("cfg_other").num_columns(2).spacing([24.0, 8.0]).show(ui, |ui| {
                number(ui, "Max URL Length Chars", &mut t.url_over_chars, 0..=10_000);
                number(ui, "Max H1 Length Chars", &mut t.h1_over_chars, 0..=10_000);
                number(ui, "Max H2 Length Chars", &mut t.h2_over_chars, 0..=10_000);
                number(ui, "Max Image Alt Text Chars", &mut t.alt_over_chars, 0..=10_000);
                number(ui, "Max Image Size Kilobytes", &mut t.image_over_kb, 0..=10_000);
                number(ui, "Low Content Word Count", &mut t.low_content_words, 0..=10_000);
                for label in ["Max Valid Document Size (MB)", "Max Valid Resource Size (MB)"] {
                    ui.label(tr(label));
                    let mut two = 2u32;
                    ui.add_enabled(false, egui::DragValue::new(&mut two)).on_disabled_hover_text(tr("Not available in this version yet."));
                    ui.end_row();
                }
            });
            ui.label(tr("Soft 404 Phrases:"));
            lines(ui, phrases, 8, 150.0, "One phrase a line");
        }),
    });
}
