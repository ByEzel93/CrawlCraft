//! The Sitemaps menu's exports: which crawled URLs an XML sitemap lists, and what it says of each.
//! The format is the sitemaps protocol (<https://www.sitemaps.org/protocol.html>) with Google's
//! image and language-version extensions. Writing the files is the engine's.

use chrono::{DateTime, NaiveDate, SecondsFormat, Utc};
use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::page::{ContentKind, PageRecord};

/// The depths a priority or frequency is set for: 0 (the start page) to 4, then 5 and deeper.
pub const LEVELS: usize = 6;
/// The priorities that can be set.
pub const PRIORITIES: std::ops::RangeInclusive<f32> = 0.1..=1.0;

/// What `<lastmod>` is taken from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LastModified {
    Omit,
    /// The response's Last-Modified header; a page without one gets the time of the export.
    #[default]
    Header,
    /// [`SitemapExport::date`], for every URL.
    Date,
}

/// What `<changefreq>` is taken from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChangeFrequency {
    Omit,
    /// `monthly` for a page its Last-Modified header dates over 24 hours ago, else `daily`.
    #[default]
    Header,
    /// [`SitemapExport::frequencies`], by crawl depth.
    Depth,
}

/// The protocol's values for `<changefreq>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Frequency {
    Always,
    Hourly,
    Daily,
    Weekly,
    Monthly,
    Yearly,
    Never,
}

impl Frequency {
    pub const ALL: [Frequency; 7] =
        [Frequency::Always, Frequency::Hourly, Frequency::Daily, Frequency::Weekly, Frequency::Monthly, Frequency::Yearly, Frequency::Never];

    /// Its name; the sitemap's value is the same in lower case.
    pub fn label(self) -> &'static str {
        match self {
            Frequency::Always => "Always",
            Frequency::Hourly => "Hourly",
            Frequency::Daily => "Daily",
            Frequency::Weekly => "Weekly",
            Frequency::Monthly => "Monthly",
            Frequency::Yearly => "Yearly",
            Frequency::Never => "Never",
        }
    }
}

/// The choices of a sitemap export window. The pages sitemap and the images one keep their own.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SitemapExport {
    /// Pages that are left out unless asked for.
    pub noindex: bool,
    pub canonicalised: bool,
    /// Page 2 on of a series (with a `rel="prev"`).
    pub paginated: bool,
    /// PDFs (the images sitemap has none).
    pub pdfs: bool,
    /// URLs that never answered, or weren't fetched because of robots.txt.
    pub no_response: bool,
    /// Pages crawled although robots.txt disallows them (robots.txt ignored but reported).
    pub blocked_by_robots: bool,
    /// Pages answered with a 2xx. The other classes below list any kind of URL, not only pages.
    pub success: bool,
    pub redirection: bool,
    pub client_error: bool,
    pub server_error: bool,
    pub last_modified: LastModified,
    /// For [`LastModified::Date`]: `YYYY-MM-DD`, or a date and time with its time zone.
    pub date: String,
    pub priority: bool,
    pub priorities: [f32; LEVELS],
    pub change_frequency: ChangeFrequency,
    pub frequencies: [Frequency; LEVELS],
    /// List each page's images (the images sitemap always does).
    pub images: bool,
    /// Also images their response marks as noindex.
    pub noindex_images: bool,
    /// Leave out images with more than `max_image_inlinks` links to them, such as a logo.
    pub relevant_images: bool,
    pub max_image_inlinks: u32,
    /// Regexes; an image on another host is listed when its whole address matches one.
    pub external_images: Vec<String>,
    /// List each page's language versions.
    pub hreflang: bool,
    /// A file for each segment (and for the pages in none), with an index, when there are segments.
    pub by_segment: bool,
}

impl Default for SitemapExport {
    fn default() -> Self {
        SitemapExport {
            noindex: false,
            canonicalised: false,
            paginated: false,
            pdfs: false,
            no_response: false,
            blocked_by_robots: false,
            success: true,
            redirection: false,
            client_error: false,
            server_error: false,
            last_modified: LastModified::default(),
            date: String::new(),
            priority: true,
            priorities: [1.0, 0.9, 0.8, 0.7, 0.6, 0.5],
            change_frequency: ChangeFrequency::default(),
            frequencies: [Frequency::Daily; LEVELS],
            images: false,
            noindex_images: false,
            relevant_images: true,
            max_image_inlinks: 10,
            external_images: Vec::new(),
            hreflang: false,
            by_segment: false,
        }
    }
}

impl SitemapExport {
    /// What has to be fixed before the choices can be used.
    pub fn errors(&self) -> Vec<String> {
        [self.response_error(), self.date_error(), self.external_patterns().err()].into_iter().flatten().collect()
    }

