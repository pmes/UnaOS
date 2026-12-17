# STRIA-FACE-FILE-CAP (LEDGER SR1549): nle_face.rs split into nle_face/ along its own block markers

MEASURE: PASS — pure moves at the file's own markers in file order; the compiler's list is the widening (the seat's
conditions: parts at most about 1,100 lines; the last part is the open one; no part names a sibling; `pub(super)` only,
counted per part; the crate's `pub` API unchanged; runners by test path updated).

## The cut (logs/sr1549-parts.txt; split.py, the tool, kept here)

handlers/stria/src/nle_face.rs (21,239 lines) is nle_face/mod.rs (lines 1-412: the header, imports, `Face` and its
fields, the bus face; `Face`'s body stays there so its private fields stay visible to every part) plus 20 parts, each a
contiguous run of whole blocks in file order. The cuts are only at col-0 markers at brace depth 0: a `// ---- NAME` line,
or the opening line of a three-line banner. Each part is at most 1,090 lines plus an 8-line header (a one-line CHARTER
doc and `use super::*;`) and is named after its first block:
gestures, surfaceid, nletransitionface, exportpresets, exportaacbitrate, keymapstore, jklmore, helpmore, ripplethree,
titlestyleface, gotomore, seqholes, exportagain, tracklockall, markselectionnote, gapsnotelen, bindrag,
seqfacedialogscan, seqrelinkdocrel, undostatusjump (805 to 1,091 lines). mod.rs declares each part and re-exports it
(`#[allow(unused_imports)] pub use <part>::*;`, so every `stria::nle_face::...` path resolves as before). Its one new
prose line says a new block goes into the LAST part (undostatusjump.rs) until it reaches the cap, then a new part.

Four commits: dd6909516 holds only the removal of nle_face.rs (a `git add` stopped on a pathspec; that commit does not
build alone and is completed by 9476deebb, history not rewritten); 9476deebb parts 1-5 with the path readers;
c137643cf parts 6-10; e7846dc44 parts 11-15; this commit parts 16-20. Each was tested on the whole stria suite.

## Proof (logs/sr1549-c*-proof.txt; proof.py)

- Line multiset: 19,717 non-blank lines on each side, equal once the visibility tokens are taken out of both.
- Widening: 588 `pub(super)` added over 561 lines, every one in logs/sr1549-c1..c4-widened.txt (the compiler's privacy
  errors resolved one by one by widen.py, three by hand: `BinSrc` and its field, `HostFacts`). Per part (proof's
  token counts, the six below included): surfaceid 69, helpmore 49, exportaacbitrate 46, gotomore 38, exportpresets 35,
  ripplethree 34, nletransitionface 33, jklmore 33, tracklockall 33, titlestyleface 32, exportagain 28, seqfacedialogscan
  28, seqrelinkdocrel 25, seqholes 20, markselectionnote 19, keymapstore 18, gapsnotelen 17, undostatusjump 14, gestures
  12, bindrag 11, mod.rs 0. Many fields were folded onto one line, so a widened field can sit mid-line.
- ONE form beside `pub(super)`: the six items of the test module `playaudio_tests` (`Ev`, `RecordingOut` and its field,
  `face`, `pushes`, `still_at`) were `pub(super)` inside `nle_face::playaudio_tests`, which meant "nle_face". After the
  move the same word means only the part, so they read `pub(in crate::nle_face)`: the reach they had before, narrower than
  `pub(crate)`.
- The crate's API: the 325 `pub` items (fn, const, struct, enum, type, mod, use) are the same names, counted both sides.
- No part imports a sibling by name (every part's only `use super::*`).
- Warnings equal at every commit: stria lib 7, lib test 5, nle 28, nle_export 2.

## Path readers (each changed, each with its go-red, red, restored sha256-identical; logs/sr1549-gored-*.txt)

- tests/onekeys.rs: `include_str!("../src/nle_face.rs")` -> reads every file of nle_face/; go-red: a `fn key_label(`
  planted in a part, red.
- tests/spans_host.rs: `src("nle_face.rs")` -> nle_face/ read whole; go-red: `sources.add(src, b)` planted in a part, red.
- nle/blocks.rs `striaseqdirnames_lists_the_folder`: expects `nle_face` (the directory); go-red: the old name, red.
- Runners naming a face test by path: none (scripts, arroyo, the sheets and docs/dev; the 4,781 mentions in older evidence
  logs are history). oneface-check.py scans `handlers/stria` by directory: its run sees the parts (files 704 -> 709 on
  the split, new 0). Blueprint handlers.md: two anchors re-anchored (`nle_face/mod.rs`, `Face::layout` in
  `nle_face/gestures.rs`, `save` in `nle_face/surfaceid.rs`), the ten prose mentions now name `nle_face/`; 119 lines.

## Runs

Each commit: stria whole (every binary's counts equal to the first commit's run, which equals the cut's run on every
binary both hold; the known red striaentryusage only; both playerface goldens and the file-door comparison among the 10
playerface passes). The arc's suites at this commit: suites.md.

Rows: BP-handlers-4 / BP-handlers-14 kept (a face file's layout only).
