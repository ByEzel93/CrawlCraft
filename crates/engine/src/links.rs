//! The link tables of the lower window (inlinks, outlinks, images, resources) for one or more
//! URLs, shared by the window and the CSV export.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

use crawlcraft_core::crosspage::{anchor_phrases, is_non_descriptive, link_text};
use crawlcraft_core::extraction::Item;
use crawlcraft_core::html::{LinkKindSlot, ScannedLink};
use crawlcraft_core::page::{ContentKind, Resource, ShownSize};
use crawlcraft_core::{LinkKind, LinkOrigin, LinkRecord, PageRecord, urls};

use crate::render::MeasuredImage;
use crate::reports::Table;
use crate::session::CrawlData;

/// Which links of the selected URLs a table lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LinkTable {
    /// Links pointing to the URLs.
    Inlinks,
    /// Links on the URLs' pages (hyperlinks, canonicals, redirects, pagination, hreflang).
    Outlinks,
    /// Images on the pages.
    Images,
    /// Style sheets and scripts on the pages.
    Resources,
}

impl LinkTable {
    pub const ALL: [LinkTable; 4] = [LinkTable::Inlinks, LinkTable::Outlinks, LinkTable::Images, LinkTable::Resources];

    /// The id used by the CLI and in file names.
    pub fn id(self) -> &'static str {
        match self {
            LinkTable::Inlinks => "inlinks",
            LinkTable::Outlinks => "outlinks",
            LinkTable::Images => "images",
            LinkTable::Resources => "resources",
        }
    }

    pub fn from_id(id: &str) -> Option<LinkTable> {
        LinkTable::ALL.into_iter().find(|t| t.id() == id)
    }

    /// Its column names, in English.
    pub fn headers(self) -> &'static [&'static str] {
        if self == LinkTable::Images { &IMAGE_HEADERS } else { &LINK_HEADERS }
    }

    /// The kinds of link it lists; none named means every kind.
    pub fn kinds(self) -> &'static [LinkKind] {
        match self {
            LinkTable::Inlinks => &[],
            LinkTable::Outlinks => &[
                LinkKind::Hyperlink,
                LinkKind::Uncrawlable,
                LinkKind::Canonical,
                LinkKind::Redirect,
                LinkKind::MetaRefresh,
                LinkKind::HttpRefresh,
                LinkKind::ScriptRedirect,
                LinkKind::RelNext,
                LinkKind::RelPrev,
                LinkKind::Hreflang,
                LinkKind::Amp,
                LinkKind::MobileAlternate,
                LinkKind::Iframe,
            ],
            LinkTable::Images => &[LinkKind::Image],
            LinkTable::Resources => &[LinkKind::Css, LinkKind::Font, LinkKind::JavaScript, LinkKind::Video, LinkKind::Audio, LinkKind::Swf, LinkKind::Misc],
        }
    }

    /// The end of a link that is one of the chosen URLs, and the other one.
    fn ends(self, l: &LinkRecord) -> (&str, &str) {
        if self == LinkTable::Inlinks { (&l.to, &l.from) } else { (&l.from, &l.to) }
    }
}

/// The links that can be hidden from a table. One link can be in several groups.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LinkGroup {
    Internal,
    External,
    Follow,
    Nofollow,
    SelfReferencing,
}

impl LinkGroup {
    pub const ALL: [LinkGroup; 5] = [LinkGroup::Internal, LinkGroup::External, LinkGroup::Follow, LinkGroup::Nofollow, LinkGroup::SelfReferencing];

    pub fn label(self) -> &'static str {
        match self {
            LinkGroup::Internal => "Internal",
            LinkGroup::External => "External",
            LinkGroup::Follow => "Follow",
            LinkGroup::Nofollow => "Nofollow",
            LinkGroup::SelfReferencing => "Self Referencing",
        }
    }

    fn holds(self, d: &CrawlData, l: &LinkRecord) -> bool {
        match self {
            LinkGroup::Internal => is_internal(d, l),
            LinkGroup::External => !is_internal(d, l),
            LinkGroup::Follow => l.follow,
            LinkGroup::Nofollow => !l.follow,
            LinkGroup::SelfReferencing => l.from == l.to,
        }
    }
}

