//! A small, forgiving HTML tree with CSS selector and XPath subsets, for custom extraction,
//! custom search, HTML validation and the accessibility checks.
//!
//! The tree builder is not the HTML5 algorithm: it closes elements by name, knows the void
//! elements and closes an open `p`, `li`, `dt`, `dd`, `tr`, `td`, `th` or `option` when a
//! sibling of the same kind starts. That is enough for the checks here.

use std::collections::HashMap;

use url::Url;

use crate::html::{attributes, decode_entities, find_ci, tag_body, tag_end, tag_name};

/// Elements that never hold others.
pub(crate) const VOID: &[&str] = &["area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source", "track", "wbr"];

/// Whether a start tag leaves its element open. As in a browser, a closing slash (`<div/>`) only
/// counts in SVG and MathML (`foreign`: one of them is open).
pub(crate) fn stays_open(name: &str, slash: bool, foreign: bool) -> bool {
    !VOID.contains(&name) && !(slash && (foreign || matches!(name, "svg" | "math")))
}

/// Elements that may appear in `<head>`; any other one ends the head early for a parser.
pub const HEAD_ELEMENTS: &[&str] = &["title", "meta", "link", "script", "style", "base", "noscript", "template"];

/// One node: an element (`tag` set), a text node (`tag` empty) or the document (index 0).
#[derive(Clone, Debug, Default)]
pub struct Node {
    pub tag: String,
    pub attrs: Vec<(String, String)>,
    pub parent: usize,
    pub children: Vec<usize>,
    /// Where an element's tag begins in the HTML.
    pub at: usize,
    /// Text of a text node; raw source of `script` and `style`.
    pub text: String,
}

/// Facts about the document's structure the tree builder sees on the way.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Structure {
    pub html_tags: u32,
    pub head_tags: u32,
    pub body_tags: u32,
    /// An element other than `<head>` opened inside `<html>` before the head.
    pub head_not_first: bool,
    /// Elements that may not be in `<head>`, found there.
    pub invalid_in_head: u32,
    /// A `<body>` tag before the `<html>` tag.
    pub body_before_html: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Dom {
    pub nodes: Vec<Node>,
    pub structure: Structure,
}

/// What [`Dom::node`] gives for an id the arena does not hold: an element with no tag or text.
static NO_NODE: Node = Node { tag: String::new(), attrs: Vec::new(), parent: 0, children: Vec::new(), at: 0, text: String::new() };

impl Dom {
    pub fn parse(html: &str) -> Dom {
        let mut dom = Dom { nodes: vec![Node { tag: "#document".into(), ..Node::default() }], structure: Structure::default() };
        let mut stack: Vec<usize> = vec![0];
        // How many open elements of each name are on the stack, so a tag with none open needs no search.
        let mut open: HashMap<String, usize> = HashMap::new();
        // Where on the stack the outermost open `svg` or `math` is.
        let mut foreign: Option<usize> = None;
        let mut in_head = false;
        let mut seen_html = false;
        let mut seen_head = false;
        let b = html.as_bytes();
        let (mut i, mut text_start) = (0, 0);
        while i < b.len() {
            if b.get(i) != Some(&b'<') {
                i += 1;
                continue;
            }
            if i > text_start {
                dom.text(*stack.last().unwrap_or(&0), &html[text_start..i]);
            }
            let rest = &html[i..];
            if rest.starts_with("<!--") {
                i = rest.find("-->").map(|e| i + e + 3).unwrap_or(b.len());
            } else if rest.starts_with("<!") || rest.starts_with("<?") {
                i = rest.find('>').map(|e| i + e + 1).unwrap_or(b.len());
            } else if rest.starts_with("</") {
                let end = rest.find('>').map(|e| i + e + 1).unwrap_or(b.len());
                let name = tag_name(tag_body(&html[i + 2..end]));
                if name == "head" {
                    in_head = false;
                }
                if open.get(&name).is_some_and(|&n| n > 0)
                    && let Some(p) = stack.iter().rposition(|&n| dom.node(n).tag == name)
                    && p > 0
                {
                    close_to(&dom, &mut stack, &mut open, p);
                }
                i = end;
            } else if rest.as_bytes().get(1).is_some_and(|c| c.is_ascii_alphabetic()) {
                let end = tag_end(b, i + 1);
                let inner = tag_body(&html[i + 1..end]);
                let name = tag_name(inner);
                let attrs = attributes(inner.get(name.len()..).unwrap_or(""));
                let at = i;
                i = end;
                let s = &mut dom.structure;
                match name.as_str() {
                    "html" => {
                        s.html_tags += 1;
                        seen_html = true;
                    }
                    "head" => {
                        s.head_tags += 1;
                        seen_head = true;
                        in_head = true;
                    }
                    "body" => {
                        s.body_tags += 1;
                        s.body_before_html |= !seen_html;
                        in_head = false;
                    }
                    n => {
                        if seen_html && !seen_head && !HEAD_ELEMENTS.contains(&n) {
                            s.head_not_first = true;
                            seen_head = true;
                        }
                        if in_head && !HEAD_ELEMENTS.contains(&n) {
                            s.invalid_in_head += 1;
                            in_head = false;
                        }
                    }
                }
                implicit_close(&dom, &mut stack, &mut open, &name);
                let parent = *stack.last().unwrap_or(&0);
                let id = dom.push(parent, Node { tag: name.clone(), attrs, parent, at, ..Node::default() });
                if name == "script" || name == "style" || name == "textarea" || name == "title" {
                    let body_end = find_ci(html, i, &format!("</{name}")).unwrap_or(b.len());
                    let raw = &html[i..body_end];
                    if name == "script" || name == "style" {
                        if let Some(node) = dom.nodes.get_mut(id) {
                            node.text = raw.to_string();
                        }
                    } else {
                        dom.text(id, raw);
                    }
                    i = html[body_end..].find('>').map(|e| body_end + e + 1).unwrap_or(b.len());
                } else {
                    // Forgotten once the stack is back below it.
                    foreign = foreign.filter(|&at| at < stack.len());
                    if stays_open(&name, inner.ends_with('/'), foreign.is_some()) {
                        if foreign.is_none() && matches!(name.as_str(), "svg" | "math") {
                            foreign = Some(stack.len());
                        }
                        *open.entry(name.clone()).or_default() += 1;
                        stack.push(id);
                    }
                }
            } else {
                i += 1;
                continue;
            }
            text_start = i;
        }
        if text_start < b.len() {
            dom.text(*stack.last().unwrap_or(&0), &html[text_start..]);
        }
        dom
    }

