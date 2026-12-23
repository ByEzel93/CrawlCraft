//! Google Search Console's settings page (Configuration › API Access › Google Search Console).

use crate::api_account::{Connecting, parts};
use crate::config_pages::{section, section_about};
use crate::custom_window::combo;
use crate::google_account::{Asked, Login, SignIn, TypedDays, matching, period, pick};
use crate::i18n::tr;
use crate::pages_dialog::{divider, fact, field, switch};
use crate::theme::Theme;
use crate::widgets::{dropdown_item, open_in_browser};
use crawlcraft_core::CrawlConfig;
use crawlcraft_core::config::GoogleService;
use crawlcraft_core::search_console::{Country, Device, QueryFilter, Results, SearchConsoleConfig, countries};
use crawlcraft_core::url_inspection::InspectionConfig;
use crawlcraft_engine::requests::Progress;
use crawlcraft_engine::search_console;
use crawlcraft_engine::url_inspection::QUOTA_PAGE;
use egui::{ComboBox, PopupCloseBehavior, ScrollArea, TextEdit, Ui};

const CRAWL_NEW: [&str; 2] =
    ["Crawl New URLs Discovered in Search Console", "Pages in Google's results that no link leads to are crawled too, so that orphan pages show."];

/// What the page keeps while the dialog is open.
pub struct State {
    part: usize,
    sign_in: SignIn,
    sites: Asked<Vec<String>>,
    connecting: Connecting,
    days: TypedDays,
    /// What is typed to find a country.
    country: String,
    /// How far URL Inspection is in this crawl.
    inspected: Progress,
}

impl Default for State {
    fn default() -> Self {
        State::new(Progress::default())
    }
}

impl State {
    pub fn new(inspected: Progress) -> State {
        State {
            part: 0,
            sign_in: SignIn::to(GoogleService::SearchConsole),
            sites: Asked::Not,
            connecting: Connecting::default(),
            days: None,
            country: String::new(),
            inspected,
        }
    }
}

pub fn page(ui: &mut Ui, c: &mut CrawlConfig, st: &mut State) {
    parts(ui, "search_console_parts", &["Account", "Search Analytics", "URL Inspection"].map(tr), &mut st.part);
    if st.part == 0 {
        let about = "Sign in with a Google account that can see the site in Search Console. CrawlCraft only reads; the sign-in is kept until it quits.";
        return section_about(ui, "", about, |ui| account(ui, c, st));
    }
    let c = &mut c.search_console;
    if st.part == 2 {
        return inspection(ui, &mut c.inspection, &st.inspected);
    }
    section(ui, "", None, |ui| period(ui, &mut c.period, &mut st.days));
    let about = "Counts only some of the searches, such as those made on a phone or in one country.";
    section_about(ui, "Dimension Filter", about, |ui| dimensions(ui, c, &mut st.country));
    section(ui, "General", None, |ui| matching(ui, &mut c.matching, &CRAWL_NEW, "Pages with the most clicks come first."));
}

fn account(ui: &mut Ui, c: &mut CrawlConfig, st: &mut State) {
    match st.sign_in.show(ui, c) {
        Login::Out => {}
        Login::JustLeft => {
            c.search_console.enabled = false;
            *st = State { part: st.part, ..State::new(std::mem::take(&mut st.inspected)) };
        }
        Login::In => property(ui, c, st),
    }
}

/// Which property the numbers come from, and the connection to it.
fn property(ui: &mut Ui, c: &mut CrawlConfig, st: &mut State) {
    if matches!(st.sites, Asked::Not) {
        let config = c.clone();
        st.sites = Asked::start(move || search_console::properties(&config));
    }
    st.sites.receive(ui.ctx());
    divider(ui);
    if let Some(all) = st.sites.show(ui) {
        let own = &mut c.search_console.property;
        let shown = if own.is_empty() { tr("Select a Property") } else { own.clone() };
        let picked = pick(ui, "Search Console Property", shown, all.iter().map(|s| (s.as_str(), s == own)));
        if let Some(site) = picked.and_then(|i| all.get(i)).filter(|s| *s != own) {
            own.clone_from(site);
            // The other property isn't tried yet.
            c.search_console.enabled = false;
        }
    } else if matches!(st.sites, Asked::Got(_)) && ui.button(tr("Try Again")).clicked() {
        st.sites = Asked::Not;
    }
    let (missing, config) = (search_console::not_ready(c), c.clone());
    st.connecting.show(ui, &mut c.search_console.enabled, missing, false, move || search_console::check(&config));
}

