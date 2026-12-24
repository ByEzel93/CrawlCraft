//! Writing tables to spreadsheets in the person's Google Drive. The tables are written to temporary files first, so
//! that the crawl isn't held while Google takes its time, and sent from a thread of their own.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use crawlcraft_core::CrawlConfig;
use crawlcraft_core::config::GoogleService;
use crawlcraft_core::json::Field;
use serde_json::{Value, json};
use url::form_urlencoded;

use crate::google::{self, Account};
use crate::oauth::Trouble;
use crate::sheet::{START, number, sheet_name};

const DRIVE: &str = "www.googleapis.com";
const SHEETS: &str = "sheets.googleapis.com";
const FOLDER: &str = "application/vnd.google-apps.folder";
const SPREADSHEET: &str = "application/vnd.google-apps.spreadsheet";

/// The folder in Google Drive, unless another is chosen.
pub const DRIVE_FOLDER: &str = "CrawlCraft";
/// The folder of an [`Outbox`] with the exports it has taken in.
const SENT: &str = "sent";

/// What a spreadsheet, a cell and a sheet's name can hold.
const MOST_CELLS: u64 = 10_000_000;
const LONGEST_TEXT: usize = 50_000;
const LONGEST_NAME: usize = 100;
/// About how many bytes of rows go in one request.
const BATCH: usize = 5_000_000;
/// How often, and how long, an allowance that is used up is waited for: Google counts by the minute.
const WAITS: usize = 8;
const WAIT: Duration = Duration::from_secs(15);

/// A table that waits in a temporary file, as [`crate::sheet::write`] leaves it.
pub(crate) struct Table {
    pub file: PathBuf,
    /// What its sheet is called.
    pub name: String,
    /// The folders in Google Drive and then the spreadsheet it goes to. Tables with the same one share it.
    pub to: Vec<String>,
}

impl Table {
    /// The table at `path`, or those of the folder there. `to` says where in Google Drive one goes, by its folder and name.
    pub fn at(path: &Path, name: Option<&str>, to: impl Fn(&[String]) -> Vec<String>) -> Vec<Table> {
        let stem = |p: &Path| p.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if !path.is_dir() {
            let own = stem(path);
            return vec![Table { name: name.unwrap_or(&own).into(), to: to(std::slice::from_ref(&own)), file: path.into() }];
        }
        let folder = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let mut files: Vec<PathBuf> = std::fs::read_dir(path).into_iter().flatten().flatten().map(|f| f.path()).collect();
        files.sort();
        files.into_iter().map(|file| Table { name: stem(&file), to: to(&[folder.clone(), stem(&file)]), file }).collect()
    }
}

/// An export's tables, and what the export is called.
type Job = (String, Vec<Table>);

/// The tables on their way to Google.
pub(crate) struct Sending {
    /// Where the tables wait. It is removed once they are sent.
    pub waiting: PathBuf,
    jobs: Option<Sender<Job>>,
    done: Receiver<(String, Result<(), String>)>,
    /// How many exports aren't sent yet.
    pub left: usize,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Sending {
    /// `add` is when the crawl started, to put the rows under those the spreadsheets have.
    pub fn start(config: &CrawlConfig, add: Option<String>) -> Result<Sending, String> {
        let account = google::account(config, GoogleService::Sheets)?;
        let waiting = crate::private_temp::folder("sheets").map_err(|e| e.to_string())?;
        let ((jobs, todo), (tell, done)) = (mpsc::channel::<Job>(), mpsc::channel());
        let stop = Arc::new(AtomicBool::new(false));
        let mut books = Books { account, add, stop: Arc::clone(&stop), folders: HashMap::new(), written: HashMap::new() };
        let folder = waiting.clone();
        let thread = std::thread::spawn(move || {
            for (export, tables) in todo {
                let sent = tables.iter().try_for_each(|t| {
                    let sent = books.put(t).map_err(Trouble::words);
                    let _ = std::fs::remove_file(&t.file);
                    sent
                });
                let _ = tell.send((export, sent));
            }
            let _ = std::fs::remove_dir_all(folder);
        });
        Ok(Sending { waiting, jobs: Some(jobs), done, left: 0, stop, thread: Some(thread) })
    }

    pub fn send(&mut self, export: String, tables: Vec<Table>) {
        if let Some(jobs) = &self.jobs
            && jobs.send((export, tables)).is_ok()
        {
            self.left += 1;
        }
    }

    /// The next export that was sent or couldn't be, if one is within `wait`.
    pub fn next(&mut self, wait: Duration) -> Option<(String, Result<(), String>)> {
        if self.left == 0 {
            return None;
        }
        match self.done.recv_timeout(wait) {
            Ok(done) => {
                self.left -= 1;
                Some(done)
            }
            Err(mpsc::RecvTimeoutError::Timeout) => None,
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                self.left = 0;
                Some(("Google Sheets".into(), Err("Internal Error".into())))
            }
        }
    }
}