    fn push(&mut self, parent: usize, node: Node) -> usize {
        let id = self.nodes.len();
        self.nodes.push(node);
        if let Some(p) = self.nodes.get_mut(parent) {
            p.children.push(id);
        }
        id
    }

    fn text(&mut self, parent: usize, raw: &str) {
        if raw.is_empty() {
            return;
        }
        self.push(parent, Node { text: decode_entities(raw), parent, ..Node::default() });
    }

    /// The node with this id. An id the arena does not hold gives an empty element.
    pub fn node(&self, id: usize) -> &Node {
        self.nodes.get(id).unwrap_or(&NO_NODE)
    }

    pub fn attr(&self, id: usize, name: &str) -> Option<&str> {
        self.node(id).attrs.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }

    pub fn is_element(&self, id: usize) -> bool {
        id != 0 && !self.node(id).tag.is_empty()
    }

    /// Every element in document order.
    pub fn elements(&self) -> impl Iterator<Item = usize> + '_ {
        (1..self.nodes.len()).filter(|&i| self.is_element(i))
    }

    pub fn by_tag<'a>(&'a self, tag: &'a str) -> impl Iterator<Item = usize> + 'a {
        self.elements().filter(move |&i| self.node(i).tag == tag)
    }

    /// Descendants of `id` in document order (not `id` itself).
    pub fn descendants(&self, id: usize) -> Vec<usize> {
        let mut out = Vec::new();
        let mut stack: Vec<usize> = self.node(id).children.iter().rev().copied().collect();
        while let Some(n) = stack.pop() {
            out.push(n);
            stack.extend(self.node(n).children.iter().rev());
        }
        out
    }

    pub fn ancestors(&self, id: usize) -> impl Iterator<Item = usize> + '_ {
        let mut cur = id;
        std::iter::from_fn(move || {
            if cur == 0 {
                return None;
            }
            cur = self.node(cur).parent;
            Some(cur).filter(|&p| p != 0)
        })
    }

    /// The visible text inside `id`, whitespace collapsed (script and style left out).
    pub fn text_of(&self, id: usize) -> String {
        let mut s = String::new();
        let mut stack = vec![id];
        while let Some(n) = stack.pop().map(|n| self.node(n)) {
            if matches!(n.tag.as_str(), "script" | "style") {
                continue;
            }
            for &c in n.children.iter().rev() {
                stack.push(c);
            }
            if n.tag.is_empty() {
                s.push(' ');
                s.push_str(&n.text);
            }
        }
        crate::html::collapse(&s)
    }

    pub fn inner_html(&self, id: usize) -> String {
        let mut s = String::new();
        for &c in &self.node(id).children {
            self.write(c, &mut s);
        }
        s
    }

    pub fn outer_html(&self, id: usize) -> String {
        let mut s = String::new();
        self.write(id, &mut s);
        s
    }

    fn write(&self, id: usize, s: &mut String) {
        // An explicit stack, not recursion, so a deeply nested page cannot overflow the thread's stack.
        enum Step {
            Open(usize),
            Close(usize),
        }
        let mut pending = vec![Step::Open(id)];
        while let Some(step) = pending.pop() {
            let id = match step {
                Step::Open(id) => id,
                Step::Close(id) => {
                    s.push_str("</");
                    s.push_str(&self.node(id).tag);
                    s.push('>');
                    continue;
                }
            };
            let n = self.node(id);
            if n.tag.is_empty() {
                s.push_str(&escape(&n.text, false));
                continue;
            }
            s.push('<');
            s.push_str(&n.tag);
            for (k, v) in &n.attrs {
                s.push(' ');
                s.push_str(k);
                if !v.is_empty() {
                    s.push_str("=\"");
                    s.push_str(&escape(v, true));
                    s.push('"');
                }
            }
            s.push('>');
            if VOID.contains(&n.tag.as_str()) {
                continue;
            }
            if n.tag == "script" || n.tag == "style" {
                s.push_str(&n.text);
            }
            pending.push(Step::Close(id));
            pending.extend(n.children.iter().rev().map(|&c| Step::Open(c)));
        }
    }

    /// Elements matching a CSS selector (a subset: type, `*`, `#id`, `.class`, attribute
    /// selectors with `= ~= |= ^= $= *=`, `:first-child`, `:last-child`, `:nth-child(n)`,
    /// `:nth-of-type(n)`, descendant, `>`, `+` and `~` combinators, and `,` lists).
    /// `None` when the selector can't be read.
    pub fn select(&self, selector: &str) -> Option<Vec<usize>> {
        let selector = Selector::parse(selector)?;
        Some(self.matching(&selector).collect())
    }

    /// Whether an element matches `selector`.
    pub fn has(&self, selector: &Selector) -> bool {
        self.matching(selector).next().is_some()
    }

    fn matching<'a>(&'a self, selector: &'a Selector) -> impl Iterator<Item = usize> + 'a {
        let m = css::Matcher::new(self);
        self.elements().filter(move |&e| selector.0.iter().any(|g| css::matches(&m, e, g)))
    }

    /// Where the element looked for has its tag in `html`, which this was read from. `base` is what
    /// the page's relative addresses are resolved against.
    pub fn tag_of(&self, html: &str, sought: &Sought, base: Option<&Url>) -> Option<std::ops::Range<usize>> {
        let found = match sought {
            Sought::Selector(selector) => *self.select(selector)?.first()?,
            Sought::Link { path, to } => self.link(path, to, base)?,
        };
        let at = self.node(found).at;
        Some(at..tag_end(html.as_bytes(), at + 1))
    }

    /// The element of a link: the one at `path` leading to `to`, else the first leading there, else
    /// the first at `path`.
    fn link(&self, path: &str, to: &str, base: Option<&Url>) -> Option<usize> {
        let tag = link_tag(path);
        let without_fragment = |u: &str| u.split('#').next().unwrap_or_default().to_string();
        let wanted = without_fragment(to);
        let leads = |value: &str| {
            let there = |v: &str| v == to || base.and_then(|b| crate::urls::resolve(b, v)).is_some_and(|u| without_fragment(u.as_str()) == wanted);
            // A `srcset` lists several addresses, each with a size after it.
            there(value.trim()) || (value.contains(',') && value.split(',').filter_map(|part| part.split_whitespace().next()).any(there))
        };
        let (mut leading, mut placed) = (None, None);
        for e in self.elements().filter(|&e| tag.is_empty() || self.node(e).tag == tag) {
            let there = self.node(e).attrs.iter().any(|(_, v)| leads(v));
            if !there && placed.is_some() {
                continue;
            }
            match (there, self.link_path(e) == path) {
                (true, true) => return Some(e),
                (true, false) => leading = leading.or(Some(e)),
                (false, true) => placed = Some(e),
                (false, false) => {}
            }
        }
        leading.or(placed)
    }

    /// The path a link on `element` is kept with ([`crate::page::LinkRecord::path`]).
    fn link_path(&self, element: usize) -> String {
        let mut steps: Vec<String> = std::iter::once(element)
            .chain(self.ancestors(element))
            .filter(|&e| self.is_element(e))
            .map(|e| crate::html::element_label(&self.node(e).tag, &self.node(e).attrs))
            .collect();
        steps.push(String::new());
        steps.reverse();
        steps.join("/")
    }

    /// Evaluates an XPath expression (a subset; see [`xpath`]). `None` when it can't be read.
    pub fn xpath(&self, expr: &str) -> Option<Vec<XValue>> {
        xpath::eval(self, expr)
    }
}

