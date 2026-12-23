//! Reads the cells of tables: Excel workbooks, .xlsx and .xls, and the text of CSV files.

use std::io::{BufReader, Read, Seek};
use std::path::Path;

use calamine::{Data, Reader, Xls, Xlsx};

/// A row of a sheet that says something.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Row {
    /// Its number in the sheet, from 1.
    pub number: u32,
    /// The cells that say something, each with its column's number, from 1.
    pub cells: Vec<(u32, String)>,
}

impl Row {
    /// What column `column` says; nothing for an empty cell.
    pub fn cell(&self, column: u32) -> &str {
        self.cells.iter().find(|(c, _)| *c == column).map_or("", |(_, text)| text)
    }
}

/// Which sheets of a workbook are read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sheets {
    First,
    All,
}

/// Whether the file is an Excel workbook, by its ending.
pub fn is_workbook(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("xlsx") || e.eq_ignore_ascii_case("xls"))
}

/// The rows of the workbook at `path`, sheet after sheet.
pub fn rows(path: &Path, sheets: Sheets) -> Result<Vec<Row>, String> {
    let read = || {
        let mut file = BufReader::new(std::fs::File::open(path).map_err(|e| e.to_string())?);
        let mut start = Vec::new();
        file.by_ref().take(2).read_to_end(&mut start).map_err(|e| e.to_string())?;
        file.rewind().map_err(|e| e.to_string())?;
        // By what it holds: programs save one kind under the other's name.
        if start == b"PK" { xlsx(file, sheets) } else { xls(file, sheets) }
    };
    // A damaged file may trip the reader up; that mustn't take the crawl shown with it.
    std::panic::catch_unwind(read).unwrap_or_else(|_| Err("the workbook is damaged".into()))
}

/// The rows of a CSV file with `separator` between its cells. A cell between quotes may hold
/// separators and line ends; a doubled quote in it is one.
pub fn csv_rows(text: &str, separator: char) -> Vec<Row> {
    let mut rows = Vec::new();
    let (mut at, mut cell, mut quoted) = ((0, 0), String::new(), false);
    let mut chars = text.trim_start_matches('\u{feff}').chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => cell.extend(chars.next()),
            '"' if quoted => quoted = false,
            '"' if cell.trim().is_empty() => (quoted, cell) = (true, String::new()),
            '\r' if !quoted && chars.peek() == Some(&'\n') => {}
            '\n' if !quoted => {
                add(&mut rows, 0, at, std::mem::take(&mut cell));
                at = (at.0 + 1, 0);
            }
            c if c == separator && !quoted => {
                add(&mut rows, 0, at, std::mem::take(&mut cell));
                at.1 += 1;
            }
            c => cell.push(c),
        }
    }
    add(&mut rows, 0, at, cell);
    rows
}

fn wanted(names: Vec<String>, sheets: Sheets) -> impl Iterator<Item = String> {
    let n = if sheets == Sheets::First { 1 } else { names.len() };
    names.into_iter().take(n)
}

fn xlsx(file: impl Read + Seek, sheets: Sheets) -> Result<Vec<Row>, String> {
    let mut book = Xlsx::new(file).map_err(|e| e.to_string())?;
    let mut rows = Vec::new();
    for name in wanted(book.sheet_names(), sheets) {
        // Cell by cell: a sheet with one far away would be mostly empty cells.
        let mut cells = match book.worksheet_cells_reader(&name) {
            Ok(cells) => cells,
            // A chart has a sheet of its own.
            Err(_) if sheets == Sheets::All => continue,
            Err(e) => return Err(e.to_string()),
        };
        let first = rows.len();
        while let Some(cell) = cells.next_cell().map_err(|e| e.to_string())? {
            add(&mut rows, first, cell.get_position(), Data::from(cell.get_value().clone()).to_string());
        }
    }
    Ok(rows)
}

fn xls(file: impl Read + Seek, sheets: Sheets) -> Result<Vec<Row>, String> {
    let mut book = Xls::new(file).map_err(|e| e.to_string())?;
    let mut rows = Vec::new();
    for name in wanted(book.sheet_names(), sheets) {
        let range = book.worksheet_range(&name).map_err(|e| e.to_string())?;
        let (top, left) = range.start().unwrap_or_default();
        let first = rows.len();
        for (row, column, value) in range.used_cells() {
            add(&mut rows, first, (top + row as u32, left + column as u32), value.to_string());
        }
    }
    Ok(rows)
}

