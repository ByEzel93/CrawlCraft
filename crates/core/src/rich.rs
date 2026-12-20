//! Which richer forms of a search result a page's structured data could give, and what it lacks for
//! them. The requirements are data: `data/rich-results.txt`, which also explains how they're written.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use chrono::NaiveDate;
use url::Url;

use crate::schema_org;
use crate::structured::{Format, Item, Items, Problem, Value, short};

const DATA: &str = include_str!("../data/rich-results.txt");
/// How many properties checking one page may look at, so items that all point at each other can't
/// make it take forever.
const BUDGET: usize = 2_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Text,
    Url,
    Date,
    DateTime,
    Zoned,
    Future,
    Time,
    Duration,
    Number,
    Whole,
    Positive,
    Rating,
    Boolean,
    Currency,
    Country,
}

impl Kind {
    fn named(word: &str) -> Option<Kind> {
        Some(match word {
            "text" => Kind::Text,
            "url" => Kind::Url,
            "date" => Kind::Date,
            "datetime" => Kind::DateTime,
            "zoned" => Kind::Zoned,
            "future" => Kind::Future,
            "time" => Kind::Time,
            "duration" => Kind::Duration,
            "number" => Kind::Number,
            "whole" => Kind::Whole,
            "positive" => Kind::Positive,
            "rating" => Kind::Rating,
            "boolean" => Kind::Boolean,
            "currency" => Kind::Currency,
            "country" => Kind::Country,
            _ => return None,
        })
    }

    /// How a problem names it.
    fn label(self) -> &'static str {
        match self {
            Kind::Text => "Text",
            Kind::Url => "URL",
            Kind::Date | Kind::Future => "Date (2026-01-31)",
            Kind::DateTime | Kind::Zoned => "DateTime (2026-01-31T09:30:00+00:00)",
            Kind::Time => "Time (09:30:00)",
            Kind::Duration => "Duration (PT1H30M)",
            Kind::Number => "Number (12.50)",
            Kind::Whole => "Integer (12)",
            Kind::Positive => "Number > 0",
            Kind::Rating => "Number, 60% or 6/10",
            Kind::Boolean => "True, False",
            Kind::Currency => "ISO 4217 (EUR)",
            Kind::Country => "ISO 3166-1 (DE)",
        }
    }
}

