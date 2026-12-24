//! Bulk Export › Multi-Export: what to export, where to and how the files are named, then all of it
//! in one go. Choices can be kept as presets, in `export_presets.json` in the settings folder.

use std::collections::BTreeSet;

use crawlcraft_core::config::GoogleService;
use crawlcraft_engine::crawl_overview::Column;
use crawlcraft_engine::export_name::{self, CrawlNames, NameParts};
use crawlcraft_engine::multi::{BULK, MultiExport, OVERVIEW, REPORT, Run, TAB, tab_id};
use crawlcraft_engine::sheet::Format;
use egui::{RichText, Ui};
use serde::{Deserialize, Serialize};

use crate::Shell;
use crate::google_account::SignIn;
use crate::i18n::{tr, tr_args};
use crate::menu::{self, Pick};
use crate::page_icons::Icon;
use crate::pages_dialog::{self, Browse, NamedList, PageRow, card, card_about, choice, field, page_row, path_row, row, switch};
use crate::row_list;
use crate::theme::Theme;
use crate::tick_rows::{Fold, Tick, TickRow, inside, tick_columns};
use crate::widgets::{Glyph, row_icon};

/// What the pages say that the Configure Task dialog has too.
pub(crate) const TABS_INTRO: &str = "The rows of a tab's filter, with its columns. With segments set up, each also gets a file for every segment.";
pub(crate) const OVERVIEW_INTRO: &str = "One row about the crawl, with the numbers ticked here as its columns, in the order they were ticked.";

/// A page of the window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
enum MultiPage {
    #[default]
    Output,
    Tabs,
    Bulk,
    Reports,
    LocalFiles,
    Overview,
    Presets,
}

impl MultiPage {
    const ALL: [MultiPage; 7] =
        [MultiPage::Output, MultiPage::Tabs, MultiPage::Bulk, MultiPage::Reports, MultiPage::LocalFiles, MultiPage::Overview, MultiPage::Presets];

    fn label(self) -> &'static str {
        match self {
            MultiPage::Output => "Output Settings",
            MultiPage::Tabs => "Tabs",
            MultiPage::Bulk => "Bulk Export",
            MultiPage::Reports => "Reports",
            MultiPage::LocalFiles => "Other Files",
            MultiPage::Overview => "Custom Crawl Overview",
            MultiPage::Presets => "Presets",
        }
    }

    fn description(self) -> &'static str {
        match self {
            MultiPage::Output => "Where the exports go and what their files are called.",
            MultiPage::Tabs => TABS_INTRO,
            MultiPage::Bulk => "The links behind a filter, and what the crawl keeps of every page.",
            MultiPage::Reports => "The exports of the Reports menu.",
            MultiPage::LocalFiles => "The sitemaps and the crawl itself.",
            MultiPage::Overview => OVERVIEW_INTRO,
            MultiPage::Presets => "Keep what is chosen in this window under a name, to use it again.",
        }
    }

    /// How many exports this page has chosen.
    fn chosen(self, m: &MultiExport) -> usize {
        match self {
            MultiPage::Tabs => m.tabs.len(),
            MultiPage::Bulk => m.bulk.len(),
            MultiPage::Reports => m.reports.len(),
            MultiPage::LocalFiles => [m.sitemap, m.images_sitemap, m.save_crawl].into_iter().filter(|on| *on).count(),
            MultiPage::Overview => m.overview_columns.len(),
            MultiPage::Output | MultiPage::Presets => 0,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Preset {
    name: String,
    export: MultiExport,
}

const MAX_PRESETS: usize = 100;

/// What is kept between runs: the presets, and the folder used last.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    folder: String,
    presets: Vec<Preset>,
}

impl Kept {
    /// The kept file. One that can't be read is an error, so that it isn't written over.
    fn load() -> Result<Kept, String> {
        let Some(path) = crate::i18n::settings_file("export_presets.json") else { return Ok(Kept::default()) };
        match std::fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text).map_err(|e| e.to_string()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Kept::default()),
            Err(e) => Err(e.to_string()),
        }
    }

    fn save(&self) -> Result<(), String> {
        let path = crate::i18n::settings_file("export_presets.json").ok_or("No home folder to save the settings in.")?;
        crawlcraft_engine::session::write_whole(&path, serde_json::to_string_pretty(self).map_err(|e| e.to_string())?.as_bytes())
    }
}

