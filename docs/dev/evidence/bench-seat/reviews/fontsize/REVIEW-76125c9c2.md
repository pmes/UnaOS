# Review: exec-fontsize, b1cf9f9ca..76125c9c2 (whole branch 48f9cd707..76125c9c2)

Independent reader, 2026-12-29. Everything here is BY READING. Nothing was built or run. Files were read by sha only.
Times are estimates: steps from the budget formulas, at the builder's figure of at most 2 ns a step (kernel software
float, on the build host). The rack's processor is older, so its times are longer.
Paths without a prefix are under `unaos/libs/text/font_core/src/`. Line numbers are at 76125c9c2.

## Verdict

**Yes, 76125c9c2 may be merged into the tree that boots on real hardware, as "bounded", not as "pays once".**

- The hangs of round 1 (F1 to F4) are closed. By reading, no single glyph, text or line can run without a bound.
- No kernel source changes, and I found no new panic in the kernel's road.
- What is left is no worse than what it replaces, except F16 and F18, which are new and small.

Conditions:
1. QUEUE, LEDGER and `trust.rs` stop saying a hostile font pays "once" until F12, F13 and F15 are cured.
2. F12 is cured next. It is a few lines in `ui.rs`, and it is the one repeating stall I found on the kernel's road.
3. The owner decides the `text.rs` line below.

## The one-line change in `video/text.rs`, for the owner

`unaos/crates/kernel/src/video/text.rs:497`, last line of `tt::with`. Now:

```rust
        g.as_mut().map(f)
```

Proposed (not compiled):

```rust
        g.as_mut().filter(|t| t.eng.slots().iter().enumerate().any(|(i, s)| t.eng.trusted(i) && !s.bold && matches!(s.role, Role::Sans | Role::Fallback) && s.font.glyph_index('a') != 0)).map(f)
```

When no trusted regular sans or fallback face can draw Latin, `with` answers `None`, and the drawing and measuring
callers take the bitmap road they already have. `Role` is already imported there (:407).

- It differs from the line in QUEUE (`chain_names(&st).is_empty()`) because of F19: script faces keep the chain
  non-empty, so that test misses the case where Latin draws as boxes.
- Side effects: a good mono face alone no longer draws; the console uses the bitmap too. The restyle and witness
  callers (:910, :933, :960) also get `None`. `late_pass` (:731) takes the lock itself, so a late good face still
  brings the text back.

## F1 to F11 at the tip

| | Status | Where |
|---|---|---|
| F1 reverse chaining | closed | ot.rs:248-251, 473-482, 507-523 |
| F2 raster budget by the font's box | closed | budget.rs:130-146; raster.rs:93-97, 369-372, 402, 412-419; line budget ui.rs:680-683 |
| F3 Indic `would_substitute` | closed | complex.rs:395-408; ot.rs:212-216 |
| F4 component records | closed | glyf.rs:112-124, 157-165; font.rs:438-441 |
| F5 unbudgeted rasteriser | closed | raster.rs:76-85; there is no canvas without a budget |
| F6 shared `gvar` numbers | closed | var.rs:559 |
| F7 flat curves | closed | raster.rs:118, 206, 230 |
| F8 small loops | closed for those named | complex.rs:838; shape.rs:621-630; cff.rs:411-443. Others: F23 |
| F9 shaping budget's edge | closed for short texts | budget.rs:157-158: 6 ms and 0.2 ms a character, a face |
| F10 one budget for all faces | closed | shape.rs:705-710, 747; ui.rs:592 |
| F11 QUEUE text | partly | rewritten, but its new "once" does not hold: F12, F13, F15 |

## Findings

### F12. MEDIUM-HIGH. The console pays for an over-budget advance on every cell, for ever
`ui.rs:861-874`; `ui.rs:540-548`; `trust.rs:55-63`. Kernel road: `fbcon.rs:168`, `text.rs:241`, `text.rs:554-568`.

`draw_char_with` reads the advance on a new ITEM budget (400k steps) before it asks the face's record anything. When
the budget is spent, `charge` strikes the key `[4, gid]`. A second strike on a known key adds nothing, and a spent
budget is not counted as debt. So the face gets one strike and is never put out.

