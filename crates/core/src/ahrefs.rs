//! Ahrefs' metrics about crawled pages, for the Link Metrics tab. Each is asked at a level: the
//! page, the page whatever its scheme, its folder, its host with its subdomains, or its host alone.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::json::Field;

/// What a page is asked about as.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Exact,
    /// The address over HTTP and HTTPS together.
    Both,
    /// Every address under the page's folder.
    Path,
    /// The host with all its subdomains.
    Subdomains,
    /// The host without its subdomains.
    Domain,
}

impl Level {
    pub const ALL: [Level; 5] = [Level::Exact, Level::Both, Level::Path, Level::Subdomains, Level::Domain];

    /// Its name in the settings.
    pub fn label(self) -> &'static str {
        match self {
            Level::Exact => "URL (Exact URL)",
            Level::Both => "URL (Exact URL http + https)",
            Level::Path => "Path (domain.com/path/*)",
            Level::Subdomains => "*.domain/* (domain with all its subdomains)",
            Level::Domain => "domain/* (domain without subdomains)",
        }
    }

    /// Its name in the table's headings.
    pub fn short(self) -> &'static str {
        match self {
            Level::Exact => "Exact",
            Level::Both => "Exact (http + https)",
            Level::Path => "Path",
            Level::Subdomains => "Subdomains",
            Level::Domain => "Domain",
        }
    }

    /// What Ahrefs is asked about for `page`: the target, its mode and its protocol. None
    /// when it has no host.
    pub fn target(self, page: &str) -> Option<(String, &'static str, &'static str)> {
        let u = url::Url::parse(page).ok()?;
        let host = u.host_str()?.to_string();
        let bare = page.split_once("://").map_or(page, |(_, rest)| rest);
        Some(match self {
            Level::Exact => (page.to_string(), "exact", if u.scheme() == "http" { "http" } else { "https" }),
            Level::Both => (bare.to_string(), "exact", "both"),
            Level::Path => {
                let path = u.path();
                let folder = &path[..path.rfind('/').map_or(0, |i| i + 1)];
                (format!("{}{folder}", &bare[..bare.find('/').unwrap_or(bare.len())]), "prefix", "both")
            }
            Level::Subdomains => (host, "subdomains", "both"),
            Level::Domain => (host, "domain", "both"),
        })
    }

    /// Whether every page of a host shares one answer, so it is asked once.
    pub fn shared(self) -> bool {
        matches!(self, Level::Subdomains | Level::Domain)
    }
}

/// A metric Ahrefs has for a target.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Metric {
    UrlRating,
    DomainRating,
    AhrefsRank,
    Backlinks,
    BacklinksFollow,
    BacklinksInternal,
    BacklinksNofollow,
    BacklinksRedirect,
    ReferringDomains,
    ReferringDomainsFollow,
    ReferringDomainsNofollow,
    OrganicTraffic,
    TopTrafficByCountry,
    OrganicCost,
    OrganicKeywords,
    OrganicKeywords11To20,
    OrganicKeywords21To50,
    OrganicKeywords4To10,
    OrganicKeywords51Plus,
    OrganicKeywordsTop3,
    LinkedDomains,
    LinkedDomainsFollow,
    OutgoingLinks,
    OutgoingLinksFollow,
    PaidAds,
    PaidCost,
    PaidKeywords,
    PaidTraffic,
    ReferringSubnets,
    ReferringIps,
}

impl Metric {
    pub const ALL: [Metric; 30] = [
        Metric::UrlRating,
        Metric::DomainRating,
        Metric::AhrefsRank,
        Metric::Backlinks,
        Metric::BacklinksFollow,
        Metric::BacklinksInternal,
        Metric::BacklinksNofollow,
        Metric::BacklinksRedirect,
        Metric::ReferringDomains,
        Metric::ReferringDomainsFollow,
        Metric::ReferringDomainsNofollow,
        Metric::OrganicTraffic,
        Metric::TopTrafficByCountry,
        Metric::OrganicCost,
        Metric::OrganicKeywords,
        Metric::OrganicKeywords11To20,
        Metric::OrganicKeywords21To50,
        Metric::OrganicKeywords4To10,
        Metric::OrganicKeywords51Plus,
        Metric::OrganicKeywordsTop3,
        Metric::LinkedDomains,
        Metric::LinkedDomainsFollow,
        Metric::OutgoingLinks,
        Metric::OutgoingLinksFollow,
        Metric::PaidAds,
        Metric::PaidCost,
        Metric::PaidKeywords,
        Metric::PaidTraffic,
        Metric::ReferringSubnets,
        Metric::ReferringIps,
    ];

