//! Writes the Sitemaps menu's XML files (see [`crawlcraft_core::sitemap_export`]).

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use crawlcraft_core::segments::Pick;
use crawlcraft_core::sitemap_export::SitemapExport;
use crawlcraft_core::{Analysis, LinkKind, PageRecord};
use url::Url;

use crate::session::CrawlData;

/// The protocol's limits for one file.
const MAX_URLS: usize = 50_000;
const MAX_BYTES: usize = 50 * 1024 * 1024;
/// The protocol's limit for one URL, in characters.
const MAX_URL_CHARS: usize = 2_048;
/// The most images one `<url>` may hold; a page with more is listed again with the rest.
const IMAGES_PER_URL: usize = 1000;

const XML: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n";
const NS: &str = "http://www.sitemaps.org/schemas/sitemap/0.9";

/// What was written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Written {
    pub pages: usize,
    /// Sitemaps, besides the index that lists them when there are several.
    pub files: usize,
    /// Listable pages left out: a URL past the protocol's length, or on a host other than most pages'.
    pub left_out: usize,
}

/// Writes the sitemap `o` asks for to `path`; with `images`, the images sitemap: its pages are
/// those that have images, with them. With `by_segment`, each segment's pages go to a file of their
/// own (`name-blog.xml`), listed by an index at `path`. One too big for the protocol becomes `name-1.xml`, `name-2.xml`... with an index at `path`.
pub fn write(data: &CrawlData, a: &Analysis, o: &SitemapExport, images: bool, path: &Path) -> Result<Written, String> {
    write_within(data, a, o, images, path, MAX_URLS, MAX_BYTES)
}

fn write_within(data: &CrawlData, a: &Analysis, o: &SitemapExport, images: bool, path: &Path, max_urls: usize, max_bytes: usize) -> Result<Written, String> {
    if let Some(e) = o.errors().into_iter().next() {
        return Err(e);
    }
    let mut pages: Vec<&PageRecord> = data.records.iter().filter(|r| o.lists(r, images)).collect();
    pages.sort_unstable_by(|a, b| a.address.cmp(&b.address));
    pages.dedup_by(|a, b| a.address == b.address);
    let before = pages.len();
    pages.retain(|r| r.address.chars().count() <= MAX_URL_CHARS);
    // A sitemap lists one host's URLs, the host most pages are on; the index places the files under it.
    let host = main_host(&pages);
    pages.retain(|r| host_of(&r.address) == host);
    let left_out = before - pages.len();
    let found = if images || o.images { page_images(data, o)? } else { HashMap::new() };
    if images {
        pages.retain(|r| !(200..300).contains(&r.status_code) || found.contains_key(r.address.as_str()));
    }
    let mut open = format!("{XML}<urlset xmlns=\"{NS}\"");
    if images || o.images {
        open.push_str(" xmlns:image=\"http://www.google.com/schemas/sitemap-image/1.1\"");
    }
    if o.hreflang {
        open.push_str(" xmlns:xhtml=\"http://www.w3.org/1999/xhtml\"");
    }
    open.push_str(">\n");
    let now = chrono::Utc::now();
    let by_segment = o.by_segment && !a.segments.is_empty();
    let groups: Vec<(String, Vec<&PageRecord>)> = if by_segment {
        let of = |pick| pages.iter().copied().filter(|r| a.in_segment(r, pick)).collect::<Vec<_>>();
        let choices = Pick::choices(&a.segments).into_iter().filter(|(p, _)| *p != Pick::All);
        choices.map(|(pick, name)| (slug(&name), of(pick))).filter(|(_, pages)| !pages.is_empty()).collect()
    } else {
        vec![(String::new(), pages.clone())]
    };
    let mut files: Vec<(String, String)> = Vec::new();
    for (name, pages) in &groups {
        let mut parts = urlsets(pages, o, &found, &open, now, max_urls, max_bytes);
        let several = parts.len() > 1;
        for (i, text) in parts.drain(..).enumerate() {
            let label = match (name.is_empty(), several) {
                (true, _) => (i + 1).to_string(),
                (false, false) => name.clone(),
                (false, true) => format!("{name}-{}", i + 1),
            };
            // Two segments' names can come down to the same one.
            let taken = |l: &str| files.iter().any(|(f, _)| f == l);
            let label = (1..).map(|n| if n == 1 { label.clone() } else { format!("{label}_{n}") }).find(|l| !taken(l)).unwrap_or(label);
            files.push((label, text));
        }
    }
    let save = |p: &Path, text: &str| std::fs::write(p, text).map_err(|e| format!("Couldn't write {}: {e}", p.display()));
    if let ([(_, only)], false) = (files.as_slice(), by_segment) {
        save(path, only)?;
    } else {
        // The index names its files by their address once uploaded: the site's root.
        let root = pages.first().and_then(|r| Url::parse(&r.address).ok());
        let mut index = format!("{XML}<sitemapindex xmlns=\"{NS}\">\n");
        for (label, text) in &files {
            let part = part_path(path, label);
            save(&part, text)?;
            let name = part.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let at = root.as_ref().and_then(|r| in_root(r, &name)).unwrap_or(name);
            let _ = writeln!(index, "  <sitemap>\n    <loc>{}</loc>\n  </sitemap>", escape(&at));
        }
        index.push_str("</sitemapindex>\n");
        save(path, &index)?;
    }
    Ok(Written { pages: pages.len(), files: files.len(), left_out })
}

