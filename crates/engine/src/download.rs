//! Fetching one file outside the crawl's queue, with the crawl's own settings.

use crawlcraft_core::CrawlConfig;
use crawlcraft_core::cookies::Jar;
use url::Url;

use crate::fetch::{self, Fetched};

const MAX_REDIRECTS: usize = 5;

/// Fetches `url`, following its redirects; the answer is a success with a whole body, from the
/// address it came to.
pub(crate) fn follow(agent: &fetch::Client, url: &str, config: &CrawlConfig) -> Result<(Url, Fetched), String> {
    let mut at = Url::parse(url).map_err(|_| "it isn't a full address".to_string())?;
    let cookies = Jar::of(config.auth.cookies());
    for _ in 0..=MAX_REDIRECTS {
        if !matches!(at.scheme(), "http" | "https") {
            return Err("only http and https addresses can be loaded".into());
        }
        let f = crate::session::request(agent, &at, config, cookies.header(&at))?;
        let location = || f.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("location")).and_then(|(_, l)| at.join(l).ok());
        match f.status {
            200..=299 => return f.body_error.clone().map_or(Ok((at, f)), Err),
            300..=399 => at = location().ok_or("it redirects nowhere")?,
            n => return Err(format!("it answered {n}")),
        }
    }
    Err("it redirects too often".into())
}

/// What `url` serves, for showing it. Blocks until it's there.
pub fn file(url: &str, config: &CrawlConfig) -> Result<Vec<u8>, String> {
    follow(&fetch::agent(config)?, url, config).map(|(_, f)| f.body)
---ENDPATCH===
}
