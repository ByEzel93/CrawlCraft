//! The lower window: details of the selected URL, with its tabs along the bottom edge.

use egui::{Align2, Rect, Sense, Stroke, Ui, pos2, vec2};

use crate::i18n::tr;
use crate::theme::Theme;
use crate::widgets::{DataTable, Glyph, TabSpec, TableState, light_button, overflow_button, placeholder, search_field, tab_strip};
use crate::{DetailTab, Shell};
use crawlcraft_core::{LinkKind, PageRecord, TabId, Thresholds, pixels};

pub fn show(shell: &mut Shell, ui: &mut Ui) {
    ui.painter().rect_filled(ui.max_rect(), 0.0, Theme::BACKGROUND);
    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
    let full = ui.available_rect_before_wrap();
    let strip_h = Theme::TAB_HEIGHT + 4.0;
    let bar_h = 42.0;
    let status_h = Theme::TABLE_STATUS_HEIGHT;
    let bar = Rect::from_min_size(full.min, vec2(full.width(), bar_h));
    let content = Rect::from_min_max(pos2(full.min.x, bar.bottom()), pos2(full.max.x, full.max.y - strip_h - status_h));
    let status = Rect::from_min_max(pos2(full.min.x, content.bottom()), pos2(full.max.x, content.bottom() + status_h));
    let strip = Rect::from_min_max(pos2(full.min.x, status.bottom()), full.max);
    {
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(bar.shrink2(vec2(8.5, 10.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
        toolbar(shell, &mut child);
    }
    ui.painter().line_segment([pos2(content.left(), content.top() - 0.5), pos2(content.right(), content.top() - 0.5)], Stroke::new(1.0, Theme::BORDER));
    let shown = {
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(content));
        body(shell, &mut child)
    };
    ui.painter().rect_filled(status, 0.0, Theme::WHITE);
    ui.painter().line_segment([pos2(status.left(), status.top() + 0.5), pos2(status.right(), status.top() + 0.5)], Stroke::new(1.0, Theme::BORDER));
    ui.painter().text(
        pos2(status.right() - 8.0, status.center().y),
        Align2::RIGHT_CENTER,
        format!("{} 0  {} {shown}", tr("Selected Cells:"), tr("Total:")),
        Theme::font(Theme::FONT),
        Theme::TEXT,
    );
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(strip));
    let titles: Vec<String> = DetailTab::ALL.iter().map(|t| tr(t.title())).collect();
    let specs: Vec<TabSpec<'_>> = DetailTab::ALL.iter().zip(&titles).map(|(t, l)| TabSpec { label: l, selected: *t == shell.detail_tab }).collect();
    let (clicked, rest) = tab_strip(&mut child, "detail_tabs", &specs, false, 28.0);
    if let Some(i) = clicked {
        shell.detail_tab = DetailTab::ALL[i];
    }
    let more = overflow_button(&mut child, rest, false, "more_detail_tabs");
    egui::Popup::menu(&more).show(|ui| {
        for t in DetailTab::ALL {
            if ui.selectable_label(t == shell.detail_tab, tr(t.title())).clicked() {
                shell.detail_tab = t;
            }
        }
    });
    ui.allocate_rect(full, Sense::hover());
}

/// Export on the left and the search field over the right half, as above the main table.
fn toolbar(shell: &mut Shell, ui: &mut Ui) {
    let has_url = shell.selected_url.is_some();
    // Export of the lower table isn't available yet: the button stays disabled.
    light_button(ui, &tr("Export"), 94.5, Glyph::Upload, false).on_hover_text(if has_url {
        tr("Exporting this table isn't available in this version yet.")
    } else {
        tr("No URL selected")
    });
    let half = ui.max_rect().width() / 2.0 - 8.0;
    ui.add_space((ui.available_width() - half).max(0.0));
    search_field(ui, &mut shell.detail_search, half, "detail_search", &tr("Search..."), true, true);
}

/// Draws the lower table for the selected URL; returns how many rows it shows.
fn body(shell: &mut Shell, ui: &mut Ui) -> usize {
    let selected = shell.selected_url.clone();
    let record = selected.as_ref().and_then(|u| shell.session.with_data(|d| d.get(u).cloned()));
    let a = shell.analysis();
    let rows: Vec<Vec<String>> = match (shell.detail_tab, &record) {
        (DetailTab::SerpSnippet, Some(r)) => {
            serp(ui, r, &shell.session.config().thresholds);
            return 0;
        }
        (DetailTab::RenderedPage, Some(r)) => {
            rendered_page(shell, ui, r);
            return 0;
        }
        (DetailTab::RenderedPage, None) => {
            placeholder(ui, &tr("No URL selected"));
            return 0;
        }
        (DetailTab::ChromeConsoleLog, Some(r)) => match r.js.as_deref() {
            Some(j) => j.console.iter().map(|c| vec![tr(&level_name(&c.level)), c.text.clone()]).collect(),
            None => {
                placeholder(ui, &tr("Only available when JavaScript Rendering is enabled"));
                return 0;
            }
        },
        (DetailTab::Cookies, Some(r)) => cookies(r),
        (DetailTab::DuplicateDetails, Some(r)) => duplicates(shell, r),
        (DetailTab::StructuredDataDetails, Some(r)) => structured(r),
        (DetailTab::AccessibilityDetails, Some(r)) => r
            .audit
            .a11y
            .iter()
            .filter_map(|(i, n)| crawlcraft_core::a11y::RULES.get(usize::from(*i)).map(|rule| (rule, n)))
            .map(|(rule, n)| vec![tr(rule.label), tr(rule.level.label()), n.to_string()])
            .collect(),
        (DetailTab::ViewSource, Some(r)) => {
            source(ui, r);
            return 0;
        }
        (DetailTab::UrlDetails, Some(r)) => TabId::Internal.columns().iter().map(|c| vec![tr(c.header()), crate::i18n::cell(*c, c.value(r, &a))]).collect(),
        (DetailTab::HttpHeaders, Some(r)) => r.headers.iter().map(|(k, v)| vec![k.clone(), v.clone()]).collect(),
        (DetailTab::Inlinks, Some(r)) => links(shell, |l| l.to == r.address, &[]),
        (DetailTab::Outlinks, Some(r)) => {
            links(shell, |l| l.from == r.address, &[LinkKind::Hyperlink, LinkKind::Canonical, LinkKind::Redirect, LinkKind::Pagination, LinkKind::Hreflang])
        }
        (DetailTab::ImageDetails, Some(r)) => links(shell, |l| l.from == r.address, &[LinkKind::Image]),
        (DetailTab::Resources, Some(r)) => links(shell, |l| l.from == r.address, &[LinkKind::Css, LinkKind::JavaScript]),
        _ => Vec::new(),
    };
    let names: &[&str] = match shell.detail_tab {
        DetailTab::UrlDetails | DetailTab::HttpHeaders | DetailTab::SerpSnippet | DetailTab::ViewSource | DetailTab::RenderedPage => &["Name", "Value"],
        DetailTab::ChromeConsoleLog => &["Type", "Message"],
        DetailTab::Cookies => &["Cookie Name", "Cookie Value", "Domain", "Path", "Expiry", "Secure", "HttpOnly", "SameSite"],
        DetailTab::DuplicateDetails => &["Address", "Similarity", "Type"],
        DetailTab::StructuredDataDetails => &["Format", "Type"],
        DetailTab::AccessibilityDetails => &["Rule", "Level", "Elements"],
        _ => &["Type", "From", "To", "Anchor Text", "Alt Text", "Follow", "Status Code"],
    };
    let headers: Vec<String> = names.iter().map(|h| tr(h)).collect();
    let widths: Vec<f32> = match names.len() {
        2 => vec![260.0, 900.0],
        3 => vec![500.0, 160.0, 120.0],
        8 => vec![160.0, 260.0, 160.0, 80.0, 200.0, 70.0, 80.0, 80.0],
        _ => vec![90.0, 300.0, 300.0, 180.0, 140.0, 60.0, 90.0],
    };
    let numeric: Vec<bool> = names.iter().map(|h| matches!(*h, "Status Code" | "Elements")).collect();
    let mut state: TableState = std::mem::take(&mut shell.detail_table);
    state.ensure(&widths);
    let id = format!("detail_{:?}", shell.detail_tab);
    let empty = if record.is_some() { tr("No data") } else { tr("No URL selected") };
    DataTable { id: &id, headers: &headers, numeric: &numeric, rows: rows.len(), selected: None, row_numbers: false, chooser: false, empty: Some(&empty) }
        .show(ui, &mut state, |r, c| rows.get(r).and_then(|row| row.get(c)).cloned().unwrap_or_default());
    shell.detail_table = state;
    rows.len()
}

fn links(shell: &Shell, pick: impl Fn(&crawlcraft_core::LinkRecord) -> bool, kinds: &[LinkKind]) -> Vec<Vec<String>> {
    shell.session.with_data(|d| {
        d.links
            .iter()
            .filter(|l| pick(l) && (kinds.is_empty() || kinds.contains(&l.kind)))
            .take(5000)
            .map(|l| {
                let status = d.get(&l.to).map(|t| t.status_code.to_string()).unwrap_or_default();
                vec![
                    tr(l.kind.label()),
                    l.from.clone(),
                    l.to.clone(),
                    l.anchor.clone(),
                    l.alt.clone().unwrap_or_default(),
                    if l.follow { tr("True") } else { tr("False") },
                    status,
                ]
            })
            .collect()
    })
}

/// A preview of how the page could show in search results, cut at the pixel limits.
fn serp(ui: &mut Ui, r: &PageRecord, t: &Thresholds) {
    let rect = ui.available_rect_before_wrap();
    ui.painter().rect_filled(rect, 0.0, Theme::WHITE);
    let title = r.titles.first().cloned().unwrap_or_default();
    let desc = r.meta_descriptions.first().cloned().unwrap_or_default();
    // Cut at the pixel limits, back to a word boundary; " ..." marks a cut.
    let cut = |s: &str, max_px: u32, font_px: f32| -> String {
        let kept = pixels::cut(s, max_px, font_px, true);
        if kept.len() == s.len() { s.to_string() } else { format!("{} ...", kept.trim_end()) }
    };
    let x = rect.left() + 24.0;
    let mut y = rect.top() + 20.0;
    let p = ui.painter();
    p.text(pos2(x, y), Align2::LEFT_TOP, &r.address, Theme::font(12.5), Theme::SERP_GREEN);
    y += 20.0;
    p.text(pos2(x, y), Align2::LEFT_TOP, cut(&title, t.title_over_px, pixels::TITLE_PX), Theme::font(18.0), Theme::LINK_BLUE);
    y += 28.0;
    let d = cut(&desc, t.meta_over_px, pixels::DESCRIPTION_PX);
    let galley = p.layout(d, Theme::font(13.0), Theme::TEXT_MUTED, 600.0);
    p.galley(pos2(x, y), galley, Theme::TEXT_MUTED);
    let info = format!(
        "{}: {} {} ({} px)    {}: {} {} ({} px)",
        tr("Title"),
        title.chars().count(),
        tr("characters"),
        pixels::title_width(&title),
        tr("Description"),
        desc.chars().count(),
        tr("characters"),
        pixels::description_width(&desc)
    );
    p.text(pos2(x, rect.bottom() - 14.0), Align2::LEFT_BOTTOM, info, Theme::font(11.5), Theme::TEXT);
    ui.allocate_rect(rect, Sense::hover());
}

/// The original HTML; with JavaScript rendering, the original and rendered HTML side by side.
fn source(ui: &mut Ui, r: &PageRecord) {
    let rect = ui.available_rect_before_wrap();
    ui.painter().rect_filled(rect, 0.0, Theme::WHITE);
    let panes: Vec<(String, &str)> = match &r.rendered_source {
        Some(rendered) => vec![(tr("Original HTML"), r.source.as_deref().unwrap_or("")), (tr("Rendered HTML"), rendered.as_str())],
        None => vec![(String::new(), r.source.as_deref().unwrap_or(""))],
    };
    let w = rect.width() / panes.len() as f32;
    for (i, (title, text)) in panes.into_iter().enumerate() {
        let pane = Rect::from_min_size(pos2(rect.left() + w * i as f32, rect.top()), vec2(w, rect.height()));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(pane.shrink2(vec2(4.0, 0.0))));
        if !title.is_empty() {
            child.label(egui::RichText::new(title).strong());
        }
        if i > 0 {
            ui.painter().line_segment([pos2(pane.left(), pane.top()), pos2(pane.left(), pane.bottom())], Stroke::new(1.0, Theme::BORDER));
        }
        let shown: String = text.chars().take(200_000).collect();
        egui::ScrollArea::both().id_salt(("view_source", i)).auto_shrink([false, false]).show(&mut child, |ui| {
            ui.add_space(4.0);
            ui.label(egui::RichText::new(if shown.is_empty() { tr("No HTML was kept for this URL.") } else { shown }).font(Theme::mono(11.5)));
            ui.allocate_space(vec2(ui.available_width(), 0.0));
        });
    }
    ui.allocate_rect(rect, Sense::hover());
}

