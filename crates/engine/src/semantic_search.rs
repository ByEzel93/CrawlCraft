//! The Semantic Search tab: the pages nearest in meaning to a search term, and the centroid of the
//! crawl with the pages furthest from it.

use std::sync::mpsc::Receiver;

use crawlcraft_core::embeddings::{self, Centroid, Hit, SearchChoices};

use crate::reports::Table;
use crate::session::Session;

/// What a search came to, or why it couldn't be done.
pub type Found = Result<Vec<Hit>, String>;

/// A list of the tab, as it is exported.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Listed {
    Search,
    Outliers,
}

impl Listed {
    /// The file name it's exported under.
    pub fn id(self) -> &'static str {
        match self {
            Listed::Search => "cosine_similarity_search",
            Listed::Outliers => "centroid_outlier_search",
        }
    }

    /// The columns after the rank, which only a search has.
    const COLUMNS: [&'static str; 4] = ["Address", "Title", "Segments", "Score"];

    pub fn headers(self, segments: bool) -> Vec<&'static str> {
        let rank = (self == Listed::Search).then_some("Rank");
        rank.into_iter().chain(Self::COLUMNS.into_iter().filter(|c| segments || *c != "Segments")).collect()
    }

    /// The list with each page's segments, when the crawl has any.
    pub fn table(self, hits: &[Hit], a: &crawlcraft_core::Analysis) -> Table {
        let segments = !a.segments.is_empty();
        let row = |(i, h): (usize, &Hit)| {
            let rank = (self == Listed::Search).then(|| (i + 1).to_string());
            let names = segments.then(|| a.segment_names(&h.address));
            rank.into_iter().chain([h.address.clone(), h.title.clone()]).chain(names).chain([format!("{:.6}", h.score)]).collect()
        };
        Table { headers: self.headers(segments).into_iter().map(String::from).collect(), rows: hits.iter().enumerate().map(row).collect() }
    }
}

impl Session {
    /// Asks the provider of the prompt `prompt` for the numbers of `term` and finds the pages nearest to
    /// them, in the segment shown. Runs beside the caller.
    pub fn search_meaning(&mut self, prompt: String, term: String, choices: SearchChoices) -> Receiver<Found> {
        let (config, a, pick) = (self.config(), self.analysis(), self.pick());
        let records = self.with_data(|d| std::sync::Arc::clone(&d.records));
        crate::in_background(move || {
            let numbers = crate::ai::embed_term(&config, &prompt, &term)?;
            Ok(embeddings::search(&records, &prompt, &numbers, &choices, |r| a.in_segment(r, pick)))
        })
    }

    /// Finds the centroid of the pages in the segment shown. Runs beside the caller.
    pub fn find_centroid(&mut self, prompt: String, choices: SearchChoices) -> Receiver<Option<Centroid>> {
        let (a, pick) = (self.analysis(), self.pick());
        let records = self.with_data(|d| std::sync::Arc::clone(&d.records));
        crate::in_background(move || Centroid::of(&records, &prompt, &choices, |r| a.in_segment(r, pick)))
    }
}
