//! The context menu of the main table's rows: what can be done with the selected URLs, the outside
//! services a URL can be looked up at, and the questions some of it asks first.

use std::net::{SocketAddr, ToSocketAddrs};
use std::sync::Arc;
use std::sync::mpsc::Receiver;

use crawlcraft_core::ai::{Answer, Provider};
use crawlcraft_core::url_tree;
use crawlcraft_core::{Column, FilterId, PageRecord, TabId};
use crawlcraft_engine::graphs::{Layout, is_page};
use crawlcraft_engine::ngrams::Text;
use crawlcraft_engine::{Command, SpiderState, ai, analytics, pagespeed, reports, search_console};
use egui::{Context, Ui};

use crate::i18n::{tr, tr_args};
use crate::menu::{self, MenuAction};
use crate::widgets::{self, MAX_TABS};
use crate::{DetailTab, Shell, cloud_window, details, force_window, tree_window};

/// From this many URLs on, opening them in the browser is asked about first.
const ASK_FROM: usize = 10;

/// The deepest level the tree can be opened to by number.
const MAX_LEVEL: usize = 10;

#[derive(Default)]
pub struct State {
    question: Option<Question>,
    /// The address of a site's server, being looked up.
    ip: Option<Receiver<Result<String, String>>>,
}

enum Question {
    Open(Vec<String>),
    Remove(Vec<String>),
    /// How many levels of the tree to open under the folder with this key.
    Level(String, usize),
}

/// A service asked about a URL: its name, and the address the encoded URL is put after.
type Service = (&'static str, &'static str);

/// Search engines asked whether they hold a page.
const INDEX_CHECKS: [Service; 4] = [
    ("Google", "https://www.google.com/search?q=site:"),
    ("Yahoo", "https://search.yahoo.com/search?p=url:"),
    ("Bing", "https://www.bing.com/search?q=url:"),
    ("Yandex", "https://yandex.com/search/?text=url:"),
];

/// Indexes of who links to a page.
const BACKLINKS: [Service; 3] = [
    ("Majestic", "https://majestic.com/reports/search?folder=&q="),
    ("Moz", "https://analytics.moz.com/pro/link-explorer/overview?target=page&site="),
    ("Ahrefs", "https://app.ahrefs.com/site-explorer/overview/v2/exact/live?target="),
];

/// Public checkers that take a page address.
const VALIDATORS: [Service; 4] = [
    ("HTML (W3C)", "https://validator.w3.org/nu/?doc="),
    ("Structured Data (Schema.org)", "https://validator.schema.org/#url="),
    ("Rich Results (Google)", "https://search.google.com/test/rich-results?url="),
    ("AMP (Google)", "https://search.google.com/test/amp?url="),
];

/// Opens the pictures and sounds AI prompts made of a URL, with the programs the computer has for them.
fn made_files(shell: &mut Shell, ui: &mut Ui, url: &str) {
    let made: Vec<(String, Arc<Vec<u8>>)> = shell.session.with_data(|d| {
        let answers = d.get(url).into_iter().flat_map(|r| &r.ai);
        answers.filter_map(|(name, a)| if let Answer::File(f) = a { Some((name.clone(), f.clone())) } else { None }).collect()
    });
    let known: Vec<&(String, Arc<Vec<u8>>)> = made.iter().filter(|(_, f)| crawlcraft_core::ai::ending(f) != "bin").collect();
    if known.is_empty() {
        return;
    }
    ui.menu_button(tr("Open AI File"), |ui| {
        for (name, file) in known {
            if ui.button(name).clicked()
                && let Err(why) = open_made(file)
            {
                shell.message = Some((why, true));
            }
        }
    });
}

/// Opens a picture or a sound a model made.
pub(crate) fn open_made(file: &[u8]) -> Result<(), String> {
    let folder = crawlcraft_engine::private_temp::folder("ai").map_err(|e| e.to_string())?;
    let path = folder.join(format!("ai.{}", crawlcraft_core::ai::ending(file)));
    std::fs::write(&path, file).map_err(|e| format!("Couldn't write {}: {e}", path.display()))?;
    crate::updates::open_path(path)
}

