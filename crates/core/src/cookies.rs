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

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn attributes_are_read_whatever_their_case_and_expires_wins_over_max_age() {
        let c = parse("id=a1; max-age=60; Expires=Wed, 01 Jan 2031 00:00:00 GMT; secure; HTTPONLY; SameSite=Lax; Path=/");
        assert_eq!((c.name.as_str(), c.value.as_str()), ("id", "a1"));
        assert!(c.secure && c.http_only);
        assert!(c.expiry.contains("2031"), "Expires replaces an earlier Max-Age");
        assert_eq!(c.same_site, "Lax");
    }
}
