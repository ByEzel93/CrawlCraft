//! Segments: named, coloured groups of internal URLs, each picked out by rules (see
//! [`crate::query`]). A URL belongs to every segment it matches.

use serde::{Deserialize, Serialize};

use crate::query::{Field, Query, Rule};
use crate::tabs::Analysis;
use crate::{CrawlConfig, PageRecord, Thresholds};

/// Most segments a configuration holds.
pub const MAX_SEGMENTS: usize = 250;

/// The colours new segments take in turn (our own choice).
const COLOURS: [[u8; 3]; 12] = [
    [0x2f, 0x7e, 0xd8],
    [0xe6, 0x7e, 0x22],
    [0x27, 0xa0, 0x6b],
    [0xc0, 0x4b, 0x8f],
    [0xc9, 0xa2, 0x27],
    [0x7a, 0x5c, 0xc9],
    [0xd9, 0x4f, 0x45],
    [0x1f, 0x9e, 0xb5],
    [0x8a, 0x6d, 0x4b],
    [0x6b, 0x8e, 0x23],
    [0xe0, 0x7a, 0x9b],
    [0x5b, 0x6f, 0x8c],
];

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Segment {
    pub name: String,
    /// Red, green and blue.
    pub colour: [u8; 3],
    /// A URL is in the segment when all the rules of one of these groups hold.
    pub groups: Vec<Vec<Rule>>,
}

impl Segment {
    /// A new segment with one rule to fill in and the next colour.
    pub fn new(name: String, position: usize) -> Segment {
        Segment { name, colour: COLOURS.get(position % COLOURS.len()).copied().unwrap_or_default(), groups: vec![vec![Rule::default()]] }
    }
}

/// Which URLs the tables, counts and exports show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Pick {
    /// The whole crawl.
    #[default]
    All,
    /// Internal URLs in no segment.
    Unsegmented,
    /// The segment at this position.
    One(u8),
}

impl Pick {
    /// The names the two fixed choices go by.
    pub const ALL_NAME: &str = "All Segments";
    pub const NONE_NAME: &str = "Unsegmented";

    /// Every choice there is with `segments`, with its name.
    pub fn choices(segments: &[Segment]) -> Vec<(Pick, String)> {
        let fixed = [(Pick::All, Pick::ALL_NAME.to_string()), (Pick::Unsegmented, Pick::NONE_NAME.to_string())];
        fixed.into_iter().chain((0u8..).zip(segments.iter().take(MAX_SEGMENTS)).map(|(i, s)| (Pick::One(i), s.name.clone()))).collect()
    }

    /// The same choice among `new` segments: by name, or the whole crawl when it's gone.
    pub fn carried(self, old: &[Segment], new: &[Segment]) -> Pick {
        if new.is_empty() {
            return Pick::All;
        }
        let Pick::One(i) = self else { return self };
        let name = old.get(usize::from(i)).map(|s| s.name.as_str());
        (0u8..).zip(new).find(|(_, s)| Some(s.name.as_str()) == name).map_or(Pick::All, |(i, _)| Pick::One(i))
    }
}

/// What rules can be about before a crawl: the tables' columns and filters, with `c`'s own custom
/// searches and extractors.
pub fn basis(c: &CrawlConfig) -> Analysis {
    Analysis::default().with_custom(c)
}

/// What is wrong with the segments, if anything: (its position, why).
pub fn problem(segments: &[Segment], a: &Analysis) -> Option<(usize, String)> {
    if segments.len() > MAX_SEGMENTS {
        return Some((MAX_SEGMENTS, format!("At most {MAX_SEGMENTS} segments")));
    }
    segments.iter().enumerate().find_map(|(i, s)| {
        let name = s.name.trim();
        if name.is_empty() {
            return Some((i, "Enter a name".into()));
        }
        if segments.iter().take(i).any(|o| o.name.trim().eq_ignore_ascii_case(name)) {
            return Some((i, "Another segment has this name".into()));
        }
        Query::compile(&s.groups, a).err().map(|e| (i, e))
    })
}

/// How many internal URLs `s` holds, of how many; or why it can't be told.
pub fn count(records: &[PageRecord], s: &Segment, a: &Analysis, t: &Thresholds) -> Result<(usize, usize), String> {
    let q = Query::compile(&s.groups, a)?;
    if q.waits_for(a).is_some() {
        return Err("This segment needs Crawl Analysis: run it first".into());
    }
    let internal = || records.iter().filter(|r| r.internal);
    Ok((internal().filter(|r| q.holds(r, a, t)).count(), internal().count()))
}

/// The rules of `s` that a page alone can't answer: those about its links from elsewhere, about pages like it, or
/// about what a service or a script says of it.
pub fn beyond_a_page<'a>(s: &'a Segment, a: &Analysis) -> Vec<&'a str> {
    let mut out: Vec<&str> = Vec::new();
    for r in s.groups.iter().flatten().filter(|r| Field::find(&r.field, a).is_some_and(Field::beyond_a_page)) {
        if !out.contains(&r.field.as_str()) {
            out.push(&r.field);
        }
    }
    out
}

/// Whether `s` holds a page, told from the page alone; `None` when that takes Crawl Analysis.
pub fn holds(s: &Segment, r: &PageRecord, a: &Analysis, t: &Thresholds) -> Option<bool> {
    let q = Query::compile(&s.groups, a).ok().filter(|q| q.waits_for(a).is_none())?;
    Some(q.holds(r, a, t))
}

