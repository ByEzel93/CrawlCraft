//! The configuration pages outside Spider: robots.txt, URL Rewriting, CDNs, Include, Exclude,
//! Speed, User-Agent, HTTP Header, Custom Search and Extraction, Authentication and Profiles.

use crate::Shell;
use crate::config_pages::{lines, section};
use crate::config_window::Page;
use crate::i18n::{settings_file, tr};
use crate::pages_dialog::{field, number, spin, switch};
use crate::theme::Theme;
use crawlcraft_core::CrawlConfig;
use crawlcraft_core::config::{AGENT_PRESETS, Credential, Normalise, default_agent};
use crawlcraft_core::rules::UrlRules;
use egui::Ui;

pub fn content(shell: &mut Shell, ui: &mut Ui, page: Page) {
    if page == Page::Segments {
        return crate::segments_window::page(shell, ui);
    }
    if page == Page::CustomJavaScript {
        return crate::snippets_window::page(shell, ui);
    }
    if page == Page::Spelling {
        return crate::spelling_window::page(shell, ui);
    }
    let c = &mut shell.config_draft;
    let st = &mut shell.config_ui;
    match page {
        Page::Robots => robots(ui, c),
        Page::UrlRewriting => rewriting(ui, c, &mut st.test_rewrite, &mut st.row),
        Page::Cdns => {
            section(ui, "Hosts", None, |ui| {
                ui.label(egui::RichText::new(tr("One host or URL prefix a line; links to them count as internal.")).color(Theme::c().text_muted));
                ui.add_space(6.0);
                lines(ui, &mut c.cdns, 10, f32::INFINITY, "cdn.example.com");
            });
        }
        Page::Include => matcher(ui, c, &mut st.test_include, true),
        Page::ExcludeUrls => matcher(ui, c, &mut st.test_exclude, false),
        Page::ContentArea => content_area(ui, c),
        Page::Duplicates => duplicates(ui, &mut c.duplicates),
        Page::CrawlAnalysis => crawl_analysis(ui, &mut c.crawl_analysis),
        Page::Markdown => markdown(ui, &mut c.markdown),
        Page::LinkPositions => link_positions(ui, c, &mut st.test_link_path),
        Page::ExcludeLinkPaths => link_paths(ui, c, &mut st.test_link_path),
        Page::Speed => speed(ui, c),
        Page::UserAgent => user_agent(ui, c),
        Page::HttpHeader => headers(ui, c, &mut st.row),
        Page::CustomSearch => crate::custom_window::searches(ui, &mut c.custom_searches),
        Page::CustomExtraction => crate::custom_window::extractors(ui, &mut c.extractors),
        Page::PageSpeedApi => crate::pagespeed::page(ui, c),
        Page::StandardsAuth => standards_auth(shell, ui),
        Page::Profiles => profiles(shell, ui),
        _ => {}
    }
}

/// robots.txt (layout estimated): obey it or not.
fn robots(ui: &mut Ui, c: &mut CrawlConfig) {
    section(ui, "", None, |ui| robots_choice(ui, c));
}

fn robots_choice(ui: &mut Ui, c: &mut CrawlConfig) {
    field(ui, &tr("robots.txt Settings"), &tr("Whether the crawl keeps out of what a site's robots.txt disallows."), |ui| {
        // (respect, report) for each choice; reporting only matters while robots.txt is ignored.
        let choices = [("Respect robots.txt", true, false), ("Ignore robots.txt", false, false), ("Ignore robots.txt but report status", false, true)];
        let label = choices[if c.respect_robots {
            0
        } else if c.report_robots {
            2
        } else {
            1
        }]
        .0;
        egui::ComboBox::from_id_salt("cfg_robots").selected_text(tr(label)).width(260.0).show_ui(ui, |ui| {
            for (l, respect, report) in choices {
                if crate::widgets::dropdown_item(ui, l == label, &tr(l), None).clicked() {
                    c.respect_robots = respect;
                    c.report_robots = report;
                }
            }
        });
    });
}

fn normalise(ui: &mut Ui, id: &str, label: &str, v: &mut Normalise) {
    field(ui, &tr(label), "", |ui| {
        egui::ComboBox::from_id_salt(id).selected_text(tr(v.label())).width(180.0).show_ui(ui, |ui| {
            for n in Normalise::ALL {
                if crate::widgets::dropdown_item(ui, *v == n, &tr(n.label()), None).clicked() {
                    *v = n;
                }
            }
        });
    });
}

