//! Search Console's URL Inspection: what Google's index holds about a page.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::json::Field;

const PASS: &str = "PASS";
const FAIL: &str = "FAIL";
const UNKNOWN: &str = "N/A";
const ON_GOOGLE: &str = "URL is on Google";
const NOT_ON_GOOGLE: &str = "URL is not on Google";
const WITH_ISSUES: &str = "URL is on Google, but has issues";
/// What a property that covers a whole domain is called by.
pub const DOMAIN: &str = "sc-domain:";

/// Configuration › API Access › Google Search Console › URL Inspection.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct InspectionConfig {
    pub enabled: bool,
    /// Leaves out pages that can't be indexed, to spare the day's allowance.
    pub skip_non_indexable: bool,
    /// Shares the requests among the site's properties, each of which has an allowance.
    pub many_properties: bool,
}

/// What Google found of one rich result, such as a breadcrumb list.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RichKind {
    pub name: String,
    pub items: Vec<RichItem>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RichItem {
    pub name: String,
    pub issues: Vec<RichIssue>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RichIssue {
    pub text: String,
    /// "ERROR" or "WARNING".
    pub severity: String,
}

impl RichIssue {
    pub fn level(&self) -> &'static str {
        match self.severity.as_str() {
            "ERROR" => "Error",
            "WARNING" => "Warning",
            _ => "Unknown",
        }
    }
}

impl RichKind {
    fn has(&self, severity: &str) -> bool {
        self.items.iter().flat_map(|i| &i.issues).any(|i| i.severity == severity)
    }
}

/// Google's answer about a page, its values by Google's names.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Inspection {
    /// Why there is no answer.
    pub failure: Option<String>,
    /// The page's report in Search Console.
    pub link: String,
    verdict: String,
    coverage: String,
    robots: String,
    indexing: String,
    fetch: String,
    agent: String,
    crawled: String,
    /// Whole days between that crawl and the answer.
    days: Option<i64>,
    own_canonical: String,
    google_canonical: String,
    pub sitemaps: Vec<String>,
    pub referring: Vec<String>,
    mobile: String,
    mobile_issues: Vec<String>,
    amp: String,
    amp_issues: Vec<String>,
    rich: String,
    pub kinds: Vec<RichKind>,
}

fn text(v: &Value, key: &str) -> String {
    v.field(key).as_str().unwrap_or_default().to_string()
}

fn list<T>(v: &Value, key: &str, one: impl Fn(&Value) -> T) -> Vec<T> {
    v.field(key).as_array().into_iter().flatten().map(one).collect()
}

fn texts(v: &Value, key: &str) -> Vec<String> {
    list(v, key, |v| v.as_str().unwrap_or_default().to_string())
}

impl Inspection {
    pub fn failed(why: String) -> Inspection {
        Inspection { failure: Some(why), ..Inspection::default() }
    }

    /// Reads an answer that came `now`; none when it has no result.
    pub fn read(answer: &Value, now: DateTime<Utc>) -> Option<Inspection> {
        let all = answer.field("inspectionResult");
        let index = all.field("indexStatusResult");
        if !all.is_object() {
            return None;
        }
        let (mobile, amp, rich) = (all.field("mobileUsabilityResult"), all.field("ampResult"), all.field("richResultsResult"));
        let crawled = text(index, "lastCrawlTime");
        let issue = |v: &Value| RichIssue { text: text(v, "issueMessage"), severity: text(v, "severity") };
        let item = |v: &Value| RichItem { name: text(v, "name"), issues: list(v, "issues", issue) };
        Some(Inspection {
            failure: None,
            link: text(all, "inspectionResultLink"),
            verdict: text(index, "verdict"),
            coverage: text(index, "coverageState"),
            robots: text(index, "robotsTxtState"),
            indexing: text(index, "indexingState"),
            fetch: text(index, "pageFetchState"),
            agent: text(index, "crawledAs"),
            days: DateTime::parse_from_rfc3339(&crawled).ok().map(|t| (now - t.to_utc()).num_days()),
            crawled,
            own_canonical: text(index, "userCanonical"),
            google_canonical: text(index, "googleCanonical"),
            sitemaps: texts(index, "sitemap"),
            referring: texts(index, "referringUrls"),
            mobile: text(mobile, "verdict"),
            mobile_issues: list(mobile, "issues", |v| text(v, "issueType")),
            amp: text(amp, "verdict"),
            amp_issues: list(amp, "issues", |v| text(v, "issueMessage")),
            rich: text(rich, "verdict"),
            kinds: list(rich, "detectedItems", |v| RichKind { name: text(v, "richResultType"), items: list(v, "items", item) }),
        })
    }

