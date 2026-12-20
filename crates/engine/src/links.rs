//! The link tables of the lower window (inlinks, outlinks, images, resources) for one or more
//! URLs, shared by the window and the CSV export.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

use crawlcraft_core::crosspage::{anchor_phrases, is_non_descriptive, link_text};
use crawlcraft_core::extraction::Item;
use crawlcraft_core::html::ScannedLink;
use crawlcraft_core::{LinkKind, LinkOrigin, LinkRecord, urls};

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
                LinkKind::RelNext,
                LinkKind::RelPrev,
                LinkKind::Hreflang,
                LinkKind::Amp,
                LinkKind::MobileAlternate,
                LinkKind::Iframe,
            ],
            LinkTable::Images => &[LinkKind::Image],
            LinkTable::Resources => &[LinkKind::Css, LinkKind::Font, LinkKind::JavaScript, LinkKind::Video, LinkKind::Audio, LinkKind::Swf],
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

impl LinkRow {
    pub(crate) fn new(d: &CrawlData, l: &LinkRecord) -> LinkRow {
        let target = d.get(&l.to);
        LinkRow {
            link: l.clone(),
            status_code: target.map(|t| t.status_code.to_string()).unwrap_or_default(),
            status: target.map(|t| t.status.clone()).unwrap_or_default(),
            size: target.filter(|t| t.has(Item::PageSize)).map(|t| t.size_bytes.to_string()).unwrap_or_default(),
            transferred: target.and_then(|t| t.transferred_bytes).map(|n| n.to_string()).unwrap_or_default(),
        }
    }

    /// The text in column `col` of [`LINK_HEADERS`], in English.
    pub fn cell(&self, col: usize) -> &str {
        self.named(LINK_HEADERS.get(col).copied().unwrap_or_default())
    }

    /// The text in the column of [`LINK_HEADERS`] called `name`.
    pub(crate) fn named(&self, name: &str) -> &str {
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
            _ => "",
        }
    }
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

/// The other ends of the links `table` lists for `url`, once each.
pub fn linked(d: &CrawlData, table: LinkTable, url: &str) -> HashSet<String> {
    chosen(d, table, &[url.to_string()], &LinkView::default()).into_iter().map(|l| table.ends(l).1.to_string()).collect()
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
    let rows = rows(d, table, urls, view, usize::MAX).iter().map(|r| (0..LINK_HEADERS.len()).map(|c| r.cell(c).to_string()).collect()).collect();
    Table { rows, ..Table::new(&LINK_HEADERS) }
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
}
