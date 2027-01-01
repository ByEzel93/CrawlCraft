//! `crawlcraft-cli`: the same crawl as the window, headless.

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use crawlcraft_core::changes::{Check, CompareOptions};
use crawlcraft_core::config::UrlRewrite;
use crawlcraft_core::custom::{CustomSearch, ExtractBy, ExtractWhat, Extractor, SearchMode, search_pattern};
use crawlcraft_core::google::Range;
use crawlcraft_core::keywords::{Limits, List};
use crawlcraft_core::pagespeed::Strategy;
use crawlcraft_core::snippets::{self, Snippet, SnippetKind};
use crawlcraft_core::spelling::{is_tag, normal_tag};
use crawlcraft_core::{FilterId, Scope, TabId};
use crawlcraft_engine::bulk::Bulk;
use crawlcraft_engine::crawl_comparison::Comparison;
use crawlcraft_engine::multi::{BULK, MultiExport, REPORT, TAB};
use crawlcraft_engine::reports::Report;
use crawlcraft_engine::sheet::Format;
use crawlcraft_engine::{COMMANDS, Command, Session, issues, library, spelling};

#[derive(Parser)]
#[command(name = "crawlcraft-cli", version, about = "Crawl a website and export what CrawlCraft finds")]
struct Cli {
    #[command(subcommand)]
    command: Cmd,
}

/// What to sign in to Google for.
#[derive(Clone, Copy, clap::ValueEnum)]
enum Google {
    Analytics,
    SearchConsole,
    Sheets,
}

#[derive(Subcommand)]
enum Cmd {
    /// Crawl a site and write one CSV per supported tab into a folder.
    Crawl(Box<CrawlArgs>),
    /// Compare two saved crawls of a site: which URLs came into each filter or left it, and what
    /// changed on the pages. Writes `comparison_overview`, `comparison_issues`, `comparison_urls` and
    /// `change_detection` (empty without `--detect`).
    Compare(CompareArgs),
    /// Ask Google Search Console which words the site was found with, and write the lists: `keywords_all`,
    /// `keywords_near-top`, `keywords_low-ctr`, `keywords_several-pages` and `keywords_pages`. Needs the
    /// permission `google-sign-in search-console` prints, in CRAWLCRAFT_SEARCH_CONSOLE_TOKEN. Crawls nothing.
    Keywords(KeywordArgs),
    /// List the command ids the app registers.
    Commands,
    /// List the languages spelling can be checked in, or download one's dictionary.
    Languages(LanguageArgs),
    /// Show the certificates an HTTPS site presents, to trust a private authority with `crawl --trust-cert`.
    Certificates(CertificateArgs),
    /// Sign in to Google in a browser and print the permission that `crawl --analytics` or `crawl
    /// --search-console` needs. Keep it secret: with the app's client ID it reads your data.
    GoogleSignIn {
        #[arg(value_enum, default_value = "analytics")]
        service: Google,
    },
    /// Run a scheduled task (a file of File › Scheduling) now, without a window: crawl, save the
    /// crawl in the library, write its exports and write the run down in the task's history.
    Task {
        /// The task's file.
        file: PathBuf,
    },
    /// Serve the crawler to an AI agent over MCP (stdio). Files are read only inside the read
    /// roots and written only inside the write roots; both are required.
    Mcp(McpArgs),
}

#[derive(clap::Args)]
struct McpArgs {
    /// A folder the agent may read files from (repeatable).
    #[arg(long = "automation-read-root", value_name = "FOLDER", required = true)]
    read_roots: Vec<PathBuf>,
    /// A folder the agent may write files to (repeatable).
    #[arg(long = "automation-write-root", value_name = "FOLDER", required = true)]
    write_roots: Vec<PathBuf>,
    /// Longest tool reply, in bytes; a longer one is refused with a hint to ask for less.
    #[arg(long, default_value_t = 100_000)]
    max_response_bytes: usize,
}

#[derive(clap::Args)]
struct CompareArgs {
    /// The two crawls: `.crawlcraft` files, or ids of crawls in the library. The one that started
    /// later is the current one.
    #[arg(num_args = 2, required_unless_present = "project", conflicts_with = "project")]
    crawls: Vec<String>,
    /// Compare the two crawls of this library project that were saved last.
    #[arg(long, value_name = "NAME")]
    project: Option<String>,
    /// The first crawl is the current one, whenever it started (a staging site against the live one).
    #[arg(long, conflicts_with = "project")]
    in_order: bool,
    /// The crawl library's folder, when it isn't the usual one.
    #[arg(long, value_name = "FOLDER")]
    library: Option<PathBuf>,
    /// Folder for the tables (created if missing).
    #[arg(long, default_value = "crawlcraft-comparison")]
    output: PathBuf,
    /// The tables' format: csv or xlsx.
    #[arg(long, value_parser = table_format, default_value = "csv")]
    format: Format,
    /// Look for changes on the pages both crawls have, in these (comma-separated), or `all`:
    /// indexability, page-titles, meta-description, h1, word-count, crawl-depth, inlinks,
    /// unique-inlinks, internal-outlinks, unique-internal-outlinks, external-outlinks,
    /// unique-external-outlinks, structured-data-unique-types, content.
    #[arg(long, value_name = "CHECKS", value_delimiter = ',', value_parser = checks)]
    detect: Vec<Checks>,
    /// Look for changes only on pages that are indexable in both crawls.
    #[arg(long, requires = "detect")]
    ignore_non_indexable: bool,
    /// How much of the text must be different for the content to have changed, in percent.
    #[arg(long, value_name = "PERCENT", default_value_t = 10, value_parser = clap::value_parser!(u8).range(0..=100))]
    content_change: u8,
    /// Rewrite the previous crawl's URLs before looking for them in the current one (repeatable, in
    /// order): a regex, a space and what replaces it, such as `"https://staging\. https://www."`.
    #[arg(long = "map", value_name = "REGEX REPLACEMENT", value_parser = mapping)]
    maps: Vec<(String, String)>,
}

