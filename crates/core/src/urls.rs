//! Normalising, resolving and scoping URLs.

use url::Url;

use crate::config::Scope;

/// Parses what the person typed into the address field: a bare host gets `https://`.
pub fn parse_start(input: &str) -> Option<Url> {
    let t = input.trim();
    if t.is_empty() {
        return None;
    }
    let with_scheme = if t.contains("://") { t.to_string() } else { format!("https://{t}") };
    let mut u = Url::parse(&with_scheme).ok()?;
    if !matches!(u.scheme(), "http" | "https") || u.host_str().is_none() {
        return None;
    }
    u.set_fragment(None);
    Some(u)
}

/// What a pasted or uploaded URL list holds: the URLs in their first-seen order, and what was dropped.
#[derive(Debug, Default)]
pub struct UrlList {
    pub urls: Vec<Url>,
    pub duplicates: usize,
    /// Lines that held no usable web address.
    pub invalid: Vec<String>,
}

/// Reads a URL list: one URL a line, or lines of a CSV/TSV export, where every `http(s)://` cell
/// counts. A line that is a single bare host ("example.com") is read as `https://`. Blank lines and
/// `#` comments are skipped; repeats are counted and dropped.
pub fn read_url_list(text: &str) -> UrlList {
    let mut out = UrlList::default();
    let mut seen = std::collections::HashSet::new();
    for line in text.lines() {
        let t = line.trim().trim_start_matches('\u{feff}');
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let cells: Vec<&str> = t
            .split([',', '\t', ';', ' '])
            .map(|c| c.trim().trim_matches(['"', '\'']))
            .filter(|c| {
                let l = c.to_ascii_lowercase();
                l.starts_with("http://") || l.starts_with("https://")
            })
            .collect();
        let found: Vec<Url> = if cells.is_empty() {
            let single = !t.contains([',', '\t', ';', ' ']);
            if single { parse_start(t).into_iter().collect() } else { Vec::new() }
        } else {
            cells.iter().filter_map(|c| parse_start(c)).collect()
        };
        if found.is_empty() {
            out.invalid.push(t.to_string());
        }
        for u in found {
            if seen.insert(key(&u)) {
                out.urls.push(u);
            } else {
                out.duplicates += 1;
            }
        }
    }
    out
}

/// Resolves `href` against `base`, dropping the fragment. Only http(s) results are kept.
pub fn resolve(base: &Url, href: &str) -> Option<Url> {
    resolve_link(base, href, false)
}

/// [`resolve`], keeping the `#fragment` when `fragments` is on (a link to `#part` of its own page
/// is then a URL of its own).
pub fn resolve_link(base: &Url, href: &str, fragments: bool) -> Option<Url> {
    let h = href.trim();
    if h.is_empty() || h == "#" || (h.starts_with('#') && !fragments) {
        return None;
    }
    let lower = h.to_ascii_lowercase();
    if ["javascript:", "mailto:", "tel:", "data:", "about:", "sms:", "ftp:"].iter().any(|p| lower.starts_with(p)) {
        return None;
    }
    let mut u = base.join(h).ok()?;
    if !matches!(u.scheme(), "http" | "https") {
        return None;
    }
    if !fragments || u.fragment().is_some_and(str::is_empty) {
        u.set_fragment(None);
    }
    Some(u)
}

/// Why `href` isn't a valid URL against `base`, when it's meant as one: not empty, not a bare
/// fragment, not a `mailto:`-style link (those are dropped on purpose).
pub fn invalid_reason(base: &Url, href: &str) -> Option<String> {
    let h = href.trim();
    let lower = h.to_ascii_lowercase();
    if h.is_empty() || h.starts_with('#') || ["javascript:", "mailto:", "tel:", "data:", "about:", "sms:", "ftp:"].iter().any(|p| lower.starts_with(p)) {
        return None;
    }
    base.join(h).err().map(|e| e.to_string())
}

