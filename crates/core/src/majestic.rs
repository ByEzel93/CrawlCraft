//! Majestic's link metrics about crawled pages, for the Link Metrics tab. Each metric is asked at a
//! level: the page itself, the page whatever its scheme, its subdomain or its whole domain.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::json::Field;

/// What a page is asked about as.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Exact,
    /// The address without its scheme, so its HTTP and HTTPS links count together.
    Both,
    Subdomain,
    Domain,
}

impl Level {
    pub const ALL: [Level; 4] = [Level::Exact, Level::Both, Level::Subdomain, Level::Domain];

    pub fn label(self) -> &'static str {
        match self {
            Level::Exact => "URL (Exact URL)",
            Level::Both => "URL (HTTP + HTTPS URL)",
            Level::Subdomain => "Subdomain",
            Level::Domain => "Domain",
        }
    }

    /// What Majestic is asked about for `page`; none when it has no host.
    pub fn item(self, page: &str) -> Option<String> {
        let u = url::Url::parse(page).ok()?;
        let host = u.host_str()?.to_string();
        Some(match self {
            Level::Exact => page.to_string(),
            Level::Both => page.split_once("://").map_or(page, |(_, rest)| rest).to_string(),
            Level::Subdomain => host,
            // An address by number has no domain around it.
            Level::Domain if !matches!(u.host(), Some(url::Host::Domain(_))) => host,
            Level::Domain => psl::domain_str(&host).unwrap_or(&host).to_string(),
        })
    }

    /// Whether every page of a site shares one answer, so it is asked once.
    pub fn shared(self) -> bool {
        matches!(self, Level::Subdomain | Level::Domain)
    }
}

/// A metric Majestic has for an address.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Metric {
    ExternalBacklinks,
    ReferringDomains,
    TrustFlow,
    CitationFlow,
    ReferringIps,
    ReferringSubnets,
    IndexedUrls,
    ExternalBacklinksEdu,
    ExternalBacklinksGov,
    ReferringDomainsEdu,
    ReferringDomainsGov,
    TrustFlowTopics,
    AnchorText,
    Topics,
}

impl Metric {
    pub const ALL: [Metric; 14] = [
        Metric::ExternalBacklinks,
        Metric::ReferringDomains,
        Metric::TrustFlow,
        Metric::CitationFlow,
        Metric::ReferringIps,
        Metric::ReferringSubnets,
        Metric::IndexedUrls,
        Metric::ExternalBacklinksEdu,
        Metric::ExternalBacklinksGov,
        Metric::ReferringDomainsEdu,
        Metric::ReferringDomainsGov,
        Metric::TrustFlowTopics,
        Metric::AnchorText,
        Metric::Topics,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Metric::ExternalBacklinks => "External Backlinks",
            Metric::ReferringDomains => "Referring Domains",
            Metric::TrustFlow => "Trust Flow",
            Metric::CitationFlow => "Citation Flow",
            Metric::ReferringIps => "Referring IPs",
            Metric::ReferringSubnets => "Referring Subnets",
            Metric::IndexedUrls => "Indexed URLs",
            Metric::ExternalBacklinksEdu => "External Backlinks EDU",
            Metric::ExternalBacklinksGov => "External Backlinks GOV",
            Metric::ReferringDomainsEdu => "Referring Domains EDU",
            Metric::ReferringDomainsGov => "Referring Domains GOV",
            Metric::TrustFlowTopics => "Trust Flow Topics",
            Metric::AnchorText => "Anchor Text",
            Metric::Topics => "Topics",
        }
    }

    /// Its name in Majestic's answers.
    fn field(self) -> &'static str {
        match self {
            Metric::ExternalBacklinks => "ExtBackLinks",
            Metric::ReferringDomains => "RefDomains",
            Metric::TrustFlow => "TrustFlow",
            Metric::CitationFlow => "CitationFlow",
            Metric::ReferringIps => "RefIPs",
            Metric::ReferringSubnets => "RefSubNets",
            Metric::IndexedUrls => "IndexedURLs",
            Metric::ExternalBacklinksEdu => "ExtBackLinksEDU",
            Metric::ExternalBacklinksGov => "ExtBackLinksGOV",
            Metric::ReferringDomainsEdu => "RefDomainsEDU",
            Metric::ReferringDomainsGov => "RefDomainsGOV",
            Metric::TrustFlowTopics | Metric::AnchorText | Metric::Topics => "",
        }
    }

    /// Asked of the index (GetIndexItemInfo), as opposed to an analysis of its own.
    pub fn of_index(self) -> bool {
        !matches!(self, Metric::AnchorText | Metric::Topics)
    }
}

