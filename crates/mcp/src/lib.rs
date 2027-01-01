//! The crawler as an MCP server, for AI agents (`crawlcraft-cli mcp` serves it over stdio). Every tool runs
//! an engine command or reads what the crawl found, so an agent can do what the window does. Files
//! are read only inside the read roots and written only inside the write roots.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use craft_mcp::roots::{Access, Roots};
pub use craft_mcp_server::Server;
use craft_mcp_server::{Effect, Info, Options, Tools, object, string, text_result, tool};
use crawlcraft_core::keywords::{HEADINGS, Limits, List, cells};
use crawlcraft_core::query::{Field, Op};
use crawlcraft_core::snippets::{self, Snippet, SnippetKind};
use crawlcraft_core::spelling::{ErrorKind, LanguageError, rule_of};
use crawlcraft_core::{CrawlConfig, FilterId, TabId, segments};
use crawlcraft_engine::bulk::Bulk;
use crawlcraft_engine::multi::MultiExport;
use crawlcraft_engine::reports::Report;
use crawlcraft_engine::segments::View;
use crawlcraft_engine::sheet::Format;
use crawlcraft_engine::{Command, LinkTable, LinkView, Session, SpiderState, export, issues, proofing, spelling};
use serde_json::{Value, json};

/// Longest request line read, in bytes.
const MAX_LINE: usize = 4 << 20;
/// Rows a `rows` call returns when it doesn't say.
const DEFAULT_ROWS: u64 = 100;
/// Most rows one `rows` call returns.
const MAX_ROWS: u64 = 1000;
/// Longest a `crawl_wait` call waits, in seconds.
const MAX_WAIT: u64 = 600;

/// Serves MCP on stdin and stdout until the client closes stdin.
pub fn serve(read: &[PathBuf], write: &[PathBuf], max_response: usize) -> Result<(), String> {
    let mut server = server(read, write, max_response).map_err(|e| format!("crawlcraft-cli mcp: {e}"))?;
    let stdin = std::io::stdin().lock();
    let stdout = std::io::stdout().lock();
    server.serve(stdin, stdout).map_err(|e| e.to_string())
}

/// The server, with a session of its own; refused without a read root and a write root.
pub fn server(read: &[PathBuf], write: &[PathBuf], max_response: usize) -> Result<Server<Crawler>, String> {
    let roots = Roots::required(read, write).map_err(|e| e.to_string())?;
    let info = Info { name: "crawlcraft", title: "CrawlCraft", version: env!("CARGO_PKG_VERSION"), max_line: MAX_LINE };
    let options = Options { website_url: Some("https://github.com/ByEzel93/CrawlCraft".into()), tool_errors_as_results: true, ..Options::default() };
    let tools = Crawler { session: Session::default(), roots, max_response };
    Ok(Server::new(info, tools).with_options(options))
}

/// The longest message the server reads, in bytes.
pub const MAX_MESSAGE: usize = MAX_LINE;

/// The longest a `crawl_wait` call waits, in seconds.
pub const LONGEST_WAIT: u64 = MAX_WAIT;

/// The tools, over the session they act on.
pub struct Crawler {
    session: Session,
    roots: Roots,
    /// Longest tool reply, in bytes; a longer one is refused with a hint to ask for less.
    max_response: usize,
}

fn urls_prop(desc: &str) -> Value {
    json!({"type": "array", "items": {"type": "string"}, "description": desc})
}

fn integer(desc: &str) -> Value {
    json!({"type": "integer", "minimum": 0, "description": desc})
}

fn tab_prop() -> Value {
    let ids: Vec<&str> = TabId::ALL.into_iter().filter(|t| t.supported()).map(|t| t.id()).collect();
    json!({"type": "string", "enum": ids, "description": "The tab, by id (the `overview` tool lists them with their filters)."})
}

fn segment_views() -> Vec<&'static str> {
    View::ALL.into_iter().map(View::id).collect()
}

fn filter_prop() -> Value {
    string("The filter's label as `overview` lists it, for example \"Missing\" or \"Client Error (4xx)\". Leave out for All.")
}

fn list_prop() -> Value {
    json!({"type": "string", "enum": List::ALL.map(List::id), "description": "Which keywords (default all)."})
}

fn path_prop(access: Access) -> Value {
    let root = if access == Access::Read { "read" } else { "write" };
    string(&format!("The file, inside a {root} root; a relative path is taken from the first {root} root."))
}

impl Tools for Crawler {
    fn instructions(&self) -> String {
        format!(
            "CrawlCraft crawls websites and audits them for SEO. Start a crawl with `crawl_start` (or `crawl_list` for given URLs), \
             wait for it with `crawl_wait`, then read the results: `overview` for every tab and filter with its count, `issues` for \
             the problems found, `rows` for a tab's URLs and `url` for everything about one URL. Exports write CSV or XML files. \
             Files: {}.",
            self.roots.describe()
        )
    }

