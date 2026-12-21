//! Checks that compare pages with each other: pagination sequences, hreflang return links, how
//! pages link to one another, and which URLs the XML sitemaps list. Computed once per data change
//! into one [`PageFlags`] per address.

use std::collections::{HashMap, HashSet};

use crate::page::{LinkKind, LinkRecord, PageRecord};

/// Anchor text the original treats as non-descriptive (`seo.spider.config.LinksFilterConfig`).
pub const NON_DESCRIPTIVE_ANCHORS: [&str; 13] =
    ["click here", "click this", "find out more", "go", "here", "learn more", "more", "over here", "read here", "read more", "right here", "start", "this"];

/// A sitemap file the crawl read.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct SitemapFile {
    pub entries: usize,
    pub bytes: u64,
}

/// What the XML sitemaps list.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct SitemapInfo {
    /// At least one sitemap was read.
    pub read: bool,
    /// URL → how many sitemaps list it.
    pub listed: HashMap<String, u32>,
    /// URL → the sitemaps that list it; empty in crawls saved before this was kept.
    #[serde(default)]
    pub found_in: HashMap<String, Vec<std::sync::Arc<str>>>,
    pub files: HashMap<String, SitemapFile>,
    /// URL → the language versions its entries in sitemaps name, for when the page is crawled.
    #[serde(default)]
    pub hreflang: HashMap<String, Vec<crate::page::Hreflang>>,
}

/// What the crawl found of the images a page names for sharing, by `og:image` or `twitter:image`.
#[derive(Clone, Copy, Debug, Default)]
pub struct SocialImage {
    /// The bytes and pixels of the first image the page names.
    pub bytes: Option<u64>,
    pub size: Option<(u32, u32)>,
    pub non_200: bool,
    /// Not a JPG, PNG or WebP file.
    pub invalid: bool,
    pub over_5mb: bool,
    /// Under 1200 by 630 pixels, or another shape.
    pub wrong_size: bool,
}

impl SocialImage {
    fn of(urls: &[String], by_addr: &HashMap<&str, &PageRecord>) -> SocialImage {
        let mut found = SocialImage::default();
        if let Some(first) = urls.first().and_then(|u| by_addr.get(u.as_str())) {
            (found.bytes, found.size) = (Some(first.size_bytes), first.image_size);
        }
        // Only images the crawl knows can be judged.
        for image in urls.iter().filter_map(|u| by_addr.get(u.as_str())) {
            if image.status_code != 200 {
                found.non_200 = true;
                continue;
            }
            let kind = image.content_type.to_ascii_lowercase();
            found.invalid |= !["image/jpeg", "image/jpg", "image/pjpeg", "image/png", "image/webp"].iter().any(|k| kind.contains(k));
            found.over_5mb |= image.size_bytes > 5 * 1024 * 1024;
            found.wrong_size |= image.image_size.is_some_and(|(w, h)| w < 1200 || h < 630 || (ratio(w, h) - 1.91).abs() / 1.91 > 0.05);
        }
        found
    }
}

/// How many times wider than high an image is.
pub(crate) fn ratio(width: u32, height: u32) -> f64 {
    f64::from(width) / f64::from(height.max(1))
}

