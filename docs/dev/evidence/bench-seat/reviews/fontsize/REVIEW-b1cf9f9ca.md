# Review: exec-fontsize, 48f9cd707..b1cf9f9ca

Independent reader, 2026-12-29. Everything here is BY READING. Nothing was built or run.
All times are estimates from operation counts, not measurements. Files were read by sha only.
Paths without a prefix are under `unaos/libs/text/font_core/src/`. Line numbers are at b1cf9f9ca.

## Verdict

**Not yet.** One font file on the volume can still freeze the desktop for seconds to minutes (F1, F2).
So SR2068 is not closed, and QUEUE's "tens of milliseconds a word and no more" does not hold.

- F1 is a hang the delta missed. The cure is one `take`.
- F2 is a budget set too high for a kernel that does float arithmetic in software.
- F3 and F4 are small and belong in the same round.

The delta is not worse than what it replaces. By reading I found no new panic, and no good font that draws
differently. If the tree must take it now, take it as "part of SR2068/SR2069", leave both rows open, and correct
the QUEUE text. Do not record it as the cure.

## Findings

### F1. HIGH. Reverse chaining (GSUB type 8) is not paid per subtable
`ot.rs:313-326`, `ot.rs:583-615`.

The type-8 loop takes 1 step per glyph, then tries every subtable for free. `apply_at` does pay per subtable; this
branch does not go through it. A subtable whose coverage does not hold the glyph returns before any `seek`, so it
costs nothing at all.

Hostile font, about 70 KB:
- one type-8 lookup with about 32,000 subtable offsets, all to one subtable whose coverage lists another glyph;
- the LookupList repeats that lookup's offset a few hundred times;
- `ccmp` names each index.

`lookup_in` charges about 32,000 once per lookup. The tries are then lookups x glyphs x 32,000:

| text | lookups the budget allows | unpaid tries | estimate |
|---|---|---|---|
| 8 letters | ~134 | 3.4 x 10^7 | ~0.3 s |
| 100 letters | ~180 | 5.8 x 10^8 | several seconds |
| 1,000 letters | ~620 | 2 x 10^10 | minutes |

This is integer work, so the host and the kernel are alike. It runs under the one font lock. No test has a type-8
lookup. Cure: `self.steps.take(1)` for each subtable at `ot.rs:318`, and a test.

### F2. HIGH. The raster budget's edge is far too large for the kernel, and it is per glyph
`budget.rs` (RASTER, RASTER_PER_PIXEL, PIXELS), `raster.rs:86`, `raster.rs:124-140`, `raster.rs:337-341`.

The budget grows with the glyph's box, and the font chooses the box, even at 16 px. With `unitsPerEm` 16 and
coordinates about 2,046 units apart, a 16 px glyph has a box of 2,048 x 2,048. Its budget is then
2^20 + 16 x 2^22, about 68 million rows and columns.

Hostile font: one glyph of about 33,000 tall edges, about 70 KB of `glyf` (repeated flags, 2 bytes a point). All
glyph ids can share its `loca` range.

- Host: about 0.3 to 0.5 s a glyph.
- x86 kernel: `unaos/arroyo` `build_kernel_x86_64` builds with `x86_64-unaos.json`, which is `+soft-float`. Each row
  costs some tens of software float calls. My estimate is tens of seconds a glyph. This needs a measurement.
- When the budget is spent, glyph 0 is drawn on a fresh budget, so the cost can double.
- The 4 MB bitmap is larger than the kernel's glyph cache (at most 2 MiB), so it does not stay cached and each
  redraw pays again.
- Nothing bounds a call. One letter may become up to 2,049 different glyphs through GSUB, each with its own budget.

The existing tests bound this on an optimised host with hardware float. They say nothing about the kernel.

Cure:
- bound the box by the asked size (a glyph many times larger than its em is refused), or lower RASTER_PER_PIXEL;
- one raster budget per draw call;
- measure the edge once with soft float.

### F3. MEDIUM-HIGH. Indic `would_substitute` walks its whole list unpaid
`complex.rs:395-406`, called from `complex.rs:560-571`.

