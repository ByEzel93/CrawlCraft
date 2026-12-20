//! PageSpeed data: what Google's PageSpeed Insights API (version 5) says about one page, read into
//! the measurements the PageSpeed tab shows and the audits the page fails.
//!
//! The API answers with a Lighthouse report (a test load, "lab data") and, for pages with enough
//! visitors, what Chrome measured for them ("field data"). See MECHANICS.md, "PageSpeed".

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The device the API tests a page as.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Strategy {
    #[default]
    Mobile,
    Desktop,
}

impl Strategy {
    pub const ALL: [Strategy; 2] = [Strategy::Mobile, Strategy::Desktop];

    pub fn label(self) -> &'static str {
        match self {
            Strategy::Mobile => "Mobile",
            Strategy::Desktop => "Desktop",
        }
    }

    /// The name the API knows it by.
    pub fn id(self) -> &'static str {
        match self {
            Strategy::Mobile => "mobile",
            Strategy::Desktop => "desktop",
        }
    }
}

/// Configuration › API Access › PageSpeed. The API key isn't here: it is never saved.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PageSpeedConfig {
    /// Ask about each internal HTML page as it's crawled.
    pub enabled: bool,
    pub strategy: Strategy,
    /// Requests a minute at most.
    pub per_minute: u32,
    /// The measurements shown as columns.
    #[serde(deserialize_with = "known_metrics")]
    pub metrics: Vec<Metric>,
}

impl Default for PageSpeedConfig {
    fn default() -> Self {
        PageSpeedConfig { enabled: false, strategy: Strategy::Mobile, per_minute: 30, metrics: Metric::all().filter(|m| m.info().shown).collect() }
    }
}

impl PageSpeedConfig {
    pub fn shows(&self, m: Metric) -> bool {
        self.metrics.contains(&m)
    }

    /// The report categories to ask for; each makes the test longer.
    pub fn categories(&self) -> Vec<&'static str> {
        let mut v = vec!["PERFORMANCE"];
        if self.metrics.iter().any(|m| matches!(m.info().from, Source::Category("accessibility"))) {
            v.push("ACCESSIBILITY");
        }
        v
    }
}

/// Reads a list of measurement ids, leaving out those this version doesn't know.
fn known_metrics<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Metric>, D::Error> {
    Ok(Vec::<String>::deserialize(d)?.iter().filter_map(|id| Metric::from_id(id)).collect())
}

/// What a page can fail: the audits with a filter and an issue of their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Audit {
    MinifyCss,
    MinifyJavaScript,
    UnusedCss,
    UnusedJavaScript,
    JavaScriptTime,
    MainThread,
    NetworkPayload,
    LayoutShifts,
    DocumentLatency,
    DomSize,
    FontDisplay,
    ImageDelivery,
    LegacyJavaScript,
    DependencyTree,
    RenderBlocking,
    CacheLifetimes,
    LcpDiscovery,
    ForcedReflow,
    DuplicatedJavaScript,
}

impl Audit {
    pub const ALL: [Audit; 19] = [
        Audit::MinifyCss,
        Audit::MinifyJavaScript,
        Audit::UnusedCss,
        Audit::UnusedJavaScript,
        Audit::JavaScriptTime,
        Audit::MainThread,
        Audit::NetworkPayload,
        Audit::LayoutShifts,
        Audit::DocumentLatency,
        Audit::DomSize,
        Audit::FontDisplay,
        Audit::ImageDelivery,
        Audit::LegacyJavaScript,
        Audit::DependencyTree,
        Audit::RenderBlocking,
        Audit::CacheLifetimes,
        Audit::LcpDiscovery,
        Audit::ForcedReflow,
        Audit::DuplicatedJavaScript,
    ];

    /// The audit's name in a Lighthouse report.
    pub fn id(self) -> &'static str {
        match self {
            Audit::MinifyCss => "unminified-css",
            Audit::MinifyJavaScript => "unminified-javascript",
            Audit::UnusedCss => "unused-css-rules",
            Audit::UnusedJavaScript => "unused-javascript",
            Audit::JavaScriptTime => "bootup-time",
            Audit::MainThread => "mainthread-work-breakdown",
            Audit::NetworkPayload => "total-byte-weight",
            Audit::LayoutShifts => "cls-culprits-insight",
            Audit::DocumentLatency => "document-latency-insight",
            Audit::DomSize => "dom-size-insight",
            Audit::FontDisplay => "font-display-insight",
            Audit::ImageDelivery => "image-delivery-insight",
            Audit::LegacyJavaScript => "legacy-javascript-insight",
            Audit::DependencyTree => "network-dependency-tree-insight",
            Audit::RenderBlocking => "render-blocking-insight",
            Audit::CacheLifetimes => "cache-insight",
            Audit::LcpDiscovery => "lcp-discovery-insight",
            Audit::ForcedReflow => "forced-reflow-insight",
            Audit::DuplicatedJavaScript => "duplicated-javascript-insight",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Audit::MinifyCss => "CSS Not Minified",
            Audit::MinifyJavaScript => "JavaScript Not Minified",
            Audit::UnusedCss => "Unused CSS",
            Audit::UnusedJavaScript => "Unused JavaScript",
            Audit::JavaScriptTime => "Slow JavaScript Execution",
            Audit::MainThread => "Busy Main Thread",
            Audit::NetworkPayload => "Very Large Downloads",
            Audit::LayoutShifts => "Layout Shifts",
            Audit::DocumentLatency => "Slow Document Response",
            Audit::DomSize => "Large DOM",
            Audit::FontDisplay => "Text Hidden While Fonts Load",
            Audit::ImageDelivery => "Images Larger Than Needed",
            Audit::LegacyJavaScript => "Legacy JavaScript",
            Audit::DependencyTree => "Long Request Chains",
            Audit::RenderBlocking => "Render Blocking Requests",
            Audit::CacheLifetimes => "Short Cache Lifetimes",
            Audit::LcpDiscovery => "Late LCP Image Request",
            Audit::ForcedReflow => "Forced Reflow",
            Audit::DuplicatedJavaScript => "Duplicated JavaScript",
        }
    }

    /// Whether Lighthouse counts it among its insights; the others are diagnostics.
    pub fn is_insight(self) -> bool {
        self.id().ends_with("-insight")
    }

    /// The id of its report.
    pub fn report(self) -> &'static str {
        match self {
            Audit::MinifyCss => "pagespeed_css_not_minified",
            Audit::MinifyJavaScript => "pagespeed_javascript_not_minified",
            Audit::UnusedCss => "pagespeed_unused_css",
            Audit::UnusedJavaScript => "pagespeed_unused_javascript",
            Audit::JavaScriptTime => "pagespeed_slow_javascript",
            Audit::MainThread => "pagespeed_busy_main_thread",
            Audit::NetworkPayload => "pagespeed_large_downloads",
            Audit::LayoutShifts => "pagespeed_layout_shifts",
            Audit::DocumentLatency => "pagespeed_slow_document",
            Audit::DomSize => "pagespeed_large_dom",
            Audit::FontDisplay => "pagespeed_hidden_text",
            Audit::ImageDelivery => "pagespeed_large_images",
            Audit::LegacyJavaScript => "pagespeed_legacy_javascript",
            Audit::DependencyTree => "pagespeed_request_chains",
            Audit::RenderBlocking => "pagespeed_render_blocking",
            Audit::CacheLifetimes => "pagespeed_short_cache",
            Audit::LcpDiscovery => "pagespeed_late_lcp_image",
            Audit::ForcedReflow => "pagespeed_forced_reflow",
            Audit::DuplicatedJavaScript => "pagespeed_duplicated_javascript",
        }
    }

    /// Whether what it would save counts toward the page's total savings. The rest measure time
    /// or size without saying what a fix would save, or (caching) only save on the next visit.
    fn saves(self) -> bool {
        matches!(
            self,
            Audit::MinifyCss
                | Audit::MinifyJavaScript
                | Audit::UnusedCss
                | Audit::UnusedJavaScript
                | Audit::FontDisplay
                | Audit::ImageDelivery
                | Audit::LegacyJavaScript
                | Audit::RenderBlocking
                | Audit::DuplicatedJavaScript
        )
    }
}

