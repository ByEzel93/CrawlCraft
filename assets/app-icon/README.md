# CrawlCraft app icon

**Creature:** an engraved toad in the Crafting Apps owl-template framing: a close head-and-shoulders
portrait, the head filling the tile with the eye at about a third of the height, the mouth open
toward the right, the body running off the left and bottom edges.

## Palette

Exactly three colours:

| Colour | Hex | Used for |
|---|---|---|
| Ink | `#0b0b0c` | line work and hatching |
| Paper | `#efe9dc` | the figure |
| CrawlCraft green (app colour) | `#59ad1e` | the full-bleed field |

## Geometry

A rounded square tile, corner radius 112 on a 512 grid (224 at 1024), no border.

## Provenance

Generated for the owner with Google Gemini (`source/crawlcraft-generated.jpeg`, the untouched
output), then redrawn by `source/trace_portrait.py`: recropped to the portrait framing
(`python3 trace_portrait.py crawlcraft-generated.png 285 25 610 crawlcraft.svg`, after converting
the JPEG to PNG), the frog kept and the sound-wave marks dropped, and the figure and its line work
traced to vector paths in the three palette colours. Placed in Figma (file "Untitled", page
"CrawlCraft — App Icon", frame "CrawlCraft icon (512)").

## Files

- `crawlcraft.svg`: vector master.
- `crawlcraft-1024.png`: render of the master.
- `macos/crawlcraft-mac-1024.png`, `macos/crawlcraft-mac-512.png`: the tile padded onto Apple's
  icon grid (824/1024, centred), so the Dock shows it at the same size as other apps; the 512 one
  is the macOS window/Dock icon.
- `crawlcraft.icns`: macOS icon (16–1024), from the padded render.
- `crawlcraft.ico`: the icon of the Windows program (`apps/crawlcraft/build.rs`), the 16–256 renders in one file.
- `hicolor/<size>/apps/crawlcraft.png` (16–512): Linux sizes; the 256 px one is the window icon on
  Windows and Linux (`apps/crawlcraft/src/main.rs`).
- `source/`: the generated original, the tracing script and the PNG reader it uses.
