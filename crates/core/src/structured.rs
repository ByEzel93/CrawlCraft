//! Structured data in a page: JSON-LD, microdata and RDFa are read into the same list of items, and
//! the items' names are checked against schema.org's.
//!
//! Sources: JSON-LD 1.1 (the parts pages use: contexts, terms, prefixes, `@graph`, lists, values;
//! a context on another host than schema.org isn't fetched), the HTML standard's microdata chapter
//! and RDFa 1.1 Lite, with `about`, `content` and `datetime` from RDFa Core.

use std::collections::{HashMap, HashSet};

use chrono::NaiveDate;
use serde_json::Value as Json;
use url::Url;

use crate::config::StructuredChecks;
use crate::dom::Dom;
use crate::page::{PageRecord, StructuredData};
use crate::rich;
use crate::schema_org;

const SCHEMA: &str = "https://schema.org/";
/// The longest text kept of one value, in characters.
const MAX_TEXT: usize = 2000;
/// The most lines the tree of a page's items has.
const MAX_ROWS: usize = 5000;
/// How many elements reading a page's microdata and RDFa may look at, so `itemref` and values
/// inside values can't make a page take forever.
const BUDGET: usize = 2_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Format {
    JsonLd,
    Microdata,
    Rdfa,
}

impl Format {
    pub fn label(self) -> &'static str {
        match self {
            Format::JsonLd => "JSON-LD",
            Format::Microdata => "Microdata",
            Format::Rdfa => "RDFa",
        }
    }
}

/// One thing a page describes. Names from schema.org are kept short (`Product`); any other has its
/// whole address, or a leading `:` when the page doesn't say which vocabulary it's from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub format: Format,
    pub types: Vec<String>,
    pub id: Option<String>,
    pub props: Vec<(String, Value)>,
    /// Whether another item has it as a value.
    nested: bool,
    /// Which of the page's JSON-LD blocks it's from.
    block: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    Text(String),
    /// The item at this position of the same list.
    Item(usize),
}

impl Item {
    fn new(format: Format) -> Item {
        Item { format, types: Vec::new(), id: None, props: Vec::new(), nested: false, block: None }
    }

    /// Its types, or its address when it only points at something.
    pub fn name(&self) -> String {
        if self.types.is_empty() { self.id.clone().unwrap_or_default() } else { self.types.join(", ") }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Severity {
    Error,
    Warning,
}

impl Severity {
    pub fn label(self) -> &'static str {
        match self {
            Severity::Error => "Error",
            Severity::Warning => "Warning",
        }
    }
}

/// What is wrong with a type or property.
#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Problem {
    UnknownType(String),
    UnknownProperty(String),
    Outdated(String),
    /// A rich result feature needs the property, or would like it.
    Missing {
        feature: String,
        property: String,
        required: bool,
    },
    /// Its value isn't of a kind the feature takes.
    Wrong {
        feature: String,
        property: String,
        expected: String,
        required: bool,
    },
    TooFew {
        feature: String,
        property: String,
        least: u32,
        required: bool,
    },
    OutOfRange {
        feature: String,
        property: String,
        least: String,
        most: String,
        required: bool,
    },
    NoTimeZone {
        feature: String,
        property: String,
    },
    /// A day that is over.
    Past {
        feature: String,
        property: String,
    },
    /// It belongs to something the feature doesn't cover.
    NotFor {
        feature: String,
        holder: String,
    },
}

impl Problem {
    pub fn severity(&self) -> Severity {
        match self {
            Problem::UnknownType(_) | Problem::UnknownProperty(_) | Problem::NotFor { .. } => Severity::Error,
            Problem::Outdated(_) | Problem::NoTimeZone { .. } | Problem::Past { .. } => Severity::Warning,
            Problem::Missing { required, .. } | Problem::Wrong { required, .. } | Problem::TooFew { required, .. } | Problem::OutOfRange { required, .. } => {
                if *required {
                    Severity::Error
                } else {
                    Severity::Warning
                }
            }
        }
    }

    /// Which check found it.
    pub fn check(&self) -> &str {
        self.feature().unwrap_or(if matches!(self, Problem::Outdated(_)) { "Outdated Format" } else { "Schema.org" })
    }

    /// The rich result feature it stands in the way of.
    pub fn feature(&self) -> Option<&str> {
        match self {
            Problem::UnknownType(_) | Problem::UnknownProperty(_) | Problem::Outdated(_) => None,
            Problem::Missing { feature, .. }
            | Problem::Wrong { feature, .. }
            | Problem::TooFew { feature, .. }
            | Problem::OutOfRange { feature, .. }
            | Problem::NoTimeZone { feature, .. }
            | Problem::Past { feature, .. }
            | Problem::NotFor { feature, .. } => Some(feature),
        }
    }