#[derive(clap::Args)]
struct KeywordArgs {
    /// The Search Console property: its address, or its domain.
    property: String,
    /// Folder for the tables (created if missing).
    #[arg(long, default_value = "crawlcraft-keywords")]
    output: PathBuf,
    /// The tables' format: csv or xlsx.
    #[arg(long, value_parser = table_format, default_value = "csv")]
    format: Format,
    /// A configuration profile saved from the window, whose Search Console dates and filters are used.
    #[arg(long)]
    config: Option<PathBuf>,
    /// The months to ask about, instead of the profile's dates (usually the past 30 days): 3, 6, 12 or 16.
    #[arg(long, value_parser = months)]
    months: Option<Range>,
    /// Leave keywords shown less often out of every list but `keywords_all`.
    #[arg(long, value_name = "NUMBER", default_value_t = Limits::default().impressions)]
    min_impressions: u64,
    /// The average positions of `keywords_near-top`.
    #[arg(long, value_name = "FIRST-LAST", value_parser = positions, default_value = "5-20")]
    near_top: (f64, f64),
}

fn months(text: &str) -> Result<Range, String> {
    Ok(match text {
        "3" => Range::Past3Months,
        "6" => Range::Past6Months,
        "12" => Range::Past12Months,
        "16" => Range::Past16Months,
        _ => return Err("choose 3, 6, 12 or 16".into()),
    })
}

fn positions(text: &str) -> Result<(f64, f64), String> {
    let read = || {
        let (first, last) = text.split_once('-')?;
        Some((first.trim().parse::<u32>().ok()?, last.trim().parse::<u32>().ok()?))
    };
    read().filter(|(first, last)| first <= last).map(|(a, b)| (a.into(), b.into())).ok_or_else(|| "write two positions, such as 5-20".into())
}

/// One check, or all of them.
type Checks = &'static [Check];

fn checks(id: &str) -> Result<Checks, String> {
    if id == "all" {
        return Ok(&Check::ALL);
    }
    Check::ALL.iter().find(|c| c.id() == id).map(std::slice::from_ref).ok_or_else(|| format!("choose all, {}", Check::ALL.map(Check::id).join(", ")))
}

fn mapping(text: &str) -> Result<(String, String), String> {
    let (regex, with) = text.split_once(' ').ok_or("write a regex, a space and its replacement")?;
    Ok((regex.into(), with.into()))
}

#[derive(clap::Args)]
struct CertificateArgs {
    /// The site to look at.
    url: String,
    /// Save the certificate to trust (the last of those shown) to this PEM file.
    #[arg(long, value_name = "FILE")]
    save: Option<PathBuf>,
}

#[derive(clap::Args)]
struct LanguageArgs {
    /// Download this language's dictionary from GitHub, under its own licence (repeatable).
    #[arg(long, value_name = "TAG")]
    install: Vec<String>,
    /// Delete a downloaded dictionary (repeatable).
    #[arg(long, value_name = "TAG", conflicts_with = "install")]
    remove: Vec<String>,
}