/// Draws the menu; Copy takes the cell that was right-clicked.
pub fn show(shell: &mut Shell, ui: &mut Ui, cell: &str) {
    let urls = shell.selected_urls();
    let folder = shell.selected_url.clone().filter(|_| shell.tree_view && shell.selection.len() <= 1);
    if let Some((key, depth)) = folder.and_then(|key| shell.lines.branch(&key).map(|depth| (key, depth))) {
        folder_entries(shell, ui, &key, depth);
        ui.separator();
    }
    let [url] = urls.as_slice() else {
        copy(ui, cell);
        if !urls.is_empty() {
            open(shell, ui, &urls);
            crawl_again(shell, ui, &urls);
            remove(shell, ui, &urls);
            request_api(shell, ui, &urls);
            ui.separator();
            ui.menu_button(tr("Export"), |ui| exports(shell, ui, &urls));
        }
        return;
    };
    match ajax_forms(shell, url) {
        Some(forms) => {
            ui.menu_button(tr("Copy"), |ui| {
                if let Some(form) = pick(ui, &forms) {
                    ui.ctx().copy_text(form);
                }
            });
            ui.menu_button(tr("Open in Browser"), |ui| {
                if let Some(form) = pick(ui, &forms) {
                    widgets::open_in_browser(ui.ctx(), &[form]);
                }
            });
        }
        None => {
            copy(ui, cell);
            open(shell, ui, &urls);
        }
    }
    if shell.tab == TabId::Content && matches!(shell.filter(), FilterId::SemanticallySimilar | FilterId::LowRelevance) {
        let closest = shell.analysis().semantic.similar.get(url).map(|s| s.address.clone());
        if ui.add_enabled(closest.is_some(), egui::Button::new(tr("Open Closest Address in Browser"))).clicked()
            && let Some(closest) = closest
        {
            widgets::open_in_browser(ui.ctx(), &[closest]);
        }
    }
    if let Some(file) = shell.session.archived(url)
        && ui.button(tr("Open Archived Page in Browser")).clicked()
        && let Ok(file) = url::Url::from_file_path(std::path::absolute(&file).unwrap_or(file))
    {
        ui.ctx().open_url(egui::OpenUrl::new_tab(file));
    }
    made_files(shell, ui, url);
    crawl_again(shell, ui, &urls);
    request_api(shell, ui, &urls);
    remove(shell, ui, &urls);
    ui.separator();
    ui.menu_button(tr("Export"), |ui| {
        exports(shell, ui, &urls);
        if ui.button(tr("Crawl Path")).clicked() {
            let table = shell.session.with_data(|d| reports::crawl_path(d, url));
            let path = shell.table_path("crawl_path");
            shell.run(Command::ExportTable { table, path });
        }
    });
    services(ui, "Check Index", &INDEX_CHECKS, true, url);
    services(ui, "Backlinks", &BACKLINKS, true, url);
    services(ui, "Validate", &VALIDATORS, false, url);
    services(ui, "History", &[("Archived Copies", "https://web.archive.org/web/*/")], false, url);
    services(ui, "Speed", &[("Page Speed Test", "https://pagespeed.web.dev/report?url=")], false, url);
    visualisations(shell, ui, url);
    let report = shell.session.with_data(|d| d.get(url).and_then(|r| r.inspection.as_ref()).map(|i| i.link.clone())).filter(|l| l.starts_with("https://"));
    if let Some(report) = report {
        ui.menu_button(tr("Inspect"), |ui| {
            if ui.button(tr("URL Inspection")).clicked() {
                widgets::open_in_browser(ui.ctx(), &[report]);
            }
        });
    }
    let site = url::Url::parse(url).ok();
    if ui.button(tr("Other Domains on This IP")).clicked()
        && let Some(host) = site.as_ref().and_then(|u| u.host_str())
    {
        let host = host.trim_matches(['[', ']']).to_string();
        shell.url_menu.ip = Some(crate::login_panes::start(ui.ctx(), move || address_of(&host)));
    }
    if ui.button(tr("Open robots.txt")).clicked()
        && let Some(u) = &site
    {
        widgets::open_in_browser(ui.ctx(), &[format!("{}/robots.txt", u.origin().ascii_serialization())]);
    }
}

fn copy(ui: &mut Ui, cell: &str) {
    if ui.button(tr("Copy")).clicked() {
        ui.ctx().copy_text(cell.to_string());
    }
}