    /// Why the responses chosen can't be used.
    pub fn response_error(&self) -> Option<String> {
        let any = self.no_response || self.success || self.redirection || self.client_error || self.server_error;
        (!any).then(|| "Choose at least one kind of response, or the sitemap would be empty.".into())
    }

    /// Why [`SitemapExport::date`] can't be used, when it's asked for.
    pub fn date_error(&self) -> Option<String> {
        let d = self.date.trim();
        let valid = NaiveDate::parse_from_str(d, "%Y-%m-%d").is_ok()
            || DateTime::parse_from_rfc3339(d).is_ok()
            || DateTime::parse_from_str(d, "%Y-%m-%dT%H:%M%:z").is_ok();
        (self.last_modified == LastModified::Date && !valid).then(|| "Enter a date as 2026-01-31, or with a time and zone as 2026-01-31T09:30:00+03:00.".into())
    }

    /// [`SitemapExport::external_images`], compiled, or which one isn't a valid regex.
    pub fn external_patterns(&self) -> Result<Vec<Regex>, String> {
        crate::rules::lines(&self.external_images).map(crate::rules::whole).collect()
    }

    /// Whether the sitemap lists `r`. `images`: the images sitemap, which has no PDFs and (the
    /// engine's part) lists only the 2xx pages that have images.
    pub fn lists(&self, r: &PageRecord, images: bool) -> bool {
        // XML sitemaps the crawl read aren't pages.
        if !r.internal || r.sitemap_entries.is_some() {
            return false;
        }
        match r.status_code {
            0 => self.no_response,
            200..=299 => {
                self.success
                    && (r.is_html() || (self.pdfs && !images && r.kind == ContentKind::Pdf))
                    && (self.noindex || !noindex(r))
                    && (self.canonicalised || r.canonicals.first().is_none_or(|c| *c == r.address))
                    && (self.paginated || r.rel_prev.is_empty())
                    && (self.blocked_by_robots || !r.robots_disallowed)
            }
            300..=399 => self.redirection,
            400..=499 => self.client_error,
            500..=599 => self.server_error,
            _ => false,
        }
    }

    /// Whether the image `r`, with `inlinks` links to it, is listed with its pages; `external`:
    /// [`SitemapExport::external_patterns`]. Only one the crawl fetched is known to work.
    pub fn lists_image(&self, r: &PageRecord, inlinks: usize, external: &[Regex]) -> bool {
        (200..300).contains(&r.status_code)
            && (r.internal || external.iter().any(|p| p.is_match(&r.address)))
            && (self.noindex_images || !noindex(r))
            && (!self.relevant_images || inlinks <= self.max_image_inlinks as usize)
    }

    /// The `<lastmod>` of `r` in a sitemap written at `now`, as a W3C date.
    pub fn lastmod(&self, r: &PageRecord, now: DateTime<Utc>) -> Option<String> {
        match self.last_modified {
            LastModified::Omit => None,
            LastModified::Header => Some(modified(r).unwrap_or(now).to_rfc3339_opts(SecondsFormat::Secs, true)),
            LastModified::Date => Some(self.date.trim().to_string()),
        }
    }

    /// The `<changefreq>` of `r` at `now`.
    pub fn changefreq(&self, r: &PageRecord, now: DateTime<Utc>) -> Option<Frequency> {
        match self.change_frequency {
            ChangeFrequency::Omit => None,
            ChangeFrequency::Header => {
                let old = modified(r).is_some_and(|d| now.signed_duration_since(d) >= chrono::Duration::days(1));
                Some(if old { Frequency::Monthly } else { Frequency::Daily })
            }
            ChangeFrequency::Depth => self.frequencies.get(level(r)).copied(),
        }
    }

    /// The `<priority>` of `r`, within [`PRIORITIES`].
    pub fn priority_of(&self, r: &PageRecord) -> Option<f32> {
        self.priority.then(|| self.priorities.get(level(r)).copied()).flatten().map(|p| p.clamp(*PRIORITIES.start(), *PRIORITIES.end()))
    }
}

fn noindex(r: &PageRecord) -> bool {
    r.has_directive("noindex") || r.has_directive("none")
}

fn level(r: &PageRecord) -> usize {
    (r.crawl_depth as usize).min(LEVELS - 1)
}

