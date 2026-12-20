//! Accessibility checks read from the page's HTML.
//!
//! The rule set and names follow the common open accessibility rule catalogue the modelled
//! program reports against. Rules that need a rendered page (colour contrast, target size,
//! focus order, landmarks of content regions) need a rendered page: `color-contrast` and
//! `target-size` are filled in from the browser in JavaScript mode, the rest are not run.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::LazyLock;

use crate::PageRecord;
use crate::dom::{Dom, Selector};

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

/// How hard a broken rule makes a page to use.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Impact {
    Minor,
    Moderate,
    Serious,
    Critical,
}

impl Impact {
    pub fn label(self) -> &'static str {
        match self {
            Impact::Minor => "Minor",
            Impact::Moderate => "Moderate",
            Impact::Serious => "Serious",
            Impact::Critical => "Critical",
        }
    }
}

/// What a rule found on a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Outcome {
    Fail,
    /// A person has to judge.
    Incomplete,
    /// The page has nothing the rule is about.
    NotApplicable,
    Pass,
}

impl Outcome {
    pub const ALL: [Outcome; 4] = [Outcome::Fail, Outcome::Incomplete, Outcome::NotApplicable, Outcome::Pass];

    pub fn label(self) -> &'static str {
        match self {
            Outcome::Fail => "Fail",
            Outcome::Incomplete => "Incomplete",
            Outcome::NotApplicable => "Not Applicable",
            Outcome::Pass => "Pass",
        }
    }
}

pub struct Rule {
    pub id: &'static str,
    pub label: &'static str,
    pub level: Level,
    pub impact: Impact,
    /// What it is when an element doesn't keep to it: some rules only point at what to look into.
    pub broken: Outcome,
    /// The elements it is about; empty when a selector can't tell.
    about: &'static str,
}

impl Rule {
    /// Where the rule is explained.
    pub fn help(&self) -> String {
        format!("https://dequeuniversity.com/rules/axe/4.14/{}", self.id)
    }
}

macro_rules! rules {
    ($($id:literal, $label:literal, $level:ident, $impact:ident, $broken:ident, $about:literal;)*) => {
        pub const RULES: &[Rule] = &[$(Rule {
            id: $id,
            label: $label,
            level: Level::$level,
            impact: Impact::$impact,
            broken: Outcome::$broken,
            about: $about,
        }),*];
    };
}

