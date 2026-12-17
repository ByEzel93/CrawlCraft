//! The configuration pages outside Spider: robots.txt, URL Rewriting, CDNs, Include, Exclude,
//! Speed, User-Agent, HTTP Header, Custom Search and Extraction, Authentication and Profiles.

use crate::Shell;
use crate::config_pages::{lines, number, section, spin};
use crate::config_window::Page;
use crate::i18n::{settings_file, tr};
use crate::theme::Theme;
use crawlcraft_core::CrawlConfig;
use crawlcraft_core::config::{AGENT_PRESETS, Credential, Normalise, default_agent};
use crawlcraft_core::rules::UrlRules;
use egui::Ui;

pub fn content(shell: &mut Shell, ui: &mut Ui, page: Page) {
    let c = &mut shell.config_draft;
    let st = &mut shell.config_ui;
    match page {
        Page::Robots => robots(ui, c),
        Page::UrlRewriting => rewriting(ui, c, &mut st.test_rewrite, &mut st.row),
        Page::Cdns => {
            lines(ui, &mut c.cdns, 12, 500.0, "cdn.example.com");
        }
        Page::Include => matcher(ui, c, &mut st.test_include, true),
        Page::ExcludeUrls => matcher(ui, c, &mut st.test_exclude, false),
        Page::Speed => speed(ui, c),
        Page::UserAgent => user_agent(ui, c),
        Page::HttpHeader => headers(ui, c, &mut st.row),
        Page::CustomSearch => crate::custom_window::searches(ui, &mut c.custom_searches),
        Page::CustomExtraction => crate::custom_window::extractors(ui, &mut c.extractors),
        Page::StandardsAuth => standards_auth(shell, ui),
        Page::Profiles => profiles(shell, ui),
        _ => {}
    }
}

/// robots.txt (layout estimated): obey it or not.
fn robots(ui: &mut Ui, c: &mut CrawlConfig) {
    ui.horizontal(|ui| {
        ui.label(tr("robots.txt Settings"));
        let label = if c.respect_robots { "Respect robots.txt" } else { "Ignore robots.txt" };
        egui::ComboBox::from_id_salt("cfg_robots").selected_text(tr(label)).width(300.0).show_ui(ui, |ui| {
            ui.selectable_value(&mut c.respect_robots, true, tr("Respect robots.txt"));
            ui.selectable_value(&mut c.respect_robots, false, tr("Ignore robots.txt"));
            ui.add_enabled(false, egui::Button::selectable(false, tr("Ignore robots.txt but report status")))
                .on_disabled_hover_text(tr("Not available in this version yet."));
        });
    });
}

fn normalise(ui: &mut Ui, id: &str, label: &str, v: &mut Normalise) {
    ui.label(tr(label));
    egui::ComboBox::from_id_salt(id).selected_text(tr(v.label())).show_ui(ui, |ui| {
        for n in Normalise::ALL {
            ui.selectable_value(v, n, tr(n.label()));
        }
    });
    ui.end_row();
}

fn rewriting(ui: &mut Ui, c: &mut CrawlConfig, test: &mut String, selected: &mut Option<usize>) {
    let r = &mut c.rewrite;
    ui.spacing_mut().item_spacing.y = 8.0;
    section(ui, "Normalisation", None, |ui| {
        egui::Grid::new("cfg_norm").num_columns(2).spacing([24.0, 8.0]).show(ui, |ui| {
            normalise(ui, "cfg_www", "www.", &mut r.www);
            normalise(ui, "cfg_slash", "Trailing Slash", &mut r.trailing_slash);
            ui.label(tr("Percent Encoding Mode"));
            ui.add_enabled_ui(false, |ui| egui::ComboBox::from_id_salt("cfg_pct").selected_text(tr("None")).show_ui(ui, |_| {}))
                .response
                .on_disabled_hover_text(tr("Not available in this version yet."));
            ui.end_row();
        });
        ui.checkbox(&mut r.https, tr("Convert HTTP to HTTPS"));
        ui.checkbox(&mut r.lowercase, tr("Lowercase discovered URLs"));
    });
    section(ui, "Remove Parameters", None, |ui| {
        lines(ui, &mut r.remove_params, 5, 400.0, "One parameter name a line");
        if ui.button(tr("Remove all")).clicked() {
            r.remove_params.clear();
        }
    });
    section(ui, "Regex Replace", None, |ui| {
        ui.label(tr("Each discovered URL is rewritten with these rules, top to bottom."));
        pairs(
            ui,
            "cfg_replace",
            &mut r.replace,
            selected,
            ("Regex", "Replace"),
            ("Enter Regular Expression", "Enter Replacement Text"),
            "No rewrite rules configured",
        );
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
        ui.checkbox(&mut r.case_insensitive, tr("Case Insensitive"));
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
        ui.label(egui::RichText::new(tr(empty)).color(Theme::TEXT_MUTED));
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
            ui.add(egui::TextEdit::singleline(a).hint_text(tr(hints.0)).desired_width(260.0));
            ui.add(egui::TextEdit::singleline(b).hint_text(tr(hints.1)).desired_width(260.0));
            ui.end_row();
        }
    });
}

