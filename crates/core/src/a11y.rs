//! Accessibility checks read from the page's HTML.
//!
//! The rule set and names follow the common open accessibility rule catalogue the modelled
//! program reports against. Rules that need a rendered page (colour contrast, target size,
//! focus order, landmarks of content regions) need a rendered page: `color-contrast` and
//! `target-size` are filled in from the browser in JavaScript mode, the rest are not run.

use std::collections::{HashMap, HashSet};

use crate::dom::Dom;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Level {
    Wcag2A,
    Wcag2AA,
    Wcag2AAA,
    Wcag21A,
    Wcag21AA,
    Wcag22AA,
    BestPractice,
}

impl Level {
    pub const ALL: [Level; 7] = [Level::Wcag2A, Level::Wcag2AA, Level::Wcag2AAA, Level::Wcag21A, Level::Wcag21AA, Level::Wcag22AA, Level::BestPractice];
    pub fn label(self) -> &'static str {
        match self {
            Level::Wcag2A => "WCAG 2.0 A",
            Level::Wcag2AA => "WCAG 2.0 AA",
            Level::Wcag2AAA => "WCAG 2.0 AAA",
            Level::Wcag21A => "WCAG 2.1 A",
            Level::Wcag21AA => "WCAG 2.1 AA",
            Level::Wcag22AA => "WCAG 2.2 AA",
            Level::BestPractice => "Best Practice",
        }
    }
}

/// One rule: id, name, level.
pub struct Rule {
    pub id: &'static str,
    pub label: &'static str,
    pub level: Level,
}

macro_rules! rules {
    ($($id:literal, $label:literal, $level:ident;)*) => {
        pub const RULES: &[Rule] = &[$(Rule { id: $id, label: $label, level: Level::$level }),*];
    };
}