    /// The message with `{0}`, `{1}`... where the names go, and the names.
    pub fn message(&self) -> (&'static str, Vec<String>) {
        match self {
            Problem::UnknownType(n) => ("Schema.org has no type called {0}", vec![n.clone()]),
            Problem::UnknownProperty(n) => ("Schema.org has no property called {0}", vec![n.clone()]),
            Problem::Outdated(n) => ("{0} is from data-vocabulary.org, which search engines no longer read: use schema.org", vec![n.clone()]),
            Problem::Missing { property, required: true, .. } => ("{0} is missing and required", vec![property.clone()]),
            Problem::Missing { property, .. } => ("{0} is missing; it's recommended", vec![property.clone()]),
            Problem::Wrong { property, expected, .. } => ("{0} should be: {1}", vec![property.clone(), expected.clone()]),
            Problem::TooFew { property, least, .. } => ("There should be at least {1} of {0}", vec![property.clone(), least.to_string()]),
            Problem::OutOfRange { property, least, most, .. } => ("{0} should be from {1} to {2}", vec![property.clone(), least.clone(), most.clone()]),
            Problem::NoTimeZone { property, .. } => ("{0} should say the time and its time zone", vec![property.clone()]),
            Problem::Past { property, .. } => ("{0} is a day that has passed", vec![property.clone()]),
            Problem::NotFor { holder, .. } => ("{0} isn't something whose reviews and ratings are shown", vec![holder.clone()]),
        }
    }

    pub fn text(&self) -> String {
        let (message, names) = self.message();
        names.iter().enumerate().fold(message.to_string(), |s, (i, n)| s.replace(&format!("{{{i}}}"), n))
    }
}

/// A problem, and how many times an item of this name has it on the page.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Finding {
    pub format: Format,
    /// The item's types.
    pub item: String,
    pub problem: Problem,
    pub count: u32,
}

/// What a page's structured data says.
#[derive(Clone, Debug, Default)]
pub struct Items {
    pub items: Vec<Item>,
    /// How many JSON-LD blocks, `itemscope` and `typeof` elements there are.
    blocks: [u32; 3],
    /// Why a JSON-LD block couldn't be read, one for each that couldn't.
    pub parse_errors: Vec<String>,
}

/// Reads the formats `c` switches on. `base` resolves the addresses in microdata and RDFa.
pub fn items(dom: &Dom, base: &Url, c: &StructuredChecks) -> Items {
    let mut out = Items::default();
    if c.jsonld {
        for (i, text) in jsonld_texts(dom).enumerate() {
            out.blocks[0] += 1;
            let before = out.items.len();
            if let Err(e) = jsonld(text, &mut out.items) {
                out.parse_errors.push(e);
            }
            if let Some(new) = out.items.get_mut(before..) {
                for item in new {
                    item.block = Some(i);
                }
            }
        }
    }
    let mut budget = BUDGET;
    if c.microdata {
        out.blocks[1] = microdata(dom, base, &mut out.items, &mut budget);
    }
    if c.rdfa {
        out.blocks[2] = rdfa(dom, base, &mut out.items, &mut budget);
    }
    out
}

/// The texts of a page's JSON-LD blocks.
fn jsonld_texts(dom: &Dom) -> impl Iterator<Item = &str> {
    let scripts = dom.by_tag("script").filter(|&s| dom.attr(s, "type").is_some_and(|t| t.trim().eq_ignore_ascii_case("application/ld+json")));
    scripts.map(|s| dom.node(s).text.as_str())
}

/// A JSON-LD block of a page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub text: String,
    /// Why it can't be read.
    pub error: Option<String>,
}

/// The JSON-LD blocks of a crawled page, read again from its kept source.
pub fn blocks(r: &PageRecord) -> Vec<Block> {
    let Some(source) = r.html().filter(|_| r.structured.jsonld > 0) else { return Vec::new() };
    jsonld_texts(&Dom::parse(source)).map(|text| Block { text: text.to_string(), error: jsonld(text, &mut Vec::new()).err() }).collect()
}

/// JSON with a line for each value, in the order it's written; text that isn't valid JSON is laid
/// out as far as it goes.
pub fn pretty(json: &str) -> String {
    let mut out = String::new();
    let mut depth = 0_usize;
    let line = |out: &mut String, depth: usize| {
        out.push('\n');
        out.extend(std::iter::repeat_n("  ", depth.min(100)));
    };
    let mut rest = json.trim().chars().peekable();
    while let Some(c) = rest.next() {
        match c {
            '"' => {
                out.push(c);
                while let Some(c) = rest.next() {
                    out.push(c);
                    match c {
                        '"' => break,
                        '\\' => out.extend(rest.next()),
                        _ => {}
                    }
                }
            }
            c if c.is_whitespace() => {}
            '{' | '[' => {
                out.push(c);
                while rest.next_if(|c| c.is_whitespace()).is_some() {}
                if let Some(end) = rest.next_if(|c| matches!(c, '}' | ']')) {
                    out.push(end);
                } else {
                    depth += 1;
                    line(&mut out, depth);
                }
            }
            '}' | ']' => {
                depth = depth.saturating_sub(1);
                line(&mut out, depth);
                out.push(c);
            }
            ',' => {
                out.push(c);
                line(&mut out, depth);
            }
            ':' => out.push_str(": "),
            c => out.push(c),
        }
    }
    out
}

/// The address that opens `json` in the JSON-LD project's playground. The text is after the `#`, which
/// a browser keeps to itself.
pub fn playground(json: &str) -> String {
    let text: String = url::form_urlencoded::byte_serialize(json.as_bytes()).collect();
    format!("https://json-ld.org/playground/#startTab=tab-expanded&json-ld={text}")
}

/// A line of the tree of a page's items.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub format: Format,
    /// How many items it's inside.
    pub depth: usize,
    /// The item it's a property of; empty for an item on its own.
    pub item: String,
    /// Empty for an item on its own.
    pub property: String,
    /// A text, or the types of the item that is the value.
    pub value: String,
    /// The address that item goes by, which others point at.
    pub id: String,
    pub problems: Vec<Problem>,
    /// Which of the page's JSON-LD blocks it's from.
    pub block: Option<usize>,
}

