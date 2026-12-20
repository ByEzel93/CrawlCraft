//! Certificates the user trusts on top of the usual ones (Settings › Trusted Certificates): reading
//! them from a file, describing them, and the set of roots a crawl checks sites against.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use chrono::{DateTime, Utc};
use crawlcraft_core::{CrawlConfig, SystemSettings};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{CertificateError, DigitallySignedStruct, NamedGroup, SignatureScheme};
use ureq::tls::{Certificate, RootCerts};
use x509_parser::prelude::{FromDer, X509Certificate};

/// What a certificate says about itself, to show in a list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CertInfo {
    /// The certificate itself (DER).
    pub der: Vec<u8>,
    /// Who it was issued to (its common name, or the whole subject when it has none).
    pub subject: String,
    /// Who issued it.
    pub issuer: String,
    /// Whether it signed itself, as the root of an authority does.
    pub self_signed: bool,
    /// When it stops being valid.
    pub expires: Option<DateTime<Utc>>,
}

impl CertInfo {
    pub fn expired(&self, now: DateTime<Utc>) -> bool {
        self.expires.is_some_and(|e| e < now)
    }
}

/// Reads one certificate's details from its DER bytes.
pub fn describe(der: &[u8]) -> Result<CertInfo, String> {
    let (_, cert) = X509Certificate::from_der(der).map_err(|e| format!("Not an X.509 certificate: {e}"))?;
    let name = |n: &x509_parser::x509::X509Name<'_>| {
        printable(&n.iter_common_name().next().and_then(|c| c.as_str().ok()).map_or_else(|| n.to_string(), str::to_string))
    };
    let expires = DateTime::<Utc>::from_timestamp(cert.validity().not_after.timestamp(), 0);
    Ok(CertInfo { der: der.to_vec(), subject: name(cert.subject()), issuer: name(cert.issuer()), self_signed: cert.subject() == cert.issuer(), expires })
}

/// A name from a certificate with each control character written as a `\u{…}` escape, so a name
/// the server chose can't move the cursor, set a window title or write to the clipboard when shown.
fn printable(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        if c.is_control() {
            out.extend(c.escape_unicode());
        } else {
            out.push(c);
        }
    }
    out
}

/// Reads every certificate in a file's bytes: PEM (one or more `CERTIFICATE` blocks) or a single
/// DER certificate.
pub fn read(bytes: &[u8]) -> Result<Vec<CertInfo>, String> {
    if bytes.starts_with(b"-----BEGIN") || std::str::from_utf8(bytes).is_ok_and(|t| t.contains("-----BEGIN")) {
        let mut out = Vec::new();
        for pem in x509_parser::pem::Pem::iter_from_buffer(bytes) {
            let pem = pem.map_err(|e| format!("The PEM file couldn't be read: {e}"))?;
            if pem.label == "CERTIFICATE" {
                out.push(describe(&pem.contents)?);
            }
        }
        if out.is_empty() {
            return Err("The file holds no certificate.".into());
        }
        Ok(out)
    } else {
        Ok(vec![describe(bytes)?])
    }
}

/// What a site showed to prove who it is.
#[derive(Clone, Debug)]
pub struct Shown {
    /// The site's own certificate first, then the one that signed it, and so on.
    pub chain: Vec<CertInfo>,
    /// Whether a crawl trusts the site as it is.
    pub trusted: bool,
}

impl Shown {
    /// The certificate to trust so that this site, and others of the same authority, are: the last.
    pub fn authority(&self) -> Option<&CertInfo> {
        self.chain.last()
    }
}

/// Time for each step of looking at a site's certificates.
const PATIENCE: Duration = Duration::from_secs(15);

/// The certificates the HTTPS site at `address` shows, reached as crawls reach it (through the
/// proxy, if one is set). Nothing is
/// asked of a site that isn't trusted: the connection ends once its certificates are known.
pub fn discover(address: &str, system: &SystemSettings) -> Result<Shown, String> {
    let address = address.trim();
    let url = if address.contains("://") { url::Url::parse(address) } else { url::Url::parse(&format!("https://{address}")) };
    let url = url.map_err(|_| "This isn't a web address.".to_string())?;
    if url.scheme() != "https" {
        return Err("Only https:// addresses have certificates.".into());
    }
    let host = url.host_str().ok_or("This isn't a web address.")?.trim_matches(['[', ']']).to_string();
    let port = url.port_or_known_default().unwrap_or(443);
    let name = ServerName::try_from(host.clone()).map_err(|_| "This isn't a web address.".to_string())?;

    let mut provider = rustls::crypto::aws_lc_rs::default_provider();
    // The post-quantum keys make the first message too long for one packet, and some older servers
    // drop the connection then. Nothing secret is sent here, so they aren't needed.
    provider.kx_groups.retain(|g| !matches!(g.name(), NamedGroup::X25519MLKEM768 | NamedGroup::secp256r1MLKEM768));
    let provider = Arc::new(provider);
    let seen = Arc::new(Looker { schemes: provider.signature_verification_algorithms.supported_schemes(), shown: Mutex::default() });
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .dangerous()
        .with_custom_certificate_verifier(seen.clone())
        .with_no_client_auth();

    let mut stream = connect(&host, port, system).map_err(|e| format!("The site couldn't be reached: {e}"))?;
    let mut tls = rustls::ClientConnection::new(Arc::new(config), name).map_err(|e| e.to_string())?;
    // The looker always refuses, so this always ends in an error; what matters is what it saw.
    let ended = tls.complete_io(&mut stream);
    drop(stream);
    let ders = std::mem::take(&mut *seen.shown.lock().unwrap_or_else(PoisonError::into_inner));
    if ders.is_empty() {
        return Err(format!("The site showed no certificate: {}", ended.err().map(|e| e.to_string()).unwrap_or_default()));
    }
    // Asked as a crawl would ask, so the answer is the one a crawl gets.
    let config = CrawlConfig { system: system.clone(), ..CrawlConfig::default() };
    let trusted = crate::fetch::get(&crate::fetch::agent(&config)?, url.as_str(), config.max_body_bytes, &[]).is_ok();
    Ok(Shown { chain: ders.iter().map(|d| describe(d)).collect::<Result<_, _>>()?, trusted })
}

