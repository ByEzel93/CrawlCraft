//! Spelling & Grammar: the settings, the text of a page that's checked, and what a check found.
//! The check itself is in the engine, which reads the dictionaries.

use std::collections::{BTreeMap, HashMap};
use std::ops::Range;

use serde::{Deserialize, Serialize};

use crate::config::ContentArea;
use crate::dom::Dom;
use crate::html::collapse;
use crate::markdown::{LINES, PARAGRAPHS, SKIPPED, STRUCTURES};

/// Most errors kept for each [`Section`] of a page.
pub const MAX_ERRORS: usize = 400;
/// The text shown on each side of an error, in characters.
const CONTEXT: usize = 40;
/// Elements that hold code, not prose.
const CODE: &[&str] = &["code", "kbd", "samp", "var", "tt"];

/// Configuration › Content › Spelling & Grammar.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SpellingConfig {
    pub spelling: bool,
    pub grammar: bool,
    /// Check a page in the language its `lang` names, and in [`language`](Self::language) only when it names none.
    pub auto: bool,
    /// A lowercase language tag (`en-us`).
    pub language: String,
    /// Words and phrases accepted during this configuration's crawls, by language (`en`).
    pub ignored: BTreeMap<String, Vec<String>>,
    /// Grammar rules switched off, by language, named as [`rule_of`] does.
    pub rules_off: BTreeMap<String, Vec<String>>,
}

impl Default for SpellingConfig {
    fn default() -> Self {
        SpellingConfig { spelling: false, grammar: false, auto: true, language: "en-us".into(), ignored: BTreeMap::new(), rules_off: BTreeMap::new() }
    }
}

impl SpellingConfig {
    pub fn on(&self) -> bool {
        self.spelling || self.grammar
    }

    /// The language tag to check a page in, from the `lang` it has. A page that says only `en` is
    /// taken for the chosen kind of English.
    pub fn language_for(&self, page: Option<&str>) -> String {
        let page = page.map(normal_tag).filter(|t| self.auto && is_tag(t));
        match page {
            Some(t) if t != primary(&self.language) => t,
            _ => self.language.clone(),
        }
    }
}

/// The language of a tag, without its region: `en` of `en-GB`.
pub fn primary(tag: &str) -> &str {
    tag.split(['-', '_']).next().unwrap_or_default()
}

/// A language tag as it's kept: `en-gb` for `en_GB`.
pub fn normal_tag(tag: &str) -> String {
    tag.trim().replace('_', "-").to_ascii_lowercase()
}

/// Whether this names a language: `x-none`, `und` and the like don't, nor does `english`.
pub fn is_tag(tag: &str) -> bool {
    let p = primary(tag);
    (2..=3).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_lowercase()) && !matches!(p, "und" | "zxx" | "mul" | "mis")
}

/// Words and phrases the spelling check accepts: case counts, except that one in lower case is
/// also accepted with a capital first letter.
#[derive(Clone, Debug, Default)]
pub struct Accepted {
    /// Every word of a phrase, by its first.
    phrases: HashMap<String, Vec<Vec<String>>>,
}

impl Accepted {
    pub fn new<'a>(entries: impl IntoIterator<Item = &'a str>) -> Accepted {
        let mut all = Accepted::default();
        entries.into_iter().for_each(|e| all.add(e));
        all
    }

    pub fn add(&mut self, entry: &str) {
        let words: Vec<String> = words(entry).map(|r| plain(&entry[r])).collect();
        if let Some(first) = words.first() {
            self.phrases.entry(first.to_lowercase()).or_default().push(words);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.phrases.is_empty()
    }

    /// The parts of `text` that are accepted.
    pub fn spans(&self, text: &str) -> Vec<Range<usize>> {
        if self.is_empty() {
            return Vec::new();
        }
        let found: Vec<(Range<usize>, String)> = words(text).map(|r| (r.clone(), plain(&text[r]))).collect();
        let mut spans = Vec::new();
        for (i, (at, first)) in found.iter().enumerate() {
            // `Wikipedia's` and `l'Arabica` are the accepted word too.
            let parts = first.split_once('\'').map(|(a, b)| [a, b]).into_iter().flatten();
            for phrase in std::iter::once(first.as_str()).chain(parts).filter_map(|w| self.phrases.get(&w.to_lowercase())).flatten() {
                let here = found.get(i..i + phrase.len()).unwrap_or_default();
                if !here.is_empty() && here.iter().zip(phrase).enumerate().all(|(n, ((_, w), p))| same(w, p, n == 0)) {
                    spans.push(at.start..here.last().map_or(at.end, |l| l.0.end));
                }
            }
        }
        spans
    }
}

