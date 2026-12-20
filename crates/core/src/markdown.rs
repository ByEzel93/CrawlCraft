//! A page's content as Markdown (CommonMark, with GitHub's tables), for notes, search indexes and
//! AI tools. Only what the content area holds is written.

use url::Url;

use crate::config::{ContentArea, MarkdownExport};
use crate::dom::Dom;

/// Elements with nothing to read in them.
pub(crate) const SKIPPED: &[&str] = &[
    "script", "style", "noscript", "template", "head", "title", "iframe", "object", "svg", "math", "canvas", "audio", "video", "button", "input", "select",
    "textarea", "datalist",
];
/// Elements a Markdown line can't hold: a table with one inside is there for its layout.
pub(crate) const STRUCTURES: &[&str] = &["h1", "h2", "h3", "h4", "h5", "h6", "ul", "ol", "dl", "table", "pre", "blockquote", "hr"];
/// Elements that begin a new paragraph.
pub(crate) const PARAGRAPHS: &[&str] = &[
    "p",
    "div",
    "section",
    "article",
    "main",
    "header",
    "footer",
    "nav",
    "aside",
    "address",
    "fieldset",
    "form",
    "figure",
    "figcaption",
    "details",
    "summary",
    "caption",
];
/// Elements that begin a new line.
pub(crate) const LINES: &[&str] = &["dt", "dd", "tr"];

/// How many lists, quotes and headings can stand inside each other; deeper ones are written as
/// plain blocks. Each adds to the start of every line in it, so a page could otherwise grow a
/// thousandfold.
const NESTED: usize = 16;

/// The page as Markdown, after a front matter block with its title and address. `area` is the
/// [cleaned](ContentArea::cleaned) content area; addresses are resolved against `base`. `None`
/// when the area holds no content.
pub fn page(html: &str, title: &str, address: &str, base: &Url, area: &ContentArea, options: &MarkdownExport) -> Option<String> {
    let dom = Dom::parse(html);
    let mut holds = vec![Holds::default(); dom.nodes.len()];
    // Children come after their parents, so going backwards each is settled before it's passed on.
    for i in (1..dom.nodes.len()).rev() {
        let tag = dom.node(i).tag.as_str();
        let own = holds.get(i).copied().unwrap_or_default();
        let structure = STRUCTURES.contains(&tag);
        let Some(parent) = holds.get_mut(dom.node(i).parent) else { continue };
        parent.blocks |= own.blocks || structure || tag == "li" || PARAGRAPHS.contains(&tag) || LINES.contains(&tag);
        parent.structures |= own.structures || structure;
    }
    let body = Converter { dom: &dom, base, area, options, holds: &holds }.convert(0, false);
    // A JSON string is a YAML one too.
    let quoted = |s: &str| serde_json::Value::from(s).to_string();
    (!body.is_empty()).then(|| format!("---\ntitle: {}\nurl: {}\n---\n\n{body}\n", quoted(title), quoted(address)))
}

/// What an element has somewhere inside it.
#[derive(Clone, Copy, Default)]
struct Holds {
    /// An element that isn't part of a line.
    blocks: bool,
    /// One of the [`STRUCTURES`].
    structures: bool,
}

struct Converter<'a> {
    dom: &'a Dom,
    base: &'a Url,
    area: &'a ContentArea,
    options: &'a MarkdownExport,
    holds: &'a [Holds],
}

/// What's left to do: go into a node, or finish something begun.
enum Step {
    Enter(usize),
    /// The end of a block, with the lines to leave after it.
    EndBlock(u8),
    /// The end of a list item, quote or heading.
    EndPrefix(u8),
    EndList,
    EndMark(String),
    EndIncluded,
    /// The address of a link around blocks, written after them.
    Address(String),
}

