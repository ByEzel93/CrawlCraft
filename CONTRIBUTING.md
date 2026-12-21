# Contributing to CrawlCraft

Thank you for helping. Before you start:

1. Read [AGENTS.md](AGENTS.md); it is for people as much as for agents. The rules on other
   products' work, the licence policy and the checks are short and not negotiable.
2. Look through the [issues](https://github.com/ByEzel93/CrawlCraft/issues) and pull requests
   for the same work, and say in the issue that you're taking it.
3. One pull request per issue, and nothing the fix doesn't need.

## Checks

Run these before you open a pull request; CI runs them too, on macOS, Windows and Linux:

```sh
cargo fmt-check
cargo lint
cargo test
cargo deny-check   # after `cargo install cargo-deny`
```

## What goes where

- [DESIGN.md](DESIGN.md): the layout's measurements.
- [MECHANICS.md](MECHANICS.md) and `mechanics.json`: the crawl rules and every value taken from the
  program CrawlCraft models, with where it came from, or "estimated".
- User-facing text goes through `tr()`, with English as the key. Turkish is in
  `crates/ui-egui/assets/i18n/tr.tsv`.
- New assets need their provenance in [ATTRIBUTION.md](ATTRIBUTION.md), in the same change.

## Building the app and releasing

- On macOS, `scripts/macos-bundle.sh release` wraps the built binary in
  `target/release/CrawlCraft.app`, so the Dock shows the app's name and icon.
- `crawlcraft --screenshot shot.png` draws the app without taking focus and saves the window as a
  picture; it works with `--url`, `--crawl`, `--tab` and `--config-page`.
- Maintainers: pushing a tag such as `v0.1.0` runs `.github/workflows/release.yml`, which builds
  every file and puts them in a draft release to read. Publish it with
  `scripts/publish-release.sh v0.1.0`, which signs it first: the app installs no update without that
  signature. `scripts/release-key.sh` makes the signing key, once; it stays with the owner.

## Licence

By contributing, you agree that your contribution is dual-licensed under MIT or Apache-2.0, as
CrawlCraft is (see [README.md](README.md#license)).
