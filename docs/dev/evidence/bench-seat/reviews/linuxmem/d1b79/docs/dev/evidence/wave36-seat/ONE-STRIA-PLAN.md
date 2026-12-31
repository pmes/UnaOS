# One Stria: study and plan (read-only study, 2026-12-01)

Source: a read-only architecture study of `exec-fold3-r11` (90998cbad) and `seat-l1-stria` (a2042ab18).
Nothing was built or run for it. Line numbers are from those two trees.

## Premise (Peter's, not up for debate)

UnaOS is the desktop. Stria is a UnaOS app. There is ONE Stria. GTK and AppKit code exists only so a
UnaOS app also runs on other systems (R104, R26).

## What the study found

1. **The browser already has the right shape.** Aether's engine is shared no_std cores. Its chrome is a
   std-free model kept in `handlers/aether/src/chrome/`. The UnaOS app `unaos/crates/user-aether` links
   that same model by `#[path]` ("the bytes the host compiles, never a copy") and adds only painting,
   input and syscalls. It ships as `/apps/AETHER.ELF`.
2. **A UnaOS Stria app already exists and the editor was never built on it.** `unaos/crates/user-stria`
   (`/apps/STRIA.ELF`, SR139) is a player only: 1,857 lines. When the editor came (NLE6, 2026-10-27,
   commit e5c367291), the UnaOS editor face was put into the kernel's video player instead. The ledger
   row for SR207 records the reasoning.
3. **Much is already shared.** `timeline_core` (no_std) holds the editor state, the one verb dispatch,
   the view geometry, the painter, the drag model and the help phrases.
4. **What is written twice** is the key table, help rows, note wording, press and drag order, the help
   overlay, shuttle, meters and band notes: about 1,770 lines in the kernel's `vplay.rs`. A further
   2,250 lines there are a second render and sound engine beside `handlers/stria/src/nle.rs`.
5. **Measured drift.** `(` and `)`: nudge in the kernel, roll in the face, and the kernel's own roll rows
   can never be reached. `A`: target in the kernel, ripple-all in the face. `E`: clip-off in the kernel,
   export-skip in the face. Thirteen keys exist only in the kernel. A kernel comment claims parity that
   is false.
6. **The face is nearly platform-free.** `nle_face.rs` is about 17,400 lines of non-test code. It imports
   no GTK and no AppKit. About 620 lines touch std, threads, files, time or the bus. `Face` already takes
   abstract events and paints into a plain pixel buffer; 1,375 tests drive it headless.

## Three things UnaOS itself lacks for a real app-side editor

These are facts about the ABI, not opinions. They explain why the kernel looked like the cheaper place.

1. **Window size.** An app's surface is capped at 288x288 on every arch (`FB_WIN_MAX_W/H`,
   `arch/x86_64/memory.rs:520-575`; the comment calls 288 "Peter's signed number"). Aether lives inside
   that too. Kernel windows are not capped. An editor needs a bigger surface.
2. **No modifier keys in app input.** Pointer and key events carry no Shift, Alt or Ctrl field
   (`una-abi/src/lib.rs:397-399`). The editor needs them at the press and for chords.
3. **Memory.** Each app gets a 64 MiB window. The kernel player reads reels of up to 96 MiB whole.

## Why no gate caught it

- `charter-check.sh` checks that each kernel file carries a `CHARTER:` line. It never checks the line is
  true. `vplay.rs` says `CHARTER: Stria — fulfiller` and passes, though the script's own stated reason
  for existing names "a player beside Stria" as the defect.
- `arch-check.py`, `attrkeys`, `verbs` and GATE-FAMILY each look at something else.
- `./arroyo check` does not run Stria's or timeline_core's own test suites at all.
- Nothing compares an app's behaviour across the two rings.

## Plan

Each step leaves everything building.

| Step | What | Removes |
|---|---|---|
| 0 | Kernel parses and builds on the keeper line (in work: branch `exec-keeper`) | — |
| 1 | ONEKEYS: one key table and help rows in the shared core; the kernel deletes its own | EDIT_KEYS, TRANSPORT_KEYS, JUMP_WORDS, kernel help rows |
| 2 | GATE-ONEFACE lands, baseline = today's findings, can only shrink. Stria and timeline_core suites join GATE-HOSTTESTS | new duplication, from that day |
| 3 | ONENOTES: one function gives the note after an edit; both sides call it | the kernel's `edit_*_note` family, about 300 lines |
| 4a-e | FACECORE: a no_std face core holding dispatch, press and drag order, help overlay, shuttle, meters; behind an Input / Effect / host trait | the rest of the kernel's editor face |
| 5 | ENGINECORE: the kernel's render and sound engine moves to a no_std core | the second engine in the kernel |
| A1 | ABI: modifier bits on pointer and key events | — |
| A2 | ABI: app surfaces larger than 288 | — |
| 6 | `STRIA.ELF` gains the editor, built from the same face core. One key script run on both sides must write the same EDL | — |
| 7 | `.edl` opens in `STRIA.ELF`. The kernel's editor mode is deleted. The gate's baseline for Stria reaches zero | all of it |

### GATE-ONEFACE, as a LAWS line could carry it

"An app's behaviour, its keys, verbs, help and notes, has one home, its no_std face core: the kernel
crate names no app's face module, and no other file declares a key or help table over that app's words
(GATE-ONEFACE, `unaos/scripts/oneface-check.py`, in `./arroyo gates`)."

## Risks

- If app surfaces cannot grow past 288, an editor as an app is not usable. A2 is on the critical path.
- The 64 MiB window against whole-file reads. Not determined: whether `demux_core` can open from a reader.
- Two render engines remain after step 5 (host `nle.rs` over `gneiss_pal`, and the new core) until a
  follow-up moves the host onto the core.
- The plain kernel video player is itself a copy of `STRIA.ELF`'s player. Same treatment later.
- Not determined by reading: whether an app can list a directory (needed for image sequences, proxies,
  autosave).
