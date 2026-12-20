//! The HTTP `Link` header (RFC 8288), which can name canonicals, pagination and hreflang.

/// One link of a `Link` header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeaderLink {
    /// The target as written, possibly relative.
    pub target: String,
    /// The parameters as written, without their quotes.
    params: Vec<(String, String)>,
}

impl HeaderLink {
    /// The first parameter called `name`.
    pub fn param(&self, name: &str) -> Option<&str> {
        self.params.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }

    /// Whether its relation is one of `names`.
    pub fn is(&self, names: &[&str]) -> bool {
        self.param("rel").is_some_and(|rel| names.iter().any(|n| rel.eq_ignore_ascii_case(n)))
    }
}

/// Reads the links of one header line. Malformed entries are skipped.
pub fn parse(value: &str) -> Vec<HeaderLink> {
    let mut out = Vec::new();
    let mut rest = value;
    while let Some((_, after)) = rest.split_once('<') {
        let Some((target, after)) = after.split_once('>') else { break };
        // The parameters end at the first comma outside quotes; commas in the address don't count.
        let (params, next) = split_outside_quotes(after, ',');
        rest = next.unwrap_or_default();
        if !target.trim().is_empty() {
            out.push(HeaderLink { target: target.trim().to_string(), params: read_params(params) });
        }
    }
    out
}

fn read_params(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = Some(text);
    while let Some(text) = rest {
        let (one, next) = split_outside_quotes(text, ';');
        if let Some((name, value)) = one.split_once('=') {
            out.push((name.trim().to_string(), value.trim().trim_matches('"').trim().to_string()));
        }
        rest = next;
    }
    out
}

/// What is before the first `mark` outside quotes, and what is after it.
fn split_outside_quotes(text: &str, mark: char) -> (&str, Option<&str>) {
    let mut quoted = false;
    let at = |c: char| {
        quoted ^= c == '"';
        c == mark && !quoted
    };
    match text.split_once(at) {
        Some((before, after)) => (before, Some(after)),
        None => (text, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_several_links_with_quoted_commas() {
        let v = parse(r#"<https://a.test/x?a=1,2>; rel="canonical", </p2>; title="a, b; c"; REL="Next", </de>; rel=alternate; hreflang=de"#);
        let targets: Vec<&str> = v.iter().map(|l| l.target.as_str()).collect();
        assert_eq!(targets, ["https://a.test/x?a=1,2", "/p2", "/de"]);
        assert!(v[0].is(&["canonical"]) && v[1].is(&["prev", "next"]) && v[2].is(&["alternate"]));
        assert_eq!((v[1].param("title"), v[2].param("hreflang"), v[0].param("hreflang")), (Some("a, b; c"), Some("de"), None));
    }

    #[test]
    fn skips_garbage() {
        assert!(parse("nonsense; rel=canonical").is_empty());
        assert!(parse("<unclosed; rel=next").is_empty());
        assert!(parse("<>; rel=next, ").is_empty());
        assert!(!parse("</a>").iter().any(|l| l.is(&["next"])));
    }
}