- Input: a hostile `JetBrainsMono-Variable.ttf` whose default `wght` is not 400 (so it is always instanced), with no
  `HVAR`, all ASCII mapped to one glyph, and `gvar` data for that glyph costing just over 400k steps.
- Effect: about 0.8 ms a cell on every redraw. A 1920x1200 console of 7x16 cells has about 20,000 cells: about 16 s
  for each full redraw, under the font lock.
- Just under the budget the debt does stop it. Just over is the worse case.
- `fit_size_mean` (`ui.rs:471`) has the same shape, but runs only at a restyle.

Cure: ask `knows` first and use the raw `hmtx` advance when it answers yes, or cache the advance. Add a test that
draws one character 1,000 times and looks at `steps`.

### F13. MEDIUM. Debt is paid back too easily
`ui.rs:703`; `trust.rs:83-87`; `ui.rs:812`.

Each glyph drawn from the cache pays back 100k steps, and a strip painter draws each glyph once for every pixel row.
100 glyphs over 20 rows pay back 200M steps. Shaping those 100 characters costs at most 13M.

- Input: a hostile UI face that shapes at 90% of the budget, on a screen with more than 64 different strings
  (`RUN_CAP`, ui.rs:217).
- Effect: every string is shaped again on every redraw, about 23 ms each, and the face is never put out.

Cure: pay back once per text drawn, not per glyph per row, or never pay back for shaping.

### F14. LOW-MEDIUM. A quarter of a budget is free for ever
`trust.rs:91-93`; `text.rs:339-348`.

`text::fit` shapes every prefix of a string that does not fit. Window titles are at most 16 bytes (`wm.rs:89`), so
the desktop and dock are safe. A 64-character name at just under a quarter of the budget costs about 100M steps, about
0.2 s, and leaves nothing in a 64-entry run cache for the next call. I did not trace the length limits of every
`softy/paint.rs:222` caller. Cure: a binary search in `fit` (a guarded file), or cumulative advances from one shaping.

### F15. MEDIUM. There is no bound on first-draw work per frame, per face or per document
`ui.rs:680-683`; `trust.rs:91-93`; `libs/text_host/src/line.rs:95-108`; `libs/text_host/src/raster.rs:306-330`.

One line is bounded. The sum is not. The first making of a dear thing is always free, and each glyph, size and
quarter-pixel position is a new thing.

Kernel, on the desktop's thread and under the one font lock:
- one 1,000-character line at 26 px: up to 1.1G steps, over 2 s (the builder says the same);
- 50 new lines of 60 characters at 14 px, each just inside its line budget (68M steps): about 7 s in one frame, with
  no strike;
- one hostile face with every ASCII glyph just under budget: 95 characters x 6 styles x 4 positions x about 8 ms is
  about 18 s in all, spread over the frames that first need them;
- strikes: 14 faces x 8 strikes on 255-character texts is about 6 s more.

Browser:
- at most 32 `@font-face` files are fetched for a page (`handlers/aether/src/net/mod.rs:859`, 913), so not 1,000. I did
  not find whether fonts made by script (`new FontFace` with bytes) are capped;
- text_host's record covers glyphs only. Shaping has no memory of the face. 1,000 different short texts over a stack
  of 32 hostile families is up to 1,000 x 32 x 3.1M steps, about 100G: minutes, less on hardware float;
- 10,000 different characters, each glyph just under budget at 16 px, is about 40G steps and no strike.

Cure: a work budget per frame in `ui::Engine`. When it is spent, draw the rest with the bitmap face and finish on
later frames. In the browser, a budget per document and one `Trust` per face shared by shaping and drawing.

### F16. MEDIUM. New. "No room on the heap" is counted as "over budget"
`raster.rs:93-101`, 394, 428-432; strike at `ui.rs:731` and `cache.rs:114`; `libs/text_host/src/raster.rs:254`, 260.

When `zeroed` cannot get memory, the answer is the same `None` as a spent budget. A good face then gets a strike.

- Input: Inter, with the kernel heap short for a moment while new glyphs are made.
- Effect: that glyph at that size is the missing glyph until restart. After 8, the good face is out until restart.

