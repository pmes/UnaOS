# Review: exec-fontsize round 6, 1483eae0e..0c13c27ba

Independent reader, 2026-12-29. Everything here is BY READING. Nothing was built or run. Files were read by sha only.
Counts and times are arithmetic. Test results quoted are the builder's (`docs/dev/evidence/fontsize/sites.txt`).

Paths without a prefix are under `unaos/libs/text/font_core/src/` (the brief says `libs/media`; the crate is in `libs/text`).
`text.rs` is `unaos/crates/kernel/src/video/text.rs`. The browser's files are under `unaos/crates/user-aether/src/`.
Line numbers are at 0c13c27ba. Findings start at F39.

## Verdict

**Yes. 0c13c27ba may replace 1483eae0e as the tip to merge into the boot tree and to push.**

**By reading, a boot with good fonts at 0c13c27ba is at least as sound as at 1483eae0e.** No finding blocks the merge.
F40 (what the browser shows of a long address) should be cured before AETHER.ELF opens pages nobody chose.

## F32 to F38

| | Status | Where |
|---|---|---|
| F32 console cells age a hostile record | **half closed.** Closed for the boot-log console (`draw_char_with`). Not for the windowed shell, which draws its cells as texts: F39 | ui.rs:1039; text.rs:554-568 against console.rs:894-917, text.rs:571-577 |
| F33 every face looked at | closed. The date is kept with the record, so a question costs one comparison a face. It is now every question, not every second one | trust.rs:55, 94-99, 135-151, 201-209 |
| F34 kept widths | closed. `bold_weight` is in the width key and in the run's match. The 16,384 bound is written down | ui.rs:182, 262, 643, 723-725 |
| F35 `Names` used twice | closed. Status, titles and address have one share each, which does not grow. What is put off comes back after 2,048 ms | budget.rs:111-113; txt.rs:260-281; main.rs:1069; chrome.rs:1857-1858 |
| F36 text of any length | closed for the three places. A new effect of the cut: F40 | elide.rs; paint.rs:487; chrome.rs:1213, 1382-1383, 1620, 1985-1990 |
| F37 no comparison over real faces | closed. Every glyph of the three shipped variable faces, `HVAR` hidden, exact equality, and `HVAR` itself within a unit. The builder reports it passes | tests/fvar.rs, `phantom_advances_are_the_whole_computations` |
| F38 Elessar not named | closed, as a QUEUE row | QUEUE FONTSIZE-FRAMES |

## The kernel with good fonts

**Cost.** A question is one text measured, one text drawn, or one pixel row of a text drawn. It is not one glyph.
- Each question makes one comparison for each loaded face (`until == 0`, then return). The table has 14 rows, and about 12 load at
  most. At 1483eae0e the look came at every second question but read the debt, the strikes and the trust of each face. So the cost is
  about equal, a few ns.
- The boot-log console asks nothing now. It is a little cheaper than before.
- The windowed shell pays it once for each character, because each is a text of its own (console.rs:909).
- `shape_run` already walked all faces once for `left_out` (ui.rs:630). This adds nothing of another order.

**A good face struck, or kept out.** No new way. No budget, strike rule or wait changed in this delta. `date()` runs at the same
places where the record changes, and gives the same moment the old test computed each time. The debt's 80 minutes are kept.

**Panics.** None new found. `strike` drops its borrow before `date` borrows again (trust.rs:90). `made` holds a different cell. The
shift is at most 6, the sum saturates, and `FORGET_MS * DEBT_WAITS` is small. There is no new unwrap, expect or index.

**Locks, allocations.** None new. One `u64` more for each face, one `u16` for each kept run.

## "Cell-only screens never recover a struck face"

**When.** Three things together:
1. A face is struck. That needs a hostile or broken font file in `/system/fonts` or `/boot/system/fonts`. I know no good face that
   does it. The CJK face is still not in any corpus.
2. The screen draws only through `draw_char_with`. In the kernel that is the boot-log console alone (fbcon.rs:168).
3. Nothing else measures or draws a text: no menu bar, clock, title, dock, login card or windowed shell.

The faces are read by the desktop's service pass, so a screen with loaded faces and no text at all should be rare.

**What the person sees.** One strike: that one character is a box, the rest is right. Eight strikes: the console draws with the next
face of the chain, so letters of a proportional face stand in mono cells. If no trusted face has Latin: boxes or blanks, because the
bitmap font is not taken while the engine answers (QUEUE FONTSIZE-KERNEL 2).

**For how long.** With no text at all, until restart. With any text drawn: 1,024 questions, then 2,048, up to 65,536. A text drawn row by
row asks once for each row, some 20 to 30. So the first wait is some 40 such draws. The last is some 2,600, and on a desktop that
only repaints its clock that is many hours.

**A simple cure in font_core.** Yes. Let a cell count as 1/64 of a question: a counter in `Clock`, and `asked()` at every 64th
cell. A screen of 20,000 cells is then 312 questions. The first wait is 3.3 full redraws, the last 210. Give the same weight to a text
of one character, and F39 is cured by the same rule. The better cure is still `set_now` in the kernel, already in QUEUE.

## Does user-aether compile?

By reading, yes: I found no type, borrow or name error. `sites.txt` (RUNS OF ROUND 6) says aether, una, midden, lumen and elessar were
type-checked for x86_64 and aarch64. "Text-checked only" is about the test: `elf_text.rs` runs the real `txt.rs` and `elide.rs`, and
only searches `chrome.rs` and `paint.rs` for words. So the wiring in `chrome.rs` was compiled but never run.

## The chrome

