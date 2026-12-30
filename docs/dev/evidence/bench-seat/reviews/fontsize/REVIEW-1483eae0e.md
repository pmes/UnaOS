# Review: exec-fontsize round 5, 5d74ffe44..1483eae0e (whole branch 48f9cd707..1483eae0e)

Independent reader, 2026-12-29. Everything here is BY READING. Nothing was built or run. Files were read by sha only.
Times are arithmetic, or the builder's timing.txt (2 ns a step at most, build host; the rack is slower).

Paths without a prefix are under `unaos/libs/text/font_core/src/` (the brief says `libs/media`; the crate is in `libs/text`).
`text.rs` is `unaos/crates/kernel/src/video/text.rs`. Line numbers are at 1483eae0e. Findings start at F32.

## Verdict

**Yes. 1483eae0e may be merged into the tree that boots on real hardware, and may be pushed.**

**By reading, a boot with good fonts at 1483eae0e is at least as sound as at 5d74ffe44.** The three variable faces the tree ships
(Inter, JetBrains Mono, Noto Sans) all carry `HVAR` (read from their table directories), so their advances take the same code as
before. No strike can be reached by ordinary use of good faces that I found. There is no new lock, no unbounded cache and no new
panic that I found. Two small costs are new, one of time (F33) and one of memory (F34).

None of the findings blocks the merge. F35 and F36 should be cured before AETHER.ELF opens pages nobody chose.

## F14 and F22 to F31

| | Status | Where |
|---|---|---|
| F14 `fit` measures every prefix | closed in the engine: widths are kept. The first redraw still pays; the loop in `text.rs:339-348` is a QUEUE item | ui.rs:260, 774-792 |
| F22 a page blanks the address bar | closed: own engine, own cache, own allowance | user-aether txt.rs:146-157, 260-320; chrome.rs:1861-1865; main.rs:1059, 1068. Leftovers: F35, F36 |
| F23 faces never come back with the proposed line | queued, with the corrected line. Without any edit the faces now come back too | QUEUE FONTSIZE-KERNEL (2); trust.rs:169, 190-197 |
| F24 the kernel frame bounds nothing | queued. The new recipe (an allowance that time fills) does bound the sum | QUEUE (3); budget.rs:86-125, 163-183 |
| F25 worst first draw | corrected in the papers, open in the code. 7.6 s and 21 s agree with my arithmetic | timing.txt head; QUEUE (3) |
| F26 console copies a vast bitmap | closed: such a cell is left blank | ui.rs:1052-1055 |
| F27 dense face without `HVAR` | closed for the synthetic face. No real face tests it (F37) | var.rs:856-905; font.rs:422, 447-452; shape.rs:539, 614; trust.rs:251-264 |
| F28 doublings never given back | closed for the page. Not for the browser's `Names` part (F35) | budget.rs:128-142, 183-208 |
| F29 the question clock | closed. It has a side effect with hostile fonts (F32) | trust.rs:156-207 |
| F30 display scale change is lost | queued (`follow_prefs` should compare `ppi`) | QUEUE (2) |
| F31 small ones | the `w + 2` overflow is closed. Kept advances are bounded at 16,384. Records for each web font are still never removed | raster.rs:110; trust.rs:311, 385-401 |

## The kernel, hunk by hunk, with good fonts only

| Hunk | What changes for good faces |
|---|---|
| budget.rs | nothing. The kernel makes no `FrameBudget` and no allowance, so `purse()` is `None` (ui.rs:356) |
| cache.rs | not on the kernel's road |
| font.rs, var.rs advances | nothing for the shipped faces: `HVAR` is asked first (font.rs:444). Static faces return at once |
| var.rs `deltas_in` | outlines: the same walk in the same order, now through a closure. Same sums, by reading |
| raster.rs | one checked addition |
| shape.rs | one test for each run. Good faces go the old way (:539, :614) |
| trust.rs clock | the records are looked at every second question, not every 8,000th (F33) |
| ui.rs `measure` | a hash of the text and one map search in place of a walk over 64 kept runs. A miss adds one map entry |
| ui.rs `draw_char_with` | one size comparison for each cell. The limit is 16 square ems and 1,024 pixels; the largest real box known is 11 |

