//! Moz's metrics about crawled pages, for the Link Metrics tab. Each metric belongs to a level: the
//! page, its subdomain or its root domain. Moz is asked about each level's address apart.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::json::Field;

/// What a metric is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Url,
    Subdomain,
    Domain,
}

impl Level {
    pub const ALL: [Level; 3] = [Level::Url, Level::Subdomain, Level::Domain];

    pub fn label(self) -> &'static str {
        match self {
            Level::Url => "URL (Exact URL http + https)",
            Level::Subdomain => "Subdomain",
            Level::Domain => "Domain",
        }
    }

    /// What Moz is asked about for `page`: the page, its host or its registrable domain.
    pub fn query(self, page: &str) -> Option<String> {
        let level = match self {
            Level::Url => crate::majestic::Level::Exact,
            Level::Subdomain => crate::majestic::Level::Subdomain,
            Level::Domain => crate::majestic::Level::Domain,
        };
        level.item(page)
    }

    /// Whether every page of a host shares one answer, so it is asked once.
    pub fn shared(self) -> bool {
        self != Level::Url
    }
}

/// A metric Moz has, at its level.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Metric {
    Page,
    PageAuthority,
    LastCrawled,
    ExternalPagesToPage,
    FollowExternalPagesToPage,
    NofollowExternalPagesToPage,
    RootDomainsToPage,
    FollowRootDomainsToPage,
    NofollowRootDomainsToPage,
    ExternalPagesToSubdomain,
    FollowExternalPagesToSubdomain,
    NofollowExternalPagesToSubdomain,
    RootDomainsToSubdomain,
    FollowRootDomainsToSubdomain,
    NofollowRootDomainsToSubdomain,
    DomainAuthority,
    LinkPropensity,
    SpamScore,
    BrandAuthority,
    ExternalPagesToRootDomain,
    FollowExternalPagesToRootDomain,
    NofollowExternalPagesToRootDomain,
    RootDomainsToRootDomain,
    FollowRootDomainsToRootDomain,
    NofollowRootDomainsToRootDomain,
}

/// Where a metric's value comes from in Moz's answer.
enum Source {
    Field(&'static str),
    /// A count less its nofollow part.
    Follow(&'static str, &'static str),
}

impl Metric {
    pub const ALL: [Metric; 25] = [
        Metric::Page,
        Metric::PageAuthority,
        Metric::LastCrawled,
        Metric::ExternalPagesToPage,
        Metric::FollowExternalPagesToPage,
        Metric::NofollowExternalPagesToPage,
        Metric::RootDomainsToPage,
        Metric::FollowRootDomainsToPage,
        Metric::NofollowRootDomainsToPage,
        Metric::ExternalPagesToSubdomain,
        Metric::FollowExternalPagesToSubdomain,
        Metric::NofollowExternalPagesToSubdomain,
        Metric::RootDomainsToSubdomain,
        Metric::FollowRootDomainsToSubdomain,
        Metric::NofollowRootDomainsToSubdomain,
        Metric::DomainAuthority,
        Metric::LinkPropensity,
        Metric::SpamScore,
        Metric::BrandAuthority,
        Metric::ExternalPagesToRootDomain,
        Metric::FollowExternalPagesToRootDomain,
        Metric::NofollowExternalPagesToRootDomain,
        Metric::RootDomainsToRootDomain,
        Metric::FollowRootDomainsToRootDomain,
        Metric::NofollowRootDomainsToRootDomain,
    ];

