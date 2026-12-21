//! Link Score: how strongly a site's own links lead to each page, from 1 to 100.
//!
//! The rules are in `MECHANICS.md` ("Crawl Analysis"). In short: a score spreads along followed
//! links in ten rounds, redirects and canonicals pass theirs on to the page they name, and the
//! result is stretched evenly over 1 to 100.

use std::collections::{HashMap, HashSet};

use crate::page::{LinkKind, LinkRecord, PageRecord};

const ROUNDS: usize = 10;
/// How much of a page's score follows its links; the rest every page gets alike.
const DAMPING: f64 = 0.85;

/// The site as numbers: one node per internal URL.
struct Graph {
    /// The URL a redirect leads to, or that a canonicalised page names.
    passes_to: Vec<Option<usize>>,
    /// Whether the node redirects or is canonicalised; it has no score of its own.
    hop: Vec<bool>,
    /// Distinct targets of each node's links, followed or not.
    out: Vec<HashSet<usize>>,
    /// Whether any page links to each node, followed or not.
    linked: Vec<bool>,
    /// Distinct pages with a followed link to each node.
    sources: Vec<HashSet<usize>>,
}

/// Each scored URL's Link Score. A URL that redirects, is canonicalised elsewhere or has no
/// inlinks has none. `max_redirects` is how many hops a score is passed through.
pub fn compute<'a>(records: &[PageRecord], links: impl IntoIterator<Item = &'a LinkRecord>, max_redirects: usize) -> HashMap<String, u8> {
    let nodes: Vec<&PageRecord> = records.iter().filter(|r| r.internal).collect();
    let g = graph(&nodes, links);
    let scored: Vec<usize> = (0..nodes.len()).filter(|&i| !g.hop.get(i).copied().unwrap_or(true) && g.linked.get(i).copied().unwrap_or(false)).collect();
    if scored.is_empty() {
        return HashMap::new();
    }
    let outlinks: Vec<usize> =
        (0..nodes.len()).map(|i| g.out.get(i).map_or(0, |links| links.iter().map(|&t| g.final_target(t)).collect::<HashSet<_>>().len())).collect();
    let from: Vec<Vec<usize>> = scored.iter().map(|&t| g.senders(t, max_redirects)).collect();
    let base = (1.0 - DAMPING) / scored.len() as f64;
    let mut score = vec![0.0; nodes.len()];
    for &i in &scored {
        if let Some(s) = score.get_mut(i) {
            *s = 1.0 / scored.len() as f64;
        }
    }
    for _ in 0..ROUNDS {
        let mut next = vec![0.0; nodes.len()];
        for (&t, senders) in scored.iter().zip(&from) {
            let passed: f64 = senders.iter().map(|&s| score.get(s).copied().unwrap_or(0.0) / outlinks.get(s).copied().unwrap_or(0).max(1) as f64).sum();
            if let Some(slot) = next.get_mut(t) {
                *slot = base + DAMPING * passed;
            }
        }
        score = next;
    }
    let at = |i: usize| score.get(i).copied().unwrap_or(0.0);
    let (low, high) = scored.iter().fold((f64::MAX, f64::MIN), |(l, h), &i| (l.min(at(i)), h.max(at(i))));
    let range = high - low;
    let place = |s: f64| if range > f64::EPSILON { (1.0 + (s - low) / range * 99.0) as u8 } else { 100 };
    scored.iter().filter_map(|&i| nodes.get(i).map(|node| (node.address.clone(), place(at(i))))).collect()
}

fn graph<'a>(nodes: &[&PageRecord], links: impl IntoIterator<Item = &'a LinkRecord>) -> Graph {
    let index: HashMap<&str, usize> = nodes.iter().enumerate().map(|(i, r)| (r.address.as_str(), i)).collect();
    let named = |r: &PageRecord| r.redirect_url.clone().or_else(|| r.canonicals.first().cloned()).filter(|t| *t != r.address);
    let mut g = Graph {
        passes_to: nodes.iter().map(|r| named(r).and_then(|t| index.get(t.as_str()).copied())).collect(),
        hop: nodes.iter().map(|r| named(r).is_some()).collect(),
        out: vec![HashSet::new(); nodes.len()],
        linked: vec![false; nodes.len()],
        sources: vec![HashSet::new(); nodes.len()],
    };
    for l in links.into_iter().filter(|l| matches!(l.kind, LinkKind::Hyperlink | LinkKind::Canonical | LinkKind::Redirect)) {
        if let (Some(&from), Some(&to)) = (index.get(l.from.as_str()), index.get(l.to.as_str()))
            && from != to
            && let Some(out) = g.out.get_mut(from)
        {
            out.insert(to);
            if let Some(linked) = g.linked.get_mut(to) {
                *linked = true;
            }
            if l.follow
                && let Some(sources) = g.sources.get_mut(to)
            {
                sources.insert(from);
            }
        }
    }
    g
}

