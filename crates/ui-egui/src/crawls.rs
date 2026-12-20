//! The crawl library in the window: saving a crawl when it stops (with library storage), File ›
//! Crawls (the list, to open, rename, keep or delete), Open Recent, Close, Rename and Delete, and
//! the retention period.

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use crawlcraft_engine::library::{self, Entry};
use crawlcraft_engine::{Command, SpiderState};
use egui::{Context, Ui};

use crate::Shell;
use crate::app_settings::StorageChoice;
use crate::i18n::tr;
use crate::theme::Theme;
use crate::widgets::{DataTable, TableState, primary_button};

/// Most crawls File › Open Recent lists.
pub const RECENT: usize = 10;

/// The library state of the window.
#[derive(Default)]
pub struct Library {
    /// The library id of the crawl shown, once it is in the library.
    pub id: Option<String>,
    /// The crawl data's generation when it was last saved or opened (nothing new to save).
    saved_generation: Option<u64>,
    /// File › Crawls is open.
    pub list_open: bool,
    /// The crawl picked in the list.
    picked: Option<String>,
    table: TableState,
    /// The rename dialog: which crawl and the name typed.
    rename: Option<(String, String)>,
    /// The delete question: which crawl.
    delete: Option<String>,
    /// The retention period and folder last applied, so a change applies at once.
    applied: Option<(Option<u32>, Option<PathBuf>)>,
    last_state: Option<SpiderState>,
}

/// The library folder and its crawls (id and entry), newest first.
type Listing = (PathBuf, Vec<(String, Entry)>);

/// The library as the menus show it, read again when [`changed`] is called.
static LISTED: Mutex<Option<Listing>> = Mutex::new(None);
static GENERATION: AtomicU64 = AtomicU64::new(0);

/// The menus' copy of the library list is out of date.
fn changed() {
    if let Ok(mut g) = LISTED.lock() {
        *g = None;
    }
    GENERATION.fetch_add(1, Ordering::Relaxed);
}

/// Bumped when the library changes, so the system menu bar is rebuilt.
pub fn generation() -> u64 {
    GENERATION.load(Ordering::Relaxed)
}

/// The folder the window uses, set each frame from the settings.
static FOLDER: Mutex<Option<PathBuf>> = Mutex::new(None);

fn listed() -> Vec<(String, Entry)> {
    let Some(dir) = FOLDER.lock().ok().and_then(|g| g.clone()) else { return Vec::new() };
    let mut g = LISTED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if g.as_ref().is_none_or(|(d, _)| *d != dir) {
        *g = Some((dir.clone(), library::list(&dir)));
    }
    g.as_ref().map(|(_, v)| v.clone()).unwrap_or_default()
}

/// File › Open Recent: the newest library crawls, (id, name and start URL).
pub fn recent() -> Vec<(String, String)> {
    listed()
        .into_iter()
        .take(RECENT)
        .map(|(id, e)| {
            let label = match e.start.as_deref() {
                Some(s) if s != e.name => format!("{}  ({s})", e.name),
                _ => e.name,
            };
            (id, label)
        })
        .collect()
}

/// The `i`th crawl of [`recent`].
pub fn recent_id(i: usize) -> Option<String> {
    listed().into_iter().nth(i).map(|(id, _)| id)
}

fn data_generation(shell: &Shell) -> u64 {
    shell.session.with_data(|d| d.generation)
}

/// Runs a library command on the window's folder; reports a missing folder. Returns whether the
/// command worked.
fn run(shell: &mut Shell, make: impl FnOnce(PathBuf) -> Command) -> bool {
    let ok = match shell.app.library_folder() {
        Some(dir) => {
            shell.run(make(dir));
            !shell.message.as_ref().is_some_and(|m| m.1)
        }
        None => {
            shell.message = Some((tr("There is no folder for the crawl library."), true));
            false
        }
    };
    changed();
    ok
}

/// Saves the crawl shown to the library if it changed since it was last saved (with library
/// storage only, and never while it runs).
pub fn save_if_changed(shell: &mut Shell) {
    if shell.app.storage != StorageChoice::Library || shell.state() == SpiderState::Active {
        return;
    }
    let generation = data_generation(shell);
    if shell.library.saved_generation == Some(generation) || shell.session.with_data(|d| d.records.is_empty()) {
        return;
    }
    let id = shell.library.id.clone().unwrap_or_else(library::new_id);
    let Some(dir) = shell.app.library_folder() else { return };
    // Saving quietly: the message line keeps what the person last did.
    match shell.session.dispatch(Command::LibrarySave { dir, id: id.clone() }) {
        Ok(_) => {
            shell.library.id = Some(id);
            shell.library.saved_generation = Some(generation);
        }
        Err(e) => shell.message = Some((format!("{} {e}", tr("The crawl couldn't be saved to the library:")), true)),
    }
    changed();
}