/// Cross-page facts about one URL.
#[derive(Clone, Copy, Debug, Default)]
pub struct PageFlags {
    pub pagination_not_in_anchor: bool,
    pub pagination_non_200: bool,
    pub pagination_unlinked: bool,
    pub pagination_loop: bool,
    pub pagination_sequence_error: bool,
    pub hreflang_non_200: bool,
    pub hreflang_unlinked: bool,
    pub hreflang_missing_return: bool,
    pub hreflang_inconsistent_return: bool,
    pub hreflang_non_canonical_return: bool,
    pub hreflang_noindex_return: bool,
    pub nofollow_outlinks: bool,
    pub no_anchor_outlinks: bool,
    pub non_descriptive_outlinks: bool,
    pub localhost_outlinks: bool,
    pub follow_and_nofollow_inlinks: bool,
    pub nofollow_inlinks_only: bool,
    pub non_indexable_inlinks_only: bool,
    /// How many sitemaps list this URL.
    pub in_sitemaps: u32,
    /// Hyperlinks pointing here from other pages.
    pub hyperlink_inlinks: u32,
    /// A redirect whose target redirects again.
    pub redirect_chain: bool,
    /// Following the redirects comes back to a URL already passed.
    pub redirect_loop: bool,
    /// The canonical target was crawled and isn't indexable.
    pub canonical_non_indexable: bool,
    /// No hyperlink on the site points at the canonical target.
    pub canonical_unlinked: bool,
    /// A same-site link points at a bookmark its target page doesn't have.
    pub broken_bookmark: bool,
    pub og_image: SocialImage,
    pub x_image: SocialImage,
    /// Another page names this one as its AMP version.
    pub amp_target: bool,
    /// An AMP page whose canonical page doesn't name it back with `rel="amphtml"`.
    pub amp_missing_return: bool,
    /// An AMP page with no canonical, or one pointing at itself.
    pub amp_no_canonical_to_non_amp: bool,
    pub amp_canonical_non_indexable: bool,
}

/// Lower-cases and strips whitespace and `" ' ! .` from both ends, as the original compares anchors.
pub fn normalise_anchor(s: &str) -> String {
    s.trim_matches(|c: char| c.is_whitespace() || "\"'!.".contains(c)).to_lowercase()
}

/// What a link says: its anchor text, or the alt text of its image.
pub fn link_text(l: &LinkRecord) -> &str {
    if l.anchor.trim().is_empty() { l.alt.as_deref().unwrap_or_default() } else { &l.anchor }
}

/// The default list of non-descriptive anchors, as the editable preference starts.
pub fn default_non_descriptive_anchors() -> Vec<String> {
    NON_DESCRIPTIVE_ANCHORS.iter().map(|s| (*s).to_string()).collect()
}

/// The phrases of a non-descriptive anchor list, normalised once for [`is_non_descriptive`].
pub fn anchor_phrases(list: &[String]) -> HashSet<String> {
    list.iter().map(|p| normalise_anchor(p)).filter(|p| !p.is_empty()).collect()
}

/// Whether `anchor` is one of `phrases` (from [`anchor_phrases`]), after [`normalise_anchor`].
pub fn is_non_descriptive(anchor: &str, phrases: &HashSet<String>) -> bool {
    phrases.contains(&normalise_anchor(anchor))
}

fn host(url: &str) -> &str {
    let rest = url.split_once("://").map(|(_, r)| r).unwrap_or(url);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let authority = authority.rsplit_once('@').map(|(_, h)| h).unwrap_or(authority);
    if authority.starts_with('[') {
        authority.split(']').next().map(|h| h.trim_start_matches('[')).unwrap_or("")
    } else {
        authority.split(':').next().unwrap_or("")
    }
}

pub fn is_localhost(url: &str) -> bool {
    let h = host(url).to_ascii_lowercase();
    h == "localhost" || h.ends_with(".localhost") || h.starts_with("127.") || h == "::1" || h == "0.0.0.0"
}

#[derive(Default)]
struct Inlinks {
    follow: u32,
    nofollow: u32,
    from_indexable: u32,
}

/// What is wrong with one hreflang annotation of a page (its target as crawled).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HreflangCheck<'a> {
    /// The target answered other than 2xx.
    pub non_200: bool,
    /// No hyperlink in the crawl points to the target.
    pub unlinked: bool,
    /// The target doesn't annotate the page back.
    pub missing_return: bool,
    /// The language code the target gives the page, when it isn't the page's own.
    pub inconsistent_return: Option<&'a str>,
    /// The target annotates the page's address back, though the page has another one as its canonical.
    pub non_canonical_return: bool,
    /// The target is noindex.
    pub noindex_return: bool,
}