    pub fn indexed(&self) -> bool {
        self.failure.is_none() && self.verdict == PASS
    }

    pub fn missing(&self) -> bool {
        self.failure.is_none() && self.verdict != PASS
    }

    pub fn with_issues(&self) -> bool {
        self.indexed() && [&self.mobile, &self.amp, &self.rich].iter().any(|v| *v == FAIL)
    }

    /// Google chose another canonical than the page names.
    pub fn other_canonical(&self) -> bool {
        !self.own_canonical.is_empty() && !self.google_canonical.is_empty() && self.own_canonical != self.google_canonical
    }

    pub fn bad_on_mobile(&self) -> bool {
        self.mobile == FAIL
    }

    pub fn bad_amp(&self) -> bool {
        self.amp == FAIL
    }

    pub fn bad_rich_result(&self) -> bool {
        self.rich == FAIL
    }

    /// Whether its rich results, as a whole, are valid.
    pub fn rich_verdict(&self) -> &'static str {
        validity(&self.rich)
    }

    fn kinds_with(&self, severity: &str) -> String {
        names(self.kinds.iter().filter(|k| k.has(severity)))
    }
}

fn names<'a>(kinds: impl Iterator<Item = &'a RichKind>) -> String {
    let mut all: Vec<&str> = Vec::new();
    for k in kinds {
        if !all.contains(&k.name.as_str()) {
            all.push(&k.name);
        }
    }
    all.join(", ")
}

fn validity(verdict: &str) -> &'static str {
    match verdict {
        PASS => "Valid",
        "PARTIAL" | "NEUTRAL" => "Valid with warnings",
        FAIL => "Invalid",
        _ => UNKNOWN,
    }
}

fn mobile_issue(id: &str) -> &'static str {
    match id {
        "USES_INCOMPATIBLE_PLUGINS" => "Uses incompatible plugins",
        "CONFIGURE_VIEWPORT" => "Viewport not set",
        "FIXED_WIDTH_VIEWPORT" => "Viewport not set to device-width",
        "SIZE_CONTENT_TO_VIEWPORT" => "Content wider than screen",
        "USE_LEGIBLE_FONT_SIZES" => "Text too small to read",
        "TAP_TARGETS_TOO_CLOSE" => "Clickable elements too close together",
        _ => "Unknown issue",
    }
}

/// One part of the answer, as a column.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Detail {
    Status,
    Error,
    Summary,
    Coverage,
    LastCrawl,
    Days,
    CrawledAs,
    CrawlAllowed,
    Fetch,
    IndexingAllowed,
    OwnCanonical,
    GoogleCanonical,
    Mobile,
    MobileIssues,
    Amp,
    AmpIssues,
    Rich,
    RichKinds,
    RichErrors,
    RichWarnings,
}

impl Detail {
    pub const ALL: [Detail; 20] = [
        Detail::Status,
        Detail::Error,
        Detail::Summary,
        Detail::Coverage,
        Detail::LastCrawl,
        Detail::Days,
        Detail::CrawledAs,
        Detail::CrawlAllowed,
        Detail::Fetch,
        Detail::IndexingAllowed,
        Detail::OwnCanonical,
        Detail::GoogleCanonical,
        Detail::Mobile,
        Detail::MobileIssues,
        Detail::Amp,
        Detail::AmpIssues,
        Detail::Rich,
        Detail::RichKinds,
        Detail::RichErrors,
        Detail::RichWarnings,
    ];