/// After a command ran: a new or cleared crawl isn't the library crawl any more; one opened from
/// the library is.
pub fn after_command(shell: &mut Shell, cmd_id: &str, library_id: Option<String>, ok: bool) {
    if !ok {
        return;
    }
    match cmd_id {
        "library.open" => {
            shell.library.id = library_id;
            shell.library.saved_generation = Some(data_generation(shell));
        }
        "crawl.start" | "crawl.list" | "crawl.sitemap_list" | "crawl.clear" | "crawl.open" => {
            shell.library.id = None;
            shell.library.saved_generation = Some(data_generation(shell));
        }
        _ => {}
    }
}

/// Each frame: keeps the folder current, applies the retention period, saves a crawl that just
/// stopped or paused, saves before the window closes, and draws the library dialogs.
pub fn tick(shell: &mut Shell, ctx: &Context) {
    let dir = shell.app.library_folder();
    if let Ok(mut g) = FOLDER.lock()
        && *g != dir
    {
        *g = dir.clone();
        GENERATION.fetch_add(1, Ordering::Relaxed);
    }
    let applied = (shell.app.retention_days(), dir.clone());
    if shell.library.applied.as_ref() != Some(&applied) {
        shell.library.applied = Some(applied.clone());
        if let (Some(days), Some(dir)) = applied {
            let except = shell.library.id.clone();
            if let Ok(msg) = shell.session.dispatch(Command::LibraryPurge { dir, days, except }) {
                if !msg.starts_with("Deleted 0 ") {
                    shell.message = Some((msg, false));
                }
                changed();
            }
        }
    }
    let state = shell.state();
    if shell.library.last_state == Some(SpiderState::Active) && state != SpiderState::Active {
        save_if_changed(shell);
    }
    shell.library.last_state = Some(state);
    if ctx.input(|i| i.viewport().close_requested()) {
        let active = shell.state() == SpiderState::Active;
        if active {
            // Cancel the close, stop the crawl, save it, then close again.
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            shell.run(Command::Stop);
        }
        save_if_changed(shell);
        if active {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
    list_window(shell, ctx);
    rename_window(shell, ctx);
    delete_window(shell, ctx);
}

/// File › Close: saves the crawl (with library storage) and clears the window.
pub fn close(shell: &mut Shell) {
    save_if_changed(shell);
    shell.run(Command::Clear);
}

/// File › Rename...: renames the crawl shown (once it is in the library).
pub fn ask_rename(shell: &mut Shell, id: Option<String>) {
    let Some(id) = id.or_else(|| shell.library.id.clone()) else { return };
    let name = listed().into_iter().find(|(i, _)| *i == id).map(|(_, e)| e.name).unwrap_or_default();
    shell.library.rename = Some((id, name));
}

/// File › Delete: asks before deleting the crawl shown from the library.
pub fn ask_delete(shell: &mut Shell, id: Option<String>) {
    shell.library.delete = id.or_else(|| shell.library.id.clone());
}

/// Opens library crawl `id` in the window (saving the one shown first).
pub fn open(shell: &mut Shell, id: String) {
    save_if_changed(shell);
    run(shell, |dir| Command::LibraryOpen { dir, id });
}

/// Whether the crawl shown is in the library (for Rename and Delete).
pub fn in_library(shell: &Shell) -> bool {
    shell.library.id.as_ref().is_some_and(|id| listed().iter().any(|(i, _)| i == id))
}

pub fn size(bytes: u64) -> String {
    let mb = bytes as f64 / 1_048_576.0;
    if mb >= 1.0 { format!("{} MB", crate::i18n::decimal(mb, 1)) } else { format!("{} KB", crate::i18n::decimal((bytes as f64 / 1024.0).max(0.1), 1)) }
}

fn entry_cell(e: &Entry, col: usize) -> String {
    match col {
        0 => e.name.clone(),
        1 => e.start.clone().unwrap_or_default(),
        2 => tr(e.mode.label()),
        3 => e.saved_at.clone(),
        4 => e.urls.to_string(),
        5 => size(e.bytes),
        _ => tr(if e.keep { "Yes" } else { "No" }),
    }
}

fn list_window(shell: &mut Shell, ctx: &Context) {
    if !shell.library.list_open {
        return;
    }
    let mut open = true;
    let mut entries = listed();
    let idle = shell.state() == SpiderState::Idle;
    let mut action: Option<Action> = None;
    crate::widgets::dialog(tr("Crawls"), ctx).open(&mut open).default_size([860.0, 440.0]).min_size([560.0, 260.0]).show(ctx, |ui| {
        let folder = shell.app.library_folder().map(|d| d.display().to_string()).unwrap_or_default();
        ui.label(egui::RichText::new(format!("{} {folder}", tr("Folder:"))).color(Theme::c().text_muted).size(Theme::FONT_SMALL));
        if shell.app.storage == StorageChoice::Memory {
            ui.label(
                egui::RichText::new(tr("Crawls are kept in memory only (Settings › Storage Mode), so new crawls aren't added here."))
                    .color(Theme::c().text_muted)
                    .size(Theme::FONT_SMALL),
            );
        }
        ui.add_space(6.0);
        // By its bytes, as the text may be in KB or MB.
        crate::widgets::sort_by_column(&mut entries, shell.library.table.sort, |(_, e), col| if col == 5 { e.bytes.to_string() } else { entry_cell(e, col) });
        let picked = shell.library.picked.as_ref().and_then(|p| entries.iter().position(|(id, _)| id == p));
        let buttons_h = Theme::CONTROL_HEIGHT + 14.0;
        let table_h = (ui.available_height() - buttons_h).max(120.0);
        ui.allocate_ui(egui::vec2(ui.available_width(), table_h), |ui| {
            let headers: Vec<String> = ["Name", "Start URL", "Mode", "Saved", "URLs", "Size", "Keep"].iter().map(|h| tr(h)).collect();
            let numeric = [false, false, false, false, true, true, false];
            shell.library.table.ensure(&[160.0, 230.0, 70.0, 140.0, 60.0, 70.0, 55.0]);
            let empty = tr("No crawls in the library yet.");
            let ev = DataTable {
                id: "crawl_library",
                name: &tr("Crawls"),
                headers: &headers,
                numeric: &numeric,
                rows: entries.len(),
                selected: picked,
                marked: None,
                row_numbers: false,
                chooser: false,
                empty: Some(&empty),
                tree: None,
                marks: None,
            }
            .show(ui, &mut shell.library.table, |r, c| entries.get(r).map(|(_, e)| entry_cell(e, c)).unwrap_or_default());
            if let Some(r) = ev.clicked_row {
                shell.library.picked = entries.get(r).map(|(id, _)| id.clone());
            }
            if let Some((id, _)) = ev.double_clicked_row.and_then(|r| entries.get(r)).filter(|_| idle) {
                action = Some(Action::Open(id.clone()));
            }
        });
        ui.add_space(8.0);
        let chosen = picked.and_then(|i| entries.get(i)).cloned();
        ui.horizontal(|ui| {
            let some = chosen.is_some();
            if primary_button(ui, &tr("Open"), some && idle).clicked()
                && let Some((id, _)) = &chosen
            {
                action = Some(Action::Open(id.clone()));
            }
            if ui.add_enabled(some, egui::Button::new(tr("Rename..."))).clicked() {
                action = chosen.as_ref().map(|(id, _)| Action::Rename(id.clone()));
            }
            let keep_label = if chosen.as_ref().is_some_and(|(_, e)| e.keep) { tr("Don't Keep") } else { tr("Keep") };
            if ui
                .add_enabled(some, egui::Button::new(keep_label))
                .on_hover_text(tr("A kept crawl isn't deleted when the retention period (Settings › Crawl Retention) is over."))
                .clicked()
            {
                action = chosen.as_ref().map(|(id, e)| Action::Keep(id.clone(), !e.keep));
            }
            let current = chosen.as_ref().is_some_and(|(id, _)| Some(id) == shell.library.id.as_ref());
            if ui.add_enabled(some && !(current && !idle), egui::Button::new(tr("Delete..."))).clicked() {
                action = chosen.as_ref().map(|(id, _)| Action::Delete(id.clone()));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(tr("Show Folder")).clicked() {
                    action = Some(Action::Reveal);
                }
            });
        });
    });
    shell.library.list_open = open;
    match action {
        Some(Action::Open(id)) => {
            open_and_close(shell, id);
        }
        Some(Action::Rename(id)) => ask_rename(shell, Some(id)),
        Some(Action::Keep(id, keep)) => {
            run(shell, |dir| Command::LibraryKeep { dir, id, keep });
        }
        Some(Action::Delete(id)) => ask_delete(shell, Some(id)),
        Some(Action::Reveal) => {
            if let Some(dir) = shell.app.library_folder() {
                let _ = std::fs::create_dir_all(&dir);
                if let Err(e) = crate::updates::open_path(&dir) {
                    shell.message = Some((format!("{} {e}", tr("The folder couldn't be opened:")), true));
                }
            }
        }
        None => {}
    }
}

fn open_and_close(shell: &mut Shell, id: String) {
    open(shell, id);
    if !shell.message.as_ref().is_some_and(|m| m.1) {
        shell.library.list_open = false;
    }
}

enum Action {
    Open(String),
    Rename(String),
    Keep(String, bool),
    Delete(String),
    Reveal,
}

fn rename_window(shell: &mut Shell, ctx: &Context) {
    let Some((id, mut name)) = shell.library.rename.take() else { return };
    let mut open = true;
    let mut done = false;
    let mut cancel = false;
    crate::widgets::dialog(tr("Rename Crawl"), ctx).open(&mut open).resizable(false).show(ctx, |ui: &mut Ui| {
        ui.label(tr("Name"));
        let field = ui.add(egui::TextEdit::singleline(&mut name).desired_width(Theme::URL_FIELD));
        if !field.has_focus() && !field.lost_focus() && ui.memory(|m| m.focused().is_none()) {
            field.request_focus();
        }
        let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if primary_button(ui, &tr("OK"), !name.trim().is_empty()).clicked() || (enter && !name.trim().is_empty()) {
                done = true;
            }
            if ui.button(tr("Cancel")).clicked() {
                cancel = true;
            }
        });
    });
    if cancel {
        open = false;
    }
    if done {
        let new = name.clone();
        run(shell, |dir| Command::LibraryRename { dir, id, name: new });
    } else if open {
        shell.library.rename = Some((id, name));
    }
}

