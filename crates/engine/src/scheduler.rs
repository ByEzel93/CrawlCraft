//! The system's scheduler entries for scheduled tasks ([`crate::schedule`]): a launch agent on
//! macOS, a line of the user's crontab on Linux and other Unix systems, a task of the Task
//! Scheduler on Windows. Each entry starts CrawlCraft with the task's file at the task's time.

use std::path::{Path, PathBuf};
use std::process::Command;

use chrono::{Datelike, Timelike};

use crate::schedule::{Interval, Task};

/// The label of a task's launch agent, and the folder of its Task Scheduler task.
const LABEL: &str = "io.github.byezel93.crawlcraft.task";
const WINDOWS_FOLDER: &str = "CrawlCraft";
/// What marks a task's line in the crontab.
const CRON_MARK: &str = "# crawlcraft-task";

/// What the system runs for a task.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Launch {
    pub program: PathBuf,
    pub args: Vec<String>,
}

impl Launch {
    /// CrawlCraft `program` with the task in `file`.
    pub fn task(program: PathBuf, file: &Path) -> Launch {
        Launch { program, args: vec!["--task".into(), file.display().to_string()] }
    }

    /// The command as one line for the platform's shell, to copy.
    pub fn line(&self) -> String {
        self.joined(if cfg!(windows) { quoted_windows } else { quoted_posix })
    }

    fn joined(&self, quote: fn(&str) -> String) -> String {
        std::iter::once(self.program.display().to_string()).chain(self.args.iter().cloned()).map(|a| quote(&a)).collect::<Vec<_>>().join(" ")
    }
}

/// `text` as one word for a POSIX shell.
fn quoted_posix(text: &str) -> String {
    let plain = !text.is_empty() && text.chars().all(|c| c.is_ascii_alphanumeric() || "-_./:=@+,".contains(c));
    if plain { text.into() } else { format!("'{}'", text.replace('\'', "'\\''")) }
}

fn xml(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// The launch agent's property list for `task`.
pub fn plist(task: &Task, launch: &Launch) -> String {
    let s = task.start;
    let mut when = vec![("Hour", s.hour()), ("Minute", s.minute())];
    match task.interval {
        Interval::Once => when.extend([("Month", s.month()), ("Day", s.day())]),
        Interval::Daily => {}
        Interval::Weekly => when.push(("Weekday", s.weekday().num_days_from_sunday())),
        Interval::Monthly => when.push(("Day", s.day())),
    }
    let args: String = std::iter::once(launch.program.display().to_string())
        .chain(launch.args.iter().cloned())
        .map(|a| format!("\t\t<string>{}</string>\n", xml(&a)))
        .collect();
    let when: String = when.iter().map(|(k, v)| format!("\t\t<key>{k}</key>\n\t\t<integer>{v}</integer>\n")).collect();
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n\t<key>Label</key>\n\t<string>{LABEL}.{}</string>\n\t<key>ProgramArguments</key>\n\t<array>\n{args}\t</array>\n\t<key>StartCalendarInterval</key>\n\t<dict>\n{when}\t</dict>\n</dict>\n</plist>\n",
        xml(&task.id)
    )
}

/// The task's crontab lines: its mark, then the schedule and the command.
pub fn cron(task: &Task, launch: &Launch) -> String {
    let s = task.start;
    let (minute, hour) = (s.minute(), s.hour());
    let when = match task.interval {
        Interval::Once => format!("{minute} {hour} {} {} *", s.day(), s.month()),
        Interval::Daily => format!("{minute} {hour} * * *"),
        Interval::Weekly => format!("{minute} {hour} * * {}", s.weekday().num_days_from_sunday()),
        Interval::Monthly => format!("{minute} {hour} {} * *", s.day()),
    };
    // A window needs to know which display to open on.
    let display = if task.headless { "" } else { "DISPLAY=:0 " };
    format!("{CRON_MARK} {}\n{when} {display}{}\n", task.id, launch.joined(quoted_posix).replace('%', "\\%"))
}

/// `crontab` without the lines of task `id`.
fn without(crontab: &str, id: &str) -> String {
    let mark = format!("{CRON_MARK} {id}");
    let mut out = Vec::new();
    let mut skip = false;
    for line in crontab.lines() {
        if skip {
            skip = false;
        } else if line.trim() == mark {
            skip = true;
        } else {
            out.push(line);
        }
    }
    out.iter().map(|l| format!("{l}\n")).collect()
}

