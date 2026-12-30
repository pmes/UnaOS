# Review: exec-fontsize, 76125c9c2..5d74ffe44 (whole branch 48f9cd707..5d74ffe44)

Independent reader, 2026-12-29. Everything here is BY READING. Nothing was built or run. Files were read by sha only.
Times are arithmetic: steps from the budget formulas at the builder's 2 ns a step (kernel software float, build host). The
rack's processor is older, so its times are longer.

Paths without a prefix are under `unaos/libs/text/font_core/src/` (the brief says `libs/media`; the crate is in `libs/text`).
`text.rs` is `unaos/crates/kernel/src/video/text.rs`. Line numbers are at 5d74ffe44. Findings start at F22 as asked. The last
review also had an F22 and an F23; they are called "old F22" and "old F23" here.

## Verdict

**Yes, 5d74ffe44 may be merged into the tree that boots on real hardware, with no edit to `text.rs`.**

I found no unbounded walk and no new panic that a font or a text can reach on the kernel's road.

What a person would see in the worst case without the edit. It needs hostile files under the fixed names in `/system/fonts`:
- All of Inter, Noto Sans and DejaVu Sans hostile: Latin text is boxes or blank, the login screen included. On an idle machine
  that lasts in practice until restart (F29).
- One hostile face: a desktop stall of seconds, up to about 20 s, when a full window of new text is first drawn, and about 6 s at
  each repaint of such a window (F25).
- Neither is a hang.

Three things go with the merge:
1. **Do not apply the proposed `text.rs` line as written.** With it the faces never come back (F23). A corrected line is below.
2. **Do not apply the QUEUE recipe for a kernel frame.** It bounds nothing (F24).
3. **AETHER.ELF has a new fault: a page can blank the address bar (F22).** Cure it before that browser opens pages nobody chose.
   It does not touch the kernel.

## F12 to F21 at the tip

| | Status | Where |
|---|---|---|
| F12 console advance | closed | ui.rs:627-656, 665, 983; trust.rs:248-263 |
| F13 debt paid back | closed: nothing pays back but time | trust.rs:90-132 |
| F14 `text::fit` measures every prefix | open, guarded file | text.rs:339-348 |
| F15 no bound per frame | closed for layouts and paints of AETHER.ELF and host Aether; open in the kernel | budget.rs:60-125; F22, F24, F25, F28 |
| F16 full heap is a strike | closed | raster.rs:57-64, 500-506; ui.rs:826-830; cache.rs:136-143; text_host raster.rs:287-293, 361 |
| F17 relabel loop | closed | ot.rs:733 |
| F18 marks look back | closed: linear in the run | ot.rs:1214-1236 |
| F19 boxes instead of blank | the questions exist (ui.rs:370-384); no kernel caller asks them | F23 |
| F20 fixed debt limit | closed: at least 8 budgets of the thing | trust.rs:101 |
| F21 CJK headroom | closed for drawing by the builder's synthetic face; open for shaping without `HVAR` | budget.rs:204-206; F27 |

Old F22 (a refused canvas path is silent) stands. Of old F23, the MVAR search now pays (var.rs:511-519). The builder says Arabic
joining is linear and that the earlier note was wrong; I did not re-read `complex.rs`.

## F12: the two kernel roads

**Console.** `fbcon.rs:168` -> `text.rs:241` -> `tt::draw_cell` (554) -> `draw_char_with` (ui.rs:972).
- The advance is kept in `answers`. Over budget it is a strike, and the stored `hmtx` advance is used. Remembered, no edit needed.
- The glyph is kept, or struck and drawn as the missing glyph. Remembered, no edit needed.
- Not remembered: the pixels of a very large cached bitmap (F26).

**UI text.** `text.rs:163, 205, 271, 330` -> `draw_with` / `measure` (ui.rs:725, 879) -> `shape_run` (583).
- A text or a line that went over is struck and not tried again. Remembered, no edit needed.
- Not remembered: work under a quarter of each budget, when the caches cannot hold the screen (F25).