/// An element to find on a page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sought {
    /// The first one a CSS selector finds.
    Selector(String),
    /// A link's: its [path](crate::page::LinkRecord::path), and where it leads.
    Link { path: String, to: String },
}

/// The tag of the element a link path ends with. An `id` or `class` in it can hold a `/` too.
pub fn link_tag(path: &str) -> String {
    let steps: String = path.split('\'').step_by(2).collect();
    steps.rsplit('/').next().and_then(|step| step.split('[').next()).unwrap_or_default().to_string()
}

/// A CSS selector, read once for many elements ([`Dom::select`] says what it may hold).
pub struct Selector(Vec<css::Complex>);

impl Selector {
    pub fn parse(text: &str) -> Option<Selector> {
        css::parse(text).map(Selector)
    }
}

/// One XPath result: a node, or a string (an attribute value or a function's value).
#[derive(Clone, Debug, PartialEq)]
pub enum XValue {
    Node(usize),
    Str(String),
}

fn escape(s: &str, attr: bool) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' if attr => o.push_str("&quot;"),
            c => o.push(c),
        }
    }
    o
}

/// Closes an open element that a new `name` element ends implicitly.
fn implicit_close(dom: &Dom, stack: &mut Vec<usize>, open: &mut HashMap<String, usize>, name: &str) {
    // Without one of them open there's nothing to look for, however deep the stack is.
    if !ended_by(name).iter().any(|t| open.get(*t).is_some_and(|&n| n > 0)) {
        return;
    }
    if let Some(i) = implied_end(stack.iter().map(|&n| dom.node(n).tag.as_str()), name) {
        close_to(dom, stack, open, i);
    }
}

/// Pops the open elements from stack index `at` up, and takes them out of the per-name counts.
fn close_to(dom: &Dom, stack: &mut Vec<usize>, open: &mut HashMap<String, usize>, at: usize) {
    for n in stack.drain(at..) {
        if let Some(c) = open.get_mut(&dom.node(n).tag) {
            *c -= 1;
        }
    }
}

/// The open elements a new `name` element can end implicitly: an `li` ends an `li`, a block a `p`.
pub(crate) fn ended_by(name: &str) -> &'static [&'static str] {
    match name {
        "li" => &["li"],
        "dt" | "dd" => &["dt", "dd"],
        // The row, and its open cell with it: ending only the cell would nest the new row in the old one.
        "tr" => &["tr"],
        "td" | "th" => &["td", "th"],
        "option" => &["option"],
        "address" | "article" | "aside" | "blockquote" | "div" | "dl" | "fieldset" | "footer" | "form" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "header"
        | "hr" | "main" | "nav" | "ol" | "p" | "pre" | "section" | "table" | "ul" => &["p"],
        _ => &[],
    }
}

/// Which of the `open` elements (outermost first) a new `name` element ends implicitly, along
/// with everything inside it: the last `li` for an `li`, an open `p` for a block, and so on.
pub(crate) fn implied_end<'a>(open: impl DoubleEndedIterator<Item = &'a str> + ExactSizeIterator, name: &str) -> Option<usize> {
    let ends = ended_by(name);
    if ends.is_empty() {
        return None;
    }
    let closes = |open: &str| ends.contains(&open);
    // Look past inline elements only as far as the nearest scope boundary.
    let stop = |t: &str| matches!(t, "ul" | "ol" | "dl" | "table" | "tbody" | "thead" | "tfoot" | "select" | "div" | "body" | "html" | "#document");
    open.enumerate().rev().find(|(_, t)| closes(t) || stop(t)).filter(|(_, t)| closes(t)).map(|(i, _)| i)
}

mod css {
    use super::Dom;
    use std::cell::OnceCell;
    use std::collections::{HashMap, HashSet};

    #[derive(Debug, Default)]
    pub struct Compound {
        tag: Option<String>,
        ids: Vec<String>,
        classes: Vec<String>,
        attrs: Vec<(String, String, String)>,
        pseudo: Vec<(String, usize)>,
    }

    /// A selector read right to left: the subject first, then (combinator, compound) pairs.
    pub type Complex = Vec<(char, Compound)>;