/// The open window.
pub struct MultiWindow {
    page: MultiPage,
    draft: MultiExport,
    search: String,
    /// `Err` when the kept file can't be read: the presets are then left alone.
    kept: Result<Kept, String>,
    /// The preset picked in the list.
    row: Option<usize>,
    run: Option<Run>,
    google: SignIn,
}

/// The choices the window opens with.
fn blank(shell: &Shell, kept: &Result<Kept, String>) -> MultiExport {
    let folder = kept.as_ref().map(|k| k.folder.clone()).unwrap_or_default();
    let folder = if folder.trim().is_empty() { menu::downloads().display().to_string() } else { folder };
    MultiExport { folder, pattern: shell.app.export_name.clone(), format: shell.app.export_format, ..MultiExport::default() }
}

pub fn open(shell: &mut Shell) {
    let kept = Kept::load();
    let draft = blank(shell, &kept);
    shell.multi =
        Some(MultiWindow { page: MultiPage::default(), draft, search: String::new(), kept, row: None, run: None, google: SignIn::to(GoogleService::Sheets) });
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Done {
    Cancel,
    Export,
}

pub fn show(shell: &mut Shell, ctx: &egui::Context) {
    // Out of the shell while it is drawn, which reads the crawl too.
    let Some(mut w) = shell.multi.take() else { return };
    let before = w.kept.clone();
    let (mut open, mut done) = (true, None);
    let signed_in = w.draft.format != Format::Sheets || crawlcraft_engine::google::signed_in(&shell.session.config(), GoogleService::Sheets);
    pages_dialog::window(tr("Multi-Export"), ctx)
        .id(egui::Id::unique("multi_export"))
        .open(&mut open)
        .default_size([860.0, 640.0])
        .min_size([700.0, 440.0])
        .show(ctx, |ui| {
            pages_dialog::panes(
                ui,
                "multi_export",
                &mut w,
                |ui, w| done = footer(ui, w, signed_in),
                list,
                |ui, w| {
                    ui.add_enabled_ui(w.run.is_none(), |ui| {
                        egui::ScrollArea::vertical().id_salt(w.page).auto_shrink([false, false]).show(ui, |ui| page(shell, ui, w));
                    });
                },
            );
        });
    if !open || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        done = Some(Done::Cancel);
    }
    if w.kept != before {
        keep(shell, &w.kept);
    }
    if done == Some(Done::Cancel) {
        // What is already written stays.
        if let Some(run) = &w.run {
            shell.message = Some((run.summary(), true));
        }
        return;
    }
    if done == Some(Done::Export) {
        start(shell, &mut w);
    }
    if let Some(run) = &mut w.run {
        ctx.request_repaint();
        if !run.step(&mut shell.session) {
            shell.message = Some((run.summary(), !run.failed.is_empty()));
            return;
        }
    }
    shell.multi = Some(w);
}

fn keep(shell: &mut Shell, kept: &Result<Kept, String>) {
    if let Ok(k) = kept
        && let Err(e) = k.save()
    {
        shell.message = Some((format!("{} {e}", tr("The settings couldn't be saved:")), true));
    }
}

fn start(shell: &mut Shell, w: &mut MultiWindow) {
    match Run::new(&mut shell.session, &w.draft) {
        Ok(run) => w.run = Some(run),
        Err(e) => shell.message = Some((tr(&e), true)),
    }
    if let Ok(k) = &mut w.kept
        && k.folder != w.draft.folder
    {
        k.folder = w.draft.folder.clone();
        keep(shell, &w.kept);
    }
}