rules! {
    "area-alt", "Active <area> Elements Require Alternate Text", Wcag2A;
    "aria-allowed-attr", "Elements Must Use Allowed ARIA Attributes", Wcag2A;
    "aria-command-name", "ARIA Commands Require Accessible Name", Wcag2A;
    "aria-deprecated-role", "Deprecated ARIA Roles Must Not Be Used", Wcag2A;
    "aria-hidden-body", "Aria-hidden=true Must Not Be Used In <body>", Wcag2A;
    "aria-hidden-focus", "Aria-hidden Elements Contains Focusable Elements", Wcag2A;
    "aria-input-field-name", "ARIA Input Fields Require Accessible Name", Wcag2A;
    "aria-meter-name", "ARIA Meter Nodes Require Accessible Name", Wcag2A;
    "aria-progressbar-name", "ARIA Progressbar Nodes Require Accessible Name", Wcag2A;
    "aria-required-attr", "Required ARIA Attributes Must Be Provided", Wcag2A;
    "aria-roles", "ARIA Roles Require Valid Values", Wcag2A;
    "aria-toggle-field-name", "ARIA Toggle Fields Require Accessible Name", Wcag2A;
    "aria-tooltip-name", "ARIA Tooltip Nodes Require Accessible Name", Wcag2A;
    "aria-valid-attr", "ARIA Attributes Require Valid Names", Wcag2A;
    "blink", "<blink> Elements Deprecated & Must Not Be Used", Wcag2A;
    "button-name", "Buttons Require Discernible Text", Wcag2A;
    "bypass", "Page Requires Means To Bypass Repeated Blocks", Wcag2A;
    "definition-list", "<dl> Must Only Have Ordered <dt> & <dd> Groups", Wcag2A;
    "dlitem", "<dt> & <dd> Elements Must Be Contained by <dl>", Wcag2A;
    "document-title", "Page Must Contain <title>", Wcag2A;
    "duplicate-id-aria", "IDs Used In ARIA & Labels Must Be Unique", Wcag2A;
    "form-field-multiple-labels", "Form Field Must Not Have Multiple Label Elements", Wcag2A;
    "frame-title", "Frames Require Title Attribute", Wcag2A;
    "html-has-lang", "HTML Element Requires Lang Attribute", Wcag2A;
    "html-lang-valid", "HTML Element Lang Attribute Value Must Be Valid", Wcag2A;
    "html-xml-lang-mismatch", "HTML Lang & XML Lang Value Should Match", Wcag2A;
    "image-alt", "Images Require Alternate Text", Wcag2A;
    "input-button-name", "Input Buttons Require Discernible Text", Wcag2A;
    "input-image-alt", "Image Button Requires Alternate Text", Wcag2A;
    "label", "Form <input> Elements Require Labels", Wcag2A;
    "link-name", "Links Require Discernible Text", Wcag2A;
    "list", "Lists Must Only Contain <li> Content Elements", Wcag2A;
    "listitem", "List Items Must Be Contained In List Elements", Wcag2A;
    "marquee", "Deprecated <marquee> Element Must Not Be Used", Wcag2A;
    "meta-refresh", "Timed Meta Refresh Must Not Exist", Wcag2A;
    "nested-interactive", "Interactive Controls Must Not Be Nested", Wcag2A;
    "no-autoplay-audio", "<video> or <audio> Elements Must Not Auto-play", Wcag2A;
    "object-alt", "<object> Elements Require Alternate Text", Wcag2A;
    "role-img-alt", "Elements Marked role=img Require Alternate Text", Wcag2A;
    "select-name", "Select Element Requires Accessible Name", Wcag2A;
    "server-side-image-map", "Server-Side Image Maps Must Not Be Used", Wcag2A;
    "summary-name", "Summary Elements Require Discernible Text", Wcag2A;
    "svg-img-alt", "SVG Images & Graphics Require Accessible Text", Wcag2A;
    "td-headers-attr", "Table Header Attr Must Refer To Cell In Same Table", Wcag2A;
    "video-caption", "<video> Elements Require <track> For Captions", Wcag2A;
    "meta-viewport", "Meta Viewport Zoom & Scaling Disabled", Wcag2AA;
    "valid-lang", "Lang Attribute Requires Valid Value", Wcag2AA;
    "meta-refresh-no-exceptions", "Delayed Meta Refresh Must Not Be Used", Wcag2AAA;
    "autocomplete-valid", "Autocomplete Attribute Must Be Used Correctly", Wcag21AA;
    "avoid-inline-spacing", "Inline Text Spacing Must Be Adjustable", Wcag21AA;
    "color-contrast", "Text Requires Higher Color Contrast to Background", Wcag2AA;
    "target-size", "Touch Targets Require Sufficient Size & Spacing", Wcag22AA;
    "accesskeys", "Accesskey Attribute Value Must Be Unique", BestPractice;
    "aria-dialog-name", "ARIA Dialog & Alertdialog Require Accessible Name", BestPractice;
    "aria-treeitem-name", "ARIA Treeitem Nodes Require Accessible Name", BestPractice;
    "empty-heading", "Headings Should Not Be Empty", BestPractice;
    "empty-table-header", "Table Headers Require Discernible Text", BestPractice;
    "frame-title-unique", "Frames Require Unique Title Attribute", BestPractice;
    "heading-order", "Heading Levels Should Only Increase By One", BestPractice;
    "image-redundant-alt", "Alt Text Should Not Be Repeated As Text", BestPractice;
    "landmark-banner-is-top-level", "Banner Landmark Must Not Be In Another Landmark", BestPractice;
    "landmark-complementary-is-top-level", "Complementary Landmarks & Asides Must Be Top Level", BestPractice;
    "landmark-contentinfo-is-top-level", "Contentinfo Landmark Must Be Top Level Landmark", BestPractice;
    "landmark-main-is-top-level", "Main Landmark Must Not Be In Another Landmark", BestPractice;
    "landmark-no-duplicate-banner", "Page Must Not Have More Than One Banner Landmark", BestPractice;
    "landmark-no-duplicate-contentinfo", "Page Must Not Have Multiple Contentinfo Landmarks", BestPractice;
    "landmark-no-duplicate-main", "Page Requires At Most One Main Landmark", BestPractice;
    "landmark-one-main", "Page Requires One Main Landmark", BestPractice;
    "meta-viewport-large", "Meta Viewport Should Allow Zoom & Scale Up to 500%", BestPractice;
    "page-has-heading-one", "Page Must Contain <h1>", BestPractice;
    "scope-attr-valid", "Scope Attribute Should Be Used Correctly On Tables", BestPractice;
    "skip-link", "Skip-link Target Should Exist & Be Focusable", BestPractice;
    "tabindex", "Elements Must Not Have Tabindex Greater Than Zero", BestPractice;
    "table-duplicate-name", "Table With Identical Summary & Caption Text", BestPractice;
}

/// Violations per rule on one page: (index into [`RULES`], elements failing).
pub type Violations = Vec<(u16, u32)>;

