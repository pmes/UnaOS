# FINDERTHUMBS — the design (SR1498-SR1500), as passed

Sent by striaexport; MEASURE: PASS with one part held back (below). A fresh executor builds from this file. Evidence
beside it: probe.txt (the measurements), finderprobe.rs.txt (the throwaway probe), mock/ (two mock frames from real
decoded JPEGs).

## MEASURED

- **No Finder UI in handlers/matrix.** finder.rs is a bus service (list / open / delete verbs) over matrix_core, which
  is no_std listing only (one level, links flagged, sandbox, breadcrumbs; no layout).
- **The host browser is the Matrix pane of quartzite's GTK sidebar**
  (libs/quartzite/src/platforms/gtk/workspace/sidebar.rs:410-590):
  - one GTK `ListView` of monospace text rows, indented 20 px per depth (a tree), about 27 px a row (5 + label + 5
    margins);
  - NO glyph, NO grid view, NO columns view, NO hover;
  - activate toggles a node; back, up and forward buttons;
  - rows are GTK-recycled: bind and unbind tell exactly which rows are on screen.
  - The row layout is GTK code in quartzite, not a core. UNA.ELF's tree pane is the other face (kernel, over
    matrix_core).
- **Process.** Lumen and Una link the matrix crate and run `matrix::ignite` in-process, so the sidebar and Matrix's
  thumbnail worker share ONE process: a thumbnail for the browser never crosses the bus (AMBERTHUMBS C8 holds).
- **The usage model as the card's source** (UsageView::of_folder) on a 5,000-photo folder: 13.7 ms, but only 66
  nodes. The usage budget keeps the largest children and folds the rest into "Everything else", so a hovered browser
  row usually has NO node: the card must be built from that one file's own facts.
- **Scroll probe** (release): 5,000 rows of 1600x1200 JPEGs, a 30-row window moving 10 rows a frame at 60 fps
  through `Thumbs`.
  - The face's longest frame of asks: 108 µs. It never stutters.
  - Worker: 1,472 thumbnails made (about 5.4 ms each, thanks to DCT-scale), 497 stopped as stale, max_running 1.
  - No picture showed WHILE scrolling; the bottom 30 filled 177 ms after it stopped. That is 1,472 runs of mostly
    wasted work.
