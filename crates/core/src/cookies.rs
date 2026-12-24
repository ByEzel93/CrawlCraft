//! The cookies a response sets, read from its `Set-Cookie` headers.

use serde::{Deserialize, Serialize};

/// One cookie from a `Set-Cookie` header.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cookie {
    pub name: String,
    pub value: String,
    pub domain: String,
    pub path: String,
    /// `Max-Age` as "N s", or else `Expires`; empty for a session cookie.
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
            "expires" if !c.expiry.ends_with(" s") => c.expiry = v,
            "max-age" if v.parse::<i64>().is_ok() => c.expiry = format!("{v} s"),
            "secure" => c.secure = true,
            "httponly" => c.http_only = true,
            "samesite" => c.same_site = v,
            _ => {}
        }
    }
    c
}

impl Cookie {
    /// How long the cookie is kept from `now` on, in the largest unit that fits; its expiry as
    /// written when that isn't known.
    pub fn lasts(&self, now: Option<chrono::DateTime<chrono::Utc>>) -> String {
        if self.expiry.is_empty() {
            return "End of Session".into();
        }
        match seconds_left(&self.expiry, now) {
            None => self.expiry.clone(),
            Some(..=0) => "Immediately".into(),
            Some(s) => {
                let (size, one, more) = UNITS.into_iter().find(|u| s >= u.0).unwrap_or(UNITS[3]);
                let n = s / size;
                format!("{n} {}", if n == 1 { one } else { more })
            }
        }
    }
}

/// The units of [`Cookie::lasts`], in seconds.
const UNITS: [(i64, &str, &str); 4] = [(86_400, "Day", "Days"), (3600, "Hour", "Hours"), (60, "Minute", "Minutes"), (1, "Second", "Seconds")];

/// When a response was sent, by its `Date` header.
pub fn sent_at(headers: &[(String, String)]) -> Option<chrono::DateTime<chrono::Utc>> {
    headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("date")).and_then(|(_, v)| date(v))
}

/// Every cookie the response headers set, in header order.
pub fn from_headers(headers: &[(String, String)]) -> Vec<Cookie> {
    headers.iter().filter(|(k, _)| k.eq_ignore_ascii_case("set-cookie")).map(|(_, v)| parse(v)).collect()
}

/// The cookies a crawl keeps and sends back, as a browser does: each is kept for its host (or, with
/// a `Domain`, for that domain and its subdomains) and path, and a `Secure` one goes only over
/// https. A cookie set again replaces the old one; one set with `Max-Age` 0 or an `Expires` in
/// the past is removed. What a page could abuse is refused: a cookie for a whole public suffix
/// (`co.uk`), a `Secure` one set or replaced over http, and more or bigger cookies than a browser keeps.
#[derive(Clone, Debug, Default)]
pub struct Jar {
    kept: Vec<Kept>,
}

/// A cookie as a browser keeps it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    pub name: String,
    pub value: String,
    /// Lower case, without a leading dot.
    pub domain: String,
    /// Sent only to this very host (no `Domain` attribute).
    pub host_only: bool,
    pub path: String,
    pub secure: bool,
    pub http_only: bool,
    pub same_site: String,
}

impl Kept {
    fn same_place(&self, other: &Kept) -> bool {
        self.name == other.name && self.domain == other.domain && self.path == other.path
    }
}

/// The most cookies kept for a domain, and in all; the oldest go first.
const MAX_OF_DOMAIN: usize = 180;
const MAX_COOKIES: usize = 3000;

/// Whether the rules of a `__Secure-` or `__Host-` name let the cookie be kept, as in browsers: both
/// ask for `Secure` over https, `__Host-` also for no domain and the path `/`.
fn prefix_allows(c: &Cookie, https: bool) -> bool {
    let has = |prefix: &str| c.name.get(..prefix.len()).is_some_and(|p| p.eq_ignore_ascii_case(prefix));
    let secure = https && c.secure;
    (!has("__Secure-") || secure) && (!has("__Host-") || (secure && c.domain.is_empty() && c.path == "/"))
}

/// The longest name and value kept, in bytes.
const MAX_BYTES: usize = 4096;

