//! A small, forgiving HTML scanner. It reads the page once, left to right, and keeps the parts an
//! on-page audit needs: titles, meta tags, headings, canonicals, links, images and body text.
//! It isn't a full HTML parser: it never builds a tree and tolerates broken markup.

use crate::config::ContentArea;
use crate::page::{LinkKind, LinkOrigin, OG_TAGS, ShownSize, X_TAGS};

/// One link or resource reference found in the page.
#[derive(Clone, Debug, Default)]
pub struct ScannedLink {
    pub href: String,
    pub anchor: String,
    pub alt: Option<String>,
    pub kind: LinkKindSlot,
    pub nofollow: bool,
    pub has_size_attrs: bool,
    /// An `<img>` with a `title` attribute.
    pub has_title: bool,
    /// An `<a target="_blank">` without `rel="noopener"` or `noreferrer`.
    pub blank_unsafe: bool,
    /// An image listed in a `srcset` (read only when the crawl asks for them).
    pub srcset: bool,
    /// The page area the link sits in ([`ScanRules::position`]); empty when none is asked for.
    pub position: std::sync::Arc<str>,
    /// The link's path: the open elements from `html` down to its own.
    pub path: std::sync::Arc<str>,
    /// The element's `title`, `target` and `rel`.
    pub title: String,
    pub target: String,
    pub rel: String,
    /// Set when the served page is compared with the rendered one.
    pub origin: LinkOrigin,
    /// An image's size by its attributes, and in the rendered page.
    pub shown: Option<Box<ShownSize>>,
}

/// Names the page area a link path is in.
pub type NamePath<'a> = dyn Fn(&str) -> std::sync::Arc<str> + 'a;

/// What a scan makes of the place things have in the page. A link's path is the open elements from
/// `html` down to its own, each with its `id` and `class` (`/html/body/footer[@class='site']/a`).
#[derive(Clone, Copy, Default)]
pub struct ScanRules<'a> {
    /// Whether the link is left out, as if it weren't there.
    pub excluded: Option<&'a dyn Fn(&str) -> bool>,
    /// The name of the page area the link is in.
    pub position: Option<&'a NamePath<'a>>,
    /// The [cleaned](ContentArea::cleaned) content area; the default one when not given.
    pub content: Option<&'a ContentArea>,
}

/// One step of a link path: the tag, then `[@id='…']` and `[@class='…']` when it has them.
pub(crate) fn element_label(name: &str, attrs: &[(String, String)]) -> String {
    let mut s = name.to_string();
    for key in ["id", "class"] {
        if let Some(v) = attr(attrs, key) {
            let v: String = v.split_whitespace().collect::<Vec<_>>().join(" ").replace('\'', "").chars().take(MAX_LABEL).collect();
            if !v.is_empty() {
                s.push_str(&format!("[@{key}='{v}']"));
            }
        }
    }
    s
}

/// The most characters of an `id` or `class` kept in a link path.
const MAX_LABEL: usize = 256;
/// The longest link path, in bytes; elements nested deeper aren't named in it. A page can't make
/// the crawl build paths without limit.
const MAX_PATH: usize = 8 * 1024;

/// The most links of one page given a position: the most a crawl can be set to read from a page.
const MAX_POSITIONS: usize = 50_000;

/// One open element.
struct Open {
    tag: String,
    /// How long the path was before it.
    before: usize,
    /// Whether the content area includes or excludes it.
    included: bool,
    excluded: bool,
}

/// Follows the open elements and applies the [`ScanRules`]. Only one path is held at a time.
struct OpenElements<'a> {
    rules: ScanRules<'a>,
    content: &'a ContentArea,
    open: Vec<Open>,
    /// How many of each tag are open, so an end tag without a start costs nothing to ignore.
    tags: std::collections::HashMap<String, usize>,
    /// How many open elements the content area includes, and excludes.
    included: usize,
    excluded: usize,
    path: String,
}

/// What the rules say of the link an element makes.
#[derive(Default)]
struct Placed {
    left_out: bool,
    position: std::sync::Arc<str>,
    path: std::sync::Arc<str>,
}

impl Placed {
    /// Notes on a link where it is and what its element says of it.
    fn mark(&self, link: &mut ScannedLink, attrs: &[(String, String)]) {
        (link.position, link.path) = (self.position.clone(), self.path.clone());
        let read = |name: &str| attr(attrs, name).map(|v| collapse(&v)).unwrap_or_default();
        (link.title, link.target, link.rel) = (read("title"), read("target"), read("rel"));
    }
}

impl OpenElements<'_> {
    /// Applies the rules to a link on this element, inside the open ones.
    fn place(&mut self, label: &str, links: usize) -> Placed {
        let before = self.path.len();
        self.add(label);
        let left_out = self.rules.excluded.is_some_and(|f| f(&self.path));
        let position = match self.rules.position {
            Some(f) if !left_out && links < MAX_POSITIONS => f(&self.path),
            _ => Default::default(),
        };
        let path = if !left_out && links < MAX_POSITIONS { self.path.as_str().into() } else { Default::default() };
        self.path.truncate(before);
        Placed { left_out, position, path }
    }

    fn add(&mut self, label: &str) {
        if self.path.len() + label.len() < MAX_PATH {
            self.path.push('/');
            self.path.push_str(label);
        }
    }

    fn is_open(&self, tag: &str) -> bool {
        self.tags.get(tag).is_some_and(|n| *n > 0)
    }

    /// [`crate::dom::stays_open`], here.
    fn stays_open(&self, name: &str, slash: bool) -> bool {
        crate::dom::stays_open(name, slash, self.is_open("svg") || self.is_open("math"))
    }

    /// Whether text here counts as the page's content.
    fn in_content(&self) -> bool {
        self.excluded == 0 && (self.included > 0 || self.content.include.is_empty())
    }

    fn truncate(&mut self, i: usize) {
        if let Some(first) = self.open.get(i) {
            self.path.truncate(first.before);
            for e in self.open.drain(i..) {
                self.included -= usize::from(e.included);
                self.excluded -= usize::from(e.excluded);
                if let Some(n) = self.tags.get_mut(&e.tag) {
                    *n -= 1;
                }
            }
        }
    }

    /// Ends what a new `name` element ends implicitly.
    fn implied_end(&mut self, name: &str) {
        // Without one of them open there's nothing to look for, however deep the page is.
        if !crate::dom::ended_by(name).iter().any(|t| self.is_open(t)) {
            return;
        }
        if let Some(i) = crate::dom::implied_end(self.open.iter().map(|e| e.tag.as_str()), name) {
            self.truncate(i);
        }
    }

    /// Whether this element is no content, wherever it is.
    fn leaves_out(&self, name: &str, attrs: &[(String, String)]) -> bool {
        self.content.leaves_out(name, attr(attrs, "class").as_deref(), attr(attrs, "id").as_deref(), attr(attrs, "hidden").is_some())
    }

    fn open(&mut self, name: &str, attrs: &[(String, String)], label: &str) {
        let included = self.content.include.picks(name, attr(attrs, "class").as_deref(), attr(attrs, "id").as_deref());
        let excluded = self.leaves_out(name, attrs);
        self.included += usize::from(included);
        self.excluded += usize::from(excluded);
        *self.tags.entry(name.to_string()).or_default() += 1;
        self.open.push(Open { tag: name.to_string(), before: self.path.len(), included, excluded });
        self.add(label);
    }

    fn close(&mut self, name: &str) {
        if self.tags.get(name).is_some_and(|&n| n > 0)
            && let Some(i) = self.open.iter().rposition(|e| e.tag == name)
        {
            self.truncate(i);
        }
    }
}

