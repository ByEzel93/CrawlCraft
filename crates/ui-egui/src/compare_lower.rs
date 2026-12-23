//! The lower window in Compare mode: each tab shows the selected page as one of the two crawls has
//! it, links that only one of them has, or both pages next to each other.

use crawlcraft_core::{Analysis, FilterId, PageRecord, TabId};
use crawlcraft_engine::crawl_comparison::Side;
use crawlcraft_engine::reports::Table;
use crawlcraft_engine::{LinkRow, LinkTable, LinkView, links};
use egui::Ui;

use crate::i18n::tr;
use crate::link_panes::combo;
use crate::widgets::dropdown_item;
use crate::{DetailTab, Shell, compare};

/// Which crawl's page a lower tab shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Seen {
    /// The crawl the main table shows.
    #[default]
    Auto,
    Current,
    Previous,
    /// The current crawl's links that the previous one doesn't have.
    Added,
    /// The previous crawl's links that the current one doesn't have.
    Removed,
    /// Both pages.
    Both,
}

impl Seen {
    pub fn label(self) -> &'static str {
        match self {
            Seen::Auto => "Auto",
            Seen::Current => "Current",
            Seen::Previous => "Previous",
            Seen::Added => "Added",
            Seen::Removed => "Removed",
            Seen::Both => "Compare",
        }
    }

    fn hint(self) -> &'static str {
        match self {
            Seen::Auto => "As the crawl shown in the main table has it",
            Seen::Current => "As the current crawl has it",
            Seen::Previous => "As the previous crawl has it",
            Seen::Added => "Links only the current crawl has",
            Seen::Removed => "Links only the previous crawl has",
            Seen::Both => "Both crawls side by side",
        }
    }

    /// Whether it is the previous crawl's page; `None` when the main table decides.
    fn previous(self) -> Option<bool> {
        match self {
            Seen::Auto | Seen::Both => None,
            Seen::Current | Seen::Added => Some(false),
            Seen::Previous | Seen::Removed => Some(true),
        }
    }

    /// Whether only the links one crawl has are shown.
    pub fn moved(self) -> bool {
        matches!(self, Seen::Added | Seen::Removed)
    }
}

/// What a tab can show.
fn choices(tab: DetailTab) -> &'static [Seen] {
    match tab {
        // Its table has a column for each crawl.
        DetailTab::UrlDetails => &[],
        DetailTab::Inlinks | DetailTab::Outlinks | DetailTab::Resources => &[Seen::Auto, Seen::Current, Seen::Previous, Seen::Added, Seen::Removed],
        DetailTab::ViewSource | DetailTab::RenderedPage => &[Seen::Auto, Seen::Current, Seen::Previous, Seen::Both],
        _ => &[Seen::Auto, Seen::Current, Seen::Previous],
    }
}

/// Whether the open tab has something to choose now.
pub fn has_choices(shell: &Shell) -> bool {
    shell.compare.comparison().is_some() && !choices(shell.detail_tab).is_empty()
}

/// What a lower tab shows; `Auto` when no crawls are compared.
pub fn seen(shell: &Shell, tab: DetailTab) -> Seen {
    if shell.compare.comparison().is_none() { Seen::Auto } else { shell.compare.lower.get(&tab).copied().unwrap_or_default() }
}

/// The list that chooses the crawl.
pub fn toolbar(shell: &mut Shell, ui: &mut Ui) {
    if !has_choices(shell) {
        return;
    }
    let tab = shell.detail_tab;
    let now = seen(shell, tab);
    combo(ui, "Comparison:", &tr(now.label()), 92.0, |ui| {
        for &s in choices(tab) {
            if dropdown_item(ui, s == now, &tr(s.label()), None).on_hover_text(tr(s.hint())).clicked() && s != now {
                shell.compare.lower.insert(tab, s);
                shell.detail_selection.clear();
            }
        }
    });
    ui.add_space(2.0);
}

/// The crawl the open tab shows, for the line under its table.
pub fn showing(shell: &Shell) -> Option<&'static str> {
    let main = shell.compare.shown()?;
    let label = match seen(shell, shell.detail_tab) {
        Seen::Auto if main.previous() => Seen::Previous.label(),
        Seen::Auto => Seen::Current.label(),
        s => s.label(),
    };
    has_choices(shell).then_some(label)
}

/// The address a page of the crawl in the window has in the other one.
fn elsewhere(shell: &Shell, url: &str, previous: bool) -> Option<String> {
    let place = shell.session.with_data(|d| d.index.get(url).copied())?;
    shell.compare.comparison()?.other(place, previous).map(|r| r.address.clone())
}