/// Adds a cell to the rows of its sheet, which start at `first`.
fn add(rows: &mut Vec<Row>, first: usize, (row, column): (u32, u32), text: String) {
    if text.trim().is_empty() {
        return;
    }
    let cell = (column + 1, text);
    let begun = rows.len() > first;
    match rows.last_mut().filter(|r| begun && r.number == row + 1) {
        Some(last) => last.cells.push(cell),
        None => rows.push(Row { number: row + 1, cells: vec![cell] }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!("crawlcraft-workbook-{}-{name}", std::process::id()));
        std::fs::write(&path, bytes).expect("write");
        path
    }

    /// Two sheets: a table that starts in B2 with a far away cell, and one address.
    fn book() -> Vec<u8> {
        let mut book = rust_xlsxwriter::Workbook::new();
        let sheet = book.add_worksheet();
        for (row, column, text) in [(1, 1, "URL"), (1, 2, "Title"), (3, 1, "https://a.test/?x=1,2"), (3, 2, "Bir başlık"), (1_048_575, 16_383, "far")] {
            sheet.write_string(row, column, text).expect("cell");
        }
        sheet.write_number(3, 3, 42).expect("cell");
        book.add_worksheet().write_string(0, 0, "https://b.test/").expect("cell");
        book.save_to_buffer().expect("save")
    }

    #[test]
    fn a_workbook_is_read_by_rows_with_the_numbers_of_their_cells() {
        let path = write("rows.xlsx", &book());
        let first = rows(&path, Sheets::First).expect("read");
        assert_eq!(first.iter().map(|r| r.number).collect::<Vec<_>>(), [2, 4, 1_048_576], "empty rows are left out");
        assert_eq!(first[1].cells, [(2, "https://a.test/?x=1,2".into()), (3, "Bir başlık".into()), (4, "42".into())]);
        assert_eq!((first[1].cell(3), first[1].cell(1)), ("Bir başlık", ""));
        let all = rows(&path, Sheets::All).expect("read");
        assert_eq!(all.len(), first.len() + 1, "the second sheet has a row of its own");
        let misnamed = write("rows.xls", &book());
        assert_eq!(rows(&misnamed, Sheets::All).expect("read"), all, "what it holds counts, not its name");
        let _ = (std::fs::remove_file(path), std::fs::remove_file(misnamed));
    }

    #[test]
    fn a_csv_file_is_read_by_rows_with_its_quotes_undone() {
        let rows = csv_rows("\u{feff}a, \"b, \"\"c\"\"\nd\" ,,e\r\n\r\nf", ',');
        assert_eq!(rows.iter().map(|r| r.number).collect::<Vec<_>>(), [1, 3]);
        assert_eq!(rows[0].cells, [(1, "a".into()), (2, "b, \"c\"\nd ".into()), (4, "e".into())]);
        assert_eq!(rows[1].cell(1), "f");
        assert!(csv_rows("\"never closed, x\n", ',').len() == 1 && csv_rows("", ',').is_empty());
    }

    #[test]
    fn a_damaged_workbook_is_an_error_and_no_crash() {
        let whole = book();
        let step = whole.len() / 60 + 1;
        for (i, end) in (0..whole.len()).step_by(step).enumerate() {
            let cut = write(&format!("cut-{i}.xlsx"), whole.get(..end).unwrap_or_default());
            assert!(rows(&cut, Sheets::All).is_err(), "cut at {end}");
            let mut flipped = whole.clone();
            flipped.iter_mut().skip(end).take(8).for_each(|b| *b ^= 0x5a);
            let bad = write(&format!("bad-{i}.xlsx"), &flipped);
            let _ = rows(&bad, Sheets::All);
            let _ = (std::fs::remove_file(cut), std::fs::remove_file(bad));
        }
        let ole = write("ole.xls", &[&[0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1][..], &[0xff; 4096]].concat());
        assert!(rows(&ole, Sheets::First).is_err());
        let _ = std::fs::remove_file(ole);
    }
}
