//! Forms Based authentication: the person logs in to a site in a browser window of its own, and the
//! crawl goes on with the cookies and storages that browser then holds.

use std::time::Duration;

use crawlcraft_core::CrawlConfig;
use crawlcraft_core::config::{Authentication, SiteLogin};
use crawlcraft_core::cookies::Kept;
use crawlcraft_core::json::Field;
use serde_json::{Value, json};

use crate::cdp::{Browser, Page};

const TIMEOUT: Duration = Duration::from_secs(15);

/// A browser window open for logging in. It closes when this is dropped.
#[derive(Debug)]
pub struct LoginWindow {
    browser: Browser,
}

impl LoginWindow {
    /// Opens `address` in a new browser, logged in already where `config` says.
    pub fn open(address: &str, config: &CrawlConfig) -> Result<LoginWindow, String> {
        let url = crawlcraft_core::urls::parse_start(address).ok_or("That isn't a web address.")?;
        let browser = Browser::open_window(&crate::render::browser_for(&config.system)?, &config.user_agent, config.system.proxy.as_ref())?;
        let mut page = browser.current_page(TIMEOUT)?;
        give_cookies(&mut page, &config.auth)?;
        page.call("Page.navigate", json!({ "url": url.as_str() }))?;
        Ok(LoginWindow { browser })
    }

    /// Whether the person hasn't closed the window.
    pub fn is_open(&self) -> bool {
        self.browser.running()
    }

    /// What the browser holds now, for the site it shows; `None` when that is nothing.
    pub fn finish(self) -> Result<Option<SiteLogin>, String> {
        let mut page = self.browser.current_page(TIMEOUT)?;
        let cookies = page.call("Network.getAllCookies", json!({}))?;
        let shown = page.evaluate(STORAGES)?;
        Ok(read(cookies.field("cookies"), &serde_json::from_str(shown.as_str().unwrap_or_default()).unwrap_or_default()))
    }
}

/// The page's origin and the entries of its two storages, which some pages refuse to show.
const STORAGES: &str = "(() => {
  const all = get => { try { return Object.entries(get()) } catch { return [] } };
  return JSON.stringify([window.origin, all(() => localStorage), all(() => sessionStorage)]);
})()";

fn read(cookies: &Value, shown: &Value) -> Option<SiteLogin> {
    let entries = |v: &Value| serde_json::from_value::<Vec<(String, String)>>(v.clone()).unwrap_or_default();
    let login = SiteLogin {
        site: shown[0].as_str().unwrap_or_default().to_string(),
        cookies: cookies.as_array().into_iter().flatten().filter_map(kept).collect(),
        local_storage: entries(&shown[1]),
        session_storage: entries(&shown[2]),
    };
    let empty = login.cookies.is_empty() && login.local_storage.is_empty() && login.session_storage.is_empty();
    (!empty && login.site.starts_with("http")).then_some(login)
}

fn kept(c: &Value) -> Option<Kept> {
    let text = |k: &str| c[k].as_str().unwrap_or_default().to_string();
    let domain = text("domain");
    (!domain.is_empty()).then(|| Kept {
        name: text("name"),
        value: text("value"),
        host_only: !domain.starts_with('.'),
        domain: domain.trim_start_matches('.').to_ascii_lowercase(),
        path: text("path"),
        secure: c["secure"] == true,
        http_only: c["httpOnly"] == true,
        same_site: text("sameSite"),
    })
}

/// Puts the cookies of the sites logged in to into the browser of `page`.
pub(crate) fn give_cookies(page: &mut Page, auth: &Authentication) -> Result<(), String> {
    let cookies: Vec<Value> = auth.cookies().map(param).collect();
    if cookies.is_empty() {
        return Ok(());
    }
    page.call("Network.setCookies", json!({ "cookies": cookies })).map(|_| ())
}

fn param(c: &Kept) -> Value {
    let scheme = if c.secure { "https" } else { "http" };
    let mut p = json!({ "name": c.name, "value": c.value, "url": format!("{scheme}://{}{}", c.domain, c.path), "path": c.path, "secure": c.secure, "httpOnly": c.http_only });
    if let Some(map) = p.as_object_mut() {
        if !c.host_only {
            map.insert("domain".into(), format!(".{}", c.domain).into());
        }
        if !c.same_site.is_empty() {
            map.insert("sameSite".into(), c.same_site.as_str().into());
        }
    }
    p
}

/// Fills the storages of the login's site, before the page's own scripts run.
pub(crate) fn storage_script(login: &SiteLogin) -> Option<String> {
    if login.local_storage.is_empty() && login.session_storage.is_empty() {
        return None;
    }
    let [site, local, session] = [json!(login.site), json!(login.local_storage), json!(login.session_storage)];
    Some(format!(
        "if (window.origin === {site}) {{
  for (const [k, v] of {local}) localStorage.setItem(k, v);
  for (const [k, v] of {session}) sessionStorage.setItem(k, v);
}}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_browser_holds_goes_back_into_one_unchanged() {
        let cookies = json!([
            {"name": "sid", "value": "1", "domain": "www.a.test", "path": "/", "secure": true, "httpOnly": true, "sameSite": "Lax"},
            {"name": "all", "value": "2", "domain": ".a.test", "path": "/x", "secure": false, "httpOnly": false},
        ]);
        let login = read(&cookies, &json!(["https://www.a.test", [["k", "a\"b</script>"]], []])).expect("logged in");
        assert_eq!((login.site.as_str(), login.cookies.len(), login.local_storage.len()), ("https://www.a.test", 2, 1));
        let params: Vec<Value> = login.cookies.iter().map(param).collect();
        assert_eq!(params[0]["url"], "https://www.a.test/");
        assert!(params[0].get("domain").is_none() && params[0]["httpOnly"] == true && params[0]["sameSite"] == "Lax", "{params:?}");
        assert_eq!((&params[1]["domain"], &params[1]["path"]), (&json!(".a.test"), &json!("/x")));
        assert!(storage_script(&login).expect("script").contains(r#"[["k","a\"b</script>"]]"#));
        assert!(read(&json!([]), &json!(["https://a.test", [], []])).is_none(), "nothing was kept");
        assert!(read(&cookies, &json!(["null", [], []])).is_none(), "no site is shown");
        assert!(!format!("{login:?}").contains("a\\\"b"), "nor in a log");
    }
}