#[derive(clap::Args)]
struct CrawlArgs {
    /// The URL to start from (spider mode). Leave out with `--list` or `--sitemap-list`.
    #[arg(required_unless_present_any = ["list", "sitemap_list"])]
    url: Option<String>,
    /// List mode: crawl only the URLs in this file (one a line, or a CSV export); also writes
    /// `list_export.csv` in upload order.
    #[arg(long, conflicts_with_all = ["url", "sitemap_list"])]
    list: Option<PathBuf>,
    /// List mode: download this XML sitemap (or index) and crawl only the URLs it lists.
    #[arg(long, conflicts_with = "url")]
    sitemap_list: Option<String>,
    /// List mode: follow redirects to the final target.
    #[arg(long)]
    always_follow_redirects: bool,
    /// List mode: follow canonicals to the final target.
    #[arg(long)]
    always_follow_canonicals: bool,
    /// Folder for the CSV files (created if missing).
    #[arg(long, default_value = "crawlcraft-export")]
    output: PathBuf,
    /// A configuration profile saved from the window (Configuration > Profiles > Save As...);
    /// the other options change it.
    #[arg(long)]
    config: Option<PathBuf>,
    /// Most URLs to crawl (0 = no limit; default 5000000).
    #[arg(long)]
    max_urls: Option<usize>,
    /// Requests at once (default 5).
    #[arg(long)]
    threads: Option<usize>,
    /// Only crawl internal URLs this regex is found in (repeatable).
    #[arg(long = "include", value_name = "REGEX")]
    includes: Vec<String>,
    /// Don't crawl URLs this regex is found in (repeatable).
    #[arg(long = "exclude", value_name = "REGEX")]
    excludes: Vec<String>,
    /// The user-agent to send.
    #[arg(long)]
    user_agent: Option<String>,
    /// An extra request header, `NAME: VALUE` (repeatable).
    #[arg(long = "header", value_name = "NAME: VALUE")]
    headers: Vec<String>,
    /// Trust the certificates in this PEM or DER file too, for sites signed by a private
    /// authority (repeatable).
    #[arg(long = "trust-cert", value_name = "FILE")]
    trust_certs: Vec<PathBuf>,
    /// What to crawl: the start URL's host (the default), its folder, every subdomain of the site,
    /// or the start URL alone.
    #[arg(long, value_parser = scope_arg, value_name = "subdomain|subfolder|all-subdomains|exact-url")]
    scope: Option<Scope>,
    /// The name of `--scope subdomain` before 0.1.7.
    #[arg(long, hide = true, conflicts_with = "scope")]
    whole_host: bool,
    /// Ignore robots.txt.
    #[arg(long)]
    ignore_robots: bool,
    /// Read the site's XML sitemaps and crawl the URLs they list (fills the Sitemaps tab).
    #[arg(long)]
    sitemaps: bool,
    /// Also crawl the URLs in rel="next"/"prev" and hreflang links.
    #[arg(long)]
    follow_alternates: bool,
    /// A custom search, `NAME=TEXT` (repeatable). Start TEXT with `re:` for a regex and with
    /// `!` for "does not contain"; it searches the HTML.
    #[arg(long = "search", value_name = "NAME=TEXT")]
    searches: Vec<String>,
    /// A custom extractor, `NAME=css:SELECTOR`, `NAME=css:SELECTOR@ATTRIBUTE`,
    /// `NAME=xpath:EXPRESSION` or `NAME=regex:PATTERN` (repeatable); elements give their text.
    #[arg(long = "extract", value_name = "NAME=KIND:EXPRESSION")]
    extractors: Vec<String>,
    /// Custom JavaScript to run in each rendered page, `NAME=FILE` (repeatable): what the script in
    /// FILE returns is the page's value in the Custom JavaScript tab. `NAME=action:SECONDS:FILE`
    /// changes the page instead, and gives it that long before it's read. Needs --javascript.
    #[arg(long = "snippet", value_name = "NAME=FILE", requires = "javascript")]
    snippets: Vec<String>,
    /// Folder for the files snippets save.
    #[arg(long, value_name = "FOLDER", requires = "snippets")]
    snippet_folder: Option<PathBuf>,
    /// Check the spelling of each page's content, title and meta description (fills the Content tab).
    #[arg(long)]
    check_spelling: bool,
    /// Check each page for simple grammar mistakes.
    #[arg(long)]
    check_grammar: bool,
    /// Check every page in this language (`en-gb`, `tr`) instead of the one its `lang` names.
    #[arg(long, value_name = "TAG")]
    language: Option<String>,
    /// The site is hosted on green energy: count less CO2 for its pages (this isn't checked).
    #[arg(long)]
    green_hosting: bool,
    /// Render pages with JavaScript in an installed Chrome or Chromium (fills the JavaScript tab).
    #[arg(long)]
    javascript: bool,
    /// Have Google's PageSpeed Insights API test every internal HTML page, as this device (fills the
    /// PageSpeed tab). Needs an API key in the environment variable CRAWLCRAFT_PAGESPEED_KEY.
    #[arg(long, value_name = "DEVICE", value_parser = ["mobile", "desktop"])]
    pagespeed: Option<String>,
    /// Get the pages' visits from this Google Analytics 4 property, by its number or its name (fills
    /// the Analytics tab). Needs a permission in the environment variable CRAWLCRAFT_ANALYTICS_TOKEN.
    #[arg(long, value_name = "PROPERTY")]
    analytics: Option<String>,
    /// Get how the pages did in Google's results from this Search Console property, by its address or
    /// its domain (fills the Search Console tab). Needs a permission in the environment variable
    /// CRAWLCRAFT_SEARCH_CONSOLE_TOKEN.
    #[arg(long, value_name = "PROPERTY")]
    search_console: Option<String>,
    /// With --search-console: also ask Google what its index holds about each page (2,000 a day).
    #[arg(long, requires = "search_console")]
    inspect_urls: bool,
    /// Get Majestic's link metrics for every internal HTML page and PDF (fills the Link Metrics tab),
    /// as the saved settings choose them. Needs an API key in the environment variable
    /// CRAWLCRAFT_MAJESTIC_KEY.
    #[arg(long)]
    majestic: bool,
    /// Get Ahrefs' link and search metrics for every internal HTML page and PDF (fills the Link
    /// Metrics tab), as the saved settings choose them. Needs an API key in the environment variable
    /// CRAWLCRAFT_AHREFS_KEY.
    #[arg(long)]
    ahrefs: bool,
    /// Get Moz's link metrics for every internal HTML page and PDF (fills the Link Metrics tab), as the
    /// saved settings choose them. Needs an access token in the environment variable
    /// CRAWLCRAFT_MOZ_TOKEN.
    #[arg(long)]
    moz: bool,
    /// Write the tables as Excel workbooks (`xlsx`) instead of CSV files. `--multi` keeps the format its file names; one
    /// with `sheets` needs a permission in the environment variable CRAWLCRAFT_GOOGLE_SHEETS_TOKEN.
    #[arg(long, value_name = "FORMAT", default_value = "csv", value_parser = table_format)]
    format: Format,
    /// Also write every URL's links: `all_inlinks.csv`, `all_outlinks.csv`, `all_images.csv` and
    /// `all_resources.csv`.
    #[arg(long)]
    links: bool,
    /// Also write these reports (repeatable; `all` for every one), each to `<id>.csv`:
    /// redirect and canonical chains, pagination, hreflang, social images, insecure content, SERP
    /// summary, orphan pages, all issues and the summaries. `--report list` prints the ids.
    #[arg(long = "report", value_name = "ID")]
    reports: Vec<String>,
    /// Also write these exports of the Bulk Export menu (repeatable), each to `<id>.csv` or to the
    /// folder `<id>`, which must be new: the links behind a filter, page source, text, headers and
    /// more. `--bulk list` prints the ids.
    #[arg(long = "bulk", value_name = "ID")]
    bulk: Vec<String>,
    /// Also run the Multi-Export of this file, saved from that window (Presets › Save to a File...).
    /// It writes to its own folder, or to the output folder when it names none.
    #[arg(long, value_name = "FILE")]
    multi: Option<PathBuf>,
    /// Also save the whole crawl to this file (.crawlcraft), to open later in the window
    /// (File › Import...) or through `crawlcraft-cli mcp`.
    #[arg(long, value_name = "FILE")]
    save: Option<PathBuf>,
    /// When the crawl is done, e-mail a summary of it to these addresses (with commas between
    /// them), from the account set up in the window's Settings › Notifications. The password comes
    /// from the environment variable CRAWLCRAFT_SMTP_PASSWORD.
    #[arg(long = "email-on-complete", value_name = "ADDRESSES")]
    email_on_complete: Option<String>,
    /// Attach these CSV exports to that e-mail, in one zip file: with commas between them, the ids given
    /// to `--report` and `--bulk`, those in the `--multi` file, or a tab's (`internal`).
    #[arg(long = "email-attachments", value_name = "IDS", requires = "email_on_complete", value_delimiter = ',')]
    email_attachments: Vec<String>,
}

/// The exit code of a crawl that finished but stopped early or had its PageSpeed requests halted,
/// so a script can tell it from a failure (1) and from a complete run (0).
const INCOMPLETE_EXIT: u8 = 3;

