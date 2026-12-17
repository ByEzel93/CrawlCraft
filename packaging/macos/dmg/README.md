# The macOS disk image's window

What a person sees when they open `CrawlCraft-<ver>-macos-universal.dmg`:
- on the left, the engraved toad on its green field;
- on the right, the two-tone name and a caption;
- the app and the Applications folder, with a crawl-path arrow between them;
- underneath, the hint to drag the app onto Applications to install it.

## Files

- `make-background.swift` draws the background. Run it from the repository root:
  `swift packaging/macos/dmg/make-background.swift`.
- It writes:
  - `background.png` (660x400);
  - `background@2x.png`;
  - `background.tiff`, which holds both and is the file the disk image uses.
- `settings.py` is the [dmgbuild](https://github.com/dmgbuild/dmgbuild) layout: the window size,
  the background, and where the two icons sit, which match the drawing. dmgbuild is MIT-licensed
  and is used only at build time; the release workflow installs it.

## Provenance

- The background is our own work: drawn by `make-background.swift`.
- It uses two inputs from this repository:
  - the app icon's master render, `assets/app-icon/crawlcraft-1024.png` (provenance in
    `assets/app-icon/README.md`);
  - the bundled Roboto fonts (Apache-2.0, `crates/ui-egui/assets/fonts`).
