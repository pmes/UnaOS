# l3-justify2 design (answers l3-justifymeasure/measure.md, MEASURE: FAIL on 2d60b2de2)

Base: exec-l3-justify 2d60b2de2. Handler: Aether (Web), ring-3 face `unaos/crates/user-aether`, seam `shared-core`
(layout_core places, user-aether paints). No edit to layout_core, handlers/aether, kernel, quartzite, bandy, una-abi.

## What I measured (read, this turn)

- layout_core inline.rs:1149-1217 `justify_line`: one text node's line chunk is split into word pieces (the space
  stays on the preceding word), then every piece after the k-th gap moves by k*per (`acc += per` after a gap piece).
  inline.rs:534 emits each piece as `Frag::Text { x: (dx+x).round(), width: w }` with w the piece's NATURAL width.
  So for two consecutive pieces of the same node on one line, `next.x - (x + width)` is exactly the stretch the gap
  piece received, plus <= 0.5 px of rounding. Under inter-character (SR1156, `justify_clusters`) the pieces are
  grapheme clusters of one node and the same holds. Box frags (inline.rs:500-519) run open..close in shifted
  coordinates, so an inline box's BACKGROUND already covers the stretch; only the text-run decorations do not.
- user-aether paint.rs:181-188 `text`: the underline fills `fl(x)..fl(x+w)` with w = the fragment's natural width
  -> a hole of `stretch` px at every stretched gap of an underlined justified line.
- paint.rs:401-411: a mark fills `x0..x1` with x1 = caret(m.e) measured inside the one fragment -> a selection or
  find match running over "word<space>|word" leaves the same hole between the two fragments.
- Chromium: justification expansion is added to the advance of the space (inter-word) or of each character
  (inter-character) in the shaped run; the text fragment's decoration and its selection rect span the expanded
  advances, so both are continuous across the gap. A trailing space that hangs at a line end is not expanded.
- Host painter, handlers/aether render/mod.rs:1046-1067 `draw_glyph_run`: decorations span
  `origin_x .. origin_x + w` with w = `draw_shaped`'s natural pen advance (draw_decorations :674); the selection
  highlight :3820-3824 ends at `caret_x(.., fs.end)` inside the fragment. SAME two holes. NOT fixed here:
  owed as AETHER-JUSTIFY-DECO-HOST.
- Host probe (scratch probe/, font_core + the staged DejaVuSans.ttf, 16 px, line 1 "aa bbbb cc dddd ee ffff"):
  inter-letter blank columns <= 2; inter-word blank columns >= 5 unjustified, >= 8 justified; rightmost ink column
  200 justified (box right edge 200), 185 unjustified.

## Item 2: the gate becomes a paint gate

`justify_witness` (user-aether main.rs tail) opens ONE page (240x160) with three 200px/16px justified paragraphs of
the parent's text: `#j` plain, `#u` wrapped in `<u>`, `#f` plain with a find mark. It lays out once, then paints the
tree with the calls `lay` and the main loop make: `paint::inks`, `paint::canvas_bg`, `paint::Canvas::new`,
`paint::paint` (scroll 0), the find marks through the real road: `layout_core::hit::text_boxes`, `ui::Flat::build`,
`Flat::find("bbbb cc")`, `Flat::marks(.., MarkKind::Find, ..)`. Line bands come from `text_boxes` (document coords =
canvas coords at scroll 0). New wire line, every failing clause named (comma list), so one mutation can show
several branches red:
`:: AETHER: justify-paint -> PASS|FAIL [reason=a,b] runs=<got>/<want> ink_r=<col> box_r=<col> ul_holes=<n>
ul=<x0>..<x1> find_holes=<n> find=<x0>..<x1> ::`
- runs: line 1 of `#j`, a column is ink when any pixel of the line band differs from the canvas bg; ink runs are
  split by >= 4 blank columns (probe: letters <= 2, words >= 5); want = line 1's word fragments. FAIL `runs`.
- ink_r: the rightmost ink column of that band must be in [box_r - 3, box_r + 1] (glyph rsb <= 1.5 px, x snap
  0.5, floor 1). FAIL `ragged-ink` (unjustified it is 185 against 200).
- ul: in `#u` line 1's band the row with the most ink columns is the underline row; between its first and last ink
  column no column may be bg. FAIL `ul-hole`.
- find: the first row of `#f` line 1's band (the mark fill's top row, above every glyph); between the first and last
  column holding `theme::cur().find_bg` no column may be anything else, and the run must reach from the "bbbb"
  fragment's x to the "cc" fragment's x. FAIL `find-hole`; no match or no mark: FAIL `no-find`. No ifc: `no-ifc`.
The parent's layout line stays as the second clause, re-pointed at `#j` of the same page; its reasons also become a
comma list. Its doc comment is corrected: what the code enforces is right edge within 0.51 px of the box, word k at
an integral x within 0.51 px of natural_k + k*share, line 2 at 0 with every gap <= 0.05; spread is PRINTED, not
checked, and those bounds imply spread < 2.04 px (two snapped ends, each within 0.51 + 0.51).
Spec: REQUIRE the new PASS line (runs=6/6 shape), FORBID `:: AETHER: justify-paint -> FAIL`.

## Item 3: the painter fix (one mechanism, user-aether paint.rs only)

Choice: "the fragment knows the width it occupies up to the next fragment on its line", computed in paint.rs from
what the code already has: `il.frags` order, the fragment's node and baseline. In the `Frag::Text` arm:
`span = next.x - x` when `il.frags[fi+1]` is a `Frag::Text` of the SAME node on the SAME baseline with
`next.x > x + width`, else `width`. `text()` takes `span` for the underline; a mark whose end is the fragment's end
(`m.e == s.len()`) fills to `x + span`. No second text path, no layout_core field, no measuring: the stretch is read
from the placement layout_core already made. Same-node only, because between two nodes an Open's margin-left also
sits in the gap (inline.rs:607-609) and cannot be told apart from the stretch without layout_core carrying it:
the cross-node gap (`<u>aa <b>bb</b></u>` justified) stays a hole, owed as AETHER-JUSTIFY-DECO-XNODE (needs a
layout_core field: the seat's word). Per-line-span painting was rejected: the painter has no per-line decoration
owner (decoration is per text node's Ink) and it would be a second walk.

## Item 4: go-red plan (each a complete 600 s capture, mutation reverted)

R1 green. R2 painter fix reverted (span = width) -> ul-hole,find-hole. R3 justify_line always returns (parent's)
-> layout no-stretch + paint ragged-ink. R4 paint skips the glyphs of frag 1 -> runs. Then, as time allows: R5
justify_line puts all free on the first gap + justify_last keeps 3 -> off-rule,last-line; R6 per = free/(n+1) ->
ragged; R7 witness id mutated -> no-ifc (both lines); R8 `#j` width 400px -> lines. no-find last.

## Item 5: evidence

docs/dev/evidence/wave36-local/l3-justify2/: per run the `⚡ kernel features:` line of its test log, the sidecar,
the serial window (gate lines +-5 and the completion line), the mbench rows for the justify lines.
