//! Google Analytics 4: which numbers are asked for, how, and which crawled page they belong to.

use std::collections::{BTreeMap, HashMap};

use chrono::{Datelike, Days, Months, NaiveDate};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::json::Field;

/// The group a metric is listed under.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Ecommerce,
    Event,
    Other,
    Page,
    Publisher,
    Revenue,
    Session,
    User,
}

impl Group {
    pub const ALL: [Group; 8] = [Group::Ecommerce, Group::Event, Group::Other, Group::Page, Group::Publisher, Group::Revenue, Group::Session, Group::User];

    pub fn label(self) -> &'static str {
        match self {
            Group::Ecommerce => "Ecommerce",
            Group::Event => "Event",
            Group::Other => "Other",
            Group::Page => "Page / Screen",
            Group::Publisher => "Publisher",
            Group::Revenue => "Revenue",
            Group::Session => "Session",
            Group::User => "User",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Unit {
    Whole,
    Decimal,
    Money,
    /// Seconds.
    Time,
}

/// What a metric can be asked together with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scope {
    /// Every dimension.
    Any,
    /// Every dimension but the full page URL.
    Landing,
    /// Like [`Scope::Landing`], but not next to metrics that aren't about items.
    Item,
}

#[derive(Debug)]
pub struct MetricInfo {
    /// Google's name for it.
    pub id: &'static str,
    /// Its column's heading.
    pub heading: &'static str,
    unit: Unit,
    scope: Scope,
    pub group: Group,
}

const fn metric(id: &'static str, heading: &'static str, unit: Unit, scope: Scope, group: Group) -> MetricInfo {
    MetricInfo { id, heading, unit, scope, group }
}

#[rustfmt::skip]
const METRICS: &[MetricInfo] = &[
    metric("addToCarts", "GA4 Add-to-carts", Unit::Whole, Scope::Landing, Group::Ecommerce),
    metric("checkouts", "GA4 Checkouts", Unit::Whole, Scope::Landing, Group::Ecommerce),
    metric("ecommercePurchases", "GA4 Ecommerce purchases", Unit::Whole, Scope::Landing, Group::Ecommerce),
    metric("itemListClickEvents", "GA4 Item list clicks", Unit::Whole, Scope::Landing, Group::Ecommerce),
    metric("itemListClickThroughRate", "GA4 Item list click through rate", Unit::Decimal, Scope::Landing, Group::Ecommerce),
    metric("itemListViewEvents", "GA4 Item list views", Unit::Whole, Scope::Landing, Group::Ecommerce),
    metric("itemPromotionClickThroughRate", "GA4 Item promotion click through rate", Unit::Decimal, Scope::Landing, Group::Ecommerce),
    metric("promotionClicks", "GA4 Item promotion clicks", Unit::Whole, Scope::Landing, Group::Ecommerce),
    metric("promotionViews", "GA4 Item promotion views", Unit::Whole, Scope::Landing, Group::Ecommerce),
    metric("itemsPurchased", "GA4 Item purchase quantity", Unit::Whole, Scope::Item, Group::Ecommerce),
    metric("itemRevenue", "GA4 Item revenue", Unit::Money, Scope::Item, Group::Ecommerce),
    metric("itemViewEvents", "GA4 Item views", Unit::Whole, Scope::Landing, Group::Ecommerce),
    metric("itemsAddedToCart", "GA4 Items added to cart", Unit::Whole, Scope::Item, Group::Ecommerce),
    metric("itemsCheckedOut", "GA4 Items checked out", Unit::Whole, Scope::Item, Group::Ecommerce),
    metric("itemsClickedInList", "GA4 Items clicked in list", Unit::Whole, Scope::Item, Group::Ecommerce),
    metric("itemsClickedInPromotion", "GA4 Items clicked in promotion", Unit::Whole, Scope::Item, Group::Ecommerce),
    metric("itemsViewed", "GA4 Items viewed", Unit::Whole, Scope::Item, Group::Ecommerce),
    metric("itemsViewedInList", "GA4 Items viewed in list", Unit::Whole, Scope::Item, Group::Ecommerce),
    metric("itemsViewedInPromotion", "GA4 Items viewed in promotion", Unit::Whole, Scope::Item, Group::Ecommerce),
    metric("purchaseRevenue", "GA4 Purchase revenue", Unit::Money, Scope::Any, Group::Ecommerce),
    metric("shippingAmount", "GA4 Shipping amount", Unit::Money, Scope::Landing, Group::Ecommerce),
    metric("taxAmount", "GA4 Tax amount", Unit::Money, Scope::Landing, Group::Ecommerce),
    metric("transactions", "GA4 Transactions", Unit::Whole, Scope::Landing, Group::Ecommerce),
    metric("transactionsPerPurchaser", "GA4 Transactions per purchaser", Unit::Decimal, Scope::Landing, Group::Ecommerce),
    metric("keyEvents", "GA4 Key events", Unit::Decimal, Scope::Any, Group::Event),
    metric("eventCount", "GA4 Event count", Unit::Whole, Scope::Any, Group::Event),
    metric("eventCountPerUser", "GA4 Event count per user", Unit::Decimal, Scope::Any, Group::Event),
    metric("eventValue", "GA4 Event value", Unit::Decimal, Scope::Landing, Group::Event),
    metric("eventsPerSession", "GA4 Events per session", Unit::Decimal, Scope::Any, Group::Event),
    metric("cartToViewRate", "GA4 Cart-to-view rate", Unit::Decimal, Scope::Landing, Group::Other),
    metric("purchaseToViewRate", "GA4 Purchase-to-view rate", Unit::Decimal, Scope::Landing, Group::Other),
    metric("purchaserRate", "GA4 Purchaser rate", Unit::Decimal, Scope::Landing, Group::Other),
    metric("totalAdRevenue", "GA4 Total ad revenue", Unit::Money, Scope::Any, Group::Other),
    metric("screenPageViews", "GA4 Views", Unit::Whole, Scope::Any, Group::Page),
    metric("screenPageViewsPerSession", "GA4 Views per session", Unit::Decimal, Scope::Any, Group::Page),
    metric("publisherAdImpressions", "GA4 Publisher ad impressions", Unit::Whole, Scope::Landing, Group::Publisher),
    metric("publisherAdClicks", "GA4 Publisher ad clicks", Unit::Whole, Scope::Landing, Group::Publisher),
    metric("adUnitExposure", "GA4 Ad unit exposure", Unit::Whole, Scope::Landing, Group::Publisher),
    metric("averagePurchaseRevenuePerPayingUser", "GA4 ARPPU", Unit::Money, Scope::Landing, Group::Revenue),
    metric("averageRevenuePerUser", "GA4 ARPU", Unit::Money, Scope::Any, Group::Revenue),
    metric("averagePurchaseRevenue", "GA4 Average purchase revenue", Unit::Money, Scope::Landing, Group::Revenue),
    metric("averagePurchaseRevenuePerUser", "GA4 Average purchase revenue per user", Unit::Money, Scope::Any, Group::Revenue),
    metric("totalRevenue", "GA4 Total revenue", Unit::Money, Scope::Any, Group::Revenue),
    metric("averageSessionDuration", "GA4 Average session duration", Unit::Time, Scope::Landing, Group::Session),
    metric("bounceRate", "GA4 Bounce rate", Unit::Decimal, Scope::Any, Group::Session),
    metric("engagedSessions", "GA4 Engaged sessions", Unit::Whole, Scope::Any, Group::Session),
    metric("engagementRate", "GA4 Engagement rate", Unit::Decimal, Scope::Any, Group::Session),
    metric("sessionKeyEventRate", "GA4 Session key event rate", Unit::Decimal, Scope::Landing, Group::Session),
    metric("sessions", "GA4 Sessions", Unit::Whole, Scope::Any, Group::Session),
    metric("sessionsPerUser", "GA4 Sessions per user", Unit::Decimal, Scope::Any, Group::Session),
    metric("totalUsers", "GA4 Total users", Unit::Whole, Scope::Any, Group::User),
    metric("newUsers", "GA4 New users", Unit::Whole, Scope::Landing, Group::User),
    metric("active1DayUsers", "GA4 1-day active users", Unit::Whole, Scope::Landing, Group::User),
    metric("active7DayUsers", "GA4 7-day active users", Unit::Whole, Scope::Landing, Group::User),
    metric("active28DayUsers", "GA4 28-day active users", Unit::Whole, Scope::Landing, Group::User),
    metric("activeUsers", "GA4 Active users", Unit::Whole, Scope::Any, Group::User),
    metric("dauPerMau", "GA4 DAU / MAU", Unit::Decimal, Scope::Landing, Group::User),
    metric("dauPerWau", "GA4 DAU / WAU", Unit::Decimal, Scope::Landing, Group::User),
    metric("firstTimePurchaserRate", "GA4 First-time purchaser rate", Unit::Decimal, Scope::Landing, Group::User),
    metric("firstTimePurchasers", "GA4 First time purchasers", Unit::Whole, Scope::Landing, Group::User),
    metric("firstTimePurchasersPerNewUser", "GA4 First-time purchasers per new user", Unit::Decimal, Scope::Landing, Group::User),
    metric("totalPurchasers", "GA4 Total purchasers", Unit::Whole, Scope::Landing, Group::User),
    metric("userKeyEventRate", "GA4 User key event rate", Unit::Decimal, Scope::Landing, Group::User),
    metric("userEngagementDuration", "GA4 User engagement", Unit::Time, Scope::Any, Group::User),
    metric("wauPerMau", "GA4 WAU / MAU", Unit::Decimal, Scope::Landing, Group::User),
];

/// What every metric's heading starts with, next to the columns of the crawl.
pub const HEADING: &str = "GA4 ";

/// A metric, by its place in the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Metric(u8);

const UNKNOWN: MetricInfo = metric("", "", Unit::Whole, Scope::Any, Group::Other);

impl Metric {
    pub fn all() -> impl Iterator<Item = Metric> {
        (0..METRICS.len() as u8).map(Metric)
    }