impl Drop for Sending {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.jobs = None;
        // With everything sent only the temporary folder is left to remove. Otherwise the request under way ends by itself.
        if self.left == 0
            && let Some(thread) = self.thread.take()
        {
            let _ = thread.join();
        }
    }
}

/// What a window's Export buttons send to Google Sheets, one export after the other.
#[derive(Default)]
pub struct Outbox {
    /// Where the exports are written first.
    folder: std::sync::OnceLock<PathBuf>,
    /// Each in a folder of its own, so the next export of the same name can already be written.
    waiting: std::collections::VecDeque<PathBuf>,
    moved: usize,
    sending: Option<Sending>,
}

impl Outbox {
    /// Where the export `file` is to be written.
    pub fn place(&self, file: &str) -> PathBuf {
        // Without a folder the export says that it couldn't be written.
        self.folder.get_or_init(|| crate::private_temp::folder("exports").unwrap_or_default()).join(file)
    }

    /// Takes in the exports written since the last time; returns their names.
    pub fn collect(&mut self) -> Result<Vec<String>, String> {
        let Some(folder) = self.folder.get().filter(|f| f.is_dir()) else { return Ok(Vec::new()) };
        let sent = folder.join(SENT);
        let mut names = Vec::new();
        for path in new_in(folder) {
            self.moved += 1;
            let own = sent.join(self.moved.to_string());
            let name = path.file_name().unwrap_or_default();
            std::fs::create_dir_all(&own).and_then(|()| std::fs::rename(&path, own.join(name))).map_err(|e| e.to_string())?;
            names.push(path.file_stem().unwrap_or_default().to_string_lossy().into_owned());
            self.waiting.push_back(own.join(name));
        }
        Ok(names)
    }

    /// Drops what an export that failed has left.
    pub fn discard(&mut self) {
        for path in self.folder.get().into_iter().flat_map(|f| new_in(f)) {
            let _ = if path.is_dir() { std::fs::remove_dir_all(path) } else { std::fs::remove_file(path) };
        }
    }

    pub fn is_busy(&self) -> bool {
        self.sending.is_some() || !self.waiting.is_empty()
    }

    /// Begins with the next export when none is under way. Returns one that was sent, by its place in Google Drive, or why
    /// it couldn't be.
    pub fn poll(&mut self, config: &CrawlConfig) -> Option<Result<String, String>> {
        if let Some(sending) = &mut self.sending {
            let (export, sent) = sending.next(Duration::ZERO)?;
            self.sending = None;
            return Some(sent.map(|()| export));
        }
        let path = self.waiting.pop_front()?;
        // Each is a run of its own, so that one of the same name takes the earlier one's place.
        match Sending::start(config, None) {
            Err(why) => {
                let _ = path.parent().map(std::fs::remove_dir_all);
                Some(Err(why))
            }
            Ok(mut sending) => {
                let tables = Table::at(&path, None, |names| [&[DRIVE_FOLDER.to_string()], names].concat());
                let name = path.file_stem().unwrap_or_default().to_string_lossy();
                sending.send(format!("{DRIVE_FOLDER}/{name}"), tables);
                self.sending = Some(sending);
                None
            }
        }
    }
}