/// Draws the lower window with the crawl its tab asks for in the window's place, and the selected
/// pages by their addresses there.
pub fn with_crawl(shell: &mut Shell, draw: impl FnOnce(&mut Shell)) {
    let Some(main) = shell.compare.shown().map(|s| s.previous()) else { return draw(shell) };
    let wanted = seen(shell, shell.detail_tab).previous().unwrap_or(main);
    let urls = shell.selected_urls();
    if wanted == main || urls.is_empty() {
        return draw(shell);
    }
    let there: Vec<String> = urls.iter().filter_map(|u| elsewhere(shell, u, main)).collect();
    let focus = shell.selected_url.as_ref().and_then(|u| elsewhere(shell, u, main)).or_else(|| there.first().cloned());
    let was = (std::mem::replace(&mut shell.selected_url, focus.clone()), shell.selection.clone(), shell.anchor_url.clone());
    shell.lower_urls = Some(there);
    compare::swap(shell);
    draw(shell);
    shell.lower_urls = None;
    if shell.compare.comparison().is_none() {
        // Something in it left the mode: the window has its own crawl again.
        return;
    }
    // Another page can have been picked in it.
    let picked = shell.selected_url.clone().filter(|u| Some(u) != focus.as_ref()).and_then(|u| elsewhere(shell, &u, wanted));
    compare::swap(shell);
    match picked {
        Some(url) => shell.select_url(&url),
        None => (shell.selected_url, shell.selection, shell.anchor_url) = was,
    }
}

/// Runs `act` with one of the two crawls in the window's place.
pub fn in_crawl(shell: &mut Shell, previous: bool, act: impl FnOnce(&mut Shell)) {
    let turned = shell.compare.shown().is_some_and(|s| s.previous() != previous);
    if turned {
        compare::swap(shell);
    }
    act(shell);
    if turned {
        compare::swap(shell);
    }
}

/// Why a lower tab has no page to show.
pub fn no_page(shell: &Shell) -> String {
    tr(if shell.lower_urls.is_some() { "The selected URL isn't in this crawl" } else { "No URL selected" })
}

/// The selected page in the current crawl and in the previous one, with what each knows about it.
pub fn both(shell: &Shell) -> [Option<(&Side, &PageRecord)>; 2] {
    let found = shell.compare.comparison().zip(shell.compare.shown()).and_then(|(c, shown)| {
        let url = shell.selected_url.as_ref()?;
        let place = shell.session.with_data(|d| d.index.get(url).copied())?;
        let (here, there) = if shown.previous() { (&c.previous, &c.current) } else { (&c.current, &c.previous) };
        let mut two = [here.records.get(place).map(|r| (here, r)), c.other(place, shown.previous()).map(|r| (there, r))];
        if shown.previous() {
            two.reverse();
        }
        Some(two)
    });
    found.unwrap_or([None, None])
}

/// The columns of URL Details while two crawls are compared.
pub const DETAILS: [&str; 3] = ["Name", "Current Value", "Previous Value"];

/// The selected page's values in both crawls. A column only one of them has is empty in the other.
pub fn details(shell: &Shell) -> Vec<Vec<String>> {
    let values = |a: &Analysis, r: &PageRecord| -> Vec<(String, String)> {
        let robots = r.robots_line.is_some().then_some(crawlcraft_core::Column::RobotsLine);
        let columns = TabId::Internal.columns_in(FilterId::All, a).into_iter().chain(robots);
        columns.map(|c| (tr(&c.header_in(a)), crate::i18n::cell(c, c.value(r, a)))).collect()
    };
    let [now, before] = both(shell).map(|side| side.map(|(s, r)| values(&s.analysis, r)).unwrap_or_default());
    let mut rows: Vec<Vec<String>> = now.into_iter().map(|(name, value)| vec![name, value, String::new()]).collect();
    for (name, value) in before {
        match rows.iter_mut().find(|r| r.first() == Some(&name)) {
            Some(row) => {
                if let Some(cell) = row.get_mut(2) {
                    *cell = value;
                }
            }
            None => rows.push(vec![name, String::new(), value]),
        }
    }
    rows
}

/// The links only one crawl has, when the tab of `table` shows those: at most `limit`.
pub fn moved(shell: &Shell, table: LinkTable, urls: &[String], view: &LinkView, limit: usize) -> Option<Vec<LinkRow>> {
    let seen = seen(shell, shell.detail_tab);
    let (c, other) = (shell.compare.comparison()?, shell.compare.other()?);
    let previous = seen.previous().filter(|_| seen.moved())?;
    let there: Vec<String> = urls.iter().filter_map(|u| elsewhere(shell, u, previous)).collect();
    // The previous crawl's URLs as the mapping makes them.
    let name = |is_previous: bool| move |url: &str| if is_previous { c.mapped(url) } else { url.to_string() };
    Some(shell.session.with_data(|here| {
        other.with_data(|d| {
            links::only_in(links::Of { d: here, urls, name: &name(previous) }, links::Of { d, urls: &there, name: &name(!previous) }, table, view, limit)
        })
    }))
}