/// Whether a link leads to the crawled site.
pub(crate) fn is_internal(d: &CrawlData, l: &LinkRecord) -> bool {
    l.internal.unwrap_or_else(|| d.get(&l.to).is_some_and(|r| r.internal))
}

/// Which links of a table are shown, and how. The default is every link, one by one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct LinkView {
    pub kind: Option<LinkKind>,
    pub origin: Option<LinkOrigin>,
    /// The groups left out, in the order of [`LinkGroup::ALL`].
    pub hidden: [bool; LinkGroup::ALL.len()],
    /// Hyperlinks put together by their anchor text. Only for inlinks and outlinks.
    pub by_anchor: bool,
}

impl LinkView {
    fn shows(&self, d: &CrawlData, l: &LinkRecord) -> bool {
        self.kind.is_none_or(|k| k == l.kind)
            && self.origin.is_none_or(|o| o == l.origin)
            && !LinkGroup::ALL.iter().zip(self.hidden).any(|(g, off)| off && g.holds(d, l))
    }
}

/// One row of a link table.
#[derive(Clone, Debug)]
pub struct LinkRow {
    pub link: LinkRecord,
    /// The target's answer, empty when it wasn't crawled.
    pub status_code: String,
    pub status: String,
    pub size: String,
    pub transferred: String,
    /// For an image: the size of its file, by its attributes and as shown, and the bytes to save.
    pub sizes: [String; 4],
}

/// The column names of a link table, in English.
pub const LINK_HEADERS: [&str; 18] = [
    "Type",
    "From",
    "To",
    "Anchor Text",
    "Alt Text",
    "Title",
    "Follow",
    "Target",
    "Rel",
    "Status Code",
    "Status",
    "Link Crawlability",
    "Path Type",
    "Link Path",
    "Link Position",
    "Link Origin",
    "Size (Bytes)",
    "Transferred (Bytes)",
];

/// The column names of the table of images, in English.
pub const IMAGE_HEADERS: [&str; 14] = [
    "From",
    "To",
    "Alt Text",
    "Title",
    "Real Dimensions (WxH)",
    "Dimensions in Attributes (WxH)",
    "Display Dimensions (WxH)",
    "Potential Savings",
    "Path Type",
    "Link Path",
    "Link Position",
    "Link Origin",
    "Size (Bytes)",
    "Transferred (Bytes)",
];

impl LinkRow {
    pub(crate) fn new(d: &CrawlData, l: &LinkRecord) -> LinkRow {
        let target = d.get(&l.to);
        LinkRow {
            link: l.clone(),
            status_code: target.map(|t| t.status_code.to_string()).unwrap_or_default(),
            status: target.map(|t| t.status.clone()).unwrap_or_default(),
            size: target.filter(|t| t.has(Item::PageSize)).map(|t| t.size_bytes.to_string()).unwrap_or_default(),
            transferred: target.and_then(|t| t.transferred_bytes).map(|n| n.to_string()).unwrap_or_default(),
            sizes: if l.kind == LinkKind::Image { image_sizes(target, l) } else { Default::default() },
        }
    }