/// Words, with the dots and dashes inside them apart: a name like `Node.js` is a phrase of two.
fn words(text: &str) -> impl Iterator<Item = Range<usize>> + '_ {
    let word = |c: char| c.is_alphanumeric() || matches!(c, '\'' | '’');
    let mut from = 0;
    std::iter::from_fn(move || {
        let start = from + text.get(from..)?.find(word)?;
        let end = text[start..].find(|c| !word(c)).map_or(text.len(), |n| start + n);
        from = end;
        Some(start..end)
    })
}

fn plain(word: &str) -> String {
    word.replace('’', "'")
}

fn same(word: &str, accepted: &str, first: bool) -> bool {
    let capitalised = || {
        let mut c = accepted.chars();
        c.next().map(|f| f.to_uppercase().chain(c).collect::<String>())
    };
    let is = |w: &str| w == accepted || (first && !accepted.contains(char::is_uppercase) && capitalised().as_deref() == Some(w));
    is(word) || word.split_once('\'').is_some_and(|(a, b)| is(a) || is(b))
}

/// Which part of a page an error is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Section {
    Body,
    Title,
    MetaDescription,
}

impl Section {
    pub const ALL: [Section; 3] = [Section::Body, Section::Title, Section::MetaDescription];

    pub fn label(self) -> &'static str {
        match self {
            Section::Body => "Page Body",
            Section::Title => "Page Title",
            Section::MetaDescription => "Meta Description",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ErrorKind {
    Spelling,
    Grammar,
}

impl ErrorKind {
    pub fn label(self) -> &'static str {
        match self {
            ErrorKind::Spelling => "Spelling",
            ErrorKind::Grammar => "Grammar",
        }
    }

    /// The name of its filter and column.
    pub fn errors(self) -> &'static str {
        match self {
            ErrorKind::Spelling => "Spelling Errors",
            ErrorKind::Grammar => "Grammar Errors",
        }
    }
}

/// A spelling or grammar error, with the text around it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LanguageError {
    pub kind: ErrorKind,
    pub section: Section,
    pub text: String,
    pub before: String,
    pub after: String,
    /// What's wrong, in the language of the page; empty for a spelling error.
    pub detail: String,
    /// Corrections of a grammar error; those of a spelling error are looked up when they're shown.
    pub suggestions: Vec<String>,
}

impl LanguageError {
    /// An error at `at` in `text`.
    pub fn new(kind: ErrorKind, section: Section, text: &str, at: Range<usize>, detail: String, suggestions: Vec<String>) -> LanguageError {
        let (before, after) = (text.get(..at.start).unwrap_or_default(), text.get(at.end..).unwrap_or_default());
        let from = before.char_indices().rev().nth(CONTEXT - 1).map_or(0, |(i, _)| i);
        // Not from the middle of a word.
        let from = if from == 0 { 0 } else { before[from..].find(' ').map_or(from, |i| from + i + 1) };
        let to = after.char_indices().nth(CONTEXT).map_or(after.len(), |(i, _)| i);
        let to = if to == after.len() { to } else { after[..to].rfind(' ').unwrap_or(to) };
        LanguageError {
            kind,
            section,
            text: text.get(at).unwrap_or_default().to_string(),
            before: before[from..].to_string(),
            after: after[..to].to_string(),
            detail,
            suggestions,
        }
    }

    pub fn in_context(&self) -> String {
        format!("{}{}{}", self.before, self.text, self.after)
    }
}

/// What a check of one page found.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageErrors {
    /// The language it was checked in.
    pub language: String,
    /// Its spelling couldn't be checked: there's no dictionary for the language here.
    pub no_dictionary: bool,
    pub errors: Vec<LanguageError>,
}

impl PageErrors {
    pub fn count(&self, kind: ErrorKind) -> usize {
        self.errors.iter().filter(|e| e.kind == kind).count()
    }
}

/// The rule behind a grammar message: the message without the words it quotes.
pub fn rule_of(detail: &str) -> String {
    let mut out = String::new();
    let mut closing = None;
    for c in detail.chars() {
        match closing {
            Some(end) if c == end => closing = None,
            Some(_) => {}
            None => {
                closing = match c {
                    '"' => Some('"'),
                    '“' => Some('”'),
                    '„' => Some('“'),
                    '\'' if out.is_empty() || out.ends_with(' ') => Some('\''),
                    '«' => Some('»'),
                    _ => None,
                };
                if closing.is_some() {
                    out.push('…');
                } else {
                    out.push(c);
                }
            }
        }
    }
    let rule = collapse(&out);
    rule.strip_suffix(": …").map(str::to_string).unwrap_or(rule)
}

