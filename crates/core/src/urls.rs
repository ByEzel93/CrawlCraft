//! Normalising, resolving and scoping URLs.

use url::Url;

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

/// Reads a URL list: one URL a line, its `,` and `;` included, or lines of a CSV/TSV export, where
/// every `http(s)://` cell counts. The text is an export when a line has cells but no URL (its
/// headings) or opens with a quote; a file named as one goes through [`list_file_text`] first. A line that
/// is a single bare host ("example.com") is read as `https://`. Blank lines and `#` comments are
/// skipped; repeats are counted and dropped. Of an XML sitemap, what it lists is read.
pub fn read_url_list(text: &str) -> UrlList {
    let mut out = UrlList::default();
    let mut seen = std::collections::HashSet::new();
    let mut keep = |u: Url, out: &mut UrlList| {
        if seen.insert(key(&u)) {
            out.urls.push(u);
        } else {
            out.duplicates += 1;
        }
    };
    if let Some(sitemap) = crate::sitemap::in_text(text) {
        for entry in sitemap.entries {
            match parse_start(&entry.loc) {
                Some(u) => keep(u, &mut out),
                None => out.invalid.push(entry.loc),
            }
        }
        return out;
    }
    let is_export = list_lines(text).any(|t| t.starts_with('"') || (t.contains([',', '\t', ';']) && url_cells(t).is_empty()));
    for t in list_lines(text) {
        let cells = url_cells(t);
        let found: Vec<Url> = if let Some(u) = whole_url(t).filter(|_| !is_export && cells.len() == 1) {
            vec![u]
        } else if cells.is_empty() {
            let single = !t.contains([',', '\t', ';', ' ']);
            if single { parse_start(t).into_iter().collect() } else { Vec::new() }
        } else {
            cells.iter().filter_map(|c| parse_start(c)).collect()
        };
        if found.is_empty() {
            out.invalid.push(t.to_string());
        }
        for u in found {
            keep(u, &mut out);
        }
    }
    out
}

/// The lines of a URL list that say something.
fn list_lines(text: &str) -> impl Iterator<Item = &str> {
    text.lines().map(|l| l.trim().trim_start_matches('\u{feff}')).filter(|t| !t.is_empty() && !t.starts_with('#'))
}

/// The `http(s)://` cells of a line of an export.
fn url_cells(line: &str) -> Vec<&str> {
    line.split([',', '\t', ';', ' ']).map(|c| c.trim().trim_matches(['"', '\''])).filter(|c| starts_as_url(c)).collect()
}

fn starts_as_url(t: &str) -> bool {
    let has = |p: &str| t.get(..p.len()).is_some_and(|s| s.eq_ignore_ascii_case(p));
    has("http://") || has("https://")
}

/// The line as one `http(s)` URL, when it has no spaces or tabs: its `,` and `;` belong to the URL
/// (`?ids=1,2`, `;jsessionid=…`), so it is not split into cells.
fn whole_url(t: &str) -> Option<Url> {
    if t.contains([' ', '\t']) || !starts_as_url(t) {
        return None;
    }
    parse_start(t)
}

/// The text of a list file. Of a `.csv` or `.tsv` it's the `http(s)://` cells, one a line, so that
/// the cells after a URL aren't read as a part of it.
pub fn list_file_text(path: &std::path::Path, text: String) -> String {
    let is_export = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("csv") || e.eq_ignore_ascii_case("tsv"));
    if !is_export {
        return text;
    }
    let lines: Vec<String> = list_lines(&text)
        .map(|t| {
            let cells = url_cells(t);
            if cells.is_empty() { t.to_string() } else { cells.join("\n") }
        })
        .collect();
    lines.join("\n")
}

