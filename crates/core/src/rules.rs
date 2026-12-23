//! The URL rules a crawl applies before queueing: URL Rewriting, Include, Exclude, CDNs and
//! subdomains. Compiled once per crawl from the configuration.

use regex::{Regex, RegexBuilder};
use url::Url;

use crate::config::{CrawlConfig, Normalise, PercentEncoding, UrlRewrite};
use crate::urls;

#[derive(Debug, Default)]
pub struct UrlRules {
    include: Vec<(String, Regex)>,
    exclude: Vec<(String, Regex)>,
    link_paths: Vec<(String, Regex)>,
    link_positions: Vec<(std::sync::Arc<str>, Regex)>,
    content_area: crate::config::ContentArea,
    replace: Vec<(Regex, String)>,
    rewrite: UrlRewrite,
    cdns: Vec<Url>,
    subdomains: bool,
    outside_folder: bool,
    path_limits: Vec<(Regex, u32)>,
}

/// Whether `pattern` is a regular expression the URL rules can use; the error says why not.
pub fn check_pattern(pattern: &str) -> Result<(), String> {
    anywhere(pattern).map(|_| ())
}

/// `pattern`, found anywhere in a text: `/blog/` is enough for every URL under it, and `^` and `$`
/// tie it to the ends.
fn anywhere(pattern: &str) -> Result<Regex, String> {
    Regex::new(pattern).map_err(|e| format!("{pattern}: {e}"))
}

/// Says of a text whether `pattern` is found in it.
pub fn finder(pattern: &str) -> Result<impl Fn(&str) -> bool, String> {
    let pattern = anywhere(pattern)?;
    Ok(move |text: &str| pattern.is_match(text))
}

/// A match of the whole text.
pub(crate) fn whole(pattern: &str) -> Result<Regex, String> {
    Regex::new(&format!("^(?:{pattern})$")).map_err(|e| format!("{pattern}: {e}"))
}

pub(crate) fn lines(list: &[String]) -> impl Iterator<Item = &str> {
    list.iter().map(|s| s.trim()).filter(|s| !s.is_empty())
}

/// A line of the CDNs list: a host, with a folder when only that is meant and with or without its
/// scheme.
pub fn cdn(line: &str) -> Option<Url> {
    let text = if line.contains("://") { line.to_string() } else { format!("https://{line}") };
    let mut u = Url::parse(&text).ok().filter(|u| u.has_host() && matches!(u.scheme(), "http" | "https"))?;
    if !u.path().ends_with('/') {
        u.set_path(&format!("{}/", u.path()));
    }
    Some(u)
}

