//! Configuration › Spider › Extraction: what is read from each URL, and what a record does without.
//!
//! A record names the items it was crawled without ([`PageRecord::left_out`]), so a filter such as
//! Missing never takes a title nobody read for one the page lacks, whatever is set later.

use crate::columns::Many;
use crate::page::PageRecord;
use crate::tabs::{Column, Element, FilterId, TabId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// One thing read from a URL, with its own switch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Item {
    PageTitle,
    MetaDescription,
    MetaKeywords,
    H1,
    H2,
    Indexability,
    WordCount,
    Readability,
    TextRatio,
    Hash,
    PageSize,
    Forms,
    SocialTags,
    Accessibility,
    ResponseTime,
    LastModified,
    HttpHeaders,
    Cookies,
    MetaRobots,
    XRobotsTag,
    Html,
    RenderedHtml,
}

/// The items switched off. Empty, everything is read.
pub type LeftOut = BTreeSet<Item>;

impl Item {
    pub fn label(self) -> &'static str {
        match self {
            Item::PageTitle => "Page Title",
            Item::MetaDescription => "Meta Description",
            Item::MetaKeywords => "Meta Keywords",
            Item::H1 => "H1",
            Item::H2 => "H2",
            Item::Indexability => "Indexability",
            Item::WordCount => "Word Count",
            Item::Readability => "Readability",
            Item::TextRatio => "Text to Code Ratio",
            Item::Hash => "Hash Value",
            Item::PageSize => "Page Size",
            Item::Forms => "Forms",
            Item::SocialTags => "Social Meta Tags",
            Item::Accessibility => "Accessibility",
            Item::ResponseTime => "Response Time",
            Item::LastModified => "Last Modified",
            Item::HttpHeaders => "HTTP Headers",
            Item::Cookies => "Cookies",
            Item::MetaRobots => "Meta Robots",
            Item::XRobotsTag => "X-Robots-Tag",
            Item::Html => "Store HTML",
            Item::RenderedHtml => "Store Rendered HTML",
        }
    }

    /// What goes missing with the item, where its name doesn't say it.
    pub fn help(self) -> &'static str {
        match self {
            Item::Indexability => "Only the Indexability columns. The filters that depend on it keep working.",
            Item::WordCount => "The Low Content Pages filter needs it.",
            Item::Readability => "The Readability filters need it.",
            Item::TextRatio => "How much of the HTML is text a visitor reads.",
            Item::Hash => "The Exact Duplicates filter needs it.",
            Item::PageSize => "The filters on the size of images and documents and on the carbon rating need it.",
            Item::Forms => "The Security filters on forms need it.",
            Item::SocialTags => "Off, the images these tags name aren't looked up either.",
            Item::HttpHeaders => "The HTTP Headers tab and exports. The Security filters keep working.",
            Item::MetaRobots | Item::XRobotsTag => "Off, the noindex and nofollow it holds aren't seen.",
            Item::Html => "View Source, the page exports and AI prompts that read the HTML need it.",
            Item::RenderedHtml => "With JavaScript rendering, View Source, the page exports and AI prompts that read the HTML need it.",
            _ => "",
        }
    }

    /// What a column shows.
    fn of_column(c: Column) -> Option<Item> {
        use Column as C;
        Some(match c {
            C::Nth(Many::Title, ..) | C::HtmlTitle | C::JsTitle | C::Occurrences(Element::Title) => Item::PageTitle,
            C::Nth(Many::Meta, ..) | C::HtmlMeta | C::JsMeta | C::Occurrences(Element::Meta) => Item::MetaDescription,
            C::Nth(Many::Keywords, ..) | C::Occurrences(Element::Keywords) => Item::MetaKeywords,
            C::Nth(Many::H1, ..) | C::HtmlH1 | C::JsH1 | C::Occurrences(Element::H1) => Item::H1,
            C::Nth(Many::H2, ..) | C::Occurrences(Element::H2) => Item::H2,
            C::Indexability | C::IndexabilityStatus => Item::Indexability,
            C::WordCount | C::HtmlWordCount | C::JsWordCount | C::WordCountChange | C::JsWordPercent => Item::WordCount,
            C::Size | C::Transferred | C::TotalTransferred | C::Co2 | C::CarbonRating => Item::PageSize,
            C::A11yAll | C::A11yLevel(_) => Item::Accessibility,
            C::ResponseTime => Item::ResponseTime,
            _ => return None,
        })
    }

    /// What a filter can't judge a page without. Filters that look for something found need no
    /// entry: with the item left out, there is nothing to find.
    fn of_filter(tab: TabId, filter: FilterId) -> Option<Item> {
        Some(match (tab, filter) {
            (TabId::PageTitles, _) => Item::PageTitle,
            (TabId::MetaDescription, _) => Item::MetaDescription,
            (TabId::MetaKeywords, _) => Item::MetaKeywords,
            (TabId::H1, _) => Item::H1,
            (TabId::H2, _) => Item::H2,
            (TabId::Social, _) => Item::SocialTags,
            (TabId::Content, FilterId::LowContentPages) => Item::WordCount,
            _ => return None,
        })
    }
}

