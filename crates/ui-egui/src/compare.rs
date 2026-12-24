//! Compare mode: two saved crawls next to each other. The top bar picks them, the overview shows both
//! crawls' numbers, and the tables show the crawl the kind of URLs chosen belongs to: the current
//! one, or the previous one for those only it has. What is compared is in the engine's `crawl_comparison`.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Duration;

use crawlcraft_core::changes::{CompareOptions, When};
use crawlcraft_core::{FilterId, TabId};
use crawlcraft_engine::crawl_comparison::{self, Comparison, Move, Shown, Side};
use crawlcraft_engine::library::{self, Compared, Entry, OpenHold};
use crawlcraft_engine::{Command, Session};
use egui::{Align2, Color32, Sense, Ui, pos2, vec2};

use crate::Shell;
use crate::compare_window::ComparePage;
use crate::i18n::{tr, tr_args};
use crate::theme::Theme;
use crate::widgets::{BarColors, Glyph, bar_button, elide_in, text_width};

/// Which of the two crawls something is about; also its place among them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Current,
    Previous,
}

/// A saved crawl picked to be compared.
#[derive(Clone, Debug, PartialEq)]
struct Pick {
    path: PathBuf,
    /// The library folder it is in, and its id there.
    kept: Option<(PathBuf, String)>,
    name: String,
    entry: Option<Entry>,
}

impl Pick {
    fn from_library(id: &str) -> Option<Pick> {
        let list = crate::crawls::listed();
        let (_, e) = list.crawls.into_iter().find(|(i, _)| i == id)?;
        Some(Pick { path: library::file(&list.dir, id), kept: Some((list.dir, id.into())), name: e.name.clone(), entry: Some(e) })
    }

    fn from_file(path: PathBuf) -> Pick {
        let name = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        Pick { path, kept: None, name, entry: None }
    }

    /// What the pointer over its button says.
    fn hint(&self) -> String {
        let Some(e) = &self.entry else { return self.path.display().to_string() };
        let lines = [
            ("Name", self.name.clone()),
            ("URL", e.start.clone().unwrap_or_default()),
            ("URLs", e.urls.to_string()),
            ("% Complete", e.percent.map(crate::overview::percent).unwrap_or_default()),
            ("Modified", e.saved_at.clone()),
        ];
        lines.iter().map(|(label, v)| format!("{}: {v}", tr(label))).collect::<Vec<_>>().join("\n")
    }
}

/// Two crawls opened and compared.
struct Loaded {
    /// The current crawl and the previous one.
    sessions: [Session; 2],
    comparison: Comparison,
    holds: Vec<OpenHold>,
    /// Where the two are kept, when that is a library: its folder and their ids.
    kept: [Option<(PathBuf, String)>; 2],
}

struct Found {
    comparison: Comparison,
    /// The crawl of the two that isn't in the window's session now.
    other: Session,
    /// The window's own session, which comes back when Compare mode is left.
    own: Session,
    /// Keep another window's retention purge from deleting the two crawls.
    _holds: Vec<OpenHold>,
}

#[derive(Default)]
pub struct Compare {
    pub on: bool,
    picks: [Option<Pick>; 2],
    found: Option<Found>,
    /// Which of a filter's URLs the tables list.
    shown: Shown,
    /// What the lower tabs show, where that isn't up to the main table.
    pub(crate) lower: std::collections::HashMap<crate::DetailTab, crate::compare_lower::Seen>,
    working: Option<Receiver<Result<Loaded, String>>>,
}

impl Compare {
    /// The kind of URLs listed, once two crawls are compared.
    pub fn shown(&self) -> Option<Shown> {
        self.found.as_ref().map(|_| self.shown)
    }

    pub fn comparison(&self) -> Option<&Comparison> {
        self.found.as_ref().map(|f| &f.comparison)
    }

    /// The crawl of the two that isn't in the window now.
    pub fn other(&self) -> Option<&Session> {
        self.found.as_ref().map(|f| &f.other)
    }