    /// The text in the column of [`LINK_HEADERS`] or [`IMAGE_HEADERS`] called `name`, in English.
    pub fn named(&self, name: &str) -> &str {
        let l = &self.link;
        match name {
            "Type" => l.type_label(),
            "From" => &l.from,
            "To" => &l.to,
            "Anchor Text" => &l.anchor,
            "Alt Text" => l.alt.as_deref().unwrap_or_default(),
            "Title" => &l.title,
            "Follow" if l.follow => "True",
            "Follow" => "False",
            "Target" => &l.target,
            "Rel" => &l.rel,
            "Status Code" => &self.status_code,
            "Status" => &self.status,
            "Link Crawlability" if l.crawlable() => "Crawlable",
            "Link Crawlability" => "Uncrawlable",
            "Path Type" => l.path_type.label(),
            "Link Path" => &l.path,
            "Link Position" => &l.position,
            "Link Origin" => l.origin.label(),
            "Size (Bytes)" => &self.size,
            "Transferred (Bytes)" => &self.transferred,
            "Real Dimensions (WxH)" => &self.sizes[0],
            "Dimensions in Attributes (WxH)" => &self.sizes[1],
            "Display Dimensions (WxH)" => &self.sizes[2],
            "Potential Savings" => &self.sizes[3],
            _ => "",
        }
    }
}

/// What [`LinkRow::sizes`] holds for the image link `l` to `target`.
fn image_sizes(target: Option<&PageRecord>, l: &LinkRecord) -> [String; 4] {
    let text = |size: Option<(u32, u32)>| size.map(|(w, h)| format!("{w}x{h}")).unwrap_or_default();
    let shown = l.shown.as_deref().copied().unwrap_or_default();
    let real = target.and_then(|t| t.image_size).or(shown.natural);
    let savings = target.and_then(|t| crawlcraft_core::image_size::savings(t, l));
    [text(real), text(shown.attributes), text(shown.display), savings.map(|n| n.to_string()).unwrap_or_default()]
}

/// The links `view` shows of `table` for each of `urls` in turn. Links of different URLs are put
/// together as they are, without dropping repeats.
fn chosen<'a>(d: &'a CrawlData, table: LinkTable, urls: &[String], view: &LinkView) -> Vec<&'a LinkRecord> {
    let order: HashMap<&str, usize> = urls.iter().enumerate().map(|(i, u)| (u.as_str(), i)).collect();
    let kinds = table.kinds();
    let mut found: Vec<(usize, &LinkRecord)> = d
        .links
        .iter()
        .filter_map(|l| Some((*order.get(table.ends(l).0)?, l)))
        .filter(|(_, l)| (kinds.is_empty() || kinds.contains(&l.kind)) && view.shows(d, l))
        // Uncrawlable links aren't inlinks (MECHANICS.md), so the Inlinks column leaves them out too.
        .filter(|(_, l)| table != LinkTable::Inlinks || l.kind != LinkKind::Uncrawlable)
        .collect();
    found.sort_by_key(|(i, _)| *i);
    found.into_iter().map(|(_, l)| l).collect()
}

/// The other ends of the links `table` lists, once each, by the one of `urls` they belong to. The links
/// are gone through once, however many URLs there are.
pub fn linked(d: &CrawlData, table: LinkTable, urls: &[String]) -> HashMap<String, HashSet<String>> {
    let mut found: HashMap<String, HashSet<String>> = HashMap::new();
    for (own, other) in chosen(d, table, urls, &LinkView::default()).into_iter().map(|l| table.ends(l)) {
        found.entry(own.to_string()).or_default().insert(other.to_string());
    }
    found
}

/// The rows of [`chosen`] links, at most `limit`.
pub fn rows(d: &CrawlData, table: LinkTable, urls: &[String], view: &LinkView, limit: usize) -> Vec<LinkRow> {
    chosen(d, table, urls, view).into_iter().take(limit).map(|l| LinkRow::new(d, l)).collect()
}

/// The hyperlinks of `table` whose [`link_text`] is `text`, at most `limit`.
pub fn with_anchor(d: &CrawlData, table: LinkTable, urls: &[String], view: &LinkView, text: &str, limit: usize) -> Vec<LinkRow> {
    chosen(d, table, urls, view).into_iter().filter(|l| is_hyperlink(l) && link_text(l) == text).take(limit).map(|l| LinkRow::new(d, l)).collect()
}

