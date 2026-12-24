<div align="center">

<img src="docs/images/banner.png" alt="CrawlCraft: the open-source website crawler and SEO audit tool, written from scratch in Rust. An engraved toad swallows web addresses marked 200, 301, 404 and noindex.">

<br>

[![Latest release](https://img.shields.io/github/v/release/ByEzel93/CrawlCraft?sort=semver&label=release)](https://github.com/ByEzel93/CrawlCraft/releases/latest)
[![CI](https://github.com/ByEzel93/CrawlCraft/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/ByEzel93/CrawlCraft/actions/workflows/ci.yml)
[![Platforms: macOS, Windows and Linux](https://img.shields.io/badge/platforms-macOS%20%7C%20Windows%20%7C%20Linux-lightgrey)](#download)
[![Rust 1.95+](https://img.shields.io/badge/rust-1.95%2B-orange?logo=rust)](https://www.rust-lang.org)
[![Licence: MIT OR Apache-2.0](https://img.shields.io/badge/licence-MIT%20OR%20Apache--2.0-blue)](#license)

**[Download](https://github.com/ByEzel93/CrawlCraft/releases/latest)** · [Features](#features) · [Command line](#command-line-and-ai-assistants) · [Build from source](#build-from-source) · [Contributing](#contributing)

</div>

CrawlCraft crawls a website the way a search engine does and shows you what to fix: broken links, redirects, duplicate content, missing titles and descriptions, indexing problems and much more. It is a native desktop app for macOS, Windows and Linux, free and open source, with a command-line crawler for everything that should run by itself.

<picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/issues-dark.png"><img src="docs/images/issues-light.png" alt="CrawlCraft after a crawl: the list of URLs on the left, and the issues it found, ranked by priority, on the right"></picture>

## Why CrawlCraft

- **Native and fast.** Written in Rust from scratch. There is no runtime to install, and big crawls stay responsive.
- **Free, without limits.** No licence key and no cap on the number of URLs. The code is MIT or Apache-2.0.
- **Yours.** It runs on your computer and forgets passwords when it quits, unless you ask it to remember them, encrypted. Nothing is sent anywhere except to the sites you crawl and the services you connect.
- **Made to automate.** The menus, the command line, scheduled crawls and AI assistants all run the same commands, so anything you can click you can also script.

## Features

<table>
<tr>
<td width="25%" valign="top"><img src="docs/images/icons/crawl.svg" width="44" alt=""><br><b>Crawl anything</b><br>A whole site, a list of URLs or an XML sitemap, at the speed you set and within robots.txt.</td>
<td width="25%" valign="top"><img src="docs/images/icons/issues.svg" width="44" alt=""><br><b>Find what’s broken</b><br>Broken links, redirects, duplicates, missing tags, hreflang and accessibility problems, ranked by priority. Compare two crawls to see what changed.</td>
<td width="25%" valign="top"><img src="docs/images/icons/inspect.svg" width="44" alt=""><br><b>Inspect every URL</b><br>Its links, images, headers, structured data, search snippet and source.</td>
<td width="25%" valign="top"><img src="docs/images/icons/render.svg" width="44" alt=""><br><b>Render JavaScript</b><br>Open pages in Chrome and compare the result with the raw HTML.</td>
</tr>
<tr>
<td width="25%" valign="top"><img src="docs/images/icons/extract.svg" width="44" alt=""><br><b>Extract your data</b><br>Custom search and extraction with text, regex, CSS and XPath, picked on a live page if you like.</td>
<td width="25%" valign="top"><img src="docs/images/icons/ai.svg" width="44" alt=""><br><b>Ask AI about each page</b><br>Run your own prompts on pages, PDFs and images with OpenAI, Gemini, Anthropic or Ollama. Text prompts can also use a ChatGPT, Claude or Gemini plan instead of an API key (images not with Gemini’s).</td>
<td width="25%" valign="top"><img src="docs/images/icons/connect.svg" width="44" alt=""><br><b>Bring in your data</b><br>Google Analytics 4, Search Console, PageSpeed Insights and link metrics, next to every URL.</td>
<td width="25%" valign="top"><img src="docs/images/icons/visualise.svg" width="44" alt=""><br><b>See the structure</b><br>Crawl and directory trees, link diagrams in 3D, word clouds, and a map of your content grouped by meaning.</td>
</tr>
<tr>
<td width="25%" valign="top"><img src="docs/images/icons/export.svg" width="44" alt=""><br><b>Export and report</b><br>CSV, Excel and Google Sheets, ready-made reports, XML sitemaps, Markdown and web archives.</td>
<td width="25%" valign="top"><img src="docs/images/icons/schedule.svg" width="44" alt=""><br><b>Schedule crawls</b><br>Run crawls and exports by themselves, daily, weekly or monthly, with a history of every run.</td>
<td width="25%" valign="top"><img src="docs/images/icons/automate.svg" width="44" alt=""><br><b>Automate it</b><br>A command-line crawler, and an MCP server so an AI assistant can crawl for you.</td>
<td width="25%" valign="top"><img src="docs/images/icons/private.svg" width="44" alt=""><br><b>Keep it private</b><br>It runs on your computer. Pages go to an AI or Google service only if you connect one.</td>
</tr>
</table>

<table>
<tr>
<td width="50%"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/overview-dark.png"><img src="docs/images/overview-light.png" alt="The Overview: how many URLs each tab and filter holds, with a chart"></picture></td>
<td width="50%"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/config-dark.png"><img src="docs/images/config-light.png" alt="The Crawl Config dialog on its Spider › Crawl page"></picture></td>
</tr>
<tr>
<td align="center">The whole site at a glance</td>
<td align="center">Every crawl setting in one searchable place</td>
</tr>
</table>

## Download

<p align="center">
<a href="https://github.com/ByEzel93/CrawlCraft/releases/latest"><img src="docs/images/download/button-macos.svg" width="260" alt="Download for macOS: Apple silicon and Intel, .dmg"></a>
<a href="https://github.com/ByEzel93/CrawlCraft/releases/latest"><img src="docs/images/download/button-windows.svg" width="260" alt="Download for Windows: 64-bit, .zip"></a>
<a href="https://github.com/ByEzel93/CrawlCraft/releases/latest"><img src="docs/images/download/button-linux.svg" width="260" alt="Download for Linux: AppImage, .deb, .rpm or .tar.gz"></a>
</p>

<p align="center">Free, for Apple silicon and Intel Macs, 64-bit Windows and Linux on x86_64 or aarch64.</p>

<details>
<summary><b>Which file do I need?</b></summary>

<br>

`<ver>` in the file names is the version number. Each release also lists a checksum for every file in `SHA256SUMS.txt`.

| System | File | What's in it |
|---|---|---|
| **macOS** (Apple silicon and Intel) | `CrawlCraft-<ver>-macos-universal.dmg` | The app: open the disk image and drag CrawlCraft to Applications |
| | `crawlcraft-cli-<ver>-macos-universal.zip` | The command-line crawler |
| **Windows** (64-bit) | `CrawlCraft-<ver>-windows-x64.zip` | `crawlcraft.exe` (the app) and `crawlcraft-cli.exe`: unzip anywhere and run |
| **Linux**, any distribution (`x86_64` or `aarch64`) | `CrawlCraft-<ver>-linux-<arch>.AppImage` | Runs without installing: `chmod +x` it and open it |
| Debian, Ubuntu, Mint, Pop!_OS... | `CrawlCraft-<ver>-linux-<arch>.deb` | `sudo apt install ./CrawlCraft-<ver>-linux-<arch>.deb` |
| Fedora, RHEL and rebuilds, openSUSE... | `CrawlCraft-<ver>-linux-<arch>.rpm` | `sudo dnf install ./CrawlCraft-…rpm` (openSUSE: `sudo zypper install ./CrawlCraft-…rpm`) |
| Arch, Manjaro and others | `CrawlCraft-<ver>-linux-<arch>.tar.gz` | The AppImage, or `sudo tar -C /usr/local --strip-components=1 -xzf CrawlCraft-…tar.gz` |

</details>

<details>
<summary><b>Opening it the first time on macOS or Windows</b></summary>

<br>

The builds are not signed yet, so macOS and Windows ask before running them the first time.

- **macOS:** open CrawlCraft once and dismiss the warning, then choose **Open Anyway** in System Settings › Privacy & Security. Or, in Terminal: `xattr -dr com.apple.quarantine /Applications/CrawlCraft.app`.
- **Windows:** on the "Windows protected your PC" screen, choose **More info**, then **Run anyway**.

</details>

CrawlCraft checks for new versions when it starts and can install them; every download is checked against the release's signed `SHA256SUMS.txt`. Help › Auto Check for Updates turns this off.

JavaScript rendering needs an installed Chrome or Chromium; everything else works without it. The Linux builds need glibc 2.28 or later. CrawlCraft is developed on macOS, so the Windows and Linux builds have had less testing.

## Command line and AI assistants

```sh
crawlcraft-cli crawl https://example.com/ --output report
crawlcraft-cli crawl --list urls.txt --always-follow-redirects
crawlcraft-cli crawl https://example.com/ --config profile.json --javascript
crawlcraft-cli compare before.crawlcraft after.crawlcraft --detect all
```

`crawlcraft-cli crawl --help` lists every option. Scheduled crawls (File › Scheduling) run the same crawler without the window.

To let an AI assistant work on the crawl open in the window, choose MCP › Start MCP Server and give the assistant `http://127.0.0.1:11435/mcp`.

<details>
<summary><b>Letting an assistant start crawls of its own</b></summary>

<br>

Add this to the assistant's MCP settings (Settings › MCP Server writes it for you):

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

The assistant can read and write files only inside the two folders you give it.

</details>

## Build from source

You need [Rust](https://www.rust-lang.org/tools/install); the version the project uses is installed for you.

```sh
git clone https://github.com/ByEzel93/CrawlCraft
cd CrawlCraft
cargo run --release -p crawlcraft
```

<details>
<summary><b>How the code is laid out</b></summary>

<br>

| Layer | Crate | Job |
|---|---|---|
| L0 | `core` | URLs, the HTML scanner, page records, tabs and filters with their thresholds, the crawl configuration and URL rules. No I/O. |
| L1 | `engine` | The crawl session (frontier, workers, robots.txt, rendering), analysis (duplicates, issues), the APIs, export and the command registry. |
| L1 | `mcp` | The tools an AI assistant uses over MCP, each a registered command or a read of the crawl. |
| L2 | `ui-egui` | The front end: theme tokens, translations (English is the key), panels. Panels dispatch command ids and never change the session directly. |
| Apps | `crawlcraft`, `crawlcraft-cli` | The desktop app (with the native macOS menu bar), and the headless crawler. |

</details>

The code is our own, written from public web standards and from studying how the program it is an alternative to behaves, its installed files included. That program's code, assets and wording are not copied; [MECHANICS.md](MECHANICS.md) lists what was learned and where it came from. CrawlCraft follows the conventions of the [Crafting Apps](https://github.com/storytold/photocraft#the-crafting-apps), as an independent community project: please report problems [here](https://github.com/ByEzel93/CrawlCraft/issues), not to the ArtCraft team.

## Project status

CrawlCraft is in active development, and new versions come out often. A few features are still being built: they are shown in the menus but turned off, and each one has an [issue](https://github.com/ByEzel93/CrawlCraft/issues).

## Contributing

Bug reports, ideas and pull requests are welcome. Start with [CONTRIBUTING.md](CONTRIBUTING.md) and [AGENTS.md](AGENTS.md); [DESIGN.md](DESIGN.md) covers the layout and [MECHANICS.md](MECHANICS.md) the crawl rules. Please report a vulnerability privately, as [SECURITY.md](SECURITY.md) explains, not in a public issue.

## License

CrawlCraft is dual-licensed under the [MIT License](LICENSE-MIT) or the [Apache License, Version 2.0](LICENSE-APACHE), at your option (`SPDX-License-Identifier: MIT OR Apache-2.0`). Unless you explicitly state otherwise, any contribution you intentionally submit for inclusion in CrawlCraft, as defined in the Apache-2.0 licence, is dual licensed as above, without any additional terms or conditions.

The bundled Roboto fonts keep their own licence (Apache-2.0); see [NOTICE](NOTICE) and [ATTRIBUTION.md](ATTRIBUTION.md), which lists every asset and where it came from.

<sub>Screaming Frog and SEO Spider are trademarks of Screaming Frog Ltd. CrawlCraft is an independent, open-source project and is not affiliated with, sponsored by or endorsed by Screaming Frog Ltd.; the name is used only to say what CrawlCraft is an alternative to.</sub>