    fn list(&mut self) -> Vec<Value> {
        let none = || object(json!({}), &[]);
        vec![
            tool(
                "crawl_start",
                "Start a crawl",
                "Forget the current results and crawl a site from this URL, in the background. Fails while a crawl is running: stop it first.",
                object(json!({"url": string("The URL to start from.")}), &["url"]),
                Effect::Replaces,
            ),
            tool(
                "crawl_list",
                "Crawl a list of URLs",
                "Forget the current results and crawl only these URLs (list mode). Fails while a crawl is running: stop it first.",
                object(json!({"urls": urls_prop("The URLs to crawl.")}), &["urls"]),
                Effect::Replaces,
            ),
            tool(
                "crawl_sitemap_list",
                "Crawl the URLs in a sitemap",
                "Forget the current results, download this XML sitemap (or sitemap index) and crawl only the URLs it lists. Fails while a crawl is running: stop it first.",
                object(json!({"url": string("The sitemap's URL.")}), &["url"]),
                Effect::Replaces,
            ),
            tool(
                "crawl_wait",
                "Wait for the crawl",
                "Wait until the crawl finishes, at most this many seconds, and tell how far it got.",
                object(json!({"seconds": integer("Most seconds to wait (default 60, at most 600).")}), &[]),
                Effect::ReadOnly,
            ),
            tool("crawl_progress", "Crawl progress", "Whether a crawl is running, paused or finished, and how far it got.", none(), Effect::ReadOnly),
            tool("crawl_pause", "Pause the crawl", "Pause the crawl.", none(), Effect::Edits),
            tool("crawl_resume", "Resume the crawl", "Resume a paused crawl.", none(), Effect::Edits),
            tool("crawl_stop", "Stop the crawl", "Stop the crawl and keep what was found.", none(), Effect::Edits),
            tool(
                "crawl_analyse",
                "Analyse the crawl",
                "Run Crawl Analysis on a paused or finished crawl: link score, orphan pages, redirect chains, near duplicates and the other checks that need the whole crawl. It runs on its own when a crawl ends, unless the configuration's crawl_analysis.auto is false.",
                none(),
                Effect::Edits,
            ),
            tool(
                "pagespeed_request",
                "Ask the PageSpeed API",
                "Have Google's PageSpeed Insights API test crawled pages (their addresses are sent to Google): those in `urls`, or every page without an answer yet. `crawl_status` shows the progress and the pagespeed tab the results. The API key comes from the environment variable CRAWLCRAFT_PAGESPEED_KEY of this server; the configuration's `pagespeed` sets the device, the pace and the columns, and asks about every page while crawling when `enabled`.",
                object(json!({"urls": {"type": "array", "items": {"type": "string"}, "description": "Crawled URLs (default: all without an answer)."}}), &[]),
                Effect::Edits,
            ),
            tool(
                "majestic_request",
                "Ask Majestic",
                "Ask Majestic about the links to crawled pages: those in `urls`, or every page without an answer yet. `crawl_status` shows the progress and the link_metrics tab the results. The API key comes from the environment variable CRAWLCRAFT_MAJESTIC_KEY of this server; the configuration's `majestic` sets the data source and the metrics (each at the page, the page whatever its scheme, its subdomain or its domain), and asks about every page while crawling when `enabled`.",
                object(json!({"urls": {"type": "array", "items": {"type": "string"}, "description": "Crawled URLs (default: all without an answer)."}}), &[]),
                Effect::Edits,
            ),
            tool(
                "ahrefs_request",
                "Ask Ahrefs",
                "Ask Ahrefs about crawled pages: those in `urls`, or every page without an answer yet. `crawl_status` shows the progress and the link_metrics tab the results. The API key comes from the environment variable CRAWLCRAFT_AHREFS_KEY of this server; the configuration's `ahrefs` sets the metrics (each at the page, the page over HTTP and HTTPS, its folder, or its host with or without subdomains), the country and the volume mode, and asks about every page while crawling when `enabled`.",
                object(json!({"urls": {"type": "array", "items": {"type": "string"}, "description": "Crawled URLs (default: all without an answer)."}}), &[]),
                Effect::Edits,
            ),
            tool(
                "moz_request",
                "Ask Moz",
                "Ask Moz about the links to crawled pages: those in `urls`, or every page without an answer yet. `crawl_status` shows the progress and the link_metrics tab the results. The access token comes from the environment variable CRAWLCRAFT_MOZ_TOKEN of this server; the configuration's `moz` sets the account type (a free account is asked once every ten seconds) and the metrics (of the page, its subdomain or its root domain), and asks about every page while crawling when `enabled`.",
                object(json!({"urls": {"type": "array", "items": {"type": "string"}, "description": "Crawled URLs (default: all without an answer)."}}), &[]),
                Effect::Edits,
            ),
            tool(
                "search_console_request",
                "Ask Search Console",
                "Ask Google Search Console again for the clicks, impressions, CTR and position of the crawled pages in `urls`, or of the whole site. `crawl_status` shows the progress and the search_console tab the results. The permission comes from the environment variable CRAWLCRAFT_SEARCH_CONSOLE_TOKEN of this server; the configuration's `search_console` names the `property` (an address, or \"sc-domain:DOMAIN\"), the dates and the filters, and asks as each crawl starts when `enabled`. With its `inspection.enabled` Google's URL Inspection is asked about each page too (2,000 a day).",
                object(json!({"urls": {"type": "array", "items": {"type": "string"}, "description": "Crawled URLs (default: the whole site)."}}), &[]),
                Effect::Edits,
            ),
            tool(
                "keywords_request",
                "Ask for the keywords",
                "Ask Google Search Console which words people searched for when the site was shown. Needs no crawl. `keywords` shows the progress and the lists. The permission, the property, the dates and the filters are those of `search_console_request`; a filter on the query can leave out the site's own name.",
                object(json!({}), &[]),
                Effect::Edits,
            ),
            tool(
                "keywords",
                "Keywords",
                "A list of the keywords `keywords_request` found, with clicks, impressions, CTR, position, the clicks usual for the site at that position, and how many pages are shown, with the most shown one. `all`: every one; `near-top`: an average position from `first` to `last`; `low-ctr`: clicked less than half as often as the site's others at the same position; `several-pages`: more than one page is shown. Search Console has no search volume or difficulty, and leaves out rare searches.",
                object(
                    json!({"list": list_prop(), "impressions": integer("Leave out keywords shown less often (default 10; not for `all`)."), "first": integer("First position of `near-top` (default 5)."), "last": integer("Last position of `near-top` (default 20)."), "offset": integer("Keywords to skip."), "limit": integer("Most keywords to return (default 100, at most 1000).")}),
                    &[],
                ),
                Effect::ReadOnly,
            ),
            tool(
                "analytics_request",
                "Ask Google Analytics",
                "Ask Google Analytics 4 again for the numbers of the crawled pages in `urls`, or of the whole site. `crawl_status` shows the progress and the analytics tab the results. The permission comes from the environment variable CRAWLCRAFT_ANALYTICS_TOKEN of this server; the configuration's `analytics` names the `property` (its `id` is \"properties/NUMBER\"), the dates and the metrics, and asks as each crawl starts when `enabled`.",
                object(json!({"urls": {"type": "array", "items": {"type": "string"}, "description": "Crawled URLs (default: the whole site)."}}), &[]),
                Effect::Edits,
            ),
            tool(
                "ai_request",
                "Run the AI prompts",
                "Run the configuration's `ai.prompts` on crawled pages, PDFs or images (the content they name is sent to their providers, which may charge for it): on those in `urls`, or on every page without an answer yet. `crawl_status` shows the progress and the ai tab the answers. A prompt has a `name`, `provider` (OpenAi, Gemini, Anthropic, Ollama), `kind` (Text, Embeddings, Moderation; Image and Speech make files, which the bulk exports `ai.images` and `ai.speech` write), `model`, `text`, `content` (the type of URLs it runs on: Html, Pdf, Image) and the `targets` to send, such as PageText, PdfText (needs `pdf.store`) or Image. Only providers with `enabled` set, such as `ai.ollama.enabled`, are asked. Keys come from the environment variables CRAWLCRAFT_OPENAI_KEY, CRAWLCRAFT_GEMINI_KEY and CRAWLCRAFT_ANTHROPIC_KEY of this server, and are sent only to the providers' own servers.",
                object(json!({"urls": {"type": "array", "items": {"type": "string"}, "description": "Crawled URLs (default: all without an answer)."}}), &[]),
                Effect::Edits,
            ),
            tool(
                "snippet_try",
                "Try Custom JavaScript on one URL",
                "Open a URL in the browser, run your JavaScript on it and return what it gave, with the page's console. Nothing is saved. `code` is the body of a function: `return` a text, number or list, or a promise of one; `return crawl.error(message)` reports an error, `crawl.save(name, text, append)` a text file, `crawl.download(urls)` files from the web, and `crawl.load(url)` is a promise that loads a script. To run it on every page of a crawl, add it to the configuration's `snippets` and set `render.mode` to \"JavaScript\"; results are in the custom_javascript tab, files in `snippet_folder`.",
                object(
                    json!({
                        "url": string("The URL to open."),
                        "code": string("The JavaScript."),
                        "action": {"type": "boolean", "description": "It changes the page and gives no value (default: false)."}
                    }),
                    &["url", "code"],
                ),
                Effect::Edits,
            ),
            tool("crawl_clear", "Clear the crawl", "Stop the crawl and forget its results.", none(), Effect::Replaces),
            tool(
                "crawl_respider",
                "Crawl URLs again",
                "Crawl these URLs again and replace their results.",
                object(json!({"urls": urls_prop("The URLs to crawl again.")}), &["urls"]),
                Effect::Edits,
            ),
            tool(
                "crawl_remove",
                "Remove URLs",
                "Take these URLs out of the results.",
                object(json!({"urls": urls_prop("The URLs to remove.")}), &["urls"]),
                Effect::Edits,
            ),
            tool(
                "crawl_save",
                "Save the crawl",
                "Save the crawl to a file (.crawlcraft) to open later, here or in the CrawlCraft window.",
                object(json!({"path": path_prop(Access::Write)}), &["path"]),
                Effect::Files,
            ),
            tool(
                "crawl_open",
                "Open a saved crawl",
                "Replace the current results with a crawl saved earlier (.crawlcraft), with its configuration. Fails while a crawl is running: stop it first.",
                object(json!({"path": path_prop(Access::Read)}), &["path"]),
                Effect::Replaces,
            ),
            tool(
                "crawl_library",
                "Use a crawl library folder",
                "A crawl library is a folder of saved crawls with an index (the CrawlCraft window keeps one; Settings › Storage Mode shows where). `list` shows its crawls; `pause` asks a crawl that runs without a window (status Running) to save itself and pause; it is done once `list` says Paused, and `open` with `crawl_resume` goes on with it; `save` saves the current crawl under `id` (a new id when left out); `open` replaces the results with crawl `id` (fails while a crawl is running: stop it first); `rename`, `keep`, `unkeep` and `delete` change crawl `id`, `duplicate` copies it and `export` writes it to the file `path`; `purge` deletes the crawls last saved more than `days` days ago, except those kept. Crawls can be in projects: `projects` lists them, `new_project` makes `project` (with crawl `id` in it, when given), `move` puts crawl `id` in `project` (in none when left out), `rename_project` calls `project` `name`, `keep_project` and `unkeep_project` do for its crawls what `keep` does for one, and `delete_project` deletes it with its crawls. The folder must be inside the allowed folders.",
                object(
                    json!({
                        "action": {"type": "string", "enum": ["list", "save", "open", "pause", "rename", "keep", "unkeep", "delete", "duplicate", "export", "purge", "projects", "new_project", "move", "rename_project", "keep_project", "unkeep_project", "delete_project"], "description": "What to do."},
                        "folder": string("The library folder."),
                        "id": string("The crawl's id, as `list` shows it."),
                        "name": string("The new name, for `rename` and `rename_project`."),
                        "project": string("The project's name."),
                        "path": string("The file to write, for `export`."),
                        "actions": {"type": "boolean", "description": "For `pause`: also write the exports and send the e-mail of its task. Its export folder must be inside the allowed folders."},
                        "days": {"type": "integer", "minimum": 1, "description": "The age in days, for `purge`."}
                    }),
                    &["action", "folder"],
                ),
                Effect::Replaces,
            ),
            tool(
                "structured_data",
                "One URL's structured data",
                "The items JSON-LD, microdata and RDFa describe on a crawled page, as a tree in lines (`level` is how deep), each with the problems found; the rich result features they ask for and how many items are eligible; and why a block couldn't be read.",
                object(json!({"url": string("The crawled URL.")}), &["url"]),
                Effect::ReadOnly,
            ),
            tool(
                "pagespeed_details",
                "One URL's PageSpeed test",
                "What Google's PageSpeed Insights API measured for a page it was asked about, and, for each audit the page fails, what it found: files, elements or steps with their size, what fixing them would save and how long they took (`depth` is how far a line belongs under the one above).",
                object(json!({"url": string("The crawled URL.")}), &["url"]),
                Effect::ReadOnly,
            ),
            tool(
                "segments",
                "Counts for each segment",
                "How many URLs and issues each segment of the site holds, under one view. Set segments up with `config_set`: a list of {name, colour: [r, g, b], groups}, where a URL belongs to a segment when all rules of one group hold, and a rule is {field, op, not, value, case_sensitive}.",
                object(json!({"view": {"type": "string", "enum": segment_views(), "description": "What to count (default overview)."}}), &[]),
                Effect::ReadOnly,
            ),
            tool(
                "segments_show",
                "Look at one segment",
                "Make `overview`, `issues`, `rows` and the CSV exports cover only one segment's URLs, until another is chosen. Reports and sitemaps always cover the whole crawl.",
                object(
                    json!({"segment": string("The segment's name, \"Unsegmented\" for the URLs in none, or \"All Segments\" for the whole crawl.")}),
                    &["segment"],
                ),
                Effect::Edits,
            ),
            tool(
                "segment_fields",
                "What segment rules can be about",
                "The fields and operators of a segment's rules. A `tab:Filter` field only takes `is_empty`; with `not` it means the URL is in that filter.",
                none(),
                Effect::ReadOnly,
            ),
            tool(
                "segment_test",
                "Test a segment on a URL",
                "Whether a configured segment holds one URL. Gets that page only, with the crawl's settings; the loaded crawl stays as it is. Rules about links from other pages, duplicates, crawl depth or API data need a crawl.",
                object(json!({"segment": string("The segment's name."), "url": string("The page to get.")}), &["segment", "url"]),
                Effect::Edits,
            ),
            tool("config_get", "Read the configuration", "Every crawl setting, as JSON (passwords are never included).", none(), Effect::ReadOnly),
            tool(
                "config_set",
                "Change the configuration",
                "Change crawl settings: give the keys to change, with the names and shapes `config_get` shows. Keys left out of an object keep their values; `issue_changes` is the exception and is replaced whole. Crawl settings take effect on the next crawl; report settings (thresholds, the ignore switches, the non-descriptive anchor list, the duplicate checks, the segments) re-run the analysis of the loaded results at once.",
                object(json!({"settings": {"type": "object", "description": "The settings to change."}}), &["settings"]),
                Effect::Edits,
            ),
            tool(
                "config_load",
                "Load a configuration profile",
                "Load a configuration profile saved by CrawlCraft (JSON).",
                object(json!({"path": path_prop(Access::Read)}), &["path"]),
                Effect::Edits,
            ),
            tool(
                "config_save",
                "Save the configuration",
                "Save the configuration as a profile (JSON, without passwords).",
                object(json!({"path": path_prop(Access::Write)}), &["path"]),
                Effect::Files,
            ),
            tool("overview", "Crawl overview", "The crawl's totals and every tab and filter with how many URLs it shows.", none(), Effect::ReadOnly),
            tool(
                "issues",
                "Issues",
                "The problems the crawl found, each with its type, priority and how many URLs have it. To disable one or give it another type or priority, set `issue_changes` with `config_set`: an object from an issue's `key` to {disabled, kind: \"Issue\" | \"Warning\" | \"Opportunity\", priority: \"High\" | \"Medium\" | \"Low\"}. It replaces the earlier changes.",
                object(
                    json!({
                        "all": {"type": "boolean", "description": "Every issue checked for, also those not found or disabled (default false)."},
                        "help": {"type": "boolean", "description": "Also say what each issue means and how to fix it (default false)."},
                    }),
                    &[],
                ),
                Effect::ReadOnly,
            ),
            tool(
                "rows",
                "A tab's URLs",
                "The rows a tab and filter show, with the tab's columns, a page at a time.",
                object(
                    json!({"tab": tab_prop(), "filter": filter_prop(), "offset": integer("Rows to skip (default 0)."), "limit": integer("Most rows to return (default 100, at most 1000).")}),
                    &["tab"],
                ),
                Effect::ReadOnly,
            ),
            tool(
                "url",
                "One URL",
                "Everything a tab's columns show about one crawled URL.",
                object(json!({"url": string("The crawled URL."), "tab": tab_prop()}), &["url"]),
                Effect::ReadOnly,
            ),
            tool(
                "language_errors",
                "Spelling and grammar errors",
                "The spelling and grammar errors found: each different one of the whole crawl with how many URLs have it, or, with `urls`, every error on those pages. The configuration's `spelling` switches the checks on; `missing_dictionaries` names the languages whose spelling couldn't be checked, which only a person can download (`crawlcraft-cli languages --install TAG`).",
                object(
                    json!({"urls": urls_prop("Only the errors on these URLs, each in its context."), "kind": {"type": "string", "enum": ["spelling", "grammar"], "description": "Only this kind (default: both)."}, "offset": integer("Errors to skip."), "limit": integer("Most errors to return (default 100, at most 1000).")}),
                    &[],
                ),
                Effect::ReadOnly,
            ),
            tool(
                "language_check",
                "Check the language again",
                "Check the spelling and grammar of crawled pages again with the configuration as it is now, without crawling them: those in `urls`, or all. Waits until it's done.",
                object(json!({"urls": urls_prop("Crawled URLs (default: all).")}), &[]),
                Effect::Edits,
            ),
            tool(
                "language_ignore",
                "Ignore a word or rule",
                "Accept a word, or switch a grammar rule off, with this configuration, and take it off the errors found. `language_errors` gives each grammar error's `rule`.",
                object(
                    json!({"language": string("The language tag of the pages, for example \"en\"."), "word": string("The word or phrase to accept."), "rule": string("The grammar rule to switch off.")}),
                    &["language"],
                ),
                Effect::Edits,
            ),
            tool(
                "export_csv",
                "Export a tab",
                "Write a tab and filter's rows to a CSV file, or to an Excel workbook when `path` ends in .xlsx. The other tools that export a table do the same.",
                object(json!({"tab": tab_prop(), "filter": filter_prop(), "path": path_prop(Access::Write)}), &["tab", "path"]),
                Effect::Files,
            ),
            tool(
                "export_rows",
                "Export some rows",
                "Write the rows of the given URLs to a CSV file, with the columns of a tab and filter.",
                object(
                    json!({"tab": tab_prop(), "filter": filter_prop(), "urls": urls_prop("The URLs."), "path": path_prop(Access::Write)}),
                    &["tab", "urls", "path"],
                ),
                Effect::Files,
            ),
            tool(
                "export_list",
                "Export in upload order",
                "List mode: write the uploaded URLs to a CSV file in the order they were given, with the Internal tab's columns.",
                object(json!({"path": path_prop(Access::Write)}), &["path"]),
                Effect::Files,
            ),
            tool(
                "export_segments",
                "Export the segments",
                "Write a view of the Segments tab to a CSV file.",
                object(
                    json!({"view": {"type": "string", "enum": segment_views(), "description": "Which view (default: overview)."}, "path": path_prop(Access::Write)}),
                    &["path"],
                ),
                Effect::Files,
            ),
            tool(
                "export_language_errors",
                "Export the spelling and grammar errors",
                "Write the spelling and grammar errors of every page (or of the given ones) to a CSV file.",
                object(json!({"urls": urls_prop("Only these pages (default: every page)."), "path": path_prop(Access::Write)}), &["path"]),
                Effect::Files,
            ),
            tool(
                "export_links",
                "Export links",
                "Write the inlinks, outlinks, images or resources of every crawled URL (or the given ones) to a CSV file.",
                object(
                    json!({"table": {"type": "string", "enum": LinkTable::ALL.iter().map(|t| t.id()).collect::<Vec<_>>(), "description": "Which links."}, "by_anchor": {"type": "boolean", "description": "Put the hyperlinks together by anchor text, with counts (inlinks and outlinks only)."}, "urls": urls_prop("Only these URLs' links (default: every crawled URL)."), "path": path_prop(Access::Write)}),
                    &["table", "path"],
                ),
                Effect::Files,
            ),
            tool(
                "bulk_exports",
                "List the bulk exports",
                "The ids `bulk_export` takes, with each one's name and whether it writes a folder of files.",
                object(json!({}), &[]),
                Effect::ReadOnly,
            ),
            tool(
                "bulk_export",
                "Bulk export",
                "Write the links behind a filter (broken links, missing alt text, nofollow links...), or the source, text, Markdown, headers or cookies of every page. `bulk_exports` lists the ids; `custom_search.1` and `custom_extraction.1` are those of the first custom search and extractor. One that writes a folder needs a new or empty one.",
                object(json!({"export": string("The export's id."), "path": path_prop(Access::Write)}), &["export", "path"]),
                Effect::Files,
            ),
            tool(
                "multi_export",
                "Export several things at once",
                "Write several tabs, bulk exports and reports, the sitemaps and the crawl to one folder. `tabs` holds entries such as \"internal\" or \"page_titles:Missing\" (a tab's id and a filter's label, as `overview` lists them), `bulk` ids of `bulk_exports`, `reports` ids that `export_report` takes, `crawl_overview` and `issues_overview`. With segments set up, each tab also gets a file for every segment. `overview_columns` makes one row about the crawl with those columns: `site_crawled`, `total_urls_crawled`, `depth_3`, `top_inlinks_1_url`, `response_times_0s_to_1s`, `issues_total` and the like, or a tab's filter as in `tabs`. A new folder named after the time is made in `path` unless `overwrite`, or `append`: then the rows are added to the CSV files there, under those of earlier crawls and with the time the crawl started in front, to compare crawls over time.",
                object(
                    json!({
                        "path": path_prop(Access::Write),
                        "tabs": {"type": "array", "items": {"type": "string"}},
                        "bulk": {"type": "array", "items": {"type": "string"}},
                        "reports": {"type": "array", "items": {"type": "string"}},
                        "overview_columns": {"type": "array", "items": {"type": "string"}},
                        "sitemap": {"type": "boolean"},
                        "images_sitemap": {"type": "boolean"},
                        "save_crawl": {"type": "boolean"},
                        "overwrite": {"type": "boolean"},
                        "append": {"type": "boolean"},
                        "skip_empty": {"type": "boolean"},
                        "format": {"type": "string", "enum": ["csv", "xlsx"]},
                        "one_workbook": {"type": "boolean", "description": "With xlsx: every table is a sheet of one file."},
                        "pattern": string("The files' names; the tokens {date}, {datetime}, {domain}, {crawlname} and {report} are filled in. {report}, the default, must be in it."),
                    }),
                    &["path"],
                ),
                Effect::Files,
            ),
            tool(
                "export_sitemap",
                "Export an XML sitemap",
                "Write an XML sitemap of the internal pages. The configuration's `sitemap_export` says which are listed and with what. One over 50,000 URLs or 50 MB is split, with an index at `path`.",
                object(json!({"path": path_prop(Access::Write)}), &["path"]),
                Effect::Files,
            ),
            tool(
                "export_images_sitemap",
                "Export an images sitemap",
                "Write an XML sitemap of the images on the internal pages, as the configuration's `images_sitemap_export` says. One over 50,000 URLs or 50 MB is split, with an index at `path`.",
                object(json!({"path": path_prop(Access::Write)}), &["path"]),
                Effect::Files,
            ),
            tool(
                "export_keywords",
                "Export the keywords",
                "Write a list of `keywords` to a CSV or Excel file, or with `pages` the pages shown for each of them.",
                object(
                    json!({"list": list_prop(), "pages": {"type": "boolean", "description": "A line for each page shown for a keyword (default false)."}, "impressions": integer("As for `keywords`."), "first": integer("As for `keywords`."), "last": integer("As for `keywords`."), "path": path_prop(Access::Write)}),
                    &["path"],
                ),
                Effect::Files,
            ),
            tool(
                "export_issues",
                "Export the issues",
                "Write the issues list to a CSV file.",
                object(json!({"path": path_prop(Access::Write)}), &["path"]),
                Effect::Files,
            ),
            tool(
                "export_report",
                "Export a report",
                "Write one of the crawl reports (redirect and canonical chains, pagination, hreflang, social images, insecure content, SERP summary, orphan pages, all issues, console, accessibility, header and cookie summaries) to a CSV file.",
                object(
                    json!({"report": {"type": "string", "enum": Report::ALL.iter().map(|r| r.id()).collect::<Vec<_>>(), "description": "Which report."}, "path": path_prop(Access::Write)}),
                    &["report", "path"],
                ),
                Effect::Files,
            ),
            tool(
                "export_overview",
                "Export the overview",
                "Write every tab and filter count to a CSV file.",
                object(json!({"path": path_prop(Access::Write)}), &["path"]),
                Effect::Files,
            ),
        ]
    }