fn rewriting(ui: &mut Ui, c: &mut CrawlConfig, test: &mut String, selected: &mut Option<usize>) {
    let r = &mut c.rewrite;
    section(ui, "Normalisation", None, |ui| {
        normalise(ui, "cfg_www", "www.", &mut r.www);
        normalise(ui, "cfg_slash", "Trailing Slash", &mut r.trailing_slash);
        field(
            ui,
            &tr("Percent Encoding Mode"),
            &tr("Write %-escapes one way (%2F or %2f) and decode needless ones (%41 to A), so one URL isn't crawled twice."),
            |ui| {
                use crawlcraft_core::config::PercentEncoding;
                let shown = egui::ComboBox::from_id_salt("cfg_pct").selected_text(tr(r.percent_encoding.label())).width(180.0).show_ui(ui, |ui| {
                    for p in PercentEncoding::ALL {
                        if crate::widgets::dropdown_item(ui, r.percent_encoding == p, &tr(p.label()), None).clicked() {
                            r.percent_encoding = p;
                        }
                    }
                });
                let name = format!("{}: {}", tr("Percent Encoding Mode"), tr(r.percent_encoding.label()));
                shown.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, &name));
            },
        );
        switch(ui, &mut r.https, &tr("Convert HTTP to HTTPS"), "");
        switch(ui, &mut r.lowercase, &tr("Lowercase discovered URLs"), "");
    });
    section(ui, "Remove Parameters", None, |ui| {
        lines(ui, &mut r.remove_params, 5, f32::INFINITY, "One parameter name a line");
        ui.add_space(6.0);
        if ui.button(tr("Remove all")).clicked() {
            r.remove_params.clear();
        }
    });
    section(ui, "Regex Replace", None, |ui| {
        ui.label(egui::RichText::new(tr("Each discovered URL is rewritten with these rules, top to bottom.")).color(Theme::c().text_muted));
        ui.add_space(6.0);
        pairs(
            ui,
            "cfg_replace",
            &mut r.replace,
            selected,
            ("Regex", "Replace"),
            ("Enter Regular Expression", "Enter Replacement Text"),
            "No rewrite rules configured",
        );
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.button(tr("Add")).clicked() {
                r.replace.push(Default::default());
                *selected = Some(r.replace.len() - 1);
            }
            if ui.button(tr("Delete All")).clicked() {
                r.replace.clear();
                *selected = None;
            }
            move_buttons(ui, &mut r.replace, selected);
        });
    });
    section(ui, "Options", None, |ui| {
        switch(ui, &mut r.case_insensitive, &tr("Case Insensitive"), "");
    });
    section(ui, "Test", None, |ui| rewrite_test(ui, c, test));
}

fn move_buttons<T>(ui: &mut Ui, list: &mut [T], selected: &mut Option<usize>) {
    let sel = selected.filter(|i| *i < list.len());
    if ui.add_enabled(sel.is_some_and(|i| i > 0), egui::Button::new(tr("Move Up"))).clicked()
        && let Some(i) = sel
    {
        list.swap(i, i - 1);
        *selected = Some(i - 1);
    }
    if ui.add_enabled(sel.is_some_and(|i| i + 1 < list.len()), egui::Button::new(tr("Move Down"))).clicked()
        && let Some(i) = sel
    {
        list.swap(i, i + 1);
        *selected = Some(i + 1);
    }
}

/// A two-column table of editable text pairs; clicking a row's number selects it.
fn pairs(ui: &mut Ui, id: &str, list: &mut [(String, String)], selected: &mut Option<usize>, heads: (&str, &str), hints: (&str, &str), empty: &str) {
    if list.is_empty() {
        ui.label(egui::RichText::new(tr(empty)).color(Theme::c().text_muted));
        return;
    }
    egui::Grid::new(id).num_columns(3).striped(true).spacing([8.0, 4.0]).show(ui, |ui| {
        ui.label("");
        ui.label(egui::RichText::new(tr(heads.0)).strong());
        ui.label(egui::RichText::new(tr(heads.1)).strong());
        ui.end_row();
        for (i, (a, b)) in list.iter_mut().enumerate() {
            if ui.selectable_label(*selected == Some(i), format!("{}", i + 1)).clicked() {
                *selected = Some(i);
            }
            let w = ((ui.available_width() - 16.0) / 2.0).clamp(160.0, 300.0);
            ui.add(egui::TextEdit::singleline(a).hint_text(tr(hints.0)).desired_width(w));
            ui.add(egui::TextEdit::singleline(b).hint_text(tr(hints.1)).desired_width(w));
            ui.end_row();
        }
    });
}