Cure: a third result, "no room", that draws nothing and remembers nothing.

### F17. MEDIUM in a browser with web fonts, LOW in the kernel. The relabel loop after a ligature is not paid for
`ot.rs:727-743`.

After a ligature forms, every following mark with the old ligature's id is rewritten, and no steps are taken. A ligature
of one component is accepted (`ot.rs:637`), so one contextual rule can call it again and again on the same head.

- Input: a hostile web font, and a text of one base, 10,000 marks and one base.
- Effect: about 2.4M rounds at about 40 us: over a minute, where about 2 s was charged. A 125-mark file name costs
  under 0.1 s, so the kernel is little touched.

Cure: `self.steps.take(1)` in the loop.

### F18. MEDIUM in AETHER.ELF, LOW in the kernel. New. Hostile text can put a good face out
`ot.rs:1207-1224`; `ui.rs:551-568`.

Attaching a mark looks back over all marks before it, for 16 steps each, in every subtable. That is quadratic, while
the budget is linear in the text. With S subtables the budget is spent when 8 x S x n^2 > 3M + 100k x n:

| S | marks in one text |
|---|---|
| 1 | about 12,500 |
| 4 | about 3,200 |
| 10 | about 1,400 |

- Input: a page with 8 such texts, or one such text at 8 sizes (the key includes size and weight).
- Effect: 8 strikes on a good face, then the same for the next face of the chain. AETHER.ELF shapes page text with
  `ui::Engine` (`unaos/crates/user-aether/src/txt.rs:151-155`, 203-210), so a page may blank the browser's own faces
  until it is started again. I did not trace whether its line breaker can pass a run that long.
- Kernel texts are bounded by names and rows, too short for this by what I traced.

Cure: do not strike for a text that spent its budget in mark attachment, or stop the look-back at 64 marks. Drop only
that text, not the face.

### F19. MEDIUM. With the text faces out, text can be boxes, not only blank
`ui.rs:363-382`, 565-568.

`stack` keeps every trusted Script face. With Inter, Noto Sans and DejaVu out and Noto Thai in, the chain is not empty
and Latin draws as Thai's missing glyph. The test in QUEUE does not see this. Also, one text that every face "knows" is
blank although every face is trusted.

### F20. LOW-MEDIUM. The debt limit does not grow with what was asked
`trust.rs:19`, 91-93.

DEBT is a fixed 2^28 steps. A good face that needs 30% of the budget for a 10,000-character text makes 300M steps. If
the run cache drops it once and it is shaped again, the face is out. Real use is said to reach 24%, and the line for
"dear" is 25%. The 4,096-bit `seen` set also fills, and then new things look remade. Cure: scale DEBT by the budget of
the thing, or need two different remade things.

### F21. LOW-MEDIUM. CJK headroom is under the ordered 4x, by arithmetic
No CJK, emoji or large CFF face was in the corpus. My estimates:

| Case | Budget | Use |
|---|---|---|
| Dense CJK glyph, 600 points, 3 variation tuples | OUTLINE 1.2M | about 38% |
| The same with 1 tuple | OUTLINE 1.2M | about 18% |
| The same glyph drawn at 13 px | about 2.7M | 20% to 29% |
| A line of only new dense variable glyphs at 13 px | about 946k a character | about 78%, so 1.3x |
| An average new CJK line | the same | about 25% |
| Arabic or Devanagari, 10,000 characters | 1.0G | at most 22% by the builder's corpus |
| A dense glyph at 2,000 px | about 486M | about 5% |

Eight such dense lines would put the CJK face out. Measure Noto Sans CJK before it is relied on.

### F22. LOW. Canvas paths: enough, but the refusal is silent
`budget.rs:150-152`; `unaos/libs/media/svg_core/src/raster.rs:213`, 231.

2^25 + 24 a pixel gives 88.8M steps at 1920x1200: about 740 full-height edges or 200,000 small ones. That is enough for
ordinary SVG. A 64x64 canvas refuses a path past about 80,000 small edges, and svg_core then leaves the path out without
a word. The budget is per path, so the number of paths in a document is not bounded here. The Aether canvas uses a flat
2^30 a fill, about 2 s at the kernel's rate, and a script may fill many times.

