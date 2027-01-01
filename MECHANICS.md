# CrawlCraft mechanics

How CrawlCraft behaves, and where each value came from. "jar" means the style sheets and string tables in the installed
program's resources, which we read but did not copy. A source written as `class.method @offset` is a decompiled method
in the original's Java archive (names are the archive's own, obfuscated ones; offsets are bytecode offsets). The
native program on macOS is only a launcher: its `_main` (0x100001494) quotes the arguments and runs the bundled Java
start script through `system()`, so all behaviour lives in the Java archive. "estimated" means we picked the value.

## Window layout

Window 1470 × 846, right pane 615 wide, lower pane 315 high, light theme: taken from the original's saved window (CrawlCraft's own panes are 612 and 318 pt: `theme.rs` RIGHT_PANE and LOWER_PANE, see DESIGN.md)
preferences on this computer. The original lists more tabs than CrawlCraft has (for example Dashboard, AMP, Social,
Mobile, Accessibility, custom search and extraction, Search Console, and several lower-pane tabs);
those are left out for now.

| Part | What it does | Source |
|---|---|---|
| Menu bar | File, View, Mode, Configuration, Bulk Export, Reports, Sitemaps, Visualisations, Crawl Analysis, MCP, Help (the original's Licence menu is left out: CrawlCraft is open source and needs no licence). On macOS they sit in the system menu bar at the top of the screen, after an application menu (About, Services, Hide, Quit ⌘Q), as the person's picture of the original shows; elsewhere they're a bar inside the window. Both are drawn from one menu list. Reports writes the crawl overview and the issues list as CSV (into Downloads); Sitemaps opens a window to export an XML sitemap of the pages, or of their images (see Sitemap export). Items with no feature yet are greyed out. | jar (menu names); person's picture |
| Toolbar | Dark strip: logo tile, URL field ("Enter URL to spider"), scope menu, Start / Pause / Resume, Clear, then "Crawl" and a percentage bar. | jar (toolbar style) |
| Main tabs | 21 tabs: Internal, External, Security, Response Codes, URL, Page Titles, Meta Description, Meta Keywords, H1, H2, Content, Images, Canonicals, Pagination, Directives, Hreflang, JavaScript, Links, Structured Data, Sitemaps, PageSpeed. Those that don't fit go in a ▾ menu. | jar |
| Filter bar | "Filter:" menu with counts, Export, view toggles, search box. | jar |
| Main table | Sortable, resizable columns; striped rows; "Selected Cells / Filter Total" below. Double-click opens the URL in a browser. | jar (row height 2em at 12 px) |
| Lower pane | URL Details, Inlinks, Outlinks, Image Details, Resources, SERP Snippet, Rendered Page, View Source, HTTP Headers, tabs along the bottom edge. | jar |
| Right pane | Overview, Issues, Site Structure, Segments, Response Times, API, Spelling & Grammar. Overview is a tree of Summary and Crawl Data → tab → filter with URLs and % of Total; clicking a row opens that tab and filter. | jar |
| Status bar | "Spider Mode: Idle/Active/Paused", "Average: x URL/s. Current: y URL/s.", "Completed n of m (p%) r Remaining". | jar (status strings) |

## Theme

| Token | Value | Source |
|---|---|---|
| Accent green | #73b72b (selected tab, Start when ready, progress) | jar |
| Accent green, light | #73b72b at 20% (status progress) | jar |
| Background / base / inner / border | #f2f2f2 / #ececec / #f9f9f9 / #d0d0d0 | jar |
| Danger / orange / info blue | #c92d2d / #ffbc2b / #6d7bba | jar |
| Toolbar / URL field / field focused / buttons | #474747 / #6a6a6a / #343434 / #292929 | jar |
| URL field text / prompt | 16 px / #cccccc | jar |
| Corner radius | 3 px | jar |
| Table text / row height | 12 px / 24 px | jar |
| Font | Roboto: Regular 13 pt for body text, Bold 13 pt for tabs, 15 pt in the top bar, 20 pt for empty-view messages (sizes solved from text widths in a screenshot, DESIGN.md). Embedded from Google's own Roboto v2.138 release (Apache-2.0, crates/ui-egui/assets/fonts/PROVENANCE.md), not from the original's install. | screenshot, measured |

## Crawling

Defaults from `seo.spider.config.SpiderCrawlConfig.<init>()` (pairs of constant and field, offsets 205–558).

| Rule | Value | Source |
|---|---|---|
| Threads | 5 at a time (1 to 32) | `SpiderCrawlConfig.<init> @306` (mMaxThreads = 5) |
| Response timeout | 20 s | `SpiderCrawlConfig.<init> @316` (mResponseTimeoutInSeconds = 20) |
| Crawl total limit | 5,000,000 URLs, on by default | `SpiderCrawlConfig.<init> @295–302` (mLimitSearchTotal = true, mSearchTotalLimit = 5000000) |
| Depth limit | off (0) | `SpiderCrawlConfig.<init> @285–291` |
| Links outside the start folder | checked (status), not explored | `SpiderCrawlConfig.<init> @310` (mCheckLinksOutsideFolder = true) |
| Retries after a dropped connection | 2; none after a 5xx answer (see "Speed") | `SpiderCrawlConfig.<init> @327–333` (mMax5xxRetries = 0, mConnectionFailureRetries = 2) |
| Redirects | the target is queued like a link, keeping the redirecting URL's depth; at most 10 in one chain | `SpiderCrawlConfig.<init> @351` (mMaxRedirects = 10); queueing estimated |
| Longest URL queued | 10,000 UTF-16 units | `SpiderCrawlConfig.<init> @358` (mMaxURLLength = 10000) |
| Respect noindex / canonical, always follow redirects or canonicals | all off | `SpiderCrawlConfig.<init> @337–347, @542` |
| Nofollow links | not followed, internal or external | `SpiderCrawlConfig.<init> @275–281` |
| Kinds of links | see "Crawl and Store" | `SpiderCrawlConfig.<init> @205–271, @384–493` |
| Blocked by robots.txt (internal and external) | shown | `SpiderCrawlConfig.<init> @394–400` |
| XML sitemaps | read only when "Crawl Linked XML Sitemaps" is on (off); then found through robots.txt `Sitemap:` lines, or `/sitemap.xml` when there are none ("Auto Discover", on). Index files are followed; a redirected sitemap is followed. Listed internal URLs are crawled at depth 1. Gzipped sitemaps aren't read. | `SpiderCrawlConfig.<init> @548–558` (mCrawlSitemaps = false, mAutoDiscoverSitemaps = true); fallback, depth and gzip estimated |
| Scope | Subdomain (default), Subfolder, All Subdomains, Exact URL. Not a setting of its own: the menu shows what Crawl Outside of Start Folder, Crawl All Subdomains and Limit Crawl Depth come to (depth 0 is Exact URL) and sets them, Subfolder also switching Check Links Outside of Start Folder off and Subdomain on. Leaving Exact URL brings the earlier depth limit back. The original drops any depth limit when another scope is picked; we only undo our own. | jar `seospider.i.id1595569444`, `ui.e.id1595569444` |
| Internal | Same host and port, over http or https, with or without `www.`. With All Subdomains, any host on the site's own domain (public suffix list), whichever subdomain the crawl starts on. | jar `az.id1595569444` |
| Start folder | `/blog/` and `/blog` keep to `/blog` and below; a last part with a dot is a file, so `/blog/post.html` keeps to `/blog/`. With All Subdomains the folder counts on every subdomain. | jar `az.id1595569444` |
| CDNs | A host, with a folder if given; counts as internal and is crawled, over http or https, with or without `www.`. The original asks for a slash at the end; we add it. | jar `spider.id1386136336` |
| Depth limit | A page at the deepest level hands on none of its links, images and external links included. Only Always Follow Redirects and Canonicals get past it. | jar `spider.id1152672036` |
| Redirects | Followed from URLs in scope; from others only with Always Follow Redirects. | jar `spider.id1152672036` |
| robots.txt | Respected by default. The longest matching rule wins; on a tie Allow wins; `*` and `$` work. | static reading; see "robots.txt" |
| HTML kept for View Source | Up to 512 KB per page | estimated |
| User agent | `Mozilla/5.0 (compatible; CrawlCraft/<version>)` | our own |

## Filter thresholds

Defaults from `seo.spider.config.SpiderFilterWatermarkConfig.<init>()`; the pixel maximums come from a static table in
`seo.spider.h.id1274404172.<clinit>` read by `seo.spider.h.id1274404172.id1595569444() @0000–0043`.

| Filter | Value | Source |
|---|---|---|
| Page title below / over | 30 / 60 characters | `SpiderFilterWatermarkConfig.<init> @001a, @0020` |
| Page title below / over | 200 / 561 px | `@0008`; table `[0][0]` = 561 at `id1274404172.<clinit> @000b` |
| Meta description below / over | 70 / 155 characters | `@0038, @003e` |
| Meta description below / over | 400 / 985 px | `@0026`; table `[0][2]` = 985 at `id1274404172.<clinit> @0017` |
| H1, H2 over | 70 characters | `@005d, @0063` |
| URL over | 115 characters | `@0057` |
| Image over | 100 KB (1 KB = 1024 bytes) | `@0069` |
| Alt text over | 100 characters | `@006f` |
| Low content | under 200 words | `@0075` |
| High external / internal outlinks | over 10 / over 1000 | `@0045, @004b`; "over" (strict) estimated |
| High crawl depth | over 3 | `@0052`; "over" (strict) estimated |
| HTML document / resource over | 2 MB | `@007c, @0081` |
| Slow response | over 1 s | estimated |

### How the filters compare

From the page-title checker `uk.co.screamingfrog.seospider.as.a.id1980069457.id1595569444(…)`:

- Each title is checked on its own and any match flags the URL.
- Lengths are Java string lengths, i.e. UTF-16 units.
- Comparisons are strict, so a value equal to a threshold isn't flagged. "Over" means length > limit; "Below" means
  the title isn't empty and length < limit. The same holds for pixel widths.
- Missing means no title with any text. Multiple means more than one title element.
- Same as H1 compares every title with every H1, both trimmed, ignoring case.

CrawlCraft applies the same rules to page titles, meta descriptions, H1 and H2 (for the last three the pattern is
assumed from the title checker).

### Pixel widths and the snippet cut-off

- Width is AWT `FontMetrics.stringWidth` of the text in Roboto Regular. The program bundles its own copy and uses it
  when the font is installed, otherwise the same file loaded from its resources. Titles use a 20 px font and
  descriptions a 14 px font (`seo.spider.h.id1274404172.id1595569444() @000f, @0024, @0039`;
  `seo.spider.h.id.id1595569444(String,int)`; `seo.spider.h.id1302500759.id1595569444()`).
- The text is first reduced to its visible text and trimmed (`seo.spider.h.id704034140.id(String)`, an HTML parse).
  An empty text measures 0 (`seo.spider.h.id704034140.id1595569444(String,int)`).
- CrawlCraft uses Roboto Regular's advance widths (Apache-2.0; 2048 units per em) for U+0020 to U+017F. Each glyph is
  rounded to whole pixels and the results summed, as integer font metrics do. Other characters use the width of a
  digit (estimated). The font file itself isn't copied; only its advance table is used.
- Cut-off: when the text is wider than the limit, the program halves the length step by step to find the longest
  start that fits. In word mode, if that cut falls inside a word, it moves back to the last space. Scripts written
  without spaces (CJK and similar) are left as cut (`seo.spider.h.id704034140.id1595569444(String,int,int,int)
  @0000–00d0`). CrawlCraft's snippet preview uses word mode and adds " ..." to show a cut (our choice).

## Pagination, Hreflang, Links, Structured Data and Sitemaps tabs

Filter names and order come from the original's tab filter list (`seo.spider.seoelements.id2015206484`) and its English
string table. These tabs list internal HTML pages that answered 2xx (Sitemaps also lists the sitemap files). How each
cross-page filter decides is ours, written from the filter names, except where a source is given.

| Tab | Filters and rules | Source |
|---|---|---|
| Pagination | Contains Pagination; First Page (next, no prev); Paginated 2+ Pages (has prev); Not in Anchor Tag (a next/prev URL the page doesn't also link with `<a>`); Non-200 (a next/prev URL that was crawled and didn't answer 200); Unlinked (no `<a>` anywhere links to it); Non-Indexable; Multiple (more than one next or prev); Loop (points at itself, or next's next points back); Sequence Error (next's prev, or prev's next, isn't this page) | names: jar; rules estimated |
| Hreflang | Contains hreflang; Non-200 and Unlinked hreflang URLs; the four return link filters (below); Incorrect Language & Region Codes (not ISO 639-1, optional four-letter script, optional ISO 3166-1 alpha-2 region, joined by `-`, or `x-default`; estimated); Multiple Entries (a code twice); Missing Self Reference (neither the page's address nor its canonical is named); Self Reference Only (one entry, naming either); Mismatch with HTML Lang Attribute (none of the entries for either has the language of the html tag; `x-default` doesn't count); Not Using Canonical (a page with another canonical names its own address; not for AMP pages); Missing X-Default; Missing; Outside `<head>`. Read from `<link>` tags and the `Link` header, not from sitemaps. | names and rules: jar |
| Links | Pages Without Internal Outlinks; Internal Nofollow Outlinks; Internal Outlinks With No Anchor Text (alt text counts as anchor text); Non-Descriptive Anchor Text (the whole anchor, ignoring case, surrounding spaces and `" ' ! .`, equals one of: click here, click this, find out more, go, here, learn more, more, over here, read here, read more, right here, start, this; internal outlinks only, self links skipped); High External / Internal Outlinks; Follow & Nofollow Internal Inlinks; Internal Nofollow Inlinks Only; High Crawl Depth; Outlinks To Localhost; Non-Indexable Page Inlinks Only; Uncrawlable Internal Outlinks (`javascript:` links); Empty Anchor Tags (`href=""`) | word list and matching rule: `seo.spider.config.LinksFilterConfig.<clinit>`; others estimated |
| Structured Data | Contains Structured Data; Missing; Validation Errors; Validation Warnings; Parse Errors; Microdata URLs (`itemscope`); JSON-LD URLs; RDFa URLs (`typeof`). Rich Result Validation Errors; Rich Result Validation Warnings; Rich Result Feature Detected. See Structured data. | names: jar; rules estimated |
| Sitemaps | URLs in Sitemap; URLs not in Sitemap (indexable 200 pages no sitemap lists); Orphan URLs (listed, crawled, no internal hyperlink to them); Non-Indexable URLs in Sitemap; URLs in Multiple Sitemaps; XML Sitemap with over 50k URLs; XML Sitemap over 50MB (52,428,800 bytes). Empty until a sitemap has been read. | names: jar; rules estimated |

Hreflang return links, from the class files. A page's address is its canonical, or its own when it has none, and
its language is the code it gives that address, or else its own one. Each URL it names that answered 2xx is looked at:

- It names that address with that language, whatever the case: nothing is wrong.
- It names the page's own address with that language, and not the canonical: Non-Canonical Return Links.
- It names the address with another code: Inconsistent Language & Region Return Links. If it names only the page's
  own address, and with another code, the page is in both.
- It names neither: Missing Return Links. An AMP page (`<html amp>`) is never missing one or non-canonical.
- A URL named that is noindex: Noindex Return Links, also when it's the page itself.
- A page with another canonical that names its own address isn't looked at for that entry.
- Unlinked hreflang URLs leaves out the page itself (ours).

## Issues

Each filter's issue type and priority come from the table built in `uk.co.screamingfrog.seospider.au.a.id.<clinit>`.
That table pairs a filter key with a type (`au.a.id850207755`: ISSUE, WARNING, OPPORTUNITY) and a priority
(`au.a.id850912242`: HIGH, MEDIUM, LOW). Issues are listed issues first, then by priority, then by URL count (sort
order estimated). CrawlCraft uses these pairs for every filter it has:

| Type | Priority | Filters |
|---|---|---|
| Issue | High | Response Codes, Internal: No Response, Redirect Loop, Client Error (4xx), Server Error (5xx); Security: HTTP URLs, Mixed Content, Form URL Insecure, Form on HTTP URL; Page Titles: Missing, Multiple, Outside head; Content: Exact Duplicates; Directives: Outside head; Structured Data: errors and Validation Warnings |
| Issue | Medium | Meta Description: Multiple, Outside head; H1: Missing |
| Issue | Low | URL: Multiple Slashes, Contains Space, Broken Bookmark; Images: Missing Alt Text, Missing Alt Attribute; Social: images that fail, are relative or too large, tags outside the head |
| Warning | High | Response Codes, Internal: Blocked by robots.txt, Blocked Resource; Directives: Noindex, Nofollow, None; Canonicals: Canonicalised; Content: Lorem Ipsum, Soft 404; Validation: elements before or not meant for the head |
| Warning | Medium | Response Codes: Internal Redirect Chain, External Blocked Resource; H1: Multiple; Canonicals: Missing, Unlinked; Content: Near Duplicates, Semantically Similar; Directives: Unavailable After |
| Warning | Low | Images: Background Images; Response Codes: Internal Redirection (3xx, JavaScript, Meta Refresh, HTTP Refresh), External No Response, Client Error, Server Error; Directives: Nosnippet, NoImageIndex, NoODP, NoYDIR, NoTranslate; Canonicals: Multiple, relative; Content: Low Relevance Content; H2: Missing, Multiple; Security: missing HSTS, CSP, X-Content-Type-Options, X-Frame-Options, secure Referrer-Policy; URL: Non ASCII, Uppercase, Parameters, Repetitive Path |
| Opportunity | Medium | Page Titles: Duplicate, Over/Below characters, Over/Below pixels; Content: Low Content Pages; Images: Over 100 KB |
| Opportunity | Low | Page Titles: Same as H1; Meta Description: Missing, Duplicate, Over/Below characters, Over/Below pixels; H1, H2: Duplicate, Over characters; Images: Alt Text Over characters, Missing Size Attributes, Incorrectly Sized Images; URL: Underscores, Over characters; Structured Data: Rich Result warnings |

The other tabs use the same table, read row by row from the jar on 2026-12-20. Accessibility has one
Issue for each rule. Its priority follows the rule's impact: High for critical and serious, Medium for moderate, Low for
minor; only "Meta Viewport Zoom & Scaling Disabled" is moderate and High. A change saved for a WCAG level (0.1.9 and
before) goes to each of its rules.

Internal and external response codes are issues apart, so a broken link to another site is only a Warning. A change a
person saved when they were one (0.1.7 and before) goes to both.

## List mode

Mode › List crawls only an uploaded list. Starting a list crawl sets the crawl depth limit to 0, so the
links on listed pages are not followed (the original's list-crawl entry point sets the depth to 0 on a copy of the
configuration; `seo.spider.config.SpiderCrawlConfig`). Redirect and canonical targets are followed only with
"Always Follow Redirects" / "Always Follow Canonicals". The list keeps its first-seen order; repeated URLs are
dropped and counted, and lines without a web address are counted. Upload offers a file (text, CSV/TSV, an Excel
workbook .xlsx or .xls, whose every sheet is read (jar), or a sitemap .xml on disk), typed URLs, the clipboard, and downloading an XML
sitemap (an index is followed); the text of a sitemap is read as one wherever it comes from. Export next to Upload writes the Internal columns in upload order, with an empty
row for a URL not crawled. Switching mode clears the crawl. A text list holds one URL a line,
commas and semicolons included, and a CSV is read by its cells (jar: one reader per file type). CrawlCraft reads every
`http(s)://` cell of a CSV line, takes pasted text with a headings line for a CSV too, and reads a single bare host
per line (estimated).

## SERP mode

Mode › SERP checks titles and descriptions before they go live. Upload File takes a CSV file or the first sheet of an
Excel workbook (.xlsx, .xls); nothing is crawled and no page is requested. Source: jar, unless marked as ours.

- The headings URL, Title and Description are looked for in the first 10 rows and columns, in any order and case; all three
  must be in one row. The rows after it are read. Ours: Address, Title 1 and Meta Description 1 (our own exports) and the
  Turkish names count too, and a CSV may have semicolons or tabs between its cells.
- A URL that comes again is left out: the first row counts. A row whose URL can't be read is left out and counted (ours; the
  original stops there).
- Each row is an indexable page with status 200, a title and a description. The main tabs are Page Titles and Meta Description,
  the lower one is SERP Snippet, and the right side has the Overview only. Of the exports the SERP Summary is left.
- Start reads the file again. What was read is kept in the crawl library with the mode SERP; it can't be compared (ours). Its
  entry is in `later_modes.json`, as 0.1.10 can't read an index with a mode it doesn't know (ours).
- `crawl.serp`; the desktop app takes `--serp FILE`.

## APIs mode

Mode › APIs asks the connected services about an uploaded list and requests none of its pages. Source: jar, unless marked as ours.

- Upload and Export are those of list mode. A downloaded sitemap is the only thing requested from a site.
- Asked are Search Console with URL Inspection, PageSpeed, Majestic, Ahrefs and Moz. Analytics and the AI providers aren't,
  whatever their settings, and Search Console adds no URLs of its own (ours).
- With none of them on, the list isn't started and a message says so (ours).
- A URL has the status "Not Requested" and no status code (ours). Each counts as a page, but for a `.pdf` address, which PageSpeed
  isn't asked about (ours).
- The main tabs are Internal, Search Console, Link Metrics and PageSpeed. Ours: no Analytics tab, as nothing would fill it; below
  are URL Details and PageSpeed Details, on the right the Overview and API.
- Off are the reports, sitemaps, Crawl Analysis and the Content Cluster Diagram. Bulk exports stay on.
- `crawl.apis` and `crawl.apis_sitemap`. It is kept in the crawl library with the mode APIs; it can't be compared, and its URLs
  can't be crawled again (ours).

## Automation

Every action is a command: crawl.start, crawl.list, crawl.sitemap_list, crawl.serp, export.list, crawl.pause, crawl.resume, crawl.stop, crawl.clear,
crawl.respider, crawl.remove, config.scope, config.threads, config.max_urls, config.robots, config.set, export.csv, export.rows,
export.links, export.sitemap, export.issues, export.overview. `crawlcraft-cli crawl --links` writes `all_inlinks.csv`,
`all_outlinks.csv`, `all_images.csv` and `all_resources.csv`. The command-line app has `--sitemaps` and `--follow-alternates` (pagination and hreflang URLs), and list mode
through `--list <file>` or `--sitemap-list <url>` (with `--always-follow-redirects`/`--always-follow-canonicals`),
which also writes `list_export.csv`. The command-line app crawls without a window
and writes one CSV per supported tab, then prints the issues.