    /// The window's own session, while a compared crawl stands in its place.
    pub fn own(&mut self) -> Option<&mut Session> {
        self.found.as_mut().map(|f| &mut f.own)
    }

    /// How many URLs of a filter the tables list.
    pub fn count(&self, tab: TabId, filter: FilterId) -> Option<usize> {
        self.comparison()?.line(tab, filter, self.shown.previous()).map(|l| l.count(self.shown))
    }

    /// Where the records to list are, when only those that moved in or out of the filter are.
    pub fn places(&self, tab: TabId, filter: FilterId) -> Option<HashSet<usize>> {
        let Shown::Moved(how) = self.shown else { return None };
        let c = self.comparison()?;
        Some(c.line(tab, filter, self.shown.previous()).map(|l| c.places(l, how)).unwrap_or_default())
    }

    /// The progress box: how full it is, and what it says.
    pub fn progress(&self) -> (f32, String) {
        match (&self.working, &self.found) {
            (Some(_), _) => (0.0, tr("Comparing...")),
            (None, Some(_)) => (1.0, tr("Compared")),
            (None, None) => (0.0, tr("Compare")),
        }
    }
}

/// What the pointer over a kind says.
pub fn hint(shown: Shown) -> &'static str {
    match shown {
        Shown::Current => "The URLs in the current crawl",
        Shown::Previous => "The URLs in the previous crawl",
        Shown::Moved(Move::Added) => "In both crawls, and only now in the filter",
        Shown::Moved(Move::New) => "In the filter now, and not in the previous crawl",
        Shown::Moved(Move::Removed) => "In both crawls, and no longer in the filter",
        Shown::Moved(Move::Missing) => "In the filter before, and not in the current crawl",
    }
}

/// Mode › Compare: the crawl shown is saved and closed. False when it couldn't be saved; it stays then.
pub fn enter(shell: &mut Shell) -> bool {
    if shell.compare.on {
        return true;
    }
    if shell.session.progress().total > 0 && !crate::crawls::close(shell) {
        return false;
    }
    shell.list_dialog = None;
    shell.show_config = false;
    shell.compare = Compare { on: true, ..Compare::default() };
    shell.message = Some((format!("{}: {}", tr("Mode"), tr("Compare")), false));
    true
}

/// Leaves Compare mode with the window's own session in place again.
pub fn leave(shell: &mut Shell) {
    clear(shell);
    shell.compare = Compare::default();
    shell.compare_window = None;
    if shell.tab == TabId::ChangeDetection {
        shell.tab = TabId::Internal;
    }
    shell.library.window.picking = None;
}

/// Closes the two crawls and forgets which they were; the mode stays.
fn clear(shell: &mut Shell) {
    let was = std::mem::replace(&mut shell.compare, Compare { on: true, ..Compare::default() });
    if let Some(f) = was.found {
        shell.session = f.own;
        shell.site_view.forget();
        shell.config_draft = shell.session.config();
        // Filters of the crawls' own custom searches and extractors.
        shell.filters.clear();
        shell.overview_selected = None;
        shell.forget_picks();
    }
}

/// Whether a command may run in Compare mode. One that opens or starts a crawl leaves the mode;
/// of the others only those that write files or change the library can do something here.
pub fn lets(shell: &mut Shell, cmd: &Command) -> bool {
    let id = cmd.id();
    match cmd {
        Command::OpenCrawl(_)
        | Command::LibraryOpen { .. }
        | Command::Start(_)
        | Command::StartList(_)
        | Command::StartSitemapList(_)
        | Command::OpenSerp(_)
        | Command::AskApis(_)
        | Command::AskApisSitemap(_) => {
            leave(shell);
            true
        }
        Command::Clear => {
            clear(shell);
            shell.message = Some((tr("Cleared"), false));
            false
        }
        _ if id.starts_with("export.") || id.starts_with("library.") => true,
        _ => {
            refuse(shell);
            false
        }
    }
}