/// Every hreflang annotation of `r`, with what is wrong with it. `by_addr` maps crawled addresses to
/// records; `hyperlinked` holds every hyperlink target.
pub fn hreflang_checks<'a>(
    r: &'a PageRecord,
    by_addr: &HashMap<&str, &'a PageRecord>,
    hyperlinked: &HashSet<&str>,
) -> Vec<(&'a crate::page::Hreflang, HreflangCheck<'a>)> {
    let (me, expected) = (r.address.as_str(), r.canonical_address());
    let own_code = r.own_hreflang().map(|h| h.code.as_str());
    let check = |h: &crate::page::Hreflang| {
        let target = by_addr.get(h.url.as_str()).copied();
        let mut c = HreflangCheck {
            non_200: target.is_some_and(|t| t.status_code / 100 != 2),
            unlinked: h.url != me && !hyperlinked.contains(h.url.as_str()),
            ..HreflangCheck::default()
        };
        // A page that names itself instead of its canonical is in Not Using Canonical.
        let Some(target) = target.filter(|_| h.url != me || expected == me) else { return c };
        c.noindex_return = target.has_directive("noindex") || target.has_directive("none");
        if c.non_200 {
            return c;
        }
        let back = |url: &'a str| target.hreflang.iter().filter(move |b| b.url == url).map(|b| b.code.as_str());
        let own = |code: &str| own_code.is_none_or(|o| o.eq_ignore_ascii_case(code));
        // An AMP page needn't annotate anything.
        let amp = target.audit.amp.html_amp;
        if back(expected).any(own) {
            return c;
        }
        if back(me).any(own) && !amp {
            c.non_canonical_return = true;
        } else if let Some(code) = back(expected).next() {
            c.inconsistent_return = Some(code);
        } else if !amp {
            c.inconsistent_return = back(me).next();
            c.non_canonical_return = c.inconsistent_return.is_some();
            c.missing_return = !c.non_canonical_return;
        }
        c
    };
    r.hreflang.iter().map(|h| (h, check(h))).collect()
}