/// A connection to the host, through the proxy's tunnel when there is one.
fn connect(host: &str, port: u16, system: &SystemSettings) -> std::io::Result<TcpStream> {
    let open = |host: &str, port: u16| -> std::io::Result<TcpStream> {
        let mut last = std::io::Error::new(std::io::ErrorKind::NotFound, "DNS lookup failed");
        for at in (host, port).to_socket_addrs()?.filter(|a| a.is_ipv4() || !system.ipv4_only) {
            match TcpStream::connect_timeout(&at, PATIENCE) {
                Ok(s) => {
                    s.set_read_timeout(Some(PATIENCE))?;
                    s.set_write_timeout(Some(PATIENCE))?;
                    return Ok(s);
                }
                Err(e) => last = e,
            }
        }
        Err(last)
    };
    let Some(p) = &system.proxy else { return open(host, port) };
    let mut s = open(p.host.trim(), p.port)?;
    let to = if host.contains(':') { format!("[{host}]:{port}") } else { format!("{host}:{port}") };
    let auth = p.credentials.as_ref().map(|(u, w)| format!("Proxy-Authorization: {}\r\n", crate::auth::basic_auth(u, w))).unwrap_or_default();
    write!(s, "CONNECT {to} HTTP/1.1\r\nHost: {to}\r\n{auth}\r\n")?;
    // One byte at a time: what follows the answer belongs to the site.
    let (mut answer, mut byte) = (Vec::new(), [0]);
    while !answer.ends_with(b"\r\n\r\n") && answer.len() < 16 * 1024 {
        s.read_exact(&mut byte)?;
        answer.push(byte[0]);
    }
    let line = String::from_utf8_lossy(&answer).lines().next().unwrap_or_default().to_string();
    if line.split(' ').nth(1).is_some_and(|code| code.starts_with('2')) { Ok(s) } else { Err(std::io::Error::other(format!("the proxy answered: {line}"))) }
}

/// Notes the certificates a site shows, then refuses them all, so nothing is ever sent over the
/// connection.
#[derive(Debug)]
struct Looker {
    schemes: Vec<SignatureScheme>,
    shown: Mutex<Vec<Vec<u8>>>,
}

const REFUSED: rustls::Error = rustls::Error::InvalidCertificate(CertificateError::ApplicationVerificationFailure);

impl ServerCertVerifier for Looker {
    fn verify_server_cert(
        &self,
        own: &CertificateDer<'_>,
        others: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        *self.shown.lock().unwrap_or_else(PoisonError::into_inner) = std::iter::once(own).chain(others).map(|c| c.to_vec()).collect();
        Err(REFUSED)
    }

    fn verify_tls12_signature(&self, _: &[u8], _: &CertificateDer<'_>, _: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        Err(REFUSED)
    }

    fn verify_tls13_signature(&self, _: &[u8], _: &CertificateDer<'_>, _: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        Err(REFUSED)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.schemes.clone()
    }
}

/// Certificates as the text of a `.pem` file.
pub fn pem(certs: &[CertInfo]) -> String {
    use base64::Engine;
    let mut out = String::new();
    for c in certs {
        let text = base64::engine::general_purpose::STANDARD.encode(&c.der);
        out.push_str("-----BEGIN CERTIFICATE-----\n");
        for (i, ch) in text.chars().enumerate() {
            if i > 0 && i % 64 == 0 {
                out.push('\n');
            }
            out.push(ch);
        }
        out.push_str("\n-----END CERTIFICATE-----\n");
    }
    out
}

/// The roots a crawl trusts. Without extras: the operating system's own check, as a browser does
/// (its trusted roots, and on macOS and Windows it fetches a missing intermediate certificate a
/// site didn't send). With `extra`: the usual web roots (Mozilla's list) plus them.
pub fn roots(extra: &[Vec<u8>]) -> RootCerts {
    if extra.is_empty() {
        return RootCerts::PlatformVerifier;
    }
    let usual = webpki_root_certs::TLS_SERVER_ROOT_CERTS.iter().map(|c| Certificate::from_der(c.as_ref()).to_owned());
    let mine = extra.iter().map(|d| Certificate::from_der(d).to_owned());
    RootCerts::Specific(Arc::new(usual.chain(mine).collect()))
}
