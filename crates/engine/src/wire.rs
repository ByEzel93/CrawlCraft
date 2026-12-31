//! What an answer looked like on the wire. ureq unpacks a compressed body itself and then drops the
//! headers that described it, so a layer over its connection keeps the head and counts the bytes.

use std::sync::{Arc, Mutex, PoisonError};
use ureq::unversioned::transport::{Buffers, ConnectionDetails, Connector, NextTimeout, Transport};

/// No answer's head is longer than this; what goes past it isn't kept.
const MAX_HEAD: usize = 256 * 1024;
/// What ends a head.
const END: &[u8] = b"\r\n\r\n";

/// A request's head, then the answer being read: its head, and how many bytes followed it.
#[derive(Debug, Default)]
struct Answer {
    asked: Vec<u8>,
    head: Vec<u8>,
    complete: bool,
    body: u64,
}

impl Answer {
    /// Bytes of the request on their way out; its body isn't kept.
    fn ask(&mut self, bytes: &[u8]) {
        if self.asked.len() > MAX_HEAD || self.asked.ends_with(END) {
            return;
        }
        // The end of the head may be split between two writes.
        let from = self.asked.len().saturating_sub(END.len() - 1);
        self.asked.extend_from_slice(bytes);
        if let Some(end) = self.asked.get(from..).unwrap_or_default().windows(END.len()).position(|w| w == END) {
            self.asked.truncate(from + end + END.len());
        }
    }

    /// The request's headers, as they were sent.
    fn asked(&self) -> Vec<(String, String)> {
        let head = String::from_utf8_lossy(&self.asked);
        head.lines().skip(1).filter_map(|l| l.split_once(':')).map(|(k, v)| (k.trim().to_string(), v.trim().to_string())).collect()
    }

    fn add(&mut self, bytes: &[u8]) {
        if self.complete {
            self.body += bytes.len() as u64;
            return;
        }
        self.head.extend_from_slice(bytes);
        if let Some(end) = self.head.windows(END.len()).position(|w| w == END).map(|i| i + END.len()) {
            let rest = self.head.split_off(end);
            // An interim answer (103 Early Hints) comes before the real one.
            if self.head.split(|b| *b == b' ').nth(1).is_some_and(|code| code.starts_with(b"1")) {
                self.head.clear();
                return self.add(&rest);
            }
            (self.complete, self.body) = (true, rest.len() as u64);
        } else if self.head.len() > MAX_HEAD {
            self.complete = true;
        }
    }

    fn header(&self, name: &str) -> Option<String> {
        String::from_utf8_lossy(&self.head)
            .lines()
            .filter_map(|l| l.split_once(':'))
            .find(|(k, _)| k.trim().eq_ignore_ascii_case(name))
            .map(|(_, v)| v.trim().to_string())
    }
}

/// Shared by an agent's connections. An agent here serves one request at a time.
#[derive(Debug, Clone)]
pub struct Wire {
    answer: Arc<Mutex<Answer>>,
    /// The agent goes through a proxy.
    proxied: bool,
}

impl Wire {
    pub fn new(proxied: bool) -> Wire {
        Wire { answer: Arc::default(), proxied }
    }

    fn with<T>(&self, f: impl FnOnce(&mut Answer) -> T) -> T {
        f(&mut self.answer.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// Forgets the last answer, before a request.
    pub fn reset(&self) {
        self.with(|a| *a = Answer::default());
    }

    /// A header as it was sent.
    pub fn header(&self, name: &str) -> Option<String> {
        self.with(|a| a.header(name))
    }

    /// The headers of the request.
    pub fn asked(&self) -> Vec<(String, String)> {
        self.with(|a| a.asked())
    }

    /// The bytes of the body as they came, compressed if they were.
    pub fn body_bytes(&self) -> u64 {
        self.with(|a| a.body)
    }
}

impl<In: Transport> Connector<In> for Wire {
    type Out = Watched<In>;

    fn connect(&self, details: &ConnectionDetails, chained: Option<In>) -> Result<Option<Watched<In>>, ureq::Error> {
        // Behind a proxy ureq makes two connections, one in the other: to the proxy, with settings that name none, and
        // to the site through it. Only the site's is looked at.
        let to_proxy = self.proxied && details.config.proxy().is_none();
        Ok(chained.map(|inner| Watched { inner, wire: (!to_proxy).then(|| self.clone()) }))
    }
}

/// A connection whose bytes are looked at.
#[derive(Debug)]
pub struct Watched<T> {
    inner: T,
    /// None for the connection to a proxy.
    wire: Option<Wire>,
}

impl<T: Transport> Transport for Watched<T> {
    fn buffers(&mut self) -> &mut dyn Buffers {
        self.inner.buffers()
    }

    fn transmit_output(&mut self, amount: usize, timeout: NextTimeout) -> Result<(), ureq::Error> {
        if let Some(wire) = &self.wire
            && let Some(bytes) = self.inner.buffers().output().get(..amount)
        {
            wire.with(|a| a.ask(bytes));
        }
        self.inner.transmit_output(amount, timeout)
    }

    fn await_input(&mut self, timeout: NextTimeout) -> Result<bool, ureq::Error> {
        let before = self.inner.buffers().input().len();
        let progress = self.inner.await_input(timeout)?;
        if let Some(wire) = &self.wire
            && let Some(new) = self.inner.buffers().input().get(before..)
        {
            wire.with(|a| a.add(new));
        }
        Ok(progress)
    }

    fn is_open(&mut self) -> bool {
        self.inner.is_open()
    }

    fn is_tls(&self) -> bool {
        self.inner.is_tls()
    }
}

#[cfg(test)]
mod tests {
    use super::Answer;

    #[test]
    fn a_requests_headers_are_read_without_its_body() {
        let sent = b"POST /a HTTP/1.1\r\nHost: a.test\r\nAccept: */*\r\n\r\nX: 1\r\n\r\n";
        for step in [1, 7, sent.len()] {
            let mut a = Answer::default();
            sent.chunks(step).for_each(|c| a.ask(c));
            let found = a.asked();
            assert_eq!(found.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect::<Vec<_>>(), [("Host", "a.test"), ("Accept", "*/*")], "in steps of {step}");
        }
    }

    #[test]
    fn the_head_and_the_body_are_told_apart_however_the_bytes_arrive() {
        let sent = b"HTTP/1.1 103 Early Hints\r\nLink: x\r\n\r\nHTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\n\r\n12345";
        for step in [1, 7, sent.len()] {
            let mut a = Answer::default();
            sent.chunks(step).for_each(|c| a.add(c));
            assert_eq!((a.body, a.header("content-encoding").as_deref(), a.header("link")), (5, Some("gzip"), None), "in steps of {step}");
        }
    }
}