/// What a measurement counts, which says how it's written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    /// 0 to 100.
    Score,
    Milliseconds,
    Bytes,
    Count,
    /// A layout shift: no unit, small decimals.
    Shift,
    /// Good, Needs Improvement or Poor.
    Rating,
    /// Pass or Fail.
    Check,
}

/// Where in the API's answer a measurement is read from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    /// A category's score.
    Category(&'static str),
    /// A lab measurement: the audit's number.
    Lab(&'static str),
    /// How good a lab measurement is, 0 to 100.
    LabScore(&'static str),
    /// Good to Poor, from an audit's score.
    LabRating(Audit),
    SavedBytes(Audit),
    SavedMs(Audit),
    TotalSavedBytes,
    TotalSavedMs,
    /// How many requests the page made, of these types (all, when none is given).
    Requests(Kind),
    /// How many bytes they downloaded.
    Downloaded(Kind),
    /// Field data of the page, or of its whole origin: the 75th percentile.
    Field(Reach, Vital),
    FieldRating(Reach, Vital),
    /// Whether the Core Web Vitals are all good.
    Vitals(Reach),
    /// One line of an audit's checklist.
    Line(Audit, &'static str),
    DomElements,
    /// When the last request of the longest critical chain ended.
    ChainMs,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    All,
    Type(&'static str),
    /// Every type without a measurement of its own.
    Rest,
    ThirdParty,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reach {
    Page,
    Origin,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Vital {
    Lcp,
    Inp,
    Cls,
    Fcp,
    Ttfb,
}

impl Vital {
    fn key(self) -> &'static str {
        match self {
            Vital::Lcp => "LARGEST_CONTENTFUL_PAINT_MS",
            Vital::Inp => "INTERACTION_TO_NEXT_PAINT",
            Vital::Cls => "CUMULATIVE_LAYOUT_SHIFT_SCORE",
            Vital::Fcp => "FIRST_CONTENTFUL_PAINT_MS",
            Vital::Ttfb => "EXPERIMENTAL_TIME_TO_FIRST_BYTE",
        }
    }
}

/// One measurement: its id in settings and saved crawls, where it's listed, its heading, its unit
/// and where it comes from.
pub struct MetricInfo {
    pub id: &'static str,
    pub group: &'static str,
    pub label: &'static str,
    pub unit: Unit,
    /// Shown until the person chooses otherwise.
    shown: bool,
    from: Source,
}

const fn metric(id: &'static str, group: &'static str, label: &'static str, unit: Unit, shown: bool, from: Source) -> MetricInfo {
    MetricInfo { id, group, label, unit, shown, from }
}

const SUMMARY: &str = "Summary";
const PAGE: &str = "Real Visitors: This Page";
const ORIGIN: &str = "Real Visitors: Whole Site";
const LAB: &str = "Test Load";
const SAVINGS: &str = "Savings";
const CHECKS: &str = "Checks";

/// The groups that measure the page itself; the others belong to an audit.
pub const PAGE_GROUPS: [&str; 4] = [SUMMARY, PAGE, ORIGIN, LAB];

/// Every measurement, in the order the groups and columns list them.
pub const METRICS: &[MetricInfo] = {
    use Audit as A;
    use Kind as K;
    use Reach::{Origin, Page};
    use Source as F;
    use Unit as U;
    use Vital as V;
    &[
        metric("performance_score", SUMMARY, "Performance Score", U::Score, true, F::Category("performance")),
        metric("accessibility_score", SUMMARY, "Accessibility Score", U::Score, false, F::Category("accessibility")),
        metric("savings_bytes", SUMMARY, "Total Savings (Bytes)", U::Bytes, true, F::TotalSavedBytes),
        metric("savings_ms", SUMMARY, "Total Savings (ms)", U::Milliseconds, true, F::TotalSavedMs),
        metric("requests", SUMMARY, "Requests", U::Count, true, F::Requests(K::All)),
        metric("page_bytes", SUMMARY, "Page Size (Bytes)", U::Bytes, true, F::Downloaded(K::All)),
        metric("html_bytes", SUMMARY, "HTML (Bytes)", U::Bytes, true, F::Downloaded(K::Type("Document"))),
        metric("html_count", SUMMARY, "HTML Requests", U::Count, true, F::Requests(K::Type("Document"))),
        metric("image_bytes", SUMMARY, "Images (Bytes)", U::Bytes, true, F::Downloaded(K::Type("Image"))),
        metric("image_count", SUMMARY, "Image Requests", U::Count, true, F::Requests(K::Type("Image"))),
        metric("css_bytes", SUMMARY, "CSS (Bytes)", U::Bytes, true, F::Downloaded(K::Type("Stylesheet"))),
        metric("css_count", SUMMARY, "CSS Requests", U::Count, true, F::Requests(K::Type("Stylesheet"))),
        metric("javascript_bytes", SUMMARY, "JavaScript (Bytes)", U::Bytes, true, F::Downloaded(K::Type("Script"))),
        metric("javascript_count", SUMMARY, "JavaScript Requests", U::Count, true, F::Requests(K::Type("Script"))),
        metric("font_bytes", SUMMARY, "Fonts (Bytes)", U::Bytes, true, F::Downloaded(K::Type("Font"))),
        metric("font_count", SUMMARY, "Font Requests", U::Count, true, F::Requests(K::Type("Font"))),
        metric("media_bytes", SUMMARY, "Media (Bytes)", U::Bytes, true, F::Downloaded(K::Type("Media"))),
        metric("media_count", SUMMARY, "Media Requests", U::Count, true, F::Requests(K::Type("Media"))),
        metric("other_bytes", SUMMARY, "Other (Bytes)", U::Bytes, true, F::Downloaded(K::Rest)),
        metric("other_count", SUMMARY, "Other Requests", U::Count, true, F::Requests(K::Rest)),
        metric("third_party_bytes", SUMMARY, "Third Party (Bytes)", U::Bytes, true, F::Downloaded(K::ThirdParty)),
        metric("third_party_count", SUMMARY, "Third Party Requests", U::Count, true, F::Requests(K::ThirdParty)),
        metric("field_vitals", PAGE, "Core Web Vitals", U::Check, true, F::Vitals(Page)),
        metric("field_lcp", PAGE, "Visitors' LCP (ms)", U::Milliseconds, true, F::Field(Page, V::Lcp)),
        metric("field_lcp_rating", PAGE, "Visitors' LCP Rating", U::Rating, true, F::FieldRating(Page, V::Lcp)),
        metric("field_inp", PAGE, "Visitors' INP (ms)", U::Milliseconds, true, F::Field(Page, V::Inp)),
        metric("field_inp_rating", PAGE, "Visitors' INP Rating", U::Rating, true, F::FieldRating(Page, V::Inp)),
        metric("field_cls", PAGE, "Visitors' CLS", U::Shift, true, F::Field(Page, V::Cls)),
        metric("field_cls_rating", PAGE, "Visitors' CLS Rating", U::Rating, true, F::FieldRating(Page, V::Cls)),
        metric("field_fcp", PAGE, "Visitors' FCP (ms)", U::Milliseconds, true, F::Field(Page, V::Fcp)),
        metric("field_fcp_rating", PAGE, "Visitors' FCP Rating", U::Rating, true, F::FieldRating(Page, V::Fcp)),
        metric("field_ttfb", PAGE, "Visitors' TTFB (ms)", U::Milliseconds, true, F::Field(Page, V::Ttfb)),
        metric("field_ttfb_rating", PAGE, "Visitors' TTFB Rating", U::Rating, true, F::FieldRating(Page, V::Ttfb)),
        metric("origin_vitals", ORIGIN, "Site Core Web Vitals", U::Check, false, F::Vitals(Origin)),
        metric("origin_lcp", ORIGIN, "Site LCP (ms)", U::Milliseconds, false, F::Field(Origin, V::Lcp)),
        metric("origin_lcp_rating", ORIGIN, "Site LCP Rating", U::Rating, false, F::FieldRating(Origin, V::Lcp)),
        metric("origin_inp", ORIGIN, "Site INP (ms)", U::Milliseconds, false, F::Field(Origin, V::Inp)),
        metric("origin_inp_rating", ORIGIN, "Site INP Rating", U::Rating, false, F::FieldRating(Origin, V::Inp)),
        metric("origin_cls", ORIGIN, "Site CLS", U::Shift, false, F::Field(Origin, V::Cls)),
        metric("origin_cls_rating", ORIGIN, "Site CLS Rating", U::Rating, false, F::FieldRating(Origin, V::Cls)),
        metric("origin_fcp", ORIGIN, "Site FCP (ms)", U::Milliseconds, false, F::Field(Origin, V::Fcp)),
        metric("origin_fcp_rating", ORIGIN, "Site FCP Rating", U::Rating, false, F::FieldRating(Origin, V::Fcp)),
        metric("origin_ttfb", ORIGIN, "Site TTFB (ms)", U::Milliseconds, false, F::Field(Origin, V::Ttfb)),
        metric("origin_ttfb_rating", ORIGIN, "Site TTFB Rating", U::Rating, false, F::FieldRating(Origin, V::Ttfb)),
        metric("fcp", LAB, "First Contentful Paint (ms)", U::Milliseconds, true, F::Lab("first-contentful-paint")),
        metric("fcp_score", LAB, "First Contentful Paint Score", U::Score, false, F::LabScore("first-contentful-paint")),
        metric("speed_index", LAB, "Speed Index (ms)", U::Milliseconds, true, F::Lab("speed-index")),
        metric("speed_index_score", LAB, "Speed Index Score", U::Score, false, F::LabScore("speed-index")),
        metric("lcp", LAB, "Largest Contentful Paint (ms)", U::Milliseconds, true, F::Lab("largest-contentful-paint")),
        metric("lcp_score", LAB, "Largest Contentful Paint Score", U::Score, false, F::LabScore("largest-contentful-paint")),
        metric("tti", LAB, "Time to Interactive (ms)", U::Milliseconds, true, F::Lab("interactive")),
        metric("tti_score", LAB, "Time to Interactive Score", U::Score, false, F::LabScore("interactive")),
        metric("max_fid", LAB, "Max Potential First Input Delay (ms)", U::Milliseconds, true, F::Lab("max-potential-fid")),
        metric("max_fid_score", LAB, "Max Potential First Input Delay Score", U::Score, false, F::LabScore("max-potential-fid")),
        metric("tbt", LAB, "Total Blocking Time (ms)", U::Milliseconds, true, F::Lab("total-blocking-time")),
        metric("tbt_score", LAB, "Total Blocking Time Score", U::Score, false, F::LabScore("total-blocking-time")),
        metric("cls", LAB, "Cumulative Layout Shift", U::Shift, true, F::Lab("cumulative-layout-shift")),
        metric("cls_score", LAB, "Cumulative Layout Shift Score", U::Score, false, F::LabScore("cumulative-layout-shift")),
        metric("minify_css_bytes", SAVINGS, "Minified CSS Would Save (Bytes)", U::Bytes, true, F::SavedBytes(A::MinifyCss)),
        metric("minify_css_ms", SAVINGS, "Minified CSS Would Save (ms)", U::Milliseconds, true, F::SavedMs(A::MinifyCss)),
        metric("minify_javascript_bytes", SAVINGS, "Minified JavaScript Would Save (Bytes)", U::Bytes, true, F::SavedBytes(A::MinifyJavaScript)),
        metric("minify_javascript_ms", SAVINGS, "Minified JavaScript Would Save (ms)", U::Milliseconds, true, F::SavedMs(A::MinifyJavaScript)),
        metric("unused_css_bytes", SAVINGS, "Unused CSS (Bytes)", U::Bytes, true, F::SavedBytes(A::UnusedCss)),
        metric("unused_css_ms", SAVINGS, "Unused CSS (ms)", U::Milliseconds, true, F::SavedMs(A::UnusedCss)),
        metric("unused_javascript_bytes", SAVINGS, "Unused JavaScript (Bytes)", U::Bytes, true, F::SavedBytes(A::UnusedJavaScript)),
        metric("unused_javascript_ms", SAVINGS, "Unused JavaScript (ms)", U::Milliseconds, true, F::SavedMs(A::UnusedJavaScript)),
        metric("images_bytes", SAVINGS, "Smaller Images Would Save (Bytes)", U::Bytes, true, F::SavedBytes(A::ImageDelivery)),
        metric("cache_bytes", SAVINGS, "Longer Caching Would Save (Bytes)", U::Bytes, true, F::SavedBytes(A::CacheLifetimes)),
        metric("legacy_javascript_bytes", SAVINGS, "Legacy JavaScript (Bytes)", U::Bytes, true, F::SavedBytes(A::LegacyJavaScript)),
        metric("duplicated_javascript_bytes", SAVINGS, "Duplicated JavaScript (Bytes)", U::Bytes, true, F::SavedBytes(A::DuplicatedJavaScript)),
        metric("render_blocking_ms", SAVINGS, "Render Blocking Requests (ms)", U::Milliseconds, true, F::SavedMs(A::RenderBlocking)),
        metric("font_display_ms", SAVINGS, "Text Hidden by Fonts (ms)", U::Milliseconds, true, F::SavedMs(A::FontDisplay)),
        metric("javascript_ms", CHECKS, "JavaScript Execution (ms)", U::Milliseconds, true, F::Lab("bootup-time")),
        metric("javascript_rating", CHECKS, "JavaScript Execution Rating", U::Rating, true, F::LabRating(A::JavaScriptTime)),
        metric("main_thread_ms", CHECKS, "Main Thread Work (ms)", U::Milliseconds, true, F::Lab("mainthread-work-breakdown")),
        metric("main_thread_rating", CHECKS, "Main Thread Work Rating", U::Rating, true, F::LabRating(A::MainThread)),
        metric("dom_elements", CHECKS, "DOM Elements", U::Count, true, F::DomElements),
        metric("chain_ms", CHECKS, "Longest Request Chain (ms)", U::Milliseconds, true, F::ChainMs),
        metric("no_redirects", CHECKS, "No Redirects", U::Check, true, F::Line(A::DocumentLatency, "noRedirects")),
        metric("fast_server", CHECKS, "Server Responds Quickly", U::Check, true, F::Line(A::DocumentLatency, "serverResponseIsFast")),
        metric("compressed", CHECKS, "Text Compression", U::Check, true, F::Line(A::DocumentLatency, "usesCompression")),
        metric("lcp_in_html", CHECKS, "LCP Image Found in HTML", U::Check, true, F::Line(A::LcpDiscovery, "requestDiscoverable")),
        metric("lcp_priority", CHECKS, "LCP Image Has High Priority", U::Check, true, F::Line(A::LcpDiscovery, "priorityHinted")),
        metric("lcp_eager", CHECKS, "LCP Image Not Lazy Loaded", U::Check, true, F::Line(A::LcpDiscovery, "eagerlyLoaded")),
    ]
};

/// A measurement, by its place in [`METRICS`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Metric(u8);

impl Unit {
    /// `v` as the tables write it.
    fn text(self, v: f64) -> String {
        match self {
            Unit::Score | Unit::Milliseconds | Unit::Bytes | Unit::Count => format!("{v:.0}"),
            Unit::Shift => format!("{v:.3}"),
            Unit::Rating if v >= GOOD => "Good".into(),
            Unit::Rating if v >= NEEDS_IMPROVEMENT => "Needs Improvement".into(),
            Unit::Rating => "Poor".into(),
            Unit::Check => if v > 0.0 { "Pass" } else { "Fail" }.into(),
        }
    }
}

impl Metric {
    pub fn all() -> impl Iterator<Item = Metric> {
        (0..METRICS.len() as u8).map(Metric)
    }

    pub fn from_id(id: &str) -> Option<Metric> {
        Metric::all().find(|m| m.info().id == id)
    }

    pub fn info(self) -> &'static MetricInfo {
        // Only `all` makes a Metric, so its index is always in the table.
        #[allow(clippy::indexing_slicing, reason = "only `all` makes a Metric, from the table's own indices")]
        &METRICS[usize::from(self.0)]
    }

    /// Whether the column sorts and lines up as a number.
    pub fn numeric(self) -> bool {
        !matches!(self.info().unit, Unit::Rating | Unit::Check)
    }

    /// `v` as the tables write it.
    pub fn text(self, v: f64) -> String {
        self.info().unit.text(v)
    }
}

impl Serialize for Metric {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.info().id)
    }
}

/// The scores (0 to 1) from which Lighthouse calls a result good, and from which middling.
const GOOD: f64 = 0.9;
const NEEDS_IMPROVEMENT: f64 = 0.5;

/// Why there is no PageSpeed data for a page that was asked about.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Failure {
    /// The page sent the test to another URL, so the numbers would be that URL's.
    Redirected(String),
    /// The answer held no report.
    NoData,
    /// The API refused or failed; its own words.
    Api(String),
    /// No answer came; the reason.
    Connection(String),
}

impl Failure {
    pub fn text(&self) -> String {
        match self {
            Failure::Redirected(to) => format!("Redirected to {to}"),
            Failure::NoData => "No data in the answer".into(),
            Failure::Api(why) | Failure::Connection(why) => why.clone(),
        }
    }
}

/// One line of what an audit found: a file, an element or a kind of work, and what it costs.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Row {
    /// How far it's set in: what belongs to a line, or a step of a request chain, is one deeper.
    #[serde(skip_serializing_if = "is_zero")]
    pub depth: u16,
    pub item: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bytes: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub saved_bytes: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub saved_ms: Option<f64>,
    /// How long it took, for audits that time work rather than say what a fix would save.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ms: Option<f64>,
    /// Everything else the report says, in its words.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub more: String,
}