fn rewrite_test(ui: &mut Ui, c: &CrawlConfig, test: &mut String) {
    field(ui, &tr("URL before rewriting"), "", |ui| {
        ui.add(egui::TextEdit::singleline(test).hint_text("https://www.example.com").desired_width(Theme::URL_FIELD));
    });
    {
        let after = match (url::Url::parse(test.trim()), UrlRules::compile(&CrawlConfig { rewrite: c.rewrite.clone(), ..CrawlConfig::default() })) {
            _ if test.trim().is_empty() => String::new(),
            (Err(_), _) => tr("Input URL invalid"),
            (Ok(_), Err(e)) => e,
            (Ok(u), Ok(rules)) => rules.rewrite(&u).to_string(),
        };
        let mut shown = after;
        field(ui, &tr("URL after rewriting"), "", |ui| {
            ui.add(egui::TextEdit::singleline(&mut shown).interactive(false).desired_width(Theme::URL_FIELD));
        });
    }
}

/// Include or Exclude: the pattern box and a tester.
fn matcher(ui: &mut Ui, c: &mut CrawlConfig, test: &mut String, include: bool) {
    let list = if include { &mut c.include } else { &mut c.exclude };
    section(ui, "Patterns", None, |ui| {
        ui.label(egui::RichText::new(tr("One regular expression a line; it must match the whole URL.")).color(Theme::c().text_muted));
        ui.add_space(6.0);
        lines(ui, list, 10, f32::INFINITY, if include { "https://www.example.com/blog/.*" } else { ".*\\?price.*" });
    });
    let list = if include { &c.include } else { &c.exclude };
    section(ui, "Test", None, |ui| matcher_test(ui, list, test, include));
}

/// Exclude › Link Paths: patterns for where a link sits in the page, and a box to try a path.
fn link_paths(ui: &mut Ui, c: &mut CrawlConfig, test: &mut String) {
    section(ui, "Patterns", None, |ui| {
        let help = tr(
            "One regular expression a line; it must match the whole path. A link's path lists the elements it sits in, each with its id and class, as in /html/body/footer[@class='site']/a.",
        );
        ui.label(egui::RichText::new(help).color(Theme::c().text_muted));
        ui.add_space(6.0);
        lines(ui, &mut c.exclude_link_paths, 10, f32::INFINITY, ".*/footer.*");
    });
    link_path_test(ui, test, |path| {
        let probe = CrawlConfig { exclude_link_paths: c.exclude_link_paths.clone(), ..CrawlConfig::default() };
        match UrlRules::compile(&probe) {
            Err(e) => e,
            Ok(r) if !r.has_link_path_excludes() => tr("No Excludes configured"),
            Ok(r) => match r.link_path_excluded(path) {
                Some(p) => tr("Excluded ({0})").replace("{0}", p),
                None => tr("Not Excluded"),
            },
        }
    });
}

/// A box to try a link path in, with what `status` says of it.
fn link_path_test(ui: &mut Ui, test: &mut String, status: impl Fn(&str) -> String) {
    section(ui, "Test", None, |ui| {
        field(ui, &tr("Test Link Path"), "", |ui| {
            let edit = ui.add(egui::TextEdit::singleline(test).hint_text("/html/body/footer/a").desired_width(Theme::URL_FIELD));
            named(&edit, &tr("Test Link Path"));
        });
        if !test.trim().is_empty() {
            ui.add_space(6.0);
            ui.label(egui::RichText::new(status(test.trim())).strong());
        }
    });
}

/// Gives a text field its name for assistive technology.
fn named(edit: &egui::Response, name: &str) {
    edit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, name));
}