const VALID_ROLES: &str = "alert alertdialog application article banner blockquote button caption cell checkbox code columnheader combobox \
comment complementary contentinfo definition deletion dialog document emphasis feed figure form generic grid gridcell group heading img \
insertion link list listbox listitem log main mark marquee math menu menubar menuitem menuitemcheckbox menuitemradio meter navigation none \
note option paragraph presentation progressbar radio radiogroup region row rowgroup rowheader scrollbar search searchbox separator slider \
spinbutton status strong subscript superscript switch tab table tablist tabpanel term text textbox time timer toolbar tooltip tree treegrid \
treeitem directory doc-abstract doc-acknowledgments doc-afterword doc-appendix doc-backlink doc-biblioentry doc-bibliography doc-biblioref \
doc-chapter doc-colophon doc-conclusion doc-cover doc-credit doc-credits doc-dedication doc-endnote doc-endnotes doc-epigraph doc-epilogue \
doc-errata doc-example doc-footnote doc-foreword doc-glossary doc-glossref doc-index doc-introduction doc-noteref doc-notice doc-pagebreak \
doc-pagefooter doc-pageheader doc-pagelist doc-part doc-preface doc-prologue doc-pullquote doc-qna doc-subtitle doc-tip doc-toc \
graphics-document graphics-object graphics-symbol";

const ARIA_ATTRS: &str = "activedescendant atomic autocomplete braillelabel brailleroledescription busy checked colcount colindex colindextext \
colspan controls current describedby description details disabled dropeffect errormessage expanded flowto grabbed haspopup hidden invalid \
keyshortcuts label labelledby level live modal multiline multiselectable orientation owns placeholder posinset pressed readonly relevant \
required roledescription rowcount rowindex rowindextext rowspan selected setsize sort valuemax valuemin valuenow valuetext";

const AUTOCOMPLETE: &str = "on off name honorific-prefix given-name additional-name family-name honorific-suffix nickname email username \
new-password current-password one-time-code organization-title organization street-address address-line1 address-line2 address-line3 \
address-level4 address-level3 address-level2 address-level1 country country-name postal-code cc-name cc-given-name cc-additional-name \
cc-family-name cc-number cc-exp cc-exp-month cc-exp-year cc-csc cc-type transaction-currency transaction-amount language bday bday-day \
bday-month bday-year sex url photo tel tel-country-code tel-national tel-area-code tel-local tel-local-prefix tel-local-suffix tel-extension \
impp webauthn shipping billing home work mobile fax pager";

/// Roles that need an accessible name, grouped by the rule that checks them.
const NAMED_ROLES: &[(&str, &[&str])] = &[
    ("aria-command-name", &["button", "link", "menuitem"]),
    ("aria-input-field-name", &["combobox", "listbox", "searchbox", "slider", "spinbutton", "textbox"]),
    ("aria-toggle-field-name", &["checkbox", "menuitemcheckbox", "menuitemradio", "radio", "switch", "option"]),
    ("aria-meter-name", &["meter"]),
    ("aria-progressbar-name", &["progressbar"]),
    ("aria-tooltip-name", &["tooltip"]),
    ("aria-treeitem-name", &["treeitem"]),
    ("aria-dialog-name", &["dialog", "alertdialog"]),
];

/// Attributes some roles must carry.
const REQUIRED_ATTRS: &[(&str, &[&str])] = &[
    ("checkbox", &["aria-checked"]),
    ("combobox", &["aria-expanded"]),
    ("heading", &["aria-level"]),
    ("menuitemcheckbox", &["aria-checked"]),
    ("menuitemradio", &["aria-checked"]),
    ("meter", &["aria-valuenow"]),
    ("radio", &["aria-checked"]),
    ("scrollbar", &["aria-controls", "aria-valuenow"]),
    ("slider", &["aria-valuenow"]),
    ("switch", &["aria-checked"]),
];

struct Page<'a> {
    dom: &'a Dom,
    ids: HashMap<&'a str, u32>,
}