fn open(shell: &mut Shell, ui: &mut Ui, urls: &[String]) {
    if ui.button(tr("Open in Browser")).clicked() {
        shell.open_pages(ui.ctx(), urls.to_vec());
    }
}

fn crawl_again(shell: &mut Shell, ui: &mut Ui, urls: &[String]) {
    if ui.button(tr("Crawl Again")).clicked() {
        shell.run(Command::Respider(urls.to_vec()));
    }
}

fn remove(shell: &mut Shell, ui: &mut Ui, urls: &[String]) {
    let idle = shell.state() != SpiderState::Active;
    if ui.add_enabled(idle, egui::Button::new(tr("Remove"))).on_disabled_hover_text(tr("Pause or stop the crawl first")).clicked() {
        shell.url_menu.question = Some(Question::Remove(urls.to_vec()));
    }
}

/// The services that are set up, each asked on its own.
fn request_api(shell: &mut Shell, ui: &mut Ui, urls: &[String]) {
    let config = shell.session.config();
    let speed = pagespeed::not_ready(&config).is_none();
    let providers: Vec<Provider> = Provider::ALL.into_iter().filter(|p| ai::connected(&config, *p) && config.ai.prompts_of(*p).next().is_some()).collect();
    let visits = analytics::not_ready(&config).is_none();
    let searches = search_console::not_ready(&config).is_none();
    let links = config.majestic.enabled && crawlcraft_engine::majestic::not_ready(&config).is_none();
    let ahrefs = config.ahrefs.enabled && crawlcraft_engine::ahrefs::not_ready(&config).is_none();
    let moz = config.moz.enabled && crawlcraft_engine::moz::not_ready(&config).is_none();
    if !(speed || visits || searches || links || ahrefs || moz) && providers.is_empty() {
        return;
    }
    ui.menu_button(tr("Request API Data"), |ui| {
        if visits && ui.button("Google Analytics 4").clicked() {
            shell.run(Command::RequestAnalytics(urls.to_vec()));
        }
        if searches && ui.button("Google Search Console").clicked() {
            shell.run(Command::RequestSearchConsole(urls.to_vec()));
        }
        if speed && ui.button("PageSpeed Insights").clicked() {
            shell.run(Command::RequestPageSpeed(urls.to_vec()));
        }
        if links && ui.button("Majestic").clicked() {
            shell.run(Command::RequestMajestic(urls.to_vec()));
        }
        if ahrefs && ui.button("Ahrefs").clicked() {
            shell.run(Command::RequestAhrefs(urls.to_vec()));
        }
        if moz && ui.button("Moz").clicked() {
            shell.run(Command::RequestMoz(urls.to_vec()));
        }
        for p in providers {
            if ui.button(p.label()).clicked() {
                shell.run(Command::RequestAi(urls.to_vec(), Some(p)));
            }
        }
    });
}

/// The lower window's tables that can be exported.
fn exports(shell: &mut Shell, ui: &mut Ui, urls: &[String]) {
    let config = shell.session.config();
    for tab in DetailTab::ALL.into_iter().filter(|t| details::exportable(*t) && t.in_use(&config)) {
        if ui.button(tr(tab.title())).clicked() {
            details::export(shell, tab, urls);
        }
    }
}

/// A submenu of services to look `url` up at; with `all`, also one entry for every one of them.
fn services(ui: &mut Ui, label: &str, list: &[Service], all: bool, url: &str) {
    ui.menu_button(tr(label), |ui| {
        let chosen: Vec<&Service> = list.iter().filter(|(name, _)| ui.button(tr(name)).clicked()).collect();
        let chosen = if all && ui.button(tr("All")).clicked() { list.iter().collect() } else { chosen };
        let pages: Vec<String> = chosen.iter().map(|(_, at)| address_at(at, url)).collect();
        widgets::open_in_browser(ui.ctx(), &pages);
    });
}