/// Exports what only a comparison shows. False when the tab shows one crawl's own table.
pub fn export(shell: &mut Shell, urls: &[String]) -> bool {
    let tab = shell.detail_tab;
    let (id, table) = if tab == DetailTab::UrlDetails && shell.compare.comparison().is_some() {
        ("url_details", Table { headers: DETAILS.map(String::from).to_vec(), rows: details(shell) })
    } else if let Some(table) = crate::details::link_table(tab)
        && let Some(rows) = moved(shell, table, urls, &shell.links.view(table), usize::MAX)
    {
        (table.id(), links::listed(table, &rows))
    } else {
        return false;
    };
    let path = shell.table_path(id);
    shell.run(crawlcraft_engine::Command::ExportTable { table, path });
    true
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::compare::tests::crawl;
    use crawlcraft_core::changes::CompareOptions;
    use crawlcraft_core::config::UrlRewrite;
    use crawlcraft_engine::Command;

    /// A window with two compared crawls, the previous one with its pages under /old/.
    pub(crate) fn compared(name: &str) -> (Shell, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("crawlcraft-lower-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("folder");
        // Port 1 answers nobody.
        let new = crawl(&dir, "new", "http://127.0.0.1:1/new/stays\nhttp://127.0.0.1:1/new/other\nhttp://127.0.0.1:1/new/fresh");
        let old = crawl(&dir, "old", "http://127.0.0.1:1/old/stays\nhttp://127.0.0.1:1/old/other");
        let mut shell = Shell::default();
        let mapping = UrlRewrite { replace: vec![("/old/".into(), "/new/".into())], ..UrlRewrite::default() };
        compare::compare_now(&mut shell, new, old, CompareOptions { mapping, ..CompareOptions::default() });
        (shell, dir)
    }

    fn drawn(shell: &mut Shell) -> (Option<String>, Vec<String>, bool) {
        let mut got = None;
        with_crawl(shell, |shell| {
            let found = shell.selected_url.as_ref().is_some_and(|u| shell.session.with_data(|d| d.index.contains_key(u)));
            got = Some((shell.selected_url.clone(), shell.selected_urls(), found));
        });
        got.expect("drawn")
    }

    #[test]
    fn a_lower_tab_shows_the_selected_page_in_the_crawl_chosen_for_it() {
        let (mut shell, dir) = compared("page");
        let (new, old) = ("http://127.0.0.1:1/new/stays".to_string(), "http://127.0.0.1:1/old/stays".to_string());
        shell.select_url(&new);
        shell.detail_tab = DetailTab::HttpHeaders;
        assert_eq!(drawn(&mut shell), (Some(new.clone()), vec![new.clone()], true), "as the main table");
        shell.compare.lower.insert(DetailTab::HttpHeaders, Seen::Previous);
        assert_eq!(drawn(&mut shell), (Some(old.clone()), vec![old.clone()], true));
        assert_eq!((shell.selected_url.clone(), shell.selected_urls()), (Some(new.clone()), vec![new.clone()]), "the main table keeps its own");
        assert_eq!(both(&shell).map(|p| p.map(|(_, r)| r.address.clone())), [Some(new.clone()), Some(old)]);
        assert!(details(&shell).iter().all(|r| r.len() == DETAILS.len()));

        shell.detail_tab = DetailTab::Cookies;
        assert_eq!(drawn(&mut shell).0, Some(new.clone()), "each tab has a choice of its own");

        shell.detail_tab = DetailTab::HttpHeaders;
        shell.select_url("http://127.0.0.1:1/new/fresh");
        assert_eq!(drawn(&mut shell), (None, Vec::new(), false), "it isn't in the previous crawl");

        // A page picked in the lower window is picked in the main table, by its address there.
        shell.select_url(&new);
        with_crawl(&mut shell, |shell| shell.select_url("http://127.0.0.1:1/old/other"));
        assert_eq!(shell.selected_url.as_deref(), Some("http://127.0.0.1:1/new/other"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn leaving_the_mode_from_the_lower_window_brings_the_own_crawl_back() {
        let (mut shell, dir) = compared("leave");
        shell.select_url("http://127.0.0.1:1/new/stays");
        shell.detail_tab = DetailTab::HttpHeaders;
        shell.compare.lower.insert(DetailTab::HttpHeaders, Seen::Previous);
        with_crawl(&mut shell, |shell| shell.run(Command::OpenCrawl(dir.join("new.crawlcraft"))));
        assert!(!shell.compare.on && shell.lower_urls.is_none());
        assert_eq!(shell.session.progress().total, 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn every_tab_draws_with_each_of_its_choices() {
        let (mut shell, dir) = compared("draw");
        shell.select_url("http://127.0.0.1:1/new/stays");
        let ctx = egui::Context::default();
        for tab in DetailTab::ALL {
            for &seen in choices(tab).iter().chain(std::iter::once(&Seen::Auto)) {
                shell.detail_tab = tab;
                shell.compare.lower.insert(tab, seen);
                for _ in 0..2 {
                    let size = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 400.0));
                    let input = egui::RawInput { screen_rect: Some(size), ..Default::default() };
                    ctx.run_ui(input, |ui| crate::details::show(&mut shell, ui)).textures_delta.clear();
                }
                assert_eq!(shell.selected_url.as_deref(), Some("http://127.0.0.1:1/new/stays"), "{tab:?} {seen:?}");
                assert_eq!(shell.session.progress().total, 3, "{tab:?} {seen:?}: the current crawl is back");
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