## Overview and table details (measured from a screenshot of the original after a crawl)

- Total Internal Indexable / Non-Indexable count every internal URL whatever its type, and
  their % is of Total Internal URLs; the other summary rows are % of URLs encountered. The
  summary shows one decimal, the crawl data two.
- Internal, External and Response Codes draw a ring chart: outer radius 0.446 of the graph
  height, ring width 47/146 of the radius, first slice at three o'clock going clockwise,
  legend box at the left listing only non-empty shares. Title in the band above the graph. The
  original's colours are HTML #82b545, JavaScript #c2dc70, CSS #e1f8c7 and Images #adb7d5. Ours
  are those people know the types by (`Theme::TYPE_COLOURS`): HTML #e34f26, JavaScript #f7df1e and
  CSS #1572b6 as in their logos, images green, media purple, PDF red, Other grey.
  Their legend has a small sign for each type instead of a dot (`type_marks.rs`).
- Data-table rows are 20 pt, striped #f9f9f9 / #f4f4f4 with #dbdbdb rules; the row number
  column is 30 pt, bold and centred. Address 500 pt, Content Type 200 pt; each column
  has its own width, most 100 to 400 pt.
  Cut text ends in "...". The "+" column chooser stays at the visible header's right edge.
- The filter total line adds the share of the tab ("496 (100,00%)"). Numbers use the
  language's decimal mark. The window title is "<start URL with non-alphanumerics as -> -
  <app> <version>".

## Filters added from the original's filter list (rules estimated unless noted)

- Response Codes: the original's list, repeated for Internal and External; "Blocked Resource"
  is a non-HTML URL blocked by robots.txt; Meta Refresh / HTTP Refresh redirects need `url=` in
  the tag or `Refresh` header; Redirect Chain is a redirect whose target redirects again,
  Redirect Loop one that comes back to a URL already passed.
- Redirection (JavaScript), from the class files: while a page is rendered, its window asks with GET for
  a document at another address than the page's own. The request is stopped and its address is the redirect.
  It doesn't count when the page as served has a meta refresh, nor (ours) when its answer has a `Refresh`
  header. The page keeps its status code, so it is in Success (2xx) too, and is Non-Indexable, Redirected.
  Its title and other content are those the server sent; the redirect is its only link. Redirect Chain,
  Redirect Loop and the redirect reports follow 3xx redirects only (ours).
- URL: Repetitive Path (a path segment repeated), Contains Space (space, `%20`, `+` in the path),
  Internal Search (`s`, `q`, `search`, `query`... parameters or a `/search` path), GA Tracking
  Parameters (`utm_*`, `_ga`, `_gl`). Broken Bookmark is not done yet.
- Security: Unsafe Cross-Origin Links (`target="_blank"` to another host without
  `noopener`/`noreferrer`), Protocol-Relative Resource Links (`//host` script, style, image),
  Bad Content Type (2xx with no type, or a type other than the kind its extension names).
- Titles, meta descriptions, canonicals: Outside `<head>`. H1: Alt Text in H1, Non-Sequential
  (an H1 that isn't the first heading); H2 Non-Sequential (an H2 before any H1).
- Canonicals: Non-Indexable Canonical, Multiple Conflicting, Canonical Is Relative, Unlinked,
  Invalid Attribute In Annotation (`hreflang`, `media` or `lang` on the canonical), Contains
  Fragment URL. Directives: max-snippet, max-image-preview, max-video-preview, noodp, noydir,
  noimageindex, notranslate, unavailable_after.
- Content: Flesch reading ease (English pages and pages with no `lang` only); Difficult is 30
  to 49, Very Difficult under 30; Lorem Ipsum Placeholder; Soft 404 (a 200 page whose title or
  H1 says 404 / not found).
- Images: Missing Image Title (an `<img>` without `title`).
- Social (from the original's class files): the filters look at four Open Graph tags (`og:url`, `og:title`,
  `og:description`, `og:image`) and six card tags (`twitter:card`, `site`, `creator`, `title`,
  `description`, `image`), named by `property` or `name`. Other tags, such as `og:type`, change nothing.
  - Missing: none of the group's tags. Incomplete: some, but not each with content. A card isn't
    incomplete when it has a `twitter:card` and all four Open Graph tags, which X falls back on.
  - Multiple: one of the group's tags twice. Outside `<head>` and Using Property: any of the group's.
  - Non-Canonical OG URL: `og:url`, resolved, isn't the page's first canonical. A page without a
    canonical isn't listed.
  - Relative: any `og:image` (or `twitter:image`) that isn't an absolute URL.
  - The tags are those the server sent, also when the page is rendered, as social networks don't run scripts.
  - Every `og:image` (or `twitter:image`) the crawl reached is judged. Non-200: any other answer; then nothing
    else is. Invalid: its content type isn't JPG, PNG or WebP. Over 5MB: more than 5,242,880 bytes. Incorrect
    Size or Ratio: narrower than 1200 or lower than 630 pixels, or its ratio more than 5% away from 1.91.
  - Size, Dimensions and Ratio columns show the first image. The pixels are read from the start of a PNG, GIF,
    JPEG or WebP file with a 2xx answer; the Images tab shows them as Dimensions.
- **Images, only with JavaScript rendering** (from the original's class files; filled by the crawl analysis
  step Images, for images that answered 2xx):
  - Dynamically Loaded is the link origin of a file the browser loaded whose address no link of the page
    names; its type is Font for a font and Misc for others. Ours keeps those of images, stylesheets,
    scripts, fonts and media, and crawls them. Left out are data a script asked for, which the original
    lists too, and where a named address redirects to.
  - Background Images: some link to it is of that origin.
  - Incorrectly Sized Images: somewhere the file would differ by more than 4,096 bytes, larger or smaller,
    if it shrank or grew with its area to the room its element has. That room is the element's inner width
    and height; a hidden image has none, so all of it counts. An image named in `srcset` or by a `<source>`
    gets the size of its `<img>`. When the file's own pixels can't be read (SVG, AVIF), the browser's are taken.
  - The Image Details tab and the export show the sizes and the savings, negative for a stretched image.

## Dashboard, AMP, bookmarks, social images, near duplicates

- Dashboard: the widget kinds are the original's (Crawl Progress, Crawl Total, Issue Count,
  Issue List, Non-Indexable Status, tab charts); the default board's choice and layout are
  estimated: three number cards on top, list and three ring charts below. Not editable yet.
