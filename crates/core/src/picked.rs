//! An element picked on a page, and the paths that lead to it: what the visual extractor suggests.

use serde::Deserialize;

use crate::dom::Dom;

/// One element on the way from the document to the picked one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Element {
    pub tag: String,
    pub attrs: Vec<(String, String)>,
    /// The `class` of each child of its parent with the same tag, itself included.
    pub same: Vec<String>,
    /// Which of those it is.
    pub nth: usize,
}

/// The picked element, last, after everything it's in.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(transparent)]
pub struct Picked(pub Vec<Element>);

/// What can be extracted once an element is picked, the likeliest first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Suggestions {
    pub xpath: Vec<String>,
    pub css: Vec<String>,
    /// The names of the element's attributes.
    pub attributes: Vec<String>,
}

const HEADINGS: [&str; 6] = ["h1", "h2", "h3", "h4", "h5", "h6"];

/// A longer attribute value (a drawing, a data address) makes no path anyone would keep.
const LONGEST_VALUE: usize = 200;

impl Element {
    fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }

    fn is_heading(&self) -> bool {
        HEADINGS.contains(&self.tag.as_str())
    }

    /// Whether it's one of the elements a page is laid out with, which paths can start from.
    fn is_block(&self) -> bool {
        self.is_heading() || matches!(self.tag.as_str(), "div" | "ul" | "ol")
    }

    /// The attributes a path can name, with values it can hold.
    fn usable(&self) -> impl Iterator<Item = (&str, &str)> {
        let named = |k: &str| k.starts_with(|c: char| c.is_ascii_alphabetic()) && k.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c));
        let fits = |v: &str| {
            !v.trim().is_empty() && v.chars().count() <= LONGEST_VALUE && !v.contains(['\n', '\r', '\t', '\\']) && !(v.contains('\'') && v.contains('"'))
        };
        self.attrs.iter().map(|(k, v)| (k.as_str(), v.as_str())).filter(move |(k, v)| named(k) && fits(v))
    }

    fn class(&self) -> Option<&str> {
        self.usable().find(|(k, _)| *k == "class").map(|(_, v)| v)
    }

    /// Its step in a full CSS path: the tag, with what tells it from the others like it beside it.
    fn css_step(&self) -> String {
        if self.same.len() < 2 {
            return self.tag.clone();
        }
        let has = |classes: &str, one: &str| classes.split_whitespace().any(|c| c == one);
        let own = self.attr("class").unwrap_or_default().split_whitespace().filter(|c| is_name(c));
        let alone = own.into_iter().find(|c| self.same.iter().filter(|s| has(s, c)).count() == 1);
        match alone {
            Some(class) => format!("{}.{class}", self.tag),
            None => format!("{}:nth-of-type({})", self.tag, self.nth + 1),
        }
    }
}

/// Whether `text` can stand in a selector as it is.
fn is_name(text: &str) -> bool {
    text.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') && text.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c))
}

/// `value` between quotes, as XPath and selectors both write a text. [`Element::usable`] gives none that can't be.
fn quoted(value: &str) -> String {
    let quote = if value.contains('\'') { '"' } else { '\'' };
    format!("{quote}{value}{quote}")
}

impl Picked {
    /// The element `id` of a page we read ourselves.
    pub fn in_dom(dom: &Dom, id: usize) -> Picked {
        let mut chain: Vec<Element> = std::iter::once(id)
            .chain(dom.ancestors(id))
            .filter(|&n| dom.is_element(n))
            .map(|n| {
                let node = dom.node(n);
                let same: Vec<usize> = dom.node(node.parent).children.iter().copied().filter(|&c| dom.node(c).tag == node.tag).collect();
                Element {
                    tag: node.tag.clone(),
                    attrs: node.attrs.clone(),
                    nth: same.iter().position(|&c| c == n).unwrap_or(0),
                    same: same.iter().map(|&c| dom.attr(c, "class").unwrap_or_default().to_string()).collect(),
                }
            })
            .collect();
        chain.reverse();
        Picked(chain)
    }

