//! The chain reports: where redirects and canonicals lead, step by step.

use std::collections::{HashMap, HashSet};

use crawlcraft_core::columns::redirect;
use crawlcraft_core::{LinkKind, LinkRecord, PageRecord};

use crate::reports::{Table, indexability};
use crate::session::CrawlData;

/// Steps every table has columns for; a longer chain adds its own.
const STEPS_SHOWN: usize = 10;
/// Longest chain followed.
const MOST_STEPS: usize = 64;
/// Of each step, the columns that say what it is.
const PER_STEP: [&str; 5] = ["Content", "Status Code", "Status", "Redirect Type", "Redirect URL"];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Follow {
    Redirects,
    Canonicals,
    Both,
}

/// Which chains a report has.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pick {
    Any,
    /// Those of two steps or more, and loops.
    Chains,
    /// Those that end in no answer, a client error or a server error.
    Errors,
}

/// Where a URL sends its visitors (or names as the address to use), and by what.
struct Step {
    canonical: bool,
    kind: &'static str,
    to: String,
}

fn step(r: &PageRecord, follow: Follow) -> Option<Step> {
    if follow != Follow::Canonicals
        && let Some((kind, to)) = redirect(r)
    {
        return Some(Step { canonical: false, kind, to });
    }
    let other = r.canonicals.first().filter(|c| follow != Follow::Redirects && **c != r.address);
    other.map(|c| Step { canonical: true, kind: "Canonical", to: c.clone() })
}

/// Whether a visitor is sent on for now, not for good.
fn temporary(r: &PageRecord, s: Option<&Step>) -> bool {
    matches!(r.status_code, 302 | 303 | 307) || s.is_some_and(|s| [LinkKind::MetaRefresh.label(), LinkKind::HttpRefresh.label()].contains(&s.kind))
}

/// One chain from a starting URL.
struct Chain<'a> {
    /// The URLs on the way that were crawled, the first one included, each with its step.
    way: Vec<(&'a PageRecord, Option<&'a Step>)>,
    looped: bool,
    temporary: bool,
    last: &'a str,
    last_page: Option<&'a PageRecord>,
}

impl Chain<'_> {
    fn steps(&self) -> usize {
        self.way.iter().filter(|w| w.1.is_some()).count()
    }

    fn is(&self, pick: Pick) -> bool {
        match pick {
            Pick::Any => self.steps() > 0,
            Pick::Chains => self.steps() >= 2 || self.looped,
            // A URL robots.txt blocks isn't an error.
            Pick::Errors => {
                self.steps() > 0 && self.last_page.is_some_and(|r| !r.blocked_by_robots && (r.status_code == 0 || matches!(r.status_code / 100, 4 | 5)))
            }
        }
    }

    fn kind(&self) -> &'static str {
        let kinds: HashSet<&str> = self.way.iter().filter_map(|w| w.1).map(|s| s.kind).collect();
        if kinds.len() > 1 { "Mixed" } else { self.way.iter().find_map(|w| w.1).map_or("", |s| s.kind) }
    }
}

struct Steps<'a> {
    d: &'a CrawlData,
    of: HashMap<&'a str, Step>,
}

impl<'a> Steps<'a> {
    fn walk(&'a self, start: &'a PageRecord) -> Chain<'a> {
        let mut c = Chain { way: Vec::new(), looped: false, temporary: false, last: &start.address, last_page: Some(start) };
        let mut seen: HashSet<&str> = HashSet::new();
        let mut at = Some(start);
        while let Some(r) = at {
            let step = self.of.get(r.address.as_str());
            if let Some(s) = step {
                (c.last, c.last_page) = (&s.to, self.d.get(&s.to));
            }
            if !seen.insert(&r.address) {
                c.looped = true;
                break;
            }
            c.temporary |= temporary(r, step);
            c.way.push((r, step));
            at = c.last_page.filter(|_| step.is_some() && c.way.len() < MOST_STEPS);
        }
        c
    }
}