/// The response's Last-Modified date.
fn modified(r: &PageRecord) -> Option<DateTime<Utc>> {
    r.last_modified.as_deref().and_then(|d| DateTime::parse_from_rfc2822(d.trim()).ok()).map(|d| d.to_utc())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(status: u16) -> PageRecord {
        let mut r = PageRecord::new("https://a.test/p".into(), true, 2);
        r.kind = ContentKind::Html;
        r.status_code = status;
        r
    }

    #[test]
    fn each_kind_of_page_is_listed_only_when_asked_for() {
        type Set = fn(&mut SitemapExport);
        let with = |status: u16, f: fn(&mut PageRecord)| {
            let mut r = page(status);
            f(&mut r);
            r
        };
        let cases: Vec<(PageRecord, Set)> = vec![
            (with(200, |r| r.meta_robots = vec!["noindex".into()]), |o| o.noindex = true),
            (with(200, |r| r.canonicals = vec!["https://a.test/other".into()]), |o| o.canonicalised = true),
            (with(200, |r| r.rel_prev = vec!["https://a.test/1".into()]), |o| o.paginated = true),
            (with(200, |r| r.kind = ContentKind::Pdf), |o| o.pdfs = true),
            (with(200, |r| r.robots_disallowed = true), |o| o.blocked_by_robots = true),
            (with(0, |r| r.blocked_by_robots = true), |o| o.no_response = true),
            (page(301), |o| o.redirection = true),
            (with(404, |r| r.kind = ContentKind::Image), |o| o.client_error = true),
            (page(503), |o| o.server_error = true),
        ];
        let default = SitemapExport::default();
        assert!(default.lists(&page(200), false));
        assert!(default.lists(&with(200, |r| r.canonicals = vec![r.address.clone()]), false), "a canonical to itself changes nothing");
        for (i, (r, set)) in cases.iter().enumerate() {
            assert!(!default.lists(r, false), "case {i} is left out by default");
            let mut o = SitemapExport::default();
            set(&mut o);
            assert!(o.lists(r, false), "case {i} is listed when asked for");
        }
        let mut pdfs = SitemapExport { pdfs: true, ..SitemapExport::default() };
        assert!(!pdfs.lists(&cases[3].0, true), "but no PDF in the images sitemap");
        assert!(!pdfs.lists(&with(200, |r| r.kind = ContentKind::Image), false), "a working image isn't a page");
        pdfs.success = false;
        assert!(!pdfs.lists(&page(200), false));
        assert_eq!(pdfs.errors().len(), 1, "no response chosen: nothing to list");
    }

    #[test]
    fn an_image_is_listed_when_it_works_and_is_the_sites_own_and_relevant() {
        let mut image = PageRecord::new("https://cdn.test/a.png".into(), true, 1);
        image.status_code = 200;
        let mut o = SitemapExport::default();
        let most = o.max_image_inlinks as usize;
        assert!(o.lists_image(&image, most, &[]) && !o.lists_image(&image, most + 1, &[]), "one linked everywhere is decoration");
        o.relevant_images = false;
        assert!(o.lists_image(&image, most + 1, &[]));
        image.x_robots_tag = Some("noindex".into());
        assert!(!o.lists_image(&image, 1, &[]));
        o.noindex_images = true;
        assert!(o.lists_image(&image, 1, &[]));
        image.internal = false;
        assert!(!o.lists_image(&image, 1, &[]));
        o.external_images = vec!["https://cdn\\.test/.*".into()];
        let patterns = o.external_patterns().expect("valid");
        assert!(o.lists_image(&image, 1, &patterns));
        image.status_code = 404;
        assert!(!o.lists_image(&image, 1, &patterns));
    }

    #[test]
    fn dates_and_frequencies_come_from_the_header_or_the_settings() {
        let mut r = page(200);
        let now = DateTime::parse_from_rfc3339("2026-01-02T00:00:00Z").expect("date").to_utc();
        let mut o = SitemapExport::default();
        assert_eq!((o.lastmod(&r, now).as_deref(), o.changefreq(&r, now)), (Some("2026-01-02T00:00:00Z"), Some(Frequency::Daily)), "no header: now");
        r.last_modified = Some("Thu, 01 Jan 2026 12:30:00 GMT".into());
        assert_eq!((o.lastmod(&r, now).as_deref(), o.changefreq(&r, now)), (Some("2026-01-01T12:30:00Z"), Some(Frequency::Daily)));
        r.last_modified = Some("Wed, 31 Dec 2025 12:30:00 GMT".into());
        assert_eq!(o.changefreq(&r, now), Some(Frequency::Monthly));
        o.last_modified = LastModified::Date;
        for (date, valid) in [("2026-02-30", false), ("", false), ("2026-02-03T10:00:00", false), ("2026-02-03", true), ("2026-02-03T10:00+03:00", true)] {
            o.date = date.into();
            assert_eq!(o.errors().is_empty(), valid, "{date:?}");
        }
        assert_eq!(o.lastmod(&r, now).as_deref(), Some("2026-02-03T10:00+03:00"), "written as entered");
        r.crawl_depth = 40;
        assert_eq!(o.priority_of(&r), o.priorities.last().copied(), "deep pages share the last level");
    }
}