    pub fn from_id(id: &str) -> Option<Metric> {
        Metric::all().find(|m| m.info().id == id)
    }

    pub fn info(self) -> &'static MetricInfo {
        METRICS.get(usize::from(self.0)).unwrap_or(&UNKNOWN)
    }

    /// Its name next to the others of its service.
    pub fn label(self) -> &'static str {
        let heading = self.info().heading;
        heading.strip_prefix(HEADING).unwrap_or(heading)
    }

    /// Asked for whatever is chosen: the rows are sorted by it, and a filter needs it.
    pub fn always(self) -> bool {
        self.info().id == SESSIONS
    }

    /// The dimensions it can be asked by.
    pub fn dimensions(self) -> &'static [Dimension] {
        if self.info().scope == Scope::Any { &Dimension::ALL } else { &[Dimension::LandingWithQuery, Dimension::Landing, Dimension::PageWithQuery] }
    }

    /// Whether its column sorts as a number.
    pub fn numeric(self) -> bool {
        self.info().unit != Unit::Time
    }

    fn read(self, text: &str) -> Option<f64> {
        let v: f64 = text.parse().ok().filter(|v: &f64| v.is_finite())?;
        Some(match self.info().unit {
            Unit::Whole | Unit::Time => v.trunc(),
            Unit::Decimal | Unit::Money => (v * 100.0).round() / 100.0,
        })
    }

    pub fn text(self, v: f64) -> String {
        match self.info().unit {
            Unit::Time => {
                let s = v.max(0.0) as u64;
                format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
            }
            _ => v.to_string(),
        }
    }
}

