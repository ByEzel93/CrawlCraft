//! What the graphs of the Visualisations menu show: the crawl's pages as a tree, by how the crawl
//! came to them or by their folders.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::mpsc::Receiver;

use crawlcraft_core::url_tree::{Line, Tree};
use crawlcraft_core::{Indexability, LinkRecord, PageRecord};

use crate::session::{CrawlData, Session};

/// The most nodes of a graph.
pub const MOST: usize = 10_000;
/// The most levels under its first node.
pub const LEVELS: usize = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Layout {
    /// A page is under the page the crawl found it on.
    Crawl,
    /// A page is under its folder.
    Directory,
}

/// What a graph is made of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wanted {
    pub layout: Layout,
    /// The URL (or the folder) to begin with; `None` for the whole crawl.
    pub from: Option<String>,
    /// Leaves out pages that can't be indexed.
    pub indexable_only: bool,
}

/// What a node's page is like.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Page {
    pub status_code: u16,
    pub indexable: bool,
    /// The first segment it is in.
    pub segment: Option<usize>,
    pub title: String,
    pub h1: String,
    pub h2: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    /// The page's URL, or the folder's.
    pub address: String,
    /// The last part of it.
    pub name: String,
    /// The levels above it.
    pub depth: usize,
    pub parent: Option<usize>,
    /// Where the nodes under it are.
    pub children: Range<usize>,
    /// Not everything under it is there.
    pub truncated: bool,
    /// `None` for a folder that is no page of its own.
    pub page: Option<Page>,
}

/// The nodes, each after the one it is under; those under one node are side by side.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Graph {
    pub nodes: Vec<Node>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Missing {
    /// The crawl has no pages to show.
    Empty,
    /// The URL to begin with isn't in it.
    Unknown,
}

impl Graph {
    pub fn truncated(&self) -> bool {
        self.nodes.iter().any(|n| n.truncated)
    }

    /// The nodes whose URL the regular expression `pattern` matches; an empty one matches none.
    pub fn matching(&self, pattern: &str) -> Result<HashSet<usize>, String> {
        if pattern.is_empty() {
            return Ok(HashSet::new());
        }
        let found = crawlcraft_core::rules::finder(pattern)?;
        Ok(self.nodes.iter().enumerate().filter(|(_, n)| found(&n.address)).map(|n| n.0).collect())
    }

    /// Adds what is under `first`, level by level, until there is room for no more.
    fn grow<T>(first: T, node: impl Fn(&T) -> Node, mut under: impl FnMut(&T) -> Vec<T>, most: usize) -> Graph {
        let mut nodes = vec![node(&first)];
        let mut items = vec![first];
        let mut at = 0;
        while let (Some(item), Some(depth)) = (items.get(at), nodes.get(at).map(|n| n.depth)) {
            let found = under(item);
            let room = if depth < LEVELS { most.saturating_sub(items.len()) } else { 0 };
            let (start, truncated) = (items.len(), found.len() > room);
            for child in found.into_iter().take(room) {
                nodes.push(Node { depth: depth + 1, parent: Some(at), ..node(&child) });
                items.push(child);
            }
            if let Some(n) = nodes.get_mut(at) {
                (n.children, n.truncated) = (start..items.len(), truncated);
            }
            at += 1;
        }
        Graph { nodes }
    }
}

/// Whether `r` is what graphs are made of: an HTML page of the site, or a URL that leads to one.
pub fn is_page(r: &PageRecord) -> bool {
    r.internal && (r.is_html() || r.redirect_url.is_some())
}

/// Whether the crawl came by this link to a page a level further down. What a redirect leads to is
/// at the depth of the URL that redirected.
pub(crate) fn leads_down(d: &CrawlData, l: &LinkRecord) -> bool {
    let (Some(from), Some(to)) = (d.crawled(&l.from), d.crawled(&l.to)) else { return false };
    from.crawl_depth + u32::from(!l.kind.redirects()) == to.crawl_depth
}