fn footer(ui: &mut Ui, w: &MultiWindow, signed_in: bool) -> Option<Done> {
    let mut done = None;
    let mut errors: Vec<String> = w.draft.errors().into_iter().map(tr).collect();
    if w.draft.format == Format::Sheets && !w.draft.is_empty() && !signed_in {
        errors.push(tr("Google Sheets isn't signed in"));
    }
    ui.horizontal(|ui| {
        match &w.run {
            Some(run) => {
                let text = tr_args("{0} of {1} exports", &[&run.done().to_string(), &run.total.to_string()]);
                let part = run.done() as f32 / run.total.max(1) as f32;
                ui.add(egui::ProgressBar::new(part).text(text).desired_width(280.0).fill(Theme::accent()));
            }
            // Nothing chosen yet is how the window opens, not a mistake.
            None if w.draft.is_empty() && errors.len() == 1 => {
                _ = ui.label(RichText::new(errors.first().map_or("", String::as_str)).color(Theme::c().text_muted))
            }
            None => pages_dialog::status(ui, &errors),
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if crate::widgets::primary_button(ui, &tr("Export"), errors.is_empty() && w.run.is_none()).clicked() {
                done = Some(Done::Export);
            }
            if ui.add(egui::Button::new(tr("Cancel")).min_size(egui::vec2(Theme::DIALOG_BUTTON, 0.0))).clicked() {
                done = Some(Done::Cancel);
            }
        });
    });
    done
}

fn list(ui: &mut Ui, w: &mut MultiWindow) {
    ui.add_space(12.0);
    for p in MultiPage::ALL {
        let n = p.chosen(&w.draft);
        let label = if n > 0 { format!("{} ({n})", tr(p.label())) } else { tr(p.label()) };
        let row = PageRow { label: &label, icon: None, depth: 0, chosen: w.page == p, error: false, changed: n > 0, group: None };
        if page_row(ui, &row).chosen && w.page != p {
            w.page = p;
            w.search.clear();
        }
    }
}

fn page(shell: &mut Shell, ui: &mut Ui, w: &mut MultiWindow) {
    pages_dialog::header(ui, None, &tr(w.page.label()), &tr(w.page.description()));
    match w.page {
        MultiPage::Output => {
            // Nothing can be sent without it, so it comes first.
            if w.draft.format == Format::Sheets {
                google(shell, ui, w);
            }
            output(ui, &mut w.draft, &Format::ALL);
        }
        MultiPage::Tabs => picker(ui, &tab_picks(shell), &mut w.draft.tabs, &mut w.search),
        MultiPage::Bulk => picker(ui, &menu::bulk_picks(shell), &mut w.draft.bulk, &mut w.search),
        MultiPage::Reports => picker(ui, &menu::report_picks(), &mut w.draft.reports, &mut w.search),
        MultiPage::LocalFiles => other_files(ui, &mut w.draft),
        MultiPage::Overview => picker(ui, &overview_picks(shell), &mut w.draft.overview_columns, &mut w.search),
        MultiPage::Presets => presets(shell, ui, w),
    }
    ui.add_space(8.0);
}

/// The sitemaps and the crawl itself.
pub(crate) fn other_files(ui: &mut Ui, m: &mut MultiExport) {
    card(ui, "", None, |ui| {
        switch(ui, &mut m.sitemap, &tr("XML Sitemap"), &tr("With the choices of Sitemaps › XML Sitemap."));
        switch(ui, &mut m.images_sitemap, &tr("Images Sitemap"), &tr("With the choices of Sitemaps › Images Sitemap."));
        switch(ui, &mut m.save_crawl, &tr("Save Crawl"), &tr("The whole crawl, to open in CrawlCraft again."));
    });
}

/// The account whose Google Drive the spreadsheets go to.
fn google(shell: &mut Shell, ui: &mut Ui, w: &mut MultiWindow) {
    let about = "The spreadsheets go to this account's Google Drive. CrawlCraft sees only the files it made there; the sign-in is kept until it quits.";
    card_about(ui, "Google Account", about, None, |ui| {
        let before = shell.session.config();
        let mut c = before.clone();
        w.google.show(ui, &mut c);
        if c.apis != before.apis {
            shell.session.set_config(c);
        }
    });
}