impl Converter<'_> {
    /// What element `n` has inside it; nothing for an id the table doesn't hold.
    fn held(&self, n: usize) -> Holds {
        self.holds.get(n).copied().unwrap_or_default()
    }

    /// Writes what's under `root`: as blocks, or on a single line (a table's cell).
    fn convert(&self, root: usize, one_line: bool) -> String {
        let mut w = Writer { one_line, ..Writer::default() };
        // How many open elements the content area includes. A cell is inside one already.
        let mut included = usize::from(one_line || self.area.include.is_empty());
        // The open lists: the next item's number, for a numbered one.
        let mut lists: Vec<Option<u64>> = Vec::new();
        let mut steps: Vec<Step> = self.children(root);
        while let Some(step) = steps.pop() {
            let n = match step {
                Step::Enter(n) => n,
                Step::EndBlock(lines) => {
                    w.block(lines);
                    continue;
                }
                Step::EndPrefix(lines) => {
                    w.prefixes.pop();
                    w.block(lines);
                    continue;
                }
                Step::EndList => {
                    lists.pop();
                    w.block(if lists.is_empty() { 2 } else { 1 });
                    continue;
                }
                Step::EndMark(end) => {
                    w.close(&end);
                    continue;
                }
                Step::EndIncluded => {
                    included -= 1;
                    continue;
                }
                Step::Address(url) => {
                    w.block(2);
                    w.put(&format!("<{url}>"));
                    w.block(2);
                    continue;
                }
            };
            let node = self.dom.node(n);
            let tag = node.tag.as_str();
            if tag.is_empty() {
                if included > 0 {
                    w.text(&node.text);
                }
                continue;
            }
            let (class, id) = (self.dom.attr(n, "class"), self.dom.attr(n, "id"));
            if SKIPPED.contains(&tag) || self.leaves_out(n) {
                continue;
            }
            if !self.area.include.is_empty() && self.area.include.picks(tag, class, id) {
                included += 1;
                steps.push(Step::EndIncluded);
            }
            let whole = included > 0;
            match tag {
                "br" => w.line_break(),
                "hr" if whole && !one_line => {
                    w.block(2);
                    w.put("---");
                    w.block(2);
                }
                "img" if whole => self.image(n, &mut w),
                "code" | "kbd" | "samp" if whole && !self.held(n).blocks => w.code(&crate::html::collapse(&self.raw_text(n))),
                "pre" if whole && !one_line => w.fence(&self.language(n), &self.raw_text(n)),
                "table" if whole && !one_line && self.options.tables && !self.held(n).structures => self.table(n, &mut w),
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6" if !one_line => {
                    w.block(2);
                    let level = tag.strip_prefix('h').and_then(|digits| digits.parse::<usize>().ok()).unwrap_or(1);
                    steps.push(if w.nest(Prefix { first: format!("{} ", "#".repeat(level)), rest: String::new(), used: false, heading: true }) {
                        Step::EndPrefix(2)
                    } else {
                        Step::EndBlock(2)
                    });
                    steps.extend(self.children(n));
                }
                "blockquote" if !one_line => {
                    w.block(2);
                    steps.push(if w.nest(Prefix { first: "> ".into(), rest: "> ".into(), used: false, heading: false }) {
                        Step::EndPrefix(2)
                    } else {
                        Step::EndBlock(2)
                    });
                    steps.extend(self.children(n));
                }
                "ul" | "ol" | "menu" if !one_line => {
                    w.block(if lists.is_empty() { 2 } else { 1 });
                    lists.push((tag == "ol").then(|| self.dom.attr(n, "start").and_then(|s| s.trim().parse().ok()).filter(|n| *n < 100_000_000).unwrap_or(1)));
                    steps.push(Step::EndList);
                    steps.extend(self.children(n));
                }
                "li" if !one_line => self.list_item(n, &mut lists, &mut w, &mut steps),
                "a" => self.link_open(n, whole, one_line, &mut w, &mut steps),
                "b" | "strong" | "i" | "em" | "del" | "s" | "strike" | "sup" | "sub" => self.emphasis(n, tag, &mut w, &mut steps),
                _ => {
                    let lines = match tag {
                        t if PARAGRAPHS.contains(&t) || STRUCTURES.contains(&t) => 2,
                        t if LINES.contains(&t) => 1,
                        "td" | "th" => 0,
                        _ => {
                            steps.extend(self.children(n));
                            continue;
                        }
                    };
                    w.block(lines);
                    steps.push(Step::EndBlock(lines));
                    steps.extend(self.children(n));
                }
            }
        }
        w.out
    }

    /// A link's opening bracket. Its address follows the text, or sits on a line of its own when the
    /// link holds blocks.
    fn link_open(&self, n: usize, whole: bool, one_line: bool, w: &mut Writer, steps: &mut Vec<Step>) {
        if let Some(url) = self
            .dom
            .attr(n, "href")
            .filter(|_| self.options.links && whole && !w.marks.iter().any(|m| m.start == "["))
            .and_then(|h| self.address(h))
        {
            if self.held(n).blocks && !one_line {
                steps.push(Step::Address(url));
            } else {
                w.open("[");
                steps.push(Step::EndMark(format!("]({url})")));
            }
        }
        steps.extend(self.children(n));
    }

    /// A list item: its number in an ordered list, else a bullet, and the prefix its lines take.
    fn list_item(&self, n: usize, lists: &mut [Option<u64>], w: &mut Writer, steps: &mut Vec<Step>) {
        w.block(1);
        let first = match lists.last_mut() {
            Some(Some(number)) => {
                *number = number.saturating_add(1);
                format!("{}. ", number.saturating_sub(1))
            }
            _ => "- ".into(),
        };
        steps.push(if w.nest(Prefix { rest: " ".repeat(first.len()), first, used: false, heading: false }) {
            Step::EndPrefix(1)
        } else {
            Step::EndBlock(1)
        });
        steps.extend(self.children(n));
    }

    /// Bold, italic and the other marks.
    fn emphasis(&self, n: usize, tag: &str, w: &mut Writer, steps: &mut Vec<Step>) {
        // Markdown has no raised or lowered text, but takes HTML's: 2<sup>7</sup> isn't 27.
        let (mark, end) = match tag {
            "b" | "strong" => ("**", "**"),
            "i" | "em" => ("*", "*"),
            "sup" => ("<sup>", "</sup>"),
            "sub" => ("<sub>", "</sub>"),
            _ => ("~~", "~~"),
        };
        // A mark can't reach over blocks, nor stand inside one like it.
        if !self.held(n).blocks && !w.marks.iter().any(|m| m.start == mark) {
            w.open(mark);
            steps.push(Step::EndMark(end.into()));
        }
        steps.extend(self.children(n));
    }

    fn children(&self, n: usize) -> Vec<Step> {
        self.dom.node(n).children.iter().rev().map(|&c| Step::Enter(c)).collect()
    }

    /// An `http(s)` address in full, safe inside Markdown's brackets.
    fn address(&self, href: &str) -> Option<String> {
        let href = href.trim();
        if href.is_empty() || href.starts_with('#') {
            return None;
        }
        let u = self.base.join(href).ok().filter(|u| matches!(u.scheme(), "http" | "https" | "mailto" | "tel"))?;
        Some(u.as_str().replace('(', "%28").replace(')', "%29").replace(' ', "%20").replace('<', "%3C").replace('>', "%3E"))
    }

    fn image(&self, n: usize, w: &mut Writer) {
        if self.options.images
            && let Some(url) = self.dom.attr(n, "src").and_then(|s| self.address(s))
        {
            w.put(&format!("![{}]({url})", escape(&crate::html::collapse(self.dom.attr(n, "alt").unwrap_or_default()), false)));
        }
    }

    /// The text under `n` as written, with its line breaks.
    fn raw_text(&self, n: usize) -> String {
        let mut out = String::new();
        let mut left = vec![n];
        while let Some(n) = left.pop() {
            let node = self.dom.node(n);
            match node.tag.as_str() {
                "" => out.push_str(&node.text),
                "br" => out.push('\n'),
                "script" | "style" => {}
                _ => left.extend(node.children.iter().rev()),
            }
        }
        out
    }

    /// The language a code block names (`class="language-rust"`), on itself or its `code`.
    fn language(&self, pre: usize) -> String {
        let code = self.dom.node(pre).children.iter().copied().find(|&c| self.dom.node(c).tag == "code");
        [Some(pre), code]
            .into_iter()
            .flatten()
            .filter_map(|n| self.dom.attr(n, "class"))
            .flat_map(str::split_ascii_whitespace)
            .find_map(|c| c.strip_prefix("language-").or_else(|| c.strip_prefix("lang-")))
            .unwrap_or_default()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || "+-_#.".contains(*c))
            .collect()
    }

    /// Whether an element isn't written, nor anything in it.
    fn leaves_out(&self, n: usize) -> bool {
        (!self.options.hidden && self.dom.attr(n, "hidden").is_some())
            || self.area.exclude.picks(&self.dom.node(n).tag, self.dom.attr(n, "class"), self.dom.attr(n, "id"))
    }

    /// A table with its first row as the header, as Markdown needs one.
    fn table(&self, table: usize, w: &mut Writer) {
        let mut rows: Vec<Vec<String>> = Vec::new();
        let mut left = vec![table];
        while let Some(n) = left.pop() {
            let node = self.dom.node(n);
            let excluded = self.leaves_out(n);
            match node.tag.as_str() {
                _ if excluded && n != table => {}
                "caption" => {
                    let text = self.convert(n, true);
                    if !text.is_empty() {
                        w.block(2);
                        w.put(&text);
                    }
                }
                "tr" => {
                    let mut row = Vec::new();
                    for &c in node.children.iter().filter(|&&c| matches!(self.dom.node(c).tag.as_str(), "td" | "th")) {
                        if self.leaves_out(c) {
                            continue;
                        }
                        row.push(self.convert(c, true).replace('|', "\\|"));
                        // A cell over several columns leaves the others empty.
                        let span: usize = self.dom.attr(c, "colspan").and_then(|s| s.trim().parse().ok()).unwrap_or(1);
                        row.extend((1..span.min(100)).map(|_| String::new()));
                    }
                    rows.push(row);
                }
                _ => left.extend(node.children.iter().rev()),
            }
        }
        rows.retain(|r| r.iter().any(|c| !c.is_empty()));
        let width = rows.iter().map(Vec::len).max().unwrap_or(0).min(1000);
        for (i, row) in rows.iter().enumerate() {
            w.block(if i == 0 { 2 } else { 1 });
            // Only the header has to be full; a shorter row leaves its last cells empty.
            let cells: Vec<&str> = (0..if i == 0 { width } else { row.len().min(width) }).map(|c| row.get(c).map_or("", String::as_str)).collect();
            w.put(&format!("| {} |", cells.join(" | ")));
            if i == 0 {
                w.block(1);
                w.put(&format!("|{}", " --- |".repeat(width)));
            }
        }
        w.block(2);
    }
}