/// The image URLs a `srcset` lists: each candidate's URL, before its width or density. As HTML
/// reads it, a URL runs to the next space (so it may hold commas, as a data: URL does) and its
/// descriptors run to the next comma; data: URLs are left out.
pub fn srcset_urls(v: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = v;
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == ',');
        if rest.is_empty() {
            return out;
        }
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let (url, after) = rest.split_at(end);
        let url = url.trim_end_matches(',');
        // A URL that ended in a comma has no descriptors; otherwise skip them to the comma.
        rest = if rest[..end].ends_with(',') { after } else { after.split_once(',').map_or("", |(_, r)| r) };
        if !url.is_empty() && !url.to_ascii_lowercase().starts_with("data:") {
            out.push(url.to_string());
        }
    }
}

/// [`LinkKind`] with a default, so [`ScannedLink`] can derive `Default`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LinkKindSlot(pub Option<LinkKind>);

impl LinkKindSlot {
    pub fn kind(self) -> LinkKind {
        self.0.unwrap_or(LinkKind::Hyperlink)
    }
}

/// What the scanner found.
#[derive(Clone, Debug, Default)]
pub struct Scanned {
    pub titles: Vec<String>,
    pub meta_descriptions: Vec<String>,
    pub meta_keywords: Vec<String>,
    pub meta_robots: Vec<String>,
    pub meta_refresh: Option<String>,
    /// `<meta name="fragment" content="!">`: the page has an escaped-fragment snapshot.
    pub meta_fragment: bool,
    pub h1: Vec<String>,
    pub h2: Vec<String>,
    pub canonicals: Vec<String>,
    pub base_href: Option<String>,
    pub lang: Option<String>,
    pub links: Vec<ScannedLink>,
    pub form_actions: Vec<String>,
    pub word_count: usize,
    pub text_hash: u64,
    /// `<link rel="next">` hrefs, as written.
    pub rel_next: Vec<String>,
    /// `<link rel="prev">` (or `previous`) hrefs, as written.
    pub rel_prev: Vec<String>,
    /// `<link rel="alternate" hreflang>`: (code, href as written).
    pub hreflang: Vec<(String, String)>,
    pub hreflang_outside_head: bool,
    pub empty_hrefs: u32,
    /// A `<title>` found only after `<head>` ended.
    pub title_outside_head: bool,
    /// A meta description in `<body>`.
    pub meta_outside_head: bool,
    /// A canonical link in `<body>`.
    pub canonical_outside_head: bool,
    /// A robots meta tag isn't in the head.
    pub robots_outside_head: bool,
    /// A canonical link carrying `hreflang`, `media`, `lang` or `type`, which a canonical must not.
    pub canonical_invalid_attr: bool,
    /// Open Graph tags (`<meta property="og:...">`): (property, content).
    pub og: Vec<(String, String)>,
    pub og_outside_head: bool,
    /// X (Twitter) card tags (`twitter:...`): (name, content).
    pub x_cards: Vec<(String, String)>,
    /// A card tag written with `property=` instead of `name=`.
    pub x_cards_by_property: bool,
    pub x_cards_outside_head: bool,
    /// Heading levels (1 to 6) in the order they appear.
    pub heading_levels: Vec<u8>,
    /// The text of every h3 to h6.
    pub minor_headings: Vec<String>,
    /// The content area's text, its words one space apart, when it's under [`SHORT_PAGE_WORDS`]
    /// words long.
    pub short_text: Option<String>,
    /// An `<img alt>` inside an `<h1>`.
    pub h1_alt_text: bool,
    /// Script, style and image references written as `//host/path`.
    pub protocol_relative: u32,
    /// Sentences and syllables in the body text, for the reading-ease score.
    pub sentences: usize,
    /// The body text's share of the HTML's characters, in percent.
    pub text_ratio: f32,
    pub syllables: usize,
    pub lorem_ipsum: bool,
    /// `id` attributes and `<a name>` values: the page's bookmarks.
    pub ids: Vec<String>,
    /// `<link rel="amphtml">` href, as written.
    pub amphtml: Option<String>,
    /// What an AMP page must carry.
    pub amp: AmpMarkup,
    /// MinHash of the body text's five-word shingles, for near-duplicate checks.
    pub minhash: Vec<u32>,
}

/// The markup checks for an AMP page.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AmpMarkup {
    /// `<html amp>` or `<html ⚡>`.
    pub html_amp: bool,
    pub doctype_html: bool,
    pub head_tag: bool,
    pub body_tag: bool,
    pub meta_charset_utf8: bool,
    pub meta_viewport: bool,
    pub amp_script: bool,
    pub amp_boilerplate: bool,
    /// Tags AMP doesn't allow (`img`, `iframe`, `video`, `frame`, `object`, `embed`, plain `script`...).
    pub disallowed: u32,
}

/// Values in a near-duplicate signature.
pub const MINHASH_LEN: usize = 64;

/// Fewer words than this have no signature.
pub const SIGNED_WORDS: usize = 5;

/// How many values two signatures share, when both pages have one.
pub fn shared(x: &[u32], y: &[u32]) -> Option<usize> {
    (x.len() == MINHASH_LEN && y.len() == MINHASH_LEN).then(|| x.iter().zip(y).filter(|(x, y)| x == y).count())
}

fn minhash(words: &[&str]) -> Vec<u32> {
    if words.len() < SIGNED_WORDS {
        return Vec::new();
    }
    let mut sig = vec![u32::MAX; MINHASH_LEN];
    for w in words.windows(SIGNED_WORDS) {
        let base = fnv1a(w.join(" ").to_lowercase().as_bytes());
        for (k, slot) in sig.iter_mut().enumerate() {
            // One cheap hash per slot: mix the shingle hash with the slot number.
            let h = (base ^ (k as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)).wrapping_mul(0xff51_afd7_ed55_8ccd);
            let h = (h ^ (h >> 33)) as u32;
            if h < *slot {
                *slot = h;
            }
        }
    }
    sig
}

#[derive(Default)]
struct Captures {
    title: Option<String>,
    h1: Option<String>,
    h2: Option<String>,
    /// An h3 to h6.
    minor: Option<String>,
    anchor: Option<ScannedLink>,
    /// Body text of the content area.
    content: String,
}

/// A page with fewer words may be no more than a message saying it wasn't found.
const SHORT_PAGE_WORDS: usize = 500;

/// Scans `html` and returns its SEO elements.
pub fn scan(html: &str) -> Scanned {
    scan_with(html, ScanRules::default())
}