fn is_zero(n: &u16) -> bool {
    *n == 0
}

impl Row {
    /// The column names of [`Row::cells`].
    pub const HEADERS: [&str; 6] = ["Item", "Size (Bytes)", "Savings (Bytes)", "Savings (ms)", "Time (ms)", "Details"];

    /// The line as the details tab and the reports write it.
    pub fn cells(&self) -> [String; 6] {
        let n = |v: Option<f64>| v.map(|v| format!("{v:.0}")).unwrap_or_default();
        let item = format!("{}{}", "\u{2003}".repeat(usize::from(self.depth)), self.item);
        [item, n(self.bytes), n(self.saved_bytes), n(self.saved_ms), n(self.ms), self.more.clone()]
    }

    /// Takes a value of a report's table into the field it belongs to, by its key.
    fn take(&mut self, key: &str, label: &str, kind: &str, v: &Value) {
        let number = v.as_f64().or_else(|| v["value"].as_f64());
        let field = match key {
            "totalBytes" | "transferSize" | "sourceBytes" | "sourceTransferBytes" => &mut self.bytes,
            "wastedBytes" | "sourceWastedBytes" => &mut self.saved_bytes,
            "wastedMs" => &mut self.saved_ms,
            "total" | "duration" | "reflowTime" | "mainThreadTime" => &mut self.ms,
            _ => {
                let text = match number {
                    Some(n) if kind == "ms" || kind == "timespanMs" => format!("{n:.0} ms"),
                    Some(n) => format!("{}", (n * 1000.0).round() / 1000.0),
                    None => text_of(v),
                };
                if !text.is_empty() {
                    self.say(label, &text);
                }
                return;
            }
        };
        *field = number;
    }

