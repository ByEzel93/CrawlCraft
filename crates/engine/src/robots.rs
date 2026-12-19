//! robots.txt: fetching it, and which URLs it lets be crawled. The longest matching rule decides, and
//! an Allow wins over a Disallow of the same length. The rules are those of the first group named
//! after our user-agent, else of `*`.

use std::sync::mpsc;

use crawlcraft_core::CrawlConfig;

use crate::fetch;

/// Only this much of the file is read.
const MAX_BYTES: usize = 500 * 1024;
const MAX_REDIRECTS: usize = 5;

#[derive(Clone, Debug)]
struct Rule {
    allow: bool,
    /// Written one way (RFC 9309), so `%7e` matches `~`.
    pattern: String,
    line: u32,
    text: String,
}

#[derive(Clone, Debug, Default)]
pub struct Robots {
    rules: Vec<Rule>,
    /// `Sitemap:` lines, in order.
    pub sitemaps: Vec<String>,
}

/// Whether a path may be crawled, and the line that says so (none when no rule matches).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verdict {
    pub allowed: bool,
    pub line: Option<(u32, String)>,
}

impl Robots {
    /// Parses a robots.txt body for the group that applies to `agent`.
    pub fn parse(body: &str, agent: &str) -> Robots {
        let agent = agent.trim().to_ascii_lowercase();
        // Few sites name us, so a crawl under our own name goes by what Googlebot is told.
        let fallback = (agent == crawlcraft_core::config::ROBOTS_AGENT.to_ascii_lowercase()).then_some("googlebot");
        // The names whose group can apply, most specific first. Groups for any other name are skipped, so the
        // rules kept are bounded by the rule lines, not by how many agent lines the file repeats.
        let wanted: Vec<&str> = [Some(agent.as_str()), fallback, Some("*")].into_iter().flatten().collect();
        // Each wanted name's rules, or None when the file has no group of that name.
        let mut groups: Vec<Option<Vec<Rule>>> = vec![None; wanted.len()];
        let mut current: Vec<usize> = Vec::new();
        let mut in_rules = false;
===PATCH===
FILE: crates/engine/src/robots.rs
---OLD---
                "user-agent" => {
                    if std::mem::take(&mut in_rules) {
                        current.clear();
                    }
                    let name = v.to_ascii_lowercase();
                    let at = groups.iter().position(|(n, _)| *n == name).unwrap_or_else(|| {
                        groups.push((name, Vec::new()));
                        groups.len() - 1
                    });
                    current.push(at);
                }
---NEW---
                "user-agent" => {
                    if std::mem::take(&mut in_rules) {
                        current.clear();
                    }
                    let name = v.to_ascii_lowercase();
                    if let Some(at) = wanted.iter().position(|w| *w == name) {
                        if groups[at].is_none() {
                            groups[at] = Some(Vec::new());
                        }
                        if !current.contains(&at) {
                            current.push(at);
                        }
                    }
                }
===PATCH===
FILE: crates/engine/src/robots.rs
---OLD---
                    for g in &current {
                        groups[*g].1.push(rule.clone());
                    }
---NEW---
                    for g in &current {
                        if let Some(rules) = &mut groups[*g] {
                            rules.push(rule.clone());
                        }
                    }
===PATCH===
FILE: crates/engine/src/robots.rs
---OLD---
        let agent = agent.trim().to_ascii_lowercase();
        // Few sites name us, so a crawl under our own name goes by what Googlebot is told.
        let fallback = (agent == crawlcraft_core::config::ROBOTS_AGENT.to_ascii_lowercase()).then_some("googlebot");
        let rules = [Some(agent.as_str()), fallback, Some("*")].into_iter().flatten().find_map(|a| groups.iter().find(|(n, _)| n == a));
        Robots { rules: rules.map(|(_, r)| r.clone()).unwrap_or_default(), sitemaps }
---NEW---
        Robots { rules: groups.into_iter().flatten().next().unwrap_or_default(), sitemaps }
===PATCH===
FILE: crates/engine/src/robots.rs
---OLD---
        assert!(r.allowed("/caf%2Fe"), "a different character still differs");
    }
}
---NEW---
        assert!(r.allowed("/caf%2Fe"), "a different character still differs");
    }

    #[test]
    fn repeated_agent_lines_do_not_multiply_rules() {
        let body = format!("{}{}", "User-agent: *\n".repeat(1000), "Disallow: /a\n".repeat(1000));
        let r = Robots::parse(&body, "crawlcraft");
        assert_eq!(r.rules.len(), 1000, "each rule is kept once, not once per repeated agent line");
        let agents: String = (0..1000).map(|i| format!("User-agent: bot{i}\n")).collect();
        let disallows = "Disallow: /a\n".repeat(1000);
        let r = Robots::parse(&format!("{agents}{disallows}"), "crawlcraft");
        assert!(r.rules.is_empty(), "groups for other agents aren't kept");
    }
}
        let mut sitemaps = Vec::new();
        for (i, raw) in body.trim_start_matches('\u{feff}').lines().enumerate() {
            let line = raw.split('#').next().unwrap_or("").trim();
            // A missing colon is forgiven.
            let Some((k, v)) = line.split_once(':').or_else(|| line.split_once(' ')) else { continue };
            let (k, v) = (k.trim(), v.trim());
            match k.to_ascii_lowercase().as_str() {
                "user-agent" => {
                    if std::mem::take(&mut in_rules) {
                        current.clear();
                    }
                    let name = v.to_ascii_lowercase();
                    let at = groups.iter().position(|(n, _)| *n == name).unwrap_or_else(|| {
                        groups.push((name, Vec::new()));
                        groups.len() - 1
                    });
                    current.push(at);
                }
                key @ ("allow" | "disallow") => {
                    in_rules = true;
                    if v.is_empty() {
                        continue;
                    }
                    let rule = Rule {
                        allow: key == "allow",
                        pattern: crawlcraft_core::rules::normalise_escapes(v, true),
                        line: u32::try_from(i + 1).unwrap_or(u32::MAX),
                        text: format!("{k}: {v}"),
                    };
                    for g in &current {
                        groups[*g].1.push(rule.clone());
                    }
                }
                "sitemap" if !v.is_empty() => sitemaps.push(v.to_string()),
                _ => in_rules = true,
            }
        }
        let agent = agent.trim().to_ascii_lowercase();
        // Few sites name us, so a crawl under our own name goes by what Googlebot is told.
        let fallback = (agent == crawlcraft_core::config::ROBOTS_AGENT.to_ascii_lowercase()).then_some("googlebot");
        let rules = [Some(agent.as_str()), fallback, Some("*")].into_iter().flatten().find_map(|a| groups.iter().find(|(n, _)| n == a));
        Robots { rules: rules.map(|(_, r)| r.clone()).unwrap_or_default(), sitemaps }
    }

    /// What the rules say about `path_and_query`.
    pub fn verdict(&self, path_and_query: &str) -> Verdict {
        let path = crawlcraft_core::rules::normalise_escapes(path_and_query, true);
        let best =
            self.rules.iter().filter_map(|r| Some((match_len(&r.pattern, &path)?, r.allow, r))).reduce(|a, b| if (b.0, b.1) > (a.0, a.1) { b } else { a });
        match best {
            Some((_, allowed, r)) => Verdict { allowed, line: Some((r.line, r.text.clone())) },
            None => Verdict { allowed: true, line: None },
        }
    }

    /// Whether `path_and_query` may be fetched.
    pub fn allowed(&self, path_and_query: &str) -> bool {
        self.verdict(path_and_query).allowed
    }
}

