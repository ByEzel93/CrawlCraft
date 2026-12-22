//! Custom searches and custom extractors: user-set rules run on every internal HTML page.

use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};

use crate::config::ContentArea;
use crate::dom::{Dom, XValue, xpath};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SearchMode {
    #[default]
    Contains,
    NotContains,
}

impl SearchMode {
    pub const ALL: [SearchMode; 2] = [SearchMode::Contains, SearchMode::NotContains];
    pub fn label(self) -> &'static str {
        match self {
            SearchMode::Contains => "Contains",
            SearchMode::NotContains => "Does Not Contain",
        }
    }
}

/// The part of the page a search reads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SearchIn {
    #[default]
    Html,
    PageText,
    PageTextNoAnchors,
    Head,
    Body,
    /// The elements an XPath finds ([`CustomSearch::xpath`]).
    XPath,
    /// The text of the content area.
    ContentArea,
}

impl SearchIn {
    pub const ALL: [SearchIn; 7] =
        [SearchIn::Html, SearchIn::PageText, SearchIn::PageTextNoAnchors, SearchIn::Head, SearchIn::Body, SearchIn::XPath, SearchIn::ContentArea];
    pub fn label(self) -> &'static str {
        match self {
            SearchIn::Html => "HTML",
            SearchIn::PageText => "Page Text",
            SearchIn::PageTextNoAnchors => "Page Text No Anchors",
            SearchIn::Head => "HTML Head",
            SearchIn::Body => "HTML Body",
            SearchIn::XPath => "XPath",
            SearchIn::ContentArea => "Content Area",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomSearch {
    pub name: String,
    pub mode: SearchMode,
    pub query: String,
    pub regex: bool,
    pub case_sensitive: bool,
    pub search_in: SearchIn,
    /// Where to look when `search_in` is [`SearchIn::XPath`].
    pub xpath: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExtractBy {
    #[default]
    XPath,
    Css,
    Regex,
}

impl ExtractBy {
    pub const ALL: [ExtractBy; 3] = [ExtractBy::XPath, ExtractBy::Css, ExtractBy::Regex];
    pub fn label(self) -> &'static str {
        match self {
            ExtractBy::XPath => "XPath",
            ExtractBy::Css => "CSSPath",
            ExtractBy::Regex => "Regex",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExtractWhat {
    #[default]
    Element,
    InnerHtml,
    Text,
    FunctionValue,
}

impl ExtractWhat {
    pub const ALL: [ExtractWhat; 4] = [ExtractWhat::Element, ExtractWhat::InnerHtml, ExtractWhat::Text, ExtractWhat::FunctionValue];
    pub fn label(self) -> &'static str {
        match self {
            ExtractWhat::Element => "Extract HTML Element",
            ExtractWhat::InnerHtml => "Extract Inner HTML",
            ExtractWhat::Text => "Extract Text",
            ExtractWhat::FunctionValue => "Function Value",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Extractor {
    pub name: String,
    pub by: ExtractBy,
    pub expr: String,
    /// CSS only: read this attribute instead of the element.
    pub attribute: String,
    pub what: ExtractWhat,
}

/// Most searches, and most extractors: each is a column.
pub const MAX_CUSTOM: usize = 100;

/// What keeps the searches from being used, if anything: (its position, why).
pub fn searches_problem(list: &[CustomSearch]) -> Option<(usize, &'static str)> {
    let names: Vec<&str> = list.iter().map(|s| s.name.trim()).collect();
    problem(&names, |i| {
        let s = list.get(i)?;
        if s.query.is_empty() {
            Some("Enter what to look for")
        } else if search_pattern(s).is_none() {
            Some("Invalid regular expression")
        } else if s.search_in == SearchIn::XPath && Dom::parse("").xpath(&s.xpath).is_none() {
            Some("The XPath can't be read")
        } else {
            None
        }
    })
}

/// What keeps the extractors from being used, if anything: (its position, why).
pub fn extractors_problem(list: &[Extractor]) -> Option<(usize, &'static str)> {
    let names: Vec<&str> = list.iter().map(|e| e.name.trim()).collect();
    problem(&names, |i| {
        let e = list.get(i)?;
        let empty = Dom::parse("");
        if e.expr.trim().is_empty() {
            return Some("Enter what to extract");
        }
        match e.by {
            ExtractBy::XPath if empty.xpath(&e.expr).is_none() => Some("The XPath can't be read"),
            ExtractBy::Css if empty.select(&e.expr).is_none() => Some("The CSS path can't be read"),
            ExtractBy::Regex if pattern(&e.expr, false).is_none() => Some("Invalid regular expression"),
            _ => None,
        }
    })
}

/// The first problem in a list of columns with these names; `other` judges one whose name is fine.
fn problem(names: &[&str], other: impl Fn(usize) -> Option<&'static str>) -> Option<(usize, &'static str)> {
    if names.len() > MAX_CUSTOM {
        return Some((MAX_CUSTOM, "At most 100 can be used"));
    }
    names.iter().enumerate().find_map(|(i, name)| {
        let why = if name.is_empty() {
            Some("Enter a name")
        } else if names.iter().take(i).any(|n| n.eq_ignore_ascii_case(name)) {
            Some("Another one has this name")
        } else {
            other(i)
        };
        why.map(|w| (i, w))
    })
}

/// Most values kept per extractor on one page.
pub const MAX_VALUES: usize = 10;

/// A regular expression as searches and extractors read it: its dot matches line ends too.
fn pattern(src: &str, ignore_case: bool) -> Option<Regex> {
    RegexBuilder::new(src).case_insensitive(ignore_case).dot_matches_new_line(true).build().ok()
}

/// The pattern a search looks for, or `None` when its regex doesn't compile.
pub fn search_pattern(s: &CustomSearch) -> Option<Regex> {
    let src = if s.regex { s.query.clone() } else { regex::escape(&s.query) };
    pattern(&src, !s.case_sensitive && !s.regex)
}

/// How many times each search's pattern occurs in the page; for "Does Not Contain", 1 when it
/// doesn't occur and 0 when it does.
pub fn search(html: &str, dom: &Dom, area: &ContentArea, searches: &[CustomSearch]) -> Vec<u32> {
    searches.iter().map(|s| hits(s, || haystack(html, dom, area, s).replace("\r\n", "\n").replace('\r', "\n"))).collect()
}

/// As [`search`], in the text of a PDF. It has no HTML, so only searches in Page Text look at it;
/// the others count nothing, whatever their mode.
pub fn search_pdf(text: &str, searches: &[CustomSearch]) -> Vec<u32> {
    let text = crate::html::collapse(text);
    searches.iter().map(|s| if s.search_in == SearchIn::PageText { hits(s, || text.clone()) } else { 0 }).collect()
}

/// What search `s` counts in the text `hay` gives.
fn hits(s: &CustomSearch, hay: impl FnOnce() -> String) -> u32 {
    let Some(re) = search_pattern(s).filter(|_| !s.query.is_empty()) else { return 0 };
    let n = re.find_iter(&hay()).count() as u32;
    match s.mode {
        SearchMode::Contains => n,
        SearchMode::NotContains => u32::from(n == 0),
    }
}

fn haystack(html: &str, dom: &Dom, area: &ContentArea, search: &CustomSearch) -> String {
    let section = |tag: &str| dom.by_tag(tag).map(|n| dom.outer_html(n)).collect::<Vec<_>>().join("\n");
    match search.search_in {
        SearchIn::Html => html.to_string(),
        SearchIn::XPath => {
            let found = dom.xpath(&search.xpath).unwrap_or_default().into_iter().map(|v| match v {
                XValue::Node(n) => dom.outer_html(n),
                XValue::Str(s) => s,
            });
            found.collect::<Vec<_>>().join("\n")
        }
        SearchIn::ContentArea => crate::html::collapse(&crate::spelling::plain_text_of(dom, &area.cleaned())),
        SearchIn::Head => section("head"),
        SearchIn::Body => section("body"),
        SearchIn::PageText => dom.by_tag("body").next().map(|b| dom.text_of(b)).unwrap_or_default(),
        SearchIn::PageTextNoAnchors => {
            let Some(body) = dom.by_tag("body").next() else { return String::new() };
            let mut s = String::new();
            for d in dom.descendants(body) {
                let n = dom.node(d);
                let skipped = dom.ancestors(d).any(|a| matches!(dom.node(a).tag.as_str(), "a" | "script" | "style"));
                if n.tag.is_empty() && !skipped {
                    s.push(' ');
                    s.push_str(&n.text);
                }
            }
            crate::html::collapse(&s)
        }
    }
}

/// The values one extractor finds on a page (at most [`MAX_VALUES`]); `Err` names a setup the
/// extractor can't run.
pub fn extract(html: &str, dom: &Dom, e: &Extractor) -> Result<Vec<String>, &'static str> {
    let node_value = |n: usize| match e.what {
        ExtractWhat::Element => dom.outer_html(n),
        ExtractWhat::InnerHtml => dom.inner_html(n),
        ExtractWhat::Text | ExtractWhat::FunctionValue => dom.text_of(n),
    };
    let mut out: Vec<String> = match e.by {
        ExtractBy::Css => {
            if e.expr.trim().is_empty() {
                return Err("CSS Path cannot be empty");
            }
            let found = dom.select(&e.expr).ok_or("Parsing error")?;
            found
                .into_iter()
                .filter_map(|n| if e.attribute.trim().is_empty() { Some(node_value(n)) } else { dom.attr(n, e.attribute.trim()).map(str::to_string) })
                .collect()
        }
        ExtractBy::XPath => {
            let found = dom.xpath(&e.expr).ok_or("Parsing error")?;
            found
                .into_iter()
                .map(|v| match v {
                    XValue::Node(n) => node_value(n),
                    s @ XValue::Str(_) => xpath::string_value(dom, &s),
                })
                .collect()
        }
        ExtractBy::Regex => {
            let re = pattern(&e.expr, false).ok_or("Parsing error")?;
            re.captures_iter(html)
                .map(|c| {
                    // The groups that matched, or the whole match when the expression has none.
                    let from = usize::from(c.len() > 1);
                    c.iter().skip(from).flatten().map(|m| m.as_str()).collect::<String>()
                })
                .filter(|v| !v.trim().is_empty())
                .take(MAX_VALUES)
                .collect()
        }
    };
    out.retain(|v| !v.trim().is_empty());
    out.truncate(MAX_VALUES);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_page_text_is_searched_in_a_pdf() {
        let s = |mode, search_in| CustomSearch { name: "x".into(), mode, query: "our prices".into(), search_in, ..CustomSearch::default() };
        let all = [
            s(SearchMode::Contains, SearchIn::PageText),
            s(SearchMode::NotContains, SearchIn::PageText),
            s(SearchMode::Contains, SearchIn::Html),
            s(SearchMode::NotContains, SearchIn::Head),
        ];
        assert_eq!(search_pdf("Hello.\nOur\nprices\n", &all), [1, 0, 0, 0], "words that go on in the next line are found");
        assert_eq!(search_pdf("Hello.", &all), [0, 1, 0, 0]);
    }

    #[test]
    fn a_search_counts_matches_and_does_not_contain_flips() {
        let html = "<html><head><title>Cart</title></head><body><a href=/x>Buy now</a><p>buy now today, BUY NOW</p></body></html>";
        let dom = Dom::parse(html);
        let s = |mode, regex, case_sensitive, search_in, query: &str| CustomSearch {
            name: "x".into(),
            mode,
            query: query.into(),
            regex,
            case_sensitive,
            search_in,
            xpath: "//a".into(),
        };
        let all = search(
            html,
            &dom,
            &ContentArea::default(),
            &[
                s(SearchMode::Contains, false, false, SearchIn::Html, "buy now"),
                s(SearchMode::Contains, false, true, SearchIn::Html, "buy now"),
                s(SearchMode::Contains, false, false, SearchIn::PageTextNoAnchors, "buy now"),
                s(SearchMode::NotContains, false, false, SearchIn::Head, "buy"),
                s(SearchMode::Contains, true, false, SearchIn::Html, "[0-9"),
                s(SearchMode::Contains, false, false, SearchIn::XPath, "buy now"),
            ],
        );
        assert!(all[0] > all[1] && all[1] > 0);
        assert!(all[2] < all[0]);
        assert_eq!(all[3], 1);
        assert_eq!(all[4], 0);
        assert_eq!(all[5], 1, "only inside the link the XPath finds");
    }

    #[test]
    fn a_search_in_the_content_area_follows_its_settings() {
        let dom = Dom::parse("<body><nav>red shoes</nav><p>Red</p><p>shoes</p><div class=ad>red shoes</div></body>");
        let s = [CustomSearch { name: "x".into(), query: "red shoes".into(), search_in: SearchIn::ContentArea, ..CustomSearch::default() }];
        let mut area = ContentArea::default();
        let all = search("", &dom, &area, &s)[0];
        area.exclude.classes = vec!["ad".into()];
        assert_eq!((all, search("", &dom, &area, &s)[0]), (2, 1), "the menu is left out, and the advert once it is excluded");
    }

    #[test]
    fn a_match_can_go_on_in_the_next_line() {
        for html in ["<h1>Red\nshoes</h1>", "<h1>Red\r\nshoes</h1>"] {
            let dom = Dom::parse(html);
            let s = |query: &str| CustomSearch { name: "x".into(), query: query.into(), regex: true, ..CustomSearch::default() };
            assert_eq!(search(html, &dom, &ContentArea::default(), &[s("<h1>.*</h1>"), s(r"Red\nshoes")]), [1, 1]);
            let e = Extractor { name: "x".into(), by: ExtractBy::Regex, expr: "<h1>(.*)</h1>".into(), ..Extractor::default() };
            assert_eq!(extract(html, &dom, &e).map(|v| v.len()), Ok(1));
        }
    }

    #[test]
    fn a_list_names_its_first_problem() {
        let s = |name: &str, query: &str| CustomSearch { name: name.into(), query: query.into(), ..CustomSearch::default() };
        assert_eq!(searches_problem(&[s("a", "x"), s("b", "x")]), None);
        assert_eq!(searches_problem(&[s("a", "x"), s(" A ", "x")]), Some((1, "Another one has this name")));
        assert_eq!(searches_problem(&[s("", "x")]), Some((0, "Enter a name")));
        assert_eq!(searches_problem(&[s("a", "")]), Some((0, "Enter what to look for")));
        assert_eq!(searches_problem(&[CustomSearch { regex: true, ..s("a", "(") }]), Some((0, "Invalid regular expression")));
        let at = |xpath: &str| [CustomSearch { search_in: SearchIn::XPath, xpath: xpath.into(), ..s("a", "x") }];
        assert_eq!(searches_problem(&at("//main")), None);
        assert_eq!(searches_problem(&at("")), Some((0, "The XPath can't be read")));
        let e = |by, expr: &str| [Extractor { name: "a".into(), by, expr: expr.into(), ..Extractor::default() }];
        assert_eq!(extractors_problem(&e(ExtractBy::XPath, "//h1")), None);
        assert_eq!(extractors_problem(&e(ExtractBy::XPath, "//h1[")), Some((0, "The XPath can't be read")));
        assert_eq!(extractors_problem(&e(ExtractBy::Css, "")), Some((0, "Enter what to extract")));
    }

    #[test]
    fn extractors_read_by_css_xpath_and_regex() {
        let html = r#"<html><body><span class="price">9.99</span><span class="price">5</span><a href="/x">x</a></body></html>"#;
        let dom = Dom::parse(html);
        let ex = |by, expr: &str, attribute: &str, what| Extractor { name: "p".into(), by, expr: expr.into(), attribute: attribute.into(), what };
        assert_eq!(extract(html, &dom, &ex(ExtractBy::Css, ".price", "", ExtractWhat::Text)).unwrap(), vec!["9.99", "5"]);
        assert_eq!(extract(html, &dom, &ex(ExtractBy::Css, "a", "href", ExtractWhat::Text)).unwrap(), vec!["/x"]);
        assert_eq!(extract(html, &dom, &ex(ExtractBy::XPath, "//span[1]", "", ExtractWhat::Element)).unwrap().len(), 1);
        assert_eq!(extract(html, &dom, &ex(ExtractBy::Regex, r#"price">([^<]+)<"#, "", ExtractWhat::Text)).unwrap(), vec!["9.99", "5"]);
        assert_eq!(extract(html, &dom, &ex(ExtractBy::Regex, r">(\d+)(?:\.(\d+))?<", "", ExtractWhat::Text)).unwrap(), vec!["999", "5"], "groups join");
        assert_eq!(extract(html, &dom, &ex(ExtractBy::Regex, r"\d\.\d+", "", ExtractWhat::Text)).unwrap(), vec!["9.99"], "no group");
        assert!(extract(html, &dom, &ex(ExtractBy::XPath, "//span[", "", ExtractWhat::Text)).is_err());
    }

    #[test]
    fn a_regex_skips_empty_values_before_its_limit() {
        let html = "a b c d e f g h i j k l m n o p ".repeat(1000);
        let dom = Dom::parse(&html);
        let ex = Extractor { name: "p".into(), by: ExtractBy::Regex, expr: r"(\w?)".into(), ..Extractor::default() };
        assert_eq!(extract(&html, &dom, &ex).unwrap(), vec!["a", "b", "c", "d", "e", "f", "g", "h", "i", "j"]);
    }
}