fn main() -> ExitCode {
    if crawlcraft_engine::pdf::serve() {
        return ExitCode::SUCCESS;
    }
    match Cli::parse().command {
        Cmd::Mcp(a) => match crawlcraft_mcp::serve(&a.read_roots, &a.write_roots, a.max_response_bytes) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{e}");
                ExitCode::FAILURE
            }
        },
        Cmd::Commands => {
            for c in COMMANDS {
                println!("{:<18} {}", c.id, c.description);
            }
            ExitCode::SUCCESS
        }
        Cmd::Compare(a) => ended(compare(a)),
        Cmd::Keywords(a) => ended(keywords(&a)),
        Cmd::Languages(a) => ended(languages(&a)),
        Cmd::Task { file } => match scheduled(&file) {
            Ok(true) => ExitCode::SUCCESS,
            Ok(false) => ExitCode::from(INCOMPLETE_EXIT),
            Err(e) => ended(Err(e)),
        },
        Cmd::Certificates(a) => ended(certificates(&a)),
        Cmd::GoogleSignIn { service } => ended(google_sign_in(service)),
        Cmd::Crawl(args) => {
            let CrawlArgs {
                url,
                list,
                sitemap_list,
                always_follow_redirects,
                always_follow_canonicals,
                output,
                config,
                max_urls,
                threads,
                includes,
                excludes,
                user_agent,
                headers,
                trust_certs,
                scope,
                whole_host,
                ignore_robots,
                sitemaps,
                follow_alternates,
                searches,
                extractors,
                snippets,
                snippet_folder,
                check_spelling,
                check_grammar,
                language,
                green_hosting,
                javascript,
                pagespeed,
                analytics,
                search_console,
                inspect_urls,
                majestic,
                ahrefs,
                moz,
                format,
                links,
                reports,
                bulk,
                multi,
                save,
                email_on_complete,
                email_attachments,
            } = *args;
            if let Some(Err(e)) = email_on_complete.as_deref().map(crawlcraft_engine::mail::addresses) {
                eprintln!("{e}");
                return ExitCode::FAILURE;
            }
            let reports = match report_list(&reports) {
                Ok(Some(r)) => r,
                Ok(None) => return ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::FAILURE;
                }
            };
            let bulk = match bulk_list(&bulk) {
                Ok(Some(b)) => b,
                Ok(None) => return ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::FAILURE;
                }
            };
            let multi = match multi.as_deref().map(|p| read_multi(p, &output)).transpose() {
                Ok(m) => m,
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::FAILURE;
                }
            };
            let attachments = match attachments(&email_attachments, format, &reports, &bulk, multi.as_ref()) {
                Ok(a) => a,
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::FAILURE;
                }
            };
            let custom = match (searches.iter().map(|s| parse_search(s)).collect(), extractors.iter().map(|e| parse_extractor(e)).collect()) {
                (Ok(s), Ok(e)) => (s, e),
                (Err(e), _) | (_, Err(e)) => {
                    eprintln!("{e}");
                    return ExitCode::FAILURE;
                }
            };
            let source = match (url, list, sitemap_list) {
                (_, Some(file), _) => match crawlcraft_engine::list_file::read(&file) {
                    Ok(text) => Source::List(text),
                    Err(e) => {
                        eprintln!("Couldn't read {}: {e}", file.display());
                        return ExitCode::FAILURE;
                    }
                },
                (_, None, Some(sm)) => Source::Sitemap(sm),
                (Some(u), None, None) => Source::Url(u),
                (None, None, None) => return ExitCode::FAILURE,
            };
            let base = match config.as_deref().map(profile) {
                Some(Ok(c)) => c,
                Some(Err(e)) => {
                    eprintln!("{e}");
                    return ExitCode::FAILURE;
                }
                None => crawlcraft_core::CrawlConfig::default(),
            };
            let mut header_pairs = Vec::new();
            for h in &headers {
                let Some((k, v)) = h.split_once(':') else {
                    // Not repeated here: it can hold a password.
                    eprintln!("--header needs a name and a value, as in --header \"Name: value\"");
                    return ExitCode::FAILURE;
                };
                header_pairs.push((k.trim().to_string(), v.trim().to_string()));
            }
            let o = Options {
                base,
                includes,
                excludes,
                user_agent,
                headers: header_pairs,
                trust_certs,
                max_urls,
                threads,
                scope: scope.or(whole_host.then_some(Scope::Subdomain)),
                ignore_robots,
                sitemaps,
                follow_alternates,
                always_follow_redirects,
                always_follow_canonicals,
                searches: custom.0,
                extractors: custom.1,
                snippets,
                snippet_folder,
                check_spelling,
                check_grammar,
                language,
                green_hosting,
                javascript,
                pagespeed,
                analytics,
                search_console,
                inspect_urls,
                majestic,
                ahrefs,
                moz,
                format,
                links,
                reports,
                bulk,
                multi,
                save,
                email_on_complete,
                attachments,
            };
            match crawl(source, &output, o) {
                Ok(true) => ExitCode::SUCCESS,
                Ok(false) => ExitCode::from(INCOMPLETE_EXIT),
                Err(e) => {
                    eprintln!("{e}");
                    ExitCode::FAILURE
                }
            }
        }
    }
}