/// Says that something can't be changed in this mode.
pub fn refuse(shell: &mut Shell) {
    shell.message = Some((tr("Not available in Compare mode"), true));
}

/// The crawls chosen in File › Crawls: one goes where it was asked for, of two the later saved is
/// the current one.
pub fn chosen(shell: &mut Shell, ids: &[String]) {
    let slot = shell.library.window.picking.take().unwrap_or(Slot::Current);
    let mut picks: Vec<Pick> = ids.iter().filter_map(|id| Pick::from_library(id)).collect();
    picks.sort_by(|a, b| saved(b).cmp(&saved(a)));
    match <[Pick; 2]>::try_from(picks) {
        Ok(two) => shell.compare.picks = two.map(Some),
        Err(one) => {
            if let Some(p) = shell.compare.picks.get_mut(slot as usize) {
                *p = one.into_iter().next();
            }
        }
    }
}

fn saved(p: &Pick) -> Option<&str> {
    p.entry.as_ref().map(|e| e.saved_at.as_str())
}

/// Compares two crawls of the library: what is shown is saved and closed for it.
pub fn compare_saved(shell: &mut Shell, ids: &[String], ctx: &egui::Context) {
    if enter(shell) {
        chosen(shell, ids);
        start(shell, ctx);
    }
}

/// Compares the two crawls of a kept comparison again, with the settings it was kept with.
pub fn open_kept(shell: &mut Shell, compared: Compared, ctx: &egui::Context) {
    let picks = [&compared.current, &compared.previous].map(|id| Pick::from_library(id));
    if picks.contains(&None) {
        shell.message = Some((tr("One of the two crawls compared isn't in the library any more."), true));
    } else if enter(shell) {
        shell.compare.picks = picks;
        use_options(shell, compared.options);
        start(shell, ctx);
    }
}

/// Compares the crawls saved in two files, with the settings open at `page` if one is given.
pub fn open(shell: &mut Shell, current: PathBuf, previous: PathBuf, page: Option<ComparePage>, ctx: &egui::Context) {
    if enter(shell) {
        shell.compare.picks = [current, previous].map(|p| Some(Pick::from_file(p)));
        start(shell, ctx);
        if let Some(page) = page {
            crate::compare_window::open(shell, page);
        }
    }
}

/// Opens and compares the two crawls picked, on a thread of their own: large ones take a while.
fn start(shell: &mut Shell, ctx: &egui::Context) {
    let [Some(current), Some(previous)] = shell.compare.picks.clone() else { return };
    let (send, receive) = std::sync::mpsc::channel();
    let (ctx, options) = (ctx.clone(), shell.app.compare.clone());
    std::thread::spawn(move || {
        let _ = send.send(load(&current, &previous, options));
        ctx.request_repaint();
    });
    shell.compare.working = Some(receive);
    shell.message = None;
}

fn load(current: &Pick, previous: &Pick, options: CompareOptions) -> Result<Loaded, String> {
    let holds = [current, previous].iter().filter_map(|p| p.kept.as_ref()).filter_map(|(dir, id)| library::hold_open(dir, id)).collect();
    let mut sessions = crawl_comparison::open_two(&current.path, &previous.path)?;
    let [a, b] = sessions.each_mut().map(Side::of);
    let comparison = Comparison::new(a, b, options)?;
    for (session, when) in sessions.iter_mut().zip(When::BOTH) {
        session.show_changes(comparison.shown_changes(when));
    }
    let kept = [current, previous].map(|p| p.kept.clone());
    Ok(Loaded { sessions, comparison, holds, kept })
}

