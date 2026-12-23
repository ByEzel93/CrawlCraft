//! Reads the file of a URL list: text, a CSV or TSV export, an XML sitemap or an Excel workbook.

use std::path::Path;

use crawlcraft_core::urls;

use crate::workbook::{self, Sheets};

/// The endings of the files [`read`] reads.
pub const EXTENSIONS: [&str; 6] = ["txt", "csv", "tsv", "xlsx", "xls", "xml"];

/// The list in the file at `path`, for [`urls::read_url_list`]; an error says why it can't be read.
pub fn read(path: &Path) -> Result<String, String> {
    if workbook::is_workbook(path) {
        let rows = workbook::rows(path, Sheets::All)?;
        return Ok(urls::list_rows_text(rows.iter().map(|r| r.cells.iter().map(|(_, text)| text.as_str()))));
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    Ok(urls::list_file_text(path, String::from_utf8_lossy(&bytes).into_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_reads_the_same_from_every_kind_of_file() {
        let mut book = rust_xlsxwriter::Workbook::new();
        let sheet = book.add_worksheet();
        for (row, cells) in [["Address", "Status"], ["https://a.test/x", "200"], ["https://b.test/", "404"]].iter().enumerate() {
            for (column, text) in cells.iter().enumerate() {
                sheet.write_string(row as u32, column as u16, *text).expect("cell");
            }
        }
        let csv = b"Address,Status\nhttps://a.test/x,200\nhttps://b.test/,404\n".to_vec();
        let files = [
            ("txt", b"https://a.test/x\nhttps://b.test/\n".to_vec()),
            ("csv", csv.clone()),
            ("tsv", String::from_utf8_lossy(&csv).replace(',', "\t").into_bytes()),
            ("xlsx", book.save_to_buffer().expect("save")),
            ("xml", b"<urlset><url><loc>https://a.test/x</loc></url><url><loc>https://b.test/</loc></url></urlset>".to_vec()),
        ];
        for (ext, bytes) in files {
            assert!(EXTENSIONS.contains(&ext), "the picker offers .{ext}");
            let path = std::env::temp_dir().join(format!("crawlcraft-list-file-{}.{ext}", std::process::id()));
            std::fs::write(&path, bytes).expect("write");
            let list = urls::read_url_list(&read(&path).expect("read"));
            assert_eq!(list.urls.iter().map(url::Url::as_str).collect::<Vec<_>>(), ["https://a.test/x", "https://b.test/"], ".{ext}");
            let _ = std::fs::remove_file(path);
        }
    }
}
