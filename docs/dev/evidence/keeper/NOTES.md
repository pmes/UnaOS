# KEEPER FOLD (SR10233) — one branch: the keeper's Stria, the VPLAY repair, and the seat line's whole OS

Branch `exec-keeper`, cut at `90998cbad` (exec-fold3-r11). Worktree exec/keeper; a detached copy exec/keeper-check
(at 3c069c133) held the whole `./arroyo check`. Written by the keeper fold executor, 2026-12-01. No push, no QEMU,
no metal, no arroyo test verbs. Trunk on this branch: 6dd74a67a (the commit seat-l1-stria carries); trunk has
since moved (ac5145fec) and was NOT merged here.

Stria is one UnaOS app. Its kernel file vplay.rs holds a duplicate editor face that is to be removed; this branch
made only the reviewed defect fixes (D1 to D4 and three small ones) and the key-table agreement there, and added
no new editor behaviour to the kernel.

## Outcome

- The whole OS type-checks: `./arroyo check` at 3c069c133 (the last commit touching anything under unaos/): 98 of
  98 kernel cfg legs rc=0, GATE-BRACES 516 files balance, x86_64 / aarch64 / bootloader / userspace x86_64 (15) /
  userspace aarch64 (11) / builder legs OK, midden_core and the net / rast host suites OK. rc=1, from host gates
  only (below). No commit after 3c069c133 touches unaos/; `./arroyo gates` re-run at 8b56fd7a0: 25 run, 23 green.
- Host tests: the round eleven suite set 3994 passed, 0 failed (each target WHOLE). The packages the seat line
  brings: 2382 passed, 8 failed, in code byte-identical to the seat line's (below): 2 are literal font comparisons
  and 6 are aether layout or paint asserts whose results depend on the fonts present (corrected by keeperfix SR10234,
  which also ran them on the seat line: the same 8 names are red there). GATE-HOSTTESTS' 21 root crates: 1134 passed, 0 failed after one network test re-run alone.

## Commits (first parent, in order)