**The 15 ms.** 20,000 cells in 15 ms is 0.75 us a cell. By reading it is the face list made for each cell, a cmap search, three
map lookups and the pixels copied. It is not hostility:
- The 42 and 15 ms are of `dense-no-hvar.ttf`: (188.8 - 42.3) / 10 = 14.7 ms.
- Good Noto Sans is (99.5 - 10.8) / 10 = 8.9 ms.
- `slow-advance.ttf`, the face that attacks the advance, is 7.4 ms (timing.txt:199-207).

## The line for the owner

`text.rs:497`, the last line of `tt::with`. Now:

```rust
        g.as_mut().map(f)
```

Proposed by this review (not compiled):

```rust
        g.as_mut().and_then(|t| { t.eng.set_now(crate::arch::ms()); t.eng.can_draw_ui_text().then(|| f(t)) })
```

Plain effect: when no trusted regular sans or fallback face has all of printable ASCII, the desktop draws with its built-in bitmap
letters. The engine is told the real time, so a struck face is tried again after ten real minutes. `arch::ms()` takes no lock on
either processor (clockcore.rs:100, aarch64/mod.rs:343) and this file already uses it.

A smaller edit is possible: only `set_now`, without the test. Then text can still be boxes, but for ten minutes and not until restart.

**What each caller of `tt::with` does on `None`:**

| Caller | On `None` |
|---|---|
| `Face::name` :118, `face_name` :501 | the bitmap face's name |
| `draw_text` :525, `draw_row` :538, `draw_cell` :555, `draw_with` :572 | the bitmap road |
| `advance` :580 (and so `fit` :339) | `len * cell_w`, which fits the bitmap road |
| `follow_prefs` :910 | nothing now; it compares again each second, so a changed preference lands when the faces return |
| `rescale` :933 | **lost**, see F30 |
| `stats` :960 | `tests font` prints faces=0 and FAIL |
| `fonts2_fixture` :1189, :1218, :1221; `glyphs_fixture` :1336; the title check :1491 | the test says fail or "engine busy" |
| `textscale::step` :1577 (witness builds) | gives up after 64 turns |

`late_pass` (:731) takes the lock itself. A good late face still joins, but it is a script face, so it does not bring UI text back.

**"A good mono alone falls to bitmap": no regression for a real setup.**
- Early boot: `READY` is false and `with` already answers `None` (:482).
- An install with only a mono face: `load` already gives up without a sans face (:827-831) and stays on the bitmap.
- So it happens only when every sans and fallback face is struck. The console then loses its smooth letters and keeps its grid,
  because the cell comes from `grid_cell()`.

**Two call sites?** It would be more exact, but it is not one changed line: `with` does not know who asks. Asking
`can_draw_console_text()` in `with` would be wrong, because a good mono face alone would then let UI text draw as boxes. I would put
the one line above to the owner and accept the bitmap console in that rare case.

## Findings

### F22. HIGH for AETHER.ELF. New in this round. A page can blank the browser's own address bar
`unaos/crates/user-aether/src/main.rs:1053-1070`; `chrome.rs:2015`, 1624-1637; `ui.rs:811-813`, 763-778; `txt.rs:37` (1 MiB cache).

The page, the overlay and the browser's own header are drawn inside ONE frame budget, and the header is last. When the page has
spent it, a header glyph that is not in the cache is left blank. The page can also push the header's glyphs out of the cache, which
both share.

- Case: a page with the good DejaVu faces and one-letter boxes at `font-size: 2000px`, laid over each other, letters alternating.
  One such bitmap is about 2 MB, more than the whole cache, so each one flushes everything and is made again at every paint, about
  5.5M steps each. No strike: the face is good and `blame` does not name it.
- About 25 boxes spend the first budget (2^27). About 400 spend the largest (2^31). After four doublings `again()` is false
  (budget.rs:98), and the header stays blank at every paint while that page is open.
