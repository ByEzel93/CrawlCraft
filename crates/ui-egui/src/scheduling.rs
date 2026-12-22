//! File › Scheduling: the scheduled tasks, the dialog that sets one up, and the history of runs.
//! A task is a file of the app folder's scheduling folder with an entry in the system's scheduler,
//! which starts CrawlCraft with it ([`crawlcraft_engine::schedule`], [`crawlcraft_engine::scheduler`]).

use std::path::{Path, PathBuf};

use chrono::{NaiveDate, NaiveDateTime, NaiveTime, Timelike};
use crawlcraft_engine::Command;
use crawlcraft_engine::schedule::{self, Api, Interval, ListSource, Mode, Outcome, Run, Task};
use crawlcraft_engine::scheduler::{self, Launch};
use egui::{Context, RichText, Ui};

use crate::Shell;
use crate::custom_window::combo;
use crate::i18n::{problem, tr, tr_args};
use crate::multi_window;
use crate::pages_dialog::{self, Note, PageRow, card, divider, header, note, page_row, setting, switch};
use crate::theme::Theme;
use crate::widgets::{DataTable, TableState, not_yet, primary_button, sort_by_column};

/// The Scheduling window and the windows it opens.
#[derive(Default)]
pub struct Scheduling {
    pub open: bool,
    tasks: Vec<Task>,
    search: String,
    table: TableState,
    fitted: f32,
    /// The picked task's id.
    picked: Option<String>,
    editor: Option<Editor>,
    history: Option<History>,
    /// The task to be deleted once that is confirmed.
    delete: Option<Task>,
    /// The tasks that can't be read, with the reasons, to be deleted if that is confirmed.
    invalid: Vec<(String, String)>,
}

/// The table's columns and their widths.
const COLUMNS: [(&str, f32); 5] = [("Task", 360.0), ("Interval", 130.0), ("Next Run", 190.0), ("Valid", 100.0), ("Enabled", 100.0)];

/// The folder of the tasks.
fn folder() -> Result<PathBuf, String> {
    crawlcraft_engine::library::app_folder().map(|a| schedule::folder(&a)).ok_or_else(|| "There is no folder for scheduled tasks.".to_string())
}

/// The program the system's scheduler starts. An AppImage runs from a folder that is gone once it
/// quits, so the AppImage itself is started.
pub(crate) fn program() -> Result<PathBuf, String> {
    match std::env::var_os("APPIMAGE").map(PathBuf::from).filter(|p| p.is_file()) {
        Some(image) => Ok(image),
        None => std::env::current_exe().map_err(|e| format!("Couldn't find CrawlCraft's program: {e}")),
    }
}

/// What the system's scheduler runs for the task in `file`.
fn launch(file: &Path) -> Result<Launch, String> {
    Ok(Launch::task(program()?, file))
}

/// File › Scheduling.
pub fn open(shell: &mut Shell) {
    shell.scheduling.open = true;
    reload(&mut shell.scheduling);
    let Ok(dir) = folder() else { return };
    shell.scheduling.invalid = schedule::unreadable(&dir);
    repair(shell);
}

/// Points the tasks whose program is gone at this one, and says which they were.
fn repair(shell: &mut Shell) {
    let lost: Vec<Task> = shell.scheduling.tasks.iter().filter(|t| t.lost()).cloned().collect();
    if lost.is_empty() {
        return;
    }
    let done = lost.iter().try_for_each(store);
    let worked = done.is_ok();
    report(shell, done);
    if worked {
        let names = lost.iter().map(|t| t.name.as_str()).collect::<Vec<_>>().join(", ");
        let text = tr_args("These tasks started a CrawlCraft that is no longer there. They start this one now: {0}", &[&names]);
        shell.message = Some((text, false));
    }
}

fn reload(s: &mut Scheduling) {
    s.tasks = folder().map(|d| schedule::list(&d)).unwrap_or_default();
    s.picked = s.picked.take().filter(|id| s.tasks.iter().any(|t| &t.id == id));
}

fn yes(on: bool) -> String {
    tr(if on { "Yes" } else { "No" })
}

fn cell(t: &Task, col: usize, now: NaiveDateTime) -> String {
    match col {
        0 => t.name.clone(),
        1 => tr(t.interval.label()),
        2 => t.next_run(now).map_or_else(|| tr("N/A"), |at| at.format(schedule::TIME).to_string()),
        3 => yes(t.problems().is_empty()),
        _ => yes(t.enabled),
    }
}

/// What the window's buttons and menu ask for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Add,
    Duplicate,
    Edit,
    Toggle,
    RunNow,
    Delete,
    Import,
    Export,
    History,
    CopyCommand,
}