    fn say(&mut self, label: &str, text: &str) {
        if !self.more.is_empty() {
            self.more.push_str("; ");
        }
        if !label.is_empty() {
            self.more.push_str(label);
            self.more.push_str(": ");
        }
        self.more.push_str(text);
    }
}

/// What fixing an audit would save on a page; none where the report doesn't say.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Saved {
    pub bytes: Option<f64>,
    pub ms: Option<f64>,
}

/// What the API said about one page.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PageSpeed {
    pub strategy: Strategy,
    /// Set when there are no measurements.
    pub failure: Option<Failure>,
    /// The measurements there are, by id.
    pub values: BTreeMap<String, f64>,
    /// The audits the page fails.
    pub failed: Vec<Audit>,
    /// The scores of those, 0 to 1. Older files don't have them.
    pub scores: BTreeMap<Audit, f64>,
    /// What the failed audits found, and which parts of files went unused even if few.
    pub rows: BTreeMap<Audit, Vec<Row>>,
}

impl PageSpeed {
    pub fn failed(strategy: Strategy, why: Failure) -> PageSpeed {
        PageSpeed { strategy, failure: Some(why), ..PageSpeed::default() }
    }

    pub fn status(&self) -> String {
        self.failure.as_ref().map_or_else(|| "Success".into(), Failure::text)
    }