    pub fn heading(self) -> &'static str {
        match self {
            Detail::Status => "URL Inspection API Status",
            Detail::Error => "URL Inspection API Error",
            Detail::Summary => "Summary",
            Detail::Coverage => "Coverage",
            Detail::LastCrawl => "Last Crawl",
            Detail::Days => "Days Since Last Crawled",
            Detail::CrawledAs => "Crawled As",
            Detail::CrawlAllowed => "Crawl Allowed",
            Detail::Fetch => "Page Fetch",
            Detail::IndexingAllowed => "Indexing Allowed",
            Detail::OwnCanonical => "User-Declared Canonical",
            Detail::GoogleCanonical => "Google-Selected Canonical",
            Detail::Mobile => "Mobile Usability",
            Detail::MobileIssues => "Mobile Usability Issues",
            Detail::Amp => "AMP Results",
            Detail::AmpIssues => "AMP Issues",
            Detail::Rich => "Rich Results",
            Detail::RichKinds => "Rich Results Types",
            Detail::RichErrors => "Rich Results Type Errors",
            Detail::RichWarnings => "Rich Results Type Warnings",
        }
    }

    pub fn width(self) -> f32 {
        match self {
            Detail::Status | Detail::Error | Detail::Days => 100.0,
            Detail::Summary | Detail::Coverage => 200.0,
            Detail::LastCrawl => 150.0,
            Detail::CrawledAs | Detail::CrawlAllowed | Detail::Fetch | Detail::IndexingAllowed | Detail::Mobile | Detail::Amp | Detail::Rich => 120.0,
            Detail::OwnCanonical
            | Detail::GoogleCanonical
            | Detail::MobileIssues
            | Detail::AmpIssues
            | Detail::RichKinds
            | Detail::RichErrors
            | Detail::RichWarnings => 300.0,
        }
    }

    /// Its values are some of a few words, to show in the window's language.
    pub fn fixed(self) -> bool {
        matches!(
            self,
            Detail::Status
                | Detail::Summary
                | Detail::CrawledAs
                | Detail::CrawlAllowed
                | Detail::Fetch
                | Detail::IndexingAllowed
                | Detail::Mobile
                | Detail::MobileIssues
                | Detail::Amp
                | Detail::Rich
        )
    }

    pub fn text(self, i: &Inspection) -> String {
        if let Some(why) = &i.failure {
            return match self {
                Detail::Status => "Error".into(),
                Detail::Error => why.clone(),
                _ => String::new(),
            };
        }
        let known = |v: &str| if v.is_empty() { UNKNOWN.to_string() } else { v.to_string() };
        match self {
            Detail::Status => "Success".into(),
            Detail::Error => String::new(),
            Detail::Summary if i.with_issues() => WITH_ISSUES.into(),
            Detail::Summary if i.indexed() => ON_GOOGLE.into(),
            Detail::Summary => NOT_ON_GOOGLE.into(),
            Detail::Coverage => known(&i.coverage),
            Detail::LastCrawl => known(&i.crawled),
            Detail::Days => i.days.map_or_else(|| UNKNOWN.into(), |n| n.to_string()),
            Detail::CrawledAs => match i.agent.as_str() {
                "DESKTOP" => "Desktop user-agent",
                "MOBILE" => "Mobile user-agent",
                _ => "Unknown user-agent",
            }
            .into(),
            Detail::CrawlAllowed => match i.robots.as_str() {
                "ALLOWED" => "Yes",
                "DISALLOWED" => "No",
                _ => UNKNOWN,
            }
            .into(),
            Detail::Fetch => match i.fetch.as_str() {
                "SUCCESSFUL" => "Successful",
                "SOFT_404" => "Soft 404",
                "BLOCKED_ROBOTS_TXT" => "Blocked by robots.txt",
                "NOT_FOUND" => "Not found (404)",
                "ACCESS_DENIED" => "Unauthorized (401)",
                "SERVER_ERROR" => "Server error (5xx)",
                "REDIRECT_ERROR" => "Redirect error",
                "ACCESS_FORBIDDEN" => "Forbidden (403)",
                "BLOCKED_4XX" => "Another client error (4xx)",
                "INTERNAL_CRAWL_ERROR" => "Internal error",
                "INVALID_URL" => "Invalid URL",
                _ => "Unknown",
            }
            .into(),
            Detail::IndexingAllowed => match i.indexing.as_str() {
                "INDEXING_ALLOWED" => "Yes",
                "BLOCKED_BY_META_TAG" => "No: noindex in a robots meta tag",
                "BLOCKED_BY_HTTP_HEADER" => "No: noindex in an X-Robots-Tag header",
                "BLOCKED_BY_ROBOTS_TXT" => "No: blocked by robots.txt",
                _ => UNKNOWN,
            }
            .into(),
            Detail::OwnCanonical => known(&i.own_canonical),
            Detail::GoogleCanonical => known(&i.google_canonical),
            Detail::Mobile => match i.mobile.as_str() {
                PASS => "Page is mobile friendly",
                "PARTIAL" | "NEUTRAL" | FAIL => "Page is not mobile friendly",
                _ => UNKNOWN,
            }
            .into(),
            Detail::MobileIssues => i.mobile_issues.iter().map(|id| mobile_issue(id)).collect::<Vec<_>>().join(", "),
            Detail::Amp => validity(&i.amp).into(),
            Detail::AmpIssues => i.amp_issues.join(", "),
            Detail::Rich => i.rich_verdict().into(),
            Detail::RichKinds => names(i.kinds.iter()),
            Detail::RichErrors => i.kinds_with("ERROR"),
            Detail::RichWarnings => i.kinds_with("WARNING"),
        }
    }
}