/// What the lines inside a list item, quote or heading begin with.
struct Prefix {
    /// On the first line, and on the rest.
    first: String,
    rest: String,
    used: bool,
    heading: bool,
}

/// An open `**`, `*`, `~~` or `[`, written only once there's text for it.
struct Mark {
    start: String,
    written: bool,
}

/// Builds the text. Line breaks, spaces and marks wait until something follows them, so nothing is
/// left over from empty elements.
#[derive(Default)]
struct Writer {
    out: String,
    /// Everything goes on one line.
    one_line: bool,
    /// Line breaks and space to write before what comes next.
    breaks: u8,
    hard: bool,
    space: bool,
    prefixes: Vec<Prefix>,
    marks: Vec<Mark>,
}

impl Writer {
    /// Goes into a list item, quote or heading, unless it's [too deep](NESTED).
    fn nest(&mut self, prefix: Prefix) -> bool {
        let fits = self.prefixes.len() < NESTED;
        if fits {
            self.prefixes.push(prefix);
        }
        fits
    }

    /// Starts a new line (1) or paragraph (2), or just parts words (0).
    fn block(&mut self, lines: u8) {
        if lines == 0 || self.one_line || self.prefixes.last().is_some_and(|p| p.heading && p.used) {
            self.space = true;
        } else if self.prefixes.last().is_none_or(|p| p.used) {
            self.breaks = self.breaks.max(lines);
            self.hard = false;
        }
        // Otherwise it's the start of a list item, quote or heading, which has its line already.
    }

