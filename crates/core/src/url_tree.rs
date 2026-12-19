//! URLs as folders by site and path: the main table's tree view and the Site Structure tab. A site
//! (`https://host/`) is a top folder, each path segment a folder below it, and the last segment
//! (with its query) a file. A URL that ends in `/` is its folder's own page.

use std::cmp::Ordering;
use std::collections::BTreeMap;

/// One line of the tree as drawn. `T` is what is counted of the URLs at or under it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line<T = ()> {
    /// How deep it sits (0 for a site).
    pub depth: usize,
    /// What the Path column shows: `https://host/`, `folder/` or `file.html?q`.
    pub label: String,
    /// The folder's full URL prefix; a file's full URL.
    pub key: String,
    pub folder: bool,
    /// A folder with something under it (it has an arrow to open or close it).
    pub branch: bool,
    /// A folder whose children are shown.
    pub open: bool,
    /// The URLs at or under it.
    pub urls: usize,
    /// The record this line is (a file, or a folder that was crawled itself).
    pub record: Option<usize>,
    pub counts: T,
}

#[derive(Default)]
struct Node<T> {
    folders: BTreeMap<String, Node<T>>,
    files: BTreeMap<String, (usize, T)>,
    record: Option<usize>,
    urls: usize,
    counts: T,
}

impl<T> Node<T> {
    /// How many levels there are from here down.
    fn levels(&self) -> usize {
        let files = usize::from(!self.files.is_empty());
        1 + self.folders.values().map(Node::levels).max().unwrap_or(0).max(files)
    }
}

/// The folder names and file name of `url`, after its site: `https://a.test/x/y.html?q` gives
/// (`https://a.test/`, [`x/`], Some(`y.html?q`)); a URL ending in `/` has no file.
fn split(url: &str) -> (String, Vec<String>, Option<String>) {
    let Ok(u) = url::Url::parse(url) else { return (String::new(), Vec::new(), Some(url.to_string())) };
    let host = u.host_str().unwrap_or("");
    let site = match u.port() {
        Some(p) => format!("{}://{host}:{p}/", u.scheme()),
        None => format!("{}://{host}/", u.scheme()),
    };
    let mut segments: Vec<&str> = u.path().trim_start_matches('/').split('/').collect();
    let last = segments.pop().unwrap_or("");
    let folders = segments.into_iter().map(|s| format!("{s}/")).collect();
    let query = u.query().map(|q| format!("?{q}")).unwrap_or_default();
    let file = format!("{last}{query}");
    (site, folders, (!file.is_empty()).then_some(file))
}

/// A tree of URLs, to be listed line by line.
pub struct Tree<T = ()> {
    sites: BTreeMap<String, Node<T>>,
}

impl<T: Default + Clone> Tree<T> {
    /// Builds the tree of `urls` (record index, address). `count` adds a URL to the counts of its
    /// own line and of every folder above it.
    pub fn new<'a>(urls: impl Iterator<Item = (usize, &'a str)>, count: impl Fn(&mut T, usize)) -> Tree<T> {
        let mut sites: BTreeMap<String, Node<T>> = BTreeMap::new();
        for (i, url) in urls {
            let (site, folders, file) = split(url);
            let mut node = sites.entry(site).or_default();
            node.urls += 1;
            count(&mut node.counts, i);
            for f in folders {
                node = node.folders.entry(f).or_default();
                node.urls += 1;
                count(&mut node.counts, i);
            }
            match file {
                Some(f) => {
                    let mut own = T::default();
                    count(&mut own, i);
                    node.files.insert(f, (i, own));
                }
                None => node.record = Some(i),
            }
        }
        Tree { sites }
    }

    /// How many levels it has: 1 for sites alone.
    pub fn levels(&self) -> usize {
        self.sites.values().map(Node::levels).max().unwrap_or(0)
    }

    /// Its lines in order: what's in a folder follows it when `open` says so of its key and depth.
    /// Lines that sit side by side come in the order of `by`; those it finds equal have folders
    /// before files, each by name.
    pub fn lines(&self, open: &dyn Fn(&str, usize) -> bool, by: &dyn Fn(&Line<T>, &Line<T>) -> Ordering) -> Vec<Line<T>> {
        let mut out = Vec::new();
        let mut top: Vec<_> = self.sites.iter().map(|(name, n)| (line(name, name.clone(), n, 0, open), n)).collect();
        top.sort_by(|a, b| by(&a.0, &b.0));
        for (l, n) in top {
            walk(&mut out, l, n, open, by);
        }
        out
    }
}