/// Where the exports go, and which of `formats` their tables are in.
pub(crate) fn output(ui: &mut Ui, m: &mut MultiExport, formats: &[Format]) {
    let sheets = m.format == Format::Sheets;
    card(ui, "", None, |ui| {
        if sheets {
            field(ui, &tr("Google Drive Folder"), &tr("Made when it isn't there. A / parts folders in folders."), |ui| {
                row_list::text(ui, &mut m.drive_folder, "Google Drive Folder", "");
            });
        }
        // With Google Sheets only pages, sitemaps and the crawl itself need one.
        if m.needs_folder()
            && let Some(p) = path_row(ui, &tr(if sheets { "Folder for Other Files" } else { "Folder" }), "", &mut m.folder, Browse::Folder, |_| {})
        {
            m.folder = p;
        }
        row(ui, |ui| {
            if choice(ui, !m.overwrite && !m.append, &tr("A new folder each time"), &tr("Made in this folder and named after the date and time.")).clicked() {
                (m.overwrite, m.append) = (false, false);
            }
            ui.add_space(6.0);
            if choice(ui, m.overwrite && !m.append, &tr("This folder"), &tr("Files of the same name are replaced.")).clicked() {
                (m.overwrite, m.append) = (true, false);
            }
            ui.add_space(6.0);
            let about = tr("Not for Excel. Each crawl's rows go under the earlier ones', with the time it started in front. The columns must stay the same.");
            if choice(ui, m.append, &tr("This folder, adding to its files"), &about).clicked() {
                (m.overwrite, m.append) = (false, true);
            }
        });
    });
    card(ui, "Files", None, |ui| {
        format(ui, &mut m.format, formats);
        if m.format != Format::Csv {
            let (name, about) = if sheets {
                ("One Spreadsheet", "Every table is a sheet of the same spreadsheet.")
            } else {
                ("One Workbook", "Every table is a sheet of the same Excel file.")
            };
            switch(ui, &mut m.one_workbook, &tr(name), &tr(about));
        }
        pattern(ui, &mut m.pattern, m.format);
        switch(ui, &mut m.skip_empty, &tr("Skip Empty Exports"), &tr("No file is made for an export without a row."));
    });
}

/// The kind of file tables go to.
pub(crate) fn format(ui: &mut Ui, format: &mut Format, formats: &[Format]) {
    field(ui, &tr("File format"), &tr("For tables; pages, sitemaps and pictures keep their own."), |ui| {
        crate::custom_window::combo(ui, "export_format", format, formats, Format::label, Theme::FIELD);
    });
}

/// The fields of a file name pattern: the pattern, its tokens and an example.
pub(crate) fn pattern(ui: &mut Ui, pattern: &mut String, format: Format) {
    field(ui, &tr("File name"), &tr("Tokens in braces are filled in when you export."), |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        if row_icon(ui, pattern.trim() != export_name::DEFAULT, Glyph::Reset, &tr("Reset to default")).clicked() {
            *pattern = export_name::DEFAULT.into();
        }
        row_list::text(ui, pattern, "File name", "");
    });
    let parts = NameParts { report: "internal_all", crawl: &CrawlNames::example() };
    let example = format!("{} {}", tr("Example:"), export_name::file_name(pattern, &parts, if format == Format::Sheets { "" } else { format.extension() }));
    field(ui, &tr("Add token"), &example, |ui| {
        let button = crate::widgets::menu_button(ui, &tr("Add token"), Theme::FIELD);
        crate::widgets::dropdown(&button, |ui| {
            for (token, label) in export_name::TOKENS {
                if crate::widgets::dropdown_item(ui, false, &tr(label), Some(token)).clicked() {
                    pattern.push_str(token);
                }
            }
        });
    });
}

/// Each tab's filters.
pub(crate) fn tab_picks(shell: &mut Shell) -> Vec<Pick> {
    let (a, th) = (shell.session.analysis(), shell.session.config().thresholds);
    let tabs = crawlcraft_core::TabId::ALL.into_iter().filter(|t| t.supported());
    tabs.map(|t| {
        let filters = t.filters_in(&a).into_iter().map(|f| Pick::One(tr(&f.label_in(t, &th, &a)), tab_id(t, f))).collect();
        Pick::Group(tr(t.title()), filters)
    })
    .collect()
}