pub fn show(shell: &mut Shell, ctx: &Context) {
    if shell.scheduling.open {
        let mut open = true;
        let mut action = None;
        let s = &mut shell.scheduling;
        crate::widgets::dialog(tr("Scheduling"), ctx)
            .open(&mut open)
            .default_size([1000.0, 600.0])
            .min_size([700.0, 300.0])
            .show(ctx, |ui| action = window(ui, s));
        s.open = open;
        if let Some(a) = action {
            act(shell, a, ctx);
        }
    }
    editor(shell, ctx);
    history(shell, ctx);
    if let Some(task) = shell.scheduling.delete.clone() {
        let text = tr_args("Delete the task {0}? It is taken out of the system's scheduler too.", &[&task.name]);
        match crate::widgets::confirm(ctx, Some(&tr("Delete")), &text) {
            Some(true) => {
                shell.scheduling.delete = None;
                let done = folder().and_then(|d| scheduler::unregister(&task.id).and_then(|()| schedule::remove(&d, &task.id)));
                report(shell, done);
            }
            Some(false) => shell.scheduling.delete = None,
            None => {}
        }
    }
    if !shell.scheduling.invalid.is_empty() {
        let why = shell.scheduling.invalid.iter().map(|(_, why)| problem(why)).collect::<Vec<_>>().join("\n");
        let text = format!("{}\n\n{why}", tr("These scheduled tasks can't be read. Delete them? They are taken out of the system's scheduler too."));
        if let Some(yes) = crate::widgets::confirm(ctx, Some(&tr("Delete Invalid Tasks")), &text) {
            let invalid = std::mem::take(&mut shell.scheduling.invalid);
            if yes {
                let done = folder().and_then(|d| invalid.iter().try_for_each(|(id, _)| scheduler::unregister(id).and_then(|()| schedule::remove(&d, id))));
                report(shell, done);
            }
        }
    }
}

fn window(ui: &mut Ui, s: &mut Scheduling) -> Option<Action> {
    crate::widgets::search_field(ui, &mut s.search, 280.0, "scheduling_search", &tr("Search..."));
    ui.add_space(6.0);
    let now = chrono::Local::now().naive_local();
    let needle = s.search.trim().to_lowercase();
    let found = |t: &&Task| needle.is_empty() || [&t.name, &t.project, &t.description].iter().any(|f| f.to_lowercase().contains(&needle));
    let mut rows: Vec<&Task> = s.tasks.iter().filter(found).collect();
    s.table.ensure(&COLUMNS.map(|c| c.1));
    let width = ui.available_width() - Theme::table_scroll().bar_width - 2.0;
    if (width - s.fitted).abs() > 0.5 {
        s.table.fill(width);
        s.fitted = width;
    }
    sort_by_column(&mut rows, s.table.sort, |t, c| cell(t, c, now));
    let headers = COLUMNS.map(|c| tr(c.0));
    let empty = tr(if s.tasks.is_empty() { "No Scheduled Tasks" } else { "No matching tasks" });
    let height = (ui.available_height() - Theme::CONTROL_HEIGHT - 14.0).max(120.0);
    let at = s.picked.as_ref().and_then(|id| rows.iter().position(|t| &t.id == id));
    let ev = ui
        .allocate_ui(egui::vec2(ui.available_width(), height), |ui| {
            DataTable {
                id: "scheduled_tasks",
                name: &tr("Scheduled Tasks"),
                headers: &headers,
                numeric: &[false; 5],
                rows: rows.len(),
                selected: at,
                marked: None,
                row_numbers: false,
                chooser: false,
                empty: Some(&empty),
                tree: None,
                marks: None,
            }
            .show(ui, &mut s.table, |r, c| rows.get(r).map(|t| cell(t, c, now)).unwrap_or_default())
        })
        .inner;
    if let Some(r) = ev.clicked_row.or(ev.moved_to).or(ev.secondary_row) {
        s.picked = rows.get(r).map(|t| t.id.clone());
    }
    let picked = s.picked.as_ref().and_then(|id| rows.iter().find(|t| &t.id == id)).copied();
    let mut action = None;
    if let Some(resp) = &ev.response {
        if let Some(t) = ev.hovered.filter(|h| h.1 == 3).and_then(|h| rows.get(h.0)) {
            let problems = t.problems();
            if !problems.is_empty() {
                resp.clone().on_hover_text_at_pointer(problems.join("\n"));
            }
        }
        if let Some(t) = picked {
            resp.context_menu(|ui| {
                for (label, a) in [
                    ("Edit", Action::Edit),
                    ("Duplicate Task", Action::Duplicate),
                    (if t.enabled { "Disable" } else { "Enable" }, Action::Toggle),
                    ("Run Now", Action::RunNow),
                    ("Copy Command", Action::CopyCommand),
                    ("Export", Action::Export),
                    ("Delete", Action::Delete),
                ] {
                    if ui.button(tr(label)).clicked() {
                        action = Some(a);
                        ui.close();
                    }
                }
            });
            if resp.has_focus() {
                ui.input(|i| {
                    if i.key_pressed(egui::Key::Enter) {
                        action = Some(Action::Edit);
                    } else if i.key_pressed(egui::Key::Delete) {
                        action = Some(Action::Delete);
                    }
                });
            }
        }
    }
    if ev.double_clicked_row.is_some() && picked.is_some() {
        action = Some(Action::Edit);
    }
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        let one = picked.is_some();
        let mut button = |ui: &mut Ui, label: &str, on: bool, a: Action| {
            if ui.add_enabled(on, egui::Button::new(tr(label))).clicked() {
                action = Some(a);
            }
        };
        button(ui, "Add", true, Action::Add);
        button(ui, "Duplicate Task", one, Action::Duplicate);
        button(ui, "Edit", one, Action::Edit);
        button(ui, if picked.is_some_and(|t| !t.enabled) { "Enable" } else { "Disable" }, one, Action::Toggle);
        button(ui, "Run Now", picked.is_some_and(|t| t.problems().is_empty()), Action::RunNow);
        button(ui, "Delete", one, Action::Delete);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            button(ui, "History", true, Action::History);
            button(ui, "Export", one, Action::Export);
            button(ui, "Import", true, Action::Import);
        });
    });
    action
}