- **Boundaries.** Every cut in `elide.rs` comes from `char_indices` or `is_char_boundary`. No slice can fall inside a UTF-8 sequence,
  so I found no panic. A cut can fall inside a grapheme (an emoji with a joiner, a base and its accent). That only draws wrong at the
  ellipsis or at the edge of the field's part. The old `fit` did the same.
- **Caret and selection.** They stay in the full text. The field shows `text[from..to]`, a click adds `from` back (chrome.rs:1382-1383),
  and the painter clamps the selection to the part. The click uses the `from` of the last paint, which is what the person saw. Typing,
  deleting and pasting work on the buffer, not on the part.
- **Copy** takes the selection from the buffer (chrome.rs:1046), so it gives the full text, as before within `clip_text`'s limits.
- **Right-to-left text.** Places are still measured as prefix widths, so the caret in right-to-left text stands where it stood before,
  which is not always right. Not new. An address off the network is percent-encoded. The status line shows the raw `href`.
- **The 2 s wait.** Not in ordinary use. A share is 2^27 steps, some 5,000 new glyphs at the last review's 27,000 a glyph. Titles,
  address and menus in four DejaVu faces need under 1,000. Each part has its own share. Even a status line of 1,000 different
  characters at 25,000 to 40,000 steps is under one third of its share.

## Findings

### F39. LOW-MEDIUM, hostile fonts in the system folder only. The windowed shell's cells still age every record
`unaos/crates/kernel/src/console.rs:894-917`; `text.rs:571-577`; ui.rs:627-628; trust.rs:170, 201-209.

The shell in a window does not use `draw_char_with`. It calls `text::draw_with` with one character at a time, which is
`Engine::draw_with`, `shape_run` and `asked`. Each visible character is a full question.
- Case: a hostile Inter, struck out. A shell window of 100 by 40 cells, half full, asks 2,000 questions at each full repaint. The
  first wait is over within one repaint, and the first seven (130,000 questions) after 65. So F32's case, eight stalls of some 3.4 s,
  still holds for the console a person uses.
- The papers say that a console's cell is no question (trust.rs:170, `sites.txt`, LEDGER, QUEUE). That is true of the boot-log console
  only. The test `cells_do_not_age_a_record` calls `draw_char_with`, so it does not see this.

Cure: the 1/64 rule above, applied to texts of one character too. At the least, correct the sentence in the papers.

### F40. MEDIUM for AETHER.ELF, not for the kernel. The middle cut can hide the real host
`elide.rs:20-42`; `chrome.rs:2020`; `paint.rs:487`.

`middle` knows nothing of an address. It keeps half the characters from the front and half from the end. User-info stays in the text:
`resolve` keeps what `Url::serialize` writes (main.rs:444; html_core `url/mod.rs:933-945`).

| Address | What is shown |
|---|---|
| `https://bank.example/` and 5,000 characters | `https://bank.example/xxx…xxx`. The host is visible in any window of ordinary width. Good |
| `https://bank.example`, 5,000 characters of user-info, `@evil.example/` | `https://bank.example-xxx…xxx@evil.example/`. The real host is at the end. Better than before |
| the same, then a path of some 100 characters ending in `/accounts/login` | `https://bank.example-xxx…xxx/accounts/login`. **The real host is not shown at all, and it reads as the bank's page** |
| `https://accounts.bank.example.` + 63 letters + `.evil.example/` + a long path | the host is 98 characters. With room for 120, the front half is 60: `evil.example` is hidden |

- The third row was hidden before too: `fit` and the clipped status line showed the front only. What is new is a tail of the attacker's
  choice after the ellipsis.
- The fourth row is worse than at 1483eae0e. There the front had the whole width, so all 106 characters up to the real domain
  were seen. Now a host longer than half the field is cut.
- It holds for the address bar as well as the status line, so it is not only a hint before the click.

Cure: for an address with a host, leave out the user-info, always keep the origin whole, and cut only what follows it. If the
host alone is too wide, cut its LEFT side, so the registered domain stays. Keep `middle` for texts that are no address.

### F41. LOW. The wiring of the long-text cures is not run by any test
`handlers/aether/tests/elf_text.rs`, the last lines of `a_long_text_is_shaped_no_further_than_it_shows`.

The test looks for four strings in `chrome.rs`. If a click left out the `a +` at chrome.rs:1383, or the painter kept an old `from`, the
strings would still be there and the test green. By reading both are right today. Cure: move the arithmetic (place of a click to byte of the
full text) into `elide.rs` as one function, and test it with a text of 5,000 characters scrolled to the middle.

## Guarded files and registry

- Over 48f9cd707..0c13c27ba nothing under `unaos/crates/kernel` changed, `video/text.rs` and `xhci/mod.rs` included. `player.rs`,
  `keymap.rs`, the una-abi crate, quartzite and bandy are not in the diff.
- `kernelwall.registry` differs from 48f9cd707 by one added line (:1282), in the form of its neighbours: ceiling 1,096,791, stated as
  +120,796. That agrees with the last review's base of 975,995. I did not recompute the crate's measured size.

## Not read

- `complex.rs`, `cff.rs`, `cmap.rs`, `glyf.rs`, `var.rs`, `raster.rs`, `layout.rs`, `ot.rs`, the hinters, `cache.rs`: not in this delta.
- `edit_core` beyond `set_cursor`: whether it moves a caret off the middle of a grapheme.
- `chrome.rs` beyond the hunks, the field, the click, copy and paste, and the paint order. History and bookmark pages.
- How often the kernel repaints the shell, the menu bar and the clock: the counts above are for one repaint each, or estimates.
- `text_host`, host Aether, una, midden, lumen and elessar at this sha. The tests beyond those named.
- The exact width of the address field: 120 characters is an example, not a measurement.