/// What was written in an outbox's folder and isn't taken in yet.
fn new_in(folder: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(folder).into_iter().flatten().flatten().map(|f| f.path()).filter(|p| !p.ends_with(SENT)).collect()
}

impl Drop for Outbox {
    fn drop(&mut self) {
        if let Some(folder) = self.folder.get().filter(|f| f.is_dir()) {
            let _ = std::fs::remove_dir_all(folder);
        }
    }
}

/// A sheet of a spreadsheet at Google.
struct Sheet {
    id: u64,
    title: String,
    rows: u64,
    columns: u64,
}

/// How a table's sheet comes to be.
enum Place {
    /// It takes the place of everything the spreadsheet has.
    All,
    New,
    /// Under the rows of this one, which has headings or not.
    Under(usize, bool),
}

/// The spreadsheets of the person's Drive.
struct Books {
    account: Account,
    add: Option<String>,
    stop: Arc<AtomicBool>,
    /// The folders found or made, by path.
    folders: HashMap<String, String>,
    /// The spreadsheets this run has written to, by path.
    written: HashMap<String, String>,
}

impl Books {
    fn put(&mut self, t: &Table) -> Result<(), Trouble> {
        let (rows, columns) = size(&t.file).map_err(Trouble::Question)?;
        let columns = columns + u64::from(self.add.is_some());
        let path = t.to.join("/");
        let (book, first) = match self.written.get(&path) {
            Some(id) => (id.clone(), false),
            None => {
                let (name, folders) = t.to.split_last().ok_or_else(|| Trouble::Question("Internal Error".into()))?;
                let folder = self.folder(folders)?;
                (self.find_or_make(name, &folder, SPREADSHEET)?, true)
            }
        };
        let mut lines = lines(&t.file).map_err(Trouble::Question)?;
        let mut headings = lines.next().transpose().map_err(Trouble::Question)?.unwrap_or_default();
        if self.add.is_some() && !headings.is_empty() {
            headings.insert(0, START.into());
        }
        let sheets = self.sheets(&book)?;
        let name = sheet_name(1, &t.name, LONGEST_NAME);
        let place = match (&self.add, first) {
            (None, true) => Place::All,
            (None, false) => Place::New,
            (Some(_), _) => match sheets.iter().enumerate().find(|(_, s)| bare(&s.title) == bare(&name)) {
                Some((i, sheet)) => Place::Under(i, self.same_headings(&book, sheet, &headings)?),
                // A spreadsheet just made has one empty sheet.
                None => match sheets.as_slice() {
                    [only] if first && self.headings(&book, only)?.is_empty() => Place::All,
                    _ => Place::New,
                },
            },
        };
        let kept: u64 = if matches!(place, Place::All) { 0 } else { sheets.iter().map(|s| s.rows * s.columns).sum() };
        if kept + (rows + 1) * columns > MOST_CELLS {
            return Err(Trouble::Question("A Google spreadsheet can't hold more than 10,000,000 cells: choose CSV".into()));
        }
        let headed = !headings.is_empty() && !matches!(place, Place::Under(_, true));
        let (sheet, mut requests) = prepare(&sheets, &place, &t.name, (rows + u64::from(headed)).max(2), columns.max(1), !headings.is_empty());
        let (mut batch, mut bytes) = (Vec::new(), 0);
        if headed {
            batch.push(json!({"values": headings.iter().map(|h| text(h)).collect::<Vec<_>>()}));
        }
        for row in lines {
            let row = row.map_err(Trouble::Question)?;
            let cells: Vec<Value> = self.add.iter().map(|start| text(start)).chain(row.iter().map(|c| cell(c))).collect();
            let row = json!({"values": cells});
            bytes += row.to_string().len();
            batch.push(row);
            if bytes > BATCH {
                requests.push(append(sheet, std::mem::take(&mut batch)));
                self.update(&book, std::mem::take(&mut requests))?;
                bytes = 0;
            }
        }
        if !batch.is_empty() {
            requests.push(append(sheet, batch));
        }
        self.update(&book, requests)?;
        self.written.insert(path, book);
        Ok(())
    }