/// The host a property or an address is about, with its port.
fn host(of: &str) -> String {
    let Some(domain) = of.strip_prefix(DOMAIN) else {
        return url::Url::parse(of).map(|u| u[url::Position::BeforeHost..url::Position::AfterPort].to_string()).unwrap_or_default();
    };
    domain.to_string()
}

/// The properties of `all` about the same site as `chosen`, for sharing requests among.
pub fn related(all: &[String], chosen: &str) -> Vec<String> {
    let bare = |p: &str| {
        let h = host(p);
        h.strip_prefix("www.").map_or(h.clone(), Into::into)
    };
    let same = |p: &str| {
        let (a, b) = if p.starts_with(DOMAIN) || chosen.starts_with(DOMAIN) { (bare(p), bare(chosen)) } else { (host(p), host(chosen)) };
        !a.is_empty() && a == b
    };
    all.iter().filter(|p| same(p)).cloned().collect()
}

/// The one of `properties` that is most about `page`: the one with the longest path that holds it.
/// A domain's property counts as a path of nothing.
pub fn most_specific<'a>(properties: &'a [String], page: &str) -> Option<&'a String> {
    let depth = |p: &String| {
        if let Some(domain) = p.strip_prefix(DOMAIN) {
            let h = host(page);
            return (h == domain || h.strip_suffix(domain).is_some_and(|rest| rest.ends_with('.'))).then_some(0);
        }
        let whole = if p.ends_with('/') { p.clone() } else { format!("{p}/") };
        (page.starts_with(&whole) || page == p).then(|| whole.matches('/').count())
    };
    // Of two that are equal the first one.
    properties.iter().filter_map(|p| Some((depth(p)?, p))).rev().max_by_key(|(n, _)| *n).map(|(_, p)| p)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn now() -> DateTime<Utc> {
        "2026-12-20T08:00:00Z".parse().unwrap()
    }

    fn read(result: Value) -> Inspection {
        Inspection::read(&json!({"inspectionResult": result}), now()).unwrap()
    }

    #[test]
    fn an_answer_is_put_into_words() {
        let i = read(json!({
            "inspectionResultLink": "https://search.google.com/search-console/inspect?x",
            "indexStatusResult": {
                "verdict": "PASS", "coverageState": "Submitted and indexed", "robotsTxtState": "ALLOWED", "indexingState": "INDEXING_ALLOWED",
                "lastCrawlTime": "2026-12-17T09:00:00Z", "pageFetchState": "SUCCESSFUL", "crawledAs": "MOBILE",
                "userCanonical": "https://a.test/", "googleCanonical": "https://a.test/home", "sitemap": ["https://a.test/s.xml"], "referringUrls": ["https://b.test/"],
            },
            "mobileUsabilityResult": {"verdict": "VERDICT_UNSPECIFIED", "issues": [{"issueType": "CONFIGURE_VIEWPORT"}, {"issueType": "TAP_TARGETS_TOO_CLOSE"}]},
            "richResultsResult": {"verdict": "FAIL", "detectedItems": [
                {"richResultType": "Breadcrumbs", "items": [{"name": "Unnamed item"}]},
                {"richResultType": "Product", "items": [{"name": "Shoe", "issues": [{"issueMessage": "Missing price", "severity": "ERROR"}, {"issueMessage": "Missing brand", "severity": "WARNING"}]}]},
            ]},
        }));
        assert_eq!(
            Detail::ALL.map(|d| d.text(&i)),
            [
                "Success",
                "",
                "URL is on Google, but has issues",
                "Submitted and indexed",
                "2026-12-17T09:00:00Z",
                "2",
                "Mobile user-agent",
                "Yes",
                "Successful",
                "Yes",
                "https://a.test/",
                "https://a.test/home",
                "N/A",
                "Viewport not set, Clickable elements too close together",
                "N/A",
                "",
                "Invalid",
                "Breadcrumbs, Product",
                "Product",
                "Product"
            ]
        );
        assert!(i.indexed() && i.with_issues() && i.other_canonical() && i.bad_rich_result() && !i.bad_amp() && !i.bad_on_mobile());
        let back: Inspection = serde_json::from_str(&serde_json::to_string(&i).unwrap()).unwrap();
        assert_eq!(back, i);
    }

    #[test]
    fn a_page_google_does_not_know_has_little_to_say() {
        let i = read(json!({"indexStatusResult": {"verdict": "NEUTRAL", "coverageState": "URL is unknown to Google", "lastCrawlTime": "never"}}));
        assert!(i.missing() && !i.indexed() && !i.with_issues() && !i.other_canonical());
        assert_eq!(
            [Detail::Summary, Detail::Days, Detail::OwnCanonical, Detail::CrawledAs].map(|d| d.text(&i)),
            ["URL is not on Google", "N/A", "N/A", "Unknown user-agent"]
        );
        let failed = Inspection::failed("No".into());
        assert!(!failed.missing() && !failed.indexed());
        assert_eq!([Detail::Status, Detail::Error, Detail::Summary].map(|d| d.text(&failed)), ["Error", "No", ""]);
        assert_eq!(Inspection::read(&json!({}), now()), None);
    }

    #[test]
    fn each_page_goes_to_the_property_closest_to_it() {
        let all = ["sc-domain:a.test", "https://www.a.test/", "https://www.a.test/shop/", "https://blog.a.test/", "https://a.test/"].map(String::from);
        let names = |v: Vec<String>| v.join(" ");
        assert_eq!(names(related(&all, "https://www.a.test/")), "sc-domain:a.test https://www.a.test/ https://www.a.test/shop/");
        assert_eq!(names(related(&all, "sc-domain:a.test")), "sc-domain:a.test https://www.a.test/ https://www.a.test/shop/ https://a.test/");
        let best = |page: &str| most_specific(&all, page).map(String::as_str);
        assert_eq!(best("https://www.a.test/shop/shoes"), Some("https://www.a.test/shop/"));
        assert_eq!(best("https://www.a.test/shopping"), Some("https://www.a.test/"));
        assert_eq!(best("http://www.a.test/shop/"), Some("sc-domain:a.test"));
        assert_eq!(best("https://nota.test/"), None);
    }
}