    /// A `<br>`.
    fn line_break(&mut self) {
        let before = self.breaks;
        self.block(1);
        self.hard = before == 0 && self.breaks == 1;
    }

    /// Writes what was waiting; whether the next character begins a line.
    fn flush(&mut self) -> bool {
        let start = self.out.is_empty();
        let new_line = start || self.breaks > 0;
        if !start && self.breaks > 0 {
            if self.hard {
                self.out.push('\\');
            }
            for _ in 1..self.breaks {
                self.out.push('\n');
                let blank: String = self.prefixes.iter().filter(|p| p.used).map(|p| p.rest.as_str()).collect();
                self.out.push_str(blank.trim_end());
            }
            self.out.push('\n');
        } else if !start && self.space {
            self.out.push(' ');
        }
        if new_line {
            for p in &mut self.prefixes {
                self.out.push_str(if p.used { &p.rest } else { &p.first });
                p.used = true;
            }
        }
        (self.breaks, self.hard, self.space) = (0, false, false);
        for m in self.marks.iter_mut().filter(|m| !m.written) {
            self.out.push_str(&m.start);
            m.written = true;
        }
        new_line
    }

    /// Writes Markdown as it is.
    fn put(&mut self, markdown: &str) {
        self.flush();
        self.out.push_str(markdown);
    }