fn ended(r: Result<(), String>) -> ExitCode {
    match r {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

/// The lasting permission goes to the standard output alone, so that it can be kept in a variable.
/// Runs a scheduled task and says how it went; false when it was paused.
fn scheduled(file: &std::path::Path) -> Result<bool, String> {
    use crawlcraft_engine::schedule::{Outcome, run_headless};
    let run = run_headless(file);
    match run.outcome {
        Outcome::Error => Err(run.message),
        _ if run.paused => {
            eprintln!("{}", run.message);
            Ok(false)
        }
        Outcome::Warning => {
            eprintln!("Done, with something left undone: {}", run.message);
            Ok(true)
        }
        Outcome::Success | Outcome::Running => {
            eprintln!("Done.");
            Ok(true)
        }
    }
}

fn google_sign_in(service: Google) -> Result<(), String> {
    use crawlcraft_core::config::GoogleService;
    use crawlcraft_engine::google::{CLIENT_ID_VARIABLE, CLIENT_SECRET_VARIABLE, NO_CLIENT, SignIn, variable};
    let service = match service {
        Google::Analytics => GoogleService::Analytics,
        Google::SearchConsole => GoogleService::SearchConsole,
        Google::Sheets => GoogleService::Sheets,
    };
    let config = crawlcraft_core::CrawlConfig::default();
    let wait =
        SignIn::new(&config, service).map_err(|e| if e == NO_CLIENT { format!("{e}: set {CLIENT_ID_VARIABLE} and {CLIENT_SECRET_VARIABLE}") } else { e })?;
    eprintln!("Open this address in a browser on this computer:\n\n{}\n", wait.url);
    let lasting = wait.wait(&config, "CrawlCraft is signed in. You can close this page.", &Default::default())?;
    eprintln!("Set this as {}:", variable(service));
    println!("{lasting}");
    Ok(())
}

/// Lists what a site shows, and saves the one to trust if asked.
fn certificates(a: &CertificateArgs) -> Result<(), String> {
    let shown = crawlcraft_engine::certs::discover(&a.url, &crawlcraft_core::SystemSettings::default())?;
    for c in &shown.chain {
        let until = c.expires.map(|e| e.format("%Y-%m-%d").to_string()).unwrap_or_default();
        println!("{}\n  issued by {}, expires on {until}", c.subject, c.issuer);
    }
    println!("{}", if shown.trusted { "Crawls trust this site already." } else { "Crawls don't trust this site." });
    if let (Some(path), Some(c)) = (&a.save, shown.authority()) {
        std::fs::write(path, crawlcraft_engine::certs::pem(std::slice::from_ref(c))).map_err(|e| format!("{}: {e}", path.display()))?;
        println!("Saved {} to {}", c.subject, path.display());
    }
    Ok(())
}

fn compare(a: CompareArgs) -> Result<(), String> {
    let library = || a.library.clone().or_else(library::default_folder).ok_or("There is no folder for the crawl library");
    let file = |crawl: &String| -> Result<PathBuf, String> {
        let path = PathBuf::from(crawl);
        if path.is_file() {
            return Ok(path);
        }
        // Only a plain name can be an id: anything else would be a path out of the library.
        let saved = if path.components().count() == 1 { library::file(&library()?, crawl) } else { path };
        if saved.is_file() { Ok(saved) } else { Err(format!("{crawl} is neither a saved crawl nor one in the library")) }
    };
    let [one, other] = match (&a.project, a.crawls.as_slice()) {
        (Some(project), _) => library::latest_two(&library()?, project)?,
        (None, [one, other]) => [file(one)?, file(other)?],
        _ => return Err("Name two crawls to compare".into()),
    };
    let options = CompareOptions {
        checks: a.detect.iter().copied().flatten().copied().collect(),
        ignore_non_indexable: a.ignore_non_indexable,
        content_change: a.content_change,
        mapping: UrlRewrite { replace: a.maps.clone(), ..UrlRewrite::default() },
        ..CompareOptions::default()
    };
    let c = if a.in_order { Comparison::in_order(&one, &other, options)? } else { Comparison::open(&one, &other, options)? };
    for (name, side) in [("Current", &c.current), ("Previous", &c.previous)] {
        let started = side.started.as_deref().unwrap_or("at an unknown time");
        eprintln!("{name}: {} started {started}, {} URLs", side.start.as_deref().unwrap_or("a list"), side.records.len());
    }
    if c.merged > 0 {
        eprintln!("{} URLs of the previous crawl were left out: the mapping gave them the URL of another one", c.merged);
    }
    for check in c.unknown() {
        eprintln!("{} can't be compared: one of the crawls didn't store it", check.label());
    }
    if !c.options.checks.is_empty() {
        eprintln!("Looked for changes on {} pages, found {}", c.changes.pairs.len(), c.changes.pairs.iter().map(|p| p.changed.len()).sum::<usize>());
    }
    for path in c.write(&a.output, a.format)? {
        println!("{}", path.display());
    }
    Ok(())
}

/// The configuration profile in a file.
fn profile(path: &std::path::Path) -> Result<crawlcraft_core::CrawlConfig, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("Couldn't read {}: {e}", path.display()))?;
    crawlcraft_core::CrawlConfig::from_json(&text)
}

fn keywords(a: &KeywordArgs) -> Result<(), String> {
    let mut c = a.config.as_deref().map(profile).transpose()?.unwrap_or_default();
    c.search_console.property = crawlcraft_engine::search_console::find(&c, &a.property)?;
    if let Some(range) = a.months {
        c.search_console.period.range = range;
    }
    let k = crawlcraft_engine::keywords::ask(&c, &Default::default(), &Default::default())?;
    eprintln!("{} from {} to {}: {} keywords", k.property, k.days.0, k.days.1, k.len());
    if k.cut {
        eprintln!("There may be more: the row limit of {} was reached", c.search_console.matching.most_rows);
    }
    std::fs::create_dir_all(&a.output).map_err(|e| format!("{}: {e}", a.output.display()))?;
    let limits = Limits { impressions: a.min_impressions, near: a.near_top };
    let tables = List::ALL.map(|l| (l, false, l.id())).into_iter().chain([(List::All, true, "pages")]);
    for (list, pages, name) in tables {
        let path = a.output.join(format!("keywords_{name}.{}", a.format.extension()));
        let n = crawlcraft_engine::keywords::write(&k, list, &limits, pages, &path)?;
        println!("{} ({n})", path.display());
    }
    Ok(())
}

fn languages(a: &LanguageArgs) -> Result<(), String> {
    for tag in &a.remove {
        spelling::uninstall(tag).map_err(|e| format!("Couldn't remove {tag}: {e}"))?;
    }
    for tag in &a.install {
        spelling::install(tag).map_err(|e| format!("Couldn't download {tag}: {e}"))?;
        eprintln!("Downloaded {tag}");
    }
    if a.install.is_empty() && a.remove.is_empty() {
        for l in spelling::languages() {
            let state = if l.bytes == 0 {
                "built in"
            } else if l.installed {
                "downloaded"
            } else {
                ""
            };
            println!("{:<12} {:<11} {:<36} {}", l.tag, state, l.name, l.licence);
        }
    }
    Ok(())
}

