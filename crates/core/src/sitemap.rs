//! XML sitemaps: the entries of a `<urlset>` or a `<sitemapindex>`.

use crate::html::{attributes, decode_entities, tag_body, tag_end};
use crate::page::Hreflang;

/// What one sitemap file lists.
#[derive(Clone, Debug, Default)]
pub struct Sitemap {
    /// A sitemap index: the entries are other sitemaps.
    pub index: bool,
    pub entries: Vec<Entry>,
}

/// One address a sitemap lists.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    pub loc: String,
    /// The language versions its `<xhtml:link rel="alternate" hreflang>` elements name, as written.
    pub hreflang: Vec<Hreflang>,
}

/// The sitemap that `text` is, when it is one rather than a list of addresses.
pub fn in_text(text: &str) -> Option<Sitemap> {
    text.trim_start_matches(['\u{feff}', ' ', '\t', '\r', '\n']).starts_with('<').then(|| parse(text)).filter(|s| !s.entries.is_empty())
}

/// Reads the entries of a sitemap. Tolerates namespace prefixes, CDATA and whitespace.
pub fn parse(xml: &str) -> Sitemap {
    let lower = xml.to_ascii_lowercase();
    let index = lower.contains("<sitemapindex") || lower.contains(":sitemapindex");
    let prefixes = Prefixes::declared(&lower);
    let mut entries: Vec<Entry> = Vec::new();
    // Language versions named before their entry's address, and whether that address has come.
    let (mut early, mut named) = (Vec::new(), false);
    let mut at = 0;
    while let Some(open) = lower[at..].find('<').map(|p| at + p) {
        let tag = &lower[open + 1..];
        if tag.starts_with("!--") {
            let Some(end) = tag.find("-->") else { break };
            at = open + 1 + end + 3;
            continue;
        }
        let name = tag.split(|c: char| c.is_whitespace() || c == '>' || c == '/').next().unwrap_or_default();
        let (prefix, local) = name.split_once(':').unwrap_or(("", name));
        at = open + 1 + name.len();
        match local {
            "url" => {
                early.clear();
                named = false;
            }
            "loc" if prefix.is_empty() || prefixes.is_sitemap(prefix) => {
                let Some(from) = lower[at..].find('>').map(|p| at + p + 1) else { break };
                let Some(end) = lower[from..].find("</").map(|p| from + p) else { break };
                let raw = xml[from..end].trim();
                let raw = raw.strip_prefix("<![CDATA[").and_then(|r| r.strip_suffix("]]>")).unwrap_or(raw).trim();
                if !raw.is_empty() {
                    entries.push(Entry { loc: decode_entities(raw), hreflang: std::mem::take(&mut early) });
                    named = true;
                }
                at = end;
            }
            "link" => {
                let end = tag_end(xml.as_bytes(), at);
                let found = alternate(tag_body(&xml[at..end]));
                at = end;
                match entries.last_mut().filter(|_| named) {
                    Some(entry) => entry.hreflang.extend(found),
                    None => early.extend(found),
                }
            }
            _ => {}
        }
    }
    Sitemap { index, entries }
}

/// The language version a `link` element with these attributes names.
fn alternate(attrs: &str) -> Option<Hreflang> {
    let attrs = attributes(attrs);
    let get = |name: &str| attrs.iter().find(|(k, _)| k == name).map(|(_, v)| v.trim());
    get("rel").filter(|r| r.eq_ignore_ascii_case("alternate"))?;
    Some(Hreflang { code: get("hreflang")?.to_string(), url: get("href")?.to_string() })
}

/// Extension namespaces whose `loc` is a file of the page, not a page: image, video, news, alternate-language, geo.
const EXTENSION_PREFIXES: [&str; 5] = ["image", "video", "news", "xhtml", "geo"];

/// The namespace prefixes a sitemap declares with `xmlns:prefix="…"`.
struct Prefixes {
    sitemap: Vec<String>,
    other: Vec<String>,
}

impl Prefixes {
    fn declared(lower: &str) -> Self {
        let mut p = Prefixes { sitemap: Vec::new(), other: Vec::new() };
        let mut rest = lower;
        while let Some(at) = rest.find("xmlns:") {
            rest = &rest[at + 6..];
            let Some(eq) = rest.find('=') else { break };
            let name = rest[..eq].trim().to_string();
            let value = rest[eq + 1..].trim_start();
            let Some(quote) = value.chars().next().filter(|c| *c == '"' || *c == '\'') else { continue };
            let uri = value[1..].split(quote).next().unwrap_or("");
            if uri.contains("sitemaps.org/schemas/sitemap") {
                p.sitemap.push(name);
            } else {
                p.other.push(name);
            }
        }
        p
    }