    /// Its heading, and where its value comes from.
    fn about(self) -> (&'static str, Source) {
        use Source::{Field as F, Follow};
        match self {
            Metric::Page => ("Page", F("page")),
            Metric::PageAuthority => ("Page Authority", F("page_authority")),
            Metric::LastCrawled => ("Last Crawled", F("last_crawled")),
            Metric::ExternalPagesToPage => ("External Pages to Page", F("external_pages_to_page")),
            Metric::FollowExternalPagesToPage => ("Follow External Pages to Page", Follow("external_pages_to_page", "external_nofollow_pages_to_page")),
            Metric::NofollowExternalPagesToPage => ("Nofollow External Pages to Page", F("external_nofollow_pages_to_page")),
            Metric::RootDomainsToPage => ("Root Domains to Page", F("root_domains_to_page")),
            Metric::FollowRootDomainsToPage => ("Follow Root Domains to Page", Follow("root_domains_to_page", "nofollow_root_domains_to_page")),
            Metric::NofollowRootDomainsToPage => ("Nofollow Root Domains to Page", F("nofollow_root_domains_to_page")),
            Metric::ExternalPagesToSubdomain => ("External Pages to Subdomain", F("external_pages_to_subdomain")),
            Metric::FollowExternalPagesToSubdomain => {
                ("Follow External Pages to Subdomain", Follow("external_pages_to_subdomain", "external_nofollow_pages_to_subdomain"))
            }
            Metric::NofollowExternalPagesToSubdomain => ("Nofollow External Pages to Subdomain", F("external_nofollow_pages_to_subdomain")),
            Metric::RootDomainsToSubdomain => ("Root Domains to Subdomain", F("root_domains_to_subdomain")),
            Metric::FollowRootDomainsToSubdomain => {
                ("Follow Root Domains to Subdomain", Follow("root_domains_to_subdomain", "nofollow_root_domains_to_subdomain"))
            }
            Metric::NofollowRootDomainsToSubdomain => ("Nofollow Root Domains to Subdomain", F("nofollow_root_domains_to_subdomain")),
            Metric::DomainAuthority => ("Domain Authority", F("domain_authority")),
            Metric::LinkPropensity => ("Link Propensity", F("link_propensity")),
            Metric::SpamScore => ("Spam Score", F("spam_score")),
            Metric::BrandAuthority => ("Brand Authority", F("brand_authority_score")),
            Metric::ExternalPagesToRootDomain => ("External Pages to Root Domain", F("external_pages_to_root_domain")),
            Metric::FollowExternalPagesToRootDomain => {
                ("Follow External Pages to Root Domain", Follow("external_pages_to_root_domain", "external_nofollow_pages_to_root_domain"))
            }
            Metric::NofollowExternalPagesToRootDomain => ("Nofollow External Pages to Root Domain", F("external_nofollow_pages_to_root_domain")),
            Metric::RootDomainsToRootDomain => ("Root Domains to Root Domain", F("root_domains_to_root_domain")),
            Metric::FollowRootDomainsToRootDomain => {
                ("Follow Root Domains to Root Domain", Follow("root_domains_to_root_domain", "nofollow_root_domains_to_root_domain"))
            }
            Metric::NofollowRootDomainsToRootDomain => ("Nofollow Root Domains to Root Domain", F("nofollow_root_domains_to_root_domain")),
        }
    }

    pub fn label(self) -> &'static str {
        self.about().0
    }

    pub fn level(self) -> Level {
        let i = Metric::ALL.iter().position(|m| *m == self).unwrap_or(0);
        match i {
            0..=8 => Level::Url,
            9..=14 => Level::Subdomain,
            _ => Level::Domain,
        }
    }

    /// Asked with its own request, of the root domain.
    pub fn brand(self) -> bool {
        self == Metric::BrandAuthority
    }

    /// Always shown.
    pub fn fixed(self) -> bool {
        self == Metric::Page
    }

    /// Its value in `metrics`, Moz's site_metrics.
    pub fn read(self, metrics: &Value) -> Option<String> {
        let text = |v: &Value| match v {
            Value::String(s) => Some(s.clone()),
            Value::Number(n) => Some(n.to_string()),
            _ => None,
        };
        match self.about().1 {
            Source::Field(f) => text(metrics.field(f)),
            Source::Follow(all, nofollow) => Some((metrics.field(all).as_i64()? - metrics.field(nofollow).as_i64()?).to_string()),
        }
    }
}

/// How often Moz may be asked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Account {
    Paid,
    /// One request every ten seconds.
    #[default]
    Free,
}

impl Account {
    pub const ALL: [Account; 2] = [Account::Paid, Account::Free];

    pub fn label(self) -> &'static str {
        match self {
            Account::Paid => "Paid",
            Account::Free => "Free",
        }
    }
}

/// Configuration › API Access › Moz.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MozConfig {
    pub enabled: bool,
    pub account: Account,
    /// Kept in the order of [`Metric::ALL`].
    pub metrics: Vec<Metric>,
}

impl Default for MozConfig {
    fn default() -> Self {
        MozConfig { enabled: false, account: Account::default(), metrics: vec![Metric::Page, Metric::PageAuthority, Metric::ExternalPagesToPage] }
    }
}

/// A request for a page: site metrics of a level's address, or the root domain's brand authority.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Ask {
    Metrics(Level),
    Brand,
}