    /// Writes a page's text, its white space collapsed.
    fn text(&mut self, text: &str) {
        self.space |= text.starts_with(char::is_whitespace);
        for word in text.split_whitespace() {
            let new_line = self.flush();
            self.out.push_str(&escape(word, new_line));
            self.space = true;
        }
        self.space = if text.trim().is_empty() { self.space } else { text.ends_with(char::is_whitespace) };
    }

    fn open(&mut self, start: &str) {
        self.marks.push(Mark { start: start.into(), written: false });
    }

    /// Ends the last mark; one that had no text leaves nothing.
    fn close(&mut self, end: &str) {
        if self.marks.pop().is_some_and(|m| m.written) {
            self.out.push_str(end);
        }
    }

    fn code(&mut self, code: &str) {
        if code.is_empty() {
            return;
        }
        let ticks = "`".repeat(longest_run(code) + 1);
        let pad = if code.starts_with('`') || code.ends_with('`') { " " } else { "" };
        self.put(&format!("{ticks}{pad}{code}{pad}{ticks}"));
    }

    fn fence(&mut self, language: &str, code: &str) {
        if code.trim().is_empty() {
            return;
        }
        let ticks = "`".repeat((longest_run(code) + 1).max(3));
        self.block(2);
        self.put(&format!("{ticks}{language}"));
        let prefix: String = self.prefixes.iter().map(|p| p.rest.as_str()).collect();
        // HTML drops the line break right after `<pre>`.
        for line in code.strip_prefix('\n').unwrap_or(code).trim_end().lines().chain([ticks.as_str()]) {
            self.out.push('\n');
            self.out.push_str(format!("{prefix}{line}").trim_end());
        }
        self.block(2);
    }
}

/// The longest run of backticks, so a code mark can be longer.
fn longest_run(code: &str) -> usize {
    code.split(|c| c != '`').map(str::len).max().unwrap_or(0)
}

