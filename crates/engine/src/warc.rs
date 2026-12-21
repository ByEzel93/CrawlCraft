//! Archive Website as WARC: what was asked and answered, one after the other in a single file, in the format web
//! archives share (ISO 28500, version 1.0).

use std::fs::File;
use std::io::{Seek as _, Write as _};
use std::path::Path;

use chrono::{DateTime, SecondsFormat, Utc};
use crawlcraft_core::config::is_secret_header;
use url::{Position, Url};

use crate::fetch::Fetched;

/// The archive one crawl writes.
#[derive(Debug)]
pub(crate) struct Warc {
    file: File,
    /// The file's name in the archive folder.
    pub name: String,
}

/// Whether `name` is one [`Warc::create`] gives, and so stays inside the archive folder: a saved crawl can say anything.
pub(crate) fn is_name(name: &str) -> bool {
    let middle = name.strip_prefix("archive-").and_then(|n| n.strip_suffix(".warc"));
    middle.is_some_and(|m| m.chars().all(|c| c.is_ascii_digit() || matches!(c, '-' | '~')))
}

impl Warc {
    /// Starts a new file in `folder`; one that is there already is never written to.
    pub fn create(folder: &Path, now: DateTime<Utc>) -> std::io::Result<Warc> {
        std::fs::create_dir_all(folder)?;
        let stem = format!("archive-{}", now.format("%Y%m%d-%H%M%S"));
        let mut n = 1;
        let (file, name) = loop {
            let name = if n == 1 { format!("{stem}.warc") } else { format!("{stem}~{n}.warc") };
            match File::create_new(folder.join(&name)) {
                Ok(file) => break (file, name),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => n += 1,
                Err(e) => return Err(e),
            }
        };
        let mut warc = Warc { file, name: name.clone() };
        let about = format!("software: CrawlCraft {}\r\nformat: WARC File Format 1.0\r\n", env!("CARGO_PKG_VERSION"));
        let fields = [("WARC-Filename", name.as_str()), ("Content-Type", "application/warc-fields")];
        warc.append(&record("warcinfo", &new_id(), now, &fields, &[about.as_bytes()]))?;
        Ok(warc)
    }

    /// Writes the request for `url` and its answer. Request headers that carry a password, a key or a cookie are
    /// left out: such a file is made to be passed on.
    pub fn write(&mut self, url: &Url, f: &Fetched, now: DateTime<Utc>) -> std::io::Result<()> {
        let (asked, answered) = (new_id(), new_id());
        let request = head(&format!("GET {} HTTP/1.1", &url[Position::BeforePath..Position::AfterQuery]), f.asked.iter().filter(|(k, _)| !is_secret_header(k)));
        // The body is kept unpacked and in one piece, so the headers say so.
        let packed = |k: &str, v: &str| k.eq_ignore_ascii_case("content-encoding") && v.trim().eq_ignore_ascii_case("gzip");
        let framing = |k: &str| k.eq_ignore_ascii_case("content-length") || k.eq_ignore_ascii_case("transfer-encoding");
        let length = ("Content-Length".to_string(), f.body.len().to_string());
        let kept = f.headers.iter().filter(|(k, v)| !framing(k) && !packed(k, v)).chain([&length]);
        let response = head(&format!("HTTP/1.1 {} {}", f.status, f.reason), kept);

        let uri = ("WARC-Target-URI", url.as_str());
        let mut both =
            record("request", &asked, now, &[uri, ("WARC-Concurrent-To", &answered), ("Content-Type", "application/http; msgtype=request")], &[&request]);
        both.extend(record("response", &answered, now, &[uri, ("Content-Type", "application/http; msgtype=response")], &[&response, &f.body]));
        self.append(&both)
    }

    /// Adds `bytes` whole or not at all, so a full disk doesn't leave half a record for the next to follow.
    fn append(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        let end = self.file.stream_position()?;
        self.file.write_all(bytes).inspect_err(|_| {
            let _ = self.file.set_len(end).and_then(|()| self.file.seek(std::io::SeekFrom::Start(end)));
        })
    }
}

/// An HTTP message up to its body.
fn head<'a>(first: &str, headers: impl Iterator<Item = &'a (String, String)>) -> Vec<u8> {
    let mut out = format!("{}\r\n", first.trim_end());
    for (k, v) in headers {
        out.push_str(&format!("{k}: {v}\r\n"));
    }
    out.push_str("\r\n");
    out.into_bytes()
}