**What a "question" is.** One text measured, one text or one pixel row of a text drawn, or one console cell drawn (`asked`,
ui.rs:360, called by `shape_run`, `measure` and `draw_char_with`). With no clock each question counts as 586 ms.

**Can a good face be struck in ordinary use?** I found no way.
- *4K panel, huge size:* budgets grow with the size. The largest real need is under a quarter at every size measured, 6 to 2,000 px.
- *Very long line:* shaping and drawing budgets grow with the characters; real use is at most 15.5 % and 8.6 %.
- *Too much for the cache:* one line must make over 2 MiB of new bitmaps (512 KiB on the Pi) AND more than eight times its own area
  (`blame`, ui.rs:921-937). At 6 to 9 px a thin letter comes near the second limit. The first then needs some 24,000 new glyphs in one line
  on x86, about 6,000 on the Pi. No kernel text has that.
- *Low memory:* a bitmap that finds no room is not a strike (ui.rs:886-890). Lists and maps still abort on a full heap, as before.
- *Early boot:* no engine exists before the faces load. The late CJK face clears widths, runs, answers and glyphs (ui.rs:1204-1218),
  so no width measured before it stays.
- *Not known:* the CJK face itself. The builder's corpus had none. This is the same as at 5d74ffe44.

**If one were struck by error,** one strike only bars that one text or glyph; eight put the face out. It returns after 1,024
questions, then 2,048, up to 65,536. A full console redraw of 20,000 cells is 20,000 questions. A login card with a few dozen texts
gets to 1,024 in some tens of repaints, and sooner where texts are drawn row by row. At 5d74ffe44 it was 4.8 million.

**New panics, locks, allocations.**
- Panics: none found. The new `a.bytes -= freed` (ui.rs:384-385) subtracts what was added, by the same formula, and runs only after a
  strike. The positions in `advance_delta_in` stay ascending and at or after the read point.
- Locks: none. All is still under the one font lock.
- Allocation on the measuring road: one entry in `widths` for each new text (F34).

## F27's cure: is the advance the same?

By reading, yes, for every well-formed font.
- **Rounding:** `advance_in` still rounds stored advance plus delta (font.rs:426-433). The two phantom deltas are summed in the same
  order with the same scalars.
- **All-points tuples** use positions n and n+1 of n+4, as before. **Points named twice** add up, as before.
- **Composites:** the glyph's own phantom points, counted by its components, before and after. `USE_MY_METRICS` is not read anywhere in
  `glyf.rs`, before or after, so a composite that relies on it has the same (possibly wrong) advance as before.
- **No gvar data:** delta 0, before and after.
- **Vertical metrics:** phantom points 3 and 4 were not used for an advance before, and are not now.
- **A difference only in malformed data:** the vertical deltas, and what follows the second phantom point, are not read any more. A
  glyph cut off there had delta 0 and now has its real one.
- The kept value passes through `f32` and back to `u16` (ui.rs:749), which is exact.

**Is it asserted?** On a synthetic glyph, exactly: `tests/fvar.rs:217-260`. Over real faces, no: F37.

## AETHER.ELF

