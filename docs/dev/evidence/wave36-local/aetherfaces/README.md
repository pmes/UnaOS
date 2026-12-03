# AETHERFACES (LEDGER SR10252) — evidence

Branch `exec-aetherfaces`, cut `99a98dab6` (exec-keeper-trunk). Commits: `830d41823` (the two tables, the builder, the
apps, the witnesses), `2499b1874` (the one face reader). Design and its two measures: [design.md](design.md)
(first MEASURE: FAIL on the script-face licence path; second: PASS).

## 1. What an image carries, and from where

| face | role | source on this build host | source with the host's font dirs unreachable |
|---|---|---|---|
| InterVariable.ttf | Sans | repo `fonts/inter/`, pin MATCH | the same file, same sha256 |
| JetBrainsMono-Variable.ttf | Mono | repo `fonts/jetbrains-mono/`, pin MATCH | the same |
| NotoSans-Variable.ttf | Fallback | repo `fonts/noto-sans/`, pin MATCH | the same |
| NotoSansArabic / Hebrew / Devanagari / Thai | Script (optional, R85 item 12) | `/usr/share/fonts/truetype/noto`, licence `/usr/share/doc/fonts-noto-core/copyright` | absent, named on the banner |
| NotoSansCJK-Regular.ttc | Script (optional) | absent on this host | absent |
| DejaVu (6 files) | — | no longer staged (not vendored, no licence in `fonts/`) | — |

Builder output: [tip3-builder-fonts.txt](tip3-builder-fonts.txt) (a `./arroyo test` build) and
[unreachable-builder-fonts.txt](unreachable-builder-fonts.txt) (package-only, `UNAOS_SCRIPT_FONT_HOST_DIRS=<empty dir>`,
`UNAOS_FONT_DIRS` unset): the three UI rows are byte-identical (same digest over `file bytes sha256`). Manifests:
[tip3-data-MANIFEST.txt](tip3-data-MANIFEST.txt), [unreachable-data-MANIFEST.txt](unreachable-data-MANIFEST.txt).
At the cut the same build staged 13 faces, 10 of them from `/usr/share/fonts` ([base-builder-fonts.txt](base-builder-fonts.txt)).
A missing, unlicensed or off-pin vendored face refuses the build (builder test `missing_vendored_face_refuses_the_build`).

What an image loses without DejaVu: [coverage.txt](coverage.txt) — 2566 DejaVu Sans code points no vendored or
Noto script face covers (Braille, Canadian syllabics, Georgian, Armenian, symbols, dingbats, math, arrows); no
non-ASCII character in a string literal of the kernel or the user-* crates falls outside the vendored set except the
`tests glyphs` script lines, which the optional Noto faces cover.

## 2. What serif, sans and mono draw with (the wire)

`:: AETHER: families -> PASS str=Hamburgefonstiv px=16 serif=serif:sans:inter:128.96 sans-serif=sans:sans:inter:128.96
monospace=mono:mono:jetbrains-mono:144.00 serif_face=owed ::` and `families-named … times=serif:sans:inter:128.96
arial=sans:sans:inter:128.96 courier=mono:mono:jetbrains-mono:144.00` (tip3, tip4). Two faces, not three: no serif face
is vendored, so the Serif role draws `Engine::draw_role`'s stand-in, Inter (AETHERFACES-SERIF owed).

## 3. Pinned numbers, base (`99a98dab6`) vs tip (`2499b1874`), x86 aether lane