/// The Task Scheduler's definition of `task`.
pub fn windows_xml(task: &Task, launch: &Launch) -> String {
    let s = task.start;
    let boundary = s.format("%Y-%m-%dT%H:%M:%S");
    let trigger = match task.interval {
        Interval::Once => format!("<TimeTrigger><StartBoundary>{boundary}</StartBoundary><Enabled>true</Enabled></TimeTrigger>"),
        Interval::Daily => format!(
            "<CalendarTrigger><StartBoundary>{boundary}</StartBoundary><Enabled>true</Enabled><ScheduleByDay><DaysInterval>1</DaysInterval></ScheduleByDay></CalendarTrigger>"
        ),
        Interval::Weekly => format!(
            "<CalendarTrigger><StartBoundary>{boundary}</StartBoundary><Enabled>true</Enabled><ScheduleByWeek><DaysOfWeek><{0}/></DaysOfWeek><WeeksInterval>1</WeeksInterval></ScheduleByWeek></CalendarTrigger>",
            s.format("%A")
        ),
        Interval::Monthly => format!(
            "<CalendarTrigger><StartBoundary>{boundary}</StartBoundary><Enabled>true</Enabled><ScheduleByMonth><DaysOfMonth><Day>{}</Day></DaysOfMonth><Months><January/><February/><March/><April/><May/><June/><July/><August/><September/><October/><November/><December/></Months></ScheduleByMonth></CalendarTrigger>",
            s.day()
        ),
    };
    let args = launch.args.iter().map(|a| quoted_windows(a)).collect::<Vec<_>>().join(" ");
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-16\"?>\r\n<Task version=\"1.2\" xmlns=\"http://schemas.microsoft.com/windows/2004/02/mit/task\">\r\n<RegistrationInfo><Description>{}</Description></RegistrationInfo>\r\n<Triggers>{trigger}</Triggers>\r\n<Principals><Principal id=\"Author\"><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>\r\n<Settings><MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries><StartWhenAvailable>true</StartWhenAvailable><ExecutionTimeLimit>PT0S</ExecutionTimeLimit><Enabled>true</Enabled></Settings>\r\n<Actions Context=\"Author\"><Exec><Command>{}</Command><Arguments>{}</Arguments></Exec></Actions>\r\n</Task>\r\n",
        xml(&task.name),
        xml(&launch.program.display().to_string()),
        xml(&args)
    )
}

fn quoted_windows(text: &str) -> String {
    if !text.is_empty() && !text.contains([' ', '"', '\t']) { text.into() } else { format!("\"{}\"", text.replace('"', "\\\"")) }
}

/// Runs `program` and says what went wrong, if anything.
fn run(program: &str, args: &[&str], input: Option<&str>) -> Result<String, String> {
    let mut command = Command::new(program);
    command.args(args).stdin(if input.is_some() { std::process::Stdio::piped() } else { std::process::Stdio::null() });
    command.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    let mut child = command.spawn().map_err(|e| format!("Couldn't run {program}: {e}"))?;
    if let (Some(text), Some(mut stdin)) = (input, child.stdin.take()) {
        std::io::Write::write_all(&mut stdin, text.as_bytes()).map_err(|e| format!("Couldn't run {program}: {e}"))?;
    }
    let out = child.wait_with_output().map_err(|e| format!("Couldn't run {program}: {e}"))?;
    let said = String::from_utf8_lossy(&out.stdout).into_owned();
    if out.status.success() { Ok(said) } else { Err(format!("{program}: {}", String::from_utf8_lossy(&out.stderr).trim())) }
}

fn agent_file(id: &str) -> Option<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME")?);
    Some(home.join("Library").join("LaunchAgents").join(format!("{LABEL}.{id}.plist")))
}

fn windows_name(id: &str) -> String {
    format!("\\{WINDOWS_FOLDER}\\{id}")
}

fn crontab() -> String {
    // A user without a crontab is told so on stderr.
    run("crontab", &["-l"], None).unwrap_or_default()
}