/// The graphs that can begin with a page of the site, and its word clouds.
fn visualisations(shell: &mut Shell, ui: &mut Ui, url: &str) {
    let of = |r: &PageRecord| r.internal.then(|| is_page(r));
    let Some(is_page) = shell.session.with_data(|d| d.get(url).and_then(of)).filter(|_| menu::enabled(shell, MenuAction::Tree(Layout::Crawl))) else { return };
    ui.menu_button(tr("Visualisations"), |ui| {
        // Links lead to files too, so there is a cloud of their words.
        if !is_page {
            if ui.button(tr(cloud_window::title(Text::Anchors))).clicked() {
                cloud_window::open(shell, Text::Anchors, Some(url));
            }
            return;
        }
        for layout in [Layout::Crawl, Layout::Directory] {
            if ui.button(tr(tree_window::title(layout))).clicked() {
                tree_window::open(shell, layout, Some(url));
            }
        }
        for kind in force_window::Kind::ALL {
            if ui.button(tr(kind.title())).clicked() {
                force_window::open(shell, kind, Some(url));
            }
        }
        for text in cloud_window::TEXTS {
            if ui.button(tr(cloud_window::title(text))).clicked() {
                cloud_window::open(shell, text, Some(url));
            }
        }
    });
}

/// The page of a service about `url`. A path takes the address as it is.
fn address_at(service: &str, url: &str) -> String {
    if service.ends_with('/') { format!("{service}{url}") } else { format!("{service}{}", encode(url)) }
}

/// Percent-encodes text for a query string.
pub fn encode(text: &str) -> String {
    url::form_urlencoded::byte_serialize(text.as_bytes()).collect()
}

/// The address with `#!` and the one it is fetched by, with their names, for a page of the old AJAX
/// crawling scheme.
fn ajax_forms(shell: &mut Shell, url: &str) -> Option<[(String, String); 2]> {
    let a = shell.analysis();
    let forms = shell.session.with_data(|d| d.get(url).map(|r| [Column::PrettyUrl, Column::UglyUrl].map(|c| (tr(&c.header_in(&a)), c.value(r, &a)))))?;
    (!forms[0].1.is_empty()).then_some(forms)
}

fn pick(ui: &mut Ui, forms: &[(String, String)]) -> Option<String> {
    forms.iter().filter(|(name, _)| ui.button(name).clicked()).map(|(_, form)| form.clone()).last()
}

/// The search for other sites on the server `host` is on.
fn address_of(host: &str) -> Result<String, String> {
    let found: Vec<SocketAddr> = (host, 80).to_socket_addrs().map_err(|e| format!("Couldn't find the server's address: {e}"))?.collect();
    let ip = found.iter().find(|a| a.is_ipv4()).or(found.first()).ok_or("Couldn't find the server's address")?.ip();
    Ok(format!("https://www.bing.com/search?q=ip:{ip}"))
}

/// What opens and closes the folder of the tree that was right-clicked.
fn folder_entries(shell: &mut Shell, ui: &mut Ui, key: &str, depth: usize) {
    if depth == 0 && ui.button(tr("Expand to Level...")).clicked() {
        shell.url_menu.question = Some(Question::Level(key.into(), 1));
    }
    if ui.button(tr("Expand All")).clicked() {
        open_levels(shell, key, usize::MAX);
    }
    if ui.button(tr("Collapse All")).clicked() {
        open_levels(shell, key, 0);
    }
}

/// Opens `levels` levels of the tree under the folder `key`, itself included, and closes the rest.
fn open_levels(shell: &mut Shell, key: &str, levels: usize) {
    shell.tree_collapsed.retain(|closed| !closed.starts_with(key));
    if levels == usize::MAX {
        return;
    }
    let rows = shell.visible_rows();
    let closed = shell.session.with_data(|d| {
        let tree = url_tree::Tree::new(rows.iter().filter_map(|&i| d.records.get(i).map(|r| (i, r.address.as_str()))), |(), _| {});
        closed_below(&tree.lines(&|_, _| true, &|_, _| std::cmp::Ordering::Equal), key, levels)
    });
    shell.tree_collapsed.extend(closed);
}

/// The folders to close when `levels` levels are open under `key`; `lines` are the whole tree's.
fn closed_below(lines: &[url_tree::Line], key: &str, levels: usize) -> Vec<String> {
    let top = lines.iter().find(|l| l.key == key).map_or(0, |l| l.depth);
    lines.iter().filter(|l| l.branch && l.key.starts_with(key) && l.depth >= top + levels).map(|l| l.key.clone()).collect()
}