fn line<T: Clone>(label: &str, key: String, node: &Node<T>, depth: usize, open: &dyn Fn(&str, usize) -> bool) -> Line<T> {
    Line {
        depth,
        label: label.to_string(),
        folder: true,
        branch: !node.folders.is_empty() || !node.files.is_empty(),
        open: open(&key, depth),
        key,
        urls: node.urls,
        record: node.record,
        counts: node.counts.clone(),
    }
}

fn walk<T: Clone>(out: &mut Vec<Line<T>>, folder: Line<T>, node: &Node<T>, open: &dyn Fn(&str, usize) -> bool, by: &dyn Fn(&Line<T>, &Line<T>) -> Ordering) {
    let (shown, depth, key) = (folder.open, folder.depth + 1, folder.key.clone());
    out.push(folder);
    if !shown {
        return;
    }
    let mut children: Vec<(Line<T>, Option<&Node<T>>)> =
        node.folders.iter().map(|(name, n)| (line(name, format!("{key}{name}"), n, depth, open), Some(n))).collect();
    children.extend(node.files.iter().map(|(name, (record, counts))| {
        let file = Line {
            depth,
            label: name.clone(),
            key: format!("{key}{name}"),
            folder: false,
            branch: false,
            open: false,
            urls: 1,
            record: Some(*record),
            counts: counts.clone(),
        };
        (file, None)
    }));
    children.sort_by(|a, b| by(&a.0, &b.0));
    for (l, n) in children {
        match n {
            Some(n) => walk(out, l, n, open, by),
            None => out.push(l),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const URLS: [&str; 5] = ["https://a.test/", "https://a.test/blog/", "https://a.test/blog/post.html", "https://a.test/img/x.png?v=2", "https://b.test/"];

    fn tree(collapsed: &[&str]) -> Vec<Line> {
        Tree::new(URLS.iter().enumerate().map(|(i, u)| (i, *u)), |(), _| {}).lines(&|key, _| !collapsed.contains(&key), &|_, _| Ordering::Equal)
    }

    #[test]
    fn urls_become_sites_folders_and_files_with_their_counts() {
        let t = tree(&[]);
        let site = &t[0];
        assert_eq!((site.label.as_str(), site.urls, site.record), ("https://a.test/", 4, Some(0)), "a site is its home page's folder");
        let blog = t.iter().find(|l| l.label == "blog/").expect("a folder");
        assert_eq!((blog.depth, blog.urls, blog.record), (1, 2, Some(1)));
        let file = t.iter().find(|l| l.label == "x.png?v=2").expect("the query stays with its file");
        assert!(!file.folder && file.depth == 2);
        assert!(t.iter().position(|l| l.label == "blog/") < t.iter().position(|l| l.label == "post.html"), "a file sits under its folder");
        assert_eq!(t.iter().filter(|l| l.depth == 0).count(), 2, "each site is a top folder");
    }

    #[test]
    fn a_collapsed_folder_hides_what_is_under_it_but_keeps_its_count() {
        let t = tree(&["https://a.test/blog/"]);
        let blog = t.iter().find(|l| l.label == "blog/").expect("still listed");
        assert!(!blog.open && blog.urls == 2);
        assert!(!t.iter().any(|l| l.label == "post.html"));
    }

    #[test]
    fn only_a_folder_with_something_under_it_can_be_opened() {
        let t = tree(&[]);
        assert!(t.iter().find(|l| l.label == "blog/").is_some_and(|l| l.branch));
        assert!(t.iter().find(|l| l.label == "https://b.test/").is_some_and(|l| l.folder && !l.branch), "a site with only its home page");
    }

    #[test]
    fn a_tree_opens_to_a_level_and_sorts_its_neighbours() {
        let tree = Tree::new(URLS.iter().enumerate().map(|(i, u)| (i, *u)), |sum: &mut usize, i| *sum += i);
        assert_eq!(tree.levels(), 3, "site, folder, file");
        let by_urls = |a: &Line<usize>, b: &Line<usize>| b.urls.cmp(&a.urls);
        let shown = |level: usize| tree.lines(&|_, depth| depth + 1 < level, &by_urls);
        let labels: Vec<String> = shown(2).into_iter().map(|l| l.label).collect();
        assert_eq!(labels, ["https://a.test/", "blog/", "img/", "https://b.test/"]);
        assert_eq!(shown(1)[0].counts, 1 + 2 + 3, "a folder counts what is under it");
        assert_eq!(shown(3).len(), 6);
    }
}