fn rewrite_test(ui: &mut Ui, c: &CrawlConfig, test: &mut String) {
    egui::Grid::new("cfg_rewrite_test").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
        ui.label(tr("URL before rewriting"));
        ui.add(egui::TextEdit::singleline(test).hint_text("https://www.example.com").desired_width(420.0));
        ui.end_row();
        ui.label(tr("URL after rewriting"));
        let after = match (url::Url::parse(test.trim()), UrlRules::compile(&CrawlConfig { rewrite: c.rewrite.clone(), ..CrawlConfig::default() })) {
            _ if test.trim().is_empty() => String::new(),
            (Err(_), _) => tr("Input URL invalid"),
            (Ok(_), Err(e)) => e,
            (Ok(u), Ok(rules)) => rules.rewrite(&u).to_string(),
        };
        let mut shown = after;
        ui.add(egui::TextEdit::singleline(&mut shown).interactive(false).desired_width(420.0));
        ui.end_row();
    });
}

/// Include or Exclude: the pattern box and a tester.
fn matcher(ui: &mut Ui, c: &mut CrawlConfig, test: &mut String, include: bool) {
    let list = if include { &mut c.include } else { &mut c.exclude };
    lines(ui, list, 12, f32::INFINITY, if include { "https://www.example.com/blog/.*" } else { ".*\\?price.*" });
    ui.add_space(Theme::CFG_GAP);
    egui::Grid::new(("cfg_match_test", include)).num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
        ui.label(tr("Test URL"));
        ui.add(egui::TextEdit::singleline(test).hint_text("https://www.example.com").desired_width(420.0));
        ui.end_row();
        ui.label(tr("Encoded URL"));
        let parsed = url::Url::parse(test.trim());
        let mut encoded = parsed.as_ref().map(|u| u.to_string()).unwrap_or_default();
        ui.add(egui::TextEdit::singleline(&mut encoded).interactive(false).desired_width(420.0));
        ui.end_row();
    });
    let probe =
        if include { CrawlConfig { include: list.clone(), ..CrawlConfig::default() } } else { CrawlConfig { exclude: list.clone(), ..CrawlConfig::default() } };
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
    egui::Grid::new("cfg_speed").num_columns(2).spacing([24.0, 8.0]).show(ui, |ui| {
        number(ui, "Max Threads", &mut c.max_threads, 1..=32);
        ui.checkbox(&mut c.limit_rate, tr("Limit URL/s"));
        ui.end_row();
        ui.label(tr("Max URL/s"));
        ui.add_enabled_ui(c.limit_rate, |ui| spin(ui, &mut c.max_urls_per_sec, 0.1..=1000.0));
        ui.end_row();
    });
}

fn user_agent(ui: &mut Ui, c: &mut CrawlConfig) {
    egui::Grid::new("cfg_ua").num_columns(2).spacing([24.0, 10.0]).show(ui, |ui| {
        ui.label(tr("Preset User-Agents"));
        let current = c.agent_preset().and_then(|i| AGENT_PRESETS.get(i)).map_or_else(|| tr("Custom"), |p| p.name.to_string());
        egui::ComboBox::from_id_salt("cfg_ua_presets").selected_text(current).width(500.0).height(400.0).show_ui(ui, |ui| {
            for p in &AGENT_PRESETS {
                if ui.selectable_label(false, p.name).clicked() {
                    c.user_agent = if p.name == "CrawlCraft" { default_agent() } else { p.agent.to_string() };
                    c.robots_user_agent = if p.robots.is_empty() { "*".into() } else { p.robots.to_string() };
                }
            }
        });
        ui.end_row();
        ui.label(tr("HTTP Request User-Agent"));
        ui.add(egui::TextEdit::singleline(&mut c.user_agent).desired_width(500.0));
        ui.end_row();
        ui.label(tr("Robots User-Agent"));
        ui.add(egui::TextEdit::singleline(&mut c.robots_user_agent).desired_width(500.0));
        ui.end_row();
    });
}

fn headers(ui: &mut Ui, c: &mut CrawlConfig, selected: &mut Option<usize>) {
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
    ui.label(egui::RichText::new(tr("The user-agent is set on the User-Agent page.")).color(Theme::TEXT_MUTED));
}

fn standards_auth(shell: &mut Shell, ui: &mut Ui) {
    let auth = &mut shell.config_draft.auth;
    ui.checkbox(&mut auth.allow, tr("Allow standards based authentication"));
    ui.add_space(Theme::CFG_INSET);
    section(ui, "Authentication Data", None, |ui| {
        if auth.credentials.is_empty() {
            ui.label(egui::RichText::new(tr("No authentication data")).color(Theme::TEXT_MUTED));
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
            ui.colored_label(Theme::DANGER, error.as_str());
        }
        ui.horizontal(|ui| {
            if ui.button(tr("OK")).clicked() {
                done = Some(true);
            }
            if ui.button(tr("Cancel")).clicked() {
                done = Some(false);
            }
        });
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
            if ui.button(tr("Import...")).clicked()
                && let Some(path) = rfd::FileDialog::new().add_filter("JSON", &["json"]).pick_file()
            {
                shell.message = Some(match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| CrawlConfig::from_json(&t)) {
                    Ok(mut c) => {
                        c.auth = shell.config_draft.auth.clone();
                        shell.config_draft = c;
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
                shell.config_draft = CrawlConfig { auth: shell.config_draft.auth.clone(), ..CrawlConfig::default() };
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