/// A metric at a level: what the settings choose and the table shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Group {
    pub level: Level,
    pub metric: Metric,
}

impl Group {
    /// Every one there is, in the settings' order. The address whatever its scheme has no topics or anchors.
    pub fn all() -> impl Iterator<Item = Group> {
        Level::ALL.into_iter().flat_map(|level| {
            Metric::ALL
                .into_iter()
                .filter(move |m| level != Level::Both || m.of_index() && *m != Metric::TrustFlowTopics)
                .map(move |metric| Group { level, metric })
        })
    }
}

/// Whether Majestic counts links that are gone (the last five years) or only those it found lately.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Historic,
    #[default]
    Fresh,
}

impl Source {
    pub const ALL: [Source; 2] = [Source::Historic, Source::Fresh];

    pub fn label(self) -> &'static str {
        match self {
            Source::Historic => "Historic",
            Source::Fresh => "Fresh",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Source::Historic => "historic",
            Source::Fresh => "fresh",
        }
    }
}

/// Configuration › API Access › Majestic.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MajesticConfig {
    pub enabled: bool,
    pub source: Source,
    /// Kept in the order of [`Group::all`].
    pub metrics: Vec<Group>,
}

impl Default for MajesticConfig {
    fn default() -> Self {
        let exact = |metric| Group { level: Level::Exact, metric };
        MajesticConfig {
            enabled: false,
            source: Source::default(),
            metrics: [Metric::ExternalBacklinks, Metric::ReferringDomains, Metric::TrustFlow, Metric::CitationFlow].map(exact).into(),
        }
    }
}

impl MajesticConfig {
    /// The levels a page is asked about at, each with whether the index, anchors and topics are wanted.
    pub fn levels(&self) -> Vec<(Level, Wanted)> {
        Level::ALL
            .into_iter()
            .filter_map(|level| {
                let has = |f: fn(Metric) -> bool| self.metrics.iter().any(|g| g.level == level && f(g.metric));
                let w = Wanted { index: has(Metric::of_index), anchors: has(|m| m == Metric::AnchorText), topics: has(|m| m == Metric::Topics) };
                (w.index || w.anchors || w.topics).then_some((level, w))
            })
            .collect()
    }

    /// Requests a page takes: the fewest, when every page shares its subdomain and domain, and the most.
    pub fn cost(&self) -> [(usize, usize); 2] {
        let (mut index, mut analyses) = ((0, 0), (0, 0));
        for (level, w) in self.levels() {
            let own = usize::from(!level.shared());
            index = (index.0 + own * usize::from(w.index), index.1 + usize::from(w.index));
            let n = usize::from(w.anchors) + usize::from(w.topics);
            analyses = (analyses.0 + own * n, analyses.1 + n);
        }
        [index, analyses]
    }
}

/// Which of Majestic's requests a level takes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Wanted {
    pub index: bool,
    pub anchors: bool,
    pub topics: bool,
}

/// How many anchors, topics and Trust Flow topics are shown.
pub const ANCHORS: u8 = 10;
pub const TOPICS: u8 = 5;
pub const TRUST_TOPICS: u8 = 5;

/// A topic of the pages linking to an address.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Topic {
    pub name: String,
    pub links: i64,
    pub trust_flow: i64,
    pub links_from_ref_domains: i64,
    pub ref_domains: i64,
    pub pages: i64,
}