    /// Asks Google, again when the minute's allowance was used up. Nothing else is asked twice: rows could be added twice.
    fn ask(&self, service: &str, path: &str, body: Option<&Value>) -> Result<Value, Trouble> {
        for _ in 0..WAITS {
            if self.stop.load(Ordering::Relaxed) {
                break;
            }
            match self.account.ask(service, path, body) {
                Err(Trouble::Spent(_)) => {}
                answer => return answer,
            }
            let until = Instant::now() + WAIT;
            while Instant::now() < until && !self.stop.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        if self.stop.load(Ordering::Relaxed) { Err(Trouble::Lasting("Stopped".into())) } else { self.account.ask(service, path, body) }
    }

    /// The folder at the end of `path`; those that aren't there are made.
    fn folder(&mut self, path: &[String]) -> Result<String, Trouble> {
        let (mut at, mut known) = ("root".to_string(), String::new());
        for name in path {
            known = format!("{known}/{name}");
            at = match self.folders.get(&known) {
                Some(id) => id.clone(),
                None => self.find_or_make(name, &at, FOLDER)?,
            };
            self.folders.insert(known.clone(), at.clone());
        }
        Ok(at)
    }

    /// Google shows the app only the files it made itself, so nothing else is ever found.
    fn find_or_make(&self, name: &str, folder: &str, kind: &str) -> Result<String, Trouble> {
        let quoted = name.replace('\\', "\\\\").replace('\'', "\\'");
        let which = format!("name = '{quoted}' and '{folder}' in parents and mimeType = '{kind}' and trashed = false");
        let query = form_urlencoded::Serializer::new(String::new()).append_pair("q", &which).append_pair("fields", "files(id)").finish();
        let found = self.ask(DRIVE, &format!("drive/v3/files?{query}"), None)?;
        let first = found.field("files").as_array().and_then(|f| f.first()).cloned();
        let file = match first {
            Some(file) => file,
            None => self.ask(DRIVE, "drive/v3/files?fields=id", Some(&json!({"name": name, "mimeType": kind, "parents": [folder]})))?,
        };
        // It goes in the addresses of the next requests.
        let id = file.field("id").as_str().unwrap_or_default();
        let good = !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
        if good { Ok(id.into()) } else { Err(Trouble::Question("Google's answer has no file".into())) }
    }

    fn sheets(&self, book: &str) -> Result<Vec<Sheet>, Trouble> {
        let answer = self.ask(SHEETS, &format!("v4/spreadsheets/{book}?fields=sheets.properties(sheetId,title,gridProperties)"), None)?;
        let sheet = |s: &Value| {
            let (p, grid) = (s.field("properties"), s.field("properties").field("gridProperties"));
            // Zeros are left out of the answer.
            let n = |v: &Value| v.as_u64().unwrap_or(0);
            Sheet {
                id: n(p.field("sheetId")),
                title: p.field("title").as_str().unwrap_or_default().into(),
                rows: n(grid.field("rowCount")),
                columns: n(grid.field("columnCount")),
            }
        };
        let sheets: Vec<Sheet> = answer.field("sheets").as_array().into_iter().flatten().map(sheet).collect();
        if sheets.is_empty() { Err(Trouble::Question("Google's answer has no sheet".into())) } else { Ok(sheets) }
    }

    /// The first row of a sheet.
    fn headings(&self, book: &str, sheet: &Sheet) -> Result<Vec<String>, Trouble> {
        let range = format!("'{}'!1:1", sheet.title.replace('\'', "''"));
        let range: String = form_urlencoded::byte_serialize(range.as_bytes()).collect::<String>().replace('+', "%20");
        let answer = self.ask(SHEETS, &format!("v4/spreadsheets/{book}/values/{range}"), None)?;
        let row = answer.field("values").as_array().and_then(|r| r.first()).and_then(Value::as_array);
        Ok(row.into_iter().flatten().map(|c| c.as_str().unwrap_or_default().to_string()).collect())
    }

    /// Whether the sheet has `headings`; false when it is empty. With others its rows would no longer line up.
    fn same_headings(&self, book: &str, sheet: &Sheet, headings: &[String]) -> Result<bool, Trouble> {
        if headings.is_empty() {
            return Ok(true);
        }
        let has = self.headings(book, sheet)?;
        if has.is_empty() || has == headings {
            return Ok(!has.is_empty());
        }
        Err(Trouble::Question("its columns aren't those of this export, so nothing was added. Rename the spreadsheet to start a new one".into()))
    }

    /// Changes the spreadsheet: all of `requests` or, when one is wrong, none.
    fn update(&self, book: &str, requests: Vec<Value>) -> Result<(), Trouble> {
        if requests.is_empty() {
            return Ok(());
        }
        self.ask(SHEETS, &format!("v4/spreadsheets/{book}:batchUpdate?fields=spreadsheetId"), Some(&json!({"requests": requests}))).map(drop)
    }
}

/// The id of the sheet a table goes to, and the requests that make it ready.
fn prepare(sheets: &[Sheet], place: &Place, name: &str, rows: u64, columns: u64, headed: bool) -> (u64, Vec<Value>) {
    // The heading row stays in view.
    let grid = json!({"rowCount": rows, "columnCount": columns, "frozenRowCount": u64::from(headed)});
    match place {
        Place::All => {
            let id = sheets.first().map_or(0, |s| s.id);
            // The first sheet stays the same one, so what is linked to it goes on working.
            let mut requests: Vec<Value> = sheets.iter().skip(1).map(|s| json!({"deleteSheet": {"sheetId": s.id}})).collect();
            requests.push(json!({"updateCells": {"range": {"sheetId": id}, "fields": "userEnteredValue,userEnteredFormat.numberFormat"}}));
            requests.push(json!({"updateSheetProperties": {
                "properties": {"sheetId": id, "title": sheet_name(1, name, LONGEST_NAME), "gridProperties": grid},
                "fields": "title,gridProperties(rowCount,columnCount,frozenRowCount)",
            }}));
            (id, requests)
        }
        Place::New => {
            let id = sheets.iter().map(|s| s.id).max().unwrap_or(0) + 1;
            let numbers = sheets.iter().filter_map(|s| s.title.split_once(" - ")?.0.parse::<usize>().ok());
            let title = sheet_name(numbers.max().unwrap_or(0) + 1, name, LONGEST_NAME);
            (id, vec![json!({"addSheet": {"properties": {"sheetId": id, "title": title, "gridProperties": grid}}})])
        }
        Place::Under(i, _) => {
            let (id, has) = sheets.get(*i).map_or((0, 0), |s| (s.id, s.columns));
            let wider = json!({"updateSheetProperties": {"properties": {"sheetId": id, "gridProperties": {"columnCount": columns}}, "fields": "gridProperties.columnCount"}});
            (id, if has < columns { vec![wider] } else { Vec::new() })
        }
    }
}

/// A sheet's name without its number.
fn bare(title: &str) -> &str {
    title.split_once(" - ").map_or(title, |(_, name)| name)
}

fn append(sheet: u64, rows: Vec<Value>) -> Value {
    json!({"appendCells": {"sheetId": sheet, "rows": rows, "fields": "userEnteredValue,userEnteredFormat.numberFormat"}})
}

/// Text is stored as it is: never a formula, a date or a number.
fn text(s: &str) -> Value {
    json!({"userEnteredValue": {"stringValue": s}})
}

/// As in Excel files: plain numbers and percentages become numbers, to sort and add up.
fn cell(s: &str) -> Value {
    if s.trim().is_empty() {
        return json!({});
    }
    if let Some(n) = number(s) {
        return json!({"userEnteredValue": {"numberValue": n}});
    }
    if let Some(n) = s.strip_suffix('%').and_then(number) {
        let format = json!({"numberFormat": {"type": "PERCENT", "pattern": "0.00%"}});
        return json!({"userEnteredValue": {"numberValue": n / 100.0}, "userEnteredFormat": format});
    }
    text(if s.chars().count() > LONGEST_TEXT { "Too long for a cell of Google Sheets: choose CSV" } else { s })
}

/// The lines of a waiting table: its headings, then its rows.
fn lines(file: &Path) -> Result<impl Iterator<Item = Result<Vec<String>, String>>, String> {
    let file = File::open(file).map_err(|e| e.to_string())?;
    Ok(BufReader::new(file).lines().map(|l| serde_json::from_str(&l.map_err(|e| e.to_string())?).map_err(|e| e.to_string())))
}

/// How many rows a waiting table has below its headings, and the cells of its widest line.
fn size(file: &Path) -> Result<(u64, u64), String> {
    let (mut n, mut widest) = (0u64, 0);
    for line in lines(file)? {
        (n, widest) = (n + 1, widest.max(line?.len() as u64));
    }
    Ok((n.saturating_sub(1), widest))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cell_keeps_its_kind_and_is_never_a_formula() {
        assert_eq!(cell("200")["userEnteredValue"], json!({"numberValue": 200.0}));
        assert_eq!(cell("12.5%")["userEnteredValue"], json!({"numberValue": 0.125}));
        assert_eq!(cell("12.5%")["userEnteredFormat"]["numberFormat"]["type"], "PERCENT");
        for s in ["=1+1", "007", "%", "2026-12-24"] {
            assert_eq!(cell(s), json!({"userEnteredValue": {"stringValue": s}}));
        }
        assert_eq!(cell(" "), json!({}));
        let long = cell(&"ş".repeat(LONGEST_TEXT + 1));
        assert!(long["userEnteredValue"]["stringValue"].as_str().is_some_and(|s| s.contains("choose CSV")));
        assert_eq!(cell(&"ş".repeat(LONGEST_TEXT)), text(&"ş".repeat(LONGEST_TEXT)));
    }

    fn sheets(titles: &[&str]) -> Vec<Sheet> {
        (0u64..).zip(titles).map(|(i, t)| Sheet { id: i * 7, title: (*t).into(), rows: 5, columns: 2 }).collect()
    }

    #[test]
    fn a_new_sheet_has_an_id_and_a_number_of_its_own() {
        let (id, requests) = prepare(&sheets(&["3 - a", "Notes", "1 - b"]), &Place::New, "c", 10, 4, true);
        let made = &requests[0]["addSheet"]["properties"];
        assert_eq!((id, made["sheetId"].as_u64(), made["title"].as_str()), (15, Some(15), Some("4 - c")));
        assert_eq!(made["gridProperties"], json!({"rowCount": 10, "columnCount": 4, "frozenRowCount": 1}));
    }

    #[test]
    fn replacing_keeps_the_first_sheet_and_adding_leaves_all() {
        let has = sheets(&["1 - a", "Notes"]);
        let (id, requests) = prepare(&has, &Place::All, "b", 2, 1, false);
        assert_eq!((id, &requests[0]), (0, &json!({"deleteSheet": {"sheetId": 7}})));
        assert_eq!(requests[2]["updateSheetProperties"]["properties"]["title"], "1 - b");
        assert!(prepare(&has, &Place::Under(0, true), "a", 9, 2, true).1.is_empty(), "wide enough");
        let wider = prepare(&has, &Place::Under(1, true), "a", 9, 3, true);
        assert_eq!((wider.0, wider.1.len()), (7, 1));
    }
}