impl Serialize for Metric {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.info().id)
    }
}

const SESSIONS: &str = "sessions";
const BOUNCE_RATE: &str = "bounceRate";
/// The share of visits that end at once above which a page is listed.
const HIGH_BOUNCE: f64 = 0.7;

/// Which page address the numbers are counted by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Dimension {
    #[default]
    LandingWithQuery,
    Landing,
    PageWithQuery,
    FullUrl,
}

impl Dimension {
    pub const ALL: [Dimension; 4] = [Dimension::LandingWithQuery, Dimension::Landing, Dimension::PageWithQuery, Dimension::FullUrl];

    pub fn label(self) -> &'static str {
        match self {
            Dimension::LandingWithQuery => "Landing page + query string",
            Dimension::Landing => "Landing page",
            Dimension::PageWithQuery => "Page path + query string",
            Dimension::FullUrl => "Full page URL",
        }
    }

    /// Google's name for it.
    pub fn id(self) -> &'static str {
        match self {
            Dimension::LandingWithQuery => "landingPagePlusQueryString",
            Dimension::Landing => "landingPage",
            Dimension::PageWithQuery => "pagePathPlusQueryString",
            Dimension::FullUrl => "fullPageUrl",
        }
    }

    /// The names a request lists: a path says nothing without its host.
    fn asked(self) -> Vec<&'static str> {
        if self == Dimension::FullUrl { vec![self.id()] } else { vec!["hostName", self.id()] }
    }
}

/// Narrows the numbers to the visits of an audience or a channel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FilterBy {
    #[default]
    Nothing,
    Audience,
    FirstUserChannel,
    SessionChannel,
}

const CHANNELS: [&str; 10] =
    ["Direct", "Organic Search", "Paid Social", "Organic Social", "Email", "Affiliates", "Referral", "Paid Search", "Video", "Display"];

impl FilterBy {
    pub const ALL: [FilterBy; 4] = [FilterBy::Nothing, FilterBy::Audience, FilterBy::FirstUserChannel, FilterBy::SessionChannel];

