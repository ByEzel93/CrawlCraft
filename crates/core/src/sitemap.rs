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
    let mut locs = Vec::new();
    let mut from = 0;
    while let Some(open) = find_loc(&lower, from) {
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

/// The next `<loc>` (or `<prefix:loc>`) start tag at or after `from`.
fn find_loc(lower: &str, from: usize) -> Option<usize> {
    let mut at = from;
    while let Some(p) = lower[at..].find("loc>").map(|q| at + q) {
        if let Some(open) = lower[..p].rfind('<') {
            let name = &lower[open + 1..p];
            let prefixed = name.ends_with(':') && name[..name.len() - 1].chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
            if name.is_empty() || prefixed {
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
}
