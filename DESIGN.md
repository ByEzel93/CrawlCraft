# Main window layout

Measured on 2026-12-16 from one screenshot of the original's empty main window (macOS, 2× display, window
1470×846 pt, light theme). Only sizes, positions and colours were taken; no image, icon or text was copied.
Coordinates are points from the top-left of the window's content area (below the title bar).

## Vertical bands

| Band | y | Height | Fill |
| --- | --- | --- | --- |
| Top bar | 0 | 42 | #474747 |
| Line | 42 | 1 | #c8c8c8 |
| Gap | 43 | 2 | #ececec |
| Tab strip (tabs 20.5 high) | 45 | 20.5 | tabs #d4d4d4, selected #82b544 |
| Line | 65.5 | 1 | #c8c8c8 |
| Filter bar (controls 22 high, from y 72.5) | 66.5 | 34.5 | #ececec |
| Table header | 102 | 19 + 1 line | #ececec, line #c8c8c8 |
| Table body | 122 | to the status line | #ffffff, "No data" centred |
| Table status line | — | 17 | #ffffff, text right-aligned |
| Lower pane toolbar | 473.5 | 42 | #ececec |
| Lower header / body / status | — | 19 / … / 17 | as the main table |
| Lower tab strip (tabs hang down) | — | 1 + 20.5 + 2 + 1 | as above |
| Status bar | bottom | 24 | #f2f2f2 |

The focused table has a 1 pt #82b544 border. Splitter between the left area and the right pane: 7 pt of
#ececec; right pane 612 pt wide (`theme.rs` RIGHT_PANE; the original's is 615, see MECHANICS.md), lower pane 318 pt high (`LOWER_PANE`; the original's is 315).

In a narrow window (the smallest is 960 pt wide) the main table keeps 460 pt, which the right pane gives up; the
original's right pane keeps its width. Export in the filter bar is only its sign then, and the lists get shorter. In the
header the progress box, which the original never narrows (270 pt), takes the place of the product name.

## Top bar (controls 32 pt high, y 5–37)

| Control | x | Width | Look |
| --- | --- | --- | --- |
| Product mark | 10 | ~150 | our own mark |
| Address field | 231.5 | 456.5 | #6a6a6a, square; globe glyph, prompt #cccccc 15 pt, clear "×" and history "▾" at the right |
| Crawl scope drop-down | 692 | 196.5 | #292929, square; tree glyph, white 15 pt label, "▾" |
| Start | 893 | 75 | #82b544, radius 3; play triangle + white label |
| Clear | 978.5 | 88 | #3b3b3b, radius 3; eraser glyph + grey label when disabled |
| Progress box | 1077 | 269.5 | #292929, radius 3; 11 pt centred label |
| Product name | right | — | white 15 pt, first word in the accent |

## Tabs

Bold 13 pt, #333333 (white when selected); 6.5 pt padding each side, 2.5 pt between tabs, first tab at x 6.5;
top corners rounded 3 pt (bottom corners in the lower strip). Overflow button at the end of each strip: 17.5×15 pt,
#e7e7e7, 1 pt #b4b4b4 border, radius 3, black "▾".

## Filter bar

Filter drop-down x 8.5, 142.5 wide (funnel glyph, label, "▾"; #e7e7e7, border #c5c5c5, radius 3), separator,
two view buttons 31.5 pt each (list selected #82b544, tree), separator, Export 94.5 pt (upload glyph; grey when
disabled), search field from x 361.5 to 7 pt from the pane edge (white, border #c8c8c8, radius 4, ring glyph,
prompt #7a7a7a, settings glyph at the right).

## Table

Header 19 pt, 13 pt regular text, 1 pt #c8c8c8 column lines. A 29 pt row-number column comes first; a 15 pt
column with a "+" (column chooser) ends the header. The sorted column has an arrow; under the pointer the others show
a fainter one, except in tables that keep an order of their own (ours).

Segments are tags in their own colours: 16 pt high, small text in black or white, whichever reads better. The first is
cut to fit, and "+2" counts those without room (ours).

## Right pane

Search field (277 pt) with back/forward buttons, then the tree: header 19 pt with "URLs" (105 pt) and "% of
Total" (106 pt) columns and a 15 pt scrollbar column; rows 24 pt, #f9f9f9, 1 pt #dbdbdb separators; black
disclosure triangles; percentages without decimals when whole ("0%"). A 20 pt #ececec gap, then the chart area
(#f3f3f3) with a grey bar-chart glyph and a 20 pt prompt.

## Text

Roboto throughout: regular 13 pt for body, headers and the status bar; bold 13 pt for tabs; 20 pt #bdbdbd for
empty-view messages; 15 pt in the top bar.

## List mode bar

In list mode the address field and scope drop-down give way to Upload (93 pt, #292929, cloud glyph, label and a
drop-down triangle) at x 431.5 and Export (102 pt, #3b3b3b while disabled, up-arrow glyph) 10.5 pt after it. Start
follows 36 pt later and is 95.5 pt wide; Clear, the progress box and the product name are as in spider mode. The
status bar reads "List Mode: Idle".

## Compare mode bar

From the address field's place: "Current:" (14 pt) and a 210 pt button, 20 pt, "Previous:" and its button, 20 pt, the
green Compare button, the exchange button (36 pt), 20 pt and the settings button. A button reads "Select Crawl", or
when the picked crawl was saved with its name under it. The overview's columns are 70 pt (URLs and the four kinds) and
86 pt (Change, Change %) after names of at least 270 pt; it scrolls sideways when they don't fit. Its heading is 34 pt.

The lower tabs start their toolbar with a 92 pt list for the crawl; "Showing:" stands at the left under the table, as it
does in the main one. Compare splits the tab in two halves with the current crawl on the left. URL Details' columns are
260, 450 and 450 pt.

## Keywords mode

Ours. In the top bar, from the address field's place: the site (up to 300 pt, opens the Search Console settings), the days
(165 pt) and the green Get Keywords, which is Stop while it asks. The lists are buttons with their counts in the filter bar,
with the limits, Export and the search field after them; a line under the bar says what the chosen list is for. The lower pane
has the pages of the picked keywords. There is no right pane, and the status bar has only the mode and the last message.

## Dialogs

Ours, not measured: the main window follows the original, its dialogs have a look of their own (#512). They are built from
the parts in `pages_dialog.rs`, `row_list.rs` and `tick_rows.rs`; the sizes are in `theme.rs`.

- A dialog with pages has a list of them at the left (search, an icon for a top-level page, a dot when a page differs from the
  defaults, a red "!" when it has something to fix) and a footer with the errors, Cancel and the main button in the accent.
- A page starts with its title and a line on what it is for. Under it are white cards of up to 760 pt, each with a title
  above it when there is more than one. What a card is about stands under its title, not in the card.
- A card holds rows: the name and a line of help at the left, the control at the right in 280 pt (`FIELD`), so that the edges
  of fields and drop-downs line up. Numbers are 90 pt. A thin line lies between two rows. Accounts have their fields
  next to the names instead.
- On and off is a switch. One of several is a drop-down, or radio buttons when each needs explaining. A setting that means
  nothing without another one isn't shown until that one is on.
- Things with a name and several settings (searches, extractors, prompts, presets) are a list with an editor under it.
  Things of one line (rules, headers, logins) are edited in the list itself. Copy, order and remove are icons without a box.
- Things to tick in groups are a row for each group, with how many are chosen; it opens to two columns.
- An empty list says so in the middle of the page with an icon, over its main button.
- A note is a tinted strip as wide as the cards, for what a person has to know; it isn't for repeating the help.