    pub fn label(self) -> &'static str {
        match self {
            FilterBy::Nothing => "None",
            FilterBy::Audience => "Audience Name",
            FilterBy::FirstUserChannel => "First User Default Channel Group",
            FilterBy::SessionChannel => "Session Default Channel Group",
        }
    }

    fn id(self) -> Option<&'static str> {
        match self {
            FilterBy::Nothing => None,
            FilterBy::Audience => Some("audienceName"),
            FilterBy::FirstUserChannel => Some("firstUserDefaultChannelGroup"),
            FilterBy::SessionChannel => Some("sessionDefaultChannelGroup"),
        }
    }

    /// The values to choose from.
    pub fn values(self) -> &'static [&'static str] {
        match self {
            FilterBy::Nothing => &[],
            FilterBy::Audience => &["All Users", "Purchasers"],
            FilterBy::FirstUserChannel | FilterBy::SessionChannel => &CHANNELS,
        }
    }
}

/// The days the numbers cover. All but [`Range::Custom`] are worked out anew for each request.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Range {
    Custom,
    Yesterday,
    LastWeek,
    LastMonth,
    Past7Days,
    #[default]
    Past30Days,
    Past3Months,
    Past6Months,
    Past12Months,
    Past16Months,
}

impl Range {
    pub const ALL: [Range; 10] = [
        Range::Custom,
        Range::Yesterday,
        Range::LastWeek,
        Range::LastMonth,
        Range::Past7Days,
        Range::Past30Days,
        Range::Past3Months,
        Range::Past6Months,
        Range::Past12Months,
        Range::Past16Months,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Range::Custom => "Custom",
            Range::Yesterday => "Yesterday",
            Range::LastWeek => "Last week",
            Range::LastMonth => "Last month",
            Range::Past7Days => "Past 7 days",
            Range::Past30Days => "Past 30 days",
            Range::Past3Months => "Past 3 months",
            Range::Past6Months => "Past 6 months",
            Range::Past12Months => "Past 12 months",
            Range::Past16Months => "Past 16 months",
        }
    }

    /// The first and the last day, seen from `today`; none for [`Range::Custom`].
    pub fn days(self, today: NaiveDate) -> Option<(NaiveDate, NaiveDate)> {
        let yesterday = today.checked_sub_days(Days::new(1))?;
        let months = |n| today.checked_sub_months(Months::new(n));
        let first = match self {
            Range::Custom => return None,
            Range::Yesterday => yesterday,
            Range::LastWeek => {
                let monday = today.checked_sub_days(Days::new(7 + u64::from(today.weekday().num_days_from_monday())))?;
                return Some((monday, monday.checked_add_days(Days::new(6))?));
            }
            Range::LastMonth => {
                let this = today.with_day(1)?;
                return Some((this.checked_sub_months(Months::new(1))?, this.checked_sub_days(Days::new(1))?));
            }
            Range::Past7Days => today.checked_sub_days(Days::new(7))?,
            Range::Past30Days => today.checked_sub_days(Days::new(30))?,
            Range::Past3Months => months(3)?,
            Range::Past6Months => months(6)?,
            Range::Past12Months => months(12)?,
            Range::Past16Months => months(16)?,
        };
        Some((first, yesterday))
    }
}

/// The Analytics property the numbers come from, by Google's names ("properties/123") and their
/// titles.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Property {
    pub id: String,
    pub title: String,
    /// One of its websites; empty for all of them.
    pub stream: String,
    pub stream_title: String,
}

/// The most rows that can be asked for.
pub const MOST_ROWS: u32 = 1_000_000;
/// The most Google gives in one answer.
const PAGE_ROWS: u32 = 100_000;
/// Google takes ten metrics at once; sessions may have to join.
const AT_ONCE: usize = 9;

/// Configuration › API Access › Google Analytics 4.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AnalyticsConfig {
    pub enabled: bool,
    pub property: Property,
    pub range: Range,
    /// The days of [`Range::Custom`].
    pub first_day: Option<NaiveDate>,
    pub last_day: Option<NaiveDate>,
    #[serde(deserialize_with = "known_metrics")]
    pub metrics: Vec<Metric>,
    /// The metrics not counted by the first dimension.
    #[serde(deserialize_with = "known_dimensions")]
    pub dimensions: BTreeMap<Metric, Dimension>,
    pub filter: FilterBy,
    pub filter_value: String,
    /// An address with and one without a trailing slash are the same page.
    pub any_slash: bool,
    /// Capital letters don't matter.
    pub any_case: bool,
    pub limited: bool,
    pub most_rows: u32,
    /// Crawls the addresses only Analytics knows.
    pub crawl_new: bool,
}

