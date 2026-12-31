//! One HTTP request: redirects are not followed (they're recorded and queued), error statuses are
//! answers, not failures.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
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
    line: Line,
    helper: Option<Helper>,
}

/// What requests go through.
#[derive(Clone, Debug)]
struct Line {
    agent: ureq::Agent,
    wire: Wire,
}

/// One request.
struct Ask {
    url: String,
    /// What to POST; without it, it's a GET.
    body: Option<String>,
    headers: Vec<(String, String)>,
    limit: u64,
}

/// A thread that makes the requests of a client which must be able to walk away from them. An address being looked up or
/// connected to can't be interrupted, so the thread is left to run into its time limit alone.
#[derive(Debug)]
struct Helper {
    /// Each request with where its answer goes.
    asks: Sender<(Ask, Sender<Result<Fetched, Failure>>)>,
    over: Arc<AtomicBool>,
}

/// How long it may take to see that a request isn't wanted any more.
const GLANCE: Duration = Duration::from_millis(50);

impl Helper {
    fn new(line: Line, over: Arc<AtomicBool>) -> Helper {
        let (asks, asked) = channel::<(Ask, Sender<_>)>();
        std::thread::spawn(move || {
            for (ask, answer) in asked {
                let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| line.send(&ask)));
                // Nobody waits for it any more after a stop.
                let _ = answer.send(got.unwrap_or_else(|_| Err(broken("Internal Error"))));
            }
        });
        Helper { asks, over }
    }

    fn send(&self, line: &Line, ask: Ask) -> Result<Fetched, Failure> {
        let stopped = || Err(Failure { kind: FailKind::Dropped, reason: "Stopped".into() });
        let (tell, answer) = channel();
        if self.over.load(Ordering::Relaxed) || self.asks.send((ask, tell)).is_err() {
            return stopped();
        }
        loop {
            match answer.recv_timeout(GLANCE) {
                Ok(got) => return got,
                Err(RecvTimeoutError::Timeout) if self.over.load(Ordering::Relaxed) => {
                    // What is being read or written ends at once.
                    line.agent.clone().shutdown();
                    return stopped();
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err(broken("Internal Error")),
            }
        }
    }
}

fn broken(why: &str) -> Failure {
    Failure { kind: FailKind::Other, reason: why.into() }
}

/// A client as [`agent`] makes it, whose requests end soon after `over` is set. It makes none after that.
pub fn agent_until(config: &CrawlConfig, over: Arc<AtomicBool>) -> Result<Client, String> {
    let client = agent(config)?;
    let helper = Helper::new(client.line.clone(), over);
    Ok(Client { helper: Some(helper), ..client })
}

pub fn agent(config: &CrawlConfig) -> Result<Client, String> {
    let sys = &config.system;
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
    builder = builder.tls_config(ureq::tls::TlsConfig::builder().root_certs(crate::certs::roots(&sys.trusted_certs)).build());
    let wire = Wire::new(sys.proxy.is_some());
    let connector = DefaultConnector::default().chain(wire.clone());
    let agent = ureq::Agent::with_parts(builder.build(), connector, DefaultResolver::default());
    Ok(Client { line: Line { agent, wire }, helper: None })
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

/// GETs `url`. `Err` carries the reason there was no response (shown as the Status).
pub fn get(client: &Client, url: &str, limit: u64, headers: &[(String, String)]) -> Result<Fetched, Failure> {
    client.send(Ask { url: url.into(), body: None, headers: headers.to_vec(), limit })
}

/// POSTs `body` to `url`, as [`get`] GETs.
pub fn post(client: &Client, url: &str, limit: u64, headers: &[(String, String)], body: &str) -> Result<Fetched, Failure> {
    client.send(Ask { url: url.into(), body: Some(body.into()), headers: headers.to_vec(), limit })
}

fn with<B>(mut req: ureq::RequestBuilder<B>, headers: &[(String, String)]) -> ureq::RequestBuilder<B> {
    for (k, v) in headers.iter().filter(|(k, _)| !k.trim().is_empty()) {
        req = req.header(k.trim(), v.as_str());
    }
    req
}

impl Client {
    fn send(&self, ask: Ask) -> Result<Fetched, Failure> {
        match &self.helper {
            Some(h) => h.send(&self.line, ask),
            None => self.line.send(&ask),
        }
    }
}

impl Line {
    fn send(&self, ask: &Ask) -> Result<Fetched, Failure> {
        let (agent, url) = (&self.agent, ask.url.as_str());
        match &ask.body {
            Some(body) => read(&self.wire, ask.limit, || with(agent.post(url), &ask.headers).send(body)),
            None => read(&self.wire, ask.limit, || with(agent.get(url), &ask.headers).call()),
        }
    }
}

fn read(wire: &Wire, limit: u64, go: impl FnOnce() -> Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Result<Fetched, Failure> {
    let started = Instant::now();
    wire.reset();
    let mut resp = go().map_err(|e| Failure { kind: kind(&e, started.elapsed()), reason: describe(e) })?;
    let status = resp.status();
    let reason = status.canonical_reason().unwrap_or("").to_string();
    let mut headers: Vec<(String, String)> = resp.headers().iter().map(|(k, v)| (k.as_str().to_string(), v.to_str().unwrap_or("").to_string())).collect();
    for name in ["content-encoding", "content-length"] {
        if !headers.iter().any(|(k, _)| k == name)
            && let Some(v) = wire.header(name)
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
    let transferred = wire.body_bytes();
    Ok(Fetched {
        status: status.as_u16(),
        reason,
        headers,
        asked: wire.asked(),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crawlcraft_core::ProxySettings;

    #[test]
    fn a_proxy_that_cannot_be_built_stops_the_agent_instead_of_going_direct() {
        let mut config = CrawlConfig::default();
        config.system.proxy = Some(ProxySettings { host: "bad host".into(), port: 3128, credentials: None });
        assert!(agent(&config).is_err());
    }

    #[test]
    fn behind_a_proxy_the_pages_own_request_and_answer_are_kept_not_the_tunnels() {
        use std::io::{BufRead, BufReader, Write};
        const BODY: &str = "through the proxy";
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        // Opens a tunnel if asked for one, and answers the request itself. Returns whether it was told the password.
        let proxy = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut reader = BufReader::new(stream.try_clone().expect("clone"));
            let mut told = false;
            loop {
                let head: Vec<String> = (&mut reader).lines().map_while(Result::ok).take_while(|l| !l.is_empty()).collect();
                told |= head.iter().any(|l| l.eq_ignore_ascii_case("proxy-authorization: Basic dTpw"));
                if head.first().is_some_and(|l| l.starts_with("CONNECT ")) {
                    stream.write_all(b"HTTP/1.1 200 OK\r\n\r\n").expect("opened");
                    continue;
                }
                write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{BODY}", BODY.len()).expect("answered");
                return told;
            }
        });
        let mut config = CrawlConfig::default();
        config.system.proxy = Some(ProxySettings { host: "127.0.0.1".into(), port, credentials: Some(("u".into(), "p".into())) });
        let got = get(&agent(&config).expect("agent"), "http://by-proxy.test/", 1024, &[]).expect("answer");
        assert!(proxy.join().expect("proxy"), "the proxy got the password");
        let host = got.asked.iter().find(|(k, _)| k.eq_ignore_ascii_case("host")).map(|(_, v)| v.as_str());
        assert_eq!(host, Some("by-proxy.test"), "{:?}", got.asked);
        assert_eq!((got.body.as_slice(), got.transferred), (BODY.as_bytes(), BODY.len() as u64));
    }
}