/// The screenshot taken after rendering, scaled to fit.
fn rendered_page(shell: &mut Shell, ui: &mut Ui, r: &PageRecord) {
    let Some(png) = r.js.as_ref().and_then(|j| j.screenshot.clone()) else {
        placeholder(ui, &tr("Only available when JavaScript Rendering is enabled and configured to take screenshots"));
        return;
    };
    if shell.screenshot.as_ref().is_none_or(|(a, _)| *a != r.address) {
        shell.screenshot = image::load_from_memory(&png).ok().map(|img| {
            let rgba = img.to_rgba8();
            let size = [rgba.width() as usize, rgba.height() as usize];
            let tex = ui.ctx().load_texture("rendered_page", egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()), egui::TextureOptions::LINEAR);
            (r.address.clone(), tex)
        });
    }
    let rect = ui.available_rect_before_wrap();
    ui.painter().rect_filled(rect, 0.0, Theme::WHITE);
    if let Some((_, tex)) = &shell.screenshot {
        let s = tex.resolution_vec2();
        let scale = ((rect.height() - 16.0) / s.y).min((rect.width() - 16.0) / s.x).min(1.0);
        let img = Rect::from_center_size(rect.center(), s * scale);
        ui.painter().image(tex.id(), img, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), egui::Color32::WHITE);
        ui.painter().rect_stroke(img, 0.0, Stroke::new(1.0, Theme::BORDER), egui::StrokeKind::Outside);
    }
    ui.allocate_rect(rect, Sense::hover());
}

