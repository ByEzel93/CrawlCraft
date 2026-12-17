//! Engine integration tests against a small local HTTP server.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;

use crawlcraft_engine::{Command, CrawlMode, Session};

/// Serves pages that all link to `/linked`; returns the base URL.
fn serve() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr");
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(&stream);
            let mut first = String::new();
            let _ = reader.read_line(&mut first);
            let mut line = String::new();
            while reader.read_line(&mut line).is_ok_and(|n| n > 2) {
                line.clear();
            }
            let path = first.split_whitespace().nth(1).unwrap_or("/").to_string();
            let (status, body) = if path == "/robots.txt" {
                ("404 Not Found", String::new())
            } else {
                ("200 OK", format!("<html><head><title>{path}</title></head><body><a href=\"/linked\">x</a></body></html>"))
            };
            let mut s = &stream;
            let _ = write!(s, "HTTP/1.1 {status}\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        }
    });
    format!("http://{addr}")
}

#[test]
fn list_mode_crawls_only_the_list_and_keeps_its_order() {
    let base = serve();
    let mut s = Session::default();
    let text = format!("{base}/c\n{base}/a\n{base}/c\n{base}/b\n");
    s.dispatch(Command::StartList(text)).expect("start");
    s.wait(|_| {});
    assert_eq!(s.mode(), CrawlMode::List);
    let (crawled, order) = s.with_data(|d| (d.records.iter().map(|r| r.address.clone()).collect::<Vec<_>>(), d.list_order.clone()));
    assert!(!crawled.iter().any(|u| u.ends_with("/linked")), "links of listed pages are not followed: {crawled:?}");
    assert_eq!(crawled.len(), 3);
    let ends: Vec<&str> = order.iter().map(|u| u.rsplit('/').next().unwrap_or("")).collect();
    assert_eq!(ends, ["c", "a", "b"]);
}

#[test]
fn spider_mode_still_follows_links() {
    let base = serve();
    let mut s = Session::default();
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    s.wait(|_| {});
    let found = s.with_data(|d| d.records.iter().any(|r| r.address.ends_with("/linked")));
    assert!(found);
}

#[test]
fn crawling_a_url_again_replaces_its_row() {
    let base = serve();
    let mut s = Session::default();
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    s.wait(|_| {});
    let before = s.with_data(|d| d.records.len());
    let linked = format!("{base}/linked");
    s.dispatch(Command::Respider(vec![linked.clone()])).expect("respider");
    s.wait(|_| {});
    let (after, found, indexed) = s.with_data(|d| (d.records.len(), d.records.iter().filter(|r| r.address == linked).count(), d.get(&linked).is_some()));
    assert_eq!(after, before, "the row is replaced, not added");
    assert_eq!(found, 1);
    assert!(indexed, "the index points at the new row");
}

#[test]
fn removed_urls_leave_the_results_with_their_links() {
    let base = serve();
    let mut s = Session::default();
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    s.wait(|_| {});
    let linked = format!("{base}/linked");
    s.dispatch(Command::Remove(vec![linked.clone()])).expect("remove");
    let (row, links_from, start_indexed) =
        s.with_data(|d| (d.get(&linked).is_some(), d.links.iter().any(|l| l.from == linked), d.get(&format!("{base}/")).is_some()));
    assert!(!row && !links_from);
    assert!(start_indexed, "the other rows stay reachable through the index");
}

#[test]
fn link_tables_of_several_urls_are_put_together_and_exported_whole() {
    let base = serve();
    let mut s = Session::default();
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    s.wait(|_| {});
    let (start, linked) = (format!("{base}/"), format!("{base}/linked"));
    let one = s.with_data(|d| crawlcraft_engine::links::rows(d, crawlcraft_engine::LinkTable::Inlinks, std::slice::from_ref(&linked), usize::MAX).len());
    let both = s.with_data(|d| crawlcraft_engine::links::rows(d, crawlcraft_engine::LinkTable::Inlinks, &[linked.clone(), start.clone()], usize::MAX).len());
    let start_only = s.with_data(|d| crawlcraft_engine::links::rows(d, crawlcraft_engine::LinkTable::Inlinks, std::slice::from_ref(&start), usize::MAX).len());
    assert!(one > 0);
    assert_eq!(both, one + start_only);
    let path = std::env::temp_dir().join(format!("crawlcraft-inlinks-{}.csv", std::process::id()));
    s.dispatch(Command::ExportLinks { table: crawlcraft_engine::LinkTable::Inlinks, urls: vec![linked, start], path: path.clone() }).expect("export");
    let lines = std::fs::read_to_string(&path).expect("read").lines().count();
    let _ = std::fs::remove_file(&path);
    assert_eq!(lines, both + 1, "a header and every row");
}