fn inspection(ui: &mut Ui, c: &mut InspectionConfig, done: &Progress) {
    let about = "Asks Google what its index holds about each crawled page. Google allows 2,000 pages a day for each property.";
    section_about(ui, "", about, |ui| {
        switch(
            ui,
            &mut c.enabled,
            &tr("Enable URL Inspection"),
            &tr("Internal HTML pages, PDF files and pages robots.txt blocks are asked about as they are crawled."),
        );
        switch(
            ui,
            &mut c.skip_non_indexable,
            &tr("Ignore Non-Indexable URLs for URL Inspection"),
            &tr("Pages that can't be indexed aren't asked about, to spare the day's allowance."),
        );
        switch(
            ui,
            &mut c.many_properties,
            &tr("Use Multiple Properties"),
            &tr("Shares the requests among the properties of the chosen one's domain. Each page is asked about through the one closest to it."),
        );
    });
    section(ui, "API Usage", None, |ui| {
        for (label, n) in [("Successful Requests", done.done), ("Failed Requests", done.failed)] {
            fact(ui, &tr(label), n.to_string());
        }
    });
    if ui.link(tr("The limits of the URL Inspection API")).clicked() {
        open_in_browser(ui.ctx(), &[QUOTA_PAGE]);
    }
}

fn dimensions(ui: &mut Ui, c: &mut SearchConsoleConfig, typed: &mut String) {
    field(ui, &tr("Device Filter"), "", |ui| combo(ui, "search_device", &mut c.device, &Device::ALL, Device::label, Theme::FIELD));
    field(ui, &tr("Country Filter"), "", |ui| country(ui, "search_country", &mut c.country, typed, |c| c.three));
    field(ui, &tr("Type Filter"), "", |ui| combo(ui, "search_results", &mut c.results, &Results::ALL, Results::label, Theme::FIELD));
    field(ui, &tr("Search Query Filter"), "", |ui| combo(ui, "search_query", &mut c.query, &QueryFilter::ALL, QueryFilter::label, Theme::FIELD));
    if c.query != QueryFilter::Nothing {
        field(ui, &tr("Search Query"), "", |ui| {
            let edit = ui.add(TextEdit::singleline(&mut c.query_text).desired_width(f32::INFINITY));
            edit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tr("Search Query")));
        });
    }
}

/// A name in small letters without their marks, to find and sort it by: "Türkiye" is "turkiye".
fn plain(name: &str) -> String {
    let bare = |c| match c {
        'à'..='å' => Some('a'),
        'ç' => Some('c'),
        'è'..='ë' => Some('e'),
        'ì'..='ï' | 'ı' => Some('i'),
        'ò'..='ö' => Some('o'),
        'ù'..='ü' => Some('u'),
        'ğ' => Some('g'),
        'ş' => Some('s'),
        // The dot a small "İ" keeps.
        '\u{307}' => None,
        c => Some(c),
    };
    name.to_lowercase().chars().filter_map(bare).collect()
}

/// The countries by their names in the window's language, with a box to find one. `chosen` holds
/// the country's `code`, empty for all.
pub(crate) fn country(ui: &mut Ui, id: &str, chosen: &mut String, typed: &mut String, code: fn(&Country) -> &'static str) {
    let every = tr("All");
    let shown = countries().find(|c| code(c) == chosen).map_or_else(|| every.clone(), |c| tr(c.name));
    let list = ComboBox::from_id_salt(id).width(Theme::FIELD).truncate().selected_text(shown).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show_ui(
        ui,
        |ui| {
            let find = ui.add(TextEdit::singleline(typed).hint_text(tr("Search")).desired_width(f32::INFINITY));
            find.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tr("Search")));
            let wanted = plain(typed.trim());
            let mut all: Vec<(&str, String)> = countries().map(|c| (code(&c), tr(c.name))).collect();
            all.sort_by_cached_key(|(_, name)| (plain(name), name.clone()));
            all.insert(0, ("", every));
            let mut picked = None;
            ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                for (id, name) in all.iter().filter(|(_, name)| plain(name).contains(&wanted)) {
                    if dropdown_item(ui, id == chosen, name, None).clicked() {
                        picked = Some(id.to_string());
                    }
                }
            });
            if let Some(id) = picked {
                *chosen = id;
                typed.clear();
                ui.close();
            }
        },
    );
    list.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, tr("Country Filter")));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_country_is_found_without_its_marks() {
        assert_eq!(["Türkiye", "İsveç", "Åland Adaları", "Çin"].map(plain), ["turkiye", "isvec", "aland adalari", "cin"]);
    }
}