/// What Majestic knows about one address.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Found {
    /// By Majestic's names for them.
    pub numbers: std::collections::BTreeMap<String, i64>,
    pub trust_topics: Vec<(String, i64)>,
    /// Each with how many domains link with it.
    pub anchors: Vec<(String, i64)>,
    pub topics: Vec<Topic>,
}

fn number(v: &Value) -> Option<i64> {
    v.as_i64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
}

fn rows<'a>(answer: &'a Value, table: &str) -> impl Iterator<Item = &'a Value> {
    answer.field("DataTables").field(table).field("Data").as_array().into_iter().flatten()
}

/// Why Majestic didn't answer: its code and words. None when it did.
pub fn trouble(answer: &Value) -> Option<(String, String)> {
    let code = answer.field("Code").as_str().unwrap_or_default();
    (code != "OK").then(|| {
        let says = answer.field("ErrorMessage").as_str().filter(|s| !s.is_empty()).unwrap_or(code);
        (code.to_string(), says.to_string())
    })
}

impl Found {
    /// The items of a GetIndexItemInfo answer, in the order asked; none for one Majestic doesn't know.
    pub fn index(answer: &Value) -> Vec<Option<Found>> {
        rows(answer, "Results")
            .map(|row| {
                let known = row.field("Status").as_str().is_none_or(|s| s.eq_ignore_ascii_case("Found") || s.eq_ignore_ascii_case("MayExist"));
                known.then(|| {
                    let numbers =
                        Metric::ALL.into_iter().filter(|m| !m.field().is_empty()).filter_map(|m| Some((m.field().to_string(), number(row.field(m.field()))?)));
                    let topic = |i: u8| {
                        let name = row.field(format!("TopicalTrustFlow_Topic_{i}")).as_str().filter(|s| !s.is_empty())?;
                        Some((name.to_string(), number(row.field(format!("TopicalTrustFlow_Value_{i}"))).unwrap_or(0)))
                    };
                    Found { numbers: numbers.collect(), trust_topics: (0..TRUST_TOPICS).map_while(topic).collect(), ..Found::default() }
                })
            })
            .collect()
    }

    /// A GetAnchorText answer.
    pub fn anchors(answer: &Value) -> Vec<(String, i64)> {
        rows(answer, "AnchorText")
            .map(|r| (r.field("AnchorText").as_str().unwrap_or_default().to_string(), number(r.field("RefDomains")).unwrap_or(0)))
            .collect()
    }

    /// A GetTopics answer.
    pub fn topics(answer: &Value) -> Vec<Topic> {
        let n = |r: &Value, key: &str| number(r.field(key)).unwrap_or(0);
        rows(answer, "Topics")
            .map(|r| Topic {
                name: r.field("Topic").as_str().unwrap_or_default().to_string(),
                links: n(r, "Links"),
                trust_flow: n(r, "TopicalTrustFlow"),
                links_from_ref_domains: n(r, "LinksFromRefDomains"),
                ref_domains: n(r, "RefDomains"),
                pages: n(r, "Pages"),
            })
            .collect()
    }
}

/// Majestic's answer about a page, at each level it was asked.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Majestic {
    /// Why there is no answer.
    pub failure: Option<String>,
    pub levels: Vec<(Level, Found)>,
}

impl Majestic {
    pub fn failed(why: String) -> Majestic {
        Majestic { failure: Some(why), levels: Vec::new() }
    }

    fn at(&self, level: Level) -> Option<&Found> {
        self.levels.iter().find(|(l, _)| *l == level).map(|(_, f)| f)
    }
}

/// A part of a topic.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TopicPart {
    Name,
    Links,
    TrustFlow,
    LinksFromRefDomains,
    RefDomains,
    Pages,
}

impl TopicPart {
    pub const ALL: [TopicPart; 6] =
        [TopicPart::Name, TopicPart::Links, TopicPart::TrustFlow, TopicPart::LinksFromRefDomains, TopicPart::RefDomains, TopicPart::Pages];

