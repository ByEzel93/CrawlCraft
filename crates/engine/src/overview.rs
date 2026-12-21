//! How many records sit under every tab and filter (the side summary and the Issues list).

use std::collections::HashMap;

use crawlcraft_core::tabs::matches;
use crawlcraft_core::{Analysis, FilterId, PageRecord, TabId, Thresholds};

#[derive(Clone, Debug, Default)]
pub struct FilterCounts {
    counts: HashMap<(TabId, FilterId), usize>,
    pub internal: usize,
    pub external: usize,
    pub internal_indexable: usize,
    pub internal_non_indexable: usize,
    pub blocked_internal: usize,
    pub blocked_external: usize,
    pub total: usize,
    /// Those robots.txt didn't keep from being crawled.
    pub crawled: usize,
}

impl FilterCounts {
    pub fn compute(records: &[PageRecord], a: &Analysis, th: &Thresholds) -> FilterCounts {
        let mut c = FilterCounts { total: records.iter().filter(|r| a.picked(r)).count(), ..FilterCounts::default() };
        for r in records.iter().filter(|r| a.picked(r)) {
            c.crawled += usize::from(!r.blocked_by_robots);
            if r.internal {
                c.internal += 1;
                if r.blocked_by_robots || r.robots_disallowed {
                    c.blocked_internal += 1;
                }
                // Every internal URL counts, whatever its type: an image that answers 200 is
                // indexable, a redirect is not (as the modelled program counts them).
                match r.indexability {
                    crawlcraft_core::Indexability::Indexable => c.internal_indexable += 1,
                    crawlcraft_core::Indexability::NonIndexable => c.internal_non_indexable += 1,
                    crawlcraft_core::Indexability::Unknown => {}
                }
            } else {
                c.external += 1;
                if r.blocked_by_robots || r.robots_disallowed {
                    c.blocked_external += 1;
                }
            }
        }
        for tab in TabId::ALL.into_iter().filter(|t| t.supported()) {
            for f in tab.filters_in(a) {
                let n = records.iter().filter(|r| matches(tab, f, r, a, th)).count();
                c.counts.insert((tab, f), n);
            }
        }
        c
    }

    pub fn get(&self, tab: TabId, filter: FilterId) -> usize {
        self.counts.get(&(tab, filter)).copied().unwrap_or(0)
    }
}