    fn call(&mut self, name: &str, args: &Value) -> Value {
        let reply = self.run(name, args);
        match reply {
            Ok(v) => {
                let text = match v {
                    Value::String(s) => s,
                    other => serde_json::to_string_pretty(&other).unwrap_or_default(),
                };
                if text.len() > self.max_response {
                    return text_result(
                        format!(
                            "The reply is {} bytes, over this server's limit of {}; ask for less (for `rows`, a smaller `limit`).",
                            text.len(),
                            self.max_response
                        ),
                        true,
                    );
                }
                text_result(text, false)
            }
            Err(e) => text_result(e, true),
        }
    }
}

/// Writes `changes` into `target`: objects merge key by key, and any other value replaces.
fn merge_settings(target: &mut Value, changes: &Value) {
    match (target, changes) {
        (Value::Object(t), Value::Object(c)) => {
            for (k, v) in c {
                match t.get_mut(k) {
                    Some(slot) => merge_settings(slot, v),
                    None => {
                        t.insert(k.clone(), v.clone());
                    }
                }
            }
        }
        (target, changes) => *target = changes.clone(),
    }
}

fn str_arg<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str)
}

/// How many rows to skip, and the most to return.
fn part_arg(args: &Value) -> (usize, usize) {
    let number = |name: &str| args.get(name).and_then(Value::as_u64);
    (number("offset").unwrap_or(0) as usize, number("limit").unwrap_or(DEFAULT_ROWS).min(MAX_ROWS) as usize)
}