/// The hyperlinks with one anchor text.
#[derive(Clone, Debug, PartialEq)]
pub struct AnchorRow {
    /// The anchor text, or the image's alt text for a link without one.
    pub text: String,
    /// How many of the links hold an image with this alt text.
    pub with_alt: usize,
    pub links: usize,
    /// Share of all hyperlinks shown, in percent.
    pub share: f64,
    /// The pages at the links' other end, each counted once.
    pub unique: usize,
    pub follow: usize,
    pub non_descriptive: bool,
}

fn is_hyperlink(l: &LinkRecord) -> bool {
    matches!(l.kind, LinkKind::Hyperlink | LinkKind::Uncrawlable)
}

/// The hyperlinks of `table` by anchor text, the most used first.
pub fn anchors(d: &CrawlData, table: LinkTable, urls: &[String], view: &LinkView, phrases: &[String]) -> Vec<AnchorRow> {
    let phrases = anchor_phrases(phrases);
    let mut links = chosen(d, table, urls, view);
    links.retain(|l| is_hyperlink(l));
    let mut groups: HashMap<&str, Vec<&LinkRecord>> = HashMap::new();
    for l in &links {
        groups.entry(link_text(l)).or_default().push(l);
    }
    let mut out: Vec<AnchorRow> = groups
        .into_iter()
        .map(|(text, group)| AnchorRow {
            text: text.to_string(),
            with_alt: group.iter().filter(|l| l.alt.as_deref().is_some_and(|a| !a.is_empty() && a == text)).count(),
            links: group.len(),
            share: group.len() as f64 * 100.0 / links.len() as f64,
            unique: group.iter().map(|l| table.ends(l).1).collect::<HashSet<_>>().len(),
            follow: group.iter().filter(|l| l.follow).count(),
            non_descriptive: is_non_descriptive(text, &phrases),
        })
        .collect();
    out.sort_by(|a, b| b.links.cmp(&a.links).then_with(|| a.text.cmp(&b.text)));
    out
}

/// The column names of [`anchors`], in English.
pub fn anchor_headers(table: LinkTable) -> [&'static str; 8] {
    if table == LinkTable::Inlinks {
        ["Anchor Text", "Alt Text", "Inlinks", "% of Total", "Unique Inlinks", "Follow Inlinks", "Nofollow Inlinks", "Non-Descriptive"]
    } else {
        ["Anchor Text", "Alt Text", "Outlinks", "% of Total", "Unique Outlinks", "Follow Outlinks", "Nofollow Outlinks", "Non-Descriptive"]
    }
}

impl AnchorRow {
    /// The cells under [`anchor_headers`], in English.
    pub fn cells(&self) -> Vec<String> {
        vec![
            self.text.clone(),
            self.with_alt.to_string(),
            self.links.to_string(),
            format!("{:.2}", self.share),
            self.unique.to_string(),
            self.follow.to_string(),
            (self.links - self.follow).to_string(),
            if self.non_descriptive { "True" } else { "False" }.to_string(),
        ]
    }
}

/// What `view` shows of `table`, to write to a file.
pub fn table(d: &CrawlData, table: LinkTable, urls: &[String], view: &LinkView, phrases: &[String]) -> Table {
    if view.by_anchor && matches!(table, LinkTable::Inlinks | LinkTable::Outlinks) {
        let rows = anchors(d, table, urls, view, phrases).iter().map(AnchorRow::cells).collect();
        return Table { rows, ..Table::new(&anchor_headers(table)) };
    }
    listed(table, &rows(d, table, urls, view, usize::MAX))
}

/// `rows` as a file has them.
pub fn listed(table: LinkTable, rows: &[LinkRow]) -> Table {
    let rows = rows.iter().map(|r| table.headers().iter().map(|h| r.named(h).to_string()).collect()).collect();
    Table { rows, ..Table::new(table.headers()) }
}

/// Some pages' links in one of two crawls, and what its URLs are called when they are compared.
#[derive(Clone, Copy)]
pub struct Of<'a> {
    pub d: &'a CrawlData,
    pub urls: &'a [String],
    pub name: &'a dyn Fn(&str) -> String,
}