impl Page<'_> {
    fn attr(&self, n: usize, a: &str) -> Option<&str> {
        self.dom.attr(n, a)
    }

    fn has_text_attr(&self, n: usize, a: &str) -> bool {
        self.attr(n, a).is_some_and(|v| !v.trim().is_empty())
    }

    fn labelledby(&self, n: usize) -> bool {
        self.attr(n, "aria-labelledby").is_some_and(|v| {
            v.split_whitespace().any(|id| self.dom.elements().find(|&e| self.dom.attr(e, "id") == Some(id)).is_some_and(|e| !self.dom.text_of(e).is_empty()))
        })
    }

    /// Whether `n` has a name from ARIA, its title, its text or the alt text of images inside.
    fn named(&self, n: usize) -> bool {
        self.has_text_attr(n, "aria-label")
            || self.labelledby(n)
            || !self.dom.text_of(n).is_empty()
            || self.has_text_attr(n, "title")
            || self.dom.descendants(n).into_iter().any(|d| {
                let t = self.dom.nodes[d].tag.as_str();
                (t == "img" || t == "area" || (t == "input" && self.attr(d, "type") == Some("image"))) && self.has_text_attr(d, "alt")
                    || (t == "svg" && (self.has_text_attr(d, "aria-label") || self.dom.descendants(d).into_iter().any(|x| self.dom.nodes[x].tag == "title")))
            })
    }

    fn role(&self, n: usize) -> Option<&str> {
        self.attr(n, "role").and_then(|r| r.split_whitespace().next())
    }

    fn hidden_from_all(&self, n: usize) -> bool {
        self.dom.attr(n, "aria-hidden") == Some("true") || self.dom.ancestors(n).any(|a| self.dom.attr(a, "aria-hidden") == Some("true"))
    }

    fn landmark(&self, n: usize) -> Option<&'static str> {
        let tag = self.dom.nodes[n].tag.as_str();
        let in_section = || self.dom.ancestors(n).any(|a| matches!(self.dom.nodes[a].tag.as_str(), "article" | "aside" | "main" | "nav" | "section"));
        match (self.role(n), tag) {
            (Some("banner"), _) => Some("banner"),
            (Some("contentinfo"), _) => Some("contentinfo"),
            (Some("main"), _) | (None, "main") => Some("main"),
            (Some("complementary"), _) | (None, "aside") => Some("complementary"),
            (Some("navigation"), _) | (None, "nav") => Some("navigation"),
            (None, "header") if !in_section() => Some("banner"),
            (None, "footer") if !in_section() => Some("contentinfo"),
            _ => None,
        }
    }

    fn label_count(&self, n: usize) -> usize {
        let id = self.attr(n, "id");
        let by_for = id.map(|id| self.dom.by_tag("label").filter(|&l| self.dom.attr(l, "for") == Some(id)).count()).unwrap_or(0);
        let wrapping = self.dom.ancestors(n).filter(|&a| self.dom.nodes[a].tag == "label" && self.dom.attr(a, "for").is_none()).count();
        by_for + wrapping
    }

    fn focusable(&self, n: usize) -> bool {
        let t = self.dom.nodes[n].tag.as_str();
        let disabled = self.attr(n, "disabled").is_some();
        let tabindex = self.attr(n, "tabindex").and_then(|v| v.trim().parse::<i32>().ok());
        if tabindex.is_some_and(|t| t < 0) {
            return false;
        }
        tabindex.is_some()
            || (t == "a" && self.attr(n, "href").is_some())
            || (matches!(t, "button" | "select" | "textarea") && !disabled)
            || (t == "input" && !disabled && self.attr(n, "type") != Some("hidden"))
    }

    fn interactive(&self, n: usize) -> bool {
        let t = self.dom.nodes[n].tag.as_str();
        matches!(t, "button" | "select" | "textarea" | "details" | "embed" | "iframe")
            || (t == "a" && self.attr(n, "href").is_some())
            || (t == "input" && self.attr(n, "type") != Some("hidden"))
            || matches!(self.role(n), Some("button" | "link" | "checkbox" | "menuitem" | "tab" | "switch" | "radio" | "textbox" | "combobox"))
    }
}

/// Runs every rule on the page and returns those with failures.
pub fn check(dom: &Dom) -> Violations {
    let mut ids: HashMap<&str, u32> = HashMap::new();
    for e in dom.elements() {
        if let Some(id) = dom.attr(e, "id") {
            *ids.entry(id).or_default() += 1;
        }
    }
    let p = Page { dom, ids };
    let mut out = Violations::new();
    for (i, rule) in RULES.iter().enumerate() {
        let n = run(&p, rule.id);
        if n > 0 {
            out.push((i as u16, n));
        }
    }
    out
}

fn count(it: impl Iterator<Item = bool>) -> u32 {
    it.filter(|b| *b).count() as u32
}

fn lang_ok(v: &str) -> bool {
    let primary = v.trim().split(['-', '_']).next().unwrap_or("");
    !primary.is_empty() && crate::codes::valid_hreflang(primary)
}