/// The list of keywords asked for, and its limits.
fn keywords_arg(args: &Value) -> Result<(List, Limits), String> {
    let id = str_arg(args, "list").unwrap_or(List::All.id());
    let list = List::from_id(id).ok_or_else(|| format!("There is no list `{id}`"))?;
    let (usual, number) = (Limits::default(), |name: &str| args.get(name).and_then(Value::as_u64));
    let near = (number("first").map_or(usual.near.0, |n| n as f64), number("last").map_or(usual.near.1, |n| n as f64));
    Ok((list, Limits { impressions: number("impressions").unwrap_or(usual.impressions), near }))
}

fn urls_arg(args: &Value) -> Vec<String> {
    args.get("urls").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default()
}

/// The URLs given, or every crawled one.
fn urls_or_all(s: &Session, args: &Value) -> Vec<String> {
    let urls = urls_arg(args);
    if urls.is_empty() { s.with_data(|d| d.records.iter().map(|r| r.address.clone()).collect()) } else { urls }
}

fn view_arg(args: &Value) -> Result<View, String> {
    str_arg(args, "view").map_or(Ok(View::default()), |v| View::from_id(v).ok_or_else(|| format!("There is no view `{v}`")))
}

fn tab_arg(args: &Value) -> Result<TabId, String> {
    let id = str_arg(args, "tab").unwrap_or("internal");
    TabId::from_id(id).filter(|t| t.supported()).ok_or_else(|| format!("There is no tab `{id}`; `overview` lists the tabs."))
}