/// The text of a list kept in a workbook: the `http(s)://` cells of its rows, one a line. A row without
/// one is a line too, so that it is read as a bare host or counted.
pub fn list_rows_text<'a, R: IntoIterator<Item = &'a str>>(rows: impl IntoIterator<Item = R>) -> String {
    let mut lines: Vec<String> = Vec::new();
    for row in rows {
        let cells: Vec<&str> = row.into_iter().map(str::trim).filter(|c| !c.is_empty()).collect();
        let before = lines.len();
        lines.extend(cells.iter().filter(|c| starts_as_url(c)).map(|c| c.to_string()));
        if lines.len() == before && !cells.is_empty() {
            // Without what would make the lines after it cells of an export.
            lines.push(cells.join(" ").replace(['"', ',', ';', '\t', '\n', '\r'], " "));
        }
    }
    lines.join("\n")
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

/// How many folders the address is in: 0 for `/page`, 1 for `/shop/` and `/shop/page`.
pub fn folder_depth(address: &str) -> usize {
    let path = Url::parse(address).map(|u| u.path().to_string()).unwrap_or_default();
    path.split('/').filter(|s| !s.is_empty()).count().saturating_sub(usize::from(!path.ends_with('/')))
}

/// The `?_escaped_fragment_=` form of a `#!` URL (the retired AJAX crawling scheme), or `None`
/// when its fragment doesn't start with `!`. The URL holds the fragment already percent-encoded,
/// so it is decoded first; then `%`, `#`, `&`, `+`, control characters, spaces and non-ASCII
/// bytes are escaped, as the scheme asked.
pub fn escaped_fragment(u: &Url) -> Option<Url> {
    let state = percent_decode(u.fragment()?.strip_prefix('!')?);
    let mut value = String::new();
    for b in state {
        if b.is_ascii() && !b.is_ascii_control() && !matches!(b, b'%' | b'#' | b'&' | b'+' | b' ') {
            value.push(char::from(b));
        } else {
            value.push_str(&format!("%{b:02X}"));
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

/// The bytes of `s` with its `%XX` escapes decoded; a `%` not followed by two hex digits stays as it is.
fn percent_decode(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while let Some(&byte) = b.get(i) {
        let hex = b.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
        match (byte, hex) {
            (b'%', Some(v)) => {
                out.push(v);
                i += 3;
            }
            _ => {
                out.push(byte);
                i += 1;
            }
        }
    }
    out
}

/// Whether `u` is on `site`'s host, with or without `www.` and over http or https, or with
/// `subdomains` anywhere on its domain. Another port is another site.
pub fn same_site(site: &Url, u: &Url, subdomains: bool) -> bool {
    let (Some(a), Some(b)) = (site.host_str(), u.host_str()) else { return false };
    if !matches!(u.scheme(), "http" | "https") || site.port() != u.port() {
        return false;
    }
    if !subdomains || matches!(site.host(), Some(url::Host::Ipv4(_) | url::Host::Ipv6(_))) {
        return bare_host(a) == bare_host(b);
    }
    let domain = psl::domain_str(a).unwrap_or(bare_host(a));
    b.strip_suffix(domain).is_some_and(|sub| sub.is_empty() || sub.ends_with('.'))
}

/// The host without a leading `www.`: a site and its `www.` twin are one site, so a start URL
/// that redirects from `example.com` to `www.example.com` (or back) is still crawled.
fn bare_host(h: &str) -> &str {
    h.strip_prefix("www.").unwrap_or(h)
}

/// Whether `u`'s path is in the start URL's folder: `/blog/` and `/blog` both keep to `/blog` and
/// below, while a last part with a dot is a file, so `/blog/post.html` keeps to `/blog/`.
pub fn in_folder(start: &Url, u: &Url) -> bool {
    let path = start.path();
    let (folder, last) = path.split_at(path.rfind('/').map_or(0, |i| i + 1));
    if last.is_empty() || last.contains('.') {
        u.path().starts_with(folder) || (last.is_empty() && u.path() == folder.trim_end_matches('/'))
    } else {
        u.path().strip_prefix(path).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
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
    segs.iter().enumerate().any(|(i, a)| segs.iter().skip(i + 1).any(|b| b == a))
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
        if b.get(i) == Some(&b'%') {
            let hex = b.get(i + 1..i + 3).and_then(|digits| std::str::from_utf8(digits).ok()).unwrap_or("00");
            if let Ok(v) = u8::from_str_radix(hex, 16)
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
    fn the_start_folder_is_kept_to_with_or_without_its_slash() {
        let kept = |start: &str, u: &str| in_folder(&parse_start(start).unwrap(), &parse_start(u).unwrap());
        for start in ["a.test/blog/", "a.test/blog"] {
            assert!(kept(start, "a.test/blog/a/b") && !kept(start, "a.test/shop/") && !kept(start, "a.test/blogs/x"), "{start}");
        }
        assert!(kept("a.test/blog", "a.test/blog?p=2"));
        assert!(
            kept("a.test/blog/", "a.test/blog") && kept("a.test/blog/", "a.test/blog?p=2") && !kept("a.test/blog/", "a.test/blogs"),
            "the bare folder URL is in a /blog/ folder"
        );
        assert!(kept("a.test/blog/post.html", "a.test/blog/other") && !kept("a.test/blog/post.html", "a.test/"));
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
    fn the_text_of_a_sitemap_is_the_list_of_what_it_lists() {
        let entry = |loc: &str| format!("<url><loc>{loc}</loc></url>");
        let l = read_url_list(&format!("\u{feff}\n<urlset>{}{}{}</urlset>", entry("https://a.test/x,y"), entry("https://a.test/x,y"), entry("ftp://a.test/z")));
        assert_eq!(
            (l.urls.iter().map(key).collect::<Vec<_>>(), l.duplicates, l.invalid),
            (vec!["https://a.test/x,y".into()], 1, vec!["ftp://a.test/z".into()])
        );
        assert!(crate::sitemap::in_text("https://a.test/<loc>").is_none());
    }

    #[test]
    fn a_url_with_commas_or_semicolons_is_read_whole() {
        let got = |text: &str| read_url_list(text).urls.iter().map(key).collect::<Vec<_>>();
        assert_eq!(got("https://a.test/?ids=1,2\nhttps://a.test/x;jsessionid=abc"), ["https://a.test/?ids=1,2", "https://a.test/x;jsessionid=abc"]);
        assert_eq!(got("Address,Status Code,Status\nhttps://a.test/x,200,OK"), ["https://a.test/x"], "an export is read by its cells");
        let rows = [vec!["Address", "Status, code"], vec!["https://a.test/x?ids=1,2", "200"], vec![" ", ""], vec!["b.test"], vec!["1", "https://a.test/"]];
        let list = read_url_list(&list_rows_text(rows));
        assert_eq!(list.urls.iter().map(Url::as_str).collect::<Vec<_>>(), ["https://a.test/x?ids=1,2", "https://b.test/", "https://a.test/"]);
        assert_eq!(list.invalid.len(), 1, "the headings: {:?}", list.invalid);

        let file = |name: &str| list_file_text(std::path::Path::new(name), "https://a.test/x,200,OK\na.test".into());
        assert_eq!(got(&file("list.CSV")), ["https://a.test/x", "https://a.test/"]);
        assert_eq!(got(&file("list.txt")).len(), 2);
    }

    #[test]
    fn a_site_is_its_host_or_its_whole_domain() {
        let same = |a: &str, b: &str, sub: bool| same_site(&parse_start(a).unwrap(), &parse_start(b).unwrap(), sub);
        assert!(same("https://example.com/", "http://www.example.com/a", false));
        assert!(!same("https://example.com/", "https://shop.example.com/", false));
        assert!(!same("https://example.com/", "https://example.com:8443/", false), "another port is another site");
        // Started on one subdomain, the others belong to the site too.
        assert!(same("https://blog.example.co.uk/", "https://shop.example.co.uk/", true));
        assert!(!same("https://example.co.uk/", "https://other.co.uk/", true), "a public suffix is nobody's domain");
        assert!(!same("https://example.com/", "https://notexample.com/", true));
        assert!(!same("http://10.0.0.1/", "http://9.0.0.1/", true));
    }

    #[test]
    fn a_folder_counts_once_whatever_the_slashes() {
        for (path, depth) in [("", 0), ("/", 0), ("/a", 0), ("/a/", 1), ("/a/b", 1), ("/a//b/c.html?x=/y/", 2)] {
            assert_eq!(folder_depth(&format!("https://a.test{path}")), depth, "{path}");
        }
    }

    #[test]
    fn a_hashbang_url_has_an_escaped_fragment_form() {
        let form = |u: &str| escaped_fragment(&Url::parse(u).expect("url")).map(|u| u.to_string());
        assert_eq!(form("https://a.test/page#!key=value&x").as_deref(), Some("https://a.test/page?_escaped_fragment_=key=value%26x"));
        assert_eq!(form("https://a.test/page?p=1#!s").as_deref(), Some("https://a.test/page?p=1&_escaped_fragment_=s"));
        assert_eq!(form("https://a.test/page#!a b").as_deref(), Some("https://a.test/page?_escaped_fragment_=a%20b"), "a space is escaped once");
        assert_eq!(
            form("https://a.test/page#!100%25").as_deref(),
            Some("https://a.test/page?_escaped_fragment_=100%25"),
            "an escape is kept, not escaped again"
        );
        assert_eq!(form("https://a.test/page#top"), None, "only #! states have one");
        let s = crate::html::scan(r#"<html><head><meta name="fragment" content="!"></head></html>"#);
        assert!(s.meta_fragment, "a page can say it has a snapshot");
    }
}
