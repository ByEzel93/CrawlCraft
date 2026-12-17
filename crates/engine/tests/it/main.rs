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