/// The items of a crawled page, read again from its kept source as they were when it was crawled.
pub fn of_page(r: &PageRecord) -> Vec<Row> {
    let d = &r.structured;
    let (Some(source), Some(base)) = (r.html(), r.base()) else { return Vec::new() };
    if !d.any() {
        return Vec::new();
    }
    // A format that was switched off counted nothing.
    let c = StructuredChecks { jsonld: d.jsonld > 0, microdata: d.microdata > 0, rdfa: d.rdfa > 0, ..StructuredChecks::default() };
    let all = items(&Dom::parse(source), &base, &c);
    // Against the day it was crawled, as then.
    let day = r.crawl_timestamp.get(..10).and_then(|d| d.parse().ok()).unwrap_or(NaiveDate::MIN);
    let rich = if d.features.is_empty() { Vec::new() } else { rich::check(&all, d.case_sensitive, day).1 };
    all.rows(&d.findings, rich)
}

/// A line still to be written.
struct Line {
    depth: usize,
    /// The property: its item, and its place there.
    from: Option<(usize, usize)>,
    /// The item that is the value.
    item: Option<usize>,
}

impl Items {
    /// The items as lines, each with what `findings` say about it.
    fn rows(&self, findings: &[Finding], rich: Vec<rich::Spot>) -> Vec<Row> {
        let found: HashSet<(Format, &str, &Problem)> = findings.iter().map(|f| (f.format, f.item.as_str(), &f.problem)).collect();
        let mut spots: HashMap<(usize, Option<usize>), Vec<Problem>> = HashMap::new();
        for s in rich {
            if self.items.get(s.item).is_some_and(|item| found.contains(&(item.format, item.name().as_str(), &s.problem))) {
                spots.entry(s.at).or_default().push(s.problem);
            }
        }
        let spots = |at| spots.get(&at).into_iter().flatten().cloned();
        let mut out = Vec::new();
        for root in self.roots() {
            let Some(top) = self.items.get(root) else { continue };
            let mut stack = vec![Line { depth: 0, from: None, item: Some(root) }];
            let mut inside: Vec<usize> = Vec::new();
            while let Some(Line { depth, from, item }) = stack.pop() {
                if out.len() == MAX_ROWS {
                    return out;
                }
                inside.truncate(depth);
                let mut row = Row {
                    format: top.format,
                    depth,
                    item: String::new(),
                    property: String::new(),
                    value: String::new(),
                    id: String::new(),
                    problems: Vec::new(),
                    block: top.block,
                };
                if let Some((holder, at)) = from
                    && let Some(owner) = self.items.get(holder)
                    && let Some((property, value)) = owner.props.get(at)
                {
                    row.item = owner.name();
                    row.property = property.clone();
                    if let Value::Text(t) = value {
                        row.value = t.clone();
                    }
                    row.problems = property_problem(property).into_iter().filter(|p| found.contains(&(owner.format, owner.name().as_str(), p))).collect();
                    row.problems.extend(spots((holder, Some(at))));
                }
                if let Some(i) = item
                    && let Some(it) = self.items.get(i)
                {
                    row.value = it.name();
                    row.id = it.id.clone().filter(|_| !it.types.is_empty()).unwrap_or_default();
                    row.problems.extend(it.types.iter().flat_map(|t| type_problems(t)).filter(|p| found.contains(&(it.format, it.name().as_str(), p))));
                    row.problems.extend(spots((i, None)));
                    // An item inside itself is named, not written out again.
                    if !inside.contains(&i) {
                        inside.push(i);
                        let next = it.props.iter().enumerate().rev();
                        stack.extend(next.map(|(at, (_, v))| Line {
                            depth: depth + 1,
                            from: Some((i, at)),
                            item: if let Value::Item(i) = v { Some(*i) } else { None },
                        }));
                    }
                }
                out.push(row);
            }
        }
        out
    }
}

impl Items {
    /// The items to start from: those no other item holds, and one of each ring of items that hold
    /// each other. Items that say nothing are left out.
    pub fn roots(&self) -> Vec<usize> {
        let mut reached: HashSet<usize> = HashSet::new();
        let mut roots = Vec::new();
        for nested in [false, true] {
            for (i, item) in self.items.iter().enumerate() {
                if reached.contains(&i) || item.nested != nested {
                    continue;
                }
                if !item.types.is_empty() || !item.props.is_empty() {
                    roots.push(i);
                }
                let mut stack = vec![i];
                while let Some(n) = stack.pop() {
                    if reached.insert(n) {
                        let props = self.items.get(n).map_or(&[][..], |it| it.props.as_slice());
                        stack.extend(props.iter().filter_map(|(_, v)| if let Value::Item(i) = v { Some(*i) } else { None }));
                    }
                }
            }
        }
        roots
    }