/// [`scan`], applying `rules` to each link by its place in the page.
pub fn scan_with(html: &str, rules: ScanRules<'_>) -> Scanned {
    let mut out = Scanned::default();
    let mut cap = Captures::default();
    let mut body_text = String::new();
    let mut in_head = true;
    let b = html.as_bytes();
    let mut i = 0;
    let mut text_start = 0;
    let default;
    let content = match rules.content {
        Some(c) => c,
        None => {
            default = ContentArea::default();
            &default
        }
    };
    let mut place = OpenElements { rules, content, open: Vec::new(), tags: Default::default(), included: 0, excluded: 0, path: String::new() };
    while i < b.len() {
        if b.get(i) != Some(&b'<') {
            i += 1;
            continue;
        }
        if i > text_start {
            text(&html[text_start..i], &mut cap, &mut body_text, in_head, place.in_content());
        }
        let rest = &html[i..];
        if rest.starts_with("<!--") {
            i = rest.find("-->").map(|e| i + e + 3).unwrap_or(b.len());
        } else if rest.starts_with("<!") || rest.starts_with("<?") {
            i = rest.find('>').map(|e| i + e + 1).unwrap_or(b.len());
        } else if rest.starts_with("</") {
            let end = rest.find('>').map(|e| i + e + 1).unwrap_or(b.len());
            let name = tag_name(tag_body(&html[i + 2..end]));
            close(&name, &mut cap, &mut out, &mut in_head);
            place.close(&name);
            i = end;
        } else if rest.as_bytes().get(1).is_some_and(|c| c.is_ascii_alphabetic()) {
            let end = tag_end(b, i + 1);
            let inner = tag_body(&html[i + 1..end]);
            let name = tag_name(inner);
            let attrs = attributes(inner.get(name.len()..).unwrap_or(""));
            i = end;
            // The element's step in the path, and what the rules say of a link on it.
            let mut placed = Placed::default();
            place.implied_end(&name);
            let label = element_label(&name, &attrs);
            let astray = uncrawlable(&name, &attrs);
            if matches!(name.as_str(), "a" | "img" | "amp-img" | "source" | "link" | "script" | "iframe" | "video" | "audio" | "embed" | "param")
                || !astray.is_empty()
            {
                placed = place.place(&label, out.links.len());
            }
            amp_marks(&name, &attrs, &mut out.amp);
            if name == "script" || name == "style" {
                i = raw_element(html, i, &name, &attrs, &placed, &mut out);
            } else {
                if place.content.alt_text
                    && matches!(name.as_str(), "img" | "amp-img")
                    && place.in_content()
                    && let Some(alt) = attr(&attrs, "alt")
                    && !place.leaves_out(&name, &attrs)
                {
                    cap.content.push(' ');
                    cap.content.push_str(&alt);
                }
                let before = (out.links.len(), out.protocol_relative, out.empty_hrefs);
                open(&name, &attrs, &mut cap, &mut out, &mut in_head);
                if placed.left_out {
                    // As if the link weren't there; the element's own id and the like still count.
                    if name == "a" {
                        // What it pushed is the unclosed link before it, which stays.
                        cap.anchor = None;
                    } else {
                        out.links.truncate(before.0);
                    }
                    (out.protocol_relative, out.empty_hrefs) = (before.1, before.2);
                } else if name == "a" {
                    if let Some(a) = &mut cap.anchor {
                        placed.mark(a, &attrs);
                    }
                } else {
                    let media = [("video", LinkKind::Video), ("audio", LinkKind::Audio)].into_iter().find(|(t, _)| *t == name || place.is_open(t));
                    out.links.extend(embedded(&name, &attrs, media.map(|(_, k)| k)));
                    if let Some(added) = out.links.get_mut(before.0..) {
                        for l in added {
                            placed.mark(l, &attrs);
                        }
                    }
                }
                if !placed.left_out {
                    let kind = LinkKindSlot(Some(LinkKind::Uncrawlable));
                    out.links.extend(astray.into_iter().map(|href| {
                        let mut link = ScannedLink { href, kind, ..ScannedLink::default() };
                        placed.mark(&mut link, &attrs);
                        link
                    }));
                }
                if place.stays_open(&name, inner.ends_with('/')) {
                    place.open(&name, &attrs, &label);
                }
            }
        } else {
            i += 1;
            continue;
        }
        text_start = i;
    }
    if text_start < b.len() {
        text(&html[text_start..], &mut cap, &mut body_text, in_head, place.in_content());
    }
    if let Some(a) = cap.anchor.take() {
        out.links.push(a);
    }
    // One element can make several links, so the limit is settled here.
    for l in out.links.iter_mut().skip(MAX_POSITIONS) {
        l.position = Default::default();
    }
    let words: Vec<&str> = body_text.split_whitespace().filter(|w| w.chars().any(char::is_alphanumeric)).collect();
    // Word count, readability and near duplicates read the content area; the exact-duplicate hash covers the whole body.
    let content: Vec<&str> = cap.content.split_whitespace().filter(|w| w.chars().any(char::is_alphanumeric)).collect();
    out.word_count = content.len();
    out.short_text = (content.len() < SHORT_PAGE_WORDS).then(|| collapse(&cap.content));
    out.syllables = content.iter().map(|w| syllables(w)).sum();
    out.sentences = sentence_count(&cap.content);
    let read: usize = body_text.split_whitespace().map(|w| w.chars().count() + 1).sum();
    out.text_ratio = read.saturating_sub(1) as f32 * 100.0 / html.chars().count().max(1) as f32;
    out.lorem_ipsum = body_text.to_lowercase().contains("lorem ipsum");
    out.minhash = minhash(&content);
    out.amp.doctype_html = html.trim_start().get(..15).is_some_and(|d| d.eq_ignore_ascii_case("<!doctype html>"));
    out.text_hash = fnv1a(words.join(" ").as_bytes());
    out
}

/// Where a start tag ends: the `>` that isn't inside a quoted attribute value.
/// A tag without its closing `>`, which a page cut off inside the tag doesn't have.
pub(crate) fn tag_body(tag: &str) -> &str {
    tag.strip_suffix('>').unwrap_or(tag)
}

pub(crate) fn tag_end(b: &[u8], from: usize) -> usize {
    let mut quote: Option<u8> = None;
    // Right after the `=` of an attribute, where a quoted value may start.
    let mut value_start = false;
    // Inside an unquoted value, which runs to whitespace or `>`.
    let mut unquoted = false;
    let mut j = from;
    while let Some(&c) = b.get(j) {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == b'>' => return j + 1,
            None if c.is_ascii_whitespace() => unquoted = false,
            None if unquoted => {}
            None if value_start && (c == b'"' || c == b'\'') => {
                quote = Some(c);
                value_start = false;
            }
            None if value_start => {
                value_start = false;
                unquoted = true;
            }
            None if c == b'=' => value_start = true,
            None => {}
        }
        j += 1;
    }
    b.len()
}

pub(crate) fn find_ci(hay: &str, from: usize, needle: &str) -> Option<usize> {
    let h = hay.as_bytes();
    let n = needle.as_bytes();
    if n.is_empty() || h.len() < n.len() {
        return None;
    }
    (from..=h.len() - n.len()).find(|&k| h.get(k..k + n.len()).is_some_and(|window| window.eq_ignore_ascii_case(n)))
}

pub(crate) fn tag_name(inner: &str) -> String {
    inner.trim_start().chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == ':').collect::<String>().to_ascii_lowercase()
}