/// Shows what went wrong, and lists the tasks again.
fn report(shell: &mut Shell, done: Result<(), String>) {
    if let Err(why) = done {
        shell.message = Some((problem(&why), true));
    }
    reload(&mut shell.scheduling);
}

/// Saves `task` and puts it in the system's scheduler.
fn store(task: &Task) -> Result<(), String> {
    let task = Task { program: program()?, ..task.clone() };
    let file = schedule::save(&folder()?, &task)?;
    scheduler::register(&task, &launch(&file)?)
}

/// Whether `task` is being run now; says that it can't be changed meanwhile.
fn busy(shell: &mut Shell, task: &Task) -> bool {
    let busy = folder().is_ok_and(|d| schedule::running(&d, &task.id));
    if busy {
        shell.message = Some((tr_args("{0} is running. It can be changed once it is done.", &[&task.name]), true));
    }
    busy
}

fn act(shell: &mut Shell, action: Action, ctx: &Context) {
    let picked = shell.scheduling.picked.as_ref().and_then(|id| shell.scheduling.tasks.iter().find(|t| &t.id == id)).cloned();
    match (action, picked) {
        (Action::Add, _) => {
            let mut task = Task::new(chrono::Local::now().naive_local());
            task.name = tr("New Task");
            task.library = shell.app.library_folder().map(|d| d.display().to_string()).unwrap_or_default();
            task.exports.pattern = shell.app.export_name.clone();
            task.exports.format = shell.app.export_format;
            shell.scheduling.editor = Some(Editor::new(task));
        }
        (Action::Duplicate, Some(mut task)) => {
            task.id = crawlcraft_engine::library::new_id();
            shell.scheduling.editor = Some(Editor::new(task));
        }
        (Action::Edit | Action::Toggle, Some(task)) if busy(shell, &task) => {}
        (Action::Edit, Some(task)) => shell.scheduling.editor = Some(Editor::new(task)),
        (Action::Toggle, Some(mut task)) => {
            task.enabled = !task.enabled;
            report(shell, store(&task));
        }
        (Action::RunNow, Some(task)) => run_now(shell, &task),
        (Action::Delete, Some(task)) => shell.scheduling.delete = Some(task),
        (Action::CopyCommand, Some(task)) => match folder().and_then(|d| launch(&schedule::file(&d, &task.id))) {
            Ok(l) => ctx.copy_text(l.line()),
            Err(why) => shell.message = Some((problem(&why), true)),
        },
        (Action::Export, Some(task)) => export(shell, &task),
        (Action::Import, _) => import(shell),
        (Action::History, _) => shell.scheduling.history = Some(History::load()),
        _ => {}
    }
}