- Content area: word count, readability and near duplicates read the body without `<nav>` and
  `<footer>` (the original's default content area) unless Content › Content Area says otherwise;
  the exact-duplicate hash keeps the whole body.
- Near duplicates: MinHash (64 values) of five-word shingles, 90% threshold by default (the
  original's, from its issue text), exact duplicates excluded; see Duplicates for the settings.
- Broken Bookmark: a same-site link `#fragment` whose target (crawled as 200 HTML) has no such
  `id` or `<a name>`; `#!`, `#/` routes and `#top` are left out (estimated). The page holding the
  link is the one flagged.
- og:image and twitter:image are fetched like images (when images are checked) so Non-200 and
  Over 5MB can be told; they don't count as links of the page.
- AMP: pages marked `<html amp>`/`<html ⚡>` or named by a `rel="amphtml"` link (which is
  followed). Markup checks: doctype, head, body, canonical, `<meta charset="utf-8">`, viewport
  with `width=device-width`, the `v0.js` script with `async`, `<style amp-boilerplate>`, and
  tags AMP disallows (`img`, `iframe`, `video`, `audio`, `frame`, `object`, `embed`, plain
  scripts). The full AMP validator's other errors are not checked.
- Issue kinds and priorities for every filter added in this round are estimated.
- Internal Search does not count a `q` parameter (too common, e.g. image quality).

## Validation, Mobile, Accessibility, Custom Search and Custom Extraction

- Pages are also read as a tree (`crates/core/src/dom.rs`): a forgiving builder, not the HTML5
  algorithm, with a CSS selector subset and an XPath subset (see the module docs for what each
  understands). Expressions outside the subset are reported as a parsing error.
- Validation: filter names and order are the original's. `<head>` counts as "not first" when
  another element opens inside `<html>` before it; an element that may not be in `<head>`
  (anything but title, meta, link, script, style, base, noscript, template) counts once and ends
  the head, as a browser parser would.
- Transferred is the body as it came over the network, compressed if the server compressed it; Size
  is the body unpacked (as the original). Total Transferred is the same, except on a page rendered
  with JavaScript: there it adds up all the page loaded. A file the browser had cached counts with
  the size it had when loaded, so a page's weight doesn't depend on the crawl's order (ours).
- CO2 (mg) comes from Total Transferred: 148.2 g per GB, or 121.03 g with Green Hosting Carbon
  Calculation on (jar; both equal the Sustainable Web Design model v4 at 494 g/kWh, green hosting
  without the data centres' running share). The switch is taken at its word; no list of green hosts
  is asked. It applies from the next crawl.
- Carbon Rating only rates rendered pages (jar), as HTML alone isn't a page's weight: A+ (≤ 95 mg)
  to F (> 846 mg). High Carbon Rating is F.
- Mobile: only the checks the HTML answers are run (Viewport Not Set, Contains Unsupported
  Plugins, Mobile Alternate Link). Target Size, Content Not Sized Correctly and Illegible Font
  Size need a rendered page: in JavaScript mode the browser probe measures them (see JavaScript
  rendering below); in Text Only mode they are left out.
- Accessibility: the original runs an open rule engine on the rendered page. We run the rules
  that the HTML alone can decide (72 of them), with the original's rule names; rules that need
  layout (region, scrollable regions, links in text blocks, focus order) are not run, and the
  accessibility scores are left out. Contrast and target size are run from the browser probe in
  JavaScript mode only; Text Only mode does not run them. Each rule's WCAG level
  follows the rule catalogue; filter order (levels, then rules by level) is estimated. Elements
  under `inert` count as unfocusable.
- Custom Search: modes Contains / Does Not Contain, text (case-insensitive unless "Case
  Sensitive") or regex, searched in HTML, Page Text, Page Text No Anchors, HTML Head, HTML Body,
  the elements an XPath finds, or the text of the content area (Configuration › Content › Area). In a regular
  expression, here and in extractors, the dot matches line ends too; a search sees every line end as `\n` (jar). The column holds the number of matches; Does Not Contain holds 1 when there is none.
  Bulk Add makes a search of each line, named after its text or numbered under one name (jar).
- Searches and extractors need different names and something to look for; at most 100 of each (jar).
  An AI prompt that reads an extractor or a JavaScript extraction follows it when the list changes.
- Custom Extraction: XPath, CSSPath (optional attribute) or Regex (the groups that matched, joined
  with nothing in between, or the whole match when there is no group; jar); HTML element, inner HTML, text or function value. Up to 10 values per page,
  one column each ("Name 1", "Name 2"…). The globe button of an XPath or CSSPath
  extractor opens the visual extractor.
- Visual Custom Extraction: a page is opened in a browser without a window, with the user-agent, headers, logins and
  rendering settings of the crawl, and its picture is shown. A click suggests paths to the element, likeliest first
  (its id, its class, its other attributes, then its place), and fills the extractor in; Ctrl+click (⌘ on a Mac) opens a
  link. The page hears of the click, so a notice in the way can be closed, but nothing leads the page away. Rendered HTML
  and Source HTML show the page as a tree to search and pick from. What the extractor finds is marked, and listed for
  both. An attribute that was chosen stays while the next element has it. Previous and Next skip Regex and Function
  Value, which have no element. OK keeps the changes. Unlike the original, nothing is written into the page, and places
  among siblings are `:nth-of-type`, which finds the element that was clicked where its `:nth-child` finds another.
- Issue kinds and priorities for the Validation and Mobile filters are
  estimated.

## JavaScript rendering, the JavaScript tab and the Spider configuration pages

- **Rendering** (Configuration > Spider > Rendering): Text Only (default) or JavaScript. JavaScript mode
  drives an installed Chrome or Chromium over its remote debugging protocol, with our own client
  (`crates/engine/src/cdp.rs`).
  - The browser runs without a window, with a fresh temporary profile that is removed when the crawl
    ends.
  - Each page gets its own tab and connection.
  - The browser is looked for in its usual install places, or at the path in `CRAWLCRAFT_CHROME`.
  - If no browser starts, the crawl doesn't start and says why.
- Each internal HTML 2xx page is fetched as before, then loaded in the browser. The rendered DOM
  (`outerHTML`) is the page that gets scanned. The original HTML's title, H1, meta description,
  canonical, meta robots and word count are kept for comparison. Render Wait: Page Load, Fixed
  Timeout or Network Idle (the original's default; AJAX Timeout 5 s, 1–300 s). Network Idle means no
  new requests for 0.5 s, at most the timeout; the 0.5 s is estimated.
- Flatten Shadow DOM and Flatten iframes (both on, our choice): a page holding shadow roots or
  iframes is read from the browser's own picture of it (`DOMSnapshot.captureSnapshot`) instead of
  `outerHTML`, so closed shadow roots are read too. Nothing is added to the page for it.
  - A shadow root's content stands in its host, with what its slots show in them. A host's child no
    slot shows isn't read, as the page doesn't show it either. On such pages `<template>` content
    isn't read either.
  - The body of an iframe from the page's own origin (or without an address, `srcdoc`) follows the
    iframe, its links resolved against the iframe's address. Its head is left out, and so
    are `meta`, `base`, `title` and `link` in its body: they aren't the page's. A shadow root's
    `meta`, `base` and `title` are left out for the same reason. Other origins' iframes are left out.
  - The content then counts everywhere: links, headings, word count, custom extraction, the saved
    archive. The JavaScript tab counts it as added by JavaScript.
  - Without a browser snapshot the page is read as before.
- Window size presets: the original's 17, in its order, with width, height, scaling factor, mobile,
  touch and resize-to-content (see "Configuration dialog" below).
- **Departure from rule 11 (apps SHOULD be Rust only):** a small measuring script (`PROBE` in
  `crates/engine/src/render.rs`) runs inside the page being rendered. A browser exposes layout,
  computed font sizes and colours only to page script, so there is no Rust-only way to measure
  them. It runs only in JavaScript mode, in the crawled page, never in our own UI. It counts:
  - tap targets under 24×24 px (Target Size; a11y `target-size`, WCAG 2.2 AA);
  - the share of text under 12 px (Illegible Font Size above 40%);
  - content wider than the viewport (Content Not Sized Correctly);
  - text below the WCAG contrast ratio (a11y `color-contrast`, WCAG 2.0 AA; 4.5:1, or 3:1 for large text).
  The limits follow Lighthouse and WCAG.
- **JavaScript tab filters**, in the original's order:
  - "Only in Rendered HTML": absent from the original HTML, present after rendering.
  - "Updated by JavaScript": the first value differs.
  - Canonical Mismatch: the first canonical differs.
  - Noindex and Nofollow Only in Original HTML.
  - Contains JavaScript Links: hyperlinks found only after rendering.
  - Contains JavaScript Content: rendered word count above the original's.
  - Errors, Warnings and Chrome Issues come from the console, exceptions and DevTools Audits issues.
- **Columns:**
  - Word Count Change = rendered − original.
  - JS Word Count % = the change (if positive) as a share of the rendered count.
- **Lower tabs added:**
  - Rendered Page (screenshot) and Chrome Console Log.
  - Cookies (Set-Cookie headers).
  - Duplicate Details (exact hash or ≥ the near-duplicate threshold).
  - Structured Data Details, PageSpeed Details and Accessibility Details.
  - View Source shows the original and rendered HTML side by side (see "View Source tab").
- The Spider pages now live in the configuration dialog (next section).

## Dashboard (from a static reading of the original's layout file, stylesheet and classes)

- **Our choice:** while the Dashboard tab is shown it has the window to itself; the right (overview) pane and the lower (details) pane step aside and come back at their sizes on any other tab.
- **Our choice:** the board never scrolls sideways: the columns in use are stretched or squeezed to its width (cells stay 50 px tall). Only a window so narrow that cells fall under half their width still scrolls.
- **Board:**
  - A free grid of 50 px cells, at least 20 columns wide; it grows to the last used row + 6, at most 120 rows.
  - The background is #f2f2f2 with a dot every 25 px (radius 1.5, #dcdcdc).
  - Widgets are moved by the header and resized from the 8 edges and corners. Positions snap to whole cells, and a widget is at least 150 × 100 px.
  - While dragging, the widget is tinted green where it may land and red where it would overlap.
- **Widget look:**
  - Fill #f9f9f9, 1 px #d0d0d0 border, radius 5, shadow on hover.
  - A bold 13 px title in a header with a rule under it.
  - The selected widget gets a 2 px outline in the accent colour #73b72b.
- **Header buttons**, shown on hover, in order: Configure widget, Duplicate widget, Remove widget, Open the tab behind this widget (only where there is one), Lock widget in place. A locked widget can't be moved or resized, and keeps showing its lock.
- **Default board** (as the original's `default_layout.json`, as `col,row,cols,rows`):
  - URLs Crawled 1,0,5,4; Internal 7,0,5,4; External 13,0,5,4;
  - Issues 19,0,5,4; Warnings 25,0,5,4; Opportunities 31,0,5,4;
  - Crawl Audit 1,5,8,7; Response Times 10,5,8,7;
  - Internal doughnut 1,13,8,8; Response Codes doughnut 10,13,8,8;
  - Issue List 19,5,17,16 (all types and priorities, top 50);
  - Crawl Depth 1,22,35,10.
- **Widget kinds**, in add-menu order with keys 1–9, 0, -: Chart, Counter, Percentage, Overview Tables, Crawl Total, Crawl Progress, Issue Count, Issue List, Crawl Audit, Segments Chart, Non-Indexable Status. Segments Chart draws any of the Segments tab's views.
  - Overview Tables: a chart or a table. Summary is a table only.
  - Non-Indexable Status: a doughnut or bars in the original's per-reason colours: Canonicalised #6d7bba, noindex #abb7d8, robots.txt #848484, No Response #ff8d8d, Redirected #fcbb31, 4xx #c92d2d, 5xx #7c1414. The other three reasons take the next colours of our palette.
- **Settings:** Title, then per kind:
  - Tab and Filter, plus As a Percentage Of for Percentage.
  - Show (Internal & External / Internal / External) for the response code chart.
  - Overview and View; Summary Item; Progress Item; Issue Count.
  - Issue Type, Issue Priority and Show Top.
  - Details; Reasons and Graph Type.
- **Toolbar and floating buttons:**
  - Toolbar: a layout picker (New, Duplicate, Rename, Delete, Export, Import), then Save Image, Auto Arrange, Clear Widgets and Restore Default. The last two ask first; Undo brings the widgets back.
  - Floating at the bottom right: a 76 px round add button (faded when nothing fits) and a 40 px round undo button.
- **Layout names:** the first new layout is "My Dashboard", later ones "New Dashboard". Layouts are saved in the settings folder (`dashboard.json`) and exported or imported as `.json` in our own format.
- **Ours or estimated:**
  - Auto Arrange keeps a one-cell gap, as the default board does.
  - Save Image keeps the visible part of the board, not the whole scrolled board.
  - Crawl Name and APIs show "-": crawls aren't named and no APIs are connected yet.

## Configuration dialog and menus (from a static reading of the original's classes and resources)

- **One dialog**, "Crawl Config": a searchable tree of pages on the left (140–305 px wide), the page on
  the right under its title ("Spider › Crawl"), a short introduction and a separator. Insets 10 px,
  spacing 15 px. Every Configuration menu item opens the dialog at its page. Group pages (Spider,
  Content, Exclude, Custom, Authentication) list links to their pages. The tree is the
  Configuration menu, in its order.
- The footer reads "Valid config", or "{n} unresolved error(s)" in red. OK is blocked while there are
  errors: an invalid Include, Exclude or rewrite regex, or an invalid URL under Crawl These Sitemaps.
  Tree rows show an error mark and a changed-from-default mark. Our marks are "!" and a green dot;
  the original's glyphs were not read.
- While a crawl is running or loaded, the pages are read-only, with a Clear Crawl action that asks
  first, as in the original. Speed stays editable; this is estimated. Our choice: settings that only
  change how results are read stay editable too, and apply to them at once: the Duplicates page,
  Preferences except Soft 404 Phrases (read as each page is crawled), and on Advanced the two
  Ignore switches and Respect Self Referencing Meta Refresh. The rest of those pages is greyed out.
- The dialog opens at 960×660. The original only restores the last size, so this size is estimated.
  Our intro texts are our own words.
- **Bordered sections**: the title sits on the border; padding is 15/10/10/10 and the outer margin 5.
  Sections flow side by side and wrap as the window narrows.
- **Crawl page:**
  - Resource Links and Page Links use a Crawl/Store grid, see "Crawl and Store".
  - New settings: Crawl All Subdomains (every subdomain of the start host is internal), Follow
    External "nofollow", AMP (queue `rel=amphtml`; off by default as in the original), and Crawl
    These Sitemaps (sitemap URLs, one a line).
- **Limits page:**
  - Limit Crawl Total (default on, 5,000,000), Crawl Depth, URLs Per Crawl Depth (1000), Max Folder
    Depth (5), Number of Query Strings (5) and Crawl Total Per Subdomain (1000). Each is a checkbox
    with its value; the defaults are the original's.
  - Max Redirects 10 (1–20), Max URL Length 10000 (0–10000), Max Links per URL 10000 (1–50000), and
    Max Page Size 50000 KB (KB = 1000 bytes).
  - The limits apply to internal URLs as they are queued.
  - Folder depth counts the folders in the path (`/a/b/page` has 2). Query strings count the
    parameters. Both readings are estimated.
  - Limit by URL Path is shown disabled.
- **Rendering page:**
  - Render Wait defaults to Network Idle. AJAX Timeout is disabled for Page Load.
  - The 17 window presets come from the original, in its order. The scale of 1 is estimated.
  - Editing a preset's values switches it to Custom.
  - Scaling Factor and Touch Enabled are applied through DevTools emulation. Rotate swaps width and
    height.
  - Resize to Content grows the window to the page height (at most 16000 px) and waits Window Resize
    Time (1–300 s) before the screenshot.
  - JavaScript Error Reporting is off by default, as in the original.
  - Flatten Shadow DOM, Flatten iframes and Archive Website are disabled.
- **Advanced page:** the original's 18 rows, in order. 5xx Response Retries (default 0) retries 5xx
  answers. Connection Failure Retries ranges 0–20. Rows this version doesn't do are disabled.
- **Preferences page:**
  - The original's sections: title and description widths as Min/Max × Pixels/Characters, Links,
    and Other.
  - Soft 404 Phrases are editable; the default list is our own, in English and Turkish, and Reset
    to Default puts it back. A page answering 200 is a soft 404 when a title, a heading (h1 to h6)
    or, under 500 words, its content text holds one of them, upper or lower case, or when its
    address ends in /404 (jar).
- **robots.txt:** Settings and Custom Robots; see "robots.txt".
- **URL Rewriting:**
  - Discovered links are rewritten before they are queued and recorded. The start URL is rewritten
    too.
  - `www.` is added only to a domain without a subdomain (jar), never to an IP address.
  - Normalisation: `www.` and Trailing Slash, each None/Add/Remove (estimated options); Convert
    HTTP to HTTPS; Lowercase discovered URLs. Percent Encoding Mode is disabled.
  - Remove Parameters drops query parameters by name.
  - Regex Replace rules apply in order, to the whole URL (`replace_all`), with Case Insensitive as
    an option. A Test box shows the result.
  - The order is estimated: HTTPS, www, trailing slash, parameters, lowercase, then regex.
- **Include / Exclude:**
  - One regex a line, searched for anywhere in the URL: `/blog/` is enough; `^` and `$` tie a pattern to the
    ends (jar). Up to 0.1.8 a pattern had to match the whole URL; patterns written so still work.
  - Exclude applies to every URL. Include applies to internal URLs. The start URL is always crawled.
    Both scopes are estimated.
  - The tester shows "Included ({pattern})", "Not Included", "No Includes configured", or
    "Input URL invalid" (and the Exclude equivalents).
  - Exclude › Link Paths: see "Exclude Link Paths".
- **CDNs**: listed hosts (or URL prefixes) count as internal. An entry that is no address keeps OK from
  saving. The test says whether a URL is internal for a start URL, with the list and Crawl All
  Subdomains as they are set (jar).
- **Speed:** Max Threads; Limit URL/s with Max URL/s (default 2.0, estimated), spaced across all
  threads. Auto Throttle: see "Speed".
- **User-Agent:**
  - Presets, HTTP Request User-Agent and Robots User-Agent.
  - The presets are the original's 43 names, in its order, after our own "CrawlCraft" (the
    default). The user-agent strings are public strings for those agents.
  - Picking a preset fills both fields. Any other text shows "Custom".
  - robots.txt groups are matched against the Robots User-Agent.
- **HTTP Header:** extra request headers (Add, Reset to Default), sent with page, robots.txt and
  browser requests. Our choice: those whose name says they hold a key, password, token or cookie aren't saved
  with a profile or a crawl.
- **Authentication › Standards Based:** (read in the original's jar, as Forms Based is; notes in
  `rea-notes/authentication.md`)
  - "Allow standards based authentication" is on by default. A 401 answer is retried once with Digest (MD5 or
    SHA-256, the strongest offered) or Basic, for the nearest address (same scheme, host and port) the URL is at or
    below, else for its host. Pages rendered with JavaScript get the same.
  - A site whose password isn't known, or was wrong, is asked about in the window while the crawl goes on. With
    an answer, its 401 URLs are crawled again; Cancel leaves them, and the site isn't asked about again.
  - Not answered: Negotiate and Kerberos.
- **Authentication › Forms Based:**
  - Add opens the login page in a Chrome window with a profile of its own, and the person logs in there. Done
    keeps all its cookies, and the localStorage and sessionStorage of the site it shows then. Logging in to the
    same site again replaces its login.
  - The crawl starts with those cookies, whatever Cookie Storage says; that decides about the ones set later.
    Pages rendered with JavaScript get the storages too, only on that very site.
- Passwords and logins are kept in memory, unless sign-ins are remembered (see Settings, Storage Mode). (The original
  can export them to an encrypted file that the command line and scheduled crawls take, and load one at every start: jar.)
- **Profiles:**
  - The configuration saves and loads as JSON (serde), without passwords. Missing settings take
    their defaults.
  - Import/Export and Set Current as Default / Clear Default are on the page. Configuration >
    Profiles has Load, Save As, Save Current Configuration as Default and Clear Default
    Configuration.
  - The default is `default_config.json` in the settings folder and loads at start.
  - Commands `config.load` and `config.save`; the CLI takes `--config FILE`, plus `--include`,
    `--exclude`, `--user-agent` and `--header`.
- **Menus**, in the original's bar order: File, View, Mode, Configuration, Bulk Export, Reports,
  Sitemaps, Visualisations, Crawl Analysis, MCP, Help. Each menu has the original's items,
  in order. Items this version doesn't have are disabled. There is no Licence menu, and no Licence
  or Memory Allocation page in Settings: CrawlCraft is open source, free, and a native app with no
  memory setting.
  - From the operator's screenshots of the original on macOS (database storage, its default):
    - **Application menu:** About, a separator, Settings ▸ (Settings ⌘, then a separator, then
      User Interface … MCP Server), Hide ⌘H, Hide Others ⌥⌘H, Show All, a separator and Quit ⌘Q. There is
      no Services item.
    - **File:** New ⌘N, New Window ⇧⌘N, Crawls… ⌘O, Open Recent ▸; Close ⌘W, Rename…, Delete;
      Import…, Import Recent ▸, Export…; Crawl Recent ▸; Scheduling ⌘T. Settings and Exit appear in
      File only on other systems.
    - **Configuration** opens with Crawl Config ⌘; (the dialog at the last page shown) and a
      separator. There is no JSON Config item.
  - What works here:
    - New clears the crawl.
    - Export… saves the whole crawl (every URL with all its data, the links, sitemap facts, the
      list-mode order, the start URL, mode, configuration without passwords, when it started and
      how long it took) to one `.crawlcraft` file: gzip-compressed JSON with a format name and a
      version, written next to the target and moved over it. It needs a paused or stopped crawl.
      Import… opens one in place of the current crawl when none is running; the window shows its
      mode, start URL and settings, the clock shows its own duration, and crawling URLs again
      works in it, fetching nothing already found. Another file, or one from a newer version, is
      refused and the current crawl stays. Import Recent ▸, Crawl Recent ▸ (start URLs, crawled
      again in spider mode) and Configuration › Profiles › Load Recent ▸ list the last ten, newest
      first, kept in `recent.json`; the system menu bar is rebuilt when they change. Open Recent is disabled only while the library is empty. `crawlcraft --open FILE` (or the file as the
      only argument), `crawlcraft-cli crawl --save FILE` and the MCP tools `crawl_save` and
      `crawl_open` do the same.
    - New Window starts a second copy of the app.
    - Settings ⌘, opens our Settings dialog at the page shown last; the items under it open it at
      their page. The dialog and Crawl Config share one layout (`pages_dialog.rs`), restyled to be
      more modern than the original's: a grey sidebar with a search field and the page list (the
      chosen page a rounded pill tinted with the accent, its name in bold, a red "!" on a page with errors, a
      dot on a changed one); a lighter page with the page name as a large title, one line on the
      page, then white rounded cards of settings, each setting a row with its name and a line of
      help on the left and its control on the right, on/off settings as switches; coloured notes
      (info, warning, success, error); a footer with "Valid configuration" or the error count on
      the left and Cancel and a green OK on the right (OK is off while there are errors). Escape is Cancel.
    - Every dialog opens centred on the window (`widgets::dialog`), as the original's do.
    - Our own look (not the original's): dialogs draw their own title bar (`widgets::Dialog`): a quiet
      grey bar with the title centred and a close button that lights up under the pointer; the bar
      moves the window and Escape closes it. Configuration and Settings pages are cards one under another, as wide as the page up
      to 760 points. A row has its name (and a line of help) on the left and its control on the
      right: a switch for on/off, a field, or a drop-down. Settings this version can't change are
      greyed-out switches that say why on hover. Crawl/Store tables are rows of switches under
      right-aligned column names, with "Always" or "—" where a cell is fixed. Group pages list
      their pages in a card, each with what it is for. All of it comes from `pages_dialog`.
    - Settings pages that work: User Interface (theme: Light, Dark, or System, which follows the
      computer and switches with it while the app runs, each chosen from a small picture of the
      window in its colours; accent colour from eight ready-made colours or a hue slider, with
      Reset to default; Focus mode, see below), Language (System follows the
      computer's language, or a fixed one), Network (an HTTP proxy with address, port and optional
      user name and password, for the crawl and the browser alike: an `http://` address is asked of the proxy itself,
      so its own errors show as the page's, an `https://` one goes through a tunnel; Use IPv4 only, on by default), Export Filename (a pattern with the
      tokens Date, Date and Time, Domain, Crawl Name, Project and Report Name, an example line and Reset),
      Storage Mode (two options: Crawl library, the default, which saves each crawl to a folder you choose, or Memory only) and Embedded Browser (find Chrome or
      Chromium, use a chosen file, or use none; used for JavaScript rendering and logging in) and Trusted Certificates
      (add PEM or DER files, one or more certificates each; each is listed with who it was issued
      to, its issuer and its expiry, and can be removed; crawls trust them on top of Mozilla's
      root list, so intranet sites signed by a private authority crawl over HTTPS; JavaScript
      rendering keeps the browser's own trust; Discover, see Certificate checks) and Notifications (a desktop
      notification when a crawl finishes or is stopped while CrawlCraft isn't the window in
      front, on by default, with a test button; e-mail, see E-mail about a crawl) and MCP Server (the read and
      write folders an AI assistant may use, Downloads unless chosen, the longest reply, and the
      client configuration that starts `crawlcraft-cli mcp` with them, to copy; it warns when the
      CLI isn't next to the app). MCP › Configure opens it; Start and Stop run the window's own
      server (see MCP server in the window).
      The CLI takes `--trust-cert FILE` for the same.
    - `crawlcraft-cli mcp --automation-read-root DIR --automation-write-root DIR` serves the
      crawler over MCP on stdio (craft-libs' craft-mcp-server) and refuses to start without both
      roots. Its tools start, wait for, pause, resume, stop and clear crawls (also list mode and
      sitemap lists), crawl URLs again or remove them, read and change the configuration (never
      passwords), and read the overview, the issues, a tab and filter's rows a page at a time
      (at most 1000) and every column of one URL; exports (tab CSV, links, XML sitemap, issues,
      overview) and profiles are written only inside the write roots, profiles read only inside
      the read roots (craft-mcp's Roots). A reply over `--max-response-bytes` (100000) is
      refused with a hint to ask for less.
    - Storage Mode also has Remember sign-ins and keys, off by default (ours). Off, all of them last until CrawlCraft
      quits. On, the sites' passwords and logins, the API keys, the Google sign-ins and the passwords of the e-mail
      account and the proxy are kept in the file `sign-ins` in the settings folder, encrypted with AES-256-GCM. Only the
      system's password store has the key: Keychain, Credential Manager or the Secret Service.
      - A new window fills in what it has none of; what is entered or signed out of later is written within a second or so.
        Another window's changes stay.
      - Scheduled and other headless crawls have them too. A system that doesn't give the key within a minute is a warning in
        the history, and the crawl goes on without. The command line and the MCP server don't read them.
      - An AI key is kept with the server it was entered for, and given only to settings that name the same one.
      - Turning it off deletes the file and its key; closing the window waits for that, and a start with it off deletes what is
        left, unless the settings couldn't be read. A file that can't be read is never written over.
      - The ChatGPT sign-in isn't in it: each use ends the permission before, so two programs would sign each other out.
    - The settings are kept in `settings.json` in the settings folder; the proxy password isn't
      in it. The language keeps its own file; choosing System deletes it.
  - Scheduling is the only File item that is disabled. Saved crawls (Crawls…, Close, Rename, Delete, Import, Export) are enabled.
  - Start, Pause, Stop and Clear are no longer in File (the original has them only on the toolbar).
  - Stop doesn't wait for the answers under way: they are cut off, and those URLs count as not crawled.
  - The old Scope menu is gone: Crawl Outside of Start Folder on the Crawl page sets it.
  - What can be picked when (jar): exports, reports, Crawl Analysis and Close need a crawl that stands still; New, Crawls,
    Rename, Delete and the sitemaps wait until a running one pauses; modes, imports, recent crawls and loading a
    profile until it ends. Ours: New Window and Exit always work (the original turns the whole File menu off).
  - Crawl Analysis has the original's Stop, always off: our analysis runs in one go (#100).
  - Bulk Export keeps our per-tab exports; its structure doesn't follow the original yet.
- The desktop app takes `--config-page ID` and `--settings-page ID` to open those dialogs at a page (for screenshots).


## Tab strips and the overview tree

- From the operator's screenshots of the original:
  - The tab strips (main tabs on the left, overview tabs on the right, detail tabs at the bottom)
    scroll sideways with the mouse wheel or trackpad when the tabs don't fit.
  - Choosing a main tab selects that tab's "All" row in the Overview tree and shows its graph.
  - Our choice: the graph is a way in, too. A click on a ring slice, a legend line or a bar opens
    that filter in the main table (and selects its row in the tree); under the pointer a slice
    grows a little and shows its count and share. Dashboard chart widgets do the same.
- What we do:
  - A vertical wheel also scrolls a strip sideways (estimated).
  - A newly selected tab is scrolled into view (estimated).
  - Our own look (not the original's filled tabs): tabs are plain labels with a soft rounded
    highlight under the pointer; the selected one is bold with an accent line on the content's
    side. Labels are measured in bold, so choosing a tab doesn't move the others.
  - A chosen row (main table, overview tree, dialog page list) is a soft tint of the accent
    (`Theme::selection`) with the text in its usual colour, readable with any accent; a test
    checks 4.5:1 for several hues in both themes. Progress bars have round ends.
  - Tables and the overview tree are roomier than the original's (rows 25 pt, header 28 pt,
    10 pt cell padding): no vertical grid lines and no stripes, only a faint rule under each row,
    a faint highlight under the pointer, small bold muted column names with short dividers, and
    muted row numbers. Search fields have a magnifying glass and rounded corners; the main table
    has a faint frame, not the accent. Bars and their controls are taller and centred.
  - When the main table's tab or filter changes, the tree opens that tab's group, selects the
    matching row and scrolls it to the middle (the scroll position is estimated).

## Table selection, context menus and the Response Codes scope

- From an observer's behaviour specification of the original (crawling our own generated test site):
  - The main table selects with click, shift-click (a range) and command-click (one more row);
    the arrow keys move the selection and the lower window follows. Command+A selects every
    row; Command+C copies the selection as tab-separated text without a header. The table's
    "Selected Cells" counter counts the selected rows.
  - A double-click shows the cell's whole value in a small box that can be selected and copied.
  - With several rows selected, the lower window's link tabs list the links of all of them one
    after the other, repeats kept. The lower window's Export writes all those rows, whatever is
    selected inside it. The main table's Export writes the whole filter, not the selection.
  - A right-click on the main table offers copying, opening in a browser, crawling again,
    removing, exporting the selected URLs' lower-window tables, and links to outside services.
  - Response Codes has a second list, only on that tab, that picks internal and external URLs,
    internal only or external only; the filter list then shows the same checks for that side.
    In the Overview tree the tab holds three groups: both, internal, external.
- What we do (ours or estimated):
  - Our menu wording is our own; the outside services are public pages opened with the URL.
  - A right-click outside the selection selects that row alone; inside it, the menu acts on the
    whole selection. Remove works when the crawl is paused or stopped; removed URLs keep their
    "seen" mark, so the crawl doesn't fetch them again. Crawling again replaces a URL's row and
    its outlinks, at the depth it was found, and crawls new links it finds.
  - A pick in the scope list keeps the check (Client Error stays Client Error); a check the
    side doesn't have (redirect chains outside the site) falls back to that side's All.
  - Changing the tab, filter or search keeps only the selected rows still shown.
  - The lower window shows at most 5,000 link rows; its Export writes all of them.
  - Its tables sort by the column that is clicked, the other way round on the next click: empty cells,
    numbers by value, then texts. Of a longer list of links the first 5,000 in that order are shown. An export
    keeps the crawl's order.
  - During a crawl the cross-page analysis, the filter counts and the table rows are worked out
    again at most once a second (on a 1,389-URL test crawl one recount took about 18 ms). They
    used to be worked out every frame, which made the window lag on bigger sites.

### Right-click menus (jar: the context menu classes; the wording is ours)

- The entries and their order are the original's, also what makes an entry appear. `crates/ui-egui/src/url_menu.rs`.
  - A URL of the old AJAX scheme is copied and opened in either of its two forms.
  - Request API Data lists the APIs that are set up, and isn't there without one.
  - Opening takes 50 URLs at most and asks from 10 on. Remove always asks.
  - Check Index searches Google for `site:` and Yahoo, Bing and Yandex for `url:`. Other Domains on This IP looks
    up the site's address and searches Bing for it.
  - In the tree view, a line with others below it opens or closes them all; a site's line also to a level.
- Open Archived Page in Browser opens the saved file. Only a copy whose name ends in `.html` or `.htm` is offered
  (ours): the site chooses the other endings, and the system could run such a file.
- Export > Crawl Path: the links that lead to the URL from pages one level above, then the links to those, up to
  where the crawl began, with an empty row between two levels. What a redirect leads to has the depth of the URL
  that redirected here, so that link is followed on the same level (ours). A URL no page one level above links to
  is listed as an orphan: with every page that leads there, at any depth.
- Links show their place in a browser window or in View Source. The element is the one with the link's path and
  target, else the first with its target, else the first at its path (estimated).
- With several links selected the original offers Copy alone; opening and crawling them again stay (ours).

### Columns of the main tabs (jar: the column lists and column classes)

- A tab's columns stand in the original's order (`crates/core/src/columns.rs`). Response Codes, Content and JavaScript
  have other columns for some filters: the robots.txt filters show the matched line, a title filter both versions of
  the title, Low Content the word count.
- What a page can have several of gets as many columns as the crawl's pages need, at most: 2 titles, H1s, H2s,
  canonicals, pagination links and meta refreshes; 20 descriptions, keywords and robots tags; 30 structured data types
  and features; 500 hreflang entries. A width and the sort stay with their column when the others change.
- Filters for duplicates open sorted, so that equal ones stand together: by the first title, description, keywords, H1
  or H2, by the card's title or description, Exact Duplicates by hash and Near Duplicates by the closest match, the
  highest first (jar). A sort the user picked stays instead while its column does.
- Numbers stand on the right, and so does Readability, which sorts from Very Easy to Very Hard (jar).
- % of Total: the unique inlinks over the site's HTML pages that answered 200. Folder Depth: the folders in the path.
  Text Ratio: the body text's characters over all of the HTML's. The unique JS counts are links only the rendered page has.
- Redirect URL and Redirect Type are of what sends the visitor on first: HTTP, HSTS, an HTTP refresh or a meta refresh.
- **Our extras**, after the original's: status and alt text in Images, sitemap counts in Sitemaps, the formats and
  parse errors in Structured Data, the viewport in Mobile.
- The `Link` response header of the site's own 2xx answers (jar): its canonical, `next`, `prev`/`previous` and `alternate`
  links with a `hreflang` have columns and link types of their own ("HTTP Canonical") and count in the filters after those
  of the HTML. Only the first canonical counts; with `hreflang`, `lang`, `media` or `type` it is an invalid one instead.
  The Canonicals tab holds PDFs too.
- The `xhtml:link rel="alternate" hreflang` elements of a sitemap entry count for the page the entry lists, whichever of
  the two is read first (jar): they have columns and a link type of their own ("Sitemap Hreflang"), stand after those of
  the HTML and the header, and count in every Hreflang filter. They are crawled with Hreflang › Crawl on.
- **Not yet:** response header columns, image dimensions, choosing columns with the "+".

## App identity on macOS

- From the operator's screenshots of the original:
  - The window title is centred, with the app icon in front of it.
- What we do:
  - The top bar's mark is our app icon (the engraved toad, `assets/app-icon`) beside the two-tone name.
  - The title bar has our icon before the title. It is the document icon of a window that represents
    the running program, so Cmd-clicking it shows that program's path.
  - The binary records SDK 15 (`apps/crawlcraft/build.rs`): binaries built against newer SDKs get
    AppKit's newer title bar, which puts the title on the left.
  - `scripts/macos-bundle.sh` wraps the binary in `CrawlCraft.app`, so the Dock and the app
    switcher say "CrawlCraft" (a bare binary shows its lowercase file name). Run the app from
    `target/debug/CrawlCraft.app/Contents/MacOS/crawlcraft`.
  - The bundle declares `.crawlcraft` files as its own, so the Finder opens a saved crawl with it, in the window that is
    there. As with Import, a crawl under way or paused has to be stopped first; the status bar says so.

## Updates

- Help › Check for Updates and Help › Auto Check for Updates (on by default) are enabled.
  - The automatic check runs once at each start of a release build.
  - Debug builds check only when asked, or with `--check-updates`.
- **The check:** it reads GitHub's latest published release of `ByEzel93/CrawlCraft` and compares
  the versions as numbers.
  - A version the person skipped doesn't prompt at start.
  - The preferences are kept in `updates.json` in the settings folder.
- **The install:**
  - The file must be the release's own download.
  - `SHA256SUMS.txt` must be signed with the owner's key (`SHA256SUMS.txt.sig`, Ed25519), and the file's SHA-256
    must match it. The file names hold the version, so an older release's signed sums don't fit a newer one.
  - On macOS, the app copied from the disk image must carry our bundle id and the release's
    version before it replaces the running `CrawlCraft.app`.
  - On Windows, old files are renamed to `.old` and removed at the next start.
- The dialog's layout and wording are our own (estimated, not taken from the original).

## Reports menu

- Hreflang: All hreflang URLs has each entry, the page's own too; the four return link reports have the page, the
  other URL, the address expected and the languages, with the original's columns. Pages are those of the Hreflang tab.
- Our choice: each report is written straight to a CSV or Excel file in the downloads folder (named by
  the export file name setting), like Crawl Overview; the status bar says how many rows.
- Crawl Overview, its sections in order, from the class files: the site and the dates, times and duration of
  the crawl and the report; counts as a share of the URLs encountered, then as a share of the URLs in the
  results; every tab's filters; pages by depth; the 20 pages with the most unique inlinks; response times.
  - Total URLs Crawled leaves out what robots.txt blocked, here and in the Overview tab.
  - Pages are internal HTML pages with a 2xx response, and the depth and inlink shares are of their number.
  - Last Modified is when a URL's result last changed. Files saved before 0.1.10 have the time they were saved.
  - In list mode Site Crawled says List (ours). The Total URLs Description wording is ours.
- Orphan Pages lists each URL with what knows it, GA4, GSC or SITEMAP (jar). Addresses only Google Analytics
  knows, that weren't crawled, are listed without a scheme.
- Chain reports, from the class files: a chain starts at a URL that no other URL redirects to (or names as its
  canonical, for a canonical). Two URLs that lead to each other are listed from the lower address.
  - "All Redirects" has every chain of one step or more, the others two or more or a loop. "Redirects to Error" has
    those that end in 4xx, 5xx or no response, but not in a URL robots.txt blocks.
  - Redirects are HTTP, HSTS, JavaScript, meta refresh and HTTP refresh. 302, 303, 307 and the two refreshes make
    "Temp Redirect in Chain" true. A chain of more than one type is Mixed.
  - A row is one link to the first URL: its source, alt text, anchor text, path and position. One without links has a
    row too. Ten steps have columns, and a loop ends in "Loop Detected".
  - The final address of a loop is the URL after the one that came back.
  - In list mode there is a row for each uploaded URL, in upload order, whether it redirects or not, and no source.
  - Ours: a loop of three or more URLs that nothing leads into is listed from its lowest address, and a chain is cut
    after 64 steps. A redirect without a target isn't listed.
- The accessibility, structured data, PageSpeed, coverage, console and cookie reports have the original's columns
  (jar). The accessibility ones have the priority the person gave a rule and leave out those switched off. Ours: the
  Occurrences of a structured data problem, the SameSite of a cookie, and Rich Results Features, which has a row for
  each feature of a page with its counts where the original has a column that says "detected".
- Our choice: summaries (console, accessibility, headers, cookies) count a URL once per message,
  rule or header; a cookie is told apart by its name, domain (the page's host when it sets none)
  and path, and counts every Set-Cookie of it. The header summary doesn't show the values of cookies and keys.
- Our choice, for every CSV file: a cell of crawled text that a spreadsheet would run as a formula (it begins with
  `=`, `+`, `-`, `@`, a tab or a carriage return and isn't a number) gets a `'` before it.

## CSV and Excel files

- Every export of a table takes either format: the window by Settings › Export Filename, Multi-Export and a scheduled
  task by their own choice, the command line by `--format`, and an agent by the ending of the path it gives.
- From the original's class files, for Excel: a full sheet (1,048,576 rows) goes on in another under the same headings;
  sheets are named by number and export; a percentage is a number shown as one; blank cells stay empty; a text over
  32,767 characters is replaced by a note; more than 16,384 columns is an error. One Workbook puts every table of a
  Multi-Export in one file.
- Ours: any cell that is a plain number (no zeros in front, 15 digits at most) is stored as one, crawled text too; the
  original does so for its number columns only. Text is never a formula, so it gets no `'` in front.
- Not there: writing the old `.xls` format, which holds 65,536 rows and 256 columns.

## Crawl library (File › Crawls, Storage Mode, Crawl Retention)

- The original's default "database storage" keeps crawls on disk and lists them in File › Crawls.
  Our choice: crawls are still held in memory while they run, and with "Crawl library" storage
  (the default) each one is saved as a `.crawlcraft` file in the library folder when it stops or
  pauses, and when the window closes. `library.json` next to the files holds each crawl's name,
  start URL, mode, save time, URL count, size, status, project, lock and the version that saved it,
  so the list opens without reading every file; `projects.json` holds the projects. Crawling more
  than memory holds is not part of this.
- File › Crawls is a tree, newest first: projects (open at first) with their crawls, and the crawls
  in no project. Over it: Collapse All, Expand All, read again, a search in project names, crawl
  names and URLs, and the filters Mode, Status, Run as and Trigger, each choice with how many crawls it
  leaves given the other filters. With a filter or a search, projects without a match are left
  out, and a project found by its name shows all its crawls. Under it: crawls shown and in all,
  projects, space used and free. Trigger tells crawls a scheduled
  task started from manual ones (jar); it stays with a crawl saved again later, and one an older version saved counts as
  scheduled when it was crawled without a window (ours). Compare, a button and in the row menu, compares the
  two crawls selected (jar) and shows them in Compare mode; the crawl shown is saved and closed for it (ours).
- Status: Running (crawled without a window now), Paused, Finished, Interrupted (stopped with URLs left) or Unknown (saved by a version
  that didn't note it). % Complete is URLs crawled of those found, cut to two decimals. Headless
  is a crawl saved without a window (by an agent).
- Version: a tick for this version, an arrow for an older one, "!" for a newer one, "?" for unknown.
- Enter or a double-click opens a crawl (Enter folds a project), Delete asks and then deletes.
  Crawls dragged onto a project, or onto a crawl in it, move there; onto a crawl in none, out of it.
  The row menu can also open a crawl in a new window, copy it, export it and copy its id. A
  project is deleted with its crawls, except the one that is being crawled.
- A locked crawl, and every crawl in a locked project, is never deleted by Crawl Retention.
  Deleting it by hand still works. Open Recent lists the ten newest. File › Close saves and
  clears; Rename... and Delete act on the crawl shown once it is in the library.
- Crawl Retention: Never (default), 30 Days, 7 Days or Custom (days). It applies at start and as
  soon as the setting changes, by last save time; locked crawls and the one open are never deleted.
- A paused crawl can be saved, opened later and resumed (jar). Ours: the file keeps the URLs still to be crawled, those
  under way included, and the others the crawl knew of, so nothing is crawled twice and the limits count on from where they
  were. Cookies, robots.txt files and answers the APIs still owed aren't kept: the first two are fetched anew, the last
  are asked for with Request API Data. Closing the window pauses a running crawl before saving it. A crawl that was
  stopped, or saved by an older CrawlCraft, can't be resumed.
- A headless crawl of a scheduled task can be paused and resumed from the row menu, by whatever window or agent (jar).
  With exports or an e-mail to make at the end, it is asked whether to make them now, from what was crawled so far. It
  has 5 seconds to take the request and 30 to start again; before its first page and while it saves or exports it can't be
  paused (jar; the first page ours). It counts as running until its exports and e-mail are done, so it can't be resumed before. Resumed, it
  runs without a window again, and makes the exports and the e-mail of its task at its end; the history has a line for
  each run, and Paused for one that was paused. A crawl shown in the window is resumed there.
- Ours: a headless run writes a note (`.<id>.run.json`: what it crawls, how far, its task) in the library folder and holds
  a lock (`.<id>.run`) while it goes on; a request to pause is a file (`.<id>.ask`) it takes away. So a run that is killed
  is no longer Running, and its crawl is again as it was last saved. A running crawl can't be opened, changed or
  deleted, nor its project renamed or deleted. Saved over from a window or by an agent, a paused one is no longer its task's.
  An agent can ask for the exports only when their folder is inside its write folders.
  Started from a terminal: `crawlcraft --resume-crawl <id> --library <folder>`.

## Graph colours

- Our choice: ring and bar graphs use distinct, saturated hues, each at least 3:1 against the
  graph in both themes (a test checks it); the earlier pale greens and lilacs were hard to tell
  apart. Response Codes graphs colour each class by meaning: blocked grey, no response rose,
  success green, redirect amber, client error red-orange, server error wine.

## Limit by URL Path

- Limits › Limit by URL Path: rows of a regular expression (searched for in the URL, as Include
  and Exclude are) and the most URLs it may match; Add appends a row (limit 100), × removes
  one, Delete All clears them. Internal URLs are counted when queued; once a rule's count is
  reached, further URLs it matches aren't crawled (a URL matching several rules counts toward
  each). The start URL isn't counted. An invalid pattern is named under its row, and the crawl
  refuses to start with it, as with Include.

## Non-descriptive anchor text list

- Preferences › Links › Non-Descriptive Anchor Text is editable, one phrase a line, starting
  from the 13 default phrases; Reset to Default puts them back. Anchors and phrases are both
  compared after lower-casing and trimming spaces and `" ' ! .` from the ends, so "Click Here!"
  matches "click here". The Links tab's non-descriptive filter uses the edited list. In the
  window it's set before a crawl (the configuration is locked while results are loaded); through
  automation (`config_set`) a change re-runs the analysis of the loaded results at once.

## robots.txt

From a static reading of the original's robots.txt classes and settings. `crates/engine/src/robots.rs`.

- Our choice: a robots.txt that fails because the server is in trouble (429, 5xx, a broken connection) is asked for
  again with the site's next URL, three times at most. Until then, and for a site without one, everything is allowed.
- **Which group counts:** the first one named exactly like the Robots User-Agent (case ignored), else
  `*`. Under our own name (the default) Googlebot's group is tried between the two, as the original
  does under its own.
- **Which rule counts:** the longest that matches; Allow wins a tie. `*` and a final `$` work, escapes
  are compared written one way, and a missing colon after Allow or Disallow is forgiven.
- **The file:** up to five redirects are followed and the first 500 KB are read. Anything but a 2xx
  answer means no rules. Each scheme, host and port has its own.
- **`Crawl-delay` is not followed**, as in the original, which doesn't read it either (jar). The speed is set under
  Speed (threads, URLs a second), and Auto Throttle slows down for a site that asks for it or struggles.
- **Settings page:** Respect, Ignore, or Ignore but report status; Show Internal and Show External URLs
  Blocked by robots.txt (both on). Hidden URLs are in no tab, filter or export.
- **Ignore but report** (`report_robots`, read only while `respect_robots` is off) crawls what is
  disallowed. Such a URL keeps its response, is also listed under Blocked by Robots.txt, and is
  Non-Indexable for that reason (`robots_disallowed`).
- **Custom Robots page:** a file for each site, read in place of the live one while its switch is on;
  an empty one blocks nothing. It isn't read when robots.txt is ignored. It can start from the site's
  file, and a path is tested as it is typed, with the deciding line.
- **Matched Robots.txt Line:** the line that blocks a URL, with its number, in Response Codes and URL
  Details. The column shows in the three robots.txt filters, as in the original.

## Percent Encoding Mode

- URL Rewriting › Percent Encoding Mode: None (escapes left as found), Uppercase (the
  default, jar) or Lowercase. The two modes write every `%xx` escape in the path, query and fragment with upper-
  or lower-case hex digits and decode escapes of characters that never need one (letters, digits,
  `-._~`), as RFC 3986 normalisation does, so `/caf%c3%a9`, `/caf%C3%A9` and `/%63af%C3%a9` are
  one URL. The host is left alone. It runs after query parameters are removed and before
  Lowercase discovered URLs and the regex replacements.
- robots.txt rules and the URL they're checked against are both compared with escapes written
  one way (upper-case hex, unreserved characters decoded, as RFC 9309 asks), so a rewritten URL
  is blocked by the same rules as before it was rewritten.
- A URL a sitemap lists counts as listed under its rewritten form, the one that is crawled, so
  URL Rewriting doesn't put a listed page under "URLs not in Sitemap".

## Respect Self Referencing Meta Refresh

- Spider › Advanced › Respect Self Referencing Meta Refresh, off by default. Off, every meta
  refresh that names a URL is listed under Response Codes › Redirection (Meta Refresh). On, a
  refresh that reloads the page itself (no URL, a `#fragment`, or a URL that resolves, against
  the page's `<base href>` when it has one, to the page's own) is taken
  as a reload and left out of that filter; a refresh to another page still counts. Directives ›
  Refresh lists both either way. The filter follows the switch at once for loaded results
  (estimated); the Indexability Status is the one settled while crawling.

## Indexability Status

- Read in the original's jar (`NonIndexableReason`, notes in `rea-notes/indexability.md`). The first of
  these that holds is the only reason given: Max Page Size Exceeded (an HTML page over the limit),
  Blocked by robots.txt, No Response, Redirected (a 3xx answer, or a meta or HTTP refresh to another
  URL), Self Referencing Meta Refresh (only while it is respected), Client Error, Server Error.
- A page with none of them can have several of: Canonicalised, noindex (or `none`), Unavailable After.
  They are joined with a comma, and segments and the dashboard count the page under each.
- Our choice: Google's own directives count too. A `<meta name="googlebot">` is read like `robots`, and a
  `googlebot:` prefix in a meta or X-Robots-Tag directive (`googlebot: noindex`) applies to the page. The prefix
  covers only the directive it is written before, up to the next comma. Other agents' prefixes are ignored.
- Unavailable After: the date of the `unavailable_after` directive has passed. It is read as ISO 8601
  or as day, month name and year; without a time the day's end counts, without a zone UTC.
- Directives count for files that aren't HTML too, from their X-Robots-Tag. The Directives, Custom JavaScript, AI and
  Validation tabs hold every internal URL that answered 2xx, whatever its type; the other page tabs hold HTML only.
- A refresh header that names the page's own URL still counts as Redirected (estimated).

## Crawl and Store

For each kind of link, Crawl requests the URLs it leads to and Store keeps the links, for the link
tables and the tabs built on them. With both off, links of that kind aren't read at all and don't
count toward Max Links per URL. Source: jar (`SpiderCrawlConfig`, the reader in `seospider.w`).

| Kind | Crawl | Store | What it is |
|---|---|---|---|
| Images | on | on | `img` and `amp-img` (`src`, `data-src`), and `srcset` when that is on |
| Media | off | off | `video`, `audio` and the `source` in them |
| CSS | on | on | style sheets, and fonts the page preloads |
| JavaScript | on | on | `script src` |
| SWF | on | on | `embed src`, `param name="movie"` |
| Internal Hyperlinks | on | on | `a href` to the site |
| External Links | on | on | `a href` elsewhere. Crawl off stops every external URL, whatever links to it |
| Canonicals | on | on | |
| Pagination | off | on | |
| Hreflang | off | on | |
| AMP | off | off | `link rel="amphtml"` |
| Meta Refresh | on | on | the `meta` tag; ours also takes the `Refresh` response header here |
| iframes | on | on | `iframe src`; a page of the site is crawled on from |
| Mobile Alternate | off | off | `link rel="alternate"` for `screen` with a `max-width` up to 640px |
| Uncrawlable Links | | off | see below |

- Internal Hyperlinks off still crawls the start URL and what the other kinds lead to.
- Without Store, the Images, Canonicals, Pagination and Hreflang tabs have nothing to show. A page's
  indexability still counts its canonical while that is crawled or stored.
- A refresh is followed as a redirect is: at the same depth, within Max Redirects, and in list mode
  with Always Follow Redirects.
- Uncrawlable links are addresses search engines don't follow: an `href` on an element that has none
  in HTML or SVG; a click handler or `javascript:` link that sets the location, uses the history or
  calls a router with the address written out; an Angular `routerLink`. Ours leaves out a
  `routerLink` whose element has an `href` too, since that link can be followed. They fill Links ›
  Pages With Uncrawlable Internal Outlinks, so that filter is empty until they are stored; they
  aren't inlinks.
- The AMP tab and the Mobile tab's Mobile Alternate Link read the page itself, whatever the switches
  say (our choice).
- With JavaScript rendering, Chrome doesn't load images, CSS, scripts or media whose Crawl is off.
  External files are still loaded when External Links is off; the original stops them too.

## Speed

From a static reading of the original's throttle and performance classes; the numbers are its
defaults, the code and wording ours. `crates/engine/src/throttle.rs`.

Settings: Auto Throttle (on), Rate Limited Retries (3), pause when a host stops responding (on), stop
when a Retry-After is over two minutes (on).

- A host that answers 429 or 503, or drops a connection, is held; other hosts go on. How long an
  answer takes is no signal.
- **Hold:** the Retry-After (seconds or a date, cut to 2 minutes), else 5 s, three times longer each
  time up to 60 s, varied by 20% either way. A late answer to a request sent before the hold only
  lengthens it if it carries a longer Retry-After.
- **After a hold:** one request at a time after a rate limit, two after dropped connections. After a
  rate limit the rate is half of what was measured (at least 3 requests over 1 s), but no less than a
  tenth of the highest rate measured or 1 URL/s, whichever is more. A first hold has no rate measured
  yet, so only the number at once is cut.
- **Speeding up:** one more request at once and 10% more URL/s (5% from three quarters of the rate
  that was too much) after 5 good answers and 7.5 s. Full speed is Max Threads at Max URL/s, or at the
  rate that was too much.
- **Giving up on a host:** 10 failures in a row with the hold at its longest; a Retry-After over 2
  minutes; or 4 failures and 30 s without an answer, our own holds not counted. It is tried again
  every 5 minutes while others are crawled.
- **The crawl pauses** when every URL left is on a host given up on, and a window names the hosts.
  Resume starts every host afresh, with the speed settings of that moment. The command line has nobody
  to resume it, so it stops there, says why and writes what it has (our choice).
- **Status bar:** "Throttled" while a host is held or speeding up, and 15 s after.
- **Retries** go back in the queue. Dropped connections and timeouts: Connection Failure Retries. A
  refused connection (it failed within a second), DNS and other failures: one. TLS: none. 429: Rate
  Limited Retries. 503: those or the 5xx retries, whichever are more. With Auto Throttle off, a 429
  isn't retried. Nothing is retried on a host given up on; its last answer is the result.
- Ours differs in one place: a connection reset counts as dropped, as the original's own help text
  says, though its classes file it under other failures.

## Crawl Invalid Links

- Spider › Crawl › Crawl Invalid Links, off by default. Off, a hyperlink whose address isn't a
  valid URL (an illegal host character, a broken IPv6 address, a bad port…) is dropped silently.
  On, it is listed as a URL of its own, written as in the page, with no request made: Status
  "Invalid URL (<reason>)", status code 0, so it shows under Response Codes › No Response and as
  Non-Indexable. It is internal when relative or on the start host (its host read without user
  info or port, so `http://site:bad/` is still the site), counts toward the crawl total limit and
  the page's outlinks, and the link to it is kept, so its inlinks show where it was found. In List
  mode the link is kept but no row is added, as for valid links. Crawl Again leaves such a row as
  it is, since it can't be requested. Links dropped on purpose (empty, `#…`, `javascript:`,
  `mailto:`, `tel:`, `data:`…) stay dropped (estimated).

## Old AJAX Crawling Scheme

- Spider › Rendering offers Text Only, Old AJAX Crawling Scheme and JavaScript. The middle one is
  Text Only plus the retired AJAX crawling scheme: a link to a `#!state` keeps its fragment and is
  a URL of its own, fetched as `?_escaped_fragment_=state` (appended to an existing query with
  `&`; in the state, `%`, `#`, `&`, `+`, spaces and control characters are escaped). A page that
  has `<meta name="fragment" content="!">` is fetched again as `?_escaped_fragment_=` and read
  from that snapshot, but only when the page answered 2xx HTML, and the snapshot replaces it only
  when the snapshot answers 2xx too (otherwise the page is kept as served). The URL listed is the
  pretty one (`#!` form, or the page's own). robots.txt is checked against the snapshot address
  actually requested: a disallowed `#!` snapshot is Blocked by robots.txt, and a disallowed meta
  snapshot isn't fetched (the page is kept). Cookies and HSTS policy are learnt from both answers,
  and the snapshot is sent the cookies the page just set. Sitemaps aren't affected.

## Archive Website

- Spider › Rendering › Archive Website: Do Not Archive (default), WARC or Hierarchical URL Archive (jar:
  `WebSiteArchiveMode`), with an Archive Folder (nothing is saved until one is chosen; the page warns).
- WARC: one uncompressed file with a request and a response record for each URL (jar: `ap.id`), the bodies as
  served also in JavaScript mode. Our choices: each crawl gets a file of its own,
  `archive-<UTC date>-<time>.warc`, starting with a `warcinfo` record; every answer is written with its real
  status, redirects and errors too (the original writes 200 for all); request headers with a password, a key
  or a cookie are left out; a gzip body is written unpacked, without its `Content-Encoding`. What the browser
  loads on its own isn't in it yet, and Open Archived Page in Browser works for the URL archive only.
- Hierarchical URL Archive: each 2xx response with a body, sitemaps
  included, is saved under `<folder>/<host>[_port]/<path>`, byte for byte as served; in JavaScript
  mode a page is saved as rendered.
- Names: `index.html` for a path ending in `/`, `.html` added to a page name without an extension,
  `.bin` to any other, so a file doesn't take the name of a folder (`/api` and `/api/items`). A
  query becomes a short hash in the name (`list_q1a2b3c4d.html`). Every part keeps only letters,
  digits and `.-_`, `.` and `..` parts are dropped, and Windows device names get a `_` in front
  (`_CON.html`). Links in the saved pages aren't rewritten.
- Bulk Export › Web › Archived Website copies what was saved of the crawl to a new folder: the WARC file, or every file
  of the URL archive (jar). Ours: a crawl opened from a file can be exported too, as long as its archive folder is
  still there; only this crawl's files are copied, as several crawls can share the folder.
- Our choice: two URLs that come to one name (`/about` and `/about.html`, `/a+b` and `/a_b`, names cut
  at 120 characters, `/About` and `/about`, compared without case for macOS and Windows) don't share a
  file. The crawl remembers which URL each saved path belongs to: the first keeps the plain name, a later
  one gets the first free marked name (`about~2.html`, then `~3`). No plain name keeps a `~` from the
  address, so a marked name can't be another URL's plain one. A URL crawled again keeps its path.
  Exporting page files in bulk names them the same way.
- A file is written beside its place and moved there when complete, so an earlier copy isn't lost
  to a failed write. A file that can't be written, or a body that can't be read, doesn't stop the
  crawl; the status bar shows how many failed and the first reason, after the last command's result.
- Our choice: the setting works in every rendering mode, so it sits above the JavaScript-only
  settings. The MCP server refuses an archive folder outside its write folders.

## Exclude Link Paths

- Configuration › Exclude › Link Paths: one regex a line, searched for in the link path,
  with a box to test a path. A link found in a page whose path matches is dropped as if it weren't
  there: it isn't followed, stored as a link, counted in the page's outlinks, or read by the page's
  own checks (mixed content, broken bookmarks…). This works for hyperlinks, images, scripts and
  stylesheets in every rendering mode. Canonical, pagination, hreflang and AMP `<link>` elements
  describe the page rather than link from it, and aren't affected.
- Our choice: a link path lists the open elements from `html` down to the link's own element, each
  with its `id` and `class` when it has them:
  `/html/body/nav[@id='top']/ul/li/a`, `/html/body/footer[@class='site']/a/img`. There are no
  sibling numbers, so a pattern such as `.*/footer.*`, `.*/nav/.*` or `.*class='menu'.*` is
  stable. The path follows the page's markup by the rules custom extraction uses: void elements
  (`br`, `img`…) and `<x/>` don't stay open, and a new `li`, `td`, block and so on ends what it
  ends in a browser. An `id` or `class` is cut at 256 characters, and a path stops growing at 8 KB.
- A pattern that isn't valid is refused before Start or Crawl Again drops any results. Crawl Again
  on a finished crawl uses the settings as they are now.
- A crawl keeps the settings it started with, also while paused (ours). A change made meanwhile, as
  automation can, waits for the next crawl; report settings (thresholds, segments and so on) apply
  to the results at once.

## Link tables

- Read in the original's jar (notes in `rea-notes/bulk-export-and-links.md`). Columns: Type, From, To, Anchor
  Text, Alt Text, Title, Follow, Target, Rel, Status Code, Status, Link Crawlability, Path Type, Link Path,
  Link Position, Link Origin, Size, Transferred. The Image Details tab has its own (class files): From, To, Alt
  Text, Title, Real Dimensions, Dimensions in Attributes, Display Dimensions, Potential Savings, Path Type,
  Link Path, Link Position, Link Origin, Size, Transferred.
- **Path Type** is how the address is written: Absolute (`scheme://`), Protocol-Relative (`//`),
  Root-Relative (`/`), else Path-Relative. N/A for links that aren't read from an element.
- **Link Crawlability:** Uncrawlable for an address a click leads to that isn't in an `<a href>`.
- **Link Origin:** HTML, Rendered HTML, both, Dynamically Loaded, or HTTP for redirects. In JavaScript mode the served and the
  rendered links are paired one to one by kind and address. Links only in the served page are listed and
  crawled too. Dynamically Loaded is told under Images above.
- **Filters:** a link type, a link origin, and Show Links: Internal, External, Follow, Nofollow, Self
  Referencing. A link in any unticked group is hidden.
- **Anchors view** (inlinks and outlinks): hyperlinks by anchor text, or by the image's alt text when there is
  no anchor text. For each: links with that alt text, all links, % of those shown, different pages at the
  other end, follow, nofollow, non-descriptive. The most used come first. Its links are listed below.
- Export writes what the view and filters show. The search field isn't applied to it.

## Bulk Export

- Read in the original's jar (its menu and export classes; notes in `rea-notes/bulk-export-and-links.md`). Most
  exports are the same four choices: a filter's pages, the links to them or on them, which of those links, and the
  columns. The Response Codes, Canonicals, Directives, AMP, Custom Search and Custom Extraction exports list every link to
  a filter's pages; those of Links, Security, Images and JavaScript only the links the filter is about.
- Segments columns are written only when segments are configured. An export is of the whole crawl, whichever
  segment is shown.
- Images: the uses of an image that are at fault themselves. The same image with an alt text elsewhere isn't
  listed for that place.
- Near Duplicates and Exact Duplicates write a row for each page and each page like it; Issues a folder with a
  file for each issue found and a list of them; structured data exports every item of the filter's pages.
- Our choices:
  - Page Source, Text, Markdown and Screenshots are laid out by host and path, under `original` and `rendered`,
    in a new folder; one that holds files is refused.
  - An `<a>` tag with an empty address has no destination, so Pages With Empty Anchor Tags counts them.
  - Accessibility exports have a row for each element that breaks a rule, with its place and how to correct it (jar).
    Places are kept for some elements only; Elements Not Listed says how many more there are (ours).
  - Every row of a tab can be exported too (Bulk Export › Tabs).
- Not yet: AI.

## Multi-Export

- Read in the original's jar (its window, preset and export classes; notes in `rea-notes/bulk-export-and-links.md`).
- Several tabs' filters, bulk exports and reports, the two sitemaps and the crawl are written in one go: sitemaps
  first, then tabs, bulk exports, reports and the crawl. One that fails doesn't hold up the others.
- By default they go to a new folder named after the date and time; or over the files of the folder itself.
- File names follow a pattern, as every export's do: the tokens date, datetime, domain, crawlname, project and report, in
  any letter case. The date is when the crawl started; the name and the project are those of File › Crawls (a crawl that was
  never renamed is named after its start address); for a list the domain is `list`. An unknown token stays as written; one with nothing to say takes a `-`, `_` or `.` beside it along.
  Here the pattern must hold the report's name.
- "All" issues includes the files of each kind, so those aren't written twice.
- Our choices: presets are kept in `export_presets.json` in the settings folder, and one saved to a file is what
  the command line's `--multi` takes. Everything is of the whole crawl, whichever segment is shown.
- With segments set up, each tab's filter is written for the whole crawl, for the URLs in no segment and for every
  segment (jar). A segment's file has its name at the end, `internal_all_blog.csv`; names that come to the same file
  get a number (ours).
- Custom Crawl Overview is a table of one row, with the chosen numbers as its columns: the site, dates and times, URL
  totals, every tab's filters, pages by depth, the 20 pages with the most inlinks and how many each has, response
  times, and how many kinds of issues were found (jar). The numbers are those of Crawl Overview.
  - Ours: the depth columns start at 0, the start page, and the response times go up to 9 to 10 seconds before "10s or
    more", as in Crawl Overview. The original names them Depth 1 to 10+ and has no column for 9 to 10 seconds.
- Several crawls can go in the same files: each adds its rows under the earlier ones', with the time the crawl started in
  a first column, Crawl Start Timestamp. The headings are written once, and the file name can't hold a date (jar). So a
  scheduled task with a Custom Crawl Overview keeps a table of its crawls, a row for each. Ours: this works for CSV
  files too, where the original adds to Google Sheets only; a file whose columns have changed is left alone and the export says so,
  where the original's columns may shift. Sitemaps, saved crawls and pages are replaced.

### Google Sheets

Multi-Export can write its tables to spreadsheets in a person's Google Drive. Only tried with a stand-in for Google yet.

- Each table is a spreadsheet, or with One Spreadsheet a sheet of the same one; sheets are named by number and export
  (jar). They go to the folder CrawlCraft (ours: another can be named), in a new folder each time or in the folder itself.
- In the folder itself a spreadsheet of the same name is written over: its first sheet is emptied and renamed, the others
  go (jar). So its address, and what is linked to that sheet, stay good.
- Adding rows: a first column holds the time the crawl started, the headings are written once (jar). Ours: the sheet is
  found by its name, wherever it was moved to, and other headings than the export's are an error.
- A spreadsheet holds 10,000,000 cells; a table that doesn't fit is an error that points to CSV (jar). Ours: this is
  known before anything is sent. A text over 50,000 characters is replaced by a note.
- Ours: text is stored as text, numbers and percentages as in Excel files. The original lets Google read each cell as if
  it was typed, so crawled text can become a formula or a date.
- Rows are sent about 5 MB at a time. When the minute's allowance is used up, the export waits and goes on.
- The permission asked for is `drive.file`: only the files CrawlCraft made. The original also asks for all of the
  person's spreadsheets. The Google Sheets API and the Google Drive API must be on in the Google Cloud project.
- For the command line, `crawlcraft-cli google-sign-in sheets` prints a permission for `CRAWLCRAFT_GOOGLE_SHEETS_TOKEN`,
  and a `--multi` file with `"format": "sheets"` uses it.
- The Export buttons and menus send their tables there too when Settings › Export Filename says so, to the folder
  CrawlCraft and over a spreadsheet of the same name (ours; the original asks where to at each export).
- Not yet: scheduled tasks and lists read from a spreadsheet.

**A list from a Google Sheet** (Upload › From Google Sheets... in list and APIs mode, and a task's list source: jar):

- The address is one of `docs.google.com/spreadsheets`, and its `gid` says which sheet is read, the first without one.
- A sheet that anyone with the link can view is read without a sign-in, as the CSV Google gives everyone. One CrawlCraft made
  is read with the Google Sheets sign-in (ours: reading the account's
  other spreadsheets needs a permission that Google has to approve first).
- The rows are read as those of a CSV export are. Start reads the sheet again.

## Custom Link Positions

- Configuration › Custom › Link Positions names the areas of a page: a name and a regex each,
  searched for in the link path (see "Exclude Link Paths" for what a path is). The first
  that matches names the link's position; a link none matches has none. The page can add, remove
  and move rows, restore the defaults and test a path.
- Our defaults, in order: Head (in the `head`), Navigation (in a `nav`), Footer (in a
  `footer`), Sidebar (in an `aside`, or "sidebar" in an id or class), Header (in a `header`),
  Content (anything else). A `nav` in a `header` is therefore Navigation.
- The Inlinks, Outlinks, Image Details and Resources tables and their CSV files end with a Link
  Position column. Redirects, canonicals, pagination and hreflang have no position. The position
  is worked out as a page is crawled, so a change applies to the next crawl; a crawl saved before
  this existed shows none. Links after a page's first 50,000 get no position. Names show as they
  are set, the defaults' in English, so the window and the CSV files agree.

## Content Area

- Configuration › Content › Content Area: include and exclude lists, each of HTML elements, classes
  and ids, one a line. Text is content when it's inside an included element (anywhere in the
  body when nothing is included) and inside no excluded one, so an exclusion wins. The default
  excludes `nav` and `footer`.
- Images' alt text counts only when asked; elements marked `hidden` count unless turned off (jar).
- Our choice: tags ignore case; classes and ids are matched whole and by case, as in CSS, and may
  be written with their `.` or `#`.
- Read by the word count, Low Content Pages, readability, near duplicates and the JavaScript tab's
  word counts. Exact duplicates, Lorem Ipsum, custom search and extraction read the whole page. It
  applies as pages are crawled, so a change needs a new crawl. MCP can change it with results
  loaded: Crawl Again then reads only the pages it's given with the new area, and near duplicates
  compare them with pages read with the old one.
- An area ends with its element; an unclosed one ends with the element around it.

## Duplicates

- Configuration › Content › Duplicates covers the Content tab's Exact Duplicates and Near
  Duplicates filters, the near-duplicate columns and the Duplicate Details tab. The Duplicate
  filters of titles, descriptions and headings don't read it.
- Only Check Indexable Pages for Duplicates: non-indexable pages are no one's duplicate. On by
  default (jar).
- Enable Near Duplicates (on by default, our choice): off, the filter and its columns are empty.
- Near Duplicate Similarity Threshold: 1 to 100%, 90% by default. Similarity is the share of the 64
  MinHash values two pages have in common, so it moves in steps of about 1.6% and is an estimate.
- Only internal HTML pages answered with a 2xx are compared, and only pairs sharing a band of
  values. Bands are 4 values long, or 2 or 1 at lower thresholds, so a pair alike enough always
  shares one. A band shared by 500 pages or more is passed over: large sets of nearly identical
  pages can be missed. Duplicate Details compares a selected page with every other, so it can
  list near duplicates the filter and its columns missed this way.
- A change works the analysis out again at once, without a new crawl.

## Sitemap export

From the jar (`SiteMapConfig`, its selection, writer and splitter classes and window pages), in our
own words, unless marked as our choice.

- Sitemaps › XML Sitemap... and Images Sitemap... each open a window with the pages Pages, Last
  Modified, Priority, Change Frequency, Images, Hreflang and Segments, and Cancel, OK (keeps the
  choices) and Export... (keeps them, asks where to and writes). Each has its own choices, kept in
  the configuration and so in profiles. `export_sitemap` and `export_images_sitemap` over MCP write
  by the same choices (`sitemap_export`, `images_sitemap_export`).
- Pages: a 2xx HTML page is listed unless it's noindex, canonicalised to another URL, paginated
  (has a `rel="prev"`) or disallowed by robots.txt; each has a switch (all off). PDFs (off) are in
  the XML sitemap only. 3xx, 4xx, 5xx and No Response (off) add every internal URL answered so,
  whatever its type; No Response includes URLs robots.txt kept from being fetched. With no response
  chosen the window is invalid.
- Last Modified (on): the Last-Modified header, or the time of the export without one; or one date
  for all, written as entered (a date, or a date and time with a zone).
- Priority (on): by crawl depth, 1.0 falling by 0.1 to 0.5 at depth 5 and deeper; 0.1 to 1.0.
- Change Frequency (on): monthly when Last-Modified is over 24 hours old, else daily; or by crawl
  depth (all daily at first).
- Images: listed (off in the XML sitemap) when the crawl fetched them with a 2xx and they are
  internal or their whole address matches a regex; not noindex ones (a switch), nor, with Only
  Relevant Images (on), those with over 10 inlinks, counting image links and hyperlinks. The images
  sitemap lists the 2xx pages that have such an image. Background images aren't known to the crawl.
- Hreflang (off): each page's language versions as `xhtml:link`.
- Segments: greyed out until segments exist.
- A file holds at most 50,000 URLs and 50 MB. Our choices: the parts are `name-1.xml`,
  `name-2.xml`... and the index takes the chosen name, as a fixed index name could overwrite
  another file; a page with over 1000 images, the most one entry may hold, gets more entries
  instead of losing the rest.

## Markdown

- Configuration › Content › Markdown: Save Pages as Markdown (off) with a folder, and what to keep:
  links, images and tables (all on). Each internal HTML page answered with a 2xx that has content
  is saved as it's crawled, under the same host and path as Archive Website would use, with the
  extension `.md` (in place of `.html`, after any other: `docs/1.0.md`); in JavaScript mode, as rendered. Two URLs that come to one name get their own
  files, as in Archive Website (`about.md`, `about~2.md`).
- A file starts with a front matter block holding the page's title and address. Then comes the text
  of the Content Area as CommonMark: headings, paragraphs, lists, quotes, code blocks, rules,
  emphasis and line breaks. Links and images get full addresses. A page without content gets no
  file.
- Our choices:
  - A table becomes a GitHub table with its first row as the header; a table holding headings,
    lists or other tables is taken as layout and written as plain blocks.
  - Raised and lowered text keeps its HTML tags (`2<sup>7</sup>`), as Markdown has none for it.
  - A link around whole blocks is written after them, as `<address>`.
  - Scripts, forms' fields, media and frames are left out, and elements marked `hidden` unless
    asked for (jar). Elements hidden by a style aren't known, so their text is written.
- Files that can't be written are counted in the status bar together with Archive Website's. The
  MCP server refuses a folder outside its write folders.

## Embeddings

Configuration › Content › Embeddings compares pages by the numbers an AI prompt of the kind Embeddings made
of them. The rules, ranges and defaults are the original's (jar); everything is off until switched on.

- Which pages: those of the Content tab with numbers from the chosen prompt. Each of the two checks leaves
  out non-indexable pages (on) and pages with a `rel="prev"` (on for similarity, off for relevance).
- Semantic Similarity: the score is the cosine of two pages' numbers, 0 when they can't be compared. A
  page's columns show the highest score, the page it is with and how many are above the threshold (0.95;
  0.5 to 1). The filter lists pages with at least one above it.
- Filter rules are pairs of regular expressions: the first rule found in a page's URL leaves only the pages
  whose URL its second expression is found in. No rule: every page.
- Low Relevance: the score is the cosine to the average of the pages covered; the filter lists those below
  the threshold (0.4; 0 to 0.9). Numbers of different lengths have no average, so no page has a score.
- Both run with the Content step of Crawl Analysis. The result is kept until the numbers or the settings
  change. The window compares on other threads and shows the filters empty meanwhile; the command line and
  automation wait (ours). The time grows with the square of the pages: about ten seconds for 20,000 pages of
  1,536 numbers on an Apple M3.
- Duplicate Details has a choice: Duplicates, or the pages above the threshold, the closest first, at most
  100 for a page. Both texts stand side by side without marks. Bulk Export › Content writes the same for
  every page of the filter.
- The Semantic Search tab on the right embeds a term with the chosen prompt's model and lists the pages with
  the highest cosine to it: the first 10 (up to 100,000) above a threshold (0), of the segment shown. Choices:
  indexable pages only, no pages with a `rel="prev"`, and mean centring, which takes the average of the pages
  searched from each page, not from the term. All are off and count from the next run.
- A prompt can have another prefix and other parameters for terms; the parameters replace the content's of
  the same name. With neither set, a term is sent like the content, with its prefix.
- Its Centroid view shows the page nearest the average of all pages with numbers, and the 10 (up to 1,000)
  furthest whose score is above 0. The charts have ten bars, as narrow as the scores allow: 0.001 to 0.2.
- Only a run that takes longer than 0.4 seconds opens a window to cancel it, and a cancelled run lists nothing
  (ours; the original lists what it had found).

**Content Cluster Diagram** (Visualisations) draws the pages with numbers from the prompt as points, alike
ones near each other. Steps, ranges and defaults are the original's (jar), unless marked as ours.

1. Sampling: at most 1,000 pages (500 to 10,000) of the segment shown. First-n; Most Representative and Low
   Relevance, nearest to and furthest from the average; Reservoir, where the first ten pages start ten groups
   and, once the list is full, a page comes in with a chance of (1 − likeness to its group) × (1 − the group's
   share). It takes the place of any page of its group; in the original always the first one's.
2. Clusters: K-Means (5; 2 to 20), X-Means (splits a group of 25 or more while that improves the Bayesian
   information criterion, up to 50) or a page's first segment. Before the reduction, or by the places after it.
3. PCA, when on, to 50 numbers (2 to 1,000). Then t-SNE to two: perplexity 20 (5 to 50), learning rate 200
   (10 to 1,000), 1,000 rounds (100 to 2,000). PCA to 2 leaves t-SNE out.
- The same pages and settings always give the same diagram, and clusters are numbered from the largest (ours).
- A changed setting counts from the next Redraw; colours and the legend change at once. The settings are kept
  in `visualisations.json`.
- The wheel enlarges up to 100 times, dragging moves, the legend hides a cluster. Right click shows a page's
  links to the other points. Find goes to the URLs holding a text, the shortest first. Saves as HTML or SVG.
- Work and memory grow with the square of the pages: 0.2 seconds for 1,000 pages of 1,536 numbers, 20
  seconds and 400 MB for 10,000 on an Apple M3.

## Tree graphs

Visualisations › Crawl Tree Graph and Directory Tree Graph draw the HTML pages of the segment shown, and the URLs that redirect,
as a tree. Steps, ranges and defaults are the original's (jar), unless marked as ours.

- Crawl tree: from the first page crawled, a page is under the page that led to it, one level up; each is there once. What a
  redirect leads to is under it. Pages no link led to aren't in it.
- Directory tree: by the parts of the URL. A folder that is a page itself is one node. Ours: a site is one node, not one for the
  scheme and one for the host, and with one site there is nothing above it.
- At most 10,000 nodes and 100 levels. Ours: when a page has more under it than there is room for, those that fit are drawn (the
  original draws none of them) and the page, while it is open, has the colour of the text.
- Ours: when the start page isn't among the pages shown, the crawl tree begins with the one nearest to it. A URL asked for by name
  begins the graph even when the segment or the settings leave it out.
- A click opens or closes a node; Shift and a click, the right-click menu or the address field start the tree at another, and
  Back and Forward go through those. Visualisations in a row's menu starts it at that URL. Find goes to URLs holding a text, the shortest first, and opens what they are under (ours).
- Ours: with the keyboard on the graph, Left goes to the node above, Right opens a node and goes to the first under it, Up and Down
  go to those beside it and Home to the first. Enter opens or closes a node, Shift+Enter starts the graph at it.
- Node Label (crawl tree only), Orientation, Open Levels 10 (0 to 100), Level Spacing 200 (10 to 500), Node Spacing 15 (9 to 500),
  Text Size 12 (1 to 50), Text Angle 0 (-90 to 90), Levels with Text 10 (0 to 500). The font is the app's (ours).
- The first that applies gives a node's colour: highlighted by the regular expression, has pages left out, closed, then one of
  indexability, response code or first segment (one choice, ours), then leaf when that is on.
- Each graph has settings of its own in `visualisations.json`. Saves the whole tree as open now, as HTML or SVG (ours).

## Force-directed diagrams

Visualisations › the four force-directed diagrams draw the same pages as the tree graphs, by the crawl or by the folders, flat or
in 3D. Focus, Back and Forward, Find, the colours of nodes and what is left out are as in the tree graphs. Forces, ranges and
defaults are the original's (jar), unless marked as ours.

- Linked nodes pull each other to Link Length, all nodes push each other away by Node Separation, and the flat ones are drawn to
  the middle. They cool down until they stand still, and warm up again when a node opens, closes or is dragged or a force changes.
  Ours: nodes begin level by level around the first, one that opens comes out of its parent, and one in 3D is drawn to the middle a little.
- Size by: Depth at first, or None, unique inlinks, outlinks or external outlinks, link score, structured data errors or types,
  PageSpeed score, word count, or a number of Analytics, Search Console, Ahrefs or Moz. A node's size and the strength of its colour
  are its part of the greatest value. In 3D its volume is, 1 to 40 times the smallest. Ours: response codes and segments keep their whole colour.
- The right-click menu also shows and hides the inlinks and outlinks of a node, or of those right below it. The lines go to nodes that
  show; the other nodes turn grey. In the flat diagrams the node's own links are twice as long.
- Flat: Link Length 60, Node Separation 120, Node Size 20 (5 to 50), Text Size 10, Levels with Text 2. 3D: Link Length 30,
  Node Separation 30, Node Size 4 (1 to 6), no text, Link Opacity 0.7, Link Width 1, on dark grey. All levels are open. Ours: both have one set of
  settings with the same ranges.
- Ours: 3D is drawn in the app (the original opens the browser). Dragging turns, Shift and dragging moves. All nodes are in sight
  until the view is moved; a double click beside them brings that back. A picture of a 3D one is what is seen.

## Word clouds

Visualisations › Inlink Anchor Text Word Cloud and Body Text Word Cloud write the words of the HTML pages in the segment shown, the
larger the more often they are used; Visualisations in a row's menu does it for that URL (jar).

- The words are the n-grams of one word (see N-grams tab), of the followed links to a page or of its content area. Body text needs
  the kept HTML, anchor texts don't (jar).
- Settings and their defaults (jar): at most 250 words (1 to 1,000), sizes 10 to 130 (1 to 200) on a linear, logarithmic or square
  root scale, 2 angles (1 to 500) from 0 to 90 degrees (-90 to 90), an Archimedean or rectangular spiral, one colour or a scheme's in
  turn, Fade Out 0.55 (0 to 1): the least used word keeps the rest of its colour.
- No word is left out for want of room: the cloud is enlarged or made smaller to fit (jar).
- Ours: which way a word is turned is mixed but the same each time (the original's is random), the app's font, bold or not, instead
  of any font, and the one colour is the app's accent until another is picked.
- Both windows share one set of settings in `visualisations.json`. Saved as HTML or SVG.

## Crawl Analysis

Some filters compare pages with the whole crawl, so they are filled by an analysis and not while
crawling. Source: jar (`seo.spider.config.CrawlAnalysisConfig`, the filter list
`SeoElementFilterKey`, the scoring classes), unless marked as ours.

- It runs when a crawl ends or is stopped (`crawl_analysis.auto`), and with Crawl Analysis › Start on
  a paused or finished crawl (`crawl.analyse`). The original leaves the automatic run off; ours is on,
  so a crawl's issues are complete without another step.
- Crawling on (Resume, or crawling URLs again) clears it. A saved crawl keeps which steps ran; one
  saved before 0.1.6 opens with all of them.
- Every step is on by default; the settings keep the ones switched off. A change applies at the next run.
- Until its step has run, a filter holds no URLs: the table says why, the Overview shows no count,
  and the Orphan Pages report asks for the analysis. The original's Stop item is left out, because
  ours is worked out at once instead of in a task list.

| Step | Filters it fills |
|---|---|
| Link Score | the Link Score column of the Internal tab |
| Response Codes | Internal Redirect Chain, Internal Redirect Loop |
| Canonicals | Unlinked |
| Pagination | Unlinked Pagination URLs, Pagination Loop |
| Hreflang | Unlinked hreflang URLs |
| Links | Follow & Nofollow Inlinks, Internal Nofollow Inlinks Only, High Crawl Depth, Non-Indexable Page Inlinks Only |
| Content | Near Duplicates, Semantically Similar, Low Relevance Content |
| Sitemaps | URLs in, not in and in multiple sitemaps, Orphan URLs, Non-Indexable URLs in Sitemap |
| Analytics | Orphan URLs |
| AMP | Non-200 Response, Missing Non-AMP Return Link |
| Social | Non-200, invalid, over 5MB and incorrectly sized images, for Open Graph and X Cards |
| Images | Background Images, Incorrectly Sized Images |

**Link Score**
1. Links that count: hyperlinks, canonicals and redirects between two internal URLs, never a page's
   link to itself.
2. URLs that get a score: those with such an inlink that don't redirect and aren't canonicalised
   elsewhere.
3. A page passes its score through followed links only, but its nofollow links count among its
   outlinks, so their share is lost. Outlinks are counted by where they end up after redirects and
   canonicals, each place once.
4. A redirect or canonicalised page passes on the score of the pages that link to it, through at most
   the configured number of redirects. Ours adds a page once however many such ways lead from it.
5. With N scored URLs, each starts at 1/N. Ten rounds follow, each from the last one's scores:
   `0.15 / N + 0.85 × the sum of (score ÷ outlinks) over the pages that pass to it`.
6. The lowest score becomes 1, the highest 100, the rest lie evenly between, cut to a whole number. If
   all are equal, all are 100.
- Redirects are HTTP and HSTS ones. The original also counts meta refresh and JavaScript redirects;
  ours doesn't yet.

## Segments

Named, coloured groups of a site's internal URLs. Source: jar (`SegmentInfo`,
`SpiderSegmentsConfig`, the query and side tab classes), unless marked as ours.

- At most 250 segments with unique names, and at most 500 rules in each. New ones take the next
  colour of a fixed list (the colours are ours).
- A URL is in a segment when every rule of one of its groups holds. It is in every segment it
  matches; where one colour is needed, the first in the list gives it. External URLs are in none.
- A rule is about a table column or one of the tabs' filters. Operators: contains, is, starts with,
  ends with, matches regex (anywhere in the value), is greater than, is less than, is empty, and the
  opposite of each. Greater and less compare numbers when both sides are numbers, text otherwise.
  Letter case counts only when asked.
- A rule that needs a Crawl Analysis step which hasn't run leaves its segment empty until it has.
- Changing the segments sorts a loaded crawl again at once (ours; the original asks first).
- The original keeps a segment's rules as one line of query text. Ours keeps them as a list in the
  configuration: `field` (a column's English heading, or `tab:Filter`), `op`, `not`, `value`,
  `case_sensitive`.
- Test gets one URL, with the crawl's settings, and says whether it's in the segment (jar). Nothing the page loads
  or links to is fetched, and no API is asked. Rules about links from other pages, duplicates, crawl depth,
  sitemaps, images, API data or a script can't be tested so; the page names them (which ones: ours).
- Test on This Crawl counts the loaded crawl's URLs in the segment (ours).

**Where they show**
- A Segments column at the end of every tab's table, once there are segments.
- The Segments side tab: rows for all internal URLs, those in no segment, and each segment, with a
  graph and a CSV export. Its views:

| View | Columns after the URLs |
|---|---|
| Overview | share of the internal URLs, indexable, non-indexable, then the kinds of issues found by type and by priority |
| Issues | URLs with at least one issue, by type and by priority (ours; the original counts kinds here too) |
| Indexability Status | one for each reason a URL isn't indexable |
| Response Codes | 2xx, 3xx, 4xx, 5xx, no response, blocked by robots.txt |
| Crawl Depth | 0 to 9, 10 and more |

- Reports › Segments Overview writes the Overview view; it needs segments.
- A list in the filter bar, and a click on a row of the side tab, show one segment, or the URLs in
  none, in the whole window: tables, filter counts, Overview, Issues, graphs, Dashboard and their CSV
  exports. The status bar names it. The side tab, the reports and the sitemaps always cover the whole
  crawl (reports, ours: a redirect chain or a missing return link can cross segments). Clearing or
  opening a crawl shows everything again.
- The Dashboard's Segments widget draws any of the five views.
- Sitemap export, Segments page: a file for each segment that has pages to list and one for the pages
  in none, named after the sitemap and the segment (`sitemap-blog.xml`), with the index at the chosen
  path. A page in two segments is in both files. Off by default. The original puts the segment's name
  first and calls the index `segments-sitemapindex.xml`.

## Extraction

- Spider › Extraction has a switch for each thing read from a URL. What is off is missing from every tab,
  export and prompt, and no filter judges a page by it; switching it on later doesn't fill in a crawl
  already run (jar). Each record notes what it was crawled without, so a missing title and one nobody read
  stay apart in saved crawls too (ours).
- Indexability hides its columns only. HTTP Headers hides the tab and exports; the headers the Security
  filters read are kept. Page Size covers sizes, transferred bytes and CO2, and the filters on them (jar).
- Meta Robots and X-Robots-Tag off: the noindex in them isn't seen (jar), nor the nofollow (estimated).
- Store Rendered HTML off: what reads a rendered page's HTML finds none, rather than the original HTML.
- HTTP Headers, Cookies and Accessibility start on here and off in the original; we read them anyway, and
  accessibility needs no browser here.
- Not built: text to code ratio.

### PDF

- Read of internal PDF files that answer 2xx, up to the page size limit (jar). Links are on at first; the file, the
  properties and the link text are off.
- Title and keywords always fill Title 1 and Meta Keywords 1. Properties adds PDF Subject, Author, Created, Modified (on
  this computer's clock) and Page Count to the Internal tab.
- Store PDF keeps the file and its text: for View Source, All PDF Documents, All PDF Content, the word count and the
  readability. Text in pictures isn't read.
- A link is a mark on a page with a web address; its link path is "Page 3" and its origin PDF. An address without a
  scheme gets `http://`. Neighbouring marks for one address with different texts are one link (jar).
- Ours: each file is read in a second process, with 1 GB of memory and 20 seconds at most, so a hostile file costs its
  own details and never the crawl. A file that is damaged, protected with a password or over a limit stays a plain row.
- Its text is searched by the custom searches in Page Text; the others don't look at PDFs, and count nothing even for
  Does Not Contain. It is checked for spelling and grammar in the chosen language, as a PDF names none (all jar). Ours:
  a line that doesn't end a sentence goes on in the next, and words divided at a line's end are put together.
- The Content and Custom Search tabs hold internal PDFs that answer 2xx (jar). Ours: one whose text wasn't read isn't a
  low content page.

## Structured data

From the original's settings class, validator classes and texts; the reading rules are from the public
standards (JSON-LD 1.1, the HTML standard's microdata, RDFa 1.1 Lite with `about`, `content` and
`datetime`).

- Configuration › Spider › Extraction: JSON-LD, Microdata, RDFa, Schema.org Validation, Case-Sensitive
  (off: `product` passes as `Product`). In the original all are off at first; ours has all but
  Case-Sensitive on, with Rich Result Validation too. A change applies to the next crawl.
- All three formats become items: types, an address, properties whose value is a text or another item.
- JSON-LD: names are explained by `@context`. schema.org's is built in (with `schema:`, `type` and
  `id`); a context at another address isn't fetched, and its names stay apart. `@graph`, `@list`,
  `@set`, `@value`, `@reverse` and contexts inside items are followed.
- Parse errors: invalid JSON, an empty block, more text after the JSON's end (mismatched braces), and
  (ours) names no `@context` explains. Such a block isn't read at all.
- Schema.org Validation, as in the original, reports only a type or property in schema.org's namespace
  that the vocabulary (release 30.1) doesn't have: an error. It doesn't judge whether a property fits
  the type. Names from data-vocabulary.org are a warning, "Outdated Format".
- The page's record keeps the counts, the type names and the problems. Structured Data Details and the
  All Items and Properties report read the items again from the kept source (the first 512 KB), so a
  long page's may be cut short. One value keeps 2,000 characters, one page 5,000 lines.
- An item another item holds isn't listed on its own. Of items that hold each other, the first is.
- Left out: RDFa's `rel`/`rev` and Open Graph tags as RDFa.

Rich results. The original's own rule files are encrypted and weren't opened. Ours,
`crates/core/data/rich-results.txt`, is written from Google's public documentation (read 2026-12-19) and
names the page of each feature; a new requirement is a line there.

- 33 features. Not checked because they were withdrawn: FAQ, how-to, practice problems, course info,
  estimated salary, learning video, special announcement, vehicle listing, sitelinks search box.
- An item asks for a feature by its type or one under it. Some need more: Merchant Listing an `Offer`,
  Book an edition, Image Metadata a licence or credit, Organization and Carousel to be more than a part
  of another item.
- A missing or wrong required property is an error, a recommended one a warning. What a recommended part
  lacks is a warning too. Properties the documentation calls "if applicable" are only checked when given.
- Values: addresses, ISO 8601 dates, times and durations, numbers with a decimal point, ISO 4217 and 3166
  codes by their form only, lists of allowed words, types. Warnings (ours): an end date before the day of
  the crawl, a video's or article's date without a time zone.
- JSON-LD items with the same `@id` are one thing. One that isn't described on the page is taken as fine.
- Eligible: an item with no errors for the feature. Whether a search engine shows it is its own decision;
  content rules (image sizes, page text) aren't checked.

## PageSpeed

Read from the program's settings, texts and request code (jar), from Google's description of the
API (version 5) and from the sample report in the Lighthouse repository.

- Google's PageSpeed Insights API tests internal HTML pages that answered 2xx, one page a request:
  `url`, `strategy` (mobile at first, or desktop) and `category` (performance always,
  accessibility only while its score is shown). At most 10 tests run at once, 30 requests start a
  minute unless changed, and an answer is waited for 120 seconds (jar).
- The tests run next to the crawl, which ends when both are through. Pausing starts no new test;
  stopping drops those under way. Request API Data asks about every page without an answer, also
  in an opened crawl.
- An answer about another URL than the one asked (the page redirected), without a report or with
  an error leaves the page without numbers and says why in PageSpeed Status.
- Too many requests a minute: wait 60 seconds and ask again. The day's quota used up, or the key
  refused: no more requests, with the reason in the API tab and the status bar. A server error or
  a broken connection is tried three times (ours).
- Scores: from 90 good, from 50 needs improvement. A page is in an audit's filter when its score
  for it is under 90 (estimated; the original's own rule wasn't found).
- Core Web Vitals pass when LCP, INP and CLS of real visitors are all good; without INP data the
  other two decide, as Google's own page does (the original shows nothing then). When Google has
  too few visitors for a page it repeats the whole site's numbers, which aren't shown as the page's.
- Total savings add up what the audits say could be saved. Audits overlap (an unused file can also
  be unminified), so it is an upper bound. Longer caching is left out: it only saves on the next
  visit.
- The tab lists the pages that were asked about (the original: every internal HTML page with 2xx).
- Issues: every audit is an opportunity of medium priority; a large DOM and hidden text are low (jar).

Ours: the API key is sent in a header, never in the address, is kept as all sign-ins are and can come
from the environment variable `CRAWLCRAFT_PAGESPEED_KEY`. Not there yet: running Lighthouse on this
computer.

PageSpeed Details (lower tab), for one selected page (layout, groups and order from the jar):

- A tree with Name and Value beside a table. The groups are the summary, the two of real visitors, the
  test load, Insights and Diagnostics. The last two hold the audits the page fails, the worst score
  first, with a red mark for a score under 50 and an orange one from 50, and are open at first.
- Only the measurements ticked in the settings are listed; one without a number says so.
- An audit's value is what it measured (main thread, JavaScript, request chain, DOM size, page size) or
  what it could save (ours; the original repeats the report's English text).
- The table lists what the picked audit found, with only the columns it fills. Export writes those rows.
- The measurements that belong to one audit are in the PageSpeed tab only.

The reports (Reports › PageSpeed), and the tab's table:

- Each failed audit's table, checklist or tree of requests is read into lines with the same columns:
  item, size, savings in bytes and ms, time, and the rest of the report's own columns as text. At
  most 100 lines an audit and 10 parts a line are kept (ours).
- Opportunities Summary: one line per failed audit with its pages, the size of the files it names
  and the savings, in total and per page (columns from the jar).
- CSS and JavaScript Coverage Summary: one line per file with its size, the average unused part,
  the pages it is on and the pages that use none of it (columns from the jar; a page counts as using
  none of a file when 99.95% or more goes unused, ours). Lighthouse names only files with some waste.
- One report per audit, and Request Errors for pages without numbers.

## Google Analytics 4

Configuration › API Access › Google Analytics 4, from the jar unless noted. Not tried with a real
property yet: the tests use a stand-in for Google.

- The numbers of the whole site are asked for as the crawl starts, not page by page, and once more with
  Request API Data; a URL's menu asks about that page only. One request for each dimension, with metrics
  about items apart and at most nine metrics and sessions in each; 100,000 rows at a time, most sessions
  first, up to Max Results.
- A row belongs to the page whose address, without its scheme, is the row's host and path. A trailing
  slash makes no difference, and with the switch on neither do capitals. When two rows fall on one page,
  the one with more sessions counts.
- Crawl New URLs Discovered in Google Analytics queues the internal addresses that no link gave, with
  the scheme the crawl met their host with, else https.
- Numbers have at most two decimals; durations are hours:minutes:seconds. Date ranges end yesterday,
  and Last week is Monday to Sunday.
- Filters: Sessions Above 0; Bounce Rate Above 70% (only when that metric is chosen, and it isn't by
  default); No GA Data (once some data came); Non-Indexable with GA Data; Orphan URLs (visited, crawled,
  no hyperlink to it; needs Crawl Analysis).
- Left out: Universal Analytics, as Google switched it off, and the metrics Google has replaced
  (conversions, now key events).

Ours: signing in happens in the person's browser, which comes back to a port of this computer
(OAuth with PKCE), and only reading is asked for. The permission is kept as all sign-ins are;
the original stores several accounts.

Signing in needs an app registered with Google. Until CrawlCraft comes with its own, make one: in
[Google Cloud](https://console.cloud.google.com/) create a project, enable the Google Analytics Data API
and the Google Analytics Admin API, fill in the consent screen with yourself as a test user, and create an
OAuth client of the type Desktop app. Enter its ID and secret on the settings page or put them in
`CRAWLCRAFT_GOOGLE_CLIENT_ID` and `CRAWLCRAFT_GOOGLE_CLIENT_SECRET` (set while building, they become part
of the app). For the command line, `crawlcraft-cli google-sign-in` prints a permission for
`CRAWLCRAFT_ANALYTICS_TOKEN`, and `crawl --analytics PROPERTY` uses it.

## Google Search Console

Configuration › API Access › Google Search Console, from the jar unless noted. Like Analytics only tried
with a stand-in for Google yet.

- The property is one of the account's verified sites. The whole site's numbers are asked for as the crawl
  starts, by page, 25,000 rows at a time up to Max Results; Google puts the most clicked first.
- Filters sent along: device, country, the kind of results (Web unless changed) and the search query.
- A row belongs to the page with the same address, scheme included. Slashes, capitals, the date range and
  Crawl New URLs work as for Analytics.
- The tab lists internal HTML pages, PDF files and pages robots.txt blocks. CTR is a part of 1 with four
  decimals, Position has two.
- Filters: Clicks Above 0; No Search Analytics Data (once some data came); Non-Indexable with Search
  Analytics Data; Orphan URLs (needs Crawl Analysis).

URL Inspection, off at first:

- Google is asked about each page of the tab as it's crawled, one page a request, 600 a minute and 10 at
  once; Ignore Non-Indexable URLs leaves those out. Once Google says the day's allowance (2,000 for each
  property) is used up, no more are sent.
- Use Multiple Properties shares them among the account's properties of the same host (for a domain's
  property: the same host without www). The one whose address holds the page with the longest path is asked,
  the domain's property last, and one whose allowance is used up is left out.
- Summary: on Google when the index verdict is a pass, with issues when mobile usability, AMP or rich
  results failed, else not on Google. A partial or neutral verdict counts as valid with warnings for AMP
  and rich results, and as not mobile friendly.
- Days Since Last Crawled are whole days up to the answer. Filters for a canonical Google didn't choose
  need both canonicals known.
- Bulk Export › URL Inspection: rich results (a line for each problem, and one for an item without any),
  referring pages and sitemaps. A page's menu opens its report in Search Console.

Ours: asking about one page again from its menu filters by that page. Signing in works as for Analytics,
with its own permission, so it can be another account's; enable the Google Search Console API in the Google
Cloud project. For the command line, `crawlcraft-cli google-sign-in search-console` prints a permission for
`CRAWLCRAFT_SEARCH_CONSOLE_TOKEN`, and `crawl --search-console PROPERTY`
uses it; `--inspect-urls` adds URL Inspection.

## Keywords

The words people searched for when the site was shown in Google. All of this is ours: the original has nothing like it. It needs
only the Search Console sign-in, no crawl and no keyword service.

- The property, days, device, country, kind of results, query filter and row limit are those of the Search Console settings.
  Discover and Google News have no keywords, so they are refused. A query filter can leave out the site's own name.
- Two questions are asked, by keyword and by keyword with page. The totals come from the first: a search that shows two pages of the
  site is one impression of the site but one for each page, so the second's rows would count too much.
- Close to the Top: an average position from 5 to 20 (both can be changed).
- Rarely Clicked: fewer than half the usual clicks. Usual is the clicks per impression of the site's other keywords at the same whole
  position, up to 20, known from at least 5 of them, times the keyword's impressions. Under 5 usual clicks the
  difference may be chance, so those are left out.
- Several Pages: more than one page has at least a tenth of the keyword's impressions.
- Keywords with fewer than 10 impressions are in no list but All (can be changed).
- Google leaves out rare searches, and has no search volume, cost or difficulty. We show none and don't guess.
- A failed or stopped question keeps the earlier answer. It isn't saved with a crawl.
- In the window it is Mode › Keywords. The crawl shown before stays behind it and is there again when the mode is left; until then
  the menus can't clear, analyse or export it. Deleting it from the library or going to Compare closes it as everywhere. Opening or starting a crawl leaves the mode.
- The days chosen in the top bar are those of the Search Console settings, so they count for the next crawl too.
- `keywords.request`, `keywords.stop`, `export.keywords`; `crawlcraft-cli keywords PROPERTY` writes every list.

## AI

Configuration › API Access › AI and the AI tab: prompts a person writes run on each internal page, PDF or
image that answered 2xx, through OpenAI, Gemini, Anthropic or Ollama. The providers, kinds of model, parts of
a page, limits and their defaults follow the original (jar); the wording, names and requests are ours.

- A prompt has a name (its column's heading, unique), a provider, a kind, a model, a text, what to send
  of the page, an optional segment and extra parameters that are added to the request as they are. At
  most 100.
- A prompt runs on one type of URLs: HTML (default), PDF or Image (jar). A PDF gives its text, author and
  subject, for which Store PDF or Extract PDF Properties must be on (jar; else the prompt is refused); an
  image gives itself. The other facts (address, indexability, size and the like) every type has; titles,
  headings, the words' numbers and extractors only pages do.
- An image is fetched again from the site, with the crawl's settings, when its prompt runs, and sent as
  Base64. Its format is read from the file; only PNG, JPEG, GIF and WebP go out (ours). Embeddings are made
  of words only. Named in the text (`{image}`), its address stands there (ours).
- Kinds: Text; Embeddings (the text is a prefix of the content); Moderation (OpenAI; the content alone,
  the answer names what was flagged).
- What can be sent: the content area's text, HTML, titles, descriptions, headings, the page's facts, and
  what custom extractors and JavaScript extractions found. It goes after the text, or, with Place the
  Content in the Prompt, where its name stands in braces (`{page_text}`). Other braces are text (ours).
- A page without the content isn't asked about, and the AI Status column says what is missing, unless
  the settings give a text to write instead. The page text and the HTML can be limited (off; 5,000
  characters).
- Ten requests at once for each provider, as many a minute as set: 60 (OpenAI), 10 (Gemini), 50
  (Anthropic), 600 (Ollama). OpenAI and Anthropic say in their answers how many are allowed; that is
  followed unless switched off. Too many: wait as long as the answer says, or 20 seconds (ours).
- A refused key, no right or no money left stops that provider's requests; other errors are tried as
  PageSpeed's are. An answer cut off at the token limit or refused by the model counts as failed (ours).
- Anthropic's longest answer is 16,000 tokens (the original: 1,024, which a model that thinks first
  can use up before it answers).
- Request API Data asks about pages without an answer, or the selected ones again. Test runs a prompt
  on one page and shows what was sent.
- With a segment, only pages it holds are asked about; one that needs Crawl Analysis holds none yet.

- Connect tries the key first (ours): AI providers are asked for their models, Google about no page at all,
  so it costs nothing.
  Crawled pages are asked about only while connected.

The API tab on the right lists every API: a picture, a progress bar with a button for its settings,
and how far it is, its errors (the last one on hover) and whether it is connected (jar). Ours: an API
that gave up says Stopped and why; Universal Analytics is left out, as Google switched it off; the
pictures are our own, not the companies' logos.

Prompts can also run on the person's subscription, for people without an API key (ours; the original has keys only).
Only prompts of the type Text do; the settings refuse the others.

OpenAI's use the person's ChatGPT plan. It uses OpenAI's "Sign in with ChatGPT" for open-source apps, as OpenAI documents it:

- Continue with ChatGPT opens the browser. Signing in connects at once, with the first model the plan lists; one
  chosen before stays while the plan has it. That model answers all of OpenAI's prompts, whatever model they name.
- The account needs a paid plan: OpenAI doesn't let a free one use its plan in other apps. It says so in the browser, or
  refuses to complete the sign-in without a reason, and then the settings name the plan as the likely one.
- Images go along where a prompt sends them. A server, paths and headers of one's own don't count: the account's pass goes to OpenAI alone.
- The sign-in is kept in memory until CrawlCraft quits and never written down, so scheduled crawls and the command
  line can't use it. `chatgpt.json` in the settings folder holds only the names by which OpenAI knows this
  installation and account, so signing in again registers no second app.
- Whose account it is counts only when OpenAI signed it for this app and this sign-in. Sign Out ends the sign-in at
  OpenAI too.
- At the plan's limit the requests stop and say so. An answer that ends before OpenAI says it is complete is asked
  for again.

Claude and Gemini run through the provider's own tool for the command line, Claude Code and Antigravity CLI. Both
makers allow running the unmodified tool that a person installed and signed in to, and forbid using its sign-in in
another way:

- The tool is looked for on this computer and started as it is. CrawlCraft shows no sign-in of its own, never reads
  the tool's, and when there is none says what to type in a terminal. A profile can't name a program to start.
- What a page says may try to give orders, so the tool may only answer. It starts in an empty folder. Claude Code gets
  no tools, servers, settings or skills. Antigravity can't leave its tools out: files, commands, addresses and servers
  are denied, and it is ended, and the answer dropped, as soon as it reaches for any tool. A web search may have
  begun by then.
- Three runs at once and no pace: each is a program of its own. A run ends at the request timeout or when the crawl
  is stopped. A signed-out tool or a used-up limit stops that provider's requests.
- One model answers all of a provider's prompts: Claude Code's `haiku` unless another is picked, for Antigravity its
  own choice. Extra parameters, the longest answer, a server and headers don't count.
- Antigravity takes no images and has no place for a system prompt, which goes in front of the prompt instead. It
  keeps every conversation, so each is deleted once it answered; the person's own `GEMINI.md` applies.
- The sign-in stays with the tool, so scheduled crawls and the command line can use it too.

Keys are kept as all sign-ins are and sent in headers. They can come from `CRAWLCRAFT_OPENAI_KEY`,
`CRAWLCRAFT_GEMINI_KEY` and `CRAWLCRAFT_ANTHROPIC_KEY`, but then go only to the provider's own server.
An entered key stays with the server it was entered for: a profile, a crawl or an agent that names another one
gets neither.

Making images and speech (requests and default models: jar):

- Image Generation: OpenAI `/v1/images/generations` (gpt-image-1-mini), Gemini (gemini-3.1-flash-image; a
  model called imagen… through `:predict`), Ollama `/api/generate` at 1024 x 768 (x/z-image-turbo). The
  prompt's text says what to make; the content follows it.
- Text to Speech: OpenAI `/v1/audio/speech` (gpt-4o-mini-tts, voice alloy), Gemini
  (gemini-3.1-flash-tts-preview, voice Kore). The content alone is read; an extra parameter `voice` or
  `voiceName` picks another. Gemini sends bare samples, which become a WAV file.
- The file is kept with the page and in the saved crawl. Its cell shows format and size, and the URL's
  menu opens it with the computer's own program (ours). Bulk Export › AI writes the images or the sounds,
  a folder for each prompt.
- Gemini has one pace for all its kinds (ours; the original has one for each).

The prompt library (Add from Library; jar for its parts, ours for the file and the limits):

- Each provider comes with presets, listed under System: the sentiment, language and search intent of a
  page and alt text for images, embeddings where the provider makes them, and for OpenAI smaller
  embeddings (256 dimensions) and harmful content; for Gemini, embeddings tuned for similarity and for
  clusters (task prefixes, as Gemini documents them). Their names follow the original's; their prompt
  texts are ours.
- A prompt row's save button keeps the prompt, with a name and comments, under User. Those are kept for
  every provider in `ai_presets.json` in the settings folder (the original keeps a file for each preset);
  at most 500 (estimated).
- The window lists Name, Comments and Runs On, with a search over names and comments. Insert (or a double
  click) adds the picked preset as a new prompt, with a number after its name when that is taken.
  Duplicate copies a preset into User; Edit changes the name and comments of one there; Delete asks
  first. Import reads a file of one preset or a list and says how many of how many it took; Export writes
  the picked preset, or all of the provider's when none is picked. The original also edits a preset's
  prompt in the library; here a preset is changed by inserting it, changing the prompt and saving it again.

## Custom JavaScript

Configuration › Custom › Custom JavaScript and the Custom JavaScript tab. Runs only with JavaScript
rendering, on internal URLs.

- At most 100 snippets, each with a name of its own, a type and content types (one a line, matched
  whole, without case or parameters; blank for all; `text/html` at first). PDFs run none (all jar).
- An **action** changes the page: all that fit start once the render wait is over, then the longest of
  their waits (1 to 300 seconds, 1 at first) passes before the page is read (jar). Its errors show only
  in the page's Test.
- An **extraction** runs after the page is read; what it returns is the value, a list one value an item
  (jar). A promise is waited for. Ours: plain values need no helper, at most 100 values and 32,000
  characters each are kept, and a script that keeps the page busy for 15 seconds is stopped.
- The code is the body of a plain function (jar). Ours: an object named `crawl` with `error`, `save`,
  `download` and `load`.
- Errors stand in the first value's column, with the snippet's own line where it's known.
- Ours: files go only in `crawlcraft-snippets` inside the chosen folder, whatever name a snippet gives, as
  the crawled page can change what a snippet returns. Downloads are http(s), at most 200 a page, laid
  out as the website archive is.
- The tab lists internal 2xx pages, and other 2xx URLs a snippet ran on; one filter a snippet (jar).
- Test opens one URL and runs one snippet, saving nothing. Not there yet: a visible browser for tests.
- The snippet library is the window of the prompt library (see there), with Content Types as its third column (jar).
  System holds ten snippets of our own; Save to the Library keeps the selected one, with a name and comments, in
  `snippet_presets.json` in the settings folder. An inserted snippet gets the preset's name. The original's samples that
  call AI services have their counterpart in Configuration › API Access › AI.

## E-mail about a crawl

Settings › Notifications › E-mail, `crawlcraft-cli crawl --email-on-complete` and a scheduled task's
Notifications page send a summary of a crawl by e-mail (jar for the parts and the names; ours for the
files and the wording).

- Sent from: no account (default) or the person's own SMTP server: user name (an e-mail address, which
  is also the sender), password, host, port and encryption, TLS (STARTTLS, default) or SSL (TLS from the
  start). Port 0 takes the usual one, 587 or 465 (ours; the original leaves it empty). Encryption is
  always required: a server that offers neither isn't sent the password or the e-mail (ours). The
  original also signs in to Google or Microsoft accounts; that needs a registered app, not there yet.
- The addresses go in one field, separated by commas (semicolons and spaces work too); a bad one is named.
- Email on Crawl Complete (off by default) sends one when a crawl in the window ends, finished or
  stopped; a test e-mail checks the account.
- The e-mail says whether the crawl finished or was stopped and lists the crawl's name (the start URL's
  host), mode, start URL, internal HTML, internal indexable and non-indexable, URLs crawled, the duration
  and the counts of issues, warnings and opportunities (jar), as plain text and HTML.
- It can bring exports of the crawl, in one zip file: a scheduled task's Notifications page offers those chosen on
  its Exports pages that are CSV tables, and `--email-attachments` names those of the command line (jar). A
  segment's files and a folder's CSV files go with their export (ours). A zip over 20 MB isn't attached; the e-mail
  goes without it and says so (jar). It gives the number of files and the zip's size (jar).
- A crawl that was paused is said to be paused, not stopped (jar).
- The settings are kept in `email.json` in the settings folder, which the command line and scheduled
  crawls read too. The password isn't in it: it is kept as all sign-ins are, and the command line and
  scheduled crawls also read `CRAWLCRAFT_SMTP_PASSWORD` (ours; the original keeps it, encrypted).
- `--email-on-complete` fails the run when the e-mail can't be sent; a scheduled run records it as a
  warning in its history.

## Spelling & Grammar

From the original's settings classes, its texts and its checker's bytecode; the rest is marked.

| Subject | Behaviour | Source |
|---|---|---|
| Switches | Spelling and grammar apart, both off by default; a change counts for the next crawl | Observed |
| What is checked | Of each internal HTML page: the content area's text, the first title and the first meta description. Of a PDF, when Store PDF is on: its text and title | Observed |
| Language | The page's `lang`, or one chosen language for every page. A page that says only `en` takes the chosen kind of English | Observed |
| A language without a dictionary | Its spelling isn't checked, and the column, the empty table and the CLI say so. (The original checks such a page in the chosen language, which reports every word) | Our choice |
| Errors kept | At most 400 for each of the three parts of a page | Observed |
| Accepted words | Per language: a list saved with the configuration and a dictionary for every crawl. Case counts, except that a lower-case entry also accepts the capitalised word; an entry can be a phrase | Observed |
| Not checked | Code, `translate="no"`, text in another `lang`, names such as `crates.io` or `snake_case`, words in letters the language isn't written in, capitals, words with digits, addresses | Our choice |
| Grammar | No capital is asked of a paragraph's first word, as headings and captions are fragments | Our choice |
| Issues | Spelling Errors and Grammar Errors: Issue, Medium | Observed |
| Details tab | The errors of at most 100 selected URLs: type, error, context, detail, suggestions, part of the page, address; a choice of one part | Observed |
| Side tab | Each different error with its count, its URLs and their share of the checked pages; below it, how it stands on the first page that has it | Observed |
| Checking again | Crawled pages are checked again from their kept source (the first 512 KB), with the settings and words as they are now; a note says when the settings changed since | Observed; the size is ours |
| Ignoring | Ignore All adds the word to the configuration, Add to Dictionary to every crawl, Ignore Grammar Rule switches the rule off for the language. Each takes its errors off the results at once | Observed |
| Accepted with an apostrophe | An accepted word also counts with what an apostrophe joins to it: `Wikipedia's`, `Vikipedi'nin`, `l'Arabica` | Our choice |
| Dictionaries | English is built in (craft-proof's word list). 75 others are craft-i18n's Language packs, downloaded from GitHub on request, checked against their SHA-256 and kept in the app's folder. A Hunspell dictionary of the language that's already on the computer (the system's, LibreOffice's) is read before either, so results can differ a little between computers | Our choice |

## Help menu

- FAQ opens `docs/faq.md`. Debug... shows what a problem report needs (version, system, browser,
  folders, the last crash) to copy; the home folder is written as ~. The original's window also
  switches log groups and saves logs (jar); we keep no log, only a note of the last crash
  (`last-crash.txt` in the settings folder), and send nothing.
- Usage Stats (jar): crawls started, URLs crawled, time, the largest crawl, averages and how often each
  tab, export and issue came up, for this month, this year, last year or all time, with a chart that
  can add up. Counts are kept per day in `usage.json` in the settings folder and never sent; Delete
  All empties them (ours). Only crawls in the window count, when they end; an issue counts once per
  crawl. The original's yearly share card is left out.

## Focus mode

- View › Focus Mode and Settings › User Interface switch it; it is remembered. It shows only the tabs
  the current configuration fills, in the main, lower and right-hand rows, and changes nothing else
  (jar). Tabs unticked by hand stay hidden.
- A tab follows its own setting: External, Images, Sitemaps, Structured Data (any format), JavaScript
  (rendering), PageSpeed, Segments, Spelling & Grammar, and the custom tabs once one is set up. Tabs
  this version can't fill are hidden. The tabs of titles, headings, social tags, directives and
  accessibility, and the lower tabs of headers, cookies and source, follow their Extraction switch.
- The open tab shows even when its setting is off, so a click in Overview always leads somewhere (ours).

## Tree view

- The main table's second view button shows the tab's URLs (with its filter and search) as a
  tree: a Path column with each site (`https://host/`) as a top folder, each path segment as a
  folder and the last segment, with its query, as a page; a URLs column with how many URLs are
  at or under a folder; then the tab's own columns for the lines that are crawled URLs.
- A folder opens and closes by its arrow, a double-click, or Right and Left. A folder that was
  crawled itself (its URL ends in `/`) shows that URL's columns. Our choice: the tree is in name
  order (folders before pages); a column sort applies to the list view only.

## Choosing the main table's columns

- The "+" at the end of the header opens a menu: a window to arrange the columns, a reset, and a tick
  box for every column, which stays open while ticking. A numbered series (Title 1, Title 2...) has one
  line (jar).
- The window has the hidden columns on the left and the visible ones on the right, each with a search
  field. Buttons move the selected ones or all of them across, and the visible ones to the start, up,
  down or to the end; two more undo the window's changes and bring back the usual columns. A
  double-click moves a column across, Alt with the up and down arrows moves it in its list. What is
  shown again goes to the end. Every change counts at once (jar).
- Dragging a heading moves its column (jar). Its context menu sends it to the start or to the end (ours).
- Order, hidden columns and widths are kept between starts in `columns.json`, apart for the list and the
  tree, and for filters that have columns of their own (jar). A column that wasn't there before
  comes after the one it usually follows; a later one of a series is hidden when the first is.
- Exports, the MCP server and the lower URL Details tab keep every column, whatever the table shows.
- Ours: the last visible column can't be hidden, the tree's Path and URLs columns stay first, and the
  window's lists have no dragging.

## Searching the main table

- A plain text finds the addresses that contain it, in any letter case. A text written as rules finds the URLs the
  rules hold for, in any column: `[Address] Contains 'shop' And [Word Count] Less Than '200'` (jar).
- Rules: a column's name in brackets, an operator and a text in quotes. Operators are those of the segments, in words or
  as a sign (`~ = { } : > <`), and `Is Empty`. `Not` or `!` goes before the column or the operator, `^` before the text
  makes letter case count, `And` or `&` binds closer than `Or` or `|`, and a backslash goes before a quote or a
  bracket. Names are those on the screen, or the English ones (jar; brackets in pairs need no backslash, ours).
- The mark in the field says what the text is: nothing, a text, rules, or a mistake, with the reason in its tooltip. With
  a mistake every row is shown. A text that doesn't start with a whole rule is a plain one (jar).
- The button in the field opens Advanced Table Search: the rule editor of the segments, with the columns the table shows.
  OK writes the rules into the field (jar).
- Ours: the table follows while typing (the original waits for Enter), and rules may be about a hidden column.

## Searching the lower tables

- Each lower table has a search field of its own, with the same texts and rules as the main table's; the rules are
  about the table's columns. HTTP Headers searches both its tables at once (ours). The n-grams and the pages beside them
  have a field each, and so have the links and the anchor texts of Inlinks and Outlinks (jar).
- A plain text looks in one column (jar): Inlinks `From`; Outlinks, Resources and Image Details `To`; URL Details `Name`;
  HTTP Headers `Header Name`; Cookies `Cookie Name`; Chrome Console Log `Description`; Rendered Page `Resource`;
  Duplicate Details the duplicate's address; anchors the anchor text; N-grams the n-gram or the page's URL. In
  Accessibility Details and PageSpeed Details it's the first column of the table on the right; their trees stay whole.
- Spelling & Grammar Details (the error's text) and Structured Data Details (a plain search of the tree) have no field
  in the original.

## Site Structure and Response Times tabs

From the original's panel classes and texts.

- Site Structure: the internal URLs as sites, folders and files, with the URLs at or under each. The view
  adds columns: Indexability (the default), Indexability Status, Response Codes or Crawl Depth. Most URLs
  come first, and it opens to the second level. Two buttons open or close a level; a folder opened or
  closed by hand stays so until then.
- Every column sorts folders among their neighbours (the original sorts by URLs only). A click on a URL
  that was crawled selects it in the main table (ours). The context menu shows the folder in the Internal
  tab's tree view. Export writes every folder and file, whatever is open (ours).
- Crawl depth, below it: a chart or a table of the internal URLs at each depth, 0 to 9, then 10 and more.
  A 2xx answer counts only when it is HTML; any other answer counts whatever its type. The chart splits
  each bar by kind of answer.
- Response Times: the internal URLs of any type that answered, in ranges of one second up to 10 and over,
  with their share, the average and a chart.
- The Dashboard's Crawl Depth and Response Times graphs show the same counts.

## SERP Snippet tab

- The page as a search result, a table of its numbers and a form (jar). No export, search or count.
- Widest texts in pixels, and font sizes (jar):

  | Device | Title | URL | Description | Fonts: title, URL, description |
  | --- | --- | --- | --- | --- |
  | Desktop | 561 | 340 | 985 | 20, 14, 14 |
  | Mobile, Tablet | 583 | 226 | 1020 | 20, 12, 14 |

- Title and description: spaces put together, cut between words, " ..." after a cut. The URL reads as
  scheme and host, then the path's parts with "›" between them.
- The table has characters (length, displayed, truncated) and pixels (length, available, remaining).
  Truncated and remaining are red when something is cut, else green.
- Editing the title or description changes the crawl's results: tables, filters and the SERP Summary
  report have the new text. Revert Changes brings back what the page had when it was selected; after
  another URL is selected the change stays (jar). An edit is put in the results when its field is
  left, not at each key (ours: the analysis runs again each time).
- Keywords: whole words in any case, shown in bold; they don't change the cut. The description prefix
  (80 characters at most) takes room from the description, the rich snippet line doesn't (jar).
- The site's icon isn't loaded; the circle has the host's first letter (ours).

## Rendered Page tab

- While a page is rendered, each request is checked first (jar). Not loaded: files robots.txt
  disallows, when it's respected; what Exclude names; kinds of files the crawl doesn't check;
  `/favicon.ico`.
- The table has the files the page asked for, each address once: Blocked Resources (chosen first) or All
  Resources, beside the screenshot (jar). Blocked: the answer is neither 2xx nor 3xx (jar), so also
  files with no answer and those robots.txt disallows. The "Pages with Blocked Resources" filter and
  export go by the same rule.
- Left out: requests the page stopped itself, those still running when it was read, and files the
  configuration keeps from loading. At most 2,000 are kept for a page (ours).
- The original shows the crawl's own record of each file; here it's what the browser got, so a file
  that isn't in the crawl is listed too (ours).
- A screenshot too tall to be seen whole is shown by its width and scrolled (ours). Its
  context menu saves it, as PNG (the original saves JPG).

## HTTP Headers and Cookies tabs, and empty link tables

- HTTP Headers has two tables, the request's headers and the response's, each Header Name and Header Value;
  the response's begin with Status and Status Code. The context menu copies a name or a value (jar).
- The request's headers are those that went over the network. The values of those that hold a password, a
  key or a cookie are not kept, and the table says so (ours).
- Cookies lists the cookies of every selected URL, with its address (jar).
- A cookie's expiry is how long it lasts from the response on, in the largest of days, hours, minutes and
  seconds that fits; or that it ends with the session, or at once (jar). It is counted from the response's
  `Date`; without one, `Expires` is shown as written (ours). `Max-Age` goes before `Expires` (RFC 6265, 5.3).
- Both tabs say when the configuration doesn't keep what they show. Inlinks and Outlinks, when empty, list
  what the reason may be (jar).

## Chrome Console Log tab

- Level, Description, Occurrences, Stack Trace, Issue URL and Address, for every selected URL (jar).
- Equal entries of a page are one row that counts them; the JavaScript tab's numbers count each occurrence.
  Order: errors, warnings, info, debug, Chrome issues, then by text (jar).
- The places in a message (`%s`, `%d`, `%i`, `%f`, `%o`, `%O`) are filled in and `%c` styles dropped (jar).
- Stack Trace is the first place in the script: function, line, column; Issue URL the file it is in (jar).
  We count lines and columns from 1, as the browser shows them (ours).
- Messages about files the crawl refused to load are left out (jar).
- A Chrome issue shows its kind and the reasons among its details (ours).

## N-grams tab

- Counts runs of 1 to 6 words over the selected URLs: N-gram, Total, Density and one column for each
  source (jar). Sorted by Body Text, most first. A filter shows one source's n-grams.
- Sources: the content area's text; that text without its links; H1 and H2; titles; anchor and alt texts of
  followed inlinks (jar). Total adds body, titles, anchors and alts: the others are body text already (jar).
- Density is the body text's count over all n-grams of that length in the body text (jar).
- A sentence ends at a line end, or at `.`, `?` or `!` with a space after it; no n-gram goes over it (jar).
  Brackets, quotes and commas are left out; words are lower case and cut after 50 characters (jar).
- Single words have only letters, and stop words of the page's language (English when it has none) are left
  out; longer runs keep every word (jar). Our stop words are the Stopwords ISO lists. Turkish and
  Azerbaijani are written in lower case with their own rules for I and İ (ours).
- Unlinked: each link takes one use of each n-gram in its text. We compare whole words (ours; the original
  also finds parts of words).
- Beside it: the pages that use the picked n-grams, with their inlinks, depth and link score, or a word
  cloud of the 100 most used, 8 to 80 points on a linear scale, made to fit the room (jar; see Word clouds).
- Needs the kept HTML (jar).

## Accessibility Details tab

- A tree of Fail, Incomplete, Not Applicable and Pass for the selected URLs, each with its rules: Issue,
  Guidelines and Impact. The first two start open. Rules are sorted by impact, the worst first, then by
  guideline (jar).
- Beside it the address and the place (a CSS selector) of every element the picked rule names, with a link
  to the rule's help (jar).
- A place's menu shows the element in a browser window, with a frame around it, or marked in View Source
  (jar: in the browser, and in the rendered HTML).
- Impact, and whether a broken rule is a failure or needs a person's review, follow the rule catalogue
  the original reports against (axe-core's published rule list, 4.14). The tab's filters count both (jar).
- The places are read from the kept HTML when a rule is picked. Contrast and target size are measured in
  the browser, so their places (100 a page at most) are kept with the page (ours).
- Not Applicable is worked out from what each rule is about (ours). Rules we don't run aren't listed.

## Structured Data Details tab

- A tree of the page's items and their properties, beside the issues of the picked row: validation type,
  severity and details (jar). The blocks that can't be read come first (ours).
- A row with a problem has a mark, and so has one that holds such a row (jar). A search keeps the rows
  that a match is in (ours).
- A JSON-LD block that can't be read shows why, and that it wasn't checked (jar).
- Show JSON-LD, there and in the tree's context menu, opens the block's text in a window: Prettify, Copy
  and Open in JSON-LD Playground (jar). Prettify keeps the order the text has and works on broken JSON
  too. The playground gets the text after the `#` of its address, which a browser doesn't send; over
  100 KB the button is off (ours).

## Duplicate Details tab

- A row for each duplicate of each selected page, the closest first: both addresses, the similarity, and
  the duplicate's indexability and its status (jar); the kind of duplicate is ours. Exact duplicates
  count as 100% (jar).
- Beside the table, the text of both pages by the content area, the rendered page's when there is one,
  with the words that differ marked; white space makes no difference (jar). Both sides scroll
  together, each under its address (jar).
- With up to 20 pages selected, each is compared with every other page. With more, the pairs are found
  as for the Near Duplicates filter. The table shows 5,000 rows at most; Export writes all (ours).

## Image Details tab: the picture

- Beside the table, the picture at the selected row's address (jar). It's fetched when the row is
  selected, with the crawl's settings (jar), and follows redirects (ours). Rows with several addresses
  selected show none (jar).
- PNG, JPEG, GIF (its first frame), WebP, BMP and ICO are shown. SVG and AVIF aren't; the pane says why
  a picture can't be shown.

## View Source tab

- A choice of HTML, Visible Content or Markdown, a Show Differences button, and the original beside the
  rendered page, each with a search (count, next, previous, Enter) and an export (jar). The rendered
  side is shown when the crawl renders or the page has rendered HTML (ours).
- Show Differences needs both sides. HTML is compared with a line for each element, since many pages
  are written in one line; three unchanged lines stay around each change (ours). A comparison that
  takes over half a second gives a coarser result (ours).
- Visible Content and Markdown are made as the bulk exports make them: the content area and the
  Markdown page's options apply.
- Markdown has a preview (jar). It shows headings, lists, quotes, code, tables, bold and links;
  pictures show their alternative text (ours).
- A search lists 10,000 places at most (ours).

## Issues tab layout

- A bar with Export, a choice between the issues found in the crawl and every issue checked
  for (with 0 URLs too), a search of issue names and a reset button.
- A row of buttons, one shown at a time: Issues, Warnings, Opportunities, Total and Disabled,
  each with its count for the current choice and search.
- The table's Issue Type and Issue Priority cells carry a mark with their name: a red circle
  with "!" for an issue, an amber triangle for a warning, a blue circle with "i" for an
  opportunity; a ring with an arrow up (high), a bar (medium) or an arrow down (low). Headers
  sort. Copy in the row menu puts the selected issues' lines on the clipboard.
- Below the table, behind an edge that can be dragged: Copy, the selected issue's name and a choice
  between Details (what it means, how to fix it, a link to read more) and Graph (the graph of the
  issue's tab, as in the Overview). It explains one issue; with none or several selected it says so
  (jar). The texts are our own, in `crates/engine/data/issue-help.tsv`.
- Reports › Issues Overview: both exports have the columns Issue Name, Issue Type, Issue Priority,
  URLs, % of Total, Description, How To Fix and Help URL. All Issues lists those not found too (jar).
- The row menu works on every selected issue: disable or enable it, set its type or priority, or go
  back to the defaults. The red button undoes every change, after a question (jar).
- The changes are part of the configuration, so a profile and a saved crawl keep them, and opening a
  crawl brings its own (jar, `seo.spider.config.IssueOverridesConfig`). They need no new crawl.
- A disabled issue is left out of the Issues tab, the counts, the Dashboard, the segments' counts and
  every export of issues. Its URLs stay in their tab's filter (jar). The Disabled list shows it whether
  it was found or not (ours).

## Advanced switches: srcset, fragments, HTML validation, assume HTML

- Extract Images from srcset Attribute (off by default): the images an `<img>` or `<source>`
  lists in `srcset` are read as images of the page too. A candidate's URL runs to the next
  space and its descriptors to the next comma, as HTML reads them; data: URLs are left out.
- Crawl Fragment Identifiers (off): links keep their `#fragment`, so `page#a` and `page#b` are
  URLs of their own (a bare `#` still goes nowhere).
- Perform HTML Validation (on): when off, page structure isn't checked, so the Validation tab's
  filters stay empty.
- Assume Pages are HTML (off): an answer without a Content-Type is read as HTML whatever its URL
  ends in (without it, the URL's extension decides).

## Max valid document and resource size

- Preferences › Max Valid Document Size (MB) and Max Valid Resource Size (MB), 2 each by
  default (1 to 100; a MB is 1,000,000 bytes; jar), set the Validation tab's "HTML Document Over N MB" and "Resource Over N MB"
  filters; the filters' names carry the number.

## Advanced switches: HSTS, ignoring non-indexable and paginated pages

- Respect HSTS Policy (off by default): once an https:// answer from a host carries
  Strict-Transport-Security (max-age not 0), that host's http:// URLs are reported as a 307 with
  the status "HSTS Policy" to the same URL over https://, without a request; with
  includeSubDomains its subdomains are covered too. Our choice: links seen before the header
  arrives are fetched as they are.
- Ignore Non-Indexable URLs for Issues (on): non-indexable pages are left out of every filter of
  Page Titles, Meta Description, Meta Keywords, H1, H2 and Social; of Content's Low Content and
  Readability filters; of Structured Data's Missing, Validation and Rich Result errors and
  warnings; of Orphan URLs; and of Pages With High Crawl Depth. They stay in All, and don't count
  toward anyone's duplicate title, description, keywords, heading or social tag (jar).
- Ignore Paginated URLs for Duplicate Filters (on): pages with a `rel="prev"` (page 2 on) are left
  out of the duplicate filters and counts of titles, descriptions, keywords, headings and social
  tags (jar). Duplicate content has its own switch (Duplicates).
- Changing either Ignore switch works the analysis out again at once.

## Certificate checks

- Our choice: a crawl checks a site's certificate with the operating system's own check, as a
  browser on it does: its trusted roots, and on macOS and Windows a missing intermediate
  certificate the site didn't send is fetched. Some sites only work that way (an incomplete
  chain failed as "invalid peer certificate: UnknownIssuer" with the bundled list alone).
  Expired, self-signed and wrong-host certificates are still refused. With certificates added
  under Settings › Trusted Certificates, the bundled web roots plus those are used instead.
- Discover lists the certificates a site shows, so that a private authority can be trusted without
  its file. The original asks its own website, which only helps behind a proxy that replaces
  certificates (jar); ours asks the site the person names, through the proxy if one is set. The last
  one shown is ticked when crawls don't trust the site. `crawlcraft-cli certificates <URL>` does the same.

## Cookie Storage

- Session Only is the default (jar).
- Do Not Store: cookies are read and shown (URL Details, the cookies summary), never sent back.
- Persistent: cookies are kept and sent back during one crawl, as a browser does: for their
  host, or with `Domain` for that domain and its subdomains (a domain the page isn't on is
  refused); for their path (a cookie without `Path` is kept for the request's folder); `Secure`
  ones only over https. One set again replaces the old; `Max-Age` 0 or a past `Expires` removes
  it.
- Refused: a `Domain` that is a public suffix (`co.uk`), a `Secure` cookie set or replaced over http, and one over
  4096 bytes. At most 180 cookies are kept for a domain and 3000 in all; the oldest go first.
- Session Only: the same, but for one page only: its cookies go with the other requests made for
  it (an escaped-fragment snapshot) and are forgotten before the next page.
- The setting covers our own requests. Pages rendered with JavaScript share one browser profile for
  the crawl, whatever it says.

## Respect noindex, Canonicals, Next/Prev

- Each is off by default. When on, an internal or external HTML page answering 2xx that has a
  noindex (or none) directive, is canonicalised to another URL, or has a `rel="prev"` is still
  crawled, but it is left out of the results: no row in any tab. Its links are handled by the
  usual scope, following and limit rules (an external page's links aren't followed, as without
  the switch), and the links it holds count toward their targets' inlinks.
- The page is kept apart from the results (`CrawlData.left_out`): the progress counts it as
  crawled, it counts toward the crawl total limit, it is saved with the crawl and comes back
  when the crawl is opened, it can be crawled again by its address, and the list-mode export
  still writes its row so the file lines up with the uploaded list.

## Link Metrics: Majestic, Ahrefs and Moz

The Link Metrics tab holds internal HTML pages and PDFs (and pages robots.txt blocks), with each link provider's
metrics. Configuration › API Access › Majestic, off at first:

- The user's own Majestic API key, entered or in `CRAWLCRAFT_MAJESTIC_KEY`, is sent as `app_api_key`. Connect asks
  GetSubscriptionInfo and shows the units left.
- Data Source: Fresh (at first) or Historic. Metrics are chosen at four levels: the URL as it is, the URL without its
  scheme (HTTP and HTTPS together, which has no topics or anchors), its subdomain and its domain (an address by number
  is its own domain). At first: External Backlinks, Referring Domains, Trust Flow and Citation Flow of the exact URL.
- Each page is asked about as it's crawled. One GetIndexItemInfo carries the levels of up to 20 pages waiting their
  turn (jar), each shared item once; Trust Flow Topics come with it (five). Anchor Text asks GetAnchorText (ten,
  each with its referring domains), Topics GetTopics (five, six columns each). A subdomain or domain is asked about
  once a crawl and shared by its pages.
- Ours: with anchors or topics of the URL itself chosen, pages are asked about one at a time, since each needs its own
  requests anyway. A batch Majestic or Ahrefs refuses is asked again page by page, so one bad address fails alone.
- An item Majestic doesn't know (Status other than Found or MayExist) leaves its cells empty. A refused key or
  used-up units stop the requests; a server error is tried again.
- Headings: "Majestic <metric> - <level>"; the status column says Success or why it failed.
- Ours: the cost lines count index item units and anchor/topic requests a URL, best when every URL shares its
  subdomain and domain, worst when none does. `crawl --majestic` uses the saved metrics.

Configuration › API Access › Ahrefs, off at first:

- The user's own Ahrefs API key (version 3), entered or in `CRAWLCRAFT_AHREFS_KEY`, is sent as a Bearer token.
  Connect asks limits-and-usage and shows the subscription and the units left for the key and the workspace.
- Metrics are chosen at five levels: the exact URL, the URL over HTTP and HTTPS, its folder (prefix), its host with
  its subdomains and its host alone. URL Rating is only at the first two, Domain Rating and Ahrefs Rank only at the
  last two. At first: URL Rating, Backlinks, Referring Domains, Organic Traffic, Organic Cost and Organic Keywords of
  the URL over HTTP and HTTPS. Options: Country Filter (none at first) and Volume Mode (Monthly or Average), which
  change the traffic, keyword and cost numbers.
- Each page is asked about as it's crawled. One batch-analysis request carries up to 100 targets (jar): the levels
  of the pages waiting their turn, as many whole pages as fit. A host is asked about once a crawl and shared by its
  pages. Top Organic Traffic By Country shows as "country -> traffic" pairs.
- A refused key or used-up units stop the requests; too many requests wait a minute; a server error is tried again.
- Headings: "Ahrefs <metric> - <level>"; the status column says Success or why it failed. `crawl --ahrefs` uses the
  saved metrics.
- Ours: the cost lines count targets a URL, best when every URL shares its host, worst when none does.

Configuration › API Access › Moz, off at first:

- The user's own Moz access token, entered or in `CRAWLCRAFT_MOZ_TOKEN`, is sent as `x-moz-token` to Moz's JSON-RPC
  API. Connect asks quota.lookup and shows the rows used and allowed. Account Type: Free (at first), which asks
  once every ten seconds, or Paid.
- Each metric belongs to a level: the page, its subdomain or its root domain. Page is always shown; at first also
  Page Authority and External Pages to Page. Follow counts are the totals less their nofollow part.
- Each page is asked about as it's crawled: data.site.metrics.fetch for the page, and for its host and its root
  domain when their metrics are chosen (those once a crawl, shared by their pages); Brand Authority asks
  data.site.metrics.brand.authority.fetch of the root domain.
- A refused token stops the requests; too many requests wait a minute; a server error is tried again.
- Headings: "Moz <metric>"; the status column says Success or why it failed. `crawl --moz` uses the saved metrics.

## Scheduling

File › Scheduling (studied in the original's scheduler package). The original keeps no list of its own: each
task is an entry of the system's scheduler, holding the whole command line and its name, description, start
and interval as extra keys. It uses a launch agent on macOS (`StartCalendarInterval` with Hour and Minute, plus
Weekday for weekly and Day for monthly), the user's crontab on Linux, and the Task Scheduler on Windows.

- A task has a name, a project, a description, a first run (date and time), an interval (Once, Daily, Weekly,
  Monthly) and Enabled. Spider options: headless (needed for exports), crawler mode (spider or list), the list's
  source (a file or a sitemap URL), the crawl seed and a configuration profile. A tick for each API to use.
- The next run follows the interval from the first run: the same time each day, the same weekday each week, the
  same day each month (months without that day are skipped, as the system schedulers do). A task that is off,
  or ran once, has none.
- A headless run crawls without a window, saves the crawl in the library (headless, in the task's project,
  made if missing) and writes the exports. Each run goes in the history with its start, end, outcome (success,
  success with something left undone, such as an API that stopped, or error) and message.
- Ours: the task is a JSON file in the app folder's `scheduling` folder, and the system entry runs
  `crawlcraft --task <file>`, so the command line stays short. The exports are a Multi-Export. `crawlcraft-cli
  task <file>` runs a task at once. A scheduled run has the remembered sign-ins and keys, and those in
  environment variables, which come first. A run that opens a window isn't written in the history.
- The window (File › Scheduling, Command+T or Ctrl+T): a search over the tasks; a table of Task, Interval, Next
  Run (N/A when it won't run again), Valid and Enabled; under it Add, Duplicate, Edit, Enable or Disable, Run Now
  and Delete at the left, Import, Export and History at the right. The context menu adds Copy Command. Run Now
  starts a headless task in the background and any other in a new window. Export writes the picked task to a
  `.task` file; Import adds a file's tasks as new ones.
- Configure Task has the pages General (name, project, description, Auto Compare Crawls, date and time with the
  interval, Enabled), Spider (headless mode, crawler mode, list source in list mode, crawl seed, crawl config, Log In to Sites),
  APIs (a switch each), Exports with Tabs, Bulk Export and Reports under it, and Notifications. Exports and
  Notifications are for headless tasks only; their addresses get the e-mail about the crawl, with
  the CSV exports ticked there.
- Log In to Sites, on by default, gives the crawl the sites' passwords and logins that are remembered (ours). The original
  takes them from an encrypted file chosen as the task's Auth Config, or from the default one (jar).
- A task that crawls in a window has the window's network settings, keys and sign-ins, and waits for the remembered ones.
- The exports can go to Google Sheets, with the remembered sign-in (jar: with the account chosen). Pages, sitemaps, the
  crawl itself and a comparison still need a folder.
- Auto Compare Crawls compares each crawl with the project's one before it (jar). Ours: it looks for every change there is
  to look for and writes the tables of `crawlcraft-cli compare` next to the exports, so it needs a headless task with a
  project and a folder for them. The project's first crawl has nothing to be compared with, which is no error.
- Scheduling History lists each run's status, task, project, start, end, duration and message ("No reason
  given" for an error without one), newest first, with the counts of crawls, successes, errors and running ones
  and when it was last read. Refresh reads it again; Clear All empties it after asking.
- A run holds a lock file while it goes on. A run written down as running whose lock nobody holds was cut short (the
  computer went off, the process was killed): it becomes an error that says so (jar). This is looked at when the
  history is shown and when a task starts. A task that is running can't be edited (jar), nor switched on or off (ours).
- Opening the window repairs and tidies (jar): tasks whose program is gone, because CrawlCraft was moved, are pointed
  at the running one and named in a message; tasks whose file can't be read are listed, with an offer to delete them.
  An AppImage is entered by its own path, not that of the folder it runs from, which is gone once it quits.

## Comparing two crawls

- Two saved crawls are compared; the one that started later is the current one (jar). `--in-order` takes the first
  named as the current one instead (ours). A crawl isn't compared with itself (jar). `--project` takes the project's
  two latest crawls (jar), by when they were saved (ours).
- For every filter of every tab (jar): the URLs in it now and before, and four kinds of moves. Added: in both crawls,
  only now in the filter. New: in the filter now, not in the previous crawl. Removed: in both crawls, no longer in the
  filter. Missing: was in the filter, not in the current crawl. Change is current less previous, Change % is that
  over previous; from nothing to something it is 100 (jar).
- Each crawl's filters are judged with its own settings (jar). Custom searches, extractors and snippets are the same
  filter when their names are (ours).
- URL mapping changes the previous crawl's URLs with the rules of URL Rewriting before they are looked for (jar). When
  two of them become one URL, the first counts and the others are left out and named by number (ours; in the original
  the last one read counts).
- Change detection looks at the internal HTML pages that are in both crawls, in what is chosen; nothing is chosen at
  first (jar). Texts are compared exactly, and only the first title, description and H1. Indexability is its status, not
  only yes or no. Structured data is the number of different types. What is compared needs to have been stored in both
  crawls, or nothing counts as changed (jar; for titles, descriptions, H1 and Indexability ours); the command says so (ours).
- Content changed when the text isn't the same and at least 10% of it is different (jar), by the signature near
  duplicates are found with. Texts under five words have none: next to a longer text they are wholly different, and two of them
  never count as changed (ours).
- Ignoring non-indexable pages keeps only those indexable in both crawls (jar).
- `crawlcraft-cli compare` writes `comparison_overview`, `comparison_issues`, `comparison_urls` (every move) and
  `change_detection`, the last with no rows when nothing was looked for (ours).
- A filter that waits for Crawl Analysis in either crawl has no numbers (ours).
- Mode › Compare: the top bar picks the two crawls from the library, one at a time or both at once (jar); of two the
  later saved is the current one (ours). Exchange only swaps the picks, and Compare then runs (jar). It runs beside the
  window (ours).
- The overview has the columns above, and a click on a number lists its URLs. The list beside a tab's filters does the
  same: Current, Previous, Added, New, Removed, Missing. Current, Added and New show the page as the current crawl has
  it, the other three as the previous one has it, with "Showing" under the table (jar).
- The Issues tab lists the issues of either crawl, as Issues Comparison does, with Current, Previous, Change, Change % and
  the four kinds of moves (jar). A click on a number lists its URLs, as in the overview (ours).
- Nothing of the two crawls can be changed there, their settings included (jar). Bulk Export and Reports have a Current
  and a Previous menu (jar), and `_current` or `_previous` in the file's name (ours). Multi-Export and the sitemaps are of
  the crawl shown (ours).
- Reports also has Crawl Overview Comparison (the site, date and time, the totals, every tab's filters, the depths and the
  response times) and Issues Comparison: every issue that is in one of the crawls and not switched off in that crawl's
  settings (jar), with the kind and priority the current crawl gives it (ours). A filter a crawl can't tell has no numbers
  in either (ours).
- Change Detection is the last tab, there only in this mode. All lists the pages looked at, and each other filter those that
  changed in one thing (jar), as the current crawl or the previous one has them. The columns are the thing itself in both
  crawls; Change and Change % when it is a number, Similarity Match % and Change % for the content; the indexability in
  both for what is on the page itself; and the crawl's time. All has every one of them but the structured data (jar).
- In the overview, Change of such a filter is how many pages changed and Change % their share of those looked at; nothing
  moves (jar). A filter that wasn't chosen, or that one of the crawls stored nothing for, has no numbers, and the table says
  why it is empty (the original shows 0; the texts are there too).
- The gear opens the Compare settings: Change Detection, and URL Mapping with the rules of URL Rewriting (jar). They are kept
  with the app's settings, and OK compares the two crawls shown again (ours). When URLs were mapped the line under the table
  says so (jar).
- Leaving the mode, or opening or starting a crawl, brings the window's own settings back. An agent of the MCP server
  meanwhile has the window's own, empty session, not the two crawls (ours).
- Each lower tab but URL Details has a list of its own for which crawl it shows: Auto (the crawl the main table shows),
  Current or Previous. Inlinks, Outlinks and Resources also have Added and Removed, View Source and Rendered Page also
  Compare, both crawls side by side (jar). URL Details has a column for each crawl instead (jar).
- The selected page is looked for in the other crawl by its mapped URL, and a page picked in the lower window is
  picked in the main table by its own URL there (ours). When that crawl doesn't have it, the tab says so (jar).
- Added lists the links only the current crawl has, Removed those only the previous one has. A link is the same when
  everything kept about it is, after the URL mapping, and one that is there twice counts twice (jar; which fields count
  is ours). Links by anchor text aren't offered for these two (ours).
- View Source compares the rendered HTML when both crawls have it, else the original (ours). Show Differences has the
  previous crawl on the left (ours).
- Site Structure has one tree of the URLs of both crawls, by their mapped URLs, and it, Crawl Depth and Response Times are
  tables of Current, Previous, Change and Change % (jar). A URL only the crawl not shown has can't be selected (ours). The
  context menu shows a folder in the Internal tab's tree of either crawl (jar); one the mapping renamed isn't offered for the
  previous crawl (ours). Export writes these tables (ours).
- The content check can have a content area of its own (jar). Ours: it is off until chosen, and then the HTML both crawls
  kept is read again (the rendered one when both have it), as only the texts' signatures were saved with the area each was
  crawled with. A page without HTML in one of them is compared as it was crawled.
- A comparison of two library crawls stays in File › Crawls with the mode Compare (jar), in their project when they share one
  (ours). Opened, the two are compared again with the settings it was kept with, which become the window's (ours: only the
  two ids and the settings are kept, in `comparisons.json`, so an older version reads the library as before). The same two
  crawls stay one row (ours). It can't be opened once one of them is deleted (jar). Scheduled comparisons are kept too (jar).

## MCP server in the window

MCP › Start MCP Server, Stop MCP Server and Configure (studied in the original's mcp package and settings page).

- The original serves streamable HTTP on 127.0.0.1 only, on port 11435 unless set otherwise, with one folder for
  files, a longest reply of 100000 bytes, and a switch to start with the application (off). The status bar says
  that the server is active. Its embedded script runtime isn't in ours.
- Ours answers at `http://127.0.0.1:11435/mcp`. Each POST holds one message and gets one JSON reply; there are no
  event streams or batches. A request must name this computer in its Host header, and in Origin if it has one, so
  a web page elsewhere can't reach the server through the browser. Any program on this computer can.
- The tools are those of `crawlcraft-cli mcp`, with its read folder, write folder and longest reply, but they act
  on the window's crawl. Before an agent's call replaces that crawl, the window saves it to the library as it
  does before its own commands, then shows the new one. A `crawl_wait` call is held without blocking the window.