/// Parses `name="value" name='value' name=value name` pairs; names are lower-cased.
pub(crate) fn attributes(s: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let c: Vec<char> = s.chars().collect();
    // The character at `i`, if the string reaches that far; the scan below reads through this.
    let at = |i: usize| c.get(i).copied();
    // The characters from `from` up to `to`.
    let span = |from: usize, to: usize| c.get(from..to).unwrap_or_default().iter().collect::<String>();
    let mut i = 0;
    while i < c.len() {
        while at(i).is_some_and(|ch| ch.is_whitespace() || ch == '/') {
            i += 1;
        }
        let start = i;
        while at(i).is_some_and(|ch| !ch.is_whitespace() && ch != '=' && ch != '>' && ch != '/') {
            i += 1;
        }
        if i == start {
            i += 1;
            continue;
        }
        let name = span(start, i).to_ascii_lowercase();
        while at(i).is_some_and(char::is_whitespace) {
            i += 1;
        }
        let mut value = String::new();
        if at(i) == Some('=') {
            i += 1;
            while at(i).is_some_and(char::is_whitespace) {
                i += 1;
            }
            if let Some(q) = at(i).filter(|&ch| ch == '"' || ch == '\'') {
                i += 1;
                let vs = i;
                while at(i).is_some_and(|ch| ch != q) {
                    i += 1;
                }
                value = span(vs, i);
                i += 1;
            } else {
                let vs = i;
                while at(i).is_some_and(|ch| !ch.is_whitespace() && ch != '>') {
                    i += 1;
                }
                value = span(vs, i);
            }
        }
        out.push((name, decode_entities(&value)));
    }
    out
}

/// A script or style element: a script's `src` is a link, and its body is no HTML. Returns where the
/// body ends.
fn raw_element(html: &str, i: usize, name: &str, attrs: &[(String, String)], placed: &Placed, out: &mut Scanned) -> usize {
    if name == "script"
        && !placed.left_out
        && let Some(src) = attr(attrs, "src")
    {
        if src.trim_start().starts_with("//") {
            out.protocol_relative += 1;
        }
        let mut link = ScannedLink { href: src, kind: LinkKindSlot(Some(LinkKind::JavaScript)), ..ScannedLink::default() };
        placed.mark(&mut link, attrs);
        out.links.push(link);
    }
    find_ci(html, i, &format!("</{name}")).unwrap_or(html.len())
}

/// What AMP makes of one start tag: a script the AMP runtime loads, the AMP boilerplate style, and
/// any script that AMP does not allow.
fn amp_marks(name: &str, attrs: &[(String, String)], amp: &mut AmpMarkup) {
    if name == "script"
        && !attrs.iter().any(|(n, v)| {
            (n == "type" && v.trim().eq_ignore_ascii_case("application/ld+json"))
                || n == "custom-element"
                || n == "custom-template"
                || (n == "src" && v.contains("cdn.ampproject.org"))
        })
    {
        amp.disallowed += 1;
    }
    if name == "script" && attr(attrs, "src").is_some_and(|s| s.trim() == "https://cdn.ampproject.org/v0.js") && attrs.iter().any(|(n, _)| n == "async") {
        amp.amp_script = true;
    }
    if name == "style" && attrs.iter().any(|(n, _)| n == "amp-boilerplate") {
        amp.amp_boilerplate = true;
    }
}

fn attr(attrs: &[(String, String)], name: &str) -> Option<String> {
    attrs.iter().find(|(n, _)| n == name).map(|(_, v)| v.clone())
}

fn open(name: &str, attrs: &[(String, String)], cap: &mut Captures, out: &mut Scanned, in_head: &mut bool) {
    if let Some(id) = attr(attrs, "id").filter(|i| !i.is_empty()) {
        out.ids.push(id);
    }
    if name == "a"
        && let Some(n) = attr(attrs, "name").filter(|i| !i.is_empty())
    {
        out.ids.push(n);
    }
    if matches!(name, "img" | "iframe" | "video" | "audio" | "frame" | "frameset" | "object" | "param" | "applet" | "embed") {
        out.amp.disallowed += 1;
    }
    if let Some(level) = name.strip_prefix('h').and_then(|n| n.parse::<u8>().ok()).filter(|l| (1..=6).contains(l)) {
        out.heading_levels.push(level);
    }
    match name {
        "html" => {
            out.lang = attr(attrs, "lang");
            out.amp.html_amp = attrs.iter().any(|(n, _)| n == "amp" || n == "⚡");
        }
        "head" => out.amp.head_tag = true,
        "body" => {
            out.amp.body_tag = true;
            *in_head = false;
        }
        "title" if out.titles.is_empty() || *in_head => {
            if !*in_head {
                out.title_outside_head = true;
            }
            cap.title = Some(String::new());
        }
        "h1" => {
            if let Some(t) = cap.h1.replace(String::new()) {
                out.h1.push(collapse(&t));
            }
        }
        "h2" => {
            if let Some(t) = cap.h2.replace(String::new()) {
                out.h2.push(collapse(&t));
            }
        }
        "h3" | "h4" | "h5" | "h6" => cap.minor = Some(String::new()),
        "base" if out.base_href.is_none() => out.base_href = attr(attrs, "href"),
        "meta" => meta(attrs, out, *in_head),
        "link" => link_tag(attrs, out, *in_head),
        "a" => {
            if let Some(prev) = cap.anchor.take() {
                out.links.push(prev);
            }
            let href = attr(attrs, "href");
            if href.as_deref().is_some_and(|h| h.trim().is_empty()) {
                out.empty_hrefs += 1;
            } else if let Some(href) = href.filter(|h| !is_script(h)) {
                let rel = attr(attrs, "rel").unwrap_or_default().to_ascii_lowercase();
                let nofollow = rel.contains("nofollow");
                let blank_unsafe =
                    attr(attrs, "target").is_some_and(|t| t.trim().eq_ignore_ascii_case("_blank")) && !rel.contains("noopener") && !rel.contains("noreferrer");
                cap.anchor = Some(ScannedLink { href, nofollow, blank_unsafe, kind: LinkKindSlot(Some(LinkKind::Hyperlink)), ..ScannedLink::default() });
            }
        }
        "img" | "amp-img" => {
            let src = attr(attrs, "src").or_else(|| attr(attrs, "data-src"));
            if let Some(src) = src {
                let alt = attr(attrs, "alt");
                if let (Some(a), Some(alt)) = (cap.anchor.as_mut(), alt.as_ref()) {
                    a.alt = Some(alt.clone());
                }
                if let (Some(h), Some(alt)) = (cap.h1.as_mut(), alt.as_ref())
                    && !alt.trim().is_empty()
                {
                    out.h1_alt_text = true;
                    h.push(' ');
                    h.push_str(alt);
                }
                if src.trim_start().starts_with("//") {
                    out.protocol_relative += 1;
                }
                let (width, height) = (attr(attrs, "width"), attr(attrs, "height"));
                let has_size_attrs = width.is_some() && height.is_some();
                let attributes = width.as_deref().and_then(pixels).zip(height.as_deref().and_then(pixels));
                let shown = attributes.is_some().then(|| Box::new(ShownSize { attributes, ..ShownSize::default() }));
                let has_title = attr(attrs, "title").is_some_and(|t| !t.trim().is_empty());
                out.links.push(ScannedLink {
                    href: src,
                    alt,
                    has_size_attrs,
                    has_title,
                    shown,
                    kind: LinkKindSlot(Some(LinkKind::Image)),
                    ..ScannedLink::default()
                });
            }
            srcset(attrs, out);
        }
        "source" => srcset(attrs, out),
        "form" => {
            if let Some(a) = attr(attrs, "action") {
                out.form_actions.push(a);
            }
        }
        _ => {}
    }
}