| witness | base | tip | right by the rule? |
|---|---|---|---|
| start | `font=dejavu-sans font_kib=2095 faces=4` | `font=inter font_kib=2376 faces=7 face_names=inter+jetbrains-mono+noto-sans+noto-arabic+noto-hebrew+noto-devanagari+noto-thai` | yes: the table's rows on the volume |
| justify (200px fixture) | `lines=2 right=200.05 box=200.00 gaps=5 gap=2.88` | at 200px (tip1): `gaps=6 gap=0.07 right=200.45` — seven words fit, a 0.07 px share an unjustified line also passes | the rule holds but the fixture lost its teeth; moved to 190px |
| justify (190px fixture) | — | `lines=2 right=190.39 box=190.00 gaps=5 gap=2.86 spread=0.73` | yes: line 1 ends 0.39 px from the box edge, share 2.86 (host-side measure: natural 175.71 px) |
| justify-paint | `runs=6/6 ink_r=200 box_r=200 find=28..92 plain=0..49 plain_ink=50` | `runs=6/6 ink_r=189 box_r=190 find=25..88 plain=0..47 plain_ink=47` | yes: ink ends within [box_r-3, box_r+1] |
| page welcome.html | `painted=13112 lines=57 doc_h=949 ms=332 start_ms=505 heap_kib=4445` | `painted=13194 lines=56 doc_h=942 ms=638 start_ms=933 heap_kib=4565` (tip3) | lines / doc_h follow Inter's narrower advances; layout time about doubled under TCG |
| fixed / radius / wheel w1 | unchanged | unchanged | no text in the measured boxes |
| pdf | `pages=2 page=1/2 dpi=88 painted=9332` | tip1 `painted=9310`; tip2-4 the step never ran | see §4 |
| `[kfont] load` | `faces=11/14 font_kib=4530`, chain `inter>noto-sans>dejavu-sans>font8x8` | `faces=7/8 font_kib=2376`, chain `inter>noto-sans>font8x8` | yes |
| MIDDEN start (app lane) | `font=dejavu-mono font_kib=335` | `font=jetbrains-mono font_kib=296` | yes |

Captures: [base-aether-wire.txt](base-aether-wire.txt), [tip1-aether-wire.txt](tip1-aether-wire.txt) (830d41823 before
the 190px fixture and the reader), [tip2-aether-wire.txt](tip2-aether-wire.txt) (830d41823),
[tip3-aether-wire.txt](tip3-aether-wire.txt) and [tip4-aether-wire.txt](tip4-aether-wire.txt) (2499b1874),
[base-apps-wire.txt](base-apps-wire.txt), [tip-apps-wire.txt](tip-apps-wire.txt). Each carries its KELF line and the
mbench verdict over `scripts/specs/x86-aether.spec` as of 2499b1874.

## 4. What is red, and whose

- Every capture, base included: mbench's default `-> FAIL` / `FAIL ::` forbids (BATTERY, BRIGHTKEYS, BEZEL, PUMPWEDGE,
  VERDICTS, HELPVERB, … and `AETHER: clip -> FAIL reason=refused`, `AETHER: net … reason=dns`): the lane is red at the cut.
- Base only: the second AETHER.ELF start read DejaVu SHORT and drew the bitmap grid (`font=font8x8 font_why=parse`),
  so its `justify-paint -> FAIL`. tip2 showed the same short read on the first start (`face_names` without
  jetbrains-mono, families FAIL — the witness caught it); `2499b1874` reads a face whole (`font_core::ui::read_whole`)
  and refuses a short one (`sfnt_whole`); tip3 and tip4 load seven faces on both starts.