/// Content › Content Area: the elements, classes and ids whose text is, or isn't, content.
fn content_area(ui: &mut Ui, c: &mut CrawlConfig) {
    use crawlcraft_core::config::{ContentArea, ElementList};
    let lists = |ui: &mut Ui, l: &mut ElementList, hints: [&str; 3]| {
        for (name, v, hint) in [("HTML Elements", &mut l.elements, hints[0]), ("Classes", &mut l.classes, hints[1]), ("IDs", &mut l.ids, hints[2])] {
            let label = ui.label(tr(name));
            lines(ui, v, 3, f32::INFINITY, hint).labelled_by(label.id);
            ui.add_space(6.0);
        }
    };
    let muted = |ui: &mut Ui, text: &str| {
        ui.label(egui::RichText::new(tr(text)).color(Theme::c().text_muted));
        ui.add_space(6.0);
    };
    let area = &mut c.content_area;
    section(ui, "Include", None, |ui| {
        muted(ui, "Only text inside these counts as content. With nothing here, the whole body does. One a line.");
        lists(ui, &mut area.include, ["main", "article-body", "content"]);
    });
    section(ui, "Exclude", None, |ui| {
        muted(ui, "Text inside these never counts as content, also within an included part. One a line.");
        lists(ui, &mut area.exclude, ["nav", "cookie-banner", "comments"]);
    });
    if ui.add_enabled(*area != ContentArea::default(), egui::Button::new(tr("Reset to Default"))).clicked() {
        *area = ContentArea::default();
    }
}

/// Content › Duplicates: which pages are checked, and how alike near duplicates are.
fn duplicates(ui: &mut Ui, d: &mut crawlcraft_core::config::DuplicateChecks) {
    use crate::pages_dialog::{number, switch};
    section(ui, "", None, |ui| {
        switch(
            ui,
            &mut d.indexable_only,
            &tr("Only Check Indexable Pages for Duplicates"),
            &tr("Non-indexable pages, such as noindex or canonicalised ones, don't count as duplicate content."),
        );
        switch(ui, &mut d.near, &tr("Enable Near Duplicates"), &tr("Also find pages whose content is nearly, but not exactly, the same."));
        ui.add_enabled_ui(d.near, |ui| number(ui, &tr("Near Duplicate Similarity Threshold (%)"), &mut d.near_threshold, 1..=100));
    });
}

/// Crawl Analysis: which steps run, and when.
fn crawl_analysis(ui: &mut Ui, c: &mut crawlcraft_core::crawl_analysis::CrawlAnalysis) {
    section(ui, "", None, |ui| {
        switch(ui, &mut c.auto, &tr("Analyse When a Crawl Ends"), &tr("Off, the filters these steps fill stay empty until you choose Crawl Analysis › Start."));
    });
    section(ui, "Steps", None, |ui| {
        for step in crawlcraft_core::crawl_analysis::Step::ALL {
            let mut on = !c.off.contains(&step);
            switch(ui, &mut on, &tr(step.title()), &tr(step.help()));
            if on {
                c.off.remove(&step);
            } else {
                c.off.insert(step);
            }
        }
    });
}

/// Content › Markdown: where pages are saved as Markdown, and what is kept.
fn markdown(ui: &mut Ui, m: &mut crawlcraft_core::config::MarkdownExport) {
    use crate::pages_dialog::{Note, note};
    section(ui, "", None, |ui| {
        switch(ui, &mut m.save, &tr("Save Pages as Markdown"), &tr("Each internal page with content becomes a file, laid out by site and path."));
        if m.save {
            crate::config_pages::folder(ui, "Markdown Folder", &mut m.folder);
            if m.folder.trim().is_empty() {
                note(ui, Note::Warning, &tr("Nothing is saved until a folder is chosen."), |_| {});
            }
        }
    });
    section(ui, "What to Keep", None, |ui| {
        switch(ui, &mut m.links, &tr("Links"), &tr("Without them, only their text stays."));
        switch(ui, &mut m.images, &tr("Images"), &tr("Their address and alt text; the image files aren't saved."));
        switch(ui, &mut m.tables, &tr("Tables"), &tr("Without them, their cells are written as plain text."));
    });
}

