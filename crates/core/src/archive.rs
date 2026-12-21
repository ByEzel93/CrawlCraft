//! Archive Website: where each fetched response is saved, as a path under the archive folder
//! (`host/path`), safe to write on any system. The writing itself is the engine's.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use url::Url;

/// The relative path `u`'s response is saved under. `html` marks a page, which gets `.html`
/// when its name has no extension and `index.html` when its path ends in `/`. A query becomes a
/// short hash before the extension, so `?page=2` doesn't overwrite the page. Every part keeps
/// only letters, digits and `.-_` (others become `_`), and `.`/`..` parts are dropped, so the path
/// can't leave the archive folder.
/// Two addresses can still come to one path; a crawl's [`Paths`] gives the later one its own.
pub fn path_for(u: &Url, html: bool) -> PathBuf {
    let mut out = PathBuf::new();
    let host = match u.port() {
        Some(p) => format!("{}_{p}", u.host_str().unwrap_or("host")),
        None => u.host_str().unwrap_or("host").to_string(),
    };
    out.push(clean(&host));
    let path = u.path();
    let mut parts: Vec<String> = path.split('/').filter(|p| !p.is_empty()).map(clean).filter(|p| p != "." && p != "..").collect();
    let file = if path.ends_with('/') || parts.is_empty() { "index.html".to_string() } else { parts.pop().unwrap_or_default() };
    for p in parts {
        out.push(p);
    }
    let (stem, ext) = match file.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_string(), Some(e.to_string())),
        _ => (file.clone(), None),
    };
    let stem = match u.query() {
        Some(q) => format!("{stem}_q{:08x}", fnv(q)),
        None => stem,
    };
    // Every file gets an extension (a nameless non-page one `.bin`), and a folder part never has
    // one added, so `/api` and `/api/items` don't need the same name as a file and a folder.
    let ext = ext.unwrap_or_else(|| if html { "html" } else { "bin" }.to_string());
    out.push(format!("{stem}.{ext}"));
    out
}

/// Where a page's Markdown goes: the archive's path with `.md` in place of a closing `.html` or
/// added after any other ending, so `/docs/1.0` and `/docs/1.1`
/// (or `/post.php` and `/post.asp`) don't come to one name.
pub fn markdown_path_for(u: &Url) -> PathBuf {
    let path = path_for(u, true);
    let text = path.to_string_lossy();
    PathBuf::from(format!("{}.md", text.strip_suffix(".html").unwrap_or(&text)))
}

/// Which address owns each saved path, for one crawl (or one export). Two addresses can come to
/// one name (`/about` and `/about.html`, `/a+b` and `/a_b`, names cut at 120 characters, `/About`
/// and `/about` where file names ignore case); the first keeps it and a later one gets a marked
/// name, `about~2.html`. No part of a plain name keeps a `~` from the address, so a marked name
/// can't be another address's plain one. The same address always gets the same path.
#[derive(Clone, Debug, Default)]
pub struct Paths {
    /// Owner of each path, compared without case.
    owners: HashMap<String, String>,
    given: HashMap<String, PathBuf>,
}

impl Paths {
    /// The path `owner` (an address) is saved under: `plain` if it is free or already its own,
    /// else the first free marked name.
    pub fn claim(&mut self, owner: &str, plain: PathBuf) -> PathBuf {
        if let Some(p) = self.given.get(owner) {
            return p.clone();
        }
        let path = (1..).map(|n| if n == 1 { plain.clone() } else { marked(&plain, n) }).find(|p| !self.owners.contains_key(&key(p))).unwrap_or(plain);
        self.owners.insert(key(&path), owner.to_string());
        self.given.insert(owner.to_string(), path.clone());
        path
    }

    /// Every path given.
    pub fn all(&self) -> impl Iterator<Item = &Path> {
        self.given.values().map(PathBuf::as_path)
    }

    /// The path `owner` was given, if it was.
    pub fn of(&self, owner: &str) -> Option<&Path> {
        self.given.get(owner).map(PathBuf::as_path)
    }
}

fn key(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/").to_lowercase()
}

/// `plain` with `~n` before its extension.
fn marked(plain: &Path, n: usize) -> PathBuf {
    let stem = plain.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let name = match plain.extension() {
        Some(e) => format!("{stem}~{n}.{}", e.to_string_lossy()),
        None => format!("{stem}~{n}"),
    };
    plain.with_file_name(name)
}

/// Where a file that the prompt called `prompt` made of `u` goes: a folder for each prompt, laid out as the archive.
pub fn made_path_for(prompt: &str, u: &Url, html: bool, ending: &str) -> PathBuf {
    let folder = clean(prompt.trim());
    let folder = Some(folder.trim_matches('.')).filter(|f| !f.is_empty()).unwrap_or("prompt");
    PathBuf::from(folder).join(format!("{}.{ending}", path_for(u, html).display()))
}