impl MozConfig {
    /// The requests a page takes. The page's own is always made.
    pub fn asks(&self) -> Vec<Ask> {
        let chosen = |l: Level| self.metrics.iter().any(|m| m.level() == l && !m.brand());
        let mut all: Vec<Ask> = Level::ALL.into_iter().filter(|l| *l == Level::Url || chosen(*l)).map(Ask::Metrics).collect();
        if self.metrics.contains(&Metric::BrandAuthority) {
            all.push(Ask::Brand);
        }
        all
    }

    /// Requests a page takes: the fewest, when every page shares its host, and the most.
    pub fn cost(&self) -> (usize, usize) {
        let asks = self.asks();
        (asks.iter().filter(|a| **a == Ask::Metrics(Level::Url)).count(), asks.len())
    }
}

/// Moz's answer about a page, each metric's value as shown.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Moz {
    /// Why there is no answer.
    pub failure: Option<String>,
    /// By the metric's heading.
    pub values: BTreeMap<String, String>,
}

impl Moz {
    pub fn failed(why: String) -> Moz {
        Moz { failure: Some(why), values: BTreeMap::new() }
    }

    /// Takes the metrics of `level`, or the brand authority, from an answer.
    pub fn take(&mut self, ask: Ask, metrics: &Value) {
        let fits = |m: &Metric| match ask {
            Ask::Brand => m.brand(),
            Ask::Metrics(l) => m.level() == l && !m.brand(),
        };
        for m in Metric::ALL.iter().filter(|m| fits(m)) {
            if let Some(v) = m.read(metrics) {
                self.values.insert(m.label().into(), v);
            }
        }
    }
}

/// A column of the Link Metrics tab from Moz.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cell {
    Status,
    Value(Metric),
}

/// What the table's headings start with.
pub const HEADING: &str = "Moz ";

impl Cell {
    pub fn chosen(metrics: &[Metric]) -> Vec<Cell> {
        std::iter::once(Cell::Status).chain(Metric::ALL.into_iter().filter(|m| metrics.contains(m) || m.fixed()).map(Cell::Value)).collect()
    }

    pub fn heading(self) -> String {
        match self {
            Cell::Status => "Moz Request Status".into(),
            Cell::Value(m) => format!("{HEADING}{}", m.label()),
        }
    }

    pub fn numeric(self) -> bool {
        matches!(self, Cell::Value(m) if !matches!(m, Metric::Page | Metric::LastCrawled))
    }

    pub fn text(self, m: &Moz) -> String {
        match self {
            Cell::Status => m.failure.clone().unwrap_or_else(|| "Success".into()),
            Cell::Value(metric) => m.values.get(metric.label()).cloned().unwrap_or_default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_page_takes_a_request_a_level() {
        let page = "https://blog.shop.co.uk/a?b=1";
        assert_eq!(Level::ALL.map(|l| l.query(page)), [Some(page.to_string()), Some("blog.shop.co.uk".into()), Some("shop.co.uk".into())]);
        let mut c = MozConfig::default();
        assert_eq!((c.asks(), c.cost()), (vec![Ask::Metrics(Level::Url)], (1, 1)));
        c.metrics.extend([Metric::SpamScore, Metric::BrandAuthority]);
        assert_eq!(c.asks(), [Ask::Metrics(Level::Url), Ask::Metrics(Level::Domain), Ask::Brand]);
        assert_eq!(Metric::ALL.iter().filter(|m| m.level() == Level::Subdomain).count(), 6);
    }

    #[test]
    fn answers_fill_the_columns() {
        let mut m = Moz::default();
        m.take(
            Ask::Metrics(Level::Url),
            &json!({"page": "shop.test/", "page_authority": 31, "external_pages_to_page": 120, "external_nofollow_pages_to_page": 20, "spam_score": 4}),
        );
        m.take(Ask::Brand, &json!({"brand_authority_score": 12}));
        let cell = |metric| Cell::Value(metric).text(&m);
        assert_eq!(cell(Metric::FollowExternalPagesToPage), "100");
        assert_eq!(cell(Metric::SpamScore), "", "a domain metric isn't taken from the page's answer");
        assert_eq!((cell(Metric::BrandAuthority), cell(Metric::Page)), ("12".into(), "shop.test/".into()));
        assert_eq!(Cell::chosen(&[Metric::PageAuthority]).len(), 3);
        assert_eq!(Cell::Value(Metric::SpamScore).heading(), "Moz Spam Score");
    }
}
