//! The browser's console: its events as the entries a page keeps.

use crawlcraft_core::ConsoleEntry;
use crawlcraft_core::json::Field;
use serde_json::Value;

/// What the browser says about a file the crawl itself kept from loading.
const REFUSED_BY_US: &str = "net::ERR_BLOCKED_BY_CLIENT";

/// The entries of a page's events: equal ones once, with how often they came, most serious first.
pub fn entries(events: &[Value]) -> Vec<ConsoleEntry> {
    let mut found: Vec<ConsoleEntry> = Vec::new();
    for e in events.iter().filter_map(entry).filter(|e| !e.text.contains(REFUSED_BY_US)) {
        match found.iter_mut().find(|f| (&f.level, &f.text, &f.stack, &f.url) == (&e.level, &e.text, &e.stack, &e.url)) {
            Some(same) => same.count += 1,
            None => found.push(e),
        }
    }
    found.sort_by(|a, b| a.rank().cmp(&b.rank()).then_with(|| a.text.cmp(&b.text)));
    found
}

/// A console message, script error, log entry or reported issue, from the browser's event.
fn entry(e: &Value) -> Option<ConsoleEntry> {
    let p = &e["params"];
    let (level, text, (stack, url)) = match e["method"].as_str()? {
        "Runtime.consoleAPICalled" => {
            let level = match p["type"].as_str().unwrap_or_default() {
                "error" | "assert" => "error",
                "warning" => "warning",
                "debug" => "debug",
                _ => "info",
            };
            (level, message(p["args"].as_array().map(Vec::as_slice).unwrap_or_default()), origin(&p["stackTrace"]))
        }
        "Runtime.exceptionThrown" => {
            let d = &p["exceptionDetails"];
            let text = d.field("exception").field("description").as_str().or_else(|| d.field("text").as_str()).unwrap_or_default();
            let (stack, url) = origin(&d["stackTrace"]);
            // A script that can't be read has no frames, only its place.
            let place = if stack.is_empty() { place("", d) } else { stack };
            ("error", text.to_string(), (place, if url.is_empty() { text_of(&d["url"]) } else { url }))
        }
        "Log.entryAdded" => {
            let entry = &p["entry"];
            let level = match entry["level"].as_str().unwrap_or_default() {
                "error" => "error",
                "warning" => "warning",
                "verbose" => "debug",
                _ => "info",
            };
            (level, text_of(&entry["text"]), (origin(&entry["stackTrace"]).0, text_of(&entry["url"])))
        }
        "Audits.issueAdded" => {
            let (text, url) = issue(&p["issue"]);
            ("issue", text, (String::new(), url))
        }
        _ => return None,
    };
    Some(ConsoleEntry { level: level.into(), text, count: 1, stack, url })
}