pub(crate) fn clean(part: &str) -> String {
    let s: String = part.chars().map(|c| if c.is_ascii_alphanumeric() || ".-_".contains(c) { c } else { '_' }).take(120).collect();
    // Windows reads these names as devices, with any extension (`NUL.txt` is `NUL`).
    let stem = s.split('.').next().unwrap_or_default().to_ascii_uppercase();
    let numbered = |p: &str| stem.strip_prefix(p).is_some_and(|n| n.len() == 1 && matches!(n.as_bytes().first(), Some(b'1'..=b'9')));
    if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || numbered("COM") || numbered("LPT") { format!("_{s}") } else { s }
}

/// A small stable hash (FNV-1a, 32 bits) for query strings.
fn fnv(s: &str) -> u32 {
    s.bytes().fold(0x811c_9dc5_u32, |h, b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(u: &str, html: bool) -> String {
        path_for(&Url::parse(u).expect("url"), html).to_string_lossy().replace('\\', "/")
    }

    #[test]
    fn archive_paths_mirror_the_site_and_stay_inside_the_folder() {
        assert_eq!(p("https://a.test/", true), "a.test/index.html");
        assert_eq!(p("https://a.test/blog/", true), "a.test/blog/index.html");
        assert_eq!(p("https://a.test/about", true), "a.test/about.html");
        assert_eq!(p("https://a.test/css/site.css", false), "a.test/css/site.css");
        assert_eq!(p("http://a.test:8080/x.png", false), "a.test_8080/x.png");
        assert_eq!(p("https://a.test/api", false), "a.test/api.bin", "a file never takes a folder's name");
        assert!(p("https://a.test/api/items", false).starts_with("a.test/api/"));
        assert_eq!(p("https://a.test/CON", true), "a.test/_CON.html", "Windows device names are escaped");
        assert_eq!(p("https://a.test/x/nul.tar.gz", false), "a.test/x/_nul.tar.gz");
        assert_eq!(p("https://a.test/com10", true), "a.test/com10.html");
        assert_ne!(p("https://a.test/list?page=2", true), p("https://a.test/list?page=3", true), "each query gets its own file");
        let odd = p("https://a.test/%2e%2e/%2E%2E/a%20b/..%2fetc", true);
        assert!(!odd.split('/').any(|s| s == ".." || s == "."), "nothing climbs out: {odd}");
    }

    #[test]
    fn a_made_file_stays_in_the_folder_of_its_prompt() {
        let u = Url::parse("https://a.test/about").expect("url");
        let at = |prompt: &str| made_path_for(prompt, &u, true, "png").to_string_lossy().replace('\\', "/");
        assert_eq!(at("Social card"), "Social_card/a.test/about.html.png");
        assert_eq!(at(".."), "prompt/a.test/about.html.png", "a name can't lead out of the folder");
        assert!(!at("../../x").contains("../"));
    }

    #[test]
    fn markdown_paths_keep_dotted_last_parts_apart() {
        let m = |u: &str| markdown_path_for(&Url::parse(u).expect("url"));
        assert_ne!(m("https://a.test/docs/1.0"), m("https://a.test/docs/1.1"));
        assert_ne!(m("https://a.test/post.php"), m("https://a.test/post.asp"));
        assert_eq!(m("https://a.test/docs/1.0").to_string_lossy().replace('\\', "/"), "a.test/docs/1.0.md");
        assert_eq!(m("https://a.test/about").to_string_lossy().replace('\\', "/"), "a.test/about.md");
    }

    #[test]
    fn a_name_taken_by_another_address_gets_a_marked_one() {
        let mut paths = Paths::default();
        let mut claim = |u: &str| {
            let url = Url::parse(u).expect("url");
            paths.claim(url.as_str(), path_for(&url, true)).to_string_lossy().replace('\\', "/")
        };
        let long = format!("https://a.test/{}", "x".repeat(130));
        let urls = ["https://a.test/about", "https://a.test/about.html", "https://a.test/a+b", "https://a.test/a_b", "https://a.test/About"];
        let first: Vec<String> = urls.iter().map(|u| claim(u)).collect();
        let cut = [claim(&long), claim(&format!("{long}y"))];
        assert_eq!(first[0], "a.test/about.html", "the first address keeps the plain name");
        let mut all: Vec<String> = first.iter().chain(&cut).map(|p| p.to_lowercase()).collect();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), urls.len() + cut.len(), "no two addresses share a file, case aside: {first:?} {cut:?}");
        assert_eq!(claim("https://a.test/about.html"), first[1], "an address crawled again keeps its path");
        assert_eq!(claim("https://a.test/about"), first[0]);
    }
}
