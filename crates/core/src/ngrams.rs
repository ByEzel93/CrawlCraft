//! N-grams: the words, and runs of two to six words, that pages use, and where they use them.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use regex::Regex;

use crate::PageRecord;
use crate::config::ContentArea;
use crate::dom::Dom;
use crate::spelling::{normal_tag, plain_text_of, primary};

/// The longest run of words counted.
pub const MOST_WORDS: usize = 6;
/// Characters of a word that are kept.
const WORD: usize = 50;

/// Where on (or about) a page an n-gram was found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    Body,
    /// In the body text, outside its links.
    Unlinked,
    Headings,
    Title,
    Anchors,
    Alts,
}

impl Source {
    pub const ALL: [Source; 6] = [Source::Body, Source::Unlinked, Source::Headings, Source::Title, Source::Anchors, Source::Alts];

    pub fn label(self) -> &'static str {
        match self {
            Source::Body => "Body Text",
            Source::Unlinked => "Body Text (Unlinked)",
            Source::Headings => "Headings",
            Source::Title => "Title",
            Source::Anchors => "Inlinks Anchor Text",
            Source::Alts => "Inlinks Alt Text",
        }
    }
}

/// How often an n-gram is found in each [`Source`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts([u32; Source::ALL.len()]);

impl Counts {
    pub fn of(&self, source: Source) -> u32 {
        self.0.get(source as usize).copied().unwrap_or(0)
    }

    /// Every use once: headings and unlinked text are body text already.
    pub fn total(&self) -> u32 {
        [Source::Body, Source::Title, Source::Anchors, Source::Alts].iter().map(|&s| self.of(s)).sum()
    }

    /// The uses in one source, or in all.
    pub fn uses(&self, source: Option<Source>) -> u32 {
        source.map_or_else(|| self.total(), |s| self.of(s))
    }

    pub fn add(&mut self, other: &Counts) {
        self.0.iter_mut().zip(other.0).for_each(|(a, b)| *a += b);
    }
}

/// Counts the n-grams of one length, page by page.
#[derive(Debug)]
pub struct Counter {
    words: usize,
    area: ContentArea,
    /// The words that say little, by language.
    stop: HashMap<String, HashSet<&'static str>>,
}

impl Counter {
    /// `words` in an n-gram, in the text of the content area.
    pub fn new(words: usize, area: &ContentArea) -> Counter {
        Counter { words: words.clamp(1, MOST_WORDS), area: area.cleaned(), stop: HashMap::new() }
    }

    pub fn words(&self) -> usize {
        self.words
    }

    fn reader(&mut self, page: &PageRecord) -> Reader<'_> {
        let tag = page.language.as_deref().map(normal_tag).unwrap_or_default();
        let language = primary(&tag);
        let stop = self.stop.entry(language.to_string()).or_insert_with(|| {
            let words = stop_words::lookup(language).or_else(|| stop_words::lookup("en"));
            words.unwrap_or_default().iter().copied().collect()
        });
        Reader { words: self.words, turkish: matches!(language, "tr" | "az"), stop }
    }

    /// The n-grams of the body text alone, of a page whose HTML was kept.
    pub fn body(&mut self, page: &PageRecord) -> Option<HashMap<String, Counts>> {
        let text = plain_text_of(&Dom::parse(page.html()?), &self.area);
        let mut found = HashMap::new();
        self.reader(page).note(&mut found, Source::Body, &mut std::iter::once(text.as_str()));
        Some(found)
    }

    /// The n-grams of the anchor texts that lead to a page alone.
    pub fn anchors(&mut self, page: &PageRecord, anchors: &[&str]) -> HashMap<String, Counts> {
        let mut found = HashMap::new();
        self.reader(page).note(&mut found, Source::Anchors, &mut anchors.iter().copied());
        found
    }

    /// The n-grams of a page whose HTML was kept, and of the anchor and alt texts that lead to it.
    pub fn count(&mut self, page: &PageRecord, anchors: &[&str], alts: &[&str]) -> Option<HashMap<String, Counts>> {
        let dom = Dom::parse(page.html()?);
        let area = self.area.clone();
        let reader = self.reader(page);
        let mut found: HashMap<String, Counts> = HashMap::new();
        let mut note = |source: Source, texts: &mut dyn Iterator<Item = &str>| reader.note(&mut found, source, texts);
        note(Source::Body, &mut std::iter::once(plain_text_of(&dom, &area).as_str()));
        note(Source::Headings, &mut page.h1.iter().chain(&page.h2).map(String::as_str));
        note(Source::Title, &mut page.titles.iter().map(String::as_str));
        note(Source::Anchors, &mut anchors.iter().copied());
        note(Source::Alts, &mut alts.iter().copied());
        // A link takes one use of each of its n-grams.
        let mut linked: HashMap<String, u32> = HashMap::new();
        for a in dom.by_tag("a").filter(|&a| dom.attr(a, "href").is_some() && area.holds(&dom, a)) {
            for gram in reader.ngrams(&dom.text_of(a)).into_iter().collect::<HashSet<_>>() {
                *linked.entry(gram).or_default() += 1;
            }
        }
        for (gram, c) in &mut found {
            let unlinked = c.of(Source::Body).saturating_sub(linked.get(gram).copied().unwrap_or(0));
            if let Some(slot) = c.0.get_mut(Source::Unlinked as usize) {
                *slot = unlinked;
            }
        }
        Some(found)
    }
}