/// Starts the task now, apart from this window: headless in the background, or in a window of its own.
fn run_now(shell: &mut Shell, task: &Task) {
    let started = folder().and_then(|d| launch(&schedule::file(&d, &task.id))).and_then(|l| {
        let mut child = std::process::Command::new(&l.program)
            .args(&l.args)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map_err(|e| format!("Couldn't start {}: {e}", l.program.display()))?;
        std::thread::spawn(move || child.wait());
        Ok(())
    });
    shell.message = Some(match started {
        Ok(()) if task.headless => (tr_args("{0} has started running in the background. It can be paused and resumed in File › Crawls.", &[&task.name]), false),
        Ok(()) => (tr_args("{0} has started in a new window.", &[&task.name]), false),
        Err(why) => (problem(&why), true),
    });
}

/// The extension of a file of tasks.
const TASKS: &str = "task";

fn export(shell: &mut Shell, task: &Task) {
    let Some(path) = rfd::FileDialog::new().add_filter(tr("Scheduled Tasks"), &[TASKS]).set_file_name(format!("scheduled_tasks.{TASKS}")).save_file() else {
        return;
    };
    let done = serde_json::to_string_pretty(&[task])
        .map_err(|e| e.to_string())
        .and_then(|text| std::fs::write(&path, text).map_err(|e| format!("Couldn't write {}: {e}", path.display())));
    match done {
        Ok(()) => shell.message = Some((tr_args("Exported to {0}", &[&path.display().to_string()]), false)),
        Err(why) => shell.message = Some((problem(&why), true)),
    }
}

/// Brings in the tasks of a file, each as a new one.
fn import(shell: &mut Shell) {
    let Some(path) = rfd::FileDialog::new().add_filter(tr("Scheduled Tasks"), &[TASKS]).pick_file() else { return };
    let read = std::fs::read_to_string(&path)
        .map_err(|e| format!("Couldn't read {}: {e}", path.display()))
        .and_then(|text| serde_json::from_str::<Vec<Task>>(&text).map_err(|e| format!("{} isn't a file of scheduled tasks: {e}", path.display())));
    let done = read.and_then(|tasks| {
        tasks.into_iter().try_for_each(|mut t| {
            t.id = crawlcraft_engine::library::new_id();
            store(&t)
        })
    });
    report(shell, done);
}

/// A page of Configure Task.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
enum TaskPage {
    #[default]
    General,
    Spider,
    Apis,
    Exports,
    Tabs,
    Bulk,
    Reports,
    Overview,
    Notifications,
}

impl TaskPage {
    const ALL: [TaskPage; 9] = [
        TaskPage::General,
        TaskPage::Spider,
        TaskPage::Apis,
        TaskPage::Exports,
        TaskPage::Tabs,
        TaskPage::Bulk,
        TaskPage::Reports,
        TaskPage::Overview,
        TaskPage::Notifications,
    ];

    fn label(self) -> &'static str {
        match self {
            TaskPage::General => "General",
            TaskPage::Spider => "Spider",
            TaskPage::Apis => "APIs",
            TaskPage::Exports => "Exports",
            TaskPage::Tabs => "Tabs",
            TaskPage::Bulk => "Bulk Export",
            TaskPage::Reports => "Reports",
            TaskPage::Overview => "Custom Crawl Overview",
            TaskPage::Notifications => "Notifications",
        }
    }

    fn description(self) -> &'static str {
        match self {
            TaskPage::General => "The task's name and project, and when and how often it runs.",
            TaskPage::Spider => "How the crawl starts: with or without a window, what it crawls and with which configuration.",
            TaskPage::Apis => "The APIs connected before the crawl starts.",
            TaskPage::Exports => "What a headless crawl writes when it is done, and where. Only headless crawls export.",
            TaskPage::Tabs => multi_window::TABS_INTRO,
            TaskPage::Bulk => "The links behind a filter, and what the crawl keeps of every page.",
            TaskPage::Reports => "The exports of the Reports menu.",
            TaskPage::Overview => multi_window::OVERVIEW_INTRO,
            TaskPage::Notifications => "Who is sent an e-mail when a headless crawl is done.",
        }
    }

    fn depth(self) -> usize {
        usize::from(matches!(self, TaskPage::Tabs | TaskPage::Bulk | TaskPage::Reports | TaskPage::Overview))
    }
}

/// The open Configure Task dialog.
struct Editor {
    task: Task,
    page: TaskPage,
    /// The first run's day as typed, "YYYY-MM-DD".
    date: String,
    hour: u32,
    minute: u32,
    search: String,
}

const DATE: &str = "%Y-%m-%d";

impl Editor {
    fn new(task: Task) -> Editor {
        let (date, hour, minute) = (task.start.format(DATE).to_string(), task.start.hour(), task.start.minute());
        Editor { task, page: TaskPage::default(), date, hour, minute, search: String::new() }
    }