    fn label(self) -> &'static str {
        match self {
            TopicPart::Name => "Topic",
            TopicPart::Links => "Links",
            TopicPart::TrustFlow => "Trust Flow",
            TopicPart::LinksFromRefDomains => "Links From Ref Domains",
            TopicPart::RefDomains => "Ref Domains",
            TopicPart::Pages => "Pages",
        }
    }
}

/// A column of the Link Metrics tab from Majestic. Numbered ones count from 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cell {
    Status,
    Number(Level, Metric),
    /// A Trust Flow topic's name, or with `true` its value.
    TrustTopic(Level, u8, bool),
    /// An anchor, or with `true` how many domains link with it.
    Anchor(Level, u8, bool),
    Topic(Level, u8, TopicPart),
}

/// What the table's headings start with.
pub const HEADING: &str = "Majestic ";

impl Cell {
    /// The columns of the chosen metrics, in the settings' order.
    pub fn chosen(metrics: &[Group]) -> Vec<Cell> {
        let mut v = vec![Cell::Status];
        for g in Group::all().filter(|g| metrics.contains(g)) {
            let l = g.level;
            match g.metric {
                Metric::TrustFlowTopics => v.extend((0..TRUST_TOPICS).flat_map(|i| [false, true].map(|value| Cell::TrustTopic(l, i, value)))),
                Metric::AnchorText => v.extend((0..ANCHORS).flat_map(|i| [false, true].map(|value| Cell::Anchor(l, i, value)))),
                Metric::Topics => v.extend((0..TOPICS).flat_map(|i| TopicPart::ALL.map(|p| Cell::Topic(l, i, p)))),
                m => v.push(Cell::Number(l, m)),
            }
        }
        v
    }

    /// "Majestic <what> - <level>": the level and the rest are translated apart.
    pub fn heading(self) -> String {
        let (what, level) = match self {
            Cell::Status => return "Majestic Request Status".into(),
            Cell::Number(l, m) => (m.label().to_string(), l),
            Cell::TrustTopic(l, i, false) => (format!("Topical Trust Flow {}", i + 1), l),
            Cell::TrustTopic(l, i, true) => (format!("Topical Trust Flow Value {}", i + 1), l),
            Cell::Anchor(l, i, false) => (format!("Anchor Text {}", i + 1), l),
            Cell::Anchor(l, i, true) => (format!("Ref Domains {}", i + 1), l),
            Cell::Topic(l, i, p) => (format!("Topic - {} {}", p.label(), i + 1), l),
        };
        format!("{HEADING}{what} - {}", level.label())
    }

    pub fn numeric(self) -> bool {
        !matches!(self, Cell::Status | Cell::TrustTopic(_, _, false) | Cell::Anchor(_, _, false) | Cell::Topic(_, _, TopicPart::Name))
    }

