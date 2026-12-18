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
[![Status: early alpha](https://img.shields.io/badge/status-early%20alpha-d69e2e)](https://github.com/ByEzel93/CrawlCraft/issues)

CrawlCraft crawls a website the way a search engine does and shows what needs fixing: broken links, redirects, duplicate titles, missing descriptions, indexing problems and more. It is a fast, native desktop app for macOS, Windows and Linux, with a command-line tool for everything that should run by itself.

</div>

| | |
|---|---|
| ![A crawl in progress: the Internal tab, and the Overview tree with its chart](docs/images/crawlcraft-crawl.png) | ![The Crawl Config dialog on its Spider › Crawl page](docs/images/crawlcraft-config.png) |

## Features

- **Crawl** a whole site, a list of URLs or an XML sitemap, at the speed you set and within its robots.txt rules.
- **Render JavaScript** in Chrome or Chromium, and compare the result with the raw HTML.
- **Find problems** with tabs and filters for every kind of check, and a list of issues ranked by priority.
- **Inspect any URL:** its links, images, resources, headers, search snippet, rendered page and source.
- **Extract your own data** with text, regex, CSS and XPath rules.
- **Export** CSV files, reports, XML sitemaps and Markdown.
- **Automate** with the command line, or let an AI assistant run crawls over MCP.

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
| L1 | `engine` | The crawl session (frontier, workers, robots.txt, rendering), analysis (duplicates, issues), CSV export and the command registry. |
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