/// Custom › Link Positions: the page areas and the pattern for each, tried from the top.
fn link_positions(ui: &mut Ui, c: &mut CrawlConfig, test: &mut String) {
    section(ui, "Positions", None, |ui| {
        let help = tr(
            "The first pattern that matches a link's whole path names its position. A link's path lists the elements it sits in, each with its id and class, as in /html/body/footer[@class='site']/a.",
        );
        ui.label(egui::RichText::new(help).color(Theme::c().text_muted));
        ui.add_space(8.0);
        let list = &mut c.link_positions;
        let (mut up, mut gone) = (None, None);
        egui::Grid::new("cfg_link_positions").num_columns(4).spacing([8.0, 4.0]).show(ui, |ui| {
            ui.label(egui::RichText::new(tr("Name")).strong());
            ui.label(egui::RichText::new(tr("Regular Expression")).strong());
            ui.end_row();
            for (i, (name, pattern)) in list.iter_mut().enumerate() {
                named(&ui.add_sized([130.0, 22.0], egui::TextEdit::singleline(name).hint_text(tr("Enter name"))), &tr("Name"));
                named(&ui.add_sized([300.0, 22.0], egui::TextEdit::singleline(pattern).hint_text(".*/footer.*")), &tr("Regular Expression"));
                if ui.add_enabled(i > 0, egui::Button::new(tr("Move Up"))).clicked() {
                    up = Some(i);
                }
                if ui.button(tr("Remove")).clicked() {
                    gone = Some(i);
                }
                ui.end_row();
                if let Err(e) = Some(pattern.trim()).filter(|p| !p.is_empty()).map_or(Ok(()), crawlcraft_core::rules::check_pattern) {
                    ui.label("");
                    ui.label(egui::RichText::new(format!("{} {e}", tr("Not a valid regular expression:"))).color(Theme::c().danger));
                    ui.end_row();
                }
            }
        });
        if let Some(i) = up {
            list.swap(i - 1, i);
        }
        if let Some(i) = gone {
            list.remove(i);
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.button(tr("Add")).clicked() {
                // Above the last one, which by default takes whatever is left.
                list.insert(list.len().saturating_sub(1), (String::new(), String::new()));
            }
            if ui.button(tr("Reset to Default")).clicked() {
                *list = crawlcraft_core::config::default_link_positions();
            }
        });
    });
    link_path_test(ui, test, |path| {
        let probe = CrawlConfig { link_positions: c.link_positions.clone(), ..CrawlConfig::default() };
        match UrlRules::compile(&probe) {
            Err(e) => e,
            Ok(r) => Some(r.link_position(path).to_string()).filter(|p| !p.is_empty()).unwrap_or_else(|| tr("No position")),
        }
    });
}

fn matcher_test(ui: &mut Ui, list: &[String], test: &mut String, include: bool) {
    field(ui, &tr("Test URL"), "", |ui| {
        ui.add(egui::TextEdit::singleline(test).hint_text("https://www.example.com").desired_width(Theme::URL_FIELD));
    });
    let parsed = url::Url::parse(test.trim());
    let mut encoded = parsed.as_ref().map(|u| u.to_string()).unwrap_or_default();
    field(ui, &tr("Encoded URL"), "", |ui| {
        ui.add(egui::TextEdit::singleline(&mut encoded).interactive(false).desired_width(Theme::URL_FIELD));
    });
    let probe = if include {
        CrawlConfig { include: list.to_vec(), ..CrawlConfig::default() }
    } else {
        CrawlConfig { exclude: list.to_vec(), ..CrawlConfig::default() }
    };
    let status = match (url::Url::parse(test.trim()), UrlRules::compile(&probe)) {
        _ if test.trim().is_empty() => return,
        (_, Err(e)) => e,
        (Err(_), _) => tr("Input URL invalid"),
        (Ok(u), Ok(r)) => match_status(&r, u.as_str(), include),
    };
    ui.add_space(6.0);
    ui.label(egui::RichText::new(status).strong());
}

fn match_status(r: &UrlRules, url: &str, include: bool) -> String {
    if include {
        match r.included(url) {
            _ if !r.has_includes() => tr("No Includes configured"),
            Some(p) => tr("Included ({0})").replace("{0}", p),
            None => tr("Not Included"),
        }
    } else {
        match r.excluded(url) {
            _ if !r.has_excludes() => tr("No Excludes configured"),
            Some(p) => tr("Excluded ({0})").replace("{0}", p),
            None => tr("Not Excluded"),
        }
    }
}