/// Commands that can start requests, and so write saved pages.
const CRAWLING: &[&str] = &["crawl_start", "crawl_list", "crawl_sitemap_list", "crawl_respider", "crawl_resume"];
/// Commands that replace the settings from a file.
const LOADS_SETTINGS: &[&str] = &["config_load", "crawl_open", "crawl_library"];

/// The Archive Website, Markdown and Custom JavaScript switches, each with whether it is on and its folder.
/// A tool call that puts another crawl in the session's place: the engine command it runs, and for
/// a crawl of a library, that library's folder and the crawl's id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Replaces {
    pub command: &'static str,
    pub library: Option<(PathBuf, String)>,
}

/// What a call of tool `name` replaces the crawl with, if it does: a window sharing the session
/// saves the crawl it shows first.
pub fn replaces(name: &str, args: &Value) -> Option<Replaces> {
    let plain = |command| Some(Replaces { command, library: None });
    match name {
        "crawl_start" => plain("crawl.start"),
        "crawl_list" => plain("crawl.list"),
        "crawl_sitemap_list" => plain("crawl.sitemap_list"),
        "crawl_clear" => plain("crawl.clear"),
        "crawl_open" => plain("crawl.open"),
        "crawl_library" if str_arg(args, "action") == Some("open") => {
            let library = str_arg(args, "folder").zip(str_arg(args, "id")).map(|(f, id)| (f.into(), id.to_string()));
            Some(Replaces { command: "library.open", library })
        }
        _ => None,
    }
}