rules! {
    "area-alt", "Active <area> Elements Require Alternate Text", Wcag2A, Critical, Fail, "area[href]";
    "aria-allowed-attr", "Elements Must Use Allowed ARIA Attributes", Wcag2A, Critical, Fail, "";
    "aria-command-name", "ARIA Commands Require Accessible Name", Wcag2A, Serious, Fail, "[role=button], [role=link], [role=menuitem]";
    "aria-deprecated-role", "Deprecated ARIA Roles Must Not Be Used", Wcag2A, Minor, Fail, "[role]";
    "aria-hidden-body", "Aria-hidden=true Must Not Be Used In <body>", Wcag2A, Critical, Fail, "body";
    "aria-hidden-focus", "Aria-hidden Elements Contains Focusable Elements", Wcag2A, Serious, Fail, "[aria-hidden=true]";
    "aria-input-field-name", "ARIA Input Fields Require Accessible Name", Wcag2A, Serious, Fail, "[role=combobox], [role=listbox], [role=searchbox], [role=slider], [role=spinbutton], [role=textbox]";
    "aria-meter-name", "ARIA Meter Nodes Require Accessible Name", Wcag2A, Serious, Fail, "[role=meter]";
    "aria-progressbar-name", "ARIA Progressbar Nodes Require Accessible Name", Wcag2A, Serious, Fail, "[role=progressbar]";
    "aria-required-attr", "Required ARIA Attributes Must Be Provided", Wcag2A, Critical, Fail, "[role=checkbox], [role=combobox], [role=heading], [role=menuitemcheckbox], [role=menuitemradio], [role=meter], [role=radio], [role=scrollbar], [role=slider], [role=switch]";
    "aria-roles", "ARIA Roles Require Valid Values", Wcag2A, Critical, Fail, "[role]";
    "aria-toggle-field-name", "ARIA Toggle Fields Require Accessible Name", Wcag2A, Serious, Fail, "[role=checkbox], [role=menuitemcheckbox], [role=menuitemradio], [role=radio], [role=switch], [role=option]";
    "aria-tooltip-name", "ARIA Tooltip Nodes Require Accessible Name", Wcag2A, Serious, Fail, "[role=tooltip]";
    "aria-valid-attr", "ARIA Attributes Require Valid Names", Wcag2A, Critical, Fail, "";
    "blink", "<blink> Elements Deprecated & Must Not Be Used", Wcag2A, Serious, Fail, "blink";
    "button-name", "Buttons Require Discernible Text", Wcag2A, Critical, Fail, "button";
    "bypass", "Page Requires Means To Bypass Repeated Blocks", Wcag2A, Serious, Incomplete, "a[href]";
    "definition-list", "<dl> Must Only Have Ordered <dt> & <dd> Groups", Wcag2A, Serious, Fail, "dl";
    "dlitem", "<dt> & <dd> Elements Must Be Contained by <dl>", Wcag2A, Serious, Fail, "dt, dd";
    "document-title", "Page Must Contain <title>", Wcag2A, Serious, Fail, "html";
    "duplicate-id-aria", "IDs Used In ARIA & Labels Must Be Unique", Wcag2A, Critical, Incomplete, "[aria-labelledby], [aria-describedby], [for]";
    "form-field-multiple-labels", "Form Field Must Not Have Multiple Label Elements", Wcag2A, Moderate, Incomplete, "input, select, textarea";
    "frame-title", "Frames Require Title Attribute", Wcag2A, Serious, Fail, "iframe, frame";
    "html-has-lang", "HTML Element Requires Lang Attribute", Wcag2A, Serious, Fail, "html";
    "html-lang-valid", "HTML Element Lang Attribute Value Must Be Valid", Wcag2A, Serious, Fail, "html[lang]";
    "html-xml-lang-mismatch", "HTML Lang & XML Lang Value Should Match", Wcag2A, Moderate, Fail, "html[lang][xml:lang]";
    "image-alt", "Images Require Alternate Text", Wcag2A, Critical, Fail, "img";
    "input-button-name", "Input Buttons Require Discernible Text", Wcag2A, Critical, Fail, "input[type=button]";
    "input-image-alt", "Image Button Requires Alternate Text", Wcag2A, Critical, Fail, "input[type=image]";
    "label", "Form <input> Elements Require Labels", Wcag2A, Critical, Fail, "input, select, textarea";
    "link-name", "Links Require Discernible Text", Wcag2A, Serious, Fail, "a[href]";
    "list", "Lists Must Only Contain <li> Content Elements", Wcag2A, Serious, Fail, "ul, ol";
    "listitem", "List Items Must Be Contained In List Elements", Wcag2A, Serious, Fail, "li";
    "marquee", "Deprecated <marquee> Element Must Not Be Used", Wcag2A, Serious, Fail, "marquee";
    "meta-refresh", "Timed Meta Refresh Must Not Exist", Wcag2A, Critical, Fail, "meta[http-equiv]";
    "nested-interactive", "Interactive Controls Must Not Be Nested", Wcag2A, Serious, Fail, "a, button, [role=button], [role=link]";
    "no-autoplay-audio", "<video> or <audio> Elements Must Not Auto-play", Wcag2A, Moderate, Incomplete, "audio[autoplay], video[autoplay]";
    "object-alt", "<object> Elements Require Alternate Text", Wcag2A, Serious, Fail, "object";
    "role-img-alt", "Elements Marked role=img Require Alternate Text", Wcag2A, Serious, Fail, "[role=img]";
    "select-name", "Select Element Requires Accessible Name", Wcag2A, Critical, Fail, "select";
    "server-side-image-map", "Server-Side Image Maps Must Not Be Used", Wcag2A, Minor, Incomplete, "img[ismap]";
    "summary-name", "Summary Elements Require Discernible Text", Wcag2A, Serious, Fail, "summary";
    "svg-img-alt", "SVG Images & Graphics Require Accessible Text", Wcag2A, Serious, Fail, "svg[role=img], svg[role=graphics-document], svg[role=graphics-symbol]";
    "td-headers-attr", "Table Header Attr Must Refer To Cell In Same Table", Wcag2A, Serious, Fail, "td[headers]";
    "video-caption", "<video> Elements Require <track> For Captions", Wcag2A, Critical, Incomplete, "video";
    "meta-viewport", "Meta Viewport Zoom & Scaling Disabled", Wcag2AA, Moderate, Fail, "meta[name=viewport]";
    "valid-lang", "Lang Attribute Requires Valid Value", Wcag2AA, Serious, Fail, "body [lang]";
    "meta-refresh-no-exceptions", "Delayed Meta Refresh Must Not Be Used", Wcag2AAA, Minor, Fail, "meta[http-equiv]";
    "autocomplete-valid", "Autocomplete Attribute Must Be Used Correctly", Wcag21AA, Serious, Fail, "[autocomplete]";
    "avoid-inline-spacing", "Inline Text Spacing Must Be Adjustable", Wcag21AA, Serious, Fail, "[style]";
    "color-contrast", "Text Requires Higher Color Contrast to Background", Wcag2AA, Serious, Fail, "";
    "target-size", "Touch Targets Require Sufficient Size & Spacing", Wcag22AA, Serious, Fail, "";
    "accesskeys", "Accesskey Attribute Value Must Be Unique", BestPractice, Serious, Fail, "[accesskey]";
    "aria-dialog-name", "ARIA Dialog & Alertdialog Require Accessible Name", BestPractice, Serious, Fail, "[role=dialog], [role=alertdialog]";
    "aria-treeitem-name", "ARIA Treeitem Nodes Require Accessible Name", BestPractice, Serious, Fail, "[role=treeitem]";
    "empty-heading", "Headings Should Not Be Empty", BestPractice, Minor, Fail, "h1, h2, h3, h4, h5, h6, [role=heading]";
    "empty-table-header", "Table Headers Require Discernible Text", BestPractice, Minor, Fail, "th";
    "frame-title-unique", "Frames Require Unique Title Attribute", BestPractice, Serious, Incomplete, "iframe[title], frame[title]";
    "heading-order", "Heading Levels Should Only Increase By One", BestPractice, Moderate, Fail, "h1, h2, h3, h4, h5, h6, [role=heading]";
    "image-redundant-alt", "Alt Text Should Not Be Repeated As Text", BestPractice, Minor, Fail, "img[alt]";
    "landmark-banner-is-top-level", "Banner Landmark Must Not Be In Another Landmark", BestPractice, Moderate, Fail, "header, [role=banner]";
    "landmark-complementary-is-top-level", "Complementary Landmarks & Asides Must Be Top Level", BestPractice, Moderate, Fail, "aside, [role=complementary]";
    "landmark-contentinfo-is-top-level", "Contentinfo Landmark Must Be Top Level Landmark", BestPractice, Moderate, Fail, "footer, [role=contentinfo]";
    "landmark-main-is-top-level", "Main Landmark Must Not Be In Another Landmark", BestPractice, Moderate, Fail, "main, [role=main]";
    "landmark-no-duplicate-banner", "Page Must Not Have More Than One Banner Landmark", BestPractice, Moderate, Fail, "header, [role=banner]";
    "landmark-no-duplicate-contentinfo", "Page Must Not Have Multiple Contentinfo Landmarks", BestPractice, Moderate, Fail, "footer, [role=contentinfo]";
    "landmark-no-duplicate-main", "Page Requires At Most One Main Landmark", BestPractice, Moderate, Fail, "main, [role=main]";
    "landmark-one-main", "Page Requires One Main Landmark", BestPractice, Moderate, Fail, "html";
    "meta-viewport-large", "Meta Viewport Should Allow Zoom & Scale Up to 500%", BestPractice, Minor, Fail, "meta[name=viewport]";
    "page-has-heading-one", "Page Must Contain <h1>", BestPractice, Moderate, Fail, "html";
    "scope-attr-valid", "Scope Attribute Should Be Used Correctly On Tables", BestPractice, Moderate, Fail, "[scope]";
    "skip-link", "Skip-link Target Should Exist & Be Focusable", BestPractice, Moderate, Fail, "a[href^='#']";
    "tabindex", "Elements Must Not Have Tabindex Greater Than Zero", BestPractice, Serious, Fail, "[tabindex]";
    "table-duplicate-name", "Table With Identical Summary & Caption Text", BestPractice, Minor, Fail, "table";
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

/// What a node holds, itself or anywhere inside.
#[derive(Clone, Copy, Default)]
struct Inside {
    /// Whether `text_of` is non-empty.
    text: bool,
    /// Whether a descendant is named by its alt text, or is an svg named by its label or a title.
    alt: bool,
    title: bool,
}

struct Page<'a> {
    dom: &'a Dom,
    ids: HashMap<&'a str, u32>,
    /// The first element with each id.
    first: HashMap<&'a str, usize>,
    /// One for each node.
    inside: Vec<Inside>,
}