A lookup id past the table's count makes `lookup_in` return `None` before it pays, and the loop goes on. It also goes
on when the budget is already spent. These feature lists are not under the PLAN limit.

Hostile font, about 132 KB: one feature with 65,535 lookup ids, shared by `blwf`, `vatu`, `pstf` and `pref`. Each
Devanagari consonant then costs up to 8 x 65,535 calls, about 1.5 to 4 ms. A text of 1,000 consonants takes
1.5 to 4 s. Cure: `take(1)` per id, and stop when it fails.

### F4. MEDIUM. Component records are collected before they are paid for
`glyf.rs:105-143`, reached from `glyf.rs:235`, `glyf.rs:388`, `glyf.rs:461`, and `font.rs:437-444`.

`components()` reads every record of a composite into a `Vec` that grows without `try_reserve`. In
`advance_delta_in`, `var_point_count` runs before `take`, and still runs once the budget is spent.

Hostile font: a 4 MB composite with about 700,000 records. That is about 20 MB, with a peak near 44 MB while the
`Vec` grows. On the 48 MiB aarch64 heap this can fail, and a failed allocation there stops the machine. On x86
(256 MiB) it likely survives, but costs milliseconds for each glyph of a text in an instanced face without `HVAR`.
Cure: count while reading and stop at the COMPONENTS limit.

### F5. MEDIUM. RASTERDIRECT: a hostile web font reaches an unbudgeted rasterizer today
`libs/text_host/src/raster.rs:254`, `handlers/aether/src/canvas/raster.rs:60`,
`unaos/libs/media/svg_core/src/raster.rs:213`. All use `Rasterizer::new`, whose budget is `u64::MAX`.

**Kernel: no hostile font gets there.** The kernel's text uses `rasterize_glyph_mode`, which has the budget. With
`UNAOS_SVG=1` the kernel links svg_core, but passes no fonts (`pixel_core/src/svg.rs:36`), so SVG text is not drawn.
A hostile SVG *path* does reach it there. That is not a font matter, but the row should say so.

**Browser on the host: yes.** `text_host::rasterize` limits only w x h. A box 3 px wide passes at any height up to
about 1.4 million rows. A web font with `unitsPerEm` 16, at 64 px, with 65,000 edges of full height gives about
262,000 rows x 65,000 edges = 1.7 x 10^10 steps: minutes.

**User programs: yes, through PDF.** AETHER.ELF links pdf_core, which draws embedded fonts through svg_core. The box
there is clipped to the page, so the cost is lower. It hurts that program, not the kernel.

By the brief's rule this is a blocker for the browser. It is older than the delta and does not touch the kernel, so I
would not hold the kernel merge for it. It must be the next change, and SR2068 stays open for Aether until then.

### F6. MEDIUM. Shared `gvar` point numbers are read again on every call, unpaid
`var.rs:727`. Up to 32,767 numbers are read each time `deltas_in` runs, even when the glyph has no tuples. With
4,096 components that is about 134 million pushes, 0.2 to 0.3 s a glyph. Cure: pay for the count.

### F7. LOW-MEDIUM. Curve segments that cross no row are not paid
`raster.rs:111-119`, `raster.rs:180-199`. `line` returns before `take` when both ends are on one row or outside the
box. 65,000 flat quadratics of 256 pieces are about 16 million free pieces a glyph: about 0.2 s on the host, many
times that with soft float. Cure: `take(1)` per piece in `quad` and `cubic`.

### F8. LOW. Smaller unpaid loops
- `complex.rs:831-848`: `merge_clusters` for each pre-base matra, quadratic in one syllable's length.
- `shape.rs:595-603`: the `kern` fallback, up to 64 subtables a pair.
- `cff.rs` `private_for`: reads FDSelect and the Private DICT again for each glyph.
- `hint/autofit.rs:590` and `:528-531`: `components()` up to 8 times per outline, and lookups x letters after the
  budget is spent. Browser only.