    /// The counts, names and problems kept with the page.
    /// `today` tells which dates have passed.
    pub fn summary(self, c: &StructuredChecks, today: NaiveDate) -> StructuredData {
        let [jsonld, microdata, rdfa] = self.blocks;
        let mut d = StructuredData {
            jsonld,
            microdata,
            rdfa,
            parse_errors: self.parse_errors.len() as u32,
            case_sensitive: c.case_sensitive,
            ..StructuredData::default()
        };
        let mut known = HashSet::new();
        let mut at: HashMap<(Format, String, Problem), usize> = HashMap::new();
        let mut tell = |d: &mut StructuredData, item: &Item, problem: Problem| {
            let i = *at.entry((item.format, item.name(), problem.clone())).or_insert_with(|| {
                d.findings.push(Finding { format: item.format, item: item.name(), problem, count: 0 });
                d.findings.len() - 1
            });
            if let Some(finding) = d.findings.get_mut(i) {
                finding.count += 1;
            }
        };
        for item in &self.items {
            d.total_types += item.types.len() as u32;
            for t in &item.types {
                if known.insert(t.clone()) {
                    d.types.push(short(t).to_string());
                }
            }
            if !c.schema_org {
                continue;
            }
            problems(item, c.case_sensitive).into_iter().for_each(|p| tell(&mut d, item, p));
        }
        if c.rich_results {
            let (features, spots) = rich::check(&self, c.case_sensitive, today);
            d.features = features;
            for s in spots {
                if let Some(item) = self.items.get(s.item) {
                    tell(&mut d, item, s.problem);
                }
            }
        }
        d.errors = self.parse_errors;
        d
    }
}

/// What could be wrong with a type's name.
fn type_problems(t: &str) -> [Problem; 2] {
    [Problem::Outdated(short(t).to_string()), Problem::UnknownType(t.to_string())]
}

fn property_problem(p: &str) -> Option<Problem> {
    (!p.contains(':')).then(|| Problem::UnknownProperty(p.to_string()))
}

/// What the Schema.org check finds in one item (not in those it holds).
fn problems(item: &Item, case_sensitive: bool) -> Vec<Problem> {
    let mut out = Vec::new();
    for t in &item.types {
        let [outdated, unknown] = type_problems(t);
        if t.contains("//data-vocabulary.org/") || t.contains("//www.data-vocabulary.org/") {
            out.push(outdated);
        } else if !t.contains(':') && !schema_org::is_type(t, case_sensitive) {
            out.push(unknown);
        }
    }
    out.extend(item.props.iter().filter_map(|(p, _)| property_problem(p).filter(|_| !schema_org::is_property(p, case_sensitive))));
    out
}

/// The last part of a name that is a whole address: `http://ogp.me/ns#title` → `title`.
pub fn short(name: &str) -> &str {
    let end = name.trim_end_matches(['/', '#']);
    end.rsplit(['/', ':', '#']).next().filter(|s| !s.is_empty()).unwrap_or(name)
}

/// A name's address as it's kept: schema.org's without the address.
fn tidy(iri: &str) -> String {
    let iri = iri.trim();
    let rest = ["https://schema.org/", "http://schema.org/", "https://www.schema.org/", "http://www.schema.org/"]
        .into_iter()
        .find(|p| iri.get(..p.len()).is_some_and(|start| start.eq_ignore_ascii_case(p)))
        .map(|p| iri[p.len()..].trim_matches(['/', '#']));
    rest.filter(|r| !r.is_empty() && !r.contains(':')).unwrap_or(iri).to_string()
}

fn cut(text: &str) -> String {
    let text = text.trim();
    match text.char_indices().nth(MAX_TEXT) {
        Some((i, _)) => format!("{}…", &text[..i]),
        None => text.to_string(),
    }
}

// ---- JSON-LD ----

/// What short names mean at a point of a block.
#[derive(Clone, Default)]
struct Context {
    vocab: Option<String>,
    terms: HashMap<String, Option<String>>,
    /// schema.org's own context, which also has `schema:`, `type` and `id`.
    schema: bool,
}

impl Context {
    fn apply(&mut self, v: &Json) {
        match v {
            Json::Null => *self = Context::default(),
            Json::Array(a) => a.iter().for_each(|v| self.apply(v)),
            Json::String(s) => {
                let host = s.trim().trim_start_matches("https://").trim_start_matches("http://").trim_start_matches("www.");
                if host.split(['/', '#', '?']).next().is_some_and(|h| h.eq_ignore_ascii_case("schema.org")) {
                    self.vocab = Some(SCHEMA.into());
                    self.schema = true;
                } else if self.vocab.is_none() {
                    // Another vocabulary's: its names stay apart from schema.org's.
                    self.vocab = Some(format!("{}#", s.trim()));
                }
            }
            Json::Object(o) => {
                for (k, v) in o {
                    if k == "@vocab" {
                        self.vocab = v.as_str().map(|s| if s.contains("://") { s.to_string() } else { self.iri(s).unwrap_or_else(|| s.to_string()) });
                    } else if !k.starts_with('@') {
                        let iri = v.as_str().or_else(|| v.get("@id").and_then(Json::as_str));
                        let iri = iri.map(|i| if i.starts_with('@') { i.to_string() } else { self.iri(i).unwrap_or_else(|| i.to_string()) });
                        self.terms.insert(k.clone(), iri);
                    }
                }
            }
            _ => {}
        }
    }

    /// The whole address of a name, `None` when nothing says what it means.
    fn iri(&self, name: &str) -> Option<String> {
        if let Some(t) = self.terms.get(name) {
            return t.clone();
        }
        if let Some((prefix, rest)) = name.split_once(':') {
            return Some(match self.terms.get(prefix) {
                Some(Some(base)) if !rest.starts_with("//") => format!("{base}{rest}"),
                _ if prefix == "schema" && self.schema => format!("{SCHEMA}{rest}"),
                _ => name.to_string(),
            });
        }
        self.vocab.as_ref().map(|v| format!("{v}{name}"))
    }