fn delete_window(shell: &mut Shell, ctx: &Context) {
    let Some(id) = shell.library.delete.take() else { return };
    let name = listed().into_iter().find(|(i, _)| *i == id).map(|(_, e)| e.name).unwrap_or_default();
    let mut open = true;
    let mut confirmed = false;
    let mut cancel = false;
    crate::widgets::dialog(tr("Delete Crawl"), ctx).open(&mut open).resizable(false).show(ctx, |ui: &mut Ui| {
        ui.label(format!("{} {name}", tr("Delete this crawl from the library? This can't be undone:")));
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if primary_button(ui, &tr("Delete"), true).clicked() {
                confirmed = true;
            }
            if ui.button(tr("Cancel")).clicked() {
                cancel = true;
            }
        });
    });
    if cancel {
        open = false;
    }
    if confirmed {
        delete_confirmed(shell, id);
    } else if open {
        shell.library.delete = Some(id);
    }
}

/// Deletes library crawl `id` once the person confirmed it. The crawl shown is cleared only when the
/// library delete worked; if it failed, the crawl stays loaded and the error is on the status bar.
fn delete_confirmed(shell: &mut Shell, id: String) {
    let current = shell.library.id.as_ref() == Some(&id);
    let target = id.clone();
    if !run(shell, |dir| Command::LibraryDelete { dir, id: target }) {
        return;
    }
    if current {
        // The crawl shown is gone from the library; clear it rather than save it again.
        shell.library.id = None;
        shell.run(Command::Clear);
    }
    if shell.library.picked.as_ref() == Some(&id) {
        shell.library.picked = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_library_delete_keeps_the_crawl_shown() {
        let mut shell = Shell::default();
        shell.library.id = Some("bad/id".into());
        // The library rejects this id before it removes anything, so the delete fails.
        delete_confirmed(&mut shell, "bad/id".into());
        assert_eq!(shell.library.id.as_deref(), Some("bad/id"), "the crawl shown stays loaded");
        assert!(shell.message.as_ref().is_some_and(|m| m.1), "the failure is shown as an error");
    }
}