- Effect: the address, tab titles and menu text are missing. A person cannot see where they are. Before this round the page was
  slower, but the header was drawn.
- Not traced: whether a limit on font size exists in the layout. Smaller sizes do the same with more boxes.

Cure: call `fonts.end(false)` before `chrome::blit`, and give the header its own `FrameBudget::frame()`. Better, draw the header's
text from an engine or a cache of its own. Add a test: a page that spends its budget, then the URL's pixels are still there.

Host Aether does not have this. Its frame ends in `render_frame` (`handlers/aether/src/lib.rs:2081-2107`), before any shell draws.

### F23. MEDIUM-HIGH if applied. With the builder's `text.rs` line the faces never come back
QUEUE FONTSIZE-KERNEL (2); `trust.rs:161-190`; `ui.rs:334-338`; `text.rs:497`.

QUEUE says "The faces come back when their records age out." The kernel never tells the time, so the clock is the count of questions
asked. Only `shape_run` and `draw_char_with` count, and both are reached only through `with`. Once the filter answers `None`, nothing
is asked, the clock stands still, and `can_draw_ui_text` stays `false`.

- Case: the three Latin faces are struck. The bitmap takes over, and stays until restart, even for good faces struck in error.

Cure: `set_now` in the same line, as above.

### F24. MEDIUM if applied. The kernel frame described in QUEUE bounds nothing
QUEUE FONTSIZE-KERNEL (3).

It begins a new frame whenever `ms / 16` has changed. The budget, 2^27 steps, is about 270 ms of work. A budget renewed every 16 ms is
never spent, except by one single dear thing.

- Case: 50 new lines at 100 ms each. Each call finds a new 16 ms slot and gets a full budget. Total 5 s, nothing put off.

The smallest use that works is one frame for each desktop service pass, in the `READY` branch of `tt::service` (text.rs:756-757):
- end the last frame and ask `again()`;
- begin the next one, from `next()` when something was put off, else from a fresh `FrameBudget::frame()` (F28);
- when something was put off, do what :746-747 does: raise `EPOCH` and damage the screen, so windows that keep their own pixels
  repaint.

Two costs for the owner. Put-off glyphs are blank for that pass, not bitmap. Text drawn outside the desktop's thread would share the
budget; I did not trace who does that.

### F25. MEDIUM. The kernel's worst first draw is about three times longer, and one repeating cost is left
`budget.rs:204-206`; `trust.rs:135-137`; `ui.rs:833-840`, 861-872.

F21's cure raised the budget of a line four times for each character.
- One line of 1,000 characters at 26 px may now cost 3.8G steps, 7.6 s (before, over 2 s). timing.txt says "several seconds".
- 50 new lines of 60 characters at 14 px: up to 210M steps a line, about 21 s in one frame (before, about 7 s). Once, then the debt
  puts the face out.
- Repeating: glyphs at just under a quarter of the budget (0.98M steps at 14 px), in boxes under 16 square ems, made different by a
  contextual rule. 3,000 of them need 12 MB and the cache holds 2 MiB. No debt, no strike, no blame: about 6 s at every repaint of
  that window.

The builder names this last one ("up to some 4 times the densest real face at each redraw"). In seconds it is a stalled desktop. It
needs a hostile file already in `/system/fonts`, so it does not block the merge. Cure: a frame budget that works (F24), and count
everything made AGAIN against the face when it was thrown out of the cache within the same second.

### F26. LOW-MEDIUM. The console copies a very large cached bitmap at every cell
`ui.rs:990-1000`.

`draw_with` pays for copied pixels from an account (`copies`, 908, 937). `draw_char_with` does not, and never asks `blame`.