### F23. LOW. Smaller unpaid work
- `hint/cff_hint.rs:1038`, 1284-1287, 352-369: the hinter counts operators, not points. `hflex` with no operands is one
  operator and two curves, and each point walks up to 192 edges. 100,000 of them is about 0.1 to 0.2 s and about 10 MB
  a glyph. Only installed faces in the browser are hinted; web fonts and the kernel are not (`ui.rs`, `Hinting::None`).
- `hint/autofit.rs:284`, 501: each style has its own budget of about 27M steps, and a face may have many styles. The same
  limit on who can reach it. None of the hinter's work is charged to the face.
- `complex.rs:155-156` (Arabic joining), 332, 759-770 (Indic joiners): quadratic in the text. Known as MARKRUN.
- `var.rs:511-519`: MVAR lookup reads up to 65,535 records, at a restyle only.

## The questions

1. See the table above.
2. **Pay once.** The record is one `Trust` per slot in `ui::Engine`, one per face in `GlyphCache`, and a thread-local map
   in text_host. The kernel's road is `draw_text` / `draw_row` / `draw_cell` / `draw_with` / `advance` in `text.rs` to
   `ui::Engine`, so it gets the record with no edit to `text.rs`. "Later draws 0" holds for a line or glyph that went
   over. It does not hold for F12 and F13. The record cannot grow without bound (8 keys and 512 bytes a face). A good
   glyph can be remembered wrongly (F16), and a good face can be put out (F16, F18, F20). When a face is out, the next
   face draws; with none left, blank or boxes. The only way back is a restart of the kernel or program.
3. **Every face out.** Kernel faces come only from 14 fixed file names under `/system/fonts` or `/boot/system/fonts`
   (`text.rs:416-431`), so a page cannot supply one. It takes several hostile files there. In AETHER.ELF, F18 may do it
   from a page. In the host browser a struck web font draws nothing, for that font only. How bad: the desktop runs but
   cannot be read, login included, until restart. The cure is the line above.
4. See F15.
5. **Sized by the font.** I found no budget sized by the font's own numbers. Depth is backed by counted work in glyf, CFF
   subroutines, contextual lookups and Type 1 (100,000 operators). Unpaid loops: F17 and F23. Overlapping cmap groups are
   listed once (`cmap.rs:85-137`). There is no TrueType bytecode interpreter, and no COLR, SVG-in-OpenType or bitmap
   strike code in what I read. The hint files were read whole except the generated `autofit_tables.rs`.
6. See F21.
7. See F22. The svg_core edit is exactly `Rasterizer::new(cw, ch)?` and `r.signed_area()?.iter()`, with the `let area`
   line gone. The canvas edit is a constant, `with_budget(..)?` and `signed_area()?`. The text_host edit is more than
   plumbing: it adds a glyph box, the missing-glyph rule and the strike record.
8. **kernelwall.registry.** Two lines changed in the delta, not one: the font_core ceiling, 1014954 to 1059605 (975995 +
   83610, the sum is right), and `via svg_core size=`, 227573 to 227562. Both are in the form of their neighbours.
9. **unsafe, panics, allocation.** No new `unsafe` outside `tests/`. I saw no new `unwrap`, `expect` or unchecked index in
   the delta that a font can reach. Canvases use a fallible allocation. The infallible ones left are bounded by a
   budget. `video/text.rs`, `player.rs` and every other kernel source are absent from the 42 files changed over
   48f9cd707..76125c9c2. I did not find one written list of guarded files to compare with.

## Not read

- `hint/autofit_tables.rs`, `cff_strings.rs` and the `ucd` tables (generated data).
- `name.rs` beyond its diff; `tests/` beyond names and assertions in `sizes_work.rs`; `softfloat/lib.rs` and `main.c`;
  `timing.txt` past its first 80 lines.
- `pdf_core`, which uses the Type 1 and CFF readers directly.
- Callers of the text roads: every `softy` text, Quarry, the help window, and the texts AETHER.ELF's layout passes.
- Fonts made by script in Aether, and whether they are capped.
- None of the inputs above was built. Every time and percentage is arithmetic.
