//! How an export's file is named: a pattern whose tokens are filled in when it is written.

/// The default pattern: the report's own name.
pub const DEFAULT: &str = "{report}";

/// The token every pattern for several exports must hold, or they would share a file.
pub const REPORT: &str = "{report}";

/// The tokens a pattern can hold, with what they stand for (in English, for `tr`).
pub const TOKENS: [(&str, &str); 5] =
    [("{date}", "Date"), ("{datetime}", "Date and Time"), ("{domain}", "Domain"), ("{crawlname}", "Crawl Name"), (REPORT, "Report Name")];

/// What the tokens are filled with.
pub struct NameParts<'a> {
    pub report: &'a str,
    /// The crawl's start address, if there is a crawl.
    pub start: Option<&'a str>,
    pub now: chrono::DateTime<chrono::Local>,
}

impl NameParts<'_> {
    /// What a token, without its braces, stands for; `None` when there is no such token.
    fn value(&self, token: &str) -> Option<String> {
        Some(match token.to_ascii_lowercase().as_str() {
            "date" => self.now.format("%Y-%m-%d").to_string(),
            "datetime" => self.now.format("%Y-%m-%d_%H-%M-%S").to_string(),
            "domain" => self.start.and_then(|s| url::Url::parse(s).ok()).and_then(|u| u.host_str().map(str::to_string)).unwrap_or_default(),
            // `crawl` is what patterns saved by 0.1.7 and before say.
            "crawlname" | "crawl" => self.start.map(crawl_name).unwrap_or_default(),
            "report" => self.report.to_string(),
            _ => return None,
        })
    }
}

/// A crawl's name: its start address with every run of characters other than letters and digits
/// made one "-" ("https-example-com-").
pub fn crawl_name(start: &str) -> String {
    let mut name = String::with_capacity(start.len());
    for c in start.chars() {
        if c.is_alphanumeric() {
            name.push(c);
        } else if !name.ends_with('-') {
            name.push('-');
        }
    }
    name
}

/// What a file system refuses in a name.
fn refused(c: char) -> bool {
    c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
}

fn separator(c: char) -> bool {
    matches!(c, '-' | '_' | '.')
}

/// The file name for an export: the pattern with its tokens filled in, and `ext` (none for a folder).
/// An unknown token stays as written; one with nothing to say takes a separator beside it along.
pub fn file_name(pattern: &str, parts: &NameParts<'_>, ext: &str) -> String {
    let mut rest = if pattern.trim().is_empty() { DEFAULT } else { pattern.trim() };
    let mut name = String::new();
    while let Some(open) = rest.find('{') {
        name.push_str(&rest[..open]);
        rest = &rest[open..];
        let token = rest.find('}').and_then(|close| Some((close, parts.value(&rest[1..close])?)));
        let Some((close, value)) = token else {
            name.push('{');
            rest = &rest[1..];
            continue;
        };
        rest = &rest[close + 1..];
        // A dot in a value would read as the start of an extension.
        name.extend(value.trim().chars().map(|c| if c == '.' { '_' } else { c }));
        if !value.trim().is_empty() {
            continue;
        }
        if name.ends_with(separator) {
            name.pop();
        } else if name.is_empty() {
            rest = rest.strip_prefix(separator).unwrap_or(rest);
        }
    }
    name.push_str(rest);
    let name: String = name.chars().map(|c| if refused(c) { '_' } else { c }).collect();
    let name = if name.trim().is_empty() { parts.report.to_string() } else { name };
    if ext.is_empty() { name } else { format!("{name}.{ext}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(pattern: &str, start: Option<&str>) -> String {
        file_name(pattern, &NameParts { report: "internal_all", start, now: chrono::Local::now() }, "csv")
    }

    #[test]
    fn tokens_are_filled_and_the_report_is_the_default() {
        let start = Some("https://www.example.com/blog/");
        assert_eq!(named("{domain}_{report}", start), "www_example_com_internal_all.csv");
        assert_eq!(named("{CrawlName}{report}", start), "https-www-example-com-blog-internal_all.csv");
        assert_eq!(named("{crawl}{report}", start), named("{crawlname}{report}", start), "the token's old name still works");
        assert_eq!(named(" ", start), "internal_all.csv");
        assert!(!named("{date} {datetime}", start).contains('{'));
    }

    #[test]
    fn an_unknown_token_stays_and_an_empty_one_takes_a_separator_along() {
        assert_eq!(named("{what}_{report}", None), "{what}_internal_all.csv");
        assert_eq!(named("{domain}_{report}", None), "internal_all.csv");
        assert_eq!(named("{report}_{domain}", None), "internal_all.csv");
        assert_eq!(named("a/b:{report", None), "a_b_{report.csv");
        assert_eq!(named("{domain}", None), "internal_all.csv", "never an empty name");
    }
}