- Case: a hostile mono face maps all of ASCII to one glyph with ink in the corners of a 48-square-em box. At 14 px that is about
  13,500 pixels. It is made once, so there is no debt, and it stays in the cache. 20,000 cells x 13,500 is 270M pixels, some 0.3 to
  0.5 s at every full redraw, for ever. A good glyph has about 100 pixels.
- The console timing did not include such a face.

Cure: visit only the part of the bitmap inside the cell, or refuse a `vast` bitmap for a cell.

### F27. MEDIUM-LOW. A good dense face without `HVAR` is refused, and the text is boxes at once
`trust.rs:199-246`; `budget.rs:217-218`; `font.rs:435-453`; QUEUE FONTSIZE-DENSEHVAR.

By the builder's figure a dense glyph costs 200,000 steps for its advance; shaping has 3M + 100,000 a character. So a text of more
than 30 such characters goes over. An average CJK glyph is lighter, so mixed text may pass.

What a person sees:
- That text is boxes from its first draw, not after eight. The second try leaves the face out, the other faces have no such
  characters, and the answer is `Whole` with glyph 0. The gentle road, `plain`, is taken only when NO face is left.
- After eight different texts, all text of that script is boxes for ten minutes. Then the font is tried again, eight texts fail, and
  it is boxes for twenty.

How common: I could not measure it. By my own knowledge, not checked: the usual build tools write `HVAR`, so a full Noto CJK
TrueType build should have it; older, vendor or subset files may not. `font_core` reads only `CFF `, not `CFF2` (font.rs:217), so the
variable OpenType Noto CJK files do not take this road. The kernel's own CJK file is static and has no variable advances.

Cure, the first two being small:
1. When the ADVANCE is what went over, use the stored `hmtx` advance and do not strike. For CJK that is the right number.
2. When the second try gives glyph 0 for a character the struck face has, draw it from that face by `plain`.
3. Read only the phantom points' deltas (the builder's plan).

### F28. LOW-MEDIUM. The frame's doublings are never given back, and at the end text stays blank
`budget.rs:98-105`; `txt.rs:268-274`; `handlers/aether/src/lib.rs:293-298`.

`next()` keeps the larger size and the smaller count when nothing was put off. A page has four doublings (AETHER.ELF) or two (host)
for its whole life, over layouts and paints together. After the last, `again()` is false: glyphs that did not fit stay blank and
widths stay unshaped until something else repaints, and then the same happens.

- Good pages: the sum before that is 31 x 2^27 steps in AETHER.ELF, about 8 s of new work. I found no ordinary page near it.
- A long-lived page that once needed 2^31 keeps that budget, so later frames are bounded at about 4 s and not 0.27 s.

Cure: go back to the first budget after a frame that put nothing off. When the doublings are gone, keep asking at a slow rate.

**Deferred text does come back.** By reading:
- AETHER.ELF: `lay` -> `end(true)` -> `owed_layout` (main.rs:1029) -> `lay`; paint -> `end(false)` -> `dirty` (1070) -> paint, each
  after a 16 ms sleep, with no action by the person.
- Host: `end_fonts` -> `font_owed` -> `tick` (lib.rs:704) lays out on no kept box and repaints. Nested frames follow, because the
  epoch in their key changes.
- `headless.rs` renders once and ticks only for a selection, so a picture of a very dear page can miss text.

One item is always finished, so a frame can pass its budget by one long text or one large glyph.

### F29. LOW. The question clock is neither ten minutes nor time
`trust.rs:161-190`; `ui.rs:334-347`.

Who supplies the time: `set_now`, called by AETHER.ELF (at each layout and paint) and text_host (at each question). The kernel, una,
midden and lumen do not call it, by a search for the name. Host Stria draws through text_host, so it has the time.

- No time told: 4.8M questions stand for ten minutes. A busy console of 20,000 cells gets there in 240 full redraws, perhaps under a
  minute. An idle login screen never does, so there a strike is in practice permanent. Strikes always apply.
