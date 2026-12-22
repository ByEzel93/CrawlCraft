//! Custom JavaScript: the person's own scripts, run in the browser on each crawled page. This module
//! holds their settings, the script the browser is given and the reading of what it answers; the
//! engine runs them.

use std::collections::HashSet;
use std::path::PathBuf;

use crate::presets::Preset;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::json::Field;

/// What a snippet is for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SnippetKind {
    /// Its result is the page's value in the Custom JavaScript tab.
    #[default]
    Extraction,
    /// It changes the page (scrolls, clicks) before the page is read.
    Action,
}

impl SnippetKind {
    pub const ALL: [SnippetKind; 2] = [SnippetKind::Extraction, SnippetKind::Action];

    pub fn label(self) -> &'static str {
        match self {
            SnippetKind::Extraction => "Extraction",
            SnippetKind::Action => "Action",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Snippet {
    pub name: String,
    pub kind: SnippetKind,
    /// The body of a plain function: `return` gives the result, which may be a promise.
    pub code: String,
    /// Actions only: seconds the page gets before it's read.
    pub wait_secs: u16,
    /// The content types it runs on, one a line; blank for all.
    pub content_types: String,
}

impl Default for Snippet {
    fn default() -> Snippet {
        Snippet { name: String::new(), kind: SnippetKind::Extraction, code: String::new(), wait_secs: 1, content_types: "text/html".into() }
    }
}

/// Most snippets in a configuration, and the longest an action is waited for.
pub const MAX_SNIPPETS: usize = 100;
pub const MAX_WAIT_SECS: u16 = 300;
/// Most values kept of one snippet on one page, and the longest of them in characters.
const MAX_VALUES: usize = 100;
const MAX_TEXT: usize = 32_000;

impl Snippet {
    /// Whether it runs on a URL that answered with this Content-Type header. PDFs run none: the
    /// browser shows them in a viewer of its own.
    pub fn runs_on(&self, content_type: &str) -> bool {
        let plain = |t: &str| t.split(';').next().unwrap_or_default().trim().to_ascii_lowercase();
        let own = plain(content_type);
        let mut listed = self.content_types.lines().map(plain).filter(|t| !t.is_empty()).peekable();
        own != "application/pdf" && (listed.peek().is_none() || listed.any(|t| t == own))
    }
}

/// The first snippet that can't be used, by position, and why.
pub fn problem(list: &[Snippet]) -> Option<(usize, &'static str)> {
    if list.len() > MAX_SNIPPETS {
        return Some((MAX_SNIPPETS, "At most 100 snippets can be used."));
    }
    let mut names = HashSet::new();
    list.iter().enumerate().find_map(|(i, s)| {
        let name = s.name.trim();
        if name.is_empty() {
            Some((i, "A snippet needs a name."))
        } else if !names.insert(name) {
            Some((i, "Another snippet has the same name."))
        } else if s.code.trim().is_empty() {
            Some((i, "The snippet has no JavaScript yet."))
        } else {
            None
        }
    })
}

/// What a snippet's run on one page came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Values(Vec<String>),
    Failed(String),
    /// Write `text` to a file called `name`, or add it to the end.
    Save {
        name: String,
        text: String,
        append: bool,
    },
    Download(Vec<String>),
}

/// What's kept of it: the values, and what went wrong.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SnippetResult {
    pub values: Vec<String>,
    pub error: Option<String>,
}

impl SnippetResult {
    pub fn is_empty(&self) -> bool {
        self.values.is_empty() && self.error.is_none()
    }
}

/// The key that marks an answer of one of the `crawl` functions.
const ASKS: &str = "__crawlcraft";

