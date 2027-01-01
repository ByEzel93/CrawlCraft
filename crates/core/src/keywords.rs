//! Keywords mode: the words people searched for when the site was shown in Google, from Search Console, and which of
//! them could do better. Search Console gives no search volume, price or difficulty, so there is none here.

use std::collections::HashMap;

use chrono::NaiveDate;
use serde_json::Value;

use crate::json::Field;
use crate::search_console::number;

/// Places further down than this have too few clicks to say what is usual.
const LAST_PLACE: u32 = 20;
/// What is usual at a place is known from at least this many other keywords.
const ENOUGH_KEYWORDS: u32 = 5;
/// Fewer clicks than this may be missing by chance.
const ENOUGH_CLICKS: f64 = 5.0;
/// A keyword with less than this part of the usual clicks is clicked too rarely.
const RARELY: f64 = 0.5;
/// A page with less than this part of a keyword's impressions doesn't compete for it.
const COMPETES: f64 = 0.1;

/// Which keywords are listed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum List {
    #[default]
    All,
    NearTop,
    LowCtr,
    SeveralPages,
}

impl List {
    pub const ALL: [List; 4] = [List::All, List::NearTop, List::LowCtr, List::SeveralPages];

    pub fn id(self) -> &'static str {
        match self {
            List::All => "all",
            List::NearTop => "near-top",
            List::LowCtr => "low-ctr",
            List::SeveralPages => "several-pages",
        }
    }

    pub fn from_id(id: &str) -> Option<List> {
        List::ALL.into_iter().find(|l| l.id() == id)
    }

    pub fn label(self) -> &'static str {
        match self {
            List::All => "All",
            List::NearTop => "Close to the Top",
            List::LowCtr => "Rarely Clicked",
            List::SeveralPages => "Several Pages",
        }
    }

    /// What is in the list and what to do about it.
    pub fn about(self) -> &'static str {
        match self {
            List::All => "Every keyword Search Console gave, the most clicked first. Google leaves out rare searches.",
            List::NearTop => "Shown just below the best places. A better page or more internal links may be enough to move up.",
            List::LowCtr => "Clicked less than half as often as your other keywords at the same position. A better title or description may help.",
            List::SeveralPages => "Google shows more than one of your pages for these. Check whether they compete, and which one should answer.",
        }
    }
}

/// What the lists leave out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limits {
    /// Keywords shown less often are in no list but [`List::All`].
    pub impressions: u64,
    /// The first and last average position of [`List::NearTop`].
    pub near: (f64, f64),
}

impl Default for Limits {
    fn default() -> Limits {
        Limits { impressions: 10, near: (5.0, 20.0) }
    }
}

/// Clicks, impressions and average position of a keyword, or of one page for it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shown {
    pub clicks: u64,
    pub impressions: u64,
    pub position: f64,
}

impl Shown {
    /// The part of the impressions that were clicked, 0 to 1.
    pub fn ctr(&self) -> f64 {
        if self.impressions == 0 { 0.0 } else { self.clicks as f64 / self.impressions as f64 }
    }

    fn cells(&self) -> [String; 4] {
        [self.clicks.to_string(), self.impressions.to_string(), format!("{:.4}", self.ctr()), format!("{:.2}", self.position)]
    }
}

/// One row of an answer: a keyword, and a page when it was asked for by page.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub words: String,
    pub page: Option<String>,
    pub shown: Shown,
}

