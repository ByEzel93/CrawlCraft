//! Certificates the user trusts on top of the usual ones (Settings › Trusted Certificates): reading
//! them from a file, describing them, and the set of roots a crawl checks sites against.

use std::sync::Arc;

use chrono::{DateTime, Utc};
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
    let name = |n: &x509_parser::x509::X509Name<'_>| n.iter_common_name().next().and_then(|c| c.as_str().ok()).map_or_else(|| n.to_string(), str::to_string);
    let expires = DateTime::<Utc>::from_timestamp(cert.validity().not_after.timestamp(), 0);
    Ok(CertInfo { der: der.to_vec(), subject: name(cert.subject()), issuer: name(cert.issuer()), expires })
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