    /// The first run as set, or what is wrong with it.
    fn start(&self) -> Result<NaiveDateTime, String> {
        let day = NaiveDate::parse_from_str(self.date.trim(), DATE).map_err(|_| "The date is not a date like 2026-12-31".to_string())?;
        let time = NaiveTime::from_hms_opt(self.hour, self.minute, 0).ok_or("The time is not a time of day")?;
        Ok(day.and_time(time))
    }

    fn errors(&self) -> Vec<String> {
        let mut all: Vec<String> = self.start().err().into_iter().collect();
        all.extend(self.task.problems());
        all
    }
}

fn editor(shell: &mut Shell, ctx: &Context) {
    let Some(mut e) = shell.scheduling.editor.take() else { return };
    let (mut open, mut done) = (true, None);
    pages_dialog::window(tr("Configure Task"), ctx)
        .id(egui::Id::unique("configure_task"))
        .open(&mut open)
        .default_size([880.0, 620.0])
        .min_size([720.0, 440.0])
        .show(ctx, |ui| {
            pages_dialog::panes(
                ui,
                "configure_task",
                &mut e,
                |ui, e| done = footer(ui, e),
                list,
                |ui, e| {
                    egui::ScrollArea::vertical().id_salt(e.page).auto_shrink([false, false]).show(ui, |ui| page(shell, ui, e));
                },
            );
        });
    if !open || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        done = Some(false);
    }
    match done {
        Some(false) => {}
        Some(true) => {
            if let Ok(start) = e.start() {
                e.task.start = start;
            }
            let saved = store(&e.task);
            let failed = saved.is_err();
            report(shell, saved);
            if failed {
                shell.scheduling.editor = Some(e);
            } else {
                shell.scheduling.picked = Some(e.task.id);
            }
        }
        None => shell.scheduling.editor = Some(e),
    }
}

/// The status and OK and Cancel; `Some(true)` for OK.
fn footer(ui: &mut Ui, e: &mut Editor) -> Option<bool> {
    let errors = e.errors();
    let mut done = None;
    ui.horizontal(|ui| {
        pages_dialog::status(ui, &errors);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if primary_button(ui, &tr("OK"), errors.is_empty()).clicked() {
                done = Some(true);
            }
            if ui.add(egui::Button::new(tr("Cancel")).min_size(egui::vec2(Theme::DIALOG_BUTTON, 0.0))).clicked() {
                done = Some(false);
            }
        });
    });
    done
}

fn list(ui: &mut Ui, e: &mut Editor) {
    ui.add_space(12.0);
    for p in TaskPage::ALL {
        let row = PageRow { label: &tr(p.label()), icon: None, depth: p.depth(), chosen: e.page == p, error: false, changed: false, group: None };
        if page_row(ui, &row).chosen && e.page != p {
            e.page = p;
            e.search.clear();
        }
    }
}

/// A one-line text field named `name`.
fn text(ui: &mut Ui, value: &mut String, name: &str, width: f32) {
    let edit = ui.add(egui::TextEdit::singleline(value).desired_width(width));
    edit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tr(name)));
}

/// A path field with Browse..., which picks a file of `extensions` (any file when empty).
fn path_field(ui: &mut Ui, value: &mut String, name: &str, extensions: &[&str]) {
    if ui.button(tr("Browse...")).clicked() {
        let mut dialog = rfd::FileDialog::new();
        if !extensions.is_empty() {
            dialog = dialog.add_filter(tr(name), extensions);
        }
        if let Some(p) = dialog.pick_file() {
            *value = p.display().to_string();
        }
    }
    text(ui, value, name, 300.0);
}

