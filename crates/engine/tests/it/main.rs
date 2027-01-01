//! Engine integration tests against a small local HTTP server.

#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "test helpers: a failed setup step should panic and fail the test, and a reply's JSON is read by key"
)]

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;

use crawlcraft_engine::sheet::Format;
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
fn a_crawl_again_stopped_early_keeps_the_old_rows() {
    let base = serve();
    let mut s = Session::default();
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    s.wait(|_| {});
    let (home, linked) = (format!("{base}/"), format!("{base}/linked"));
    s.respider(&[home.clone(), linked.clone()]).expect("respider");
    s.stop();
    let kept = s.with_data(|d| d.crawled(&home).is_some() && d.crawled(&linked).is_some());
    assert!(kept, "the rows stay until their new ones are read");
}

#[test]
fn a_crawl_again_that_cannot_start_its_browser_keeps_the_old_rows() {
    let base = serve();
    let mut s = Session::default();
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    s.wait(|_| {});
    let urls = |s: &Session| s.with_data(|d| d.records.iter().map(|r| r.address.clone()).collect::<Vec<_>>());
    let before = urls(&s);
    let mut c = s.config();
    c.render.mode = crawlcraft_core::Rendering::JavaScript;
    c.system.browser = Some(format!("{base}/no-such-browser"));
    s.dispatch(Command::SetConfig(Box::new(c))).expect("config");
    assert!(s.respider(&[format!("{base}/linked")]).is_err(), "the browser can't be started");
    assert_eq!(urls(&s), before, "and the results stay");

    let mut c = s.config();
    (c.system.browser, c.system.no_browser) = (None, true);
    s.dispatch(Command::SetConfig(Box::new(c))).expect("config");
    let why = s.respider(&[format!("{base}/linked")]).expect_err("no browser may be started");
    assert!(why.contains("turned off"), "{why}");
}