/// What the Custom Crawl Overview can have as a column: numbers about the crawl, then each tab's filters.
pub(crate) fn overview_picks(shell: &mut Shell) -> Vec<Pick> {
    let (a, th) = (shell.session.analysis(), shell.session.config().thresholds);
    let one = |c: Column| {
        let (name, values) = c.name()?;
        let values: Vec<&str> = values.iter().map(String::as_str).collect();
        Some(Pick::One(tr_args(name, &values), c.id(&a, &th)))
    };
    let mut picks: Vec<Pick> =
        Column::groups().into_iter().map(|(name, columns)| Pick::Group(tr(name), columns.into_iter().filter_map(one).collect())).collect();
    picks.extend(tab_picks(shell));
    picks
}

/// The exports chosen in `m` that an e-mail can bring, in groups like the pages they are chosen on.
pub(crate) fn attachable_picks(shell: &mut Shell, m: &MultiExport) -> Vec<Pick> {
    let ids = m.attachable();
    let kinds = [("Tabs", TAB, tab_picks(shell)), ("Bulk Export", BULK, menu::bulk_picks(shell)), ("Reports", REPORT, menu::report_picks())];
    let mut picks: Vec<Pick> = kinds.into_iter().map(|(name, kind, all)| Pick::Group(tr(name), Pick::only(all, kind, &ids))).collect();
    picks.retain(|p| matches!(p, Pick::Group(_, inside) if !inside.is_empty()));
    picks.extend(ids.contains(&OVERVIEW.to_string()).then(|| Pick::One(tr("Custom Crawl Overview"), OVERVIEW.into())));
    picks
}

/// The exports to tick, in groups that open, with a search over them.
pub(crate) fn picker(ui: &mut Ui, picks: &[Pick], chosen: &mut Vec<String>, search: &mut String) {
    let width = pages_dialog::card_width(ui);
    ui.allocate_ui_with_layout(egui::vec2(width, Theme::CONTROL_HEIGHT), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        crate::widgets::search_field(ui, search, Theme::FIELD, "multi_search", &tr("Search..."));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if !chosen.is_empty() && ui.link(RichText::new(tr("Clear")).color(Theme::c().text_muted)).clicked() {
                chosen.clear();
            }
            ui.label(RichText::new(tr_args("{0} chosen", &[&chosen.len().to_string()])).color(Theme::c().text_muted));
        });
    });
    ui.add_space(10.0);
    let needle = search.trim().to_lowercase();
    if !picks.iter().any(|p| p.holds(&needle)) {
        return pages_dialog::empty(ui, Icon::Lines, &tr("No matches"));
    }
    let was: BTreeSet<String> = chosen.iter().cloned().collect();
    let mut now = was.clone();
    card(ui, "", None, |ui| branch(ui, picks, &needle, None, &mut now));
    if now != was {
        // Those still ticked keep their order; the new ones follow in the tree's.
        chosen.retain(|id| now.contains(id));
        let mut ids = Vec::new();
        picks.iter().for_each(|p| p.ids(&mut ids));
        chosen.extend(ids.into_iter().filter(|id| now.contains(id) && !was.contains(id)));
    }
}

