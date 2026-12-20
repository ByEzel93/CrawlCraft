//! Counts the n-grams of many pages a few at a time, so that a window stays awake meanwhile.

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use crawlcraft_core::LinkKind;
use crawlcraft_core::config::ContentArea;
use crawlcraft_core::ngrams::{Counter, Counts};

use crate::CrawlData;

/// The n-grams some pages use, with how often each does.
#[derive(Debug)]
pub struct Count {
    counter: Counter,
    urls: Vec<String>,
    /// The links that count for each page, by index into the crawl's links.
    links: Vec<Vec<usize>>,
    next: usize,
    /// Only these n-grams, page by page.
    wanted: Option<HashSet<String>>,
    pub found: HashMap<String, Counts>,
    pub by_page: Vec<(String, String, Counts)>,
}

impl Count {
    /// N-grams of `words` words over all pages.
    pub fn new(d: &CrawlData, urls: Vec<String>, words: usize, area: &ContentArea) -> Count {
        let at: HashMap<&str, usize> = urls.iter().enumerate().map(|(i, u)| (u.as_str(), i)).collect();
        let mut links = vec![Vec::new(); urls.len()];
        for (i, l) in d.links.iter().enumerate() {
            if l.kind == LinkKind::Hyperlink
                && l.follow
                && let Some(&page) = at.get(l.to.as_str())
            {
                if let Some(list) = links.get_mut(page) {
                    list.push(i);
                }
            }
        }
        Count { counter: Counter::new(words, area), urls, links, next: 0, wanted: None, found: HashMap::new(), by_page: Vec::new() }
    }

    /// How often each page uses each of `wanted`.
    pub fn by_page(d: &CrawlData, urls: Vec<String>, words: usize, area: &ContentArea, wanted: HashSet<String>) -> Count {
        Count { wanted: Some(wanted), ..Count::new(d, urls, words, area) }
    }

    /// The share of the pages read so far, from 0 to 1.
    pub fn progress(&self) -> f32 {
        if self.urls.is_empty() { 1.0 } else { self.next as f32 / self.urls.len() as f32 }
    }

    /// Reads pages until `end`, at least one; tells whether all are read.
    pub fn go_on(&mut self, d: &CrawlData, end: Instant) -> bool {
        while let Some(url) = self.urls.get(self.next) {
            let links = || self.links.get(self.next).into_iter().flatten().filter_map(|&i| d.links.get(i)).filter(|l| l.to == *url);
            let anchors: Vec<&str> = links().map(|l| l.anchor.as_str()).filter(|a| !a.is_empty()).collect();
            let alts: Vec<&str> = links().filter_map(|l| l.alt.as_deref()).filter(|a| !a.is_empty()).collect();
            let found = d.get(url).and_then(|r| self.counter.count(r, &anchors, &alts)).unwrap_or_default();
            match &self.wanted {
                Some(wanted) => self.by_page.extend(found.into_iter().filter(|(g, _)| wanted.contains(g)).map(|(g, c)| (url.clone(), g, c))),
                None => found.into_iter().for_each(|(gram, c)| self.found.entry(gram).or_default().add(&c)),
            }
            self.next += 1;
            if Instant::now() >= end {
                break;
            }
        }
        self.next >= self.urls.len()
    }
}
