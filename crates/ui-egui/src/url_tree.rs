//! The main table's tree view: the URLs a tab and filter show, as folders by site and path. A
//! site (`https://host/`) is a top folder, each path segment a folder below it, and the last
//! segment (with its query) a file. A URL that ends in `/` is its folder's own page.

use std::collections::{BTreeMap, HashSet};

/// One line of the tree as drawn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// How deep it sits (0 for a site).
    pub depth: usize,
    /// What the Path column shows: `https://host/`, `folder/` or `file.html?q`.
    pub label: String,
    /// The folder's full URL prefix (its key in the collapsed set); a file's full URL.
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
}

#[derive(Default)]
struct Node {
    folders: BTreeMap<String, Node>,
    files: BTreeMap<String, usize>,
    record: Option<usize>,
    urls: usize,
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

/// Builds the tree of `urls` (record index, address) and lists its lines in order: folders
/// before files, each by name; the children of a folder in `collapsed` are left out.
pub fn lines<'a>(urls: impl Iterator<Item = (usize, &'a str)>, collapsed: &HashSet<String>) -> Vec<Line> {
    let mut sites: BTreeMap<String, Node> = BTreeMap::new();
    for (i, url) in urls {
        let (site, folders, file) = split(url);
        let mut node = sites.entry(site).or_default();
        node.urls += 1;
        for f in folders {
            node = node.folders.entry(f).or_default();
            node.urls += 1;
        }
        match file {
            Some(f) => {
                node.files.insert(f, i);
            }
            None => node.record = Some(i),
        }
    }
    let mut out = Vec::new();
    for (name, node) in &sites {
        walk(&mut out, name, name.clone(), node, 0, collapsed);
    }
    out
}

fn walk(out: &mut Vec<Line>, label: &str, key: String, node: &Node, depth: usize, collapsed: &HashSet<String>) {
    let open = !collapsed.contains(&key);
    let branch = !node.folders.is_empty() || !node.files.is_empty();
    out.push(Line { depth, label: label.to_string(), key: key.clone(), folder: true, branch, open, urls: node.urls, record: node.record });
    if !open {
        return;
    }
    for (name, child) in &node.folders {
        walk(out, name, format!("{key}{name}"), child, depth + 1, collapsed);
    }
    for (name, &record) in &node.files {
        out.push(Line {
            depth: depth + 1,
            label: name.clone(),
            key: format!("{key}{name}"),
            folder: false,
            branch: false,
            open: false,
            urls: 1,
            record: Some(record),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const URLS: [&str; 5] = ["https://a.test/", "https://a.test/blog/", "https://a.test/blog/post.html", "https://a.test/img/x.png?v=2", "https://b.test/"];

    fn tree(collapsed: &[&str]) -> Vec<Line> {
        let collapsed = collapsed.iter().map(|s| s.to_string()).collect();
        lines(URLS.iter().enumerate().map(|(i, u)| (i, *u)), &collapsed)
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
}
