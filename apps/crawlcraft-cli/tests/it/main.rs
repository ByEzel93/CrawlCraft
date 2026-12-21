//! `crawlcraft-cli` from the outside: the MCP server's file roots.

#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "test helpers: a failed setup step should panic and fail the test, and a reply's JSON is read by key"
)]

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};

/// Runs `crawlcraft-cli mcp` with these roots, sends `calls` (tool name and arguments) after the
/// handshake and returns each call's (is error, text).
fn mcp(read: &Path, write: &Path, calls: &[(&str, serde_json::Value)]) -> Vec<(bool, String)> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_crawlcraft-cli"))
        .args(["mcp", "--automation-read-root"])
        .arg(read)
        .arg("--automation-write-root")
        .arg(write)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("the CLI starts");
    let mut input = String::new();
    input.push_str(r#"{"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}"#);
    input.push('\n');
    input.push_str(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
    input.push('\n');
    for (i, (name, args)) in calls.iter().enumerate() {
        let msg = serde_json::json!({"jsonrpc": "2.0", "id": i + 1, "method": "tools/call", "params": {"name": name, "arguments": args}});
        input.push_str(&format!("{msg}\n"));
    }
    child.stdin.take().expect("stdin").write_all(input.as_bytes()).expect("write");
    let out = child.wait_with_output().expect("the CLI ends");
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter(|m| m["id"].as_u64().is_some_and(|id| id > 0))
        .map(|m| (m["result"]["isError"].as_bool().unwrap_or(false), m["result"]["content"][0]["text"].as_str().unwrap_or_default().to_string()))
        .collect()
}

#[test]
fn the_agent_server_writes_inside_its_write_root_and_nowhere_else() {
    let dir = std::env::temp_dir().join(format!("crawlcraft-mcp-{}", std::process::id()));
    let (read, write) = (dir.join("read"), dir.join("write"));
    std::fs::create_dir_all(&read).expect("read root");
    std::fs::create_dir_all(&write).expect("write root");
    let replies = mcp(
        &read,
        &write,
        &[
            ("export_overview", serde_json::json!({"path": "inside.csv"})),
            ("export_overview", serde_json::json!({"path": "../read/escaped.csv"})),
            ("export_overview", serde_json::json!({"path": read.join("absolute.csv").to_string_lossy()})),
            ("config_save", serde_json::json!({"path": "profile.json"})),
            ("multi_export", serde_json::json!({"path": "multi", "overwrite": true, "reports": ["crawl_overview"]})),
            ("multi_export", serde_json::json!({"path": "../read/multi", "reports": ["crawl_overview"]})),
            ("multi_export", serde_json::json!({"path": "multi", "folder": read.to_string_lossy(), "reports": ["crawl_overview"]})),
        ],
    );
    assert_eq!(replies.len(), 7, "every call is answered: {replies:?}");
    assert!(!replies[0].0 && write.join("inside.csv").exists(), "a relative path lands in the write root: {:?}", replies[0]);
    assert!(replies[1].0 && replies[2].0, "paths outside the write root are refused: {replies:?}");
    assert!(std::fs::read_dir(&read).expect("read root").next().is_none(), "nothing was written to the read root");
    assert!(!replies[3].0 && write.join("profile.json").exists(), "the configuration is saved in the write root");
    assert!(!replies[4].0 && write.join("multi").join("crawl_overview.csv").exists(), "{:?}", replies[4]);
    assert!(replies[5].0 && replies[6].0, "a Multi-Export is kept to the write root too: {replies:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_agent_server_says_when_a_saving_setting_has_no_folder() {
    let dir = std::env::temp_dir().join(format!("crawlcraft-mcp-no-folder-{}", std::process::id()));
    let (read, write) = (dir.join("read"), dir.join("write"));
    std::fs::create_dir_all(&read).expect("read root");
    std::fs::create_dir_all(&write).expect("write root");
    let mut profile = crawlcraft_core::CrawlConfig::default();
    profile.markdown.save = true;
    std::fs::write(read.join("profile.json"), profile.to_json()).expect("profile");
    let replies = mcp(
        &read,
        &write,
        &[
            ("config_set", serde_json::json!({"settings": {"markdown": {"save": true, "folder": ""}}})),
            ("config_set", serde_json::json!({"settings": {"markdown": {"save": true, "folder": write.join("notes").display().to_string()}}})),
            ("config_load", serde_json::json!({"path": "profile.json"})),
        ],
    );
    assert_eq!(replies.len(), 3, "every call is answered: {replies:?}");
    assert!(!replies[0].0 && replies[0].1.contains("no folder is chosen"), "a saving setting with no folder is reported: {replies:?}");
    assert!(!replies[1].0 && !replies[1].1.contains("no folder"), "with a folder in the write root there is no warning: {replies:?}");
    assert!(!replies[2].0 && replies[2].1.contains("no folder is chosen"), "a profile that turns saving on with no folder is reported: {replies:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_agent_server_saves_pages_only_inside_its_write_root() {
    let dir = std::env::temp_dir().join(format!("crawlcraft-mcp-archive-{}", std::process::id()));
    let (read, write) = (dir.join("read"), dir.join("write"));
    std::fs::create_dir_all(&read).expect("read root");
    std::fs::create_dir_all(&write).expect("write root");
    let archive_to = |folder: &Path| {
        let mut c = crawlcraft_core::CrawlConfig::default();
        c.render.archive = true;
        c.render.archive_folder = folder.display().to_string();
        c
    };
    let render = |c: &crawlcraft_core::CrawlConfig| serde_json::json!({"settings": {"render": serde_json::to_value(&c.render).expect("render")}});
    let outside = archive_to(&dir.join("outside"));
    std::fs::write(read.join("outside.json"), outside.to_json()).expect("profile");
    let markdown = |folder: &Path| serde_json::json!({"settings": {"markdown": {"save": true, "folder": folder.display().to_string()}}});
    let replies = mcp(
        &read,
        &write,
        &[
            ("config_set", render(&outside)),
            ("config_set", render(&archive_to(&write.join("site")))),
            ("config_load", serde_json::json!({"path": "outside.json"})),
            ("config_get", serde_json::json!({})),
            ("config_set", markdown(&dir.join("outside"))),
            ("config_set", markdown(&write.join("notes"))),
        ],
    );
    assert_eq!(replies.len(), 6, "every call is answered: {replies:?}");
    assert!(replies[0].0, "a folder outside the write root is refused: {:?}", replies[0]);
    assert!(!replies[1].0, "one inside is taken: {:?}", replies[1]);
    assert!(replies[2].0, "a profile that brings one in is refused: {:?}", replies[2]);
    let now: serde_json::Value = serde_json::from_str(&replies[3].1).expect("settings");
    assert_eq!(now["render"]["archive_folder"], write.join("site").display().to_string(), "and the allowed folder stands: {now}");
    assert!(replies[4].0 && !replies[5].0, "the Markdown folder is held to the same root: {replies:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_agent_server_keeps_the_other_settings_of_a_nested_object() {
    let dir = std::env::temp_dir().join(format!("crawlcraft-mcp-nested-{}", std::process::id()));
    let (read, write) = (dir.join("read"), dir.join("write"));
    std::fs::create_dir_all(&read).expect("read root");
    std::fs::create_dir_all(&write).expect("write root");
    let site = write.join("site").display().to_string();
    let replies = mcp(
        &read,
        &write,
        &[
            ("config_set", serde_json::json!({"settings": {"thresholds": {"title_over_chars": 70, "high_crawl_depth": 5}}})),
            ("config_set", serde_json::json!({"settings": {"thresholds": {"title_over_chars": 75}}})),
            ("config_set", serde_json::json!({"settings": {"render": {"archive": true, "archive_folder": site}}})),
            ("config_set", serde_json::json!({"settings": {"render": {"mode": serde_json::to_value(crawlcraft_core::Rendering::JavaScript).expect("mode")}}})),
            ("config_get", serde_json::json!({})),
        ],
    );
    assert_eq!(replies.len(), 5, "every call is answered: {replies:?}");
    assert!(replies[..4].iter().all(|r| !r.0), "each change is taken: {replies:?}");
    let now: serde_json::Value = serde_json::from_str(&replies[4].1).expect("settings");
    assert_eq!(now["thresholds"]["title_over_chars"], 75, "the changed threshold takes the new value: {now}");
    assert_eq!(now["thresholds"]["high_crawl_depth"], 5, "a threshold left out keeps its value: {now}");
    assert_eq!(now["render"]["archive"].as_bool(), Some(true), "a render setting left out keeps its value: {now}");
    assert_eq!(now["render"]["archive_folder"], site, "a render setting left out keeps its value: {now}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_agent_server_reads_only_inside_its_read_root() {
    let dir = std::env::temp_dir().join(format!("crawlcraft-mcp-read-{}", std::process::id()));
    let (read, write) = (dir.join("read"), dir.join("write"));
    std::fs::create_dir_all(&read).expect("read root");
    std::fs::create_dir_all(&write).expect("write root");
    std::fs::write(dir.join("outside.json"), crawlcraft_core::CrawlConfig::default().to_json()).expect("profile");
    std::fs::write(write.join("x.crawlcraft"), "").expect("crawl");
    let replies = mcp(
        &read,
        &write,
        &[
            ("config_load", serde_json::json!({"path": dir.join("outside.json").to_string_lossy()})),
            ("crawl_open", serde_json::json!({"path": "../write/x.crawlcraft"})),
        ],
    );
    assert_eq!(replies.len(), 2, "every call is answered: {replies:?}");
    assert!(replies[0].0 && replies[1].0, "reads outside the read root are refused: {replies:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_agent_server_exports_every_table_only_inside_its_write_root() {
    let dir = std::env::temp_dir().join(format!("crawlcraft-mcp-exports-{}", std::process::id()));
    let (read, write) = (dir.join("read"), dir.join("write"));
    std::fs::create_dir_all(&read).expect("read root");
    std::fs::create_dir_all(write.join("library")).expect("library");
    let to = |name: &str| write.join(name).display().to_string();
    let replies = mcp(
        &read,
        &write,
        &[
            ("crawl_list", serde_json::json!({"urls": ["http://127.0.0.1:1/a", "http://127.0.0.1:1/b"]})),
            ("crawl_wait", serde_json::json!({})),
            ("export_list", serde_json::json!({"path": to("list.csv")})),
            ("export_rows", serde_json::json!({"tab": "internal", "urls": ["http://127.0.0.1:1/b"], "path": to("rows.csv")})),
            ("export_language_errors", serde_json::json!({"path": to("errors.csv")})),
            ("export_list", serde_json::json!({"path": dir.join("list.csv").display().to_string()})),
            ("export_segments", serde_json::json!({"path": dir.join("segments.csv").display().to_string()})),
            ("crawl_library", serde_json::json!({"action": "purge", "folder": to("library"), "days": 30})),
            ("crawl_library", serde_json::json!({"action": "purge", "folder": to("library")})),
            ("crawl_library", serde_json::json!({"action": "save", "folder": to("library"), "id": "one"})),
            ("crawl_library", serde_json::json!({"action": "new_project", "folder": to("library"), "project": "Shops", "id": "one"})),
            ("crawl_library", serde_json::json!({"action": "duplicate", "folder": to("library"), "id": "one"})),
            ("crawl_library", serde_json::json!({"action": "export", "folder": to("library"), "id": "one", "path": to("one.crawlcraft")})),
            (
                "crawl_library",
                serde_json::json!({"action": "export", "folder": to("library"), "id": "one", "path": dir.join("one.crawlcraft").display().to_string()}),
            ),
            ("crawl_library", serde_json::json!({"action": "delete_project", "folder": to("library"), "project": "Shops"})),
        ],
    );
    assert_eq!(replies.len(), 15, "every call is answered: {replies:?}");
    assert!(replies[..5].iter().all(|r| !r.0), "{replies:?}");
    let lines = |name: &str| std::fs::read_to_string(write.join(name)).expect(name).lines().count();
    assert_eq!((lines("list.csv"), lines("rows.csv")), (3, 2), "the headings and a line for each URL");
    assert!(write.join("errors.csv").exists());
    assert!(replies[5].0 && replies[6].0 && !dir.join("list.csv").exists(), "outside the write root is refused: {replies:?}");
    assert!(!replies[7].0 && replies[8].0, "a purge needs its age: {replies:?}");
    assert!(replies[9..13].iter().all(|r| !r.0) && write.join("one.crawlcraft").is_file(), "{replies:?}");
    assert!(replies[13].0 && !dir.join("one.crawlcraft").exists(), "outside the write root is refused: {replies:?}");
    assert!(!replies[14].0 && replies[14].1.contains("2 crawls"), "the project goes with its crawls: {replies:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_agent_server_does_not_start_without_both_roots() {
    let status = Command::new(env!("CARGO_BIN_EXE_crawlcraft-cli"))
        .args(["mcp", "--automation-read-root", "."])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .expect("the CLI runs");
    assert!(!status.success());
}

/// A PDF of a few hundred kilobytes whose page unpacks to four gigabytes.
fn pdf_that_swells() -> Vec<u8> {
    let mut packer = flate2::Compress::new(flate2::Compression::best(), false);
    let mut chunk = Vec::with_capacity(1 << 20);
    packer.compress_vec(&vec![b' '; 16 << 20], &mut chunk, flate2::FlushCompress::Full).expect("packed");
    // A block that ends in a full flush stands on its own, so it can be repeated.
    let mut packed = vec![0x78, 0x9c];
    (0..256).for_each(|_| packed.extend(&chunk));
    packed.extend([3, 0, 0, 0, 0, 0]);
    let mut file = b"%PDF-1.4\n1 0 obj\n<</Type/Catalog/Pages 2 0 R>>\nendobj\n2 0 obj\n<</Type/Pages/Kids[3 0 R]/Count 1>>\nendobj\n\
        3 0 obj\n<</Type/Page/Parent 2 0 R/MediaBox[0 0 9 9]/Contents 4 0 R>>\nendobj\n"
        .to_vec();
    file.extend(format!("4 0 obj\n<</Length {}/Filter/FlateDecode>>stream\n", packed.len()).bytes());
    file.extend(packed);
    file.extend(b"\nendstream\nendobj\ntrailer\n<</Root 1 0 R>>\n");
    file
}

#[test]
fn a_pdf_that_swells_does_not_end_the_crawl() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("address"));
    let sample = crawlcraft_engine::pdf::sample("http://127.0.0.1:9");
    let swells = pdf_that_swells();
    assert!(swells.len() < 8 << 20, "{}", swells.len());
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut first = String::new();
            let mut lines = BufReader::new(&stream);
            let _ = lines.read_line(&mut first);
            while lines.read_line(&mut String::new()).is_ok_and(|n| n > 2) {}
            let (kind, body): (_, &[u8]) = match first.split_whitespace().nth(1) {
                Some("/") => ("text/html", b"<title>Files</title><a href=/swells.pdf>a</a><a href=/good.pdf>b</a><a href=/next>c</a>"),
                Some("/swells.pdf") => ("application/pdf", &swells),
                Some("/good.pdf") => ("application/pdf", &sample),
                _ => ("text/html", b"<title>Next</title>"),
            };
            let head = format!("HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let _ = stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(body));
        }
    });
    let dir = std::env::temp_dir().join(format!("crawlcraft-cli-pdf-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("folder");
    let profile = dir.join("profile.json");
    std::fs::write(&profile, r#"{"pdf": {"store": true, "properties": true}}"#).expect("profile");
    let out = Command::new(env!("CARGO_BIN_EXE_crawlcraft-cli"))
        .args(["crawl", &format!("{base}/"), "--ignore-robots", "--config"])
        .arg(&profile)
        .arg("--output")
        .arg(&dir)
        .output()
        .expect("the CLI runs");
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{said}");
    let csv = std::fs::read_dir(&dir).expect("folder").flatten().map(|e| e.path()).find(|p| p.to_string_lossy().contains("internal"));
    let csv = std::fs::read_to_string(csv.expect("the internal tab")).expect("csv");
    let row = |path: &str| csv.lines().find(|l| l.starts_with(&format!("{base}{path},"))).unwrap_or_default().to_string();
    assert!(row("/next").contains("Next") && row("/good.pdf").contains("Price list"), "{csv}");
    assert!(row("/swells.pdf").contains("application/pdf"), "its answer is still a row: {csv}");
    let _ = std::fs::remove_dir_all(&dir);
}
