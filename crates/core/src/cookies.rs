//! The cookies a response sets, read from its `Set-Cookie` headers.

/// One cookie from a `Set-Cookie` header.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cookie {
    pub name: String,
    pub value: String,
    pub domain: String,
    pub path: String,
    /// `Expires`, or `Max-Age` as "N s" when there is no `Expires`; empty for a session cookie.
    pub expiry: String,
    pub secure: bool,
    pub http_only: bool,
    pub same_site: String,
}

/// Reads one `Set-Cookie` value. Attribute names are matched without regard to case.
pub fn parse(header: &str) -> Cookie {
    let mut parts = header.split(';').map(str::trim);
    let (name, value) = parts.next().and_then(|p| p.split_once('=')).unwrap_or(("", ""));
    let mut c = Cookie { name: name.trim().to_string(), value: value.trim().to_string(), ..Cookie::default() };
    for p in parts {
        let (k, v) = p.split_once('=').unwrap_or((p, ""));
        let v = v.trim().to_string();
        match k.trim().to_ascii_lowercase().as_str() {
            "domain" => c.domain = v,
            "path" => c.path = v,
            "expires" => c.expiry = v,
            "max-age" if c.expiry.is_empty() => c.expiry = format!("{v} s"),
            "secure" => c.secure = true,
            "httponly" => c.http_only = true,
            "samesite" => c.same_site = v,
            _ => {}
        }
    }
    c
}

/// Every cookie the response headers set, in header order.
pub fn from_headers(headers: &[(String, String)]) -> Vec<Cookie> {
    headers.iter().filter(|(k, _)| k.eq_ignore_ascii_case("set-cookie")).map(|(_, v)| parse(v)).collect()
}

/// The cookies a crawl keeps and sends back, as a browser does: each is kept for its host (or, with
/// a `Domain`, for that domain and its subdomains) and path, and a `Secure` one goes only over
/// https. A cookie set again replaces the old one; one set with `Max-Age` 0 or an `Expires` in
/// the past is removed.
#[derive(Clone, Debug, Default)]
pub struct Jar {
    kept: Vec<Kept>,
}

#[derive(Clone, Debug)]
struct Kept {
    name: String,
    value: String,
    /// Lower case, without a leading dot.
    domain: String,
    /// Sent only to this very host (no `Domain` attribute).
    host_only: bool,
    path: String,
    secure: bool,
}

impl Jar {
    /// Keeps what the response to `url` sets. A cookie for a domain `url` isn't on is refused.
    pub fn store(&mut self, url: &url::Url, headers: &[(String, String)], now: chrono::DateTime<chrono::Utc>) {
        let Some(host) = url.host_str().map(str::to_ascii_lowercase) else { return };
        for c in from_headers(headers).into_iter().filter(|c| !c.name.is_empty()) {
            let attr = c.domain.trim_start_matches('.').to_ascii_lowercase();
            let (domain, host_only) = if attr.is_empty() { (host.clone(), true) } else { (attr, false) };
            if !domain_matches(&host, &domain) {
                continue;
            }
            let path = if c.path.starts_with('/') { c.path.clone() } else { default_path(url.path()) };
            self.kept.retain(|k| !(k.name == c.name && k.domain == domain && k.path == path));
            if !expired(&c.expiry, now) {
                self.kept.push(Kept { name: c.name, value: c.value, domain, host_only, path, secure: c.secure });
            }
        }
    }

    /// The `Cookie` header for a request to `url`, if any cookie goes with it.
    pub fn header(&self, url: &url::Url) -> Option<String> {
        let host = url.host_str()?.to_ascii_lowercase();
        let https = url.scheme() == "https";
        let path = url.path();
        let sent: Vec<String> = self
            .kept
            .iter()
            .filter(|k| if k.host_only { host == k.domain } else { domain_matches(&host, &k.domain) })
            .filter(|k| path_matches(path, &k.path) && (https || !k.secure))
            .map(|k| format!("{}={}", k.name, k.value))
            .collect();
        (!sent.is_empty()).then(|| sent.join("; "))
    }