fn text_of(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

/// What an argument of a console call looks like.
fn argument(a: &Value) -> String {
    match &a["value"] {
        Value::Null => a["description"].as_str().or_else(|| a["subtype"].as_str()).or_else(|| a["type"].as_str()).unwrap_or_default().to_string(),
        Value::String(s) => s.clone(),
        v => v.to_string(),
    }
}

/// A console call's text. The first argument, when it is a text, can hold places for the next ones
/// (`%s`, `%d`...); `%c` stands for a style, which isn't shown.
fn message(args: &[Value]) -> String {
    let mut rest = args.iter();
    let mut text = String::new();
    if let Some(format) = args.first().and_then(|a| a["value"].as_str()) {
        rest.next();
        let mut chars = format.chars().peekable();
        while let Some(c) = chars.next() {
            match chars.peek() {
                Some('%') if c == '%' => text.push(c),
                Some(kind @ ('s' | 'd' | 'i' | 'f' | 'o' | 'O' | 'c')) if c == '%' && rest.len() > 0 => {
                    let value = rest.next().map(argument).unwrap_or_default();
                    if *kind != 'c' {
                        text.push_str(&value);
                    }
                }
                _ => {
                    text.push(c);
                    continue;
                }
            }
            chars.next();
        }
    }
    for a in rest {
        if !text.is_empty() {
            text.push(' ');
        }
        text.push_str(&argument(a));
    }
    text
}

/// The place an entry came from, and the file that is in.
fn origin(stack: &Value) -> (String, String) {
    match stack["callFrames"].get(0) {
        Some(frame) => (place(frame["functionName"].as_str().unwrap_or_default(), frame), text_of(&frame["url"])),
        None => Default::default(),
    }
}

/// A place in a script. The browser counts lines and columns from 0.
fn place(function: &str, at: &Value) -> String {
    let Some(line) = at["lineNumber"].as_u64() else { return String::new() };
    let column = at["columnNumber"].as_u64().unwrap_or(0) + 1;
    let function = if function.is_empty() { String::new() } else { format!("{function}, ") };
    format!("{function}line {}, column {column}", line + 1)
}

/// What an issue is about, and the address it names. Each kind has details of its own; their reasons
/// are the short words among them.
fn issue(issue: &Value) -> (String, String) {
    let code = issue["code"].as_str().unwrap_or_default();
    let details = issue["details"].as_object().and_then(|d| d.values().next()).unwrap_or(&Value::Null);
    let (mut why, mut url) = (Vec::new(), String::new());
    read_issue(details, "", &mut why, &mut url);
    let name = words(code.strip_suffix("Issue").unwrap_or(code));
    (if why.is_empty() { name } else { format!("{name}: {}", why.join(", ")) }, url)
}

fn read_issue(v: &Value, key: &str, why: &mut Vec<String>, url: &mut String) {
    match v {
        Value::Object(o) => o.iter().for_each(|(k, v)| read_issue(v, k, why, url)),
        Value::Array(a) => a.iter().for_each(|v| read_issue(v, key, why, url)),
        Value::String(s) => {
            let key = key.to_ascii_lowercase();
            if key.ends_with("url") {
                if url.is_empty() {
                    url.clone_from(s);
                }
            } else if ["reason", "reasons", "type", "error", "status"].iter().any(|k| key.ends_with(k)) {
                let s = words(s);
                if !s.is_empty() && !why.contains(&s) {
                    why.push(s);
                }
            }
        }
        _ => {}
    }
}

/// "MixedContent" as "Mixed Content".
fn words(name: &str) -> String {
    let mut out = String::new();
    let mut before = ' ';
    for c in name.chars() {
        if c.is_uppercase() && before.is_lowercase() {
            out.push(' ');
        }
        out.push(c);
        before = c;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ev(method: &str, params: Value) -> Value {
        json!({ "method": method, "params": params })
    }

    #[test]
    fn browser_events_become_console_entries_and_other_events_dont() {
        let call = entry(&ev("Runtime.consoleAPICalled", json!({ "type": "warning", "args": [{ "value": "low" }, { "value": 3 }] }))).unwrap();
        assert_eq!((call.level.as_str(), call.text.as_str()), ("warning", "low 3"));
        let frame = json!({ "functionName": "load", "url": "https://a.com/x.js", "lineNumber": 11, "columnNumber": 4 });
        let thrown = entry(&ev(
            "Runtime.exceptionThrown",
            json!({ "exceptionDetails": { "text": "Uncaught", "exception": { "description": "TypeError: x" }, "stackTrace": { "callFrames": [frame] } } }),
        ))
        .unwrap();
        assert!(thrown.level == "error" && thrown.text.contains("TypeError"));
        assert_eq!((thrown.stack.as_str(), thrown.url.as_str()), ("load, line 12, column 5", "https://a.com/x.js"));
        assert!(entry(&ev("Page.loadEventFired", json!({}))).is_none());
    }

    #[test]
    fn an_issue_says_what_it_is_about() {
        let details = json!({ "mixedContentIssueDetails": { "resolutionStatus": "MixedContentBlocked", "insecureURL": "http://a.com/x.png", "mainResourceURL": "https://a.com/" } });
        let e = entry(&ev("Audits.issueAdded", json!({ "issue": { "code": "MixedContentIssue", "details": details } }))).unwrap();
        assert_eq!((e.level.as_str(), e.text.as_str(), e.url.as_str()), ("issue", "Mixed Content: Mixed Content Blocked", "http://a.com/x.png"));
    }

    #[test]
    fn a_message_gets_its_arguments_where_it_names_them() {
        let text = |args: Value| message(args.as_array().unwrap());
        assert_eq!(
            text(json!([{ "value": "%cHi %s, %d%% done" }, { "value": "color:red" }, { "value": "Ada" }, { "value": 5 }, { "value": "x" }])),
            "Hi Ada, 5% done x"
        );
        assert_eq!(text(json!([{ "value": "100% sure %s" }])), "100% sure %s", "nothing to put in");
        assert_eq!(text(json!([{ "type": "object", "description": "Object" }, { "type": "undefined" }])), "Object undefined");
    }

    #[test]
    fn equal_entries_are_counted_and_files_we_refused_are_left_out() {
        let log = |level: &str, text: &str| ev("Log.entryAdded", json!({ "entry": { "level": level, "text": text, "url": "https://a.com/b.js" } }));
        let found = entries(&[log("info", "b"), log("error", "a"), log("info", "b"), log("error", "Failed: net::ERR_BLOCKED_BY_CLIENT")]);
        let short: Vec<_> = found.iter().map(|e| (e.level.as_str(), e.text.as_str(), e.count)).collect();
        assert_eq!(short, [("error", "a", 1), ("info", "b", 2)]);
    }
}