/// Those of `picks` that `needle` (lower case) finds, all when it is empty; `within` is the group they are in.
fn branch(ui: &mut Ui, picks: &[Pick], needle: &str, within: Option<egui::Id>, chosen: &mut BTreeSet<String>) {
    let set = |chosen: &mut BTreeSet<String>, id: &String, on: bool| _ = if on { chosen.insert(id.clone()) } else { chosen.remove(id) };
    let shown: Vec<&Pick> = picks.iter().filter(|p| p.holds(needle)).collect();
    for run in shown.chunk_by(|a, b| matches!((a, b), (Pick::One(..), Pick::One(..)))) {
        if let [Pick::Group(label, children)] = run {
            let mut ids = Vec::new();
            run.iter().for_each(|p| p.found(needle, &mut ids));
            let id = within.map_or_else(|| ui.make_persistent_id(label), |id| id.with(label));
            let row = TickRow {
                label,
                chosen: ids.iter().filter(|id| chosen.contains(*id)).count(),
                total: ids.len(),
                strong: false,
                fold: if needle.is_empty() { Fold::Kept(id) } else { Fold::Open },
            };
            let said = row.show(ui);
            if let Some(on) = said.set {
                ids.iter().for_each(|id| set(chosen, id, on));
            }
            if said.open {
                let inner = if label.to_lowercase().contains(needle) { "" } else { needle };
                inside(ui, |ui| branch(ui, children, inner, Some(id), chosen));
            }
            continue;
        }
        let ones = || run.iter().filter_map(|p| if let Pick::One(label, id) = p { Some((label, id)) } else { None });
        if within.is_some() {
            let ticks = ones().map(|(label, id)| Tick { label: label.clone(), on: chosen.contains(id), enabled: true }).collect();
            if let Some((i, on)) = tick_columns(ui, ticks)
                && let Some((_, id)) = ones().nth(i)
            {
                set(chosen, id, on);
            }
            continue;
        }
        for (label, id) in ones() {
            let row = TickRow { label, chosen: usize::from(chosen.contains(id)), total: 1, strong: false, fold: Fold::Never };
            if let Some(on) = row.show(ui).set {
                set(chosen, id, on);
            }
        }
    }
}

fn presets(shell: &mut Shell, ui: &mut Ui, w: &mut MultiWindow) {
    let kept = match &mut w.kept {
        Ok(k) => k,
        Err(e) => {
            let text = tr_args("The presets can't be read, so they are left as they are: {0}", &[e]);
            return pages_dialog::note(ui, pages_dialog::Note::Error, &text, |_| {});
        }
    };
    let (draft, picked) = (&mut w.draft, &mut w.row);
    let list = NamedList { max: MAX_PRESETS, bad: None, name: |p: &mut Preset| &mut p.name, indent: 10.0, delete_all: false, taken: Vec::new() };
    let mut message = None;
    let add = |ui: &mut Ui, presets: &[Preset]| {
        let room = presets.len() < MAX_PRESETS;
        let keep = room && !draft.is_empty();
        let (text, new) = (tr("+ Save as a Preset"), || Preset { name: tr("New Preset"), export: draft.clone() });
        let save = if presets.is_empty() { crate::widgets::primary_button(ui, &text, keep) } else { ui.add_enabled(keep, egui::Button::new(text)) };
        if save.on_disabled_hover_text(tr("Choose something to export.")).clicked() {
            return Some(new());
        }
        let open = ui.add_enabled(room, egui::Button::new(tr("Open from a File..."))).clicked().then(read_preset).flatten();
        match open {
            Some(Ok(p)) => Some(p),
            Some(Err(e)) => {
                message = Some((e, true));
                None
            }
            None => None,
        }
    };
    if kept.presets.is_empty() {
        pages_dialog::empty(ui, Icon::Cabinet, &tr("No presets yet."));
        list.buttons(ui, &mut kept.presets, picked, add);
    } else {
        card(ui, "", None, |ui| list.show(ui, &mut kept.presets, picked, |_, _, _| {}, add));
    }
    if let Some(p) = picked.and_then(|i| kept.presets.get_mut(i)) {
        card(ui, "", None, |ui| {
            field(ui, &tr("Name"), "", |ui| _ = row_list::text(ui, &mut p.name, "Name", ""));
            row(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui.add_enabled(p.export != *draft, egui::Button::new(tr("Use This Preset"))).clicked() {
                        *draft = p.export.clone();
                    }
                    if ui.add_enabled(p.export != *draft && !draft.is_empty(), egui::Button::new(tr("Replace with the Current Choices"))).clicked() {
                        p.export = draft.clone();
                    }
                    if ui.button(tr("Save to a File...")).clicked() {
                        message = write_preset(p);
                    }
                });
            });
        });
    }
    if message.is_some() {
        shell.message = message;
    }
    let start = blank(shell, &w.kept);
    if w.draft != start {
        ui.add_space(6.0);
        if ui.link(RichText::new(tr("Clear the Current Choices")).color(Theme::c().text_muted)).clicked() {
            w.draft = start;
        }
    }
}

