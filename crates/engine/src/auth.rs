//! Answers to HTTP authentication (RFC 7617 Basic, RFC 7616 Digest), and whom a password is for.

use base64::Engine as _;
use crawlcraft_core::config::Credential;
use md5::{Digest as _, Md5};
use sha2::Sha256;
use url::Url;

/// The credentials for `url`: those of an address it is at or below, the nearest first, or of its
/// host. A password goes to no other server, however alike the addresses are written.
pub fn credential_for<'a>(list: &'a [Credential], url: &str) -> Option<&'a Credential> {
    let url = Url::parse(url).ok()?;
    let host = url.host_str()?;
    let nearest = list.iter().filter_map(|c| {
        let t = Url::parse(c.target.trim()).ok()?;
        (t.host_str().is_some() && t.origin() == url.origin() && is_below(url.path(), t.path())).then(|| (t.path().len(), c))
    });
    nearest.max_by_key(|(len, _)| *len).map(|(_, c)| c).or_else(|| list.iter().find(|c| host.eq_ignore_ascii_case(c.target.trim())))
}

/// Whether `path` is `folder` or in it: `/admin` holds `/admin/users`, not `/administration`.
fn is_below(path: &str, folder: &str) -> bool {
    path.strip_prefix(folder).is_some_and(|rest| rest.is_empty() || rest.starts_with('/') || folder.ends_with('/'))
}

/// Whether a 401 answer with these headers asks for a user name and password we can send.
pub fn asks_for_password(headers: &[(String, String)]) -> bool {
    challenges(headers).iter().any(|c| c.scheme == "basic" || Hash::of(c).is_some())
}

/// The `Authorization` value for a GET of `url`, for the strongest login its 401 answer offers.
pub fn answer(headers: &[(String, String)], c: &Credential, url: &Url) -> Option<String> {
    let offered = challenges(headers);
    let digest = offered.iter().filter_map(|o| Hash::of(o).map(|h| (h, o))).max_by_key(|(h, _)| h.sha256);
    match digest {
        Some((hash, o)) => Some(digest_auth(hash, o, c, &url[url::Position::BeforePath..url::Position::AfterQuery], &crate::private_temp::random())),
        None => offered.iter().any(|o| o.scheme == "basic").then(|| basic_auth(&c.username, &c.password)),
    }
}

/// An `Authorization: Basic` value.
pub fn basic_auth(user: &str, password: &str) -> String {
    format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(format!("{user}:{password}")))
}

/// One login a server offers in `WWW-Authenticate`.
struct Challenge {
    /// In lower case, as the parameters' names are.
    scheme: String,
    params: Vec<(String, String)>,
}

impl Challenge {
    fn get(&self, name: &str) -> Option<&str> {
        self.params.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }
}

/// Every login the headers offer; one header can hold several.
fn challenges(headers: &[(String, String)]) -> Vec<Challenge> {
    let mut out: Vec<Challenge> = Vec::new();
    for (_, value) in headers.iter().filter(|(k, _)| k.eq_ignore_ascii_case("www-authenticate")) {
        for part in split_unquoted(value) {
            let (word, rest) = part.split_at(part.find(['=', ' ']).unwrap_or(part.len()));
            // A name without "=" is a scheme, maybe with its first parameter after it.
            let param = if rest.trim_start().starts_with('=') {
                part
            } else {
                out.push(Challenge { scheme: word.to_ascii_lowercase(), params: Vec::new() });
                rest
            };
            if let (Some((k, v)), Some(last)) = (param.split_once('='), out.last_mut()) {
                last.params.push((k.trim().to_ascii_lowercase(), unquote(v.trim())));
            }
        }
    }
    out
}

/// The parts between the commas that aren't in quotes.
fn split_unquoted(s: &str) -> Vec<&str> {
    let (mut quoted, mut escaped) = (false, false);
    s.split(|c: char| {
        let cut = c == ',' && !quoted;
        quoted ^= c == '"' && !escaped;
        escaped = quoted && c == '\\' && !escaped;
        cut
    })
    .map(str::trim)
    .filter(|p| !p.is_empty())
    .collect()
}

