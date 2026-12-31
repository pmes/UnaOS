# STRIAUNITEDK (SR10259) — the kernel's Stria arms execute timeline_core's plan

Branch `exec-striaunited-kernel` from `origin/exec-rmbp-striaunited` 30b243bcb. Code commit 87f80afbb; this file is the evidence commit
after it (docs only). Design and both MEASURE rounds: DESIGN.md. No push, no metal, no device. Written 2026-12-02.

## Step 1: the kernel leg on the united line
At 30b243bcb the x86 kernel `cargo check --release --target ../../x86_64-unaos.json -Z build-std=core,compiler_builtins,alloc
-Z build-std-features=compiler-builtins-mem -Z json-target-spec --features wc,videoplayer,quarry,nvidia-kepler,nvidia-kepler-takeover`
returned rc 0: the merge already carried `Input::Release { x, y, mods: press_mods() }` and vplay.rs calls no other changed core item.
Control: a planted `const _ZZ_PLANT: u8 = "x";` at vplay.rs's tail made it rc 101 (E0308 at vplay.rs:5317). So there was nothing to
commit for step 1. At 87f80afbb the same command is rc 0, 164 warnings, as at the base (none in vplay.rs at either).

## What a person using Stria on UnaOS gets, item by item, and where it is shown
| item | now | shown by |
|---|---|---|
| (a) a key while the help is open | SUPERSEDED by part 2 (cut i: typing narrows the query; see below). Part 1 read: any key the ring sends only dismisses the help (`r` no longer toggles the roll tool under it) | QEMU tip lines 1746-1747 `[nle] edit roll-tool not applied (help hidden)`, `[nleplan] route help=shown key=r dismissed=1 roll_tool=0`; compile |
| (b) the next key after a click / drag / jump / point seek | acts on the frame the picture shows (30000/1001: a click at tick 1 seeks 33 ms, read back tick 1; before: tick 0) | QEMU tip line 1760 `[nleplan] seek click at=1 ms=33 back=1 key=m marker_at_1=1`; host test perform_ms_tick_is_out_ms_inverse (8 rates) |
| (c) `l` | 1x, 2x, 4x, 8x as on the host | QEMU tip lines 1763, 1765 `[nle] shuttle shuttle+ rate=8x`, `[nleplan] shuttle l x4 rate=8x max=8x` |
| (d) a ruler scrub | the picture follows each step (the job restarts at the step on the pass); paused stays paused, playing plays on from the step | QEMU tip lines 1767, 1769 `[nle] drag scrub step at=20 ms=667` (the step given to the pass; no job runs in the fixture, so the restart itself is shown by compile only) |
| (e) the drag's `snapped=` word, the gain line's words | the core's (`perform::snap_word`, `editor::gain_step_word`) | host tests perform_snap_word, striaunitedk_gain_step_word_is_the_step_words |
| (f) every press / move / release / word answer | executed from the core's plan; a release that removes a point saves and restarts | QEMU tip lines 1770-1771 `[nle] drag point removed at=20 undo=2 saved=288`, `[nleplan] point removed saved=1 restart_ms=667`; host tests over every variant; mutations below |
| (g) a press on a long timeline | the onset magnets are refilled only after an edit or a peak-table change | host tests perform_magnets_*; host measure magnets.md |
| `tests nleplan` verdict | `:: NLEPLAN: route=1 seek=1 shuttle=1 scrub=1 point=1 -> PASS ::` (tip capture line 1772; again at 4688 in the second boot) | QEMU |

Still different from the host, each named with its line in docs/dev/QUEUE.md (STRIA ON UNAOS row): `k` / a paused `l` play state, Space /
Left / Right under the help, `tests nle` before the root (it still SKIPs: tip line 981), the paused scrub's sound, a scrub after the end
(all player.rs, guarded, or vplay.rs `snd`); `j` refused, Nx silent, a playing scrub's per-step keyframe stall, the end seek reading end - 1
(platform). Escape does not dismiss the help (a `Faces::Host` row).

## Targeting (NOT YET; kept untouched by the coordinator's word)
targeting.md: 66 ring words reach `EditorState::verb`; 39 that change the timeline today are refused with nothing selected. The lines that
would go are in DESIGN.md's Targeting section.