/// Keeps text from being read as Markdown. `line_start`: it begins a line, where more has a meaning.
fn escape(text: &str, line_start: bool) -> String {
    let mut out = String::with_capacity(text.len());
    if line_start {
        let digits = text.bytes().take_while(u8::is_ascii_digit).count();
        if (1..=9).contains(&digits) && matches!(text.as_bytes().get(digits), Some(b'.' | b')')) {
            // `1.` would start a numbered list.
            out.push_str(&text[..digits]);
            out.push('\\');
            out.push_str(&escape(&text[digits..], false));
            return out;
        }
        if text.starts_with(['#', '-', '+', '=', '>', '|']) {
            out.push('\\');
        }
    }
    for c in text.chars() {
        if matches!(c, '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '~') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ElementList;

    fn convert(body: &str, area: &ContentArea, options: &MarkdownExport) -> String {
        let base = Url::parse("https://a.test/dir/page").expect("url");
        let html = format!("<html><head><title>T</title></head><body>{body}</body></html>");
        let md = page(&html, "A \"title\"", base.as_str(), &base, &area.cleaned(), options);
        md.map_or(String::new(), |m| m.split_once("---\n\n").expect("front matter").1.trim_end().to_string())
    }

    fn md(body: &str) -> String {
        convert(body, &ContentArea::default(), &MarkdownExport::default())
    }

    #[test]
    fn a_page_becomes_markdown() {
        let got = md(r#"<nav>Menu</nav><h1>Big <em>news</em></h1>
            <p>Some <b>bold </b>text, a <a href="../x (1)">link</a><br>and <code>a`b</code>.</p>
            <ul><li>One</li><li><p>Two</p><ol start="3"><li>deep</li><li>deeper</li></ol></li><li></li></ul>
            <blockquote><p>First</p><p>Second</p></blockquote><hr>
            <pre><code class="language-rust">fn main() {

    run();
}
</code></pre><img src="i.png" alt="An [image]"><script>no()</script><footer>End</footer>"#);
        let want = "# Big *news*\n\n\
            Some **bold** text, a [link](https://a.test/x%20%281%29)\\\nand ``a`b``.\n\n\
            - One\n- Two\n\n  3. deep\n  4. deeper\n\n\
            > First\n>\n> Second\n\n---\n\n\
            ```rust\nfn main() {\n\n    run();\n}\n```\n\n\
            ![An \\[image\\]](https://a.test/dir/i.png)";
        assert_eq!(got, want);
    }

    #[test]
    fn tables_links_and_images_are_kept_only_when_asked() {
        let body = r#"<table><caption>Prices</caption><tr><th>Name</th><th>Price</th></tr><tr><td><a href="/a">A|B</a></td><td><p>1</p><p>2</p></td></tr>
            <tr><td colspan="2"><img src="/i.png" alt="i"></td></tr></table><table><tr><td><h2>Layout</h2>side</td></tr></table>"#;
        assert_eq!(
            md(body),
            "Prices\n\n| Name | Price |\n| --- | --- |\n| [A\\|B](https://a.test/a) | 1 2 |\n| ![i](https://a.test/i.png) |  |\n\n## Layout\n\nside"
        );
        let bare = MarkdownExport { links: false, images: false, tables: false, ..MarkdownExport::default() };
        assert_eq!(convert(body, &ContentArea::default(), &bare), "Prices\n\nName Price\nA|B\n\n1\n\n2\n\n## Layout\n\nside");
    }

    #[test]
    fn hidden_elements_are_written_when_asked() {
        let body = "<p>a</p><p hidden>b</p><table><tr><td>c<td hidden>d</table>";
        assert_eq!(convert(body, &ContentArea::default(), &MarkdownExport::default()), "a\n\n| c |\n| --- |");
        let all = MarkdownExport { hidden: true, ..MarkdownExport::default() };
        assert_eq!(convert(body, &ContentArea::default(), &all), "a\n\nb\n\n| c | d |\n| --- | --- |");
    }

    #[test]
    fn only_the_content_area_is_written() {
        let body = r#"<div>intro</div><div id="post"><p>kept <span class="ad">buy</span> text</p><table><tr><td>a</td><td class="ad">b</td></tr></table></div><p>after</p>"#;
        let list = |classes: &[&str], ids: &[&str]| ElementList {
            classes: classes.iter().map(|s| s.to_string()).collect(),
            ids: ids.iter().map(|s| s.to_string()).collect(),
            ..ElementList::default()
        };
        let area = ContentArea { include: list(&[], &["post"]), exclude: list(&["ad"], &[]), ..ContentArea::default() };
        assert_eq!(convert(body, &area, &MarkdownExport::default()), "kept text\n\n| a |\n| --- |");
        let nothing = ContentArea { include: list(&["missing"], &[]), ..ContentArea::default() };
        assert_eq!(convert(body, &nothing, &MarkdownExport::default()), "", "no file for a page without content");
    }

    #[test]
    fn text_that_looks_like_markdown_stays_text() {
        assert_eq!(
            md("<p># not *a* heading</p><p>1. no list</p><p>- nor [this](x)</p><p>a_b &lt;i&gt;</p>"),
            "\\# not \\*a\\* heading\n\n1\\. no list\n\n\\- nor \\[this\\](x)\n\na\\_b \\<i>"
        );
        assert_eq!(
            md("<b> </b><p><b> x </b>y</p><a href='#top'>up</a> <a href='javascript:x()'>run</a>"),
            "**x** y\n\nup run",
            "empty marks and dead links leave none"
        );
        assert_eq!(md("<p>2<sup>7</sup> and H<sub>2</sub>O</p>"), "2<sup>7</sup> and H<sub>2</sub>O");
        assert_eq!(md("<a href='/card'><h3>Card</h3><p>About</p></a>"), "### Card\n\nAbout\n\n<https://a.test/card>", "a link around blocks follows them");
    }

    #[test]
    fn the_front_matter_is_quoted_and_a_deep_page_does_no_harm() {
        let base = Url::parse("https://a.test/").expect("url");
        let deep = format!("{}x{}", "<div><b>".repeat(50_000), "</b></div>".repeat(50_000));
        let got = page(&deep, "A \"t\"\nb", "https://a.test/", &base, &ContentArea::default(), &MarkdownExport::default()).expect("content");
        assert_eq!(got, "---\ntitle: \"A \\\"t\\\"\\nb\"\nurl: \"https://a.test/\"\n---\n\n**x**\n");
    }

    #[test]
    fn a_hostile_page_does_not_grow_out_of_hand() {
        let quotes = format!("{}{}", "<blockquote>".repeat(3_000), "<p>x".repeat(3_000));
        let links = "<a href='/a'>x ".repeat(3_000);
        let wide = format!("<table><tr>{}</tr>{}</table>", "<td colspan=100>x</td>".repeat(10), "<tr><td>x</td></tr>".repeat(3_000));
        for body in [quotes, links, wide] {
            let got = md(&body).len();
            assert!(got < body.len() * 20, "{} bytes became {got}: {}", body.len(), &body[..20]);
        }
    }
}