fn level_name(level: &str) -> String {
    match level {
        "error" => "Error",
        "warning" => "Warning",
        "issue" => "Issue",
        "debug" => "Debug",
        _ => "Info",
    }
    .to_string()
}

/// The cookies the page's response set.
fn cookies(r: &PageRecord) -> Vec<Vec<String>> {
    r.headers
        .iter()
        .filter(|(k, _)| k.eq_ignore_ascii_case("set-cookie"))
        .map(|(_, v)| {
            let mut parts = v.split(';').map(str::trim);
            let (name, value) = parts.next().and_then(|p| p.split_once('=')).unwrap_or(("", ""));
            let mut row = vec![name.to_string(), value.to_string(), String::new(), String::new(), String::new(), tr("False"), tr("False"), String::new()];
            for p in parts {
                let (k, val) = p.split_once('=').unwrap_or((p, ""));
                match k.to_ascii_lowercase().as_str() {
                    "domain" => row[2] = val.to_string(),
                    "path" => row[3] = val.to_string(),
                    "expires" => row[4] = val.to_string(),
                    "max-age" if row[4].is_empty() => row[4] = format!("{val} s"),
                    "secure" => row[5] = tr("True"),
                    "httponly" => row[6] = tr("True"),
                    "samesite" => row[7] = val.to_string(),
                    _ => {}
                }
            }
            row
        })
        .collect()
}