/// The last part of a URL's path, or "/" for a home page.
fn last_part(address: &str) -> String {
    let whole = || address.to_string();
    let Ok(u) = url::Url::parse(address) else { return whole() };
    let part = u.path().trim_end_matches('/').rsplit('/').next().unwrap_or_default();
    let query = u.query().map(|q| format!("?{q}")).unwrap_or_default();
    if part.is_empty() { format!("/{query}") } else { format!("{part}{query}") }
}

/// The address of the node above several sites.
pub const ALL_SITES: &str = "/";

/// Builds graphs of one crawl.
struct Source<'a> {
    data: &'a CrawlData,
    wanted: &'a Wanted,
    shown: &'a dyn Fn(&PageRecord) -> bool,
    segment: &'a dyn Fn(&str) -> Option<usize>,
}

impl<'a> Source<'a> {
    fn belongs(&self, r: &PageRecord) -> bool {
        is_page(r) && (self.shown)(r) && !(self.wanted.indexable_only && r.indexability == Indexability::NonIndexable)
    }

    fn node(&self, address: &str, name: String, page: Option<&PageRecord>) -> Node {
        let first = |texts: &[String]| texts.first().cloned().unwrap_or_default();
        let page = page.map(|r| Page {
            status_code: r.status_code,
            indexable: r.indexability != Indexability::NonIndexable,
            segment: (self.segment)(&r.address),
            title: first(&r.titles),
            h1: first(&r.h1),
            h2: first(&r.h2),
        });
        Node { address: address.to_string(), name, depth: 0, parent: None, children: 0..0, truncated: false, page }
    }

    fn graph(&self, most: usize) -> Result<Graph, Missing> {
        match self.wanted.layout {
            Layout::Crawl => self.crawl(most),
            Layout::Directory => self.directory(most),
        }
    }

    fn crawl(&self, most: usize) -> Result<Graph, Missing> {
        let d = self.data;
        let first = match &self.wanted.from {
            Some(url) => d.get(url).ok_or(Missing::Unknown)?,
            // The start page or, when it isn't among those shown, the one nearest to it.
            None => d.records.iter().filter(|r| self.belongs(r)).min_by_key(|r| r.crawl_depth).ok_or(Missing::Empty)?,
        };
        let mut below: HashMap<&'a str, Vec<&'a str>> = HashMap::new();
        for l in d.links.iter().filter(|l| l.crawlable() && leads_down(d, l)) {
            below.entry(&l.from).or_default().push(&l.to);
        }
        let mut placed: HashSet<&'a str> = HashSet::from([first.address.as_str()]);
        let under = |r: &&'a PageRecord| -> Vec<&'a PageRecord> {
            let targets = below.get(r.address.as_str()).into_iter().flatten().filter_map(|to| d.get(to));
            targets.filter(|r| self.belongs(r) && placed.insert(&r.address)).collect()
        };
        Ok(Graph::grow(first, |r| self.node(&r.address, last_part(&r.address), Some(r)), under, most))
    }

    fn directory(&self, most: usize) -> Result<Graph, Missing> {
        let records = &self.data.records;
        let pages = records.iter().enumerate().filter(|(_, r)| self.belongs(r)).map(|(i, r)| (i, r.address.as_str()));
        let lines = Tree::new(pages, |(), _| {}).lines(&|_, _| true, &|_, _| std::cmp::Ordering::Equal);
        if lines.is_empty() {
            return Err(Missing::Empty);
        }
        // The lines under each line, and those under none.
        let mut below: Vec<Vec<usize>> = vec![Vec::new(); lines.len()];
        let (mut sites, mut above): (Vec<usize>, Vec<usize>) = Default::default();
        for (i, line) in lines.iter().enumerate() {
            above.truncate(line.depth);
            match above.last().and_then(|p| below.get_mut(*p)) {
                Some(list) => list.push(i),
                None => sites.push(i),
            }
            above.push(i);
        }
        let from = match &self.wanted.from {
            Some(key) => {
                // A folder may be named without its slash.
                let folder = format!("{key}/");
                Some(lines.iter().position(|l| l.key == *key).or_else(|| lines.iter().position(|l| l.key == folder)).ok_or(Missing::Unknown)?)
            }
            // One site needs no node above it.
            None => sites.first().copied().filter(|_| sites.len() == 1),
        };
        let node = |i: &Option<usize>| match i.and_then(|i| lines.get(i)) {
            Some(Line { key, label, record, .. }) => self.node(key, label.clone(), record.and_then(|r| records.get(r))),
            None => self.node(ALL_SITES, ALL_SITES.into(), None),
        };
        let under = |i: &Option<usize>| match i {
            Some(i) => below.get(*i).into_iter().flatten().copied().map(Some).collect(),
            None => sites.iter().copied().map(Some).collect(),
        };
        Ok(Graph::grow(from, node, under, most))
    }
}