- Tip (tip2, tip3, tip4): the drive's PDF step (and on tip4 the second panel wheel) never lands. The drive's tab-close
  step reaches the wire at line 1827 on the base, 2094-2167 on the tip, next to the boot's window-storm fixtures
  (`:: WINTITLE-SECONDTENANT` at 2126-2143); on tip1 the PDF step ran after the storm (line 2635) and passed. The drive
  is slower because every AETHER.ELF layout is about twice as slow with the variable faces under TCG. Owed:
  AETHERLANE-ISOLATION (the drive's keys pushed during the window-storm fixtures are lost) and AETHERFACES-VARSPEED.

## 5. Tests and mutations

`cargo test -p font_core --test aetherfaces` (8), `cargo test -p layout_core --test aetherfaces`, `cargo test -p
layout_core -p svg_core` (all green), builder `cargo test --release kernelfont_tests` (4), host `cargo test -p aether
--lib font_family` (11 pass; `audit_text_font_family_serif_differs` and `audit_text_font_family_system_ui` fail, both in
the cut's own failing list, docs/dev/evidence/keeper/NOTES.md). Mutations, each red then reverted: [mutations.txt](mutations.txt).

## 6. Agreement with the host lib tests' font set (SR1303, origin/exec-rmbp-aetherfonthermetic e608224b2)

That branch's `TEST_GENERICS` (handlers/aether/src/fonts/mod.rs, about :847, `#[cfg(test)]`) maps serif, sans-serif,
cursive, fantasy, system-ui (and `sans`) to Inter Variable, monospace to JetBrains Mono, sans-serif then Noto Sans; its
`stacks_resolve_like_chromium` adds the standard font and an unknown family as Inter Variable. The one table here says
the same for the vendored set: `font_core` test `agrees_with_the_host_test_generics` resolves each keyword through
`Generic::role`, `Engine::draw_role` and the role's row, reads the face's name-table family, and asserts those
names (a mutation saying serif is Noto Sans goes red). `TEST_GENERICS` is not on this branch's base and is not moved.

When the branches meet: keep `TEST_GENERICS` a literal (the oracle's `runtime.js` `readGenerics()` parses its text),
and add beside it a `#[cfg(test)]` test that, for each row, takes `font_core::ui::Generic::parse(key)` (the `sans` row:
`Role::Sans`), draws the role through `Engine::draw_role` over the vendored faces, and asserts the row's FIRST family
equals `font_core::name::family` of that role's `font_core::ui::primary_row` face — so the const can never fork the
table. If the const is ever generated instead of written, its text changes and `readGenerics()` must change with it in
the same commit.


## 7. AETHERFACES2 (LEDGER SR10255) — the review's D1-D11, built

Design: the second pass's `design.md` (MEASURE: PASS, measurer ac337b158c9313fd9), answering the independent review of
1f053f240 (REVIEW: FAIL, D1-D11). One commit per item on exec-aetherfaces after 1f053f240, each with a body and
`./arroyo gates` before it (every time `GATES: 25 run 24 green -> FAIL`, the one red row `gate=deps rc=1 deps-audit
--check (policy any): 90 crates, 25 failing`, red at the cut). Files under [v2/](v2/).

### 7.1 What a person sees differently

| item | what changes for a person | named test / witness | mutation (red, then restored) |
|---|---|---|---|
| D7 speed | AETHER.ELF lays a page out about twice as fast as at 1f053f240 on the host bench; the paint re-uses the layout's shaped runs | font_core tests/shape_cache.rs (7), tests/speed.rs | 6 of 6 red ([v2/mutations.txt](v2/mutations.txt)) |
| D1 font dir | a root whose /system/fonts holds no Inter (an older set) no longer puts the desktop on the 8x8 bitmap: the next dir (the card at /boot) is tried | lane `[kfont] load` line | §7.3 |
| D3+D9 one chain | MIDDEN.ELF and UNA.ELF draw a line holding Greek, Cyrillic, accented Latin, Hebrew, Arabic, Devanagari or Thai through Noto (was .notdef boxes past JetBrains Mono); Una's editor and both scrollbacks keep UTF-8 instead of '?'; PDFs and host SVGs pick their fallback faces by the same family rule | font_core `one_chain_eager_and_lazy`, [coverage-after.txt](coverage-after.txt) | chain rows appended at the end -> red; load_chain without the chain -> red |
| D2 Settings | the Font row offers sans and mono (serif did nothing: no serif face) | font_core `ui_families_offered_are_the_filled_roles` | offer every word -> red |
| D4 readers | font_core reads no files; each app reads with its own reader (AETHER.ELF's corrected, §7.2) | lane start lines | not run (§7.2) |
| D10 names | `font-family: 'Encode Sans', sans-serif` draws Inter, not JetBrains Mono; "Monotype Corsiva" is no longer mono | font_core `named_family_role_whole_words` | substring matching back -> red |
| D5/D6 lanes | the Midden, Una and Lumen fixtures run after /apps is mounted; the browser drive refocuses its window per step and waits for the window battery; `wheel` FAILs without a scroller | four-app lane, §7.3 | — |
| D8 builder | the CJK face ships the CJK package's licence; a vendored face without LICENSE refuses the build (now tested); the pins header and banner say what happens | builder `cjk_face_takes_the_cjk_licence`, `missing_licence_refuses_the_build` | 2 of 2 red |
| D11 | the agreement test's doc says it checks a literal copy, not the other branch | — (comment only) | — |

### 7.2 Corrections to the design, made while building (each in its commit body)

- **D4, AETHER.ELF's reader.** Built as designed (read on until a chunk of 0, no retry), the x86 aether lane at
  d6b366d4b started AETHER.ELF on the bitmap grid: `:: AETHER: start … font=font8x8 font_why=parse ::`
  ([v2/tip-aether-d6b366d4b-wire.txt](v2/tip-aether-d6b366d4b-wire.txt)). `sys::read_file`'s other exit returned a chunk
  that FAILED after the first as `Ok(short)`; the face was refused by `sfnt_whole`. Commit 6868940f0: such a chunk is
  asked again at the same offset twice, then its error is returned, never a truncated file (the policy font_core's
  deleted `read_whole` had; owed: drop it when exec-readside's kernel retry lands). Not mutated on a lane: the failure is
  intermittent, one run cannot be guaranteed red. The base shows the same refusal: its first AETHER start in each lane
  is `font=font8x8 font_why=parse` before the DejaVu start (v2/base-aether-99a98dab6-wire.txt). That run also ran out
  of its wall; that is the separate stall of §7.3, not the read.
- **D4, the other three readers.** The four-app lane at 0d90fbbd4 started MIDDEN.ELF on the bitmap grid
  (`font=font8x8 font_why=absent font_code=-5`, EIO from a 4 KiB-chunk reader while the block layer was busy).
  a9de6bcb4: Midden's `fsio::read_from`, Una's `fs::read_file` and Lumen's closure (now a loop over
  `files::path_read`, because `files::read` returns a short count when a later chunk fails) retry the same way;
  AETHER.ELF also retries a first-chunk EIO / EAGAIN. At a9de6bcb4 MIDDEN.ELF starts on JetBrains Mono.
- **D1, one comment line.** The D1 commit also reworded text.rs:412 (FACE_MAX's doc), a line the design does not list;
  0d90fbbd4 put it back byte for byte.
- **D2, the schema document.** prefs_core's schema_gate compares docs/dev/PREFS-SCHEMA.md with the generated one; it was
  already stale at the cut (both schema_gate tests red at 99a98dab6); regenerated in d6b366d4b.
- **D6, a bound.** `aether::boot_held` waits for the window battery at most 120 s from its registration (a battery that
  never runs must not hold the drive forever).
- **D9, two text_host tests** asserted the old answer for a keyword with no OS row ("the keyword itself"); they now
  assert the role row (math -> Times on macOS, ui-monospace -> Monospace on Linux), the designed behaviour.
- **D7 tests.** The first D7 commit's tests let five of six mutations survive (a wrong gate offset turns a gate into "no
  gate"; the vendored faces have no coordinate-dependent features; no hash collision happens on the corpus; a 1.0001
  scaling is under a rounding step). 73270922b adds a test per mutation (gate count; a synthetic context-format-3 GSUB;
  font_core's FeatureVariations probe on a vendored face; delta_scaled bit for bit; a forced run-key collision through
  a doc-hidden test hook): 6 of 6 red. The first D7 commit was also re-made once: a concurrent mutation run (the
  previous agent, resumed by mistake) had removed the plan key's coordinates at the moment it was staged.

### 7.3 The x86 lanes (headless QEMU, `./arroyo test 300`, one QEMU at a time, base 99a98dab6 vs tip)

Knobs: aether lane `UNAOS_WC=1 UNAOS_AETHER=1 UNAOS_QEMU_FULL=1`; four-app lane the same plus `UNAOS_MIDDEN=1
UNAOS_UNA=1 UNAOS_LUMEN=1`. Downloads refused (a curl shim on PATH, `CARGO_NET_OFFLINE=true`). Every run, its head,
line count, completion marker and the stall's markers: [v2/lanes-table.txt](v2/lanes-table.txt).

**Four-app lane at a9de6bcb4 (kernel and user sources equal to the final tip's): complete** (`:: zeolite: metrics`
present, 6798 lines; [v2/tip-apps-a9de6bcb4-wire.txt](v2/tip-apps-a9de6bcb4-wire.txt)):

- `:: MIDDEN: start window=0 font=jetbrains-mono font_kib=296 …` and `:: UNA: start window=0 font=jetbrains-mono
  font_kib=296 panes=3 …` (base: both apps SKIP, `MIDDEN.ELF-not-on-the-volume` / `UNA.ELF-not-on-the-volume`);
- `:: MIDDENAPP: … drives=cd:ok,…,pipe:ok -> PASS ::`, `:: UNAAPP: … run=ok -> PASS ::`, `:: DOCKPINS: … -> PASS ::`;
- `:: AETHER: start … font=inter font_kib=2376 faces=7 face_names=inter+jetbrains-mono+noto-sans+noto-arabic+noto-hebrew+noto-devanagari+noto-thai ::`
  (base: `font=dejavu-sans … faces=4`);
- `:: AETHER: families -> PASS … serif=serif:sans:inter … monospace=mono:mono:jetbrains-mono … serif_face=owed ::`;
- the PDF opens: `:: AETHER: pdf -> PASS pages=2 page=1/2 dpi=88 w=245 h=123 painted=9310 bytes=952 ::` and
  `:: AETHERPDF: … -> PASS ::`, with `[aetherapp] refocus step=… owner=1`;
- `[kfont] load dir=/system/fonts faces=7/8 fallback=none scripts_missing=noto-cjk …` (base `faces=11/14`, the DejaVu
  era);
- LUMEN.ELF launches (`[dock] direct app=lumen … -> started`, its window placed, `:: LUMEN: theme …`), but neither its
  `[lumen] first_line_ms=` line nor `:: LUMEN: start …` reached the wire, at 0d90fbbd4 nor at a9de6bcb4 (the serial
  mirror reports dropped lines in the same run). What Lumen draws is not shown on a lane: open.
- No `:: <APP>: chain …` line: the lanes draw ASCII, the lazy chain was not needed (what it covers is
  coverage-after.txt and font_core's `one_chain_eager_and_lazy`).
- FAIL shapes on the tip and not the base (digits folded): PUMPWEDGE `last_step=u-probes`, SNDRAIN, the `[wc-d] verify`
  family (present at the base with other checksums). None names a font, a reader or the drive.

**Aether lane: no complete run on the final kernel.** At the base 99a98dab6: 3 complete of 3 (two on 12-02, one
today). On this branch since d6b366d4b: 1 complete of 6 (0d90fbbd4). The five that ran out of the wall share one
signature: U6gx (the UnaFS owner/grants fixture) prints its opening line and never its verdict;
`:: DIMIDLE: … woke_at_ms=0 wake_key_swallowed=0 -> FAIL ::` (its owed key never drained); no `[clickroute]` (the window
battery never runs), no `[kfont] load`, no `:: zeolite: metrics`; the kernel keeps printing `[sertx]` / `:: SERIAL:`
lines until the wall. Before the stall each of these runs prints the font facts: the 7-face AETHER start, families
PASS, the page, `:: AETHER: pdf -> PASS … painted=9310 ::`, AETHERPDF PASS, AETHERAPP PASS (a9de6bcb4:
[v2/tip-aether-a9de6bcb4-wire.txt](v2/tip-aether-a9de6bcb4-wire.txt), [run 2](v2/tip-aether-a9de6bcb4-run2-wire.txt)).
The four-app lane on the same tree completed both times. The earlier SR10252 capture tip4 (2499b1874) also lacks
`[kfont] load`, which fits the same stall but is not shown. Tried: 91d44984f and 796ee03c0 held the drive until
after the window battery (the base's order). At 796ee03c0 the drive ran after U6gx and the run still stalled. The base's first run also had
AETHERAPP before U6gx and completed. So the order is not the cause; 759010fa7 took both back. Cause not found: owed
(AETHERFACES-LANESTALL in SR10255).

Page time on the lane (`ms` / `start_ms`, same image, QEMU, other seats' runs on the host): base DejaVu 839/1039 and
630/691; tip 0d90fbbd4 661/1220, 862/1480, 495/621; a9de6bcb4 351/607 (four-app lane), 239/345 and 267/375 (aether
lane, stalled later). Noisy, no claim either way from the lanes; the host bench is §7.4.

Not run: the D1 mutation on a lane (a font dir without Inter, expecting the fall-through line). D1 is shown only by
the `[kfont] load dir=/system/fonts faces=7/8` start and its own host-free reading of text.rs.

### 7.4 Speed (D7), host bench, before / after / DejaVu era

`tests/speed.rs` (the welcome page's 17 blocks, 167 words, laid out as layout_core's `lines.rs` asks and painted),
fastest of 100 passes, before (1f053f240 + the bench) and after binaries alternating, 3 rounds, load 6.4-6.5 on 20 cpus
([v2/speed-ab.txt](v2/speed-ab.txt)):

| | words-measure us/page | page load us |
|---|---|---|
| before (Inter, 1f053f240) | 2728-2792 | 7365-7518 |
| after (Inter) | 947-1321 | 3435-4727 |
| DejaVu era (before-engine, host DejaVu) | 1097-1120 | 3650-3718 |

Words-measure is now at or under the DejaVu era; the whole page is from 6 % under to 29 % over it: not fully met. What
is left (design's measurement): Inter's lookups that do apply (calt, kern with class pair values and device deltas),
per-call overhead and gvar rasterization. Owed: AETHERFACES-VARSPEED2. Correctness: the engine's shaped output hash
over 56360 glyphs, `0x193268bd7c27f065`, equals the hash the same test prints at 1f053f240, rerun here
([v2/shape-hash.txt](v2/shape-hash.txt), with the base copy of the test, [v2/shape_cache-base-copy.rs.txt](v2/shape_cache-base-copy.rs.txt)).

### 7.5 Host tests, losses, hand-backs

Host tests, `--no-fail-fast`, after every item (logs in the seat's scratch, numbers here). font_core (all its tests):
green but `raster::coverage_integrates_to_the_outline_area`, red at 1f053f240 too. text_host: 85 pass, 1 red
(`resolution_and_fallback_vs_fontconfig`, red at the base, 85/1 there too). prefs_core: `the_table_is_sorted_unique_and_well_formed` red
as at the base. builder: 8 of 8. aether `--lib` on the tip: 3426 pass, 42 red, 1 ignored; each of the 42 is named in
docs/dev/evidence/keeper/NOTES.md; the full suite was not run at the base on this machine (the filtered font set,
26 tests, passes at both).

Lost, stated (coverage-after.txt): against DejaVu, MIDDEN.ELF and UNA.ELF gain (5118 code points with the chain, 3321
with DejaVu Sans Mono); AETHER.ELF and LUMEN.ELF lose (5267 vs 6090 / 5969): SMP symbols, Canadian syllabics, Braille,
misc symbols, dingbats, math, arrows, Armenian, Georgian. No face of the table covers CJK (no CJK face on this build
host), Hangul, Yi, Mongolian, the Indic scripts but Devanagari, Ethiopic. Serif draws Inter until a serif face is
vendored (a download: Peter's). The aether lane does not complete on the final kernel (§7.3).

Hand-back (D11): `TEST_GENERICS` on origin/exec-rmbp-aetherfonthermetic (handlers/aether/src/fonts/mod.rs, §6) cites
layout_core lib.rs:193-204 and txt.rs:132-134 as its source, lines that no longer hold a family table since SR10252;
the D11 doc says the test here checks a literal copy, and names `font_core::ui::Generic` as the table. The citation is
on that branch, not changed here.