struct Reader<'a> {
    words: usize,
    /// Written with a dotted and a dotless i.
    turkish: bool,
    stop: &'a HashSet<&'static str>,
}

impl Reader<'_> {
    fn note(&self, found: &mut HashMap<String, Counts>, source: Source, texts: &mut dyn Iterator<Item = &str>) {
        for gram in texts.flat_map(|t| self.ngrams(t)) {
            if let Some(uses) = found.entry(gram).or_default().0.get_mut(source as usize) {
                *uses += 1;
            }
        }
    }

    /// The n-grams of a text. None goes over the end of a sentence or a line.
    fn ngrams(&self, text: &str) -> Vec<String> {
        // A constant pattern: it compiles, and the unit tests below run it.
        #[allow(clippy::expect_used, reason = "constant pattern, checked by the unit tests")]
        static END: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\n|[.?!]\s").expect("a valid pattern"));
        let mut out = Vec::new();
        for sentence in END.split(text) {
            let words = self.words_of(sentence);
            if self.words == 1 {
                out.extend(words.into_iter().filter(|w| w.chars().all(char::is_alphabetic) && !self.stop.contains(w.as_str())));
            } else {
                out.extend(words.windows(self.words).map(|w| w.join(" ")));
            }
        }
        out
    }

    /// The words of a sentence in lower case, without the marks around them.
    fn words_of(&self, sentence: &str) -> Vec<String> {
        // A constant pattern: it compiles, and the unit tests below run it.
        #[allow(clippy::expect_used, reason = "constant pattern, checked by the unit tests")]
        static MARKS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"[\[\](){}<>:;,"“”‘?!]|\B['’]|['’]\B"#).expect("a valid pattern"));
        let plain = MARKS.replace_all(sentence, " ");
        let ends = |c: char| c.is_whitespace() || "•-'‘’.".contains(c);
        let lower = |w: &str| if self.turkish { w.replace('İ', "i").replace('I', "ı").to_lowercase() } else { w.to_lowercase() };
        plain.trim_matches(ends).split_whitespace().map(|w| lower(w).chars().take(WORD).collect()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(html: &str) -> PageRecord {
        let mut r = PageRecord::new("https://a.test/".into(), true, 0);
        let scanned = crate::html::scan(html);
        (r.titles, r.h1, r.h2, r.language, r.source) = (scanned.titles, scanned.h1, scanned.h2, scanned.lang, Some(html.into()));
        r
    }

    fn count(words: usize, page: &PageRecord, anchors: &[&str]) -> HashMap<String, Counts> {
        Counter::new(words, &ContentArea::default()).count(page, anchors, &[]).expect("the HTML is kept")
    }

    #[test]
    fn every_source_is_counted_and_the_total_counts_a_use_once() {
        let p = page(
            "<html lang=en><title>Coffee beans</title><nav><a href=/>coffee menu</a></nav><h1>Coffee beans</h1>\
             <p>The best coffee beans. Coffee is <a href=/c>our coffee</a>, really.</p>",
        );
        let one = count(1, &p, &["coffee shop", "coffee"]);
        assert_eq!(Source::ALL.map(|s| one["coffee"].of(s)), [4, 3, 1, 1, 2, 0]);
        assert_eq!(one["coffee"].total(), 7);
        assert!(!one.contains_key("the") && !one.contains_key("menu"), "no stop words, nothing outside the content area");

        let two = count(2, &p, &[]);
        assert_eq!(two["the best"].of(Source::Body), 1, "longer runs keep every word");
        assert_eq!(two["coffee beans"].total(), 3);
        assert!(!two.contains_key("beans coffee"), "a run ends with its sentence");
        assert_eq!(two["our coffee"].of(Source::Unlinked), 0);
    }

    #[test]
    fn words_are_read_as_their_language_writes_them() {
        let p = page("<html lang=tr><p>ISPARTA İzmir Türkiye'de 2026 (gül) ve don’t \"tırnak\"</p>");
        let mut one: Vec<String> = count(1, &p, &[]).into_keys().collect();
        one.sort();
        assert_eq!(
            one,
            ["gül", "tırnak", "ısparta", "izmir"].map(String::from).into_iter().collect::<std::collections::BTreeSet<_>>().into_iter().collect::<Vec<_>>()
        );
        let two = count(2, &p, &[]);
        assert!(two.contains_key("türkiye'de 2026") && two.contains_key("2026 gül") && two.contains_key("don’t tırnak"), "{two:?}");
    }

    #[test]
    fn one_source_alone_has_the_same_uses() {
        let mut p = page("<html lang=en><h1>Tea</h1><p>Green tea and <a href=/b>black tea</a>");
        let all = count(1, &p, &["our tea", "tea"]);
        let mut counter = Counter::new(1, &ContentArea::default());
        let (body, anchors) = (counter.body(&p).expect("the HTML is kept"), counter.anchors(&p, &["our tea", "tea"]));
        for (found, source) in [(body, Source::Body), (anchors, Source::Anchors)] {
            assert_eq!(found["tea"].total(), all["tea"].of(source));
            assert!(found.iter().all(|(gram, c)| c.of(source) == all[gram].of(source)));
        }
        p.source = None;
        assert!(counter.body(&p).is_none());
        assert_eq!(counter.anchors(&p, &["tea"]).len(), 1, "what links say needs no HTML");
    }

    #[test]
    fn a_page_without_its_html_has_no_ngrams() {
        let mut p = page("<p>text</p>");
        p.source = None;
        assert!(Counter::new(1, &ContentArea::default()).count(&p, &[], &[]).is_none());
    }
}
