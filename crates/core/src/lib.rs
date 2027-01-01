//! CrawlCraft's L0 crate: everything about a crawl that needs no I/O.
//!
//! - [`urls`]: normalising, resolving and scoping URLs.
//! - [`a11y`]: accessibility rules read from the HTML.
//! - [`changes`]: what a page that is in two crawls can have changed in.
//! - [`columns`]: the main tables' columns, by tab and filter.
//! - [`custom`]: user-set custom searches and extractors.
//! - [`dom`]: a forgiving HTML tree with CSS selector and XPath subsets.
//! - [`embeddings`]: pages alike in meaning, and pages far from what the site is about.
//! - [`extraction`]: what is read from each URL, and what a record does without.
//! - [`flatten`]: a rendered page's shadow roots and iframes, written into its HTML.
//! - [`html`]: a small, forgiving HTML scanner that pulls out the SEO elements of a page.
//! - [`markdown`]: a page's content as Markdown.
//! - [`page`]: the record kept for every URL the crawl meets.
//! - [`ai`]: prompts that AI providers run on a page, and their answers.
//! - [`pagespeed`]: what the PageSpeed API says about a page.
//! - [`config`]: crawl settings and filter thresholds.
//! - [`rules`]: URL Rewriting, Include, Exclude, CDNs and subdomains, applied before queueing.
//! - [`sitemap`], [`structured`], [`codes`]: XML sitemaps, structured data and hreflang codes.
//! - [`crosspage`]: checks that compare pages with each other (pagination, hreflang, links, sitemaps).
//! - [`spelling`]: the text Spelling & Grammar checks and what it found.
//! - [`tabs`]: the tabs, their filters, and which records each filter keeps.

pub mod a11y;
pub mod ahrefs;
pub mod ai;
pub mod analytics;
pub mod archive;
pub mod changes;
pub mod clusters;
pub mod codes;
pub mod columns;
pub mod compare;
pub mod config;
pub mod cookies;
pub mod crawl_analysis;
pub mod crosspage;
pub mod custom;
pub mod dom;
pub mod embeddings;
pub mod extraction;
pub mod flatten;
pub mod google;
pub mod html;
pub mod image_size;
pub mod issue;
pub mod json;
pub mod keywords;
pub mod link_header;
pub mod link_list;
pub mod link_score;
pub mod majestic;
pub mod markdown;
pub mod moz;
pub mod ngrams;
pub mod page;
pub mod pagespeed;
pub mod picked;
pub mod pixels;
pub mod presets;
pub mod query;
pub mod query_text;
pub mod rich;
pub mod rules;
pub mod schema_org;
pub mod search_console;
pub mod segments;
pub mod serp;
pub mod sitemap;
pub mod sitemap_export;
pub mod snippets;
pub mod spelling;
pub mod structured;
pub mod tabs;
pub mod url_inspection;
pub mod url_tree;
pub mod urls;

pub use config::{
    ApiAccess, ArchiveFormat, CookieStorage, CrawlConfig, Limit, ProxySettings, RenderConfig, RenderWait, Rendering, Scope, Secret, SystemSettings, Thresholds,
};
pub use crosspage::{PageFlags, SitemapInfo};
pub use link_list::LinkList;
pub use page::{
    ConsoleEntry, ContentKind, Hreflang, Indexability, JsAudit, LinkKind, LinkOrigin, LinkRecord, PageAudit, PageRecord, PathType, Resource, StructuredData,
};
pub use tabs::{Analysis, AnalysisOptions, Column, Duplicate, FilterId, Resp, Side, TabId};
