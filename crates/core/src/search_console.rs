//! Google Search Console: which of the site's search results are asked for, and the numbers that
//! come back for a page.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::PageRecord;
use crate::google::{Matching, Numbers, Period, short, without_scheme};
use crate::json::Field;
use crate::url_inspection::InspectionConfig;

/// The most rows Search Console gives in one answer.
pub const PAGE_ROWS: u32 = 25_000;

/// The kind of device a search was made on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Device {
    #[default]
    All,
    Desktop,
    Mobile,
    Tablet,
}

impl Device {
    pub const ALL: [Device; 4] = [Device::All, Device::Desktop, Device::Mobile, Device::Tablet];

    pub fn label(self) -> &'static str {
        match self {
            Device::All => "All",
            Device::Desktop => "Desktop",
            Device::Mobile => "Mobile",
            Device::Tablet => "Tablet",
        }
    }

    /// Google's name for it; none for every device.
    fn id(self) -> Option<&'static str> {
        match self {
            Device::All => None,
            Device::Desktop => Some("DESKTOP"),
            Device::Mobile => Some("MOBILE"),
            Device::Tablet => Some("TABLET"),
        }
    }
}

/// Where in Google the results were shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Results {
    Discover,
    GoogleNews,
    News,
    Image,
    Video,
    #[default]
    Web,
}

impl Results {
    pub const ALL: [Results; 6] = [Results::Discover, Results::GoogleNews, Results::News, Results::Image, Results::Video, Results::Web];

    pub fn label(self) -> &'static str {
        match self {
            Results::Discover => "Discover",
            Results::GoogleNews => "Google News",
            Results::News => "News",
            Results::Image => "Image",
            Results::Video => "Video",
            Results::Web => "Web",
        }
    }

    /// Whether Google says what was searched for. Discover and Google News show results without a search.
    pub fn searched(self) -> bool {
        !matches!(self, Results::Discover | Results::GoogleNews)
    }

    fn id(self) -> &'static str {
        match self {
            Results::Discover => "discover",
            Results::GoogleNews => "googleNews",
            Results::News => "news",
            Results::Image => "image",
            Results::Video => "video",
            Results::Web => "web",
        }
    }
}

/// How the searched words are compared with the filter's text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum QueryFilter {
    #[default]
    Nothing,
    Contains,
    NotContains,
    Equals,
    NotEquals,
    Matches,
    NotMatches,
}

impl QueryFilter {
    pub const ALL: [QueryFilter; 7] = [
        QueryFilter::Nothing,
        QueryFilter::Contains,
        QueryFilter::NotContains,
        QueryFilter::Equals,
        QueryFilter::NotEquals,
        QueryFilter::Matches,
        QueryFilter::NotMatches,
    ];

    pub fn label(self) -> &'static str {
        match self {
            QueryFilter::Nothing => "None",
            QueryFilter::Contains => "Contains",
            QueryFilter::NotContains => "Doesn't Contain",
            QueryFilter::Equals => "Equals",
            QueryFilter::NotEquals => "Not Equals",
            QueryFilter::Matches => "Including Regex",
            QueryFilter::NotMatches => "Excluding Regex",
        }
    }

    fn id(self) -> Option<&'static str> {
        Some(match self {
            QueryFilter::Nothing => return None,
            QueryFilter::Contains => "contains",
            QueryFilter::NotContains => "notContains",
            QueryFilter::Equals => "equals",
            QueryFilter::NotEquals => "notEquals",
            QueryFilter::Matches => "includingRegex",
            QueryFilter::NotMatches => "excludingRegex",
        })
    }
}

/// A country by its ISO 3166 codes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Country {
    /// The three letters Google Search Console knows it by.
    pub three: &'static str,
    /// The two letters other APIs use.
    pub two: &'static str,
    /// Its English name.
    pub name: &'static str,
}

/// Every country.
pub fn countries() -> impl Iterator<Item = Country> {
    include_str!("../data/countries.txt").lines().filter(|l| !l.starts_with('#')).filter_map(|l| {
        let mut parts = l.split('\t');
        Some(Country { three: parts.next()?, two: parts.next()?, name: parts.next()? })
    })
}

