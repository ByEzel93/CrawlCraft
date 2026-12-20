//! One HTTP request: redirects are not followed (they're recorded and queued), error statuses are
//! answers, not failures.

use std::time::{Duration, Instant};

use crate::wire::Wire;
use crawlcraft_core::CrawlConfig;
use ureq::unversioned::{
    resolver::DefaultResolver,
    transport::{Connector as _, DefaultConnector},
};

pub struct Fetched {
    pub status: u16,
    pub reason: String,
    pub headers: Vec<(String, String)>,
    /// The request's headers, passwords included.
    pub asked: Vec<(String, String)>,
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

pub fn agent(config: &CrawlConfig) -> Result<Client, String> {
    let sys = &config.system;
---ENDPATCH===
    let family = if sys.ipv4_only { ureq::config::IpFamily::Ipv4Only } else { ureq::config::IpFamily::Any };
    let mut builder = ureq::Agent::config_builder()
        .max_redirects(0)
        .http_status_as_error(false)
        .user_agent(config.user_agent.as_str())
        .timeout_global(Some(Duration::from_secs(config.response_timeout_secs)))
        .ip_family(family);
    if let Some(p) = &sys.proxy {
        builder = builder.proxy(Some(proxy(p)?));
    }
---ENDPATCH===
    builder = builder.tls_config(ureq::tls::TlsConfig::builder().root_certs(crate::certs::roots(&sys.trusted_certs)).build());
    let wire = Wire::default();
    let connector = DefaultConnector::default().chain(wire.clone());
    Ok(Client { agent: ureq::Agent::with_parts(builder.build(), connector, DefaultResolver::default()), wire })
---ENDPATCH===
}

/// The proxy for the Settings' address. The Settings dialog refuses an address that doesn't make one,
/// but a crawl must not go direct in its place, so a proxy that can't be built is an error.
fn proxy(p: &crawlcraft_core::ProxySettings) -> Result<ureq::Proxy, String> {
    let mut b = ureq::Proxy::builder(ureq::ProxyProtocol::Http).host(p.host.trim()).port(p.port);
    if let Some((user, password)) = &p.credentials {
        b = b.username(user).password(password);
    }
    b.build().map_err(|e| format!("The proxy couldn't be used ({e})"))
}
---ENDPATCH===

/// GETs `url`. `Err` carries the reason there was no response (shown as the Status).
pub fn get(client: &Client, url: &str, limit: u64, headers: &[(String, String)]) -> Result<Fetched, Failure> {
    let req = with(client.agent.get(url), headers);
    send(client, limit, || req.call())
}

/// POSTs `body` to `url`, as [`get`] GETs.
pub fn post(client: &Client, url: &str, limit: u64, headers: &[(String, String)], body: &str) -> Result<Fetched, Failure> {
    let req = with(client.agent.post(url), headers);
    send(client, limit, || req.send(body))
}

fn with<B>(mut req: ureq::RequestBuilder<B>, headers: &[(String, String)]) -> ureq::RequestBuilder<B> {
    for (k, v) in headers.iter().filter(|(k, _)| !k.trim().is_empty()) {
        req = req.header(k.trim(), v.as_str());
    }
    req
}

fn send(client: &Client, limit: u64, go: impl FnOnce() -> Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Result<Fetched, Failure> {
    let started = Instant::now();
    client.wire.reset();
    let mut resp = go().map_err(|e| {
        let after = started.elapsed();
        Failure { kind: kind(&e, after), reason: describe(e, after) }
    })?;
---ENDPATCH===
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
        asked: client.wire.asked(),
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

fn describe(e: ureq::Error, after: Duration) -> String {
    match e {
        ureq::Error::Timeout(_) => "Connection Timeout".into(),
        ureq::Error::HostNotFound => "DNS lookup failed".into(),
        ureq::Error::ConnectionFailed if after < crate::throttle::REFUSED_WITHIN => "Connection Refused".into(),
        ureq::Error::ConnectionFailed => "Connection Dropped".into(),
---ENDPATCH===
        // The I/O error's own text says why (a TLS certificate refused, a reset...); its kind
        // alone ("invalid data") doesn't.
        ureq::Error::Io(io) => format!("Connection Error ({})", io.get_ref().map_or_else(|| io.kind().to_string(), ToString::to_string)),
        other => format!("Connection Error ({other})"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crawlcraft_core::ProxySettings;

    #[test]
    fn a_connection_dropped_after_a_while_is_not_called_refused() {
        assert_eq!(describe(ureq::Error::ConnectionFailed, Duration::from_secs(5)), "Connection Dropped");
        assert_eq!(describe(ureq::Error::ConnectionFailed, Duration::from_millis(10)), "Connection Refused");
    }

    #[test]
    fn a_proxy_that_cannot_be_built_stops_the_agent_instead_of_going_direct() {
        let mut config = CrawlConfig::default();
        config.system.proxy = Some(ProxySettings { host: "bad host".into(), port: 3128, credentials: None });
        assert!(agent(&config).is_err());
    }
}
---ENDPATCH===
