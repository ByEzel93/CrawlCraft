//! Keeps what comparing the pages' embeddings came to, and compares them again only when they or
//! their settings changed. The window has it done beside it; everyone else waits.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;

use crawlcraft_core::PageRecord;
use crawlcraft_core::embeddings::{EmbeddingChecks, Semantic};

#[derive(Default)]
pub(crate) struct Comparing {
    /// Compare on a thread of its own; the results come with a later look.
    pub(crate) beside: bool,
    known: Option<(u64, Arc<Semantic>)>,
    running: Option<Running>,
    /// The pages were looked at while their numbers were still coming in.
    put_off: bool,
}

struct Running {
    /// The fingerprint of what is compared.
    of: u64,
    stop: Arc<AtomicBool>,
    thread: JoinHandle<Option<Semantic>>,
}

impl Comparing {
    /// What is known about `records`, and whether more is on its way. `settled` says that no more
    /// numbers are being asked for.
    pub(crate) fn look(&mut self, records: &Arc<Vec<PageRecord>>, checks: &EmbeddingChecks, settled: bool) -> (Arc<Semantic>, bool) {
        self.put_off = !settled;
        if !settled {
            self.stop();
            return self.known.as_ref().map_or_else(|| (Arc::default(), true), |k| (Arc::clone(&k.1), false));
        }
        let Some(now) = checks.fingerprint(records) else {
            self.stop();
            self.known = None;
            return Default::default();
        };
        if let Some((of, known)) = &self.known
            && *of == now
        {
            let known = Arc::clone(known);
            self.stop();
            return (known, false);
        }
        if self.running.as_ref().is_some_and(|r| r.of == now) {
            return (Arc::default(), true);
        }
        self.stop();
        if !self.beside {
            let found = Arc::new(Semantic::compute(records, checks, &AtomicBool::new(false)).unwrap_or_default());
            self.known = Some((now, Arc::clone(&found)));
            return (found, false);
        }
        let stop = Arc::new(AtomicBool::new(false));
        let (records, checks, stopped) = (Arc::clone(records), checks.clone(), Arc::clone(&stop));
        let thread = std::thread::spawn(move || Semantic::compute(&records, &checks, &stopped));
        self.running = Some(Running { of: now, stop, thread });
        (Arc::default(), true)
    }

    /// Whether there is more to know than at the last look: a comparison has ended, or the numbers
    /// it waited for are all there.
    pub(crate) fn news(&mut self, settled: bool) -> bool {
        match self.running.take() {
            Some(r) if r.thread.is_finished() => {
                // A comparison that failed isn't tried again until something changes.
                self.known = Some((r.of, Arc::new(r.thread.join().ok().flatten().unwrap_or_default())));
                true
            }
            running => {
                self.running = running;
                self.put_off && settled
            }
        }
    }

    pub(crate) fn running(&self) -> bool {
        self.running.is_some()
    }

    fn stop(&mut self) {
        if let Some(r) = self.running.take() {
            r.stop.store(true, Ordering::Relaxed);
        }
    }
}

impl Drop for Comparing {
    fn drop(&mut self) {
        self.stop();
    }
}