    pub fn text(self, m: &Majestic) -> String {
        let level = match self {
            Cell::Status => return m.failure.clone().unwrap_or_else(|| "Success".into()),
            Cell::Number(l, _) | Cell::TrustTopic(l, ..) | Cell::Anchor(l, ..) | Cell::Topic(l, ..) => l,
        };
        let Some(f) = m.at(level) else { return String::new() };
        let nth = |i: u8| usize::from(i);
        match self {
            Cell::Number(_, metric) => f.numbers.get(metric.field()).map(i64::to_string).unwrap_or_default(),
            Cell::TrustTopic(_, i, value) => f.trust_topics.get(nth(i)).map(|(name, n)| if value { n.to_string() } else { name.clone() }).unwrap_or_default(),
            Cell::Anchor(_, i, domains) => f.anchors.get(nth(i)).map(|(text, n)| if domains { n.to_string() } else { text.clone() }).unwrap_or_default(),
            Cell::Topic(_, i, part) => f
                .topics
                .get(nth(i))
                .map(|t| match part {
                    TopicPart::Name => t.name.clone(),
                    TopicPart::Links => t.links.to_string(),
                    TopicPart::TrustFlow => t.trust_flow.to_string(),
                    TopicPart::LinksFromRefDomains => t.links_from_ref_domains.to_string(),
                    TopicPart::RefDomains => t.ref_domains.to_string(),
                    TopicPart::Pages => t.pages.to_string(),
                })
                .unwrap_or_default(),
            Cell::Status => String::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_page_is_asked_about_at_each_level() {
        let page = "https://blog.shop.co.uk/a?b=1";
        let items = Level::ALL.map(|l| l.item(page).unwrap());
        assert_eq!(items, ["https://blog.shop.co.uk/a?b=1", "blog.shop.co.uk/a?b=1", "blog.shop.co.uk", "shop.co.uk"]);
        assert_eq!(Level::Domain.item("http://127.0.0.1:8080/").as_deref(), Some("127.0.0.1"));
        assert_eq!(Group::all().count(), 14 * 3 + 11);
        let c = MajesticConfig::default();
        assert_eq!(c.levels(), vec![(Level::Exact, Wanted { index: true, anchors: false, topics: false })]);
        let mut more = c.clone();
        more.metrics.extend([Group { level: Level::Domain, metric: Metric::TrustFlow }, Group { level: Level::Domain, metric: Metric::AnchorText }]);
        assert_eq!(more.cost(), [(1, 2), (0, 1)]);
    }

    #[test]
    fn answers_fill_the_columns() {
        let index = json!({"Code": "OK", "DataTables": {"Results": {"Data": [
            {"Item": "a", "Status": "Found", "ExtBackLinks": 120, "RefDomains": "7", "TrustFlow": 21, "TopicalTrustFlow_Topic_0": "Sports", "TopicalTrustFlow_Value_0": 18, "TopicalTrustFlow_Topic_1": ""},
            {"Item": "b", "Status": "NotFound"},
        ]}}});
        let mut found = Found::index(&index);
        assert_eq!(found.len(), 2);
        assert!(found[1].is_none());
        let mut f = found.remove(0).unwrap();
        f.anchors = Found::anchors(&json!({"DataTables": {"AnchorText": {"Data": [{"AnchorText": "shoes", "RefDomains": 4}]}}}));
        f.topics = Found::topics(&json!({"DataTables": {"Topics": {"Data": [{"Topic": "Shopping", "Links": 9, "TopicalTrustFlow": 12, "Pages": 3}]}}}));
        let m = Majestic { failure: None, levels: vec![(Level::Exact, f)] };
        let metrics = [Metric::ExternalBacklinks, Metric::ReferringDomains, Metric::CitationFlow, Metric::TrustFlowTopics, Metric::AnchorText, Metric::Topics]
            .map(|metric| Group { level: Level::Exact, metric });
        let cells = Cell::chosen(&metrics);
        assert_eq!(cells.len(), 1 + 3 + 10 + 20 + 30);
        let texts: Vec<String> = cells.iter().take(9).map(|c| c.text(&m)).collect();
        assert_eq!(texts, ["Success", "120", "7", "", "Sports", "18", "", "", ""]);
        assert_eq!(Cell::Anchor(Level::Exact, 0, false).text(&m), "shoes");
        assert_eq!(Cell::Topic(Level::Exact, 0, TopicPart::TrustFlow).text(&m), "12");
        assert_eq!(Cell::Number(Level::Domain, Metric::TrustFlow).text(&m), "");
        assert_eq!(Cell::Topic(Level::Subdomain, 1, TopicPart::LinksFromRefDomains).heading(), "Majestic Topic - Links From Ref Domains 2 - Subdomain");
        assert_eq!(trouble(&json!({"Code": "InvalidAPIKey", "ErrorMessage": "The key is wrong"})), Some(("InvalidAPIKey".into(), "The key is wrong".into())));
        assert_eq!(trouble(&index), None);
    }
}