/// The rows of an answer, and how many it had.
pub fn read(answer: &Value) -> (Vec<Row>, u32) {
    let rows = answer.field("rows").as_array().map(Vec::as_slice).unwrap_or_default();
    let one = |row: &Value| {
        let mut keys = row.field("keys").as_array()?.iter().filter_map(Value::as_str).map(str::to_string);
        Some(Row {
            words: keys.next()?,
            page: keys.next(),
            shown: Shown {
                clicks: number(row.field("clicks"))?,
                impressions: number(row.field("impressions"))?,
                position: row.field("position").as_f64().filter(|p| p.is_finite())?,
            },
        })
    };
    (rows.iter().filter_map(one).collect(), rows.len() as u32)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Keyword {
    pub words: String,
    pub shown: Shown,
    /// The clicks it would have if it were clicked as often as the site's other keywords at its position. None when
    /// those are too few to tell.
    pub usual_clicks: Option<f64>,
    /// The pages shown for it, the most shown first.
    pub pages: Vec<(String, Shown)>,
}

impl Keyword {
    /// The pages with a real part of its impressions.
    pub fn competing(&self) -> usize {
        // Not of the pages' sum: a search that shows two of them counts for both.
        self.pages.iter().filter(|(_, s)| s.impressions as f64 >= COMPETES * self.shown.impressions as f64).count()
    }

    fn missed(&self) -> f64 {
        self.usual_clicks.map_or(0.0, |u| u - self.shown.clicks as f64)
    }

    fn is_in(&self, list: List, limits: &Limits) -> bool {
        let clicks = self.shown.clicks as f64;
        match list {
            List::All => true,
            _ if self.shown.impressions < limits.impressions.max(1) => false,
            List::NearTop => (limits.near.0..=limits.near.1).contains(&self.shown.position),
            List::LowCtr => self.usual_clicks.is_some_and(|u| u >= ENOUGH_CLICKS && clicks < RARELY * u),
            List::SeveralPages => self.competing() > 1,
        }
    }
}

/// What Search Console said about a site's keywords.
#[derive(Clone, Debug, PartialEq)]
pub struct Keywords {
    /// The property asked about.
    pub property: String,
    pub days: (NaiveDate, NaiveDate),
    /// The settings' row limit was reached, so there may be more.
    pub cut: bool,
    all: Vec<Keyword>,
}

impl Keywords {
    /// `totals` are the rows by keyword alone. Those `by_page` can't be added up instead: a search that shows two pages
    /// of the site is one impression of the site, but one for each page.
    pub fn new(property: String, days: (NaiveDate, NaiveDate), cut: bool, totals: Vec<Row>, by_page: Vec<Row>) -> Keywords {
        let mut pages: HashMap<String, Vec<(String, Shown)>> = HashMap::new();
        for r in by_page {
            if let Some(page) = r.page {
                pages.entry(r.words).or_default().push((page, r.shown));
            }
        }
        let place = |s: &Shown| Some(s.position.round() as u32).filter(|p| (1..=LAST_PLACE).contains(p));
        // Keywords, clicks and impressions at each place.
        let mut places: HashMap<u32, (u32, u64, u64)> = HashMap::new();
        for r in &totals {
            if let Some(p) = place(&r.shown) {
                let at = places.entry(p).or_default();
                *at = (at.0 + 1, at.1 + r.shown.clicks, at.2 + r.shown.impressions);
            }
        }
        let usual = |s: &Shown| {
            let (keywords, clicks, impressions) = *places.get(&place(s)?)?;
            // Without its own, or a keyword shown very often would be compared with itself.
            let (clicks, impressions) = (clicks - s.clicks, impressions - s.impressions);
            (keywords > ENOUGH_KEYWORDS && impressions > 0).then(|| clicks as f64 / impressions as f64 * s.impressions as f64)
        };
        let all = totals
            .into_iter()
            .map(|r| {
                let mut pages = pages.remove(&r.words).unwrap_or_default();
                pages.sort_by(|a, b| (b.1.impressions, b.1.clicks).cmp(&(a.1.impressions, a.1.clicks)).then_with(|| a.0.cmp(&b.0)));
                Keyword { usual_clicks: usual(&r.shown), words: r.words, shown: r.shown, pages }
            })
            .collect();
        Keywords { property, days, cut, all }
    }

    pub fn len(&self) -> usize {
        self.all.len()
    }

    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    /// The keywords of a list, those worth looking at first on top.
    pub fn list(&self, list: List, limits: &Limits) -> Vec<&Keyword> {
        let mut found: Vec<&Keyword> = self.all.iter().filter(|k| k.is_in(list, limits)).collect();
        let shown = |k: &Keyword| (k.shown.impressions, k.shown.clicks);
        found.sort_by(|a, b| {
            match list {
                List::All => (b.shown.clicks, b.shown.impressions).cmp(&(a.shown.clicks, a.shown.impressions)),
                List::NearTop | List::SeveralPages => shown(b).cmp(&shown(a)),
                List::LowCtr => b.missed().total_cmp(&a.missed()),
            }
            .then_with(|| a.words.cmp(&b.words))
        });
        found
    }
}

/// The columns of a list of keywords.
pub const HEADINGS: [&str; 8] = ["Keyword", "Clicks", "Impressions", "CTR", "Position", "Usual Clicks", "Pages", "Top Page"];
/// The columns of the pages shown for keywords.
pub const PAGE_HEADINGS: [&str; 6] = ["Keyword", "Page", "Clicks", "Impressions", "CTR", "Position"];

/// The cells of [`HEADINGS`].
pub fn cells(k: &Keyword) -> Vec<String> {
    let mut all = vec![k.words.clone()];
    all.extend(k.shown.cells());
    all.push(k.usual_clicks.map(|u| format!("{u:.1}")).unwrap_or_default());
    all.push(k.pages.len().to_string());
    all.push(k.pages.first().map(|(p, _)| p.clone()).unwrap_or_default());
    all
}

/// The cells of [`PAGE_HEADINGS`], a line for each page.
pub fn page_cells(k: &Keyword) -> impl Iterator<Item = Vec<String>> {
    k.pages.iter().map(|(page, s)| [k.words.clone(), page.clone()].into_iter().chain(s.cells()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn row(words: &str, page: Option<&str>, clicks: u64, impressions: u64, position: f64) -> Row {
        Row { words: words.into(), page: page.map(Into::into), shown: Shown { clicks, impressions, position } }
    }

    fn keywords(totals: Vec<Row>, by_page: Vec<Row>) -> Keywords {
        Keywords::new("https://a.test/".into(), ("2026-12-01".parse().unwrap(), "2026-12-30".parse().unwrap()), false, totals, by_page)
    }

    fn names(k: &Keywords, list: List) -> Vec<String> {
        k.list(list, &Limits::default()).into_iter().map(|k| k.words.clone()).collect()
    }

    #[test]
    fn a_keyword_is_held_against_the_others_at_its_place() {
        // Six keywords at place 3 are clicked one time in ten; the seventh is shown most and hardly clicked.
        let mut totals: Vec<Row> = (0..6).map(|n| row(&format!("usual {n}"), None, 10, 100, 2.8)).collect();
        totals.push(row("dull title", None, 5, 1000, 3.2));
        // The same few clicks are nothing to worry about when there are no others to compare with.
        totals.push(row("alone", None, 5, 1000, 9.0));
        // Too little is missing to be sure.
        totals.push(row("small", None, 0, 20, 3.0));
        let k = keywords(totals, Vec::new());
        assert_eq!(names(&k, List::LowCtr), ["dull title"]);
        let dull = k.list(List::LowCtr, &Limits::default())[0].usual_clicks.unwrap();
        assert!((90.0..=100.0).contains(&dull), "{dull}");
    }

    #[test]
    fn a_list_keeps_its_limits_and_puts_the_most_shown_first() {
        let k = keywords(
            vec![
                row("first", None, 50, 90, 1.0),
                row("low", None, 1, 40, 12.0),
                row("rare", None, 0, 2, 8.0),
                row("near", None, 0, 70, 5.0),
                row("far", None, 0, 99, 31.0),
            ],
            Vec::new(),
        );
        assert_eq!(names(&k, List::NearTop), ["near", "low"]);
        assert_eq!(k.list(List::All, &Limits::default()).len(), k.len());
        let wider = Limits { impressions: 0, near: (1.0, 40.0) };
        assert_eq!(k.list(List::NearTop, &wider).len(), k.len());
    }

    #[test]
    fn pages_compete_only_with_a_real_part_of_the_impressions() {
        let k = keywords(
            vec![row("shoes", None, 9, 100, 4.0), row("boots", None, 9, 100, 4.0), row("socks", None, 9, 100, 4.0)],
            vec![
                row("shoes", Some("https://a.test/old"), 1, 40, 9.0),
                row("shoes", Some("https://a.test/shoes"), 8, 90, 4.0),
                row("boots", Some("https://a.test/boots"), 9, 99, 4.0),
                row("boots", Some("https://a.test/"), 0, 3, 50.0),
                // A tenth of the keyword's impressions, though less of both pages' together.
                row("socks", Some("https://a.test/socks"), 9, 100, 4.0),
                row("socks", Some("https://a.test/sale"), 0, 10, 9.0),
            ],
        );
        assert_eq!(names(&k, List::SeveralPages), ["shoes", "socks"]);
        let shoes = k.list(List::SeveralPages, &Limits::default())[0];
        assert_eq!(shoes.pages[0].0, "https://a.test/shoes", "the most shown first");
        assert_eq!(shoes.shown.impressions, 100, "a search that shows both pages counts once");
        assert_eq!((cells(shoes).len(), page_cells(shoes).next().unwrap().len()), (HEADINGS.len(), PAGE_HEADINGS.len()));
    }

    #[test]
    fn rows_without_words_or_numbers_are_left_out_but_counted() {
        let answer = json!({"rows": [
            {"keys": ["red shoes", "https://a.test/"], "clicks": 3.0, "impressions": 40.0, "ctr": 0.075, "position": 4.25},
            {"keys": [], "clicks": 1.0, "impressions": 2.0, "position": 1.0},
            {"keys": ["no numbers"]},
        ]});
        assert_eq!(read(&answer), (vec![row("red shoes", Some("https://a.test/"), 3, 40, 4.25)], 3));
        assert_eq!(read(&json!({})), (Vec::new(), 0));
        assert!(keywords(Vec::new(), Vec::new()).is_empty());
    }
}