    pub fn parse(sel: &str) -> Option<Vec<Complex>> {
        let mut out = Vec::new();
        for part in split_top(sel, ',') {
            let part = part.trim();
            if part.is_empty() {
                return None;
            }
            let mut chain: Vec<(char, Compound)> = Vec::new();
            let mut comb = ' ';
            let mut cur = String::new();
            let mut depth = 0;
            let flush = |cur: &mut String, comb: char, chain: &mut Vec<(char, Compound)>| -> Option<()> {
                if !cur.is_empty() {
                    chain.push((comb, compound(cur)?));
                    cur.clear();
                }
                Some(())
            };
            for c in part.chars() {
                match c {
                    '[' | '(' => {
                        depth += 1;
                        cur.push(c);
                    }
                    ']' | ')' => {
                        depth -= 1;
                        cur.push(c);
                    }
                    '>' | '+' | '~' if depth == 0 => {
                        flush(&mut cur, comb, &mut chain)?;
                        comb = c;
                    }
                    c if c.is_whitespace() && depth == 0 => {
                        if !cur.is_empty() {
                            flush(&mut cur, comb, &mut chain)?;
                            comb = ' ';
                        }
                    }
                    c => cur.push(c),
                }
            }
            flush(&mut cur, comb, &mut chain)?;
            if chain.is_empty() {
                return None;
            }
            // Right to left: an entry's combinator joins it to the entry after it.
            chain.reverse();
            out.push(chain);
        }
        Some(out)
    }

    pub fn split_top(s: &str, sep: char) -> Vec<&str> {
        let mut out = Vec::new();
        let (mut depth, mut start, mut quote) = (0i32, 0, None::<char>);
        for (i, c) in s.char_indices() {
            match (quote, c) {
                (Some(q), c) if c == q => quote = None,
                (Some(_), _) => {}
                (None, '"' | '\'') => quote = Some(c),
                (None, '[' | '(') => depth += 1,
                (None, ']' | ')') => depth -= 1,
                (None, c) if c == sep && depth == 0 => {
                    out.push(&s[start..i]);
                    start = i + c.len_utf8();
                }
                _ => {}
            }
        }
        out.push(&s[start..]);
        out
    }

    fn ident(s: &str) -> (&str, &str) {
        let end = s.find(|c: char| !(c.is_alphanumeric() || c == '-' || c == '_')).unwrap_or(s.len());
        (&s[..end], &s[end..])
    }

    fn compound(s: &str) -> Option<Compound> {
        let mut c = Compound::default();
        let mut rest = s;
        if let Some(r) = rest.strip_prefix('*') {
            rest = r;
        } else {
            let (t, r) = ident(rest);
            if !t.is_empty() {
                c.tag = Some(t.to_ascii_lowercase());
                rest = r;
            }
        }
        while !rest.is_empty() {
            if let Some(r) = rest.strip_prefix('#') {
                let (id, r) = ident(r);
                c.ids.push(id.to_string());
                rest = r;
            } else if let Some(r) = rest.strip_prefix('.') {
                let (cl, r) = ident(r);
                c.classes.push(cl.to_string());
                rest = r;
            } else if let Some(r) = rest.strip_prefix('[') {
                let end = r.find(']')?;
                let body = &r[..end];
                rest = &r[end + 1..];
                let op_at = body.find(['=', '~', '|', '^', '$', '*']);
                match op_at {
                    None => c.attrs.push((body.trim().to_ascii_lowercase(), String::new(), String::new())),
                    Some(p) => {
                        let name = body[..p].trim().to_ascii_lowercase();
                        let (op, val) = if body[p..].starts_with('=') { ("=", &body[p + 1..]) } else { (&body[p..p + 1], body.get(p + 2..)?) };
                        let val = val.trim().trim_matches(|q| q == '"' || q == '\'');
                        c.attrs.push((name, op.to_string(), val.to_string()));
                    }
                }
            } else {
                let r = rest.strip_prefix(':')?.trim_start_matches(':');
                let (name, mut r) = ident(r);
                let mut n = 0;
                if let Some(inside) = r.strip_prefix('(') {
                    let end = inside.find(')')?;
                    n = inside[..end].trim().parse().ok()?;
                    r = &inside[end + 1..];
                }
                if !matches!(name, "first-child" | "last-child" | "nth-child" | "nth-of-type" | "first-of-type" | "last-of-type") {
                    return None;
                }
                c.pseudo.push((name.to_string(), n));
                rest = r;
            }
        }
        Some(c)
    }

    /// Where an element sits among its element siblings, and its previous element sibling (0 for none).
    #[derive(Clone, Copy, Default)]
    struct Place {
        prev: usize,
        at: usize,
        of: usize,
        typed_at: usize,
        typed_of: usize,
    }

