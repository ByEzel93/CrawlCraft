<div align="center">

<img src="docs/images/banner.png" alt="CrawlCraft: the open-source website crawler and SEO audit tool, written from scratch in Rust. An engraved toad swallows web addresses marked 200, 301, 404 and noindex.">

<br>

[![Latest release](https://img.shields.io/github/v/release/ByEzel93/CrawlCraft?include_prereleases&sort=semver)](https://github.com/ByEzel93/CrawlCraft/releases)
[![CI](https://github.com/ByEzel93/CrawlCraft/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/ByEzel93/CrawlCraft/actions/workflows/ci.yml)
[![Release build](https://github.com/ByEzel93/CrawlCraft/actions/workflows/release.yml/badge.svg)](https://github.com/ByEzel93/CrawlCraft/actions/workflows/release.yml)
[![Rust 1.95+](https://img.shields.io/badge/rust-1.95%2B-orange?logo=rust)](https://www.rust-lang.org)
[![Platforms: macOS, Windows and Linux](https://img.shields.io/badge/platforms-macOS%20%7C%20Windows%20%7C%20Linux-lightgrey)](#download)
[![Licence: MIT OR Apache-2.0](https://img.shields.io/badge/licence-MIT%20OR%20Apache--2.0-blue)](#license)
[![Status: early alpha](https://img.shields.io/badge/status-early%20alpha-d69e2e)](https://github.com/ByEzel93/CrawlCraft/issues)

### [Download for macOS, Windows and Linux](https://github.com/ByEzel93/CrawlCraft/releases/latest)

CrawlCraft crawls a website the way a search engine does and shows what needs fixing: broken links, redirects, duplicate titles, missing descriptions, indexing problems and more. It is a fast, native desktop app for macOS, Windows and Linux, with a command-line tool for everything that should run by itself.

<picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/issues-dark.png"><img src="docs/images/issues-light.png" alt="CrawlCraft after a crawl: the list of URLs on the left, and the issues it found, ranked by priority, on the right"></picture>

</div>

## Features

<table>
<tr>
<td width="25%" valign="top"><img src="docs/images/icons/crawl.svg" width="48" alt=""><br><br><b>Crawl anything</b><br>A whole site, a list of URLs or an XML sitemap, at the speed you set and within robots.txt.</td>
<td width="25%" valign="top"><img src="docs/images/icons/issues.svg" width="48" alt=""><br><br><b>Find what’s broken</b><br>Broken links, redirects, duplicates and missing tags, ranked by priority.</td>
<td width="25%" valign="top"><img src="docs/images/icons/inspect.svg" width="48" alt=""><br><br><b>Inspect every URL</b><br>Its links, images, headers, search snippet, rendered page and source.</td>
<td width="25%" valign="top"><img src="docs/images/icons/render.svg" width="48" alt=""><br><br><b>Render JavaScript</b><br>Open pages in Chrome and compare the result with the raw HTML.</td>
</tr>
<tr>
<td width="25%" valign="top"><img src="docs/images/icons/extract.svg" width="48" alt=""><br><br><b>Extract your data</b><br>Search and extract with text, regex, CSS and XPath rules, or ask an AI model about each page.</td>
<td width="25%" valign="top"><img src="docs/images/icons/export.svg" width="48" alt=""><br><br><b>Export and report</b><br>CSV and Excel files, reports, XML sitemaps, Markdown and web archives.</td>
<td width="25%" valign="top"><img src="docs/images/icons/automate.svg" width="48" alt=""><br><br><b>Automate it</b><br>Schedule crawls, run them from the command line, or let an AI assistant crawl over MCP.</td>
<td width="25%" valign="top"><img src="docs/images/icons/private.svg" width="48" alt=""><br><br><b>Keep it private</b><br>It runs on your computer. Pages go to an AI or Google service only if you connect one.</td>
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

CrawlCraft is in early alpha. Features still being built are shown but disabled in the menus; the [issues](https://github.com/ByEzel93/CrawlCraft/issues) track them.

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

CrawlCraft checks for new releases when it starts and can install them (with a `.deb`, `.rpm` or `.tar.gz`, it downloads the file for you); every download is checked against the release's checksums. Help › Auto Check for Updates turns this off.

JavaScript rendering needs an installed Chrome or Chromium; everything else works without it. The Linux builds need glibc 2.28 or later. CrawlCraft is developed on macOS, so the Windows and Linux builds have had less testing.

## Command line

```sh
crawlcraft-cli crawl https://example.com/ --output report
crawlcraft-cli crawl --list urls.txt --always-follow-redirects
crawlcraft-cli crawl https://example.com/ --config profile.json --javascript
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

The assistant can read and write files only inside the two folders you give it.

To let it work on the crawl you see, choose MCP › Start MCP Server and give the assistant `http://127.0.0.1:11435/mcp`.

## Build from source

```sh
git clone https://github.com/ByEzel93/CrawlCraft
cd CrawlCraft
cargo run --release -p crawlcraft
```

## Architecture

| Layer | Crate | Job |
|---|---|---|
| L0 | `core` | URLs, the HTML scanner, page records, tabs and filters with their thresholds, the crawl configuration and URL rules. No I/O. |
| L1 | `engine` | The crawl session (frontier, workers, robots.txt, rendering), analysis (duplicates, issues), the APIs, export and the command registry. |
| L1 | `mcp` | The tools an AI assistant uses over MCP, each a registered command or a read of the crawl. |
| L2 | `ui-egui` | The front end: theme tokens, translations (English is the key), panels. Panels dispatch command ids and never change the session directly. |
| Apps | `crawlcraft`, `crawlcraft-cli` | The desktop app (with the native macOS menu bar), and the headless crawler. |

The menus, the toolbar, the command line and MCP all run the same registered commands. CrawlCraft follows the conventions of the [Crafting Apps](https://github.com/storytold/photocraft#the-crafting-apps).

The code is our own, written from public web standards and from studying how the program it is an alternative to behaves, its installed files included; that program's code, assets and wording are not copied. [MECHANICS.md](MECHANICS.md) lists what was learned and where it came from.

Passwords are kept in memory only, and nothing about you is sent with a crawl except what you configure.

## The Craft family

CrawlCraft is an independent community project that follows the Craft family's conventions. It is not made by the ArtCraft team, so please report problems [here](https://github.com/ByEzel93/CrawlCraft/issues), not to them.

## Contributing

Bug reports and pull requests are welcome. Start with [CONTRIBUTING.md](CONTRIBUTING.md) and [AGENTS.md](AGENTS.md); [DESIGN.md](DESIGN.md) covers the layout and [MECHANICS.md](MECHANICS.md) the crawl rules.

## Security

Please report a vulnerability privately, as [SECURITY.md](SECURITY.md) explains, not in a public issue.

## License

CrawlCraft is dual-licensed under the [MIT License](LICENSE-MIT) or the [Apache License, Version 2.0](LICENSE-APACHE), at your option (`SPDX-License-Identifier: MIT OR Apache-2.0`). Unless you explicitly state otherwise, any contribution you intentionally submit for inclusion in CrawlCraft, as defined in the Apache-2.0 licence, is dual licensed as above, without any additional terms or conditions.

The bundled Roboto fonts keep their own licence (Apache-2.0); see [NOTICE](NOTICE) and [ATTRIBUTION.md](ATTRIBUTION.md), which lists every asset and where it came from.

<sub>Screaming Frog and SEO Spider are trademarks of Screaming Frog Ltd. CrawlCraft is an independent, open-source project and is not affiliated with, sponsored by or endorsed by Screaming Frog Ltd.; the name is used only to say what CrawlCraft is an alternative to.</sub>