/// Each frame: shows the comparison once it is made.
pub fn tick(shell: &mut Shell, ctx: &egui::Context) {
    if shell.tab == TabId::ChangeDetection
        && let Some(shown @ Shown::Moved(_)) = shell.compare.shown()
    {
        turn(shell, if shown.previous() { Shown::Previous } else { Shown::Current });
    }
    let Some(working) = &shell.compare.working else { return };
    let made = match working.try_recv() {
        Ok(made) => made,
        Err(TryRecvError::Empty) => {
            ctx.request_repaint_after(Duration::from_millis(250));
            return;
        }
        Err(TryRecvError::Disconnected) => Err("The crawls couldn't be compared".into()),
    };
    shell.compare.working = None;
    match made {
        Ok(l) => put(shell, l),
        Err(e) => shell.message = Some((e, true)),
    }
}

fn put(shell: &mut Shell, l: Loaded) {
    // An earlier comparison goes, with its crawls; what was picked stays.
    let (picks, lower) = (std::mem::take(&mut shell.compare.picks), std::mem::take(&mut shell.compare.lower));
    clear(shell);
    let [current, other] = l.sessions;
    let own = std::mem::replace(&mut shell.session, current);
    (shell.compare.picks, shell.compare.lower) = (picks, lower);
    shell.compare.found = Some(Found { comparison: l.comparison, other, own, _holds: l.holds });
    shell.site_view.forget();
    keep(shell, &l.kept);
    shell.forget_picks();
    shell.library.window.open = false;
}

/// The current crawl and the previous one, when two are compared.
pub fn crawls(shell: &Shell) -> Option<[&Session; 2]> {
    let f = shell.compare.found.as_ref()?;
    Some(if shell.compare.shown.previous() { [&f.other, &shell.session] } else { [&shell.session, &f.other] })
}

/// Puts the other of the two crawls in the window. Whoever does it has to put it back.
pub(crate) fn swap(shell: &mut Shell) {
    if let Some(f) = &mut shell.compare.found {
        std::mem::swap(&mut shell.session, &mut f.other);
    }
}

/// Lists another kind of URLs. The tables then show the crawl that has them.
pub fn turn(shell: &mut Shell, shown: Shown) {
    let before = std::mem::replace(&mut shell.compare.shown, shown);
    let Some(f) = shell.compare.found.as_mut().filter(|_| before.previous() != shown.previous()) else { return };
    std::mem::swap(&mut shell.session, &mut f.other);
    // A custom search can have another place in the other crawl, or not be in it.
    for (tab, filter) in &mut shell.filters {
        *filter = f.comparison.line(*tab, *filter, before.previous()).and_then(|l| l.filter(shown.previous())).unwrap_or(FilterId::All);
    }
    shell.overview_selected = Some((shell.tab, shell.filter()));
    shell.forget_graphs();
    if shell.selected_url.as_ref().is_some_and(|u| !shell.session.with_data(|d| d.index.contains_key(u))) {
        shell.forget_picks();
    }
}

/// Shows one kind of URLs of line `line` of the comparison, unless that crawl has no such filter.
pub fn show(shell: &mut Shell, line: usize, shown: Shown) {
    let target = shell.compare.comparison().and_then(|c| c.lines.get(line)).and_then(|l| Some((l.tab, l.filter(shown.previous())?)));
    if let Some((tab, filter)) = target {
        turn(shell, if tab == TabId::ChangeDetection && matches!(shown, Shown::Moved(_)) { Shown::Current } else { shown });
        shell.select(tab, filter);
        shell.overview_selected = Some((tab, filter));
    }
}

// The top bar's widths, as the original has them.
const PICK_W: f32 = 210.0;
const GAP: f32 = 20.0;
const COMPARE_W: f32 = 110.0;
const ICON_W: f32 = 36.0;