fn speed(ui: &mut Ui, c: &mut CrawlConfig) {
    section(ui, "", None, |ui| {
        number(ui, &tr("Max Threads"), &mut c.max_threads, 1..=32);
        switch(ui, &mut c.limit_rate, &tr("Limit URL/s"), &tr("Keep the crawl from asking a site for too much at once."));
        field(ui, &tr("Max URL/s"), "", |ui| {
            ui.add_enabled_ui(c.limit_rate, |ui| spin(ui, &mut c.max_urls_per_sec, 0.1..=1000.0));
        });
    });
    section(ui, &tr("Auto Throttle"), None, |ui| {
        switch(
            ui,
            &mut c.auto_throttle,
            &tr("Auto Throttle"),
            &tr("Slows down for a host that answers 429 or 503 or drops connections, then speeds up again step by step. A slow answer alone changes nothing."),
        );
        ui.add_enabled_ui(c.auto_throttle, |ui| {
            number(ui, &tr("Rate Limited Retries"), &mut c.rate_limit_retries, 0..=20);
            switch(
                ui,
                &mut c.pause_on_unreachable,
                &tr("Pause crawl if a host stops responding"),
                &tr("When every request to a host has failed for 30 seconds. The crawl goes on with the other hosts and pauses once none is left."),
            );
            switch(
                ui,
                &mut c.stop_on_long_retry_after,
                &tr("Stop if a host asks for a wait over 2 minutes"),
                &tr("Off: it is asked again after 2 minutes, whatever its Retry-After says."),
            );
        });
    });
}

fn user_agent(ui: &mut Ui, c: &mut CrawlConfig) {
    section(ui, "", None, |ui| {
        field(ui, &tr("Preset User-Agents"), "", |ui| {
            let current = c.agent_preset().and_then(|i| AGENT_PRESETS.get(i)).map_or_else(|| tr("Custom"), |p| p.name.to_string());
            egui::ComboBox::from_id_salt("cfg_ua_presets").selected_text(current).width(Theme::URL_FIELD).height(400.0).show_ui(ui, |ui| {
                for p in &AGENT_PRESETS {
                    if crate::widgets::dropdown_item(ui, false, p.name, None).clicked() {
                        c.user_agent = if p.name == "CrawlCraft" { default_agent() } else { p.agent.to_string() };
                        c.robots_user_agent = if p.robots.is_empty() { "*".into() } else { p.robots.to_string() };
                    }
                }
            });
        });
        field(ui, &tr("HTTP Request User-Agent"), "", |ui| {
            ui.add(egui::TextEdit::singleline(&mut c.user_agent).desired_width(Theme::URL_FIELD));
        });
        field(ui, &tr("Robots User-Agent"), &tr("The name robots.txt rules are matched against."), |ui| {
            ui.add(egui::TextEdit::singleline(&mut c.robots_user_agent).desired_width(Theme::URL_FIELD));
        });
    });
}

fn headers(ui: &mut Ui, c: &mut CrawlConfig, selected: &mut Option<usize>) {
    section(ui, "", None, |ui| headers_card(ui, c, selected));
}

fn headers_card(ui: &mut Ui, c: &mut CrawlConfig, selected: &mut Option<usize>) {
    pairs(ui, "cfg_headers", &mut c.http_headers, selected, ("Header Name", "Header Value"), ("Header Name", "Header Value"), "No headers configured");
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if ui.button(tr("Add")).clicked() {
            c.http_headers.push(Default::default());
        }
        if ui.button(tr("Reset to Default")).clicked() {
            c.http_headers.clear();
            *selected = None;
        }
    });
    ui.add_space(6.0);
    ui.label(egui::RichText::new(tr("The user-agent is set on the User-Agent page.")).color(Theme::c().text_muted));
}

fn standards_auth(shell: &mut Shell, ui: &mut Ui) {
    let auth = &mut shell.config_draft.auth;
    section(ui, "", None, |ui| {
        switch(ui, &mut auth.allow, &tr("Allow standards based authentication"), &tr("Answer Basic and Digest login requests with the data below."));
    });
    section(ui, "Authentication Data", None, |ui| {
        if auth.credentials.is_empty() {
            ui.label(egui::RichText::new(tr("No authentication data")).color(Theme::c().text_muted));
        }
        egui::Grid::new("cfg_auth").num_columns(4).striped(true).spacing([16.0, 4.0]).show(ui, |ui| {
            let mut remove = None;
            for (i, cr) in auth.credentials.iter().enumerate() {
                ui.label(&cr.target);
                ui.label(&cr.username);
                ui.label("••••••");
                if ui.small_button(tr("Remove")).clicked() {
                    remove = Some(i);
                }
                ui.end_row();
            }
            if let Some(i) = remove {
                auth.credentials.remove(i);
            }
        });
        ui.horizontal(|ui| {
            if ui.button(tr("Add")).clicked() {
                shell.config_ui.credential = Some(Default::default());
            }
            if ui.button(tr("Delete All")).clicked() {
                auth.credentials.clear();
            }
        });
    });
    add_credential(shell, ui.ctx());
}