/// What an element shows in the page from a URL of its own: an iframe's page, a video, an audio or
/// a plugin's file. `media` is the kind of the video or audio element it is, or is in.
fn embedded(name: &str, attrs: &[(String, String)], media: Option<LinkKind>) -> Option<ScannedLink> {
    let (kind, source) = match name {
        "iframe" => (LinkKind::Iframe, "src"),
        "video" | "audio" | "source" => (media?, "src"),
        "embed" => (LinkKind::Swf, "src"),
        "param" if attr(attrs, "name")?.trim().eq_ignore_ascii_case("movie") => (LinkKind::Swf, "value"),
        _ => return None,
    };
    let href = attr(attrs, source).filter(|h| !h.trim().is_empty() && !is_script(h))?;
    Some(ScannedLink { href, kind: LinkKindSlot(Some(kind)), ..ScannedLink::default() })
}

fn is_script(href: &str) -> bool {
    href.trim_start().get(..11).is_some_and(|s| s.eq_ignore_ascii_case("javascript:"))
}

/// Elements whose `href` is a link, a resource or part of a drawing, as HTML and SVG have it.
const HREF_ELEMENTS: [&str; 17] = [
    "a",
    "area",
    "link",
    "base",
    "image",
    "use",
    "script",
    "pattern",
    "lineargradient",
    "radialgradient",
    "textpath",
    "mpath",
    "feimage",
    "set",
    "animate",
    "animatemotion",
    "animatetransform",
];

/// The addresses an element leads to in ways search engines don't follow: an `href` where HTML has
/// none, a click handler or `javascript:` link that goes to a page, or a router's attribute.
fn uncrawlable(name: &str, attrs: &[(String, String)]) -> Vec<String> {
    let mut out = Vec::new();
    for (n, v) in attrs {
        match n.as_str() {
            "href" if is_script(v) => out.extend(script_target(v)),
            "href" if !HREF_ELEMENTS.contains(&name) => out.push(v.clone()),
            "onclick" => out.extend(script_target(v)),
            // A framework that also writes the href made a link that can be followed.
            "routerlink" if attr(attrs, "href").is_none_or(|h| h.trim().is_empty()) => out.push(v.clone()),
            _ => {}
        }
    }
    out.retain(|h| !h.trim().is_empty());
    out
}

/// The address a piece of JavaScript goes to: by setting the location, through the history, or by
/// calling a router with the address written out.
fn script_target(js: &str) -> Option<String> {
    use std::sync::LazyLock;
    const QUOTED: &str = r#"(?:'([^']*)'|"([^"]*)")"#;
    static PATTERNS: LazyLock<Vec<regex::Regex>> = LazyLock::new(|| {
        [
            format!(r"(?i)(?:^|[^\w$-])location(?:\s*\.\s*href)?\s*=\s*{QUOTED}"),
            format!(r"(?i)\b(?:location\s*\.\s*(?:assign|replace)|router\s*\.\s*push|navigate|navigateTo|goTo|routeTo|redirect)\s*\(\s*{QUOTED}"),
            format!(r"(?i)\bhistory\s*\.\s*(?:push|replace)State\s*\(.*,\s*{QUOTED}\s*\)"),
        ]
        .iter()
        .filter_map(|p| regex::Regex::new(p).ok())
        .collect()
    });
    PATTERNS.iter().find_map(|p| {
        let found = p.captures(js)?;
        found.get(1).or(found.get(2)).map(|m| m.as_str().to_string())
    })
}

/// Whether a `<link media>` is for small screens: `screen`, no wider than 640 pixels at most.
pub fn is_mobile_media(media: &str) -> bool {
    let m = media.to_ascii_lowercase();
    let widest = m.split_once("max-width").map(|(_, rest)| rest.trim_start_matches([':', ' ']));
    let pixels = widest.and_then(|w| w.split(|c: char| !c.is_ascii_digit()).next()).and_then(|n| n.parse::<u32>().ok());
    m.contains("screen") && pixels.is_some_and(|p| p <= 640)
}

/// The pixels a `width` or `height` attribute gives: its leading digits, unless it is a share of the page.
fn pixels(value: &str) -> Option<u32> {
    let v = value.trim();
    let digits = v.split(|c: char| !c.is_ascii_digit()).next()?;
    digits.parse().ok().filter(|_| !v.ends_with('%'))
}

/// The images an `<img>` or `<source>` lists in `srcset`.
fn srcset(attrs: &[(String, String)], out: &mut Scanned) {
    if let Some(v) = attr(attrs, "srcset") {
        let image = LinkKindSlot(Some(LinkKind::Image));
        out.links.extend(srcset_urls(&v).into_iter().map(|href| ScannedLink { href, kind: image, srcset: true, ..ScannedLink::default() }));
    }
}

/// Notes an Open Graph or X Card tag, named by `property` or `name` alike.
fn social_tag(attrs: &[(String, String)], content: &str, out: &mut Scanned, in_head: bool) {
    let named = |by: &str| attr(attrs, by).map(|n| n.trim().to_ascii_lowercase());
    let property = named("property");
    let name = named("name").filter(|n| Some(n) != property.as_ref());
    for (n, by_property) in property.map(|n| (n, true)).into_iter().chain(name.map(|n| (n, false))) {
        if n.starts_with("og:") {
            out.og_outside_head |= !in_head && OG_TAGS.contains(&n.as_str());
            out.og.push((n, collapse(content)));
        } else if n.starts_with("twitter:") {
            let known = X_TAGS.contains(&n.as_str());
            out.x_cards_outside_head |= !in_head && known;
            out.x_cards_by_property |= by_property && known;
            out.x_cards.push((n, collapse(content)));
        }
    }
}

fn meta(attrs: &[(String, String)], out: &mut Scanned, in_head: bool) {
    let content = attr(attrs, "content").unwrap_or_default();
    if attr(attrs, "charset").is_some_and(|c| c.trim().eq_ignore_ascii_case("utf-8")) {
        out.amp.meta_charset_utf8 = true;
    }
    if attr(attrs, "name").is_some_and(|n| n.trim().eq_ignore_ascii_case("viewport")) && content.replace(' ', "").contains("width=device-width") {
        out.amp.meta_viewport = true;
    }
    if attr(attrs, "content").is_some() {
        social_tag(attrs, &content, out, in_head);
    }
    if let Some(n) = attr(attrs, "name") {
        let n = n.trim().to_ascii_lowercase();
        match n.as_str() {
            "description" => {
                out.meta_outside_head |= !in_head;
                out.meta_descriptions.push(collapse(&content));
            }
            "keywords" => out.meta_keywords.push(collapse(&content)),
            "robots" | "googlebot" => {
                out.meta_robots.push(collapse(&content));
                out.robots_outside_head |= !in_head;
            }
            "fragment" => out.meta_fragment |= content.trim() == "!",
            _ => {}
        }
    }
    if attr(attrs, "http-equiv").is_some_and(|h| h.eq_ignore_ascii_case("refresh")) {
        out.meta_refresh = Some(content);
    }
}

