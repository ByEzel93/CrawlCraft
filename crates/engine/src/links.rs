//! The link tables of the lower window (inlinks, outlinks, images, resources) for one or more
//! URLs, shared by the window and the CSV export.

use std::io::Write;
use std::path::Path;

use crawlcraft_core::LinkKind;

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

    fn kinds(self) -> &'static [LinkKind] {
        match self {
            LinkTable::Inlinks => &[],
            LinkTable::Outlinks => &[
                LinkKind::Hyperlink,
                LinkKind::Uncrawlable,
                LinkKind::Canonical,
                LinkKind::Redirect,
                LinkKind::MetaRefresh,
                LinkKind::HttpRefresh,
                LinkKind::Pagination,
                LinkKind::Hreflang,
                LinkKind::Amp,
                LinkKind::MobileAlternate,
                LinkKind::Iframe,
            ],
            LinkTable::Images => &[LinkKind::Image],
            LinkTable::Resources => &[LinkKind::Css, LinkKind::Font, LinkKind::JavaScript, LinkKind::Video, LinkKind::Audio, LinkKind::Swf],
        }
    }

    fn picks(self, l: &crawlcraft_core::LinkRecord, url: &str) -> bool {
        let side = if self == LinkTable::Inlinks { &l.to } else { &l.from };
        side == url && (self.kinds().is_empty() || self.kinds().contains(&l.kind))
    }
}

/// One row of a link table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkRow {
    pub kind: LinkKind,
    pub from: String,
    pub to: String,
    pub anchor: String,
    pub alt: String,
    pub follow: bool,
    /// The target's status code, empty when it wasn't crawled.
    pub status: String,
    /// The page area the link is in, such as Navigation or Footer.
    pub position: std::sync::Arc<str>,
}

/// The column names of a link table, in English.
pub const LINK_HEADERS: [&str; 8] = ["Type", "From", "To", "Anchor Text", "Alt Text", "Follow", "Status Code", "Link Position"];

/// The rows of `table` for each of `urls` in turn, at most `limit` in all. Rows of different URLs
/// are put together as they are, without dropping repeats.
pub fn rows(d: &CrawlData, table: LinkTable, urls: &[String], limit: usize) -> Vec<LinkRow> {
    let mut out = Vec::new();
    for url in urls {
        for l in d.links.iter().filter(|l| table.picks(l, url)) {
            if out.len() >= limit {
                return out;
            }
            out.push(LinkRow {
                kind: l.kind,
                from: l.from.clone(),
                to: l.to.clone(),
                anchor: l.anchor.clone(),
                alt: l.alt.clone().unwrap_or_default(),
                follow: l.follow,
                status: d.get(&l.to).map(|t| t.status_code.to_string()).unwrap_or_default(),
                position: l.position.clone(),
            });
        }
    }
    out
}

/// Writes every row of `table` for `urls` to `path`; returns how many were written.
pub fn csv(d: &CrawlData, table: LinkTable, urls: &[String], path: &Path) -> std::io::Result<usize> {
    let list = rows(d, table, urls, usize::MAX);
    let mut f = std::io::BufWriter::new(std::fs::File::create(path)?);
    writeln!(f, "{}", LINK_HEADERS.join(","))?;
    for r in &list {
        let follow = if r.follow { "True" } else { "False" };
        let cells = [r.kind.label(), &r.from, &r.to, &r.anchor, &r.alt, follow, &r.status, &r.position];
        writeln!(f, "{}", cells.iter().map(|c| crate::export::field(c)).collect::<Vec<_>>().join(","))?;
    }
    f.flush()?;
    Ok(list.len())
}