fn index(records: &[PageRecord]) -> HashMap<String, usize> {
    records.iter().enumerate().map(|(i, r)| (r.address.clone(), i)).collect()
}

impl Session {
    /// Works out a graph of the pages in the segment shown.
    pub fn graph(&mut self, wanted: Wanted) -> Receiver<Result<Graph, Missing>> {
        let (a, pick) = (self.analysis(), self.pick());
        // Shared, not copied; the index is made again out of the lock.
        let copy = |d: &CrawlData| CrawlData { records: d.records.clone(), links: d.links.clone(), left_out: d.left_out.clone(), ..CrawlData::default() };
        let mut data = self.with_data(copy);
        crate::in_background(move || {
            data.index = index(&data.records);
            let segment = |url: &str| a.segments_of(url).first().map(|i| usize::from(*i));
            Source { data: &data, wanted: &wanted, shown: &|r| a.in_segment(r, pick), segment: &segment }.graph(MOST)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crawlcraft_core::{ContentKind, LinkKind};
    use std::sync::Arc;

    const SITE: &str = "https://a.test/";

    fn page(path: &str, depth: u32) -> PageRecord {
        PageRecord { status_code: 200, kind: ContentKind::Html, titles: vec![format!("Title {path}")], ..PageRecord::new(format!("{SITE}{path}"), true, depth) }
    }

    fn link(from: &str, to: &str, kind: LinkKind) -> LinkRecord {
        LinkRecord::declared(&format!("{SITE}{from}"), &format!("{SITE}{to}"), kind)
    }

    /// The home page, two pages it links to, one under both, and one behind a redirect.
    fn crawl() -> CrawlData {
        let moved = PageRecord { status_code: 301, kind: ContentKind::Other, redirect_url: Some(format!("{SITE}new")), ..page("old", 1) };
        let hidden = PageRecord { indexability: Indexability::NonIndexable, ..page("b/", 1) };
        let picture = PageRecord { kind: ContentKind::Image, ..page("x.png", 1) };
        let records = Arc::new(vec![page("", 0), page("a/", 1), hidden, moved, picture, page("a/deep", 2), page("new", 1), page("orphan", 1)]);
        let k = LinkKind::Hyperlink;
        let links = [("", "a/", k), ("", "b/", k), ("", "old", k), ("", "x.png", k), ("a/", "a/deep", k), ("b/", "a/deep", k), ("a/deep", "", k)]
            .into_iter()
            .map(|(from, to, kind)| link(from, to, kind))
            .chain([link("old", "new", LinkKind::Redirect)])
            .collect::<Vec<_>>();
        CrawlData { index: index(&records), records, links: links.into(), ..CrawlData::default() }
    }

    fn graph(d: &CrawlData, layout: Layout, from: Option<&str>, indexable_only: bool, most: usize) -> Result<Graph, Missing> {
        let wanted = Wanted { layout, from: from.map(|f| format!("{SITE}{f}")), indexable_only };
        Source { data: d, wanted: &wanted, shown: &|_| true, segment: &|_| None }.graph(most)
    }

    /// The names of the nodes under the one with this name.
    fn under<'a>(g: &'a Graph, name: &str) -> Vec<&'a str> {
        let node = g.nodes.iter().find(|n| n.name == name).expect(name);
        g.nodes[node.children.clone()].iter().map(|n| n.name.as_str()).collect()
    }

    #[test]
    fn a_page_is_under_the_first_page_that_led_to_it() {
        let g = graph(&crawl(), Layout::Crawl, None, false, MOST).expect("a tree");
        assert_eq!(under(&g, "/"), ["a", "b", "old"]);
        assert_eq!((under(&g, "a"), under(&g, "b")), (vec!["deep"], vec![]), "each page is there once");
        assert_eq!(under(&g, "old"), ["new"], "a redirect leads to its target");
        assert!(!g.truncated() && !g.nodes.iter().any(|n| n.name == "orphan"));
        for (i, n) in g.nodes.iter().enumerate() {
            assert!(n.children.clone().all(|c| c > i && g.nodes[c].parent == Some(i) && g.nodes[c].depth == n.depth + 1));
        }
    }

    #[test]
    fn a_graph_can_start_lower_and_leave_out_what_isnt_indexed() {
        let d = crawl();
        let g = graph(&d, Layout::Crawl, Some("b/"), false, MOST).expect("a tree");
        assert_eq!((g.nodes[0].depth, g.nodes.len(), under(&g, "b")), (0, 2, vec!["deep"]));
        assert!(!graph(&d, Layout::Crawl, None, true, MOST).expect("a tree").nodes.iter().any(|n| n.name == "b"));
        let mut hidden = crawl();
        Arc::make_mut(&mut hidden.records).iter_mut().filter(|r| r.crawl_depth == 0).for_each(|r| r.indexability = Indexability::NonIndexable);
        let g = graph(&hidden, Layout::Crawl, None, true, MOST).expect("the pages below the start page are still there");
        assert_ne!(g.nodes[0].address, SITE);
        for layout in [Layout::Crawl, Layout::Directory] {
            assert_eq!(graph(&d, layout, Some("none"), false, MOST), Err(Missing::Unknown));
            assert_eq!(graph(&CrawlData::default(), layout, None, false, MOST), Err(Missing::Empty));
        }
    }

    #[test]
    fn folders_hold_their_pages_and_may_be_pages_themselves() {
        let d = crawl();
        let g = graph(&d, Layout::Directory, None, false, MOST).expect("a tree");
        assert_eq!((g.nodes[0].name.as_str(), g.nodes[0].page.is_some()), (SITE, true));
        assert_eq!(under(&g, "a/"), ["deep"]);
        assert!(under(&g, SITE).contains(&"orphan"), "how a page was found doesn't matter here");
        for name in ["a/", "a"] {
            assert_eq!(graph(&d, Layout::Directory, Some(name), false, MOST).expect("a folder").nodes.len(), 2);
        }

        let mut odd = crawl();
        Arc::make_mut(&mut odd.records).extend(["a/list?b=1/2&c=%C3%A9", "%C3%A7ay/"].map(|p| page(p, 1)));
        for r in odd.records.iter().filter(|r| r.kind == ContentKind::Html) {
            let name = r.address.strip_prefix(SITE);
            assert!(graph(&odd, Layout::Directory, name, false, MOST).is_ok(), "{} begins a tree", r.address);
        }

        let mut two = crawl();
        Arc::make_mut(&mut two.records).push(PageRecord { kind: ContentKind::Html, status_code: 200, ..PageRecord::new("https://b.test/c/d".into(), true, 1) });
        two.index = index(&two.records);
        let g = graph(&two, Layout::Directory, None, false, MOST).expect("a tree");
        assert_eq!(under(&g, "/"), [SITE, "https://b.test/"]);
        assert!(g.nodes.iter().find(|n| n.name == "c/").is_some_and(|n| n.page.is_none()), "no page of its own");
    }

    #[test]
    fn a_full_graph_says_where_something_is_missing() {
        let g = graph(&crawl(), Layout::Crawl, None, false, 3).expect("a tree");
        assert_eq!((g.nodes.len(), under(&g, "/")), (3, vec!["a", "b"]));
        let cut: Vec<&str> = g.nodes.iter().filter(|n| n.truncated).map(|n| n.name.as_str()).collect();
        assert_eq!(cut, ["/", "a"], "a page already placed isn't missing under the next");
    }

    #[test]
    fn a_pattern_finds_urls() {
        let g = graph(&crawl(), Layout::Crawl, None, false, MOST).expect("a tree");
        assert_eq!(g.matching("/a/.+").expect("a pattern").len(), 1);
        assert!(g.matching("").expect("nothing").is_empty() && g.matching("(").is_err());
    }
}