/// What a canonical link may not carry: it would then be about another version of the page.
pub const CANONICAL_INVALID: [&str; 4] = ["hreflang", "media", "lang", "type"];

fn link_tag(attrs: &[(String, String)], out: &mut Scanned, in_head: bool) {
    let rel = attr(attrs, "rel").unwrap_or_default().to_ascii_lowercase();
    let Some(href) = attr(attrs, "href") else { return };
    let has = |name: &str| rel.split_whitespace().any(|r| r == name);
    if has("next") {
        out.rel_next.push(href.clone());
    }
    if has("prev") || has("previous") {
        out.rel_prev.push(href.clone());
    }
    if has("alternate")
        && let Some(code) = attr(attrs, "hreflang")
    {
        out.hreflang.push((code.trim().to_string(), href.clone()));
        if !in_head {
            out.hreflang_outside_head = true;
        }
    }
    if has("amphtml") {
        out.amphtml = Some(href.clone());
    }
    if has("canonical") {
        out.canonical_outside_head |= !in_head;
        out.canonical_invalid_attr |= CANONICAL_INVALID.iter().any(|a| attr(attrs, a).is_some());
        out.canonicals.push(href);
    } else if has("preload") && attr(attrs, "as").is_some_and(|a| a.trim().eq_ignore_ascii_case("font")) {
        out.links.push(ScannedLink { href, kind: LinkKindSlot(Some(LinkKind::Font)), ..ScannedLink::default() });
    } else if has("stylesheet") {
        if href.trim_start().starts_with("//") {
            out.protocol_relative += 1;
        }
        out.links.push(ScannedLink { href, kind: LinkKindSlot(Some(LinkKind::Css)), ..ScannedLink::default() });
    }
}

fn close(name: &str, cap: &mut Captures, out: &mut Scanned, in_head: &mut bool) {
    match name {
        "head" => *in_head = false,
        "title" => {
            if let Some(t) = cap.title.take() {
                out.titles.push(collapse(&t));
            }
        }
        "h1" => {
            if let Some(t) = cap.h1.take() {
                out.h1.push(collapse(&t));
            }
        }
        "h2" => {
            if let Some(t) = cap.h2.take() {
                out.h2.push(collapse(&t));
            }
        }
        "h3" | "h4" | "h5" | "h6" => {
            if let Some(t) = cap.minor.take() {
                out.minor_headings.push(collapse(&t));
            }
        }
        "a" => {
            if let Some(mut a) = cap.anchor.take() {
                a.anchor = collapse(&a.anchor);
                out.links.push(a);
            }
        }
        _ => {}
    }
}

fn text(raw: &str, cap: &mut Captures, body: &mut String, in_head: bool, in_content: bool) {
    let t = decode_entities(raw);
    for buf in [&mut cap.title, &mut cap.h1, &mut cap.h2, &mut cap.minor].into_iter().flatten() {
        buf.push_str(&t);
    }
    if let Some(a) = cap.anchor.as_mut() {
        a.anchor.push_str(&t);
    }
    if !in_head && cap.title.is_none() {
        body.push(' ');
        body.push_str(&t);
        if in_content {
            cap.content.push(' ');
            cap.content.push_str(&t);
        }
    }
}

/// Syllables in one word, counted as runs of vowels (an estimate that works for English and
/// Turkish alike); every word has at least one.
fn syllables(word: &str) -> usize {
    let mut n = 0;
    let mut prev = false;
    for c in word.chars().flat_map(char::to_lowercase) {
        let v = "aeiouyıöüâîûéèêàáíóú".contains(c);
        if v && !prev {
            n += 1;
        }
        prev = v;
    }
    n.max(1)
}

/// Sentences in the body text: what stands between `.`, `?`, `!`, `:` and line ends, blank parts
/// left out; at least one. The original counts the same way, so `3.14` ends a sentence too.
fn sentence_count(text: &str) -> usize {
    text.split(['.', '?', '!', ':', '\n', '\r']).filter(|s| !s.trim().is_empty()).count().max(1)
}

