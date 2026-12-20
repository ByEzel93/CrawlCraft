//! XML sitemaps: the `<loc>` entries of a `<urlset>` or a `<sitemapindex>`.

use crate::html::decode_entities;

/// What one sitemap file lists.
#[derive(Clone, Debug, Default)]
pub struct Sitemap {
    /// A sitemap index: `locs` are other sitemaps.
    pub index: bool,
    pub locs: Vec<String>,
}

/// Reads the `<loc>` values of a sitemap. Tolerates namespace prefixes, CDATA and whitespace.
pub fn parse(xml: &str) -> Sitemap {
    let lower = xml.to_ascii_lowercase();
    let index = lower.contains("<sitemapindex") || lower.contains(":sitemapindex");
    let prefixes = Prefixes::declared(&lower);
    let mut locs = Vec::new();
    let mut from = 0;
    while let Some(open) = find_loc(&lower, from, &prefixes) {
        let Some(gt) = lower[open..].find('>').map(|g| open + g + 1) else { break };
        let Some(end) = lower[gt..].find("</").map(|e| gt + e) else { break };
        let raw = xml[gt..end].trim();
        let raw = raw.strip_prefix("<![CDATA[").and_then(|r| r.strip_suffix("]]>")).unwrap_or(raw).trim();
        if !raw.is_empty() {
            locs.push(decode_entities(raw));
        }
        from = end;
    }
    Sitemap { index, locs }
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

/// The next `<loc>` (or sitemap-namespace `<prefix:loc>`) start tag at or after `from`.
fn find_loc(lower: &str, from: usize, prefixes: &Prefixes) -> Option<usize> {
    let mut at = from;
    // The nearest `<` before the current match, carried forward so each byte is scanned once.
    let mut scanned = from;
    let mut tag_open = None;
    while let Some(p) = lower[at..].find("loc>").map(|q| at + q) {
        if let Some(q) = lower[scanned..p].rfind('<') {
            tag_open = Some(scanned + q);
        }
        scanned = p;
        if let Some(open) = tag_open {
            let name = &lower[open + 1..p];
            let prefix = name.strip_suffix(':').filter(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'));
            if name.is_empty() || prefix.is_some_and(|n| prefixes.is_sitemap(n)) {
                return Some(open);
            }
        }
        at = p + 4;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_urls_and_index_entries() {
        let s = parse("<urlset><url><loc> https://a.test/x?a=1&amp;b=2 </loc></url><url><loc><![CDATA[https://a.test/y]]></loc></url></urlset>");
        assert!(!s.index);
        assert_eq!(s.locs, vec!["https://a.test/x?a=1&b=2", "https://a.test/y"]);
        let i = parse("<sm:sitemapindex><sm:sitemap><sm:loc>https://a.test/s1.xml</sm:loc></sm:sitemap></sm:sitemapindex>");
        assert!(i.index);
        assert_eq!(i.locs, vec!["https://a.test/s1.xml"]);
    }

    #[test]
    fn extension_locs_are_not_pages() {
        let page = "<url><loc>https://a.test/p</loc><image:image><image:loc>https://a.test/p.png</image:loc></image:image>\
                    <xhtml:link rel=\"alternate\"/><media:loc>https://a.test/p.mp4</media:loc></url>";
        let declared = format!(
            "<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\" xmlns:image=\"http://www.google.com/schemas/sitemap-image/1.1\" \
             xmlns:media='https://media.test/ns'>{page}</urlset>"
        );
        assert_eq!(parse(&declared).locs, vec!["https://a.test/p"]);
        let undeclared = page.replace("<media:loc>https://a.test/p.mp4</media:loc>", "");
        assert_eq!(parse(&format!("<urlset>{undeclared}</urlset>")).locs, vec!["https://a.test/p"]);
        let bound = "<s:urlset xmlns:s=\"https://www.sitemaps.org/schemas/sitemap/0.9\"><s:url><s:loc>https://a.test/q</s:loc></s:url></s:urlset>";
        assert_eq!(parse(bound).locs, vec!["https://a.test/q"]);
    }

    #[test]
    fn many_loc_fragments_without_tags_parse_quickly() {
        let start = std::time::Instant::now();
        assert!(parse(&"loc>".repeat(200_000)).locs.is_empty());
        assert!(start.elapsed() < std::time::Duration::from_secs(5));
        assert_eq!(parse("<urlset><url><loc>https://a.test/z</loc></url></urlset>").locs, vec!["https://a.test/z"]);
    }
}