    /// Its name in Ahrefs' answers and its heading.
    fn names(self) -> (&'static str, &'static str) {
        match self {
            Metric::UrlRating => ("url_rating", "URL Rating"),
            Metric::DomainRating => ("domain_rating", "Domain Rating"),
            Metric::AhrefsRank => ("ahrefs_rank", "Ahrefs Rank"),
            Metric::Backlinks => ("backlinks", "Backlinks"),
            Metric::BacklinksFollow => ("backlinks_dofollow", "Backlinks (follow)"),
            Metric::BacklinksInternal => ("backlinks_internal", "Backlinks (internal)"),
            Metric::BacklinksNofollow => ("backlinks_nofollow", "Backlinks (nofollow)"),
            Metric::BacklinksRedirect => ("backlinks_redirect", "Backlinks (redirect)"),
            Metric::ReferringDomains => ("refdomains", "Referring Domains"),
            Metric::ReferringDomainsFollow => ("refdomains_dofollow", "Referring Domains (follow)"),
            Metric::ReferringDomainsNofollow => ("refdomains_nofollow", "Referring Domains (nofollow)"),
            Metric::OrganicTraffic => ("org_traffic", "Organic Traffic"),
            Metric::TopTrafficByCountry => ("org_traffic_top_by_country", "Top Organic Traffic By Country"),
            Metric::OrganicCost => ("org_cost", "Organic Cost"),
            Metric::OrganicKeywords => ("org_keywords", "Organic Keywords"),
            Metric::OrganicKeywords11To20 => ("org_keywords_11_20", "Organic Keywords 11-20"),
            Metric::OrganicKeywords21To50 => ("org_keywords_21_50", "Organic Keywords 21-50"),
            Metric::OrganicKeywords4To10 => ("org_keywords_4_10", "Organic Keywords 4-10"),
            Metric::OrganicKeywords51Plus => ("org_keywords_51_plus", "Organic Keywords 51+"),
            Metric::OrganicKeywordsTop3 => ("org_keywords_1_3", "Organic Keywords Top 3"),
            Metric::LinkedDomains => ("linked_domains", "Linked Domains"),
            Metric::LinkedDomainsFollow => ("linked_domains_dofollow", "Linked Domains (follow)"),
            Metric::OutgoingLinks => ("outgoing_links", "Outgoing Links"),
            Metric::OutgoingLinksFollow => ("outgoing_links_dofollow", "Outgoing Links (follow)"),
            Metric::PaidAds => ("paid_ads", "Paid Ads"),
            Metric::PaidCost => ("paid_cost", "Paid Cost"),
            Metric::PaidKeywords => ("paid_keywords", "Paid Keywords"),
            Metric::PaidTraffic => ("paid_traffic", "Paid Traffic"),
            Metric::ReferringSubnets => ("refips_subnets", "Referring IP Subnets"),
            Metric::ReferringIps => ("refips", "Referring IPs"),
        }
    }

    pub fn field(self) -> &'static str {
        self.names().0
    }

    pub fn label(self) -> &'static str {
        self.names().1
    }

    /// Whether Ahrefs has it at `level`: a URL's rating for addresses, a domain's rating and rank for hosts.
    pub fn at(self, level: Level) -> bool {
        match self {
            Metric::UrlRating => matches!(level, Level::Exact | Level::Both),
            Metric::DomainRating | Metric::AhrefsRank => level.shared(),
            _ => true,
        }
    }
}

/// A metric at a level: what the settings choose and the table shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Group {
    pub level: Level,
    pub metric: Metric,
}

impl Group {
    /// Every one there is, in the settings' order.
    pub fn all() -> impl Iterator<Item = Group> {
        Level::ALL.into_iter().flat_map(|level| Metric::ALL.into_iter().filter(move |m| m.at(level)).map(move |metric| Group { level, metric }))
    }
}

/// How search volumes, and the traffic and value worked out from them, are counted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Volume {
    #[default]
    Monthly,
    Average,
}

impl Volume {
    pub const ALL: [Volume; 2] = [Volume::Monthly, Volume::Average];

    pub fn label(self) -> &'static str {
        match self {
            Volume::Monthly => "Monthly",
            Volume::Average => "Average",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Volume::Monthly => "monthly",
            Volume::Average => "average",
        }
    }
}

/// Configuration › API Access › Ahrefs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AhrefsConfig {
    pub enabled: bool,
    /// Kept in the order of [`Group::all`].
    pub metrics: Vec<Group>,
    /// The two letters of the country the search numbers are of; empty for all.
    pub country: String,
    pub volume: Volume,
}

impl Default for AhrefsConfig {
    fn default() -> Self {
        let both = |metric| Group { level: Level::Both, metric };
        let metrics = [Metric::UrlRating, Metric::Backlinks, Metric::ReferringDomains, Metric::OrganicTraffic, Metric::OrganicCost, Metric::OrganicKeywords];
        AhrefsConfig { enabled: false, metrics: metrics.map(both).into(), country: String::new(), volume: Volume::default() }
    }
}

impl AhrefsConfig {
    /// The levels a page is asked about at.
    pub fn levels(&self) -> Vec<Level> {
        Level::ALL.into_iter().filter(|l| self.metrics.iter().any(|g| g.level == *l)).collect()
    }