impl PageRecord {
    /// Whether the crawl read `item`.
    pub fn has(&self, item: Item) -> bool {
        !self.left_out.contains(&item)
    }

    /// Whether the cells of `column` have something to show.
    pub(crate) fn shows(&self, column: Column) -> bool {
        Item::of_column(column).is_none_or(|i| self.has(i))
    }

    /// Whether `filter` can tell about this page.
    pub(crate) fn can_answer(&self, tab: TabId, filter: FilterId) -> bool {
        Item::of_filter(tab, filter).is_none_or(|i| self.has(i))
    }

    /// The response headers to show. The record itself keeps those the checks read.
    pub fn shown_headers(&self) -> &[(String, String)] {
        if self.has(Item::HttpHeaders) { &self.headers } else { &[] }
    }

    /// The cookies the response set, each with the host it is for and how long it lasts.
    pub fn cookies(&self) -> Vec<crate::cookies::Cookie> {
        if !self.has(Item::Cookies) {
            return Vec::new();
        }
        let mut found = crate::cookies::from_headers(&self.headers);
        if !found.is_empty() {
            let host = url::Url::parse(&self.address).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_default();
            let sent = crate::cookies::sent_at(&self.headers);
            for c in &mut found {
                c.expiry = c.lasts(sent);
                if c.domain.is_empty() {
                    c.domain.clone_from(&host);
                }
            }
        }
        found
    }

    /// The page's kept HTML: the rendered one where the page was rendered.
    pub fn html(&self) -> Option<&str> {
        if self.js.is_some() && !self.has(Item::RenderedHtml) {
            return None;
        }
        self.rendered_source.as_deref().or(self.source.as_deref())
    }

    /// Takes everything the crawl was told to leave out from the record, and notes it did.
    pub fn leave_out(&mut self, items: &LeftOut) {
        for &item in items {
            self.forget(item);
        }
        self.left_out.clone_from(items);
        if !self.has(Item::HttpHeaders) {
            self.request_headers = Default::default();
            let cookies = self.has(Item::Cookies);
            self.headers.retain(|(name, _)| {
                let is = |n: &&str| name.eq_ignore_ascii_case(n);
                CHECKED_HEADERS.iter().any(&is) || (cookies && (is(&"set-cookie") || is(&"date")))
            });
        }
    }

    fn forget(&mut self, item: Item) {
        let js = self.js.as_deref_mut();
        match item {
            Item::PageTitle => {
                self.titles.clear();
                if let Some(j) = js {
                    j.raw_titles.clear();
                }
            }
            Item::MetaDescription => {
                self.meta_descriptions.clear();
                if let Some(j) = js {
                    j.raw_metas.clear();
                }
            }
            Item::MetaKeywords => self.meta_keywords.clear(),
            Item::H1 => {
                self.h1.clear();
                if let Some(j) = js {
                    j.raw_h1.clear();
                }
            }
            Item::H2 => self.h2.clear(),
            Item::WordCount => {
                self.word_count = 0;
                if let Some(j) = js {
                    j.raw_word_count = 0;
                }
            }
            Item::Readability => (self.audit.reading_ease, self.audit.sentences, self.audit.words_per_sentence) = (None, 0, None),
            Item::TextRatio => self.audit.text_ratio = None,
            Item::Hash => self.hash = 0,
            Item::PageSize => (self.size_bytes, self.transferred_bytes, self.page_weight) = (0, None, None),
            Item::Forms => self.insecure_form = false,
            Item::SocialTags => {
                let a = &mut self.audit;
                a.og.clear();
                a.x_cards.clear();
                a.og_images.clear();
                a.x_images.clear();
                self.image_size = None;
            }
            Item::Accessibility => {
                let a = &mut self.audit;
                a.a11y.clear();
                a.a11y_passed.clear();
            }
            Item::ResponseTime => self.response_time_ms = 0,
            Item::LastModified => self.last_modified = None,
            Item::MetaRobots => {
                self.meta_robots.clear();
                if let Some(j) = js {
                    j.raw_meta_robots.clear();
                }
            }
            Item::XRobotsTag => self.x_robots_tag = None,
            Item::Html => self.source = None,
            Item::RenderedHtml => self.rendered_source = None,
            // The filters go on using it; only its columns are empty.
            Item::Indexability => {}
            // See `leave_out`: the two share the headers.
            Item::HttpHeaders | Item::Cookies => {}
        }
    }
}

