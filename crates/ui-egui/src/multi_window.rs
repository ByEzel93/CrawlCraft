//! Bulk Export › Multi-Export: what to export, where to and how the files are named, then all of it
//! in one go. Choices can be kept as presets, in `export_presets.json` in the settings folder.

use std::collections::BTreeSet;

use crawlcraft_engine::crawl_overview::Column;
use crawlcraft_engine::export_name::{self, CrawlNames, NameParts};
use crawlcraft_engine::multi::{BULK, MultiExport, OVERVIEW, REPORT, Run, TAB, tab_id};
use crawlcraft_engine::sheet::Format;
use egui::{RichText, Ui};
use serde::{Deserialize, Serialize};

use crate::Shell;
use crate::i18n::{tr, tr_args};
use crate::menu::{self, Pick};
use crate::pages_dialog::{self, NamedList, PageRow, card, choice, divider, field, page_row, setting, switch};
use crate::theme::Theme;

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
    shell.multi = Some(MultiWindow { page: MultiPage::default(), draft, search: String::new(), kept, row: None, run: None });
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
                |ui, w| done = footer(ui, w),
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

fn footer(ui: &mut Ui, w: &MultiWindow) -> Option<Done> {
    let mut done = None;
    let errors: Vec<String> = w.draft.errors().into_iter().map(tr).collect();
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
        MultiPage::Output => output(ui, &mut w.draft),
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
        divider(ui);
        switch(ui, &mut m.images_sitemap, &tr("Images Sitemap"), &tr("With the choices of Sitemaps › Images Sitemap."));
        divider(ui);
        switch(ui, &mut m.save_crawl, &tr("Save Crawl"), &tr("The whole crawl, to open in CrawlCraft again."));
    });
}

pub(crate) fn output(ui: &mut Ui, m: &mut MultiExport) {
    card(ui, "Folder", None, |ui| {
        setting(ui, &tr("Folder"), "", |ui| {
            if ui.button(tr("Choose...")).clicked()
                && let Some(p) = rfd::FileDialog::new().set_directory(&m.folder).pick_folder()
            {
                m.folder = p.display().to_string();
            }
            let edit = ui.add(egui::TextEdit::singleline(&mut m.folder).desired_width(f32::INFINITY));
            edit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tr("Folder")));
        });
        divider(ui);
        if choice(ui, !m.overwrite && !m.append, &tr("A new folder each time"), &tr("Made in this folder and named after the date and time.")).clicked() {
            (m.overwrite, m.append) = (false, false);
        }
        ui.add_space(6.0);
        if choice(ui, m.overwrite && !m.append, &tr("This folder"), &tr("Files of the same name are replaced.")).clicked() {
            (m.overwrite, m.append) = (true, false);
        }
        ui.add_space(6.0);
        let about = tr("CSV only. Each crawl's rows go under the earlier ones', with the time it started in front. The columns must stay the same.");
        if choice(ui, m.append, &tr("This folder, adding to its files"), &about).clicked() {
            (m.overwrite, m.append) = (false, true);
        }
    });
    card(ui, "Files", None, |ui| {
        format(ui, &mut m.format);
        divider(ui);
        ui.add_enabled_ui(m.format == Format::Xlsx, |ui| {
            switch(ui, &mut m.one_workbook, &tr("One Workbook"), &tr("Every table is a sheet of the same Excel file."));
        });
        divider(ui);
        pattern(ui, &mut m.pattern, m.format);
        divider(ui);
        switch(ui, &mut m.skip_empty, &tr("Skip Empty Exports"), &tr("No file is made for an export without a row."));
    });
}

/// The kind of file tables go to.
pub(crate) fn format(ui: &mut Ui, format: &mut Format) {
    setting(ui, &tr("File format"), &tr("For tables; pages, sitemaps and pictures keep their own."), |ui| {
        egui::ComboBox::from_id_salt("export_format").selected_text(tr(format.label())).width(160.0).show_ui(ui, |ui| {
            for f in Format::ALL {
                if crate::widgets::dropdown_item(ui, *format == f, &tr(f.label()), None).clicked() {
                    *format = f;
                }
            }
        });
    });
}