/// The links `view` shows of `table` for the pages of `here` that `there` doesn't have. A link counts
/// as the same when everything the pages say about it is, and one that is there twice, twice.
pub fn only_in(here: Of<'_>, there: Of<'_>, table: LinkTable, view: &LinkView, limit: usize) -> Vec<LinkRow> {
    let named = |of: Of<'_>, l: &LinkRecord| LinkRecord { from: (of.name)(&l.from), to: (of.name)(&l.to), ..l.clone() };
    let mut others: HashMap<LinkRecord, usize> = HashMap::new();
    for l in chosen(there.d, table, there.urls, view) {
        *others.entry(named(there, l)).or_default() += 1;
    }
    let alone = |l: &&LinkRecord| match others.get_mut(&named(here, l)) {
        Some(n) if *n > 0 => {
            *n -= 1;
            false
        }
        _ => true,
    };
    chosen(here.d, table, here.urls, view).into_iter().filter(alone).take(limit).map(|l| LinkRow::new(here.d, l)).collect()
}

/// Texts many links have in common, such as their path, each kept in memory once.
#[derive(Default)]
pub struct Texts(HashSet<Arc<str>>);

impl Texts {
    pub(crate) fn share(&mut self, l: &mut LinkRecord) {
        for text in [&mut l.position, &mut l.path, &mut l.title, &mut l.target, &mut l.rel] {
            match self.0.get(text) {
                Some(kept) => *text = kept.clone(),
                None => {
                    self.0.insert(text.clone());
                }
            }
        }
    }
}

/// Gives each image link the size its element has in the rendered page.
pub(crate) fn measure(links: &mut [ScannedLink], images: Vec<MeasuredImage>) {
    let mut found: HashMap<String, VecDeque<ShownSize>> = HashMap::new();
    for i in images {
        let size = ShownSize { display: Some(i.display), ..ShownSize::default() };
        for candidate in crawlcraft_core::html::srcset_urls(&i.srcset) {
            found.entry(candidate).or_default().push_back(size);
        }
        found.entry(i.src.trim().to_string()).or_default().push_back(ShownSize { natural: i.natural, ..size });
    }
    for l in links.iter_mut().filter(|l| l.kind.kind() == LinkKind::Image) {
        if let Some(size) = found.get_mut(l.href.trim()).and_then(VecDeque::pop_front) {
            let shown = l.shown.get_or_insert_default();
            (shown.display, shown.natural) = (size.display, size.natural);
        }
    }
}

/// Links to the files the browser loaded that aren't among the addresses `named` by the page, once
/// each. What a script asked for as data is left out, and where a named address redirects to.
pub(crate) fn dynamic(loaded: &[Resource], redirected: &HashSet<String>, named: &mut HashSet<String>) -> Vec<ScannedLink> {
    use ContentKind as K;
    let mut out = Vec::new();
    for r in loaded.iter().filter(|r| r.status_code != 0 && !redirected.contains(&r.url)) {
        let kind = match ContentKind::detect(&r.content_type, &r.url) {
            K::Font => LinkKind::Font,
            K::Image | K::Css | K::JavaScript | K::Media => LinkKind::Misc,
            _ => continue,
        };
        let Ok(url) = url::Url::parse(&r.url) else { continue };
        if named.insert(urls::key(&url)) {
            out.push(ScannedLink { href: r.url.clone(), kind: LinkKindSlot(Some(kind)), origin: LinkOrigin::Dynamic, ..ScannedLink::default() });
        }
    }
    out
}