/// The Add Authentication form: URL or host, username, password.
fn add_credential(shell: &mut Shell, ctx: &egui::Context) {
    let Some((target, user, pass, error)) = shell.config_ui.credential.as_mut() else { return };
    let mut done = None;
    egui::Modal::new(egui::Id::unique("cfg_add_credential")).show(ctx, |ui| {
        ui.label(egui::RichText::new(tr("Add Authentication")).strong());
        egui::Grid::new("cfg_cred").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
            ui.label(tr("URL/Host:"));
            ui.add(egui::TextEdit::singleline(target).desired_width(280.0));
            ui.end_row();
            ui.label(tr("Username:"));
            ui.add(egui::TextEdit::singleline(user).desired_width(280.0));
            ui.end_row();
            ui.label(tr("Password:"));
            ui.add(egui::TextEdit::singleline(pass).password(true).desired_width(280.0));
            ui.end_row();
        });
        if !error.is_empty() {
            ui.colored_label(Theme::c().danger, error.as_str());
        }
        done = crate::widgets::ok_cancel(ui, true);
    });
    match done {
        Some(true) => {
            let t = target.trim().to_string();
            if t.is_empty() {
                *error = tr("Enter URL or host");
            } else if shell.config_draft.auth.credentials.iter().any(|c| c.target.eq_ignore_ascii_case(&t)) {
                *error = tr("Duplicate URL or host specified");
            } else {
                shell.config_draft.auth.credentials.push(Credential { target: t, username: user.clone(), password: pass.clone() });
                shell.config_ui.credential = None;
            }
        }
        Some(false) => shell.config_ui.credential = None,
        None => {}
    }
}

/// The default profile, loaded when the app starts.
pub fn default_profile_path() -> Option<std::path::PathBuf> {
    settings_file("default_config.json")
}

fn profiles(shell: &mut Shell, ui: &mut Ui) {
    section(ui, "Import/Export Configuration", None, |ui| {
        ui.horizontal(|ui| {
            if ui.button(tr("Import...")).on_hover_text(tr("Load a configuration saved as JSON.")).clicked()
                && let Some(path) = rfd::FileDialog::new().add_filter("JSON", &["json"]).pick_file()
            {
                shell.message = Some(match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| CrawlConfig::from_json(&t)) {
                    Ok(c) => {
                        shell.config_draft = c.with_private_of(&shell.config_draft);
                        (format!("{} {}", tr("Loaded the configuration from"), path.display()), false)
                    }
                    Err(e) => (format!("{} {e}", tr("The configuration couldn't be loaded:")), true),
                });
            }
            if ui.button(tr("Export...")).clicked()
                && let Some(path) = rfd::FileDialog::new().add_filter("JSON", &["json"]).set_file_name("crawlcraft-config.json").save_file()
            {
                shell.message = Some(save(&shell.config_draft, &path));
            }
        });
    });
    section(ui, "Default Configuration", None, |ui| {
        ui.horizontal(|ui| {
            if ui.button(tr("Set Current as Default")).clicked()
                && let Some(path) = default_profile_path()
            {
                shell.message = Some(save(&shell.config_draft, &path));
            }
            if ui.button(tr("Clear Default")).clicked()
                && let Some(path) = default_profile_path()
            {
                let _ = std::fs::remove_file(path);
                shell.config_draft = CrawlConfig::default().with_private_of(&shell.config_draft);
                shell.message = Some((tr("The default configuration was cleared."), false));
            }
        });
    });
}

fn save(c: &CrawlConfig, path: &std::path::Path) -> (String, bool) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    match std::fs::write(path, c.to_json()) {
        Ok(()) => (format!("{} {}", tr("Saved the configuration to"), path.display()), false),
        Err(e) => (format!("{} {e}", tr("The configuration couldn't be saved:")), true),
    }
}