impl Page<'_> {
    fn new(dom: &Dom) -> Page<'_> {
        let mut ids: HashMap<&str, u32> = HashMap::new();
        let mut first: HashMap<&str, usize> = HashMap::new();
        for e in dom.elements() {
            if let Some(id) = dom.attr(e, "id") {
                *ids.entry(id).or_default() += 1;
                first.entry(id).or_insert(e);
            }
        }
        // A child comes after its parent, so one pass from the last node sees every subtree whole.
        let len = dom.nodes.len();
        let mut inside = vec![Inside::default(); len];
        for i in (1..len).rev() {
            let node = dom.node(i);
            let tag = node.tag.as_str();
            let mut own = Inside::default();
            if let Some(found) = inside.get_mut(i) {
                if node.tag.is_empty() {
                    found.text = !crate::html::collapse(&node.text).is_empty();
                } else if matches!(tag, "script" | "style") {
                    found.text = false;
                }
                own = *found;
            }
            let has = |a: &str| dom.attr(i, a).is_some_and(|v| !v.trim().is_empty());
            let image = matches!(tag, "img" | "area") || (tag == "input" && dom.attr(i, "type") == Some("image"));
            let named = (image && has("alt")) || (tag == "svg" && (has("aria-label") || own.title));
            if let Some(parent) = inside.get_mut(node.parent) {
                parent.text |= own.text;
                parent.title |= tag == "title" || own.title;
                parent.alt |= named || own.alt;
            }
        }
        Page { dom, ids, first, inside }
    }

    fn attr(&self, n: usize, a: &str) -> Option<&str> {
        self.dom.attr(n, a)
    }

    /// A selector that finds only `n`: from the nearest element with an id of its own on.
    fn place(&self, n: usize) -> String {
        let mut steps = Vec::new();
        for e in std::iter::once(n).chain(self.dom.ancestors(n)) {
            let plain = |id: &&str| id.starts_with(|c: char| c.is_ascii_alphabetic()) && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
            if let Some(id) = self.attr(e, "id").filter(plain).filter(|id| self.ids.get(id) == Some(&1)) {
                steps.push(format!("#{id}"));
                break;
            }
            let tag = &self.dom.node(e).tag;
            let same: Vec<usize> = self.dom.node(self.dom.node(e).parent).children.iter().copied().filter(|&s| self.dom.node(s).tag == *tag).collect();
            steps.push(match same.iter().position(|&s| s == e) {
                Some(at) if same.len() > 1 => format!("{tag}:nth-of-type({})", at + 1),
                _ => tag.clone(),
            });
        }
        steps.reverse();
        steps.join(" > ")
    }

    fn has_text_attr(&self, n: usize, a: &str) -> bool {
        self.attr(n, a).is_some_and(|v| !v.trim().is_empty())
    }

    fn inside(&self, n: usize) -> Inside {
        self.inside.get(n).copied().unwrap_or_default()
    }

    fn labelledby(&self, n: usize) -> bool {
        self.attr(n, "aria-labelledby").is_some_and(|v| v.split_whitespace().any(|id| self.first.get(id).is_some_and(|&e| self.inside(e).text)))
    }

    /// Whether `n` has a name from ARIA, its title, its text or the alt text of images inside.
    fn named(&self, n: usize) -> bool {
        self.has_text_attr(n, "aria-label") || self.labelledby(n) || self.inside(n).text || self.has_text_attr(n, "title") || self.inside(n).alt
    }

    fn role(&self, n: usize) -> Option<&str> {
        self.attr(n, "role").and_then(|r| r.split_whitespace().next())
    }

    fn hidden_from_all(&self, n: usize) -> bool {
        self.dom.attr(n, "aria-hidden") == Some("true") || self.dom.ancestors(n).any(|a| self.dom.attr(a, "aria-hidden") == Some("true"))
    }

    fn landmark(&self, n: usize) -> Option<&'static str> {
        let tag = self.dom.node(n).tag.as_str();
        let in_section = || self.dom.ancestors(n).any(|a| matches!(self.dom.node(a).tag.as_str(), "article" | "aside" | "main" | "nav" | "section"));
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
        let wrapping = self.dom.ancestors(n).filter(|&a| self.dom.node(a).tag == "label" && self.dom.attr(a, "for").is_none()).count();
        by_for + wrapping
    }

    fn focusable(&self, n: usize) -> bool {
        let t = self.dom.node(n).tag.as_str();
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
        let t = self.dom.node(n).tag.as_str();
        matches!(t, "button" | "select" | "textarea" | "details" | "embed" | "iframe")
            || (t == "a" && self.attr(n, "href").is_some())
            || (t == "input" && self.attr(n, "type") != Some("hidden"))
            || matches!(self.role(n), Some("button" | "link" | "checkbox" | "menuitem" | "tab" | "switch" | "radio" | "textbox" | "combobox"))
    }
}