/// The top bar's part of this mode, up to `right`.
pub fn bar(shell: &mut Shell, ui: &mut Ui, right: f32) {
    let names = [format!("{}:", tr("Current")), format!("{}:", tr("Previous"))];
    let font = Theme::font(14.0);
    let labels: f32 = names.iter().map(|n| text_width(ui.painter(), n, &font) + 5.0).sum();
    let compare = tr("Compare");
    let compare_w = COMPARE_W.max(text_width(ui.painter(), &compare, &Theme::font(Theme::FONT_TOOLBAR)) + 32.0);
    // A narrow window takes from the two buttons.
    let rest = labels + 3.0 * GAP + compare_w + 4.0 + 2.0 * ICON_W;
    let pick_w = ((right - ui.cursor().left() - rest) / 2.0).clamp(70.0, PICK_W);
    let idle = shell.compare.working.is_none();
    for (slot, name) in [Slot::Current, Slot::Previous].into_iter().zip(&names) {
        let (r, _) = ui.allocate_exact_size(vec2(text_width(ui.painter(), name, &font) + 5.0, Theme::TOOLBAR_CONTROL_HEIGHT), Sense::hover());
        ui.painter().text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, name, font.clone(), Color32::WHITE);
        if pick_button(ui, shell.compare.picks.get(slot as usize).and_then(Option::as_ref), name, pick_w, idle) {
            shell.library.window.pick(slot);
        }
        ui.add_space(GAP);
    }
    let ready = idle && shell.compare.picks.iter().all(Option::is_some);
    let grey = |on: bool| BarColors {
        fill: if on { Theme::c().toolbar_control } else { Theme::c().toolbar_disabled },
        hover: Theme::c().toolbar_control_hover,
        text: if on { Color32::WHITE } else { Theme::c().toolbar_disabled_text },
    };
    let green = BarColors { fill: Theme::accent(), hover: Theme::accent_light(), text: Color32::WHITE };
    if bar_button(ui, &compare, compare_w, if ready { green } else { grey(false) }, Some(Glyph::Play), ready).clicked() {
        start(shell, &ui.ctx().clone());
    }
    ui.add_space(4.0);
    if icon(ui, Glyph::Exchange, "Exchange the current and previous crawls", grey(idle), idle) {
        shell.compare.picks.reverse();
    }
    ui.add_space(GAP);
    if icon(ui, Glyph::Gear, "Compare settings", grey(idle), idle) {
        crate::compare_window::open(shell, Default::default());
    }
}

/// A button of the top bar with only a glyph; returns whether it was clicked.
fn icon(ui: &mut Ui, g: Glyph, name: &str, colors: BarColors, enabled: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(ICON_W, Theme::TOOLBAR_CONTROL_HEIGHT), if enabled { Sense::click() } else { Sense::hover() });
    ui.painter().rect_filled(rect, Theme::radius(), if enabled && resp.hovered() { colors.hover } else { colors.fill });
    crate::widgets::glyph(ui.painter(), g, rect.center(), colors.text);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, tr(name)));
    resp.on_hover_text(tr(name)).clicked()
}

/// The button that picks one of the crawls: "Select Crawl", or when it was saved and its name.
fn pick_button(ui: &mut Ui, pick: Option<&Pick>, slot: &str, width: f32, enabled: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, Theme::TOOLBAR_CONTROL_HEIGHT), if enabled { Sense::click() } else { Sense::hover() });
    let fill = if enabled && resp.hovered() { Theme::c().toolbar_control_hover } else { Theme::c().toolbar_control };
    let text = if enabled { Color32::WHITE } else { Theme::c().toolbar_disabled_text };
    let p = ui.painter().with_clip_rect(rect);
    p.rect_filled(rect, Theme::radius(), fill);
    let line = |y: f32, s: &str, size: f32| {
        let font = Theme::font(size);
        p.text(pos2(rect.center().x, y), Align2::CENTER_CENTER, elide_in(&p, s.into(), rect.width() - 12.0, &font), font, text);
    };
    let label = match pick {
        None => tr("Select Crawl"),
        Some(c) => c.name.clone(),
    };
    match pick.and_then(saved) {
        Some(at) => {
            line(rect.center().y - 7.5, at, 11.5);
            line(rect.center().y + 7.5, &label, 11.5);
        }
        None => line(rect.center().y, &label, Theme::FONT_TOOLBAR),
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, format!("{slot} {label}")));
    let resp = match pick {
        Some(c) => resp.on_hover_text(c.hint()),
        None => resp,
    };
    resp.clicked()
}