    /// Matches against one DOM. Each element's place among its siblings is worked out once, on first use,
    /// instead of rebuilding the sibling list for every element and pseudo-class checked.
    pub struct Matcher<'a> {
        dom: &'a Dom,
        places: OnceCell<Vec<Place>>,
    }

    impl<'a> Matcher<'a> {
        pub fn new(dom: &'a Dom) -> Matcher<'a> {
            Matcher { dom, places: OnceCell::new() }
        }

        fn place(&self, e: usize) -> Place {
            let places = self.places.get_or_init(|| {
                let dom = self.dom;
                let mut out = vec![Place::default(); dom.nodes.len()];
                for node in &dom.nodes {
                    let kids: Vec<usize> = node.children.iter().copied().filter(|&s| dom.is_element(s)).collect();
                    let mut totals: HashMap<&str, usize> = HashMap::new();
                    for &s in &kids {
                        *totals.entry(dom.node(s).tag.as_str()).or_insert(0) += 1;
                    }
                    let mut seen: HashMap<&str, usize> = HashMap::new();
                    let mut prev = 0;
                    for (at, &s) in kids.iter().enumerate() {
                        let tag = dom.node(s).tag.as_str();
                        let typed = seen.entry(tag).or_insert(0);
                        if let Some(place) = out.get_mut(s) {
                            *place = Place { prev, at, of: kids.len(), typed_at: *typed, typed_of: totals.get(tag).copied().unwrap_or(0) };
                        }
                        *typed += 1;
                        prev = s;
                    }
                }
                out
            });
            places.get(e).copied().unwrap_or_default()
        }
    }

    fn matches_compound(m: &Matcher<'_>, e: usize, c: &Compound) -> bool {
        let dom = m.dom;
        let n = dom.node(e);
        if c.tag.as_ref().is_some_and(|t| *t != n.tag) {
            return false;
        }
        if !c.ids.iter().all(|id| dom.attr(e, "id") == Some(id.as_str())) {
            return false;
        }
        let has_class = |class: &String| dom.attr(e, "class").is_some_and(|own| own.split_whitespace().any(|c| c == class));
        if !c.classes.iter().all(has_class) {
            return false;
        }
        let attrs_ok = c.attrs.iter().all(|(name, op, val)| {
            let Some(v) = dom.attr(e, name) else { return false };
            match op.as_str() {
                "" => true,
                "=" => v == val,
                "~" => v.split_whitespace().any(|w| w == val),
                "|" => v == val || v.starts_with(&format!("{val}-")),
                "^" => !val.is_empty() && v.starts_with(val.as_str()),
                "$" => !val.is_empty() && v.ends_with(val.as_str()),
                "*" => !val.is_empty() && v.contains(val.as_str()),
                _ => false,
            }
        });
        if !attrs_ok {
            return false;
        }
        c.pseudo.iter().all(|(p, k)| {
            let place = m.place(e);
            match p.as_str() {
                "first-child" => place.at == 0,
                "last-child" => place.at + 1 == place.of,
                "nth-child" => place.at + 1 == *k,
                "nth-of-type" => place.typed_at + 1 == *k,
                "first-of-type" => place.typed_at == 0,
                "last-of-type" => place.typed_at + 1 == place.typed_of,
                _ => false,
            }
        })
    }

    pub fn matches(m: &Matcher<'_>, e: usize, chain: &Complex) -> bool {
        // A (element, step) pair is tried once: a try that matched would already have ended the search.
        matches_from(m, e, chain, 0, &mut HashSet::new())
    }

    fn matches_from(m: &Matcher<'_>, e: usize, chain: &Complex, k: usize, tried: &mut HashSet<(usize, usize)>) -> bool {
        let dom = m.dom;
        let Some((combinator, compound)) = chain.get(k) else { return false };
        if !tried.insert((e, k)) || !matches_compound(m, e, compound) {
            return false;
        }
        if k + 1 == chain.len() {
            return true;
        }
        let next = k + 1;
        match *combinator {
            '>' => {
                let p = dom.node(e).parent;
                dom.is_element(p) && matches_from(m, p, chain, next, tried)
            }
            '+' => {
                let prev = m.place(e).prev;
                prev != 0 && matches_from(m, prev, chain, next, tried)
            }
            '~' => {
                let mut prev = m.place(e).prev;
                while prev != 0 {
                    if matches_from(m, prev, chain, next, tried) {
                        return true;
                    }
                    prev = m.place(prev).prev;
                }
                false
            }
            _ => dom.ancestors(e).any(|a| matches_from(m, a, chain, next, tried)),
        }
    }
}

/// The XPath subset: location paths of `/` and `//` steps; node tests `name`, `*`, `text()`,
/// `node()`, `@name`, `@*`, `.` and `..`; predicates `[n]`, `[last()]`, `[@a]`, `[@a='v']`,
/// `[text()='v']`, `[contains(x,'v')]`, `[starts-with(x,'v')]`, `[not(...)]`, joined with `and`
/// or `or`; `|` unions; and the functions `count(path)`, `string(path)`, `normalize-space(path)`
/// and `concat(...)` at the top level.
pub mod xpath {
    use super::{Dom, XValue, css::split_top};
    use std::collections::HashSet;

    pub fn eval(dom: &Dom, expr: &str) -> Option<Vec<XValue>> {
        let expr = expr.trim();
        if expr.is_empty() {
            return None;
        }
        let parts = split_top(expr, '|');
        if parts.len() > 1 {
            let mut out = Vec::new();
            for p in parts {
                out.extend(eval(dom, p)?);
            }
            return Some(out);
        }
        if let Some((f, args)) = call(expr) {
            return match f {
                "count" => Some(vec![XValue::Str(path(dom, args.first()?, 0)?.len().to_string())]),
                "string" => Some(vec![XValue::Str(first_string(dom, args.first()?)?)]),
                "normalize-space" => Some(vec![XValue::Str(crate::html::collapse(&first_string(dom, args.first()?)?))]),
                "concat" => {
                    let mut s = String::new();
                    for a in args {
                        s.push_str(&literal(a).map(str::to_string).or_else(|| first_string(dom, a))?);
                    }
                    Some(vec![XValue::Str(s)])
                }
                _ => None,
            };
        }
        path(dom, expr, 0)
    }

    fn first_string(dom: &Dom, expr: &str) -> Option<String> {
        Some(path(dom, expr, 0)?.first().map(|v| string_value(dom, v)).unwrap_or_default())
    }

    pub fn string_value(dom: &Dom, v: &XValue) -> String {
        match v {
            XValue::Str(s) => s.clone(),
            XValue::Node(n) => dom.text_of(*n),
        }
    }