    /// `@type`, `@id` and the like, also under another name.
    fn keyword<'a>(&'a self, key: &'a str) -> Option<&'a str> {
        if key.starts_with('@') {
            return Some(key);
        }
        match self.terms.get(key) {
            Some(Some(t)) if t.starts_with('@') => Some(t),
            None if self.schema && key == "type" => Some("@type"),
            None if self.schema && key == "id" => Some("@id"),
            _ => None,
        }
    }
}

struct JsonLd<'a> {
    items: &'a mut Vec<Item>,
    /// A name was met that no context explains.
    unexplained: bool,
}

/// Reads one block into `items`, or says why it can't be read.
fn jsonld(text: &str, items: &mut Vec<Item>) -> Result<(), String> {
    let mut stream = serde_json::Deserializer::from_str(text).into_iter::<Json>();
    let value = match stream.next() {
        None => return Err("The JSON-LD block is empty".into()),
        Some(Err(e)) => return Err(format!("Not valid JSON: {e}")),
        Some(Ok(v)) => v,
    };
    if !text[stream.byte_offset()..].trim().is_empty() {
        return Err("There is more text after the JSON ends: check that its braces match".into());
    }
    let before = items.len();
    let mut reader = JsonLd { items, unexplained: false };
    // serde_json refuses more than 128 levels, so this recursion is bounded.
    reader.node(&value, &Context::default());
    if reader.unexplained {
        items.truncate(before);
        return Err("No @context says what the names in this JSON-LD mean".into());
    }
    Ok(())
}

impl JsonLd<'_> {
    /// Reads a value; the items in it go to the list.
    fn node(&mut self, v: &Json, ctx: &Context) -> Vec<Value> {
        let o = match v {
            Json::Null => return Vec::new(),
            Json::String(s) => return vec![Value::Text(cut(s))],
            Json::Bool(_) | Json::Number(_) => return vec![Value::Text(v.to_string())],
            Json::Array(a) => return a.iter().flat_map(|v| self.node(v, ctx)).collect(),
            Json::Object(o) => o,
        };
        let mut own;
        let ctx = match o.get("@context") {
            Some(c) => {
                own = ctx.clone();
                own.apply(c);
                &own
            }
            None => ctx,
        };
        if let Some(v) = o.get("@value").or_else(|| o.get("@list")).or_else(|| o.get("@set")) {
            return self.node(v, ctx);
        }
        let at = self.items.len();
        self.items.push(Item::new(Format::JsonLd));
        for (k, v) in o {
            match ctx.keyword(k) {
                Some("@type") => {
                    let names = v.as_array().map_or_else(|| std::slice::from_ref(v), Vec::as_slice);
                    for t in names.iter().filter_map(Json::as_str) {
                        match ctx.iri(t) {
                            Some(iri) => {
                                if let Some(item) = self.items.get_mut(at) {
                                    item.types.push(tidy(&iri));
                                }
                            }
                            None => self.unexplained = true,
                        }
                    }
                }
                Some("@id") => {
                    if let Some(item) = self.items.get_mut(at) {
                        item.id = v.as_str().map(cut);
                    }
                }
                // Items beside this one, not values of it.
                Some("@graph" | "@included") => {
                    self.node(v, ctx);
                }
                Some("@reverse") => {
                    for v in v.as_object().into_iter().flat_map(|o| o.values()) {
                        self.node(v, ctx);
                    }
                }
                Some(_) => {}
                None => {
                    // A name set to null means nothing on purpose.
                    let Some(name) = ctx.iri(k) else {
                        self.unexplained |= !ctx.terms.contains_key(k);
                        continue;
                    };
                    let name = tidy(&name);
                    for value in self.node(v, ctx) {
                        if let Value::Item(i) = value
                            && let Some(held) = self.items.get_mut(i)
                        {
                            held.nested = true;
                        }
                        if let Some(item) = self.items.get_mut(at) {
                            item.props.push((name.clone(), value));
                        }
                    }
                }
            }
        }
        vec![Value::Item(at)]
    }
}

// ---- Microdata and RDFa ----

/// The text of an element, taking what it costs from the budget.
fn text_of(dom: &Dom, e: usize, budget: &mut usize) -> String {
    if *budget == 0 {
        return String::new();
    }
    *budget = budget.saturating_sub(dom.descendants(e).len() + 1);
    cut(&dom.text_of(e))
}

fn address(base: &Url, href: &str) -> String {
    cut(&crate::urls::resolve(base, href).map_or_else(|| href.trim().to_string(), |u| u.to_string()))
}

/// Where a vocabulary's names start: `https://schema.org/Product` → `https://schema.org/`.
fn vocabulary(itemtype: &str) -> Option<String> {
    itemtype.rfind(['/', '#']).map(|i| itemtype[..=i].to_string())
}

/// A microdata value, by the rules for each element.
fn microdata_value(dom: &Dom, e: usize, base: &Url, budget: &mut usize) -> String {
    let attr = |n| dom.attr(e, n);
    if let Some(c) = attr("content") {
        return cut(c);
    }
    let (link, plain) = match dom.node(e).tag.as_str() {
        "audio" | "embed" | "iframe" | "img" | "source" | "track" | "video" => (attr("src"), None),
        "a" | "area" | "link" => (attr("href"), None),
        "object" => (attr("data"), None),
        "data" | "meter" => (None, attr("value")),
        "time" => (None, attr("datetime")),
        _ => (None, None),
    };
    match (link, plain) {
        (Some(href), _) => address(base, href),
        (_, Some(v)) => cut(v),
        _ => text_of(dom, e, budget),
    }
}

