<div align="center">

# CrawlCraft

<img src="assets/app-icon/hicolor/128x128/apps/crawlcraft.png" width="96" alt="The CrawlCraft icon: an engraved toad on a green tile">

**An open-source website crawler and SEO audit tool, written from scratch in Rust.**

**[Download for macOS and Windows](https://github.com/ByEzel93/CrawlCraft/releases/latest)**

[![Latest release](https://img.shields.io/github/v/release/ByEzel93/CrawlCraft?include_prereleases&sort=semver)](https://github.com/ByEzel93/CrawlCraft/releases)
[![CI](https://github.com/ByEzel93/CrawlCraft/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/ByEzel93/CrawlCraft/actions/workflows/ci.yml)
[![Release build](https://github.com/ByEzel93/CrawlCraft/actions/workflows/release.yml/badge.svg)](https://github.com/ByEzel93/CrawlCraft/actions/workflows/release.yml)
[![Rust 1.95+](https://img.shields.io/badge/rust-1.95%2B-orange?logo=rust)](https://www.rust-lang.org)
[![Licence: MIT OR Apache-2.0](https://img.shields.io/badge/licence-MIT%20OR%20Apache--2.0-blue)](#license)
[![Platforms](https://img.shields.io/badge/platforms-macOS%20%7C%20Windows-lightgrey)](#download)
[![Status: early alpha](https://img.shields.io/badge/status-early%20alpha-d69e2e)](#not-yet)

CrawlCraft is an independent, open-source take on the desktop SEO crawler people already know how to use. You enter a site, start the crawl, and every URL it finds goes into tabs: response codes, titles, meta descriptions, headings, canonicals, directives, hreflang, images, structured data and more. Each tab has filters for the problems worth fixing. It is a native, GPU-rendered app (no Electron, no web view), and every action in it is a command that the command-line tool and scripts can run too.

CrawlCraft follows the architecture and conventions of the [Crafting Apps](https://github.com/storytold/photocraft#the-crafting-apps): the same layered crates, the same "everything is a command" engine, and the same egui front end with design tokens.

</div>

## What works today

- **Crawling:** Spider mode from a start address, inside its folder or across the whole subdomain. List mode takes a file, typed or pasted URLs, or an XML sitemap.
  - Several requests run at once.
  - robots.txt is respected (the longest rule wins), and redirect chains are followed.
  - Linked XML sitemaps, pagination and hreflang links can be crawled.
  - Pause, resume and stop.
- **Tabs and filters:** Internal, External, Security, Response Codes, URL, Page Titles, Meta Description, Meta Keywords, H1, H2, Content, Images, Canonicals, Pagination, Directives, Hreflang, JavaScript, Links, Structured Data, Sitemaps, AMP, Social, Mobile, Accessibility, Validation, Custom Search and Custom Extraction.
  - Each tab has the filters you'd expect: missing, duplicate, over and under length, multiple, non-indexable, and so on. Their thresholds can be changed.
  - The table sorts, searches, picks its columns, and switches between a list and a folder tree.
  - Rows are picked with click, shift-click, command-click, the arrow keys and Command+A; Command+C copies them as tab-separated text, and a double-click shows a cell's whole value.
  - A right-click opens a menu to copy, open in the browser, crawl again, remove, export the URLs' details and links, check whether a search engine has the page, run public validators, open archived copies, run a page speed test or open robots.txt.
  - Response Codes splits its filters into internal and external URLs, both in the Overview tree and with a scope list next to the filter list.
- **Overview:** a tree with the count and share of every tab and filter, with a chart for the one you pick. It follows the tab you're on.
  - **Issues:** every problem the crawl found, ranked by priority.
  - **Site Structure:** URLs by crawl depth.
  - **Response Times:** how fast the pages answered.
- **Per-URL detail:** the URL's details, inlinks, outlinks, image details, resources, a SERP snippet preview, the rendered page, the browser console log and the raw source.
  - With several URLs selected, the link tabs list all their links together. Export writes them to CSV, and a right-click opens a link's source or target, or crawls it again.
- **JavaScript rendering:** pages can be rendered in an installed Chrome or Chromium.
  - Window size presets, scale, touch emulation and resize to content.
  - A wait for network idle or a fixed time.
  - The JavaScript tab compares the raw HTML with the rendered page.
- **Configuration:** one dialog, with a searchable page tree. Invalid settings are marked on their page, and OK stays off until they're fixed. Its pages:
  - **Spider:** crawl, extraction, limits, rendering, advanced settings and preferences.
  - **Include / Exclude:** whole-URL regular expressions, each with a tester.
  - **URL Rewriting:** www and trailing-slash normalisation, HTTP to HTTPS, lower case, removed parameters and ordered regex replacements.
  - **CDNs, Speed and User-Agent:** CDN hosts counted as internal, a URLs-per-second limit, and 43 preset user-agents.
  - **Extra HTTP headers:** sent with every request.
  - **Content:** the part of each page that counts as its content, and the near-duplicate check.
  - **Custom Search and Extraction:** text and regex searches; CSS, XPath and regex extractors.
  - **HTTP Basic authentication:** credentials are kept in memory only, never in a file.
  - **Profiles:** settings saved and loaded as JSON, with an optional default profile loaded at start.
- **Exports:** CSV for any tab and filter, the selected URLs' rows, their inlinks, outlinks, images and resources, the issues list, the crawl overview, and XML sitemaps of the crawled pages and of their images.
- **Reports:** CSV reports of redirect, canonical and pagination problems, hreflang, social images, insecure content, SERP summary, orphan pages, structured data parse errors, console log, mobile, accessibility, HTTP headers and cookies.
- **Saving pages:** crawled pages can be archived as they were received, or saved as Markdown.
- **Look:** the familiar layout of the program it models: the dark top bar, the tab strips, the overview pane and the detail pane below, all drawn from theme tokens. The app has its own icon, an engraved toad.
  - It comes in English and Turkish (Settings › Language: in the CrawlCraft menu on macOS, in File elsewhere), or follows the computer's language.
- **Settings:** light and dark themes (or follow the computer), a desktop notification when a crawl finishes, an accent colour, a proxy server (with optional user name and password, never saved), IPv4-only connections, trusted certificates for intranet sites (`--trust-cert` on the command line), the export file name pattern (date, domain, crawl and report name tokens) and the browser used for JavaScript rendering.
- **Saved crawls:** File › Export... saves a crawl to a `.crawlcraft` file and File › Import... opens it again, with recent files and recently crawled URLs in the File menu. With Settings › Storage Mode, crawls are kept in a library (File › Crawls...) to open, rename or delete later.
- **Command line:** `crawlcraft-cli crawl` crawls without a window and writes one CSV per tab, then prints the issues. With `--links` it also writes every URL's inlinks, outlinks, images and resources.
- **AI assistants (MCP):** `crawlcraft-cli mcp` lets an assistant that speaks the Model Context Protocol start crawls, read the overview, issues and rows, and export files, only inside the folders you allow. Settings › MCP Server gives the configuration to paste.

## What it looks like

| | |
|---|---|
| ![A crawl in progress: the Internal tab, and the Overview tree with its chart](docs/images/crawlcraft-crawl.png) | ![The Crawl Config dialog on its Spider › Crawl page](docs/images/crawlcraft-config.png) |

## Not yet

CrawlCraft is in early alpha. These parts of the menus are shown but disabled, with a note saying they're not available yet:

- scheduling, and the SERP, Compare and APIs modes;
- crawl analysis and segments;
- visualisations;
- PageSpeed, analytics, search console, link metrics and AI integrations;
- forms-based login and custom JavaScript;
- spelling and grammar, and embeddings;
- structured data validation and its reports.

The [issues](https://github.com/ByEzel93/CrawlCraft/issues) follow each of them.

Where a rule or a value couldn't be read from the original program, it is marked "estimated" in [MECHANICS.md](MECHANICS.md).

## Download

Every release is on the [Releases page](https://github.com/ByEzel93/CrawlCraft/releases), with a `SHA256SUMS.txt` that lists a checksum for every file. `<ver>` in the file names is the version number.

| System | File | What's in it |
|---|---|---|
| **macOS** (Apple silicon and Intel) | `CrawlCraft-<ver>-macos-universal.dmg` | The app: open the disk image and drag CrawlCraft to Applications |
| | `crawlcraft-cli-<ver>-macos-universal.zip` | The command-line crawler |
| **Windows** (64-bit) | `CrawlCraft-<ver>-windows-x64.zip` | `crawlcraft.exe` (the app) and `crawlcraft-cli.exe`: unzip anywhere and run |
| **Linux**, any distribution (`x86_64` or `aarch64`) | `CrawlCraft-<ver>-linux-<arch>.AppImage` | Runs without installing: `chmod +x` it and open it |
| Debian, Ubuntu, Mint, Pop!_OS... | `CrawlCraft-<ver>-linux-<arch>.deb` | `sudo apt install ./CrawlCraft-<ver>-linux-<arch>.deb` |
| Fedora, RHEL and rebuilds, openSUSE... | `CrawlCraft-<ver>-linux-<arch>.rpm` | `sudo dnf install ./CrawlCraft-…rpm` (openSUSE: `sudo zypper install ./CrawlCraft-…rpm`) |
| Arch, Manjaro and others | `CrawlCraft-<ver>-linux-<arch>.tar.gz` | The AppImage, or `sudo tar -C /usr/local --strip-components=1 -xzf CrawlCraft-…tar.gz` |

The builds are not signed yet, so macOS and Windows ask before running them the first time:

- **macOS:**
  1. Open CrawlCraft once and dismiss the warning.
  2. Go to System Settings › Privacy & Security and choose **Open Anyway**.

  Or, in Terminal: `xattr -dr com.apple.quarantine /Applications/CrawlCraft.app`.
- **Windows:** on the "Windows protected your PC" screen, choose **More info**, then **Run anyway**.

**Updates:** CrawlCraft checks for a new release when it starts (Help › Auto Check for Updates turns that off), and Help › Check for Updates checks at once.
- When there is one, it shows what's new and offers **Install and Restart**.
- That downloads the release's file for your system from this repository only, and checks it against the release's `SHA256SUMS.txt`.
- Then it puts the new version in place of the old one and starts it.
- Where CrawlCraft can't replace itself (for example, its folder isn't writable), it opens the downloaded file for you to install by hand.
- On Linux, an AppImage replaces itself. A `.deb`, `.rpm` or `.tar.gz` install downloads the same kind of file for you to install with your package manager.

JavaScript rendering uses an installed Chrome or Chromium (or the one at the path in `CRAWLCRAFT_CHROME`); everything else works without it.

macOS is where CrawlCraft is developed and tested. The Windows and Linux builds come from the same code and are built on every release, but they have had less testing; please report what you find. The Linux builds need glibc 2.28 or later (2018 and later distributions) and use the desktop portal for file dialogs.

## Build and run

```sh
git clone https://github.com/ByEzel93/CrawlCraft
cd CrawlCraft
cargo run --release -p crawlcraft                      # the desktop app
cargo run --release -p crawlcraft -- --lang tr         # in Turkish
```

On macOS, `scripts/macos-bundle.sh release` wraps the built binary in `target/release/CrawlCraft.app`, so the Dock shows the app's name and icon.

**Command line:**

```sh
crawlcraft-cli crawl https://example.com/ --output report
crawlcraft-cli crawl https://example.com/ --exclude '.*\.(css|js)(\?.*)?' --user-agent "MyBot/1.0"
crawlcraft-cli crawl --list urls.txt --always-follow-redirects
crawlcraft-cli crawl https://example.com/ --config profile.json --javascript
crawlcraft-cli crawl https://example.com/ --search 'Price=re:\d+ TL' --extract 'H1=css:h1'
```

`crawlcraft-cli crawl --help` lists every option.

**AI assistants:** add this to the assistant's MCP settings (Settings › MCP Server writes it for you):

```json
{
  "mcpServers": {
    "crawlcraft": {
      "command": "/path/to/crawlcraft-cli",
      "args": ["mcp", "--automation-read-root", "/path/to/read", "--automation-write-root", "/path/to/write"]
    }
  }
}
```

**Checks:**

```sh
cargo build
cargo test
cargo clippy --all-targets -- -D warnings
```

The desktop app can also draw itself without taking focus and save the window as a picture (`crawlcraft --screenshot shot.png`, with `--url`, `--crawl`, `--tab` and `--config-page`). The pictures above were made that way.

## How it is put together

| Layer | Crate | Job |
|---|---|---|
| L0 | `core` | URLs, the HTML scanner, page records, tabs and filters with their thresholds, the crawl configuration and URL rules. No I/O. |
| L1 | `engine` | The crawl session (frontier, workers, robots.txt, rendering), analysis (duplicates, issues), CSV export and the command registry. |
| L2 | `ui-egui` | The front end: theme tokens, translations (English is the key), panels. Panels dispatch command ids and never change the session directly. |
| Apps | `crawlcraft`, `crawlcraft-cli` | The desktop app (with the native macOS menu bar), and the headless crawler. |

## Principles

- **Our own work:** the code is written from scratch in Rust, from public web standards (HTTP, HTML, robots.txt, the sitemaps protocol) and from studying how the program it models behaves, its installed files included. We don't copy that program's code, assets or wording.
  - Behaviour and values learned from it are written down, with where each came from, in [MECHANICS.md](MECHANICS.md) and `mechanics.json`.
  - The app icon is our own work; how it was made is in [assets/app-icon/README.md](assets/app-icon/README.md).
- **Everything is a command:** one registry behind the menus, the toolbar and the command-line tool.
- **Never crash:** no panics in non-test code, and every page, header and file is treated as hostile.
- **Your data stays yours:** passwords are held in memory only, and nothing about you is sent with a crawl except what you configure.

## The Craft family

CrawlCraft is an independent community project, built by volunteers for the Craft family of apps. It is not made by the ArtCraft team, and the ArtCraft team is not responsible for it, so please report problems with CrawlCraft [here](https://github.com/ByEzel93/CrawlCraft/issues), not to them. We follow the Craft family's conventions because we like them, and we're glad to support the ArtCraft team and their work.

## Contributing

Read [CONTRIBUTING.md](CONTRIBUTING.md) and [AGENTS.md](AGENTS.md) first (it is for people as much as for agents): the rules on other products' work, the licence policy and the checks are short and not negotiable. [DESIGN.md](DESIGN.md) has the layout measurements, and [MECHANICS.md](MECHANICS.md) has the crawl rules. Found a bug and fixed it? Open the [report](https://github.com/ByEzel93/CrawlCraft/issues) and the pull request together.

Maintainers: pushing a tag such as `v0.1.0` runs [the release workflow](.github/workflows/release.yml), which builds the macOS and Windows files and puts them in a draft release to read and publish.

## Security

Please report a vulnerability privately, as [SECURITY.md](SECURITY.md) explains, not in a public issue.

## License

CrawlCraft is dual-licensed under the [MIT License](LICENSE-MIT) or the [Apache License, Version 2.0](LICENSE-APACHE), at your option (`SPDX-License-Identifier: MIT OR Apache-2.0`). Unless you explicitly state otherwise, any contribution you intentionally submit for inclusion in CrawlCraft, as defined in the Apache-2.0 licence, is dual licensed as above, without any additional terms or conditions.

The bundled Roboto fonts keep their own licence (Apache-2.0); see [NOTICE](NOTICE) and [ATTRIBUTION.md](ATTRIBUTION.md), which lists every asset and where it came from.

<sub>Screaming Frog and SEO Spider are trademarks of Screaming Frog Ltd. CrawlCraft is an independent, open-source project and is not affiliated with, sponsored by or endorsed by Screaming Frog Ltd.; the name is used only to say what CrawlCraft is an alternative to.</sub>
