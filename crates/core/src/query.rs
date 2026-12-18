//! Conditions on what the tables show about a URL: "Title 1 contains …", "Word Count is less than
//! 200", "is in Page Titles: Missing". Groups of rules, any of which has to hold as a whole.

use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};

use crate::crawl_analysis::Step;
use crate::tabs::{Analysis, Column, matches};
use crate::{FilterId, PageRecord, TabId, Thresholds};

/// Most rules a query holds.
pub const MAX_RULES: usize = 500;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Op {
    #[default]
    Contains,
    Equals,
    StartsWith,
    EndsWith,
    MatchesRegex,
    GreaterThan,
    LessThan,
    IsEmpty,
}

impl Op {
    pub const ALL: [Op; 8] = [Op::Contains, Op::Equals, Op::StartsWith, Op::EndsWith, Op::MatchesRegex, Op::GreaterThan, Op::LessThan, Op::IsEmpty];

    /// The operator in words, as it reads with and without "not".
    pub fn label(self, not: bool) -> &'static str {
        match (self, not) {
            (Op::Contains, false) => "contains",
            (Op::Contains, true) => "doesn't contain",
            (Op::Equals, false) => "is",
            (Op::Equals, true) => "isn't",
            (Op::StartsWith, false) => "starts with",
            (Op::StartsWith, true) => "doesn't start with",
            (Op::EndsWith, false) => "ends with",
            (Op::EndsWith, true) => "doesn't end with",
            (Op::MatchesRegex, false) => "matches regex",
            (Op::MatchesRegex, true) => "doesn't match regex",
            (Op::GreaterThan, false) => "is greater than",
            (Op::GreaterThan, true) => "isn't greater than",
            (Op::LessThan, false) => "is less than",
            (Op::LessThan, true) => "isn't less than",
            (Op::IsEmpty, false) => "is empty",
            (Op::IsEmpty, true) => "isn't empty",
        }
    }
}

/// One condition: a field, an operator and what to compare with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rule {
    /// A table column by its English heading, or a filter as `tab:Filter` (see [`Field::id`]).
    pub field: String,
    pub op: Op,
    pub not: bool,
    pub value: String,
    pub case_sensitive: bool,
}

impl Default for Rule {
    fn default() -> Self {
        Rule { field: Column::Address.header().into(), op: Op::Contains, not: false, value: String::new(), case_sensitive: false }
    }
}

/// What a rule looks at: a column's value, or whether a filter holds the URL.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Column(Column),
    Filter(TabId, FilterId),
}

impl Field {
    /// Every field a rule can use: the columns of all tabs, then their filters.
    pub fn all(a: &Analysis) -> Vec<Field> {
        let tabs = || TabId::ALL.into_iter().filter(|t| t.supported());
        let mut out: Vec<Field> = Vec::new();
        for c in tabs().flat_map(|t| t.columns_in(a)).filter(|c| *c != Column::Segments) {
            if !out.contains(&Field::Column(c)) {
                out.push(Field::Column(c));
            }
        }
        out.extend(tabs().flat_map(|t| t.filters_in(a).into_iter().filter(|f| *f != FilterId::All).map(move |f| Field::Filter(t, f))));
        out
    }

    /// The name kept in a configuration; thresholds and translations don't change it.
    pub fn id(self, a: &Analysis) -> String {
        match self {
            Field::Column(c) => c.header_in(a),
            Field::Filter(t, f) => format!("{}:{f:?}", t.id()),
        }
    }

    pub fn find(id: &str, a: &Analysis) -> Option<Field> {
        Field::all(a).into_iter().find(|f| f.id(a).eq_ignore_ascii_case(id.trim()))
    }

    /// The Crawl Analysis step this field needs, when it hasn't run.
    fn waits_for(self, a: &Analysis) -> Option<Step> {
        match self {
            Field::Filter(t, f) => a.waits_for(t, f),
            Field::Column(Column::LinkScore) => Some(Step::LinkScore).filter(|s| !a.options.steps.contains(s)),
            Field::Column(Column::ClosestSimilarity | Column::NearDuplicateCount) => a.waits_for(TabId::Content, FilterId::NearDuplicates),
            Field::Column(_) => None,
        }
    }
}

enum Check {
    Text {
        op: Op,
        want: String,
        case: bool,
    },
    Regex(Regex),
    /// Greater (`true`) or less than: as numbers when both sides are, as text otherwise.
    Order {
        greater: bool,
        number: Option<f64>,
        want: String,
        case: bool,
    },
    Empty,
}

impl Check {
    fn holds(&self, v: &str) -> bool {
        let fold = |v: &str, case: bool| if case { v.to_string() } else { v.to_lowercase() };
        match self {
            Check::Empty => v.is_empty(),
            Check::Regex(r) => !v.is_empty() && r.is_match(v),
            Check::Text { op, want, case } => {
                let v = fold(v, *case);
                match op {
                    Op::Equals => v == *want,
                    Op::StartsWith => v.starts_with(want),
                    Op::EndsWith => v.ends_with(want),
                    _ => v.contains(want),
                }
            }
            Check::Order { greater, number, want, case } => {
                let order = match (number, parse_number(v)) {
                    (Some(want), Some(v)) => v.partial_cmp(want),
                    _ => Some(fold(v, *case).cmp(want)),
                };
                order == Some(if *greater { std::cmp::Ordering::Greater } else { std::cmp::Ordering::Less })
            }
        }
    }
}