/// Configuration › API Access › Google Search Console.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchConsoleConfig {
    pub enabled: bool,
    /// The property the numbers come from, by Google's name for it: an address the property's
    /// begin with, or "sc-domain:" and a domain.
    pub property: String,
    #[serde(flatten)]
    pub period: Period,
    pub device: Device,
    /// Three letters; empty for every country.
    pub country: String,
    pub results: Results,
    pub query: QueryFilter,
    pub query_text: String,
    #[serde(flatten)]
    pub matching: Matching,
    pub inspection: InspectionConfig,
}

impl SearchConsoleConfig {
    /// What to send for `rows` rows from the one numbered `from`, of every page or of one.
    pub fn body(&self, days: (NaiveDate, NaiveDate), only: Option<&str>, from: u32, rows: u32) -> Value {
        self.body_by(&["page"], days, only, from, rows)
    }

    /// The same, with a row for each different `dimensions`.
    pub fn body_by(&self, dimensions: &[&str], days: (NaiveDate, NaiveDate), only: Option<&str>, from: u32, rows: u32) -> Value {
        let mut filters = Vec::new();
        let mut filter = |dimension: &str, operator: &str, text: &str| {
            filters.push(json!({"dimension": dimension, "operator": operator, "expression": text}));
        };
        if let Some(device) = self.device.id() {
            filter("device", "equals", device);
        }
        if !self.country.is_empty() {
            filter("country", "equals", &self.country);
        }
        if let Some(operator) = self.query.id().filter(|_| !self.query_text.is_empty()) {
            filter("query", operator, &self.query_text);
        }
        if let Some(page) = only {
            filter("page", "includingRegex", &self.spellings(page));
        }
        let mut body = json!({
            "startDate": days.0.to_string(),
            "endDate": days.1.to_string(),
            "dimensions": dimensions,
            "type": self.results.id(),
            "rowLimit": rows,
            "startRow": from,
        });
        if let Some(all) = body.as_object_mut().filter(|_| !filters.is_empty()) {
            all.insert("dimensionFilterGroups".into(), json!([{"filters": filters}]));
        }
        body
    }

    /// A pattern for every way to write `page` that counts as the same.
    fn spellings(&self, page: &str) -> String {
        let (case, slash) = (if self.matching.any_case { "(?i)" } else { "" }, if self.matching.any_slash { "/?" } else { "" });
        let page = if self.matching.any_slash { short(page) } else { page };
        format!("{case}^{}{slash}$", regex::escape(page))
    }
}

/// How a page did in Google's results.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchNumbers {
    pub clicks: Option<u64>,
    pub impressions: Option<u64>,
    /// The part of the impressions that were clicked, 0 to 1.
    pub ctr: Option<f64>,
    /// Its average place in the results. Discover and Google News have none.
    pub position: Option<f64>,
}

impl Numbers for SearchNumbers {
    const SCHEME: bool = true;

    fn fill(&mut self, more: SearchNumbers) {
        // A row has all a page can have, so there is nothing to add to one.
        if *self == SearchNumbers::default() {
            *self = more;
        }
    }

    fn place(r: &mut PageRecord) -> &mut Option<Box<SearchNumbers>> {
        &mut r.search
    }
}

/// One of the numbers, as a column.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Measure {
    Clicks,
    Impressions,
    Ctr,
    Position,
}

impl Measure {
    pub const ALL: [Measure; 4] = [Measure::Clicks, Measure::Impressions, Measure::Ctr, Measure::Position];

    pub fn heading(self) -> &'static str {
        match self {
            Measure::Clicks => "Clicks",
            Measure::Impressions => "Impressions",
            Measure::Ctr => "CTR",
            Measure::Position => "Position",
        }
    }

    pub fn text(self, n: &SearchNumbers) -> String {
        match self {
            Measure::Clicks => n.clicks.map(|n| n.to_string()),
            Measure::Impressions => n.impressions.map(|n| n.to_string()),
            Measure::Ctr => n.ctr.map(|n| format!("{n:.4}")),
            Measure::Position => n.position.map(|n| format!("{n:.2}")),
        }
        .unwrap_or_default()
    }
}

/// A whole number, which Google writes as a decimal.
pub(crate) fn number(v: &Value) -> Option<u64> {
    v.as_f64().filter(|n| *n >= 0.0).map(|n| n.round() as u64)
}