enum Source {
    Url(String),
    List(String),
    Sitemap(String),
}

struct Options {
    base: crawlcraft_core::CrawlConfig,
    includes: Vec<String>,
    excludes: Vec<String>,
    user_agent: Option<String>,
    headers: Vec<(String, String)>,
    trust_certs: Vec<PathBuf>,
    max_urls: Option<usize>,
    threads: Option<usize>,
    scope: Option<Scope>,
    ignore_robots: bool,
    sitemaps: bool,
    follow_alternates: bool,
    always_follow_redirects: bool,
    always_follow_canonicals: bool,
    searches: Vec<CustomSearch>,
    extractors: Vec<Extractor>,
    snippets: Vec<String>,
    snippet_folder: Option<PathBuf>,
    check_spelling: bool,
    check_grammar: bool,
    language: Option<String>,
    green_hosting: bool,
    javascript: bool,
    pagespeed: Option<String>,
    analytics: Option<String>,
    search_console: Option<String>,
    inspect_urls: bool,
    majestic: bool,
    ahrefs: bool,
    moz: bool,
    format: Format,
    links: bool,
    reports: Vec<Report>,
    bulk: Vec<Bulk>,
    multi: Option<MultiExport>,
    save: Option<PathBuf>,
    email_on_complete: Option<String>,
    /// The exports that e-mail brings, as [`MultiExport::attachable`] names them.
    attachments: Vec<String>,
}

fn table_format(name: &str) -> Result<Format, String> {
    Format::FILES.into_iter().find(|f| f.extension() == name).ok_or_else(|| "choose csv or xlsx".into())
}

/// The Multi-Export in `file`, checked before the crawl starts.
fn read_multi(file: &std::path::Path, output: &std::path::Path) -> Result<MultiExport, String> {
    let text = std::fs::read_to_string(file).map_err(|e| format!("Couldn't read {}: {e}", file.display()))?;
    let mut m: MultiExport = serde_json::from_str(&text).map_err(|e| format!("{} isn't a Multi-Export: {e}", file.display()))?;
    if m.folder.trim().is_empty() {
        m.folder = output.display().to_string();
    }
    m.errors().first().map_or(Ok(m.clone()), |e| Err(format!("{}: {e}", file.display())))
}

/// The exports `--email-attachments` names, among those this crawl writes.
fn attachments(names: &[String], format: Format, reports: &[Report], bulk: &[Bulk], multi: Option<&MultiExport>) -> Result<Vec<String>, String> {
    let own = MultiExport {
        tabs: TabId::ALL.into_iter().filter(|t| t.supported()).map(|t| t.id().to_string()).collect(),
        reports: reports.iter().map(|r| r.id().to_string()).collect(),
        bulk: bulk.iter().map(|b| b.id()).collect(),
        format,
        ..MultiExport::default()
    };
    let known: Vec<String> = own.attachable().into_iter().chain(multi.map(MultiExport::attachable).unwrap_or_default()).collect();
    let mut chosen = Vec::new();
    for name in names.iter().map(|n| n.trim()).filter(|n| !n.is_empty()) {
        let named = known.iter().filter(|id| id.split_once('/').map_or(id.as_str(), |(_, id)| id) == name);
        let before = chosen.len();
        chosen.extend(named.cloned());
        if chosen.len() == before {
            return Err(format!("`{name}` can't be attached: it isn't one of the CSV exports this crawl writes"));
        }
    }
    Ok(chosen)
}

/// The reports `--report` asks for; `None` when it asked for the list of ids (printed here).
fn report_list(ids: &[String]) -> Result<Option<Vec<Report>>, String> {
    if ids.iter().any(|i| i == "list") {
        for r in Report::ALL {
            println!("{:<46} {}", r.id(), r.title());
        }
        return Ok(None);
    }
    if ids.iter().any(|i| i == "all") {
        return Ok(Some(Report::ALL.to_vec()));
    }
    ids.iter().map(|i| Report::from_id(i).ok_or_else(|| format!("There is no report `{i}` (see --report list)"))).collect::<Result<_, _>>().map(Some)
}

/// The exports `--bulk` asks for; `None` when it asked for the list of ids (printed here).
fn bulk_list(ids: &[String]) -> Result<Option<Vec<Bulk>>, String> {
    if ids.iter().any(|i| i == "list") {
        for b in Bulk::all() {
            println!("{:<52} {}", b.id(), b.label(&Default::default()).0);
        }
        println!("{:<52} Links to the pages a custom search or extractor finds something on", "custom_search.1, custom_extraction.1, ...");
        return Ok(None);
    }
    ids.iter().map(|i| Bulk::from_id(i).ok_or_else(|| format!("There is no bulk export `{i}` (see --bulk list)"))).collect::<Result<_, _>>().map(Some)
}

fn parse_search(arg: &str) -> Result<CustomSearch, String> {
    let (name, text) = arg.split_once('=').ok_or_else(|| format!("--search needs NAME=TEXT, got {arg}"))?;
    let (mode, text) = match text.strip_prefix('!') {
        Some(t) => (SearchMode::NotContains, t),
        None => (SearchMode::Contains, text),
    };
    let (regex, query) = match text.strip_prefix("re:") {
        Some(q) => (true, q),
        None => (false, text),
    };
    let s = CustomSearch { name: name.into(), mode, query: query.into(), regex, ..CustomSearch::default() };
    if search_pattern(&s).is_none() {
        return Err(format!("--search {name}: the regular expression doesn't compile"));
    }
    Ok(s)
}

fn parse_extractor(arg: &str) -> Result<Extractor, String> {
    let bad = || format!("--extract needs NAME=css:…, NAME=xpath:… or NAME=regex:…, got {arg}");
    let (name, rest) = arg.split_once('=').ok_or_else(bad)?;
    let (kind, expr) = rest.split_once(':').ok_or_else(bad)?;
    let mut e = Extractor { name: name.into(), what: ExtractWhat::Text, ..Extractor::default() };
    match kind {
        "css" => {
            e.by = ExtractBy::Css;
            let (sel, attr) = expr.rsplit_once('@').filter(|(_, a)| !a.contains([' ', ']', '>'])).unwrap_or((expr, ""));
            e.expr = sel.into();
            e.attribute = attr.into();
        }
        "xpath" => {
            e.by = ExtractBy::XPath;
            e.expr = expr.into();
        }
        "regex" => {
            e.by = ExtractBy::Regex;
            e.expr = expr.into();
        }
        _ => return Err(bad()),
    }
    Ok(e)
}