    pub fn suggestions(&self) -> Suggestions {
        let Some((element, above)) = self.0.split_last() else { return Suggestions::default() };
        // From the nearest block with a class, by way of the elements between.
        let from = above.iter().rposition(|e| e.is_block() && e.class().is_some());
        let start = from.and_then(|i| above.get(i..)).and_then(<[Element]>::split_first).and_then(|(block, between)| Some((block, block.class()?, between)));
        let path = |step: &str| -> String { start.iter().flat_map(|(_, _, between)| *between).map(|e| format!("{step}{}", e.tag)).collect() };

        let xpath_from = start.map(|(b, class, _)| format!("//{}[@class={}]{}//{}", b.tag, quoted(class), path("//"), element.tag));
        let css_from = start.map(|(b, class, _)| format!("{}[class={}]{} > {}", b.tag, quoted(class), path(" > "), element.tag));

        let xpath_by = |base: &str, bare: bool| {
            let mut out = if bare { vec![base.to_string(), format!("{base}[{}]", element.nth + 1)] } else { Vec::new() };
            for (k, v) in element.usable() {
                let v = quoted(v);
                out.extend([format!("{base}[@{k}={v}]"), format!("{base}[contains(@{k},{v})]"), format!("{base}[starts-with(@{k},{v})]")]);
            }
            out
        };
        let css_by = |base: &str, bare: bool| {
            let mut out = if bare { vec![base.to_string(), format!("{base}:nth-of-type({})", element.nth + 1)] } else { Vec::new() };
            for (k, v) in element.usable() {
                let v = quoted(v);
                out.extend([format!("{base}[{k}={v}]"), format!("{base}[{k}*={v}]")]);
            }
            out
        };
        let block = element.is_block();
        let arrange = |inside: Option<Vec<String>>, whole: Vec<String>, alone: Vec<String>, alone_first: bool| {
            let mut out: Vec<String> = Vec::new();
            let order = if block || (alone_first && inside.is_none()) {
                [alone, inside.unwrap_or_default(), whole]
            } else {
                [inside.unwrap_or_default(), whole, alone]
            };
            for s in order.into_iter().flatten() {
                if !out.contains(&s) {
                    out.push(s);
                }
            }
            out
        };
        Suggestions {
            xpath: arrange(xpath_from.map(|b| xpath_by(&b, true)), self.whole_xpaths(), xpath_by(&format!("//{}", element.tag), element.is_heading()), true),
            css: arrange(css_from.map(|b| css_by(&b, true)), self.whole_css(), css_by(&element.tag, element.is_heading()), false),
            attributes: element.attrs.iter().map(|(k, _)| k.clone()).collect(),
        }
    }

    /// The shortest path that starts at an `id`, and the one from the document.
    fn whole_xpaths(&self) -> Vec<String> {
        let id = |e: &Element| e.usable().find(|(k, _)| *k == "id").map(|(_, v)| format!("//*[@id={}]", quoted(v)));
        let step = |e: &Element| if e.same.len() > 1 { format!("/{}[{}]", e.tag, e.nth + 1) } else { format!("/{}", e.tag) };
        self.whole(id, step, "")
    }

    fn whole_css(&self) -> Vec<String> {
        let id = |e: &Element| {
            let (_, v) = e.usable().find(|(k, _)| *k == "id")?;
            Some(if is_name(v) { format!("#{v}") } else { format!("[id={}]", quoted(v)) })
        };
        self.whole(id, Element::css_step, " > ")
    }

    fn whole(&self, id: impl Fn(&Element) -> Option<String>, step: impl Fn(&Element) -> String, between: &str) -> Vec<String> {
        let full = self.0.iter().map(&step).collect::<Vec<_>>().join(between);
        let short = self.0.iter().enumerate().rev().find_map(|(i, e)| {
            let rest = self.0.iter().skip(i + 1).map(&step);
            Some(std::iter::once(id(e)?).chain(rest).collect::<Vec<_>>().join(between))
        });
        short.into_iter().chain([full]).collect()
    }
}