/// A run of text to check.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Paragraph {
    pub text: String,
    /// Parts of it that are there to be read past: code, names not to translate, other languages.
    pub skip: Vec<Range<usize>>,
}

impl Paragraph {
    pub fn plain(text: &str) -> Paragraph {
        Paragraph { text: collapse(text), skip: Vec::new() }
    }

    fn push(&mut self, text: &str, skipped: bool) {
        let start = self.text.len();
        for c in text.chars().filter(|c| !matches!(c, '\u{ad}' | '\u{200b}')) {
            // White space as a browser shows it: one space, none at the start of a line.
            if !c.is_whitespace() {
                self.text.push(c);
            } else if !self.text.is_empty() && !self.text.ends_with(' ') {
                self.text.push(' ');
            }
        }
        if skipped && self.text.len() > start {
            self.skip.push(start..self.text.len());
        }
    }
}

enum Step {
    Enter(usize, bool),
    /// The end of a block, or of a line in it.
    Break,
    EndIncluded,
}

/// The text of a page's [cleaned](ContentArea::cleaned) content area, a paragraph a line.
pub fn plain_text(html: &str, area: &ContentArea) -> String {
    plain_text_of(&Dom::parse(html), area)
}

/// [`plain_text`] of a page already read.
pub fn plain_text_of(dom: &Dom, area: &ContentArea) -> String {
    paragraphs_of(dom, area, "").iter().map(|p| p.text.trim()).filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n")
}

/// The text of a PDF in paragraphs. A PDF only has lines, so one that doesn't end a sentence goes on
/// in the next, and a word divided at the end of a line is put together.
pub fn pdf_paragraphs(text: &str) -> Vec<Paragraph> {
    let mut out: Vec<String> = Vec::new();
    let mut ended = true;
    for line in text.lines().map(str::trim) {
        let divided = |s: &str| s.strip_suffix('-').is_some_and(|w| w.ends_with(char::is_alphabetic)) && line.starts_with(char::is_lowercase);
        match out.last_mut().filter(|_| !ended && !line.is_empty()) {
            Some(last) if divided(last) => {
                last.pop();
                last.push_str(line);
            }
            Some(last) => {
                last.push(' ');
                last.push_str(line);
            }
            None if line.is_empty() => {}
            None => out.push(line.to_string()),
        }
        ended = line.is_empty() || line.ends_with(['.', '!', '?', ':', '…', '。']);
    }
    out.iter().map(|p| Paragraph::plain(p)).collect()
}

/// The text of a page's [cleaned](ContentArea::cleaned) content area in paragraphs, as written in
/// `language`.
pub fn paragraphs(html: &str, area: &ContentArea, language: &str) -> Vec<Paragraph> {
    paragraphs_of(&Dom::parse(html), area, language)
}