/// Puts `task` in the system's scheduler, in place of an earlier entry; a task that is off is
/// taken out of it.
pub fn register(task: &Task, launch: &Launch) -> Result<(), String> {
    unregister(&task.id)?;
    if !task.enabled {
        return Ok(());
    }
    if cfg!(target_os = "macos") {
        let path = agent_file(&task.id).ok_or("There is no home folder")?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("Couldn't create {}: {e}", dir.display()))?;
        }
        std::fs::write(&path, plist(task, launch)).map_err(|e| format!("Couldn't write {}: {e}", path.display()))?;
        run("launchctl", &["load", "-w", &path.display().to_string()], None).map(drop)
    } else if cfg!(windows) {
        let file = crate::private_temp::folder("schedule").map_err(|e| e.to_string())?.join(format!("{}.xml", task.id));
        let text: Vec<u8> = std::iter::once(0xfeff).chain(windows_xml(task, launch).encode_utf16()).flat_map(u16::to_le_bytes).collect();
        std::fs::write(&file, text).map_err(|e| format!("Couldn't write {}: {e}", file.display()))?;
        let done = run("schtasks.exe", &["/Create", "/F", "/TN", &windows_name(&task.id), "/XML", &file.display().to_string()], None);
        let _ = std::fs::remove_file(&file);
        done.map(drop)
    } else {
        let all = format!("{}{}", without(&crontab(), &task.id), cron(task, launch));
        run("crontab", &["-"], Some(&all)).map(drop)
    }
}

/// Takes task `id` out of the system's scheduler, if it is there.
pub fn unregister(id: &str) -> Result<(), String> {
    if cfg!(target_os = "macos") {
        let Some(path) = agent_file(id).filter(|p| p.exists()) else { return Ok(()) };
        let _ = run("launchctl", &["unload", "-w", &path.display().to_string()], None);
        std::fs::remove_file(&path).map_err(|e| format!("Couldn't delete {}: {e}", path.display()))
    } else if cfg!(windows) {
        let name = windows_name(id);
        if run("schtasks.exe", &["/Query", "/TN", &name], None).is_err() {
            return Ok(());
        }
        run("schtasks.exe", &["/Delete", "/F", "/TN", &name], None).map(drop)
    } else {
        let now = crontab();
        let left = without(&now, id);
        if left == now { Ok(()) } else { run("crontab", &["-"], Some(&left)).map(drop) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schedule::Task;

    fn task(interval: Interval) -> Task {
        let start = chrono::NaiveDateTime::parse_from_str("2026-03-04 09:30", crate::schedule::TIME).unwrap();
        Task { id: "t1".into(), name: "Shop & blog".into(), start, interval, ..Task::default() }
    }

    #[test]
    fn each_system_gets_the_tasks_time_and_command() {
        let launch = Launch::task(PathBuf::from("/Apps/Crawl Craft/crawlcraft"), Path::new("/data/t1.json"));
        let weekly = task(Interval::Weekly);
        let p = plist(&weekly, &launch);
        assert!(p.contains("<string>/Apps/Crawl Craft/crawlcraft</string>") && p.contains("<key>Weekday</key>\n\t\t<integer>3</integer>"), "{p}");
        let line = cron(&weekly, &launch);
        assert!(line.starts_with("# crawlcraft-task t1\n30 9 * * 3 '/Apps/Crawl Craft/crawlcraft' --task /data/t1.json"), "{line}");
        let w = windows_xml(&task(Interval::Monthly), &launch);
        assert!(w.contains("<Day>4</Day>") && w.contains("Shop &amp; blog") && w.contains("<Arguments>--task /data/t1.json</Arguments>"), "{w}");
        assert!(windows_xml(&weekly, &launch).contains("<Wednesday/>"));
    }

    #[test]
    fn a_tasks_crontab_lines_are_replaced_and_others_kept() {
        let launch = Launch::task(PathBuf::from("/cc"), Path::new("/t.json"));
        let mine = cron(&task(Interval::Daily), &launch);
        let others = "MAILTO=me\n0 1 * * * backup\n";
        let all = format!("{others}{mine}");
        assert_eq!(without(&all, "t1"), others);
        assert_eq!(without(&all, "t2"), all);
    }
}