## Host suites (`--no-fail-fast`, every test target of each crate; scratch runner suites/run.sh)
| crate | base 30b243bcb | tip 87f80afbb |
|---|---|---|
| timeline_core | 1676 / 0 | 1685 / 0 |
| stria (all targets) | 1805 / 0 | 1805 / 0 |
| stria-view | 391 / 0 | 391 / 0 |
| nle | 60 / 0 | 60 / 0 |
Pass-name set diff base -> tip: timeline_core +9 (the 8 face::perform tests and striaunitedk_gain_step_word_is_the_step_words), 0 removed;
stria, stria-view, nle identical. `striaentryusage_bare_word_refused_with_usage` passes on this machine at both shas.
no_std: `cargo check -p timeline_core --no-default-features` rc 0 at both; the kernel legs compile it `default-features = false`. A
`--target x86_64-unknown-none` attempt is rc 101 at both shas (E0463: that target's `core` is not installed for this toolchain): no verdict.

## Mutations (mutations.md): each red, each restored (`cmp` equal to the kept copy)
EnvDel save off -> perform_release_every_arm red; EnvDel seek off -> red; the Toggled arm deleted from vplay.rs `release_arm` -> kernel
check E0004; deleted from perform.rs `released` -> timeline_core E0004; `ms_tick` as the old floor -> perform_ms_tick_is_out_ms_inverse red
(at 1/24, t=1).

## Gates
`./arroyo gates` on the tree before the code commit: 26 run, 25 green; red row `deps` (`deps-audit --check (policy any): 90 crates, 25
failing`), red at the base (no Cargo file touched). `oneface`: findings=20 baseline=20 (the AUDIO_WORDS row out; 21 at the base).
Ledger (`unaos/scripts/ledger-check.sh` from the repo root, non-strict): 2821 findings at 87f80afbb and 2821 at 30b243bcb (3746 / 3745
rows); none names SR10259.

## QEMU (qemu.md)
Run 2 (after the machine's out-of-memory reboot of 2026-12-02 23:51), base then tip, one QEMU at a time, `CARGO_BUILD_JOBS=4`:
both sidecars `mode=full completion=complete`, both banners carry `wc,videoplayer,quarry`. Tip: `tests nleplan` held to the root pass
(line 983), released at 1718, `:: NLEPLAN: route=1 seek=1 shuttle=1 scrub=1 point=1 -> PASS ::` at 1772, and again in the capture's
second boot at 4688 (EDL at `/home`). Base: no nleplan line (the fixture does not exist there). Artifact strings
`[nleplan] route help=shown`, `:: NLEPLAN: route=`, `[nle] drag scrub step at=`: 0 in the base kernel, 1 in the tip's. Both runs
rc=1 from fixtures outside the Player (25 FAIL families each; tip adds DIMIDLE, base has ZOOM; the set moves between runs of one sha:
qemu.md).

## The whole `./arroyo check`: HELD
The whole check on 87f80afbb was running when the machine ran out of memory and rebooted (67 of the 98 cfg legs had returned rc 0;
truncated, so no verdict). By the coordinator's word it is not rerun here: the whole check is owed on the merge of this branch with
SR1312 (origin/exec-rmbp-striaunited2 0274a9afb), which is the kernel leg of record.

## The merge with SR1312 (origin/exec-rmbp-striaunited2 0274a9afb) — the kernel leg of record
- 16f469ee4 merges 0274a9afb with no conflict. Its tree is 0274a9afb plus this directory's NOTES.md and qemu.md. The x86 kernel cargo check is rc 0, with 164 warnings as before.
- ace4e4013 holds the help in a table. `ring_table()` builds `face::HelpTable::ring` once per open EDL into `Edit.help`, over the same predicate: the fold's bytes minus PLAYER_SEEK. `help_over` and `help_show` read `e.help.rows()`; before, the rows were rebuilt on every paint. No kernel test counted help rows or held the old "N more actions" sentence.
- The `tests nleplan` route leg now opens the help with `?` through edit_key and requires the held table to be non-empty.
- The re-targeting code is untouched.
- QEMU lane on ace4e4013 (same knobs, `CARGO_BUILD_JOBS=4`, one QEMU):
  - sidecar `mode=full completion=complete`, sha=ace4e401
  - banner carries wc,videoplayer,quarry
  - serial lines:
    - 1768 `[nle] edit help shown=1 rows=102 cols=1 at=0` (93 action rows + 9 reason rows, SR1312's count)
    - 1769 `[nleplan] help key=? shown=1 held_rows=102`
    - 1787 `:: NLEPLAN: route=1 seek=1 shuttle=1 scrub=1 point=1 -> PASS ::`
  - artifact: `[nleplan] help key=? shown=` 1
  - rc=1 from 27 FAIL families outside the Player (DOCK, LOGINRENDER, STARFIELD are among the moving set named in qemu.md)
- The whole `./arroyo check` on the clean tip ace4e4013, with UNAOS_MEDIA_VECTORS set (nothing downloaded), `CARGO_BUILD_JOBS=4`, 07:20 to 08:50 UTC:
  - 98 kernel cfg legs, every one rc 0 ("kernel cfg coverage OK (98 legs)")
  - GATE-BRACES: 516 files balance
  - x86_64 OK, aarch64 OK, bootloader OK (aarch64 compiles none of the EDL editor code: x86_64-only cfg)
  - userspace x86_64 OK (15 crates), aarch64 OK (11 crates)
  - GATE-HOSTTESTS: host suites green (root workspace 20 crates, kernel workspace net and rast); 115 `test result: ok`, 0 FAILED
  - check rc=1 from one red gate, `deps` ("deps-audit --check (policy any): 90 crates, 25 failing"), which is red at the base too; no Cargo file is touched. The other 25 gates are green, oneface 20/20.

## Part 2: the kernel face adopts SR1316-SR1318 (origin/exec-rmbp-striafacehelp ebd115433)
The merge and design commits:
- 4fb324394 merges ebd115433 with no conflict. vplay.rs matches on face::Input nowhere, so the new variants need no arm. Kernel check rc 0.
- 911546b7e is the design, DESIGN-FACEHELP.md: `MEASURE: PASS`, measurer ab8224445b7013637, with its five minor points taken.

The cuts, each its own commit, and what a person using Stria on UnaOS gets:
- **(i) 0fb0942e2, the help: SR1316's `face::HelpState` in Edit.**
  - What changes: while the help shows, a typed character narrows its rows, BackSpace widens them, and Return or a chord closes it. A band press is taken and its release closes the help. `?` closes it through the core's route. Before, any key closed it.
  - Every key, band press and band release now walks `face::dispatch` over `face::ORDER`.
  - Shown by QEMU, b5961035d serial:
    - 1773 `[nleplan] help key=? shown=1 rows=102 held_rows=102 z: shown=1 query=z rows=9 backspace: query=- rows=102 r: roll_tool=0 ?: shown=0`
    - 1778 `[nleplan] help press: taken=1 shown=1 release: shown=0 seek=0 return: shown_before=1 shown_after=0 playhead=0`
- **(ii) 539de6a61, the entry line: SR1317's `face::EntryState` in Edit. Before, there was no entry line on UnaOS.**
  - What changes:
    - On UnaOS today NO key opens the entry line (every `enter` row is Faces::Host, keys.rs:273-276; QUEUE NLE-KERNEL-ENTRY-OPENER). So the entry line, `help <q>` from it and every typed word are unreachable on metal. Everything below is reached only by `tests nleplan`, which opens the line by calling `edit_entry_open`.
    - Once open, the line types. The core's hint names the matches, and Tab completes.
    - Return runs the line through the word road (a split: one clip more, saved, restarted).
    - A non-word gets the core's note. Escape closes the line.
  - Shown by QEMU, serial:
    - 1796-1810: the `[nle] entry` lines
    - 1811 `[nleplan] entry open=_ typed=spl_ hint=4: split split-all split-sel tab=split_ return: restart=1 closed=1 clips=2->3 saved=1 qz: note=qz: not a face word escape: closed=1`
  - The ring door answers no `enter` row (Faces::Host), so the fixture opens the line through the fn the Route::Entry arm calls. Even with an opener, player.rs takes Space / Left / Right first (QUEUE NLE-KERNEL-TYPING-DOOR).
- **(iii) b5961035d, the history note: SR1318's `face::history_word` / `history_note` / `history` / `stack_note`.**
  - What changes:
    - `h` shows the core's history note on the band (undo entries plus the redo part).
    - The next key clears it and still runs.
    - `history 0` gets the core's refusal.
    - The stack note is shown when no note stands.
  - Shown by QEMU, serial:
    - 1812 `[nle] note history: 3 split | 2 (unnamed) | 1 mark`
    - 1813 `[nle] history note cleared`
    - 1827 `[nleplan] history h: note=history: 3 split | 2 (unnamed) | 1 mark undo=3 key=l: cleared=1 rate=2x history 0: note=history: "0" is not a count 1..=256 stack=none`
  - The pointer pick never lands on UnaOS: the Role::Tracks band has no message row (QUEUE NLE-KERNEL-MESSAGE-ROW). The stack note's paint (three layers or more) is shown by compile only.
- 663ed2e62: QUEUE, the two owed items.

Verdict, QEMU lane on b5961035d (same knobs, `CARGO_BUILD_JOBS=4`, one QEMU):
- Sidecar `mode=full completion=complete` sha=b5961035; banner carries wc,videoplayer,quarry.
- Serial line 1828: `:: NLEPLAN: help=1 seek=1 shuttle=1 scrub=1 point=1 entry=1 history=1 -> PASS ::`.
- Artifact strings `[nleplan] help key=? shown=`, `[nleplan] entry open=`, `[nleplan] history h: note=`, `[nle] entry accept line=`, `[nle] history note cleared`: 1 each.
- rc=1 from 27 FAIL families outside the Player.
- Full capture: qemu-part2.md.

Whole `./arroyo check` on the clean tip 663ed2e62, with UNAOS_MEDIA_VECTORS set (nothing downloaded), `CARGO_BUILD_JOBS=4`, 09:38 to 10:58 UTC:
- 98 cfg legs, every one rc 0.
- GATE-BRACES: 516 files balance.
- x86_64 / aarch64 / bootloader OK; userspace 15 + 11 crates OK. aarch64 compiles none of the EDL editor code (it is `cfg(all(target_arch = "x86_64", feature = "videoplayer"))`, player.rs:2286): its OK says nothing about it.
- Host suites green: 115 `test result: ok`, 0 FAILED.
- rc=1 only from the `deps` gate (90 crates, 25 failing), which is red at the base too. 25 of 26 gates green, oneface 20/20.

Not touched: the re-targeting code (it moved only inside the tail `edit_word_road`), player.rs, keymap.rs, una-abi.
