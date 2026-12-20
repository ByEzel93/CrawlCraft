//! Shows one element of a page in a browser window of its own.

use std::time::Duration;

use crawlcraft_core::CrawlConfig;
use crawlcraft_core::dom::{Sought, link_tag};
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
    /// Opens `url`, logged in where `config` says, scrolls to the element looked for and frames it.
    pub fn open(url: &str, sought: &Sought, config: &CrawlConfig) -> Result<ShownPage, String> {
        let url = crawlcraft_core::urls::parse_start(url).ok_or("That isn't a web address.")?;
        let browser = Browser::open_window(&crate::render::browser_for(&config.system)?, &config.user_agent, config.system.proxy.as_ref())?;
        let mut page = browser.current_page(TIMEOUT)?;
        crate::login::give_cookies(&mut page, &config.auth)?;
        page.call("Page.enable", json!({}))?;
        page.forget("Page.loadEventFired");
        let nav = page.call("Page.navigate", json!({ "url": url.as_str() }))?;
        if let Some(e) = nav.field("errorText").as_str().filter(|e| !e.is_empty()) {
            return Err(e.to_string());
        }
        page.wait_for("Page.loadEventFired", TIMEOUT)?;
        let element = match sought {
            Sought::Selector(selector) => format!("document.querySelector({})", json!(selector)),
            Sought::Link { path, to } => format!("({LINK})({}, {}, {})", json!(link_tag(path)), json!(path), json!(to)),
        };
        let found = page.evaluate(&format!("({FRAME})({element})"))? == true;
        Ok(ShownPage { _browser: browser, found })
    }
}

/// Scrolls to an element and draws a frame around it; tells whether it can be seen.
const FRAME: &str = "(el) => {
  if (!el) return false;
  el.scrollIntoView({ block: 'center', inline: 'center' });
  el.style.setProperty('outline', '4px solid #e0218a', 'important');
  el.style.setProperty('outline-offset', '2px', 'important');
  const r = el.getBoundingClientRect();
  return r.width > 0 && r.height > 0 && getComputedStyle(el).visibility !== 'hidden';
}";

/// The element of a link, found as [`crawlcraft_core::dom::Dom::tag_of`] finds it in the HTML.
const LINK: &str = r#"(tag, path, to) => {
  const bare = (u) => u.split('#')[0];
  const there = (v) => {
    if (v === to) return true;
    try { return bare(new URL(v, document.baseURI).href) === bare(to); } catch { return false; }
  };
  const leads = (v) => there(v.trim()) || (v.includes(',') && v.split(',').some((part) => there(part.trim().split(/\s+/)[0])));
  const named = (el, key) => {
    const v = (el.getAttribute(key) || '').trim().split(/\s+/).join(' ').replaceAll("'", '').slice(0, 256);
    return v ? `[@${key}='${v}']` : '';
  };
  const pathOf = (el) => (el ? `${pathOf(el.parentElement)}/${el.localName}${named(el, 'id')}${named(el, 'class')}` : '');
  let leading = null, placed = null;
  for (const el of document.querySelectorAll(tag || '*')) {
    const goes = [...el.attributes].some((a) => leads(a.value));
    if (!goes && placed) continue;
    const same = pathOf(el) === path;
    if (goes && same) return el;
    if (goes) leading ??= el;
    else if (same) placed = el;
  }
  return leading ?? placed;
}"#;