/// The `?_escaped_fragment_=` form of a `#!` URL (the retired AJAX crawling scheme), or `None`
/// when its fragment doesn't start with `!`. In the fragment, `%`, `#`, `&`, `+` and control
/// characters and spaces are escaped, as the scheme asked.
pub fn escaped_fragment(u: &Url) -> Option<Url> {
    let state = u.fragment()?.strip_prefix('!')?;
    let mut value = String::new();
    for c in state.chars() {
        if matches!(c, '%' | '#' | '&' | '+') || c.is_control() || c == ' ' {
            for b in c.to_string().bytes() {
                value.push_str(&format!("%{b:02X}"));
            }
        } else {
            value.push(c);
        }
    }
    let mut out = u.clone();
    out.set_fragment(None);
    let query = match u.query() {
        Some(q) if !q.is_empty() => format!("{q}&_escaped_fragment_={value}"),
        _ => format!("_escaped_fragment_={value}"),
    };
    out.set_query(Some(&query));
    Some(out)
}

/// The folder a URL sits in (`/blog/post` → `/blog/`).
fn folder(u: &Url) -> &str {
    let p = u.path();
    match p.rfind('/') {
        Some(i) => &p[..=i],
        None => "/",
    }
}

/// Whether `u` is on the same host as the start URL (subdomains count as external).
pub fn is_internal(start: &Url, u: &Url) -> bool {
    match (start.host_str(), u.host_str()) {
        (Some(a), Some(b)) => bare_host(a).eq_ignore_ascii_case(bare_host(b)),
        _ => false,
    }
}

/// The host without a leading `www.`: a site and its `www.` twin are one site, so a start URL
/// that redirects from `example.com` to `www.example.com` (or back) is still crawled.
fn bare_host(h: &str) -> &str {
    match h.get(..4) {
        Some(p) if p.eq_ignore_ascii_case("www.") => &h[4..],
        _ => h,
    }
}

/// Whether an internal URL is inside the crawl's scope and may be crawled further.
pub fn in_scope(start: &Url, u: &Url, scope: Scope) -> bool {
    if !is_internal(start, u) {
        return false;
    }
    match scope {
        Scope::Subdomain => true,
        Scope::Subfolder => u.path().starts_with(folder(start)),
    }
}

/// The key a URL is de-duplicated by: its full text without the fragment.
pub fn key(u: &Url) -> String {
    u.as_str().to_string()
}

/// URL text checks used by the URL tab.
pub fn has_uppercase(s: &str) -> bool {
    path_and_query(s).chars().any(|c| c.is_ascii_uppercase())
}

pub fn has_underscores(s: &str) -> bool {
    path_and_query(s).contains('_')
}

pub fn has_non_ascii(s: &str) -> bool {
    s.contains('%') && percent_decoded_has_non_ascii(s) || !s.is_ascii()
}

pub fn has_parameters(s: &str) -> bool {
    s.contains('?')
}

/// A path segment that appears more than once (`/blog/a/blog/`) (estimated rule).
pub fn has_repetitive_path(s: &str) -> bool {
    let Ok(u) = Url::parse(s) else { return false };
    let segs: Vec<&str> = u.path().split('/').filter(|p| !p.is_empty()).collect();
    segs.iter().enumerate().any(|(i, a)| segs[i + 1..].contains(a))
}

/// A space in the address, written raw or as `%20` or `+` in the path.
pub fn has_space(s: &str) -> bool {
    let p = path_and_query(s);
    let path = p.split('?').next().unwrap_or("");
    p.contains(' ') || p.contains("%20") || path.contains('+')
}

fn query_keys(s: &str) -> Vec<String> {
    Url::parse(s).map(|u| u.query_pairs().map(|(k, _)| k.to_ascii_lowercase()).collect()).unwrap_or_default()
}

/// A site-search results page: a search parameter or a `/search` path (estimated rule).
pub fn is_internal_search(s: &str) -> bool {
    let path = Url::parse(s).map(|u| u.path().to_ascii_lowercase()).unwrap_or_default();
    path.split('/').any(|p| p == "search" || p == "arama")
        || query_keys(s).iter().any(|k| ["s", "search", "query", "keyword", "keywords", "searchterm", "search_query"].contains(&k.as_str()))
}

/// Google Analytics campaign parameters (`utm_...`, `_ga`, `_gl`).
pub fn has_ga_tracking(s: &str) -> bool {
    query_keys(s).iter().any(|k| k.starts_with("utm_") || k == "_ga" || k == "_gl")
}

pub fn has_multiple_slashes(s: &str) -> bool {
    path_and_query(s).contains("//")
}

fn path_and_query(s: &str) -> &str {
    let after_scheme = s.find("://").map(|i| &s[i + 3..]).unwrap_or(s);
    after_scheme.find('/').map(|i| &after_scheme[i..]).unwrap_or("")
}