/// Works out every page's [`PageFlags`].
/// `anchors` is the non-descriptive anchor list (see [`is_non_descriptive`]). `left_out` are pages
/// crawled but kept out of the results: their links count, though they get no flags of their own.
pub fn compute<'a>(
    records: &'a [PageRecord],
    left_out: &'a [PageRecord],
    links: impl IntoIterator<Item = &'a LinkRecord>,
    sitemaps: &SitemapInfo,
    anchors: &[String],
) -> HashMap<String, PageFlags> {
    let anchors = anchor_phrases(anchors);
    let by_addr: HashMap<&str, &PageRecord> = records.iter().chain(left_out).map(|r| (r.address.as_str(), r)).collect();
    let mut flags: HashMap<String, PageFlags> = HashMap::new();
    let mut anchors_from: HashMap<&str, HashSet<&str>> = HashMap::new();
    let mut hyperlinked: HashSet<&str> = HashSet::new();
    let mut inlinks: HashMap<&str, Inlinks> = HashMap::new();
    for l in links.into_iter().filter(|l| l.kind == LinkKind::Hyperlink) {
        anchors_from.entry(l.from.as_str()).or_default().insert(l.to.as_str());
        hyperlinked.insert(l.to.as_str());
        let Some(from) = by_addr.get(l.from.as_str()) else { continue };
        let internal = by_addr.get(l.to.as_str()).map(|t| t.internal).unwrap_or_else(|| host(&l.to).eq_ignore_ascii_case(host(&l.from)));
        if is_localhost(&l.to) && !is_localhost(&l.from) {
            flags.entry(l.from.clone()).or_default().localhost_outlinks = true;
        }
        if !internal || !from.internal || l.from == l.to {
            continue;
        }
        let f = flags.entry(l.from.clone()).or_default();
        if !l.follow {
            f.nofollow_outlinks = true;
        }
        let text = link_text(l);
        if normalise_anchor(text).is_empty() {
            f.no_anchor_outlinks = true;
        } else if is_non_descriptive(text, &anchors) {
            f.non_descriptive_outlinks = true;
        }
        let i = inlinks.entry(l.to.as_str()).or_default();
        if l.follow {
            i.follow += 1;
        } else {
            i.nofollow += 1;
        }
        if from.indexability == crate::page::Indexability::Indexable {
            i.from_indexable += 1;
        }
    }
    for (to, i) in &inlinks {
        let f = flags.entry((*to).to_string()).or_default();
        f.hyperlink_inlinks = i.follow + i.nofollow;
        f.follow_and_nofollow_inlinks = i.follow > 0 && i.nofollow > 0;
        f.nofollow_inlinks_only = i.nofollow > 0 && i.follow == 0;
        f.non_indexable_inlinks_only = i.from_indexable == 0;
    }
    let status = |u: &str| by_addr.get(u).map(|r| r.status_code);
    let html_ok = |u: &str| by_addr.get(u).copied().filter(|r| r.is_html() && r.status_code == 200);
    for r in records.iter().filter(|r| !r.rel_next.is_empty() || !r.rel_prev.is_empty()) {
        let me = r.address.as_str();
        let targets: Vec<&str> = r.rel_next.iter().chain(&r.rel_prev).map(String::as_str).collect();
        let anchors = anchors_from.get(me);
        let f = flags.entry(r.address.clone()).or_default();
        f.pagination_not_in_anchor = targets.iter().any(|t| !anchors.is_some_and(|a| a.contains(t)));
        f.pagination_non_200 = targets.iter().any(|t| status(t).is_some_and(|s| s != 200));
        f.pagination_unlinked = targets.iter().any(|t| !hyperlinked.contains(t));
        f.pagination_loop = targets.contains(&me) || r.rel_next.iter().any(|n| html_ok(n).is_some_and(|p| p.rel_next.iter().any(|x| x == me)));
        f.pagination_sequence_error = r.rel_next.iter().any(|n| html_ok(n).is_some_and(|p| !p.rel_prev.is_empty() && !p.rel_prev.iter().any(|x| x == me)))
            || r.rel_prev.iter().any(|n| html_ok(n).is_some_and(|p| !p.rel_next.is_empty() && !p.rel_next.iter().any(|x| x == me)));
    }
    for r in records.iter().filter(|r| !r.hreflang.is_empty()) {
        let mut f = flags.get(r.address.as_str()).copied().unwrap_or_default();
        for (_, c) in hreflang_checks(r, &by_addr, &hyperlinked) {
            f.hreflang_non_200 |= c.non_200;
            f.hreflang_unlinked |= c.unlinked;
            f.hreflang_missing_return |= c.missing_return;
            f.hreflang_inconsistent_return |= c.inconsistent_return.is_some();
            f.hreflang_non_canonical_return |= c.non_canonical_return;
            f.hreflang_noindex_return |= c.noindex_return;
        }
        flags.insert(r.address.clone(), f);
    }
    redirects_and_canonicals(records, &by_addr, &hyperlinked, &mut flags);
    bookmarks_and_social_images(records, &by_addr, &mut flags);
    amp_pages(records, &by_addr, &mut flags);
    for (url, n) in &sitemaps.listed {
        flags.entry(url.clone()).or_default().in_sitemaps = *n;
    }
    flags
}