    pub fn len(&self) -> usize {
        self.kept.len()
    }

    pub fn is_empty(&self) -> bool {
        self.kept.is_empty()
    }
}

fn domain_matches(host: &str, domain: &str) -> bool {
    host == domain || host.strip_suffix(domain).is_some_and(|rest| rest.ends_with('.'))
}

fn path_matches(path: &str, cookie: &str) -> bool {
    path == cookie || (path.starts_with(cookie) && (cookie.ends_with('/') || path[cookie.len()..].starts_with('/')))
}

/// The folder of a request's path, as a cookie without a `Path` is kept for.
fn default_path(path: &str) -> String {
    match path.rfind('/') {
        Some(0) | None => "/".into(),
        Some(i) => path[..i].to_string(),
    }
}

/// Whether a cookie's expiry (`Expires`, or `Max-Age` as "N s") is already past.
fn expired(expiry: &str, now: chrono::DateTime<chrono::Utc>) -> bool {
    if let Some(secs) = expiry.strip_suffix(" s") {
        return secs.trim().parse::<i64>().is_ok_and(|n| n <= 0);
    }
    let text = expiry.trim().replace(" GMT", " +0000").replace('-', " ");
    chrono::DateTime::parse_from_rfc2822(&text)
        .or_else(|_| chrono::DateTime::parse_from_str(&text, "%a, %d %b %Y %H:%M:%S %z"))
        .is_ok_and(|t| t.with_timezone(&chrono::Utc) <= now)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_jar_sends_cookies_back_only_where_they_belong() {
        let now = chrono::DateTime::parse_from_rfc3339("2026-06-01T00:00:00Z").expect("time").with_timezone(&chrono::Utc);
        let mut jar = Jar::default();
        let at = |u: &str| url::Url::parse(u).expect("url");
        let set = |v: &str| vec![("Set-Cookie".to_string(), v.to_string())];
        jar.store(&at("https://shop.a.test/cart/add"), &set("cart=1"), now);
        jar.store(&at("https://shop.a.test/"), &set("site=2; Domain=.a.test; Path=/"), now);
        jar.store(&at("https://shop.a.test/"), &set("key=3; Secure; Path=/"), now);
        jar.store(&at("https://shop.a.test/"), &set("evil=4; Domain=other.test"), now);
        assert_eq!(jar.header(&at("https://shop.a.test/cart/view")).as_deref(), Some("cart=1; site=2; key=3"));
        assert_eq!(jar.header(&at("https://blog.a.test/")).as_deref(), Some("site=2"), "a host-only cookie stays on its host");
        assert_eq!(
            jar.header(&at("http://shop.a.test/")).as_deref(),
            Some("site=2"),
            "a secure cookie goes only over https, and the folder cookie only below /cart"
        );
        assert!(jar.header(&at("https://other.test/")).is_none(), "a cookie for a domain the page isn't on is refused");
        jar.store(&at("https://shop.a.test/"), &set("site=gone; Domain=a.test; Path=/; Max-Age=0"), now);
        jar.store(&at("https://shop.a.test/"), &set("key=gone; Path=/; Expires=Thu, 01 Jan 1970 00:00:00 GMT"), now);
        assert_eq!(jar.header(&at("https://shop.a.test/")).as_deref(), None, "removed by Max-Age 0 and a past Expires");
    }

    #[test]
    fn attributes_are_read_whatever_their_case_and_expires_wins_over_max_age() {
        let c = parse("id=a1; max-age=60; Expires=Wed, 01 Jan 2031 00:00:00 GMT; secure; HTTPONLY; SameSite=Lax; Path=/");
        assert_eq!((c.name.as_str(), c.value.as_str()), ("id", "a1"));
        assert!(c.secure && c.http_only);
        assert!(c.expiry.contains("2031"), "Expires replaces an earlier Max-Age");
        assert_eq!(c.same_site, "Lax");
    }
}