fn run(p: &Page, id: &str) -> u32 {
    let d = p.dom;
    let els = || d.elements();
    let tag = |n: usize| d.nodes[n].tag.as_str();
    let html = d.by_tag("html").next();
    if let Some((_, roles)) = NAMED_ROLES.iter().find(|(r, _)| *r == id) {
        return count(els().map(|n| p.role(n).is_some_and(|r| roles.contains(&r)) && tag(n) != "button" && tag(n) != "a" && !p.named(n)));
    }
    match id {
        "area-alt" => count(d.by_tag("area").map(|n| p.attr(n, "href").is_some() && !p.has_text_attr(n, "alt") && !p.has_text_attr(n, "aria-label"))),
        "aria-allowed-attr" | "aria-valid-attr" => {
            count(els().map(|n| d.nodes[n].attrs.iter().any(|(k, _)| k.strip_prefix("aria-").is_some_and(|a| !ARIA_ATTRS.split(' ').any(|x| x == a)))))
        }
        "aria-deprecated-role" => count(els().map(|n| matches!(p.role(n), Some("directory" | "doc-biblioentry" | "doc-endnote")))),
        "aria-hidden-body" => count(d.by_tag("body").map(|n| p.attr(n, "aria-hidden") == Some("true"))),
        // `inert` takes a subtree out of focus, so an inert hidden menu passes.
        "aria-hidden-focus" => count(els().map(|n| {
            p.attr(n, "aria-hidden") == Some("true")
                && p.attr(n, "inert").is_none()
                && !d.ancestors(n).any(|a| d.attr(a, "inert").is_some())
                && d.descendants(n).into_iter().any(|x| d.is_element(x) && p.focusable(x) && !d.ancestors(x).any(|a| d.attr(a, "inert").is_some()))
        })),
        "aria-required-attr" => count(els().map(|n| {
            p.role(n).and_then(|r| REQUIRED_ATTRS.iter().find(|(x, _)| *x == r)).is_some_and(|(r, need)| {
                // Native elements carry the state themselves.
                let native = matches!((*r, tag(n)), ("checkbox" | "radio" | "switch", "input") | ("heading", "h1" | "h2" | "h3" | "h4" | "h5" | "h6"));
                !native && need.iter().any(|a| p.attr(n, a).is_none())
            })
        })),
        "aria-roles" => count(
            els().map(|n| p.attr(n, "role").is_some_and(|r| !r.trim().is_empty() && !r.split_whitespace().any(|x| VALID_ROLES.split(' ').any(|v| v == x)))),
        ),
        "blink" => d.by_tag("blink").count() as u32,
        "marquee" => d.by_tag("marquee").count() as u32,
        "button-name" => count(d.by_tag("button").map(|n| !p.named(n) && !p.has_text_attr(n, "value"))),
        "bypass" => {
            let main = els().any(|n| p.landmark(n) == Some("main"));
            let headings = els().any(|n| matches!(tag(n), "h1" | "h2" | "h3" | "h4" | "h5" | "h6"));
            let skip = d.by_tag("a").any(|n| p.attr(n, "href").is_some_and(|h| h.starts_with('#') && h.len() > 1));
            u32::from(!(main || headings || skip) && d.by_tag("a").count() > 0)
        }
        "definition-list" => count(d.by_tag("dl").map(|n| {
            d.nodes[n].children.iter().any(|&c| {
                (d.is_element(c) && !matches!(tag(c), "dt" | "dd" | "div" | "script" | "template")) || (!d.is_element(c) && !d.nodes[c].text.trim().is_empty())
            })
        })),
        "dlitem" => count(els().filter(|&n| matches!(tag(n), "dt" | "dd")).map(|n| {
            let par = d.nodes[n].parent;
            let ok = tag(par) == "dl" || (tag(par) == "div" && tag(d.nodes[par].parent) == "dl");
            !ok
        })),
        "document-title" => u32::from(!d.by_tag("title").any(|n| !d.text_of(n).is_empty())),
        "duplicate-id-aria" => {
            let referenced: HashSet<&str> = els()
                .flat_map(|n| ["aria-labelledby", "aria-describedby", "for"].into_iter().filter_map(move |a| d.attr(n, a)).flat_map(str::split_whitespace))
                .collect();
            referenced.iter().filter(|id| p.ids.get(*id).is_some_and(|&c| c > 1)).count() as u32
        }
        "form-field-multiple-labels" => count(form_fields(p).map(|n| p.label_count(n) > 1)),
        "frame-title" => count(
            els()
                .filter(|&n| matches!(tag(n), "iframe" | "frame"))
                .map(|n| !p.has_text_attr(n, "title") && !p.has_text_attr(n, "aria-label") && !p.hidden_from_all(n)),
        ),
        "frame-title-unique" => {
            let mut seen: HashMap<String, u32> = HashMap::new();
            for n in els().filter(|&n| matches!(tag(n), "iframe" | "frame")) {
                if let Some(t) = p.attr(n, "title").map(|t| t.trim().to_lowercase()).filter(|t| !t.is_empty()) {
                    *seen.entry(t).or_default() += 1;
                }
            }
            seen.values().filter(|&&c| c > 1).sum()
        }
        "html-has-lang" => u32::from(html.is_some_and(|h| !p.has_text_attr(h, "lang") && !p.has_text_attr(h, "xml:lang"))),
        "html-lang-valid" => u32::from(html.and_then(|h| p.attr(h, "lang")).is_some_and(|l| !l.trim().is_empty() && !lang_ok(l))),
        "html-xml-lang-mismatch" => u32::from(html.is_some_and(|h| match (p.attr(h, "lang"), p.attr(h, "xml:lang")) {
            (Some(a), Some(b)) => lang_ok(a) && lang_ok(b) && !a.split('-').next().unwrap_or("").eq_ignore_ascii_case(b.split('-').next().unwrap_or("")),
            _ => false,
        })),
        "valid-lang" => count(els().filter(|&n| tag(n) != "html").map(|n| p.attr(n, "lang").is_some_and(|l| !l.trim().is_empty() && !lang_ok(l)))),
        "image-alt" => count(d.by_tag("img").map(|n| {
            p.attr(n, "alt").is_none()
                && !matches!(p.role(n), Some("presentation" | "none"))
                && !p.has_text_attr(n, "aria-label")
                && !p.labelledby(n)
                && !p.has_text_attr(n, "title")
                && !p.hidden_from_all(n)
        })),
        "input-button-name" => count(d.by_tag("input").map(|n| {
            matches!(p.attr(n, "type").map(str::to_ascii_lowercase).as_deref(), Some("button"))
                && !p.has_text_attr(n, "value")
                && !p.has_text_attr(n, "aria-label")
                && !p.labelledby(n)
                && !p.has_text_attr(n, "title")
        })),
        "input-image-alt" => count(d.by_tag("input").map(|n| {
            p.attr(n, "type").is_some_and(|t| t.eq_ignore_ascii_case("image"))
                && !p.has_text_attr(n, "alt")
                && !p.has_text_attr(n, "aria-label")
                && !p.labelledby(n)
        })),
        "label" => count(form_fields(p).map(|n| {
            p.label_count(n) == 0
                && !p.has_text_attr(n, "aria-label")
                && !p.labelledby(n)
                && !p.has_text_attr(n, "title")
                && !p.has_text_attr(n, "placeholder")
                && tag(n) != "select"
                && !p.hidden_from_all(n)
        })),
        "select-name" => {
            count(d.by_tag("select").map(|n| p.label_count(n) == 0 && !p.has_text_attr(n, "aria-label") && !p.labelledby(n) && !p.has_text_attr(n, "title")))
        }
        "link-name" => {
            count(d.by_tag("a").map(|n| p.attr(n, "href").is_some() && !p.named(n) && !p.hidden_from_all(n) && p.role(n).is_none_or(|r| r == "link")))
        }
        "list" => count(els().filter(|&n| matches!(tag(n), "ul" | "ol") && p.role(n).is_none()).map(|n| {
            d.nodes[n]
                .children
                .iter()
                .any(|&c| (d.is_element(c) && !matches!(tag(c), "li" | "script" | "template")) || (!d.is_element(c) && !d.nodes[c].text.trim().is_empty()))
        })),
        "listitem" => count(d.by_tag("li").map(|n| {
            let par = d.nodes[n].parent;
            !matches!(tag(par), "ul" | "ol" | "menu") && !matches!(p.role(par), Some("list"))
        })),
        "meta-refresh" | "meta-refresh-no-exceptions" => count(d.by_tag("meta").map(|n| {
            p.attr(n, "http-equiv").is_some_and(|h| h.eq_ignore_ascii_case("refresh"))
                && p.attr(n, "content")
                    .and_then(|c| c.split([';', ',']).next()?.trim().parse::<f64>().ok())
                    .is_some_and(|delay| if id == "meta-refresh" { delay > 0.0 && delay <= 72000.0 } else { delay > 0.0 })
        })),
        "meta-viewport" | "meta-viewport-large" => count(d.by_tag("meta").map(|n| {
            p.attr(n, "name").is_some_and(|v| v.eq_ignore_ascii_case("viewport"))
                && p.attr(n, "content").is_some_and(|c| {
                    let c = c.to_ascii_lowercase().replace(' ', "");
                    let prop = |k: &str| c.split([',', ';']).find_map(|kv| kv.strip_prefix(&format!("{k}=")).map(str::to_string));
                    let no_zoom = prop("user-scalable").is_some_and(|v| v == "no" || v == "0");
                    let max = prop("maximum-scale").and_then(|v| v.parse::<f64>().ok());
                    if id == "meta-viewport" { no_zoom || max.is_some_and(|m| m < 2.0) } else { no_zoom || max.is_some_and(|m| m < 5.0) }
                })
        })),
        "nested-interactive" => count(
            els()
                .filter(|&n| matches!(tag(n), "a" | "button") || matches!(p.role(n), Some("button" | "link")))
                .map(|n| d.descendants(n).into_iter().any(|x| d.is_element(x) && p.interactive(x))),
        ),
        "no-autoplay-audio" => {
            count(els().filter(|&n| matches!(tag(n), "audio" | "video")).map(|n| p.attr(n, "autoplay").is_some() && p.attr(n, "muted").is_none()))
        }
        "object-alt" => count(d.by_tag("object").map(|n| !p.named(n))),
        "role-img-alt" => count(
            els()
                .filter(|&n| tag(n) != "img" && tag(n) != "svg" && p.role(n) == Some("img"))
                .map(|n| !p.has_text_attr(n, "aria-label") && !p.labelledby(n) && !p.has_text_attr(n, "title")),
        ),
        "svg-img-alt" => count(d.by_tag("svg").filter(|&n| matches!(p.role(n), Some("img" | "graphics-document" | "graphics-symbol"))).map(|n| {
            !p.has_text_attr(n, "aria-label") && !p.labelledby(n) && !d.descendants(n).into_iter().any(|x| tag(x) == "title" && !d.text_of(x).is_empty())
        })),
        "server-side-image-map" => count(d.by_tag("img").map(|n| p.attr(n, "ismap").is_some())),
        "summary-name" => count(d.by_tag("summary").map(|n| !p.named(n))),
        "td-headers-attr" => count(d.by_tag("td").map(|n| {
            p.attr(n, "headers").is_some_and(|h| {
                let table = d.ancestors(n).find(|&a| tag(a) == "table");
                h.split_whitespace().any(|id| table.is_none_or(|t| !d.descendants(t).into_iter().any(|x| d.attr(x, "id") == Some(id))))
            })
        })),
        "video-caption" => count(
            d.by_tag("video")
                .map(|n| !d.descendants(n).into_iter().any(|x| tag(x) == "track" && p.attr(x, "kind").is_some_and(|k| k.eq_ignore_ascii_case("captions")))),
        ),
        "autocomplete-valid" => count(els().filter(|&n| matches!(tag(n), "input" | "select" | "textarea")).map(|n| {
            p.attr(n, "autocomplete").is_some_and(|v| {
                let v = v.trim().to_ascii_lowercase();
                !v.is_empty() && !v.split_whitespace().all(|t| t.starts_with("section-") || AUTOCOMPLETE.split(' ').any(|a| a == t))
            })
        })),
        "avoid-inline-spacing" => count(els().map(|n| {
            p.attr(n, "style").is_some_and(|s| {
                let s = s.to_ascii_lowercase().replace(' ', "");
                ["line-height", "letter-spacing", "word-spacing"]
                    .iter()
                    .any(|prop| s.split(';').any(|decl| decl.starts_with(&format!("{prop}:")) && decl.ends_with("!important")))
            })
        })),
        "accesskeys" => {
            let mut seen: HashMap<String, u32> = HashMap::new();
            for n in els() {
                if let Some(k) = p.attr(n, "accesskey").map(|k| k.trim().to_lowercase()).filter(|k| !k.is_empty()) {
                    *seen.entry(k).or_default() += 1;
                }
            }
            seen.values().filter(|&&c| c > 1).sum()
        }
        "empty-heading" => count(
            els()
                .filter(|&n| matches!(tag(n), "h1" | "h2" | "h3" | "h4" | "h5" | "h6") || p.role(n) == Some("heading"))
                .map(|n| !p.named(n) && !p.hidden_from_all(n)),
        ),
        "empty-table-header" => count(d.by_tag("th").map(|n| !p.named(n))),
        "heading-order" => {
            let levels: Vec<u8> = els().filter_map(|n| tag(n).strip_prefix('h').and_then(|l| l.parse::<u8>().ok()).filter(|l| (1..=6).contains(l))).collect();
            count(levels.windows(2).map(|w| w[1] > w[0] + 1))
        }
        "image-redundant-alt" => count(d.by_tag("img").map(|n| {
            p.attr(n, "alt").map(|a| a.trim().to_lowercase()).filter(|a| !a.is_empty()).is_some_and(|alt| {
                d.ancestors(n).find(|&a| matches!(tag(a), "a" | "button" | "figure" | "p" | "li")).is_some_and(|a| {
                    let around = d.text_of(a).to_lowercase();
                    !around.is_empty() && around == alt
                })
            })
        })),
        "landmark-banner-is-top-level" | "landmark-contentinfo-is-top-level" | "landmark-main-is-top-level" | "landmark-complementary-is-top-level" => {
            let kind = match id {
                "landmark-banner-is-top-level" => "banner",
                "landmark-contentinfo-is-top-level" => "contentinfo",
                "landmark-main-is-top-level" => "main",
                _ => "complementary",
            };
            count(els().filter(|&n| p.landmark(n) == Some(kind)).map(|n| d.ancestors(n).any(|a| p.landmark(a).is_some())))
        }
        "landmark-no-duplicate-banner" | "landmark-no-duplicate-contentinfo" | "landmark-no-duplicate-main" => {
            let kind = id.rsplit('-').next().unwrap_or("");
            let n = els().filter(|&n| p.landmark(n) == Some(kind)).count() as u32;
            u32::from(n > 1)
        }
        "landmark-one-main" => u32::from(!els().any(|n| p.landmark(n) == Some("main"))),
        "page-has-heading-one" => u32::from(!els().any(|n| tag(n) == "h1" || (p.role(n) == Some("heading") && p.attr(n, "aria-level") == Some("1")))),
        "scope-attr-valid" => count(els().map(|n| {
            p.attr(n, "scope").is_some_and(|s| tag(n) != "th" || !matches!(s.trim().to_ascii_lowercase().as_str(), "row" | "col" | "rowgroup" | "colgroup"))
        })),
        "skip-link" => count(d.by_tag("a").map(|n| {
            p.attr(n, "href").and_then(|h| h.strip_prefix('#')).is_some_and(|frag| {
                !frag.is_empty()
                    && !frag.starts_with('!')
                    && !frag.starts_with('/')
                    && frag != "top"
                    && !p.ids.contains_key(frag)
                    && !d.by_tag("a").any(|a| d.attr(a, "name") == Some(frag))
                    && d.text_of(n).to_lowercase().contains("skip")
            })
        })),
        "tabindex" => count(els().map(|n| p.attr(n, "tabindex").and_then(|v| v.trim().parse::<i32>().ok()).is_some_and(|t| t > 0))),
        "table-duplicate-name" => count(d.by_tag("table").map(|n| {
            let caption = d.descendants(n).into_iter().find(|&x| tag(x) == "caption").map(|c| d.text_of(c).to_lowercase());
            match (p.attr(n, "summary").map(|s| s.trim().to_lowercase()), caption) {
                (Some(s), Some(c)) => !s.is_empty() && s == c,
                _ => false,
            }
        })),
        _ => 0,
    }
}