/// A cell or typed value as a number; a percentage counts as its number.
fn parse_number(s: &str) -> Option<f64> {
    s.trim().trim_end_matches('%').parse::<f64>().ok().filter(|n| n.is_finite())
}

/// Rule groups ready to test URLs with.
pub struct Query {
    groups: Vec<Vec<(Field, bool, Check)>>,
}

impl Query {
    /// Compiles the groups, or says what is wrong with them.
    pub fn compile(groups: &[Vec<Rule>], a: &Analysis) -> Result<Query, String> {
        if groups.iter().all(Vec::is_empty) {
            return Err("Add a rule".into());
        }
        if groups.iter().map(Vec::len).sum::<usize>() > MAX_RULES {
            return Err(format!("At most {MAX_RULES} rules"));
        }
        let groups = groups
            .iter()
            .filter(|g| !g.is_empty())
            .map(|g| g.iter().map(|r| compile(r, a)).collect::<Result<Vec<_>, String>>())
            .collect::<Result<Vec<_>, String>>()?;
        Ok(Query { groups })
    }

    /// The first Crawl Analysis step a rule needs that hasn't run. Until it has, the query can't
    /// be answered: "isn't in Near Duplicates" would hold for every page.
    pub fn waits_for(&self, a: &Analysis) -> Option<Step> {
        self.groups.iter().flatten().find_map(|(f, ..)| f.waits_for(a))
    }

    pub fn holds(&self, r: &PageRecord, a: &Analysis, t: &Thresholds) -> bool {
        self.groups.iter().any(|g| {
            g.iter().all(|(field, not, check)| {
                let value = match *field {
                    Field::Column(c) => c.value(r, a),
                    Field::Filter(tab, f) => if matches(tab, f, r, a, t) { "true" } else { "" }.to_string(),
                };
                check.holds(&value) != *not
            })
        })
    }
}

fn compile(r: &Rule, a: &Analysis) -> Result<(Field, bool, Check), String> {
    let field = Field::find(&r.field, a).ok_or_else(|| format!("There is no column or filter: {}", r.field))?;
    if matches!(field, Field::Filter(..)) && r.op != Op::IsEmpty {
        return Err(format!("A filter only takes \"is_empty\": {}", r.field));
    }
    if r.value.is_empty() && r.op != Op::IsEmpty {
        return Err("Enter a value to compare with".into());
    }
    let want = if r.case_sensitive { r.value.clone() } else { r.value.to_lowercase() };
    let check = match r.op {
        Op::IsEmpty => Check::Empty,
        Op::MatchesRegex => Check::Regex(
            RegexBuilder::new(&r.value).case_insensitive(!r.case_sensitive).build().map_err(|_| format!("Invalid regular expression: {}", r.value))?,
        ),
        Op::GreaterThan | Op::LessThan => Check::Order { greater: r.op == Op::GreaterThan, number: parse_number(&r.value), want, case: r.case_sensitive },
        op => Check::Text { op, want, case: r.case_sensitive },
    };
    Ok((field, r.not, check))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(field: &str, op: Op, value: &str) -> Rule {
        Rule { field: field.into(), op, value: value.into(), ..Rule::default() }
    }

    fn page(path: &str, words: u32) -> PageRecord {
        PageRecord { status_code: 200, content_type: "text/html".into(), word_count: words as _, ..PageRecord::new(format!("https://s/{path}"), true, 1) }
    }

    fn holds(groups: &[Vec<Rule>], r: &PageRecord) -> bool {
        let a = Analysis::default();
        Query::compile(groups, &a).expect("a valid query").holds(r, &a, &Thresholds::default())
    }

    #[test]
    fn any_group_whose_rules_all_hold_is_enough() {
        let q = [vec![rule("Address", Op::Contains, "/BLOG/"), rule("Word Count", Op::LessThan, "200")], vec![rule("Address", Op::EndsWith, "/shop")]];
        assert!(holds(&q, &page("blog/a", 50)) && holds(&q, &page("shop", 900)));
        assert!(!holds(&q, &page("blog/a", 900)), "only half of the group holds");
    }

    #[test]
    fn numbers_compare_as_numbers_and_case_counts_only_when_asked() {
        assert!(holds(&[vec![rule("Word Count", Op::GreaterThan, "90")]], &page("a", 100)), "as text, 100 comes before 90");
        let exact = Rule { case_sensitive: true, ..rule("Address", Op::Contains, "/BLOG/") };
        assert!(!holds(&[vec![exact]], &page("blog/a", 1)));
    }

    #[test]
    fn a_filter_says_whether_it_holds_the_url() {
        let missing = Field::Filter(TabId::PageTitles, FilterId::Missing).id(&Analysis::default());
        let is = Rule { not: true, ..rule(&missing, Op::IsEmpty, "") };
        let mut titled = page("a", 1);
        titled.titles = vec!["Title".into()];
        assert!(holds(&[vec![is.clone()]], &page("a", 1)) && !holds(&[vec![is]], &titled));
    }

    #[test]
    fn a_query_that_cannot_be_read_is_refused() {
        let a = Analysis::default();
        for bad in [rule("No Such Column", Op::Contains, "x"), rule("Address", Op::MatchesRegex, "("), rule("Address", Op::Contains, "")] {
            assert!(Query::compile(&[vec![bad]], &a).is_err());
        }
        assert!(Query::compile(&[], &a).is_err());
    }
}