    /// The fields asked for.
    pub fn fields(&self) -> Vec<&'static str> {
        Metric::ALL.into_iter().filter(|m| self.metrics.iter().any(|g| g.metric == *m)).map(Metric::field).collect()
    }

    /// Targets a page takes: the fewest, when every page shares its host, and the most.
    pub fn targets(&self) -> (usize, usize) {
        let levels = self.levels();
        (levels.iter().filter(|l| !l.shared()).count(), levels.len())
    }
}

/// What Ahrefs knows about one target, each value as shown.
pub type Found = BTreeMap<String, String>;

/// A row of a batch analysis answer, each field put into words.
pub fn read(row: &Value) -> Found {
    let text = |v: &Value| match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        // The countries with the most traffic: [["us", 120], ...] or [{"country": "us", "traffic": 120}, ...].
        Value::Array(all) => all
            .iter()
            .filter_map(|c| {
                let (country, traffic) = match c {
                    Value::Array(pair) => (pair.first()?, pair.get(1)?),
                    _ => (c.field("country"), c.field("traffic")),
                };
                Some(format!("{} -> {}", country.as_str()?, traffic.as_i64().or_else(|| traffic.as_f64().map(|f| f.round() as i64))?))
            })
            .collect::<Vec<_>>()
            .join(", "),
        _ => String::new(),
    };
    Metric::ALL.into_iter().filter_map(|m| row.get(m.field()).map(|v| (m.field().to_string(), text(v)))).filter(|(_, v)| !v.is_empty()).collect()
}

/// Ahrefs' answer about a page, at each level it was asked.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ahrefs {
    /// Why there is no answer.
    pub failure: Option<String>,
    pub levels: Vec<(Level, Found)>,
}

impl Ahrefs {
    pub fn failed(why: String) -> Ahrefs {
        Ahrefs { failure: Some(why), levels: Vec::new() }
    }
}

/// A column of the Link Metrics tab from Ahrefs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cell {
    Status,
    Value(Level, Metric),
}

/// What the table's headings start with.
pub const HEADING: &str = "Ahrefs ";

impl Cell {
    /// The columns of the chosen metrics, in the settings' order.
    pub fn chosen(metrics: &[Group]) -> Vec<Cell> {
        std::iter::once(Cell::Status).chain(Group::all().filter(|g| metrics.contains(g)).map(|g| Cell::Value(g.level, g.metric))).collect()
    }

    /// "Ahrefs <metric> - <level>": the level and the rest are translated apart.
    pub fn heading(self) -> String {
        match self {
            Cell::Status => "Ahrefs Request Status".into(),
            Cell::Value(l, m) => format!("{HEADING}{} - {}", m.label(), l.short()),
        }
    }

    pub fn numeric(self) -> bool {
        matches!(self, Cell::Value(_, m) if m != Metric::TopTrafficByCountry)
    }

    pub fn text(self, a: &Ahrefs) -> String {
        match self {
            Cell::Status => a.failure.clone().unwrap_or_else(|| "Success".into()),
            Cell::Value(l, m) => a.levels.iter().find(|(x, _)| *x == l).and_then(|(_, f)| f.get(m.field())).cloned().unwrap_or_default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_page_is_asked_about_at_each_level() {
        let page = "http://www.shop.test/men/shoes.html?x=1";
        let targets: Vec<_> = Level::ALL.iter().map(|l| l.target(page).unwrap()).collect();
        assert_eq!(
            targets,
            [
                (page.to_string(), "exact", "http"),
                ("www.shop.test/men/shoes.html?x=1".into(), "exact", "both"),
                ("www.shop.test/men/".into(), "prefix", "both"),
                ("www.shop.test".into(), "subdomains", "both"),
                ("www.shop.test".into(), "domain", "both"),
            ]
        );
        assert_eq!(Group::all().count(), 28 + 28 + 27 + 29 + 29);
        let c = AhrefsConfig::default();
        assert_eq!((c.levels(), c.targets()), (vec![Level::Both], (1, 1)));
        assert_eq!(c.fields(), ["url_rating", "backlinks", "refdomains", "org_traffic", "org_cost", "org_keywords"]);
    }

    #[test]
    fn answers_fill_the_columns() {
        let row = json!({"index": 0, "url_rating": 23.5, "backlinks": 120, "org_traffic_top_by_country": [["us", 90], ["gb", 12.4]], "refdomains": null});
        let a = Ahrefs { failure: None, levels: vec![(Level::Both, read(&row))] };
        let cells = Cell::chosen(&AhrefsConfig::default().metrics);
        assert_eq!(cells.len(), 7);
        assert_eq!(cells.iter().take(4).map(|c| c.text(&a)).collect::<Vec<_>>(), ["Success", "23.5", "120", ""]);
        assert_eq!(Cell::Value(Level::Both, Metric::TopTrafficByCountry).text(&a), "us -> 90, gb -> 12");
        assert_eq!(Cell::Value(Level::Domain, Metric::DomainRating).heading(), "Ahrefs Domain Rating - Domain");
    }
}