/// Notes on each link whether the page has it as served, as rendered or both, pairing links of one
/// kind and address one to one. Those only in the served page are added.
pub(crate) fn compare(served: Vec<ScannedLink>, rendered: &mut Vec<ScannedLink>, base: &url::Url) {
    let key = |l: &ScannedLink| (l.kind.kind(), urls::resolve(base, &l.href).map_or_else(|| l.href.clone(), |u| u.to_string()));
    let mut left: HashMap<_, VecDeque<usize>> = HashMap::new();
    for (i, l) in served.iter().enumerate() {
        left.entry(key(l)).or_default().push_back(i);
    }
    let mut paired = HashSet::new();
    for l in rendered.iter_mut() {
        let twin = left.get_mut(&key(l)).and_then(VecDeque::pop_front);
        l.origin = if twin.is_some() { LinkOrigin::Both } else { LinkOrigin::Rendered };
        paired.extend(twin);
    }
    rendered.extend(served.into_iter().enumerate().filter(|(i, _)| !paired.contains(i)).map(|(_, l)| l));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn served_and_rendered_links_are_paired_one_to_one() {
        let link = |href: &str| ScannedLink { href: href.into(), ..ScannedLink::default() };
        let base = url::Url::parse("https://a.test/dir/").expect("url");
        let mut rendered = vec![link("/a"), link("/a"), link("/new")];
        compare(vec![link("https://a.test/a"), link("gone")], &mut rendered, &base);
        let got: Vec<(&str, LinkOrigin)> = rendered.iter().map(|l| (l.href.as_str(), l.origin)).collect();
        assert_eq!(got, [("/a", LinkOrigin::Both), ("/a", LinkOrigin::Rendered), ("/new", LinkOrigin::Rendered), ("gone", LinkOrigin::Html)]);
    }

    #[test]
    fn the_inlinks_tab_lists_no_uncrawlable_link() {
        let d = CrawlData {
            links: vec![
                LinkRecord::declared("https://a.com/", "https://a.com/x", LinkKind::Uncrawlable),
                LinkRecord::declared("https://a.com/", "https://a.com/x", LinkKind::Hyperlink),
            ]
            .into(),
            ..CrawlData::default()
        };
        let got = rows(&d, LinkTable::Inlinks, &["https://a.com/x".to_string()], &LinkView::default(), usize::MAX);
        assert_eq!(got.len(), 1, "only the crawlable link is an inlink");
        assert!(got.iter().all(|r| r.link.kind == LinkKind::Hyperlink));
    }

    #[test]
    fn image_links_get_the_size_of_their_own_element() {
        let image = |href: &str, srcset| ScannedLink { href: href.into(), srcset, kind: LinkKindSlot(Some(LinkKind::Image)), ..ScannedLink::default() };
        let mut links = vec![image("a.png", false), image("big.png", true), image("a.png", false), image("not-measured.png", false)];
        let measured = |src: &str, srcset: &str, side| MeasuredImage { src: src.into(), srcset: srcset.into(), display: (side, side), natural: None };
        measure(&mut links, vec![measured("a.png", "big.png 2x", 10), measured("a.png", "", 20)]);
        let shown: Vec<_> = links.iter().map(|l| l.shown.as_ref().and_then(|s| s.display)).collect();
        assert_eq!(shown, [Some((10, 10)), Some((10, 10)), Some((20, 20)), None]);
    }

    #[test]
    fn only_files_the_page_does_not_name_are_dynamically_loaded() {
        let file =
            |url: &str, status_code, content_type: &str| Resource { url: url.into(), status_code, content_type: content_type.into(), ..Resource::default() };
        let loaded = [
            file("https://a.test/named.png", 200, "image/png"),
            file("https://a.test/moved-to.png", 200, "image/png"),
            file("https://a.test/background.png", 200, "image/png"),
            file("https://a.test/f.woff2", 200, "font/woff2"),
            file("https://a.test/data", 200, "application/json"),
            file("https://a.test/refused.png", 0, ""),
        ];
        let mut named = HashSet::from(["https://a.test/named.png".to_string()]);
        let found = dynamic(&loaded, &HashSet::from(["https://a.test/moved-to.png".to_string()]), &mut named);
        let found: Vec<_> = found.iter().map(|l| (l.href.as_str(), l.kind.kind())).collect();
        assert_eq!(found, [("https://a.test/background.png", LinkKind::Misc), ("https://a.test/f.woff2", LinkKind::Font)]);
    }
}