/// What the rules found on one page.
#[derive(Clone, Debug, Default)]
pub struct Checked {
    pub violations: Violations,
    /// The rules the page has something for and keeps to.
    pub passed: Vec<u16>,
}

/// The most elements of a page listed for a rule.
pub const MOST_PLACES: usize = 100;

/// Runs every rule on the page.
pub fn check(dom: &Dom) -> Checked {
    static ABOUT: LazyLock<Vec<Option<Selector>>> = LazyLock::new(|| RULES.iter().map(|r| Selector::parse(r.about)).collect());
    let p = Page::new(dom);
    let mut out = Checked::default();
    for (i, rule) in RULES.iter().enumerate() {
        let found = run(&p, rule.id);
        let i = i as u16;
        if !found.is_empty() {
            out.violations.push((i, found.len() as u32));
        } else if applies(&p, rule, ABOUT.get(usize::from(i)).and_then(Option::as_ref)) {
            out.passed.push(i);
        }
    }
    out
}

/// What `rule` found on a page; `None` when it wasn't asked there.
fn outcome(r: &PageRecord, i: u16) -> Option<Outcome> {
    let a = &r.audit;
    let spec = RULES.get(usize::from(i));
    if a.a11y.iter().any(|(at, _)| *at == i) {
        return spec.map(|rule| rule.broken);
    }
    if a.a11y_passed.contains(&i) {
        return Some(Outcome::Pass);
    }
    // No page passes nothing: it is no page, or from a crawl that didn't keep what passed. Two rules
    // need a rendered page.
    (!a.a11y_passed.is_empty() && !spec.is_some_and(|rule| RENDERED.contains(&rule.id))).then_some(Outcome::NotApplicable)
}

/// The rules only a rendered page can answer.
const RENDERED: [&str; 2] = ["color-contrast", "target-size"];

/// Rules, by index into [`RULES`], under what they found.
pub type ByOutcome = Vec<(Outcome, Vec<u16>)>;

/// The rules by what they found on any of these pages, the hardest to use a page without first.
pub fn outcomes<'a>(pages: impl IntoIterator<Item = &'a PageRecord>) -> ByOutcome {
    let mut found: BTreeMap<Outcome, BTreeSet<u16>> = BTreeMap::new();
    for r in pages.into_iter().filter(|r| !r.audit.a11y.is_empty() || !r.audit.a11y_passed.is_empty()) {
        for i in 0..RULES.len() as u16 {
            if let Some(o) = outcome(r, i) {
                found.entry(o).or_default().insert(i);
            }
        }
    }
    let sorted = |rules: BTreeSet<u16>| {
        let mut rules: Vec<u16> = rules.into_iter().collect();
        rules.sort_by_key(|&i| RULES.get(usize::from(i)).map(|rule| (std::cmp::Reverse(rule.impact), rule.level, rule.label)));
        rules
    };
    found.into_iter().map(|(o, rules)| (o, sorted(rules))).collect()
}

/// An element a rule names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub address: String,
    /// `None` for a page as a whole, or for the elements that aren't listed.
    pub selector: Option<String>,
    /// How many elements of the page aren't listed.
    pub more: u32,
}

/// Where `rule` found `what` on these pages, at most `most` places. The kept HTML is read for it.
pub fn places<'a>(pages: impl IntoIterator<Item = &'a PageRecord>, what: Outcome, rule: u16, most: usize) -> Vec<Place> {
    let mut out = Vec::new();
    for r in pages.into_iter().filter(|r| outcome(r, rule) == Some(what)) {
        if out.len() >= most {
            break;
        }
        let place = |selector: Option<String>, more: u32| Place { address: r.address.clone(), selector, more };
        let count = r.audit.a11y.iter().find(|(at, _)| *at == rule).map_or(0, |(_, n)| *n);
        let found = match RULES.get(usize::from(rule)) {
            Some(spec) if count > 0 => on_page(r, spec.id),
            _ => Vec::new(),
        };
        let more = count.saturating_sub(found.len() as u32);
        out.extend(found.into_iter().map(|s| place(Some(s), 0)));
        if more > 0 || count == 0 {
            out.push(place(None, more));
        }
    }
    out.truncate(most);
    out
}