/// Collapses runs of whitespace into single spaces and trims the ends. Characters that only say
/// where a word may break (soft hyphen, zero-width space) aren't shown, so they're left out.
pub fn collapse(s: &str) -> String {
    let shown = s.replace(['\u{ad}', '\u{200b}'], "");
    shown.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Decodes the named and numeric character references that end with `;`. One HTML doesn't have
/// stays as written, and so does the `&copy=` of an address.
pub fn decode_entities(s: &str) -> String {
    html_escape::decode_html_entities(s).into_owned()
}

/// 64-bit FNV-1a, used to spot exact duplicate content.
pub fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The links left in `html` when `excluded` paths are left out, and every path asked about.
    fn filtered(html: &str, excluded: &str) -> (Vec<String>, Vec<String>) {
        let asked = std::cell::RefCell::new(Vec::new());
        let test = |p: &str| {
            asked.borrow_mut().push(p.to_string());
            !excluded.is_empty() && p.contains(excluded)
        };
        let s = scan_with(html, ScanRules { excluded: Some(&test), position: None, content: None });
        (s.links.into_iter().map(|l| l.href).collect(), asked.into_inner())
    }

    #[test]
    fn the_text_ratio_is_the_shown_characters_over_all() {
        let html = "<html><head><title>no</title><script>var x;</script></head><body><p>caf\u{e9}</p> <p>now</p></body></html>";
        let wanted = 8.0 * 100.0 / html.chars().count() as f32;
        assert!((scan(html).text_ratio - wanted).abs() < 0.001, "{}", scan(html).text_ratio);
    }

    #[test]
    fn the_first_base_with_an_href_wins() {
        assert_eq!(scan(r#"<base href="/en/"><base target="_blank"><base href="/fr/"><a href="x">x</a>"#).base_href.as_deref(), Some("/en/"));
        assert_eq!(scan(r#"<base target="_blank"><base href="/en/">"#).base_href.as_deref(), Some("/en/"));
    }

    #[test]
    fn character_references_are_decoded_and_unknown_ones_kept() {
        assert_eq!(decode_entities("caf&eacute; &#x2019; &rarr; R&D &nosuch; ?a=1&copy=2"), "café ’ → R&D &nosuch; ?a=1&copy=2");
        assert_eq!(decode_entities("&CounterClockwiseContourIntegral;"), "∳", "long names too");
        assert_eq!(collapse(&decode_entities("Web&shy;Assembly&nbsp; 2")), "WebAssembly 2");
    }

    #[test]
    fn a_link_path_lists_the_elements_the_link_sits_in() {
        let (_, paths) = filtered(
            r#"<html><body><nav id="top"><ul><li><a href="/a">a</a><li><a href="/b">b</a></ul></nav>
            <div class="main  wide"><p>text<br><img src="/i.png"></p></div>
            <footer class='site'><a href="/c"><img src="/f.png"></a></footer></body></html>"#,
            "",
        );
        let want = [
            "/html/body/nav[@id='top']/ul/li/a",
            "/html/body/nav[@id='top']/ul/li/a",
            "/html/body/div[@class='main wide']/p/img",
            "/html/body/footer[@class='site']/a",
            "/html/body/footer[@class='site']/a/img",
        ];
        assert_eq!(paths, want, "a new <li> closes the last one, and <br> doesn't stay open");
    }

    #[test]
    fn an_excluded_link_path_ends_where_its_element_does() {
        let (links, _) = filtered(r#"<ul><li class="menu"><p>first<a href="/x">x</a><li><a href="/keep">keep</a></ul>"#, "menu");
        assert_eq!(links, ["/keep"], "a new <li> ends the last one and the <p> open in it");
        let (links, _) = filtered(r#"<ul><li class="menu">a<ul><li><a href="/inner">i</a></ul></ul>"#, "menu");
        assert!(links.is_empty(), "a nested list's <li> doesn't end the outer one");
    }

    #[test]
    fn the_content_area_decides_what_is_read_as_content() {
        use crate::config::ElementList;
        let page = |legal: &str| {
            format!(
                r#"<html><body><nav>menu words</nav><div id="post"><p>one two three four five six <span class="ad big">buy now</span></p></div>
                <div class="legal small">{legal}</div><footer>end</footer></body></html>"#
            )
        };
        let read = |html: &str, area: &ContentArea| scan_with(html, ScanRules { content: Some(&area.cleaned()), ..ScanRules::default() });
        let list = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let (a, b) = (page("all rights reserved by the first company"), page("other terms apply to everything shown here today"));
        let default = ContentArea::default();
        assert_eq!(read(&a, &default).word_count, 8 + 7, "without nav and footer");
        assert_ne!(read(&a, &default).minhash, read(&b, &default).minhash);

        let mut no_legal = default.clone();
        no_legal.exclude.classes = list(&[".legal", " "]);
        assert_eq!(read(&a, &no_legal).word_count, 8, "a class is left out, with or without its dot");
        assert_eq!(read(&a, &no_legal).minhash, read(&b, &no_legal).minhash, "so the pages are near duplicates");
        assert_ne!(read(&a, &no_legal).text_hash, read(&b, &no_legal).text_hash, "but not exact ones");

        let only = ContentArea {
            include: ElementList { ids: list(&["#post"]), ..ElementList::default() },
            exclude: ElementList { classes: list(&["ad"]), ..ElementList::default() },
            ..ContentArea::default()
        };
        assert_eq!(read(&a, &only).word_count, 6, "only what's included, less what's excluded in it");
        let everything = ContentArea { exclude: ElementList::default(), ..ContentArea::default() };
        assert_eq!(read(&a, &everything).word_count, 2 + 8 + 7 + 1);
        let upper = ContentArea { include: ElementList { elements: list(&["NAV"]), ..ElementList::default() }, ..everything };
        assert_eq!(read(&a, &upper).word_count, 2, "tags ignore case");

        let words = |body: &str, area: &ContentArea| read(&format!("<html><body>{body}</body></html>"), area).word_count;
        assert_eq!(words("<nav/>menu</nav>main", &default), 1, "a slash doesn't close an HTML element");
        assert_eq!(words("<div><nav>menu</div>main", &default), 1, "an unclosed element ends with the one around it");
        let closed_tab = r#"main <div hidden>closed tab</div><img alt="red shoes" src=a><nav><img alt=logo src=b></nav><img hidden alt=c src=c>"#;
        assert_eq!(words(closed_tab, &default), 3, "hidden elements count, alt text doesn't");
        assert_eq!(words(closed_tab, &ContentArea { hidden: false, ..default.clone() }), 1);
        assert_eq!(words(closed_tab, &ContentArea { alt_text: true, ..default.clone() }), 3 + 2 + 1, "not in what's left out");
        assert_eq!(words(closed_tab, &ContentArea { alt_text: true, hidden: false, ..default.clone() }), 1 + 2);
        let icons = ContentArea { exclude: ElementList { classes: list(&["icon"]), ..ElementList::default() }, ..ContentArea::default() };
        assert_eq!(words(r#"<svg><g class="icon"/><text>label</text></svg>main"#, &icons), 2, "but it closes an SVG one");
        assert_eq!(words("<div class='icon\u{a0}set'>a</div><div class='big\ticon'>b</div>main", &icons), 2, "classes split as HTML splits them");
    }

    #[test]
    fn links_are_put_in_the_default_page_areas() {
        let rules = crate::rules::UrlRules::compile(&crate::CrawlConfig::default()).expect("defaults");
        let position = |p: &str| rules.link_position(p);
        let s = scan_with(
            r#"<html><head><link rel="stylesheet" href="/s.css"><script src="/s.js"></script></head><body>
            <header class="top"><a href="/logo"><img src="/l.png"></a><nav><a href="/menu">m</a></nav></header>
            <main><a href="/post">p</a><div class="my-sidebar"><a href="/side">s</a></div></main>
            <aside><a href="/aside">a</a></aside><footer><a href="/legal">l</a></footer>"#,
            ScanRules { excluded: None, position: Some(&position), content: None },
        );
        let got: Vec<(&str, &str)> = s.links.iter().map(|l| (l.href.as_str(), &*l.position)).collect();
        for want in [
            ("/s.css", "Head"),
            ("/s.js", "Head"),
            ("/logo", "Header"),
            ("/l.png", "Header"),
            ("/menu", "Navigation"),
            ("/post", "Content"),
            ("/side", "Sidebar"),
            ("/aside", "Sidebar"),
            ("/legal", "Footer"),
        ] {
            assert!(got.contains(&want), "{want:?} in {got:?}");
        }
        assert_eq!(&*rules.link_position("/html[@class='no-js w-1/2']/head[@id='h']/script"), "Head", "with attributes on the way");
    }

    #[test]
    fn googlebot_meta_robots_count_like_robots() {
        let s = scan(r#"<html><head><meta name="googlebot" content="noindex"></head></html>"#);
        assert_eq!(s.meta_robots, vec!["noindex".to_string()]);
    }

    #[test]
    fn very_deep_nesting_still_closes() {
        let html = format!("<nav>{}<a href=\"/in\">i</a>{}</nav><a href=\"/out\">o</a>", "<div>".repeat(2_000), "</div>".repeat(2_000));
        assert_eq!(filtered(&html, "/nav").0, ["/out"]);
    }

    #[test]
    fn scripts_and_stray_end_tags_do_not_close_an_open_element() {
        let html = format!(r#"{}<div id="menu"><div><script>x</script><style>y</style></span></div><a href="/x">x</a>"#, "<div>".repeat(600));
        assert!(filtered(&html, "menu").0.is_empty());
    }

    #[test]
    fn only_so_many_links_of_a_page_get_a_position() {
        let position = |_: &str| "Content".into();
        let html = format!(r#"{}<img src="/a.png" srcset="/b.png 1x, /c.png 2x">"#, r#"<img src="/i.png">"#.repeat(MAX_POSITIONS - 1));
        let s = scan_with(&html, ScanRules { excluded: None, position: Some(&position), content: None });
        assert_eq!(s.links.len(), MAX_POSITIONS + 2);
        assert_eq!(s.links.iter().filter(|l| !l.position.is_empty()).count(), MAX_POSITIONS);
    }

    #[test]
    fn link_paths_have_a_bounded_length() {
        let html = format!(r#"<div class="{}">{}<a href="/x">x</a>"#, "c".repeat(100_000), r#"<div id="deep">"#.repeat(5_000));
        let (links, paths) = filtered(&html, "");
        assert_eq!(links, ["/x"]);
        assert!(paths.iter().all(|p| p.len() <= MAX_PATH), "{}", paths[0].len());
    }

    use crate::page::PageAudit;

    #[test]
    fn srcset_images_are_read_and_marked() {
        let s = scan(r#"<img src="a.png" srcset="a-1x.png 1x, a-2x.png 2x, data:image/png;base64,AA 3x"><picture><source srcset="b.webp 600w"></picture>"#);
        let marked: Vec<&str> = s.links.iter().filter(|l| l.srcset).map(|l| l.href.as_str()).collect();
        assert_eq!(marked, ["a-1x.png", "a-2x.png", "b.webp"], "every candidate but data: URLs");
        assert!(s.links.iter().any(|l| l.href == "a.png" && !l.srcset), "src stays an ordinary image");
    }

    #[test]
    fn finds_the_seo_elements_of_a_page() {
        let s = scan(
            r#"<html lang="en"><head><title> Hello &amp; welcome </title>
            <meta name="description" content="A page"><link rel="canonical" href="/x"></head>
            <body><h1>Big <b>title</b></h1><script>var a = "<a href='/no'>";</script>
            <a href="/one" rel="nofollow">One <img src="i.png" alt="pic"></a><p>some words here</p></body></html>"#,
        );
        assert_eq!(s.titles, vec!["Hello & welcome"]);
        assert_eq!(s.h1, vec!["Big title"]);
        assert_eq!(s.canonicals, vec!["/x"]);
        let hrefs: Vec<_> = s.links.iter().map(|l| l.href.as_str()).collect();
        assert!(hrefs.contains(&"/one") && hrefs.contains(&"i.png") && !hrefs.contains(&"/no"));
        assert!(s.links.iter().any(|l| l.href == "/one" && l.nofollow));
        assert!(s.word_count >= 5);
    }

    #[test]
    fn a_heading_left_open_by_the_next_one_keeps_its_text() {
        assert_eq!(scan("<h1>Shop<h1>Shoes</h1>").h1, vec!["Shop", "Shoes"]);
        assert_eq!(scan("<h2>Men<h2>Women</h2>").h2, vec!["Men", "Women"]);
    }

    #[test]
    fn sentences_are_the_parts_between_the_marks_that_end_them() {
        assert_eq!(sentence_count("One. Two! Three?... Four: five"), 5);
        assert_eq!((sentence_count("No mark"), sentence_count("...")), (1, 1));
    }

    #[test]
    fn finds_embedded_files_and_links_that_cannot_be_crawled() {
        let s = scan(
            r#"<video src="/v.mp4"><source src="/v.webm"></video><audio><source src="/a.mp3"></audio><picture><source src="/no"></picture>
            <iframe src="/frame"></iframe><iframe src="javascript:void(0)"></iframe><embed src="/e.swf"><object><param name="Movie" value="/m.swf"><param name="x" value="/no"></object>
            <link rel="preload" as="font" href="/f.woff2"><amp-img src="/i.png"></amp-img>
            <span href="/span">s</span><svg><use href="/no"/></svg><a href="javascript:void(0)">n</a><a href="javascript:location.href = '/js'">j</a>
            <div onclick="window.location='/click'">c</div><button onclick="history.pushState({a: 1}, '', '/push')">p</button><b onclick="open(x)">no</b>
            <a routerLink="/route">r</a><a routerLink="/no" href="/real">r</a>"#,
        );
        let of = |k: LinkKind| s.links.iter().filter(|l| l.kind.kind() == k).map(|l| l.href.as_str()).collect::<Vec<_>>();
        assert_eq!(of(LinkKind::Video), ["/v.mp4", "/v.webm"]);
        assert_eq!(of(LinkKind::Audio), ["/a.mp3"]);
        assert_eq!(of(LinkKind::Iframe), ["/frame"]);
        assert_eq!(of(LinkKind::Swf), ["/e.swf", "/m.swf"]);
        assert_eq!((of(LinkKind::Font), of(LinkKind::Image)), (vec!["/f.woff2"], vec!["/i.png"]));
        assert_eq!(of(LinkKind::Uncrawlable), ["/span", "/js", "/click", "/push", "/route"]);
        assert_eq!(of(LinkKind::Hyperlink), ["/real"]);
    }

    #[test]
    fn small_screen_versions_are_told_by_their_media() {
        assert!(is_mobile_media("only screen and (max-width: 640px)"));
        assert!(!is_mobile_media("screen and (max-width: 1024px)") && !is_mobile_media("print") && !is_mobile_media("(max-width: 640px)"));
    }

    #[test]
    fn finds_social_tags_heading_order_and_tags_outside_head() {
        let s = scan(
            r#"<html><head><meta property="og:title" content="T"><meta property="twitter:card" content="summary"></head>
            <body><h2>first</h2><h1><img src="a.png" alt="Logo"></h1><title>late</title>
            <link rel="canonical" href="/c"><meta name="robots" content="noindex"><a href="https://other.test/" target="_blank">x</a>
            <script src="//cdn.test/a.js"></script></body></html>"#,
        );
        assert_eq!(PageAudit::tag(&s.og, "og:title"), Some("T"));
        assert!(s.x_cards_by_property);
        assert_eq!(s.heading_levels.first(), Some(&2));
        assert!(s.h1_alt_text && s.title_outside_head && s.canonical_outside_head && s.robots_outside_head);
        assert!(s.links.iter().any(|l| l.blank_unsafe));
        assert!(s.protocol_relative > 0);
    }

    #[test]
    fn finds_pagination_and_hreflang() {
        let s = scan(
            r#"<html><head><link rel="next" href="/p/3"><link rel="prev" href="/p/1">
            <link rel="alternate" hreflang="en-GB" href="/en/">
            </head><body><a href="">x</a><a href="javascript:go()">y</a>
            <link rel="alternate" hreflang="de" href="/de/"></body></html>"#,
        );
        assert_eq!(s.rel_next, vec!["/p/3"]);
        assert_eq!(s.rel_prev, vec!["/p/1"]);
        assert_eq!(s.hreflang.len(), 2);
        assert!(s.hreflang_outside_head);
        assert_eq!(s.empty_hrefs, 1);
    }

    #[test]
    fn a_page_cut_off_inside_a_tag_is_still_read() {
        for end in ["<b é", "</é", "<a title=\"Café", "<", "</", "<b"] {
            let html = format!("<title>T</title><a href=\"/x\">x</a>{end}");
            assert_eq!(scan(&html).links.len(), 1, "{end:?}");
            assert_eq!(crate::dom::Dom::parse(&html).select("a[href]").unwrap().len(), 1, "{end:?}");
        }
    }
}