fn page(shell: &mut Shell, ui: &mut Ui, e: &mut Editor) {
    header(ui, None, &tr(e.page.label()), &tr(e.page.description()));
    let headless = e.task.headless;
    match e.page {
        TaskPage::General => general(ui, e),
        TaskPage::Spider => spider(ui, &mut e.task),
        TaskPage::Apis => apis(ui, &mut e.task),
        TaskPage::Exports | TaskPage::Tabs | TaskPage::Bulk | TaskPage::Reports | TaskPage::Overview | TaskPage::Notifications if !headless => {
            note(ui, Note::Info, &tr("These options are only for headless crawls."), |ui| {
                if ui.link(tr("Turn on headless mode")).clicked() {
                    e.page = TaskPage::Spider;
                }
            });
        }
        TaskPage::Exports => {
            if e.task.exports.folder.trim().is_empty() {
                note(ui, Note::Info, &tr("Without a folder nothing is exported; the crawl is only saved in the crawl library."), |_| {});
            }
            multi_window::output(ui, &mut e.task.exports);
            multi_window::other_files(ui, &mut e.task.exports);
        }
        TaskPage::Tabs => multi_window::picker(ui, &multi_window::tab_picks(shell), &mut e.task.exports.tabs, &mut e.search),
        TaskPage::Bulk => multi_window::picker(ui, &crate::menu::bulk_picks(shell), &mut e.task.exports.bulk, &mut e.search),
        TaskPage::Reports => multi_window::picker(ui, &crate::menu::report_picks(), &mut e.task.exports.reports, &mut e.search),
        TaskPage::Overview => multi_window::picker(ui, &multi_window::overview_picks(shell), &mut e.task.exports.overview_columns, &mut e.search),
        TaskPage::Notifications => {
            let account = shell.app.email.method == crawlcraft_engine::mail::Method::Smtp;
            if !account {
                note(ui, Note::Warning, &tr("Set up an account to send from in Settings › Notifications first."), |_| {});
            }
            card(ui, "", None, |ui| {
                setting(ui, &tr("Email Addresses"), &tr("Who is sent a summary when the crawl is done, with commas between them."), |ui| {
                    let edit =
                        ui.add(egui::TextEdit::singleline(&mut e.task.emails).hint_text(tr("e.g. me@example.com, colleague@example.com")).desired_width(300.0));
                    edit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tr("Email Addresses")));
                });
            });
            attachments(shell, ui, e);
            let variable = crawlcraft_engine::mail::PASSWORD_VARIABLE;
            note(ui, Note::Info, &tr_args("A scheduled crawl reads the account's password from the environment variable {0}.", &[variable]), |_| {});
        }
    }
    ui.add_space(8.0);
}

/// Which of the chosen exports the e-mail brings.
fn attachments(shell: &mut Shell, ui: &mut Ui, e: &mut Editor) {
    let picks = if e.task.exports_wanted() { multi_window::attachable_picks(shell, &e.task.exports) } else { Vec::new() };
    if picks.is_empty() {
        let text = tr("The e-mail can bring reports. Choose a folder and CSV exports for this task first; they can be ticked here then.");
        return note(ui, Note::Info, &text, |_| {});
    }
    // What isn't exported any more can't be sent.
    let ids = e.task.exports.attachable();
    e.task.attachments.retain(|id| ids.contains(id));
    ui.label(RichText::new(tr("Reports to attach to the e-mail, in one zip file:")).color(Theme::c().text));
    ui.add_space(6.0);
    multi_window::picker(ui, &picks, &mut e.task.attachments, &mut e.search);
}

fn general(ui: &mut Ui, e: &mut Editor) {
    let t = &mut e.task;
    card(ui, "", None, |ui| {
        setting(ui, &tr("Task Name"), "", |ui| text(ui, &mut t.name, "Task Name", 300.0));
        divider(ui);
        setting(ui, &tr("Project Name"), &tr("The crawl library project its crawls go in; made when missing."), |ui| {
            text(ui, &mut t.project, "Project Name", 300.0);
        });
        divider(ui);
        setting(ui, &tr("Description"), "", |ui| {
            let edit = ui.add(egui::TextEdit::multiline(&mut t.description).desired_rows(3).desired_width(300.0));
            edit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tr("Description")));
        });
        divider(ui);
        setting(ui, &tr("Auto Compare Crawls"), &tr("Compares the crawl with the project's latest one."), |ui| {
            not_yet(ui, egui::Checkbox::without_text(&mut false));
        });
    });
    card(ui, "", None, |ui| {
        // Its own row: the setting's text column leaves too little room for four controls.
        pages_dialog::row(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr("Date/Time")).color(Theme::c().text)).on_hover_text(tr("The first run, and how often it runs after."));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    combo(ui, "task_interval", &mut t.interval, &Interval::ALL, Interval::label, 110.0);
                    ui.add_space(8.0);
                    clock(ui, &mut e.minute, 59, "Minute");
                    ui.label(":");
                    clock(ui, &mut e.hour, 23, "Hour");
                    ui.add_space(8.0);
                    text(ui, &mut e.date, "Date", 96.0);
                });
            });
        });
        divider(ui);
        switch(ui, &mut t.enabled, &tr("Enabled"), &tr("A task that is off stays here but doesn't run."));
    });
}