fn unquote(s: &str) -> String {
    let Some(inner) = s.strip_prefix('"').and_then(|s| s.strip_suffix('"')) else { return s.to_string() };
    let mut out = String::new();
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        out.extend(if c == '\\' { chars.next() } else { Some(c) });
    }
    out
}

fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// How a Digest login is worked out.
#[derive(Clone, Copy)]
struct Hash {
    sha256: bool,
    session: bool,
}

impl Hash {
    /// `None` for another scheme, and for a Digest we can't answer.
    fn of(c: &Challenge) -> Option<Hash> {
        let algorithm = c.get("algorithm").unwrap_or("MD5").to_ascii_uppercase();
        let name = algorithm.strip_suffix("-SESS").unwrap_or(&algorithm);
        let plain = c.get("qop").is_none_or(|q| q.split(',').any(|q| q.trim().eq_ignore_ascii_case("auth")));
        let known = c.scheme == "digest" && c.get("nonce").is_some() && plain && matches!(name, "MD5" | "SHA-256");
        known.then(|| Hash { sha256: name == "SHA-256", session: name.len() < algorithm.len() })
    }

    fn hex(self, text: &str) -> String {
        let hex = |bytes: &[u8]| bytes.iter().map(|b| format!("{b:02x}")).collect();
        if self.sha256 { hex(&Sha256::digest(text)) } else { hex(&Md5::digest(text)) }
    }
}