/// What comes before a snippet's own first line.
const BEFORE: &str = r#"(() => {
const crawl = {
  error: (message) => ({ __crawlcraft: 'error', message: String(message) }),
  save: (name, text, append = false) => ({ __crawlcraft: 'save', name: String(name), text: String(text), append: !!append }),
  download: (urls) => ({ __crawlcraft: 'download', urls: [].concat(urls).map(String) }),
  load: (src) => new Promise((done, fail) => {
    const s = document.createElement('script');
    s.onload = () => done();
    s.onerror = () => fail(new Error('This script could not be loaded: ' + src));
    s.src = src;
    document.head.appendChild(s);
  }),
};
return (function () {
"#;

/// The script that runs `code` in a page.
pub fn script(code: &str) -> String {
    format!("{BEFORE}{code}\n}})();\n}})()")
}

/// Reads the browser's answer to `Runtime.evaluate` for an extraction that runs `code`.
pub fn read(answer: &Value, code: &str) -> Outcome {
    if let Some(e) = failure(answer, code) {
        return Outcome::Failed(e);
    }
    let result = &answer["result"];
    let value = result.field("value");
    if result.field("type").as_str() == Some("undefined") {
        return Outcome::Failed("The snippet gave no result; end it with `return`.".into());
    }
    let text = |k: &str| value[k].as_str().unwrap_or_default().to_string();
    match value[ASKS].as_str() {
        Some("error") => Outcome::Failed(short(&text("message"))),
        Some("save") => Outcome::Save { name: text("name"), text: text("text"), append: value["append"] == true },
        Some("download") => Outcome::Download(value["urls"].as_array().into_iter().flatten().filter_map(|u| u.as_str().map(str::to_string)).collect()),
        _ => Outcome::Values(values(value)),
    }
}

/// Why `code` couldn't run or stopped, with its line when it's known. A promise that fails is reported
/// at the wrapper's end, which says nothing about the line.
pub fn failure(answer: &Value, code: &str) -> Option<String> {
    let d = answer.get("exceptionDetails")?;
    let thrown = &d["exception"];
    let text = thrown["description"].as_str().or_else(|| thrown["value"].as_str()).or_else(|| d["text"].as_str()).unwrap_or("Unknown error");
    // The stack after the message names our wrapper's lines, not the snippet's.
    let message = text.lines().filter(|l| !l.trim_start().starts_with("at ")).collect::<Vec<_>>().join(" ");
    let before = BEFORE.lines().count() as u64;
    let line = d["lineNumber"].as_u64().and_then(|l| (l + 1).checked_sub(before)).filter(|l| (1..=code.lines().count() as u64).contains(l));
    Some(short(&line.map_or(message.clone(), |l| format!("{message} (line {l})"))))
}

/// A result's values: each item of a list, or the result itself. Nothing (`null`) is no value.
fn values(v: &Value) -> Vec<String> {
    let one = |v: &Value| match v {
        Value::Null => None,
        Value::String(s) => Some(short(s)),
        v => Some(short(&v.to_string())),
    };
    match v {
        Value::Array(list) => list.iter().take(MAX_VALUES).map(|v| one(v).unwrap_or_default()).collect(),
        v => one(v).into_iter().collect(),
    }
}

fn short(s: &str) -> String {
    s.chars().take(MAX_TEXT).collect()
}

/// Where a file a snippet names is saved, under the folder chosen for them: always in a folder of its
/// own, with each part made safe, so a page that meddles with a snippet can't write elsewhere.
pub fn file_path(name: &str) -> Option<PathBuf> {
    let parts: Vec<String> = name.split(['/', '\\']).map(|p| crate::archive::clean(p.trim())).filter(|p| !p.chars().all(|c| c == '.')).collect();
    (!parts.is_empty()).then(|| std::iter::once(FOLDER.to_string()).chain(parts).collect())
}

/// The folder snippets' files go in, inside the chosen one.
pub const FOLDER: &str = "crawlcraft-snippets";

/// The snippets of the library the program comes with, with English names and comments.
pub fn system_presets() -> Vec<Preset<Snippet>> {
    let preset = |(name, comments, kind, wait_secs, code): (&str, &str, SnippetKind, u16, &str)| Preset {
        name: name.into(),
        comments: comments.into(),
        item: Snippet { name: name.into(), kind, wait_secs, code: code.into(), ..Snippet::default() },
    };
    [
        ("Scroll to the End", "Loads what a page adds while it is scrolled", SnippetKind::Action, 6, "let left = 10;\nconst timer = setInterval(() => {\n  window.scrollTo(0, document.documentElement.scrollHeight);\n  if (--left === 0) clearInterval(timer);\n}, 500);"),
        ("Open Closed Sections", "Opens accordions and menus, so their links are in the page", SnippetKind::Action, 2, "for (const d of document.querySelectorAll('details:not([open])')) d.open = true;\nfor (const b of document.querySelectorAll('button[aria-expanded=\"false\"]')) b.click();"),
        ("Agree to Cookies", "Presses the button of a cookie notice that covers the page", SnippetKind::Action, 2, "// Add the words your site's button starts with.\nconst agree = /^(i )?(accept|agree|allow|got it|ok|kabul|akzeptieren|accepter|aceptar|accetta)/i;\nfor (const box of document.querySelectorAll('[id*=\"cookie\" i], [class*=\"cookie\" i], [id*=\"consent\" i], [class*=\"consent\" i]')) {\n  const button = [box, ...box.querySelectorAll('button, [role=\"button\"]')].find((b) => b.matches('button, [role=\"button\"]') && agree.test(b.innerText.trim()));\n  if (button) {\n    button.click();\n    break;\n  }\n}"),
        ("Point at the Menus", "For menus that add their links only when the pointer is over them", SnippetKind::Action, 2, "for (const el of document.querySelectorAll('header *, nav *')) {\n  for (const type of ['mouseenter', 'mouseover']) el.dispatchEvent(new MouseEvent(type, { bubbles: type === 'mouseover' }));\n}"),
        ("Links on the Page", "How many links the rendered page has", SnippetKind::Extraction, 1, "return document.querySelectorAll('a[href]').length;"),
        ("Most Used Words", "The 20 words of four letters or more the page uses most, with how often", SnippetKind::Extraction, 1, "const count = new Map();\nfor (const word of document.body.innerText.toLowerCase().match(/\\p{L}{4,}/gu) || []) count.set(word, (count.get(word) || 0) + 1);\nreturn [...count].sort((a, b) => b[1] - a[1]).slice(0, 20).map(([word, n]) => word + ': ' + n);"),
        ("Fonts Used", "The first font of every text on the page", SnippetKind::Extraction, 1, "const fonts = new Set();\nfor (const el of document.querySelectorAll('body *')) {\n  if (el.innerText) fonts.add(getComputedStyle(el).fontFamily.split(',')[0].replace(/[\"']/g, ''));\n}\nreturn [...fonts].sort();"),
        ("Data Layer", "The events a tag manager was given", SnippetKind::Extraction, 1, "return (window.dataLayer || []).map((e) => JSON.stringify(e));"),
        ("Save the Page's Text", "One text file for each page, in the folder chosen for files", SnippetKind::Extraction, 1, "const name = location.pathname.replace(/\\W+/g, '-').replace(/^-|-$/g, '') || 'home';\nreturn crawl.save(name + '.txt', document.body.innerText);"),
        ("Save the Page's Images", "The page's images, in the folder chosen for files", SnippetKind::Extraction, 1, "const urls = [...document.images].map((i) => i.currentSrc || i.src).filter((u) => u.startsWith('http'));\nreturn crawl.download([...new Set(urls)]);"),
    ]
    .map(preset)
    .to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_snippet_runs_on_the_content_types_it_lists() {
        let s = |types: &str| Snippet { content_types: types.into(), ..Snippet::default() };
        assert!(s("text/html").runs_on("Text/HTML; charset=utf-8"));
        assert!(!s("text/html").runs_on("image/png") && !s("image").runs_on("image/png"));
        assert!(s("image/gif\nimage/png").runs_on("image/png"));
        assert!(s("\n").runs_on("font/woff2") && !s("").runs_on("application/pdf"));
    }

    #[test]
    fn results_are_read_by_what_they_are() {
        let of = |v: Value| read(&json!({"result": {"type": "object", "value": v}}), "");
        assert_eq!(of(json!("a")), Outcome::Values(vec!["a".into()]));
        assert_eq!(of(json!([1, "b", null])), Outcome::Values(vec!["1".into(), "b".into(), String::new()]));
        assert_eq!(of(json!({"k": true})), Outcome::Values(vec![r#"{"k":true}"#.into()]));
        assert_eq!(of(Value::Null), Outcome::Values(Vec::new()));
        assert!(matches!(of(json!({"__crawlcraft": "error", "message": "no"})), Outcome::Failed(e) if e == "no"));
        assert!(matches!(read(&json!({"result": {"type": "undefined"}}), ""), Outcome::Failed(_)));
        assert!(matches!(of(json!(vec![0; 5000])), Outcome::Values(v) if v.len() <= MAX_VALUES));
    }

    #[test]
    fn an_error_names_the_snippets_own_line() {
        let code = "one\ntwo";
        let own = script(code).lines().position(|l| l == "two").expect("in the script");
        let at = |line: usize| {
            failure(&json!({"exceptionDetails": {"lineNumber": line, "exception": {"description": "TypeError: x\n    at <anonymous>:17:3"}}}), code)
        };
        assert_eq!(at(own).as_deref(), Some("TypeError: x (line 2)"));
        assert_eq!(at(own + 1).as_deref(), Some("TypeError: x"), "not a line of the snippet");
        assert_eq!(at(0).as_deref(), Some("TypeError: x"));
    }

    #[test]
    fn files_stay_in_the_snippets_folder() {
        for name in ["a.txt", "../../a.txt", "/etc/a.txt", "C:\\x\\..\\a.txt", "sub/./a.txt"] {
            let p = file_path(name).expect("a name");
            assert!(p.starts_with(FOLDER) && p.ends_with("a.txt"), "{name}: {p:?}");
            assert!(p.components().all(|c| matches!(c, std::path::Component::Normal(_))), "{name}: {p:?}");
        }
        assert_eq!(file_path("../.."), None);
        assert_eq!(file_path(""), None);
    }
}