/// Writes a preset's choices where the person says: the file the command line's `--multi` takes.
fn write_preset(p: &Preset) -> Option<(String, bool)> {
    let path = rfd::FileDialog::new().add_filter("JSON", &["json"]).set_file_name(format!("{}.json", p.name.trim())).save_file()?;
    let saved = serde_json::to_string_pretty(&p.export).map_err(|e| e.to_string()).and_then(|t| std::fs::write(&path, t).map_err(|e| e.to_string()));
    Some(match saved {
        Ok(()) => (tr_args("Saved to {0}", &[&path.display().to_string()]), false),
        Err(e) => (e, true),
    })
}

fn read_preset() -> Option<Result<Preset, String>> {
    let path = rfd::FileDialog::new().add_filter("JSON", &["json"]).pick_file()?;
    let name = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let read = std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| serde_json::from_str(&t).map_err(|e| e.to_string()));
    Some(read.map(|export| Preset { name, export }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crawlcraft_engine::bulk::Bulk;
    use crawlcraft_engine::multi::{is_report, tab_of};

    #[test]
    fn every_choice_offered_is_one_the_engine_knows() {
        let mut shell = Shell::default();
        let ids = |picks: Vec<Pick>| {
            let mut ids = Vec::new();
            picks.iter().for_each(|p| p.ids(&mut ids));
            assert!(!ids.is_empty());
            ids
        };
        let (a, th) = (shell.session.analysis(), shell.session.config().thresholds);
        assert!(ids(tab_picks(&mut shell)).iter().all(|id| tab_of(id, &a, &th).is_some()));
        assert!(ids(overview_picks(&mut shell)).iter().all(|id| Column::from_id(id, &a, &th).is_some()));
        assert!(ids(menu::bulk_picks(&shell)).iter().all(|id| Bulk::from_id(id).is_some()));
        assert!(ids(menu::report_picks()).iter().all(|id| is_report(id)));
    }

    fn some_picks() -> Vec<Pick> {
        let one = |label: &str, id: &str| Pick::One(label.into(), id.into());
        let links = Pick::Group("Links".into(), vec![one("All", "links"), Pick::Group("Images".into(), vec![one("Missing Alt", "alt")])]);
        vec![one("Overview", "overview"), Pick::Group("Pages".into(), vec![one("All", "pages"), one("Missing", "missing")]), links]
    }

    #[test]
    fn a_search_finds_all_of_a_group_by_its_name_and_else_what_is_called_so() {
        let found = |needle: &str| {
            let mut ids = Vec::new();
            some_picks().iter().for_each(|p| p.found(needle, &mut ids));
            ids.join(",")
        };
        assert_eq!(found(""), "overview,pages,missing,links,alt");
        assert_eq!([found("pages"), found("missing"), found("images")], ["pages,missing", "missing,alt", "alt"]);
    }

    #[test]
    fn a_groups_box_ticks_what_is_shown_of_it() {
        let hand = crate::test_hand::Hand::new();
        let (picks, mut chosen, mut search) = (some_picks(), vec!["links".to_string()], "missing".to_string());
        hand.click("Pages (0/1)", &mut |ui| picker(ui, &picks, &mut chosen, &mut search));
        assert_eq!(chosen, ["links", "missing"], "not the page the search left out");
        search.clear();
        hand.click("Pages (1/2)", &mut |ui| picker(ui, &picks, &mut chosen, &mut search));
        assert_eq!(chosen, ["links", "missing", "pages"], "the earlier ones keep their places");
        hand.click("Pages (2/2)", &mut |ui| picker(ui, &picks, &mut chosen, &mut search));
        assert_eq!(chosen, ["links"]);
        search = "nothing like it".into();
        let names = hand.names(&mut |ui| picker(ui, &picks, &mut chosen, &mut search));
        assert!(!names.iter().any(|n| n.starts_with("Pages")), "{names:?}");
    }
}