/// Adds the page's microdata items; returns how many `itemscope` elements there are.
fn microdata(dom: &Dom, base: &Url, items: &mut Vec<Item>, budget: &mut usize) -> u32 {
    let scopes: Vec<usize> = dom.elements().filter(|&e| dom.attr(e, "itemscope").is_some()).collect();
    let first = items.len();
    let at: HashMap<usize, usize> = scopes.iter().enumerate().map(|(i, &e)| (e, first + i)).collect();
    let mut vocabs: HashMap<usize, Option<String>> = HashMap::new();
    for &e in &scopes {
        let mut item = Item::new(Format::Microdata);
        let types: Vec<&str> = dom.attr(e, "itemtype").unwrap_or_default().split_whitespace().collect();
        item.types = types.iter().map(|t| tidy(t)).collect();
        item.id = dom.attr(e, "itemid").map(|id| address(base, id));
        // Without a type, the names are from the vocabulary of the item around it.
        let vocab = types.first().and_then(|t| vocabulary(t)).or_else(|| dom.ancestors(e).find_map(|a| vocabs.get(&a).cloned()).flatten());
        vocabs.insert(e, vocab);
        items.push(item);
    }
    let mut by_id: HashMap<&str, usize> = HashMap::new();
    if scopes.iter().any(|&e| dom.attr(e, "itemref").is_some()) {
        for e in dom.elements() {
            if let Some(id) = dom.attr(e, "id") {
                by_id.entry(id).or_insert(e);
            }
        }
    }
    for &scope in &scopes {
        let vocab = vocabs.get(&scope).cloned().flatten();
        let referred = dom.attr(scope, "itemref").unwrap_or_default().split_whitespace().filter_map(|id| by_id.get(id).copied());
        let mut stack: Vec<usize> = dom.node(scope).children.iter().copied().chain(referred).collect();
        stack.reverse();
        let mut seen = HashSet::from([scope]);
        while let Some(e) = stack.pop() {
            if *budget == 0 {
                return scopes.len() as u32;
            }
            *budget -= 1;
            if !dom.is_element(e) || !seen.insert(e) {
                continue;
            }
            let inner = at.get(&e).copied();
            let names = dom.attr(e, "itemprop").unwrap_or_default();
            if !names.trim().is_empty() {
                let value = match inner {
                    Some(i) => {
                        if let Some(held) = items.get_mut(i) {
                            held.nested = true;
                        }
                        Value::Item(i)
                    }
                    None => Value::Text(microdata_value(dom, e, base, budget)),
                };
                for n in names.split_whitespace() {
                    let name = match &vocab {
                        _ if n.contains(':') => tidy(n),
                        Some(v) => tidy(&format!("{v}{n}")),
                        None => format!(":{n}"),
                    };
                    if let Some(owner) = at.get(&scope).and_then(|&i| items.get_mut(i)) {
                        owner.props.push((name, value.clone()));
                    }
                }
            }
            if inner.is_none() {
                stack.extend(dom.node(e).children.iter().rev());
            }
        }
    }
    scopes.len() as u32
}

/// What RDFa names mean inside an element, and the item its properties belong to.
#[derive(Clone, Copy, Default)]
struct Scope {
    names: usize,
    item: Option<usize>,
}

#[derive(Clone, Default)]
struct Prefixes {
    vocab: Option<String>,
    prefixes: HashMap<String, String>,
}

impl Prefixes {
    fn expand(&self, name: &str) -> Option<String> {
        match name.split_once(':') {
            Some((p, rest)) if !rest.starts_with("//") => Some(match self.prefixes.get(&p.to_lowercase()) {
                Some(base) => tidy(&format!("{base}{rest}")),
                None if p.eq_ignore_ascii_case("schema") => tidy(&format!("{SCHEMA}{rest}")),
                None => name.to_string(),
            }),
            Some(_) => Some(tidy(name)),
            None => self.vocab.as_ref().map(|v| tidy(&format!("{v}{name}"))),
        }
    }
}