- **Mock frames from real decoded JPEGs.**
  - The list at 27 px rows with a 24x18 picture: small, but each photo is recognisable by its colours and shape,
    enough to tell photos apart at a glance (as macOS Finder's list does).
  - The grid at 112 px cells with a 96x72 picture: reads well.

## ALIGN (decided)

- **The rule in a no_std core: `usage_core::browse`** (usage_core is already the Finder's by-size view, R140, over
  matrix_core + type_core). It holds:
  - what a row or cell shows: a picture for picture and film kinds via card::kind_of, a kind glyph otherwise;
  - the row and cell geometry: list picture 24x18 at the name's start; grid 112 px cells, 96x72 pictures, the name
    under;
  - the asks for the visible items, nearest the viewport's centre first;
  - the hover/focus dwell.

  GTK only draws widgets; the UNA tree pane links the same rule later (owed, no kernel line).
- **ONE card.**
  - `face.rs paint_card` moves into card.rs as `card::paint(content, layout, answer, text) -> RGBA` (the card alone).
    The usage face composites it, and the browser shows it in a GTK Popover as a Picture.
  - card.rs `content()`'s file branch becomes `card::file_lines(...)`, called by both `content()` and a new
    `card::content_of_entry(u, facts, path)`. That builds a browser row's card from ONE lstat (Held::facts) plus the
    folder's total from the usage model, which is built once per folder visit on the worker, not on the face thread.
  - The usage screen's frames must not move by a pixel: SR1498 records digests of today's hover_frames and usage
    frames BEFORE the move and pins them.
- **ONE cache, ONE worker per process.**
  - `Thumbs` splits into a process-wide `ThumbService` (one worker, one Watchdog, one memory-only cache, absolute
    paths; OnceLock in the matrix crate) and per-screen `ThumbClient`s, each with its own `pass` and wanted set. The
    worker serves the union, and a client's pass drops only its own stale asks.
  - UsageView and the browser each hold a client.
  - Every rule is unchanged: budgets, caps, `open_regular` (links and special files never opened, glyph plus card
    words), visible-only privacy.

## DESIGN (decided)

- **Grid.** The sidebar gains a list/grid toggle. The grid is a GTK GridView over the same store, with pictures in
  visible picture and film cells and the kind glyph for every other kind. (HELD BACK: see the verdict below.)
- **List.** A 24x18 picture at row height for pictures and films (the mock reads); a kind glyph for every other
  kind. The hover card carries the 160x120 picture.
- **Hover.** Resting on any row or cell for the card's dwell (500 ms) shows the SAME card, in a Popover beside the
  row, the same size before and after its picture arrives. Keyboard: the focused row shows the card after the same
  dwell; Escape closes it. No new key, so nothing clashes with type-to-find.
- **Scrolling** (the probe's lesson):
  - (a) the browser asks only once the viewport has rested 80 ms, so a fling shows glyphs and makes nothing;
  - (b) the worker takes the NEWEST wanted ask first (LIFO), so what just came into view fills first;
  - (c) a pass drops whatever scrolled away and stops the running job by its flag (as today);
  - (d) at most 64 asks per client.

  The face's ask stays in microseconds (measured 108 µs).
- **Untouched:** selection, activate, rename, drag and the nav buttons.

## PROOF / TESTS

- usage_core browse: asks equal the visible qualifying items (privacy: never the folder); the geometry; the dwell;
  glyph or picture per kind.
- card: `card::paint` byte-identical (the pre-move digests of the usage frames); content_of_entry equal to content()
  for a file that has a node; link and special-file words.
- matrix ThumbService:
  - two clients never cancel each other;
  - LIFO order;
  - a scroll simulation over a 5,000-photo synthetic folder (written in a test dir with the SR1489 JPEG writer):
    longest ask under 2 ms, stale dropped, at most one running, the bottom filled after a stop;
  - the existing budgets and never-open tests unchanged.
- Go-reds: card paint moved by a pixel; a client cancelling another's ask; asks beyond the viewport; settle removed;
  FIFO order.
- Frames: list and grid at two sizes, mid-load and loaded; the card over a row; a folder with a link and a special
  file; the 5,000-item folder scrolled; each with a words file; for-peter.md.
  - RISK: GTK frames need a display. If this seat cannot run GTK headless (not tried), the frames come from a
    painter in usage_core::browse (the same rule drawn as pixels, the one the UNA pane will use), and the GTK widget
    frames are owed to the bench.

## COMMIT SPLIT

- SR1498 usage_core: pre-move frame digests, card::paint and card::file_lines moved, content_of_entry, the browse
  module, tests.
- SR1499 matrix: ThumbService and clients, LIFO, the per-client cap, the scroll tests.
- SR1500 quartzite sidebar: row pictures and glyphs, the grid toggle, the hover/focus card popover; frames,
  for-peter, ledger rows; suites once: usage_core, matrix, thumb_core, quartzite, lumen check.

## FILES TOUCHED

- unaos/libs/fs/usage_core/src/{card.rs, face.rs, browse.rs (new)} + tests;
- handlers/matrix/src/{thumbs.rs, usage.rs} + tests;
- libs/quartzite/src/platforms/gtk/workspace/sidebar.rs (+ a sibling browse widget file if the cap needs it),
  libs/quartzite/src/widgets/model.rs (MatrixNodeObject gains its path's kind);
- docs/dev/LEDGER.md; evidence.

## THE VERDICT: HELD BACK (verbatim)

HELD BACK: the list/grid TOGGLE in the sidebar. A grid view in a narrow sidebar pane is a decision about what the
glass looks like, which is Peter's (LAWS section 8); I am asking him with your two mocks. So SR1500 is: row pictures
and kind glyphs in the existing list, and the card popover; `usage_core::browse` still carries the grid geometry and
its tests (so the rule is ready), but no GTK grid widget and no toggle until he answers.

## THE CONDITIONS (verbatim)

Other conditions for whoever builds:

(1) GTK cannot be assumed to run headless on this seat: the frames come from a painter in usage_core::browse (the
same rule as pixels); the GTK widget change is compiled and unit-tested as far as it can be without a display, and
its on-glass check is owed to the bench by name with a three-line note;

(2) quartzite has a macOS face too: say by reading what its sidebar is and name QUARTZITE-MAC-BROWSER-THUMBS owed
with the exact place; do not edit macOS code blind;

(3) the kind glyphs are drawn from one table in the core (which kinds, which glyph), not chosen in GTK;

(4) the 80 ms settle and 500 ms dwell are the host's clocks feeding the core's rule (no clock in usage_core), named
constants;

(5) two clients never starve each other: the union is served newest-first across clients with a stated fairness (a
busy browser must not freeze the usage map's pictures): test.