/// Redirect chains and loops, and canonicals that point at non-indexable or unlinked pages.
fn redirects_and_canonicals(records: &[PageRecord], by_addr: &HashMap<&str, &PageRecord>, hyperlinked: &HashSet<&str>, flags: &mut HashMap<String, PageFlags>) {
    let redirects = |u: &str| by_addr.get(u).and_then(|r| r.redirect_url.as_deref().filter(|_| (300..400).contains(&r.status_code)));
    for r in records.iter().filter(|r| r.internal) {
        let Some(first) = redirects(&r.address) else { continue };
        let mut seen: HashSet<&str> = HashSet::from([r.address.as_str()]);
        let mut at = first;
        let mut hops = 1;
        let mut looped = false;
        while let Some(next) = redirects(at) {
            if !seen.insert(at) {
                looped = true;
                break;
            }
            hops += 1;
            at = next;
            if hops > 50 {
                break;
            }
        }
        let f = flags.entry(r.address.clone()).or_default();
        f.redirect_chain = hops > 1;
        f.redirect_loop = looped;
    }
    for r in records.iter().filter(|r| r.internal) {
        let Some(c) = r.canonicals.first().filter(|c| **c != r.address) else { continue };
        let non_indexable = by_addr.get(c.as_str()).is_some_and(|t| t.indexability == crate::page::Indexability::NonIndexable);
        let unlinked = !hyperlinked.contains(c.as_str());
        let f = flags.entry(r.address.clone()).or_default();
        f.canonical_non_indexable = non_indexable;
        f.canonical_unlinked = unlinked;
    }
}

/// Links to bookmarks a page doesn't have, and social images that fail or are too big.
fn bookmarks_and_social_images(records: &[PageRecord], by_addr: &HashMap<&str, &PageRecord>, flags: &mut HashMap<String, PageFlags>) {
    let html_ok = |u: &str| by_addr.get(u).copied().filter(|r| r.is_html() && r.status_code == 200);
    for r in records.iter().filter(|r| r.internal && !r.audit.bookmarks.is_empty()) {
        // Only targets crawled as HTML can be checked.
        let broken = r.audit.bookmarks.iter().any(|(to, frag)| html_ok(to).is_some_and(|t| !t.audit.ids.iter().any(|id| id == frag)));
        if broken {
            flags.entry(r.address.clone()).or_default().broken_bookmark = true;
        }
    }
    for r in records.iter().filter(|r| !r.audit.og_images.is_empty() || !r.audit.x_images.is_empty()) {
        let f = flags.entry(r.address.clone()).or_default();
        f.og_image = SocialImage::of(&r.audit.og_images, by_addr);
        f.x_image = SocialImage::of(&r.audit.x_images, by_addr);
    }
}

