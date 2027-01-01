//! The crawl library in the window: saving a crawl when it stops (with library storage), Open
//! Recent, Close, Rename and Delete, and the retention period. File › Crawls is in
//! `crawls_window.rs`.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use crawlcraft_engine::library::{self, Entry, Projects, Status};
use crawlcraft_engine::{Command, SpiderState, headless};
use egui::{Context, Ui};

use crate::Shell;
use crate::app_settings::StorageChoice;
use crate::crawls_window::{CrawlsWindow, Key};
use crate::i18n::{tr, tr_args};
use crate::theme::Theme;

/// Most crawls File › Open Recent lists.
pub const RECENT: usize = 10;

/// The library state of the window.
#[derive(Default)]
pub struct Library {
    /// The library id of the crawl shown, once it is in the library.
    pub id: Option<String>,
    /// The crawl data's generation when it was last saved or opened (nothing new to save).
    saved_generation: Option<u64>,
    /// File › Crawls.
    pub window: CrawlsWindow,
    /// What is being asked over the windows.
    pub ask: Option<Ask>,
    /// The retention period and folder last applied, so a change applies at once.
    applied: Option<(Option<u32>, Option<PathBuf>)>,
    last_state: Option<SpiderState>,
    /// The headless crawl that is being paused or resumed.
    waiting: Option<Waiting>,
    /// When File › Crawls last looked how far the headless crawls are.
    looked: Option<Instant>,
    /// Tells other windows' retention purge that the crawl shown is in use: the id and folder it was taken for.
    open_hold: Option<(String, PathBuf, library::OpenHold)>,
}

/// A question about the library.
pub enum Ask {
    /// A new name for a crawl or a project: the one typed so far.
    Rename(Key, String),
    /// A name for a new project, which these crawls go in.
    NewProject(Vec<String>, String),
    /// Whether these are to be deleted.
    Delete(Vec<Key>),
    /// Whether the exports and e-mail of this headless crawl come when it is paused.
    PauseActions(String),
}

/// What the library folder holds.
#[derive(Clone, Default)]
pub struct Listing {
    pub dir: PathBuf,
    /// The crawls and the comparisons of them (id and entry), newest first.
    pub crawls: Vec<(String, Entry)>,
    pub projects: Projects,
    /// The bytes free on its disk.
    pub free: Option<u64>,
}

/// The library as the menus show it, read again when [`changed`] is called.
static LISTED: Mutex<Option<Listing>> = Mutex::new(None);
static GENERATION: AtomicU64 = AtomicU64::new(0);