### F9. LOW. The shaping budget's edge is also not "tens of milliseconds"
`budget.rs` SHAPE. A paid step can cost an allocation. 2^22 steps are about 0.2 to 0.4 s for one short word on the
host, and 2^14 steps a byte add about 1 ms or more a byte. Only 64 runs are cached, so a screen with more strings pays
again on each redraw.

### F10. LOW. One shaping budget is shared by all fallback faces
`shape.rs`, `shape_fallback_masked`. A hostile face earlier in the chain spends it. Good faces then lose their
substitutions and kerning for that text. It is wrong drawing, not a stop.

### F11. LOW, documents. The FONTSIZE-KERNEL row
- Part (2), "tens of milliseconds a word and no more", is wrong (F1, F2, F9).
- Part (1) names `volume_face` as leaking bytes. As I read it, it reads into a `Vec` and drops it. `load` and
  `late_pass` do leak before `Font::parse` answers.

## Answers to the seven questions

1. **Panics.** I found no panic reachable from font bytes in the kernel's road by reading, apart from the allocation
   in F4. Hangs left: F1, F2, F3. `hint/autofit.rs`, `hint/cff_hint.rs`, `hint/coverage.rs`, `hint/fixed.rs` and
   `type1.rs` were read: no panic and no endless loop found. Segments are held at about 1,000 a dimension, and the
   triple loop runs once a pair as its comment says. The kernel does not run the hinters (`Hinting::None`).
2. **Budgets too tight for real fonts.** None found by reading. The builder's before/after list covers 295 host faces.
   This host has Noto Nastaliq Urdu, Duployan, SignWriting, Khmer, Myanmar, Tibetan, Balinese, Javanese and Mongolian
   installed. But the test shapes only seven short lines (Latin, Greek, Cyrillic, Vietnamese, Arabic, Hebrew,
   Devanagari, Thai, CJK). So those faces were not shaped with text in their own scripts, except Nastaliq with one
   short Arabic line. Not tried: long Nastaliq text, large CJK variable faces, faces with hundreds of `cv`/`ss`
   features (Iosevka), many-axis faces (Roboto Flex), colour emoji. A face with more than 64 axes is now refused.
3. **Changes for good fonts that the hashes would miss.** None that I expect to be seen. Changes that exist:
   a malformed or over-budget glyph now draws glyph 0 where it drew nothing; a `gvar` tuple whose stated size is
   slightly wrong now loses that glyph's deltas; a variation row that names more regions than the store has is refused.
4. **Tests.** They run each case in a child with a 2 s limit and a capped allocator, so they do bound time and memory,
   on an optimised host. Most assert only that the call returns. By `sites.txt`, 18 are red on the old code when
   optimised and 1 more only in a dev build. `a_small_substitution` is a control, green on both. I did not run them.
   Missing: type-8 lookups (F1), long id lists (F3), a large component list (F4), shared `gvar` numbers (F6), flat
   curves (F7), and anything with soft float (F2). The zigzag test's box is narrow, so it does not reach F2's edge.
   The fuzz changes 1 to 8 places in good fonts and would not build these files.
5. **kernelwall.registry.** One line added, same form as its neighbours. 975995 + 38959 = 1014954. The only change.
6. **Guarded files.** Unchanged. Outside font_core and docs, only `unaos/scripts/kernelwall.registry` changed.
7. **QUEUE rows.** RASTERDIRECT: see F5. GLYPHBYNAME and MARKRUN agree with the code. FONTSIZE-KERNEL: see F11.

## Not read, or read only in part

- Not read: `bidi`, `script`, `normalize`, `grapheme`, `linebreak`, the `ucd` tables, `hint/autofit_tables.rs`,
  the kernel's allocator, the text roads of the user ELFs, pdf_core apart from its calls into font_core.
- In part: kernel `video/text.rs` (about lines 403-860 and 1025-1075), svg_core `raster.rs`, text_host `raster.rs`,
  aether `canvas/raster.rs`, `type1.rs` (from line 95).
- Not checked: whether the aarch64 kernel uses hardware float; the builder's run results; any time given above.