/// An `Authorization: Digest` value for a GET of `uri`; `own` is our random text.
fn digest_auth(hash: Hash, asked: &Challenge, c: &Credential, uri: &str, own: &str) -> String {
    const COUNT: &str = "00000001";
    let (realm, nonce) = (asked.get("realm").unwrap_or_default(), asked.get("nonce").unwrap_or_default());
    let mut person = hash.hex(&format!("{}:{realm}:{}", c.username, c.password));
    if hash.session {
        person = hash.hex(&format!("{person}:{nonce}:{own}"));
    }
    let what = hash.hex(&format!("GET:{uri}"));
    let qop = asked.get("qop").is_some();
    let response = if qop { hash.hex(&format!("{person}:{nonce}:{COUNT}:{own}:auth:{what}")) } else { hash.hex(&format!("{person}:{nonce}:{what}")) };
    let mut out =
        format!("Digest username={}, realm={}, nonce={}, uri={}, response=\"{response}\"", quote(&c.username), quote(realm), quote(nonce), quote(uri));
    if let Some(a) = asked.get("algorithm") {
        out += &format!(", algorithm={a}");
    }
    if let Some(o) = asked.get("opaque") {
        out += &format!(", opaque={}", quote(o));
    }
    if qop || hash.session {
        out += &format!(", cnonce={}", quote(own));
    }
    if qop {
        out += &format!(", qop=auth, nc={COUNT}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(values: &[&str]) -> Vec<(String, String)> {
        values.iter().map(|v| ("WWW-Authenticate".to_string(), v.to_string())).collect()
    }

    #[test]
    fn a_digest_answer_is_the_one_in_the_standard() {
        let of = |header: &str, password: &str, own: &str| {
            let c = Credential { target: String::new(), username: "Mufasa".into(), password: password.into() };
            let list = challenges(&asked(&[header]));
            digest_auth(Hash::of(&list[0]).expect("known"), &list[0], &c, "/dir/index.html", own)
        };
        // RFC 2617, 3.5.
        let old = of(
            r#"Digest realm="testrealm@host.com", qop="auth,auth-int", nonce="dcd98b7102dd2f0e8b11d0f600bfb0c093", opaque="5ccc069c403ebaf9f0171e9517f40e41""#,
            "Circle Of Life",
            "0a4f113b",
        );
        assert!(old.contains(r#"response="6629fae49393a05397450978507c4ef1""#) && old.contains(r#"opaque="5ccc069c403ebaf9f0171e9517f40e41""#), "{old}");
        // RFC 7616, 3.9.1.
        let new = of(
            r#"Digest realm="http-auth@example.org", qop="auth, auth-int", algorithm=SHA-256, nonce="7ypf/xlj9XXwfDPEoM4URrv/xwf94BcCAzFZH4GiTo0v""#,
            "Circle of Life",
            "f2/wE4q74E6zIJEtWaHKaf5wv/H5QzzpXusqGemxURZJ",
        );
        assert!(new.contains(r#"response="753927fa0e85d155564e2e272a28d1802ca10daf4496794697cf8db5856cb6c1""#), "{new}");
    }

    #[test]
    fn the_strongest_login_offered_is_answered() {
        let c = Credential { target: "a.test".into(), username: "u".into(), password: "p".into() };
        let url = Url::parse("https://a.test/x?y=1#z").expect("url");
        let answered = |values: &[&str]| answer(&asked(values), &c, &url).unwrap_or_default();
        let both = answered(&[r#"Basic realm="a, b", Digest realm="q\"r", nonce="n", algorithm=MD5, Digest realm="r", nonce="n", algorithm=SHA-256"#]);
        assert!(both.starts_with("Digest ") && both.contains("algorithm=SHA-256") && both.contains(r#"uri="/x?y=1""#), "{both}");
        assert!(answered(&[r#"Digest realm="q\"r", nonce="n""#]).contains(r#"realm="q\"r""#));
        assert_eq!(answered(&["Negotiate", "basic realm=x"]), "Basic dTpw");
        for other in [&["Negotiate"][..], &["Bearer realm=\"x\""], &[r#"Digest realm="r", nonce="n", algorithm=SHA-512-256"#], &[]] {
            assert!(answered(other).is_empty() && !asks_for_password(&asked(other)), "{other:?}");
        }
    }

    #[test]
    fn the_nearest_address_wins_over_its_host() {
        let of = |target: &str| Credential { target: target.into(), username: target.into(), password: String::new() };
        let list = [of("a.test"), of("https://a.test/"), of("https://a.test/admin")];
        let who = |url: &str| credential_for(&list, url).map(|c| c.username.as_str());
        assert_eq!(who("https://a.test/admin/x"), Some("https://a.test/admin"));
        assert_eq!(who("https://a.test/x"), Some("https://a.test/"));
        assert_eq!(who("http://a.test/x"), Some("a.test"));
    }

    #[test]
    fn a_password_goes_only_to_the_server_it_is_for() {
        let of = |target: &str| [Credential { target: target.into(), username: "u".into(), password: "p".into() }];
        let sent = |target: &str, url: &str| credential_for(&of(target), url).is_some();
        for url in ["https://a.test", "https://a.test/", "https://A.test/x?y", "https://a.test:443/x"] {
            assert!(sent("https://a.test", url), "{url}");
        }
        for url in
            ["https://a.test.evil.test/", "https://a.test@evil.test/", "https://a.testing/", "http://a.test/", "https://a.test:8443/", "https://b.a.test/"]
        {
            assert!(!sent("https://a.test", url), "{url}");
        }
        assert!(sent("https://a.test/admin", "https://a.test/admin") && sent("https://a.test/admin", "https://a.test/admin/users"));
        assert!(!sent("https://a.test/admin", "https://a.test/administration") && !sent("https://a.test/admin/", "https://a.test/"));
        assert!(sent("a.test", "http://a.test/x") && !sent("a.test", "https://a.test.evil.test/"));
        assert!(!sent("", "https://a.test/") && !sent("https://", "https://a.test/"));
    }

    #[test]
    fn basic_auth_encodes_user_and_password_with_padding() {
        assert_eq!(basic_auth("Aladdin", "open sesame"), "Basic QWxhZGRpbjpvcGVuIHNlc2FtZQ==");
        assert_eq!(basic_auth("a", "b"), "Basic YTpi");
    }
}
