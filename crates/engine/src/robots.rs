//! robots.txt: the rules for user-agent `*` (and our own name), longest match wins, Allow wins a tie.

#[derive(Clone, Debug, Default)]
pub struct Robots {
    rules: Vec<(bool, String)>,
    /// `Sitemap:` lines, in order.
    pub sitemaps: Vec<String>,
}

impl Robots {
    /// Parses a robots.txt body for the groups that apply to `agent` (or `*` when none names it).
    pub fn parse(body: &str, agent: &str) -> Robots {
        let agent = agent.to_ascii_lowercase();
        let mut star: Vec<(bool, String)> = Vec::new();
        let mut ours: Vec<(bool, String)> = Vec::new();
        let mut group_agents: Vec<String> = Vec::new();
        let mut in_rules = false;
        let mut sitemaps = Vec::new();
        for raw in body.lines() {
            let line = raw.split('#').next().unwrap_or("").trim();
            let Some((k, v)) = line.split_once(':') else { continue };
            let (k, v) = (k.trim().to_ascii_lowercase(), v.trim().to_string());
            match k.as_str() {
                "user-agent" => {
                    if in_rules {
                        group_agents.clear();
                        in_rules = false;
                    }
                    group_agents.push(v.to_ascii_lowercase());
                }
                "allow" | "disallow" => {
                    in_rules = true;
                    if v.is_empty() {
                        continue;
                    }
                    // Compared with escapes written one way (RFC 9309), so `%7e` matches `~`.
                    let rule = (k == "allow", crawlcraft_core::rules::normalise_escapes(&v, true));
                    if group_agents.iter().any(|a| a == "*") {
                        star.push(rule.clone());
                    }
                    if group_agents.iter().any(|a| a != "*" && agent.contains(a.as_str())) {
                        ours.push(rule);
                    }
                }
                "sitemap" if !v.is_empty() => sitemaps.push(v),
                _ => {}
            }
        }
        Robots { rules: if ours.is_empty() { star } else { ours }, sitemaps }
    }

    /// Whether `path_and_query` may be fetched.
    pub fn allowed(&self, path_and_query: &str) -> bool {
        let path_and_query = crawlcraft_core::rules::normalise_escapes(path_and_query, true);
        let mut best: Option<(usize, bool)> = None;
        for (allow, pattern) in &self.rules {
            if let Some(len) = match_len(pattern, &path_and_query) {
                let better = match best {
                    None => true,
                    Some((l, a)) => len > l || (len == l && *allow && !a),
                };
                if better {
                    best = Some((len, *allow));
                }
            }
        }
        best.is_none_or(|(_, allow)| allow)
    }
}

/// Length of `pattern` when it matches the start of `path` (`*` wildcards, `$` end anchor).
fn match_len(pattern: &str, path: &str) -> Option<usize> {
    let (pat, anchored) = match pattern.strip_suffix('$') {
        Some(p) => (p, true),
        None => (pattern, false),
    };
    let parts: Vec<&str> = pat.split('*').collect();
    let mut pos = 0;
    for (i, part) in parts.iter().enumerate() {
        if i == 0 {
            if !path.starts_with(part) {
                return None;
            }
            pos = part.len();
        } else {
            let found = path[pos..].find(part)?;
            pos += found + part.len();
        }
    }
    if anchored && pos != path.len() && !pat.ends_with('*') {
        return None;
    }
    Some(pattern.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_longest_rule_decides() {
        let r = Robots::parse("User-agent: *\nDisallow: /private\nAllow: /private/open\n", "crawlcraft");
        assert!(!r.allowed("/private/x"));
        assert!(r.allowed("/private/open/page"));
        assert!(r.allowed("/public"));
    }

    #[test]
    fn escapes_match_however_they_are_written() {
        let r = Robots::parse("User-agent: *\nDisallow: /%7euser/\nDisallow: /caf%c3%a9\n", "crawlcraft");
        assert!(!r.allowed("/~user/page"), "an escaped unreserved character matches the plain one");
        assert!(!r.allowed("/caf%C3%A9"), "hex case doesn't matter");
        assert!(r.allowed("/caf%2Fe"), "a different character still differs");
    }
}