impl UrlRules {
    /// Compiles the rules, or says which pattern is not a valid regex.
    pub fn compile(c: &CrawlConfig) -> Result<UrlRules, String> {
        let list = |v: &[String]| lines(v).map(|p| anywhere(p).map(|r| (p.to_string(), r))).collect::<Result<Vec<_>, _>>();
        let replace = c
            .rewrite
            .replace
            .iter()
            .filter(|(p, _)| !p.trim().is_empty())
            .map(|(p, with)| {
                RegexBuilder::new(p).case_insensitive(c.rewrite.case_insensitive).build().map(|r| (r, with.clone())).map_err(|e| format!("{p}: {e}"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(UrlRules {
            include: list(&c.include)?,
            exclude: list(&c.exclude)?,
            link_paths: list(&c.exclude_link_paths)?,
            content_area: c.content_area.cleaned(),
            link_positions: c
                .link_positions
                .iter()
                .filter(|(_, p)| !p.trim().is_empty())
                .map(|(n, p)| anywhere(p.trim()).map(|r| (n.trim().into(), r)))
                .collect::<Result<_, _>>()?,
            replace,
            rewrite: c.rewrite.clone(),
            cdns: lines(&c.cdns).filter_map(cdn).collect(),
            subdomains: c.crawl_all_subdomains,
            outside_folder: c.crawl_outside_folder,
            path_limits: c
                .path_limits
                .iter()
                .filter(|(p, _)| !p.trim().is_empty())
                .map(|(p, n)| anywhere(p.trim()).map(|r| (r, *n)))
                .collect::<Result<Vec<_>, _>>()?,
        })
    }

    /// The Limit by URL Path rules `url` matches: (rule index, its most URLs).
    pub fn path_limits_for<'a>(&'a self, url: &'a str) -> impl Iterator<Item = (usize, u32)> + 'a {
        self.path_limits.iter().enumerate().filter(move |(_, (r, _))| r.is_match(url)).map(|(i, (_, n))| (i, *n))
    }

    /// The Include pattern `url` matches; `None` when there are includes and none matches.
    pub fn included(&self, url: &str) -> Option<&str> {
        if self.include.is_empty() {
            return Some("");
        }
        self.include.iter().find(|(_, r)| r.is_match(url)).map(|(p, _)| p.as_str())
    }

    pub fn has_includes(&self) -> bool {
        !self.include.is_empty()
    }

    pub fn has_excludes(&self) -> bool {
        !self.exclude.is_empty()
    }

    /// The Exclude pattern `url` matches, if any.
    pub fn excluded(&self, url: &str) -> Option<&str> {
        self.exclude.iter().find(|(_, r)| r.is_match(url)).map(|(p, _)| p.as_str())
    }

    pub fn has_link_path_excludes(&self) -> bool {
        !self.link_paths.is_empty()
    }

    /// The Exclude Link Paths pattern a link's path matches, if any.
    pub fn link_path_excluded(&self, path: &str) -> Option<&str> {
        self.link_paths.iter().find(|(_, r)| r.is_match(path)).map(|(p, _)| p.as_str())
    }

    /// Which text of a page counts as its content.
    pub fn content_area(&self) -> &crate::config::ContentArea {
        &self.content_area
    }

    pub fn has_link_positions(&self) -> bool {
        !self.link_positions.is_empty()
    }

    /// The page area a link with this path is in: the first Custom Link Position that matches, or
    /// empty.
    pub fn link_position(&self, path: &str) -> std::sync::Arc<str> {
        self.link_positions.iter().find(|(_, r)| r.is_match(path)).map(|(n, _)| n.clone()).unwrap_or_default()
    }

    /// Whether an internal URL may be crawled under Include and Exclude.
    pub fn allows(&self, url: &str) -> bool {
        self.included(url).is_some() && self.excluded(url).is_none()
    }

    /// Whether `u` counts as internal: the start host, its subdomains when asked, or a CDN.
    pub fn is_internal(&self, start: &Url, u: &Url) -> bool {
        u == start || urls::same_site(start, u, self.subdomains) || self.on_cdn(u)
    }

    /// Whether an internal URL is one the crawl goes through, rather than only checks.
    pub fn in_scope(&self, start: &Url, u: &Url) -> bool {
        u == start || (urls::same_site(start, u, self.subdomains) && (self.outside_folder || urls::in_folder(start, u))) || self.on_cdn(u)
    }

    fn on_cdn(&self, u: &Url) -> bool {
        self.cdns.iter().any(|c| urls::same_site(c, u, false) && u.path().starts_with(c.path()))
    }

    /// `u` after URL Rewriting.
    pub fn rewrite(&self, u: &Url) -> Url {
        let r = &self.rewrite;
        let mut out = u.clone();
        if r.https && out.scheme() == "http" {
            let _ = out.set_scheme("https");
            if out.port() == Some(80) {
                let _ = out.set_port(None);
            }
        }
        if let Some(host) = out.host_str().map(str::to_string) {
            let bare = host.strip_prefix("www.").map(str::to_string);
            let wanted = match (r.www, bare) {
                (Normalise::Add, None) if bare_domain(&out) => Some(format!("www.{host}")),
                (Normalise::Remove, Some(b)) => Some(b),
                _ => None,
            };
            if let Some(h) = wanted {
                let _ = out.set_host(Some(&h));
            }
        }
        let path = out.path().to_string();
        let last = path.rsplit('/').next().unwrap_or("");
        match r.trailing_slash {
            Normalise::Add if !path.ends_with('/') && !last.contains('.') => out.set_path(&format!("{path}/")),
            Normalise::Remove if path.len() > 1 && path.ends_with('/') => out.set_path(path.trim_end_matches('/')),
            _ => {}
        }
        if !r.remove_params.is_empty() && out.query().is_some() {
            let kept: Vec<(String, String)> = out
                .query_pairs()
                .filter(|(k, _)| !r.remove_params.iter().any(|p| p.trim() == k.as_ref()))
                .map(|(k, v)| (k.into_owned(), v.into_owned()))
                .collect();
            if kept.is_empty() {
                out.set_query(None);
            } else {
                out.query_pairs_mut().clear().extend_pairs(kept);
            }
        }
        // After the parameters are dropped: rebuilding the query writes escapes its own way.
        if r.percent_encoding != PercentEncoding::None {
            let upper = r.percent_encoding == PercentEncoding::Uppercase;
            let path = normalise_escapes(out.path(), upper);
            out.set_path(&path);
            let query = out.query().map(|q| normalise_escapes(q, upper));
            out.set_query(query.as_deref());
            let fragment = out.fragment().map(|f| normalise_escapes(f, upper));
            out.set_fragment(fragment.as_deref());
        }
        if r.lowercase {
            let lower = out.as_str().to_lowercase();
            if let Ok(l) = Url::parse(&lower) {
                out = l;
            }
        }
        if !self.replace.is_empty() {
            let mut text = out.as_str().to_string();
            for (re, with) in &self.replace {
                text = re.replace_all(&text, with.as_str()).into_owned();
            }
            if let Ok(n) = Url::parse(&text) {
                out = n;
            }
        }
        out
    }
}

/// Whether a URL's host is a domain with no subdomain, such as `example.co.uk`: the only kind a
/// `www.` belongs before.
fn bare_domain(u: &Url) -> bool {
    u.domain().is_some_and(|d| d.contains('.') && psl::domain_str(d) == Some(d))
}

/// Writes every `%xx` escape in `s` with upper- or lower-case hex digits, and decodes the escapes of
/// characters that never need one (letters, digits, `-._~`), as RFC 3986 normalisation does.
pub fn normalise_escapes(s: &str, upper: bool) -> String {
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = bytes.get(i + 1..i + 3).filter(|h| bytes.get(i) == Some(&b'%') && h.iter().all(u8::is_ascii_hexdigit));
        match hex.and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok().map(|v| (h, v))) {
            Some((_, v)) if v.is_ascii_alphanumeric() || b"-._~".contains(&v) => {
                out.push(char::from(v));
                i += 3;
            }
            Some((h, _)) => {
                out.push('%');
                out.push_str(&if upper { h.to_ascii_uppercase() } else { h.to_ascii_lowercase() });
                i += 3;
            }
            None => {
                let ch = s[i..].chars().next().unwrap_or('%');
                out.push(ch);
                i += ch.len_utf8();
            }
        }
    }
    out
}

/// The number of folders in a URL's path (`/a/b/page.html` has 2).
pub fn folder_depth(u: &Url) -> u32 {
    let segments: Vec<&str> = u.path().split('/').filter(|s| !s.is_empty()).collect();
    let folders = if u.path().ends_with('/') { segments.len() } else { segments.len().saturating_sub(1) };
    folders as u32
}

/// The number of query string parameters in a URL.
pub fn query_count(u: &Url) -> u32 {
    u.query_pairs().count() as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules(f: impl FnOnce(&mut CrawlConfig)) -> UrlRules {
        let mut c = CrawlConfig::default();
        f(&mut c);
        UrlRules::compile(&c).expect("valid")
    }

    #[test]
    fn patterns_match_anywhere_unless_tied_to_the_ends() {
        let r = rules(|c| {
            c.include = vec!["/blog/".into()];
            c.exclude = vec!["replytocom=".into()];
            c.exclude_link_paths = vec!["/footer".into()];
            c.path_limits = vec![("/tag/".into(), 5)];
            c.link_positions = vec![("Menu".into(), "class='menu'".into())];
        });
        assert!(r.allows("https://a.test/blog/post") && r.allows("https://a.test/shop/blog/x"));
        assert!(!r.allows("https://a.test/about"));
        assert!(!r.allows("https://a.test/blog/post?replytocom=4"));
        assert_eq!(r.link_path_excluded("/html/body/footer[@id='f']/a"), Some("/footer"));
        assert_eq!(r.path_limits_for("https://a.test/tag/x").collect::<Vec<_>>(), [(0, 5)]);
        assert_eq!(&*r.link_position("/html/body/ul[@class='menu']/li/a"), "Menu");
        // Written for the whole URL, as earlier versions wanted.
        let r = rules(|c| c.include = vec!["https://a.test/blog/.*".into()]);
        assert!(r.allows("https://a.test/blog/post") && !r.allows("https://a.test/about"));
        let r = rules(|c| c.include = vec!["^https://a.test/$".into()]);
        assert!(r.allows("https://a.test/") && !r.allows("https://a.test/blog/"));
        assert!(UrlRules::compile(&CrawlConfig { exclude: vec!["(".into()], ..CrawlConfig::default() }).is_err());
    }

    #[test]
    fn rewriting_drops_parameters_and_applies_replacements_in_order() {
        let r = rules(|c| {
            c.rewrite.remove_params = vec!["utm_source".into()];
            c.rewrite.replace = vec![("/old/".into(), "/new/".into())];
            c.rewrite.https = true;
        });
        let u = Url::parse("http://a.test/old/page?utm_source=x&id=2").expect("url");
        assert_eq!(r.rewrite(&u).as_str(), "https://a.test/new/page?id=2");
    }

    #[test]
    fn www_is_added_to_bare_domains_only() {
        let r = rules(|c| c.rewrite.www = Normalise::Add);
        let to = |u: &str| r.rewrite(&Url::parse(u).expect("url")).to_string();
        assert_eq!(to("https://a.test/x"), "https://www.a.test/x");
        assert_eq!(to("https://example.co.uk/"), "https://www.example.co.uk/");
        for same in ["https://blog.a.test/", "https://www.a.test/", "http://127.0.0.1/", "http://[::1]/", "http://localhost/"] {
            assert_eq!(to(same), same);
        }
    }

    #[test]
    fn subdomains_and_cdns_count_as_internal_only_when_set() {
        let start = Url::parse("https://www.a.test/").expect("url");
        let sub = Url::parse("https://shop.a.test/").expect("url");
        let cdn = Url::parse("https://cdn.example.net/x.css").expect("url");
        assert!(!rules(|_| {}).is_internal(&start, &sub));
        assert!(rules(|c| c.crawl_all_subdomains = true).is_internal(&start, &sub));
        assert!(rules(|c| c.cdns = vec!["cdn.example.net".into()]).in_scope(&start, &cdn));
        let folder = rules(|c| c.cdns = vec!["cdn.example.net/assets".into()]);
        let inside = Url::parse("http://cdn.example.net/assets/x.css").expect("url");
        assert!(folder.is_internal(&start, &inside) && !folder.is_internal(&start, &cdn));
    }

    #[test]
    fn percent_encoding_mode_makes_differently_escaped_urls_one() {
        let forms = ["https://a.test/caf%c3%a9?q=%2fx", "https://a.test/caf%C3%A9?q=%2Fx", "https://a.test/%63af%C3%a9?q=%2fx"];
        for (mode, wanted) in [(PercentEncoding::Uppercase, "%C3%A9"), (PercentEncoding::Lowercase, "%c3%a9")] {
            let c = CrawlConfig { rewrite: UrlRewrite { percent_encoding: mode, ..UrlRewrite::default() }, ..CrawlConfig::default() };
            let rules = UrlRules::compile(&c).expect("rules");
            let keys: Vec<String> = forms.iter().map(|f| crate::urls::key(&rules.rewrite(&Url::parse(f).expect("url")))).collect();
            assert!(keys.iter().all(|k| k == &keys[0]), "{mode:?}: {keys:?}");
            assert!(keys[0].contains(wanted) && keys[0].contains("/caf"), "{mode:?}: {}", keys[0]);
        }
        let dropping = UrlRewrite { percent_encoding: PercentEncoding::Lowercase, remove_params: vec!["utm_source".into()], ..UrlRewrite::default() };
        let rules = UrlRules::compile(&CrawlConfig { rewrite: dropping, ..CrawlConfig::default() }).expect("rules");
        let out = rules.rewrite(&Url::parse("https://a.test/?q=%2F&x=%7e&utm_source=n").expect("url"));
        assert_eq!(out.query(), Some("q=%2f&x=~"), "the mode also holds after a parameter is dropped");
        let none = UrlRewrite { percent_encoding: PercentEncoding::None, ..UrlRewrite::default() };
        let plain = UrlRules::compile(&CrawlConfig { rewrite: none, ..CrawlConfig::default() }).expect("rules");
        let a = plain.rewrite(&Url::parse(forms[0]).expect("url"));
        let b = plain.rewrite(&Url::parse(forms[1]).expect("url"));
        assert_ne!(a, b, "None leaves them as found");
    }
}