/// One record: its own headers, the `block` and the two empty lines that end it.
fn record(kind: &str, id: &str, now: DateTime<Utc>, fields: &[(&str, &str)], block: &[&[u8]]) -> Vec<u8> {
    let date = now.to_rfc3339_opts(SecondsFormat::Secs, true);
    let length = block.iter().map(|b| b.len()).sum::<usize>();
    let mut out = format!("WARC/1.0\r\nWARC-Type: {kind}\r\nWARC-Record-ID: {id}\r\nWARC-Date: {date}\r\n");
    for (k, v) in fields {
        out.push_str(&format!("{k}: {v}\r\n"));
    }
    out.push_str(&format!("Content-Length: {length}\r\n\r\n"));
    let mut out = out.into_bytes();
    out.reserve(length + 4);
    block.iter().for_each(|b| out.extend_from_slice(b));
    out.extend_from_slice(b"\r\n\r\n");
    out
}

/// A random UUID (version 4), as records are named.
fn new_id() -> String {
    let hex = crate::private_temp::random();
    let part = |r: std::ops::Range<usize>| hex.get(r).unwrap_or_default();
    format!("<urn:uuid:{}-{}-4{}-a{}-{}>", part(0..8), part(8..12), part(13..16), part(17..20), part(20..32))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The records of a WARC file, read by the lengths they give: each one's headers and its block.
    fn records(mut bytes: &[u8]) -> Vec<(String, String)> {
        let mut out = Vec::new();
        while !bytes.is_empty() {
            let end = bytes.windows(4).position(|w| w == b"\r\n\r\n").expect("the headers end") + 4;
            let head = String::from_utf8_lossy(&bytes[..end]).into_owned();
            let length: usize = head.lines().find_map(|l| l.strip_prefix("Content-Length: ")).expect("a length").parse().expect("a number");
            out.push((head, String::from_utf8_lossy(&bytes[end..end + length]).into_owned()));
            assert_eq!(&bytes[end + length..end + length + 4], b"\r\n\r\n", "a record ends with two empty lines");
            bytes = &bytes[end + length + 4..];
        }
        out
    }

    #[test]
    fn a_warc_holds_each_request_and_its_answer_without_secrets() {
        let dir = crate::private_temp::folder("warc").expect("folder");
        let now = DateTime::from_timestamp(1_700_000_000, 0).expect("time");
        let pair = |k: &str, v: &str| (k.to_string(), v.to_string());
        let f = Fetched {
            status: 404,
            reason: "Not Found".into(),
            headers: vec![
                pair("content-type", "text/html"),
                pair("content-encoding", "gzip"),
                pair("content-length", "3"),
                pair("transfer-encoding", "chunked"),
            ],
            asked: vec![pair("user-agent", "x"), pair("cookie", "id=1"), pair("Authorization", "Basic abc")],
            body: b"a\r\n\r\nb".to_vec(),
            body_error: None,
            too_large: false,
            transferred: 3,
            elapsed_ms: 1,
            http_version: "1.1".into(),
        };
        let url = Url::parse("https://a.test/x?y=1").expect("url");
        Warc::create(&dir, now).and_then(|mut w| w.write(&url, &f, now)).expect("written");
        Warc::create(&dir, now).expect("a second crawl in the same second gets its own file");
        assert_eq!(std::fs::read_dir(&dir).expect("folder").count(), 2);
        let found = records(&std::fs::read(dir.join("archive-20231114-221320.warc")).expect("file"));
        let _ = std::fs::remove_dir_all(&dir);

        let [info, asked, answered] = found.as_slice() else { panic!("three records: {found:?}") };
        assert!(info.0.contains("WARC-Type: warcinfo\r\n") && info.0.contains("WARC-Date: 2023-11-14T22:13:20Z\r\n"));
        assert_eq!(asked.1, "GET /x?y=1 HTTP/1.1\r\nuser-agent: x\r\n\r\n", "no cookie and no password");
        assert_eq!(answered.1, "HTTP/1.1 404 Not Found\r\ncontent-type: text/html\r\nContent-Length: 6\r\n\r\na\r\n\r\nb");
        let id = answered.0.lines().find_map(|l| l.strip_prefix("WARC-Record-ID: ")).expect("an id");
        assert!(asked.0.contains(&format!("WARC-Concurrent-To: {id}\r\n")) && id.len() == "<urn:uuid:>".len() + 36, "{id}");
        assert!(answered.0.contains("WARC-Target-URI: https://a.test/x?y=1\r\n"));
    }
}