/// Fetches the robots.txt of `origin` (`https://example.com`), following a few redirects. `Err` says
/// why there is none.
pub fn download(agent: &fetch::Client, origin: &str, config: &CrawlConfig) -> Result<String, String> {
    let mut at = url::Url::parse(origin).and_then(|u| u.join("/robots.txt")).map_err(|e| e.to_string())?;
    for _ in 0..=MAX_REDIRECTS {
        let f = fetch::get(agent, at.as_str(), config.max_body_bytes, &config.http_headers)?;
        match f.status {
            200..=299 => {
                if let Some(e) = f.body_error {
                    return Err(e);
                }
                return Ok(String::from_utf8_lossy(&f.body[..f.body.len().min(MAX_BYTES)]).into_owned());
            }
            300..=399 => {
                let to = f.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("location")).and_then(|(_, v)| at.join(v).ok());
                at = to.filter(|u| matches!(u.scheme(), "http" | "https")).ok_or("it redirects nowhere")?;
            }
            n => return Err(format!("it answered {n}")),
        }
    }
    Err("it redirects too often".into())
}

/// [`download`] on a thread of its own; the answer arrives on the channel.
pub fn download_in_background(config: CrawlConfig, origin: String) -> mpsc::Receiver<Result<String, String>> {
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = send.send(download(&fetch::agent(&config), &origin, &config));
    });
    receive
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
    fn only_the_group_for_the_agent_counts() {
        let body = "User-agent: Googlebot\nDisallow: /google\n\nUser-agent: Bing\nUser-agent: Other\nDisallow: /both\n\nUser-agent: *\nDisallow /all\n";
        let blocked = |agent: &str| {
            let r = Robots::parse(body, agent);
            ["/google", "/both", "/all"].into_iter().filter(|p| !r.allowed(p)).collect::<Vec<_>>()
        };
        assert_eq!(blocked("other"), ["/both"]);
        assert_eq!(blocked("OtherBot"), ["/all"], "part of a name isn't the name, and a missing colon is forgiven");
        assert_eq!(blocked(crawlcraft_core::config::ROBOTS_AGENT), ["/google"]);
    }

    #[test]
    fn the_verdict_names_the_line() {
        let r = Robots::parse("# ours\nUser-agent: *\nDisallow: /a # why\nAllow: /a\nDisallow: /b\n", "x");
        assert_eq!(r.verdict("/b/c"), Verdict { allowed: false, line: Some((5, "Disallow: /b".into())) });
        assert_eq!(r.verdict("/a"), Verdict { allowed: true, line: Some((4, "Allow: /a".into())) }, "Allow wins a tie");
        assert_eq!(r.verdict("/c").line, None);
    }

    #[test]
    fn escapes_match_however_they_are_written() {
        let r = Robots::parse("User-agent: *\nDisallow: /%7euser/\nDisallow: /caf%c3%a9\n", "crawlcraft");
        assert!(!r.allowed("/~user/page"), "an escaped unreserved character matches the plain one");
        assert!(!r.allowed("/caf%C3%A9"), "hex case doesn't matter");
        assert!(r.allowed("/caf%2Fe"), "a different character still differs");
    }
}