impl Graph {
    /// Where a link to `i` ends up, after the redirects and canonicals.
    fn final_target(&self, i: usize) -> usize {
        let (mut at, mut seen) = (i, HashSet::new());
        while let Some(next) = self.passes_to.get(at).copied().flatten().filter(|_| seen.insert(at)) {
            at = next;
        }
        at
    }

    /// The pages that pass their score to `target`: those linking to it, and those linking to a
    /// redirect or canonicalised page that leads to it.
    fn senders(&self, target: usize, max_hops: usize) -> Vec<usize> {
        let (mut found, mut seen) = (Vec::new(), HashSet::from([target]));
        let mut level = vec![target];
        for depth in 0..=max_hops {
            let mut hops = Vec::new();
            for &to in &level {
                for &s in self.sources.get(to).into_iter().flatten() {
                    if !self.hop.get(s).copied().unwrap_or(false) {
                        // Through a hop a page can lead to itself; that passes nothing.
                        if s != target && seen.insert(s) {
                            found.push(s);
                        }
                    } else if self.passes_to.get(s).copied().flatten() == Some(to) && depth < max_hops && seen.insert(s) {
                        hops.push(s);
                    }
                }
            }
            if hops.is_empty() {
                break;
            }
            level = hops;
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SITE: &str = "https://example.com/";

    fn page(path: &str) -> PageRecord {
        PageRecord { status_code: 200, ..PageRecord::new(format!("{SITE}{path}"), true, 0) }
    }

    fn link(from: &str, to: &str, follow: bool) -> LinkRecord {
        LinkRecord { follow, ..LinkRecord::declared(&format!("{SITE}{from}"), &format!("{SITE}{to}"), LinkKind::Hyperlink) }
    }

    fn score(of: &HashMap<String, u8>, path: &str) -> Option<u8> {
        of.get(&format!("{SITE}{path}")).copied()
    }

    #[test]
    fn the_most_linked_page_scores_highest_and_nofollow_passes_nothing() {
        let pages = ["", "popular", "quiet", "nofollowed", "unlinked"].map(page);
        let links = [
            link("", "popular", true),
            link("", "quiet", true),
            link("quiet", "popular", true),
            link("popular", "", true),
            link("", "nofollowed", false),
            link("unlinked", "", true),
        ];
        let s = compute(&pages, &links, 5);
        assert_eq!(score(&s, "unlinked"), None);
        assert_eq!(score(&s, "nofollowed"), Some(1), "the lowest place");
        assert!(score(&s, "quiet") > score(&s, "nofollowed"));
        assert!(score(&s, "popular") > score(&s, "quiet"));
        assert_eq!(s.values().max(), Some(&100));
    }

    #[test]
    fn redirects_and_canonicals_pass_their_links_on() {
        let moved = PageRecord { status_code: 301, redirect_url: Some(format!("{SITE}new")), ..page("old") };
        let copy = PageRecord { canonicals: vec![format!("{SITE}old")], ..page("copy") };
        let pages = [page(""), moved, copy, page("new"), page("other")];
        let declared = |from: &str, to: &str, kind| LinkRecord::declared(&format!("{SITE}{from}"), &format!("{SITE}{to}"), kind);
        let links = [
            link("", "copy", true),
            link("", "old", true),
            link("new", "", true),
            link("other", "", true),
            link("new", "other", false),
            declared("old", "new", LinkKind::Redirect),
            declared("copy", "old", LinkKind::Canonical),
        ];
        let s = compute(&pages, &links, 5);
        assert_eq!((score(&s, "old"), score(&s, "copy")), (None, None));
        assert!(score(&s, "new") > score(&s, "other"), "the home page reaches it through both hops");
        let none = compute(&pages, &links, 0);
        assert_eq!(score(&none, "new"), score(&none, "other"), "no hops allowed");
    }

    #[test]
    fn pages_that_redirect_to_each_other_end() {
        let to = |path: &str, target: &str| PageRecord { redirect_url: Some(format!("{SITE}{target}")), ..page(path) };
        let pages = [page(""), to("a", "b"), to("b", "a")];
        let links = [link("", "a", true), link("a", "b", true), link("b", "a", true)];
        assert!(compute(&pages, &links, usize::MAX >> 1).is_empty());
    }
}