- Time that stands still: strikes apply and never age.
- Time that jumps forward: records age at once. If it then goes back, `max` holds the clock until real time catches up (:166).
- Time that jumps back: ignored.
- Early boot: no engine exists before the faces load.
- A face with one to seven strikes is never "out", so its wait never doubles: it costs those strikes again each period.

Cure: `set_now` in the kernel's one line.

### F30. LOW. With the line, a change of display scale is lost while the faces are out
`text.rs:931-949`; `settings.rs:2793-2795`.

`rescale` is called one time, when the scale moves. On `None` it answers "not moved". `follow_prefs` compares family, size and cap,
not `ppi`, so nothing repairs it. When the faces return, text has the size of the old scale until the scale moves again or a restart.
A busy lock has the same effect today. Cure: have `follow_prefs` compare `ppi` too. That is a second edit, not needed at once.

### F31. LOW. Small ones
- `raster.rs:110`: `(w + 2)` was `checked_add` and is not now. `with_budget(usize::MAX, 0, _)` passes the check above it and panics in
  a debug build. No caller can reach it that I found.
- `ui.rs:654`, `trust.rs` `Book.advances`: map inserts cannot fail softly on a full heap; bounded at 16,384 entries each. The runs,
  shaped glyph lists and paths are the same as before: not fallible, bounded by budgets.
- `libs/text_host/src/lib.rs:78-81` and `Book.trust`: one small entry for each face id, never removed. Faces themselves are already
  leaked for each web font, so this adds little. Aether's shaped text and glyph caches keep their caps.

## Callers

- **canvas/raster.rs, svg_core:** plumbing. svg_core is the same as on 48f9cd707. A refused canvas gives an empty area and no drawing.
- **fonts/webfont.rs:** only `shape_ranged` removed; its rule moved into the closure in `shape.rs:70`. `face_allows` does not call
  back into `book`, so I see no double borrow.
- **fonts/shape.rs, text_host:** behaviour changes. A page's heavy font shares one record between shaping, glyphs and advances.
  Eight strikes put it out for ten minutes and the next family serves. A dear page appears in steps, some letters blank at first.
- **glyph cache:** keys now carry `forgotten()`, so forgiven faces are drawn again; runs with put-off glyphs are not kept.
- **user-aether:** behaviour changes (F22, F28). Line metrics now come from `style_metrics`; same formula, by reading.
- **No frame at all:** una, midden, lumen, Stria, layouts forced by script, measuring outside a layout or paint, and the kernel.

## Panics, unsafe, registry, guarded files

- The only new `unwrap` lines are in tests. The new `unsafe`-using code is the timing harness under `docs/`. I saw no new
  unchecked index that a font can reach.
- The bitmap allocations are fallible and tell "no room" from "over".
- `kernelwall.registry`: exactly one line more than 48f9cd707, in the form of its neighbours: font_core 975,995 to 1,081,984,
  +105,989 bytes (10.9%). The wall counts source with tests, so the growth of the kernel image is smaller; I did not measure it.
  Against 76125c9c2 two lines differ, because svg_core's went back.
- `player.rs`, `keymap.rs`, the una-abi crate, `xhci/mod.rs`, quartzite, bandy and `video/text.rs` are all absent from the files
  changed over 48f9cd707..5d74ffe44. No kernel source file changed.

## Not read

- `complex.rs`, `cff.rs`, `glyf.rs`, `cmap.rs`, the hinters and `layout.rs` beyond what the delta touches: they are unchanged in it.
- `sizes_work.rs` was read as a diff; the full `timing.txt` was not (its head, the console and line parts were).
- What calls the kernel's text functions, except the console; the size limits of their texts; other threads that draw.
- Font size limits in `layout_core` and `css_core`. The PDF painter and `overlay` in AETHER.ELF.
- una, midden, lumen and Stria: only that they do not name the new calls.
- `finish` past its first lines, and the rest of `raster.rs` outside the delta.
- None of the inputs above was built. Every time and count is arithmetic.