/// Splits the attribute an XPath ends in (`//a/@href`) from the rest.
pub fn split_attribute(xpath: &str) -> (&str, Option<&str>) {
    match xpath.rsplit_once("/@") {
        Some((path, name)) if !path.is_empty() && !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || "-_:.".contains(c)) => (path, Some(name)),
        _ => (xpath, None),
    }
}

/// `xpath` made to end in the attribute `name`, or in none when that is empty.
pub fn with_attribute(xpath: &str, name: &str) -> String {
    let (path, name) = (split_attribute(xpath).0, name.trim());
    if name.is_empty() || path.trim().is_empty() { path.to_string() } else { format!("{path}/@{name}") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dom::XValue;

    const PAGE: &str = r#"<html><head><title>T</title></head><body>
        <div class="shop big" id="main"><h2>One</h2><p>x</p><h2 class="t">Two</h2>
          <section><span>a</span><b>-</b><span class="price it's" data-x="5&quot; 'wide'">9</span><span class="price old">8</span></section>
          <ul><li>1</li><li class="on">2</li><li><a href="/x" title="it's">3</a></li></ul></div>
        <p>loose</p><p><em>deep</em></p><img src="/i.png" :alt="x" style="
          color:red"></body></html>"#;

    #[test]
    fn every_path_finds_the_element_it_was_made_for() {
        let dom = Dom::parse(PAGE);
        let mut tried = 0;
        for id in dom.elements() {
            let s = Picked::in_dom(&dom, id).suggestions();
            assert!(!s.xpath.is_empty() && !s.css.is_empty());
            for x in &s.xpath {
                assert!(dom.xpath(x).is_some_and(|found| found.contains(&XValue::Node(id))), "{x} for {}", dom.outer_html(id));
            }
            for c in &s.css {
                assert!(dom.select(c).is_some_and(|found| found.contains(&id)), "{c} for {}", dom.outer_html(id));
            }
            tried += s.xpath.len() + s.css.len();
        }
        assert!(tried > 100, "{tried}");
    }

    #[test]
    fn the_likeliest_paths_come_first() {
        let dom = Dom::parse(PAGE);
        let of = |css: &str| Picked::in_dom(&dom, dom.select(css).expect("selector")[0]).suggestions();
        let link = of("li a");
        assert_eq!(
            link.xpath[..3],
            ["//div[@class='shop big']//ul//li//a", "//div[@class='shop big']//ul//li//a[1]", "//div[@class='shop big']//ul//li//a[@href='/x']"]
        );
        assert_eq!(link.css[0], "div[class='shop big'] > ul > li > a");
        assert!(link.xpath.contains(&"//*[@id='main']/ul/li[3]/a".to_string()) && link.xpath.contains(&"/html/body/div/ul/li[3]/a".to_string()), "{link:?}");
        assert!(link.css.contains(&"#main > ul > li:nth-of-type(3) > a".to_string()), "{link:?}");
        assert_eq!(link.attributes, ["href", "title"]);
        let heading = of("h2.t");
        assert_eq!(heading.xpath[..3], ["//h2", "//h2[2]", "//h2[@class='t']"], "a heading is looked for anywhere first");
        assert_eq!(of("em").xpath[0], "/html/body/p[2]/em", "nothing to start from but the document");
        assert!(of("li.on").css.contains(&"html > body > div > ul > li.on".to_string()));
        assert_eq!(of("img").attributes, ["src", ":alt", "style"]);
        assert!(!of("img").xpath.iter().any(|x| x.contains(":alt") || x.contains("style")), "names and values no path can hold are left out");
    }

    #[test]
    fn an_attribute_is_put_at_the_end_of_an_xpath_and_taken_off() {
        assert_eq!(with_attribute("//a", "href"), "//a/@href");
        assert_eq!(with_attribute("//a/@href", "title"), "//a/@title");
        assert_eq!(with_attribute("//a/@href", " "), "//a");
        assert_eq!(with_attribute("//a[.//b/@id='x']", "href"), "//a[.//b/@id='x']/@href");
        assert_eq!(split_attribute("//a/@href"), ("//a", Some("href")));
        assert_eq!(split_attribute("//a[b/@id='x']"), ("//a[b/@id='x']", None));
        assert_eq!(with_attribute("", "href"), "");
    }
}