#[derive(Clone, Debug)]
enum Want {
    /// An item of this type, which has to follow the named shape.
    Type(&'static str, Option<&'static str>),
    Word(Vec<&'static str>),
    Kind(Kind),
}

/// A property, or one of an item that is its value.
type Path = Vec<&'static str>;

#[derive(Clone, Debug)]
enum Condition {
    Has(Vec<Path>),
    Is(Path, &'static str),
    HeldBy(Vec<&'static str>),
    Top,
    Last,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mark {
    Required,
    Recommended,
    Optional,
    Holder,
}

#[derive(Clone, Debug)]
struct Rule {
    mark: Mark,
    paths: Vec<Path>,
    /// The properties as a problem names them.
    label: String,
    least: usize,
    values: Vec<Want>,
    /// With what each has to be.
    conditions: Vec<(Condition, bool)>,
}

#[derive(Debug, Default)]
struct Feature {
    name: &'static str,
    on: Vec<&'static str>,
    not: Vec<&'static str>,
    when: Vec<Condition>,
    rules: Vec<Rule>,
}

#[derive(Debug, Default)]
struct Rules {
    features: Vec<Feature>,
    shapes: HashMap<&'static str, Vec<Rule>>,
    /// Lines that mean nothing; a test sees to it that there are none.
    unread: Vec<&'static str>,
}

static RULES: LazyLock<Rules> = LazyLock::new(|| read(DATA));

fn read(data: &'static str) -> Rules {
    let mut out = Rules::default();
    let mut sets: HashMap<&str, Vec<&'static str>> = HashMap::new();
    let mut shape = None;
    for line in data.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
        let known = match (word, out.features.last_mut()) {
            ("feature", _) => {
                let name = rest.split(" = ").next().unwrap_or(rest);
                out.features.push(Feature { name, ..Feature::default() });
                shape = None;
                true
            }
            ("shape", _) => {
                out.shapes.insert(rest, Vec::new());
                shape = Some(rest);
                true
            }
            ("set", _) => {
                let mut words = rest.split(' ');
                words.next().is_some_and(|name| sets.insert(name, words.collect()).is_none())
            }
            ("on", Some(f)) => {
                for t in rest.split(' ') {
                    match t.strip_prefix('-') {
                        Some(t) => f.not.push(t),
                        None => f.on.push(t),
                    }
                }
                true
            }
            ("when", Some(f)) => {
                f.when.push(condition(rest));
                true
            }
            (_, f) => match rule(word, rest, &sets) {
                Some(r) => match shape.and_then(|s| out.shapes.get_mut(s)).or(f.map(|f| &mut f.rules)) {
                    Some(rules) => {
                        rules.push(r);
                        true
                    }
                    None => false,
                },
                None => false,
            },
        };
        if !known {
            out.unread.push(line);
        }
    }
    out
}

fn paths(words: &'static str) -> Vec<Path> {
    words.split('|').map(|p| p.split('.').collect()).collect()
}

fn condition(words: &'static str) -> Condition {
    match (words, words.strip_prefix('^'), words.split_once('=')) {
        ("@top", ..) => Condition::Top,
        ("@last", ..) => Condition::Last,
        (_, Some(held), _) => Condition::HeldBy(held.split('|').collect()),
        (_, _, Some((path, word))) => Condition::Is(path.split('.').collect(), word),
        _ => Condition::Has(paths(words)),
    }
}

fn rule(mark: &str, rest: &'static str, sets: &HashMap<&str, Vec<&'static str>>) -> Option<Rule> {
    let mark = match mark {
        "!" => Mark::Required,
        "?" => Mark::Recommended,
        "~" => Mark::Optional,
        "^" => Mark::Holder,
        _ => return None,
    };
    let mut words = rest.split(' ');
    let property = words.next()?;
    let (property, least) = match property.split_once('{') {
        Some((p, n)) => (p, n.strip_suffix('}')?.parse().ok()?),
        None => (property, 1),
    };
    let mut r = Rule { mark, paths: paths(property), label: property.replace('|', " / "), least, values: Vec::new(), conditions: Vec::new() };
    while let Some(word) = words.next() {
        if word == "if" || word == "unless" {
            r.conditions.push((condition(words.next()?), word == "if"));
            continue;
        }
        // `$Reviewed:named`: the shape goes to each type of the set.
        let (word, shape) = word.split_once(':').map_or((word, None), |(w, s)| (w, Some(s)));
        let set = match word.strip_prefix('$') {
            Some(name) => sets.get(name)?.as_slice(),
            None => &[word],
        };
        for &v in set {
            r.values.push(match (v.strip_prefix('='), Kind::named(v)) {
                (Some(list), _) => Want::Word(list.split(',').collect()),
                (None, Some(kind)) => Want::Kind(kind),
                (None, None) if v.starts_with(|c: char| c.is_ascii_uppercase() || c.is_ascii_digit()) => Want::Type(v, shape),
                _ => return None,
            });
        }
    }
    Some(r)
}

/// A richer form of a search result that a page's structured data asks for.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Detected {
    pub feature: String,
    /// How many items ask for it.
    pub items: u32,
    /// How many of them have everything it needs.
    pub eligible: u32,
}

/// A problem and where it is.
pub(crate) struct Spot {
    /// The item the problem is told of: the first of those with its address.
    pub item: usize,
    /// The item and the place of the property whose value is wrong; without a place, the item itself.
    pub at: (usize, Option<usize>),
    pub problem: Problem,
}

/// Looks for every feature in a page's items. `today` tells which dates have passed.
pub(crate) fn check(all: &Items, case_sensitive: bool, today: NaiveDate) -> (Vec<Detected>, Vec<Spot>) {
    let mut c = Checker::new(&all.items, case_sensitive, today);
    let mut found = Vec::new();
    let mut spots = Vec::new();
    let mut known = HashSet::new();
    for feature in &RULES.features {
        let mut d = Detected { feature: feature.name.into(), items: 0, eligible: 0 };
        for i in 0..all.items.len() {
            if c.first_of(i) != i || !c.asks_for(feature, i) {
                continue;
            }
            c.feature = feature.name;
            c.spots.clear();
            c.seen.clear();
            c.follow(i, &feature.rules, true);
            d.items += 1;
            d.eligible += u32::from(!c.spots.iter().any(|s| s.problem.severity() == crate::structured::Severity::Error));
            // Two items can share one that has a problem.
            spots.extend(c.spots.drain(..).filter(|s| known.insert((s.at, s.problem.clone()))));
        }
        if d.items > 0 {
            found.push(d);
        }
    }
    (found, spots)
}

struct Checker<'a> {
    items: &'a [Item],
    /// For each item, the first with the same address that says what it is; itself if there's none.
    first: Vec<usize>,
    /// The items that are one thing, under the first of them.
    same: HashMap<usize, Vec<usize>>,
    /// Which items have it as a value, and of what property.
    holders: Vec<Vec<(usize, &'a str)>>,
    case_sensitive: bool,
    today: NaiveDate,
    budget: usize,
    feature: &'static str,
    spots: Vec<Spot>,
    /// Shapes already checked on an item, for items that point at each other.
    seen: HashSet<(&'static str, usize, bool)>,
}

impl<'a> Checker<'a> {
    fn new(items: &'a [Item], case_sensitive: bool, today: NaiveDate) -> Checker<'a> {
        let mut by_id: HashMap<(Format, &str), usize> = HashMap::new();
        for (i, it) in items.iter().enumerate().filter(|(_, it)| !it.types.is_empty()) {
            if let Some(id) = &it.id {
                by_id.entry((it.format, id)).or_insert(i);
            }
        }
        let first: Vec<usize> =
            items.iter().enumerate().map(|(i, it)| it.id.as_ref().and_then(|id| by_id.get(&(it.format, id.as_str())).copied()).unwrap_or(i)).collect();
        let mut same: HashMap<usize, Vec<usize>> = HashMap::new();
        let mut holders = vec![Vec::new(); items.len()];
        for (i, (it, &f)) in items.iter().zip(&first).enumerate() {
            same.entry(f).or_default().push(i);
            for (p, v) in &it.props {
                if let Value::Item(v) = v
                    && let Some(held) = first.get(*v).and_then(|&t| holders.get_mut(t))
                {
                    held.push((f, p.as_str()));
                }
            }
        }
        Checker { items, first, same, holders, case_sensitive, today, budget: BUDGET, feature: "", spots: Vec::new(), seen: HashSet::new() }
    }

    fn is(&self, name: &str, other: &str) -> bool {
        if self.case_sensitive { name == other } else { name.eq_ignore_ascii_case(other) }
    }

    /// The first item with the same address that says what `i` is; `i` itself when there is none.
    fn first_of(&self, i: usize) -> usize {
        self.first.get(i).copied().unwrap_or(i)
    }

    fn types(&self, i: usize) -> impl Iterator<Item = &'a String> + use<'a> {
        let items = self.items;
        let same = self.same.get(&i).cloned().unwrap_or_default();
        same.into_iter().flat_map(move |m| items.get(m).into_iter().flat_map(|it| &it.types))
    }

    fn is_one_of(&self, i: usize, on: &[&str], not: &[&str]) -> bool {
        self.types(i).any(|t| schema_org::is_under(t, on, not, self.case_sensitive))
    }

    /// Whether it only points at something this page doesn't describe.
    fn is_elsewhere(&self, i: usize) -> bool {
        self.items.get(i).is_some_and(|it| it.id.is_some() && it.types.is_empty() && it.props.is_empty())
    }

    fn asks_for(&mut self, f: &Feature, i: usize) -> bool {
        self.is_one_of(i, &f.on, &f.not) && f.when.iter().all(|c| self.holds(i, c))
    }

    /// The values a path leads to from an item, each with where its first property stands.
    /// An empty text is no value.
    fn values(&mut self, i: usize, path: &[&str]) -> Vec<((usize, usize), &'a Value)> {
        let Some((name, rest)) = path.split_first() else { return Vec::new() };
        let mut out = Vec::new();
        for m in self.same.get(&i).cloned().unwrap_or_default() {
            let Some(props) = self.items.get(m).map(|it| &it.props) else { continue };
            self.budget = self.budget.saturating_sub(props.len() + 1);
            if self.budget == 0 {
                break;
            }
            for (at, (prop, v)) in props.iter().enumerate() {
                if !self.is(prop, name) {
                    continue;
                }
                match v {
                    Value::Text(t) if t.trim().is_empty() => {}
                    _ if rest.is_empty() => out.push(((m, at), v)),
                    Value::Item(inner) => out.extend(self.values(self.first_of(*inner), rest).into_iter().map(|(_, v)| ((m, at), v))),
                    Value::Text(_) => {}
                }
            }
        }
        out
    }

    fn holds(&mut self, i: usize, c: &Condition) -> bool {
        match c {
            Condition::Has(paths) => paths.iter().any(|p| !self.values(i, p).is_empty()),
            Condition::Is(path, word) => self.values(i, path).into_iter().any(|(_, v)| match v {
                Value::Text(t) => short(t).eq_ignore_ascii_case(word),
                Value::Item(v) => self.types(self.first_of(*v)).any(|t| t.eq_ignore_ascii_case(word)),
            }),
            Condition::HeldBy(props) => self.held_by(i, props).is_some(),
            // One with its own address is described for itself, whatever else points at it.
            Condition::Top => self.holders.get(i).is_none_or(Vec::is_empty) || self.items.get(i).is_some_and(|it| it.id.is_some()),
            Condition::Last => self.is_last(i),
        }
    }

    fn held_by(&self, i: usize, props: &[&str]) -> Option<usize> {
        self.holders.get(i).into_iter().flatten().find(|(_, p)| props.iter().any(|q| self.is(p, q))).map(|(h, _)| *h)
    }

    /// Whether it has the highest position of its list.
    fn is_last(&mut self, i: usize) -> bool {
        let Some(list) = self.held_by(i, &["itemListElement"]) else { return false };
        let mut last = None;
        for (_, v) in self.values(list, &["itemListElement"]) {
            let Value::Item(v) = v else { continue };
            let v = self.first_of(*v);
            let position = self.values(v, &["position"]).first().and_then(|(_, p)| if let Value::Text(t) = p { t.trim().parse::<u32>().ok() } else { None });
            if last.is_none_or(|(top, _)| position >= top) {
                last = Some((position, v));
            }
        }
        last.is_some_and(|(_, v)| v == i)
    }

    /// Checks the rules on an item. What a part that needn't be there lacks is only a warning.
    fn follow(&mut self, i: usize, rules: &'static [Rule], needed: bool) {
        for r in rules {
            if self.budget == 0 {
                return;
            }
            if !r.conditions.iter().all(|(c, wanted)| self.holds(i, c) == *wanted) {
                continue;
            }
            let required = needed && r.mark == Mark::Required;
            let feature = || self.feature.to_string();
            if r.mark == Mark::Holder {
                let names: Vec<&str> = r.paths.iter().flatten().copied().collect();
                let Some(h) = self.held_by(i, &names) else { continue };
                let on: Vec<&str> = r.values.iter().filter_map(|v| if let Want::Type(t, _) = v { Some(*t) } else { None }).collect();
                if !self.is_one_of(h, &on, &[]) {
                    let problem = Problem::NotFor { feature: feature(), holder: self.items.get(h).map(Item::name).unwrap_or_default() };
                    self.spots.push(Spot { item: i, at: (i, None), problem });
                } else if self.values(h, &["name"]).is_empty() {
                    let problem = Problem::Missing { feature: feature(), property: "name".into(), required: needed };
                    self.spots.push(Spot { item: h, at: (h, None), problem });
                }
                continue;
            }
            let values: Vec<_> = r.paths.iter().flat_map(|p| self.values(i, p).into_iter().map(move |(at, v)| (p, at, v))).collect();
            // Cut short, they say nothing about what's missing.
            if self.budget == 0 {
                return;
            }
            if values.len() < r.least && r.mark != Mark::Optional {
                let feature = self.feature.to_string();
                let property = r.label.clone();
                let problem = match r.least {
                    1 => Problem::Missing { feature, property, required },
                    n => Problem::TooFew { feature, property, least: n as u32, required },
                };
                // Nothing at all is told once, by the rule that asks for one.
                if r.least == 1 || !values.is_empty() {
                    self.spots.push(Spot { item: i, at: (i, None), problem });
                }
            }
            if r.values.is_empty() {
                continue;
            }
            for (path, at, v) in values {
                if let Err(problem) = self.fits(i, v, &r.values, &path.join("."), required) {
                    self.spots.push(Spot { item: i, at: (at.0, Some(at.1)), problem });
                }
            }
        }
    }

    fn fits(&mut self, i: usize, v: &Value, wants: &'static [Want], property: &str, required: bool) -> Result<(), Problem> {
        let mut closest = None;
        for want in wants {
            match (want, v) {
                (Want::Type(t, shape), Value::Item(v)) => {
                    let v = self.first_of(*v);
                    if self.is_elsewhere(v) {
                        return Ok(());
                    }
                    if self.is_one_of(v, &[t], &[]) {
                        if let Some(shape) = shape
                            && self.seen.insert((shape, v, required))
                            && let Some(rules) = RULES.shapes.get(shape)
                        {
                            self.follow(v, rules, required);
                        }
                        return Ok(());
                    }
                }
                (Want::Word(words), v) => {
                    let said = match v {
                        Value::Text(t) => t.clone(),
                        Value::Item(v) => self.items.get(*v).map(Item::name).unwrap_or_default(),
                    };
                    if words.iter().any(|w| self.is(short(said.trim()), w)) {
                        return Ok(());
                    }
                }
                (Want::Kind(Kind::Url), Value::Item(v)) => {
                    let v = self.first_of(*v);
                    if self.items.get(v).is_some_and(|it| it.id.is_some()) || !self.values(v, &["url"]).is_empty() {
                        return Ok(());
                    }
                }
                (Want::Kind(kind), Value::Text(t)) => match self.reads_as(i, t.trim(), *kind, property, required) {
                    Ok(true) => return Ok(()),
                    Ok(false) => {}
                    Err(p) => closest = Some(p),
                },
                _ => {}
            }
        }
        Err(closest.unwrap_or_else(|| {
            let names = wants.iter().flat_map(|w| match w {
                Want::Type(t, _) => vec![*t],
                Want::Word(w) => w.clone(),
                Want::Kind(k) => vec![k.label()],
            });
            Problem::Wrong { feature: self.feature.into(), property: property.into(), expected: names.collect::<Vec<_>>().join(" / "), required }
        }))
    }

    /// Whether a text is of a kind; an error when it is, but says something it shouldn't.
    fn reads_as(&mut self, i: usize, t: &str, kind: Kind, property: &str, required: bool) -> Result<bool, Problem> {
        let (feature, property) = (self.feature.to_string(), property.to_string());
        Ok(match kind {
            Kind::Text => true,
            Kind::Url => is_url(t),
            Kind::Date | Kind::DateTime => moment(t).is_some(),
            Kind::Zoned => match moment(t) {
                Some((_, false)) => return Err(Problem::NoTimeZone { feature, property }),
                m => m.is_some(),
            },
            Kind::Future => match moment(t) {
                Some((day, _)) if day < self.today => return Err(Problem::Past { feature, property }),
                m => m.is_some(),
            },
            Kind::Time => is_time(t),
            Kind::Duration => is_duration(t),
            Kind::Number => number(t).is_some(),
            Kind::Whole => t.parse::<u64>().is_ok(),
            Kind::Positive => number(t).is_some_and(|n| n > 0.0),
            Kind::Rating => {
                let parts: Option<Vec<f64>> = t.trim_end_matches('%').split('/').map(|p| number(p.trim())).collect();
                let Some(parts) = parts else { return Ok(false) };
                if parts.len() > 2 {
                    return Ok(false);
                }
                if let ([n], false) = (parts.as_slice(), t.ends_with('%')) {
                    let mut limit = |name, usual: f64| {
                        let said = self.values(i, &[name]);
                        said.iter().find_map(|(_, v)| if let Value::Text(t) = v { number(t.trim()) } else { None }).unwrap_or(usual)
                    };
                    let (least, most) = (limit("worstRating", 1.0), limit("bestRating", 5.0));
                    if *n < least || *n > most {
                        return Err(Problem::OutOfRange { feature, property, least: least.to_string(), most: most.to_string(), required });
                    }
                }
                true
            }
            Kind::Boolean => ["true", "false"].iter().any(|b| short(t).eq_ignore_ascii_case(b)),
            Kind::Currency => self.is_code(t, 3),
            Kind::Country => self.is_code(t, 2),
        })
    }

    fn is_code(&self, t: &str, letters: usize) -> bool {
        t.len() == letters && t.bytes().all(|b| b.is_ascii_uppercase() || (!self.case_sensitive && b.is_ascii_lowercase()))
    }
}

fn number(t: &str) -> Option<f64> {
    // `parse` also takes "inf" and "nan".
    t.parse().ok().filter(|n: &f64| n.is_finite())
}

fn is_url(t: &str) -> bool {
    !t.contains(char::is_whitespace)
        && match Url::parse(t) {
            Ok(u) => u.has_host() || u.scheme() == "data",
            Err(_) => !t.contains("://") && t.contains(['/', '.', '#']),
        }
}

/// The day a date (or date and time) names, and whether it says the time zone.
fn moment(t: &str) -> Option<(NaiveDate, bool)> {
    if matches!(t.len(), 4 | 7) {
        let month = t.get(4..).filter(|m| !m.is_empty()).map_or(Some("01"), |m| m.strip_prefix('-'))?;
        return Some((NaiveDate::from_ymd_opt(t.get(..4)?.parse().ok()?, month.parse().ok()?, 1)?, false));
    }
    let day = t.get(..10).filter(|d| d.bytes().all(|b| b.is_ascii_digit() || b == b'-'))?;
    let day = NaiveDate::parse_from_str(day, "%Y-%m-%d").ok()?;
    let time = &t[10..];
    if time.is_empty() {
        return Some((day, false));
    }
    let time = time.strip_prefix(['T', 't', ' '])?;
    is_time(time).then(|| (day, time.contains(['Z', 'z', '+', '-'])))
}

/// `09:30`, `09:30:00`, `09:30:00.5+02:00`.
fn is_time(t: &str) -> bool {
    let (clock, zone) = match t.find(['Z', 'z', '+', '-']) {
        Some(at) => (&t[..at], &t[at..]),
        None => (t, ""),
    };
    let zone = zone.trim_start_matches(['+', '-']).replace(':', "");
    let zone_ok = zone.is_empty() && !t.ends_with(['+', '-'])
        || zone.eq_ignore_ascii_case("z")
        || (matches!(zone.len(), 2 | 4) && zone.bytes().all(|b| b.is_ascii_digit()));
    let parts: Vec<Option<f64>> = clock.trim().split(':').map(|p| number(p).filter(|_| p.len() >= 2)).collect();
    let below = |i: usize, most: f64| parts.get(i).is_none_or(|p| p.is_some_and(|p| (0.0..most).contains(&p)));
    zone_ok && matches!(parts.len(), 2 | 3) && below(0, 25.0) && below(1, 60.0) && below(2, 61.0)
}

/// `PT1H30M`, `P1DT2H`.
fn is_duration(t: &str) -> bool {
    let Some(rest) = t.strip_prefix(['P', 'p']) else { return false };
    let (days, time) = rest.split_once(['T', 't']).map_or((rest, None), |(d, t)| (d, Some(t)));
    let reads = |mut s: &str, units: &str| {
        let mut units = units.chars();
        while !s.is_empty() {
            let Some(at) = s.find(|c: char| c.is_ascii_alphabetic()) else { return false };
            if number(&s[..at]).is_none() || !units.any(|u| s[at..].starts_with([u, u.to_ascii_lowercase()])) {
                return false;
            }
            s = &s[at + 1..];
        }
        true
    };
    !rest.is_empty() && reads(days, "YMWD") && time.is_none_or(|t| !t.is_empty() && reads(t, "HMS"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::StructuredChecks;
    use crate::dom::Dom;
    use crate::structured::{Severity, items};

    fn check_json(json: &str) -> (Vec<String>, Vec<String>) {
        let html = format!("<script type=\"application/ld+json\">{json}</script>");
        let all = items(&Dom::parse(&html), &Url::parse("https://site.test/p/").expect("url"), &StructuredChecks::default());
        assert!(all.parse_errors.is_empty(), "{:?}", all.parse_errors);
        let (found, spots) = check(&all, false, NaiveDate::from_ymd_opt(2026, 6, 1).expect("date"));
        let found = found.iter().map(|d| format!("{} {}/{}", d.feature, d.eligible, d.items)).collect();
        let mark = |p: &Problem| if p.severity() == Severity::Error { "!" } else { "?" };
        (found, spots.iter().map(|s| format!("{}{}: {}", mark(&s.problem), all.items[s.item].name(), s.problem.text())).collect())
    }

    /// The errors found, warnings left out.
    fn errors(json: &str) -> Vec<String> {
        check_json(json).1.into_iter().filter(|p| p.starts_with('!')).collect()
    }

    #[test]
    fn the_rules_file_only_names_what_exists() {
        assert!(RULES.unread.is_empty(), "{:?}", RULES.unread);
        let mut types: Vec<&str> = RULES.features.iter().flat_map(|f| f.on.iter().chain(&f.not)).copied().collect();
        let mut props = Vec::new();
        let all = RULES.features.iter().flat_map(|f| &f.rules).chain(RULES.shapes.values().flatten());
        for r in all {
            props.extend(r.paths.iter().flatten().copied());
            for (c, _) in &r.conditions {
                match c {
                    Condition::Has(p) => props.extend(p.iter().flatten().copied()),
                    Condition::Is(p, _) => props.extend(p.iter().copied()),
                    Condition::HeldBy(p) => props.extend(p.iter().copied()),
                    _ => {}
                }
            }
            for v in &r.values {
                if let Want::Type(t, shape) = v {
                    types.push(t);
                    assert!(shape.is_none_or(|s| RULES.shapes.contains_key(s)), "no shape {shape:?}");
                }
            }
        }
        let odd: Vec<_> = types.iter().filter(|t| !schema_org::is_type(t, true)).collect();
        assert!(odd.is_empty(), "types: {odd:?}");
        // "xPath" is how the documentation writes schema.org's "xpath".
        let odd: Vec<_> = props.iter().filter(|p| **p != "xPath" && !schema_org::is_property(p, true)).collect();
        assert!(odd.is_empty(), "properties: {odd:?}");
    }

    #[test]
    fn a_product_for_sale_can_be_shown_once_nothing_is_missing() {
        let good = r#"{"@context":"https://schema.org","@type":"Product","name":"Boots","image":"/boots.jpg","offers":{"@type":"Offer","price":"59.90","priceCurrency":"EUR"}}"#;
        let (found, problems) = check_json(good);
        assert_eq!(found, ["Product Snippet 1/1", "Merchant Listing 1/1"]);
        assert!(problems.iter().all(|p| p.starts_with('?')), "{problems:?}");

        let bad = good.replace("59.90", "59,90 €").replace(r#""image":"/boots.jpg","#, "");
        let (found, _) = check_json(&bad);
        assert_eq!(found, ["Product Snippet 0/1", "Merchant Listing 0/1"]);
        let told = errors(&bad);
        assert!(told.iter().any(|p| p.contains("image")) && told.iter().any(|p| p.starts_with("!Offer") && p.contains("price")), "{told:?}");
    }

    #[test]
    fn items_that_point_at_each_other_are_read_as_one_thing() {
        let graph = r##"{"@context":"https://schema.org","@graph":[
            {"@type":"Article","headline":"Hi","author":{"@id":"#ada"},"publisher":{"@id":"#elsewhere"}},
            {"@type":"Person","@id":"#ada","name":"Ada","sameAs":"https://ada.test/","knows":{"@id":"#ada"}}]}"##;
        let (found, problems) = check_json(graph);
        assert_eq!(found, ["Article 1/1"]);
        assert!(!problems.iter().any(|p| p.contains("author") || p.contains("Person")), "{problems:?}");
    }

    #[test]
    fn a_rating_needs_something_to_rate_and_a_scale_it_fits() {
        let rated = |holder: &str, rating: &str| {
            format!(
                r#"{{"@context":"https://schema.org","@type":"{holder}","name":"X","aggregateRating":{{"@type":"AggregateRating","ratingCount":3,{rating}}}}}"#
            )
        };
        assert!(errors(&rated("Book", r#""ratingValue":4.5"#)).is_empty());
        assert!(errors(&rated("Book", r#""ratingValue":8,"bestRating":10"#)).is_empty());
        assert!(errors(&rated("Book", r#""ratingValue":"80%""#)).is_empty());
        assert_eq!(errors(&rated("Book", r#""ratingValue":8"#)).len(), 1, "above the usual 5");
        assert_eq!(errors(&rated("Service", r#""ratingValue":4"#)).len(), 1, "services can't be shown with a rating");
        let alone = r#"{"@context":"https://schema.org","@type":"AggregateRating","ratingValue":4,"ratingCount":3}"#;
        assert_eq!(errors(alone).len(), 1, "of nothing");
    }

    #[test]
    fn only_the_last_breadcrumb_goes_without_an_address() {
        let trail = |first: &str, second: &str| {
            format!(
                r#"{{"@context":"https://schema.org","@type":"BreadcrumbList","itemListElement":[
                {{"@type":"ListItem","position":2,"name":"Boots"{second}}},{{"@type":"ListItem","position":1,"name":"Shop"{first}}}]}}"#
            )
        };
        assert_eq!(errors(&trail(r#","item":"https://site.test/""#, "")), [""; 0]);
        assert!(errors(&trail(r#","item":{"@id":"https://site.test/"}"#, "")).is_empty());
        assert_eq!(errors(&trail("", r#","item":"https://site.test/b""#)).len(), 1);
    }

    #[test]
    fn what_an_optional_part_lacks_is_a_warning() {
        let (found, problems) = check_json(
            r#"{"@context":"https://schema.org","@type":"Article","headline":"Hi","author":{"@type":"Person"},"image":"/a.jpg","datePublished":"2026-01-01"}"#,
        );
        assert_eq!(found, ["Article 1/1"]);
        assert!(problems.iter().any(|p| p.starts_with("?Person") && p.contains("name")), "{problems:?}");
        assert!(problems.iter().any(|p| p.contains("datePublished")), "no time zone: {problems:?}");
    }

    #[test]
    fn conditions_decide_what_is_needed() {
        let job = |more: &str| {
            format!(
                r#"{{"@context":"https://schema.org","@type":"JobPosting","title":"Baker","description":"Bake","datePosted":"2026-05-01","hiringOrganization":"Bread Ltd",{more}}}"#
            )
        };
        assert!(errors(&job(r#""jobLocationType":"TELECOMMUTE","applicantLocationRequirements":{"@type":"Country","name":"DE"}"#)).is_empty());
        assert!(!errors(&job(r#""validThrough":"2026-07-01""#)).is_empty(), "nowhere to work");
        let (_, past) =
            check_json(&job(r#""validThrough":"2026-05-02","jobLocationType":"TELECOMMUTE","applicantLocationRequirements":{"@type":"Country","name":"DE"}"#));
        let (_, open) =
            check_json(&job(r#""validThrough":"2026-07-01","jobLocationType":"TELECOMMUTE","applicantLocationRequirements":{"@type":"Country","name":"DE"}"#));
        assert!(past.len() > open.len(), "closed since: {past:?}");
    }

    #[test]
    fn texts_are_read_as_what_they_should_be() {
        for (reads, good, bad) in [
            (is_duration as fn(&str) -> bool, vec!["PT30M", "P1DT2H", "PT1H30M5.5S", "P2W"], vec!["30 min", "P", "PT", "PT30", "1H", "PT5M1H"]),
            (is_time, vec!["09:30", "09:30:00Z", "23:59:59+02:00", "08:00:00.123-0500"], vec!["9", "25:99", "noon", "09:30:00+"]),
            (is_url, vec!["https://a.test/x", "/a.jpg", "a.jpg", "#x"], vec!["red boots", "boots", "https://"]),
            (
                |t| moment(t).is_some(),
                vec!["2026-01-31", "2026-01-31T10:00", "2026-01-31 10:00:00+01:00", "2026"],
                vec!["31.01.2026", "2026-13-01", "2026-01-31x", "ööööö", "soon"],
            ),
            (|t| number(t).is_some(), vec!["5", "5.50", "0"], vec!["5,50", "€5", "inf", ""]),
        ] {
            assert!(good.iter().all(|t| reads(t)), "{:?}", good.iter().find(|t| !reads(t)));
            assert!(!bad.iter().any(|t| reads(t)), "{:?}", bad.iter().find(|t| reads(t)));
        }
    }

    #[test]
    fn items_made_to_take_long_are_given_up_on() {
        let crumbs = r#"{"@type":"ListItem","position":1,"name":"x"},"#.repeat(4000);
        let crumbs = format!(r#"{{"@context":"https://schema.org","@type":"BreadcrumbList","itemListElement":[{}]}}"#, crumbs.trim_end_matches(','));
        assert!(errors(&crumbs).len() < 4000, "it stopped before the end");
        let offer = (0..300).map(|i| format!(r##"{{"@id":"#o{i}"}}"##)).collect::<Vec<_>>().join(",");
        let shared = (0..300).map(|i| format!(r##"{{"@type":"Product","name":"x","offers":[{offer}]}},{{"@type":"Offer","@id":"#o{i}"}}"##));
        let (_, problems) = check_json(&format!(r#"{{"@context":"https://schema.org","@graph":[{}]}}"#, shared.collect::<Vec<_>>().join(",")));
        let prices = problems.iter().filter(|p| p.starts_with("!Offer") && p.contains("price /")).count();
        assert!(prices <= 600, "a shared offer's problem is told once for each feature: {prices}");
    }
}