- **Two engines.** Font bytes are shared (`Font` is a reference). The second engine adds at most 256 KiB of glyphs, some 340 KiB of
  widths (16,384 entries, my estimate of the tree's nodes) and 64 runs. The page engine gains the same 340 KiB of widths. So about 1 MB
  in all at the worst.
- **Shared state.** Header and page share no cache, record or allowance. Inside the header, tab titles and the status line (`Names`)
  share the engine with the address (`Bar`). A page can push the address's glyphs out of that cache, but `Bar` has its own 2^27 steps
  and an address needs a few million. A page's words cannot strike the good DejaVu faces, by the arithmetic above.
- **Does the header always draw?** Yes, last and on its own allowance. It waits for the page's paint, at most some 4 s (QUEUE says so).
- **The test** runs the real `txt.rs` with the page of the last review. `chrome.rs` is only searched for words, not run.

## una, midden, lumen

**Una, traced end to end.** The main loop runs every 16 ms (user-una main.rs:1064-1112) and always calls `paint`. `paint` calls `turn`
(:922), which tells the time and so fills the allowance, then asks `owed`. When letters were left blank and an eighth of the allowance
is back (2^25 steps, 256 ms), `dirty` is set and all three panes are drawn again. No action by the person is needed. Until then the
person sees gaps where new letters belong; the grid does not move, because the cell width is fixed.

Midden (:1725, :1913) and Lumen (:1099, :2977) are the same. In Lumen a hidden window keeps `dirty` until it is shown.

**How much fits.** From timing.txt, a line of 1,000 Latin letters of Noto Sans at 26 px costs up to 9.9M steps for at most 360
glyphs (90 letters at four subpixel places): about 27,000 a glyph.

| | Steps | New glyphs | Need in ordinary use |
|---|---|---|---|
| una, midden | 2^28 at once, 2^17 a ms | about 10,000 | 376 at most, 4 % |
| lumen (three styles) | the same | about 10,000 | 1,128 at most, 11 % |
| AETHER.ELF, one paint | 2^27 | about 5,000 | a Latin page of ten sizes and styles: 3,760 |

A glyph in the cache costs nothing, so a terminal full of new text costs nothing after the first 94 letters. **Good text in the shell,
the terminal or Lumen is not deferred in ordinary use.** In AETHER.ELF the first layout of a large document can be: 1,000 characters
shape for up to 0.5M steps in one piece, more when asked word by word (I have no figure for that). It finishes by itself.

## Findings

### F32. LOW-MEDIUM, hostile fonts in the system folder only. In the kernel a hostile face costs its strikes far more often
`trust.rs:78-81, 124, 169, 190-197`.

1,024 questions are a twentieth of one console redraw, and every console cell ages every other face too.
- Case: a hostile Inter, texts of 60 characters at 14 px that spend their whole budget (2.1 x 10^8 steps, 0.42 s each). Eight strikes
  are 3.4 s. The first seven waits together are 130,000 questions, 6.5 full console redraws. So a busy console can bring eight such
  stalls, some 27 s together, in its first minute. At 5d74ffe44 the first wait alone was 4.8 million questions.
- The doubling also starts again: a face not struck for 65,536 questions after it was forgiven begins at 1,024 (:78-81). Console
  output alone gives that in 3.3 redraws.

This is the price of a login screen that recovers, and I think it is the right side to err on. Cure: `set_now` in the kernel, the line
already in QUEUE. It makes the wait ten real minutes.

### F33. LOW. Every second question now looks at every face's record
`trust.rs:190-204`; `ui.rs:360-388`.

With no clock, `due` answers yes at every second question, where it was every 8,000th. The builder's own console figures for good Noto
Sans went from 8.9 to 9.4 ms a redraw, some 27 ns a cell, with one face loaded (other builds were running, so part may be noise). The
kernel has up to twelve faces, so perhaps 1 ms more for a full console redraw on the build host. Cure: look only when some face has a
record, or every 64th question.

### F34. LOW. The kernel keeps up to 16,384 widths
`ui.rs:260, 784-790`.

- Each new text measured adds an entry and nothing is thrown out singly: at 16,384 all go. That is some 340 KiB of kernel heap (48 MiB
  on the Pi). Bounded. The insert cannot fail softly, but the road beside it already had such allocations.
- The key is a 64-bit hash with no comparison of the text. Two different texts with one hash would share a width. By chance that is
  about 1 in 10^11.
- The key does not hold `bold_weight`, a public field the kernel sets at each restyle (`text.rs:612`). Today both looks have 600
  (`theme.rs:943`), so nothing is stale. If one look's weight is ever changed, bold widths stay wrong until the cache is emptied.
  Cure: put `bold_weight` in `width_key`, or clear the widths when it moves.

### F35. LOW-MEDIUM for AETHER.ELF. `Names` is used twice in one paint, so its growth and its slow rate never work
`unaos/crates/user-aether/src/main.rs:1068`; `chrome.rs:1863`; `budget.rs:128-142, 196-202`.

The status line and the tab titles each begin and end a `Names` frame in the same paint. When the first puts something off, the next
size is doubled; then the second puts nothing off and sets it back to the first size. The doublings are never used up, so the wait
stays 0 and the window is painted again at once.

- Case: a link whose `href` has 6,000 different characters written as they are. The status line does not cut it (F36) and draws past the
  window's edge. At some 25,000 to 40,000 steps each that is over 2^27, and at about 200 bytes each it is far more than the 256 KiB
  cache. While the pointer rests on the link the browser repaints the whole window without pause, each time with 0.27 s of font work.
- The address is still drawn, and input is read between paints. It ends when the pointer leaves the link.

Cure: a fifth part for the status line, or one `Names` frame around both.

### F36. LOW-MEDIUM for AETHER.ELF. Three places still take a page's text at any length
`paint.rs:476-487`; `chrome.rs:1209-1218`; `chrome.rs:1986-2015`.

`fit` now cuts at 1,024 characters because "a page may name millions". These do not:
- the status line draws the whole `href`. A link with a 5 MB `data:` address is shaped and walked whole when the pointer is on it. A
  text once begun is finished, so no allowance stops it;
- the focused address field measures and draws the whole address;
- `caret_at` measures every prefix, outside any frame. Case: an address of 10,000 characters, and a click in the field. That is 50
  million characters shaped; at the builder's 0.5 ms for 1,000 it is some 25 s with the browser standing still.

None is new in this round. Cure: cut the status line as `fit` does. In `caret_at`, stop once the distance grows, or use a binary search.

### F37. LOW. No test compares the new advance with the full computation over real faces
`tests/fvar.rs:217-260`; `tests/sizes_work.rs:491-520`; `tests/shipped_same.rs`.

The shipped faces have `HVAR`, so their hashes never reach the new code. The corpus run with `HVAR` hidden (sites.txt:46) counts steps;
it compares no values. The dense test asks only that advances are over 0.9 em. My reading found no difference, so this is a gap in the
evidence, not a known fault.

Cure: hide `HVAR` in the three shipped faces, and for every glyph at the five instances compare `advance_delta` with `deltas(..)[n + 1].0 -
[n].0`. Comparing with `HVAR` itself, within one unit, would be a second witness.

### F38. LOW. Elessar is not in the list of programs without a bound
`unaos/crates/user-elessar/src/text.rs:61-79`; QUEUE FONTSIZE-FRAMES.

ELESSAR.ELF (notices) draws with the same engine and has no frame, no allowance and no clock. QUEUE lists the callers without a bound
and does not name it. Its texts are short, so the danger is small. Cure: name it, or give it the two lines una has.

## Registry and guarded files

- `kernelwall.registry` differs from 48f9cd707 by exactly one added line (:1282), in the form of its neighbours: font_core
  975,995 to 1,093,417. The difference, +117,422, is stated right. I did not recompute the crate's measured size: the wall counts bytes
  with comments and blanks removed, and running it was outside my rules.
- Over 48f9cd707..1483eae0e no file under `unaos/crates/kernel` changed, `video/text.rs` included. `player.rs`, `keymap.rs`, the
  una-abi crate, `xhci/mod.rs`, quartzite and bandy are not in the diff.

## Not read

- `complex.rs`, `cff.rs`, `cmap.rs`, the hinters, `layout.rs`, `ot.rs`: not in this delta. Of `glyf.rs` only the point count.
- `cache.rs` beyond its hunk; `libs/text_host`; host Aether beyond the hunks in `lib.rs`.
- The corpus part of `sites.txt` and the last lines of `timing.txt`.
- The Noto script, CJK and DejaVu files: not in the tree under `fonts/`, so I did not look at their tables.
- Lumen's nested loops while the network waits, beyond `tick`. Midden's other nested loops.
- How often the kernel repaints a login card: the count of repaints above is an estimate.
- None of the inputs above was built. Every count is arithmetic.