    pub fn value(&self, m: Metric) -> Option<f64> {
        self.value_of(m.info().id)
    }

    pub fn value_of(&self, id: &str) -> Option<f64> {
        self.values.get(id).copied()
    }

    /// A failed audit's score.
    pub fn score(&self, a: Audit) -> Option<f64> {
        self.scores.get(&a).copied()
    }

    /// Reads the API's answer about `address`.
    pub fn read(answer: &str, address: &str, strategy: Strategy) -> PageSpeed {
        let Ok(v) = serde_json::from_str::<Value>(answer) else { return PageSpeed::failed(strategy, Failure::NoData) };
        let report = at(&v, &["lighthouseResult"]);
        if !report["audits"].is_object() {
            return PageSpeed::failed(strategy, Failure::NoData);
        }
        if let Some(why) = at(report, &["runtimeError", "message"]).as_str().filter(|w| !w.is_empty()) {
            return PageSpeed::failed(strategy, Failure::Api(why.into()));
        }
        // `finalUrl` is gone from newer reports, which name the loaded document instead.
        if let Some(to) = report["finalUrl"].as_str().or_else(|| report["mainDocumentUrl"].as_str())
            && !same_page(to, address)
        {
            return PageSpeed::failed(strategy, Failure::Redirected(to.into()));
        }
        let answer = Answer { whole: &v, audits: &report["audits"], report };
        let values = METRICS.iter().filter_map(|m| answer.value(m.from).filter(|n| n.is_finite()).map(|n| (m.id.to_string(), n))).collect();
        let scores: BTreeMap<Audit, f64> = Audit::ALL.into_iter().filter_map(|a| answer.score(a.id()).filter(|s| *s < GOOD).map(|s| (a, s))).collect();
        let failed: Vec<Audit> = Audit::ALL.into_iter().filter(|a| scores.contains_key(a)).collect();
        let listed = |a: &Audit| failed.contains(a) || matches!(a, Audit::UnusedCss | Audit::UnusedJavaScript);
        let rows = Audit::ALL.into_iter().filter(listed).map(|a| (a, answer.rows(a))).filter(|(_, r)| !r.is_empty()).collect();
        PageSpeed { strategy, failure: None, values, failed, scores, rows }
    }

    pub fn saved(&self, a: Audit) -> Saved {
        let of = |from: Source| METRICS.iter().find(|m| m.from == from).and_then(|m| self.values.get(m.id).copied());
        Saved { bytes: of(Source::SavedBytes(a)), ms: of(Source::SavedMs(a)) }
    }
}

/// Whether two URLs name the same page: alike but for their fragment.
fn same_page(a: &str, b: &str) -> bool {
    let parts = |s: &str| {
        url::Url::parse(s).ok().map(|mut u| {
            u.set_fragment(None);
            u.to_string()
        })
    };
    a == b || (parts(a).is_some() && parts(a) == parts(b))
}

/// Null, what a report gives for a key it lacks.
static NULL: Value = Value::Null;

/// What `v` holds at `keys`, one key after another. A missing key gives null, as `v[key]` does.
fn at<'v>(v: &'v Value, keys: &[&str]) -> &'v Value {
    keys.iter().fold(v, |cur, key| cur.get(*key).unwrap_or(&NULL))
}

struct Answer<'a> {
    whole: &'a Value,
    report: &'a Value,
    audits: &'a Value,
}

impl<'a> Answer<'a> {
    /// An audit's score, 0 to 1; none when it didn't apply or only informs.
    fn score(&self, audit: &str) -> Option<f64> {
        at(self.audits, &[audit, "score"]).as_f64()
    }