/// A segment's name as part of a file name: lower case, with dashes for anything but letters and
/// digits.
fn slug(name: &str) -> String {
    let lower = name.to_lowercase();
    let words: Vec<&str> = lower.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    if words.is_empty() { "segment".into() } else { words.join("-") }
}

/// The text of each `<urlset>` file that holds `pages`, at least one, within the limits.
fn urlsets(
    pages: &[&PageRecord],
    o: &SitemapExport,
    found: &HashMap<&str, BTreeSet<&str>>,
    open: &str,
    now: chrono::DateTime<chrono::Utc>,
    max_urls: usize,
    max_bytes: usize,
) -> Vec<String> {
    let close = "</urlset>\n";
    let mut files = vec![open.to_string()];
    let mut in_file = 0;
    for r in pages {
        let images: Vec<&str> = found.get(r.address.as_str()).map(|i| i.iter().copied().collect()).unwrap_or_default();
        let groups: Vec<&[&str]> = if images.is_empty() { vec![&[]] } else { images.chunks(IMAGES_PER_URL).collect() };
        for group in groups {
            let entry = entry(r, o, group, now);
            let full = files.last().is_some_and(|f| in_file == max_urls || f.len() + entry.len() + close.len() > max_bytes);
            if full && in_file > 0 {
                files.push(open.to_string());
                in_file = 0;
            }
            if let Some(f) = files.last_mut() {
                f.push_str(&entry);
                in_file += 1;
            }
        }
    }
    files.iter_mut().for_each(|f| f.push_str(close));
    files
}

/// The address of `file` in the root of the site `u` is on.
fn in_root(u: &Url, file: &str) -> Option<String> {
    let mut at = u.clone();
    at.set_query(None);
    at.set_fragment(None);
    at.path_segments_mut().ok()?.clear().push(file);
    Some(at.into())
}

/// The host of `address`, when it has one.
fn host_of(address: &str) -> Option<String> {
    Url::parse(address).ok()?.host_str().map(str::to_string)
}

/// The host most of `pages` are on; a tie goes to the lower name.
fn main_host(pages: &[&PageRecord]) -> Option<String> {
    let mut count: HashMap<String, usize> = HashMap::new();
    for host in pages.iter().filter_map(|r| host_of(&r.address)) {
        *count.entry(host).or_default() += 1;
    }
    count.into_iter().max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(&a.0))).map(|(host, _)| host)
}

/// `sitemap.xml` → `sitemap-2.xml`.
fn part_path(path: &Path, label: &str) -> PathBuf {
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    path.with_file_name(format!("{stem}-{label}{ext}"))
}

/// One `<url>`. Writing to a `String` can't fail.
fn entry(r: &PageRecord, o: &SitemapExport, images: &[&str], now: chrono::DateTime<chrono::Utc>) -> String {
    let mut s = format!("  <url>\n    <loc>{}</loc>\n", escape(&r.address));
    if let Some(d) = o.lastmod(r, now) {
        let _ = writeln!(s, "    <lastmod>{d}</lastmod>");
    }
    if let Some(f) = o.changefreq(r, now) {
        let _ = writeln!(s, "    <changefreq>{}</changefreq>", f.label().to_ascii_lowercase());
    }
    if let Some(p) = o.priority_of(r) {
        let _ = writeln!(s, "    <priority>{p:.1}</priority>");
    }
    if o.hreflang {
        let mut seen = HashSet::new();
        for h in r.hreflang.iter().filter(|h| seen.insert((&h.code, &h.url))) {
            let _ = writeln!(s, "    <xhtml:link rel=\"alternate\" hreflang=\"{}\" href=\"{}\"/>", escape(&h.code), escape(&h.url));
        }
    }
    for i in images {
        let _ = writeln!(s, "    <image:image>\n      <image:loc>{}</image:loc>\n    </image:image>", escape(i));
    }
    s.push_str("  </url>\n");
    s
}