fn read_snippet(arg: &str) -> Result<Snippet, String> {
    let bad = || format!("--snippet needs NAME=FILE or NAME=action:SECONDS:FILE, got {arg}");
    let (name, rest) = arg.split_once('=').ok_or_else(bad)?;
    let mut s = Snippet { name: name.trim().into(), ..Snippet::default() };
    let file = match rest.strip_prefix("action:") {
        Some(action) => {
            let (secs, file) = action.split_once(':').ok_or_else(bad)?;
            s.kind = SnippetKind::Action;
            s.wait_secs = secs.parse().ok().filter(|n| (1..=snippets::MAX_WAIT_SECS).contains(n)).ok_or_else(bad)?;
            file
        }
        None => rest,
    };
    s.code = std::fs::read_to_string(file).map_err(|e| format!("Couldn't read {file}: {e}"))?;
    Ok(s)
}

/// Reads `--scope`: a scope's name in lower case, with hyphens for spaces.
fn scope_arg(text: &str) -> Result<Scope, String> {
    let name = |s: Scope| s.label().to_lowercase().replace(' ', "-");
    Scope::ALL.into_iter().find(|s| name(*s) == text).ok_or_else(|| format!("use one of: {}", Scope::ALL.map(name).join(", ")))
}

/// Says what stopped the crawl early, and what the AI, PageSpeed, Google and spelling checks left
/// undone. Returns whether it got to every URL, PageSpeed result and number of Google's.
fn report_stops(s: &mut Session) -> bool {
    let unavailable = s.unavailable();
    for (host, why) in &unavailable {
        eprintln!("Stopped early: {host} {why}");
    }
    for (p, n) in s.ai_progress() {
        eprintln!(
            "{}: {} of {} AI requests answered{}",
            p.label(),
            n.done,
            n.total(),
            n.halted.map(|why| format!("; they stopped: {why}")).unwrap_or_default()
        );
    }
    let pagespeed_halted = s.pagespeed_progress().halted;
    if let Some(why) = &pagespeed_halted {
        eprintln!("PageSpeed requests stopped: {why}");
    }
    let mut api_stopped = false;
    for (name, p) in [
        ("Google Analytics", s.analytics_progress()),
        ("Search Console", s.search_console_progress()),
        ("Majestic", s.majestic_progress()),
        ("Ahrefs", s.ahrefs_progress()),
        ("Moz", s.moz_progress()),
    ] {
        if let Some(why) = p.halted.or_else(|| p.last_error.filter(|_| p.failed > 0)) {
            api_stopped = true;
            eprintln!("{name} requests stopped: {why}");
        }
    }
    for (tag, pages, download) in s.with_data(|d| spelling::missing(&d.records)) {
        let how = download.map(|d| format!("; download it with `crawlcraft-cli languages --install {d}`")).unwrap_or_default();
        eprintln!("The spelling of {pages} page(s) wasn't checked: there's no dictionary for \"{tag}\"{how}");
    }
    unavailable.is_empty() && pagespeed_halted.is_none() && !api_stopped
}

/// Switches on the link providers the options name, each of which needs a key.
fn link_providers(c: &mut crawlcraft_core::CrawlConfig, [majestic, ahrefs, moz]: [bool; 3]) -> Result<(), String> {
    use crawlcraft_engine::{ahrefs as a, majestic as m, moz as z};
    c.majestic.enabled |= majestic;
    c.ahrefs.enabled |= ahrefs;
    c.moz.enabled |= moz;
    let missing = [
        (majestic && m::key(c).is_none(), "--majestic needs an API key", m::KEY_VARIABLE),
        (ahrefs && a::key(c).is_none(), "--ahrefs needs an API key", a::KEY_VARIABLE),
        (moz && z::key(c).is_none(), "--moz needs an access token", z::KEY_VARIABLE),
    ];
    match missing.into_iter().find(|(gone, ..)| *gone) {
        Some((_, what, variable)) => Err(format!("{what} in the environment variable {variable}")),
        None => Ok(()),
    }
}

/// Switches on the services of Google's that the options name a property of.
fn google_services(c: &mut crawlcraft_core::CrawlConfig, analytics: Option<&String>, search_console: Option<&String>) -> Result<(), String> {
    if let Some(property) = analytics {
        c.analytics.property = crawlcraft_engine::analytics::find(c, property)?;
        c.analytics.enabled = true;
    }
    if let Some(property) = search_console {
        c.search_console.property = crawlcraft_engine::search_console::find(c, property)?;
        c.search_console.enabled = true;
    }
    Ok(())
}