impl Default for AnalyticsConfig {
    fn default() -> Self {
        let chosen = [SESSIONS, "screenPageViews", "engagedSessions", "engagementRate", "keyEvents", "eventCount", "totalRevenue"];
        AnalyticsConfig {
            enabled: false,
            property: Property::default(),
            range: Range::default(),
            first_day: None,
            last_day: None,
            metrics: chosen.into_iter().filter_map(Metric::from_id).collect(),
            dimensions: BTreeMap::new(),
            filter: FilterBy::Nothing,
            filter_value: String::new(),
            any_slash: true,
            any_case: false,
            limited: true,
            most_rows: PAGE_ROWS,
            crawl_new: false,
        }
    }
}

/// Profiles name metrics by id; ones this version doesn't know are left out.
fn known_metrics<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Metric>, D::Error> {
    Ok(Vec::<String>::deserialize(d)?.iter().filter_map(|id| Metric::from_id(id)).collect())
}

fn known_dimensions<'de, D: serde::Deserializer<'de>>(d: D) -> Result<BTreeMap<Metric, Dimension>, D::Error> {
    let all = BTreeMap::<String, Dimension>::deserialize(d)?;
    Ok(all.into_iter().filter_map(|(id, by)| Some((Metric::from_id(&id)?, by))).collect())
}

impl AnalyticsConfig {
    /// The metrics asked for, in the order of their columns.
    pub fn chosen(&self) -> Vec<Metric> {
        Metric::all().filter(|m| m.always() || self.metrics.contains(m)).collect()
    }

    pub fn dimension(&self, m: Metric) -> Dimension {
        self.dimensions.get(&m).copied().filter(|d| m.dimensions().contains(d)).unwrap_or_default()
    }

    /// The first and the last day asked for, or what is wrong with them.
    pub fn days(&self, today: NaiveDate) -> Result<(NaiveDate, NaiveDate), &'static str> {
        if self.range != Range::Custom {
            return self.range.days(today).ok_or("The date range can't be worked out");
        }
        let first = self.first_day.ok_or("Start date is invalid")?;
        let last = self.last_day.ok_or("End date is invalid")?;
        if last < first { Err("End date is before the start date") } else { Ok((first, last)) }
    }

    /// The requests that bring every chosen metric: one for each dimension, with items apart, and
    /// more when they don't fit.
    pub fn requests(&self) -> Vec<Request> {
        let mut groups: BTreeMap<(Dimension, bool), Vec<Metric>> = BTreeMap::new();
        for m in self.chosen() {
            groups.entry((self.dimension(m), m.info().scope == Scope::Item)).or_default().push(m);
        }
        let sessions = Metric::from_id(SESSIONS);
        let fit = |(by, all): ((Dimension, bool), Vec<Metric>)| {
            let parts: Vec<Request> = all
                .chunks(AT_ONCE)
                .map(|part| {
                    let extra = sessions.filter(|s| !part.contains(s));
                    Request { by: by.0, metrics: extra.into_iter().chain(part.iter().copied()).collect() }
                })
                .collect();
            parts
        };
        groups.into_iter().flat_map(fit).collect()
    }

    /// How many more rows to ask for after `had`, of `there` Analytics has; none when that's enough.
    pub fn next_rows(&self, had: u32, there: u32) -> Option<u32> {
        let wanted = if self.limited { there.min(self.most_rows.clamp(1, MOST_ROWS)) } else { there };
        Some(wanted.saturating_sub(had).min(PAGE_ROWS)).filter(|n| *n > 0)
    }
}

fn without_scheme(address: &str) -> &str {
    ["https://", "http://"].iter().find_map(|s| address.strip_prefix(s)).unwrap_or(address)
}

/// One set of metrics counted by one dimension.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Request {
    pub by: Dimension,
    pub metrics: Vec<Metric>,
}

impl Request {
    /// What to send: `rows` rows from the one numbered `from`, of every page or of one.
    pub fn body(&self, c: &AnalyticsConfig, days: (NaiveDate, NaiveDate), only: Option<&str>, from: u32, rows: u32) -> Value {
        let is = |field: &str, value: &str| json!({"filter": {"fieldName": field, "stringFilter": {"value": value}}});
        let mut all = vec![json!({"notExpression": is(self.by.id(), "(not set)")})];
        if let Some(field) = c.filter.id() {
            all.push(is(field, &c.filter_value));
        }
        if let Some(stream) = c.property.stream.rsplit('/').next().filter(|s| !s.is_empty()) {
            all.push(is("streamId", stream));
        }
        if let Some(page) = only {
            let part = if self.by == Dimension::FullUrl { short(without_scheme(page)).to_string() } else { short(&path(page)).to_string() };
            all.push(json!({"filter": {"fieldName": self.by.id(), "stringFilter": {"value": part, "matchType": "CONTAINS", "caseSensitive": false}}}));
        }
        json!({
            "dimensions": self.by.asked().into_iter().map(|n| json!({"name": n})).collect::<Vec<_>>(),
            "metrics": self.metrics.iter().map(|m| json!({"name": m.info().id})).collect::<Vec<_>>(),
            "dateRanges": [{"startDate": days.0.to_string(), "endDate": days.1.to_string()}],
            "dimensionFilter": {"andGroup": {"expressions": all}},
            "orderBys": [{"metric": {"metricName": SESSIONS}, "desc": true}],
            "returnPropertyQuota": true,
            "limit": rows,
            "offset": from,
        })
    }
}