/// An hour or a minute, with two digits.
fn clock(ui: &mut Ui, value: &mut u32, max: u32, name: &str) {
    let drag = egui::DragValue::new(value).range(0..=max).custom_formatter(|v, _| format!("{v:02}"));
    let resp = ui.add_sized([40.0, 22.0], drag);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::SpinButton, true, tr(name)));
}

fn spider(ui: &mut Ui, t: &mut Task) {
    card(ui, "", None, |ui| {
        switch(ui, &mut t.headless, &tr("Headless Mode"), &tr("Crawls without a window. Needed for exports and notifications."));
        divider(ui);
        setting(ui, &tr("Crawler Mode"), "", |ui| combo(ui, "task_mode", &mut t.mode, &Mode::ALL, Mode::label, 160.0));
        divider(ui);
        setting(ui, &tr("List Source"), &tr("Where list mode reads its URLs."), |ui| {
            ui.add_enabled_ui(t.mode == Mode::List, |ui| combo(ui, "task_source", &mut t.source, &ListSource::ALL, ListSource::label, 160.0));
        });
        divider(ui);
        let help = match (t.mode, t.source) {
            (Mode::Spider, _) => "The URL the crawl starts at.",
            (Mode::List, ListSource::File) => "A file of URLs, one a line, or a CSV export.",
            (Mode::List, ListSource::Sitemap) => "The URL of the XML sitemap whose URLs are crawled.",
        };
        setting(ui, &tr("Crawl Seed"), &tr(help), |ui| {
            if (t.mode, t.source) == (Mode::List, ListSource::File) {
                path_field(ui, &mut t.seed, "Crawl Seed", &[]);
            } else {
                text(ui, &mut t.seed, "Crawl Seed", 300.0);
            }
        });
        divider(ui);
        setting(ui, &tr("Crawl Config"), &tr("A configuration saved with File › Configuration › Save As...; the default one when empty."), |ui| {
            path_field(ui, &mut t.config, "Crawl Config", &["json"]);
        });
        divider(ui);
        setting(ui, &tr("Auth Config"), "", |ui| {
            not_yet(ui, egui::Button::new(tr("Browse...")));
        });
    });
}

fn apis(ui: &mut Ui, t: &mut Task) {
    note(ui, Note::Info, &tr("Keys are never saved, so a scheduled crawl uses an API only when its key is in its environment variable."), |_| {});
    card(ui, "", None, |ui| {
        for (i, api) in Api::ALL.into_iter().enumerate() {
            if i > 0 {
                divider(ui);
            }
            let mut on = t.apis.contains(&api);
            if switch(ui, &mut on, &tr(api.label()), &tr("Connected before the crawl starts.")).changed() {
                if on {
                    t.apis.push(api);
                } else {
                    t.apis.retain(|a| *a != api);
                }
            }
        }
    });
}

/// The Scheduling History window.
struct History {
    runs: Vec<Run>,
    table: TableState,
    fitted: f32,
    refreshed: String,
    clear: bool,
}

const RUN_COLUMNS: [(&str, f32); 7] =
    [("Status", 100.0), ("Task Name", 220.0), ("Project Name", 160.0), ("Start", 170.0), ("End", 170.0), ("Duration", 90.0), ("Message", 260.0)];

impl History {
    fn load() -> History {
        let runs = folder()
            .map(|d| {
                // What can't be written down now is tried again at the next look.
                let _ = schedule::end_cut_short(&d);
                schedule::history(&d)
            })
            .unwrap_or_default();
        let refreshed = chrono::Local::now().format("%H:%M:%S").to_string();
        History { runs, table: TableState::default(), fitted: 0.0, refreshed, clear: false }
    }
}

fn outcome(o: Outcome) -> &'static str {
    match o {
        Outcome::Running => "Running",
        Outcome::Success => "Success",
        Outcome::Warning => "Warning",
        Outcome::Error => "Error",
    }
}

fn run_cell(r: &Run, col: usize) -> String {
    let at = |t: &str| NaiveDateTime::parse_from_str(t, schedule::STAMP).ok();
    match col {
        0 if r.paused => tr("Paused"),
        0 => tr(outcome(r.outcome)),
        1 => r.name.clone(),
        2 => r.project.clone(),
        3 => r.start.clone(),
        4 => r.end.clone().unwrap_or_default(),
        5 => match (at(&r.start), r.end.as_deref().and_then(at)) {
            (Some(a), Some(b)) => {
                let s = (b - a).num_seconds().max(0);
                format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
            }
            _ => String::new(),
        },
        _ if r.message.is_empty() && r.outcome == Outcome::Error => tr("No reason given"),
        _ if [schedule::CUT_SHORT, schedule::PAUSED, schedule::PAUSED_WITH_ACTIONS].contains(&r.message.as_str()) => tr(&r.message),
        _ => r.message.clone(),
    }
}

