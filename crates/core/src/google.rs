//! What Google's services have in common: the days their numbers cover, how many rows are asked
//! for, and which crawled page a row belongs to.

use std::collections::HashMap;

use chrono::{Datelike, Days, Months, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::PageRecord;

/// The days the numbers cover. All but [`Range::Custom`] are worked out anew for each request.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Range {
    Custom,
    Yesterday,
    LastWeek,
    LastMonth,
    Past7Days,
    #[default]
    Past30Days,
    Past3Months,
    Past6Months,
    Past12Months,
    Past16Months,
}

impl Range {
    pub const ALL: [Range; 10] = [
        Range::Custom,
        Range::Yesterday,
        Range::LastWeek,
        Range::LastMonth,
        Range::Past7Days,
        Range::Past30Days,
        Range::Past3Months,
        Range::Past6Months,
        Range::Past12Months,
        Range::Past16Months,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Range::Custom => "Custom",
            Range::Yesterday => "Yesterday",
            Range::LastWeek => "Last week",
            Range::LastMonth => "Last month",
            Range::Past7Days => "Past 7 days",
            Range::Past30Days => "Past 30 days",
            Range::Past3Months => "Past 3 months",
            Range::Past6Months => "Past 6 months",
            Range::Past12Months => "Past 12 months",
            Range::Past16Months => "Past 16 months",
        }
    }

    /// The first and the last day, seen from `today`; none for [`Range::Custom`].
    pub fn days(self, today: NaiveDate) -> Option<(NaiveDate, NaiveDate)> {
        let yesterday = today.checked_sub_days(Days::new(1))?;
        let months = |n| today.checked_sub_months(Months::new(n));
        let first = match self {
            Range::Custom => return None,
            Range::Yesterday => yesterday,
            Range::LastWeek => {
                let monday = today.checked_sub_days(Days::new(7 + u64::from(today.weekday().num_days_from_monday())))?;
                return Some((monday, monday.checked_add_days(Days::new(6))?));
            }
            Range::LastMonth => {
                let this = today.with_day(1)?;
                return Some((this.checked_sub_months(Months::new(1))?, this.checked_sub_days(Days::new(1))?));
            }
            Range::Past7Days => today.checked_sub_days(Days::new(7))?,
            Range::Past30Days => today.checked_sub_days(Days::new(30))?,
            Range::Past3Months => months(3)?,
            Range::Past6Months => months(6)?,
            Range::Past12Months => months(12)?,
            Range::Past16Months => months(16)?,
        };
        Some((first, yesterday))
    }
}

/// The days asked for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Period {
    pub range: Range,
    /// The days of [`Range::Custom`].
    pub first_day: Option<NaiveDate>,
    pub last_day: Option<NaiveDate>,
}

impl Period {
    /// The first and the last day, or what is wrong with them.
    pub fn days(&self, today: NaiveDate) -> Result<(NaiveDate, NaiveDate), &'static str> {
        if self.range != Range::Custom {
            return self.range.days(today).ok_or("The date range can't be worked out");
        }
        let first = self.first_day.ok_or("Start date is invalid")?;
        let last = self.last_day.ok_or("End date is invalid")?;
        if last < first { Err("End date is before the start date") } else { Ok((first, last)) }
    }
}

/// The most rows that can be asked for.
pub const MOST_ROWS: u32 = 1_000_000;

/// Which rows are asked for, and which addresses count as one page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Matching {
    /// An address with and one without a trailing slash are the same page.
    pub any_slash: bool,
    /// Capital letters don't matter.
    pub any_case: bool,
    pub limited: bool,
    pub most_rows: u32,
    /// Crawls the addresses only the service knows.
    pub crawl_new: bool,
}

impl Default for Matching {
    fn default() -> Self {
        Matching { any_slash: true, any_case: false, limited: true, most_rows: 100_000, crawl_new: false }
    }
}

impl Matching {
    /// How many more rows to ask for after `had`, of `there` the service has, at most `page` at
    /// once; none when that's enough.
    pub fn next_rows(&self, had: u32, there: u32, page: u32) -> Option<u32> {
        let wanted = if self.limited { there.min(self.most_rows.clamp(1, MOST_ROWS)) } else { there };
        Some(wanted.saturating_sub(had).min(page)).filter(|n| *n > 0)
    }
}

pub(crate) fn without_scheme(address: &str) -> &str {
    ["https://", "http://"].iter().find_map(|s| address.strip_prefix(s)).unwrap_or(address)
}

/// An address or a path without the slash that may or may not end it.
pub(crate) fn short(address: &str) -> &str {
    address.strip_suffix('/').filter(|s| !s.is_empty()).unwrap_or(address)
}