/// The path of an address, with its query.
fn path(address: &str) -> String {
    url::Url::parse(address).map(|u| u[url::Position::BeforePath..url::Position::AfterQuery].to_string()).unwrap_or_default()
}

/// An address or a path without the slash that may or may not end it.
fn short(address: &str) -> &str {
    address.strip_suffix('/').filter(|s| !s.is_empty()).unwrap_or(address)
}

/// What is left of the property's daily and hourly allowance.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Quota {
    pub day: u32,
    pub hour: u32,
}

/// One answer.
#[derive(Debug, Default, PartialEq)]
pub struct Report {
    /// How many rows there are in all, and how many came.
    pub there: u32,
    pub came: u32,
    pub quota: Option<Quota>,
    rows: Vec<(String, PageNumbers)>,
}

impl Report {
    pub fn read(answer: &Value, request: &Request) -> Report {
        let rows = answer.field("rows").as_array().map(Vec::as_slice).unwrap_or_default();
        let text = |v: &Value| v.field("value").as_str().unwrap_or_default().to_string();
        let one = |row: &Value| {
            let names: Vec<String> = row.field("dimensionValues").as_array().into_iter().flatten().map(text).collect();
            if names.len() != request.by.asked().len() {
                return None;
            }
            let values = row.field("metricValues").as_array().into_iter().flatten().map(text);
            let numbers = request.metrics.iter().zip(values).filter_map(|(m, v)| Some((*m, m.read(&v)?))).collect();
            Some((once(&names.concat()).to_string(), PageNumbers(numbers)))
        };
        let quota = answer.field("propertyQuota");
        let left = |name: &str| quota.field(name).field("remaining").as_u64().map(|n| u32::try_from(n).unwrap_or(u32::MAX));
        Report {
            there: answer.field("rowCount").as_u64().map_or(0, |n| u32::try_from(n).unwrap_or(u32::MAX)),
            came: rows.len() as u32,
            quota: left("tokensPerDay").zip(left("tokensPerProjectPerHour")).map(|(day, hour)| Quota { day, hour }),
            rows: rows.iter().filter_map(one).collect(),
        }
    }
}

/// Some sites send their host as part of the path, so it stands there twice ("a.testa.test/page").
fn once(address: &str) -> &str {
    let host = address.split('/').next().unwrap_or(address);
    match host.split_at_checked(host.len() / 2) {
        Some((a, b)) if a == b => address.get(a.len()..).unwrap_or(address),
        _ => address,
    }
}

/// A page's numbers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PageNumbers(BTreeMap<Metric, f64>);

impl Serialize for PageNumbers {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_map(&self.0)
    }
}

impl<'de> Deserialize<'de> for PageNumbers {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let all = BTreeMap::<String, f64>::deserialize(d)?;
        Ok(PageNumbers(all.into_iter().filter_map(|(id, v)| Some((Metric::from_id(&id)?, v))).collect()))
    }
}

impl PageNumbers {
    pub fn value(&self, m: Metric) -> Option<f64> {
        self.0.get(&m).copied()
    }

    fn value_of(&self, id: &str) -> Option<f64> {
        self.value(Metric::from_id(id)?)
    }

    pub fn visited(&self) -> bool {
        self.value_of(SESSIONS).is_some_and(|n| n >= 1.0)
    }

    pub fn bounces(&self) -> bool {
        self.value_of(BOUNCE_RATE).is_some_and(|r| r > HIGH_BOUNCE)
    }
}

/// Every page Analytics gave numbers for, and which spellings of an address count as one.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Visits {
    any_slash: bool,
    any_case: bool,
    pages: HashMap<String, Visited>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Visited {
    /// The address as Analytics writes it: without a scheme.
    address: String,
    numbers: PageNumbers,
}

impl Visits {
    pub fn new(c: &AnalyticsConfig) -> Visits {
        Visits { any_slash: c.any_slash, any_case: c.any_case, pages: HashMap::new() }
    }

    /// The same text for every way to write a page's address that counts as the same.
    fn key(&self, address: &str) -> String {
        let bare = without_scheme(address);
        let bare = if self.any_slash { bare.strip_suffix('/').unwrap_or(bare) } else { bare };
        if self.any_case { bare.to_lowercase() } else { bare.to_string() }
    }