/// Adds the page's RDFa items; returns how many `typeof` elements there are.
fn rdfa(dom: &Dom, base: &Url, items: &mut Vec<Item>, budget: &mut usize) -> u32 {
    let typed = dom.elements().filter(|&e| dom.attr(e, "typeof").is_some()).count() as u32;
    if typed == 0 {
        return 0;
    }
    let mut names = vec![Prefixes::default()];
    // Parents come before their children in the list of nodes, so one pass is enough.
    let mut scopes = vec![Scope::default(); dom.nodes.len()];
    for e in 1..dom.nodes.len() {
        let mut s = scopes.get(dom.node(e).parent).copied().unwrap_or_default();
        if !dom.is_element(e) {
            continue;
        }
        let attr = |n| dom.attr(e, n);
        let spaces: Vec<(String, String)> = attr("prefix").map(prefixes).unwrap_or_default();
        let xmlns = dom.node(e).attrs.iter().filter_map(|(k, v)| Some((k.strip_prefix("xmlns:")?.to_lowercase(), v.trim().to_string())));
        let declared: Vec<(String, String)> = spaces.into_iter().chain(xmlns).collect();
        if attr("vocab").is_some() || !declared.is_empty() {
            let mut own = names.get(s.names).cloned().unwrap_or_default();
            if let Some(v) = attr("vocab") {
                own.vocab = Some(v.trim().to_string()).filter(|v| !v.is_empty()).map(|v| if v.ends_with(['/', '#']) { v } else { format!("{v}/") });
            }
            own.prefixes.extend(declared);
            names.push(own);
            s.names = names.len() - 1;
        }
        let Some(meaning) = names.get(s.names) else { continue };
        let property: Vec<String> = attr("property").unwrap_or_default().split_whitespace().filter_map(|p| meaning.expand(p)).collect();
        let around = s.item;
        let value = if let Some(types) = attr("typeof") {
            let mut item = Item::new(Format::Rdfa);
            item.types = types.split_whitespace().filter_map(|t| meaning.expand(t)).collect();
            item.id = ["about", "resource", "href", "src"].into_iter().find_map(attr).map(|a| address(base, a));
            items.push(item);
            s.item = Some(items.len() - 1);
            s.item.map(Value::Item)
        } else if property.is_empty() {
            if let Some(a) = attr("about").or_else(|| attr("resource")) {
                items.push(Item { id: Some(address(base, a)), ..Item::new(Format::Rdfa) });
                s.item = Some(items.len() - 1);
            }
            None
        } else if around.is_some() {
            let link = ["resource", "href", "src"].into_iter().find_map(attr).map(|a| address(base, a));
            let plain = attr("content").or_else(|| attr("datetime")).map(cut);
            Some(Value::Text(plain.or(link).unwrap_or_else(|| text_of(dom, e, budget))))
        } else {
            None
        };
        if let (Some(i), Some(value), false) = (around, value, property.is_empty()) {
            if let Value::Item(v) = value
                && let Some(held) = items.get_mut(v)
            {
                held.nested = true;
            }
            for p in property {
                if let Some(owner) = items.get_mut(i) {
                    owner.props.push((p, value.clone()));
                }
            }
        }
        if let Some(slot) = scopes.get_mut(e) {
            *slot = s;
        }
    }
    typed
}