    fn call(s: &str) -> Option<(&str, Vec<&str>)> {
        let open = s.find('(')?;
        let name = s[..open].trim();
        if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') || !s.ends_with(')') {
            return None;
        }
        // `text()` and `node()` are node tests, not calls.
        if matches!(name, "text" | "node") {
            return None;
        }
        let inner = &s[open + 1..s.len() - 1];
        Some((name, if inner.trim().is_empty() { Vec::new() } else { split_top(inner, ',').into_iter().map(str::trim).collect() }))
    }

    fn literal(s: &str) -> Option<&str> {
        let s = s.trim();
        (s.len() >= 2 && ((s.starts_with('\'') && s.ends_with('\'')) || (s.starts_with('"') && s.ends_with('"')))).then(|| &s[1..s.len() - 1])
    }

    /// Splits a location path into (descendant?, step) pairs.
    fn steps<'a>(expr: &'a str) -> Option<(bool, Vec<(bool, &'a str)>)> {
        let absolute = expr.starts_with('/');
        let mut out: Vec<(bool, &'a str)> = Vec::new();
        let b = expr.as_bytes();
        let (mut i, mut depth, mut quote) = (0, 0i32, None::<u8>);
        let mut desc = false;
        let mut start = 0;
        let push = |from: usize, to: usize, desc: bool, out: &mut Vec<(bool, &'a str)>| {
            if to > from {
                out.push((desc, &expr[from..to]));
            }
        };
        while let Some(&c) = b.get(i) {
            match (quote, c) {
                (Some(q), c) if c == q => quote = None,
                (Some(_), _) => {}
                (None, b'\'' | b'"') => quote = Some(c),
                (None, b'[' | b'(') => depth += 1,
                (None, b']' | b')') => depth -= 1,
                (None, b'/') if depth == 0 => {
                    push(start, i, desc, &mut out);
                    desc = b.get(i + 1) == Some(&b'/');
                    if desc {
                        i += 1;
                    }
                    start = i + 1;
                }
                _ => {}
            }
            i += 1;
        }
        push(start, b.len(), desc, &mut out);
        if out.is_empty() {
            return None;
        }
        Some((absolute, out))
    }

    fn path(dom: &Dom, expr: &str, context: usize) -> Option<Vec<XValue>> {
        let (absolute, steps) = steps(expr.trim())?;
        let mut set: Vec<usize> = vec![if absolute { 0 } else { context }];
        let mut strings: Option<Vec<XValue>> = None;
        for (k, (desc, step)) in steps.iter().enumerate() {
            if strings.is_some() {
                return None;
            }
            let (test, preds) = split_preds(step)?;
            let mut next: Vec<usize> = Vec::new();
            let mut seen: HashSet<usize> = HashSet::new();
            for &ctx in &set {
                let pool: Vec<usize> = if *desc {
                    let mut v = vec![ctx];
                    v.extend(dom.descendants(ctx));
                    v
                } else {
                    vec![ctx]
                };
                for base in pool {
                    if let Some(attr) = test.strip_prefix('@') {
                        let vals: Vec<XValue> =
                            dom.node(base).attrs.iter().filter(|(n, _)| attr == "*" || n == attr).map(|(_, v)| XValue::Str(v.clone())).collect();
                        strings.get_or_insert_with(Vec::new).extend(vals);
                        continue;
                    }
                    let candidates: Vec<usize> = match test {
                        "." => vec![base],
                        ".." => vec![dom.node(base).parent],
                        _ => dom.node(base).children.iter().copied().filter(|&c| node_test(dom, c, test)).collect(),
                    };
                    let kept = apply_preds(dom, candidates, &preds)?;
                    for n in kept {
                        if seen.insert(n) {
                            next.push(n);
                        }
                    }
                }
            }
            if strings.is_none() {
                set = next;
            }
            let _ = k;
        }
        if let Some(s) = strings {
            return Some(s);
        }
        next_values(dom, set)
    }

    fn next_values(dom: &Dom, set: Vec<usize>) -> Option<Vec<XValue>> {
        Some(set.into_iter().map(|n| if dom.node(n).tag.is_empty() { XValue::Str(dom.node(n).text.clone()) } else { XValue::Node(n) }).collect())
    }

    fn node_test(dom: &Dom, n: usize, test: &str) -> bool {
        let node = dom.node(n);
        match test {
            "text()" => node.tag.is_empty(),
            "node()" => true,
            "*" => !node.tag.is_empty(),
            t => node.tag.eq_ignore_ascii_case(t),
        }
    }

    fn split_preds(step: &str) -> Option<(&str, Vec<&str>)> {
        let Some(open) = step.find('[') else { return Some((step.trim(), Vec::new())) };
        let test = step[..open].trim();
        let mut preds = Vec::new();
        let mut rest = &step[open..];
        while let Some(r) = rest.strip_prefix('[') {
            let (mut depth, mut quote, mut end) = (1, None::<char>, None);
            for (i, c) in r.char_indices() {
                match (quote, c) {
                    (Some(q), c) if c == q => quote = None,
                    (Some(_), _) => {}
                    (None, '\'' | '"') => quote = Some(c),
                    (None, '[') => depth += 1,
                    (None, ']') => {
                        depth -= 1;
                        if depth == 0 {
                            end = Some(i);
                            break;
                        }
                    }
                    _ => {}
                }
            }
            let end = end?;
            preds.push(&r[..end]);
            rest = r[end + 1..].trim_start();
        }
        rest.is_empty().then_some((test, preds))
    }

    fn apply_preds(dom: &Dom, mut nodes: Vec<usize>, preds: &[&str]) -> Option<Vec<usize>> {
        for p in preds {
            let p = p.trim();
            if let Ok(k) = p.parse::<usize>() {
                nodes = nodes.get(k.wrapping_sub(1)).copied().into_iter().collect();
                continue;
            }
            if p == "last()" {
                nodes = nodes.last().copied().into_iter().collect();
                continue;
            }
            let mut kept = Vec::new();
            for n in nodes {
                if test_pred(dom, n, p)? {
                    kept.push(n);
                }
            }
            nodes = kept;
        }
        Some(nodes)
    }

    /// The string a predicate operand names on node `n`.
    fn operand(dom: &Dom, n: usize, s: &str) -> Option<Option<String>> {
        let s = s.trim();
        if let Some(l) = literal(s) {
            return Some(Some(l.to_string()));
        }
        if s == "." || s == "text()" || s == "string()" {
            return Some(Some(if s == "text()" { direct_text(dom, n) } else { dom.text_of(n) }));
        }
        if s == "normalize-space()" || s == "normalize-space(.)" {
            return Some(Some(dom.text_of(n)));
        }
        if let Some(a) = s.strip_prefix('@') {
            return Some(dom.attr(n, a).map(str::to_string));
        }
        let vals = path(dom, s, n)?;
        Some(vals.first().map(|v| string_value(dom, v)))
    }

    fn direct_text(dom: &Dom, n: usize) -> String {
        dom.node(n).children.iter().filter(|&&c| dom.node(c).tag.is_empty()).map(|&c| dom.node(c).text.as_str()).collect()
    }

    fn test_pred(dom: &Dom, n: usize, p: &str) -> Option<bool> {
        let p = p.trim();
        let ors = split_word(p, " or ");
        if ors.len() > 1 {
            for o in ors {
                if test_pred(dom, n, o)? {
                    return Some(true);
                }
            }
            return Some(false);
        }
        let ands = split_word(p, " and ");
        if ands.len() > 1 {
            for a in ands {
                if !test_pred(dom, n, a)? {
                    return Some(false);
                }
            }
            return Some(true);
        }
        if let Some((f, args)) = call(p) {
            return match (f, args.as_slice()) {
                ("not", [inner]) => test_pred(dom, n, inner).map(|b| !b),
                ("contains", [a, b]) => Some(operand(dom, n, a)?.unwrap_or_default().contains(&operand(dom, n, b)?.unwrap_or_default())),
                ("starts-with", [a, b]) => Some(operand(dom, n, a)?.unwrap_or_default().starts_with(&operand(dom, n, b)?.unwrap_or_default())),
                _ => None,
            };
        }
        for op in ["!=", "="] {
            let sides = split_word(p, op);
            if let [left, right] = sides.as_slice() {
                let (l, r) = (operand(dom, n, left)?, operand(dom, n, right)?);
                let eq = l.is_some() && l == r;
                return Some(if op == "=" { eq } else { l.is_some() && !eq });
            }
        }
        // A bare path or attribute: true when it selects something.
        Some(match p.strip_prefix('@') {
            Some(a) => dom.attr(n, a).is_some(),
            None => !path(dom, p, n)?.is_empty(),
        })
    }

    /// Splits on `word` outside quotes, brackets and parentheses.
    fn split_word<'a>(s: &'a str, word: &str) -> Vec<&'a str> {
        let mut out = Vec::new();
        let (mut depth, mut quote, mut start) = (0i32, None::<char>, 0);
        let mut i = 0;
        while i < s.len() {
            let c = s[i..].chars().next().unwrap_or(' ');
            match (quote, c) {
                (Some(q), c) if c == q => quote = None,
                (Some(_), _) => {}
                (None, '\'' | '"') => quote = Some(c),
                (None, '[' | '(') => depth += 1,
                (None, ']' | ')') => depth -= 1,
                (None, _) if depth == 0 && s[i..].starts_with(word) && !(word == "=" && s[..i].ends_with('!')) => {
                    out.push(&s[start..i]);
                    i += word.len();
                    start = i;
                    continue;
                }
                _ => {}
            }
            i += c.len_utf8();
        }
        out.push(&s[start..]);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = r#"<!doctype html><html><head><title>Shop</title></head><body>
        <div id="main" class="wrap big"><h1>Red <b>shoes</b></h1>
        <ul><li class="p">One<li class="p sale">Two</ul>
        <p>Price <span itemprop="price">9.99</span><p>Second
        <a href="/a" rel="next">A</a><img src="x.png" alt="X"></div></body></html>"#;

    #[test]
    fn a_link_is_found_by_its_place_and_where_it_leads() {
        let html = r#"<html><body><nav class="w-1/2  main"><a href="/a">1</a><a href="/b#x">2</a></nav>
            <p><a href="/b">3</a></p><img srcset="/s.png 1x, /l.png 2x"></body></html>"#;
        let (dom, base) = (Dom::parse(html), Url::parse("https://a.test/dir/").expect("url"));
        let tag = |path: &str, to: &str| {
            let sought = Sought::Link { path: path.into(), to: to.into() };
            dom.tag_of(html, &sought, Some(&base)).and_then(|at| html.get(at))
        };
        let nav = "/html/body/nav[@class='w-1/2 main']/a";
        assert_eq!(tag(nav, "https://a.test/b"), Some(r#"<a href="/b#x">"#));
        assert_eq!(tag("/html/body/p/a", "https://a.test/b"), Some(r#"<a href="/b">"#));
        assert_eq!(tag("/html/body/div/a", "https://a.test/a"), Some(r#"<a href="/a">"#), "the page changed around it");
        assert_eq!(tag("/html/body/p/a", "https://a.test/gone"), Some(r#"<a href="/b">"#), "it leads elsewhere now");
        assert_eq!(tag("/html/body/img", "https://a.test/l.png"), Some(r#"<img srcset="/s.png 1x, /l.png 2x">"#));
        assert_eq!(tag("/html/body/form", "https://a.test/gone"), None);
    }

    #[test]
    fn a_link_paths_tag_is_read_past_its_names() {
        assert_eq!(link_tag("/html/body/div[@class='w-1/2 p-[3px]']/a[@id='x/y']"), "a");
        assert_eq!(link_tag(""), "");
    }

    #[test]
    fn css_selectors_find_the_same_elements_as_their_meaning() {
        let d = Dom::parse(PAGE);
        let text = |sel: &str| d.select(sel).unwrap().iter().map(|&n| d.text_of(n)).collect::<Vec<_>>();
        assert_eq!(text("h1"), vec!["Red shoes"]);
        assert_eq!(text("ul > li"), vec!["One", "Two"]);
        assert_eq!(text("li.sale"), vec!["Two"]);
        assert_eq!(text("#main [itemprop=price]"), vec!["9.99"]);
        assert_eq!(text("li:first-child, a[href^='/']"), vec!["One", "A"]);
        assert_eq!(d.select("div.wrap.big > p").unwrap().len(), 2);
        let nested = Dom::parse("<ul><li id=a>a<ul><li id=b>b</li></ul></li><li id=c>c</li><li id=d>d</li></ul><p id=e>e</p>");
        let ids = |sel: &str| nested.select(sel).unwrap().iter().map(|&n| nested.attr(n, "id").unwrap_or("")).collect::<String>();
        assert_eq!((ids("ul li").as_str(), ids("body > li").as_str(), ids("li > ul > li").as_str()), ("abcd", "", "b"), "a child is nearer than a descendant");
        assert_eq!((ids("#a + li").as_str(), ids("#a ~ li").as_str(), ids("ul + p").as_str()), ("c", "cd", "e"));
        assert!(d.select("a[").is_none());
    }

    #[test]
    fn a_long_descendant_chain_on_a_deep_page_finishes() {
        let d = Dom::parse(&"<div>".repeat(60));
        assert_eq!(d.select("div div").unwrap().len(), 59);
        assert_eq!(d.select("div div div div div div div div").unwrap().len(), 53);
        assert!(d.select("div div div div div div div div span").unwrap().is_empty());
    }

    #[test]
    fn sibling_checks_on_a_wide_list_finish() {
        let d = Dom::parse(&"<i></i>".repeat(20_000));
        assert_eq!(d.select("i:first-child").unwrap().len(), 1);
        assert_eq!(d.select("i:last-child").unwrap().len(), 1);
        assert_eq!(d.select("i + i").unwrap().len(), 19_999);
    }

    #[test]
    fn an_unclosed_row_ends_when_the_next_row_starts() {
        let d = Dom::parse("<table><tr><td>a<tr><th>b<tr><td>c</table>");
        let text = |sel: &str| d.select(sel).unwrap().iter().map(|&n| d.text_of(n)).collect::<Vec<_>>();
        assert_eq!(text("table > tr"), ["a", "b", "c"]);
        assert!(text("tr tr").is_empty(), "no row inside another");
        let nested = Dom::parse("<table><tr><td><table><tr><td>in<tr><td>in2</table>out</table>");
        assert_eq!(nested.select("td > table > tr").unwrap().len(), 2, "a row inside a cell's own table stays there");
    }

    #[test]
    fn a_stray_end_tag_or_block_leaves_a_deep_stack_as_it_was() {
        let deep = "<span>".repeat(2_000);
        let d = Dom::parse(&format!("<p id=a>x{deep}</b>y<p id=b>z"));
        let ids = |sel: &str| d.select(sel).unwrap().iter().map(|&n| d.attr(n, "id").unwrap_or("")).collect::<String>();
        assert_eq!(ids("p"), "ab");
        assert!(d.select("p p").unwrap().is_empty(), "the second paragraph ends the first, it doesn't nest in it");
        assert_eq!(d.select("p#a span").unwrap().len(), 2_000, "a stray end tag closes nothing");
    }

    #[test]
    fn a_closing_slash_only_counts_in_svg() {
        let d = Dom::parse("<div/>text</div><p>out</p><a href=/blog/>link</a><svg><g/><path/>drawn</svg><span/>after</span>");
        let text = |sel: &str| d.select(sel).unwrap().iter().map(|&n| d.text_of(n)).collect::<Vec<_>>();
        assert_eq!(text("div"), ["text"]);
        assert_eq!(text("a"), ["link"], "the slash ends an address, not the link");
        assert_eq!(text("g"), [""]);
        assert_eq!(text("svg"), ["drawn"]);
        assert_eq!(text("span"), ["after"], "and not after the svg");
    }

    #[test]
    fn xpath_returns_nodes_attributes_and_function_values() {
        let d = Dom::parse(PAGE);
        let strings = |x: &str| d.xpath(x).unwrap().iter().map(|v| xpath::string_value(&d, v)).collect::<Vec<_>>();
        assert_eq!(strings("/html/head/title"), vec!["Shop"]);
        assert_eq!(strings("//a/@href"), vec!["/a"]);
        assert_eq!(strings("//li[2]"), vec!["Two"]);
        assert_eq!(strings("//li[contains(@class,'sale')]"), vec!["Two"]);
        assert_eq!(strings("//span[@itemprop='price']/text()"), vec!["9.99"]);
        assert_eq!(strings("count(//li)"), vec!["2"]);
        assert_eq!(strings("//h1 | //title"), vec!["Red shoes", "Shop"]);
        assert!(d.xpath("//li[").is_none());
    }

    #[test]
    fn a_descendant_path_lists_each_node_once() {
        let html = format!("<div>{}</div>", "<i></i>".repeat(50_000));
        let d = Dom::parse(&html);
        let started = std::time::Instant::now();
        let all = d.xpath("//*").unwrap();
        assert!(started.elapsed() < std::time::Duration::from_secs(10), "//* on 50,000 elements should not take quadratic time");
        let distinct: std::collections::HashSet<usize> = all
            .iter()
            .filter_map(|v| match v {
                XValue::Node(n) => Some(*n),
                _ => None,
            })
            .collect();
        assert_eq!(distinct.len(), all.len(), "no node appears twice");
        assert_eq!(d.xpath("//i").unwrap().len(), 50_000);
    }

    #[test]
    fn structure_notes_heads_bodies_and_misplaced_elements() {
        let ok = Dom::parse(PAGE).structure;
        assert_eq!((ok.head_tags, ok.body_tags, ok.head_not_first, ok.invalid_in_head), (1, 1, false, 0));
        let bad = Dom::parse("<body><html><div></div><head><title>x</title><img src=a><meta></head><head></head></html>").structure;
        assert!(bad.body_before_html && bad.head_not_first);
        assert_eq!(bad.head_tags, 2);
        let in_head = Dom::parse("<html><head><title>x</title><img src=a><link></head><body></body></html>").structure;
        assert_eq!(in_head.invalid_in_head, 1);
    }

    #[test]
    fn inner_and_outer_html_round_trip_the_element() {
        let d = Dom::parse("<p class=\"x\">a &amp; <b>b</b><br></p>");
        let p = d.by_tag("p").next().unwrap();
        assert_eq!(d.outer_html(p), "<p class=\"x\">a &amp; <b>b</b><br></p>");
        assert_eq!(d.inner_html(p), "a &amp; <b>b</b><br>");
    }

    #[test]
    fn outer_html_of_a_very_deep_chain_does_not_overflow_the_stack() {
        let depth = 100_000;
        let d = Dom::parse(&"<div>".repeat(depth));
        let outer = d.by_tag("div").next().unwrap();
        let out = d.outer_html(outer);
        assert_eq!(out.len(), depth * "<div></div>".len());
        assert!(out.starts_with("<div><div>") && out.ends_with("</div></div>"));
    }
}