/// The chains `pick` names. A chain is listed from the first URL of it, once for each link to that URL. In list
/// mode it's each uploaded URL instead, once and whatever it leads to, so that the table answers the list.
pub(crate) fn table(d: &CrawlData, follow: Follow, pick: Pick) -> Table {
    let steps = Steps { d, of: d.records.iter().filter_map(|r| Some((r.address.as_str(), step(r, follow)?))).collect() };
    let listed = !d.list_order.is_empty();
    // How many other URLs step to a URL, told apart by redirects and canonicals.
    let mut before: HashMap<(bool, &str), u32> = HashMap::new();
    for (_, s) in steps.of.iter().filter(|(from, s)| **from != s.to) {
        *before.entry((s.canonical, s.to.as_str())).or_default() += 1;
    }
    let stepped_to = |r: &PageRecord| steps.of.get(r.address.as_str()).and_then(|s| before.get(&(s.canonical, r.address.as_str()))).copied().unwrap_or(0);
    // A loop nothing else leads into has no first URL: it's listed from its first address, as a pair always is.
    let opens_loop = |c: &Chain, start: &PageRecord| {
        let round = c.way.last().and_then(|w| w.1).is_some_and(|s| s.to == start.address);
        round && c.way.iter().all(|(r, _)| r.address >= start.address) && (c.way.len() == 2 || c.way.iter().all(|(r, _)| stepped_to(r) == 1))
    };
    let chains: Vec<Chain> = if listed {
        let uploaded = d.list_order.iter().filter_map(|u| d.get(u)).map(|r| steps.walk(r));
        uploaded.filter(|c| pick != Pick::Errors || c.is(pick)).collect()
    } else {
        let starts = d.records.iter().filter(|r| steps.of.contains_key(r.address.as_str()));
        starts.map(|r| (r, steps.walk(r))).filter(|(r, c)| (stepped_to(r) == 0 || opens_loop(c, r)) && c.is(pick)).map(|(_, c)| c).collect()
    };
    let mut links: HashMap<&str, Vec<&LinkRecord>> = HashMap::new();
    if !listed {
        let starts: HashSet<&str> = chains.iter().filter_map(|c| c.way.first()).map(|w| w.0.address.as_str()).collect();
        for l in d.links.iter().filter(|l| starts.contains(l.to.as_str())) {
            links.entry(l.to.as_str()).or_default().push(l);
        }
    }
    let number = match follow {
        Follow::Redirects => "Number of Redirects",
        Follow::Canonicals => "Number of Canonicals",
        Follow::Both => "Number of Redirects/Canonicals",
    };
    let mut t = Table::new(&["Chain Type", number, "Loop"]);
    t.headers.extend((!listed).then(|| "Source".to_string()));
    t.headers.extend((follow != Follow::Canonicals).then(|| "Temp Redirect in Chain".to_string()));
    let about = ["Address", "Final Address", "Final Indexability", "Final Indexability Status", "Final Content", "Final Status Code", "Final Status"];
    t.headers.extend(about.into_iter().chain(["Alt Text", "Anchor Text", "Link Path", "Link Position"]).map(String::from));
    let most = chains.iter().map(|c| c.way.len() + usize::from(c.looped)).max().unwrap_or(0).max(STEPS_SHOWN);
    t.headers.extend((1..=most).flat_map(|i| PER_STEP.map(|what| format!("{what} {i}"))));
    for c in &chains {
        let Some((start, _)) = c.way.first() else { continue };
        let from = links.get(start.address.as_str()).map(Vec::as_slice).unwrap_or_default();
        // One that nothing links to is there once all the same.
        for l in from.iter().copied().map(Some).chain(from.is_empty().then_some(None)) {
            let mut row = vec![c.kind().to_string(), c.steps().to_string(), yes_no(c.looped)];
            row.extend((!listed).then(|| l.map(|l| l.from.clone()).unwrap_or_default()));
            row.extend((follow != Follow::Canonicals).then(|| yes_no(c.temporary)));
            row.extend([start.address.clone(), c.last.to_string()]);
            row.extend(match c.last_page {
                Some(p) => [indexability(p).into(), p.indexability_status.clone(), p.content_type.clone(), p.status_code.to_string(), p.status.clone()],
                None => [String::new(), String::new(), String::new(), String::new(), "Not Crawled".into()],
            });
            row.extend(match l {
                Some(l) => [l.alt.clone().unwrap_or_default(), l.anchor.clone(), l.path.to_string(), l.position.to_string()],
                None => Default::default(),
            });
            for (r, s) in &c.way {
                let (kind, to) = s.map_or(("", ""), |s| (s.kind, s.to.as_str()));
                row.extend([r.content_type.clone(), r.status_code.to_string(), r.status.clone(), kind.into(), to.into()]);
            }
            row.extend(c.looped.then(|| "Loop Detected".to_string()));
            row.resize(t.headers.len(), String::new());
            t.rows.push(row);
        }
    }
    t
}

fn yes_no(b: bool) -> String {
    if b { "True" } else { "False" }.into()
}