/// The fields of a file name pattern: the pattern, its tokens and an example.
pub(crate) fn pattern(ui: &mut Ui, pattern: &mut String, format: Format) {
    setting(ui, &tr("File name"), &tr("Tokens in braces are filled in when you export."), |ui| {
        if ui.add_enabled(pattern.trim() != export_name::DEFAULT, egui::Button::new(tr("Reset to default"))).clicked() {
            *pattern = export_name::DEFAULT.into();
        }
        let edit = ui.add(egui::TextEdit::singleline(pattern).desired_width(240.0));
        edit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tr("File name")));
    });
    divider(ui);
    setting(ui, &tr("Add token"), "", |ui| {
        egui::ComboBox::from_id_salt("export_token").selected_text(tr("Add token")).width(160.0).show_ui(ui, |ui| {
            for (token, label) in export_name::TOKENS {
                if crate::widgets::dropdown_item(ui, false, &tr(label), None).clicked() {
                    pattern.push_str(token);
                }
            }
        });
    });
    divider(ui);
    let parts = NameParts { report: "internal_all", crawl: &CrawlNames::example() };
    setting(ui, &tr("Example:"), "", |ui| {
        ui.label(RichText::new(export_name::file_name(pattern, &parts, format.extension())).monospace().color(Theme::c().text));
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

/// A tree of exports to tick, with a search over it.
pub(crate) fn picker(ui: &mut Ui, picks: &[Pick], chosen: &mut Vec<String>, search: &mut String) {
    ui.horizontal(|ui| {
        crate::widgets::search_field(ui, search, 280.0, "multi_search", &tr("Search..."));
        ui.add_space(8.0);
        ui.label(RichText::new(tr_args("{0} chosen", &[&chosen.len().to_string()])).color(Theme::c().text_muted));
        if ui.add_enabled(!chosen.is_empty(), egui::Button::new(tr("Clear"))).clicked() {
            chosen.clear();
        }
    });
    ui.add_space(10.0);
    let needle = search.trim().to_lowercase();
    let was: BTreeSet<String> = chosen.iter().cloned().collect();
    let mut now = was.clone();
    card(ui, "", None, |ui| branch(ui, picks, &needle, &mut now));
    if now != was {
        // Those still ticked keep their order; the new ones follow in the tree's.
        chosen.retain(|id| now.contains(id));
        let mut ids = Vec::new();
        picks.iter().for_each(|p| p.ids(&mut ids));
        chosen.extend(ids.into_iter().filter(|id| now.contains(id) && !was.contains(id)));
    }
}

/// The branches `needle` (lower case) is in, all when it is empty. A group whose own name matches shows all of it.
fn branch(ui: &mut Ui, picks: &[Pick], needle: &str, chosen: &mut BTreeSet<String>) {
    for pick in picks.iter().filter(|p| p.holds(needle)) {
        match pick {
            Pick::One(label, id) => {
                let mut on = chosen.contains(id);
                if ui.checkbox(&mut on, label.as_str()).changed() {
                    if on { _ = chosen.insert(id.clone()) } else { _ = chosen.remove(id) }
                }
            }
            Pick::Group(label, children) => {
                let mut ids = Vec::new();
                pick.ids(&mut ids);
                let n = ids.iter().filter(|id| chosen.contains(*id)).count();
                let title = if n > 0 { format!("{label} ({n})") } else { label.clone() };
                let inner = if label.to_lowercase().contains(needle) { "" } else { needle };
                let open = (!needle.is_empty()).then_some(true);
                egui::CollapsingHeader::new(title).id_salt(label).open(open).show(ui, |ui| {
                    let mut all = n == ids.len();
                    if inner.is_empty() && ids.len() > 1 && ui.checkbox(&mut all, RichText::new(tr("Select All")).color(Theme::c().text_muted)).changed() {
                        if all { chosen.extend(ids) } else { ids.iter().for_each(|id| _ = chosen.remove(id)) }
                    }
                    branch(ui, children, inner, chosen);
                });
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
    let (draft, row) = (&mut w.draft, &mut w.row);
    card(ui, "Presets", None, |ui| {
        if kept.presets.is_empty() {
            ui.label(RichText::new(tr("No presets yet.")).color(Theme::c().text_muted));
        }
        NamedList { max: MAX_PRESETS, bad: None, name: |p: &mut Preset| &mut p.name, indent: 10.0, delete_all: false }.show(
            ui,
            &mut kept.presets,
            row,
            |_, _, _| {},
            |ui, presets| {
                let add = ui.add_enabled(presets.len() < MAX_PRESETS && !draft.is_empty(), egui::Button::new(tr("+ Save as a Preset")));
                add.clicked().then(|| Preset { name: tr("New Preset"), export: draft.clone() })
            },
        );
    });
    if let Some(p) = row.and_then(|i| kept.presets.get_mut(i)) {
        card(ui, "", None, |ui| {
            let name = tr("Name");
            field(ui, &name, "", |ui| {
                let edit = ui.add(egui::TextEdit::singleline(&mut p.name).desired_width(240.0));
                edit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, &name));
            });
            divider(ui);
            ui.horizontal(|ui| {
                if ui.add_enabled(p.export != *draft, egui::Button::new(tr("Use This Preset"))).clicked() {
                    *draft = p.export.clone();
                }
                if ui.add_enabled(p.export != *draft && !draft.is_empty(), egui::Button::new(tr("Replace with the Current Choices"))).clicked() {
                    p.export = draft.clone();
                }
                if ui.button(tr("Save to a File...")).clicked() {
                    shell.message = write_preset(p);
                }
            });
        });
    }
    ui.horizontal(|ui| {
        if ui.button(tr("Open from a File...")).clicked() {
            match read_preset() {
                Some(Ok(p)) if kept.presets.len() < MAX_PRESETS => {
                    kept.presets.push(p);
                    *row = Some(kept.presets.len() - 1);
                }
                Some(Err(e)) => shell.message = Some((e, true)),
                _ => {}
            }
        }
    });
    let start = blank(shell, &w.kept);
    ui.add_space(6.0);
    if ui.add_enabled(w.draft != start, egui::Button::new(tr("Clear the Current Choices"))).clicked() {
        w.draft = start;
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
}
