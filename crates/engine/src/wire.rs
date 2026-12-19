//! What an answer looked like on the wire. ureq unpacks a compressed body itself and then drops the
//! headers that described it, so a layer over its connection keeps the head and counts the bytes.

use std::sync::{Arc, Mutex, PoisonError};
use ureq::unversioned::transport::{Buffers, ConnectionDetails, Connector, NextTimeout, Transport};

/// No answer's head is longer than this; what goes past it isn't kept.
const MAX_HEAD: usize = 256 * 1024;

/// The answer being read: its head, and how many bytes followed it.
#[derive(Debug, Default)]
struct Answer {
    head: Vec<u8>,
    complete: bool,
    body: u64,
}

impl Answer {
    fn add(&mut self, bytes: &[u8]) {
        if self.complete {
            self.body += bytes.len() as u64;
            return;
        }
        self.head.extend_from_slice(bytes);
        if let Some(end) = self.head.windows(4).position(|w| w == b"\r\n\r\n").map(|i| i + 4) {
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
#[derive(Debug, Clone, Default)]
pub struct Wire(Arc<Mutex<Answer>>);

impl Wire {
    fn with<T>(&self, f: impl FnOnce(&mut Answer) -> T) -> T {
        f(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// Forgets the last answer, before a request.
    pub fn reset(&self) {
        self.with(|a| *a = Answer::default());
    }

    /// A header as it was sent.
    pub fn header(&self, name: &str) -> Option<String> {
        self.with(|a| a.header(name))
    }

    /// The bytes of the body as they came, compressed if they were.
    pub fn body_bytes(&self) -> u64 {
        self.with(|a| a.body)
    }
}

impl<In: Transport> Connector<In> for Wire {
    type Out = Watched<In>;

    fn connect(&self, _: &ConnectionDetails, chained: Option<In>) -> Result<Option<Watched<In>>, ureq::Error> {
        Ok(chained.map(|inner| Watched { inner, wire: self.clone() }))
    }
}

/// A connection whose incoming bytes are counted.
#[derive(Debug)]
pub struct Watched<T> {
    inner: T,
    wire: Wire,
}

impl<T: Transport> Transport for Watched<T> {
    fn buffers(&mut self) -> &mut dyn Buffers {
        self.inner.buffers()
    }

    fn transmit_output(&mut self, amount: usize, timeout: NextTimeout) -> Result<(), ureq::Error> {
        self.inner.transmit_output(amount, timeout)
    }

    fn await_input(&mut self, timeout: NextTimeout) -> Result<bool, ureq::Error> {
        let before = self.inner.buffers().input().len();
        let progress = self.inner.await_input(timeout)?;
        if let Some(new) = self.inner.buffers().input().get(before..) {
            self.wire.with(|a| a.add(new));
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
    fn the_head_and_the_body_are_told_apart_however_the_bytes_arrive() {
        let sent = b"HTTP/1.1 103 Early Hints\r\nLink: x\r\n\r\nHTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\n\r\n12345";
        for step in [1, 7, sent.len()] {
            let mut a = Answer::default();
            sent.chunks(step).for_each(|c| a.add(c));
            assert_eq!((a.body, a.header("content-encoding").as_deref(), a.header("link")), (5, Some("gzip"), None), "in steps of {step}");
        }
    }
}