| sha | what |
|---|---|
| c57703580 | merge exec-fold3-vplay (1fcf3f472): the VPLAY repair; 1 region (LEDGER), SR10217 in SR order |
| d0e7ce4cc | merge seat-l1-stria (a2042ab18): 29 unmerged files resolved file by file (table below) |
| d5a662e1d | kernel/vplay D1: the dissolve's outgoing clip graded, then cropped (the incoming's and the host's order) |
| aedcfb012 | kernel/vplay D2: a reversed clip at a speed other than 1x plays its reversed read-ahead (at 1x; owed NLE-REVERSE-RATED-SOUND-KERNEL) |
| 496f73fae | kernel/vplay D3: the press order is begin_grab, then the opacity point unless Shift, then begin_with (the host's) |
| cdd597eda | kernel/vplay D4: a pan point drag is taken (SR9134 closed SR9112's reason), no silent refusal |
| 47642e95a | kernel/vplay: the gain keys take schedule::top (the heard clip), as the pan keys do |
| 40d5be9b4 | kernel/vplay: `r` disarms the history jump |
| 3c069c133 | kernel/vplay: `(` / `)` roll as on the host, nudge on `b` / `B`, target on `~` (`A` unbound), clip-off on Ctrl+e byte 0x05 (`E` unbound) |
| 6bb43ffdf | stria: a rate or plan word beside a preset (named or picked) refused by the word typed |
| 95d5a76fb | stria: ExportAgain carries the two-pass plan; export-again replays both passes |
| 70b7d10ce | stria-view: ONE usage text; SCRIPT_WORDS 16 -> 161 rows, arity as a set, the gate in force in `token` |
| 52cb2a144 | stria-view: WITNESS_KEYS + redo, stats; `stats` printed beside `dirty` |
| d7e4b4d2c | nle: tools/nle tables and trunk's pins meet the keeper's verbs (7 red cli tests -> 0) |
| 656f27f26 | stria tests: the face's export usage pin carries trunk's plan words |
| (this) | docs: SR10233 evidence, LEDGER row, SR10217 leg correction, exec-branches line |

## The trial's defects, as the keeper fold met them

1. Plan or knob word beside `--preset` or a picked preset: refused, naming the typed word and the preset (6bb43ffdf;
   tests keeperpresetplan_*). Product choice: refuse, because a preset promises a known output and the user asked for
   two things; the refusal says how to get either (drop the word or the preset; `preset none`).
2. Export-again of a two-pass job: replays the plan (95d5a76fb; test keeperexportagain_two_pass_replays_the_plan,
   red with the plan dropped, green with it).
3. stria-view usage: one text, `usage()`; every die site and `--help` print it (70b7d10ce).
4. SCRIPT_WORDS holds every word the keeper's parser takes, the gate is in force: 161 rows read off the parser by a
   script and checked arm by arm (40 slice arms, 0 missing); trunk's words_parse test now drives an example for every
   row with no `bad token`; the stria-view suite (391 tests, the keeper's own scripts among them) passes. Two
   deviations, named: trunk's pin `key:a:b` refused is turned round (`key::` is the colon key, track-gain-, SR926, and
   the keeper's tests send it); the keeper's `crop-<anything>` prefix arm is narrowed to the eight crop step words the
   face knows (an unknown `crop-x` now reads `bad token` instead of the face's own refusal).
5. WITNESS_KEYS / WITNESS_OPTIONAL_KEYS: WITNESS_KEYS gains `redo` and `stats`; `stats` (always present) moves up beside
   `dirty` so the always-present keys come first (52cb2a144).
6. tools/nle tables: USAGE_LINES 9 (frame), VERB_FLAGS 11 (frame), USAGE_EXAMPLES 9 (stats, marks, frame), help_asked +
   stats / marks / frame (merge d0e7ce4cc). Trunk's tests needed rows where they measure verbs (bare-call rows,
   artefact rows, measured_verb_flags rows for stats / marks / frame), USAGE_FROZEN repinned to the nine composed
   lines, and the two named VERB_FLAGS pins for schedule / render now list `--all` / `--range`, which those verbs read
   (completions offer them). The keeper's --bitrate, --crf and --preset option arms are rewritten `<var> = { .. }`
   (same assignments) so SR1033's source scan can read them, and the export_span line joins the load line.
   `nle frame --help` prints frame's own section under trunk's per-verb help (the keeper's test followed).
7. No function, const or table row is doubled in any merged Stria file (scan against both parents, at the merge and at
   the tip).

## The kernel face's key table (the brief's item, plus the coordinator's list)

`(` / `)` were bound twice (nudge SR986, roll SR9003; first match wins, so roll never fired while the help listed it).
The coordinator's word was the host's meaning: `(` / `)` = roll- / roll+ (the brief's "earlier arc keeps the key" would
have kept nudge). Nudge moved to `b` / `B`, free on both faces (the host nudges with Left / Right, which the Player
keeps for its step seek). `A`: the host's is ripple-all (a face tool the Player has no verb for) and target is
Alt+Shift+A (no byte spells it), so `A` is unbound on the Player and target is on `~` (free on both faces). `E`: the
host's is export-skip (an export-queue word; the Player has no queue), clip-off is Ctrl+e, so `E` is unbound and
clip-off is on byte 0x05 (Ctrl+e as the keyboard's ASCII path spells a control letter; that the Player's door gets 0x05
has not been seen on metal). EDIT_KEYS keeps 75 rows; the help is painted from it.

## Merge 2 resolve table (seat-l1-stria a2042ab18 -> d0e7ce4cc; base c216fc714)


File census against the base: keeper changed 262 files, seat 309, both 36. Seat-only 273 (rule a: seat's), keeper-only
226 (rule b: keeper's). `git merge` (diff3): 29 files unmerged.

Trunk (6dd74a67a, inside seat) changed exactly seven Stria files since its base with the keeper (342421097):
nle_export.rs, nle_face.rs, tests/nle.rs, tests/nle_export.rs, tools/nle main.rs, tools/nle tests/cli.rs, stria-view main.rs.
Trunk changed no timeline_core, demux_core or kernel file. Every other seat-side commit on a Stria file is a Stria
arc twin (bestcode: keeper wins) or a seat repair already ported to the keeper (SR10218..SR10221, SR10173, SR10188)
or superseded by the VPLAY repair (12f67a437, 6622c3d66).

| file | both changed | rule | resolution |
|---|---|---|---|
| handlers/stria/src/nle.rs | yes, 27 regions | d | keeper's whole file (trunk did not touch it) |
| unaos/crates/kernel/src/video/vplay.rs | yes, 27 regions | d | keeper's whole file = the VPLAY repair |
| unaos/crates/kernel/src/video/export.rs | yes, 1 region | d | keeper's whole file (seat side: STRIAEXPORTPRESETSTHREE twin only) |
| demux_core build.rs facts.rs mp4.rs mkv.rs (auto) | yes | d (chapter code) | keeper's whole file (seat: STRIACHAPTERS* twins) |
| demux_core wav.rs | yes, 2 regions | d | keeper's (seat: STRIAWAVVALIDBITSNEXT twin; keeper also has STRIAWAVPARTIAL) |
| timeline_core src/{editor,edl,lib,schedule,seq,view,vmix}.rs, tests/{edl,mix,ops,schedule,seq,transition}.rs | yes | d | keeper's whole files |
| nle_export.rs, nle_face.rs, tests/nle.rs, tests/nle_export.rs, tools/nle main.rs + cli.rs, stria-view main.rs | yes | d | keeper's file + trunk's delta carried by `git merge-file` (ours keeper, base 0df34e068, theirs trial 2ae8f683f = 0df34e068 + trunk + the trial's meeting repairs). 10 regions (1 + 1 + 1 + 6 + 1, listed below; the first cut said 9): |
|  nle_export.rs tail | | | union (keeper's tail blocks, then trunk's) |
|  nle_face.rs tail | | | keeper's blocks, then trunk's SR1076/1091/1093/1095/1097 blocks (trunk's copy of the base comment dropped: keeper's newer text of that comment kept) |
|  tests/nle.rs tail | | | union |
|  tools/nle main.rs, 6 regions | | | `usage()` takes trunk's `None` arg with keeper's comment; completions line trunk's + keeper's `frame ... && !help_asked` and SR10188 comment; pass1_stats calls trunk's lib fn, and the lib fn now builds its encoder through keeper's ONE table `h264_with` (SR10146); help_asked: trunk's verbs + keeper's frame + stats + marks; usage_to trunk's table-driven body |
|  stria-view main.rs tail | | | union |
| tools/nle tables | | d | USAGE_LINES 8 -> 9 (frame row, keeper SR10160 text), VERB_FLAGS 10 -> 11 (frame: --fps --src), USAGE_EXAMPLES 6 -> 9 (stats, marks, frame), help_asked + stats/marks/frame |
| audio_core meter.rs | yes (guarded) | — | both sides byte-equal (STRIALOUDNESSNEXT twin); git's result equals both |
| stria-view Cargo.toml | yes | — | both sides byte-equal |
| prefs_core schema.rs | yes, auto-merged | c (twin) | AUTO-MERGE DOUBLED `stria.recent` (both sides moved it); keeper's whole file taken (same 84 keys on both sides, order differs) |
| docs/dev/PREFS-SCHEMA.md | yes, 1 region | c (twin) | keeper's whole file (seat's says `Rows: 86` against 84 schema keys; keeper's `Rows: 84` matches) |
| docs/dev/LEDGER.md | yes, 1 region | e | union by row: ours 867 + theirs' 30 rows not in ours (159 identical, 0 same-id-different-text); rows ours 1830 / theirs 1410 / merged 2118, none missing, none newly doubled |
| docs/dev/QUEUE.md | yes, auto | e | every line of both parents present, no line more frequent than on a parent |
| docs/dev/blueprint/handlers.md | yes, 1 region (L104) | e | lines 24, 90, 106, 112 seat's (seat-only change). L104: trunk's change is blueprint-dedup.py on the base line (byte-equal, measured); seat's other L104 text is Stria twins; seat-only key NLE-REVERSE-KERNEL = keeper's `NLE-REVERSEKERNEL` with its lost hyphen restored; then blueprint-dedup.py run on the composed line (8 drops, 2 groups refused and left, as the tool does). 119 lines (the first cut said 120), L104 parens +9, one `;;` (keeper's numbers) |
| Cargo.lock | yes, auto | — | no line more frequent than on a parent |

Doubled-definition scan (tools/dupcheck.py) over every merged .rs file: no fn, const/static or `("word", ...)` table row
more frequent than on both parents.

## Host tests

Runner: scratch/keeper/k.t1.sh = round eleven's r11.t1.sh with this worktree and CARGO_TARGET_DIR=target-keeper;
`--no-fail-fast`; every target WHOLE (`running N` = test lines).

| target | keeper r11 | merged tree, first run (k1, at 52cb2a144) | after the fixes (k2, at 656f27f26) |
|---|---|---|---|
| timeline_core | 1613 / 0 | 1613 / 0 | 1613 / 0 |
| stria --test nle | 1377 / 0 | 1392 / 1 | 1393 / 0 |
| stria-view | 380 / 0 | 391 / 0 | 391 / 0 |
| stria --lib | 305 / 0 | 307 / 0 | 307 / 0 |
| tools/nle (cli + unit) | 39 / 0 | 53 / 7 | 60 / 0 |
| stria --test nle_export | 41 / 0 | 41 / 0 | 41 / 0 |
| demux_core | 78 / 0 | 78 / 0 | 78 / 0 |
| stria --test media | 54 / 0 | 54 / 0 | 54 / 0 |
| stria --test audio | 7 / 0 | 7 / 0 | 7 / 0 |
| stria --doc | 0 / 0 | 0 / 0 | 0 / 0 |
| av1_core | 50 / 0 | 50 / 0 | 50 / 0 |
| total | | | 3994 / 0 |

k1's 8 reds were the union's meetings (fixed in d7e4b4d2c and 656f27f26). New here against r11: trunk's 47 Stria
tests (15 nle, 21 cli, 11 stria-view), keeperpresetplan_* (2, lib), keeperexportagain_two_pass_replays_the_plan.

Packages the seat line brings (scratch/keeper/k.trunk.sh, at 52cb2a144; none of their source changed after it):
layout_core 445 / 0, css_core 17 / 0, h264enc_core 144 / 0, hevc_core 182 / 0 (its vectors fetched, sha-checked by
the suite), doc_core 77 / 0, midden_core 42 / 0, palette_core 0 / 0, text_host 85 / 1, aether 1390 / 7. The 8 reds:
text_host `db::tests::resolution_and_fallback_vs_fontconfig` (fc-match family order on this bench) and aether
`aethersee_text_is_measured_with_the_face_it_is_painted_with`, `color_scheme_light_twins`,
`color_scheme_meta_author_root_wins`, `color_scheme_normal_resets_under_dark`, `cssom_minmax_used_shrink_parent_kept`
(76 px against the pinned 66), `submit_caption_paints`, `text_widths_vs_chromium_frozen` (widths against Chromium's
fonts). Of the 8, 2 are literal font comparisons (text_host `resolution_and_fallback_vs_fontconfig`, aether
`text_widths_vs_chromium_frozen`); the other 6 are aether layout or paint asserts whose results depend on the fonts
present (the first cut called all 8 font or fontconfig comparisons). handlers/aether, unaos/libs/web and libs/ are byte-identical to seat-l1-stria's on this branch
(`git diff seat-l1-stria HEAD` over them is empty), so these are not the union's; the wave36 L7 sweep on trunk
records the same class (no Arial / Times / Liberation fonts here, text_host fontconfig). Not re-run on the seat line
by this fold; keeperfix (SR10234, section below) ran them there: the same 8 names.

## Kernel: `cd unaos && CARGO_BUILD_JOBS=6 ./arroyo check`

At 3c069c133 in exec/keeper-check, 2026-12-01T16:14:20Z to 17:35:46Z, rc=1, ran to its final line
(`check FAILED — a host gate is red or missing`), 94377 log lines, the worktree clean before and after.

- 98 kernel cfg legs listed, 98 leg results, 98 rc=0 (the four that compile vplay.rs: x86-zenbook-image, x86-mix-0,
  -1, -2, read off the leg feed: the legs with both `wc` and `videoplayer`).
- GATE-BRACES green; knob coverage, builder wiring, knob-parity, kernel cfg coverage OK; GATE-APPEND OK;
  GATE-SPECROOTS OK.
- Red, with cause:
  - GATE-HOSTTESTS: gneiss_pal `api::claudecode::tests::a_refused_credential_does_not_wait_out_the_cli_retries`
    (`could not start claude: Text file busy (os error 26)`, a race on the test's own script); the step stops at
    that target. Re-run alone, all 21 crates `--no-fail-fast`: 1133 passed, 1 failed:
    `flac_in_mp4_and_matroska_is_exact` (sfx.flac download, curl exit 22: a network fetch failure); that test
    re-run alone: ok. The ETXTBSY test passed in the re-run. Seat's last check had the same gate red from HTTP 429.
  - GATE-FAMILY: `+current`, `+release`, `+sample` (the first cut omitted `+sample`; the seat line's last check names
    the same rows).
  - GATE-ROOTS: crates/user-linux-rust named by no leg (same as the seat line).
  - gates 22 of 25 at 3c069c133: status, deps (inherited: red on the seat line and on trunk) and blueprint (the
    union's: SR717's clause twice on L104; fixed in 8b56fd7a0; `./arroyo gates` at 8b56fd7a0: 23 of 25, blueprint
    findings=0).
- charter, arch, attrkeys, appearance and verbs are green here (the seat line's L2 fixes came in with the merge);
  status and deps stay red as on trunk; the cloud seat is fixing trunk's set, so none of them is touched here.

## LEDGER

Row SR10233 (owner `rmbp`, one the gate allows). The ledger gate refuses the `Stria` owner the Stria rows carry:
1051 rows of docs/dev/LEDGER.md have owner `Stria` on this branch (counted, not edited). SR10217's text said
x86-zenbook-image is the one leg with `videoplayer` that compiles vplay.rs; corrected in place (x86-mix-0, -1, -2 too).
ledger-check.sh with MERGE_HEAD set at merge 2: FOLD SHAPES 0, row continuity 0. The seat's S table had five blank
lines inside it (825, 836, 869, 987, 1043) that cut the gate's read short (2341 rows read); removed in the merge,
3656 rows read. 24 ids doubled on trunk itself stay doubled (none newly doubled). Branch registered in
docs/dev/exec-branches.txt as IN-FLIGHT (cut 90998cba).

## Not run

No QEMU, no metal, no card, no serial, no `./arroyo test` / `test-arm` / `kernel8-test` / `foldleg` / `twoboot`
(the owner's order tonight). No tegra-polarity or strict check. The kernel face's changes are type-checked only.
No push.

## 2026-12-01 — keeperfix (SR10234): three reviewed defects, the slips, the seat-line run

Written by the keeperfix executor on exec-keeper (base 9310d7760). An independent measure of the keeper fold found three
defects and four slips; the slips are corrected in place above (8065e79eb). No push, no QEMU, no metal, no arroyo test
verbs. Stria is one UnaOS app; vplay.rs's editor face is a duplicate to be removed, and only the listed label was fixed there.

| sha | what |
|---|---|
| 8a45472dc | D-A kernel/video: help_rows labels a control byte 0x01..=0x1A `Ctrl+<letter>` (clip-off's 0x05 shows `Ctrl+e`, was a raw control character); Delete / Backspace kept |
| d7ab48c41 | D-B stria: preset_plan_refusal and picked_preset_words read ONE rule, picked_preset_in_force; the export usage puts `--preset` and the rate and plan words in one `[a \| b]` group |
| 4c426b785 | D-C stria-view: `key:` takes exactly one key name (arity KEY), the bare `:` included; `key:a:b` refused again, trunk's assert restored |
| 8065e79eb | docs: the slips (handlers.md 119 lines, GATE-FAMILY +sample, 10 regions, the 8 reds named right); stria-witness.md §4 names KEY |

Tests and go-red, each on this tree:
- D-A: the kernel crate has no host test; a const block at vplay.rs's tail holds every EDIT_KEYS byte, HELP_KEY and every
  TRANSPORT_KEYS label to a readable label at compile time and pins `ctrl_letter(0x05) == b'e'`. Go-red: clip-off's row
  mutated to 0x1B, the x86 kernel check with the x86-zenbook-image features (wc, videoplayer) fails E0080 "an EDIT_KEYS
  byte has no readable help label"; restored, rc=0.
- D-B: the unit pin that held the over-refusal (`bitrate 400 two-pass` + picked proxy refused) now expects None, beside
  bare `aq` / `two-pass` refused and `out bitrate 400` None; keeperfix_picked_preset_one_rule holds both readers to one
  answer over ten word shapes; tests/nle.rs keeperfix_picked_preset_plan_words_follow_the_preset_rule: `web` picked,
  `export aq` refused naming aq with nothing started; `export <dir> bitrate 400` taken, result `h264 + wav` (not web's
  aac), video.mp4 byte-equal to the same words with no preset picked, export-preset save notes settings no knob preset
  names. Usage pins updated (striafaceusageexact_export_usage_is_the_tables; the presets usage line). Go-red: the old
  rule put back reds three tests.
- D-C: restored `script_word("key:a:b").is_none()` with trunk's text, `script_word("key::") == Some(("key:", 1))`,
  `key:::` / `key::a` / `key:a:` refused, and at the parser `token(face, "key:a:b")` refused, `token(face, "key::")`
  taken. Go-red: the row put back to REST reds the gate test on the restored assert. rawkey: / emptykey: keep REST.

The 8 seat-package reds on the seat line. Detached worktree at a2042ab18 (seat-l1-stria), the same toolchain pin
(rust-toolchain.toml identical, nightly-2026-10-26), its own target dir, `cargo test -j6 -p text_host --no-fail-fast`
and `-p aether --no-fail-fast`, each to its end: text_host 85 / 1, aether 1390 / 7 (1398 test lines, WHOLE). Failing
names compared with the keeper's: identical sets. Also red on the seat line, same names: text_host
`db::tests::resolution_and_fallback_vs_fontconfig`; aether `aethersee_text_is_measured_with_the_face_it_is_painted_with`,
`color_scheme_light_twins`, `color_scheme_meta_author_root_wins`, `color_scheme_normal_resets_under_dark`,
`cssom_minmax_used_shrink_parent_kept`, `submit_caption_paints`, `text_widths_vs_chromium_frozen`. An environment condition
of this bench: the run prints `[fonts] generics os=linux sans=none serif=none mono=DejaVu Sans Mono ui=none`; text_host's
Linux generics want Arial (sans-serif) and Times New Roman (serif), with Arimo / Liberation Sans and Tinos / Liberation
Serif as the metric-equivalent class, and `fc-list` here has none of the six; the fontconfig test fails on fc-match's
family order (Noto Sans, DejaVu Sans, then DejaVu Sans Mono where text_host's model gives Noto Sans Adlam). The worktree
is removed.

Host suites on the final source (runners = the keeper's k.t1.sh / k.trunk.sh with an own output dir), `--no-fail-fast`,
every target WHOLE:
- k2's set (tag f2): 3996 passed, 0 failed (timeline_core 1613, stria nle 1394, stria-view 391, stria lib 308, nle cli 60,
  nle_export 41, demux_core 78, media 54, audio 7, doc 0, av1_core 50). Against k2's 3994: +1 lib, +1 nle (the new tests).
- kt1's set (tag ft1): 2382 passed, 8 failed; the failing names are kt1's 8, the same set. No network failure.

`cd unaos && CARGO_BUILD_JOBS=6 ./arroyo check` at 8065e79eb, worktree clean before and after (0 lines of `git status
--short`), 2026-12-01T18:37:51Z to 19:52:48Z, rc=1, ran to its final line (`check FAILED — a host gate is red or missing`),
94317 log lines:
- 98 kernel cfg legs listed (88 board + 10 x86 pairwise-mix), 98 leg results, 98 rc=0. GATE-BRACES: 516 .rs files
  balance. x86_64 OK, aarch64 OK, userspace aarch64 OK (11), net / rast and midden_core host suites OK, mbench 55/55.
- Red, every one inherited (named, not fixed: the cloud seat fixes trunk's gates):
  - GATE-HOSTTESTS: gneiss_pal `api::claudecode::tests::a_refused_credential_does_not_wait_out_the_cli_retries`,
    "could not start `claude`: Text file busy (os error 26)" (109 passed, 1 failed; the step stops at that target).
  - GATE-FAMILY: `+current`, `+release`, `+sample`.
  - GATE-ROOTS: crates/user-linux-rust named by no leg.
  - gates 23 of 25: status (`rows=417 ... -> FAIL`) and deps (`90 crates, 24 failing`).