    /// Whether `<prefix:loc>` is a sitemap entry: the prefix is bound to the sitemap namespace, or, when
    /// undeclared, isn't a known extension.
    fn is_sitemap(&self, prefix: &str) -> bool {
        let named = |list: &[String]| list.iter().any(|n| n == prefix);
        named(&self.sitemap) || !(named(&self.other) || EXTENSION_PREFIXES.contains(&prefix))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn locs(xml: &str) -> Vec<String> {
        parse(xml).entries.into_iter().map(|e| e.loc).collect()
    }

    #[test]
    fn language_versions_belong_to_the_entry_they_are_in() {
        let link = |code: &str| format!("<xhtml:link rel=\"alternate\" hreflang=\"{code}\" href=\"https://a.test/{code}?a=1&amp;b=>\"/>");
        let xml = format!(
            "<urlset><url>{}<loc>https://a.test/1</loc>{}</url><!-- <url><loc>https://a.test/old</loc></url> --><url>{}</url>\
             <url><loc>https://a.test/2</loc><xhtml:link rel=\"alternate\" href=\"https://m.a.test/2\"/></url></urlset>",
            link("de"),
            link("fr"),
            link("lost")
        );
        let found: Vec<(String, Vec<String>)> =
            parse(&xml).entries.into_iter().map(|e| (e.loc, e.hreflang.into_iter().map(|h| format!("{} {}", h.code, h.url)).collect())).collect();
        let versions = ["de https://a.test/de?a=1&b=>", "fr https://a.test/fr?a=1&b=>"].map(String::from).to_vec();
        assert_eq!(found, [("https://a.test/1".to_string(), versions), ("https://a.test/2".to_string(), vec![])]);
    }

    #[test]
    fn reads_urls_and_index_entries() {
        let s = parse("<urlset><url><loc> https://a.test/x?a=1&amp;b=2 </loc></url><url><loc><![CDATA[https://a.test/y]]></loc></url></urlset>");
        assert!(!s.index);
        assert_eq!(s.entries.iter().map(|e| e.loc.as_str()).collect::<Vec<_>>(), vec!["https://a.test/x?a=1&b=2", "https://a.test/y"]);
        let i = parse("<sm:sitemapindex><sm:sitemap><sm:loc>https://a.test/s1.xml</sm:loc></sm:sitemap></sm:sitemapindex>");
        assert!(i.index);
        assert_eq!(i.entries[0].loc, "https://a.test/s1.xml");
    }

    #[test]
    fn extension_locs_are_not_pages() {
        let page = "<url><loc>https://a.test/p</loc><image:image><image:loc>https://a.test/p.png</image:loc></image:image>\
                    <xhtml:link rel=\"alternate\"/><media:loc>https://a.test/p.mp4</media:loc></url>";
        let declared = format!(
            "<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\" xmlns:image=\"http://www.google.com/schemas/sitemap-image/1.1\" \
             xmlns:media='https://media.test/ns'>{page}</urlset>"
        );
        assert_eq!(locs(&declared), vec!["https://a.test/p"]);
        let undeclared = page.replace("<media:loc>https://a.test/p.mp4</media:loc>", "");
        assert_eq!(locs(&format!("<urlset>{undeclared}</urlset>")), vec!["https://a.test/p"]);
        let bound = "<s:urlset xmlns:s=\"https://www.sitemaps.org/schemas/sitemap/0.9\"><s:url><s:loc>https://a.test/q</s:loc></s:url></s:urlset>";
        assert_eq!(locs(bound), vec!["https://a.test/q"]);
    }

    #[test]
    fn many_loc_fragments_without_tags_parse_quickly() {
        let start = std::time::Instant::now();
        assert!(locs(&"loc>".repeat(200_000)).is_empty() && locs(&"<loc".repeat(200_000)).is_empty() && locs(&"<link ".repeat(200_000)).is_empty());
        assert!(start.elapsed() < std::time::Duration::from_secs(5));
        assert_eq!(locs("<urlset><url><loc>https://a.test/z</loc></url></urlset>"), vec!["https://a.test/z"]);
    }
}