/// The pages of one answer with their numbers, and how many rows it had.
pub fn read(answer: &Value) -> (Vec<(String, SearchNumbers)>, u32) {
    let rows = answer.field("rows").as_array().map(Vec::as_slice).unwrap_or_default();
    let one = |row: &Value| {
        let page = row.field("keys").as_array()?.first()?.as_str()?;
        // Discover shows some sites' apps too, by their own kind of address.
        (without_scheme(page) != page).then(|| {
            let numbers = SearchNumbers {
                clicks: number(row.field("clicks")),
                impressions: number(row.field("impressions")),
                ctr: row.field("ctr").as_f64(),
                position: row.field("position").as_f64(),
            };
            (page.to_string(), numbers)
        })
    };
    (rows.iter().filter_map(one).collect(), rows.len() as u32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::google::Known;

    fn days() -> (NaiveDate, NaiveDate) {
        ("2026-11-20".parse().unwrap(), "2026-12-19".parse().unwrap())
    }

    #[test]
    fn a_request_names_only_the_filters_in_use() {
        let mut c = SearchConsoleConfig::default();
        assert_eq!(
            c.body(days(), None, 25_000, 10),
            json!({"startDate": "2026-11-20", "endDate": "2026-12-19", "dimensions": ["page"], "type": "web", "rowLimit": 10, "startRow": 25_000})
        );
        (c.device, c.country, c.results) = (Device::Mobile, "tur".into(), Results::GoogleNews);
        c.query = QueryFilter::NotMatches;
        let filters = |c: &SearchConsoleConfig, only| c.body(days(), only, 0, 10)["dimensionFilterGroups"][0]["filters"].clone();
        assert_eq!(filters(&c, None).as_array().unwrap().len(), 2, "a query filter without a text is none");
        c.query_text = "shoe|boot".into();
        let all = filters(&c, Some("https://a.test/a+b/"));
        assert_eq!(all[0], json!({"dimension": "device", "operator": "equals", "expression": "MOBILE"}));
        assert_eq!(all[1]["expression"], "tur");
        assert_eq!(all[2], json!({"dimension": "query", "operator": "excludingRegex", "expression": "shoe|boot"}));
        assert_eq!(all[3], json!({"dimension": "page", "operator": "includingRegex", "expression": r"^https://a\.test/a\+b/?$"}));
        (c.matching.any_slash, c.matching.any_case) = (false, true);
        assert_eq!(filters(&c, Some("https://a.test/a/"))[3]["expression"], r"(?i)^https://a\.test/a/$");
    }

    #[test]
    fn rows_belong_to_pages_with_the_same_scheme() {
        let answer = json!({"rows": [
            {"keys": ["https://a.test/shoes/"], "clicks": 3.0, "impressions": 40.0, "ctr": 0.075, "position": 4.256},
            {"keys": ["https://a.test/shoes"], "clicks": 1.0, "impressions": 2.0, "ctr": 0.5, "position": 1.0},
            {"keys": ["https://a.test/news"], "clicks": 0.0, "impressions": 7.0, "ctr": 0.0},
            {"keys": ["android-app://com.a/x"], "clicks": 1.0},
        ]});
        let (rows, came) = read(&answer);
        assert_eq!((rows.len(), came), (3, 4));
        let mut k = Known::new(&Matching::default());
        assert_eq!(k.take(rows), ["https://a.test/shoes/", "https://a.test/news"]);
        let shoes = k.of("https://a.test/shoes").unwrap();
        assert_eq!(Measure::ALL.map(|m| m.text(shoes)), ["3", "40", "0.0750", "4.26"], "the most clicked row stays");
        let news = k.of("https://a.test/news/").unwrap();
        assert_eq!(Measure::ALL.map(|m| m.text(news)), ["0", "7", "0.0000", ""]);
        assert!(k.of("http://a.test/shoes").is_none());
        assert_eq!(read(&json!({})), (Vec::new(), 0));
    }

    #[test]
    fn every_country_has_three_letters() {
        assert_eq!(countries().count(), 249);
        let lower = |id: &str, n: usize| id.len() == n && id.bytes().all(|b| b.is_ascii_lowercase());
        assert!(countries().all(|c| lower(c.three, 3) && lower(c.two, 2) && !c.name.is_empty()));
    }
}