/// The copy of the library list is out of date.
pub fn changed() {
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

pub fn listed() -> Listing {
    let Some(dir) = FOLDER.lock().ok().and_then(|g| g.clone()) else { return Listing::default() };
    let mut g = LISTED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(l) = g.as_ref().filter(|l| l.dir == dir) {
        return l.clone();
    }
    let l = Listing { crawls: library::everything(&dir), projects: library::projects(&dir), free: library::free_space(&dir), dir };
    g.insert(l).clone()
}

/// File › Open Recent: the newest library crawls, (id, name and start URL).
pub fn recent() -> Vec<(String, String)> {
    recent_crawls()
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
    recent_crawls().nth(i).map(|(id, _)| id)
}

/// The library crawls that can be opened, newest first.
fn recent_crawls() -> impl Iterator<Item = (String, Entry)> {
    listed().crawls.into_iter().filter(|(_, e)| e.status != Status::Running && e.compared.is_none())
}

fn data_generation(shell: &Shell) -> u64 {
    shell.session.with_data(|d| d.generation)
}

/// Runs a library command on the window's folder; reports a missing folder. Returns whether the
/// command worked.
pub fn run(shell: &mut Shell, make: impl FnOnce(PathBuf) -> Command) -> bool {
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
/// storage only, and never while it runs). False when that failed: the crawl is then nowhere but in the window.
pub fn save_if_changed(shell: &mut Shell) -> bool {
    // A compared crawl is in the library as it is.
    if shell.compare.on || shell.app.storage != StorageChoice::Library || shell.state() == SpiderState::Active {
        return true;
    }
    let generation = data_generation(shell);
    if shell.library.saved_generation == Some(generation) || shell.session.with_data(|d| d.records.is_empty()) {
        return true;
    }
    let id = shell.library.id.clone().unwrap_or_else(library::new_id);
    let Some(dir) = shell.app.library_folder() else {
        shell.message = Some((tr("There is no folder for the crawl library."), true));
        return false;
    };
    // Saving quietly: the message line keeps what the person last did.
    let saved = match shell.session.dispatch(Command::LibrarySave { dir, id: id.clone(), headless: false }) {
        Ok(_) => {
            shell.library.id = Some(id);
            shell.library.saved_generation = Some(generation);
            true
        }
        Err(e) => {
            shell.message = Some((format!("{} {e}", tr("The crawl couldn't be saved to the library:")), true));
            false
        }
    };
    changed();
    saved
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
        "crawl.open" => {
            shell.library.id = None;
            shell.library.saved_generation = Some(data_generation(shell));
        }
        // Nothing of it is saved, even if a short list is through by now.
        "crawl.start" | "crawl.list" | "crawl.sitemap_list" | "crawl.serp" | "crawl.apis" | "crawl.apis_sitemap" | "crawl.clear" => {
            (shell.library.id, shell.library.saved_generation) = (None, None)
        }
        _ => {}
    }
}

/// Keeps a claim on the library crawl shown, so another window's retention purge doesn't delete it.
fn hold_shown(shell: &mut Shell, dir: Option<&Path>) {
    let want = shell.library.id.as_deref().zip(dir);
    let held = shell.library.open_hold.as_ref().map(|(id, d, _)| (id.as_str(), d.as_path()));
    if held == want {
        return;
    }
    shell.library.open_hold = want.and_then(|(id, d)| Some((id.to_string(), d.to_path_buf(), library::hold_open(d, id)?)));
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
    hold_shown(shell, dir.as_deref());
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
            // Cancel the close, pause the crawl, save it so that it can be resumed, then close again.
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            shell.run(Command::Pause);
        }
        save_if_changed(shell);
        if active {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
    wait_for_headless(shell, ctx);
    crate::crawls_window::show(shell, ctx);
    ask_window(shell, ctx);
}

/// File › Close: saves the crawl (with library storage) and clears the window. A crawl that couldn't be saved stays, and
/// this is false.
pub fn close(shell: &mut Shell) -> bool {
    let saved = save_if_changed(shell);
    if saved {
        shell.run(Command::Clear);
    }
    saved
}

/// File › Rename...: renames the crawl shown (once it is in the library).
pub fn ask_rename(shell: &mut Shell) {
    let Some(id) = shell.library.id.clone() else { return };
    let name = name_of(&id);
    shell.library.ask = Some(Ask::Rename(Key::Crawl(id), name));
}

/// File › Delete: asks before deleting the crawl shown from the library.
pub fn ask_delete(shell: &mut Shell) {
    shell.library.ask = shell.library.id.clone().map(|id| Ask::Delete(vec![Key::Crawl(id)]));
}

fn name_of(id: &str) -> String {
    listed().crawls.into_iter().find(|(i, _)| i == id).map(|(_, e)| e.name).unwrap_or_default()
}

/// Whether a crawl can be opened in place of the one shown: not while that one runs, nor while it
/// is paused and nothing would save it.
pub fn may_open(shell: &Shell) -> bool {
    match shell.state() {
        SpiderState::Idle => true,
        SpiderState::Paused => shell.app.storage == StorageChoice::Library,
        SpiderState::Active => false,
    }
}

/// Opens library crawl `id` in the window, once the one shown is saved, or compares the two of a comparison again.
pub fn open(shell: &mut Shell, id: String, ctx: &Context) {
    if let Some(compared) = listed().crawls.into_iter().find(|(i, _)| *i == id).and_then(|(_, e)| e.compared) {
        return crate::compare::open_kept(shell, compared, ctx);
    }
    if save_if_changed(shell) {
        run(shell, |dir| Command::LibraryOpen { dir, id });
    }
}

/// How long a headless crawl has to take a request to pause.
const ANSWER: Duration = Duration::from_secs(5);
/// How long it has to save itself after that, or to start when it is resumed.
const DONE: Duration = Duration::from_secs(30);
/// How often it is looked at meanwhile, and how often File › Crawls looks at those that run.
const LOOK: Duration = Duration::from_millis(250);
const LOOK_AGAIN: Duration = Duration::from_secs(2);

/// A headless crawl that was asked to pause, or started again.
struct Waiting {
    id: String,
    dir: PathBuf,
    since: Instant,
    /// How it was last saved when it was asked.
    saved: Option<Entry>,
    resumed: Option<Resumed>,
}

/// The program that goes on with a crawl, and what it says when it ends.
struct Resumed {
    process: u32,
    ended: Receiver<Result<(), String>>,
}

/// Whether a headless crawl is being paused or resumed, so another has to wait.
pub fn is_waiting(shell: &Shell) -> bool {
    shell.library.waiting.is_some()
}

/// Asks before pausing headless crawl `id` when its task has something to make at the end.
pub fn ask_pause(shell: &mut Shell, id: String) {
    let actions = shell.app.library_folder().is_some_and(|dir| headless::has_actions(&dir, &id));
    if actions {
        shell.library.ask = Some(Ask::PauseActions(id));
    } else {
        pause_headless(shell, id, false);
    }
}

fn pause_headless(shell: &mut Shell, id: String, actions: bool) {
    let asked = id.clone();
    if run(shell, |dir| Command::LibraryPause { dir, id, actions }) {
        wait_for(shell, asked, None, "Pausing the crawl...");
    }
}

fn wait_for(shell: &mut Shell, id: String, resumed: Option<Resumed>, what: &str) {
    let Some(dir) = shell.app.library_folder() else { return };
    shell.library.waiting = Some(Waiting { saved: library::entry(&dir, &id), id, dir, since: Instant::now(), resumed });
    shell.message = Some((tr(what), false));
}

/// Goes on with paused headless crawl `id`, again without a window.
pub fn resume_headless(shell: &mut Shell, id: String) {
    let Some(dir) = shell.app.library_folder() else { return };
    let started = crate::scheduling::program().and_then(|program| {
        std::process::Command::new(&program)
            .args(["--resume-crawl", &id, "--library"])
            .arg(&dir)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .map_err(|e| format!("Couldn't start {}: {e}", program.display()))
    });
    match started {
        Ok(child) => {
            let (process, (tell, ended)) = (child.id(), std::sync::mpsc::channel());
            std::thread::spawn(move || {
                let _ = tell.send(match child.wait_with_output() {
                    Ok(out) if out.status.success() => Ok(()),
                    Ok(out) => Err(String::from_utf8_lossy(&out.stderr).trim().to_string()),
                    Err(e) => Err(e.to_string()),
                });
            });
            wait_for(shell, id, Some(Resumed { process, ended }), "Resuming the crawl...");
        }
        Err(why) => shell.message = Some((format!("{} {why}", tr("The crawl couldn't be resumed:")), true)),
    }
}

/// Each frame: sees whether the headless crawl that was asked to pause or go on has done so.
fn wait_for_headless(shell: &mut Shell, ctx: &Context) {
    let Some(w) = shell.library.waiting.take() else { return };
    let running = headless::running(&w.dir, &w.id);
    let late = w.since.elapsed();
    let outcome = match &w.resumed {
        // That it runs no more doesn't say it paused: it may be done, or have been cut short.
        None if !running => Some(match library::entry(&w.dir, &w.id).filter(|now| w.saved.as_ref() != Some(now)).map(|now| now.status) {
            Some(Status::Paused) => Ok("The crawl is paused."),
            Some(_) => Ok("The crawl was done before it could be paused."),
            None => Err(tr("The crawl ended without being saved. An earlier save of it is still there, if it had one.")),
        }),
        // Whoever takes the request away first has it: this window, or the crawl.
        None if late > ANSWER && headless::take_back(&w.dir, &w.id) => {
            Some(Err(tr("The crawl didn't answer. It may be saving or exporting, which can't be paused.")))
        }
        None if late > ANSWER + DONE => Some(Ok("The crawl is still saving or exporting. It is paused once that is done.")),
        None => None,
        Some(r) if headless::started_by(&w.dir, &w.id, r.process) => Some(Ok("The crawl goes on in the background.")),
        Some(r) => match r.ended.try_recv() {
            // It had so little left that it is done already.
            Ok(Ok(())) => Some(Ok("The crawl goes on in the background.")),
            Ok(Err(why)) => Some(Err(format!("{} {why}", tr("The crawl couldn't be resumed:")))),
            Err(TryRecvError::Disconnected) => Some(Err(tr("The crawl couldn't be resumed:"))),
            Err(TryRecvError::Empty) if late > DONE => Some(Err(tr("The crawl didn't start again in time."))),
            Err(TryRecvError::Empty) => None,
        },
    };
    match outcome {
        None => {
            shell.library.waiting = Some(w);
            ctx.request_repaint_after(LOOK);
        }
        Some(done) => {
            shell.message = Some(done.map_or_else(|why| (why, true), |text| (tr(text), false)));
            changed();
        }
    }
}

/// While File › Crawls is open: reads the list again now and then, as headless crawls come, go on
/// and end by themselves.
pub fn look_again(shell: &mut Shell, ctx: &Context) {
    if shell.library.looked.is_none_or(|at| at.elapsed() >= LOOK_AGAIN) {
        shell.library.looked = Some(Instant::now());
        let was = listed();
        if library::everything(&was.dir) != was.crawls {
            changed();
        }
    }
    ctx.request_repaint_after(LOOK_AGAIN);
}

/// Whether the crawl shown is in the library (for Rename and Delete).
pub fn in_library(shell: &Shell) -> bool {
    shell.library.id.as_ref().is_some_and(|id| listed().crawls.iter().any(|(i, _)| i == id))
}

/// A size as it is shown: in KB, MB or GB.
pub fn size(bytes: u64) -> String {
    const MB: f64 = 1_048_576.0;
    let (value, unit) = match bytes as f64 {
        0.0 => return "0 KB".into(),
        b if b >= 1024.0 * MB => (b / 1024.0 / MB, "GB"),
        b if b >= MB => (b / MB, "MB"),
        b => ((b / 1024.0).max(0.1), "KB"),
    };
    format!("{} {unit}", crate::i18n::decimal(value, 1))
}

/// Draws the question asked, if there is one, and does what is answered.
fn ask_window(shell: &mut Shell, ctx: &Context) {
    match shell.library.ask.take() {
        Some(Ask::Rename(key, name)) => {
            let title = tr(if matches!(key, Key::Crawl(_)) { "Rename Crawl" } else { "Rename Project" });
            match ask_name(ctx, title, name) {
                Answer::Waiting(name) => shell.library.ask = Some(Ask::Rename(key, name)),
                Answer::Name(name) => {
                    run(shell, |dir| match key {
                        Key::Crawl(id) => Command::LibraryRename { dir, id, name },
                        Key::Project(from) => Command::LibraryRenameProject { dir, from, to: name },
                    });
                }
                Answer::Cancelled => {}
            }
        }
        Some(Ask::NewProject(ids, name)) => match ask_name(ctx, tr("New Project"), name) {
            Answer::Waiting(name) => shell.library.ask = Some(Ask::NewProject(ids, name)),
            Answer::Name(name) => {
                run(shell, |dir| Command::LibraryNewProject { dir, name, ids });
            }
            Answer::Cancelled => {}
        },
        Some(Ask::Delete(keys)) => match crate::widgets::confirm(ctx, Some(&tr("Delete from the Library")), &delete_question(&keys)) {
            None => shell.library.ask = Some(Ask::Delete(keys)),
            Some(true) => keys.into_iter().for_each(|key| delete_confirmed(shell, key)),
            Some(false) => {}
        },
        Some(Ask::PauseActions(id)) => {
            let text = tr(
                "This crawl has exports or an e-mail to make when it is done. Make them now, from what was crawled so far? The crawl can be resumed either way.",
            );
            match crate::widgets::yes_or_no(ctx, &tr("Pause Headless Crawl"), &text) {
                None => shell.library.ask = Some(Ask::PauseActions(id)),
                Some(actions) => pause_headless(shell, id, actions),
            }
        }
        None => {}
    }
}

fn delete_question(keys: &[Key]) -> String {
    let question = match keys {
        [Key::Crawl(id)] => format!("{} {}", tr("Delete this crawl from the library? This can't be undone:"), name_of(id)),
        [Key::Project(name)] => tr_args("Delete the project {0} and the crawls in it? This can't be undone.", &[name]),
        _ => tr_args("Delete these {0} items from the library? This can't be undone.", &[&keys.len().to_string()]),
    };
    let projects = keys.iter().any(|k| matches!(k, Key::Project(_)));
    if keys.len() > 1 && projects { format!("{question} {}", tr("A project goes with the crawls in it.")) } else { question }
}

/// What a dialog that asks for a name has so far.
enum Answer {
    Waiting(String),
    Name(String),
    Cancelled,
}

fn ask_name(ctx: &Context, title: String, mut name: String) -> Answer {
    let mut open = true;
    let mut answer = None;
    crate::widgets::dialog(title, ctx).open(&mut open).resizable(false).show(ctx, |ui: &mut Ui| {
        ui.label(tr("Name"));
        let field = ui.add(egui::TextEdit::singleline(&mut name).desired_width(Theme::URL_FIELD));
        if !field.has_focus() && !field.lost_focus() && ui.memory(|m| m.focused().is_none()) {
            field.request_focus();
        }
        let named = !name.trim().is_empty();
        let enter = field.lost_focus() && named && ui.input(|i| i.key_pressed(egui::Key::Enter));
        ui.add_space(10.0);
        answer = crate::widgets::ok_cancel(ui, named).or(enter.then_some(true));
    });
    match answer {
        Some(true) => Answer::Name(name),
        None if open => Answer::Waiting(name),
        _ => Answer::Cancelled,
    }
}

/// Deletes a crawl or a project once the person confirmed it. The crawl shown is cleared only when
/// the library delete worked; if it failed, the crawl stays loaded and the error is on the status bar.
fn delete_confirmed(shell: &mut Shell, key: Key) {
    let shown = shell.library.id.clone();
    let current = shown.as_ref().is_some_and(|id| match &key {
        Key::Crawl(k) => k == id,
        Key::Project(p) => listed().crawls.iter().any(|(i, e)| i == id && e.project.as_ref() == Some(p)),
    });
    // A crawl that is running goes on: it stays, outside any project.
    let except = shown.filter(|_| shell.state() == SpiderState::Active);
    let stays = except.is_some();
    let done = run(shell, |dir| match key {
        Key::Crawl(id) => Command::LibraryDelete { dir, id },
        Key::Project(name) => Command::LibraryDeleteProject { dir, name, except },
    });
    if done && current && !stays {
        // The crawl shown is gone from the library; clear it rather than save it again.
        shell.library.id = None;
        shell.run(Command::Clear);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_crawl_that_cannot_be_saved_stays_in_the_window() {
        let dir = crawlcraft_engine::private_temp::folder("unsaved").expect("folder");
        let file = dir.join("a-file");
        std::fs::write(&file, "x").expect("file");
        let mut shell = Shell::default();
        // Port 1 answers nobody; the URL is in the crawl all the same.
        shell.run(Command::StartList("http://127.0.0.1:1/a".into()));
        shell.session.wait(|_| {});
        shell.app.storage = StorageChoice::Library;
        // A folder can't be made inside a file.
        shell.app.library_dir = file.join("library").display().to_string();
        let ways: [fn(&mut Shell); 3] = [|s| _ = close(s), |s| open(s, "another".into(), &Context::default()), |s| _ = crate::compare::enter(s)];
        for way in ways {
            shell.message = None;
            way(&mut shell);
            assert_eq!((shell.session.progress().total, shell.compare.on), (1, false));
            assert!(shell.message.as_ref().is_some_and(|m| m.1), "the failure is shown as an error");
        }
        shell.app.library_dir = dir.join("library").display().to_string();
        assert!(crate::compare::enter(&mut shell) && shell.compare.on, "once it is saved the mode changes");
        assert_eq!(library::list(&dir.join("library")).len(), 1);
        std::fs::remove_dir_all(dir).expect("removed");
    }

    #[test]
    fn a_crawl_deleted_while_keywords_are_shown_does_not_come_back() {
        let dir = crawlcraft_engine::private_temp::folder("deleted").expect("folder");
        let mut shell = Shell::default();
        shell.app.storage = StorageChoice::Library;
        shell.app.library_dir = dir.display().to_string();
        shell.run(Command::StartList("http://127.0.0.1:1/a".into()));
        shell.session.wait(|_| {});
        assert!(save_if_changed(&mut shell));
        let id = shell.library.id.clone().expect("in the library");
        crate::keyword_mode::enter(&mut shell);
        delete_confirmed(&mut shell, Key::Crawl(id));
        assert_eq!((shell.session.progress().total, shell.keywords.on), (0, true), "{:?}", shell.message);
        assert!(save_if_changed(&mut shell));
        assert!(library::list(&dir).is_empty(), "nothing is left to save again");
        std::fs::remove_dir_all(dir).expect("removed");
    }

    #[test]
    fn a_failed_library_delete_keeps_the_crawl_shown() {
        let mut shell = Shell::default();
        shell.library.id = Some("bad/id".into());
        // The library rejects this id before it removes anything, so the delete fails.
        delete_confirmed(&mut shell, Key::Crawl("bad/id".into()));
        assert_eq!(shell.library.id.as_deref(), Some("bad/id"), "the crawl shown stays loaded");
        assert!(shell.message.as_ref().is_some_and(|m| m.1), "the failure is shown as an error");
    }
}