/// AMP versions: which pages are one, and whether their canonical pages name them back.
fn amp_pages(records: &[PageRecord], by_addr: &HashMap<&str, &PageRecord>, flags: &mut HashMap<String, PageFlags>) {
    let mut amp_versions: HashMap<&str, Vec<&str>> = HashMap::new();
    for r in records {
        if let Some(a) = r.audit.amphtml.as_deref() {
            amp_versions.entry(a).or_default().push(r.address.as_str());
            flags.entry(a.to_string()).or_default().amp_target = true;
        }
    }
    for r in records.iter().filter(|r| r.audit.amp.html_amp || amp_versions.contains_key(r.address.as_str())) {
        let canonical = r.canonicals.first().filter(|c| **c != r.address);
        let f = flags.entry(r.address.clone()).or_default();
        f.amp_no_canonical_to_non_amp = canonical.is_none();
        f.amp_missing_return = canonical.is_some_and(|c| by_addr.get(c.as_str()).is_some_and(|t| t.audit.amphtml.as_deref() != Some(r.address.as_str())));
        f.amp_canonical_non_indexable =
            canonical.is_some_and(|c| by_addr.get(c.as_str()).is_some_and(|t| t.indexability == crate::page::Indexability::NonIndexable));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::page::{ContentKind, Hreflang};

    fn page(addr: &str) -> PageRecord {
        let mut r = PageRecord::new(addr.into(), true, 0);
        r.status_code = 200;
        r.kind = ContentKind::Html;
        r
    }

    #[test]
    fn a_social_image_fits_from_1200_by_630_and_near_its_shape() {
        let wrong = |w: u32, h: u32| {
            let mut r = PageRecord::new("https://a.test/i.png".into(), true, 1);
            (r.status_code, r.content_type, r.image_size) = (200, "image/png".into(), Some((w, h)));
            SocialImage::of(&[r.address.clone()], &HashMap::from([("https://a.test/i.png", &r)])).wrong_size
        };
        assert!(!wrong(1200, 630) && !wrong(2400, 1260));
        assert!(wrong(1199, 630) && wrong(1200, 629), "too small");
        assert!(!wrong(1300, 650) && wrong(1320, 650) && wrong(1200, 700), "5% either way");
    }

    #[test]
    fn an_hreflang_target_without_a_link_back_is_missing_its_return_link() {
        let mut en = page("https://a.test/en");
        let de = page("https://a.test/de");
        en.hreflang = vec![Hreflang { code: "de".into(), url: de.address.clone() }];
        let f = compute(&[en, de], &[], &[], &SitemapInfo::default(), &default_non_descriptive_anchors());
        assert!(f["https://a.test/en"].hreflang_missing_return);
    }

    #[test]
    fn a_return_link_has_to_name_the_canonical_in_the_pages_own_language() {
        let entry = |code: &str, path: &str| Hreflang { code: code.into(), url: format!("https://a.test/{path}") };
        // The page is a copy of /en, which it names under its own code.
        let mut copy = page("https://a.test/copy");
        copy.canonicals = vec!["https://a.test/en".into()];
        copy.hreflang = vec![entry("en", "en"), entry("de", "de")];
        let check = |back: Vec<Hreflang>, amp: bool, status: u16| {
            let mut de = page("https://a.test/de");
            (de.hreflang, de.status_code, de.audit.amp.html_amp) = (back, status, amp);
            let c = hreflang_checks(&copy, &HashMap::from([("https://a.test/de", &de)]), &HashSet::new())[1].1;
            (c.missing_return, c.inconsistent_return.map(String::from), c.non_canonical_return)
        };
        assert_eq!(check(vec![entry("EN", "en")], false, 200), (false, None, false));
        assert_eq!(check(vec![], false, 200), (true, None, false));
        assert_eq!(check(vec![entry("en", "copy")], false, 200), (false, None, true));
        assert_eq!(check(vec![entry("en-gb", "en")], false, 200), (false, Some("en-gb".into()), false));
        assert_eq!(check(vec![entry("en-gb", "copy")], false, 200), (false, Some("en-gb".into()), true));
        assert_eq!(check(vec![], true, 200), (false, None, false), "an AMP page needn't link back");
        assert_eq!(check(vec![], false, 404), (false, None, false), "it's a non-200 URL, not a missing link");
    }

    #[test]
    fn redirects_that_redirect_again_are_chains_and_coming_back_is_a_loop() {
        let hop = |from: &str, to: &str| {
            let mut r = page(from);
            r.status_code = 301;
            r.redirect_url = Some(to.into());
            r
        };
        let recs = vec![hop("https://a.test/1", "https://a.test/2"), hop("https://a.test/2", "https://a.test/3"), page("https://a.test/3")];
        let f = compute(&recs, &[], &[], &SitemapInfo::default(), &default_non_descriptive_anchors());
        assert!(f["https://a.test/1"].redirect_chain && !f["https://a.test/1"].redirect_loop);
        assert!(!f["https://a.test/2"].redirect_chain);
        let looped = vec![hop("https://a.test/x", "https://a.test/y"), hop("https://a.test/y", "https://a.test/x")];
        let f = compute(&looped, &[], &[], &SitemapInfo::default(), &default_non_descriptive_anchors());
        assert!(f["https://a.test/x"].redirect_loop);
    }

    #[test]
    fn vague_anchors_match_whole_text_only() {
        let list = anchor_phrases(&default_non_descriptive_anchors());
        assert!(is_non_descriptive(" Click Here! ", &list));
        assert!(!is_non_descriptive("click here for more", &list));
        let own = anchor_phrases(&["Details.".to_string()]);
        assert!(is_non_descriptive("details", &own), "an edited list is used");
        assert!(!is_non_descriptive("click here", &own), "and a phrase taken out of it no longer counts");
    }
}
