//! Shows one element of a page in a browser window of its own.

use std::time::Duration;

use crawlcraft_core::CrawlConfig;
use crawlcraft_core::json::Field;
use serde_json::json;

use crate::cdp::Browser;

const TIMEOUT: Duration = Duration::from_secs(30);

/// A browser window showing a page. It closes when this is dropped.
#[derive(Debug)]
pub struct ShownPage {
    _browser: Browser,
    /// Whether the element was there to see.
    pub found: bool,
}

impl ShownPage {
    /// Opens `url`, logged in where `config` says, scrolls to what `selector` finds and frames it.
    pub fn open(url: &str, selector: &str, config: &CrawlConfig) -> Result<ShownPage, String> {
        let url = crawlcraft_core::urls::parse_start(url).ok_or("That isn't a web address.")?;
        let browser = Browser::open_window(&crate::render::browser_for(config)?, &config.user_agent, config.system.proxy.as_ref())?;
        let mut page = browser.current_page(TIMEOUT)?;
        crate::login::give_cookies(&mut page, &config.auth)?;
        page.call("Page.enable", json!({}))?;
        page.forget("Page.loadEventFired");
        let nav = page.call("Page.navigate", json!({ "url": url.as_str() }))?;
        if let Some(e) = nav.field("errorText").as_str().filter(|e| !e.is_empty()) {
            return Err(e.to_string());
        }
        page.wait_for("Page.loadEventFired", TIMEOUT)?;
        let found = page.evaluate(&format!("({FRAME})({})", json!(selector)))? == true;
        Ok(ShownPage { _browser: browser, found })
    }
}

/// Scrolls to an element and draws a frame around it; tells whether it can be seen.
const FRAME: &str = "(selector) => {
  const el = document.querySelector(selector);
  if (!el) return false;
  el.scrollIntoView({ block: 'center', inline: 'center' });
  el.style.setProperty('outline', '4px solid #e0218a', 'important');
  el.style.setProperty('outline-offset', '2px', 'important');
  const r = el.getBoundingClientRect();
  return r.width > 0 && r.height > 0 && getComputedStyle(el).visibility !== 'hidden';
}";