#[test]
fn a_saved_crawl_opens_with_the_same_results_and_can_be_crawled_on() {
    let base = serve();
    let mut s = Session::default();
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    s.wait(|_| {});
    let dir = std::env::temp_dir().join(format!("crawlcraft-saved-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    let file = dir.join("site.crawlcraft");
    s.dispatch(Command::SaveCrawl(file.clone())).expect("save");
    let urls = |s: &Session| s.with_data(|d| d.records.iter().map(|r| r.address.clone()).collect::<Vec<_>>());
    let counts = |s: &mut Session| (s.filter_counts().total, s.filter_counts().internal);

    let mut opened = Session::default();
    opened.dispatch(Command::OpenCrawl(file.clone())).expect("open");
    assert_eq!(urls(&opened), urls(&s), "the same URLs in the same order");
    assert_eq!(counts(&mut opened), counts(&mut s), "the same tab counts");
    assert_eq!(opened.start_url(), s.start_url());

    let linked = format!("{base}/linked");
    opened.dispatch(Command::Respider(vec![linked.clone()])).expect("an opened crawl can be crawled again");
    opened.wait(|_| {});
    assert_eq!(urls(&opened).len(), urls(&s).len(), "crawling a URL again replaces it and fetches nothing already found");

    std::fs::write(dir.join("other.crawlcraft"), b"not a crawl").expect("write");
    assert!(opened.dispatch(Command::OpenCrawl(dir.join("other.crawlcraft"))).is_err(), "another file is refused");
    assert_eq!(urls(&opened).len(), urls(&s).len(), "and the open crawl stays");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_file_of_titles_is_shown_without_asking_for_a_page() {
    use crawlcraft_core::{FilterId, TabId};
    use crawlcraft_engine::reports::Report;
    let site = TcpListener::bind("127.0.0.1:0").expect("bind");
    site.set_nonblocking(true).expect("nonblocking");
    let base = format!("http://{}", site.local_addr().expect("addr"));
    let dir = std::env::temp_dir().join(format!("crawlcraft-serp-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("folder");
    let file = dir.join("titles.csv");
    let long = "word ".repeat(60);
    std::fs::write(&file, format!("URL,Title,Description\n{base}/a,Shoes,{long}\n{base}/b,Shoes,\n{base}/a,Again,\n")).expect("write");
    let mut s = Session::default();
    s.dispatch(Command::OpenSerp(dir.join("none.csv"))).expect_err("no such file");
    s.dispatch(Command::OpenSerp(file)).expect("open");
    assert_eq!((s.mode(), s.progress().completed, s.progress().total), (CrawlMode::Serp, 2, 2));
    let mut rows = |tab, filter| s.filter_counts().get(tab, filter);
    assert_eq!((rows(TabId::PageTitles, FilterId::All), rows(TabId::PageTitles, FilterId::Duplicate)), (2, 2));
    assert_eq!((rows(TabId::MetaDescription, FilterId::Missing), rows(TabId::MetaDescription, FilterId::OverPixels)), (1, 1));

    let report = dir.join("serp.csv");
    s.dispatch(Command::ExportReport(Report::SerpSummary, report.clone())).expect("report");
    let mut again = Session::default();
    again.dispatch(Command::OpenSerp(report)).expect("a SERP Summary can be brought back in");
    assert_eq!(again.progress().completed, 2);

    let saved = dir.join("saved.crawlcraft");
    s.dispatch(Command::SaveCrawl(saved.clone())).expect("save");
    again.dispatch(Command::OpenCrawl(saved)).expect("open");
    assert_eq!((again.mode(), again.progress().completed), (CrawlMode::Serp, 2));
    for s in [&mut s, &mut again] {
        s.dispatch(Command::Respider(vec![format!("{base}/a")])).expect_err("nothing is crawled in this mode");
    }
    assert!(site.accept().is_err(), "no page was asked for");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_crawl_keeps_that_a_task_started_it() {
    use crawlcraft_engine::library;
    let base = serve();
    let dir = std::env::temp_dir().join(format!("crawlcraft-trigger-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let scheduled = |id: &str| library::list(&dir).into_iter().find(|(i, _)| i == id).map(|(_, e)| e.is_scheduled());
    let mut s = Session::default();
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    s.started_by_task();
    s.wait(|_| {});
    s.save_to_library(&dir, "task", false).expect("save");
    assert_eq!(scheduled("task"), Some(true), "also in a window");

    let mut opened = Session::default();
    opened.dispatch(Command::LibraryOpen { dir: dir.clone(), id: "task".into() }).expect("open");
    opened.save_to_library(&dir, "task", false).expect("save");
    opened.save_to_library(&dir, "copy", false).expect("save");
    assert_eq!((scheduled("task"), scheduled("copy")), (Some(true), Some(true)), "saved again by hand, also as another crawl");

    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    s.wait(|_| {});
    s.save_to_library(&dir, "next", false).expect("save");
    s.save_to_library(&dir, "task", false).expect("save");
    assert_eq!((scheduled("next"), scheduled("task")), (Some(false), Some(false)), "the crawl after it was started by hand, also in the place of the first");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_library_crawl_is_saved_listed_opened_and_deleted() {
    use crawlcraft_engine::library;
    let base = serve();
    let mut s = Session::default();
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    s.wait(|_| {});
    let dir = std::env::temp_dir().join(format!("crawlcraft-library-trip-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let found = s.with_data(|d| d.records.len());
    assert_eq!(s.save_to_library(&dir, "site-1", false), Ok(found));
    let listed = library::list(&dir);
    assert!(!listed[0].1.is_scheduled(), "no task started it");
    assert_eq!(listed.iter().map(|(id, e)| (id.as_str(), e.urls)).collect::<Vec<_>>(), [("site-1", found)]);
    let (status, percent) = (listed[0].1.status, listed[0].1.percent);
    assert_eq!((status, percent), (library::Status::Finished, Some(100.0)), "every URL found was crawled");
    assert!(library::file(&dir, "site-1").is_file());

    let mut opened = Session::default();
    opened.dispatch(Command::OpenCrawl(library::file(&dir, "site-1"))).expect("open");
    assert_eq!(opened.with_data(|d| d.records.len()), found, "the saved crawl opens with the same URLs");

    library::delete(&dir, "site-1").expect("delete");
    assert!(!library::file(&dir, "site-1").exists(), "its file is removed");
    assert!(library::list(&dir).is_empty(), "and its line leaves the index");
    assert!(library::delete(&dir, "site-1").is_err(), "a crawl that is gone can't be deleted again");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_library_knows_how_far_a_crawl_got() {
    use crawlcraft_engine::library::{self, Status};
    let base = serve_with(|path| {
        std::thread::sleep(std::time::Duration::from_millis(20));
        let n: u32 = path.trim_start_matches('/').parse().unwrap_or(0);
        format!("<html><body><a href=\"/{}\">next</a></body></html>", n + 1)
    });
    let dir = std::env::temp_dir().join(format!("crawlcraft-how-far-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut s = Session::default();
    let saved = |s: &mut Session| {
        s.save_to_library(&dir, "a", false).expect("save");
        let (_, e) = library::list(&dir).remove(0);
        (e.status, e.percent.is_some_and(|p| p < 100.0))
    };
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    while s.with_data(|d| d.records.is_empty()) {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    s.dispatch(Command::Pause).expect("pause");
    assert_eq!(saved(&mut s), (Status::Paused, true));
    s.dispatch(Command::Stop).expect("stop");
    assert_eq!(saved(&mut s), (Status::Interrupted, true));
    let mut opened = Session::default();
    opened.dispatch(Command::OpenCrawl(library::file(&dir, "a"))).expect("open");
    assert_eq!(saved(&mut opened), (Status::Interrupted, true), "the file remembers it");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn export_names_follow_the_crawl_in_the_library() {
    use crawlcraft_engine::library;
    let base = serve();
    let dir = std::env::temp_dir().join(format!("crawlcraft-names-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut s = Session::default();
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    s.wait(|_| {});
    let of = |s: &Session| {
        let n = s.names();
        (n.domain, n.name, n.project)
    };
    let made = crawlcraft_engine::export_name::crawl_name(&format!("{base}/"));
    let host = "127.0.0.1".to_string();
    assert_eq!(of(&s), (host.clone(), made.clone(), String::new()));
    s.save_to_library(&dir, "a", false).expect("save");
    assert_eq!(of(&s), (host.clone(), made.clone(), String::new()), "nobody named it yet");
    library::rename(&dir, "a", "Spring").expect("rename");
    library::new_project(&dir, "Shop", &["a".into()]).expect("project");
    assert_eq!(of(&s), (host.clone(), "Spring".into(), "Shop".into()));

    let mut opened = Session::default();
    opened.dispatch(Command::LibraryOpen { dir: dir.clone(), id: "a".into() }).expect("open");
    assert_eq!(of(&opened), (host, "Spring".into(), "Shop".into()));
    assert_eq!(opened.names().started, s.names().started, "the crawl's own time, not now");

    opened.dispatch(Command::StartList(format!("{base}/linked"))).expect("list");
    opened.wait(|_| {});
    let (domain, name, project) = of(&opened);
    assert_eq!((domain.as_str(), project.as_str()), ("list", ""), "a new crawl isn't the one in the library");
    assert_ne!(name, "Spring");
    let _ = std::fs::remove_dir_all(&dir);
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
    let one = s.with_data(|d| {
        crawlcraft_engine::links::rows(d, crawlcraft_engine::LinkTable::Inlinks, std::slice::from_ref(&linked), &Default::default(), usize::MAX).len()
    });
    let both = s.with_data(|d| {
        crawlcraft_engine::links::rows(d, crawlcraft_engine::LinkTable::Inlinks, &[linked.clone(), start.clone()], &Default::default(), usize::MAX).len()
    });
    let start_only = s.with_data(|d| {
        crawlcraft_engine::links::rows(d, crawlcraft_engine::LinkTable::Inlinks, std::slice::from_ref(&start), &Default::default(), usize::MAX).len()
    });
    assert!(one > 0);
    assert_eq!(both, one + start_only);
    let path = std::env::temp_dir().join(format!("crawlcraft-inlinks-{}.csv", std::process::id()));
    s.dispatch(Command::ExportLinks { table: crawlcraft_engine::LinkTable::Inlinks, urls: vec![linked, start], view: Default::default(), path: path.clone() })
        .expect("export");
    let lines = std::fs::read_to_string(&path).expect("read").lines().count();
    let _ = std::fs::remove_file(&path);
    assert_eq!(lines, both + 1, "a header and every row");
}

/// Serves a home page linking to five blog posts and an about page.
fn serve_blog() -> String {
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
            let body = if path == "/" {
                (1..=5).map(|i| format!(r#"<a href="/blog/{i}">{i}</a>"#)).collect::<String>() + r#"<a href="/about">a</a>"#
            } else {
                "page".to_string()
            };
            let status = if path == "/robots.txt" { "404 Not Found" } else { "200 OK" };
            let mut s = &stream;
            let _ = write!(s, "HTTP/1.1 {status}\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        }
    });
    format!("http://{addr}")
}

#[test]
fn a_url_path_limit_caps_the_urls_its_pattern_matches() {
    let base = serve_blog();
    let mut s = Session::default();
    let mut c = s.config();
    c.path_limits = vec![(".*/blog/.*".into(), 2)];
    s.dispatch(Command::SetConfig(Box::new(c))).expect("config");
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    s.wait(|_| {});
    let urls: Vec<String> = s.with_data(|d| d.records.iter().map(|r| r.address.clone()).collect());
    assert_eq!(urls.iter().filter(|u| u.contains("/blog/")).count(), 2, "two blog posts at most: {urls:?}");
    assert!(urls.iter().any(|u| u.ends_with("/about")), "other URLs aren't limited: {urls:?}");
}

/// Serves a home page linking to `/first` and `/second`. Until `open`, the first asks for a wait of a
/// second and the second for one of an hour.
fn serve_limited(open: std::sync::Arc<std::sync::atomic::AtomicBool>) -> String {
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
            let wait = match first.split_whitespace().nth(1) {
                _ if open.load(std::sync::atomic::Ordering::SeqCst) => None,
                Some("/first") => Some(1),
                Some("/second") => Some(3600),
                _ => None,
            };
            let status = wait.map_or("200 OK".to_string(), |s| format!("429 Too Many Requests\r\nRetry-After: {s}"));
            let body = r#"<a href="/first">1</a><a href="/second">2</a>"#;
            let mut s = &stream;
            let _ = write!(s, "HTTP/1.1 {status}\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        }
    });
    format!("http://{addr}")
}

#[test]
fn a_crawl_whose_host_wants_a_long_wait_pauses_and_goes_on_when_resumed() {
    let open = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let base = serve_limited(open.clone());
    let status = |s: &Session, path: &str| s.with_data(|d| d.crawled(&format!("{base}{path}")).map(|r| r.status_code));
    let mut s = Session::default();
    s.dispatch(Command::SetConfig(Box::new(crawlcraft_core::CrawlConfig { max_threads: 1, ..s.config() }))).expect("config");
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    let began = std::time::Instant::now();
    while s.unavailable().is_empty() {
        assert!(began.elapsed().as_secs() < 60, "never paused");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(s.state(), crawlcraft_engine::SpiderState::Paused);
    assert_eq!(status(&s, "/second"), Some(429), "its last answer is kept");
    assert_eq!(status(&s, "/first"), None, "still to be tried again");
    open.store(true, std::sync::atomic::Ordering::SeqCst);
    s.dispatch(Command::Resume).expect("resume");
    s.wait(|_| {});
    assert_eq!(status(&s, "/first"), Some(200));
    assert!(s.unavailable().is_empty());
}

/// Serves `page(base)` as the body of every path, with `kind` as its Content-Type; returns the base URL.
fn serve_bytes(kind: &'static str, page: fn(&str) -> Vec<u8>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("addr"));
    let served = base.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(&stream);
            let mut first = String::new();
            let _ = reader.read_line(&mut first);
            let mut line = String::new();
            while reader.read_line(&mut line).is_ok_and(|n| n > 2) {
                line.clear();
            }
            let body = page(&served);
            let mut s = &stream;
            let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let _ = s.write_all(&body);
        }
    });
    base
}

#[test]
fn a_page_is_read_in_the_charset_its_header_names() {
    let base = serve_bytes("text/html; charset=windows-1252", |_| b"<html><head><title>Caf\xE9</title></head><body>Caf\xE9</body></html>".to_vec());
    let mut s = Session::default();
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    s.wait(|_| {});
    let titles = s.with_data(|d| d.records.iter().find(|r| r.address == format!("{base}/")).map(|r| r.titles.clone()));
    assert_eq!(titles, Some(vec!["Café".to_string()]));
}

#[test]
fn a_page_names_its_charset_in_a_meta_tag_when_its_header_does_not() {
    let base = serve_bytes("text/html", |_| {
        b"<html><head><meta http-equiv=\"Content-Type\" content=\"text/html; charset=Shift_JIS\"><title>\x93\xFA\x96\x7B</title></head></html>".to_vec()
    });
    let mut s = Session::default();
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    s.wait(|_| {});
    let titles = s.with_data(|d| d.records.iter().find(|r| r.address == format!("{base}/")).map(|r| r.titles.clone()));
    assert_eq!(titles, Some(vec!["日本".to_string()]));
}

#[test]
fn robots_txt_is_read_in_the_charset_its_header_names() {
    let base = serve_bytes("text/plain; charset=windows-1252", |_| b"User-agent: *\nDisallow: /caf\xE9\n".to_vec());
    let config = crawlcraft_core::CrawlConfig::default();
    let text = crawlcraft_engine::robots::download(&crawlcraft_engine::fetch::agent(&config).expect("a client"), &base, &config).expect("downloaded");
    assert!(text.contains("Disallow: /café"), "{text:?}");
}

#[test]
fn a_sitemap_in_a_legacy_charset_lists_the_urls_as_written() {
    let base = serve_bytes("text/xml; charset=windows-1252", |base| {
        let mut xml = format!("<urlset><url><loc>{base}/caf").into_bytes();
        xml.push(0xE9);
        xml.extend_from_slice(b"</loc></url></urlset>");
        xml
    });
    let mut s = Session::default();
    s.start_sitemap_list(&format!("{base}/sitemap.xml")).expect("start");
    s.wait(|_| {});
    let found = s.with_data(|d| d.records.iter().any(|r| r.address.ends_with("/caf%C3%A9")));
    assert!(found, "the é of the sitemap is kept, not replaced");
}

/// Serves a robots.txt, behind a redirect, disallowing `/private`, and a home page linking there.
fn serve_robots() -> String {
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
            let (kind, body) = match path.as_str() {
                "/rules.txt" => ("text/plain", "User-agent: *\nDisallow: /private\n"),
                "/" => ("text/html", r#"<html><body><a href="/private">p</a></body></html>"#),
                _ => ("text/html", "<html><body>private</body></html>"),
            };
            let status = if path == "/robots.txt" { "302 Found\r\nLocation: /rules.txt" } else { "200 OK" };
            let mut s = &stream;
            let _ = write!(s, "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        }
    });
    format!("http://{addr}")
}

#[test]
fn ignoring_robots_but_reporting_crawls_a_disallowed_url_and_marks_it() {
    let base = serve_robots();
    let private = |respect: bool, report: bool| {
        let mut s = Session::default();
        let mut c = s.config();
        c.respect_robots = respect;
        c.report_robots = report;
        s.dispatch(Command::SetConfig(Box::new(c))).expect("config");
        s.dispatch(Command::Start(format!("{base}/"))).expect("start");
        s.wait(|_| {});
        s.with_data(|d| d.records.iter().find(|r| r.address.ends_with("/private")).map(|r| (r.status_code, r.blocked_by_robots, r.indexability_status.clone())))
    };
    let blocked = "Blocked by robots.txt";
    let (code, skipped, why) = private(true, false).expect("listed when respected");
    assert!(skipped && code == 0 && why == blocked, "respected: not fetched, and blocked");
    let (code, skipped, why) = private(false, true).expect("listed when reported");
    assert!(!skipped && code == 200 && why == blocked, "reported: fetched as usual, and its indexability says blocked");
    let (code, skipped, why) = private(false, false).expect("listed when ignored");
    assert!(!skipped && code == 200 && why != blocked, "ignored: fetched and not marked");
}

#[test]
fn a_custom_robots_file_replaces_the_sites_and_blocked_urls_can_be_hidden() {
    let base = serve_robots();
    let private = |text: Option<&str>, show: bool| {
        let mut s = Session::default();
        let mut c = s.config();
        c.show_blocked_internal = show;
        c.custom_robots.extend(text.map(|t| crawlcraft_core::config::CustomRobots { site: format!("{base}/some/page"), text: t.into(), on: true }));
        s.dispatch(Command::SetConfig(Box::new(c))).expect("config");
        s.dispatch(Command::Start(format!("{base}/"))).expect("start");
        s.wait(|_| {});
        s.with_data(|d| d.records.iter().find(|r| r.address.ends_with("/private")).map(|r| (r.status_code, r.robots_line.clone())))
    };
    let (code, line) = private(None, true).expect("listed");
    assert_eq!((code, line), (0, Some((2, "Disallow: /private".into()))), "by the site's own file");
    assert_eq!(private(None, false), None, "left out of the results");
    assert_eq!(private(Some(""), true), Some((200, None)), "an empty file blocks nothing");
    let other = private(Some("User-agent: *\nAllow: /\nDisallow: /priv"), true).expect("listed");
    assert_eq!(other, (0, Some((3, "Disallow: /priv".into()))));
}

/// Crawls a home page with five links from a site whose robots.txt answers with each of `first` in
/// turn, then disallows `/5`. Returns whether `/5` was blocked, and how often robots.txt was asked for.
fn crawl_with_robots_trouble(first: &'static [&'static str]) -> (bool, usize) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr");
    let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = asked.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut lines = BufReader::new(&stream).lines().map_while(Result::ok).take_while(|l| !l.is_empty());
            let path = lines.next().and_then(|l| l.split_whitespace().nth(1).map(str::to_string)).unwrap_or_default();
            lines.for_each(drop);
            let (status, body) = match path.as_str() {
                "/robots.txt" => match first.get(count.fetch_add(1, std::sync::atomic::Ordering::SeqCst)) {
                    Some(status) => (*status, String::new()),
                    None => ("200 OK", "User-agent: *\nDisallow: /5\n".to_string()),
                },
                "/" => ("200 OK", (1..=5).map(|i| format!(r#"<a href="/{i}">{i}</a>"#)).collect()),
                _ => ("200 OK", "page".to_string()),
            };
            let mut s = &stream;
            let _ = write!(s, "HTTP/1.1 {status}\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        }
    });
    let mut s = Session::default();
    let mut c = s.config();
    c.max_threads = 1;
    s.dispatch(Command::SetConfig(Box::new(c))).expect("config");
    s.dispatch(Command::Start(format!("http://{addr}/"))).expect("start");
    s.wait(|_| {});
    let blocked = s.with_data(|d| d.records.iter().any(|r| r.address.ends_with("/5") && r.blocked_by_robots));
    (blocked, asked.load(std::sync::atomic::Ordering::SeqCst))
}

#[test]
fn a_robots_file_that_fails_for_a_moment_is_asked_for_again() {
    const BUSY: &str = "503 Service Unavailable";
    assert_eq!(crawl_with_robots_trouble(&[BUSY]), (true, 2), "its rules count as soon as it comes");
    assert_eq!(crawl_with_robots_trouble(&[BUSY; 9]), (false, 3), "three times, then the crawl goes on without");
    assert_eq!(crawl_with_robots_trouble(&["404 Not Found"; 9]), (false, 1), "a site without one isn't asked again");
}

/// Serves a home page with two links that aren't valid URLs and one that is.
fn serve_invalid() -> String {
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
            let body = if path == "/" {
                r#"<html><body><a href="http://exa mple.test/">a</a><a href="http://[broken/">b</a><a href="http://127.0.0.1:bad/x">d</a><a href="/ok">c</a></body></html>"#
            } else {
                "<html><body>ok</body></html>"
            };
            let status = if path == "/robots.txt" { "404 Not Found" } else { "200 OK" };
            let mut s = &stream;
            let _ = write!(s, "HTTP/1.1 {status}\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        }
    });
    format!("http://{addr}")
}

#[test]
fn invalid_links_are_listed_with_the_reason_only_when_asked() {
    let base = serve_invalid();
    let crawl = |on: bool| {
        let mut s = Session::default();
        let mut c = s.config();
        c.crawl_invalid_links = on;
        s.dispatch(Command::SetConfig(Box::new(c))).expect("config");
        s.dispatch(Command::Start(format!("{base}/"))).expect("start");
        s.wait(|_| {});
        s
    };
    let invalid = |s: &Session| {
        s.with_data(|d| d.records.iter().filter(|r| r.status.starts_with("Invalid URL")).map(|r| (r.address.clone(), r.internal)).collect::<Vec<_>>())
    };
    let outlinks = |s: &Session| s.with_data(|d| d.records.iter().find(|r| r.address == format!("{base}/")).map(|r| (r.outlinks, r.external_outlinks)));
    let off = crawl(false);
    assert!(invalid(&off).is_empty(), "skipped by default");
    assert_eq!(outlinks(&off), Some((1, 0)), "only the valid link counts");
    let mut on = crawl(true);
    let listed = invalid(&on);
    assert_eq!(listed.len(), 3, "every invalid link is listed: {listed:?}");
    assert!(listed.iter().any(|(u, internal)| u.contains("exa mple") && !internal), "as written, on another host: {listed:?}");
    assert!(listed.iter().any(|(u, internal)| u.contains(":bad") && *internal), "a bad port is still the start host: {listed:?}");
    assert_eq!(outlinks(&on), Some((2, 2)), "the invalid links count as outlinks too");
    let addresses: Vec<String> = listed.iter().map(|(u, _)| u.clone()).collect();
    assert_eq!(on.respider(&addresses), Ok(0), "a malformed address isn't crawled again");
    assert_eq!(invalid(&on).len(), 3, "and its row stays");
}

/// Serves an AJAX-style site: `/app` links to its `#!state` and has an escaped-fragment snapshot
/// of it; `/meta` says it has one with `<meta name="fragment" content="!">`.
fn serve_ajax() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr");
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(&stream);
            let mut first = String::new();
            let _ = reader.read_line(&mut first);
            let mut line = String::new();
            let mut has_cookie = false;
            while reader.read_line(&mut line).is_ok_and(|n| n > 2) {
                has_cookie |= line.to_ascii_lowercase().starts_with("cookie:") && line.contains("shell=1");
                line.clear();
            }
            let path = first.split_whitespace().nth(1).unwrap_or("/").to_string();
            let title = match path.as_str() {
                "/" => "home",
                "/app?_escaped_fragment_=state" => "state snapshot",
                "/meta?_escaped_fragment_=" => "meta snapshot",
                "/cookie?_escaped_fragment_=" if has_cookie => "cookie snapshot",
                "/meta" | "/broken" | "/blocked" | "/cookie" => &path[1..],
                _ => "shell",
            };
            let extra = if ["/meta", "/broken", "/blocked", "/cookie"].contains(&path.as_str()) { r#"<meta name="fragment" content="!">"# } else { "" };
            let body = if path == "/robots.txt" {
                "User-agent: *\nDisallow: /blocked?_escaped_fragment_=\n".to_string()
            } else {
                format!(
                    r#"<html><head><title>{title}</title>{extra}</head><body><a href="/app#!state">s</a><a href="/meta">m</a><a href="/broken">b</a><a href="/blocked">x</a><a href="/cookie">c</a></body></html>"#
                )
            };
            let status = if path == "/broken?_escaped_fragment_=" { "404 Not Found" } else { "200 OK" };
            let set = if path == "/cookie" { "Set-Cookie: shell=1; Path=/\r\n" } else { "" };
            let mut s = &stream;
            let _ = write!(s, "HTTP/1.1 {status}\r\nContent-Type: text/html\r\n{set}Content-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        }
    });
    format!("http://{addr}")
}

#[test]
fn the_old_ajax_scheme_fetches_escaped_fragment_snapshots() {
    let base = serve_ajax();
    let titles = |mode| {
        let mut s = Session::default();
        let mut c = s.config();
        c.render.mode = mode;
        c.cookie_storage = crawlcraft_core::CookieStorage::SessionOnly;
        s.dispatch(Command::SetConfig(Box::new(c))).expect("config");
        s.dispatch(Command::Start(format!("{base}/"))).expect("start");
        s.wait(|_| {});
        s.with_data(|d| {
            d.records.iter().map(|r| (r.address.trim_start_matches(&base).to_string(), r.titles.first().cloned().unwrap_or_default())).collect::<Vec<_>>()
        })
    };
    let ajax = titles(crawlcraft_core::Rendering::OldAjax);
    assert!(ajax.contains(&("/app#!state".into(), "state snapshot".into())), "a #! state is its own URL, read from its snapshot: {ajax:?}");
    assert!(ajax.contains(&("/meta".into(), "meta snapshot".into())), "a page that has a snapshot is read from it: {ajax:?}");
    assert!(ajax.contains(&("/broken".into(), "broken".into())), "a failed snapshot keeps the page: {ajax:?}");
    assert!(ajax.contains(&("/blocked".into(), "blocked".into())), "a snapshot robots.txt disallows isn't fetched: {ajax:?}");
    assert!(ajax.contains(&("/cookie".into(), "cookie snapshot".into())), "the snapshot gets the page's cookies: {ajax:?}");
    let plain = titles(crawlcraft_core::Rendering::TextOnly);
    assert!(!plain.iter().any(|(u, _)| u.contains("#!")), "text only drops the fragment: {plain:?}");
    assert!(plain.contains(&("/meta".into(), "meta".into())), "and reads the page as served: {plain:?}");
}

#[test]
fn archiving_saves_each_page_under_its_host_and_path() {
    let base = serve_blog();
    let dir = std::env::temp_dir().join(format!("crawlcraft-archive-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut s = Session::default();
    let mut c = s.config();
    c.render.archive = true;
    c.render.archive_folder = dir.display().to_string();
    s.dispatch(Command::SetConfig(Box::new(c))).expect("config");
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    s.wait(|_| {});
    let host = base.trim_start_matches("http://").replace(':', "_");
    let home = std::fs::read_to_string(dir.join(&host).join("index.html")).unwrap_or_default();
    let post = std::fs::read_to_string(dir.join(&host).join("blog").join("1.html")).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(home.contains("/blog/1"), "the home page is saved as index.html: {home:?}");
    assert_eq!(post, "page", "a post is saved under its path");
    assert!(s.save_problem().is_none(), "and nothing failed");
}

#[test]
fn a_crawl_is_archived_to_one_warc_file_errors_included() {
    use crawlcraft_engine::bulk::Bulk;
    use crawlcraft_engine::multi::MultiExport;
    let base = serve_with(|path| match path {
        "/" => r#"<title>Home</title><a href="/about">a</a> <a href="/gone">b</a>"#.into(),
        "/about" => "<title>About</title>".into(),
        _ => String::new(),
    });
    let dir = std::env::temp_dir().join(format!("crawlcraft-warc-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut s = Session::default();
    let mut c = s.config();
    c.render.archive = true;
    c.render.archive_format = crawlcraft_core::ArchiveFormat::Warc;
    c.render.archive_folder = dir.display().to_string();
    s.dispatch(Command::SetConfig(Box::new(c))).expect("config");
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    s.wait(|_| {});
    let files: Vec<std::path::PathBuf> = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
    let text = files.first().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();

    // Exported from the crawl, and from its saved copy; never over the archive itself.
    let export = |to: &str| Command::ExportBulk(Bulk::ArchivedSite, dir.join(to), Format::Csv);
    s.dispatch(export("copy")).expect("export");
    s.save_crawl(&dir.join("crawl.crawlcraft")).expect("save");
    let mut opened = Session::default();
    assert!(opened.dispatch(export("none")).is_err(), "nothing was archived");
    opened.open_crawl(&dir.join("crawl.crawlcraft")).expect("open");
    opened.dispatch(export("again")).expect("export");
    let over = MultiExport {
        folder: dir.display().to_string(),
        pattern: "x{report}".into(),
        overwrite: true,
        bulk: vec!["web.archived_site".into()],
        ..Default::default()
    };
    std::fs::create_dir_all(dir.join("xweb_archived_site")).expect("folder");
    let mut c = opened.config();
    c.render.archive_folder = dir.join("xweb_archived_site").display().to_string();
    let name = files.first().and_then(|f| f.file_name()).expect("a name");
    std::fs::copy(dir.join(name), dir.join("xweb_archived_site").join(name)).expect("copy");
    opened.set_config(c);
    assert!(opened.multi_export(&over).is_err(), "a file copied over itself would be emptied");
    for copy in ["copy", "again", "xweb_archived_site"] {
        assert_eq!(std::fs::read_to_string(dir.join(copy).join(name)).ok().as_ref(), Some(&text), "{copy}");
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(files.len() == 1 && s.save_problem().is_none(), "one file: {files:?}");
    for (path, status, body) in [("/", 200, "<title>Home</title>"), ("/about", 200, "<title>About</title>"), ("/gone", 404, "")] {
        let answer = text.split("WARC/1.0\r\n").find(|r| r.starts_with("WARC-Type: response") && r.contains(&format!("WARC-Target-URI: {base}{path}\r\n")));
        assert!(answer.is_some_and(|r| r.contains(&format!("\r\n\r\nHTTP/1.1 {status} ")) && r.contains(body)), "{path}: {text}");
    }
    assert_eq!(text.matches("WARC-Type: request\r\n").count(), 3, "each answer has its request");
}

#[test]
fn two_addresses_that_come_to_one_name_are_archived_to_two_files() {
    let base = serve_with(|path| match path {
        "/" => r#"<a href="/about">a</a> <a href="/about.html">b</a>"#.into(),
        "/about" | "/about.html" => format!("<title>{path}</title>"),
        _ => String::new(),
    });
    let dir = std::env::temp_dir().join(format!("crawlcraft-archive-clash-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut s = Session::default();
    let mut c = s.config();
    c.render.archive = true;
    c.render.archive_folder = dir.display().to_string();
    s.dispatch(Command::SetConfig(Box::new(c))).expect("config");
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    s.wait(|_| {});
    let host = dir.join(base.trim_start_matches("http://").replace(':', "_"));
    let saved: Vec<String> = std::fs::read_dir(&host).into_iter().flatten().flatten().filter_map(|e| std::fs::read_to_string(e.path()).ok()).collect();
    let plain = std::fs::read_to_string(host.join("about.html")).unwrap_or_default();
    // A crawl opened from a file finds both again; what else is in the archive folder stays out.
    s.save_crawl(&dir.join("crawl.crawlcraft")).expect("save");
    let mut opened = Session::default();
    opened.open_crawl(&dir.join("crawl.crawlcraft")).expect("open");
    let copy = dir.join("copy");
    opened.dispatch(Command::ExportBulk(crawlcraft_engine::bulk::Bulk::ArchivedSite, copy.clone(), Format::Csv)).expect("export");
    let names = |dir: &std::path::Path| {
        let names = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.file_name());
        names.collect::<std::collections::BTreeSet<_>>()
    };
    let copied = (names(&copy).len(), names(&copy.join(host.file_name().expect("host"))) == names(&host));
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(copied, (1, true), "the site's files and nothing else");
    for page in ["/about<", "/about.html<"] {
        assert!(saved.iter().any(|t| t.contains(page)), "{page} has a file of its own: {saved:?}");
    }
    assert!(plain.contains("<title>/about"), "and one of them keeps the plain name: {plain:?}");
}

/// Serves `page(path)` as HTML for every path (robots.txt and empty pages are 404); returns the base URL.
fn serve_with(page: fn(&str) -> String) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr");
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            // A thread for each: a browser also opens connections it sends nothing on.
            std::thread::spawn(move || {
                let mut reader = BufReader::new(&stream);
                let mut first = String::new();
                let _ = reader.read_line(&mut first);
                let mut line = String::new();
                while reader.read_line(&mut line).is_ok_and(|n| n > 2) {
                    line.clear();
                }
                let path = first.split_whitespace().nth(1).unwrap_or("/").to_string();
                let body = if path == "/robots.txt" { String::new() } else { page(&path) };
                let status = if body.is_empty() { "404 Not Found" } else { "200 OK" };
                let kind = if path.ends_with(".png") { "image/png" } else { "text/html" };
                let mut s = &stream;
                let _ = write!(s, "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            });
        }
    });
    format!("http://{addr}")
}

#[test]
fn links_in_an_excluded_link_path_are_neither_followed_nor_counted() {
    let base = serve_with(|path| {
        if path == "/" {
            r#"<html><body><nav><a href="/menu">m</a></nav><main><a href="/post">p</a></main><footer class="site"><a href="/legal">l</a></footer></body></html>"#.into()
        } else {
            "<html><body>page</body></html>".into()
        }
    });
    let crawl = |paths: &[&str]| {
        let mut s = Session::default();
        let mut c = s.config();
        c.exclude_link_paths = paths.iter().map(|p| p.to_string()).collect();
        s.dispatch(Command::SetConfig(Box::new(c))).expect("config");
        s.dispatch(Command::Start(format!("{base}/"))).expect("start");
        s.wait(|_| {});
        s.with_data(|d| {
            let mut found: Vec<String> = d.records.iter().map(|r| r.address.trim_start_matches(&base).to_string()).collect();
            found.sort();
            let outlinks = d.records.iter().find(|r| r.address == format!("{base}/")).map_or(0, |r| r.outlinks);
            let links = d.links.iter().filter(|l| l.to.ends_with("/legal")).count();
            (found, outlinks, links)
        })
    };
    assert_eq!(crawl(&[]), (vec!["/".into(), "/legal".into(), "/menu".into(), "/post".into()], 3, 1), "everything by default");
    assert_eq!(crawl(&[".*/footer.*"]), (vec!["/".into(), "/menu".into(), "/post".into()], 2, 0), "the footer link is left out");
    assert_eq!(crawl(&[".*class='site'.*", ".*/nav/.*"]), (vec!["/".into(), "/post".into()], 1, 0), "by class too");
}

#[test]
fn the_link_tables_show_where_each_link_sits() {
    let base = serve_with(|_| r#"<html><body><nav><a href="/menu">m</a></nav><div class="promo"><a href="/sale">s</a></div></body></html>"#.into());
    let mut s = Session::default();
    let mut c = s.config();
    c.link_positions.insert(0, ("Promo".into(), ".*class='promo'.*".into()));
    s.dispatch(Command::SetConfig(Box::new(c))).expect("config");
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    s.wait(|_| {});
    let rows =
        s.with_data(|d| crawlcraft_engine::links::rows(d, crawlcraft_engine::LinkTable::Outlinks, &[format!("{base}/")], &Default::default(), usize::MAX));
    let got: Vec<(&str, &str)> = rows.iter().map(|r| (r.link.to.trim_start_matches(&base), &*r.link.position)).collect();
    assert_eq!(got, [("/menu", "Navigation"), ("/sale", "Promo")]);
}

#[test]
fn links_can_be_hidden_and_put_together_by_anchor_text() {
    use crawlcraft_core::{LinkOrigin, PathType};
    use crawlcraft_engine::{LinkGroup, LinkTable, LinkView, links};
    const PAGE: &str = r#"<html><body><a href="/a" rel="nofollow" target="_blank">More</a><a href="b">more</a><a href="/b">More</a>
        <a href="/b"><img src="/i.png" alt="More"></a><a href="//x.test/">Other</a></body></html>"#;
    let base = serve_with(|_| PAGE.into());
    let mut s = Session::default();
    let mut c = s.config();
    c.check_external = false;
    s.dispatch(Command::SetConfig(Box::new(c))).expect("config");
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    s.wait(|_| {});
    let urls = [format!("{base}/")];
    let rows = |view: &LinkView| s.with_data(|d| links::rows(d, LinkTable::Outlinks, &urls, view, usize::MAX));
    let all = rows(&LinkView::default());
    let first = &all[0].link;
    assert_eq!((&*first.rel, &*first.target, &*first.path, first.origin), ("nofollow", "_blank", "/html/body/a", LinkOrigin::Html));
    let types: Vec<PathType> = all.iter().map(|r| r.link.path_type).collect();
    assert_eq!(types, [PathType::RootRelative, PathType::PathRelative, PathType::RootRelative, PathType::RootRelative, PathType::ProtocolRelative]);

    let mut view = LinkView::default();
    for g in [LinkGroup::External, LinkGroup::Nofollow] {
        view.hidden[LinkGroup::ALL.iter().position(|x| *x == g).expect("group")] = true;
    }
    assert_eq!(rows(&view).len(), 3, "without the external and the nofollow link");

    let anchors = s.with_data(|d| links::anchors(d, LinkTable::Outlinks, &urls, &LinkView::default(), &["more".into()]));
    let more = &anchors[0];
    assert_eq!((more.text.as_str(), more.links, more.with_alt, more.unique, more.follow, more.non_descriptive), ("More", 3, 1, 2, 2, true));
    assert_eq!(anchors.iter().map(|a| a.links).sum::<usize>(), all.len());
}

#[test]
fn crawl_again_uses_the_settings_rules_also_after_opening_a_crawl_with_a_bad_one() {
    let base = serve_with(|_| r#"<html><body><nav><a href="/menu">m</a></nav><a href="/post">p</a></body></html>"#.into());
    let home = format!("{base}/");
    let file = std::env::temp_dir().join(format!("crawlcraft-rules-{}.crawl", std::process::id()));
    let mut s = Session::default();
    s.dispatch(Command::Start(home.clone())).expect("start");
    s.wait(|_| {});
    let mut c = s.config();
    c.exclude_link_paths = vec![".*/nav/.*".into()];
    c.link_positions = vec![("Bad".into(), "(".into())];
    s.dispatch(Command::SetConfig(Box::new(c.clone()))).expect("config");
    s.dispatch(Command::SaveCrawl(file.clone())).expect("save");
    let mut s = Session::default();
    s.dispatch(Command::OpenCrawl(file.clone())).expect("open");
    let _ = std::fs::remove_file(&file);
    let outlinks = |s: &Session| s.with_data(|d| d.get(&home).map(|r| r.outlinks));
    assert!(s.respider(std::slice::from_ref(&home)).is_err(), "not while a pattern is bad");
    assert_eq!(outlinks(&s), Some(2), "and the row stays");
    c.link_positions.clear();
    s.dispatch(Command::SetConfig(Box::new(c))).expect("config");
    assert_eq!(s.respider(std::slice::from_ref(&home)), Ok(1));
    s.wait(|_| {});
    assert_eq!(outlinks(&s), Some(1), "the saved exclusion applies");
}

#[test]
fn a_bad_pattern_does_not_cost_the_open_crawl() {
    let base = serve();
    let mut s = Session::default();
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    s.wait(|_| {});
    let before = s.with_data(|d| d.records.len());
    let mut c = s.config();
    c.exclude_link_paths = vec!["(".into()];
    s.dispatch(Command::SetConfig(Box::new(c))).expect("config");
    assert!(s.dispatch(Command::Start(format!("{base}/"))).is_err(), "the pattern is refused");
    assert!(s.respider(&[format!("{base}/")]).is_err(), "for Crawl Again too");
    assert_eq!(s.with_data(|d| d.records.len()), before, "and the results stay");
}

#[test]
fn a_running_crawl_is_not_replaced_by_starting_or_opening_another() {
    let base = serve_with_a_slow_page();
    let home = format!("{base}/");
    let file = std::env::temp_dir().join(format!("crawlcraft-running-{}.crawlcraft", std::process::id()));
    let mut saver = Session::default();
    saver.dispatch(Command::Start(format!("{}/", serve()))).expect("start");
    saver.wait(|_| {});
    saver.dispatch(Command::SaveCrawl(file.clone())).expect("save");
    let mut s = Session::default();
    s.dispatch(Command::Start(home.clone())).expect("start");
    let began = std::time::Instant::now();
    while s.with_data(|d| d.get(&home).is_none()) {
        assert!(began.elapsed().as_secs() < 60, "the home page was never crawled");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(s.state(), crawlcraft_engine::SpiderState::Active, "the slow page is still being read");
    assert!(s.dispatch(Command::Start(home.clone())).is_err(), "not while a crawl runs");
    assert!(s.dispatch(Command::StartList(home.clone())).is_err(), "nor as a list");
    assert!(s.dispatch(Command::StartSitemapList(format!("{base}/sitemap.xml"))).is_err(), "nor as a sitemap list");
    assert!(s.dispatch(Command::OpenCrawl(file.clone())).is_err(), "nor opened");
    assert!(s.with_data(|d| d.get(&home).is_some()), "and the results stay");
    s.wait(|_| {});
    let _ = std::fs::remove_file(&file);
}

/// Serves a home page linking to `/slow`, which is answered only after a few seconds; returns the base URL.
fn serve_with_a_slow_page() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr");
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            std::thread::spawn(move || {
                let mut reader = BufReader::new(&stream);
                let mut first = String::new();
                let _ = reader.read_line(&mut first);
                let mut line = String::new();
                while reader.read_line(&mut line).is_ok_and(|n| n > 2) {
                    line.clear();
                }
                if first.contains("/slow") {
                    std::thread::sleep(std::time::Duration::from_secs(3));
                    return;
                }
                let body = r#"<html><head><title>home</title></head><body><a href="/slow">s</a></body></html>"#;
                let mut s = &stream;
                let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            });
        }
    });
    format!("http://{addr}")
}

/// Run with `cargo test -p crawlcraft-engine -- --ignored` where Chrome or Chromium is installed.
#[test]
#[ignore = "needs Chrome or Chromium"]
fn shadow_roots_and_own_iframes_are_read_only_with_their_switches_on() {
    static OTHER: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    OTHER.get_or_init(|| serve_with(|_| r#"<html><body><a href="/theirs">t</a></body></html>"#.into()));
    let base = serve_with(|path| match path {
        "/" => format!(
            r#"<html><body><x-open><a href="/light">slotted</a></x-open><x-closed></x-closed>
            <iframe src="/frames/in"></iframe><iframe srcdoc="<a href='/srcdoc'>s</a>"></iframe><iframe src="{}/"></iframe>
            <script>
              document.querySelector('x-open').attachShadow({{mode: 'open'}}).innerHTML = '<h1>Shadow heading</h1><slot></slot><a href="/open">o</a>';
              document.querySelector('x-closed').attachShadow({{mode: 'closed'}}).innerHTML = '<a href="/closed">c</a>';
            </script></body></html>"#,
            OTHER.get().expect("started")
        ),
        "/frames/in" => r#"<html><head><title>Inner</title></head><body><a href="next">n</a></body></html>"#.into(),
        _ => "<html><body>page</body></html>".into(),
    });
    let crawl = |shadow: bool, iframes: bool| {
        let mut s = Session::default();
        let mut c = s.config();
        c.render.mode = crawlcraft_core::Rendering::JavaScript;
        (c.render.flatten_shadow_dom, c.render.flatten_iframes, c.render.screenshots) = (shadow, iframes, false);
        s.dispatch(Command::SetConfig(Box::new(c))).expect("config");
        s.dispatch(Command::Start(format!("{base}/"))).expect("start");
        wait_until(CRAWL_LIMIT, || crawl_over(&mut s));
        s.with_data(|d| {
            let home = d.records.iter().find(|r| r.address == format!("{base}/")).expect("home");
            let mut links: Vec<String> = d.links.iter().filter(|l| l.from == home.address).map(|l| l.to.replace(&base, "")).collect();
            links.retain(|l| ["/light", "/open", "/closed", "/frames/next", "/srcdoc"].contains(&l.as_str()) || l.ends_with("/theirs"));
            links.sort();
            (links, home.h1.clone(), home.titles.clone())
        })
    };
    let (links, h1, titles) = crawl(true, true);
    assert_eq!(links, ["/closed", "/frames/next", "/light", "/open", "/srcdoc"]);
    assert_eq!((h1, titles), (vec!["Shadow heading".to_string()], vec![]), "the iframe's title isn't the page's");
    assert_eq!(crawl(false, true).0, ["/frames/next", "/light", "/srcdoc"]);
    assert_eq!(crawl(true, false).0, ["/closed", "/light", "/open"]);
    assert_eq!(crawl(false, false).0, ["/light"]);
}

/// Run with `cargo test -p crawlcraft-engine -- --ignored` where Chrome or Chromium is installed.
#[test]
#[ignore = "needs Chrome or Chromium"]
fn an_element_is_picked_on_a_live_page() {
    use crawlcraft_core::custom::Extractor;
    use crawlcraft_engine::visual::{News, Size, Viewer};
    let base = serve_with(|path| match path {
        "/" => "<script>location.href='/shop'</script>".into(),
        "/shop" => r#"<body style="margin:0"><div class="top" style="height:100px"><a href="/next" style="display:block;height:50px">Next</a></div>
            <script>document.body.append(Object.assign(document.createElement('h1'), {textContent: 'Late'}))</script></body>"#
            .into(),
        "/next" => r#"<body onclick="this.append('clicked')"><p>There</p></body>"#.into(),
        _ => String::new(),
    });
    let mut v = Viewer::new(crawlcraft_core::CrawlConfig::default(), Size { width: 600, height: 400, scale: 1.0 }, || {});
    let until = |v: &Viewer, what: &str, want: &dyn Fn(&News) -> bool| {
        let end = std::time::Instant::now() + CRAWL_LIMIT;
        while std::time::Instant::now() < end {
            match v.news() {
                Some(n) if want(&n) => return n,
                Some(News::Failed(e)) => panic!("{what}: {e}"),
                Some(_) => {}
                None => std::thread::sleep(std::time::Duration::from_millis(10)),
            }
        }
        panic!("no {what}")
    };
    v.open(&format!("{base}/"));
    let shop = until(&v, "page", &|n| matches!(n, News::Rendered { .. }));
    assert!(matches!(&shop, News::Rendered { url, html } if url.ends_with("/shop") && html.contains("<h1>Late</h1>")), "where the page leads: {shop:?}");
    let source = until(&v, "source", &|n| matches!(n, News::Source(_)));
    assert!(matches!(&source, News::Source(Ok(html)) if html.contains("class=\"top\"") && !html.contains("<h1>")), "{source:?}");
    v.mark(&Extractor { expr: "//a/@href".into(), ..Extractor::default() });
    until(&v, "mark", &|n| matches!(n, News::Picture { jpeg, marks } if !jpeg.is_empty() && marks == &[[0.0, 0.0, 600.0, 50.0]]));
    v.click(20.0, 20.0, false);
    let picked = until(&v, "pick", &|n| matches!(n, News::Picked(_)));
    let News::Picked(picked) = picked else { panic!("picked") };
    assert_eq!(picked.suggestions().xpath[0], "//div[@class='top']//a");
    v.click(20.0, 20.0, true);
    let next = until(&v, "link", &|n| matches!(n, News::Rendered { .. }));
    assert!(matches!(&next, News::Rendered { url, .. } if url.ends_with("/next")), "a plain click stayed, this one followed: {next:?}");
    v.open("http://127.0.0.1:1/");
    let end = std::time::Instant::now() + CRAWL_LIMIT;
    while !matches!(v.news(), Some(News::Failed(_))) {
        assert!(std::time::Instant::now() < end, "a page that isn't there fails");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

#[test]
fn pages_are_saved_as_markdown_of_their_content_area() {
    let base = serve_with(|path| {
        match path {
        "/" => r#"<html><head><title>Home</title></head><body><nav><a href="/menu">menu</a></nav><h1>Hi</h1><p>See <a href="/post">the post</a>.</p></body></html>"#.into(),
        "/post" => "<html><body><div class=\"ad\">buy</div><p>Body</p></body></html>".into(),
        _ => "<html><body><nav>only a menu</nav></body></html>".into(),
    }
    });
    let dir = std::env::temp_dir().join(format!("crawlcraft-markdown-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut s = Session::default();
    let mut c = s.config();
    (c.markdown.save, c.markdown.folder) = (true, dir.display().to_string());
    c.content_area.exclude.classes = vec!["ad".into()];
    s.dispatch(Command::SetConfig(Box::new(c))).expect("config");
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    s.wait(|_| {});
    let host = dir.join(base.trim_start_matches("http://").replace(':', "_"));
    let read = |name: &str| std::fs::read_to_string(host.join(name)).unwrap_or_default();
    let (home, post, menu) = (read("index.md"), read("post.md"), host.join("menu.md").exists());
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(home, format!("---\ntitle: \"Home\"\nurl: \"{base}/\"\n---\n\n# Hi\n\nSee [the post]({base}/post).\n"));
    assert!(post.ends_with("---\n\nBody\n"), "the excluded class is left out: {post:?}");
    assert!(!menu, "a page without content gets no file");
    assert!(s.save_problem().is_none(), "and nothing failed");
}

#[test]
#[ignore = "needs Chrome or Chromium"]
fn a_rendered_page_does_not_load_the_kinds_of_files_that_are_not_crawled() {
    let base = serve_with(|path| match path {
        "/" => r#"<html><head><title>plain</title><script src="/s.js"></script></head><body></body></html>"#.into(),
        _ => "document.title = 'scripted'".into(),
    });
    let title = |scripts: bool| {
        let mut s = Session::default();
        let mut c = s.config();
        c.render.mode = crawlcraft_core::Rendering::JavaScript;
        (c.render.screenshots, c.check_javascript) = (false, scripts);
        s.dispatch(Command::SetConfig(Box::new(c))).expect("config");
        s.dispatch(Command::Start(format!("{base}/"))).expect("start");
        wait_until(CRAWL_LIMIT, || crawl_over(&mut s));
        s.with_data(|d| d.get(&format!("{base}/")).and_then(|r| r.titles.first().cloned()))
    };
    assert_eq!(title(true).as_deref(), Some("scripted"));
    assert_eq!(title(false).as_deref(), Some("plain"));
}

#[test]
#[ignore = "needs Chrome or Chromium"]
fn the_console_of_a_rendered_page_is_kept_with_counts_and_places() {
    let base = serve_with(|path| match path {
        "/" => r#"<html><head><title>p</title><script src="/s.js"></script></head><body></body></html>"#.into(),
        _ => "for (let i = 0; i < 3; i++) console.warn('%cslow %s', 'color:red', 'font');\nfunction go() { throw new Error('broken'); }\ngo();".into(),
    });
    let mut s = Session::default();
    let mut c = s.config();
    c.render.mode = crawlcraft_core::Rendering::JavaScript;
    (c.render.screenshots, c.render.console_log) = (false, true);
    s.dispatch(Command::SetConfig(Box::new(c))).expect("config");
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    wait_until(CRAWL_LIMIT, || crawl_over(&mut s));
    let rows = s.with_data(|d| crawlcraft_engine::reports::console_of(d.get(&format!("{base}/")), true)).rows;
    let of = |level: &str| rows.iter().find(|r| r[0] == level && !r[1].contains("favicon")).unwrap_or_else(|| panic!("{level}: {rows:?}"));
    let file = format!("{base}/s.js");
    let warning = of("JavaScript Warning");
    assert_eq!((warning[1].as_str(), warning[2].as_str(), warning[4].as_str()), ("slow font", "3", file.as_str()));
    let error = rows.iter().find(|r| r[1].contains("broken")).expect("the exception");
    assert_eq!((error[0].as_str(), error[2].as_str(), error[4].as_str()), ("JavaScript Error", "1", file.as_str()));
    assert!(error[3].starts_with("go, line 2, column "), "{error:?}");
}

#[test]
fn ngrams_are_counted_over_pages_and_the_links_to_them() {
    use crawlcraft_core::ngrams::Source;
    use crawlcraft_engine::ngrams::Count;
    let base = serve_with(|path| {
        match path {
            "/" => r#"<title>Tea</title><p>Green tea. <a href="/b">black tea</a> <a rel="nofollow" href="/b">cheap tea</a></p>"#,
            _ => r#"<title>Black tea</title><p>Strong tea.</p>"#,
        }
        .into()
    });
    let mut s = Session::default();
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    s.wait(|_| {});
    let (urls, area) = (vec![format!("{base}/"), format!("{base}/b")], s.config().content_area);
    s.with_data(|d| {
        let mut all = Count::new(d, urls.clone(), 1, &area);
        assert_eq!(all.progress(), 0.0);
        // A count that is out of time still reads a page, so it always comes to an end.
        assert!(!all.go_on(d, std::time::Instant::now()));
        assert!(all.go_on(d, std::time::Instant::now()));
        assert_eq!(Source::ALL.map(|s| all.found["tea"].of(s)), [4, 2, 0, 2, 1, 0], "the nofollow link doesn't count");

        let mut pages = Count::by_page(d, urls, 1, &area, std::iter::once("strong".to_string()).collect());
        pages.go_on(d, std::time::Instant::now() + std::time::Duration::from_secs(5));
        let found: Vec<(&str, &str)> = pages.by_page.iter().map(|(url, gram, _)| (url.as_str(), gram.as_str())).collect();
        assert_eq!(found, [(format!("{base}/b").as_str(), "strong")]);
    });
}

#[test]
#[ignore = "needs Chrome or Chromium"]
fn a_rendered_page_tells_which_elements_are_small_or_hard_to_read() {
    use crawlcraft_core::a11y::{self, Outcome};
    let base = serve_with(|_| {
        r#"<html><head><title>p</title></head><body><main id="m"><p>dark</p><p style="color:#ccc">pale</p></main><button style="width:9px;height:9px"></button></body></html>"#
            .into()
    });
    let mut s = Session::default();
    let mut c = s.config();
    c.render.mode = crawlcraft_core::Rendering::JavaScript;
    c.render.screenshots = false;
    s.dispatch(Command::SetConfig(Box::new(c))).expect("config");
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    wait_until(CRAWL_LIMIT, || crawl_over(&mut s));
    let place = |rule: &str| {
        let rule = a11y::rule_index(rule).expect("a rule") as u16;
        s.with_data(|d| a11y::places(d.get(&format!("{base}/")), Outcome::Fail, rule, 9))
            .into_iter()
            .map(|p| p.selector.unwrap_or_default())
            .collect::<Vec<_>>()
    };
    assert_eq!((place("color-contrast"), place("target-size")), (vec!["#m > p:nth-of-type(2)".to_string()], vec!["html > body > button".to_string()]));
}

#[test]
#[ignore = "needs Chrome or Chromium"]
fn a_rendered_page_tells_background_images_and_images_of_the_wrong_size() {
    use crawlcraft_core::{FilterId, LinkOrigin, TabId, tabs};
    // A GIF of 257 by 257 pixels and 8,000 bytes.
    let base = serve_with(|path| match path {
        "/" => r#"<html><head><style>body { background: url(/background.png) }</style></head><body>
            <img src="/large.png" style="width:20px;height:20px"><img src="/fits.png" width="257" height="257"></body></html>"#
            .into(),
        "/background.png" | "/large.png" | "/fits.png" => format!("GIF89a\x01\x01\x01\x01{}", "x".repeat(7_990)),
        _ => String::new(),
    });
    let mut s = Session::default();
    let mut c = s.config();
    c.render.mode = crawlcraft_core::Rendering::JavaScript;
    c.render.screenshots = false;
    s.dispatch(Command::SetConfig(Box::new(c))).expect("config");
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    wait_until(CRAWL_LIMIT, || crawl_over(&mut s));
    let a = s.analysis();
    s.with_data(|d| {
        let shown = |f: FilterId| -> Vec<&str> {
            let wanted = |r: &&crawlcraft_core::PageRecord| tabs::matches(TabId::Images, f, r, &a, &Default::default());
            d.records.iter().filter(wanted).map(|r| r.address.trim_start_matches(&base)).collect()
        };
        assert_eq!(shown(FilterId::BackgroundImages), ["/background.png"]);
        assert_eq!(shown(FilterId::WrongSizeImages), ["/large.png"]);
        let link = d.links.iter().find(|l| l.to.ends_with("/background.png")).expect("kept");
        assert_eq!(link.origin, LinkOrigin::Dynamic);
    });
}

#[test]
#[ignore = "needs Chrome or Chromium"]
fn a_page_whose_script_sends_the_browser_on_is_a_redirect() {
    use crawlcraft_core::tabs::Resp;
    use crawlcraft_core::{FilterId, LinkKind, TabId, tabs};
    let base = serve_with(|path| {
        match path {
        "/" => r#"<html><head><title>home</title></head><body><a href="/moved">a</a><a href="/later">b</a><a href="/refresh">c</a><a href="/again">d</a></body></html>"#.into(),
        "/moved" => r#"<html><head><title>old</title><script>location.replace('/new')</script></head><body><a href="/unseen">x</a></body></html>"#.into(),
        "/later" => r#"<html><head><title>later</title></head><body><script>setTimeout(() => { location.href = '/new' }, 300)</script></body></html>"#.into(),
        "/refresh" => r#"<html><head><title>refresh</title><meta http-equiv="refresh" content="0; url=/new"></head></html>"#.into(),
        // Loads itself once more, and an iframe goes elsewhere.
        "/again" => r#"<html><head><title>again</title><script>if (!sessionStorage.seen) { sessionStorage.seen = 1; location.reload() }</script></head>
            <body><iframe src="/frame"></iframe></body></html>"#
            .into(),
        "/frame" => "<html><body><script>location.href = '/new'</script></body></html>".into(),
        _ => "<html><head><title>new</title></head><body>new</body></html>".into(),
    }
    });
    let mut s = Session::default();
    let mut c = s.config();
    c.render.mode = crawlcraft_core::Rendering::JavaScript;
    (c.render.screenshots, c.render.wait, c.render.ajax_timeout_secs) = (false, crawlcraft_core::RenderWait::FixedTimeout, 1.0);
    c.crawl_iframes = false;
    c.store_iframes = false;
    s.dispatch(Command::SetConfig(Box::new(c))).expect("config");
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    wait_until(CRAWL_LIMIT, || crawl_over(&mut s));
    let a = s.analysis();
    s.with_data(|d| {
        let shown = |f: FilterId| -> std::collections::HashSet<&str> {
            let wanted = |r: &&crawlcraft_core::PageRecord| tabs::matches(TabId::ResponseCodes, f, r, &a, &Default::default());
            d.records.iter().filter(wanted).map(|r| r.address.trim_start_matches(&base)).collect()
        };
        assert_eq!(shown(FilterId::Response(None, Resp::ScriptRedirect)), std::collections::HashSet::from(["/moved", "/later"]));
        assert_eq!(shown(FilterId::Response(None, Resp::MetaRefresh)), std::collections::HashSet::from(["/refresh"]));
        let moved = d.get(&format!("{base}/moved")).expect("crawled");
        assert_eq!((moved.titles.as_slice(), moved.status_code, moved.indexability_status.as_str()), (["old".to_string()].as_slice(), 200, "Redirected"));
        let links: Vec<_> = d.links.iter().filter(|l| l.from == moved.address).map(|l| (l.kind, l.to.trim_start_matches(&base))).collect();
        assert_eq!(links, [(LinkKind::ScriptRedirect, "/new")]);
        assert_eq!(d.get(&format!("{base}/new")).expect("followed").crawl_depth, moved.crawl_depth);
        assert_eq!(d.get(&format!("{base}/again")).expect("crawled").titles, ["again"]);
    });
}

#[test]
#[ignore = "needs Chrome or Chromium"]
fn a_page_is_rendered_without_the_files_robots_txt_and_exclude_keep_out() {
    let base = serve_with(|path| {
        match path {
        "/" => r#"<html><head><title>plain</title><script src="/open.js"></script><script src="/private/s.js"></script></head><body><img src="/gone.png"></body></html>"#.into(),
        "/open.js" => "document.title += ' open'".into(),
        "/gone.png" => String::new(),
        _ => "document.title += ' private'".into(),
    }
    });
    let run = |respect: bool, exclude: &[&str]| {
        let mut s = Session::default();
        let mut c = s.config();
        c.render.mode = crawlcraft_core::Rendering::JavaScript;
        (c.render.screenshots, c.respect_robots, c.exclude) = (false, respect, exclude.iter().map(ToString::to_string).collect());
        let text = "User-agent: *\nDisallow: /private/".into();
        c.custom_robots = vec![crawlcraft_core::config::CustomRobots { site: format!("{base}/"), text, on: true }];
        s.dispatch(Command::SetConfig(Box::new(c))).expect("config");
        s.dispatch(Command::Start(format!("{base}/"))).expect("start");
        wait_until(CRAWL_LIMIT, || crawl_over(&mut s));
        s.with_data(|d| {
            let r = d.get(&format!("{base}/")).expect("page");
            let files = r.js.as_ref().expect("rendered").resources.iter();
            let mut files: Vec<String> = files.map(|f| format!("{} {} {}", f.url.trim_start_matches(&base), f.status_code, f.status)).collect();
            files.sort();
            (r.titles[0].clone(), files.join(", "))
        })
    };
    assert_eq!(run(true, &[]), ("plain open".into(), "/gone.png 404 Not Found, /open.js 200 OK, /private/s.js 0 Blocked by robots.txt".into()));
    assert_eq!(run(false, &[]), ("plain open private".into(), "/gone.png 404 Not Found, /open.js 200 OK, /private/s.js 200 OK".into()));
    assert_eq!(run(false, &["open", "127"]), ("plain".into(), String::new()), "nothing Exclude names is loaded, but the first page is");
}

#[test]
fn each_kind_of_link_is_crawled_and_kept_as_its_switches_say() {
    let base = serve_with(|path| {
        match path {
        "/" => r#"<html><head><link rel="canonical" href="/canonical"><link rel="amphtml" href="/amp"><link rel="alternate" media="only screen and (max-width: 640px)" href="/m"></head><body>
            <a href="/page">p</a><video src="/v.mp4"></video><iframe src="/frame"></iframe><span href="/span">s</span></body></html>"#
            .into(),
        "/page" => r#"<html><head><meta http-equiv="refresh" content="0; url=/refreshed"></head></html>"#.into(),
        "/frame" => r#"<html><body><a href="/in-frame">f</a></body></html>"#.into(),
        _ => "<html><body>end</body></html>".into(),
    }
    });
    let crawl = |change: fn(&mut crawlcraft_core::CrawlConfig)| {
        let mut s = Session::default();
        let mut c = s.config();
        change(&mut c);
        s.dispatch(Command::SetConfig(Box::new(c))).expect("config");
        s.dispatch(Command::Start(format!("{base}/"))).expect("start");
        s.wait(|_| {});
        s.with_data(|d| {
            let short = |u: &str| u.trim_start_matches(&base).to_string();
            let crawled: Vec<String> = d.records.iter().map(|r| short(&r.address)).collect();
            let kept: Vec<String> = d.links.iter().map(|l| short(&l.to)).collect();
            let home = d.get(&format!("{base}/")).expect("home");
            (crawled, kept, home.uncrawlable_links, home.canonicals.len())
        })
    };
    let has = |list: &[String], u: &str| list.iter().any(|x| x == u);

    let (crawled, kept, uncrawlable, _) = crawl(|_| {});
    for u in ["/page", "/canonical", "/frame", "/in-frame", "/refreshed"] {
        assert!(has(&crawled, u) && has(&kept, u), "{u} by default: {crawled:?} {kept:?}");
    }
    for u in ["/v.mp4", "/amp", "/m", "/span"] {
        assert!(!has(&crawled, u) && !has(&kept, u), "{u} isn't by default");
    }
    assert_eq!(uncrawlable, 0);

    let (crawled, kept, uncrawlable, canonicals) = crawl(|c| {
        (c.crawl_internal, c.crawl_meta_refresh, c.store_iframes, c.store_canonicals) = (false, false, false, false);
        (c.crawl_media, c.store_amp, c.crawl_mobile_alternate, c.store_uncrawlable) = (true, true, true, true);
    });
    assert!(!has(&crawled, "/page") && has(&kept, "/page"), "only kept");
    assert!(has(&crawled, "/frame") && !has(&kept, "/frame"), "only crawled");
    assert!(has(&crawled, "/canonical") && !has(&kept, "/canonical") && canonicals == 0);
    assert!(has(&crawled, "/v.mp4") && has(&crawled, "/m"));
    assert!(!has(&crawled, "/amp") && has(&kept, "/amp"));
    assert!(!has(&crawled, "/span") && has(&kept, "/span") && uncrawlable == 1);
}

#[test]
fn social_images_are_measured_and_judged() {
    use crawlcraft_core::columns::ImageFact;
    use crawlcraft_core::{Column, FilterId, TabId, tabs};
    // A GIF of 1144 by 624 pixels, whatever its address says.
    let base = serve_with(|path| match path {
        "/" => r#"<html><head><meta property="og:image" content="/small.png"><meta property="og:image" content="/missing.png">
            <meta name="twitter:image" content="/page"></head><body></body></html>"#
            .into(),
        "/small.png" => "GIF89a\x78\x04\x70\x02".into(),
        "/missing.png" => String::new(),
        _ => "<html><body>not an image</body></html>".into(),
    });
    let mut s = Session::default();
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    s.wait(|_| {});
    let a = s.analysis();
    s.with_data(|d| {
        let home = d.get(&format!("{base}/")).expect("crawled");
        let shows = |f: FilterId| tabs::matches(TabId::Social, f, home, &a, &Default::default());
        // Every image counts: the first is small, the second is gone.
        assert!(shows(FilterId::OgImageWrongSize) && shows(FilterId::NonOkOgImage) && !shows(FilterId::InvalidOgImage));
        assert!(shows(FilterId::InvalidXImage) && !shows(FilterId::XImageWrongSize));
        let cell = |fact| Column::OgImage(fact).value(home, &a);
        assert_eq!((cell(ImageFact::Dimensions), cell(ImageFact::Ratio)), ("1144x624".into(), "1.83:1".into()));
    });
}

#[test]
fn the_images_sitemap_lists_each_pages_working_images() {
    let base = serve_with(|path| {
        match path {
        "/" => r#"<html><body><img src="/b.png?x=1&amp;y=2"><img src="/b.png?x=1&amp;y=2"><img src="/missing.png"><img src="data:image/gif;base64,R0"><img src="https://cdn.invalid/a.png"><a href="/plain">plain</a><a href="/hidden">hidden</a></body></html>"#.into(),
        "/hidden" => r#"<html><head><meta name="robots" content="noindex"></head><body><img src="/b.png?x=1&amp;y=2"></body></html>"#.into(),
        "/missing.png" => String::new(),
        _ => "<html><body>no images</body></html>".into(),
    }
    });
    let mut s = Session::default();
    let mut c = s.config();
    c.check_external = false;
    s.dispatch(Command::SetConfig(Box::new(c))).expect("config");
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    s.wait(|_| {});
    let path = std::env::temp_dir().join(format!("crawlcraft-images-{}.xml", std::process::id()));
    s.dispatch(Command::ExportImagesSitemap(path.clone())).expect("export");
    let xml = std::fs::read_to_string(&path).unwrap_or_default();
    let _ = std::fs::remove_file(&path);
    let locs: Vec<&str> = xml.lines().map(str::trim).filter(|l| l.contains("loc>")).collect();
    let image = |u: &str| format!("<image:loc>{u}</image:loc>");
    assert_eq!(locs, [format!("<loc>{base}/</loc>"), image(&format!("{base}/b.png?x=1&amp;y=2"))], "{xml}");
}

#[test]
fn crawl_analysis_fills_its_filters_only_when_it_has_run() {
    // /far is a canonical and the target of a chain, and no page links to it.
    let base = serve_with(|path| match path {
        "/" => r#"<a href="/near">near</a>"#.into(),
        _ => r#"<link rel="canonical" href="/far"><a href="/">home</a>"#.into(),
    });
    let unlinked = |s: &mut Session| {
        use crawlcraft_core::{FilterId, TabId};
        s.filter_counts().get(TabId::Canonicals, FilterId::UnlinkedCanonical)
    };
    let mut s = Session::default();
    let mut c = s.config();
    c.crawl_analysis.auto = false;
    s.dispatch(Command::SetConfig(Box::new(c.clone()))).expect("config");
    s.dispatch(Command::Analyse).expect_err("nothing to analyse");
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    s.wait(|_| {});
    assert_eq!((s.analysed(), unlinked(&mut s)), (false, 0));
    assert!(s.analysis().link_scores.is_empty());

    s.dispatch(Command::Analyse).expect("analyse");
    assert!(unlinked(&mut s) > 0);
    assert!(!s.analysis().link_scores.is_empty());

    // Crawling on makes it out of date.
    s.dispatch(Command::Respider(vec![format!("{base}/near")])).expect("again");
    s.wait(|_| {});
    assert_eq!((s.analysed(), unlinked(&mut s)), (false, 0));

    // On its own at the end of a crawl, without the step that's switched off.
    c.crawl_analysis.auto = true;
    c.crawl_analysis.off.insert(crawlcraft_core::crawl_analysis::Step::Canonicals);
    s.dispatch(Command::SetConfig(Box::new(c))).expect("config");
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    s.wait(|_| {});
    assert_eq!((s.analysed(), unlinked(&mut s)), (true, 0));
    assert!(!s.analysis().link_scores.is_empty());
}

#[test]
fn a_setting_changed_during_a_crawl_waits_for_the_next_one() {
    // Each page links to the next, so most of the crawl is still ahead when it's paused.
    let base = serve_with(|path| {
        let n: u32 = path.trim_start_matches('/').parse().unwrap_or(0);
        if n < 30 { format!("<html><body><a href=\"/{}\">next</a></body></html>", n + 1) } else { "<html></html>".into() }
    });
    let mut s = Session::default();
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    s.dispatch(Command::Pause).expect("pause");
    let mut c = s.config();
    c.max_urls = 1;
    s.dispatch(Command::SetConfig(Box::new(c))).expect("config");
    s.dispatch(Command::Resume).expect("resume");
    s.wait(|_| {});
    assert_eq!(s.with_data(|d| d.records.len()), 31, "the crawl keeps the limit it started with");
    s.dispatch(Command::Start(format!("{base}/"))).expect("start again");
    s.wait(|_| {});
    assert_eq!(s.with_data(|d| d.records.len()), 1, "the next one has the new limit");
}

/// A stand-in for the PageSpeed API: refuses any key but "good", fails the test of `/linked` and
/// answers for other pages. Returns its address.
fn serve_pagespeed() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr");
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(&stream);
            let mut first = String::new();
            let _ = reader.read_line(&mut first);
            let (mut line, mut key) = (String::new(), String::new());
            while reader.read_line(&mut line).is_ok_and(|n| n > 2) {
                if let Some(v) = line.to_ascii_lowercase().strip_prefix("x-goog-api-key:") {
                    key = v.trim().to_string();
                }
                line.clear();
            }
            let asked = url::Url::parse(&format!("http://api{}", first.split_whitespace().nth(1).unwrap_or("/"))).expect("a request");
            let page = asked.query_pairs().find(|(k, _)| k == "url").map(|(_, v)| v.into_owned()).unwrap_or_default();
            let (status, body) = if key != "good" {
                ("400 Bad Request", r#"{"error": {"message": "API key not valid.", "details": [{"reason": "API_KEY_INVALID"}]}}"#.to_string())
            } else if page.ends_with("/linked") {
                ("400 Bad Request", r#"{"error": {"message": "The page didn't load."}}"#.to_string())
            } else {
                let audits = r#"{"unused-css-rules": {"score": 0, "details": {"overallSavingsBytes": 1234, "items": []}}}"#;
                (
                    "200 OK",
                    format!(r#"{{"lighthouseResult": {{"finalUrl": "{page}", "categories": {{"performance": {{"score": 0.4}}}}, "audits": {audits}}}}}"#),
                )
            };
            let mut s = &stream;
            let _ = write!(s, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        }
    });
    format!("http://{addr}/run")
}

#[test]
fn pages_are_tested_by_pagespeed_before_the_crawl_ends() {
    use crawlcraft_core::pagespeed::{Audit, Failure};
    use crawlcraft_core::{ApiAccess, FilterId, Secret, TabId};
    let base = serve();
    let api = serve_pagespeed();
    let mut s = Session::default();
    let mut c = s.config();
    c.pagespeed.enabled = true;
    c.pagespeed.per_minute = 6000;
    c.apis = ApiAccess { pagespeed_key: Secret("bad".into()), pagespeed_endpoint: Some(api), ..ApiAccess::default() };
    s.dispatch(Command::SetConfig(Box::new(c.clone()))).expect("config");
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    s.wait(|_| {});
    // A refused key stops the requests, not the crawl.
    let p = s.pagespeed_progress();
    assert!(p.halted.is_some() && p.done == 0 && p.skipped == p.total(), "{p:?}");
    assert_eq!(s.with_data(|d| d.records.len()), 2);

    // With a good one the finished crawl is asked about, and ends again.
    assert!(crawlcraft_engine::pagespeed::check(&c).is_err());
    c.apis.pagespeed_key = Secret("good".into());
    assert_eq!(crawlcraft_engine::pagespeed::check(&c), Ok(()));
    s.dispatch(Command::SetConfig(Box::new(c))).expect("config");
    s.dispatch(Command::RequestPageSpeed(Vec::new())).expect("request");
    s.wait(|_| {});
    let p = s.pagespeed_progress();
    assert_eq!((p.done, p.failed, p.total(), p.halted), (1, 1, 2, None));
    s.with_data(|d| {
        let of = |path: &str| d.get(&format!("{base}{path}")).and_then(|r| r.pagespeed.clone()).expect(path);
        assert_eq!(of("/").failed, [Audit::UnusedCss]);
        assert_eq!(of("/linked").failure, Some(Failure::Api("The page didn't load.".into())));
    });
    assert_eq!(s.filter_counts().get(TabId::PageSpeed, FilterId::PageSpeed(Audit::UnusedCss)), 1);

    // A page crawled again is tested again.
    s.dispatch(Command::Respider(vec![format!("{base}/")])).expect("respider");
    s.wait(|_| {});
    assert!(s.with_data(|d| d.get(&format!("{base}/")).is_some_and(|r| r.pagespeed.is_some())));
}

#[test]
fn apis_mode_asks_the_services_and_never_the_site() {
    use crawlcraft_core::{ApiAccess, Secret, TabId};
    let site = TcpListener::bind("127.0.0.1:0").expect("bind");
    site.set_nonblocking(true).expect("nonblocking");
    let base = format!("http://{}", site.local_addr().expect("addr"));
    let list = format!("{base}/a\n{base}/linked\n{base}/file.pdf\n{base}/a\n");
    let mut s = Session::default();
    s.dispatch(Command::AskApis(list.clone())).expect_err("no service is on");
    assert_eq!(s.with_data(|d| d.records.len()), 0);

    let mut c = s.config();
    c.pagespeed.enabled = true;
    c.pagespeed.per_minute = 6000;
    c.apis = ApiAccess { pagespeed_key: Secret("good".into()), pagespeed_endpoint: Some(serve_pagespeed()), ..ApiAccess::default() };
    s.dispatch(Command::SetConfig(Box::new(c))).expect("config");
    s.dispatch(Command::AskApis(list)).expect("start");
    s.wait(|_| {});
    assert_eq!(s.mode(), CrawlMode::Apis);
    // The PDF is no page to test; the one asked twice is asked about once.
    let p = s.pagespeed_progress();
    assert_eq!((p.done, p.failed, p.total()), (1, 1, 2));
    s.with_data(|d| {
        assert_eq!(d.list_order.len(), 3);
        assert!(d.records.iter().all(|r| r.is_unrequested() && TabId::LinkMetrics.includes(r)));
        assert!(d.get(&format!("{base}/a")).is_some_and(|r| r.pagespeed.is_some()));
    });
    s.dispatch(Command::Respider(vec![format!("{base}/a")])).expect_err("nothing was crawled");
    assert!(site.accept().is_err_and(|e| e.kind() == std::io::ErrorKind::WouldBlock), "a request reached the site");
}

/// Run with `cargo test -p crawlcraft-engine -- --ignored` where Chrome or Chromium is installed.
#[test]
#[ignore = "needs Chrome or Chromium"]
fn snippets_change_and_read_rendered_pages_and_save_only_in_their_folder() {
    use crawlcraft_core::snippets::{FOLDER, Snippet, SnippetKind};
    let base = serve_with(|path| match path {
        "/" => r#"<html><body><button onclick="document.body.insertAdjacentHTML('beforeend', '<a href=&quot;/added&quot;>more</a>')">b</button></body></html>"#
            .into(),
        _ => "<html><body><p>page</p></body></html>".into(),
    });
    let folder = std::env::temp_dir().join(format!("crawlcraft-snippets-test-{}", std::process::id()));
    let extraction = |name: &str, code: &str| Snippet { name: name.into(), code: code.into(), ..Snippet::default() };
    let mut s = Session::default();
    let mut c = s.config();
    c.render.mode = crawlcraft_core::Rendering::JavaScript;
    c.render.screenshots = false;
    c.snippet_folder = folder.display().to_string();
    c.snippets = vec![
        Snippet { kind: SnippetKind::Action, ..extraction("click", "document.querySelector('button')?.click();") },
        extraction("links", "return new Promise((r) => setTimeout(() => r(document.links.length), 50));"),
        extraction("broken", "\nreturn missing.length;"),
        extraction("save", "return crawl.save('../../' + (location.pathname.slice(1) || 'home') + '.txt', 'text');"),
        Snippet { content_types: "image/png".into(), ..extraction("images", "return 1;") },
    ];
    s.dispatch(Command::SetConfig(Box::new(c))).expect("config");
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    wait_until(CRAWL_LIMIT, || crawl_over(&mut s));
    let a = s.analysis();
    let names: Vec<String> = crawlcraft_core::TabId::CustomJavaScript.columns_in(crawlcraft_core::FilterId::All, &a).iter().map(|c| c.header_in(&a)).collect();
    assert!(names.contains(&"links 1".to_string()) && !names.iter().any(|n| n.starts_with("click")), "{names:?}");
    s.with_data(|d| {
        assert!(d.get(&format!("{base}/added")).is_some(), "what an action adds to a page is crawled");
        let [links, broken, save, images] = &d.get(&format!("{base}/")).expect("home").audit.snippets[..] else { panic!("one result each") };
        assert_eq!(links.values, ["1"]);
        assert!(broken.error.as_ref().is_some_and(|e| e.contains("missing") && e.contains("line 2")), "{broken:?}");
        assert!(save.error.is_none() && images.is_empty());
    });
    assert!(folder.join(FOLDER).join("home.txt").is_file() && folder.join(FOLDER).join("added.txt").is_file());
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn misspelt_words_are_reported_and_accepted_ones_are_not() {
    use crawlcraft_core::spelling::{ErrorKind, Section, SpellingConfig};
    let base = serve_with(|path| {
        match path {
            "/" => {
                "<html lang=en><title>A tset page</title><nav>Menuu</nav><p>The <b>qadresz</b> of the the Zorblax office.</p><pre>lett x</pre>\
                 <a href=/plain>more</a><a href=/other>more</a>"
            }
            "/plain" => "<html lang=en><title>Fine</title><p>Nothing is wrong with this page.",
            _ => "<html lang=qaa><title>Xqzw</title><p>Xqzw vvrt.",
        }
        .into()
    });
    let crawl = |spelling: SpellingConfig| {
        let mut s = Session::default();
        s.dispatch(Command::SetConfig(Box::new(crawlcraft_core::CrawlConfig { spelling, ..Default::default() }))).expect("config");
        s.dispatch(Command::Start(format!("{base}/"))).expect("start");
        s.wait(|_| {});
        s
    };
    let ignored = [("en".to_string(), vec!["Zorblax".to_string()])].into();
    let mut s = crawl(SpellingConfig { spelling: true, grammar: true, ignored, ..SpellingConfig::default() });
    let found = |s: &Session, path: &str| {
        s.with_data(|d| d.records.iter().find(|r| r.address.ends_with(path)).and_then(|r| r.audit.language.clone()).expect("the page was checked"))
    };
    let home = found(&s, "/");
    let errors: Vec<_> = home.errors.iter().map(|e| (e.kind, e.section, e.text.as_str())).collect();
    use ErrorKind::{Grammar, Spelling};
    assert_eq!(errors, [(Spelling, Section::Body, "qadresz"), (Grammar, Section::Body, "the the"), (Spelling, Section::Title, "tset")]);
    assert_eq!(home.errors[0].in_context(), "The qadresz of the the Zorblax office.");
    assert!(found(&s, "/plain").errors.is_empty());
    let unknown = found(&s, "/other");
    assert!(unknown.no_dictionary && unknown.errors.is_empty(), "never checked in another language");
    assert_eq!(s.filter_counts().get(crawlcraft_core::TabId::Content, crawlcraft_core::FilterId::LanguageErrors(Spelling)), 1);

    // An accepted word goes from the results and stays away when the pages are checked again.
    let accept = |word: &str| Command::AcceptWord { word: word.into(), language: "en-us".into(), everywhere: false };
    s.dispatch(accept("qadresz")).expect("accept");
    s.dispatch(Command::IgnoreRule { rule: crawlcraft_core::spelling::rule_of(&home.errors[1].detail), language: "en".into() }).expect("rule");
    let left = |s: &Session| found(s, "/").errors.iter().map(|e| e.text.clone()).collect::<Vec<_>>();
    assert_eq!(left(&s), ["tset"]);
    let check_again = |s: &mut Session| {
        s.dispatch(Command::CheckLanguage(Vec::new())).expect("check");
        while s.language_progress().is_some() {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    };
    check_again(&mut s);
    assert_eq!(left(&s), ["tset"]);
    // Other settings count for crawled pages only once these are checked again.
    let mut c = s.config();
    c.spelling.ignored.clear();
    s.dispatch(Command::SetConfig(Box::new(c))).expect("config");
    assert!(s.language_outdated());
    check_again(&mut s);
    assert!(!s.language_outdated());
    assert_eq!(left(&s), ["qadresz", "Zorblax", "tset"]);
    let top = s.with_data(|d| crawlcraft_engine::proofing::summary(&d.records));
    assert_eq!((top.len(), top[0].urls), (3, 1));
    assert!(crawl(SpellingConfig::default()).with_data(|d| d.records.iter().all(|r| r.audit.language.is_none())), "nothing is checked unless it's asked for");
}

#[test]
fn a_compressed_page_counts_as_what_came_over_the_network() {
    use std::io::Write as _;
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let url = format!("http://{}/", listener.local_addr().expect("addr"));
    let html = format!("<title>Long</title><p>{}</p>", "the same words again ".repeat(500));
    let plain = html.len() as u64;
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    gz.write_all(html.as_bytes()).expect("compress");
    let packed = gz.finish().expect("compress");
    let size = packed.len() as u64;
    std::thread::spawn(move || {
        for mut s in listener.incoming().flatten() {
            let mut reader = BufReader::new(s.try_clone().expect("clone"));
            let mut line = String::new();
            while reader.read_line(&mut line).is_ok_and(|n| n > 2) {
                line.clear();
            }
            // Two pages over one connection would count apart too, but closing keeps the server simple.
            let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Encoding: gzip\r\nContent-Length: {size}\r\nConnection: close\r\n\r\n");
            let _ = s.write_all(&packed);
        }
    });
    let client = crawlcraft_engine::fetch::agent(&crawlcraft_core::CrawlConfig::default()).expect("a client");
    for _ in 0..2 {
        let f = crawlcraft_engine::fetch::get(&client, &url, 1 << 20, &[]).expect("answers");
        assert_eq!((f.transferred, f.body.len() as u64), (size, plain), "the last answer's bytes aren't counted again");
        assert!(f.headers.iter().any(|(k, v)| k == "content-encoding" && v == "gzip"), "the header ureq drops is back");
    }
}

#[test]
fn a_gzipped_sitemap_is_read_without_content_encoding() {
    let urls: String = (1..=3).map(|i| format!("<url><loc>https://a.test/{i}</loc></url>")).collect();
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    gz.write_all(format!("<urlset>{urls}</urlset>").as_bytes()).expect("compress");
    let packed = gz.finish().expect("compress");
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("addr"));
    std::thread::spawn(move || {
        for mut s in listener.incoming().flatten() {
            let mut reader = BufReader::new(s.try_clone().expect("clone"));
            let mut first = String::new();
            let _ = reader.read_line(&mut first);
            let mut line = String::new();
            while reader.read_line(&mut line).is_ok_and(|n| n > 2) {
                line.clear();
            }
            let path = first.split_whitespace().nth(1).unwrap_or("/");
            // The sitemap is served as application/gzip, with no Content-Encoding for the client to undo.
            let (kind, body): (&str, &[u8]) = match path {
                "/sitemap.xml.gz" => ("application/gzip", packed.as_slice()),
                "/" => ("text/html", "<html><head><title>home</title></head><body>home</body></html>".as_bytes()),
                _ => ("text/html", &[]),
            };
            let status = if body.is_empty() { "404 Not Found" } else { "200 OK" };
            let _ = write!(s, "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let _ = s.write_all(body);
        }
    });
    let sitemap = format!("{base}/sitemap.xml.gz");
    let mut s = Session::default();
    let mut c = s.config();
    c.crawl_sitemaps = true;
    c.crawl_these_sitemaps = true;
    c.sitemap_urls = vec![sitemap.clone()];
    s.dispatch(Command::SetConfig(Box::new(c))).expect("config");
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    s.wait(|_| {});
    let entries = s.with_data(|d| d.records.iter().find(|r| r.address == sitemap).and_then(|r| r.sitemap_entries));
    assert_eq!(entries, Some(3), "every <loc> in the compressed sitemap is read");
}

/// Serves one HTTPS page with a self-signed certificate for `localhost`; returns the address and
/// the certificate as PEM.
fn serve_tls() -> (String, String) {
    serve_tls_with("", |_| "<html><head><title>private</title></head></html>".to_string())
}

/// [`serve_tls`] with extra answer headers (each ending in CRLF) and a body made from the port.
fn serve_tls_with(headers: &'static str, body: fn(u16) -> String) -> (String, String) {
    use std::sync::Arc;
    let rcgen::CertifiedKey { cert, signing_key } = rcgen::generate_simple_self_signed(vec!["localhost".to_string()]).expect("certificate");
    let key = rustls::pki_types::PrivateKeyDer::Pkcs8(signing_key.serialize_der().into());
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .expect("protocols")
        .with_no_client_auth()
        .with_single_cert(vec![cert.der().clone()], key)
        .expect("server config");
    let config = Arc::new(config);
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("addr").port();
    std::thread::spawn(move || {
        for tcp in listener.incoming().flatten() {
            let Ok(conn) = rustls::ServerConnection::new(config.clone()) else { continue };
            let mut tls = rustls::StreamOwned::new(conn, tcp);
            let mut reader = BufReader::new(&mut tls);
            let mut line = String::new();
            // A client that refuses the certificate ends the handshake here.
            while reader.read_line(&mut line).is_ok_and(|n| n > 2) {
                line.clear();
            }
            let body = body(port);
            let _ = write!(tls, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            tls.conn.send_close_notify();
            let _ = tls.flush();
        }
    });
    (format!("https://localhost:{port}/"), cert.pem())
}

#[test]
fn a_site_signed_by_a_private_authority_is_crawled_once_its_certificate_is_trusted() {
    use crawlcraft_engine::{certs, fetch};
    let (url, pem) = serve_tls();
    let mut config = crawlcraft_core::CrawlConfig::default();
    assert!(fetch::get(&fetch::agent(&config).expect("a client"), &url, 1 << 20, &[]).is_err(), "an unknown authority is refused");
    let trusted = certs::read(pem.as_bytes()).expect("the PEM file reads");
    assert!(trusted.first().is_some_and(|c| !c.subject.is_empty()), "the certificate names who it was issued to");
    config.system.trusted_certs = trusted.into_iter().map(|c| c.der).collect();
    let page = fetch::get(&fetch::agent(&config).expect("a client"), &url, 1 << 20, &[]).expect("trusted now");
    assert!(String::from_utf8_lossy(&page.body).contains("private"));
}

#[test]
fn a_certificate_name_is_shown_without_control_characters() {
    use crawlcraft_engine::certs;
    let mut params = rcgen::CertificateParams::new(vec!["localhost".to_string()]).expect("params");
    params.distinguished_name.push(rcgen::DnType::CommonName, rcgen::DnValue::Utf8String("evil\u{1b}]0;title\u{7}".to_string()));
    let key = rcgen::KeyPair::generate().expect("key");
    let cert = params.self_signed(&key).expect("certificate");
    let info = certs::describe(cert.der()).expect("the certificate reads");
    assert!(!info.subject.chars().any(char::is_control), "no raw control character reaches the output: {:?}", info.subject);
    assert!(info.subject.contains("evil") && info.subject.contains("title"), "the name's text is kept");
}

#[test]
fn the_certificate_a_site_shows_is_found_and_makes_it_trusted() {
    use crawlcraft_engine::{certs, fetch};
    let (url, _) = serve_tls();
    let mut config = crawlcraft_core::CrawlConfig::default();
    let shown = certs::discover(&url, &config.system).expect("the site shows its certificate");
    assert!(!shown.trusted && shown.authority().is_some_and(|c| c.self_signed));
    // Saved as a file and read back, as the command line does.
    let read = certs::read(certs::pem(&shown.chain).as_bytes()).expect("the PEM text reads");
    config.system.trusted_certs = read.into_iter().map(|c| c.der).collect();
    assert!(fetch::get(&fetch::agent(&config).expect("a client"), &url, 1 << 20, &[]).is_ok());
    assert!(certs::discover(&url, &config.system).expect("again").trusted);
}

/// Serves a home page with a srcset image and two links to parts of one page.
fn serve_parts() -> String {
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
            let body = match path.as_str() {
                "/" => r#"<html><body><img src="/a.png" srcset="/a-2x.png 2x"><a href="/doc#one">1</a><a href="/doc#two">2</a></body></html>"#,
                _ => "<html><body>page</body></html>",
            };
            let status = if path == "/robots.txt" { "404 Not Found" } else { "200 OK" };
            let mut s = &stream;
            let _ = write!(s, "HTTP/1.1 {status}\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        }
    });
    format!("http://{addr}")
}

fn crawled_with(base: &str, set: impl FnOnce(&mut crawlcraft_core::CrawlConfig)) -> Vec<String> {
    let mut s = Session::default();
    let mut c = s.config();
    set(&mut c);
    s.dispatch(Command::SetConfig(Box::new(c))).expect("config");
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    s.wait(|_| {});
    s.with_data(|d| d.records.iter().map(|r| r.address.clone()).collect())
}

#[test]
fn the_scope_decides_which_urls_are_crawled() {
    use crawlcraft_core::Scope;
    let base = serve_with(|path| match path {
        "/blog/" => r#"<html><body><a href="/blog/post">p</a><a href="/shop">s</a><img src="/blog/i.png"></body></html>"#.into(),
        "/shop" => r#"<html><body><a href="/shop/shoes">s</a></body></html>"#.into(),
        _ => "<html><body>page</body></html>".into(),
    });
    let crawl = |scope| {
        let mut found = crawled_with(&format!("{base}/blog"), |c| c.set_scope(scope));
        found.iter_mut().for_each(|u| *u = u.trim_start_matches(&base).to_string());
        found.sort();
        found
    };
    assert_eq!(crawl(Scope::Subdomain), ["/blog/", "/blog/i.png", "/blog/post", "/shop", "/shop/shoes"]);
    assert_eq!(crawl(Scope::Subfolder), ["/blog/", "/blog/i.png", "/blog/post"]);
    assert_eq!(crawl(Scope::ExactUrl), ["/blog/"], "not even the page's images");
}

#[test]
fn srcset_images_and_fragments_are_crawled_only_when_switched_on() {
    let base = serve_parts();
    let plain = crawled_with(&base, |_| {});
    assert!(!plain.iter().any(|u| u.ends_with("a-2x.png")), "srcset images are left out by default: {plain:?}");
    assert_eq!(plain.iter().filter(|u| u.contains("/doc")).count(), 1, "doc#one and doc#two are one URL by default: {plain:?}");
    let all = crawled_with(&base, |c| {
        c.extract_srcset = true;
        c.crawl_fragments = true;
    });
    assert!(all.iter().any(|u| u.ends_with("a-2x.png")), "srcset images are read when asked: {all:?}");
    assert!(all.iter().filter(|u| u.contains("/doc#")).count() >= 2, "each part is a URL of its own when asked: {all:?}");
}

#[test]
fn after_a_site_asks_for_https_only_its_http_links_are_a_307_to_https() {
    use crawlcraft_engine::certs;
    let (url, pem) = serve_tls_with("Strict-Transport-Security: max-age=31536000\r\n", |port| {
        format!(r#"<html><body><a href="http://localhost:{port}/plain">x</a></body></html>"#)
    });
    let mut s = Session::default();
    let mut c = s.config();
    c.system.trusted_certs = certs::read(pem.as_bytes()).expect("pem").into_iter().map(|c| c.der).collect();
    c.respect_hsts = true;
    s.dispatch(Command::SetConfig(Box::new(c))).expect("config");
    s.dispatch(Command::Start(url.clone())).expect("start");
    s.wait(|_| {});
    let plain = s.with_data(|d| d.records.iter().find(|r| r.address.starts_with("http://")).map(|r| (r.status_code, r.redirect_url.clone())));
    let (code, to) = plain.expect("the http:// link is listed");
    assert_eq!(code, 307, "reported as the browser's internal redirect");
    assert!(to.is_some_and(|t| t.starts_with("https://") && t.ends_with("/plain")), "to the same URL over https");
}

/// Serves a home page that sets a cookie and links to `/next`, whose title says whether the
/// cookie came back.
fn serve_cookies() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr");
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(&stream);
            let mut first = String::new();
            let _ = reader.read_line(&mut first);
            let mut line = String::new();
            let mut cookie = false;
            while reader.read_line(&mut line).is_ok_and(|n| n > 2) {
                cookie |= line.to_ascii_lowercase().starts_with("cookie:") && line.contains("visit=1");
                line.clear();
            }
            let path = first.split_whitespace().nth(1).unwrap_or("/").to_string();
            let (extra, body) = match path.as_str() {
                "/" => ("Set-Cookie: visit=1; Path=/\r\n", r#"<html><head><title>home</title></head><body><a href="/next">n</a></body></html>"#.to_string()),
                _ => ("", format!("<html><head><title>{}</title></head></html>", if cookie { "with cookie" } else { "without cookie" })),
            };
            let status = if path == "/robots.txt" { "404 Not Found" } else { "200 OK" };
            let mut s = &stream;
            let _ = write!(s, "HTTP/1.1 {status}\r\nContent-Type: text/html\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        }
    });
    format!("http://{addr}")
}

#[test]
fn cookies_are_sent_back_only_when_storage_keeps_them() {
    let base = serve_cookies();
    let title = |storage| {
        let mut s = Session::default();
        let mut c = s.config();
        c.max_threads = 1;
        c.cookie_storage = storage;
        s.dispatch(Command::SetConfig(Box::new(c))).expect("config");
        s.dispatch(Command::Start(format!("{base}/"))).expect("start");
        s.wait(|_| {});
        s.with_data(|d| d.records.iter().find(|r| r.address.ends_with("/next")).and_then(|r| r.titles.first().cloned()))
    };
    assert_eq!(title(crawlcraft_core::CookieStorage::DoNotStore).as_deref(), Some("without cookie"));
    assert_eq!(title(crawlcraft_core::CookieStorage::SessionOnly).as_deref(), Some("without cookie"), "a page's cookies go no further than the page");
    assert_eq!(title(crawlcraft_core::CookieStorage::Persistent).as_deref(), Some("with cookie"));
}

#[test]
fn the_headers_sent_are_kept_without_what_is_secret() {
    use crawlcraft_core::extraction::Item;
    use crawlcraft_engine::reports::DetailTable;
    let base = serve_cookies();
    let run = |left_out: Option<Item>| {
        let mut s = Session::default();
        let mut c = s.config();
        (c.max_threads, c.cookie_storage) = (1, crawlcraft_core::CookieStorage::Persistent);
        c.http_headers = [("Authorization", "Bearer hush"), ("Accept-Language", "tr")].map(|(k, v)| (k.into(), v.into())).into();
        c.not_extracted = left_out.into_iter().collect();
        s.dispatch(Command::SetConfig(Box::new(c))).expect("config");
        s.dispatch(Command::Start(format!("{base}/"))).expect("start");
        s.wait(|_| {});
        s
    };
    let next = vec![format!("{base}/next")];
    let table = |s: &mut Session| {
        let a = s.analysis();
        s.with_data(|d| DetailTable::Headers.build(d, &a.options, &next)).rows
    };
    let mut s = run(None);
    let rows = table(&mut s);
    let value = |message: &str, name: &str| rows.iter().find(|r| r[1] == message && r[2].eq_ignore_ascii_case(name)).map(|r| r[3].as_str());
    assert_eq!(value("Request", "Accept-Language"), Some("tr"));
    assert_eq!(value("Request", "User-Agent"), Some(s.config().user_agent.as_str()));
    assert_eq!((value("Request", "Authorization"), value("Request", "Cookie")), (Some("(not kept)"), Some("(not kept)")));
    assert_eq!((value("Response", "Status Code"), value("Response", "Content-Type")), (Some("200"), Some("text/html")));

    let file = std::env::temp_dir().join(format!("crawlcraft-headers-{}.crawlcraft", std::process::id()));
    s.dispatch(Command::SaveCrawl(file.clone())).expect("save");
    let mut opened = Session::default();
    opened.dispatch(Command::OpenCrawl(file.clone())).expect("open");
    assert_eq!(table(&mut opened), rows);
    let _ = std::fs::remove_file(&file);

    assert!(table(&mut run(Some(Item::HttpHeaders))).is_empty());
}

#[test]
fn what_extraction_leaves_out_is_not_in_the_crawl() {
    use crawlcraft_core::extraction::Item;
    let base = serve_noindex();
    let run = |left_out: &[Item]| {
        let mut s = Session::default();
        let mut c = s.config();
        c.respect_noindex = true;
        c.not_extracted = left_out.iter().copied().collect();
        s.dispatch(Command::SetConfig(Box::new(c))).expect("config");
        s.dispatch(Command::Start(format!("{base}/"))).expect("start");
        s.wait(|_| {});
        s.with_data(|d| {
            let home = d.records.iter().find(|r| r.address == format!("{base}/")).expect("home");
            (d.records.len(), home.source.is_some(), home.response_time_ms, home.left_out.len())
        })
    };
    let (all, source, _, none) = run(&[]);
    assert!(source && none == 0);
    let (seen, source, time, two) = run(&[Item::MetaRobots, Item::Html, Item::ResponseTime]);
    assert_eq!((seen, source, time, two), (all + 1, false, 0, 3), "the noindex page is reported when nobody reads its directive");
}

/// Serves a home page linking to a noindex page, which links on to `/after`.
fn serve_noindex() -> String {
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
            let body = match path.as_str() {
                "/" => r#"<html><body><a href="/hidden">h</a></body></html>"#,
                "/hidden" => r#"<html><head><meta name="robots" content="noindex"></head><body><a href="/after">a</a></body></html>"#,
                _ => "<html><body>page</body></html>",
            };
            let status = if path == "/robots.txt" { "404 Not Found" } else { "200 OK" };
            let mut s = &stream;
            let _ = write!(s, "HTTP/1.1 {status}\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        }
    });
    format!("http://{addr}")
}

#[test]
fn a_respected_noindex_page_is_followed_but_left_out_of_the_results() {
    let base = serve_noindex();
    let mut s = Session::default();
    let mut c = s.config();
    c.respect_noindex = true;
    s.dispatch(Command::SetConfig(Box::new(c))).expect("config");
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    s.wait(|_| {});
    let urls: Vec<String> = s.with_data(|d| d.records.iter().map(|r| r.address.clone()).collect());
    assert!(!urls.iter().any(|u| u.ends_with("/hidden")), "the noindex page isn't listed: {urls:?}");
    assert!(urls.iter().any(|u| u.ends_with("/after")), "its links were still followed: {urls:?}");
    let p = s.progress();
    assert_eq!(p.completed, p.total, "the crawl still counts it as done");
    let after = |s: &Session| s.with_data(|d| d.records.iter().find(|r| r.address.ends_with("/after")).map(|r| r.address.clone())).expect("after");
    let a = s.analysis();
    assert!(a.flags_of(&after(&s)).hyperlink_inlinks > 0, "the left-out page's link counts as an inlink");
    let path = std::env::temp_dir().join(format!("crawlcraft-left-out-{}.crawlcraft", std::process::id()));
    s.dispatch(Command::SaveCrawl(path.clone())).expect("save");
    let mut again = Session::default();
    again.dispatch(Command::OpenCrawl(path.clone())).expect("open");
    let _ = std::fs::remove_file(&path);
    let p = again.progress();
    assert_eq!(p.completed, p.total, "saved and opened, it still counts as done");
    let hidden = format!("{base}/hidden");
    assert_eq!(again.respider(&[hidden]).expect("respider"), 1, "and it can be crawled again by its address");
    again.stop();
}

/// A site whose every page is `body`, with the headers `extra` gives for its path.
fn serve_headers(body: &'static str, extra: fn(&str) -> &'static str) -> String {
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
            let extra = extra(&path);
            let kind = if path.ends_with(".pdf") { "application/pdf" } else { "text/html" };
            let mut s = &stream;
            let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n{extra}Connection: close\r\n\r\n{body}", body.len());
        }
    });
    format!("http://{addr}")
}

#[test]
fn the_link_header_names_canonicals_pagination_and_hreflang() {
    const BODY: &str = "<head><link rel=\"canonical\" href=\"/html\"></head><body><a href=\"/a.pdf\">pdf</a></body>";
    let base = serve_headers(BODY, |path| match path {
        "/" => "Link: </http>; rel=canonical, </second>; rel=canonical\r\nLink: </2>; rel=\"next\", </0>; rel=previous, </de>; rel=alternate; hreflang=de\r\n",
        "/a.pdf" => "Link: </a>; rel=\"canonical\"\r\n",
        "/html" => "Link: </b>; rel=canonical; media=print\r\n",
        _ => "",
    });
    let mut s = Session::default();
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    s.wait(|_| {});
    s.with_data(|d| {
        let page = |path: &str| d.get(&format!("{base}{path}")).expect("the page was crawled");
        let home = page("/");
        assert_eq!(home.canonicals, [format!("{base}/html"), format!("{base}/http")], "the header's first comes after the HTML's");
        assert_eq!((&home.rel_next, &home.rel_prev), (&vec![format!("{base}/2")], &vec![format!("{base}/0")]));
        assert_eq!(home.hreflang.first().map(|h| h.code.as_str()), Some("de"));
        assert_eq!(page("/a.pdf").canonicals, [format!("{base}/a")], "a PDF has only the header");
        let invalid = page("/html");
        assert!(invalid.audit.canonical_invalid_attr && invalid.canonicals.len() == 1, "a canonical for print isn't one");
        let mut types: Vec<&str> = d.links.iter().filter(|l| l.from == home.address).map(|l| l.type_label()).collect();
        types.sort_unstable();
        assert_eq!(types, ["HTML Canonical", "HTTP Canonical", "HTTP Hreflang", "HTTP Rel Next", "HTTP Rel Prev", "Hyperlink"]);
    });
}

#[test]
fn the_language_versions_of_a_sitemap_belong_to_the_pages_it_lists() {
    static BASE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let base = BASE.get_or_init(|| {
        serve_with(|path| match path {
            "/sitemap.xml" => {
                // The start page has been read by then; the other one is only known from here.
                std::thread::sleep(std::time::Duration::from_millis(400));
                let base = BASE.get().expect("started");
                let entry = |page: &str| format!("<url><loc>{base}{page}</loc><xhtml:link rel=\"alternate\" hreflang=\"de\" href=\"{base}/de\"/></url>");
                format!("<urlset xmlns:xhtml=\"http://www.w3.org/1999/xhtml\">{}{}</urlset>", entry("/"), entry("/listed"))
            }
            "/" => "<head><link rel=\"alternate\" hreflang=\"en\" href=\"/\"></head><body>home</body>".into(),
            _ => "<body>page</body>".into(),
        })
    });
    let crawl = |store: bool, crawl: bool| {
        let mut s = Session::default();
        let mut c = s.config();
        (c.crawl_sitemaps, c.crawl_these_sitemaps, c.sitemap_urls) = (true, true, vec![format!("{base}/sitemap.xml")]);
        (c.store_hreflang, c.crawl_hreflang) = (store, crawl);
        s.dispatch(Command::SetConfig(Box::new(c))).expect("config");
        s.dispatch(Command::Start(format!("{base}/"))).expect("start");
        s.wait(|_| {});
        s.with_data(|d| {
            let versions = |path: &str| {
                let r = d.get(&format!("{base}{path}")).expect("the page was crawled");
                r.hreflang_by_origin().map(|(list, _)| list.iter().map(|h| h.code.clone()).collect::<Vec<_>>().join(" "))
            };
            let links = d.links.iter().filter(|l| l.type_label() == "Sitemap Hreflang" && l.to == format!("{base}/de")).count();
            (versions("/"), versions("/listed"), links, d.get(&format!("{base}/de")).is_some())
        })
    };
    let of = |list: [&str; 3]| list.map(String::from);
    let mut list = Session::default();
    let file = format!(
        "<?xml version=\"1.0\"?><urlset><url><loc>{base}/listed</loc><xhtml:link rel=\"alternate\" hreflang=\"fr\" href=\"{base}/fr\"/></url></urlset>"
    );
    list.dispatch(Command::StartList(file)).expect("a sitemap's text is a list");
    list.wait(|_| {});
    let read = list.with_data(|d| d.records.iter().map(|r| (r.address.clone(), r.hreflang.len(), r.sitemap_hreflang)).collect::<Vec<_>>());
    assert_eq!(read, [(format!("{base}/listed"), 1, 1)], "only what is listed is crawled");
    assert_eq!(crawl(true, true), (of(["en", "", "de"]), of(["", "", "de"]), 2, true));
    assert_eq!(crawl(true, false), (of(["en", "", "de"]), of(["", "", "de"]), 2, false), "named, not crawled");
    assert_eq!(crawl(false, false), (of(["", "", ""]), of(["", "", ""]), 0, false));
}

#[test]
fn a_stop_does_not_wait_for_answers_under_way() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("address"));
    let (asked, asks) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut open = Vec::new();
        for stream in listener.incoming().flatten() {
            let mut first = String::new();
            let _ = std::io::BufReader::new(&stream).read_line(&mut first);
            let path = first.split_whitespace().nth(1).unwrap_or("/").to_string();
            let answer = match path.as_str() {
                "/robots.txt" => "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                // Its body never comes to an end.
                "/half" => "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 900\r\n\r\n<html>",
                "/good" => "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 6\r\nConnection: close\r\n\r\n<html>",
                // No answer at all.
                _ => "",
            };
            let _ = (&stream).write_all(answer.as_bytes());
            if matches!(path.as_str(), "/robots.txt" | "/good") {
                continue;
            }
            open.push(stream);
            let _ = asked.send(path);
        }
    });
    let mut s = Session::default();
    s.dispatch(Command::StartList(format!("{base}/silent\n{base}/half\nhttp://10.255.255.1/"))).expect("start");
    for _ in 0..2 {
        asks.recv_timeout(CRAWL_LIMIT).expect("both were asked");
    }
    let before = std::time::Instant::now();
    s.stop();
    let took = before.elapsed();
    assert!(took < std::time::Duration::from_secs(3), "the stop took {took:?}");
    assert_eq!(s.state(), crawlcraft_engine::SpiderState::Idle);
    assert!(s.with_data(|d| !d.records.iter().any(|r| r.address.starts_with(&base))), "what was cut off isn't a result");
    // The site isn't held against its cut-off answers.
    s.dispatch(Command::StartList(format!("{base}/good"))).expect("again");
    s.wait(|_| {});
    assert_eq!(s.with_data(|d| d.records.iter().map(|r| (r.address.clone(), r.status_code)).collect::<Vec<_>>()), [(format!("{base}/good"), 200)]);
}

#[test]
fn repeated_x_robots_tag_and_refresh_lines_are_all_read() {
    let base = serve_headers("<html><body><a href=\"/refresh\">page</a></body></html>", |path| match path {
        // The origin sends one line of each, and a CDN adds a second.
        "/" => "X-Robots-Tag: noarchive\r\nX-Robots-Tag: noindex\r\n",
        "/refresh" => "Refresh: 5\r\nRefresh: 0; url=/after\r\n",
        _ => "",
    });
    let mut s = Session::default();
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    s.wait(|_| {});
    let status =
        |s: &Session, address: &str| s.with_data(|d| d.records.iter().find(|r| r.address == address).map(|r| r.indexability_status.clone())).expect("record");
    let robots = status(&s, &format!("{base}/"));
    assert!(robots.contains("noindex"), "the second X-Robots-Tag line counts: {robots:?}");
    let refresh = status(&s, &format!("{base}/refresh"));
    assert!(refresh.contains("Redirected"), "a second Refresh line with a URL counts: {refresh:?}");
}

#[test]
fn a_page_cut_off_inside_a_tag_does_not_hold_up_the_crawl() {
    let base = serve_with(|path| if path == "/" { "<title>T</title><a href=\"/x\">x</a><b é".into() } else { String::new() });
    let mut s = Session::default();
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while s.state() != crawlcraft_engine::SpiderState::Idle {
        assert!(std::time::Instant::now() < deadline, "the crawl never ended");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(s.with_data(|d| d.records.len()), 2, "the page and the one it links to");
}

#[test]
fn a_bulk_export_lists_only_the_links_its_filter_is_about() {
    use crawlcraft_engine::bulk::{Bulk, PageFile};
    fn page(path: &str) -> String {
        match path {
            "/" => r#"<title>Home</title><a href="/a" rel="nofollow">A</a><a href="/a">A</a><a href="/b"><img src="/i.png"></a><img src="/i.png" alt="Logo"><p>Hello there</p>"#,
            "/a" => r#"<title>A</title><a href="/missing">Broken</a><a href="/">here</a>"#,
            "/b" => "<title>B</title><p>Nothing to see</p>",
            _ => "",
        }
        .into()
    }
    let base = serve_with(page);
    let mut s = Session::default();
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    s.wait(|_| {});
    let dir = std::env::temp_dir().join(format!("crawlcraft-bulk-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");
    let mut export = |id: &str| {
        let path = dir.join(format!("{id}.csv"));
        s.dispatch(Command::ExportBulk(Bulk::from_id(id).expect(id), path.clone(), Format::Csv)).expect(id);
        std::fs::read_to_string(path).expect("csv").replace(&base, "")
    };
    let nofollow = export("links.internal_nofollow_outlinks");
    assert!(nofollow.lines().nth(1).is_some_and(|l| l.starts_with("Hyperlink,/,/a,")) && nofollow.lines().count() == 2, "{nofollow}");
    assert!(!nofollow.contains("Segments"), "no segments are configured");
    // The same image has an alt text in its other place.
    assert_eq!(export("images.missing_alt_attribute").lines().count(), 2);
    let unsaid = export("links.internal_outlinks_with_no_anchor_text");
    assert!(unsaid.lines().count() == 2 && unsaid.contains("/,/b,"), "{unsaid}");
    assert!(export("web.response_headers").starts_with("\u{feff}Address,"));
    let sent = export("web.request_headers");
    assert!(sent.lines().next().is_some_and(|l| l.starts_with("\u{feff}Address,") && l.contains("user-agent")), "{sent}");
    assert!(sent.lines().any(|l| l.starts_with("/a,") && l.contains("CrawlCraft")), "{sent}");

    let folder = dir.join("text");
    let text = Bulk::Pages(PageFile::Text);
    s.dispatch(Command::ExportBulk(text, folder.clone(), Format::Csv)).expect("text");
    let host = base.trim_start_matches("http://").replace(':', "_");
    let home = std::fs::read_to_string(folder.join("original").join(host).join("index.html.txt")).expect("home");
    assert!(home.contains("Hello there") && !home.contains('<'), "{home}");
    assert!(s.dispatch(Command::ExportBulk(text, folder, Format::Csv)).is_err(), "a folder that holds files isn't written over");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_pdf_gives_its_links_properties_and_text() {
    use crawlcraft_core::custom::{CustomSearch, SearchIn};
    use crawlcraft_core::page::LinkOrigin;
    use crawlcraft_core::{FilterId, TabId};
    use crawlcraft_engine::bulk::Bulk;
    let base = serve_bytes("application/pdf", crawlcraft_engine::pdf::sample);
    let broken = serve_bytes("application/pdf", |_| b"%PDF-1.4 broken".to_vec());
    let start = format!("{base}/a.pdf");
    let crawl = |start: &str, store: bool| {
        let mut s = Session::default();
        let mut c = s.config();
        (c.pdf.store, c.pdf.properties, c.pdf.link_text) = (store, store, store);
        c.custom_searches = vec![CustomSearch { name: "p".into(), query: "our prices".into(), search_in: SearchIn::PageText, ..CustomSearch::default() }];
        c.spelling.spelling = true;
        s.dispatch(Command::SetConfig(Box::new(c))).expect("config");
        s.dispatch(Command::Start(start.into())).expect("start");
        s.wait(|_| {});
        s
    };
    let links = |s: &Session| {
        s.with_data(|d| d.links.iter().filter(|l| l.from == start).map(|l| (l.to.clone(), l.anchor.clone(), l.path.to_string(), l.origin)).collect::<Vec<_>>())
    };
    let mut s = crawl(&start, true);
    let found = [(format!("{base}/prices"), "Our prices"), ("http://127.0.0.1:9/a".to_string(), "")];
    assert_eq!(links(&s), found.map(|(to, text)| (to, text.to_string(), "Page 1".to_string(), LinkOrigin::Pdf)));
    let r = s.with_data(|d| d.get(&start).cloned()).expect("record");
    assert_eq!((r.titles.as_slice(), r.word_count), (["Price list".to_string()].as_slice(), 4));
    // Its text is searched and checked, now and when the crawl's pages are checked again.
    assert_eq!(s.filter_counts().get(TabId::CustomSearch, FilterId::CustomSearch(0)), 2);
    assert!(r.audit.language.is_some_and(|l| l.errors.is_empty()));
    assert_eq!(s.check_language(std::slice::from_ref(&start)), Ok(1));
    let dir = std::env::temp_dir().join(format!("crawlcraft-pdf-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for id in ["web.pdf_documents", "web.pdf_content"] {
        s.dispatch(Command::ExportBulk(Bulk::from_id(id).expect(id), dir.join(id), Format::Csv)).expect(id);
    }
    let mut files = Vec::new();
    let mut folders = vec![dir.clone()];
    while let Some(f) = folders.pop() {
        for e in std::fs::read_dir(f).expect("folder").flatten() {
            if e.path().is_dir() { folders.push(e.path()) } else { files.push(e.path()) }
        }
    }
    files.sort();
    // The linked page answers with the same PDF, so there are two of each.
    let [text, _, file, _] = files.as_slice() else { panic!("four files: {files:?}") };
    assert!(text.ends_with("a.pdf.txt") && file.ends_with("a.pdf"), "{files:?}");
    assert_eq!(std::fs::read_to_string(text).expect("text"), "Hello world.\nOur\nprices\n");
    assert!(std::fs::read(file).expect("file").starts_with(b"%PDF-1.4"));
    let _ = std::fs::remove_dir_all(&dir);

    // As it is set at first: the links, and nothing kept. A broken file is still a row.
    let mut s = crawl(&start, false);
    assert_eq!(links(&s).len(), 3);
    let counts = s.filter_counts();
    assert_eq!(counts.get(TabId::Content, FilterId::All), 2);
    assert_eq!(counts.get(TabId::Content, FilterId::LowContentPages), 0, "text that wasn't read isn't thin");
    assert_eq!(counts.get(TabId::CustomSearch, FilterId::CustomSearch(0)), 0);
    assert!(s.with_data(|d| d.records.iter().all(|r| r.pdf.as_ref().is_none_or(|p| p.file.is_none() && p.pages == 0))));
    let s = crawl(&broken, true);
    assert!(s.with_data(|d| d.records.iter().any(|r| r.status_code == 200 && r.pdf.is_none())));
}

#[test]
fn a_multi_export_writes_everything_chosen_to_one_folder() {
    use crawlcraft_core::{FilterId, TabId};
    use crawlcraft_engine::multi::{MultiExport, tab_id};
    let base = serve_with(|path| if path == "/" { "<title>Home</title><a href=\"/a\">A</a>".into() } else { "<title>A</title>".into() });
    let mut s = Session::default();
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    s.wait(|_| {});
    let dir = std::env::temp_dir().join(format!("crawlcraft-multi-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut m = MultiExport { folder: dir.display().to_string(), ..Default::default() };
    assert!(s.multi_export(&m).is_err(), "nothing is chosen");
    m.tabs = vec![tab_id(TabId::Internal, FilterId::All), "page_titles:missing".into(), "internal:Gone".into()];
    m.bulk = vec!["links.all_outlinks".into(), "web.page_text".into()];
    m.reports = vec!["all_redirects".into()];
    (m.sitemap, m.save_crawl, m.skip_empty) = (true, true, true);
    m.pattern = "x".into();
    assert!(s.multi_export(&m).is_err(), "every export would share a file");
    assert!(!dir.exists(), "a refused export makes no folder");

    m.pattern = "{domain}_{report}".into();
    let said = s.multi_export(&m).expect("export");
    assert!(said.contains("empty ones left out: 2") && said.contains("internal:Gone"), "{said}");
    let stamped = std::fs::read_dir(&dir).expect("dir").next().expect("a folder named after the time").expect("entry").path();
    let names = |dir: &std::path::Path| {
        let mut names: Vec<String> = std::fs::read_dir(dir).expect("dir").map(|e| e.expect("entry").file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        names
    };
    let expected = ["crawl.crawlcraft", "internal_all.csv", "links_all_outlinks.csv", "sitemap.xml", "web_page_text"].map(|n| format!("127_0_0_1_{n}"));
    assert_eq!(names(&stamped), expected);

    // Written over in place, folders of files too.
    m.folder = stamped.display().to_string();
    m.overwrite = true;
    s.multi_export(&m).expect("export again");
    assert_eq!(names(&stamped), expected);

    // As Excel files, then as the sheets of one; an export of all issues makes a sheet for each.
    m.folder = dir.join("excel").display().to_string();
    (m.sitemap, m.save_crawl, m.format) = (false, false, Format::Xlsx);
    s.multi_export(&m).expect("Excel files");
    assert_eq!(names(&dir.join("excel")), ["internal_all.xlsx", "links_all_outlinks.xlsx", "web_page_text"].map(|n| format!("127_0_0_1_{n}")));
    m.folder = dir.join("one").display().to_string();
    m.one_workbook = true;
    m.bulk.push("issues.all".into());
    s.multi_export(&m).expect("one workbook");
    assert_eq!(names(&dir.join("one")), ["crawlcraft_exports.xlsx", "web_page_text"].map(|n| format!("127_0_0_1_{n}")));
    let mut book = zip::ZipArchive::new(std::fs::File::open(dir.join("one/127_0_0_1_crawlcraft_exports.xlsx")).expect("open")).expect("a workbook");
    let sheets = std::io::read_to_string(book.by_name("xl/workbook.xml").expect("its sheets")).expect("text");
    for name in ["1 - internal_all", "2 - links_all_outlinks", "3 - issues_overview"] {
        assert!(sheets.contains(&format!("name=\"{name}\"")), "{name}: {sheets}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn exports_of_several_crawls_are_added_to_the_same_files() {
    use crawlcraft_engine::multi::MultiExport;
    static MORE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let base = serve_with(|path| match path {
        "/" if MORE.load(std::sync::atomic::Ordering::SeqCst) => "<title>Home</title><a href=\"/a\">A</a>".into(),
        "/" => "<title>Home</title>".into(),
        _ => "no title".into(),
    });
    let dir = std::env::temp_dir().join(format!("crawlcraft-append-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let columns = |ids: &[&str]| ids.iter().map(|id| id.to_string()).collect::<Vec<_>>();
    let mut m = MultiExport { folder: dir.display().to_string(), append: true, skip_empty: true, ..Default::default() };
    m.tabs = vec!["page_titles:Missing".into()];
    m.overview_columns = columns(&["total_urls_crawled", "issues_total"]);
    let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
    let mut s = Session::default();
    let mut crawl = |m: &MultiExport| {
        s.dispatch(Command::Start(format!("{base}/"))).expect("start");
        s.wait(|_| {});
        s.multi_export(m)
    };
    crawl(&m).expect("export");
    assert!(!dir.join("page_titles_missing.csv").exists(), "no file for no rows");
    MORE.store(true, std::sync::atomic::Ordering::SeqCst);
    crawl(&m).expect("export");
    MORE.store(false, std::sync::atomic::Ordering::SeqCst);
    crawl(&m).expect("export");
    assert_eq!(read("page_titles_missing.csv").lines().count(), 2, "a crawl without rows leaves those there are");
    let overview = read("custom_crawl_overview.csv");
    let rows: Vec<&str> = overview.lines().collect();
    assert_eq!(rows.len(), 4, "one heading, and a row for each crawl: {overview}");
    assert!(rows[0].contains("Crawl Start Timestamp,"), "{overview}");
    let crawled: Vec<&str> = rows[1..].iter().filter_map(|r| r.split(',').nth(1)).collect();
    assert!(crawled[0] == crawled[2] && crawled[0] != crawled[1], "{overview}");

    // Other columns would not line up with the rows there are.
    m.overview_columns = columns(&["issues_total"]);
    let said = crawl(&m).expect_err("nothing could be written");
    assert!(said.contains("nothing was added") && read("custom_crawl_overview.csv") == overview, "{said}");
    m.format = Format::Xlsx;
    assert!(!m.errors().is_empty(), "Excel files can't be added to");
    (m.format, m.pattern) = (Format::Csv, "{date}_{report}".into());
    assert!(!m.errors().is_empty(), "every day would have a file of its own");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_e_mail_brings_the_chosen_csv_exports_in_a_zip() {
    use crawlcraft_engine::mail::{Reports, Summary};
    use crawlcraft_engine::multi::MultiExport;
    let base = serve_with(|path| if path == "/" { "<a href=\"/a\">A</a>".into() } else { "<title>A</title>".into() });
    let mut s = Session::default();
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    s.wait(|_| {});
    let dir = std::env::temp_dir().join(format!("crawlcraft-mail-reports-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut m = MultiExport { folder: dir.display().to_string(), overwrite: true, sitemap: true, ..Default::default() };
    m.tabs = vec!["internal".into(), "external".into()];
    m.bulk = vec!["issues.all".into(), "web.page_text".into()];
    m.reports = vec!["all_redirects".into()];
    let can = m.attachable();
    assert_eq!(can.len(), 4, "pages as they are can't be attached: {can:?}");
    let written = s.multi_export_run(&m).expect("export").files;

    let chosen: Vec<String> = can.into_iter().filter(|id| id.contains("internal") || id.contains("issues")).collect();
    let mut about = Summary::of(&mut s);
    assert!(about.mail(str::to_string).zip.is_none());
    about.reports = Reports::pack(&written, &chosen).expect("pack");
    let mail = about.mail(str::to_string);
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(mail.zip.expect("a zip"))).expect("a zip");
    let names: Vec<String> = zip.file_names().map(|n| n.expect("a name").into_owned()).collect();
    assert!(names.iter().any(|n| n.starts_with("issues_all/")), "a folder's files too: {names:?}");
    assert!(names.iter().all(|n| n == "internal_all.csv" || n.starts_with("issues_all/")), "only what was chosen: {names:?}");
    let packed = std::io::read_to_string(zip.by_name("internal_all.csv").expect("the tab")).expect("text");
    assert_eq!(packed, std::fs::read_to_string(dir.join("internal_all.csv")).expect("the export"));
    assert!(mail.text.contains(&format!("{} (", names.len())), "{}", mail.text);

    // One export written to two folders: both go, under names of their own; one file named twice goes once.
    let other = dir.join("other");
    std::fs::create_dir_all(&other).expect("dir");
    let file = dir.join("internal_all.csv");
    std::fs::copy(&file, other.join("internal_all.csv")).expect("copy");
    let twice = [&file, &file, &other.join("internal_all.csv")].map(|p| ("tab/internal".to_string(), p.clone()));
    assert_eq!(Reports::pack(&twice, &chosen).expect("pack").expect("files").files, 2);

    // Too large to send: the e-mail goes without them, and says so.
    about.reports = Some(Reports { files: 7, zip: None });
    let mail = about.mail(str::to_string);
    assert!(mail.zip.is_none() && mail.text.contains('7') && mail.html.contains('7'));
    assert_eq!(Reports::pack(&written, &[]), Ok(None));
    m.format = Format::Xlsx;
    assert!(m.attachable().is_empty(), "only CSV files are attached");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_multi_export_writes_each_segment_and_an_overview_of_chosen_columns() {
    use crawlcraft_core::query::Rule;
    use crawlcraft_core::segments::{Pick, Segment};
    use crawlcraft_engine::multi::MultiExport;
    let base = serve_with(|path| match path {
        "/" => "<title>Home</title><a href=\"/shop/a\">A</a><a href=\"/shop/b\">B</a><a href=\"/about\">C</a><a href=\"http://127.0.0.1:9/\">X</a>".into(),
        _ => "<title>Page</title>".into(),
    });
    let segment =
        |name: &str, value: &str| Segment { name: name.into(), groups: vec![vec![Rule { value: value.into(), ..Rule::default() }]], ..Segment::default() };
    // Two names that come to the same file, and one that isn't ASCII.
    let mut s = Session::default();
    let segments = vec![segment("Shop/A", "/shop/a"), segment("shop a", "/shop/"), segment("Ürünler", "nothing")];
    s.set_config(crawlcraft_core::CrawlConfig { segments, ..Default::default() });
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    s.wait(|_| {});
    s.show_segment(Pick::One(0));
    let dir = std::env::temp_dir().join(format!("crawlcraft-segments-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let m = MultiExport {
        folder: dir.display().to_string(),
        overwrite: true,
        tabs: vec!["internal".into(), "internal:Gone".into()],
        overview_columns: ["site_crawled", "total_urls_encountered", "internal:All", "gone", "depth_1", "issues_total"].map(String::from).to_vec(),
        ..Default::default()
    };
    let said = s.multi_export(&m).expect("export");
    assert!(said.contains("Wrote 6 exports") && said.contains("failed: 2"), "each unknown export is named once: {said}");
    let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
    let rows = |name: &str| read(name).lines().count() - 1;
    let files = ["internal_all.csv", "internal_all_unsegmented.csv", "internal_all_shop_a.csv", "internal_all_shop_a_2.csv", "internal_all_ürünler.csv"];
    assert_eq!(files.map(rows), [4, 2, 1, 2, 0], "the whole crawl first, whichever segment is shown");
    let overview = read("custom_crawl_overview.csv");
    let (headings, row) = overview.trim_start_matches('\u{feff}').split_once('\n').expect("two lines");
    assert_eq!(headings.trim().replace('"', ""), "Site Crawled,Total URLs Encountered,Internal:All,Depth 1,Issues Total");
    assert!(row.replace('"', "").starts_with(&format!("{base}/,5,4,3,")), "of the whole crawl: {row}");
    assert_eq!(s.analysis().pick, Pick::One(0), "the window still shows its segment");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A site with a login page that sets a cookie and stores a value, a page for members only, and a
/// folder behind HTTP authentication (`u` and `p`).
fn serve_members() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr");
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            std::thread::spawn(move || {
                let mut lines = BufReader::new(&stream).lines().map_while(Result::ok).take_while(|l| !l.is_empty());
                let path = lines.next().and_then(|l| l.split_whitespace().nth(1).map(str::to_string)).unwrap_or_default();
                let sent: Vec<String> = lines.collect();
                let member = sent.iter().any(|l| l.to_ascii_lowercase().starts_with("cookie:") && l.contains("sid=ok"));
                let known = sent.iter().any(|l| l.eq_ignore_ascii_case("authorization: Basic dTpw"));
                let (status, extra, body) = match path.as_str() {
                    "/" => ("200 OK", "", r#"<title>home</title><a href="/members">m</a><a href="/staff/a">a</a>"#),
                    "/login" => ("200 OK", "Set-Cookie: sid=ok; Path=/; HttpOnly\r\n", "<title>in</title><script>localStorage.setItem('who', 'me')</script>"),
                    "/members" if member => ("200 OK", "", "<title>members</title><script>document.title += ' ' + localStorage.getItem('who')</script>"),
                    "/members" => ("403 Forbidden", "", "<title>no</title>"),
                    "/staff/a" if known => ("200 OK", "", "<title>staff</title>"),
                    "/staff/a" => ("401 Unauthorized", "WWW-Authenticate: Basic realm=\"staff\"\r\n", "<title>who?</title>"),
                    _ => ("404 Not Found", "", ""),
                };
                let mut s = &stream;
                let _ = write!(s, "HTTP/1.1 {status}\r\nContent-Type: text/html\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            });
        }
    });
    format!("http://{addr}")
}

fn title_of(s: &Session, path: &str) -> String {
    s.with_data(|d| d.records.iter().find(|r| r.address.ends_with(path)).and_then(|r| r.titles.first().cloned()).unwrap_or_default())
}

/// The longest a Chrome-dependent test waits for its crawl. Past it the test fails instead of stalling the job.
const CRAWL_LIMIT: std::time::Duration = std::time::Duration::from_secs(120);

/// Waits until `done` says so, and panics once `limit` has passed.
fn wait_until(limit: std::time::Duration, mut done: impl FnMut() -> bool) {
    let deadline = std::time::Instant::now() + limit;
    while !done() {
        assert!(std::time::Instant::now() < deadline, "not done within {limit:?}");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// Whether the crawl has ended. As `Session::wait` does, it stops a crawl that paused itself, since nobody is there to resume it.
fn crawl_over(s: &mut Session) -> bool {
    if !s.unavailable().is_empty() {
        s.stop();
    }
    s.state() == crawlcraft_engine::SpiderState::Idle
}

#[test]
#[should_panic(expected = "not done within")]
fn a_wait_that_never_ends_fails_instead_of_hanging() {
    wait_until(std::time::Duration::from_millis(10), || false);
}

#[test]
fn a_site_logged_in_to_is_crawled_whatever_is_done_with_its_cookies() {
    let base = serve_members();
    for storage in [crawlcraft_core::CookieStorage::DoNotStore, crawlcraft_core::CookieStorage::SessionOnly, crawlcraft_core::CookieStorage::Persistent] {
        let mut s = Session::default();
        let mut c = s.config();
        c.cookie_storage = storage;
        let cookie = crawlcraft_core::cookies::Kept {
            name: "sid".into(),
            value: "ok".into(),
            domain: "127.0.0.1".into(),
            host_only: true,
            path: "/".into(),
            ..Default::default()
        };
        c.auth.logins.push(crawlcraft_core::config::SiteLogin { site: base.clone(), cookies: vec![cookie], ..Default::default() });
        s.dispatch(Command::SetConfig(Box::new(c))).expect("config");
        s.dispatch(Command::Start(format!("{base}/"))).expect("start");
        s.wait(|_| {});
        assert!(title_of(&s, "/members").starts_with("members"), "{storage:?}");
    }
}

#[test]
fn a_crawl_asks_once_for_a_password_and_goes_on_with_it() {
    let base = serve_members();
    let mut s = Session::default();
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    s.wait(|_| {});
    assert!(s.with_data(|d| d.records.iter().any(|r| r.address.ends_with("/staff/a") && r.status_code == 401)));
    assert_eq!(s.password_wanted().as_deref(), Some(base.as_str()));
    assert!(s.password_wanted().is_none(), "asked once");
    let login = |password: &str| crawlcraft_core::config::Credential { target: base.clone(), username: "u".into(), password: password.into() };
    assert_eq!(s.give_password(login("wrong")), Ok(1));
    s.wait(|_| {});
    assert_eq!(s.password_wanted().as_deref(), Some(base.as_str()), "a wrong one is asked for again");
    assert_eq!(s.give_password(login("p")), Ok(1));
    s.wait(|_| {});
    assert_eq!(title_of(&s, "/staff/a"), "staff");
    assert!(s.password_wanted().is_none());
    assert_eq!(s.config().auth.credentials.len(), 1, "the wrong one is gone");
}

#[test]
#[ignore = "opens a Chrome window"]
fn a_login_in_a_browser_window_opens_pages_rendered_with_javascript() {
    let base = serve_members();
    let mut s = Session::default();
    let mut c = s.config();
    let window = crawlcraft_engine::login::LoginWindow::open(&format!("{base}/login"), &c).expect("window");
    std::thread::sleep(std::time::Duration::from_secs(2));
    assert!(window.is_open());
    let login = window.finish().expect("read").expect("logged in");
    assert_eq!((login.site.as_str(), login.cookies.len()), (base.as_str(), 1));
    assert_eq!(login.local_storage, [("who".to_string(), "me".to_string())]);
    c.auth.logins.push(login);
    c.auth.credentials.push(crawlcraft_core::config::Credential { target: base.clone(), username: "u".into(), password: "p".into() });
    c.render.mode = crawlcraft_core::Rendering::JavaScript;
    s.dispatch(Command::SetConfig(Box::new(c))).expect("config");
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    wait_until(CRAWL_LIMIT, || crawl_over(&mut s));
    assert_eq!(title_of(&s, "/members"), "members me");
    assert_eq!(title_of(&s, "/staff/a"), "staff", "the browser answers for the password too");
}

#[test]
#[ignore = "needs Chrome or Chromium"]
fn pages_rendered_with_javascript_come_through_the_proxy() {
    // A proxy that wants a login and answers every address itself, so nothing can come from elsewhere.
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("addr").port();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            std::thread::spawn(move || {
                let mut reader = BufReader::new(&stream);
                let mut known = false;
                let mut s = &stream;
                // A tunnel is opened for https:// only; for http:// the whole address is named.
                loop {
                    let lines: Vec<String> = (&mut reader).lines().map_while(Result::ok).take_while(|l| !l.is_empty()).collect();
                    let Some(first) = lines.first() else { return };
                    known |= lines.iter().any(|l| l.eq_ignore_ascii_case("proxy-authorization: Basic dTpw"));
                    if !known {
                        let ask = "HTTP/1.1 407 Proxy Authentication Required\r\nProxy-Authenticate: Basic realm=\"p\"";
                        let _ = write!(s, "{ask}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                        return;
                    }
                    if first.starts_with("CONNECT ") {
                        let _ = write!(s, "HTTP/1.1 200 OK\r\n\r\n");
                        continue;
                    }
                    let page = first.starts_with("GET / ") || first.starts_with("GET http://only-by-proxy.test/ ");
                    let body = if page { "<title>plain</title><script>document.title = 'rendered'</script>" } else { "" };
                    let status = if page { "200 OK" } else { "404 Not Found" };
                    let _ = write!(s, "HTTP/1.1 {status}\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                    return;
                }
            });
        }
    });
    let mut s = Session::default();
    let mut c = s.config();
    c.render.mode = crawlcraft_core::Rendering::JavaScript;
    c.system.proxy = Some(crawlcraft_core::ProxySettings { host: "127.0.0.1".into(), port, credentials: Some(("u".into(), "p".into())) });
    s.dispatch(Command::SetConfig(Box::new(c))).expect("config");
    s.dispatch(Command::Start("http://only-by-proxy.test/".into())).expect("start");
    wait_until(CRAWL_LIMIT, || crawl_over(&mut s));
    assert_eq!(title_of(&s, "only-by-proxy.test/"), "rendered");
}

/// A stand-in for an AI provider: wants the key "good", repeats the prompt it got in capitals, fails
/// prompts about "Broken" and places texts by their length. Returns its address.
fn serve_ai() -> String {
    use std::io::Read;
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr");
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(&stream);
            let head: Vec<String> = (&mut reader).lines().map_while(Result::ok).take_while(|l| !l.is_empty()).collect();
            let value = |name: &str| head.iter().find_map(|l| l.to_ascii_lowercase().strip_prefix(name).map(|v| v.trim().to_string()));
            let mut body = vec![0; value("content-length:").and_then(|n| n.parse().ok()).unwrap_or(0)];
            let _ = reader.read_exact(&mut body);
            let asked: serde_json::Value = serde_json::from_slice(&body).unwrap_or_default();
            let (status, answer) = if value("authorization:").as_deref() != Some("bearer good") {
                ("401 Unauthorized", serde_json::json!({"error": {"message": "Incorrect API key"}}))
            } else if asked["voice"].is_string() {
                ("200 OK", serde_json::json!("ID3"))
            } else if asked["prompt"].is_string() {
                ("200 OK", serde_json::json!({"data": [{"b64_json": "iVBORw0KGgo="}]}))
            } else if let Some(text) = asked["input"].as_str() {
                ("200 OK", serde_json::json!({"data": [{"embedding": [text.len(), 1]}]}))
            } else {
                let content = &asked["messages"][0]["content"];
                // With a picture come a list of it and the words.
                let said = content.as_str().or_else(|| content[0]["image_url"]["url"].as_str()).unwrap_or_default();
                match said.contains("Broken") {
                    true => ("400 Bad Request", serde_json::json!({"error": {"message": "I can't"}})),
                    false => ("200 OK", serde_json::json!({"choices": [{"message": {"content": said.to_uppercase()}, "finish_reason": "stop"}]})),
                }
            };
            let (mut s, answer) = (&stream, answer.as_str().map_or_else(|| answer.to_string(), str::to_string));
            let _ = write!(s, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}", answer.len());
        }
    });
    format!("http://{addr}")
}

#[test]
fn prompts_run_on_every_page_before_the_crawl_ends() {
    use crawlcraft_core::ai::{Answer, Kind, Prompt, Provider, Target};
    use crawlcraft_core::config::Secret;
    let base = serve_with(|path| match path {
        "/" => r#"<html><head><title>Home</title></head><body><a href="/broken">b</a></body></html>"#.into(),
        _ => "<html><head><title>Broken</title></head><body>x</body></html>".into(),
    });
    let mut s = Session::default();
    let mut c = s.config();
    let title = Prompt { name: "Title".into(), text: "Say".into(), targets: vec![Target::Title], ..Prompt::default() };
    let mut place = Prompt { name: "Place".into(), targets: vec![Target::Title], ..Prompt::default() };
    place.set(Provider::OpenAi, Kind::Embeddings);
    c.ai.prompts = vec![title.clone(), place];
    (c.ai.openai.enabled, c.ai.openai.per_minute, c.ai.openai.server) = (true, 6000, serve_ai());
    c.apis.ai_keys.insert(Provider::OpenAi, Secret("bad".into()));
    s.dispatch(Command::SetConfig(Box::new(c.clone()))).expect("config");
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    s.wait(|_| {});
    let (_, p) = s.ai_progress().remove(0);
    assert_eq!((p.halted.as_deref(), p.done, p.total()), (Some("Incorrect API key"), 0, 4), "a key nobody knows ends the requests, not the crawl");

    c.apis.ai_keys.insert(Provider::OpenAi, Secret("good".into()));
    s.dispatch(Command::SetConfig(Box::new(c.clone()))).expect("config");
    s.dispatch(Command::RequestAi(Vec::new(), None)).expect("request");
    s.wait(|_| {});
    let of = |path: &str, prompt: &str| s.with_data(|d| d.get(&format!("{base}{path}")).and_then(|r| r.ai.get(prompt).cloned()));
    assert_eq!(of("/", "Title"), Some(Answer::Text("SAY\n\nHOME".into())));
    assert_eq!(of("/", "Place"), Some(Answer::Embedding(vec![4.0, 1.0])));
    assert_eq!(of("/broken", "Title"), Some(Answer::Failed("I can't".into())));
    assert_eq!(s.dispatch(Command::RequestAi(Vec::new(), None)).expect("again"), "AI requests to send: 1", "only what failed is asked again");
    s.wait(|_| {});

    let trial = crawlcraft_engine::ai::try_prompt(&c, &title, &format!("{base}/")).expect("a trial");
    assert_eq!((trial.sent.as_str(), trial.answer), ("Say\n\nHome", Answer::Text("SAY\n\nHOME".into())));
}

/// A stand-in for ChatGPT's sign-in and OpenAI's API. Each permission renews once, the first pass counts for nothing,
/// and a prompt about "Limit" is over the plan's limit. Every form and request it got is kept.
fn serve_chatgpt(asked: std::sync::Arc<std::sync::Mutex<Vec<String>>>) -> String {
    use aws_lc_rs::rsa::{KeyPair, KeySize};
    use aws_lc_rs::signature::{KeyPair as _, RSA_PKCS1_SHA256};
    use base64::Engine as _;
    use serde_json::json;
    use std::io::Read;
    let encode = |bytes: &[u8]| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes);
    let key = KeyPair::generate(KeySize::Rsa2048).expect("key");
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr");
    std::thread::spawn(move || {
        let mut passes = 0;
        for stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(&stream);
            let head: Vec<String> = (&mut reader).lines().map_while(Result::ok).take_while(|l| !l.is_empty()).collect();
            let value = |name: &str| head.iter().find_map(|l| l.to_ascii_lowercase().strip_prefix(name).map(|v| v.trim().to_string()));
            let mut body = vec![0; value("content-length:").and_then(|n| n.parse().ok()).unwrap_or(0)];
            let _ = reader.read_exact(&mut body);
            let body = String::from_utf8_lossy(&body).into_owned();
            let path = head.first().and_then(|l| l.split(' ').nth(1)).unwrap_or_default();
            asked.lock().expect("asked").push(format!("{path} {body}"));
            let given = |name: &str| url::form_urlencoded::parse(body.as_bytes()).find(|(k, _)| k == name).map(|(_, v)| v.into_owned()).unwrap_or_default();
            let (status, answer) = match path {
                "/auth.openai.com/.well-known/jwks.json" => {
                    let public = key.public_key();
                    let (n, e) = (public.modulus(), public.exponent());
                    let (n, e) = (encode(n.big_endian_without_leading_zero()), encode(e.big_endian_without_leading_zero()));
                    ("200 OK", json!({"keys": [{"kty": "RSA", "kid": "k", "n": n, "e": e}]}).to_string())
                }
                "/auth.openai.com/api/accounts/oauth/token" if given("code").ends_with("-refused") => {
                    ("400 Bad Request", json!({"error": "invalid_grant"}).to_string())
                }
                // The code stands for the nonce, as this server doesn't see the page the browser opens.
                "/auth.openai.com/api/accounts/oauth/token" if given("grant_type") == "authorization_code" => {
                    let claims = json!({"iss": "https://auth.openai.com", "aud": given("client_id"), "exp": 4_000_000_000_u32, "nonce": given("code"), "sub": "me", "email": "me@a.test"});
                    let text = format!("{}.{}", encode(br#"{"alg":"RS256","kid":"k"}"#), encode(claims.to_string().as_bytes()));
                    let mut signature = vec![0; key.public_modulus_len()];
                    key.sign(&RSA_PKCS1_SHA256, &aws_lc_rs::rand::SystemRandom::new(), text.as_bytes(), &mut signature).expect("sign");
                    let token = format!("{text}.{}", encode(&signature));
                    let scope = "openid chatgpt.tokens.use.direct";
                    ("200 OK", json!({"id_token": token, "access_token": "pass0", "refresh_token": "renew0", "expires_in": 3600, "scope": scope}).to_string())
                }
                "/auth.openai.com/api/accounts/oauth/token" if given("refresh_token") == format!("renew{passes}") => {
                    passes += 1;
                    let (pass, renew) = (format!("pass{passes}"), format!("renew{passes}"));
                    ("200 OK", json!({"access_token": pass, "refresh_token": renew, "expires_in": 3600}).to_string())
                }
                "/auth.openai.com/api/accounts/oauth/token" => ("400 Bad Request", json!({"error": "refresh_token_reused"}).to_string()),
                "/auth.openai.com/api/accounts/oauth/revoke" => ("200 OK", String::new()),
                _ if passes == 0 || value("authorization:") != Some(format!("bearer pass{passes}")) => {
                    ("401 Unauthorized", json!({"error": {"message": "Expired"}}).to_string())
                }
                "/api.openai.com/v1/models" => {
                    let model = |slug: &str, visibility: &str| json!({"slug": slug, "display_name": slug.to_uppercase(), "visibility": visibility});
                    ("200 OK", json!({"models": [model("quick", "list"), model("inner", "hide"), model("deep", "list")]}).to_string())
                }
                _ if body.contains("Limit") => {
                    ("429 Too Many Requests", json!({"error": {"code": "subscription_sharing_usage_limit_exceeded", "message": "m"}}).to_string())
                }
                _ => {
                    let asked: serde_json::Value = serde_json::from_str(&body).unwrap_or_default();
                    let said = asked["input"][0]["content"][0]["text"].as_str().unwrap_or_default().to_uppercase();
                    let events = [json!({"type": "response.output_text.delta", "delta": said}), json!({"type": "response.completed"})];
                    ("200 OK", events.iter().map(|e| format!("event: x\ndata: {e}\n\n")).collect())
                }
            };
            let _ = write!(&stream, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}", answer.len());
        }
    });
    format!("http://{addr}")
}

#[test]
fn a_chatgpt_plan_answers_prompts_in_place_of_a_key() {
    use crawlcraft_core::ai::{Answer, Kind, Prompt, Provider, Target, plan_refuses};
    use crawlcraft_core::config::Secret;
    use crawlcraft_engine::{ai, chatgpt};
    let base = serve_with(|path| match path {
        "/" => r#"<html><head><title>Home</title></head><body><a href="/b">b</a></body></html>"#.into(),
        _ => "<html><head><title>Other</title></head><body>x</body></html>".into(),
    });
    let asked = std::sync::Arc::default();
    let mut s = Session::default();
    let mut c = s.config();
    c.apis.chatgpt.endpoint = Some(serve_chatgpt(std::sync::Arc::clone(&asked)));
    let title = Prompt { name: "Title".into(), text: "Say".into(), targets: vec![Target::Title], ..Prompt::default() };
    c.ai.prompts = vec![title.clone()];
    (c.ai.openai.enabled, c.ai.openai.use_plan, c.ai.openai.per_minute) = (true, true, 6000);
    // Neither a key nor another server has a say in where the account's pass goes.
    c.apis.ai_keys.insert(Provider::OpenAi, Secret("key".into()));
    c.ai.openai.server = "http://127.0.0.1:9".into();
    assert_eq!(ai::not_ready(&c, Provider::OpenAi).as_deref(), Some(chatgpt::NOT_SIGNED_IN));

    let sign_in = |c: &crawlcraft_core::CrawlConfig, known: chatgpt::Registration, issued: &str| {
        let wait = chatgpt::SignIn::new(c, known).expect("sign in");
        let url = url::Url::parse(&wait.url).expect("address");
        let given = |name: &str| url.query_pairs().find(|(k, _)| k == name).map(|(_, v)| v.into_owned()).expect("parameter");
        let (back, line) = (given("redirect_uri"), format!("state={}&code={}{issued}", given("state"), given("nonce")));
        let browser = std::thread::spawn(move || {
            let back = url::Url::parse(&back).expect("address");
            let mut s = std::net::TcpStream::connect(("127.0.0.1", back.port().expect("port"))).expect("connect");
            write!(s, "GET {}?{line} HTTP/1.1\r\n\r\n", back.path()).expect("write");
            let _ = std::io::copy(&mut s, &mut std::io::sink());
        });
        let got = wait.wait(c, "Done", &std::sync::atomic::AtomicBool::new(false));
        browser.join().expect("browser");
        got
    };
    let new = chatgpt::Registration::default().named().expect("name");
    assert!(sign_in(&c, new.clone(), "").1.is_err(), "nothing was registered");
    let (kept, got) = sign_in(&c, new.clone(), "-refused&client_id=mine");
    assert_eq!(got.err().as_deref(), Some(chatgpt::NOT_COMPLETED));
    assert_eq!((kept.client_id.as_str(), kept.subject.as_str()), ("mine", ""), "trying again registers no second app");
    let (kept, got) = sign_in(&c, kept, "&client_id=mine");
    let got = got.expect("signed in");
    assert_eq!((kept.host.as_str(), kept.client_id.as_str(), kept.subject.as_str()), (new.host.as_str(), "mine", "me"));
    assert_eq!((got.account.email.as_str(), got.models.iter().map(|m| m.id.as_str()).collect::<Vec<_>>()), ("me@a.test", vec!["quick", "deep"]));
    assert!(sign_in(&c, kept.clone(), "&client_id=other").1.is_err(), "another app than the one registered");

    let account = got.account;
    c.apis.chatgpt.account = Some(account.clone());
    assert!(ai::not_ready(&c, Provider::OpenAi).is_some(), "no model is chosen");
    c.ai.openai.plan_model = "deep".into();
    assert_eq!(ai::not_ready(&c, Provider::OpenAi), None);
    s.dispatch(Command::SetConfig(Box::new(c.clone()))).expect("config");
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    s.wait(|_| {});
    let of = |path: &str| s.with_data(|d| d.get(&format!("{base}{path}")).and_then(|r| r.ai.get("Title").cloned()));
    assert_eq!((of("/"), of("/b")), (Some(Answer::Text("SAY\n\nHOME".into())), Some(Answer::Text("SAY\n\nOTHER".into()))));
    let log = asked.lock().expect("asked").clone();
    let sent: Vec<&String> = log.iter().filter(|l| l.starts_with("/api.openai.com/v1/responses")).collect();
    assert!(!sent.is_empty() && sent.iter().all(|l| l.contains(r#""model":"deep""#) && l.contains(r#""store":false"#)));

    // A copy of the settings shares the permission, which counts only once.
    assert_eq!(ai::try_prompt(&c.clone(), &title, &format!("{base}/")).map(|t| t.answer), Ok(Answer::Text("SAY\n\nHOME".into())));
    let limit = Prompt { text: "Limit".into(), ..title.clone() };
    let over = ai::try_prompt(&c, &limit, &format!("{base}/")).expect("a trial").answer;
    assert!(matches!(over, Answer::Failed(why) if why.contains("limit of the ChatGPT plan")));
    let mut place = title;
    place.set(Provider::OpenAi, Kind::Embeddings);
    assert_eq!(ai::try_prompt(&c, &place, &format!("{base}/")).map(|t| t.answer), Ok(Answer::Failed(plan_refuses(&place).expect("a reason").into())));

    chatgpt::sign_out(&c, &account).expect("signed out");
    assert!(asked.lock().expect("asked").iter().any(|l| l.contains("/revoke ") && l.contains("token=renew") && l.contains("client_id=mine")));
    assert!(chatgpt::models(&c).is_err(), "the pass is gone here too");
}

/// Programs that stand in for Claude Code and Antigravity CLI. Each writes down how it was started and repeats its prompt;
/// one about "Reach" uses a tool, then waits.
#[cfg(unix)]
fn stand_in_tools(dir: &std::path::Path) -> std::collections::BTreeMap<crawlcraft_core::ai::Provider, std::path::PathBuf> {
    use crawlcraft_core::ai::Provider;
    use std::os::unix::fs::PermissionsExt;
    let claude = r#"#!/bin/sh
echo "$* key=$CRAWLCRAFT_OPENAI_KEY files=$(ls)" >> "$0.log"
[ "$1" = auth ] && exit 0
said=$(sed 's/.*"text":"//; s/".*//' | tr -d '\n')
printf '{"type":"result","is_error":false,"stop_reason":"end_turn","result":"Claude %s"}\n' "$said"
"#;
    let agy = r#"#!/bin/sh
echo "$*" >> "$0.log"
[ "$1" = conversations ] && exit 0
[ "$1" = models ] && printf 'Fetching...\nsmall\tSmall\nlarge\tLarge\n' && exit 0
said=$(sed 's/.*"content":"//; s/".*//' | tr -d '\n')
echo '{"event":"init","conversation_id":"c-1","init":{}}'
case "$said" in *Reach*)
  echo '{"event":"step_update","step_update":{"step_type":"tool","tool_name":"search_web","state":"ACTIVE"}}'
  exec sleep 60 ;;
esac
printf '{"event":"result","result":{"status":"SUCCESS","response":"Gemini %s"}}\n' "$said"
"#;
    [(Provider::Anthropic, "claude", claude), (Provider::Gemini, "agy", agy)]
        .into_iter()
        .map(|(p, name, text)| {
            let file = dir.join(name);
            std::fs::write(&file, text).expect("program");
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).expect("allowed to run");
            (p, file)
        })
        .collect()
}

#[cfg(unix)]
#[test]
fn a_subscription_answers_through_its_providers_own_tool() {
    use crawlcraft_core::ai::{Answer, Content, Prompt, Provider, Target, plan_refuses};
    use crawlcraft_engine::ai;
    let base = serve_with(|_| "<html><head><title>Home</title></head><body>x</body></html>".into());
    let dir = crawlcraft_engine::private_temp::folder("stand-ins").expect("folder");
    let mut s = Session::default();
    let mut c = s.config();
    c.apis.tools = stand_in_tools(&dir);
    let prompt = |provider: Provider, text: &str| Prompt {
        name: provider.label().into(),
        provider,
        text: text.into(),
        targets: vec![Target::Title],
        ..Prompt::default()
    };
    c.ai.prompts = vec![prompt(Provider::Anthropic, "Say"), prompt(Provider::Gemini, "Say")];
    for p in [Provider::Anthropic, Provider::Gemini] {
        let a = c.ai.of_mut(p);
        (a.enabled, a.use_plan) = (true, true);
        assert_eq!(ai::not_ready(&c, p), None, "no key is needed");
    }
    c.ai.gemini.plan_model = "small".into();
    assert_eq!(ai::models(&c, Provider::Gemini), Ok(vec!["small".to_string(), "large".to_string()]));
    assert!(ai::models(&c, Provider::Anthropic).is_ok_and(|m| m.first().is_some_and(|m| m == c.ai.plan_model(Provider::Anthropic))));
    s.dispatch(Command::SetConfig(Box::new(c.clone()))).expect("config");
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    s.wait(|_| {});
    let of = |p: Provider| s.with_data(|d| d.get(&format!("{base}/")).and_then(|r| r.ai.get(p.label()).cloned()));
    let said = |who: &str| Some(Answer::Text(format!("{who} Say\n\nHome")));
    assert_eq!((of(Provider::Anthropic), of(Provider::Gemini)), (said("Claude"), said("Gemini")));

    let log = |name: &str| std::fs::read_to_string(dir.join(format!("{name}.log"))).expect("log");
    let claude = log("claude");
    let run = claude.lines().find(|l| l.starts_with("-p ")).expect("a run");
    assert!(run.contains("--tools  --strict-mcp-config") && run.contains("--safe-mode") && run.contains("--model haiku"), "{run}");
    assert!(run.ends_with("files=system.txt"), "nothing of the person's is where it starts: {run}");
    assert!(log("agy").contains("--model small") && log("agy").contains("conversations clean -y c-1"), "no page stays in its history");

    let begun = std::time::Instant::now();
    let reach = ai::try_prompt(&c, &prompt(Provider::Gemini, "Reach"), &format!("{base}/")).expect("a trial").answer;
    assert!(matches!(reach, Answer::Failed(why) if why.contains("more than answer")));
    assert!(begun.elapsed().as_secs() < 30, "it is ended at once");
    let mut alt = prompt(Provider::Gemini, "Describe");
    alt.run_on(Content::Image);
    assert!(plan_refuses(&alt).is_some(), "Antigravity takes words alone");
    alt.provider = Provider::Anthropic;
    assert_eq!(plan_refuses(&alt), None);
    c.apis.tools.insert(Provider::Gemini, dir.join("gone"));
    assert!(ai::not_ready(&c, Provider::Gemini).is_some_and(|why| why.contains("isn't installed")));
    std::fs::remove_dir_all(dir).expect("removed");
}

#[test]
fn an_image_prompt_runs_on_images_alone_and_sends_the_picture() {
    use crawlcraft_core::ai::{Answer, Content, Prompt, Provider};
    use crawlcraft_core::config::Secret;
    let base = serve_with(|path| match path {
        "/" => r#"<html><body><img src="/a.png"><img src="/b.png"></body></html>"#.into(),
        "/a.png" => "GIF89a\x01\x01\x01\x01".into(),
        _ => "<svg/>".into(),
    });
    let mut s = Session::default();
    let mut c = s.config();
    let mut alt = Prompt { name: "Alt".into(), text: "Describe".into(), ..Prompt::default() };
    alt.run_on(Content::Image);
    c.ai.prompts = vec![alt.clone()];
    (c.ai.openai.enabled, c.ai.openai.per_minute, c.ai.openai.server) = (true, 6000, serve_ai());
    c.apis.ai_keys.insert(Provider::OpenAi, Secret("good".into()));
    s.dispatch(Command::SetConfig(Box::new(c.clone()))).expect("config");
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    s.wait(|_| {});
    let of = |path: &str| s.with_data(|d| d.get(&format!("{base}{path}")).and_then(|r| r.ai.get("Alt").cloned()));
    assert_eq!(of("/"), None, "a page is no image");
    assert_eq!(of("/a.png"), Some(Answer::Text("DATA:IMAGE/GIF;BASE64,R0LGODLHAQEBAQ==".into())), "what the file is, not what its name says");
    assert!(matches!(of("/b.png"), Some(Answer::Failed(why)) if why.starts_with("Only PNG")));

    let trial = |path: &str| crawlcraft_engine::ai::try_prompt(&c, &alt, &format!("{base}{path}"));
    let shown = trial("/a.png").expect("a trial");
    assert_eq!((shown.sent.as_str(), shown.with_image), ("Describe", true));
    assert!(trial("/").is_err_and(|why| why.ends_with("Image")));
}

#[test]
fn pictures_and_speech_a_model_makes_are_kept_and_exported() {
    use crawlcraft_core::ai::{Kind, Prompt, Provider, Target};
    use crawlcraft_core::config::Secret;
    use crawlcraft_engine::bulk::Bulk;
    let base = serve_with(|_| "<html><head><title>Home</title></head><body>x</body></html>".into());
    let dir = crawlcraft_engine::private_temp::folder("ai-files").expect("folder");
    let mut s = Session::default();
    let mut c = s.config();
    let made = |name: &str, kind: Kind| {
        let mut p = Prompt { name: name.into(), text: "Draw".into(), targets: vec![Target::Title], ..Prompt::default() };
        p.set(Provider::OpenAi, kind);
        p
    };
    c.ai.prompts = vec![made("Card", Kind::Image), made("Read", Kind::Speech)];
    (c.ai.openai.enabled, c.ai.openai.per_minute, c.ai.openai.server) = (true, 6000, serve_ai());
    c.apis.ai_keys.insert(Provider::OpenAi, Secret("good".into()));
    let export = |bulk: Bulk, to: &std::path::Path| Command::ExportBulk(bulk, to.to_path_buf(), Format::Csv);
    s.dispatch(Command::SetConfig(Box::new(c))).expect("config");
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    s.wait(|_| {});

    let crawl = dir.join("a.crawlcraft");
    s.dispatch(Command::SaveCrawl(crawl.clone())).expect("save");
    let mut opened = Session::default();
    opened.dispatch(Command::OpenCrawl(crawl)).expect("open");
    opened.wait(|_| {});
    let (images, speech) = (dir.join("images"), dir.join("speech"));
    opened.dispatch(export(Bulk::AiImages, &images)).expect("images");
    opened.dispatch(export(Bulk::AiSpeech, &speech)).expect("speech");
    let host = base.trim_start_matches("http://").replace(':', "_");
    assert!(std::fs::read(images.join("Card").join(&host).join("index.html.png")).expect("the picture").starts_with(b"\x89PNG"));
    assert_eq!(std::fs::read(speech.join("Read").join(&host).join("index.html.mp3")).expect("the sound"), b"ID3");

    let none = Session::default().dispatch(export(Bulk::AiImages, &dir.join("none")));
    assert!(none.is_err() && !dir.join("none").exists(), "nothing made, nothing written");
    std::fs::remove_dir_all(dir).expect("removed");
}

#[test]
fn pages_alike_in_meaning_are_found_once_the_crawl_ends() {
    use crawlcraft_core::ai::{Kind, Prompt, Provider, Target};
    use crawlcraft_core::clusters::{ClusterSettings, Halt};
    use crawlcraft_core::{FilterId, TabId, embeddings::SearchChoices};
    use crawlcraft_engine::LinkTable;
    use crawlcraft_engine::{bulk::Bulk, reports, semantic_search::Listed};
    // The stand-in places a text by its length: the first two are nearly alike, the empty one is far off.
    let base = serve_with(|path| match path {
        "/" => r#"<html><head><title>Shoes for running</title></head><body><a href="/b">b</a><a href="/c">c</a></body></html>"#.into(),
        "/b" => "<html><head><title>Shoes to run in</title></head><body>x</body></html>".into(),
        _ => "<html><head><title></title></head><body>y</body></html>".into(),
    });
    let mut s = Session::default();
    let mut c = s.config();
    let mut place = Prompt { name: "Place".into(), targets: vec![Target::Title], ..Prompt::default() };
    place.set(Provider::OpenAi, Kind::Embeddings);
    c.ai.prompts = vec![place];
    (c.ai.openai.enabled, c.ai.openai.per_minute, c.ai.openai.server) = (true, 6000, serve_ai());
    c.apis.ai_keys.insert(Provider::OpenAi, crawlcraft_core::config::Secret("good".into()));
    (c.embeddings.enabled, c.embeddings.prompt) = (true, "Place".into());
    (c.embeddings.similar.enabled, c.embeddings.relevance.enabled) = (true, true);
    s.dispatch(Command::SetConfig(Box::new(c.clone()))).expect("config");
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    s.wait(|_| {});
    let in_filter = |s: &mut Session, f: FilterId| s.filter_counts().get(TabId::Content, f);
    assert_eq!(in_filter(&mut s, FilterId::SemanticallySimilar), 2);
    let a = s.analysis();
    let closest = a.semantic.similar.get(&format!("{base}/")).expect("compared");
    assert_eq!((closest.address.as_str(), closest.count), (format!("{base}/b").as_str(), 1));
    let listed = s.with_data(|d| reports::similar(d, &a.options, &[format!("{base}/")]));
    assert_eq!(listed.rows.iter().map(|r| r[1].clone()).collect::<Vec<_>>(), [format!("{base}/b")]);
    let path = std::env::temp_dir().join(format!("crawlcraft-similar-{}.csv", std::process::id()));
    s.dispatch(Command::ExportBulk(Bulk::SemanticallySimilar, path.clone(), Format::Csv)).expect("export");
    let written = std::fs::read_to_string(&path).expect("written");
    let _ = std::fs::remove_file(&path);
    assert_eq!(written.lines().count(), 3, "{written}");

    // A search term is embedded like the pages; the stand-in's key decides whether it answers.
    let choices = SearchChoices::default();
    let found = s.search_meaning("Place".into(), "Shoes for running".into(), choices).recv().expect("an answer").expect("numbers");
    assert_eq!((found[0].address.clone(), found[0].title.as_str()), (format!("{base}/"), "Shoes for running"));
    assert!(found[0].score > 0.999_999 && found[1].address == format!("{base}/b"));
    assert!(s.search_meaning("Another".into(), "Shoes".into(), choices).recv().expect("an answer").is_err());
    let centroid = s.find_centroid("Place".into(), choices).recv().expect("an answer").expect("pages with numbers");
    assert_eq!(centroid.outliers.len(), 2, "the page without a title was sent nowhere");
    assert_eq!(centroid.nearest.address, centroid.outliers[1].address);
    s.dispatch(Command::ExportMeaning(Listed::Search, found, path.clone())).expect("export");
    let written = std::fs::read_to_string(&path).expect("written");
    let _ = std::fs::remove_file(&path);
    assert!(written.contains("Rank") && written.contains("Shoes for running"), "{written}");

    // The Content Cluster Diagram puts the same two pages on a plane, with the links between them.
    let plotted = s.plot_clusters("Place".into(), ClusterSettings::default(), Default::default()).recv().expect("an answer").expect("points");
    let mut drawn: Vec<&str> = plotted.iter().map(|p| p.address.as_str()).collect();
    drawn.sort_unstable();
    assert_eq!(drawn, [format!("{base}/"), format!("{base}/b")]);
    let (home, b) = (format!("{base}/"), format!("{base}/b"));
    let urls = [home.clone(), b.clone()];
    assert!(s.linked_pages(&urls, LinkTable::Outlinks)[&home].contains(&b));
    assert!(s.linked_pages(&urls, LinkTable::Inlinks)[&b].contains(&home));
    let nobody = s.plot_clusters("Another".into(), ClusterSettings::default(), Default::default()).recv().expect("an answer");
    assert_eq!(nobody, Err(Halt::Empty));

    // The window goes on while they are compared, and hears of the result by itself.
    s.compare_beside();
    c.embeddings.similar.above = 1.0;
    s.dispatch(Command::SetConfig(Box::new(c))).expect("config");
    let first = s.analysis();
    assert!(first.semantic_pending && first.waits_for(TabId::Content, FilterId::SemanticallySimilar).is_some());
    wait_until(CRAWL_LIMIT, || !s.analysis().semantic_pending);
    assert!(!s.is_comparing() && s.analysis().semantic.similar.len() >= 2);
    assert_eq!(in_filter(&mut s, FilterId::SemanticallySimilar), 0, "nothing is above 1");
}

#[test]
fn a_pages_source_is_saved_as_the_view_shows_it() {
    use crawlcraft_engine::bulk::PageFile;
    let base = serve_with(|_| "<html><head><title>T</title></head><body><h1>Shoes</h1><p>Light &amp; strong</p></body></html>".into());
    let mut s = Session::default();
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    s.wait(|_| {});
    let path = std::env::temp_dir().join(format!("crawlcraft-source-{}.txt", std::process::id()));
    let mut save = |what, rendered| {
        s.dispatch(Command::ExportSource { url: format!("{base}/"), rendered, what, path: path.clone() })?;
        std::fs::read_to_string(&path).map_err(|e| e.to_string())
    };
    let html = save(PageFile::Source, false).expect("html");
    let text = save(PageFile::Text, false).expect("text");
    let markdown = save(PageFile::Markdown, false).expect("markdown");
    let rendered = save(PageFile::Source, true);
    let _ = std::fs::remove_file(&path);
    assert!(html.starts_with("<html>") && html.contains("&amp;"));
    assert!(text.contains("Light & strong") && !text.contains('<'), "{text}");
    assert!(markdown.contains("# Shoes"), "{markdown}");
    assert!(rendered.is_err(), "the page wasn't rendered");
}

#[test]
fn a_file_is_fetched_through_its_redirects_and_an_error_says_its_status() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("addr"));
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut lines = BufReader::new(&stream).lines().map_while(Result::ok).take_while(|l| !l.is_empty());
            let path = lines.next().and_then(|l| l.split_whitespace().nth(1).map(str::to_string)).unwrap_or_default();
            lines.by_ref().for_each(drop);
            let answer = match path.as_str() {
                "/old.png" => "301 Moved Permanently\r\nLocation: /new.png\r\nContent-Length: 0",
                "/round.png" => "302 Found\r\nLocation: /round.png\r\nContent-Length: 0",
                "/new.png" => "200 OK\r\nContent-Length: 4",
                _ => "404 Not Found\r\nContent-Length: 0",
            };
            let body = if path == "/new.png" { "data" } else { "" };
            let _ = write!(stream, "HTTP/1.1 {answer}\r\nConnection: close\r\n\r\n{body}");
        }
    });
    let config = crawlcraft_core::CrawlConfig::default();
    let get = |path: &str| crawlcraft_engine::download::file(&format!("{base}{path}"), &config);
    assert_eq!(get("/old.png").as_deref(), Ok(b"data".as_slice()));
    assert_eq!(get("/gone.png").unwrap_err(), "it answered 404");
    assert_eq!(get("/round.png").unwrap_err(), "it redirects too often");
    assert!(crawlcraft_engine::download::file("ftp://a.com/x.png", &config).is_err());
}

#[test]
fn pause_and_resume_say_so_when_they_change_nothing() {
    let mut s = Session::default();
    assert!(s.dispatch(Command::Pause).is_err(), "an idle crawl has nothing to pause");
    assert!(s.dispatch(Command::Resume).is_err(), "an idle crawl has nothing to resume");
}

/// Google's sign-in, its list of properties and its numbers, for the site at `host`. The first pass
/// it gives is already over. Every body it was sent is kept.
fn serve_google(host: String, asked: std::sync::Arc<std::sync::Mutex<Vec<serde_json::Value>>>) -> String {
    use serde_json::{Value, json};
    use std::io::Read;
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr");
    std::thread::spawn(move || {
        let mut passes = 0;
        for stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(&stream);
            let head: Vec<String> = (&mut reader).lines().map_while(Result::ok).take_while(|l| !l.is_empty()).collect();
            let value = |name: &str| head.iter().find_map(|l| l.to_ascii_lowercase().strip_prefix(name).map(|v| v.trim().to_string()));
            let mut body = vec![0; value("content-length:").and_then(|n| n.parse().ok()).unwrap_or(0)];
            let _ = reader.read_exact(&mut body);
            let path = head.first().and_then(|l| l.split(' ').nth(1)).unwrap_or_default();
            let allowed = passes > 1 && value("authorization:") == Some(format!("bearer pass{passes}"));
            let (status, answer) = if path == "/oauth2.googleapis.com/token" {
                let form = String::from_utf8_lossy(&body);
                if form.contains("code=fine") && form.contains("code_verifier=") && form.contains("grant_type=authorization_code") {
                    ("200 OK", json!({"access_token": "unused", "refresh_token": "lasting"}))
                } else if form.contains("refresh_token=lasting") && form.contains("client_id=app") {
                    passes += 1;
                    ("200 OK", json!({"access_token": format!("pass{passes}"), "expires_in": 3600}))
                } else {
                    ("400 Bad Request", json!({"error": "invalid_grant"}))
                }
            } else if !allowed {
                ("401 Unauthorized", json!({"error": {"message": "Over"}}))
            } else if path.starts_with("/analyticsadmin.googleapis.com/v1beta/accountSummaries?") {
                let (name, next) = if path.contains("pageToken=more") { ("Second", "") } else { ("First", "more") };
                let property = json!({"property": format!("properties/{}", name.len()), "displayName": format!("{name} site")});
                ("200 OK", json!({"accountSummaries": [{"displayName": name, "propertySummaries": [property]}], "nextPageToken": next}))
            } else if path.starts_with("/analyticsadmin.googleapis.com/v1beta/properties/6/dataStreams?") {
                let web = json!({"name": "properties/6/dataStreams/1", "type": "WEB_DATA_STREAM", "displayName": "Web", "webStreamData": {"defaultUri": "https://a.test"}});
                ("200 OK", json!({"dataStreams": [{"name": "properties/6/dataStreams/2", "type": "IOS_APP_DATA_STREAM"}, web]}))
            } else if path == "/analyticsdata.googleapis.com/v1beta/properties/6:runReport" {
                let ask: Value = serde_json::from_slice(&body).unwrap_or_default();
                let pages = [(host.as_str(), "/", "9", "0.25"), (&host, "/unlinked", "4", "0.9"), ("shop.test", "/cart", "2", "0.1")];
                let cell = |id: &str, (_, _, sessions, bounce): (&str, &str, &str, &str)| match id {
                    "sessions" => sessions.to_string(),
                    "bounceRate" => bounce.to_string(),
                    _ => "1".to_string(),
                };
                let names: Vec<&str> = ask["metrics"].as_array().into_iter().flatten().filter_map(|m| m["name"].as_str()).collect();
                let from = ask["offset"].as_u64().unwrap_or(0) as usize;
                // One row an answer, so that there is more to ask for.
                let rows: Vec<Value> = pages
                    .iter()
                    .skip(from)
                    .take(1)
                    .map(|p| json!({"dimensionValues": [{"value": p.0}, {"value": p.1}], "metricValues": names.iter().map(|id| json!({"value": cell(id, *p)})).collect::<Vec<_>>()}))
                    .collect();
                asked.lock().expect("lock").push(ask);
                (
                    "200 OK",
                    json!({"rowCount": pages.len(), "rows": rows, "propertyQuota": {"tokensPerDay": {"remaining": 100}, "tokensPerProjectPerHour": {"remaining": 10}}}),
                )
            } else if path == "/searchconsole.googleapis.com/webmasters/v3/sites" {
                let site = |url: String, level: &str| json!({"siteUrl": url, "permissionLevel": level});
                let all = [
                    site("sc-domain:a.test".into(), "siteOwner"),
                    site(format!("sc-domain:{host}"), "siteOwner"),
                    site(format!("http://{host}/"), "siteFullUser"),
                    site("https://b.test/".into(), "siteUnverifiedUser"),
                ];
                ("200 OK", json!({"siteEntry": all}))
            } else if path.starts_with("/searchconsole.googleapis.com/webmasters/v3/sites/http%3A%2F%2F127.0.0.1%3A")
                && path.ends_with("%2F/searchAnalytics/query")
            {
                let ask: Value = serde_json::from_slice(&body).unwrap_or_default();
                let page = |path: &str, clicks: f64| json!({"keys": [format!("http://{host}{path}")], "clicks": clicks, "impressions": 100.0, "ctr": clicks / 100.0, "position": 2.5});
                let word = |words: &str, page: Option<&str>, shown: f64, position: f64| {
                    let keys: Vec<String> = [Some(words.to_string()), page.map(|p| format!("http://{host}{p}"))].into_iter().flatten().collect();
                    json!({"keys": keys, "clicks": 2.0, "impressions": shown, "ctr": 2.0 / shown, "position": position})
                };
                let rows = match ask["dimensionFilterGroups"][0]["filters"][0]["expression"].as_str() {
                    _ if ask["dimensions"] == json!(["query"]) => vec![word("home", None, 50.0, 1.0), word("red shoes", None, 40.0, 8.0)],
                    _ if ask["dimensions"] == json!(["query", "page"]) => {
                        vec![word("home", Some("/"), 50.0, 1.0), word("red shoes", Some("/"), 30.0, 9.0), word("red shoes", Some("/shoes"), 35.0, 8.0)]
                    }
                    Some(one) if one.contains("/unlinked") => vec![page("/unlinked", 6.0)],
                    _ => vec![page("", 7.0), page("/unlinked", 0.0), json!({"keys": ["https://elsewhere.test/x"], "clicks": 1.0})],
                };
                asked.lock().expect("lock").push(ask);
                ("200 OK", json!({"rows": rows}))
            } else if path == "/searchconsole.googleapis.com/v1/urlInspection/index:inspect" {
                let ask: Value = serde_json::from_slice(&body).unwrap_or_default();
                let (page, site) = (ask["inspectionUrl"].as_str().unwrap_or_default(), ask["siteUrl"].as_str().unwrap_or_default());
                if site.starts_with("sc-domain:") {
                    ("429 Too Many Requests", json!({"error": {"message": "Quota exceeded for sc-domain property: queries per day"}}))
                } else {
                    let (verdict, rich) = if page.ends_with("/quiet") { ("NEUTRAL", "VERDICT_UNSPECIFIED") } else { ("PASS", "FAIL") };
                    let item = json!({"name": "Shoe", "issues": [{"issueMessage": "Missing price", "severity": "ERROR"}]});
                    let index =
                        json!({"verdict": verdict, "coverageState": "Some state", "sitemap": ["https://a.test/s.xml"], "referringUrls": ["https://b.test/"]});
                    let items = json!({"verdict": rich, "detectedItems": [{"richResultType": "Product", "items": [item, {"name": "Boot"}]}]});
                    (
                        "200 OK",
                        json!({"inspectionResult": {"inspectionResultLink": "https://search.google.com/x", "indexStatusResult": index, "richResultsResult": items}}),
                    )
                }
            } else {
                ("404 Not Found", json!({"error": {"message": path}}))
            };
            let (mut s, answer) = (&stream, answer.to_string());
            let _ = write!(s, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}", answer.len());
        }
    });
    format!("http://{addr}")
}

#[test]
fn analytics_numbers_join_the_crawl_and_bring_pages_no_link_leads_to() {
    use crawlcraft_core::analytics::Metric;
    use crawlcraft_core::config::{GoogleService, Secret};
    use crawlcraft_core::{FilterId, TabId};
    use crawlcraft_engine::analytics;
    use crawlcraft_engine::google::{SignIn, not_signed_in};
    let base = serve_with(|path| match path {
        "/" => r#"<html><head><title>Home</title></head><body><a href="/quiet">q</a></body></html>"#.into(),
        _ => "<html><head><title>Other</title></head><body>x</body></html>".into(),
    });
    let asked = std::sync::Arc::default();
    let mut s = Session::default();
    let mut c = s.config();
    c.apis.google.client_id = "app".into();
    c.apis.google.permissions.insert(GoogleService::Analytics, Secret("gone".into()));
    c.apis.google.endpoint = Some(serve_google(base.replace("http://", ""), std::sync::Arc::clone(&asked)));
    assert_eq!(analytics::owners(&c), Err(crawlcraft_engine::google::SIGNED_OUT.into()));
    // The browser comes back with a code, which buys the lasting permission.
    let sign_in = SignIn::new(&c, GoogleService::Analytics).expect("sign in");
    let given =
        |name: &str| url::Url::parse(&sign_in.url).ok().and_then(|u| u.query_pairs().find(|(k, _)| k == name).map(|(_, v)| v.into_owned())).expect("parameter");
    assert!(given("scope").ends_with("analytics.readonly"));
    let (back, state) = (given("redirect_uri").replace("http://", ""), given("state"));
    let browser = std::thread::spawn(move || {
        use std::io::Read;
        let mut s = std::net::TcpStream::connect(back).expect("connect");
        write!(s, "GET /?state={state}&code=fine HTTP/1.1\r\n\r\n").expect("write");
        let mut page = String::new();
        let _ = s.read_to_string(&mut page);
        page
    });
    let lasting = sign_in.wait(&c, "You can close this page.", &std::sync::atomic::AtomicBool::new(false)).expect("permission");
    assert!(browser.join().expect("browser").contains("You can close this page."));
    c.apis.google.permissions.insert(GoogleService::Analytics, Secret(lasting));
    let owners = analytics::owners(&c).expect("owners");
    assert_eq!(owners.iter().map(|o| o.title.as_str()).collect::<Vec<_>>(), ["First", "Second"], "both pages of the list");
    let web = analytics::Stream { id: "properties/6/dataStreams/1".into(), title: "Web".into(), address: "https://a.test".into() };
    assert_eq!(analytics::streams(&c, "properties/6"), Ok(vec![web]), "apps have no pages");
    assert!(analytics::streams(&c, "properties/6/../x").is_err());
    assert!(analytics::find(&c, "7").is_err());
    c.analytics.property = analytics::find(&c, "Second site").expect("property");

    (c.analytics.enabled, c.analytics.matching.crawl_new) = (true, true);
    c.analytics.metrics.push(Metric::from_id("bounceRate").expect("metric"));
    s.dispatch(Command::SetConfig(Box::new(c.clone()))).expect("config");
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    s.wait(|_| {});
    let progress = s.analytics_progress();
    assert_eq!((progress.failed, progress.halted), (0, None));
    assert_eq!(s.analytics_quota().map(|q| (q.day, q.hour)), Some((100, 10)));
    let sessions = |s: &Session, path: &str| {
        let id = Metric::from_id("sessions").expect("metric");
        s.with_data(|d| d.get(&format!("{base}{path}")).map(|r| r.analytics.as_ref().and_then(|n| n.value(id))))
    };
    assert_eq!((sessions(&s, "/"), sessions(&s, "/quiet"), sessions(&s, "/unlinked")), (Some(Some(9.0)), Some(None), Some(Some(4.0))));
    s.dispatch(Command::Analyse).expect("analyse");
    let a = s.analysis();
    let shown = |filter| {
        let t = c.thresholds;
        s.with_data(|d| {
            d.records
                .iter()
                .filter(|r| crawlcraft_core::tabs::matches(TabId::Analytics, filter, r, &a, &t))
                .map(|r| r.address.replace(&base, ""))
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(shown(FilterId::Visited).len(), 2);
    assert_eq!(shown(FilterId::HighBounceRate), ["/unlinked"]);
    assert_eq!(shown(FilterId::NoAnalytics), ["/quiet"]);
    assert_eq!(shown(FilterId::OrphanUrls), ["/unlinked"]);

    // The report names where each comes from; a page that wasn't crawled is listed too, also after saving.
    let report = std::env::temp_dir().join(format!("crawlcraft-orphans-{}.csv", std::process::id()));
    let orphans = |s: &mut Session| {
        s.dispatch(Command::ExportReport(crawlcraft_engine::reports::Report::OrphanPages, report.clone())).expect("report");
        let text = std::fs::read_to_string(&report).expect("read");
        let _ = std::fs::remove_file(&report);
        text
    };
    let rows = orphans(&mut s);
    assert!(rows.contains(&format!("{base}/unlinked,GA4")) && rows.contains("shop.test/cart,GA4"), "{rows}");

    // A saved crawl keeps the numbers, and one page can be asked about again.
    let file = std::env::temp_dir().join(format!("crawlcraft-analytics-{}.crawlcraft", std::process::id()));
    s.dispatch(Command::SaveCrawl(file.clone())).expect("save");
    let mut again = Session::default();
    again.dispatch(Command::OpenCrawl(file.clone())).expect("open");
    let _ = std::fs::remove_file(&file);
    assert_eq!(sessions(&again, "/"), Some(Some(9.0)));
    assert_eq!(orphans(&mut again), rows);
    assert_eq!(again.dispatch(Command::RequestAnalytics(vec![])), Err(not_signed_in(GoogleService::Analytics).into()), "a sign-in isn't saved");
    let before = asked.lock().expect("lock").len();
    s.dispatch(Command::RequestAnalytics(vec![format!("{base}/unlinked")])).expect("request");
    s.wait(|_| {});
    let last = asked.lock().expect("lock").get(before).cloned().expect("asked again");
    assert!(last["dimensionFilter"].to_string().contains("/unlinked"), "{last}");
    assert_eq!(sessions(&s, "/unlinked"), Some(Some(4.0)));
}

#[test]
fn keywords_come_from_search_console_without_a_crawl() {
    use crawlcraft_core::config::{GoogleService, Secret};
    use crawlcraft_core::keywords::{Limits, List};
    use crawlcraft_core::search_console::Results;
    let asked = std::sync::Arc::default();
    let mut s = Session::default();
    assert!(s.dispatch(Command::RequestKeywords).is_err(), "not signed in");
    let mut c = s.config();
    c.apis.google.client_id = "app".into();
    c.apis.google.permissions.insert(GoogleService::SearchConsole, Secret("lasting".into()));
    c.apis.google.endpoint = Some(serve_google("127.0.0.1:1".into(), std::sync::Arc::clone(&asked)));
    c.search_console.property = "http://127.0.0.1:1/".into();
    c.search_console.results = Results::Discover;
    s.dispatch(Command::SetConfig(Box::new(c.clone()))).expect("config");
    assert_eq!(s.dispatch(Command::RequestKeywords), Err(crawlcraft_engine::keywords::NO_WORDS.into()));
    c.search_console.results = Results::Web;
    s.dispatch(Command::SetConfig(Box::new(c.clone()))).expect("config");
    let folder = std::env::temp_dir().join(format!("crawlcraft-keywords-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("folder");
    let file = folder.join("several.csv");
    let export = || Command::ExportKeywords { list: List::SeveralPages, limits: Limits::default(), pages: true, path: file.clone() };
    assert!(s.dispatch(export()).is_err(), "nothing to write yet");

    s.dispatch(Command::RequestKeywords).expect("asked");
    wait_until(CRAWL_LIMIT, || !s.keyword_progress().asking);
    assert_eq!(s.keyword_progress().failed, None);
    let k = s.keywords().expect("keywords");
    let names = |list| k.list(list, &Limits::default()).into_iter().map(|k| k.words.clone()).collect::<Vec<_>>();
    assert_eq!((names(List::All).len(), names(List::NearTop), k.cut), (2, vec!["red shoes".to_string()], false));
    s.dispatch(export()).expect("written");
    let text = std::fs::read_to_string(&file).expect("file");
    assert!(text.lines().count() == 3 && text.contains("/shoes") && !text.contains("home"), "{text}");
    let _ = std::fs::remove_dir_all(&folder);

    // An answer as long as the limit may have more after it. What is known stays while new ones are asked for.
    c.search_console.matching.most_rows = 2;
    s.dispatch(Command::SetConfig(Box::new(c.clone()))).expect("config");
    s.dispatch(Command::RequestKeywords).expect("asked");
    assert!(s.keywords().is_some());
    wait_until(CRAWL_LIMIT, || !s.keyword_progress().asking);
    let earlier = s.keywords().expect("keywords");
    assert!(earlier.cut);
    c.search_console.property = "https://elsewhere.test/".into();
    s.dispatch(Command::SetConfig(Box::new(c))).expect("config");
    s.dispatch(Command::RequestKeywords).expect("asked");
    wait_until(CRAWL_LIMIT, || !s.keyword_progress().asking);
    assert!(s.keyword_progress().failed.is_some(), "the failure is told");
    assert_eq!(s.keywords(), Some(earlier), "and the earlier answer stays");
}

#[test]
fn search_console_numbers_join_the_crawl() {
    use crawlcraft_core::config::{GoogleService, Secret};
    use crawlcraft_core::search_console::Measure;
    use crawlcraft_core::{FilterId, TabId};
    use crawlcraft_engine::search_console;
    let base = serve_with(|path| match path {
        "/" => r#"<html><head><title>Home</title></head><body><a href="/quiet">q</a></body></html>"#.into(),
        _ => "<html><head><title>Other</title></head><body>x</body></html>".into(),
    });
    let asked = std::sync::Arc::default();
    let mut s = Session::default();
    let mut c = s.config();
    c.apis.google.client_id = "app".into();
    c.apis.google.permissions.insert(GoogleService::SearchConsole, Secret("lasting".into()));
    c.apis.google.endpoint = Some(serve_google(base.replace("http://", ""), std::sync::Arc::clone(&asked)));
    let own = format!("{base}/");
    assert_eq!(
        search_console::properties(&c),
        Ok(vec![own.clone(), format!("sc-domain:{}", base.replace("http://", "")), "sc-domain:a.test".into()]),
        "only verified ones"
    );
    assert_eq!(search_console::find(&c, "a.test"), Ok("sc-domain:a.test".into()));
    assert!(search_console::find(&c, "b.test").is_err());
    assert_eq!(search_console::not_ready(&c), Some(search_console::NO_PROPERTY.into()));
    c.search_console.property = search_console::find(&c, &base).expect("property");
    assert_eq!(search_console::check(&c), Ok(()));

    (c.search_console.enabled, c.search_console.matching.crawl_new) = (true, true);
    s.dispatch(Command::SetConfig(Box::new(c.clone()))).expect("config");
    s.dispatch(Command::Start(own.clone())).expect("start");
    s.wait(|_| {});
    let progress = s.search_console_progress();
    assert_eq!((progress.done, progress.failed, progress.halted), (1, 0, None));
    let numbers = |s: &Session, path: &str| {
        s.with_data(|d| d.get(&format!("{base}{path}")).map(|r| r.search.as_ref().map(|n| Measure::ALL.map(|m| m.text(n)).join(" "))))
    };
    assert_eq!(numbers(&s, "/"), Some(Some("7 100 0.0700 2.50".into())));
    assert_eq!((numbers(&s, "/quiet"), numbers(&s, "/unlinked")), (Some(None), Some(Some("0 100 0.0000 2.50".into()))));
    s.dispatch(Command::Analyse).expect("analyse");
    let a = s.analysis();
    let shown = |filter| {
        let test = |r: &&crawlcraft_core::PageRecord| crawlcraft_core::tabs::matches(TabId::SearchConsole, filter, r, &a, &c.thresholds);
        s.with_data(|d| d.records.iter().filter(test).map(|r| r.address.replace(&base, "")).collect::<Vec<_>>())
    };
    assert_eq!(shown(FilterId::Clicked), ["/"]);
    assert_eq!(shown(FilterId::NoSearchData), ["/quiet"]);
    assert_eq!(shown(FilterId::OrphanUrls), ["/unlinked"]);
    let report = std::env::temp_dir().join(format!("crawlcraft-search-orphans-{}.csv", std::process::id()));
    s.dispatch(Command::ExportReport(crawlcraft_engine::reports::Report::OrphanPages, report.clone())).expect("report");
    let rows = std::fs::read_to_string(&report).expect("read");
    let _ = std::fs::remove_file(&report);
    assert!(rows.contains(&format!("{base}/unlinked,GSC")) && rows.contains("https://elsewhere.test/x,GSC"), "{rows}");

    s.dispatch(Command::RequestSearchConsole(vec![format!("{base}/unlinked")])).expect("request");
    s.wait(|_| {});
    assert_eq!(numbers(&s, "/unlinked"), Some(Some("6 100 0.0600 2.50".into())), "one page is asked about anew");
    assert_eq!(numbers(&s, "/"), Some(Some("7 100 0.0700 2.50".into())));
    assert_eq!(asked.lock().expect("lock").len(), 3, "the check, the crawl and the one page");
}

#[test]
fn url_inspection_is_asked_about_each_page_until_the_allowance_ends() {
    use crawlcraft_core::config::{GoogleService, Secret};
    use crawlcraft_core::url_inspection::Detail;
    use crawlcraft_core::{Column, FilterId, TabId};
    use crawlcraft_engine::bulk::Bulk;
    let base = serve_with(|path| match path {
        "/" => r#"<html><head><title>Home</title></head><body><a href="/quiet">q</a><a href="/hidden">h</a></body></html>"#.into(),
        "/hidden" => r#"<html><head><meta name="robots" content="noindex"></head><body>x</body></html>"#.into(),
        _ => "<html><head><title>Other</title></head><body>x</body></html>".into(),
    });
    let host = base.replace("http://", "");
    let mut s = Session::default();
    let mut c = s.config();
    c.apis.google.client_id = "app".into();
    c.apis.google.permissions.insert(GoogleService::SearchConsole, Secret("lasting".into()));
    c.apis.google.endpoint = Some(serve_google(host.clone(), std::sync::Arc::default()));
    let file = std::env::temp_dir().join(format!("crawlcraft-inspected-{}.csv", std::process::id()));
    let export = |s: &mut Session, bulk| {
        s.dispatch(Command::ExportBulk(bulk, file.clone(), Format::Csv))?;
        let text = std::fs::read_to_string(&file).expect("read").replace(&base, "");
        let _ = std::fs::remove_file(&file);
        Ok::<_, String>(text)
    };
    assert!(export(&mut s, Bulk::RichResults).is_err(), "nothing was inspected");

    // The domain's allowance is used up, so the requests go through the other property of the site.
    c.search_console.property = format!("sc-domain:{host}");
    (c.search_console.enabled, c.search_console.inspection.enabled) = (true, true);
    (c.search_console.inspection.many_properties, c.search_console.inspection.skip_non_indexable) = (true, true);
    s.dispatch(Command::SetConfig(Box::new(c.clone()))).expect("config");
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    s.wait(|_| {});
    let progress = s.inspection_progress();
    assert_eq!((progress.done, progress.failed, progress.halted), (2, 0, None));
    let a = s.analysis();
    let cell = |s: &Session, path: &str, d| s.with_data(|all| all.get(&format!("{base}{path}")).map(|r| Column::Inspection(d).value(r, &a))).expect("page");
    assert_eq!(cell(&s, "/", Detail::Summary), "URL is on Google, but has issues");
    assert_eq!((cell(&s, "/quiet", Detail::Summary), cell(&s, "/hidden", Detail::Status)), ("URL is not on Google".into(), String::new()));
    let shown = |filter| {
        let test = |r: &&crawlcraft_core::PageRecord| crawlcraft_core::tabs::matches(TabId::SearchConsole, filter, r, &a, &c.thresholds);
        s.with_data(|d| d.records.iter().filter(test).map(|r| r.address.replace(&base, "")).collect::<Vec<_>>())
    };
    assert_eq!((shown(FilterId::IndexableNotOnGoogle), shown(FilterId::InvalidRichResult)), (vec!["/quiet".to_string()], vec!["/".to_string()]));
    let rich = export(&mut s, Bulk::RichResults).expect("export");
    assert!(rich.contains("/,Indexable,,Invalid,Product,Error,Shoe,Missing price") && rich.contains("/,Indexable,,Invalid,Product,,Boot,"), "{rich}");
    assert!(export(&mut s, Bulk::ReferringPages).expect("export").contains("https://b.test/,/quiet"));
    assert!(export(&mut s, Bulk::InspectedSitemaps).expect("export").contains("/quiet,https://a.test/s.xml"));

    // With that property alone there is nothing left to ask.
    c.search_console.inspection.many_properties = false;
    s.dispatch(Command::SetConfig(Box::new(c))).expect("config");
    s.dispatch(Command::RequestSearchConsole(vec![format!("{base}/quiet")])).expect("request");
    s.wait(|_| {});
    let progress = s.inspection_progress();
    assert_eq!((progress.done, progress.skipped), (0, 1));
    assert!(progress.halted.is_some_and(|why| why.contains("quota for today")));
    assert_eq!(cell(&s, "/quiet", Detail::Status), "Success", "the earlier answer stays");
}

/// Majestic's API for the tests: it takes the key "k" and writes down each command with its items.
fn serve_majestic(asked: std::sync::Arc<std::sync::Mutex<Vec<String>>>) -> String {
    use serde_json::json;
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr");
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(&stream);
            let head: Vec<String> = (&mut reader).lines().map_while(Result::ok).take_while(|l| !l.is_empty()).collect();
            let path = head.first().and_then(|l| l.split(' ').nth(1)).unwrap_or_default();
            let url = url::Url::parse(&format!("http://x{path}")).expect("url");
            let q: std::collections::HashMap<String, String> = url.query_pairs().into_owned().collect();
            let arg = |k: &str| q.get(k).cloned().unwrap_or_default();
            let cmd = arg("cmd");
            let items: Vec<String> = (0..arg("items").parse().unwrap_or(0)).map(|i| arg(&format!("item{i}"))).collect();
            asked.lock().expect("lock").push(format!("{cmd} {}{}", arg("item"), items.join(" ")));
            let answer = if arg("app_api_key") != "k" {
                json!({"Code": "InvalidAPIKey", "ErrorMessage": "The key is wrong"})
            } else if cmd == "GetSubscriptionInfo" {
                json!({"Code": "OK", "DataTables": {"Subscriptions": {"Data": [{"IndexItemInfoResUnits": 900, "AnalysisResUnits": 50, "RetrievalResUnits": 7}]}}})
            } else if cmd == "GetIndexItemInfo" {
                let row = |item: &String| {
                    let status = if item.ends_with("/gone") { "NotFound" } else { "Found" };
                    json!({"Item": item, "Status": status, "ExtBackLinks": item.len(), "TrustFlow": "31", "TopicalTrustFlow_Topic_0": "Sports", "TopicalTrustFlow_Value_0": 12})
                };
                json!({"Code": "OK", "DataTables": {"Results": {"Data": items.iter().map(row).collect::<Vec<_>>()}}})
            } else if cmd == "GetAnchorText" {
                json!({"Code": "OK", "DataTables": {"AnchorText": {"Data": [{"AnchorText": "home", "RefDomains": 3}]}}})
            } else {
                json!({"Code": "UnknownCommand", "ErrorMessage": cmd})
            };
            let (mut s, answer) = (&stream, answer.to_string());
            let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}", answer.len());
        }
    });
    format!("http://{addr}/api/json")
}

#[test]
fn majestic_metrics_fill_the_link_metrics_tab() {
    use crawlcraft_core::Column;
    use crawlcraft_core::config::Secret;
    use crawlcraft_core::majestic::{Cell, Group, Level, Metric};
    use crawlcraft_engine::majestic;
    let base = serve_with(|path| match path {
        "/" => r#"<html><head><title>Home</title></head><body><a href="/a">a</a><a href="/gone">g</a></body></html>"#.into(),
        _ => "<html><head><title>Other</title></head><body>x</body></html>".into(),
    });
    let log = std::sync::Arc::default();
    let mut s = Session::default();
    let mut c = s.config();
    c.apis.majestic_endpoint = Some(serve_majestic(std::sync::Arc::clone(&log)));
    c.apis.majestic_key = Secret("k".into());
    let units = majestic::check(&c).expect("the key is taken");
    assert_eq!((units.index_items, units.analyses, units.retrievals), (900, 50, 7));
    c.majestic.enabled = true;
    let group = |level, metric| Group { level, metric };
    c.majestic.metrics = vec![
        group(Level::Exact, Metric::ExternalBacklinks),
        group(Level::Exact, Metric::TrustFlowTopics),
        group(Level::Domain, Metric::TrustFlow),
        group(Level::Domain, Metric::AnchorText),
    ];
    s.dispatch(Command::SetConfig(Box::new(c.clone()))).expect("config");
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    s.wait(|_| {});
    let progress = s.majestic_progress();
    assert_eq!((progress.done, progress.failed, progress.halted), (3, 0, None));
    let a = s.analysis();
    let cell = |s: &Session, path: &str, c: Cell| s.with_data(|d| d.get(&format!("{base}{path}")).map(|r| Column::Majestic(c).value(r, &a))).expect("page");
    let exact = format!("{base}/a");
    assert_eq!(cell(&s, "/a", Cell::Number(Level::Exact, Metric::ExternalBacklinks)), exact.len().to_string());
    assert_eq!(cell(&s, "/a", Cell::TrustTopic(Level::Exact, 0, false)), "Sports");
    assert_eq!(cell(&s, "/gone", Cell::Number(Level::Exact, Metric::ExternalBacklinks)), "", "Majestic doesn't know it");
    assert_eq!(
        (cell(&s, "/gone", Cell::Number(Level::Domain, Metric::TrustFlow)), cell(&s, "/", Cell::Anchor(Level::Domain, 0, false))),
        ("31".into(), "home".into())
    );
    assert_eq!(cell(&s, "/", Cell::Status), "Success");
    let headings: Vec<String> = crawlcraft_core::TabId::LinkMetrics.columns_in(crawlcraft_core::FilterId::All, &a).iter().map(|c| c.header()).collect();
    assert!(
        headings.contains(&"Majestic Trust Flow - Domain".to_string()) && headings.contains(&"Majestic Anchor Text 10 - Domain".to_string()),
        "{headings:?}"
    );
    let asked: Vec<String> = log.lock().expect("lock").clone();
    let host = base.replace("http://", "").split(':').next().unwrap_or_default().to_string();
    assert_eq!(asked.iter().filter(|a| a.contains("GetAnchorText")).count(), 1, "the domain is asked about once: {asked:?}");
    let index_items = |asked: &[String]| -> Vec<String> {
        asked.iter().filter_map(|a| a.strip_prefix("GetIndexItemInfo ")).flat_map(|items| items.split(' ').map(str::to_string)).collect()
    };
    assert_eq!(index_items(&asked).iter().filter(|i| **i == host).count(), 1, "{asked:?}");

    // Pages asked for together go in one request, and each gets its own answer.
    let pages: Vec<String> = ["/", "/a", "/gone"].iter().map(|p| format!("{base}{p}")).collect();
    let before = asked.len();
    s.dispatch(Command::RequestMajestic(pages.clone())).expect("request");
    s.wait(|_| {});
    assert_eq!(s.majestic_progress().failed, 0);
    let asked: Vec<String> = log.lock().expect("lock").clone();
    let new: Vec<String> = asked[before..].iter().filter(|a| a.starts_with("GetIndexItemInfo")).cloned().collect();
    assert!(new.len() < pages.len(), "fewer requests than pages: {new:?}");
    assert!(pages.iter().all(|p| index_items(&new).contains(p)), "{new:?}");
    assert_eq!(index_items(&new).iter().filter(|i| **i == host).count(), 1, "the domain is still sent once: {new:?}");
    assert_eq!(cell(&s, "/a", Cell::Number(Level::Exact, Metric::ExternalBacklinks)), exact.len().to_string());
    assert_eq!(cell(&s, "/", Cell::Number(Level::Exact, Metric::ExternalBacklinks)), format!("{base}/").len().to_string());
    assert_eq!(cell(&s, "/gone", Cell::Number(Level::Exact, Metric::ExternalBacklinks)), "");

    // A key Majestic refuses stops the requests.
    c.apis.majestic_key = Secret("wrong".into());
    s.dispatch(Command::SetConfig(Box::new(c))).expect("config");
    s.dispatch(Command::RequestMajestic(vec![format!("{base}/a")])).expect("request");
    s.wait(|_| {});
    assert!(s.majestic_progress().halted.is_some_and(|why| why.contains("key is wrong")));
    assert_eq!(cell(&s, "/a", Cell::Number(Level::Exact, Metric::ExternalBacklinks)), exact.len().to_string(), "the earlier answer stays");
}

/// Ahrefs' API for the tests: it takes the key "k" and writes down each request's targets.
fn serve_ahrefs(asked: std::sync::Arc<std::sync::Mutex<Vec<String>>>) -> String {
    use serde_json::{Value, json};
    use std::io::Read;
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr");
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(&stream);
            let head: Vec<String> = (&mut reader).lines().map_while(Result::ok).take_while(|l| !l.is_empty()).collect();
            let path = head.first().and_then(|l| l.split(' ').nth(1)).unwrap_or_default().to_string();
            let header =
                |name: &str| head.iter().find_map(|l| l.split_once(':').filter(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.trim().to_string()));
            let mut body = vec![0; header("content-length").and_then(|n| n.parse().ok()).unwrap_or(0)];
            let _ = reader.read_exact(&mut body);
            let sent: Value = serde_json::from_slice(&body).unwrap_or_default();
            let targets: Vec<Value> = sent["targets"].as_array().cloned().unwrap_or_default();
            let line = targets
                .iter()
                .map(|t| format!("{}:{}:{}", t["mode"].as_str().unwrap_or(""), t["protocol"].as_str().unwrap_or(""), t["url"].as_str().unwrap_or("")))
                .collect::<Vec<_>>();
            asked.lock().expect("lock").push(format!("{path} {} {}", sent["country"].as_str().unwrap_or("-"), line.join(" ")));
            let (status, answer) = if header("authorization").as_deref() != Some("Bearer k") {
                (401, json!({"error": "The key is wrong"}))
            } else if path.starts_with("/v3/subscription-info/limits-and-usage") {
                (
                    200,
                    json!({"limits_and_usage": {"subscription": "Standard", "units_limit_api_key": 1000, "units_usage_api_key": 250, "units_limit_workspace": 5000, "units_usage_workspace": 0}}),
                )
            } else if path == "/v3/batch-analysis/batch-analysis" {
                let row = |(i, t): (usize, &Value)| {
                    let url = t["url"].as_str().unwrap_or_default();
                    match t["mode"].as_str() {
                        Some("domain") => json!({"index": i, "domain_rating": 42, "org_traffic_top_by_country": [["tr", 70], ["de", 3]]}),
                        _ => json!({"index": i, "url_rating": url.len() as f64 / 2.0, "backlinks": 7}),
                    }
                };
                (200, json!({"targets": targets.iter().enumerate().map(row).collect::<Vec<_>>()}))
            } else {
                (404, json!({"error": path}))
            };
            let (mut s, answer) = (&stream, answer.to_string());
            let _ = write!(s, "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}", answer.len());
        }
    });
    format!("http://{addr}/v3")
}

#[test]
fn ahrefs_metrics_fill_the_link_metrics_tab() {
    use crawlcraft_core::Column;
    use crawlcraft_core::ahrefs::{Cell, Group, Level, Metric};
    use crawlcraft_core::config::Secret;
    use crawlcraft_engine::ahrefs;
    let base = serve_with(|path| match path {
        "/" => r#"<html><head><title>Home</title></head><body><a href="/a/b">a</a></body></html>"#.into(),
        _ => "<html><head><title>Other</title></head><body>x</body></html>".into(),
    });
    let log = std::sync::Arc::default();
    let mut s = Session::default();
    let mut c = s.config();
    c.apis.ahrefs_endpoint = Some(serve_ahrefs(std::sync::Arc::clone(&log)));
    c.apis.ahrefs_key = Secret("k".into());
    let units = ahrefs::check(&c).expect("the key is taken");
    assert_eq!((units.subscription.as_str(), units.key_limit - units.key_used), ("Standard", 750));
    c.ahrefs.enabled = true;
    c.ahrefs.country = "tr".into();
    let group = |level, metric| Group { level, metric };
    c.ahrefs.metrics = vec![
        group(Level::Both, Metric::UrlRating),
        group(Level::Path, Metric::Backlinks),
        group(Level::Domain, Metric::DomainRating),
        group(Level::Domain, Metric::TopTrafficByCountry),
    ];
    s.dispatch(Command::SetConfig(Box::new(c.clone()))).expect("config");
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    s.wait(|_| {});
    let progress = s.ahrefs_progress();
    assert_eq!((progress.done, progress.failed, progress.halted), (2, 0, None));
    let a = s.analysis();
    let cell = |s: &Session, path: &str, c: Cell| s.with_data(|d| d.get(&format!("{base}{path}")).map(|r| Column::Ahrefs(c).value(r, &a))).expect("page");
    let bare = format!("{base}/a/b").replace("http://", "");
    assert_eq!(cell(&s, "/a/b", Cell::Value(Level::Both, Metric::UrlRating)), (bare.len() as f64 / 2.0).to_string());
    assert_eq!(cell(&s, "/a/b", Cell::Value(Level::Path, Metric::Backlinks)), "7");
    assert_eq!(cell(&s, "/", Cell::Value(Level::Domain, Metric::DomainRating)), "42");
    assert_eq!(cell(&s, "/a/b", Cell::Value(Level::Domain, Metric::TopTrafficByCountry)), "tr -> 70, de -> 3");
    assert_eq!(cell(&s, "/", Cell::Status), "Success");
    let headings: Vec<String> = crawlcraft_core::TabId::LinkMetrics.columns_in(crawlcraft_core::FilterId::All, &a).iter().map(|c| c.header()).collect();
    assert!(headings.contains(&"Ahrefs Domain Rating - Domain".to_string()) && headings.contains(&"Ahrefs Request Status".to_string()), "{headings:?}");
    let asked: Vec<String> = log.lock().expect("lock").clone();
    let batches: Vec<&String> = asked.iter().filter(|a| a.starts_with("/v3/batch-analysis")).collect();
    assert_eq!(batches.iter().filter(|a| a.contains("domain:both:")).count(), 1, "the domain is asked about once: {asked:?}");
    assert!(batches.iter().all(|a| a.contains(" tr ")), "{asked:?}");
    assert!(batches.iter().any(|a| a.contains(&format!("prefix:both:{}/a/", bare.split('/').next().unwrap_or_default()))), "{asked:?}");

    // Pages asked for together go in one request, and each gets its own answer.
    let before = asked.len();
    let pages: Vec<String> = ["/", "/a/b"].iter().map(|p| format!("{base}{p}")).collect();
    s.dispatch(Command::RequestAhrefs(pages.clone())).expect("request");
    s.wait(|_| {});
    assert_eq!(s.ahrefs_progress().failed, 0);
    let asked: Vec<String> = log.lock().expect("lock").clone();
    let new: Vec<&String> = asked[before..].iter().filter(|a| a.starts_with("/v3/batch-analysis")).collect();
    assert!(new.len() < pages.len(), "fewer requests than pages: {new:?}");
    assert_eq!(new.iter().map(|a| a.matches("domain:both:").count()).sum::<usize>(), 1, "the domain is still sent once: {new:?}");
    assert_eq!(cell(&s, "/a/b", Cell::Value(Level::Both, Metric::UrlRating)), (bare.len() as f64 / 2.0).to_string());
    let home = format!("{base}/").replace("http://", "");
    assert_eq!(cell(&s, "/", Cell::Value(Level::Both, Metric::UrlRating)).parse::<f64>().ok(), Some(home.len() as f64 / 2.0), "the home page's own answer");

    // A key Ahrefs refuses stops the requests.
    c.apis.ahrefs_key = Secret("wrong".into());
    s.dispatch(Command::SetConfig(Box::new(c))).expect("config");
    s.dispatch(Command::RequestAhrefs(vec![format!("{base}/a/b")])).expect("request");
    s.wait(|_| {});
    assert!(s.ahrefs_progress().halted.is_some_and(|why| why.contains("key is wrong")));
    assert_eq!(cell(&s, "/a/b", Cell::Value(Level::Path, Metric::Backlinks)), "7", "the earlier answer stays");
}

/// Moz's API for the tests: it takes the token "k" and writes down each call's method and query.
fn serve_moz(asked: std::sync::Arc<std::sync::Mutex<Vec<String>>>) -> String {
    use serde_json::{Value, json};
    use std::io::Read;
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr");
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(&stream);
            let head: Vec<String> = (&mut reader).lines().map_while(Result::ok).take_while(|l| !l.is_empty()).collect();
            let header =
                |name: &str| head.iter().find_map(|l| l.split_once(':').filter(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.trim().to_string()));
            let mut body = vec![0; header("content-length").and_then(|n| n.parse().ok()).unwrap_or(0)];
            let _ = reader.read_exact(&mut body);
            let sent: Value = serde_json::from_slice(&body).unwrap_or_default();
            let method = sent["method"].as_str().unwrap_or_default().to_string();
            let query = sent["params"]["data"]["site_query"]["query"].as_str().unwrap_or_default().to_string();
            asked.lock().expect("lock").push(format!("{method} {query}"));
            let result = match method.as_str() {
                _ if header("x-moz-token").as_deref() != Some("k") => None,
                "quota.lookup" => Some(json!({"quota": {"path": "api.limits.data.rows", "used": 40, "limit": "3000"}})),
                "data.site.metrics.fetch" => Some(json!({"site_query": {"query": query, "scope": "url"}, "site_metrics": {
                    "page": query, "page_authority": query.len(), "external_pages_to_page": 50, "external_nofollow_pages_to_page": 8,
                    "root_domains_to_subdomain": 9, "domain_authority": 27, "spam_score": 2
                }})),
                "data.site.metrics.brand.authority.fetch" => Some(json!({"site_query": {"query": query, "scope": "domain"}, "brand_authority_score": 14})),
                _ => Some(json!({})),
            };
            let (status, answer) = match result {
                Some(r) => (200, json!({"jsonrpc": "2.0", "id": sent["id"], "result": r})),
                None => (401, json!({"jsonrpc": "2.0", "id": sent["id"], "error": {"message": "The token is wrong", "http_status": 401}})),
            };
            let (mut s, answer) = (&stream, answer.to_string());
            let _ = write!(s, "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}", answer.len());
        }
    });
    format!("http://{addr}/jsonrpc")
}

#[test]
fn moz_metrics_fill_the_link_metrics_tab() {
    use crawlcraft_core::Column;
    use crawlcraft_core::config::Secret;
    use crawlcraft_core::moz::{Account, Cell, Metric};
    use crawlcraft_engine::moz;
    let base = serve_with(|path| match path {
        "/" => r#"<html><head><title>Home</title></head><body><a href="/a">a</a></body></html>"#.into(),
        _ => "<html><head><title>Other</title></head><body>x</body></html>".into(),
    });
    let asked = std::sync::Arc::default();
    let mut s = Session::default();
    let mut c = s.config();
    c.apis.moz_endpoint = Some(serve_moz(std::sync::Arc::clone(&asked)));
    c.apis.moz_token = Secret("k".into());
    let units = moz::check(&c).expect("the token is taken");
    assert_eq!((units.used, units.limit), (40, 3000));
    c.moz.enabled = true;
    c.moz.account = Account::Paid;
    c.moz.metrics.extend([Metric::FollowExternalPagesToPage, Metric::RootDomainsToSubdomain, Metric::DomainAuthority, Metric::BrandAuthority]);
    s.dispatch(Command::SetConfig(Box::new(c.clone()))).expect("config");
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    s.wait(|_| {});
    let progress = s.moz_progress();
    assert_eq!((progress.done, progress.failed, progress.halted), (2, 0, None));
    let a = s.analysis();
    let cell = |s: &Session, path: &str, c: Cell| s.with_data(|d| d.get(&format!("{base}{path}")).map(|r| Column::Moz(c).value(r, &a))).expect("page");
    let page = format!("{base}/a");
    assert_eq!(cell(&s, "/a", Cell::Value(Metric::PageAuthority)), page.len().to_string());
    assert_eq!(cell(&s, "/a", Cell::Value(Metric::FollowExternalPagesToPage)), "42");
    assert_eq!((cell(&s, "/", Cell::Value(Metric::RootDomainsToSubdomain)), cell(&s, "/a", Cell::Value(Metric::BrandAuthority))), ("9".into(), "14".into()));
    assert_eq!(cell(&s, "/", Cell::Status), "Success");
    let headings: Vec<String> = crawlcraft_core::TabId::LinkMetrics.columns_in(crawlcraft_core::FilterId::All, &a).iter().map(|c| c.header()).collect();
    assert!(headings.contains(&"Moz Domain Authority".to_string()) && headings.contains(&"Moz Page".to_string()), "{headings:?}");
    let asked: Vec<String> = asked.lock().expect("lock").clone();
    let host = base.replace("http://", "").split(':').next().unwrap_or_default().to_string();
    let times = |what: &str| asked.iter().filter(|a| *a == what).count();
    assert_eq!(times(&format!("data.site.metrics.fetch {host}")), 2, "the subdomain and the domain once each: {asked:?}");
    assert_eq!(times(&format!("data.site.metrics.brand.authority.fetch {host}")), 1, "{asked:?}");

    // A token Moz refuses stops the requests.
    c.apis.moz_token = Secret("wrong".into());
    s.dispatch(Command::SetConfig(Box::new(c))).expect("config");
    s.dispatch(Command::RequestMoz(vec![page])).expect("request");
    s.wait(|_| {});
    assert!(s.moz_progress().halted.is_some_and(|why| why.contains("token is wrong")));
    assert_eq!(cell(&s, "/a", Cell::Value(Metric::FollowExternalPagesToPage)), "42", "the earlier answer stays");
}

#[test]
fn a_scheduled_task_crawls_saves_and_exports_as_it_says() {
    use crawlcraft_engine::schedule::{self, Interval, Outcome, Task};
    let base = serve_with(|path| if path == "/" { "<title>Home</title><a href=\"/a\">A</a>".into() } else { "<title>A</title>".into() });
    let root = std::env::temp_dir().join(format!("crawlcraft-schedule-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (tasks, library, out) = (root.join("scheduling"), root.join("library"), root.join("out"));
    let profile = root.join("profile.json");
    std::fs::create_dir_all(&root).expect("dir");
    let config = crawlcraft_core::CrawlConfig { max_urls: 1, ..Default::default() };
    std::fs::write(&profile, config.to_json()).expect("profile");
    let mut task = Task::new(chrono::Local::now().naive_local());
    task.interval = Interval::Daily;
    (task.seed, task.project, task.config) = (format!("{base}/"), "Shop".into(), profile.display().to_string());
    task.library = library.display().to_string();
    task.exports.folder = out.display().to_string();
    task.exports.tabs = vec!["internal".into()];
    task.exports.overwrite = true;
    task.compare = true;
    assert_eq!(Task { project: " ".into(), ..task.clone() }.problems().len(), 1, "a comparison needs a project");
    let file = schedule::save(&tasks, &task).expect("save");

    let run = schedule::run_headless(&file);
    assert_eq!((run.outcome, run.message.as_str()), (Outcome::Success, ""));
    assert_eq!(schedule::history(&tasks), std::slice::from_ref(&run), "the run is written down once, finished");
    let crawls = crawlcraft_engine::library::list(&library);
    assert_eq!(crawls.len(), 1);
    let (_, entry) = &crawls[0];
    assert!(entry.headless && entry.is_scheduled() && entry.project.as_deref() == Some("Shop"));
    assert_eq!(entry.urls, 1, "the task's configuration was used");
    let written: Vec<_> = std::fs::read_dir(&out).expect("exports").flatten().collect();
    assert_eq!(written.len(), 1, "there was no crawl to compare with: {written:?}");

    // A second run goes in the same project, and names an export it couldn't write; a task that can't run says why.
    task.exports.tabs.push("internal:Gone".into());
    schedule::save(&tasks, &task).expect("save");
    let partly = schedule::run_headless(&file);
    assert!(partly.outcome == Outcome::Warning && partly.message.contains("internal:Gone"), "{partly:?}");
    for name in ["comparison_overview", "comparison_issues", "comparison_urls", "change_detection"] {
        assert!(out.join(format!("{name}.csv")).is_file(), "{name}: compared with the first run");
    }
    assert_eq!(crawlcraft_engine::library::list(&library).iter().filter(|(_, e)| e.project.as_deref() == Some("Shop")).count(), 2);
    let all = crawlcraft_engine::library::everything(&library);
    let kept: Vec<_> = all.iter().filter_map(|(_, e)| Some((e.project.as_deref()?, e.compared.as_ref()?))).collect();
    assert!(matches!(kept.as_slice(), [("Shop", c)] if c.previous == crawls[0].0 && c.current != c.previous), "{kept:?}");
    task.seed = "nowhere".into();
    schedule::save(&tasks, &task).expect("save");
    let failed = schedule::run_headless(&file);
    assert!(failed.outcome == Outcome::Error && failed.message.contains("nowhere"), "{failed:?}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_segment_is_tried_on_one_url_without_fetching_anything_else() {
    use crawlcraft_core::query::{Op, Rule};
    use crawlcraft_core::segments::Segment;
    use crawlcraft_engine::segments::try_on;
    static ASKED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
    let base = serve_with(|path| {
        ASKED.lock().expect("lock").push(path.into());
        r#"<title>Red shoes</title><link rel="stylesheet" href="/s.css"><img src="/i.png"><a href="/b">B</a>"#.into()
    });
    let rule = |field: &str, value: &str| Rule { field: field.into(), op: Op::Contains, value: value.into(), ..Rule::default() };
    let of = |r: Rule| Segment { groups: vec![vec![r]], ..Segment::new("Shoes".into(), 0) };
    let config = crawlcraft_core::CrawlConfig::default();
    let url = format!("{base}/shoes");
    assert_eq!(try_on(&config, &of(rule("Title 1", "shoes")), &url), Ok(true));
    assert_eq!(try_on(&config, &of(rule("Title 1", "hats")), &url), Ok(false));
    let asked = ASKED.lock().expect("lock").iter().filter(|p| *p != "/robots.txt" && *p != "/shoes").cloned().collect::<Vec<_>>();
    assert!(asked.is_empty(), "{asked:?}");
    assert!(try_on(&config, &of(rule("Inlinks", "1")), &url).is_err_and(|e| e.ends_with("Inlinks")), "one page can't tell its inlinks");
    assert!(try_on(&config, &of(rule("Title 1", "x")), "http://127.0.0.1:1/").is_err(), "no answer isn't a no");
    assert!(try_on(&config, &of(rule("Title 1", "x")), &format!("{url}\n{base}/b")).is_err(), "one URL, not a list");
}

/// A mail server that offers no encryption: the password must never reach it.
#[test]
fn e_mail_is_not_sent_to_a_server_that_offers_no_encryption() {
    use crawlcraft_engine::mail::{Account, Encryption, Mail, send};
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let heard = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let log = heard.clone();
    std::thread::spawn(move || {
        let Some(Ok(stream)) = listener.incoming().next() else { return };
        let mut out = stream.try_clone().expect("clone");
        let mut reader = BufReader::new(stream);
        let _ = out.write_all(b"220 test ESMTP\r\n");
        let mut line = String::new();
        while reader.read_line(&mut line).is_ok_and(|n| n > 0) {
            log.lock().expect("log").push(line.clone());
            let reply: &[u8] = match line.get(..4).map(str::to_ascii_uppercase).as_deref() {
                Some("EHLO") => b"250-test\r\n250 AUTH PLAIN LOGIN\r\n",
                Some("QUIT") => b"221 bye\r\n",
                _ => b"250 ok\r\n",
            };
            let _ = out.write_all(reply);
            line.clear();
        }
    });
    let account = Account { username: "me@example.com".into(), host: "127.0.0.1".into(), port, encryption: Encryption::Tls };
    let mail = Mail { subject: "s".into(), text: "t".into(), html: "<p>t</p>".into(), zip: None };
    assert!(send(&account, "secret", "you@example.com", &mail).is_err());
    std::thread::sleep(std::time::Duration::from_millis(100));
    let heard = heard.lock().expect("log").concat();
    assert!(!heard.to_ascii_uppercase().contains("AUTH") && !heard.contains("secret"), "{heard}");
}

/// A site of 24 pages, each linking to the next two and, without following it, to `/hidden`. It is
/// slow enough to be paused half way, and counts how often each page is asked for.
fn serve_slow() -> (String, std::sync::Arc<std::sync::Mutex<std::collections::BTreeMap<String, u32>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr");
    let asked = std::sync::Arc::new(std::sync::Mutex::new(std::collections::BTreeMap::new()));
    let count = asked.clone();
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
            *count.lock().expect("lock").entry(path.clone()).or_default() += 1;
            std::thread::sleep(std::time::Duration::from_millis(15));
            let n: u32 = path.trim_start_matches('/').parse().unwrap_or(0);
            let links: String = (n + 1..=n + 2).filter(|i| *i < 24).map(|i| format!("<a href=/{i}>{i}</a>")).collect();
            let body = format!("<title>{n}</title>{links}<a href=/hidden rel=nofollow>h</a>");
            let mut s = &stream;
            let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        }
    });
    (format!("http://{addr}"), asked)
}

#[test]
fn a_paused_crawl_goes_on_after_it_is_saved_and_opened() {
    let (base, asked) = serve_slow();
    let dir = std::env::temp_dir().join(format!("crawlcraft-resume-saved-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    let file = dir.join("crawl.crawlcraft");
    let mut s = Session::default();
    let mut c = s.config();
    // The limit counts the pages from before the pause too.
    (c.max_threads, c.max_urls) = (2, 20);
    s.set_config(c);
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    while s.progress().completed < 6 {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    s.dispatch(Command::Pause).expect("pause");
    s.save_crawl(&file).expect("save");
    s.clear();
    let before = asked.lock().expect("lock").clone();

    let mut opened = Session::default();
    let held = opened.open_crawl(&file).expect("open");
    assert_eq!(opened.state(), crawlcraft_engine::SpiderState::Paused);
    assert!(opened.uncrawled().is_some_and(|n| n > 0));
    let crawled: Vec<String> = opened.with_data(|d| d.records.iter().map(|r| r.address.clone()).collect());
    opened.dispatch(Command::Resume).expect("resume");
    opened.wait(|_| {});

    assert_eq!(opened.uncrawled(), Some(0));
    let all: std::collections::BTreeSet<String> = opened.with_data(|d| d.records.iter().map(|r| r.address.clone()).collect());
    assert!(held < 20 && all.len() == 20, "{held} pages, then {all:?}");
    assert!(!all.contains(&format!("{base}/hidden")), "a link left alone before the pause stays so");
    let now = asked.lock().expect("lock").clone();
    for url in &crawled {
        let path = url.strip_prefix(&base).expect("on the site");
        assert_eq!(now.get(path), before.get(path), "{path} was crawled before the pause");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_headless_run_is_not_paused_before_it_has_a_page_to_save() {
    use crawlcraft_engine::headless::{self, Pause};
    use crawlcraft_engine::library::{self, Status};
    use crawlcraft_engine::schedule::{self, Interval, Outcome, Task};
    static ANSWER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let base = serve_with(|_| {
        while !ANSWER.load(std::sync::atomic::Ordering::SeqCst) {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        "<title>Late</title>".into()
    });
    let root = std::env::temp_dir().join(format!("crawlcraft-pause-early-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let folder = root.join("library");
    let task =
        Task { interval: Interval::Daily, seed: format!("{base}/"), library: folder.display().to_string(), ..Task::new(chrono::Local::now().naive_local()) };
    let file = schedule::save(&root.join("scheduling"), &task).expect("save");
    let run = std::thread::spawn(move || schedule::run_headless(&file));
    let id = loop {
        std::thread::sleep(std::time::Duration::from_millis(20));
        if let Some((id, _)) = library::list(&folder).into_iter().next() {
            break id;
        }
    };
    headless::ask(&folder, &id, Pause::Only).expect("ask");
    std::thread::sleep(std::time::Duration::from_millis(700));
    let untaken = headless::take_back(&folder, &id);
    ANSWER.store(true, std::sync::atomic::Ordering::SeqCst);
    let run = run.join().expect("run");
    assert!(untaken, "the request is still there to be taken back");
    assert!(!run.paused && run.outcome == Outcome::Success, "{run:?}");
    assert_eq!(library::list(&folder)[0].1.status, Status::Finished);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_headless_run_pauses_on_request_and_is_resumed_with_its_task() {
    use crawlcraft_engine::headless::{self, Pause};
    use crawlcraft_engine::library::{self, Status};
    use crawlcraft_engine::schedule::{self, Interval, Outcome, Task};
    let (base, _) = serve_slow();
    let root = std::env::temp_dir().join(format!("crawlcraft-pause-headless-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (tasks, folder, out) = (root.join("scheduling"), root.join("library"), root.join("out"));
    std::fs::create_dir_all(&root).expect("dir");
    let profile = root.join("profile.json");
    let config = crawlcraft_core::CrawlConfig { max_threads: 1, limit_rate: true, max_urls_per_sec: 12.0, ..Default::default() };
    std::fs::write(&profile, config.to_json()).expect("profile");
    let mut task = Task::new(chrono::Local::now().naive_local());
    task.interval = Interval::Daily;
    (task.seed, task.project, task.config) = (format!("{base}/"), "Shop".into(), profile.display().to_string());
    task.library = folder.display().to_string();
    task.exports.folder = out.display().to_string();
    task.exports.tabs = vec!["internal".into()];
    let file = schedule::save(&tasks, &task).expect("save");
    let exported = || std::fs::read_dir(&out).into_iter().flatten().count();

    library::new_project(&folder, "Shop", &[]).expect("project");
    let run = std::thread::spawn(move || schedule::run_headless(&file));
    let id = loop {
        std::thread::sleep(std::time::Duration::from_millis(20));
        if let Some((id, e)) = library::list(&folder).into_iter().next() {
            assert_eq!((e.status, e.headless), (Status::Running, true), "it is listed while it runs");
            break id;
        }
    };
    assert!(headless::has_actions(&folder, &id));
    assert!(library::delete(&folder, &id).is_err(), "a running crawl can't be deleted");
    assert!(library::rename_project(&folder, "Shop", "Store").is_err() && library::delete_project(&folder, "Shop", None).is_err(), "nor its project");
    headless::ask(&folder, &id, Pause::Only).expect("ask");
    let run = run.join().expect("run");
    assert!(run.paused && run.outcome == Outcome::Success, "{run:?}");
    assert_eq!(exported(), 0);
    let (_, held) = library::list(&folder).into_iter().next().expect("saved");
    assert_eq!((held.status, held.project.as_deref()), (Status::Paused, Some("Shop")));
    assert!(headless::ask(&folder, &id, Pause::Only).is_err(), "there is nothing to pause any more");

    std::fs::remove_file(&profile).expect("the saved crawl has the profile's settings");
    let run = schedule::resume_headless(&folder, &id);
    assert!(!run.paused && run.outcome == Outcome::Success, "{run:?}");
    let all = library::list(&folder);
    assert_eq!(all.len(), 1, "the crawl is saved over the paused one");
    assert!(all[0].1.status == Status::Finished && all[0].1.urls > held.urls && all[0].1.project.as_deref() == Some("Shop"));
    assert!(exported() > 0, "the task's exports come with the end of the crawl");
    assert_eq!(schedule::history(&tasks).len(), 2);
    assert_eq!(schedule::resume_headless(&folder, &id).outcome, Outcome::Error, "a finished crawl isn't resumed");
    let _ = std::fs::remove_dir_all(&root);
}

/// A site before and after some changes: the same pages at two addresses.
fn two_versions() -> [String; 2] {
    /// `body` is the words of a page; without a title when `title` is empty.
    fn page(title: &str, head: &str, body: &str) -> String {
        let title = if title.is_empty() { String::new() } else { format!("<title>{title}</title>") };
        format!("<html><head>{title}{head}</head><body>{body}</body></html>")
    }
    const HIDDEN: &str = r#"<meta name="robots" content="noindex">"#;
    const TEXT: &str = "one two three four five six seven eight nine ten eleven twelve";
    let old = serve_with(|path| match path {
        "/" => page("Home", "", r#"<a href="/fixed">1</a><a href="/broken">2</a><a href="/gone">3</a><a href="/hidden">4</a>"#),
        "/fixed" => page("", "", TEXT),
        "/broken" => page("Fine", "", TEXT),
        "/gone" => page("", "", ""),
        "/hidden" => page("Before", HIDDEN, ""),
        _ => String::new(),
    });
    let new = serve_with(|path| match path {
        "/" => page("Home", "", r#"<a href="/fixed">1</a><a href="/broken">2</a><a href="/fresh">3</a><a href="/hidden">4</a>"#),
        "/fixed" => page("Titled", "", TEXT),
        "/broken" => page("", "", "nothing of what was written on this page before is left in it now"),
        "/fresh" => page("", "", ""),
        "/hidden" => page("After", HIDDEN, ""),
        _ => String::new(),
    });
    [old, new]
}

/// The whole site at `base`, crawled.
fn crawled(base: &str) -> Session {
    let mut s = Session::default();
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    s.wait(|_| {});
    s
}

/// Every check, with the old site's URLs mapped to the new one's.
fn mapped(old: &str, new: &str) -> crawlcraft_core::changes::CompareOptions {
    use crawlcraft_core::changes::{Check, CompareOptions};
    let mapping = crawlcraft_core::config::UrlRewrite { replace: vec![(old.into(), new.into())], ..Default::default() };
    CompareOptions { checks: Check::ALL.into(), mapping, ..CompareOptions::default() }
}

#[test]
fn a_comparisons_reports_have_the_overviews_numbers_and_the_issues_of_either_crawl() {
    use crawlcraft_engine::crawl_comparison::{Comparison, Side};
    let [old, new] = two_versions();
    let crawl = |base: &str| Side::of(&mut crawled(base));
    let options = mapped(&old, &new);
    let c = Comparison::new(crawl(&new), crawl(&old), options.clone()).expect("compare");
    let report = c.overview_report();
    let line = |name: &str| report.rows.iter().find(|r| r.first().is_some_and(|n| n == name)).expect("the line").clone();
    let sizes = [c.current.records.len(), c.previous.records.len()].map(|n| n.to_string());
    assert_eq!(line("Total URLs Encountered")[1..3], sizes);
    for section in ["Page Titles", "Change Detection", "Depth (Clicks from Start URL)", "Response Time (Seconds)"] {
        let at = report.rows.iter().position(|r| r.first().is_some_and(|n| n == section)).expect("the section");
        assert!(report.rows[at - 1].is_empty(), "{section} is set apart");
    }
    let deep: [usize; 2] = [1, 2].map(|i| {
        let from = report.rows.iter().position(|r| r.first().is_some_and(|n| n.starts_with("Depth"))).expect("depths");
        report.rows[from + 1..].iter().take_while(|r| !r.is_empty()).map(|r| r[i].parse::<usize>().expect("a number")).sum()
    });
    assert_eq!(deep, [&c.current, &c.previous].map(|s| s.records.iter().filter(|r| r.is_html()).count()), "every page has a depth");
    let issue = |c: &Comparison, name: &str| c.issues_report().rows.into_iter().find(|r| r[0] == name);
    let missing = issue(&c, "Page Titles: Missing").expect("in both crawls");
    let numbers = c.overview().rows.into_iter().find(|r| r[..2] == ["Page Titles", "Missing"]).expect("the filter");
    assert_eq!(missing[3..11], numbers[2..], "the overview's numbers");
    let off = |mut side: Side| {
        side.config.issue_changes.change("page_titles:Missing", |i| i.disabled = true);
        side
    };
    let one = Comparison::new(off(crawl(&new)), crawl(&old), options.clone()).expect("compare");
    assert!(issue(&one, "Page Titles: Missing").is_some(), "the previous crawl still has it");
    let none = Comparison::new(off(crawl(&new)), off(crawl(&old)), options.clone()).expect("compare");
    assert!(issue(&none, "Page Titles: Missing").is_none(), "switched off in both");
}

#[test]
fn links_only_one_of_two_crawls_has_are_found_by_their_mapped_urls() {
    use crawlcraft_engine::crawl_comparison::{Comparison, Side};
    let [old, new] = two_versions();
    let crawl = |base: &str| Side::of(&mut crawled(base));
    let c = Comparison::new(crawl(&new), crawl(&old), mapped(&old, &new)).expect("compare");
    let only = |mapped: bool| {
        use crawlcraft_engine::links::{Of, only_in};
        let (now, before) = (crawled(&new), crawled(&old));
        let (own, theirs) = (|u: &str| u.to_string(), |u: &str| if mapped { c.mapped(u) } else { u.to_string() });
        let homes = [&new, &old].map(|b| vec![format!("{b}/")]);
        let ends = |links: Vec<crawlcraft_engine::LinkRow>| links.iter().map(|l| l.link.to.rsplit('/').next().unwrap_or("").to_string()).collect::<Vec<_>>();
        now.with_data(|a| {
            before.with_data(|b| {
                let (a, b) = (Of { d: a, urls: &homes[0], name: &own }, Of { d: b, urls: &homes[1], name: &theirs });
                let (table, view) = (crawlcraft_engine::LinkTable::Outlinks, crawlcraft_engine::LinkView::default());
                [only_in(a, b, table, &view, usize::MAX), only_in(b, a, table, &view, usize::MAX)].map(ends)
            })
        })
    };
    assert_eq!(only(true), [["fresh"], ["gone"]]);
    assert_eq!(only(false).map(|l| l.len()), [4, 4], "without the mapping no link is the same");
    for (i, r) in c.previous.records.iter().enumerate() {
        let there = c.other(i, true);
        assert_eq!(there.is_none(), r.address.ends_with("/gone"), "{}", r.address);
        assert!(there.is_none_or(|t| t.address == c.mapped(&r.address)));
    }
}

#[test]
fn a_comparison_sorts_urls_by_how_they_moved_and_finds_what_changed() {
    use crawlcraft_core::changes::{Check, CompareOptions};
    use crawlcraft_core::config::UrlRewrite;
    use crawlcraft_core::{FilterId, TabId};
    use crawlcraft_engine::crawl_comparison::{Comparison, Move, Side};
    let [old, new] = two_versions();
    let crawl = |base: &str| Side::of(&mut crawled(base));
    let options = mapped(&old, &new);
    let c = Comparison::new(crawl(&new), crawl(&old), options.clone()).expect("compare");
    let line = c.lines.iter().find(|l| (l.tab, l.current) == (TabId::PageTitles, Some(FilterId::Missing))).expect("the filter");
    let mut moved: Vec<(Move, &str)> = c.moved(line).into_iter().map(|(how, r)| (how, r.address.rsplit('/').next().unwrap_or(""))).collect();
    moved.sort_by_key(|(how, _)| Move::ALL.iter().position(|m| m == how));
    assert_eq!(moved, [(Move::Added, "broken"), (Move::New, "fresh"), (Move::Removed, "fixed"), (Move::Missing, "gone")]);
    for l in c.lines.iter().filter(|l| l.tab != TabId::ChangeDetection) {
        let [added, fresh, removed, missing] = l.moves;
        assert_eq!(l.now + removed + missing, l.before + added + fresh, "{} {} adds up: {l:?}", l.tab.title(), l.label);
    }
    let changed = |c: &Comparison, check: Check| -> Vec<String> {
        let found = c.changes.pairs.iter().filter(|p| p.changed.contains(&check));
        let mut v: Vec<String> = found.map(|p| c.current.records[p.at[0]].address.replace(&new, "")).collect();
        v.sort();
        v
    };
    assert_eq!(changed(&c, Check::PageTitles), ["/broken", "/fixed", "/hidden"]);
    assert_eq!(changed(&c, Check::Content), ["/broken"], "the same words are no change");
    assert!(changed(&c, Check::CrawlDepth).is_empty());
    let numbers = |filter: FilterId| c.line(TabId::ChangeDetection, filter, false).and_then(|l| c.numbers(l)).expect("the filter's numbers");
    let (all, titles) = (numbers(FilterId::All), numbers(FilterId::Changed(Check::PageTitles)));
    assert_eq!((all.now, all.change), (c.changes.pairs.len(), 0), "All lists every page looked at");
    assert_eq!((titles.now, titles.before, titles.change, titles.moves), (3, 3, 3, None));
    assert!((titles.percent - 300.0 / all.now as f64).abs() < 0.001, "{} out of the pages looked at", titles.percent);

    // The tab, in the tables of each of the two crawls.
    let mut s = crawled(&old);
    s.show_changes(c.shown_changes(crawlcraft_core::changes::When::Previous));
    let (a, th) = (s.analysis(), s.config().thresholds);
    let filter = FilterId::Changed(Check::PageTitles);
    let columns = TabId::ChangeDetection.columns_in(filter, &a);
    let at = |heading: &str| columns.iter().position(|c| c.header_in(&a) == heading).expect("the column");
    let mut rows: Vec<[String; 3]> = s.with_data(|d| {
        let listed = crawlcraft_engine::export::shown(d, &a, &th, TabId::ChangeDetection, filter);
        let cells = listed.map(|r| crawlcraft_engine::export::cells(r, &columns, &a));
        cells.map(|c| [at("Address"), at("Current Page Title"), at("Previous Page Title")].map(|i| c[i].replace(&old, ""))).collect()
    });
    rows.sort();
    assert_eq!(rows, [["/broken", "", "Fine"], ["/fixed", "Titled", ""], ["/hidden", "After", "Before"]]);

    let c = Comparison::new(crawl(&new), crawl(&old), CompareOptions { ignore_non_indexable: true, ..options.clone() }).expect("compare");
    assert_eq!(changed(&c, Check::PageTitles), ["/broken", "/fixed"], "a page kept out of search engines doesn't count");

    let c = Comparison::new(crawl(&new), crawl(&old), CompareOptions { mapping: UrlRewrite::default(), ..options.clone() }).expect("compare");
    assert_eq!(c.changes.pairs, [], "without the mapping no page is in both");
    assert!(c.lines.iter().all(|l| l.moves[0] == 0 && l.moves[2] == 0), "so every URL is new or missing");

    // Every page of the old site becomes the new home page: one is it, the others are left out.
    let mapping = UrlRewrite { replace: vec![(".+".into(), format!("{new}/"))], ..UrlRewrite::default() };
    let c = Comparison::new(crawl(&new), crawl(&old), CompareOptions { mapping, ..options.clone() }).expect("compare");
    assert!(c.merged > 0 && c.merged + 1 == c.previous.records.len(), "{} left out", c.merged);
    assert_eq!(c.changes.pairs.len(), 1);

    let mapping = UrlRewrite { replace: vec![("(".into(), String::new())], ..UrlRewrite::default() };
    assert!(Comparison::new(crawl(&new), crawl(&old), CompareOptions { mapping, ..options }).is_err(), "a broken regex is refused");
}

#[test]
fn a_comparison_of_a_project_takes_its_two_latest_crawls_and_the_later_one_is_current() {
    use crawlcraft_core::changes::CompareOptions;
    use crawlcraft_engine::crawl_comparison::Comparison;
    use crawlcraft_engine::library;
    let base = serve();
    let dir = std::env::temp_dir().join(format!("crawlcraft-compare-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let save = |id: &str, started: &str| {
        let mut s = Session::default();
        s.dispatch(Command::StartList(format!("{base}/{id}\n"))).expect("start");
        s.wait(|_| {});
        s.save_to_library(&dir, id, false).expect("save");
        // When it started, written into the file as an earlier run would have.
        let file = library::file(&dir, id);
        let mut text = String::new();
        std::io::Read::read_to_string(&mut flate2::read::GzDecoder::new(std::fs::File::open(&file).expect("open")), &mut text).expect("read");
        let mut saved: serde_json::Value = serde_json::from_str(&text).expect("json");
        saved["started_at"] = started.into();
        let mut gz = flate2::write::GzEncoder::new(std::fs::File::create(&file).expect("create"), flate2::Compression::fast());
        gz.write_all(saved.to_string().as_bytes()).expect("write");
        gz.finish().expect("finish");
    };
    save("early", "2026-01-01 10:00:00");
    library::new_project(&dir, "Shop", &["early".into()]).expect("project");
    assert!(library::latest_two(&dir, "Shop").is_err(), "one crawl has nothing to be compared with");
    save("late", "2026-02-01 10:00:00");
    save("elsewhere", "2026-03-01 10:00:00");
    library::move_crawls(&dir, &["late".into()], Some("Shop")).expect("move");
    let [a, b] = library::latest_two(&dir, "Shop").expect("two");
    for (one, other) in [(&a, &b), (&b, &a)] {
        let c = Comparison::open(one, other, CompareOptions::default()).expect("compare");
        assert!(c.current.records[0].address.ends_with("/late") && c.previous.records[0].address.ends_with("/early"));
    }
    assert!(Comparison::open(&a, &a, CompareOptions::default()).is_err(), "a crawl isn't compared with itself");
    let _ = std::fs::remove_dir_all(&dir);
}

/// What a stand-in for Google Drive holds: each file's name, folder and kind, and the sheets of each spreadsheet.
#[derive(Default)]
struct FakeDrive {
    files: Vec<[String; 3]>,
    books: std::collections::BTreeMap<String, Vec<FakeSheet>>,
}

#[derive(Default)]
struct FakeSheet {
    id: u64,
    title: String,
    grid: [u64; 2],
    rows: Vec<Vec<serde_json::Value>>,
}

impl FakeDrive {
    /// The sheets of the spreadsheet at `path`, as their titles and rows of plain values.
    fn at(&self, path: &str) -> Vec<(String, Vec<Vec<serde_json::Value>>)> {
        let id = path.split('/').fold("root".to_string(), |at, name| self.find(name, &at).expect(name));
        self.books[&id].iter().map(|s| (s.title.clone(), s.rows.clone())).collect()
    }

    fn find(&self, name: &str, folder: &str) -> Option<String> {
        self.files.iter().position(|f| f[0] == name && f[1] == folder).map(|i| format!("file{i}"))
    }

    fn answer(&mut self, path: &str, ask: &serde_json::Value) -> Option<serde_json::Value> {
        use serde_json::json;
        let url = url::Url::parse(&format!("http://x{path}")).ok()?;
        let place = url::form_urlencoded::parse(format!("at={}", url.path()).as_bytes()).next()?.1.into_owned();
        if place == "/www.googleapis.com/drive/v3/files" {
            if let Some((_, q)) = url.query_pairs().find(|(k, _)| k == "q") {
                let words: Vec<&str> = q.split('\'').collect();
                let found = self.find(words[1], words[3]).map(|id| json!({"id": id}));
                return Some(json!({"files": found.into_iter().collect::<Vec<_>>()}));
            }
            let id = format!("file{}", self.files.len());
            let kind = ask["mimeType"].as_str()?.to_string();
            if kind.ends_with("spreadsheet") {
                self.books.insert(id.clone(), vec![FakeSheet { title: "Sayfa1".into(), grid: [1000, 26], ..FakeSheet::default() }]);
            }
            self.files.push([ask["name"].as_str()?.into(), ask["parents"][0].as_str()?.into(), kind]);
            return Some(json!({"id": id}));
        }
        let rest = place.strip_prefix("/sheets.googleapis.com/v4/spreadsheets/")?;
        let (book, what) = rest.split_once([':', '/']).unwrap_or((rest, ""));
        let sheets = self.books.get_mut(book)?;
        if let Some(range) = what.strip_prefix("values/") {
            let range = range.strip_prefix('\'')?;
            if let Some(title) = range.strip_suffix('\'').map(|t| t.replace("''", "'")) {
                return Some(json!({"values": sheets.iter().find(|s| s.title == title)?.rows}));
            }
            let title = range.strip_suffix("'!1:1")?;
            let first = sheets.iter().find(|s| s.title == title)?.rows.first().cloned();
            return Some(first.map_or(json!({}), |r| json!({"values": [r]})));
        }
        if what.is_empty() {
            let all: Vec<_> = sheets
                .iter()
                .map(|s| json!({"properties": {"sheetId": s.id, "title": s.title, "gridProperties": {"rowCount": s.grid[0], "columnCount": s.grid[1]}}}))
                .collect();
            return Some(json!({"sheets": all}));
        }
        for r in ask["requests"].as_array()? {
            let (kind, r) = r.as_object()?.iter().next()?;
            let named = |r: &serde_json::Value| r["sheetId"].as_u64();
            let grid = |p: &serde_json::Value, old: [u64; 2]| {
                ["rowCount", "columnCount"].map(|n| p["gridProperties"][n].as_u64()).iter().zip(old).map(|(n, o)| n.unwrap_or(o)).collect::<Vec<_>>()
            };
            match kind.as_str() {
                "deleteSheet" => sheets.retain(|s| Some(s.id) != named(r)),
                "updateCells" => sheets.iter_mut().find(|s| Some(s.id) == named(&r["range"]))?.rows.clear(),
                "addSheet" | "updateSheetProperties" => {
                    let p = &r["properties"];
                    if kind == "addSheet" {
                        assert!(sheets.iter().all(|s| Some(s.id) != named(p) && Some(s.title.as_str()) != p["title"].as_str()), "taken: {p}");
                        sheets.push(FakeSheet { id: named(p)?, ..FakeSheet::default() });
                    }
                    let sheet = sheets.iter_mut().find(|s| Some(s.id) == named(p))?;
                    sheet.title = p["title"].as_str().unwrap_or(&sheet.title).into();
                    sheet.grid = grid(p, sheet.grid).try_into().ok()?;
                }
                "appendCells" => {
                    let sheet = sheets.iter_mut().find(|s| Some(s.id) == named(r))?;
                    for row in r["rows"].as_array()? {
                        let cells: Vec<_> = row["values"]
                            .as_array()?
                            .iter()
                            .map(|c| c["userEnteredValue"].as_object().and_then(|v| v.values().next().cloned()).unwrap_or_default())
                            .collect();
                        assert!(cells.len() as u64 <= sheet.grid[1], "wider than the sheet");
                        sheet.rows.push(cells);
                    }
                }
                _ => return None,
            }
        }
        Some(json!({"spreadsheetId": book}))
    }
}

/// Google's Drive and Sheets for one signed-in person.
fn serve_drive(drive: std::sync::Arc<std::sync::Mutex<FakeDrive>>) -> String {
    use std::io::Read;
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr");
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(&stream);
            let head: Vec<String> = (&mut reader).lines().map_while(Result::ok).take_while(|l| !l.is_empty()).collect();
            let value = |name: &str| head.iter().find_map(|l| l.to_ascii_lowercase().strip_prefix(name).map(|v| v.trim().to_string()));
            let mut body = vec![0; value("content-length:").and_then(|n| n.parse().ok()).unwrap_or(0)];
            let _ = reader.read_exact(&mut body);
            let path = head.first().and_then(|l| l.split(' ').nth(1)).unwrap_or_default();
            if let Some(asked) = path.strip_prefix("/docs.google.com/spreadsheets/d/") {
                // One that everyone may see comes from another server; for others there is a page to sign in on.
                let to = if asked.starts_with("shared") { "/copies/list.csv" } else { "/accounts.google.com/" };
                let _ = write!(&stream, "HTTP/1.1 307 Temporary Redirect\r\nLocation: {to}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                continue;
            }
            if let Some((kind, body)) = match path {
                "/copies/list.csv" => Some(("text/csv; charset=utf-8", "Address,Note\nhttps://a.test/x,\"one, two\"\nhttps://b.test/,\n")),
                "/accounts.google.com/" => Some(("text/html", "<title>Sign in</title>")),
                _ => None,
            } {
                let _ = write!(&stream, "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                continue;
            }
            let answer = if path == "/oauth2.googleapis.com/token" {
                Some(serde_json::json!({"access_token": "pass", "expires_in": 3600}))
            } else if value("authorization:").as_deref() == Some("bearer pass") {
                drive.lock().expect("lock").answer(path, &serde_json::from_slice(&body).unwrap_or_default())
            } else {
                None
            };
            let status = if answer.is_some() { "200 OK" } else { "400 Bad Request" };
            let (mut s, answer) = (&stream, answer.unwrap_or_default().to_string());
            let _ = write!(s, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}", answer.len());
        }
    });
    format!("http://{addr}")
}

#[test]
fn a_list_is_read_from_a_google_sheet() {
    use crawlcraft_core::CrawlConfig;
    use crawlcraft_core::config::{GoogleService, Secret};
    use crawlcraft_core::urls::read_url_list;
    use crawlcraft_engine::google_sheets::read_list;
    let drive = std::sync::Arc::<std::sync::Mutex<FakeDrive>>::default();
    let mine = "mine_mine_mine_mine_mine_mine";
    let sheet = |id: u64, title: &str, url: &str| FakeSheet {
        id,
        title: title.into(),
        rows: vec![vec!["Address".into(), "Note".into()], vec![url.into(), "x".into()]],
        ..FakeSheet::default()
    };
    drive.lock().expect("lock").books.insert(mine.into(), vec![sheet(0, "First", "https://first.test/"), sheet(7, "It's & more", "https://c.test/")]);
    let mut c = CrawlConfig::default();
    c.apis.google.client_id = "app".into();
    c.apis.google.endpoint = Some(serve_drive(drive));
    let read = |c: &CrawlConfig, id: &str, end: &str| {
        read_list(c, &format!("https://docs.google.com/spreadsheets/d/{id}/edit{end}"))
            .map(|text| read_url_list(&text).urls.iter().map(ToString::to_string).collect::<Vec<_>>())
    };
    // Without a sign-in, one that is shared with everyone.
    assert_eq!(read(&c, "shared_shared_shared_shared", "#gid=0"), Ok(vec!["https://a.test/x".into(), "https://b.test/".into()]));
    let refused = read(&c, mine, "").expect_err("not shared");
    assert!(refused.contains("Share"), "{refused}");
    // Signed in, also one CrawlCraft made: the sheet the address shows.
    c.apis.google.permissions.insert(GoogleService::Sheets, Secret("lasting".into()));
    assert_eq!(read(&c, mine, "?gid=7#gid=7"), Ok(vec!["https://c.test/".into()]));
    assert_eq!(read(&c, mine, ""), Ok(vec!["https://first.test/".into()]));
    assert_eq!(read(&c, mine, "#gid=99"), Err(refused));
}

#[test]
fn a_multi_export_writes_its_tables_to_google_sheets() {
    use crawlcraft_core::config::{GoogleService, Secret};
    use crawlcraft_engine::google::not_signed_in;
    use crawlcraft_engine::multi::MultiExport;
    let base = serve_with(|path| match path {
        "/" => "<title>=1+1</title><a href=\"/a\">A</a>".into(),
        _ => "no title".into(),
    });
    let mut s = Session::default();
    s.dispatch(Command::Start(format!("{base}/"))).expect("start");
    s.wait(|_| {});
    let mut m = MultiExport { format: Format::Sheets, overwrite: true, skip_empty: true, ..Default::default() };
    m.tabs = ["page_titles", "page_titles:Missing", "h1:Multiple"].map(String::from).to_vec();
    assert_eq!(s.multi_export(&m), Err(not_signed_in(GoogleService::Sheets).into()));

    let drive = std::sync::Arc::<std::sync::Mutex<FakeDrive>>::default();
    let mut c = s.config();
    c.apis.google.client_id = "app".into();
    c.apis.google.permissions.insert(GoogleService::Sheets, Secret("lasting".into()));
    c.apis.google.endpoint = Some(serve_drive(std::sync::Arc::clone(&drive)));
    s.set_config(c);
    let at = |path: &str| drive.lock().expect("lock").at(path);
    let files = || drive.lock().expect("lock").files.len();

    let said = s.multi_export(&m).expect("export");
    assert!(said.contains("Wrote 2 exports to Google Drive (CrawlCraft)") && said.contains("empty"), "no folder of this computer is needed: {said}");
    let titles = at("CrawlCraft/page_titles_all");
    let (name, rows) = &titles[0];
    assert_eq!((titles.len(), name.as_str(), rows.len()), (1, "1 - page_titles_all", 3));
    assert!(rows[0].contains(&"Title 1 Length".into()) && rows[1..].iter().flatten().any(|c| c == "=1+1"), "text stays text: {rows:?}");
    assert!(rows[1].iter().any(|c| c.as_f64() == Some(4.0)), "numbers are numbers: {rows:?}");
    let made = files();
    s.multi_export(&m).expect("again");
    assert_eq!((files(), at("CrawlCraft/page_titles_all")), (made, titles.clone()), "the same spreadsheet is written over");

    // One spreadsheet, in a folder of its own: the tables of an export of several are sheets too.
    let one = MultiExport { one_workbook: true, drive_folder: " Reports / a.test ".into(), bulk: vec!["issues.all".into()], ..m.clone() };
    s.multi_export(&one).expect("one spreadsheet");
    let sheets = at("Reports/a.test/crawlcraft_exports");
    assert!(sheets.len() > 3 && sheets.iter().any(|(n, _)| n.ends_with(" - page_titles_missing")), "{:?}", sheets.iter().map(|s| &s.0).collect::<Vec<_>>());
    s.multi_export(&one).expect("again");
    assert_eq!(at("Reports/a.test/crawlcraft_exports"), sheets, "none is left over or missing");

    // Adding: under the rows there are, with the crawl's start in front.
    let add = MultiExport { overwrite: false, append: true, drive_folder: "Over time".into(), ..m.clone() };
    for _ in 0..2 {
        s.multi_export(&add).expect("add");
    }
    let (_, rows) = &at("Over time/page_titles_all")[0];
    assert_eq!((rows.len(), rows[0][0].as_str()), (5, Some("Crawl Start Timestamp")));
    assert!(rows[1][0] == rows[3][0] && rows[1][1..] == titles[0].1[1][..], "{rows:?}");
    let other = MultiExport { pattern: "page_titles_all{report}".into(), ..add.clone() };
    assert!(s.multi_export(&other).is_ok(), "another name is another spreadsheet");

    // A window's exports: one after the other, each over the spreadsheet of its name.
    let mut outbox = crawlcraft_engine::google_sheets::Outbox::default();
    let issues = crawlcraft_engine::bulk::Bulk::from_id("issues.all").expect("bulk");
    for command in [
        Command::ExportIssues(outbox.place("found.sheet")),
        Command::ExportIssues(outbox.place("found.sheet")),
        Command::ExportBulk(issues, outbox.place("each_issue"), Format::Sheets),
    ] {
        s.dispatch(command).expect("written");
        assert_eq!(outbox.collect().expect("taken in").len(), 1);
    }
    let mut sent = Vec::new();
    while outbox.is_busy() {
        sent.extend(outbox.poll(&s.config()));
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(sent, ["CrawlCraft/found", "CrawlCraft/found", "CrawlCraft/each_issue"].map(|p| Ok(p.to_string())));
    assert_eq!((at("CrawlCraft/found").len(), at("CrawlCraft/each_issue/issues_overview").len()), (1, 1));
    let place = outbox.place("left.sheet");
    std::fs::write(&place, "[").expect("write");
    outbox.discard();
    assert!(!place.exists() && outbox.collect() == Ok(Vec::new()), "a failed export isn't sent");
    s.dispatch(Command::ExportIssues(outbox.place("found.sheet"))).expect("written");
    outbox.collect().expect("taken in");
    assert_eq!(outbox.poll(&Default::default()), Some(Err(not_signed_in(GoogleService::Sheets).into())));
    let folder = place.parent().map(std::path::Path::to_path_buf).expect("folder");
    drop(outbox);
    assert!(!folder.exists(), "nothing stays behind");

    // What isn't a table goes to a folder of this computer.
    assert!(!MultiExport { sitemap: true, ..m.clone() }.errors().is_empty(), "which must be chosen");
    let dir = std::env::temp_dir().join(format!("crawlcraft-sheets-{}", std::process::id()));
    let both = MultiExport { sitemap: true, folder: dir.display().to_string(), ..m };
    s.multi_export(&both).expect("both");
    let names: Vec<_> = std::fs::read_dir(&dir).expect("folder").flatten().map(|f| f.file_name()).collect();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(names, ["sitemap.xml"]);
}