fn history(shell: &mut Shell, ctx: &Context) {
    let Some(mut h) = shell.scheduling.history.take() else { return };
    let mut open = true;
    let mut refresh = false;
    crate::widgets::dialog(tr("Scheduling History"), ctx).open(&mut open).default_size([1100.0, 520.0]).min_size([700.0, 260.0]).show(ctx, |ui| {
        h.table.ensure(&RUN_COLUMNS.map(|c| c.1));
        h.table.open_sorted(Some((3, false)));
        let width = ui.available_width() - Theme::table_scroll().bar_width - 2.0;
        if (width - h.fitted).abs() > 0.5 {
            h.table.fill(width);
            h.fitted = width;
        }
        let mut rows: Vec<&Run> = h.runs.iter().collect();
        sort_by_column(&mut rows, h.table.sort, |r, c| run_cell(r, c));
        let headers = RUN_COLUMNS.map(|c| tr(c.0));
        let empty = tr("No Scheduling History");
        let height = (ui.available_height() - Theme::CONTROL_HEIGHT - 14.0).max(120.0);
        ui.allocate_ui(egui::vec2(ui.available_width(), height), |ui| {
            DataTable {
                id: "scheduling_history",
                name: &tr("Scheduling History"),
                headers: &headers,
                numeric: &[false, false, false, false, false, true, false],
                rows: rows.len(),
                selected: None,
                marked: None,
                row_numbers: false,
                chooser: false,
                empty: Some(&empty),
                tree: None,
                marks: None,
            }
            .show(ui, &mut h.table, |r, c| rows.get(r).map(|run| run_cell(run, c)).unwrap_or_default())
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let count = |o: Outcome| h.runs.iter().filter(|r| r.outcome == o).count().to_string();
            for (label, n) in [
                ("Crawls", h.runs.len().to_string()),
                ("Success", count(Outcome::Success)),
                ("Error", count(Outcome::Error)),
                ("Running", count(Outcome::Running)),
                ("Last Refreshed", h.refreshed.clone()),
            ] {
                ui.label(RichText::new(format!("{}: {n}", tr(label))).color(Theme::c().text_muted));
                ui.add_space(8.0);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add_enabled(!h.runs.is_empty(), egui::Button::new(tr("Clear All"))).clicked() {
                    h.clear = true;
                }
                if ui.button(tr("Refresh")).clicked() {
                    refresh = true;
                }
            });
        });
    });
    if h.clear {
        match crate::widgets::confirm(ctx, Some(&tr("Clear All")), &tr("Clear the whole history of scheduled crawls?")) {
            Some(true) => {
                h.clear = false;
                if let Err(why) = folder().and_then(|d| schedule::clear_history(&d)) {
                    shell.message = Some((problem(&why), true));
                }
                refresh = true;
            }
            Some(false) => h.clear = false,
            None => {}
        }
    }
    if refresh {
        h = History { table: h.table, fitted: h.fitted, ..History::load() };
    }
    if open {
        shell.scheduling.history = Some(h);
    }
}

/// Starts a scheduled task that crawls in the window: its configuration, its APIs and its seed.
pub fn start(shell: &mut Shell, task: &Task) {
    let config = match task.config.as_str() {
        "" => Ok(crawlcraft_core::CrawlConfig::default()),
        file => std::fs::read_to_string(file).map_err(|e| format!("Couldn't read {file}: {e}")).and_then(|t| crawlcraft_core::CrawlConfig::from_json(&t)),
    };
    let mut c = match config {
        Ok(c) => c,
        Err(why) => return shell.message = Some((problem(&why), true)),
    };
    for api in &task.apis {
        api.switch_on(&mut c);
    }
    shell.run(Command::SetConfig(Box::new(c)));
    let seed = task.seed.trim().to_string();
    match (task.mode, task.source) {
        (Mode::Spider, _) => {
            shell.url_input = seed.clone();
            shell.run(Command::Start(seed));
        }
        (Mode::List, source) => {
            crate::list_mode::set_mode(shell, crawlcraft_engine::CrawlMode::List);
            match source {
                ListSource::Sitemap => shell.run(Command::StartSitemapList(seed)),
                ListSource::File => match std::fs::read_to_string(&seed) {
                    Ok(text) => crate::list_mode::crawl_text(shell, text),
                    Err(e) => shell.message = Some((tr_args("Couldn't read {0}: {1}", &[&seed, &e.to_string()]), true)),
                },
            }
        }
    }
}