fn saving_switches(c: &CrawlConfig) -> [(&'static str, bool, &String); 3] {
    [
        ("Archive Website", c.render.archive, &c.render.archive_folder),
        ("Markdown", c.markdown.save, &c.markdown.folder),
        ("Custom JavaScript", !c.snippets.is_empty(), &c.snippet_folder),
    ]
}

/// A note for each saving switch that is on with no folder chosen, where nothing would be saved.
fn unsaved_note(c: &CrawlConfig) -> Option<String> {
    let notes: Vec<String> = saving_switches(c)
        .into_iter()
        .filter(|(_, on, folder)| *on && folder.trim().is_empty())
        .map(|(what, ..)| format!("{what} is on but no folder is chosen, so nothing is saved until one is chosen."))
        .collect();
    (!notes.is_empty()).then(|| notes.join(" "))
}

/// Adds a note about saving to a command's reply.
fn with_note(reply: Value, note: Option<String>) -> Value {
    match note {
        Some(note) => Value::String(format!("{}\n{note}", reply.as_str().unwrap_or_default())),
        None => reply,
    }
}

impl Crawler {
    /// The session the tools act on: the window swaps its own in while it answers a call.
    pub fn session(&mut self) -> &mut Session {
        &mut self.session
    }

    /// Refuses settings that would save pages outside the write folders.
    fn saving_allowed(&self, c: &CrawlConfig) -> Result<(), String> {
        for (what, on, folder) in saving_switches(c) {
            if on && !folder.trim().is_empty() {
                self.roots.check(Path::new(folder), Access::Write).map_err(|e| format!("{what} can't save there: {e}"))?;
            }
        }
        Ok(())
    }

    /// Runs a tool, keeping Archive Website, Markdown and Custom JavaScript files inside the write folders however its settings came in.
    fn run(&mut self, name: &str, args: &Value) -> Result<Value, String> {
        if CRAWLING.contains(&name) {
            self.saving_allowed(&self.session.config())?;
        }
        let result = self.run_tool(name, args);
        if LOADS_SETTINGS.contains(&name)
            && let Err(e) = self.saving_allowed(&self.session.config())
        {
            // The rest of what was loaded stands; a running crawl must not write outside.
            let mut c = self.session.config();
            (c.render.archive, c.markdown.save) = (false, false);
            c.snippet_folder.clear();
            self.session.dispatch(Command::SetConfig(Box::new(c)))?;
            return Err(format!("{e}. The settings were loaded with Archive Website, Markdown and Custom JavaScript saving turned off."));
        }
        result
    }

    fn run_tool(&mut self, name: &str, args: &Value) -> Result<Value, String> {
        let s = &mut self.session;
        let command = |s: &mut Session, c: Command| s.dispatch(c).map(Value::String);
        match name {
            "crawl_start" => command(s, Command::Start(str_arg(args, "url").unwrap_or_default().into())),
            "crawl_list" => command(s, Command::StartList(urls_arg(args).join("\n"))),
            "crawl_sitemap_list" => command(s, Command::StartSitemapList(str_arg(args, "url").unwrap_or_default().into())),
            "crawl_wait" => {
                let secs = args.get("seconds").and_then(Value::as_u64).unwrap_or(60).min(MAX_WAIT);
                let deadline = Instant::now() + Duration::from_secs(secs);
                while s.state() != SpiderState::Idle && Instant::now() < deadline {
                    std::thread::sleep(Duration::from_millis(250));
                }
                Ok(progress(s))
            }
            "crawl_progress" => Ok(progress(s)),
            "crawl_pause" => command(s, Command::Pause),
            "crawl_resume" => command(s, Command::Resume),
            "crawl_stop" => command(s, Command::Stop),
            "crawl_analyse" => command(s, Command::Analyse),
            "search_console_request" => command(s, Command::RequestSearchConsole(urls_arg(args))),
            "keywords_request" => command(s, Command::RequestKeywords),
            "keywords" => {
                let (list, limits) = keywords_arg(args)?;
                let (offset, limit) = part_arg(args);
                let p = s.keyword_progress();
                let mut v = json!({"asking": p.asking, "rows_so_far": p.rows, "error": p.failed});
                if let Some(k) = s.keywords()
                    && let Some(map) = v.as_object_mut()
                {
                    let listed = k.list(list, &limits);
                    let rows: Vec<Vec<String>> = listed.iter().skip(offset).take(limit).map(|k| cells(k)).collect();
                    map.insert("property".into(), json!(k.property));
                    map.insert("days".into(), json!([k.days.0.to_string(), k.days.1.to_string()]));
                    map.insert("row_limit_reached".into(), json!(k.cut));
                    map.extend([
                        ("columns".into(), json!(HEADINGS)),
                        ("total".into(), json!(listed.len())),
                        ("offset".into(), json!(offset)),
                        ("rows".into(), json!(rows)),
                    ]);
                }
                Ok(v)
            }
            "analytics_request" => command(s, Command::RequestAnalytics(urls_arg(args))),
            "ai_request" => command(s, Command::RequestAi(urls_arg(args), None)),
            "pagespeed_request" => command(s, Command::RequestPageSpeed(urls_arg(args))),
            "majestic_request" => command(s, Command::RequestMajestic(urls_arg(args))),
            "ahrefs_request" => command(s, Command::RequestAhrefs(urls_arg(args))),
            "moz_request" => command(s, Command::RequestMoz(urls_arg(args))),
            "snippet_try" => {
                let text = |k: &str| str_arg(args, k).unwrap_or_default();
                let kind = if args["action"] == true { SnippetKind::Action } else { SnippetKind::Extraction };
                let snippet = Snippet { kind, code: text("code").into(), ..Snippet::default() };
                let t = crawlcraft_engine::snippets::try_snippet(&s.config(), &snippet, text("url"));
                let console: Vec<Value> =
                    t.console.iter().map(|c| json!({"level": c.level, "text": c.text, "count": c.occurrences(), "stack": c.stack, "url": c.url})).collect();
                Ok(json!({"values": t.values, "error": t.error, "would_save": t.would_save, "console": console}))
            }
            "crawl_clear" => command(s, Command::Clear),
            "crawl_respider" => command(s, Command::Respider(urls_arg(args))),
            "crawl_remove" => command(s, Command::Remove(urls_arg(args))),
            "crawl_save" => {
                let path = self.path(args, Access::Write)?;
                command(&mut self.session, Command::SaveCrawl(path))
            }
            "crawl_open" => {
                let path = self.path(args, Access::Read)?;
                command(&mut self.session, Command::OpenCrawl(path))
            }
            "crawl_library" => {
                let action = str_arg(args, "action").unwrap_or_default();
                let access = if matches!(action, "list" | "open" | "projects") { Access::Read } else { Access::Write };
                let folder = Path::new(str_arg(args, "folder").unwrap_or_default());
                let dir = self.roots.check(folder, access).map_err(|e| e.to_string())?;
                let id = || str_arg(args, "id").map(str::to_string).ok_or_else(|| format!("`{action}` needs an `id`"));
                let project = || str_arg(args, "project").map(str::to_string).ok_or_else(|| format!("`{action}` needs a `project`"));
                let name = || str_arg(args, "name").map(str::to_string).ok_or_else(|| format!("`{action}` needs a `name`"));
                match action {
                    "list" => Ok(json!(crawlcraft_engine::library::list(&dir)
                        .into_iter()
                        .map(|(id, e)| json!({"id": id, "name": e.name, "start": e.start, "mode": e.mode.label(), "saved_at": e.saved_at, "urls": e.urls, "bytes": e.bytes, "keep": e.keep, "project": e.project, "status": e.status.label(), "percent_complete": e.percent, "version": e.version, "headless": e.headless}))
                        .collect::<Vec<_>>())),
                    "save" => {
                        let id = str_arg(args, "id").map_or_else(crawlcraft_engine::library::new_id, str::to_string);
                        let msg = command(&mut self.session, Command::LibrarySave { dir, id: id.clone(), headless: true })?;
                        Ok(json!({"id": id, "result": msg}))
                    }
                    "open" => command(&mut self.session, Command::LibraryOpen { dir, id: id()? }),
                    "pause" => {
                        let (id, actions) = (id()?, args.get("actions").and_then(Value::as_bool).unwrap_or(false));
                        // The run writes them, but because an agent asked.
                        if let Some(to) = crawlcraft_engine::headless::exports_to(&dir, &id).filter(|_| actions) {
                            self.roots.check(&to, Access::Write).map_err(|e| format!("Its exports can't be written now: {e}"))?;
                        }
                        command(&mut self.session, Command::LibraryPause { dir, id, actions })
                    }
                    "rename" => command(&mut self.session, Command::LibraryRename { dir, id: id()?, name: name()? }),
                    "duplicate" => command(&mut self.session, Command::LibraryDuplicate { dir, id: id()? }),
                    "export" => {
                        let to = self.path(args, Access::Write)?;
                        command(&mut self.session, Command::LibraryExport { dir, id: id()?, to })
                    }
                    "projects" => Ok(json!(
                        crawlcraft_engine::library::projects(&dir).into_iter().map(|(name, p)| json!({"project": name, "keep": p.keep})).collect::<Vec<_>>()
                    )),
                    "new_project" => {
                        let ids = str_arg(args, "id").map(str::to_string).into_iter().collect();
                        command(&mut self.session, Command::LibraryNewProject { dir, name: project()?, ids })
                    }
                    "move" => {
                        let project = str_arg(args, "project").map(str::to_string);
                        command(&mut self.session, Command::LibraryMove { dir, ids: vec![id()?], project })
                    }
                    "rename_project" => command(&mut self.session, Command::LibraryRenameProject { dir, from: project()?, to: name()? }),
                    "keep_project" | "unkeep_project" => {
                        command(&mut self.session, Command::LibraryKeepProject { dir, name: project()?, keep: action == "keep_project" })
                    }
                    "delete_project" => command(&mut self.session, Command::LibraryDeleteProject { dir, name: project()?, except: None }),
                    "keep" | "unkeep" => command(&mut self.session, Command::LibraryKeep { dir, id: id()?, keep: action == "keep" }),
                    "delete" => command(&mut self.session, Command::LibraryDelete { dir, id: id()? }),
                    "purge" => {
                        let days = args.get("days").and_then(Value::as_u64).and_then(|d| u32::try_from(d).ok()).filter(|d| *d > 0);
                        let days = days.ok_or("`purge` needs `days`, 1 or more")?;
                        command(&mut self.session, Command::LibraryPurge { dir, days, except: None })
                    }
                    other => Err(format!("There is no library action `{other}`")),
                }
            }
            "config_get" => serde_json::from_str(&s.config().to_json()).map_err(|e| e.to_string()),
            "config_set" => {
                let mut current: Value = serde_json::from_str(&s.config().to_json()).map_err(|e| e.to_string())?;
                let Some(changes) = args.get("settings").and_then(Value::as_object) else {
                    return Err("`settings` must be an object".into());
                };
                for (k, v) in changes {
                    let Some(setting) = current.get_mut(k) else {
                        return Err(format!("There is no setting `{k}`; `config_get` lists them."));
                    };
                    // `issue_changes` is a set of keys, so it is given whole; the other settings merge.
                    if k == "issue_changes" {
                        *setting = v.clone();
                    } else {
                        merge_settings(setting, v);
                    }
                }
                let c = CrawlConfig::from_json(&current.to_string()).map_err(|e| format!("Those settings don't fit: {e}"))?;
                // Passwords and the app's own settings never come through here.
                let mut c = c.with_private_of(&s.config());
                // `config_get` leaves out the headers that hold a key; they go only when the headers are set anew.
                if !changes.contains_key("http_headers") {
                    c.http_headers = s.config().http_headers;
                }
                if let Some((i, e)) = segments::problem(&c.segments, &segments::basis(&c)) {
                    return Err(format!("Segment {} can't be used: {e}. `segment_fields` lists what rules can be about.", i + 1));
                }
                if let Some(key) = issues::unknown(&c.issue_changes) {
                    return Err(format!("There is no issue `{key}`; `issues` with `all` lists their keys."));
                }
                if let Some((i, e)) = snippets::problem(&c.snippets) {
                    return Err(format!("Snippet {}: {e}", i + 1));
                }
                if let Some((i, e)) = crawlcraft_core::ai::problem(&c) {
                    return Err(format!("AI prompt {}: {e}", i + 1));
                }
                if !c.snippets.is_empty() && c.render.mode != crawlcraft_core::Rendering::JavaScript {
                    return Err("`snippets` run only while pages are rendered: set `render.mode` to \"JavaScript\" too.".into());
                }
                self.saving_allowed(&c)?;
                let note = unsaved_note(&c);
                let saved = command(&mut self.session, Command::SetConfig(Box::new(c)))?;
                Ok(with_note(saved, note))
            }
            "config_load" => {
                let path = self.path(args, Access::Read)?;
                // Checked before it's loaded. A file that isn't a profile is left to the command to
                // report.
                let mut note = None;
                if let Some(c) = std::fs::read_to_string(&path).ok().and_then(|t| CrawlConfig::from_json(&t).ok()) {
                    self.saving_allowed(&c)?;
                    note = unsaved_note(&c);
                }
                let loaded = command(&mut self.session, Command::LoadConfig(path))?;
                Ok(with_note(loaded, note))
            }
            "config_save" => {
                let path = self.path(args, Access::Write)?;
                command(&mut self.session, Command::SaveConfig(path))
            }
            "overview" => {
                let th = s.config().thresholds;
                let counts = s.filter_counts();
                let a = s.analysis();
                let lines: Vec<Value> = export::overview(&counts, &a, &th)
                    .into_iter()
                    .map(|l| json!({"tab": l.tab.id(), "tab_title": l.tab.title(), "filter": l.label, "urls": l.urls, "percent": (l.percent * 100.0).round() / 100.0}))
                    .collect();
                Ok(json!({
                    "total": counts.total, "internal": counts.internal, "external": counts.external,
                    "internal_indexable": counts.internal_indexable, "internal_non_indexable": counts.internal_non_indexable,
                    "filters": lines,
                }))
            }
            "segments" => {
                let view = view_arg(args)?;
                let config = s.config();
                let a = s.analysis();
                if a.segments.is_empty() {
                    return Err("There are no segments; add them with `config_set`.".into());
                }
                let t = s.with_data(|d| crawlcraft_engine::segments::table(&d.records, &a, &config, view));
                Ok(json!({"columns": t.headers, "rows": t.rows}))
            }
            "segments_show" => {
                let want = str_arg(args, "segment").unwrap_or_default();
                let choices = segments::Pick::choices(&s.config().segments);
                let Some((pick, _)) = choices.iter().find(|(_, n)| n.trim().eq_ignore_ascii_case(want.trim())) else {
                    return Err(format!("There is no segment `{want}`; there are: {}", choices.iter().map(|c| c.1.as_str()).collect::<Vec<_>>().join(", ")));
                };
                command(&mut self.session, Command::ShowSegment(*pick))
            }
            "segment_test" => {
                let want = str_arg(args, "segment").unwrap_or_default();
                let url = str_arg(args, "url").unwrap_or_default();
                let config = s.config();
                let Some(segment) = config.segments.iter().find(|x| x.name.trim().eq_ignore_ascii_case(want.trim())) else {
                    return Err(format!("There is no segment `{want}`"));
                };
                crawlcraft_engine::segments::try_on(&config, segment, url).map(|held| json!({"url": url, "in_segment": held}))
            }
            "segment_fields" => {
                let a = segments::basis(&s.config());
                let fields: Vec<String> = Field::all(&a).into_iter().map(|f| f.id(&a)).collect();
                Ok(json!({"fields": fields, "operators": Op::ALL}))
            }
            "issues" => {
                let every = args.get("all").and_then(Value::as_bool).unwrap_or(false);
                let counts = s.filter_counts();
                let found = if every { issues::all(&counts, &s.config()) } else { issues::list(&counts, &s.config()) };
                let explain = args.get("help").and_then(Value::as_bool).unwrap_or(false);
                let line = |i: issues::Issue| {
                    let mut v = json!({"issue": i.name, "key": i.key(), "type": i.kind.label(), "priority": i.priority.label(), "disabled": i.disabled, "urls": i.urls, "percent": i.percent, "tab": i.tab.id()});
                    if let Some(h) = issues::help(&i.key()).filter(|_| explain)
                        && let Some(map) = v.as_object_mut()
                    {
                        map.insert("about".into(), h.about.into());
                        map.insert("fix".into(), h.fix.into());
                        map.insert("link".into(), h.link.into());
                    }
                    v
                };
                let list: Vec<Value> = found.into_iter().map(line).collect();
                Ok(Value::Array(list))
            }
            "rows" => {
                let tab = tab_arg(args)?;
                let a = s.analysis();
                let th = s.config().thresholds;
                let filter = filter_arg(args, tab, &a, &th)?;
                let (offset, limit) = part_arg(args);
                let columns = tab.columns_in(filter, &a);
                Ok(s.with_data(|d| {
                    let total = export::shown(d, &a, &th, tab, filter).count();
                    let rows: Vec<Vec<String>> =
                        export::shown(d, &a, &th, tab, filter).skip(offset).take(limit).map(|r| export::cells(r, &columns, &a)).collect();
                    json!({"columns": export::headers(&columns, &a), "total": total, "offset": offset, "rows": rows})
                }))
            }
            "url" => {
                let tab = tab_arg(args)?;
                let url = str_arg(args, "url").unwrap_or_default();
                let a = s.analysis();
                let columns = tab.every_column(&a);
                s.with_data(|d| {
                    let r = d.get(url).ok_or_else(|| format!("{url} isn't in the crawl"))?;
                    // In the table's column order, which a JSON object would lose.
                    let fields: Vec<Value> =
                        export::headers(&columns, &a).into_iter().zip(export::cells(r, &columns, &a)).map(|(h, v)| json!({"column": h, "value": v})).collect();
                    Ok(json!({"url": url, "tab": tab.id(), "fields": fields}))
                })
            }
            "structured_data" => {
                let url = str_arg(args, "url").unwrap_or_default();
                s.with_data(|d| {
                    let r = d.get(url).ok_or_else(|| format!("{url} isn't in the crawl"))?;
                    let lines: Vec<Value> = crawlcraft_core::structured::of_page(r)
                        .into_iter()
                        .map(|l| json!({"level": l.depth, "format": l.format.label(), "property": l.property, "value": l.value, "id": l.id, "problems": l.problems.iter().map(|p| format!("{} ({}): {}", p.severity().label(), p.check(), p.text())).collect::<Vec<_>>()}))
                        .collect();
                    Ok(json!({"url": url, "items": lines, "rich_result_features": r.structured.features, "parse_errors": r.structured.errors}))
                })
            }
            "pagespeed_details" => {
                let url = str_arg(args, "url").unwrap_or_default();
                s.with_data(|d| {
                    let r = d.get(url).ok_or_else(|| format!("{url} isn't in the crawl"))?;
                    let p = r.pagespeed.as_deref().ok_or_else(|| format!("The PageSpeed API wasn't asked about {url}; `pagespeed_request` asks it"))?;
                    let failed: Vec<Value> = p.failed.iter().map(|a| json!({"audit": a.label(), "found": p.rows.get(a)})).collect();
                    Ok(json!({"url": url, "status": p.status(), "device": p.strategy.id(), "measurements": p.values, "failed_audits": failed}))
                })
            }
            "language_errors" => language_errors(s, args),
            "language_check" => {
                let msg = command(s, Command::CheckLanguage(urls_arg(args)))?;
                let deadline = Instant::now() + Duration::from_secs(MAX_WAIT);
                while s.language_progress().is_some() && Instant::now() < deadline {
                    std::thread::sleep(Duration::from_millis(50));
                }
                if s.language_progress().is_some() {
                    return Ok(json!(format!("Still checking after {MAX_WAIT} seconds; `language_errors` shows what is found so far")));
                }
                Ok(msg)
            }
            "language_ignore" => {
                let language = str_arg(args, "language").unwrap_or_default().to_string();
                match (str_arg(args, "word"), str_arg(args, "rule")) {
                    (Some(word), None) => command(s, Command::AcceptWord { word: word.into(), language, everywhere: false }),
                    (None, Some(rule)) => command(s, Command::IgnoreRule { rule: rule.into(), language }),
                    _ => Err("Give either a `word` or a `rule`".into()),
                }
            }
            "export_csv" => {
                let tab = tab_arg(args)?;
                let a = s.analysis();
                let th = s.config().thresholds;
                let filter = filter_arg(args, tab, &a, &th)?;
                let path = self.path(args, Access::Write)?;
                command(&mut self.session, Command::ExportCsv { tab, filter, path })
            }
            "export_rows" => {
                let tab = tab_arg(args)?;
                let filter = filter_arg(args, tab, &s.analysis(), &s.config().thresholds)?;
                let path = self.path(args, Access::Write)?;
                command(&mut self.session, Command::ExportRows { tab, filter, urls: urls_arg(args), path })
            }
            "export_list" => {
                let path = self.path(args, Access::Write)?;
                command(&mut self.session, Command::ExportList(path))
            }
            "export_segments" => {
                let view = view_arg(args)?;
                let path = self.path(args, Access::Write)?;
                command(&mut self.session, Command::ExportSegments(view, path))
            }
            "export_language_errors" => {
                let urls = urls_or_all(s, args);
                let path = self.path(args, Access::Write)?;
                command(&mut self.session, Command::ExportLanguageErrors { urls, path })
            }
            "export_links" => {
                let id = str_arg(args, "table").unwrap_or_default();
                let table = LinkTable::ALL.into_iter().find(|t| t.id() == id).ok_or_else(|| format!("There is no link table `{id}`"))?;
                let urls = urls_or_all(s, args);
                let path = self.path(args, Access::Write)?;
                command(
                    &mut self.session,
                    Command::ExportLinks {
                        table,
                        urls,
                        view: LinkView { by_anchor: args["by_anchor"].as_bool().unwrap_or(false), ..LinkView::default() },
                        path,
                    },
                )
            }
            "bulk_exports" => {
                let th = s.config().thresholds;
                let line = |b: Bulk| {
                    let (label, side) = b.label(&th);
                    json!({"id": b.id(), "name": side.map_or(label.clone(), |s| format!("{label} {s}")), "folder": b.is_folder()})
                };
                Ok(json!({ "exports": Bulk::all().into_iter().map(line).collect::<Vec<_>>() }))
            }
            "bulk_export" => {
                let id = str_arg(args, "export").unwrap_or_default();
                let bulk = Bulk::from_id(id).ok_or_else(|| format!("There is no bulk export `{id}` (see `bulk_exports`)"))?;
                let path = self.path(args, Access::Write)?;
                command(&mut self.session, Command::ExportBulk(bulk, path, Format::Csv))
            }
            "multi_export" => {
                let path = self.path(args, Access::Write)?;
                let mut m: MultiExport = serde_json::from_value(args.clone()).map_err(|e| format!("Those exports don't fit: {e}"))?;
                if m.format == Format::Sheets {
                    return Err("This tool writes files only: choose csv or xlsx".into());
                }
                m.folder = path.display().to_string();
                command(&mut self.session, Command::ExportMulti(Box::new(m)))
            }
            "export_sitemap" => {
                let path = self.path(args, Access::Write)?;
                command(&mut self.session, Command::ExportSitemap(path))
            }
            "export_images_sitemap" => {
                let path = self.path(args, Access::Write)?;
                command(&mut self.session, Command::ExportImagesSitemap(path))
            }
            "export_issues" => {
                let path = self.path(args, Access::Write)?;
                command(&mut self.session, Command::ExportIssues(path))
            }
            "export_report" => {
                let id = str_arg(args, "report").unwrap_or_default();
                let report = Report::from_id(id).ok_or_else(|| format!("There is no report `{id}`"))?;
                let path = self.path(args, Access::Write)?;
                command(&mut self.session, Command::ExportReport(report, path))
            }
            "export_keywords" => {
                let (list, limits) = keywords_arg(args)?;
                let pages = args.get("pages").and_then(Value::as_bool).unwrap_or(false);
                let path = self.path(args, Access::Write)?;
                command(&mut self.session, Command::ExportKeywords { list, limits, pages, path })
            }
            "export_overview" => {
                let path = self.path(args, Access::Write)?;
                command(&mut self.session, Command::ExportOverview(path))
            }
            other => Err(format!("There is no tool `{other}`")),
        }
    }

    /// The `path` argument, resolved inside the roots for `access`. A relative path is taken
    /// from the first root of that kind.
    fn path(&self, args: &Value, access: Access) -> Result<PathBuf, String> {
        let given = Path::new(str_arg(args, "path").unwrap_or_default());
        let roots = if access == Access::Read { self.roots.read() } else { self.roots.write() };
        let path = match roots.first() {
            Some(root) if given.is_relative() && !given.as_os_str().is_empty() => root.join(given),
            _ => given.to_path_buf(),
        };
        self.roots.check(&path, access).map_err(|e| e.to_string())
    }
}

/// The `filter` argument for `tab`, by its label (any case); All when left out.
fn filter_arg(args: &Value, tab: TabId, a: &crawlcraft_core::Analysis, th: &crawlcraft_core::Thresholds) -> Result<FilterId, String> {
    let Some(label) = str_arg(args, "filter") else {
        return Ok(FilterId::All);
    };
    let filters = tab.filters_in(a);
    filters.iter().copied().find(|f| f.label_in(tab, th, a).eq_ignore_ascii_case(label)).ok_or_else(|| {
        let names: Vec<String> = filters.iter().map(|f| f.label_in(tab, th, a)).collect();
        format!("The {} tab has no filter \"{label}\"; its filters are: {}", tab.title(), names.join(", "))
    })
}

fn language_errors(s: &Session, args: &Value) -> Result<Value, String> {
    let kind = match str_arg(args, "kind") {
        None => None,
        Some("spelling") => Some(ErrorKind::Spelling),
        Some("grammar") => Some(ErrorKind::Grammar),
        Some(other) => return Err(format!("There is no kind `{other}`")),
    };
    let (offset, limit) = part_arg(args);
    let urls = urls_arg(args);
    let line = |language: &str, e: &LanguageError| {
        let rule = (e.kind == ErrorKind::Grammar).then(|| rule_of(&e.detail));
        json!({
            "type": e.kind.label(), "error": e.text, "context": e.in_context(), "detail": e.detail, "rule": rule, "section": e.section.label(),
            "language": language, "suggestions": proofing::corrections(language, e),
        })
    };
    let of_kind = |e: &LanguageError| kind.is_none_or(|k| e.kind == k);
    let (checked, missing) = s.with_data(|d| (proofing::checked(&d.records), spelling::missing(&d.records)));
    if checked == 0 {
        return Err("No page was checked: switch `spelling` on in the configuration, then crawl, or use `language_check` for crawled pages".into());
    }
    let (total, errors): (usize, Vec<Value>) = if urls.is_empty() {
        let mut all = s.with_data(|d| proofing::summary(&d.records));
        all.retain(|f| of_kind(&f.error));
        let shown = all.iter().skip(offset).take(limit).map(|f| {
            let mut v = line(&f.language, &f.error);
            if let Some(map) = v.as_object_mut() {
                map.insert("count".into(), json!(f.count));
                map.insert("urls".into(), json!(f.urls));
                map.insert("first_url".into(), json!(f.first));
            }
            v
        });
        (all.len(), shown.collect())
    } else {
        let mut all = s.with_data(|d| {
            let pages = urls.iter().map(|u| d.get(u).ok_or_else(|| format!("{u} isn't in the crawl"))).collect::<Result<Vec<_>, String>>()?;
            Ok::<_, String>(proofing::on_pages(pages))
        })?;
        all.retain(|p| of_kind(&p.error));
        let shown = all.iter().skip(offset).take(limit).map(|p| {
            let mut v = line(&p.language, &p.error);
            if let Some(map) = v.as_object_mut() {
                map.insert("url".into(), json!(p.url));
            }
            v
        });
        (all.len(), shown.collect())
    };
    let missing: Vec<Value> = missing.into_iter().map(|(tag, pages, get)| json!({"language": tag, "pages": pages, "download": get})).collect();
    Ok(json!({"pages_checked": checked, "missing_dictionaries": missing, "total": total, "offset": offset, "errors": errors}))
}

fn progress(s: &mut Session) -> Value {
    let p = s.progress();
    let api = |p: &crawlcraft_engine::requests::Progress| json!({"answered": p.done, "failed": p.failed, "being_asked": p.running, "waiting": p.waiting, "not_asked": p.skipped, "stopped_because": p.halted});
    let asked = |p: &crawlcraft_engine::requests::Progress| (p.total() > 0 || p.halted.is_some()).then(|| api(p));
    let (pagespeed, analytics) = (s.pagespeed_progress(), s.analytics_progress());
    let search_console = s.search_console_progress();
    json!({
        "ai": s.ai_progress().iter().map(|(p, n)| (p.label().to_string(), api(n))).collect::<serde_json::Map<_, _>>(),
        "pagespeed": asked(&pagespeed),
        "analytics": asked(&analytics),
        "search_console": asked(&search_console),
        "state": match s.state() {
            SpiderState::Idle if p.total == 0 => "idle",
            SpiderState::Idle => "finished",
            SpiderState::Active => "crawling",
            SpiderState::Paused => "paused",
        },
        "paused_because": s.unavailable().iter().map(|(host, why)| format!("{host} {why}")).collect::<Vec<_>>(),
        "completed": p.completed, "total": p.total, "remaining": p.remaining(), "percent": p.percent().round(),
        "urls_per_second": (p.average_rate * 10.0).round() / 10.0, "elapsed_seconds": p.elapsed_secs,
        "start": s.start_url(), "analysed": s.analysed(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_server_needs_a_read_folder_and_a_write_folder() {
        let dir = [std::env::temp_dir()];
        assert!(server(&dir, &dir, 100).is_ok());
        assert!(server(&[], &dir, 100).is_err() && server(&dir, &[], 100).is_err());
    }
}