fn crawl(source: Source, output: &std::path::Path, o: Options) -> Result<bool, String> {
    let mut s = Session::default();
    let o_links = o.links;
    let (format, ending) = (o.format, o.format.extension());
    let o_reports = o.reports.clone();
    let o_bulk = o.bulk.clone();
    let o_multi = o.multi.clone();
    let o_save = o.save.clone();
    let o_email = o.email_on_complete.clone();
    let o_attachments = o.attachments.clone();
    let mut written = Vec::new();
    let mut c = o.base;
    if let Some(n) = o.max_urls {
        c.max_urls = n;
    }
    if let Some(n) = o.threads {
        c.max_threads = n.clamp(1, 32);
    }
    if let Some(scope) = o.scope {
        c.set_scope(scope);
    }
    c.respect_robots &= !o.ignore_robots;
    c.crawl_sitemaps |= o.sitemaps;
    c.crawl_pagination |= o.follow_alternates;
    c.crawl_hreflang |= o.follow_alternates;
    c.always_follow_redirects |= o.always_follow_redirects;
    c.always_follow_canonicals |= o.always_follow_canonicals;
    c.custom_searches.extend(o.searches);
    c.extractors.extend(o.extractors);
    for arg in &o.snippets {
        c.snippets.push(read_snippet(arg)?);
    }
    if let Some(folder) = &o.snippet_folder {
        c.snippet_folder = folder.display().to_string();
    }
    c.spelling.spelling |= o.check_spelling;
    c.spelling.grammar |= o.check_grammar;
    if let Some(tag) = &o.language {
        let tag = normal_tag(tag);
        if !is_tag(&tag) {
            return Err(format!("--language needs a language tag such as en-gb or tr, not \"{tag}\""));
        }
        (c.spelling.language, c.spelling.auto) = (tag, false);
    }
    if let Some((i, e)) = snippets::problem(&c.snippets) {
        return Err(format!("Snippet {}: {e}", i + 1));
    }
    if let Some((i, e)) = crawlcraft_core::ai::problem(&c) {
        return Err(format!("AI prompt {}: {e}", i + 1));
    }
    c.include.extend(o.includes);
    c.exclude.extend(o.excludes);
    c.http_headers.extend(o.headers);
    if let Some(ua) = o.user_agent {
        c.user_agent = ua;
    }
    for path in &o.trust_certs {
        let certs = std::fs::read(path).map_err(|e| e.to_string()).and_then(|b| crawlcraft_engine::certs::read(&b));
        let certs = certs.map_err(|e| format!("Couldn't read the certificate {}: {e}", path.display()))?;
        c.system.trusted_certs.extend(certs.into_iter().map(|c| c.der));
    }
    if let Some(device) = &o.pagespeed {
        c.pagespeed.enabled = true;
        c.pagespeed.strategy = if device == "desktop" { Strategy::Desktop } else { Strategy::Mobile };
        if crawlcraft_engine::pagespeed::key(&c).is_none() {
            return Err(format!("--pagespeed needs an API key in the environment variable {}", crawlcraft_engine::pagespeed::KEY_VARIABLE));
        }
    }
    c.search_console.inspection.enabled |= o.inspect_urls;
    link_providers(&mut c, [o.majestic, o.ahrefs, o.moz])?;
    google_services(&mut c, o.analytics.as_ref(), o.search_console.as_ref())?;
    c.green_hosting |= o.green_hosting;
    if o.javascript {
        c.render.mode = crawlcraft_core::Rendering::JavaScript;
    }
    s.dispatch(Command::SetConfig(Box::new(c)))?;
    let start = match source {
        Source::Url(u) => Command::Start(u),
        Source::List(text) => Command::StartList(text),
        Source::Sitemap(u) => Command::StartSitemapList(u),
    };
    eprintln!("{}", s.dispatch(start)?);
    s.wait(|p| eprint!("\rCompleted {} of {} ({:.0}%) {} Remaining   ", p.completed, p.total, p.percent(), p.remaining()));
    eprintln!();
    let complete = report_stops(&mut s);
    std::fs::create_dir_all(output).map_err(|e| format!("Couldn't create {}: {e}", output.display()))?;
    for tab in TabId::ALL.into_iter().filter(|t| t.supported()) {
        let path = output.join(format!("{}_all.{ending}", tab.id()));
        written.push((format!("{TAB}{}", tab.id()), path.clone()));
        eprintln!("{}", s.dispatch(Command::ExportCsv { tab, filter: FilterId::All, path })?);
    }
    if o_links {
        let urls: Vec<String> = s.with_data(|d| d.records.iter().map(|r| r.address.clone()).collect());
        for table in crawlcraft_engine::LinkTable::ALL {
            let path = output.join(format!("all_{}.{ending}", table.id()));
            eprintln!("{}", s.dispatch(Command::ExportLinks { table, urls: urls.clone(), view: Default::default(), path })?);
        }
    }
    // `--report all` leaves out what needs an API that wasn't asked; a report asked for by name
    // says why it can't be written.
    let left_out = o_reports.len() >= Report::ALL.len() && !s.with_data(|d| d.records.iter().any(|r| r.pagespeed.is_some()));
    if left_out {
        eprintln!("The PageSpeed reports are left out: --pagespeed wasn't used");
    }
    for report in o_reports.into_iter().filter(|r| !(left_out && r.needs_pagespeed())) {
        let path = output.join(format!("{}.{ending}", report.id()));
        written.push((format!("{REPORT}{}", report.id()), path.clone()));
        eprintln!("{}", s.dispatch(Command::ExportReport(report, path))?);
    }
    for bulk in o_bulk {
        let name = if bulk.is_folder() { bulk.id() } else { format!("{}.{ending}", bulk.id()) };
        let path = output.join(name);
        written.push((format!("{BULK}{}", bulk.id()), path.clone()));
        eprintln!("{}", s.dispatch(Command::ExportBulk(bulk, path, format))?);
    }
    if let Some(m) = o_multi {
        let run = s.multi_export_run(&m)?;
        eprintln!("{}", run.summary());
        written.extend(run.files);
    }
    if s.mode() == crawlcraft_engine::CrawlMode::List {
        eprintln!("{}", s.dispatch(Command::ExportList(output.join(format!("list_export.{ending}"))))?);
    }
    if let Some(path) = o_save {
        eprintln!("{}", s.dispatch(Command::SaveCrawl(path))?);
    }
    let counts = s.filter_counts();
    for i in issues::list(&counts, &s.config()) {
        println!("{:<12} {:<7} {:>6}  {}", i.kind.label(), i.priority.label(), i.urls, i.name);
    }
    if let Some(to) = o_email {
        let mut about = crawlcraft_engine::mail::Summary::of(&mut s);
        about.reports =
            crawlcraft_engine::mail::Reports::pack(&written, &o_attachments).map_err(|e| format!("The crawl is done, but the e-mail wasn't sent: {e}"))?;
        let mail = about.mail(str::to_string);
        match crawlcraft_engine::mail::Settings::load().and_then(|m| m.send("", &to, &mail)) {
            Ok(()) => eprintln!("E-mailed {to}"),
            Err(e) => return Err(format!("The crawl is done, but the e-mail wasn't sent: {e}")),
        }
    }
    Ok(complete)
}