fn paragraphs_of(dom: &Dom, area: &ContentArea, language: &str) -> Vec<Paragraph> {
    let mut out = Vec::new();
    let mut now = Paragraph::default();
    let mut included = usize::from(area.include.is_empty());
    let mut steps = vec![Step::Enter(0, false)];
    while let Some(step) = steps.pop() {
        let (n, mut skipped) = match step {
            Step::Enter(n, skipped) => (n, skipped),
            Step::Break => {
                out.push(std::mem::take(&mut now));
                continue;
            }
            Step::EndIncluded => {
                included -= 1;
                continue;
            }
        };
        let node = dom.node(n);
        let tag = node.tag.as_str();
        if n != 0 && tag.is_empty() {
            if included > 0 {
                now.push(&node.text, skipped);
            }
            continue;
        }
        let (class, id) = (dom.attr(n, "class"), dom.attr(n, "id"));
        if SKIPPED.contains(&tag) || tag == "pre" || area.leaves_out(tag, class, id, dom.attr(n, "hidden").is_some()) {
            continue;
        }
        if tag == "img"
            && area.alt_text
            && included > 0
            && let Some(alt) = dom.attr(n, "alt")
        {
            // Its own paragraph: the text around it reads on without it.
            let around = std::mem::take(&mut now);
            now.push(alt, skipped);
            out.push(std::mem::replace(&mut now, around));
        }
        if tag == "br" {
            out.push(std::mem::take(&mut now));
            continue;
        }
        if !area.include.is_empty() && area.include.picks(tag, class, id) {
            included += 1;
            steps.push(Step::EndIncluded);
        }
        skipped |= CODE.contains(&tag)
            || dom.attr(n, "translate").is_some_and(|t| t.trim().eq_ignore_ascii_case("no"))
            || (tag != "html" && dom.attr(n, "lang").is_some_and(|l| primary(&normal_tag(l)) != primary(language)));
        if PARAGRAPHS.contains(&tag) || STRUCTURES.contains(&tag) || LINES.contains(&tag) || matches!(tag, "li" | "td" | "th" | "body") {
            out.push(std::mem::take(&mut now));
            steps.push(Step::Break);
        }
        let is_link = |c: Option<&usize>| c.is_some_and(|&c| dom.node(c).tag == "a");
        for (i, &c) in node.children.iter().enumerate().rev() {
            steps.push(Step::Enter(c, skipped));
            if is_link(Some(&c)) && is_link(i.checked_sub(1).and_then(|b| node.children.get(b))) {
                // Links side by side are apart on the screen, whatever the HTML says.
                steps.push(Step::Break);
            }
        }
    }
    out.push(now);
    out.retain(|p| !p.text.trim().is_empty());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_is_read_in_paragraphs_without_its_code() {
        let html = "<html lang=en><body><nav>Menu</nav><h1>A  title</h1><div>One<p>Two <b>bo</b>ld, <code>fn main</code>.</p>three<br>four</div>\
            <pre>let x</pre><a>Go</a><a>on</a><ul><li>Five<li><span lang=tr>Altı</span> six</ul></body></html>";
        let p = paragraphs(html, &ContentArea::default().cleaned(), "en-us");
        let text: Vec<&str> = p.iter().map(|p| p.text.trim()).collect();
        assert_eq!(text, ["A title", "One", "Two bold, fn main.", "three", "four", "Go", "on", "Five", "Altı six"]);
        let skipped = |p: &Paragraph| p.skip.iter().map(|r| p.text[r.clone()].to_string()).collect::<Vec<_>>();
        assert_eq!((skipped(&p[2]), skipped(&p[8])), (vec!["fn main".to_string()], vec!["Altı".to_string()]));
    }

    #[test]
    fn hidden_and_alt_text_are_read_as_the_content_area_says() {
        let html = "<body>Red <img alt='A shoe' src=a> shoes<p hidden>Closed tab</p></body>";
        let area = |alt_text, hidden| ContentArea { alt_text, hidden, ..ContentArea::default() };
        assert_eq!(plain_text(html, &ContentArea::default()), "Red shoes\nClosed tab");
        assert_eq!(plain_text(html, &area(true, false)), "A shoe\nRed shoes");
    }

    #[test]
    fn accepted_words_mind_their_case_and_phrases_are_whole() {
        let a = Accepted::new(["crawlcraft", "PageRank", "Node.js", "foo bar"]);
        let found = |t: &str| a.spans(t).into_iter().map(|r| t[r].to_string()).collect::<Vec<_>>();
        assert_eq!(found("Crawlcraft, crawlcraft and CRAWLCRAFT"), ["Crawlcraft", "crawlcraft"]);
        assert_eq!(found("PageRank isn't Pagerank"), ["PageRank"]);
        assert_eq!(found("PageRank's and l’crawlcraft, not PageRanks"), ["PageRank's", "l’crawlcraft"]);
        assert_eq!(found("A Node.js server; a foo, a Foo bar"), ["Node.js", "Foo bar"]);
    }

    #[test]
    fn a_page_is_checked_in_its_own_language() {
        let mut c = SpellingConfig { language: "en-gb".into(), ..SpellingConfig::default() };
        let of = |c: &SpellingConfig| [Some("tr_TR"), Some("en"), Some("EN-us"), Some("english"), None].map(|l| c.language_for(l));
        assert_eq!(of(&c), ["tr-tr", "en-gb", "en-us", "en-gb", "en-gb"]);
        c.auto = false;
        assert!(of(&c).iter().all(|l| l == "en-gb"));
    }

    #[test]
    fn a_rule_is_the_same_whatever_words_it_found() {
        assert_eq!(rule_of("Repeated word: \"the\""), rule_of("Repeated word: \"a\""));
        assert_eq!(rule_of("'ve' bağlacından önce virgül konulmaz"), rule_of("'veya' bağlacından önce virgül konulmaz"));
        assert_ne!(rule_of("Use \"a\" before a consonant sound"), rule_of("Use \"an\" before a vowel sound"));
    }
}
