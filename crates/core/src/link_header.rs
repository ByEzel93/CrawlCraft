//! The HTTP `Link` header (RFC 8288): canonicals, pagination and hreflang sent as headers.

/// One link of a `Link` header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeaderLink {
    /// The target as written, possibly relative.
    pub target: String,
    /// The relation types, lowercase.
    pub rels: Vec<String>,
    /// The `hreflang` parameter, if any.
    pub hreflang: Option<String>,
}

/// Reads the links of one header line. Malformed entries are skipped.
pub fn parse(value: &str) -> Vec<HeaderLink> {
    let mut out = Vec::new();
    let mut rest = value.trim();
    while let Some(start) = rest.find('<') {
        let Some(len) = rest[start + 1..].find('>') else { break };
        let target = rest[start + 1..start + 1 + len].trim().to_string();
        let after = &rest[start + 2 + len..];
        // Parameters run to the next comma that is outside quotes and before the next `<`.
        let mut quoted = false;
        let mut end = after.len();
        for (i, c) in after.char_indices() {
            match c {
                '"' => quoted = !quoted,
                ',' if !quoted => {
                    end = i;
                    break;
                }
                _ => {}
            }
        }
        let (mut rels, mut hreflang) = (Vec::new(), None);
        for p in split_params(&after[..end]) {
            let Some((k, v)) = p.split_once('=') else { continue };
            let v = v.trim().trim_matches('"');
            match k.trim().to_ascii_lowercase().as_str() {
                "rel" => rels.extend(v.split_whitespace().map(str::to_ascii_lowercase)),
                "hreflang" => hreflang = Some(v.to_string()),
                _ => {}
            }
        }
        if !target.is_empty() {
            out.push(HeaderLink { target, rels, hreflang });
        }
        rest = &after[end..];
        rest = rest.strip_prefix(',').unwrap_or(rest);
    }
    out
}

fn split_params(s: &str) -> Vec<&str> {
    let (mut out, mut quoted, mut from) = (Vec::new(), false, 0);
    for (i, c) in s.char_indices() {
        match c {
            '"' => quoted = !quoted,
            ';' if !quoted => {
                out.push(&s[from..i]);
                from = i + 1;
            }
            _ => {}
        }
    }
    out.push(&s[from..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_several_links_with_quoted_commas() {
        let v = parse(r#"<https://a.test/x?a=1,2>; rel="canonical", </p2>; rel="next"; title="a, b", </de>; rel=alternate; hreflang=de"#);
        assert_eq!(v.len(), 3);
        assert_eq!(v[0].target, "https://a.test/x?a=1,2");
        assert_eq!(v[0].rels, ["canonical"]);
        assert_eq!(v[1].rels, ["next"]);
        assert_eq!(v[2].hreflang.as_deref(), Some("de"));
    }

    #[test]
    fn skips_garbage() {
        assert!(parse("nonsense; rel=canonical").is_empty());
        assert!(parse("<unclosed; rel=next").is_empty());
    }
}