    fn items(&self, audit: &str) -> &'a [Value] {
        at(self.audits, &[audit, "details", "items"]).as_array().map_or(&[], Vec::as_slice)
    }

    fn value(&self, from: Source) -> Option<f64> {
        match from {
            Source::Category(c) => at(self.report, &["categories", c, "score"]).as_f64().map(|s| (s * 100.0).round()),
            Source::Lab(a) => at(self.audits, &[a, "numericValue"]).as_f64(),
            Source::LabScore(a) => self.score(a).map(|s| (s * 100.0).round()),
            Source::LabRating(a) => self.score(a.id()),
            Source::SavedBytes(a) => self.saved(a, "overallSavingsBytes", "wastedBytes"),
            Source::SavedMs(a) => self.saved(a, "overallSavingsMs", "wastedMs"),
            Source::TotalSavedBytes => self.all_saved("overallSavingsBytes", "wastedBytes"),
            Source::TotalSavedMs => self.all_saved("overallSavingsMs", "wastedMs"),
            Source::Requests(k) => self.requests(k).map(|r| r.len() as f64),
            Source::Downloaded(k) => self.requests(k).map(|r| total(r.iter().filter_map(|i| i["transferSize"].as_f64()))),
            // The API gives a layout shift as a whole number of hundredths.
            Source::Field(r, v) => self.field(r, v)?["percentile"].as_f64().map(|p| if v == Vital::Cls { p / 100.0 } else { p }),
            Source::FieldRating(r, v) => self.rating(r, v),
            Source::Vitals(r) => {
                // Pages few people click on have no INP; the other two decide then.
                let (lcp, cls) = (self.rating(r, Vital::Lcp)?, self.rating(r, Vital::Cls)?);
                let worst = lcp.min(cls).min(self.rating(r, Vital::Inp).unwrap_or(1.0));
                Some(f64::from(u8::from(worst >= GOOD)))
            }
            Source::Line(a, key) => self.line(a, key).map(|b| f64::from(u8::from(b))),
            Source::DomElements => self
                .items(Audit::DomSize.id())
                .iter()
                .find(|i| i["node"].is_null())
                .and_then(|i| at(i, &["value", "value"]).as_f64())
                .or_else(|| at(self.audits, &[Audit::DomSize.id(), "numericValue"]).as_f64()),
            Source::ChainMs => {
                let chains = self.items(Audit::DependencyTree.id()).iter().map(|i| at(i, &["value", "chains"])).find(|c| c.is_object())?;
                longest_chain(chains)
            }
        }
    }

    /// What fixing an audit would save: the report's own total, or its rows added up.
    fn saved(&self, a: Audit, total_key: &str, row: &str) -> Option<f64> {
        let audit = &self.audits[a.id()];
        audit["score"].as_f64()?;
        let rows = || {
            let items = self.items(a.id());
            let of = items.iter().filter_map(|i| i[row].as_f64());
            (items.is_empty() || items.iter().any(|i| i[row].is_number())).then(|| total(of))
        };
        at(audit, &["details", total_key]).as_f64().or_else(rows)
    }

    fn all_saved(&self, total_key: &str, row: &str) -> Option<f64> {
        let all: Vec<f64> = Audit::ALL.into_iter().filter(|a| a.saves()).filter_map(|a| self.saved(a, total_key, row)).collect();
        (!all.is_empty()).then(|| total(all.into_iter()))
    }

    fn requests(&self, kind: Kind) -> Option<Vec<&'a Value>> {
        let all = at(self.audits, &["network-requests", "details", "items"]).as_array()?;
        let own: Vec<&str> = self.report["entities"]
            .as_array()
            .map_or(Vec::new(), |e| e.iter().filter(|e| e["isFirstParty"].as_bool() == Some(true)).filter_map(|e| e["name"].as_str()).collect());
        if kind == Kind::ThirdParty && own.is_empty() {
            return None;
        }
        let keep = |i: &&Value| {
            let t = i["resourceType"].as_str().unwrap_or_default();
            match kind {
                Kind::All => true,
                Kind::Type(want) => t == want,
                Kind::Rest => !["Document", "Image", "Stylesheet", "Script", "Font", "Media"].contains(&t),
                Kind::ThirdParty => i["entity"].as_str().is_some_and(|e| !own.contains(&e)),
            }
        };
        Some(all.iter().filter(keep).collect())
    }

    fn field(&self, reach: Reach, v: Vital) -> Option<&'a Value> {
        let data = match reach {
            // Without enough visitors to the page the API repeats the origin's numbers here.
            Reach::Page => Some(&self.whole["loadingExperience"]).filter(|e| e["origin_fallback"].as_bool() != Some(true)),
            Reach::Origin => Some(&self.whole["originLoadingExperience"]),
        }?;
        Some(at(data, &["metrics", v.key()])).filter(|m| m.is_object())
    }

    fn rating(&self, reach: Reach, v: Vital) -> Option<f64> {
        match self.field(reach, v)?["category"].as_str()? {
            "FAST" => Some(1.0),
            "AVERAGE" => Some(NEEDS_IMPROVEMENT),
            "SLOW" => Some(0.0),
            _ => None,
        }
    }

    /// The lines of an audit's details, which come as a table, a checklist, a tree of requests or a
    /// list of those.
    fn rows(&self, a: Audit) -> Vec<Row> {
        let mut out = Vec::new();
        let mut open = vec![at(self.audits, &[a.id(), "details"])];
        // Parts are added to the end and taken from there, so each list is added backwards.
        while let Some(part) = open.pop() {
            if out.len() >= MAX_ROWS {
                break;
            }
            let items = &part["items"];
            if part["chains"].is_object() {
                chain_rows(&part["chains"], &mut out);
            } else if let Some(list) = items.as_object() {
                for line in list.values() {
                    let verdict = line["value"].as_bool().map(|b| Unit::Check.text(f64::from(u8::from(b))));
                    out.push(Row { item: text_of(&line["label"]), more: verdict.unwrap_or_default(), ..Row::default() });
                }
            } else if let Some(headings) = part["headings"].as_array().filter(|h| !h.is_empty()) {
                for i in items.as_array().into_iter().flatten() {
                    table_rows(headings, i, &mut out);
                }
            } else if let Some(list) = items.as_array() {
                open.extend(list.iter().rev());
            } else if part["type"] == "list-section" {
                open.push(&part["value"]);
            } else if part["type"] == "node" {
                out.push(Row { item: text_of(part), ..Row::default() });
            }
        }
        out.retain(|r| !r.item.is_empty());
        out.truncate(MAX_ROWS);
        out
    }

    /// One line of an audit's checklist, which is the audit's details or one of their parts.
    fn line(&self, a: Audit, key: &str) -> Option<bool> {
        let items = at(self.audits, &[a.id(), "details", "items"]);
        let found = |list: &Value| at(list, &[key, "value"]).as_bool();
        found(items).or_else(|| items.as_array()?.iter().find_map(|part| found(&part["items"])))
    }
}