/// The headers the filters read.
const CHECKED_HEADERS: [&str; 6] =
    ["strict-transport-security", "x-content-type-options", "x-frame-options", "content-security-policy", "referrer-policy", "refresh"];

/// The Extraction page's groups.
pub const GROUPS: [(&str, &[Item]); 4] = [
    (
        "Page Details",
        &[
            Item::PageTitle,
            Item::MetaDescription,
            Item::MetaKeywords,
            Item::H1,
            Item::H2,
            Item::Indexability,
            Item::WordCount,
            Item::Readability,
            Item::TextRatio,
            Item::Hash,
            Item::PageSize,
            Item::Forms,
            Item::SocialTags,
            Item::Accessibility,
        ],
    ),
    ("URL Details", &[Item::ResponseTime, Item::LastModified, Item::HttpHeaders, Item::Cookies]),
    ("Directives", &[Item::MetaRobots, Item::XRobotsTag]),
    ("HTML", &[Item::Html, Item::RenderedHtml]),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Thresholds;
    use crate::page::{ContentKind, JsAudit};
    use crate::tabs::{Analysis, matches};

    fn page() -> PageRecord {
        let mut r = PageRecord::new("https://a.example/".into(), true, 0);
        (r.status_code, r.kind, r.size_bytes) = (200, ContentKind::Html, 900);
        (r.word_count, r.hash, r.response_time_ms) = (3, 7, 1500);
        r.headers = [("X-Frame-Options", "DENY"), ("Server", "x"), ("Set-Cookie", "a=b")].map(|(k, v)| (k.into(), v.into())).to_vec();
        (r.source, r.rendered_source) = (Some("<p>raw".into()), Some("<p>rendered".into()));
        r.js = Some(Box::new(JsAudit { raw_titles: vec!["Raw".into()], ..JsAudit::default() }));
        r
    }

    #[test]
    fn what_is_left_out_is_neither_shown_nor_taken_for_missing() {
        let (a, t) = (Analysis::default(), Thresholds::default());
        let found = |r: &PageRecord| {
            [
                (TabId::PageTitles, FilterId::Missing),
                (TabId::H1, FilterId::Missing),
                (TabId::Content, FilterId::LowContentPages),
                (TabId::Social, FilterId::MissingOg),
            ]
            .map(|(tab, f)| matches(tab, f, r, &a, &t))
        };
        let mut r = page();
        assert_eq!(found(&r), [true; 4]);
        r.leave_out(&GROUPS.iter().flat_map(|g| g.1).copied().collect());
        assert_eq!(found(&r), [false; 4]);
        assert!(matches(TabId::PageTitles, FilterId::All, &r, &a, &t), "the page itself is still listed");
        for c in [
            Column::Size,
            Column::WordCount,
            Column::ResponseTime,
            Column::Indexability,
            Column::Nth(Many::Title, crate::columns::Part::Length, 0),
            Column::HtmlTitle,
            Column::Hash,
        ] {
            assert_eq!(c.value(&r, &a), "", "{c:?}");
        }
        assert_eq!((r.html(), r.source.as_ref(), r.cookies().len(), r.shown_headers().len()), (None, None, 0, 0));
        assert!(r.header("x-frame-options").is_some() && r.headers.len() == 1, "the Security filters' headers stay: {:?}", r.headers);
    }

    #[test]
    fn headers_and_cookies_are_left_out_apart() {
        let left = |items: &[Item]| {
            let mut r = page();
            r.leave_out(&items.iter().copied().collect());
            (r.shown_headers().len(), r.cookies().len())
        };
        assert_eq!(left(&[]), (3, 1));
        assert_eq!(left(&[Item::HttpHeaders]), (0, 1));
        assert_eq!(left(&[Item::Cookies]), (3, 0));
    }

    #[test]
    fn the_original_html_never_stands_in_for_the_rendered_one() {
        let mut r = page();
        r.leave_out(&[Item::RenderedHtml].into());
        assert_eq!((r.html(), r.source.as_deref()), (None, Some("<p>raw")));
        r.js = None;
        assert_eq!(r.html(), Some("<p>raw"), "a page that wasn't rendered");
    }

    #[test]
    fn every_item_has_one_place_on_the_page() {
        let all: Vec<Item> = GROUPS.iter().flat_map(|g| g.1).copied().collect();
        assert_eq!(all.iter().collect::<BTreeSet<_>>().len(), all.len());
        assert_eq!(serde_json::to_string(&[Item::H1, Item::XRobotsTag]).unwrap(), r#"["h1","x_robots_tag"]"#);
    }
}