fn on_page(r: &PageRecord, id: &str) -> Vec<String> {
    match (id, r.js.as_deref(), r.html()) {
        ("color-contrast", js, _) => js.map(|j| j.contrast_places.clone()).unwrap_or_default(),
        ("target-size", js, _) => js.map(|j| j.small_target_places.clone()).unwrap_or_default(),
        (_, _, Some(html)) => {
            let dom = Dom::parse(html);
            let p = Page::new(&dom);
            run(&p, id).into_iter().take(MOST_PLACES).map(|n| p.place(n)).collect()
        }
        _ => Vec::new(),
    }
}

/// Whether the page has anything `rule` is about.
fn applies(p: &Page, rule: &Rule, about: Option<&Selector>) -> bool {
    match rule.id {
        "aria-allowed-attr" | "aria-valid-attr" => p.dom.elements().any(|n| p.dom.node(n).attrs.iter().any(|(k, _)| k.starts_with("aria-"))),
        "label" | "form-field-multiple-labels" => form_fields(p).next().is_some(),
        _ => about.is_some_and(|s| p.dom.has(s)),
    }
}

fn pick(it: impl Iterator<Item = usize>, mut fails: impl FnMut(usize) -> bool) -> Vec<usize> {
    it.filter(|&n| fails(n)).collect()
}

/// The elements whose `value`, apart from its case, another one has too.
fn shared<'a>(it: impl Iterator<Item = usize>, value: impl Fn(usize) -> Option<&'a str>) -> Vec<usize> {
    let values: Vec<(usize, String)> = it.filter_map(|n| Some((n, value(n)?.trim().to_lowercase()))).filter(|(_, v)| !v.is_empty()).collect();
    let mut seen: HashMap<&str, u32> = HashMap::new();
    for (_, v) in &values {
        *seen.entry(v).or_default() += 1;
    }
    values.iter().filter(|(_, v)| seen.get(v.as_str()).copied().unwrap_or(0) > 1).map(|(n, _)| *n).collect()
}

fn lang_ok(v: &str) -> bool {
    let primary = v.trim().split(['-', '_']).next().unwrap_or("");
    match primary.len() {
        2 => crate::codes::valid_hreflang(primary),
        3 => primary.chars().all(|c| c.is_ascii_alphabetic()),
        _ => false,
    }
}