/// "Showing: Added", under the main table, and whether the previous crawl's URLs were changed to find them.
pub fn footer(shell: &Shell) -> Option<String> {
    let showing = tr_args("Showing: {0}", &[&tr(shell.compare.shown()?.label())]);
    let mapped = shell.compare.comparison()?.options.mapping != Default::default();
    Some(if mapped { format!("{showing}   {}", tr("The previous crawl's URLs were mapped")) } else { showing })
}

/// Puts other settings to use: they are kept, and the two crawls shown are compared again.
pub fn set_options(shell: &mut Shell, options: CompareOptions, ctx: &egui::Context) {
    // One still being made has the old settings.
    if use_options(shell, options) && (shell.compare.found.is_some() || shell.compare.working.is_some()) {
        start(shell, ctx);
    }
}

/// Keeps the settings with the app's own. False when they are the ones already in use.
fn use_options(shell: &mut Shell, options: CompareOptions) -> bool {
    if shell.app.compare == options {
        return false;
    }
    shell.app.compare = options;
    if let Err(e) = shell.app.save() {
        shell.message = Some((format!("{} {e}", tr("The settings couldn't be saved:")), true));
    }
    true
}

/// Keeps the comparison just made in the library its two crawls are in, to be opened again.
fn keep(shell: &mut Shell, kept: &[Option<(PathBuf, String)>; 2]) {
    let [Some((dir, current)), Some((there, previous))] = kept else { return };
    let Some(c) = shell.compare.found.as_ref().filter(|_| dir == there) else { return };
    let compared = Compared { current: current.clone(), previous: previous.clone(), options: c.comparison.options.clone() };
    if let Err(e) = library::keep_comparison(dir, compared) {
        shell.message = Some((e, true));
    }
    crate::crawls::changed();
}

/// Why a filter of the Change Detection tab lists nothing, when it isn't because nothing changed.
pub fn why_empty(shell: &Shell, filter: FilterId) -> Option<String> {
    let Some(c) = shell.compare.comparison() else { return Some(tr("Pick two crawls and press Compare.")) };
    let FilterId::Changed(check) = filter else {
        return c.options.checks.is_empty().then(|| tr("Choose what to look for in the Compare settings, the gear at the top."));
    };
    let name = tr(check.label());
    if !c.options.checks.contains(&check) {
        return Some(tr_args("Turn on {0} in the Compare settings, the gear at the top, to fill this filter.", &[&name]));
    }
    c.not_kept(check).map(|when| match when {
        When::Current => tr_args("The current crawl didn't store {0}, so it can't be compared.", &[&name]),
        When::Previous => tr_args("The previous crawl didn't store {0}, so it can't be compared.", &[&name]),
    })
}