/// The images to list for each page.
fn page_images<'a>(data: &'a CrawlData, o: &SitemapExport) -> Result<HashMap<&'a str, BTreeSet<&'a str>>, String> {
    let external = o.external_patterns()?;
    let images = || data.links.iter().filter(|l| l.kind == LinkKind::Image);
    let mut inlinks: HashMap<&str, usize> = images().map(|l| (l.to.as_str(), 0)).collect();
    for l in data.links.iter().filter(|l| matches!(l.kind, LinkKind::Image | LinkKind::Hyperlink)) {
        if let Some(n) = inlinks.get_mut(l.to.as_str()) {
            *n += 1;
        }
    }
    // Each image is judged once, however many pages show it.
    let wanted: HashSet<&str> =
        inlinks.into_iter().filter(|(image, n)| data.get(image).is_some_and(|r| o.lists_image(r, *n, &external))).map(|(image, _)| image).collect();
    let mut out: HashMap<&str, BTreeSet<&str>> = HashMap::new();
    for l in images().filter(|l| wanted.contains(l.to.as_str())) {
        out.entry(&l.from).or_default().insert(&l.to);
    }
    Ok(out)
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&apos;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_big_sitemap_becomes_several_files_and_an_index() {
        let mut data = CrawlData::default();
        for i in 0..5 {
            let mut r = PageRecord::new(format!("https://a.test/dir/{i}?x=1"), true, 1);
            r.kind = crawlcraft_core::page::ContentKind::Html;
            r.status_code = 200;
            data.records.push(r);
        }
        let dir = std::env::temp_dir().join(format!("crawlcraft-sitemap-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("folder");
        let path = dir.join("sitemap.xml");
        let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap_or_default();
        let (o, none) = (SitemapExport::default(), Analysis::default());
        let by_count = write_within(&data, &none, &o, false, &path, 2, MAX_BYTES).expect("written");
        assert_eq!(by_count, Written { pages: 5, files: 3, left_out: 0 });
        let index = read("sitemap.xml");
        assert!(index.contains("<sitemapindex") && index.contains("<loc>https://a.test/sitemap-3.xml</loc>"), "{index}");
        let listed: usize = (1..=3).map(|n| read(&format!("sitemap-{n}.xml")).matches("<loc>").count()).sum();
        assert_eq!(listed, 5, "every page is in one of the files");
        let by_size = write_within(&data, &none, &o, false, &path, MAX_URLS, 500).expect("written");
        assert!(by_size.files > 1 && (1..=by_size.files).all(|n| read(&format!("sitemap-{n}.xml")).len() <= 500));
        let one = write(&data, &none, &o, false, &path).expect("written");
        assert_eq!(one.files, 1);
        assert!(read("sitemap.xml").contains("<urlset"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn each_segment_with_pages_gets_its_own_sitemap() {
        use crawlcraft_core::query::Rule;
        use crawlcraft_core::segments::Segment;
        let mut data = CrawlData::default();
        for path in ["blog/a", "blog/b", "about"] {
            let mut r = PageRecord::new(format!("https://a.test/{path}"), true, 1);
            r.kind = crawlcraft_core::page::ContentKind::Html;
            r.status_code = 200;
            data.records.push(r);
        }
        let segment = |name: &str, has: &str| Segment { groups: vec![vec![Rule { value: has.into(), ..Rule::default() }]], ..Segment::new(name.into(), 0) };
        let segments = [segment("The Blog!", "/blog/"), segment("Shop", "/shop/")];
        let a = Analysis::default().with_segments(&data.records, &segments, &Default::default());
        let dir = std::env::temp_dir().join(format!("crawlcraft-segment-sitemap-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("folder");
        let o = SitemapExport { by_segment: true, ..SitemapExport::default() };
        let w = write(&data, &a, &o, false, &dir.join("sitemap.xml")).expect("written");
        assert_eq!(w, Written { pages: 3, files: 2, left_out: 0 }, "the blog and the rest; the shop has no pages");
        let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap_or_default();
        assert_eq!(read("sitemap-the-blog.xml").matches("<loc>").count(), 2);
        assert!(read("sitemap-unsegmented.xml").contains("/about"));
        assert!(read("sitemap.xml").contains("<loc>https://a.test/sitemap-the-blog.xml</loc>"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_sitemap_lists_one_host_and_no_url_past_the_protocol_limit() {
        let mut data = CrawlData::default();
        let long = format!("https://www.a.test/{}", "x".repeat(2_100));
        for address in ["https://www.a.test/p1", "https://www.a.test/p2", "https://blog.a.test/p3", long.as_str()] {
            let mut r = PageRecord::new(address.into(), true, 1);
            r.kind = crawlcraft_core::page::ContentKind::Html;
            r.status_code = 200;
            data.records.push(r);
        }
        let dir = std::env::temp_dir().join(format!("crawlcraft-host-sitemap-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("folder");
        let path = dir.join("sitemap.xml");
        let w = write(&data, &Analysis::default(), &SitemapExport::default(), false, &path).expect("written");
        assert_eq!(w, Written { pages: 2, files: 1, left_out: 2 }, "the blog's page and the long URL are left out");
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        assert!(text.contains("<loc>https://www.a.test/p1</loc>") && !text.contains("blog.a.test") && !text.contains("xxxxx"), "{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
