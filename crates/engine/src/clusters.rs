//! The Content Cluster Diagram's data: the points, worked out beside the window, and the links
//! between the pages drawn.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::mpsc::Receiver;

use crawlcraft_core::clusters::{self, ClusterSettings, Halt, Point, Progress};

use crate::links::LinkTable;
use crate::session::Session;

impl Session {
    /// Puts the pages of the segment shown on a plane by the numbers of `prompt`. Runs beside the
    /// caller; `progress` says how far it is and can stop it.
    pub fn plot_clusters(&mut self, prompt: String, settings: ClusterSettings, progress: Arc<Progress>) -> Receiver<Result<Vec<Point>, Halt>> {
        let (a, pick) = (self.analysis(), self.pick());
        let records = self.with_data(|d| Arc::clone(&d.records));
        crate::in_background(move || {
            let segment = |url: &str| a.segments_of(url).first().map_or(0, |i| usize::from(*i) + 1);
            clusters::plot(&records, &prompt, &settings, |r| a.in_segment(r, pick), segment, &progress)
        })
    }

    /// The pages that link to each of `urls` (`Inlinks`) or that it links to (any other table), once each.
    pub fn linked_pages(&self, urls: &[String], table: LinkTable) -> HashMap<String, HashSet<String>> {
        self.with_data(|d| crate::links::linked(d, table, urls))
    }
}