    pub fn is_empty(&self) -> bool {
        self.pages.is_empty()
    }

    pub fn len(&self) -> usize {
        self.pages.len()
    }

    /// Takes an answer's rows; returns the addresses that are new, as Analytics writes them: without
    /// a scheme. Of rows for the same page the first number of each metric stays, as the rows come
    /// with the most visited first.
    pub fn take(&mut self, report: Report) -> Vec<String> {
        let mut new = Vec::new();
        for (address, numbers) in report.rows {
            let page = self.pages.entry(self.key(&address)).or_insert_with(|| {
                new.push(address.clone());
                Visited { address, numbers: PageNumbers::default() }
            });
            for (m, v) in numbers.0 {
                page.numbers.0.entry(m).or_insert(v);
            }
        }
        new
    }

    /// Drops a page's numbers, to be asked for anew.
    pub fn forget(&mut self, address: &str) {
        self.pages.remove(&self.key(address));
    }

    /// Those that are none of `pages`.
    pub fn besides<'a>(&self, pages: impl Iterator<Item = &'a str>) -> Visits {
        let mut rest = self.clone();
        pages.for_each(|p| rest.forget(p));
        rest
    }

    /// The addresses, as Analytics writes them.
    pub fn addresses(&self) -> impl Iterator<Item = &str> {
        self.pages.values().map(|p| p.address.as_str())
    }

    pub fn of(&self, address: &str) -> Option<&PageNumbers> {
        self.pages.get(&self.key(address)).map(|p| &p.numbers)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(id: &str) -> Metric {
        Metric::from_id(id).unwrap()
    }

    fn day(text: &str) -> NaiveDate {
        text.parse().unwrap()
    }

    fn report(rows: &[(&[&str], &[&str])]) -> Value {
        let cells = |all: &[&str]| all.iter().map(|v| json!({"value": v})).collect::<Vec<_>>();
        let rows: Vec<Value> = rows.iter().map(|(d, v)| json!({"dimensionValues": cells(d), "metricValues": cells(v)})).collect();
        json!({"rowCount": rows.len(), "rows": rows, "propertyQuota": {"tokensPerDay": {"consumed": 3, "remaining": 199_997}, "tokensPerProjectPerHour": {"remaining": 13_997}}})
    }

    #[test]
    fn ranges_end_yesterday_and_whole_weeks_and_months_stay_whole() {
        let on = |r: Range, today: &str| r.days(day(today)).map(|(a, b)| format!("{a} {b}")).unwrap();
        assert_eq!(on(Range::Yesterday, "2026-03-01"), "2026-02-28 2026-02-28");
        assert_eq!(on(Range::Past30Days, "2026-12-20"), "2026-11-20 2026-12-19");
        assert_eq!(on(Range::Past16Months, "2026-12-31"), "2025-08-31 2026-12-30");
        // 2026-12-20 is a Sunday, the 21st a Monday.
        assert_eq!(on(Range::LastWeek, "2026-12-20"), "2026-12-07 2026-12-13");
        assert_eq!(on(Range::LastWeek, "2026-12-21"), "2026-12-14 2026-12-20");
        assert_eq!(on(Range::LastMonth, "2026-03-31"), "2026-02-01 2026-02-28");

        let mut c = AnalyticsConfig { range: Range::Custom, ..Default::default() };
        assert_eq!(c.days(day("2026-12-20")), Err("Start date is invalid"));
        (c.first_day, c.last_day) = (Some(day("2026-02-02")), Some(day("2026-02-01")));
        assert_eq!(c.days(day("2026-12-20")), Err("End date is before the start date"));
    }

    #[test]
    fn metrics_that_cannot_go_together_are_asked_apart() {
        let mut c = AnalyticsConfig::default();
        assert_eq!(c.requests().len(), 1);
        assert_eq!(c.requests()[0].metrics.len(), 7);
        c.metrics = Metric::all().collect();
        c.dimensions.insert(m("screenPageViews"), Dimension::FullUrl);
        c.dimensions.insert(m("itemsViewed"), Dimension::FullUrl);
        let all = c.requests();
        assert!(all.iter().all(|r| r.metrics.len() <= 10 && r.metrics.contains(&m("sessions"))), "{all:?}");
        let by_url: Vec<_> = all.iter().filter(|r| r.by == Dimension::FullUrl).collect();
        assert_eq!(by_url.len(), 1, "a metric that can't be counted by the full URL goes by the first dimension");
        assert_eq!(by_url[0].metrics, [m("sessions"), m("screenPageViews")]);
        let items = all.iter().find(|r| r.metrics.contains(&m("itemsViewed"))).unwrap();
        assert!(items.metrics.iter().all(|x| x.always() || x.info().scope == Scope::Item));
        let asked: std::collections::BTreeSet<_> = all.iter().flat_map(|r| r.metrics.clone()).collect();
        assert_eq!(asked.len(), METRICS.len());

        c.metrics.clear();
        assert_eq!(c.chosen(), [m("sessions")]);
    }

    #[test]
    fn a_request_names_its_filters_and_days() {
        let mut c = AnalyticsConfig { filter: FilterBy::SessionChannel, filter_value: "Organic Search".into(), ..Default::default() };
        c.property.stream = "properties/1/dataStreams/77".into();
        let r = &c.requests()[0];
        let body = r.body(&c, (day("2026-11-20"), day("2026-12-19")), Some("https://a.test/Shoes/"), 100, 50);
        assert_eq!(body["dimensions"], json!([{"name": "hostName"}, {"name": "landingPagePlusQueryString"}]));
        assert_eq!(body["dateRanges"], json!([{"startDate": "2026-11-20", "endDate": "2026-12-19"}]));
        assert_eq!((&body["limit"], &body["offset"]), (&json!(50), &json!(100)));
        let filters = body["dimensionFilter"]["andGroup"]["expressions"].as_array().unwrap();
        assert_eq!(filters.len(), 4);
        assert_eq!(filters[0]["notExpression"]["filter"]["stringFilter"]["value"], "(not set)");
        assert_eq!(filters[2]["filter"], json!({"fieldName": "streamId", "stringFilter": {"value": "77"}}));
        assert_eq!(filters[3]["filter"]["stringFilter"]["value"], "/Shoes");
        c.property.stream.clear();
        c.filter = FilterBy::Nothing;
        let plain = r.body(&c, (day("2026-11-20"), day("2026-12-19")), None, 0, 50);
        assert_eq!(plain["dimensionFilter"]["andGroup"]["expressions"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn rows_find_their_page() {
        let mut c = AnalyticsConfig::default();
        let r = Request { by: Dimension::LandingWithQuery, metrics: vec![m("sessions"), m("bounceRate"), m("averageSessionDuration"), m("totalRevenue")] };
        let answer = report(&[
            (&["a.test", "/shoes"], &["12", "0.7049", "3725.9", "10.005"]),
            (&["a.test", "/shoes/"], &["3", "0.1", "1", "1"]),
            (&["a.testa.test", "/twice"], &["0", "0.71", "0", "0"]),
            (&["too short"], &["1"]),
        ]);
        let read = Report::read(&answer, &r);
        assert_eq!((read.there, read.came, read.quota), (4, 4, Some(Quota { day: 199_997, hour: 13_997 })));
        let mut v = Visits::new(&c);
        assert_eq!(v.take(read), ["a.test/shoes", "a.test/twice"]);
        assert_eq!(v.len(), 2);
        let shoes = v.of("https://a.test/shoes/").unwrap();
        assert_eq!(shoes.value(m("sessions")), Some(12.0), "the most visited row stays");
        assert_eq!(m("averageSessionDuration").text(shoes.value(m("averageSessionDuration")).unwrap()), "01:02:05");
        assert!(shoes.visited() && !shoes.bounces());
        let twice = v.of("http://a.test/twice").unwrap();
        assert!(!twice.visited() && twice.bounces());
        assert!(v.of("https://a.test/Shoes").is_none());
        c.any_case = true;
        let mut v = Visits::new(&c);
        v.take(Report::read(&answer, &r));
        assert!(v.of("https://a.test/Shoes").is_some());
    }

    #[test]
    fn rows_are_fetched_until_the_limit() {
        let mut c = AnalyticsConfig { most_rows: 150_000, ..Default::default() };
        assert_eq!(c.next_rows(100_000, 900_000), Some(50_000));
        assert_eq!(c.next_rows(150_000, 900_000), None);
        c.limited = false;
        assert_eq!(c.next_rows(150_000, 900_000), Some(100_000));
        assert_eq!(c.next_rows(5, 5), None);
    }

    #[test]
    fn settings_survive_a_metric_this_version_does_not_know() {
        let c: AnalyticsConfig =
            serde_json::from_str(r#"{"metrics": ["bounceRate", "tomorrow"], "dimensions": {"bounceRate": "FullUrl", "tomorrow": "Landing"}}"#).unwrap();
        assert_eq!((c.metrics.as_slice(), c.dimension(m("bounceRate"))), ([m("bounceRate")].as_slice(), Dimension::FullUrl));
        let back: AnalyticsConfig = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
        assert_eq!(back, c);
    }
}
