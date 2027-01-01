//! How an export's file is named: a pattern whose tokens are filled in when it is written.

/// The default pattern: the report's own name.
pub const DEFAULT: &str = "{report}";

/// The token every pattern for several exports must hold, or they would share a file.
pub const REPORT: &str = "{report}";

/// The tokens a pattern can hold, with what they stand for (in English, for `tr`).
pub const TOKENS: [(&str, &str); 6] = [
    ("{date}", "Date"),
    ("{datetime}", "Date and Time"),
    ("{domain}", "Domain"),
    ("{crawlname}", "Crawl Name"),
    ("{project}", "Project"),
    (REPORT, "Report Name"),
];

/// What the tokens say about the crawl whose results are written; empty where there is nothing to say.
#[derive(Clone, Debug)]
pub struct CrawlNames {
    /// The start address's host, or the mode when a crawl has no one site (a list).
    pub domain: String,
    /// The name the crawl was given in the library, or one made from its start address.
    pub name: String,
    /// The library project it is in.
    pub project: String,
    /// When the crawl started; now without a crawl.
    pub started: chrono::NaiveDateTime,
}

impl CrawlNames {
    /// For tables about a whole site that come from no crawl; `site` is its address or domain.
    pub fn of_site(site: &str) -> CrawlNames {
        let domain = url::Url::parse(site).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_else(|| site.to_string());
        CrawlNames { domain, name: crawl_name(site), project: String::new(), started: chrono::Local::now().naive_local() }
    }

    /// What a pattern's example line is filled with.
    pub fn example() -> CrawlNames {
        CrawlNames { domain: "example.com".into(), name: "my_crawl".into(), project: "my_project".into(), started: chrono::Local::now().naive_local() }
    }
}

/// What the tokens are filled with.
pub struct NameParts<'a> {
    pub report: &'a str,
    pub crawl: &'a CrawlNames,
}

impl NameParts<'_> {
    /// What a token, without its braces, stands for; `None` when there is no such token.
    fn value(&self, token: &str) -> Option<String> {
        Some(match token.to_ascii_lowercase().as_str() {
            "date" => self.crawl.started.format("%Y-%m-%d").to_string(),
            "datetime" => self.crawl.started.format("%Y-%m-%d_%H-%M-%S").to_string(),
            "domain" => self.crawl.domain.clone(),
            // `crawl` is what patterns saved by 0.1.7 and before say.
            "crawlname" | "crawl" => self.crawl.name.clone(),
            "project" => self.crawl.project.clone(),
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

    fn named(pattern: &str, crawl: &CrawlNames) -> String {
        file_name(pattern, &NameParts { report: "internal_all", crawl }, "csv")
    }

    fn nothing() -> CrawlNames {
        CrawlNames { domain: String::new(), name: String::new(), project: String::new(), ..CrawlNames::example() }
    }

    #[test]
    fn tokens_are_filled_and_the_report_is_the_default() {
        let mut crawl = CrawlNames::example();
        crawl.name = "Shop: spring/summer".into();
        crawl.started = chrono::NaiveDate::from_ymd_opt(2026, 3, 9).and_then(|d| d.and_hms_opt(7, 5, 2)).expect("a date");
        assert_eq!(named("{domain}_{report}", &crawl), "example_com_internal_all.csv");
        assert_eq!(named("{CrawlName}-{report}", &crawl), "Shop_ spring_summer-internal_all.csv");
        assert_eq!(named("{crawl}{report}", &crawl), named("{crawlname}{report}", &crawl), "the token's old name still works");
        assert_eq!(named("{project}_{report}", &crawl), "my_project_internal_all.csv");
        assert_eq!(named("{date} {datetime}", &crawl), "2026-03-09 2026-03-09_07-05-02.csv", "when the crawl started");
        assert_eq!(named(" ", &crawl), "internal_all.csv");
    }

    #[test]
    fn an_unknown_token_stays_and_an_empty_one_takes_a_separator_along() {
        let none = nothing();
        assert_eq!(named("{what}_{report}", &none), "{what}_internal_all.csv");
        assert_eq!(named("{domain}_{report}", &none), "internal_all.csv");
        assert_eq!(named("{report}_{project}", &none), "internal_all.csv");
        assert_eq!(named("a/b:{report", &none), "a_b_{report.csv");
        assert_eq!(named("{domain}", &none), "internal_all.csv", "never an empty name");
    }
}
