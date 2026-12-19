//! One HTTP request: redirects are not followed (they're recorded and queued), error statuses are
//! answers, not failures.

use std::time::{Duration, Instant};

use crate::wire::Wire;
use crawlcraft_core::CrawlConfig;
use crawlcraft_core::config::Credential;
use ureq::unversioned::{
    resolver::DefaultResolver,
    transport::{Connector as _, DefaultConnector},
};

pub struct Fetched {
    pub status: u16,
    pub reason: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// Why the body couldn't be read (too large, or the connection broke); `body` is then empty.
    pub body_error: Option<String>,
    /// The body was over the limit.
    pub too_large: bool,
    /// The body's bytes as they came over the network, compressed if the server compressed them.
    pub transferred: u64,
    pub elapsed_ms: u64,
    pub http_version: String,
}

/// What kept an answer from coming. Auto Throttle and the retries go by it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailKind {
    Refused,
    /// The connection broke, or nothing came in time.
    Dropped,
    Dns,
    Tls,
    Other,
}

/// No response, and why (the text is shown as the Status).
#[derive(Clone, Debug)]
pub struct Failure {
    pub kind: FailKind,
    pub reason: String,
}

impl From<Failure> for String {
    fn from(f: Failure) -> String {
        f.reason
    }
}

/// Makes requests, one at a time, and knows what their answers looked like on the wire.
#[derive(Debug)]
pub struct Client {
    agent: ureq::Agent,
    wire: Wire,
}

pub fn agent(config: &CrawlConfig) -> Client {
    let sys = &config.system;
    let family = if sys.ipv4_only { ureq::config::IpFamily::Ipv4Only } else { ureq::config::IpFamily::Any };
    let mut builder = ureq::Agent::config_builder()
        .max_redirects(0)
        .http_status_as_error(false)
        .user_agent(config.user_agent.as_str())
        .timeout_global(Some(Duration::from_secs(config.response_timeout_secs)))
        .ip_family(family);
    if let Some(p) = &sys.proxy {
        builder = builder.proxy(proxy(p));
    }
    builder = builder.tls_config(ureq::tls::TlsConfig::builder().root_certs(crate::certs::roots(&sys.trusted_certs)).build());
    let wire = Wire::default();
    let connector = DefaultConnector::default().chain(wire.clone());
    Client { agent: ureq::Agent::with_parts(builder.build(), connector, DefaultResolver::default()), wire }
}

/// The proxy for the Settings' address, or none when it doesn't make one (the Settings dialog
/// refuses such an address, so this is only a guard).
fn proxy(p: &crawlcraft_core::ProxySettings) -> Option<ureq::Proxy> {
    let mut b = ureq::Proxy::builder(ureq::ProxyProtocol::Http).host(p.host.trim()).port(p.port);
    if let Some((user, password)) = &p.credentials {
        b = b.username(user).password(password);
    }
    b.build().ok()
}

/// GETs `url`. `Err` carries the reason there was no response (shown as the Status).
pub fn get(client: &Client, url: &str, limit: u64, headers: &[(String, String)]) -> Result<Fetched, Failure> {
    let started = Instant::now();
    client.wire.reset();
    let mut req = client.agent.get(url);
    for (k, v) in headers.iter().filter(|(k, _)| !k.trim().is_empty()) {
        req = req.header(k.trim(), v.as_str());
    }
    let mut resp = req.call().map_err(|e| Failure { kind: kind(&e, started.elapsed()), reason: describe(e) })?;
    let status = resp.status();
    let reason = status.canonical_reason().unwrap_or("").to_string();
    let mut headers: Vec<(String, String)> = resp.headers().iter().map(|(k, v)| (k.as_str().to_string(), v.to_str().unwrap_or("").to_string())).collect();
    for name in ["content-encoding", "content-length"] {
        if !headers.iter().any(|(k, _)| k == name)
            && let Some(v) = client.wire.header(name)
        {
            headers.push((name.into(), v));
        }
    }
    let http_version = format!("{:?}", resp.version()).replace("HTTP/", "");
    let mut too_large = false;
    let (body, body_error) = match resp.body_mut().with_config().limit(limit).read_to_vec() {
        Ok(b) => (b, None),
        Err(e) => {
            too_large = matches!(e, ureq::Error::BodyExceedsLimit(_));
            (Vec::new(), Some(e.to_string()))
        }
    };
    // A chunked body's count includes the few bytes that frame each chunk.
    let transferred = client.wire.body_bytes();
    Ok(Fetched {
        status: status.as_u16(),
        reason,
        headers,
        body,
        body_error,
        too_large,
        transferred,
        elapsed_ms: started.elapsed().as_millis() as u64,
        http_version,
    })
}

fn kind(e: &ureq::Error, after: Duration) -> FailKind {
    use std::io::ErrorKind as K;
    match e {
        ureq::Error::Timeout(_) => FailKind::Dropped,
        ureq::Error::HostNotFound => FailKind::Dns,
        ureq::Error::ConnectionFailed if after < crate::throttle::REFUSED_WITHIN => FailKind::Refused,
        ureq::Error::ConnectionFailed => FailKind::Dropped,
        ureq::Error::Tls(_) | ureq::Error::Rustls(_) => FailKind::Tls,
        ureq::Error::Io(io) => match io.kind() {
            K::ConnectionRefused => FailKind::Refused,
            K::ConnectionReset | K::ConnectionAborted | K::BrokenPipe | K::UnexpectedEof | K::TimedOut => FailKind::Dropped,
            // How rustls reports a certificate it doesn't accept.
            K::InvalidData => FailKind::Tls,
            _ => FailKind::Other,
        },
        _ => FailKind::Other,
    }
}

fn describe(e: ureq::Error) -> String {
    match e {
        ureq::Error::Timeout(_) => "Connection Timeout".into(),
        ureq::Error::HostNotFound => "DNS lookup failed".into(),
        ureq::Error::ConnectionFailed => "Connection Refused".into(),
        // The I/O error's own text says why (a TLS certificate refused, a reset...); its kind
        // alone ("invalid data") doesn't.
        ureq::Error::Io(io) => format!("Connection Error ({})", io.get_ref().map_or_else(|| io.kind().to_string(), ToString::to_string)),
        other => format!("Connection Error ({other})"),
    }
}

/// The credentials for `url`: those of its host, or of an address it is at or below. A password goes
/// to no other server, however alike the addresses are written.
pub fn credential_for<'a>(list: &'a [Credential], url: &str) -> Option<&'a Credential> {
    let url = url::Url::parse(url).ok()?;
    let host = url.host_str()?;
    list.iter().find(|c| {
        let target = c.target.trim();
        if !target.contains("://") {
            return host.eq_ignore_ascii_case(target);
        }
        url::Url::parse(target).is_ok_and(|t| t.host_str().is_some() && t.origin() == url.origin() && is_below(url.path(), t.path()))
    })
}

/// Whether `path` is `folder` or in it: `/admin` holds `/admin/users`, not `/administration`.
fn is_below(path: &str, folder: &str) -> bool {
    path.strip_prefix(folder).is_some_and(|rest| rest.is_empty() || rest.starts_with('/') || folder.ends_with('/'))
}

/// An `Authorization: Basic` value.
pub fn basic_auth(user: &str, password: &str) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let data = format!("{user}:{password}").into_bytes();
    let mut out = String::from("Basic ");
    for chunk in data.chunks(3) {
        let b = [chunk[0], chunk.get(1).copied().unwrap_or(0), chunk.get(2).copied().unwrap_or(0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ABC[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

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