impl Analysis {
    /// Sorts the internal URLs into `segments`. One that can't be read, or that waits for a Crawl
    /// Analysis step, holds no URLs.
    pub fn with_segments(mut self, records: &[PageRecord], segments: &[Segment], t: &Thresholds) -> Analysis {
        self.segments = segments.to_vec();
        if segments.is_empty() {
            return self;
        }
        let queries: Vec<(u8, Query)> = (0u8..)
            .zip(segments.iter().take(MAX_SEGMENTS))
            .filter_map(|(i, s)| Some((i, Query::compile(&s.groups, &self).ok().filter(|q| q.waits_for(&self).is_none())?)))
            .collect();
        self.segments_of = records
            .iter()
            .filter(|r| r.internal)
            .map(|r| (r.address.clone(), queries.iter().filter(|(_, q)| q.holds(r, &self, t)).map(|(i, _)| *i).collect()))
            .filter(|(_, v): &(String, Vec<u8>)| !v.is_empty())
            .collect();
        self
    }

    /// Whether `r` is among the URLs picked to be shown.
    pub fn picked(&self, r: &PageRecord) -> bool {
        self.in_segment(r, self.pick)
    }

    pub fn in_segment(&self, r: &PageRecord, pick: Pick) -> bool {
        match pick {
            Pick::All => true,
            Pick::Unsegmented => r.internal && self.segments_of(&r.address).is_empty(),
            Pick::One(i) => self.segments_of(&r.address).contains(&i),
        }
    }

    /// The positions of the segments a URL is in, in the configured order.
    pub fn segments_of(&self, url: &str) -> &[u8] {
        self.segments_of.get(url).map_or(&[], Vec::as_slice)
    }

    /// The names of the segments a URL is in.
    pub fn segment_names(&self, url: &str) -> String {
        self.segments_of(url).iter().filter_map(|&i| self.segments.get(usize::from(i))).map(|s| s.name.as_str()).collect::<Vec<_>>().join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AnalysisOptions;
    use crate::query::Op;

    fn segment(name: &str, field: &str, op: Op, not: bool, value: &str) -> Segment {
        Segment { groups: vec![vec![Rule { field: field.into(), op, not, value: value.into(), case_sensitive: false }]], ..Segment::new(name.into(), 0) }
    }

    #[test]
    fn an_internal_url_is_in_every_segment_it_matches() {
        let records = vec![
            PageRecord::new("https://s/blog/news".into(), true, 1),
            PageRecord::new("https://s/about".into(), true, 1),
            PageRecord::new("https://other/blog/".into(), false, 1),
        ];
        let segments = [segment("Blog", "Address", Op::Contains, false, "/blog/"), segment("News", "Address", Op::EndsWith, false, "news")];
        let a = Analysis::default().with_segments(&records, &segments, &Thresholds::default());
        assert_eq!(a.segment_names("https://s/blog/news"), "Blog, News");
        assert!(a.segments_of("https://s/about").is_empty() && a.segments_of("https://other/blog/").is_empty());
    }

    #[test]
    fn a_segment_waits_for_the_crawl_analysis_it_needs() {
        let records = vec![PageRecord::new("https://s/".into(), true, 0)];
        let unique = [segment("Unique", "content:NearDuplicates", Op::IsEmpty, false, "")];
        let with = |steps| {
            let options = AnalysisOptions { steps, ..AnalysisOptions::default() };
            Analysis { options, ..Analysis::default() }.with_segments(&records, &unique, &Thresholds::default()).segment_names("https://s/")
        };
        assert_eq!(with(crate::crawl_analysis::Step::ALL.into()), "Unique");
        assert_eq!(with(Default::default()), "", "nothing is known about duplicates yet");
    }

    #[test]
    fn picking_a_segment_narrows_what_the_filters_hold() {
        let records = [PageRecord::new("https://s/blog/a".into(), true, 1), PageRecord::new("https://s/about".into(), true, 1)];
        let blog = [segment("Blog", "Address", Op::Contains, false, "/blog/")];
        let shown = |pick| {
            let a = Analysis { pick, ..Analysis::default().with_segments(&records, &blog, &Thresholds::default()) };
            records.iter().map(|r| crate::tabs::matches(crate::TabId::Internal, crate::FilterId::All, r, &a, &Thresholds::default())).collect::<Vec<_>>()
        };
        assert_eq!(shown(Pick::All), [true, true]);
        assert_eq!(shown(Pick::One(0)), [true, false]);
        assert_eq!(shown(Pick::Unsegmented), [false, true]);
    }

    #[test]
    fn a_pick_follows_its_segment_by_name() {
        let s = |name: &str| segment(name, "Address", Op::Contains, false, "x");
        assert_eq!(Pick::One(0).carried(&[s("A"), s("B")], &[s("B"), s("A")]), Pick::One(1));
        assert_eq!(Pick::One(0).carried(&[s("A")], &[s("B")]), Pick::All);
    }

    #[test]
    fn names_are_unique_and_filled_in() {
        let a = Analysis::default();
        let s = |name: &str| segment(name, "Address", Op::Contains, false, "x");
        assert_eq!(problem(&[s("A"), s("B")], &a), None);
        assert_eq!(problem(&[s("A"), s(" a")], &a).map(|p| p.0), Some(1));
        assert_eq!(problem(&[s(" ")], &a).map(|p| p.0), Some(0));
    }
}