fn run(p: &Page, id: &str) -> Vec<usize> {
    let d = p.dom;
    let els = || d.elements();
    let tag = |n: usize| d.node(n).tag.as_str();
    let html = d.by_tag("html").next();
    // What is wrong with the page as a whole is at its root.
    let page = |wrong: bool| if wrong { vec![html.or_else(|| els().next()).unwrap_or(0)] } else { Vec::new() };
    if let Some((_, roles)) = NAMED_ROLES.iter().find(|(r, _)| *r == id) {
        return pick(els(), |n| p.role(n).is_some_and(|r| roles.contains(&r)) && tag(n) != "button" && tag(n) != "a" && !p.named(n));
    }
    match id {
        "area-alt" => pick(d.by_tag("area"), |n| p.attr(n, "href").is_some() && !p.has_text_attr(n, "alt") && !p.has_text_attr(n, "aria-label")),
        "aria-allowed-attr" | "aria-valid-attr" => {
            pick(els(), |n| d.node(n).attrs.iter().any(|(k, _)| k.strip_prefix("aria-").is_some_and(|a| !ARIA_ATTRS.split(' ').any(|x| x == a))))
        }
        "aria-deprecated-role" => pick(els(), |n| matches!(p.role(n), Some("directory" | "doc-biblioentry" | "doc-endnote"))),
        "aria-hidden-body" => pick(d.by_tag("body"), |n| p.attr(n, "aria-hidden") == Some("true")),
        // `inert` takes a subtree out of focus, so an inert hidden menu passes.
        "aria-hidden-focus" => pick(els(), |n| {
            p.attr(n, "aria-hidden") == Some("true")
                && p.attr(n, "inert").is_none()
                && !d.ancestors(n).any(|a| d.attr(a, "inert").is_some())
                && d.descendants(n).into_iter().any(|x| d.is_element(x) && p.focusable(x) && !d.ancestors(x).any(|a| d.attr(a, "inert").is_some()))
        }),
        "aria-required-attr" => pick(els(), |n| {
            p.role(n).and_then(|r| REQUIRED_ATTRS.iter().find(|(x, _)| *x == r)).is_some_and(|(r, need)| {
                // Native elements carry the state themselves.
                let native = matches!((*r, tag(n)), ("checkbox" | "radio" | "switch", "input") | ("heading", "h1" | "h2" | "h3" | "h4" | "h5" | "h6"));
                !native && need.iter().any(|a| p.attr(n, a).is_none())
            })
        }),
        "aria-roles" => {
            pick(els(), |n| p.attr(n, "role").is_some_and(|r| !r.trim().is_empty() && !r.split_whitespace().any(|x| VALID_ROLES.split(' ').any(|v| v == x))))
        }
        "blink" => d.by_tag("blink").collect(),
        "marquee" => d.by_tag("marquee").collect(),
        "button-name" => pick(d.by_tag("button"), |n| !p.named(n) && !p.has_text_attr(n, "value")),
        "bypass" => {
            let main = els().any(|n| p.landmark(n) == Some("main"));
            let headings = els().any(|n| matches!(tag(n), "h1" | "h2" | "h3" | "h4" | "h5" | "h6"));
            let skip = d.by_tag("a").any(|n| p.attr(n, "href").is_some_and(|h| h.starts_with('#') && h.len() > 1));
            page(!(main || headings || skip) && d.by_tag("a").next().is_some())
        }
        "definition-list" => pick(d.by_tag("dl"), |n| {
            d.node(n).children.iter().any(|&c| {
                (d.is_element(c) && !matches!(tag(c), "dt" | "dd" | "div" | "script" | "template")) || (!d.is_element(c) && !d.node(c).text.trim().is_empty())
            })
        }),
        "dlitem" => pick(els().filter(|&n| matches!(tag(n), "dt" | "dd")), |n| {
            let par = d.node(n).parent;
            let ok = tag(par) == "dl" || (tag(par) == "div" && tag(d.node(par).parent) == "dl");
            !ok
        }),
        "document-title" => page(!d.by_tag("title").any(|n| !d.text_of(n).is_empty())),
        "duplicate-id-aria" => {
            let referenced: HashSet<&str> = els()
                .flat_map(|n| ["aria-labelledby", "aria-describedby", "for"].into_iter().filter_map(move |a| d.attr(n, a)).flat_map(str::split_whitespace))
                .collect();
            // The first element of each shared id stands for them.
            let mut first: HashSet<&str> = HashSet::new();
            pick(els(), |n| d.attr(n, "id").is_some_and(|id| referenced.contains(id) && p.ids.get(id).is_some_and(|&c| c > 1) && first.insert(id)))
        }
        "form-field-multiple-labels" => pick(form_fields(p), |n| p.label_count(n) > 1),
        "frame-title" => pick(els().filter(|&n| matches!(tag(n), "iframe" | "frame")), |n| {
            !p.has_text_attr(n, "title") && !p.has_text_attr(n, "aria-label") && !p.hidden_from_all(n)
        }),
        "frame-title-unique" => shared(els().filter(|&n| matches!(tag(n), "iframe" | "frame")), |n| p.attr(n, "title")),
        "html-has-lang" => page(html.is_some_and(|h| !p.has_text_attr(h, "lang") && !p.has_text_attr(h, "xml:lang"))),
        "html-lang-valid" => page(html.and_then(|h| p.attr(h, "lang")).is_some_and(|l| !l.trim().is_empty() && !lang_ok(l))),
        "html-xml-lang-mismatch" => page(html.is_some_and(|h| match (p.attr(h, "lang"), p.attr(h, "xml:lang")) {
            (Some(a), Some(b)) => lang_ok(a) && lang_ok(b) && !a.split('-').next().unwrap_or("").eq_ignore_ascii_case(b.split('-').next().unwrap_or("")),
            _ => false,
        })),
        "valid-lang" => pick(els().filter(|&n| tag(n) != "html"), |n| p.attr(n, "lang").is_some_and(|l| !l.trim().is_empty() && !lang_ok(l))),
        "image-alt" => pick(d.by_tag("img"), |n| {
            p.attr(n, "alt").is_none()
                && !matches!(p.role(n), Some("presentation" | "none"))
                && !p.has_text_attr(n, "aria-label")
                && !p.labelledby(n)
                && !p.has_text_attr(n, "title")
                && !p.hidden_from_all(n)
        }),
        "input-button-name" => pick(d.by_tag("input"), |n| {
            matches!(p.attr(n, "type").map(str::to_ascii_lowercase).as_deref(), Some("button"))
                && !p.has_text_attr(n, "value")
                && !p.has_text_attr(n, "aria-label")
                && !p.labelledby(n)
                && !p.has_text_attr(n, "title")
        }),
        "input-image-alt" => pick(d.by_tag("input"), |n| {
            p.attr(n, "type").is_some_and(|t| t.eq_ignore_ascii_case("image"))
                && !p.has_text_attr(n, "alt")
                && !p.has_text_attr(n, "aria-label")
                && !p.labelledby(n)
        }),
        "label" => pick(form_fields(p), |n| {
            p.label_count(n) == 0
                && !p.has_text_attr(n, "aria-label")
                && !p.labelledby(n)
                && !p.has_text_attr(n, "title")
                && !p.has_text_attr(n, "placeholder")
                && tag(n) != "select"
                && !p.hidden_from_all(n)
        }),
        "select-name" => {
            pick(d.by_tag("select"), |n| p.label_count(n) == 0 && !p.has_text_attr(n, "aria-label") && !p.labelledby(n) && !p.has_text_attr(n, "title"))
        }
        "link-name" => pick(d.by_tag("a"), |n| p.attr(n, "href").is_some() && !p.named(n) && !p.hidden_from_all(n) && p.role(n).is_none_or(|r| r == "link")),
        "list" => pick(els().filter(|&n| matches!(tag(n), "ul" | "ol") && p.role(n).is_none()), |n| {
            d.node(n)
                .children
                .iter()
                .any(|&c| (d.is_element(c) && !matches!(tag(c), "li" | "script" | "template")) || (!d.is_element(c) && !d.node(c).text.trim().is_empty()))
        }),
        "listitem" => pick(d.by_tag("li"), |n| {
            let par = d.node(n).parent;
            !matches!(tag(par), "ul" | "ol" | "menu") && !matches!(p.role(par), Some("list"))
        }),
        "meta-refresh" | "meta-refresh-no-exceptions" => pick(d.by_tag("meta"), |n| {
            p.attr(n, "http-equiv").is_some_and(|h| h.eq_ignore_ascii_case("refresh"))
                && p.attr(n, "content")
                    .and_then(|c| c.split([';', ',']).next()?.trim().parse::<f64>().ok())
                    .is_some_and(|delay| if id == "meta-refresh" { delay > 0.0 && delay <= 72000.0 } else { delay > 0.0 })
        }),
        "meta-viewport" | "meta-viewport-large" => pick(d.by_tag("meta"), |n| {
            p.attr(n, "name").is_some_and(|v| v.eq_ignore_ascii_case("viewport"))
                && p.attr(n, "content").is_some_and(|c| {
                    let c = c.to_ascii_lowercase().replace(' ', "");
                    let prop = |k: &str| c.split([',', ';']).find_map(|kv| kv.strip_prefix(&format!("{k}=")).map(str::to_string));
                    let no_zoom = prop("user-scalable").is_some_and(|v| v == "no" || v == "0");
                    let max = prop("maximum-scale").and_then(|v| v.parse::<f64>().ok());
                    if id == "meta-viewport" { no_zoom || max.is_some_and(|m| m < 2.0) } else { no_zoom || max.is_some_and(|m| m < 5.0) }
                })
        }),
        "nested-interactive" => pick(els().filter(|&n| matches!(tag(n), "a" | "button") || matches!(p.role(n), Some("button" | "link"))), |n| {
            d.descendants(n).into_iter().any(|x| d.is_element(x) && p.interactive(x))
        }),
        "no-autoplay-audio" => {
            pick(els().filter(|&n| matches!(tag(n), "audio" | "video")), |n| p.attr(n, "autoplay").is_some() && p.attr(n, "muted").is_none())
        }
        "object-alt" => pick(d.by_tag("object"), |n| !p.named(n)),
        "role-img-alt" => pick(els().filter(|&n| tag(n) != "img" && tag(n) != "svg" && p.role(n) == Some("img")), |n| {
            !p.has_text_attr(n, "aria-label") && !p.labelledby(n) && !p.has_text_attr(n, "title")
        }),
        "svg-img-alt" => pick(d.by_tag("svg").filter(|&n| matches!(p.role(n), Some("img" | "graphics-document" | "graphics-symbol"))), |n| {
            !p.has_text_attr(n, "aria-label") && !p.labelledby(n) && !d.descendants(n).into_iter().any(|x| tag(x) == "title" && !d.text_of(x).is_empty())
        }),
        "server-side-image-map" => pick(d.by_tag("img"), |n| p.attr(n, "ismap").is_some()),
        "summary-name" => pick(d.by_tag("summary"), |n| !p.named(n)),
        "td-headers-attr" => pick(d.by_tag("td"), |n| {
            p.attr(n, "headers").is_some_and(|h| {
                let table = d.ancestors(n).find(|&a| tag(a) == "table");
                h.split_whitespace().any(|id| table.is_none_or(|t| !d.descendants(t).into_iter().any(|x| d.attr(x, "id") == Some(id))))
            })
        }),
        "video-caption" => pick(d.by_tag("video"), |n| {
            !d.descendants(n).into_iter().any(|x| tag(x) == "track" && p.attr(x, "kind").is_some_and(|k| k.eq_ignore_ascii_case("captions")))
        }),
        "autocomplete-valid" => pick(els().filter(|&n| matches!(tag(n), "input" | "select" | "textarea")), |n| {
            p.attr(n, "autocomplete").is_some_and(|v| {
                let v = v.trim().to_ascii_lowercase();
                !v.is_empty() && !v.split_whitespace().all(|t| t.starts_with("section-") || AUTOCOMPLETE.split(' ').any(|a| a == t))
            })
        }),
        "avoid-inline-spacing" => pick(els(), |n| {
            p.attr(n, "style").is_some_and(|s| {
                let s = s.to_ascii_lowercase().replace(' ', "");
                ["line-height", "letter-spacing", "word-spacing"]
                    .iter()
                    .any(|prop| s.split(';').any(|decl| decl.starts_with(&format!("{prop}:")) && decl.ends_with("!important")))
            })
        }),
        "accesskeys" => shared(els(), |n| p.attr(n, "accesskey")),
        "empty-heading" => pick(els().filter(|&n| matches!(tag(n), "h1" | "h2" | "h3" | "h4" | "h5" | "h6") || p.role(n) == Some("heading")), |n| {
            !p.named(n) && !p.hidden_from_all(n)
        }),
        "empty-table-header" => pick(d.by_tag("th"), |n| !p.named(n)),
        "heading-order" => {
            let levels: Vec<(usize, u8)> =
                els().filter_map(|n| tag(n).strip_prefix('h').and_then(|l| l.parse().ok()).filter(|l| (1..=6).contains(l)).map(|l| (n, l))).collect();
            levels
                .windows(2)
                .filter_map(|pair| match pair {
                    [(_, lower), (n, higher)] if *higher > *lower + 1 => Some(*n),
                    _ => None,
                })
                .collect()
        }
        "image-redundant-alt" => pick(d.by_tag("img"), |n| {
            p.attr(n, "alt").map(|a| a.trim().to_lowercase()).filter(|a| !a.is_empty()).is_some_and(|alt| {
                d.ancestors(n).find(|&a| matches!(tag(a), "a" | "button" | "figure" | "p" | "li")).is_some_and(|a| {
                    let around = d.text_of(a).to_lowercase();
                    !around.is_empty() && around == alt
                })
            })
        }),
        "landmark-banner-is-top-level" | "landmark-contentinfo-is-top-level" | "landmark-main-is-top-level" | "landmark-complementary-is-top-level" => {
            let kind = match id {
                "landmark-banner-is-top-level" => "banner",
                "landmark-contentinfo-is-top-level" => "contentinfo",
                "landmark-main-is-top-level" => "main",
                _ => "complementary",
            };
            pick(els().filter(|&n| p.landmark(n) == Some(kind)), |n| d.ancestors(n).any(|a| p.landmark(a).is_some()))
        }
        "landmark-no-duplicate-banner" | "landmark-no-duplicate-contentinfo" | "landmark-no-duplicate-main" => {
            let kind = id.rsplit('-').next().unwrap_or("");
            let mut found = els().filter(|&n| p.landmark(n) == Some(kind));
            let first = found.next();
            first.filter(|_| found.next().is_some()).into_iter().collect()
        }
        "landmark-one-main" => page(!els().any(|n| p.landmark(n) == Some("main"))),
        "page-has-heading-one" => page(!els().any(|n| tag(n) == "h1" || (p.role(n) == Some("heading") && p.attr(n, "aria-level") == Some("1")))),
        "scope-attr-valid" => pick(els(), |n| {
            p.attr(n, "scope").is_some_and(|s| tag(n) != "th" || !matches!(s.trim().to_ascii_lowercase().as_str(), "row" | "col" | "rowgroup" | "colgroup"))
        }),
        "skip-link" => pick(d.by_tag("a"), |n| {
            p.attr(n, "href").and_then(|h| h.strip_prefix('#')).is_some_and(|frag| {
                !frag.is_empty()
                    && !frag.starts_with('!')
                    && !frag.starts_with('/')
                    && frag != "top"
                    && !p.ids.contains_key(frag)
                    && !d.by_tag("a").any(|a| d.attr(a, "name") == Some(frag))
                    && d.text_of(n).to_lowercase().contains("skip")
            })
        }),
        "tabindex" => pick(els(), |n| p.attr(n, "tabindex").and_then(|v| v.trim().parse::<i32>().ok()).is_some_and(|t| t > 0)),
        "table-duplicate-name" => pick(d.by_tag("table"), |n| {
            let caption = d.descendants(n).into_iter().find(|&x| tag(x) == "caption").map(|c| d.text_of(c).to_lowercase());
            match (p.attr(n, "summary").map(|s| s.trim().to_lowercase()), caption) {
                (Some(s), Some(c)) => !s.is_empty() && s == c,
                _ => false,
            }
        }),
        _ => Vec::new(),
    }
}