/// Most lines kept of one audit, and most that belong to one of them.
const MAX_ROWS: usize = 100;
const MAX_PARTS: usize = 10;
/// Longest text kept in a line, in characters (an element's HTML can be a whole page).
const MAX_TEXT: usize = 500;

/// A report's value as text: plain, or an object that names an element, a place in a file or a link.
fn text_of(v: &Value) -> String {
    let line = v["line"].as_u64().map(|l| format!(":{}", l + 1)).unwrap_or_default();
    let text = ["snippet", "nodeLabel", "url", "text", "value"].iter().find_map(|k| v[*k].as_str()).or_else(|| v.as_str()).unwrap_or_default();
    format!("{}{line}", text.trim().chars().take(MAX_TEXT).collect::<String>())
}

/// A table's line, and those that belong to it.
fn table_rows(headings: &[Value], item: &Value, out: &mut Vec<Row>) {
    let columns: Vec<(&str, &str, &str)> = headings.iter().map(|h| heading(h, &h["label"])).collect();
    let mut row = table_row(&columns, item, 0);
    // Not a column everywhere, but the savings are worth knowing.
    row.saved_bytes = row.saved_bytes.or_else(|| item["wastedBytes"].as_f64());
    out.push(row);
    let columns: Vec<(&str, &str, &str)> = headings.iter().map(|h| heading(&h["subItemsHeading"], &h["label"])).collect();
    let parts = at(item, &["subItems", "items"]).as_array().into_iter().flatten();
    out.extend(parts.take(MAX_PARTS).map(|p| table_row(&columns, p, 1)).filter(|r| !r.item.is_empty()));
}

/// A column's key, label and kind of value.
fn heading<'a>(h: &'a Value, label: &'a Value) -> (&'a str, &'a str, &'a str) {
    (h["key"].as_str().unwrap_or_default(), label.as_str().unwrap_or_default(), h["valueType"].as_str().unwrap_or_default())
}

/// A line whose item is its URL, or else its first text; the other columns follow their kind.
fn table_row(columns: &[(&str, &str, &str)], item: &Value, depth: u16) -> Row {
    let says = |c: &&(&str, &str, &str)| !c.0.is_empty() && item[c.0].as_f64().is_none() && !text_of(&item[c.0]).is_empty();
    let named = columns.iter().filter(says).find(|c| c.2 == "url").or_else(|| columns.iter().find(says)).map(|c| c.0);
    let mut row = Row { depth, item: named.map(|k| text_of(&item[k])).unwrap_or_default(), ..Row::default() };
    for (key, label, kind) in columns.iter().filter(|c| !c.0.is_empty() && Some(c.0) != named) {
        row.take(key, label, kind, &item[*key]);
    }
    row
}

/// The links of one level of a tree of chains, last first.
fn links(level: &Value) -> impl Iterator<Item = &Value> {
    level.as_object().into_iter().flat_map(|o| o.values().rev())
}

/// The requests of a tree of chains, each under the one that asked for it.
fn chain_rows(chains: &Value, out: &mut Vec<Row>) {
    let mut open: Vec<(u16, &Value)> = links(chains).map(|l| (0, l)).collect();
    while let Some((depth, link)) = open.pop() {
        if out.len() >= MAX_ROWS {
            return;
        }
        out.push(Row {
            depth: depth.min(20),
            item: text_of(&link["url"]),
            bytes: link["transferSize"].as_f64(),
            ms: link["navStartToEndTime"].as_f64(),
            ..Row::default()
        });
        open.extend(links(&link["children"]).map(|l| (depth.saturating_add(1), l)));
    }
}

/// The sum, where none is 0 (`Iterator::sum` makes it -0, which would be written so).
fn total(of: impl Iterator<Item = f64>) -> f64 {
    of.fold(0.0, |a, b| a + b)
}