/// `schema: https://schema.org/ og: http://ogp.me/ns#`, as pairs.
fn prefixes(v: &str) -> Vec<(String, String)> {
    let words: Vec<&str> = v.split_whitespace().collect();
    words.as_chunks::<2>().0.iter().filter_map(|[name, at]| Some((name.strip_suffix(':')?.to_lowercase(), at.to_string()))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(html: &str) -> Items {
        items(&Dom::parse(html), &Url::parse("https://site.test/p/").expect("url"), &StructuredChecks::default())
    }

    fn json(text: &str) -> Items {
        read(&format!("<script type=\"application/ld+json\">{text}</script>"))
    }

    /// An item as text: `Product{name=Boots, offers=Offer{price=5}}`.
    fn shown(all: &Items, i: usize) -> String {
        let item = &all.items[i];
        let props = item.props.iter().map(|(n, v)| match v {
            Value::Text(t) => format!("{n}={t}"),
            Value::Item(i) => format!("{n}={}", shown(all, *i)),
        });
        format!("{}{{{}}}", item.name(), props.collect::<Vec<_>>().join(", "))
    }

    fn roots(all: &Items) -> Vec<String> {
        all.roots().into_iter().map(|i| shown(all, i)).collect()
    }

    const BOOTS: &str = "Product{name=Boots, offers=Offer{price=5}}";

    #[test]
    fn the_three_formats_read_as_the_same_items() {
        let jsonld = json(r#"{"@context":"https://schema.org","@type":"Product","name":"Boots","offers":{"@type":"Offer","price":5}}"#);
        let microdata = read(
            r#"<div itemscope itemtype="http://schema.org/Product"><h1 itemprop="name">Boots</h1>
            <p itemprop="offers" itemscope itemtype="http://schema.org/Offer"><b itemprop="price" content="5">5 euros</b></p></div>"#,
        );
        let rdfa = read(
            r#"<div vocab="https://schema.org/" typeof="Product"><h1 property="name">Boots</h1>
            <p property="offers" typeof="Offer"><b property="price" content="5">5 euros</b></p></div>"#,
        );
        for all in [jsonld, microdata, rdfa] {
            assert_eq!(roots(&all), [BOOTS]);
        }
    }

    #[test]
    fn json_ld_names_follow_the_context() {
        let all = json(
            r#"{"@context":{"s":"http://schema.org/","title":"s:name","og":"http://ogp.me/ns#","kind":"@type","note":null},
            "@graph":[{"kind":"s:Product","title":"Boots","og:image":"x","note":"left out"},{"@type":"s:Thing"}]}"#,
        );
        assert_eq!(roots(&all), ["Product{http://ogp.me/ns#image=x, name=Boots}", "Thing{}"]);
    }

    #[test]
    fn json_is_laid_out_in_the_order_it_is_written() {
        assert_eq!(pretty(r#"{"b":"x, {\"y\"}","a":[1,[ ],{}]}"#), "{\n  \"b\": \"x, {\\\"y\\\"}\",\n  \"a\": [\n    1,\n    [],\n    {}\n  ]\n}");
        assert_eq!(pretty("{\"a\": broken}}"), "{\n  \"a\": broken\n}\n}");
        assert_eq!(playground("{\"a\": \"ç&\"}").rsplit_once('=').unwrap().1, "%7B%22a%22%3A+%22%C3%A7%26%22%7D");
    }

    #[test]
    fn a_block_that_cannot_be_read_says_why() {
        let why = |text: &str| json(text).parse_errors.join("|");
        assert!(why(r#"{"@type": broken"#).starts_with("Not valid JSON"));
        assert!(why(r#"{"@context":"https://schema.org","@type":"Thing"}}"#).contains("braces"));
        assert!(why(r#"{"@type":"Product"}"#).contains("@context"));
        assert_eq!(why(r#"{"@context":"https://schema.org","@type":"Product"}"#), "");
    }

    #[test]
    fn microdata_follows_itemref_and_survives_a_ring() {
        let all = read(r#"<div itemscope itemtype="https://schema.org/Product" itemref="more"></div><p id="more"><a itemprop="url" href="/boots">x</a></p>"#);
        assert_eq!(roots(&all), ["Product{url=https://site.test/boots}"]);
        let ring = read(
            r#"<i id="a" itemprop="isPartOf" itemscope itemtype="https://schema.org/Book" itemref="b"></i>
            <i id="b" itemprop="hasPart" itemscope itemtype="https://schema.org/Book" itemref="a"></i>"#,
        );
        assert_eq!(ring.roots().len(), 1);
        let rows = ring.rows(&[], Vec::new());
        assert_eq!(rows.iter().map(|r| r.depth).collect::<Vec<_>>(), [0, 1, 2], "each book once, then the first one's name again");
    }

    #[test]
    fn names_schema_org_does_not_have_are_reported() {
        let page = r#"{"@context":"https://schema.org","@type":"product","colour":"red","color":"red","offers":[{"@type":"Ofer"},{"@type":"Ofer"}]}"#;
        let found = |case_sensitive| {
            let c = StructuredChecks { case_sensitive, rich_results: false, ..StructuredChecks::default() };
            json(page).summary(&c, NaiveDate::MIN).findings.into_iter().map(|f| (f.problem, f.count)).collect::<Vec<_>>()
        };
        let colour = (Problem::UnknownProperty("colour".into()), 1);
        let offer = (Problem::UnknownType("Ofer".into()), 2);
        assert_eq!(found(false), [colour.clone(), offer.clone()]);
        assert_eq!(found(true), [(Problem::UnknownType("product".into()), 1), colour, offer]);
        let old = read(r#"<div itemscope itemtype="http://data-vocabulary.org/Breadcrumb"></div>"#).summary(&StructuredChecks::default(), NaiveDate::MIN);
        assert_eq!((old.count(Severity::Error, false), old.count(Severity::Warning, false)), (0, 1));
    }

    #[test]
    fn a_crawled_pages_tree_shows_what_the_crawl_found() {
        let html = r#"<script type="application/ld+json">{"@context":"https://schema.org","@type":"Product","offers":{"@type":"Ofer","prize":5}}</script>"#;
        let mut r = PageRecord::new("https://site.test/".into(), true, 0);
        r.structured = read(html).summary(&StructuredChecks { rich_results: false, ..StructuredChecks::default() }, NaiveDate::MIN);
        r.source = Some(html.into());
        let lines: Vec<String> = of_page(&r).iter().map(|l| format!("{} {}:{} {}", l.depth, l.property, l.value, l.problems.len())).collect();
        assert_eq!(lines, ["0 :Product 0", "1 offers:Ofer 1", "2 prize:5 1"]);
        r.structured = read(html).summary(&StructuredChecks::default(), NaiveDate::MIN);
        let rows = of_page(&r);
        let rich = |l: &Row| l.problems.iter().filter(|p| p.feature().is_some()).count();
        assert!(rich(&rows[0]) > 0 && rich(&rows[1]) > 0 && rich(&rows[2]) == 0, "the name is missing, the offer isn't one: {rows:?}");
        r.structured.findings.clear();
        assert!(of_page(&r).iter().all(|l| l.problems.is_empty()), "nothing is checked anew");
    }

    #[test]
    fn hostile_pages_are_read_without_crashing_or_hanging() {
        let deep = |open: &str, n: usize| open.repeat(n);
        let many_refs =
            (0..400).map(|i| format!("<i id=\"r{i}\" itemprop=\"a\" itemscope itemref=\"{}\">x</i>", (0..400).map(|j| format!("r{j} ")).collect::<String>()));
        for html in [
            deep(r#"<div itemprop="a" itemscope itemtype="https://schema.org/Thing">"#, 5000),
            deep(r#"<div property="a" typeof="Thing" vocab="https://schema.org/">"#, 5000),
            deep(r#"<b itemscope><b itemprop="a">text "#, 3000),
            many_refs.collect(),
            format!("<script type=\"application/ld+json\">{}</script>", deep("[", 100_000)),
            "<p typeof property=\":\" prefix=\": a:\" vocab=\"é\"><p itemscope itemtype=\"/ #\" itemprop=\"é:\">".into(),
            r#"<script type="application/ld+json">{"@context":{"a":"a:b","é":"@type"},"a":{"@id":5},"é":[1,"é"],"@graph":3}</script>"#.into(),
        ] {
            let all = read(&html);
            assert!(all.rows(&[], Vec::new()).len() <= MAX_ROWS);
            all.summary(&StructuredChecks::default(), NaiveDate::MIN);
        }
    }
}