/// Form fields that need a label: inputs other than hidden, buttons and images; textareas; selects.
fn form_fields<'a>(p: &'a Page<'a>) -> impl Iterator<Item = usize> + 'a {
    p.dom.elements().filter(move |&n| match p.dom.nodes[n].tag.as_str() {
        "input" => !matches!(p.attr(n, "type").map(str::to_ascii_lowercase).as_deref(), Some("hidden" | "submit" | "reset" | "button" | "image")),
        "textarea" | "select" => true,
        _ => false,
    })
}

/// The index of a rule by id.
pub fn rule_index(id: &str) -> Option<usize> {
    RULES.iter().position(|r| r.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failing(html: &str) -> Vec<&'static str> {
        check(&Dom::parse(html)).into_iter().map(|(i, _)| RULES[i as usize].id).collect()
    }

    #[test]
    fn a_careless_page_fails_rules_that_a_careful_page_passes() {
        let careless = failing(
            "<html><head></head><body><img src=a.png><a href=/x></a><button></button><input type=text>\
             <ul><div>x</div></ul><h1>T</h1><h3>S</h3><div tabindex=3>z</div><marquee>m</marquee></body></html>",
        );
        let careful = failing(
            "<html lang=en><head><title>T</title></head><body><header>h</header><main><h1>T</h1><h2>S</h2>\
             <img src=a.png alt=Logo><a href=/x>Home</a><button>Go</button><label>Name <input type=text></label>\
             <ul><li>x</li></ul></main><footer>f</footer></body></html>",
        );
        for rule in [
            "image-alt",
            "link-name",
            "button-name",
            "label",
            "list",
            "heading-order",
            "tabindex",
            "marquee",
            "html-has-lang",
            "document-title",
            "landmark-one-main",
        ] {
            assert!(careless.contains(&rule), "{rule} should fail on the careless page");
            assert!(!careful.contains(&rule), "{rule} should pass on the careful page");
        }
        assert!(careful.is_empty(), "careful page failed {careful:?}");
        // A hidden menu is fine once `inert` takes its links out of focus.
        let hidden = "<div aria-hidden=true><a href=/x>x</a></div>";
        assert!(failing(hidden).contains(&"aria-hidden-focus"));
        assert!(!failing(&hidden.replace("aria-hidden=true", "aria-hidden=true inert")).contains(&"aria-hidden-focus"));
    }
}