impl Shell {
    /// Opens the pages in the browser, at most [`MAX_TABS`]; asks first when they are many.
    pub(crate) fn open_pages(&mut self, ctx: &Context, mut urls: Vec<String>) {
        urls.truncate(MAX_TABS);
        if urls.len() < ASK_FROM {
            widgets::open_in_browser(ctx, &urls);
        } else {
            self.url_menu.question = Some(Question::Open(urls));
        }
    }
}

/// Draws the question asked, and opens what was being looked up.
pub fn tick(shell: &mut Shell, ctx: &Context) {
    if let Some(found) = shell.url_menu.ip.as_ref().and_then(|from| crate::login_panes::arrived(from, ctx)) {
        shell.url_menu.ip = None;
        match found {
            Ok(page) => widgets::open_in_browser(ctx, &[page]),
            Err(e) => shell.message = Some((e, true)),
        }
    }
    let Some(mut question) = shell.url_menu.question.take() else { return };
    match (ask(&mut question, ctx), question) {
        (None, question) => shell.url_menu.question = Some(question),
        (Some(false), _) => {}
        (Some(true), Question::Open(urls)) => widgets::open_in_browser(ctx, &urls),
        (Some(true), Question::Remove(urls)) => {
            shell.run(Command::Remove(urls));
            shell.selection.clear();
            shell.selected_url = None;
        }
        (Some(true), Question::Level(key, levels)) => open_levels(shell, &key, levels),
    }
}

fn ask(question: &mut Question, ctx: &Context) -> Option<bool> {
    match question {
        Question::Open(urls) => {
            let text = tr_args("Open {0} URLs in the browser?", &[&urls.len().to_string()]);
            widgets::confirm(ctx, Some(&tr("Open in Browser")), &text)
        }
        Question::Remove(urls) => {
            let text = match urls.len() {
                1 => tr("Remove this URL from the crawl? This can't be undone."),
                n => tr_args("Remove {0} URLs from the crawl? This can't be undone.", &[&n.to_string()]),
            };
            widgets::confirm(ctx, Some(&tr("Remove")), &text)
        }
        Question::Level(_, levels) => {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("tree_level")).show(ctx, |ui| {
                ui.set_max_width(260.0);
                ui.label(egui::RichText::new(tr("Tree Level")).strong());
                ui.horizontal(|ui| {
                    ui.label(tr("Levels to open"));
                    ui.add(egui::DragValue::new(levels).range(0..=MAX_LEVEL));
                });
                ui.add_space(10.0);
                answer = widgets::ok_cancel(ui, true);
            });
            answer
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_service_gets_the_address_encoded_where_it_is_a_parameter() {
        let url = "https://a.test/x?b=1&c=é";
        assert_eq!(address_at("https://s.test/?q=url:", url), "https://s.test/?q=url:https%3A%2F%2Fa.test%2Fx%3Fb%3D1%26c%3D%C3%A9");
        assert_eq!(address_at("https://s.test/web/*/", url), "https://s.test/web/*/https://a.test/x?b=1&c=é");
    }

    #[test]
    fn opening_to_a_level_closes_the_folders_below_it() {
        let urls = ["https://a.test/", "https://a.test/b/c/d/page", "https://z.test/b/page"];
        let tree = url_tree::Tree::<()>::new(urls.iter().copied().enumerate(), |(), _| {});
        let lines = tree.lines(&|_, _| true, &|_, _| std::cmp::Ordering::Equal);
        let site = &lines.first().expect("a site").key;
        let closed = |levels| closed_below(&lines, site, levels).len();
        assert_eq!([closed(0), closed(1), closed(2), closed(4)], [4, 3, 2, 0], "of that site alone");
    }

    #[test]
    fn many_pages_are_asked_about_before_they_open() {
        let mut shell = Shell::default();
        let ctx = Context::default();
        let urls = |n: usize| (0..n).map(|i| format!("https://a.test/{i}")).collect::<Vec<_>>();
        shell.open_pages(&ctx, urls(ASK_FROM - 1));
        assert!(shell.url_menu.question.is_none());
        shell.open_pages(&ctx, urls(MAX_TABS + 5));
        assert!(matches!(&shell.url_menu.question, Some(Question::Open(u)) if u.len() == MAX_TABS));
    }

    #[test]
    fn a_servers_address_is_looked_up_without_the_network_when_it_is_given() {
        assert_eq!(address_of("127.0.0.1").as_deref(), Ok("https://www.bing.com/search?q=ip:127.0.0.1"));
    }
}