/// Pages with the same content (exact) or nearly the same (90% of the MinHash agrees).
fn duplicates(shell: &Shell, r: &PageRecord) -> Vec<Vec<String>> {
    let mine = &r.audit.minhash;
    shell.session.with_data(|d| {
        let mut out: Vec<(f32, Vec<String>)> = Vec::new();
        for o in d.records.iter().filter(|o| o.address != r.address && o.internal && o.is_html()) {
            if r.hash != 0 && o.hash == r.hash {
                out.push((1.1, vec![o.address.clone(), "100%".into(), tr("Exact Duplicates")]));
            } else if !mine.is_empty() && o.audit.minhash.len() == mine.len() {
                let same = mine.iter().zip(&o.audit.minhash).filter(|(a, b)| a == b).count() as f32 / mine.len() as f32;
                if same >= crawlcraft_core::tabs::NEAR_DUPLICATE_THRESHOLD {
                    out.push((same, vec![o.address.clone(), format!("{:.0}%", same * 100.0), tr("Near Duplicates")]));
                }
            }
        }
        out.sort_by(|a, b| b.0.total_cmp(&a.0));
        out.into_iter().map(|(_, row)| row).collect()
    })
}

fn structured(r: &PageRecord) -> Vec<Vec<String>> {
    let s = &r.structured;
    let mut rows: Vec<Vec<String>> = Vec::new();
    for (format, n) in [("JSON-LD", s.jsonld), ("Microdata", s.microdata), ("RDFa", s.rdfa)] {
        if n > 0 {
            rows.push(vec![format.into(), format!("{n} {}", tr("items"))]);
        }
    }
    rows.extend(s.types.iter().map(|t| vec![tr("Type"), t.clone()]));
    if s.parse_errors > 0 {
        rows.push(vec![tr("Parse Errors"), s.parse_errors.to_string()]);
    }
    rows
}
