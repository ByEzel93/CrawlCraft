//! Reads the file of SERP mode: the titles and descriptions of pages, from a CSV file or an Excel workbook.

use std::collections::HashSet;
use std::path::Path;

use crawlcraft_core::urls;

use crate::workbook::{self, Row, Sheets};

/// The endings of the files [`read`] reads.
pub const EXTENSIONS: [&str; 3] = ["csv", "xlsx", "xls"];

/// How many rows and columns the headings are looked for in.
const HEADINGS_WITHIN: u32 = 10;

/// What a column may be called, in lower case: as in a SERP Summary, as in our exports, and in Turkish.
const URL: &[&str] = &["url", "address", "adres"];
const TITLE: &[&str] = &["title", "title 1", "page title", "başlık", "sayfa başlığı"];
const DESCRIPTION: &[&str] = &["description", "meta description", "meta description 1", "açıklama", "meta açıklama", "meta açıklaması"];

/// What a page is to say in the search results.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snippet {
    pub url: String,
    pub title: String,
    pub description: String,
}

/// What a file held.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SerpFile {
    pub snippets: Vec<Snippet>,
    /// Rows left out because an earlier one has their URL.
    pub repeats: usize,
    /// Rows left out because their URL can't be read.
    pub invalid: usize,
}

/// Reads the file at `path`; an error says what is wrong with it.
pub fn read(path: &Path) -> Result<SerpFile, String> {
    if workbook::is_workbook(path) {
        return snippets(&workbook::rows(path, Sheets::First)?);
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&bytes);
    // A spreadsheet program writes the separator of the person's country.
    [',', ';', '\t'].into_iter().find_map(|separator| snippets(&workbook::csv_rows(&text, separator)).ok()).ok_or_else(no_headings)
}

fn no_headings() -> String {
    "No row among the first 10 has the headings URL, Title and Description".into()
}

/// The snippets in the rows after the headings.
fn snippets(rows: &[Row]) -> Result<SerpFile, String> {
    let near = rows.iter().enumerate().take_while(|(_, r)| r.number <= HEADINGS_WITHIN);
    let (at, [url, title, description]) = near.into_iter().find_map(|(i, r)| Some((i, columns(r)?))).ok_or_else(no_headings)?;
    let mut file = SerpFile::default();
    let mut seen = HashSet::new();
    for row in rows.iter().skip(at + 1) {
        let Some(address) = urls::parse_start(row.cell(url)).map(|u| urls::key(&u)) else {
            file.invalid += 1;
            continue;
        };
        if !seen.insert(address.clone()) {
            file.repeats += 1;
            continue;
        }
        let text = |column| row.cell(column).split_whitespace().collect::<Vec<_>>().join(" ");
        file.snippets.push(Snippet { url: address, title: text(title), description: text(description) });
    }
    if file.snippets.is_empty() { Err("No valid URLs found".into()) } else { Ok(file) }
}

/// The columns of the URL, the title and the description, when `row` has the headings of all three.
fn columns(row: &Row) -> Option<[u32; 3]> {
    let find = |names: &[&str]| {
        let named = |text: &str| names.iter().any(|n| folded(n) == folded(text));
        row.cells.iter().find(|(column, text)| *column <= HEADINGS_WITHIN && named(text)).map(|(column, _)| *column)
    };
    Some([find(URL)?, find(TITLE)?, find(DESCRIPTION)?])
}

/// The heading without what case changes: `BAŞLIK` in lower case has an `i` for its `ı`.
fn folded(heading: &str) -> String {
    heading.trim().to_lowercase().replace('ı', "i").replace('\u{307}', "")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_text(name: &str, text: &str) -> Result<SerpFile, String> {
        let path = std::env::temp_dir().join(format!("crawlcraft-serp-{}-{name}", std::process::id()));
        std::fs::write(&path, text).expect("write");
        let read = read(&path);
        let _ = std::fs::remove_file(path);
        read
    }

    #[test]
    fn the_columns_are_found_by_their_headings_in_any_order_and_case() {
        let file = read_text(
            "a.csv",
            "\u{feff}Our pages\n\nTITLE,Notes,description,Url\n\"Shoes, red\",x,\"Says \"\"hi\"\"\nthere\",https://a.test/\nBags,,,b.test\n",
        )
        .expect("read");
        let [shoes, bags] = file.snippets.as_slice() else { panic!("{file:?}") };
        assert_eq!((shoes.url.as_str(), shoes.title.as_str(), shoes.description.as_str()), ("https://a.test/", "Shoes, red", "Says \"hi\" there"));
        assert_eq!((bags.url.as_str(), bags.title.as_str(), bags.description.as_str()), ("https://b.test/", "Bags", ""));
        for headings in ["Address;Title 1;Title 1 Length;Meta Description 1", "ADRES;BAŞLIK;x;AÇIKLAMA", "Adres;Başlık;x;Meta Açıklaması"] {
            let same = read_text("b.csv", &format!("{headings}\nhttps://a.test/;T;1;D\n")).expect(headings);
            assert_eq!(same.snippets, [Snippet { url: "https://a.test/".into(), title: "T".into(), description: "D".into() }], "{headings}");
        }
    }

    #[test]
    fn repeats_and_rows_without_a_url_are_left_out_and_counted() {
        let file =
            read_text("c.csv", "url,title,description\nhttps://a.test/,First,\nhttps://a.test/,Second,\nnot a url,x,y\nhttps://b.test/,B,\n").expect("read");
        assert_eq!(file.snippets.iter().map(|s| s.title.as_str()).collect::<Vec<_>>(), ["First", "B"]);
        assert_eq!((file.repeats, file.invalid), (1, 1));
    }

    #[test]
    fn a_file_without_the_headings_is_refused() {
        let far = format!("{}url,title,description\nhttps://a.test/,T,D\n", "x\n".repeat(HEADINGS_WITHIN as usize));
        for text in ["", "url,title\nhttps://a.test/,T\n", &far] {
            assert_eq!(read_text("d.csv", text), Err(no_headings()), "{text:?}");
        }
        assert!(read_text("e.csv", "url,title,description\n").is_err(), "headings and no URL");
        assert!(read(Path::new("/nowhere/at/all.csv")).is_err());
    }
}
