//! CrawlCraft's engine: one crawl [`Session`] and the [`commands`] that drive it. The desktop app,
//! the CLI and any automation all go through [`Session::dispatch`].

pub mod ahrefs;
pub mod ai;
pub mod analytics;
pub mod auth;
pub mod bulk;
mod cdp;
pub mod certs;
mod chains;
mod charset;
pub mod chatgpt;
pub mod clusters;
pub mod commands;
mod comparing;
pub mod comparison_reports;
mod console;
pub mod crawl_comparison;
pub mod crawl_overview;
pub mod download;
pub mod export;
pub mod export_name;
pub mod fetch;
mod frontier;
pub mod google;
pub mod google_sheets;
pub mod graphs;
pub mod headless;
pub mod issues;
pub mod keywords;
pub mod library;
pub mod links;
pub mod list_file;
pub mod locate;
pub mod login;
pub mod mail;
pub mod majestic;
pub mod moz;
pub mod multi;
pub mod ngrams;
mod oauth;
pub mod overview;
pub mod pagespeed;
pub mod pdf;
pub mod plan_tools;
pub mod private_temp;
pub mod proofing;
pub mod render;
pub mod reports;
pub mod requests;
pub mod robots;
pub mod saved;
pub mod schedule;
pub mod scheduler;
pub mod search_console;
pub mod segments;
pub mod semantic_search;
pub mod serp_file;
pub mod session;
pub mod sheet;
mod site_numbers;
pub mod site_structure;
pub mod sitemap_export;
pub mod snippets;
pub mod spelling;
pub mod throttle;
pub mod url_inspection;
pub mod vault;
pub mod visual;
mod warc;
mod wire;
pub mod workbook;

pub use commands::{COMMANDS, Command, CommandInfo};
pub use issues::{Issue, IssueKind, Priority};
pub use links::{AnchorRow, IMAGE_HEADERS, LINK_HEADERS, LinkGroup, LinkRow, LinkTable, LinkView};
pub use overview::FilterCounts;
pub use session::{CrawlData, CrawlMode, ListSummary, Progress, Session, SpiderState};

/// Runs `job` in a thread of its own; its result comes through the channel.
pub fn in_background<T: Send + 'static>(job: impl FnOnce() -> T + Send + 'static) -> std::sync::mpsc::Receiver<T> {
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = send.send(job());
    });
    receive
}
