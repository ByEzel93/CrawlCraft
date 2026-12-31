# Attribution

Every asset in this repository, where it came from and its licence.

| Asset | Path | Source | Licence |
|---|---|---|---|
| App icon (engraved toad) | `assets/app-icon/` | Our own work: generated for the project's owner, then recropped and traced to vector by `assets/app-icon/source/trace_portrait.py` ([details](assets/app-icon/README.md)) | MIT OR Apache-2.0, as CrawlCraft |
| Disk image background | `packaging/macos/dmg/background*` | Our own work: drawn by `packaging/macos/dmg/make-background.swift` from the app icon and Roboto ([details](packaging/macos/dmg/README.md)) | MIT OR Apache-2.0, as CrawlCraft |
| Roboto Regular and Bold | `crates/ui-egui/assets/fonts/` | Google Fonts ([provenance](crates/ui-egui/assets/fonts/PROVENANCE.md)) | Apache-2.0 ([licence](crates/ui-egui/assets/fonts/LICENSE)) |
| README screenshots | `docs/images/*-light.png`, `docs/images/*-dark.png` | Our own: the app drawing itself (`crawlcraft --screenshot`), crawling rust-lang.org | MIT OR Apache-2.0, as CrawlCraft |
| Names of schema.org's types and properties | `crates/core/data/schema-org.txt` | Extracted by `crates/core/data/make-schema-org.sh` from release 30.1 in the [schema.org repository](https://github.com/schemaorg/schemaorg) (`data/releases/30.1/schemaorg-all-https.nt`); only names and which type is under which are kept | Apache-2.0 ([licence](https://github.com/schemaorg/schemaorg/blob/main/LICENSE)) |
| Rich result requirements | `crates/core/data/rich-results.txt` | Written by us from the facts (property names, allowed values) in Google's [structured data documentation](https://developers.google.com/search/docs/appearance/structured-data/search-gallery), read 2026-12-19; no text copied | Our own work; the documentation is CC BY 4.0 |
| List of downloadable languages | `crates/engine/data/language-packs.json` | `index.json` of release [`language-packs-2`](https://github.com/storytold/craft-i18n/releases/tag/language-packs-2) of craft-i18n, unchanged (SHA-256 `b35c7aef…a74b`). The dictionaries it lists aren't part of CrawlCraft: each is downloaded by the person who wants it, with its licence texts | MIT OR Apache-2.0, as craft-i18n |
| English word list | built into the `craft-proof` dependency (`crates/proof/data/` in [craft-libs](https://github.com/storytold/craft-libs)) | Moby Hyphenator II by Grady Ward, with craft-libs' own supplement | Public domain; the supplement MIT OR Apache-2.0 |
| Public suffix list | built into the `psl` dependency | Mozilla's [Public Suffix List](https://publicsuffix.org), as compiled by [psl](https://github.com/addr-rs/psl) | The list MPL-2.0 ([source](https://publicsuffix.org/list/public_suffix_list.dat)); `psl` MIT OR Apache-2.0 |
| Stop words of 58 languages | built into the `stop-words` dependency | [Stopwords ISO](https://github.com/stopwords-iso/stopwords-iso), as compiled by [stop-words](https://github.com/cmccomb/rust-stop-words) | The lists MIT; `stop-words` MIT OR Apache-2.0 |
| README banner | `docs/images/banner.png` | Our own work: drawn by `docs/images/source/make-banner.sh` from the app icon and Roboto | MIT OR Apache-2.0, as CrawlCraft |
| README icons | `docs/images/icons/` | Our own work, drawn by hand as SVG | MIT OR Apache-2.0, as CrawlCraft |
| README download buttons | `docs/images/download/` | Our own work, drawn by hand as SVG. The apple and the four panes stand for the Apple and Microsoft Windows marks, which belong to their owners and are shown only to say which system a file is for; the penguin is our own drawing | MIT OR Apache-2.0, as CrawlCraft (the marks themselves are not licensed) |
| Signs of the file types in the graphs | `crates/ui-egui/src/type_marks.rs` | Our own work, drawn in code. The shields with 5 and 3 and the square with JS stand for the HTML5, CSS3 and JavaScript logos (the HTML5 logo is by the [W3C](https://www.w3.org/html/logo/), CC BY 3.0) and are shown only to say which type a file is | MIT OR Apache-2.0, as CrawlCraft (the logos they stand for keep their owners' terms) |
| Libraries the Linux AppImage carries (libxkbcommon, libxkbcommon-x11, libxcb-xkb, libXcursor, libXrender, libXfixes, libXi, libXext) | not in the repository: `scripts/linux-package.sh` puts them in the AppImage | The first two built by `scripts/build-xkbcommon.sh` from [libxkbcommon](https://github.com/xkbcommon/libxkbcommon) 1.9.2, the others from [AlmaLinux 8](https://almalinux.org)'s packages | MIT and similar ([texts](packaging/linux/appimage-libraries.txt)) |

Dependencies keep their own licences; `deny.toml` lists the ones the project accepts, and
`cargo deny-check` checks the tree against it.