impl Jar {
    /// A jar that starts with `cookies`.
    pub fn of<'a>(cookies: impl IntoIterator<Item = &'a Kept>) -> Jar {
        let mut jar = Jar::default();
        jar.add(cookies);
        jar
    }

    /// Puts in cookies that a browser kept, in place of the same ones here.
    pub fn add<'a>(&mut self, cookies: impl IntoIterator<Item = &'a Kept>) {
        for c in cookies {
            self.put(c.clone());
        }
    }

    fn put(&mut self, c: Kept) {
        self.kept.retain(|k| !k.same_place(&c));
        self.kept.push(c);
        self.make_room();
    }

    /// Keeps what the response to `url` sets. A cookie for a domain `url` isn't on is refused.
    pub fn store(&mut self, url: &url::Url, headers: &[(String, String)], now: chrono::DateTime<chrono::Utc>) {
        let Some(host) = url.host_str().map(str::to_ascii_lowercase) else { return };
        let https = url.scheme() == "https";
        for c in from_headers(headers)
            .into_iter()
            .filter(|c| !c.name.is_empty() && c.name.len() + c.value.len() <= MAX_BYTES && (https || !c.secure) && prefix_allows(c, https))
        {
            let attr = c.domain.trim_start_matches('.').to_ascii_lowercase();
            // A host that is a public suffix itself can set a cookie for itself alone.
            let host_only = attr.is_empty() || (attr == host && is_public_suffix(&attr));
            let domain = if host_only { host.clone() } else { attr };
            if !domain_matches(&host, &domain) || (!host_only && is_public_suffix(&domain)) {
                continue;
            }
            let path = if c.path.starts_with('/') { c.path.clone() } else { default_path(url.path()) };
            let over = seconds_left(&c.expiry, Some(now)).is_some_and(|s| s <= 0);
            let c = Kept { name: c.name, value: c.value, domain, host_only, path, secure: c.secure, http_only: c.http_only, same_site: c.same_site };
            if !https && self.kept.iter().any(|k| k.secure && k.same_place(&c)) {
                continue;
            }
            if over {
                self.kept.retain(|k| !k.same_place(&c));
            } else {
                self.put(c);
            }
        }
    }

    /// Drops the oldest cookie of the newest one's domain, or of all, when there are too many.
    fn make_room(&mut self) {
        let Some(newest) = self.kept.last() else { return };
        let of_domain = |k: &Kept| k.domain == newest.domain;
        let oldest = if self.kept.iter().filter(|k| of_domain(k)).count() > MAX_OF_DOMAIN {
            self.kept.iter().position(of_domain)
        } else {
            (self.kept.len() > MAX_COOKIES).then_some(0)
        };
        if let Some(i) = oldest {
            self.kept.remove(i);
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

/// Whether `host` is `domain` or a subdomain of it. An IP address has none.
fn domain_matches(host: &str, domain: &str) -> bool {
    let is_ip = host.starts_with('[') || host.parse::<std::net::Ipv4Addr>().is_ok();
    host == domain || (!is_ip && host.strip_suffix(domain).is_some_and(|rest| rest.ends_with('.')))
}

/// Whether anyone can register a name under `domain`, as with `com` and `co.uk`.
fn is_public_suffix(domain: &str) -> bool {
    psl::suffix_str(domain) == Some(domain)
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

/// The seconds from `now` to a cookie's expiry (`Expires`, or `Max-Age` as "N s").
fn seconds_left(expiry: &str, now: Option<chrono::DateTime<chrono::Utc>>) -> Option<i64> {
    if let Some(secs) = expiry.strip_suffix(" s") {
        return secs.trim().parse().ok();
    }
    Some((date(expiry)? - now?).num_seconds())
}

/// A date as a header writes it.
fn date(text: &str) -> Option<chrono::DateTime<chrono::Utc>> {
    let text = text.trim().replace(" GMT", " +0000").replace('-', " ");
    chrono::DateTime::parse_from_rfc2822(&text)
        .or_else(|_| chrono::DateTime::parse_from_str(&text, "%a, %d %b %Y %H:%M:%S %z"))
        .ok()
        .map(|t| t.with_timezone(&chrono::Utc))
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
    fn a_prefixed_cookie_is_kept_only_when_it_follows_its_prefix() {
        let now = chrono::DateTime::UNIX_EPOCH;
        let page = url::Url::parse("https://shop.a.test/").expect("url");
        let kept = |v: &str| {
            let mut jar = Jar::default();
            jar.store(&page, &[("Set-Cookie".to_string(), v.to_string())], now);
            jar.header(&page).is_some()
        };
        assert!(kept("__Secure-a=1; Secure") && !kept("__Secure-a=1"));
        assert!(kept("__Host-a=1; Secure; Path=/") && !kept("__Host-a=1; Secure; Path=/; Domain=a.test") && !kept("__Host-a=1; Secure"));
    }

    #[test]
    fn a_jar_refuses_what_a_page_could_abuse() {
        let now = chrono::DateTime::UNIX_EPOCH;
        let at = |u: &str| url::Url::parse(u).expect("url");
        let set = |v: &str| vec![("Set-Cookie".to_string(), v.to_string())];
        let mut jar = Jar::default();
        jar.store(&at("https://evil.co.uk/"), &set("sid=1; Domain=co.uk"), now);
        jar.store(&at("https://evil.co.uk/"), &set(&format!("big={}", "x".repeat(MAX_BYTES))), now);
        jar.store(&at("http://10.0.0.1/"), &set("ip=1; Domain=0.0.1"), now);
        jar.store(&at("http://a.test/"), &set("plain=1; Secure"), now);
        assert!(jar.is_empty(), "{jar:?}");
        jar.store(&at("https://a.test/"), &set("sid=real; Secure; Path=/"), now);
        jar.store(&at("http://a.test/"), &set("sid=fake; Path=/"), now);
        assert_eq!(jar.header(&at("https://a.test/")).as_deref(), Some("sid=real"), "http can't replace a secure cookie");
        jar.store(&at("http://localhost/"), &set("dev=1; Domain=localhost"), now);
        assert_eq!(jar.header(&at("http://localhost/")).as_deref(), Some("dev=1"));
        for i in 0..1000 {
            jar.store(&at("https://many.test/"), &set(&format!("c{i}=1")), now);
        }
        let sent = jar.header(&at("https://many.test/")).expect("cookies");
        assert!(sent.split("; ").count() == MAX_OF_DOMAIN && sent.ends_with("c999=1"), "the newest are kept");
        assert_eq!(jar.len(), MAX_OF_DOMAIN + 2, "other sites keep theirs");
    }

    #[test]
    fn attributes_are_read_whatever_their_case_and_max_age_wins_over_expires() {
        let c = parse("id=a1; max-age=60; Expires=Wed, 01 Jan 2031 00:00:00 GMT; secure; HTTPONLY; SameSite=Lax; Path=/");
        assert_eq!((c.name.as_str(), c.value.as_str()), ("id", "a1"));
        assert!(c.secure && c.http_only);
        assert_eq!(c.expiry, "60 s", "RFC 6265, 5.3: Max-Age goes before Expires");
        assert_eq!(parse("a=1; Expires=Wed, 01 Jan 2031 00:00:00 GMT; Max-Age=60").expiry, "60 s", "in either order");
        assert_eq!(c.same_site, "Lax");
    }

    #[test]
    fn a_cookies_life_is_told_in_the_largest_unit_that_fits() {
        let now = sent_at(&[("date".into(), "Wed, 01 Jan 2031 00:00:00 GMT".into())]);
        let life = |attributes: &str| parse(&format!("a=1{attributes}")).lasts(now);
        assert_eq!(life(""), "End of Session");
        assert_eq!(life("; Max-Age=0"), "Immediately");
        assert_eq!((life("; Max-Age=1"), life("; Max-Age=119"), life("; Max-Age=7200")), ("1 Second".into(), "1 Minute".into(), "2 Hours".into()));
        assert_eq!(life("; Expires=Fri, 31 Jan 2031 00:00:00 GMT"), "30 Days");
        assert_eq!(life("; Expires=Tue, 31 Dec 2030 23:00:00 GMT"), "Immediately");
        let unknown = parse("a=1; Expires=Fri, 31 Jan 2031 00:00:00 GMT").lasts(None);
        assert_eq!(unknown, "Fri, 31 Jan 2031 00:00:00 GMT", "as written when the answer has no date");
    }
}