/// The numbers one service gives for a page.
pub trait Numbers: Clone + Default {
    /// The service writes addresses with their scheme.
    const SCHEME: bool;
    /// Takes the numbers of `more` that are missing here.
    fn fill(&mut self, more: Self);
    /// Where a crawled page keeps them.
    fn place(r: &mut PageRecord) -> &mut Option<Box<Self>>;
}

/// Every page a service gave numbers for, and which spellings of an address count as one.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Known<N> {
    any_slash: bool,
    any_case: bool,
    /// The service has answered, in this session or before the crawl was saved.
    #[serde(default)]
    pub read: bool,
    pages: HashMap<String, Row<N>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Row<N> {
    /// The address as the service writes it.
    address: String,
    numbers: N,
}

impl<N> Default for Known<N> {
    fn default() -> Self {
        Known::new(&Matching::default())
    }
}

impl<N> Known<N> {
    pub fn new(m: &Matching) -> Known<N> {
        Known { any_slash: m.any_slash, any_case: m.any_case, read: false, pages: HashMap::new() }
    }

    pub fn is_empty(&self) -> bool {
        self.pages.is_empty()
    }

    pub fn len(&self) -> usize {
        self.pages.len()
    }

    /// The addresses, as the service writes them.
    pub fn addresses(&self) -> impl Iterator<Item = &str> {
        self.pages.values().map(|p| p.address.as_str())
    }
}

impl<N: Numbers> Known<N> {
    /// The same text for every way to write a page's address that counts as the same.
    fn key(&self, address: &str) -> String {
        let bare = if N::SCHEME { address } else { without_scheme(address) };
        let bare = if self.any_slash { bare.strip_suffix('/').unwrap_or(bare) } else { bare };
        if self.any_case { bare.to_lowercase() } else { bare.to_string() }
    }

    /// Takes an answer's rows; returns the addresses that are new, as the service writes them. Of
    /// rows for the same page the first one's numbers stay, as the most visited come first.
    pub fn take(&mut self, rows: Vec<(String, N)>) -> Vec<String> {
        let mut new = Vec::new();
        for (address, numbers) in rows {
            let page = self.pages.entry(self.key(&address)).or_insert_with(|| {
                new.push(address.clone());
                Row { address, numbers: N::default() }
            });
            page.numbers.fill(numbers);
        }
        new
    }

    /// Drops a page's numbers, to be asked for anew.
    pub fn forget(&mut self, address: &str) {
        self.pages.remove(&self.key(address));
    }

    /// Those that are none of `pages`.
    pub fn besides<'a>(&self, pages: impl Iterator<Item = &'a str>) -> Known<N> {
        let mut rest = self.clone();
        pages.for_each(|p| rest.forget(p));
        rest
    }

    pub fn of(&self, address: &str) -> Option<&N> {
        self.pages.get(&self.key(address)).map(|p| &p.numbers)
    }

    /// Writes what is known of a page on it.
    pub fn show(&self, r: &mut PageRecord) {
        if r.internal {
            *N::place(r) = self.of(&r.address).cloned().map(Box::new);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(text: &str) -> NaiveDate {
        text.parse().unwrap()
    }

    #[test]
    fn ranges_end_yesterday_and_whole_weeks_and_months_stay_whole() {
        let on = |r: Range, today: &str| r.days(day(today)).map(|(a, b)| format!("{a} {b}")).unwrap();
        assert_eq!(on(Range::Yesterday, "2026-03-01"), "2026-02-28 2026-02-28");
        assert_eq!(on(Range::Past30Days, "2026-12-20"), "2026-11-20 2026-12-19");
        assert_eq!(on(Range::Past16Months, "2026-12-31"), "2025-08-31 2026-12-30");
        // 2026-12-20 is a Sunday, the 21st a Monday.
        assert_eq!(on(Range::LastWeek, "2026-12-20"), "2026-12-07 2026-12-13");
        assert_eq!(on(Range::LastWeek, "2026-12-21"), "2026-12-14 2026-12-20");
        assert_eq!(on(Range::LastMonth, "2026-03-31"), "2026-02-01 2026-02-28");

        let mut c = Period { range: Range::Custom, ..Default::default() };
        assert_eq!(c.days(day("2026-12-20")), Err("Start date is invalid"));
        (c.first_day, c.last_day) = (Some(day("2026-02-02")), Some(day("2026-02-01")));
        assert_eq!(c.days(day("2026-12-20")), Err("End date is before the start date"));
    }

    #[test]
    fn rows_are_fetched_until_the_limit() {
        let mut m = Matching { most_rows: 150_000, ..Default::default() };
        assert_eq!(m.next_rows(100_000, 900_000, 100_000), Some(50_000));
        assert_eq!(m.next_rows(150_000, 900_000, 100_000), None);
        m.limited = false;
        assert_eq!(m.next_rows(150_000, 900_000, 100_000), Some(100_000));
        assert_eq!(m.next_rows(5, 5, 100_000), None);
    }
}