fn percent_decoded_has_non_ascii(s: &str) -> bool {
    let b = s.as_bytes();
    let mut i = 0;
    while i + 2 < b.len() {
        if b[i] == b'%' {
            if let Ok(v) = u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("00"), 16)
                && v >= 0x80
            {
                return true;
            }
            i += 3;
        } else {
            i += 1;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spots_search_pages_tracking_parameters_and_repeated_paths() {
        assert!(is_internal_search("https://a.test/?s=shoes") && !is_internal_search("https://a.test/shoes"));
        // `q` is too common (image quality, for one) to mean a search.
        assert!(!is_internal_search("https://a.test/_next/image?url=x&q=75"));
        assert!(has_ga_tracking("https://a.test/?utm_source=x") && !has_ga_tracking("https://a.test/?page=2"));
        assert!(has_repetitive_path("https://a.test/blog/a/blog/") && !has_repetitive_path("https://a.test/blog/a/"));
        assert!(has_space("https://a.test/a%20b") && !has_space("https://a.test/a-b"));
    }

    #[test]
    fn fragments_are_kept_only_when_asked_for() {
        let page = parse_start("example.com/a").unwrap();
        assert_eq!(resolve_link(&page, "/b#part", false).map(|u| u.to_string()), Some("https://example.com/b".into()));
        assert!(resolve_link(&page, "#part", false).is_none(), "a link to a part of the same page is no URL of its own");
        let kept = resolve_link(&page, "#part", true).expect("kept");
        assert_ne!(key(&kept), key(&page), "with fragments on, page#part is a URL of its own");
        assert!(resolve_link(&page, "#", true).is_none(), "a bare # goes nowhere");
    }

    #[test]
    fn subfolder_scope_keeps_the_start_folder_and_below() {
        let start = parse_start("example.com/blog/").unwrap();
        let inside = resolve(&start, "/blog/a/b").unwrap();
        let outside = resolve(&start, "/shop/").unwrap();
        assert!(in_scope(&start, &inside, Scope::Subfolder));
        assert!(!in_scope(&start, &outside, Scope::Subfolder));
        assert!(in_scope(&start, &outside, Scope::Subdomain));
    }

    #[test]
    fn other_hosts_are_external() {
        let start = parse_start("https://example.com").unwrap();
        let ext = resolve(&start, "https://shop.example.com/").unwrap();
        assert!(!is_internal(&start, &ext));
    }

    #[test]
    fn url_list_keeps_first_seen_order_and_counts_what_it_drops() {
        let text = "https://b.example/\n\"https://a.example/x\",200,OK\nnot a url here\nhttps://b.example/\n\n# note\n";
        let l = read_url_list(text);
        let got: Vec<String> = l.urls.iter().map(key).collect();
        assert_eq!(got.len(), 2);
        assert!(got[0].starts_with("https://b.example"));
        assert!(got[1].starts_with("https://a.example"));
        assert_eq!(l.duplicates, 1);
        assert_eq!(l.invalid.len(), 1);
    }

    #[test]
    fn www_and_the_bare_domain_are_one_site() {
        let start = parse_start("https://example.com/").unwrap();
        let www = resolve(&start, "https://www.example.com/a").unwrap();
        let sub = resolve(&start, "https://blog.example.com/").unwrap();
        assert!(is_internal(&start, &www));
        assert!(in_scope(&start, &www, Scope::Subfolder));
        assert!(!is_internal(&start, &sub));
    }

    #[test]
    fn a_hashbang_url_has_an_escaped_fragment_form() {
        let form = |u: &str| escaped_fragment(&Url::parse(u).expect("url")).map(|u| u.to_string());
        assert_eq!(form("https://a.test/page#!key=value&x").as_deref(), Some("https://a.test/page?_escaped_fragment_=key=value%26x"));
        assert_eq!(form("https://a.test/page?p=1#!s").as_deref(), Some("https://a.test/page?p=1&_escaped_fragment_=s"));
        assert_eq!(form("https://a.test/page#top"), None, "only #! states have one");
        let s = crate::html::scan(r#"<html><head><meta name="fragment" content="!"></head></html>"#);
        assert!(s.meta_fragment, "a page can say it has a snapshot");
    }
}