/// When the last request of a tree of chains ended, in ms. The tree is walked without recursion:
/// its depth comes from the answer.
fn longest_chain(chains: &Value) -> Option<f64> {
    let mut open: Vec<&Value> = vec![chains];
    let mut last: Option<f64> = None;
    while let Some(level) = open.pop() {
        for link in level.as_object().into_iter().flat_map(|o| o.values()) {
            if let Some(t) = link["navStartToEndTime"].as_f64() {
                last = Some(last.map_or(t, |l| l.max(t)));
            }
            open.push(&link["children"]);
        }
    }
    last
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn answer() -> Value {
        json!({
            "loadingExperience": {"metrics": {
                "LARGEST_CONTENTFUL_PAINT_MS": {"percentile": 1800, "category": "FAST"},
                "CUMULATIVE_LAYOUT_SHIFT_SCORE": {"percentile": 4, "category": "FAST"},
            }},
            "originLoadingExperience": {"metrics": {
                "LARGEST_CONTENTFUL_PAINT_MS": {"percentile": 5000, "category": "SLOW"},
                "CUMULATIVE_LAYOUT_SHIFT_SCORE": {"percentile": 4, "category": "FAST"},
            }},
            "lighthouseResult": {
                "finalUrl": "https://a.test/",
                "categories": {"performance": {"score": 0.57}},
                "entities": [{"name": "a.test", "isFirstParty": true}, {"name": "Tracker"}],
                "audits": {
                    "unused-javascript": {"score": 0.5, "details": {"overallSavingsBytes": 1000, "overallSavingsMs": 300, "items": []}},
                    "image-delivery-insight": {"score": 0, "details": {"items": [{"wastedBytes": 10}, {"wastedBytes": 20}]}},
                    "unminified-css": {"score": 1, "details": {"overallSavingsBytes": 0, "items": []}},
                    "font-display-insight": {"score": null},
                    "document-latency-insight": {"score": 0.5, "details": {"items": {"usesCompression": {"value": false}}}},
                    "lcp-discovery-insight": {"score": 1, "details": {"items": [{"items": {"eagerlyLoaded": {"value": true}}}, {"type": "node"}]}},
                    "network-dependency-tree-insight": {"score": 1, "details": {"items": [{"value": {"chains": {
                        "1": {"navStartToEndTime": 100, "children": {"2": {"navStartToEndTime": 900, "children": {}}}},
                        "3": {"navStartToEndTime": 400}
                    }}}]}},
                    "network-requests": {"details": {"items": [
                        {"resourceType": "Document", "transferSize": 100, "entity": "a.test"},
                        {"resourceType": "Script", "transferSize": 50, "entity": "Tracker"},
                        {"resourceType": "XHR", "transferSize": 5, "entity": "a.test"}
                    ]}}
                }
            }
        })
    }

    fn read(v: &Value, address: &str) -> PageSpeed {
        PageSpeed::read(&v.to_string(), address, Strategy::Mobile)
    }

    fn get(p: &PageSpeed, id: &str) -> Option<f64> {
        p.value(Metric::from_id(id).expect(id))
    }

    #[test]
    fn an_answer_gives_its_savings_requests_and_failed_audits() {
        let p = read(&answer(), "https://a.test/");
        assert_eq!(p.failure, None);
        // The report's own total, and rows added up where it has none.
        assert_eq!(get(&p, "unused_javascript_bytes"), Some(1000.0));
        assert_eq!(get(&p, "images_bytes"), Some(30.0));
        assert_eq!(get(&p, "savings_bytes"), Some(1030.0));
        assert_eq!(get(&p, "font_display_ms"), None, "an audit that didn't apply has no number");
        assert_eq!((get(&p, "requests"), get(&p, "page_bytes")), (Some(3.0), Some(155.0)));
        assert_eq!((get(&p, "other_count"), get(&p, "third_party_bytes")), (Some(1.0), Some(50.0)));
        assert_eq!(get(&p, "font_bytes").map(|v| Metric::all().next().expect("one").text(v)), Some("0".into()));
        assert_eq!(get(&p, "chain_ms"), Some(900.0));
        assert_eq!((get(&p, "compressed"), get(&p, "lcp_eager")), (Some(0.0), Some(1.0)));
        assert_eq!(p.failed, [Audit::UnusedJavaScript, Audit::DocumentLatency, Audit::ImageDelivery]);
        assert_eq!(p.failed.iter().map(|a| p.score(*a)).collect::<Vec<_>>(), [Some(0.5), Some(0.5), Some(0.0)]);
        assert_eq!(p.score(Audit::MinifyCss), None, "a passed audit has none");
    }

    #[test]
    fn each_kind_of_details_becomes_lines() {
        let mut v = answer();
        let audits = &mut v["lighthouseResult"]["audits"];
        audits["image-delivery-insight"]["details"] = json!({"type": "table",
            "headings": [
                {"key": "node", "valueType": "node", "label": ""},
                {"key": "url", "valueType": "url", "label": "URL", "subItemsHeading": {"key": "reason", "valueType": "text"}},
                {"key": "wastedBytes", "valueType": "bytes", "label": "Est Savings", "subItemsHeading": {"key": "wastedBytes"}}
            ],
            "items": [{"node": {"type": "node", "snippet": "<img>"}, "url": "https://a.test/i.png", "wastedBytes": 30,
                       "subItems": {"items": [{"reason": "Too large", "wastedBytes": 20}]}}]});
        audits["network-dependency-tree-insight"]["score"] = json!(0);
        let p = read(&v, "https://a.test/");
        let lines = |a: Audit| p.rows.get(&a).cloned().unwrap_or_default();
        let images = lines(Audit::ImageDelivery);
        assert_eq!((images[0].item.as_str(), images[0].saved_bytes, images[0].more.as_str()), ("https://a.test/i.png", Some(30.0), "<img>"));
        assert_eq!((images[1].depth, images[1].item.as_str(), images[1].saved_bytes), (1, "Too large", Some(20.0)));
        assert_eq!(p.saved(Audit::ImageDelivery), Saved { bytes: Some(30.0), ms: None });
        // The stand-in chains have no URLs, so nothing names their lines.
        assert!(lines(Audit::DependencyTree).is_empty());
        assert!(!p.rows.contains_key(&Audit::LcpDiscovery), "an audit that passes has no lines");
    }

    #[test]
    fn deep_and_endless_details_are_cut_short() {
        let mut chain = json!({"url": "https://a.test/end"});
        for _ in 0..40 {
            chain = json!({"url": "https://a.test/link", "children": {"a": chain.clone()}});
        }
        let mut v = answer();
        v["lighthouseResult"]["audits"]["network-dependency-tree-insight"] =
            json!({"score": 0, "details": {"items": [{"type": "list-section", "value": {"type": "network-tree", "chains": {"a": chain}}}]}});
        let many: Vec<Value> = (0..5000).map(|i| json!({"url": format!("https://a.test/{i}"), "wastedBytes": 1})).collect();
        v["lighthouseResult"]["audits"]["unused-javascript"]["details"] =
            json!({"headings": [{"key": "url", "valueType": "url"}, {"key": "wastedBytes"}], "items": many});
        let p = read(&v, "https://a.test/");
        let chains = &p.rows[&Audit::DependencyTree];
        assert!(chains.len() > 40 && chains[1].depth > chains[0].depth);
        assert!(p.rows[&Audit::UnusedJavaScript].len() <= MAX_ROWS);
    }

    #[test]
    fn core_web_vitals_pass_without_inp_but_not_with_a_slow_one() {
        let mut v = answer();
        let p = read(&v, "https://a.test/");
        assert_eq!((get(&p, "field_vitals"), get(&p, "origin_vitals")), (Some(1.0), Some(0.0)));
        v["loadingExperience"]["metrics"]["INTERACTION_TO_NEXT_PAINT"] = json!({"percentile": 900, "category": "SLOW"});
        assert_eq!(get(&read(&v, "https://a.test/"), "field_vitals"), Some(0.0));
        // The origin's numbers standing in for the page's aren't the page's.
        v["loadingExperience"]["origin_fallback"] = json!(true);
        assert_eq!(get(&read(&v, "https://a.test/"), "field_vitals"), None);
    }

    #[test]
    fn a_redirected_test_or_an_empty_answer_gives_no_numbers() {
        let p = read(&answer(), "https://a.test/old");
        assert!(matches!(p.failure, Some(Failure::Redirected(_))) && p.values.is_empty() && p.failed.is_empty());
        assert_eq!(read(&answer(), "https://a.test/#top").failure, None);
        for odd in ["", "[]", "{\"lighthouseResult\": {\"audits\": 3}}", "null"] {
            assert_eq!(PageSpeed::read(odd, "https://a.test/", Strategy::Mobile).failure, Some(Failure::NoData), "{odd}");
        }
    }

    #[test]
    fn a_profile_with_an_unknown_measurement_still_loads() {
        let c: PageSpeedConfig = serde_json::from_str(r#"{"metrics": ["lcp", "from_the_future"]}"#).expect("loads");
        assert_eq!(c.metrics, [Metric::from_id("lcp").expect("lcp")]);
        let ids: std::collections::HashSet<&str> = METRICS.iter().map(|m| m.id).collect();
        assert_eq!(ids.len(), METRICS.len(), "each id names one measurement");
    }
}