/// Compares two files at once, for tests.
#[cfg(test)]
pub(crate) fn compare_now(shell: &mut Shell, current: PathBuf, previous: PathBuf, options: CompareOptions) {
    enter(shell);
    let loaded = load(&Pick::from_file(current), &Pick::from_file(previous), options).expect("compare");
    put(shell, loaded);
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A saved list crawl whose URLs aren't answered: only which URLs it has counts here.
    pub(crate) fn crawl(dir: &std::path::Path, name: &str, urls: &str) -> PathBuf {
        let mut s = Session::default();
        s.dispatch(Command::StartList(urls.into())).expect("start");
        s.wait(|_| {});
        let path = dir.join(format!("{name}.crawlcraft"));
        s.dispatch(Command::SaveCrawl(path.clone())).expect("save");
        path
    }

    fn listed(shell: &mut Shell) -> Vec<String> {
        let rows = shell.visible_rows();
        shell.session.with_data(|d| rows.iter().map(|&i| d.records[i].address.clone()).collect())
    }

    #[test]
    fn a_kind_shows_the_crawl_that_has_its_urls_and_leaving_brings_the_own_session_back() {
        let dir = std::env::temp_dir().join(format!("crawlcraft-compare-mode-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("folder");
        // Port 1 answers nobody.
        let (stays, gone, fresh) = ("http://127.0.0.1:1/stays", "http://127.0.0.1:1/gone", "http://127.0.0.1:1/fresh");
        let new = crawl(&dir, "new", &format!("{stays}\n{fresh}"));
        let old = crawl(&dir, "old", &format!("{gone}\n{stays}"));
        let mut shell = Shell::default();
        let mut own = shell.session.config();
        own.max_urls = 77;
        shell.session.set_config(own);
        enter(&mut shell);
        let loaded = load(&Pick::from_file(new.clone()), &Pick::from_file(old), CompareOptions::default()).expect("compare");
        put(&mut shell, loaded);
        shell.select(TabId::ResponseCodes, FilterId::NoResponse);
        assert_eq!(listed(&mut shell).len(), 2, "the current crawl");
        for (shown, url) in [(Move::New, fresh), (Move::Missing, gone)] {
            turn(&mut shell, Shown::Moved(shown));
            assert_eq!(listed(&mut shell), [url], "{shown:?}");
            assert_eq!(shell.shown_count(TabId::ResponseCodes, FilterId::NoResponse), 1);
        }
        turn(&mut shell, Shown::Previous);
        assert_eq!(listed(&mut shell).len(), 2, "the previous crawl");

        shell.run(Command::Remove(vec![gone.into()]));
        assert_eq!(listed(&mut shell).len(), 2, "a compared crawl isn't changed");
        assert!(shell.message.as_ref().is_some_and(|m| m.1), "and the window says so");

        // As a click on a number of the overview does.
        let line = shell.compare.comparison().and_then(|c| c.lines.iter().position(|l| (l.tab, l.current) == (TabId::Internal, Some(FilterId::All))));
        show(&mut shell, line.expect("the line"), Shown::Moved(Move::New));
        assert_eq!((shell.tab, shell.filter(), listed(&mut shell)), (TabId::Internal, FilterId::All, vec![fresh.to_string()]));

        shell.run(Command::OpenCrawl(new));
        assert!(!shell.compare.on, "opening a crawl leaves the mode");
        assert_eq!(listed(&mut shell).len(), 2);
        enter(&mut shell);
        leave(&mut shell);
        assert_eq!(shell.session.progress().total, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_click_on_a_number_of_the_overview_lists_what_it_counts() {
        let dir = std::env::temp_dir().join(format!("crawlcraft-compare-click-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("folder");
        let (new, old) = (crawl(&dir, "new", "http://127.0.0.1:1/new"), crawl(&dir, "old", "http://127.0.0.1:1/old"));
        let mut shell = Shell::default();
        enter(&mut shell);
        let loaded = load(&Pick::from_file(new), &Pick::from_file(old), CompareOptions::default()).expect("compare");
        put(&mut shell, loaded);
        let ctx = egui::Context::default();
        let size = vec2(1200.0, 1600.0);
        let mut frame = |events: Vec<egui::Event>| {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)), events, ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| crate::overview::show(&mut shell, ui));
            out.textures_delta.clear();
        };
        // Once to open the tab's groups and scroll there, and once more to stand still.
        (0..30).for_each(|_| frame(Vec::new()));
        // The Missing column is the last, left of the scroll bar; its rows are tried one by one.
        for y in (100..780).step_by(20) {
            let pos = pos2(size.x - 40.0, y as f32);
            let button = |pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
            frame(vec![egui::Event::PointerMoved(pos)]);
            frame(vec![button(true)]);
            frame(vec![button(false)]);
        }
        assert_eq!(shell.compare.shown(), Some(Shown::Moved(Move::Missing)));
        shell.select(TabId::Internal, FilterId::All);
        assert_eq!(listed(&mut shell), ["http://127.0.0.1:1/old"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_change_detection_tab_says_why_it_is_empty_and_goes_with_the_mode() {
        use crawlcraft_core::changes::Check;
        let dir = std::env::temp_dir().join(format!("crawlcraft-compare-changes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("folder");
        let [a, b] = ["a", "b"].map(|n| Pick::from_file(crawl(&dir, n, &format!("http://127.0.0.1:1/{n}"))));
        let mut shell = Shell::default();
        assert!(!shell.main_tabs().contains(&TabId::ChangeDetection), "a crawl alone has no such tab");
        enter(&mut shell);
        assert!(shell.main_tabs().contains(&TabId::ChangeDetection));
        let filter = FilterId::Changed(Check::H1);
        assert!(why_empty(&shell, filter).is_some(), "nothing is compared yet");
        let loaded = load(&a, &b, CompareOptions::default()).expect("compare");
        put(&mut shell, loaded);
        assert!(why_empty(&shell, filter).is_some() && why_empty(&shell, FilterId::All).is_some(), "nothing was looked for");
        let loaded = load(&a, &b, CompareOptions { checks: [Check::H1].into(), ..CompareOptions::default() }).expect("compare");
        put(&mut shell, loaded);
        assert_eq!((why_empty(&shell, filter), why_empty(&shell, FilterId::All)), (None, None), "it was, and nothing changed");
        assert!(why_empty(&shell, FilterId::Changed(Check::Content)).is_some());

        turn(&mut shell, Shown::Moved(Move::Missing));
        shell.select(TabId::ChangeDetection, filter);
        tick(&mut shell, &egui::Context::default());
        assert_eq!(shell.compare.shown(), Some(Shown::Previous), "a page that changed didn't come or go");
        leave(&mut shell);
        assert_eq!(shell.tab, TabId::Internal);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_own_settings_come_back() {
        let dir = std::env::temp_dir().join(format!("crawlcraft-compare-own-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("folder");
        let [a, b] = ["a", "b"].map(|n| crawl(&dir, n, &format!("http://127.0.0.1:1/{n}")));
        let mut shell = Shell::default();
        let mut own = shell.session.config();
        own.max_urls = 77;
        shell.session.set_config(own);
        enter(&mut shell);
        let loaded = load(&Pick::from_file(a.clone()), &Pick::from_file(b), CompareOptions::default()).expect("compare");
        put(&mut shell, loaded);
        assert_ne!(shell.session.config().max_urls, 77, "a compared crawl is shown with its own");
        leave(&mut shell);
        assert_eq!(shell.session.config().max_urls, 77);
        assert!(load(&Pick::from_file(a.clone()), &Pick::from_file(a), CompareOptions::default()).is_err(), "a crawl isn't compared with itself");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_comparison_of_two_library_crawls_is_kept_with_its_settings() {
        let (mut shell, dir) = crate::compare_lower::tests::compared("kept");
        let library = dir.join("library");
        keep(&mut shell, &[None, None]);
        assert!(library::everything(&library).is_empty(), "two files aren't in the library");
        let two = ["new", "old"].map(|id| {
            let mut s = Session::default();
            s.open_crawl(&library::file(&dir, id)).expect("open");
            s.save_to_library(&library, id, false).expect("save");
            Some((library.clone(), id.to_string()))
        });
        keep(&mut shell, &two);
        keep(&mut shell, &two);
        let kept: Vec<Compared> = library::everything(&library).into_iter().filter_map(|(_, e)| e.compared).collect();
        let options = shell.compare.comparison().expect("compared").options.clone();
        assert_eq!(kept, [Compared { current: "new".into(), previous: "old".into(), options }]);
        assert!(shell.message.as_ref().is_none_or(|m| !m.1), "{:?}", shell.message);

        // It can't be opened without its crawls, and what is shown stays.
        let gone = Compared { current: "gone".into(), ..kept[0].clone() };
        open_kept(&mut shell, gone, &egui::Context::default());
        assert!(shell.message.as_ref().is_some_and(|m| m.1) && shell.compare.comparison().is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