/// Form fields that need a label: inputs other than hidden, buttons and images; textareas; selects.
fn form_fields<'a>(p: &'a Page<'a>) -> impl Iterator<Item = usize> + 'a {
    p.dom.elements().filter(move |&n| match p.dom.node(n).tag.as_str() {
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
        check(&Dom::parse(html)).violations.into_iter().map(|(i, _)| RULES[i as usize].id).collect()
    }

    #[test]
    fn a_name_comes_from_the_labelling_element_its_text_or_its_alt_text() {
        let dom = Dom::parse(
            "<span id=a>Name</span><button aria-labelledby=\"x a\"></button><span id=b></span><button aria-labelledby=b></button>\
             <div><img src=x alt=Logo></div><div></div>",
        );
        let p = Page::new(&dom);
        let named: Vec<bool> = dom.by_tag("button").chain(dom.by_tag("div")).map(|n| p.named(n)).collect();
        assert_eq!(named, [true, false, true, false]);
    }

    #[test]
    fn deeply_nested_unnamed_links_are_all_found_unnamed() {
        // Unclosed links nest, so each link's subtree is the rest of the page. None has a name.
        let dom = Dom::parse(&format!("<html><body>{}</body></html>", "<a href=/x>".repeat(20_000)));
        let p = Page::new(&dom);
        assert_eq!(dom.by_tag("a").filter(|&n| !p.named(n)).count(), 20_000);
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

    #[test]
    fn each_place_is_a_selector_for_the_one_element_the_rule_names() {
        let html = "<html><head><title>t</title></head><body><main id=m><h1>T</h1><p><img src=a></p><p><img src=b alt=b><img src=c></p></main>\
                    <img src=d><div id=x></div><div id=x><img src=e></div></body></html>";
        let mut r = PageRecord::new("https://a.test/".into(), true, 0);
        let found = check(&Dom::parse(html));
        (r.audit.a11y, r.audit.a11y_passed, r.source) = (found.violations, found.passed, Some(html.into()));
        let rule = |id: &str| rule_index(id).expect("a rule") as u16;
        let places = places([&r], Outcome::Fail, rule("image-alt"), 10);
        let selectors: Vec<&str> = places.iter().filter_map(|p| p.selector.as_deref()).collect();
        assert_eq!(
            selectors,
            ["#m > p:nth-of-type(1) > img", "#m > p:nth-of-type(2) > img:nth-of-type(2)", "html > body > img", "html > body > div:nth-of-type(2) > img"]
        );
        let dom = Dom::parse(html);
        assert!(selectors.iter().all(|s| dom.select(s).is_some_and(|f| f.len() == 1)));

        let of = |id: &str| outcomes([&r]).into_iter().find(|(_, rules)| rules.contains(&rule(id))).map(|(o, _)| o);
        assert_eq!((of("image-alt"), of("document-title"), of("video-caption")), (Some(Outcome::Fail), Some(Outcome::Pass), Some(Outcome::NotApplicable)));
        assert_eq!(of("color-contrast"), None, "only a rendered page can tell");
        r.source = None;
        let unkept = super::places([&r], Outcome::Fail, rule("image-alt"), 10);
        assert_eq!((unkept.len(), unkept[0].more), (1, 4), "without the HTML only the count is known");
    }

    #[test]
    fn lang_accepts_three_letter_primary_subtags() {
        let flagged = |html: &str| failing(html).iter().any(|id| matches!(*id, "html-lang-valid" | "valid-lang"));
        assert!(!flagged("<html lang=fil><body></body></html>"));
        assert!(!flagged("<html lang=yue-HK><body></body></html>"));
        assert!(!flagged("<html lang=en><body><span lang=haw>x</span></body></html>"));
        assert!(flagged("<html lang=english><body></body></html>"));
        assert!(flagged("<html lang=zz><body></body></html>"));
    }
}
