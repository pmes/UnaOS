# ONEKEYSKERNEL (SR10254) — the kernel half of ONEKEYS and of the face press / drag roads, on the other seat's tip

Branch `exec-onekeys-kernel2` from `origin/exec-rmbp-striafacedrag` d1e73a210 (on 99a98dab6). The code commit is e95a624a6;
this file is the evidence commit after it. Design and both MEASURE rounds per part: DESIGN.md beside this file. No push, no
metal, no card. Written 2026-12-03.

History of the base: the brief first named four tips (striaonekeys 5bb59bf55, striakeyrulings 42e0bb901, gateoneface
20b49b9ab, striafacecore 79eb80c59). They were merged on `exec-onekeys-kernel` (059fe8f5e, 83c08902e) and the key half
committed there (83525606c). The coordinator then moved the base to the other seat's single tip d1e73a210, which carries the
same four plus SR1306 and SR1308 and the same R134 composition. `exec-onekeys-kernel` is superseded and kept, not deleted;
its findings carried over are marked below.

## What the merges found (exec-onekeys-kernel, reproduced by the other seat at f29e69c2a)

| file | git | resolution |
|---|---|---|
| handlers/stria/src/nle_face.rs | 1 conflict (Face::key's last arms) | striafacecore's Route arms; R134's `prev 10` / `next 10` moved to face.rs |
| unaos/libs/media/timeline_core/src/face.rs | clean | `route`'s editor arm gains `prev 10` / `next 10`. Without it the CLEAN merge drops Shift+Left / Shift+Right on the host: `face::facecore_tests::facecore_route_every_row` panicked "prev 10 not taken" (rc 101); with it green. The other seat's f29e69c2a made the same resolve. |
| docs/dev/LEDGER.md | 1 region | union by id |

## Review of the other seat's work (read and run)

(a) Is the ONE table one? `timeline_core::keys` ROWS is the only key -> word table outside the kernel after this arc, with
these exceptions, all for the table's owner: timeline_core editor.rs still holds three byte tables `JUMP_KEYS`,
`CUT_JUMP_KEYS`, `END_JUMP_KEYS` and `jump_key` (agreement with ROWS is pinned by `onekeys_jump_tables_agree`; after this arc
no kernel caller reads them; the host tests `striakmarkerjump_*`, `striakcutjump_*`, `striakcutjumpmore_*` still do). In the
kernel, after e95a624a6: no key table, no help table (oneface 21 / 21, the 8 vplay rows gone). Searched: `const|static`
names with KEY / HELP in handlers/stria, vessels/stria-view, tools/nle, user-stria, timeline_core, kernel video.

(b) Every binding the face had at 99a98dab6 is in ROWS, moved only where R134 says: host test diffs show only the R134 moves
(nle.rs: Shift+arrows -> Ctrl+arrows for nudge 10, Right -> B for nudge, the two `words` pins; nle_face.rs nle2c test:
Right / U+F702 / Left -> B / b) and field paths (Keymap::from_pairs; f.core.*). `onekeys_rows_unique` (no chord bound twice),
`striakeysonce_no_chord_bound_twice`, the desktop-reserved-chord test `redreview_keys_avoid_desktop_chords` and `keyrulings_host_help_rest_unchanged` pass in the runs below.

(c) GATE-ONEFACE: green at d1e73a210 (29 / 29) and at e95a624a6 (21 / 21). Plants in a `git ls-files` copy: `pub const KEYS`
in vessels/stria-view -> rc 1 NEW; `fn help_rows` in tools/nle -> rc 1 NEW; `fn help_verb` in a Stria-chartered kernel file
-> rc 1 NEW; `fn help_rows` in user-stria -> rc 1 NEW; restored -> rc 0. NOT caught: a kernel key table under a new name
(`const PLAYER_KEYS` in a Stria-chartered kernel file -> rc 0, PASS): the gate is name-keyed, as its own commit says.
Wired: `./arroyo gates` row `oneface`; `./arroyo gates --selftest` `plant=oneface token=zz_gateplant_oneface rc=1 -> CAUGHT`,
`plants=26 caught=26 -> PASS`.

(d) Face core moves: test files diffed against the base, above; handlers/stria/tests/face_goldens.txt and vessels/stria-view
unchanged. The Stria suites are at zero failing on this machine at every step (table below);
`striaentryusage_bare_word_refused_with_usage`, reported red by the other seat at its cuts, passes here at 83c08902e and at
e95a624a6 (environmental on that seat's side, not measured further).

Defects for the other seat (listed, not changed):
1. SR1302's LEDGER row: owner `gates (GATE-ONEFACE), Stria, A...` is not an owner the ledger gate allows (the one finding
   the merge added to the gate's whole-file census, 2821 -> 2822).
2. keys.rs NAMED / ring_byte describe bytes the kernel's keyboard fold (drivers/xhci/mod.rs `hid_key_ascii`) does not send:
   Home / End 0x91 / 0x92 (the HID rows 0x4A / 0x4D are (0,0); owed NLE-JUMP-ENDS-KERNEL-BYTES), Return 0x0D (Return sends
   0x0A, which `ring_key` names Ctrl+j); CTRL_SHARED lists h / i / m but the fold suppresses j too; the fold DOES send
   Ctrl+digit 0x80..=0x89, Ctrl+= 0x8C, Ctrl+- 0x8D, Ctrl+Return 0x8E, which `ring_byte` maps to none.
3. 20 Faces::Host rows have ring bytes that arrive on UnaOS (Escape cancel, Ctrl+z undo, Ctrl+s save, I / O / X marks,
   < > slide, t tc, Ctrl+c / x / v, Ctrl+l link, A ripple-all, Ctrl+g goto, Ctrl+k, Ctrl+d, Ctrl+f, Ctrl+t, E): the
   Answer::Editor ones could be Faces::Both; the table's owner decides.
4. Ring-only rows with no HELP phrase (the help shows the bare word): M unmark, g gap, G close-gaps sync, T track+ video,
   R track-, e freeze.
5. face::word's Ring arm fired the host-only rows against the table's own Faces data (fixed by this arc's ring door, the
   one change to their code, measured; facecore_ring_word_every_row's two assertions follow it).

## Keys and pointer on UnaOS: what changed for a person (both key maps run over every byte 0..=255 on the host)

| action | before | after |
|---|---|---|
| h | nothing | history (the undo list line) |
| H | history, and the next digit undid N steps | nothing (R134) |
| 1 .. 6 | nothing (undo N only right after H) | bright- / bright+ / contrast- / contrast+ / sat- / sat+ (R134) |
| 7 / 8 / 9 right after H | undo 7 / 8 / 9 | nothing / opacity- / opacity+ |
| Left / Right | the Player's 5 s seek | unchanged: player.rs `key_route` takes them before the editor (R134's one-frame step owed to player.rs) |
| `?` while the help shows | `[nle] edit help shown=0` | `[nle] edit help not applied (help hidden)` |
| the help | 3 transport rows + the EDIT_KEYS rows | 83 rows from the ONE table (Space, h, 1..6 added; H, Left / Right gone; Delete / BackSpace spelled as the host spells them) + `164 more actions have no key here (...)` |
| press on an audio crossfade bracket edge | a clip drag | drags the crossfade |
| snapping drag near an audio onset | edges and playhead | also audio onsets |
| ruler press | playhead at the release | band playhead at the press, snapped; the picture at the release |
| still release on a clip / empty track | `drag ... unchanged` / `marquee ... selected=0` | a click: seek there, select / deselect, `[nle] drag click at=` |
| Shift-click an envelope / opacity point | `unchanged` | removes the point, saved, the job restarts there |
| Shift-click a clip outside the set | `unchanged` | the toggle line |
| `r` mid-drag, then release | nothing | a click |
| band repaint while dragging | every motion | on a reported change |
| wheel on the band | nothing | nothing (player.rs routes no wheel to vplay; `face::scroll` has no kernel caller, owed) |

Chords: `pal::Event::Key` is one byte; the fold suppresses Alt and Cmd chords and folds Ctrl+letter only; Shift is the
shifted character. keymap.rs keeps the HID modifier state (`shift_held`, `option_held`), which the press reads; a key
event's chords (Shift+arrow, Alt+...) cannot be told apart in the byte the editor receives, so those rows have no key on
UnaOS and the help's last row counts them. keymap.rs needs no change for this arc.

## Lines

vplay.rs at d1e73a210: 5,392 lines; at e95a624a6: 5,316. `git diff --numstat`: 388 deleted, 312 added (net -76). Deleted:
the key table, the help tables, the count undo, the press / drag / release order, the DRAG / ROLL_TOOL statics. Added: the
performers of the core's answers (the press arms, the release arms with their wire and the save), the help toggle performer,
the arrival predicate, the NAMED tie, and comments re-pointed to the ONE table.

## Measured

### Host suites (`--no-fail-fast`, each target to its end; runner scratch/onekeyskernel/t/ok.t1.sh = keepertrunk's kt.t1.sh with
this worktree, CARGO_TARGET_DIR=target-onekeys, `-j4`, plus `stria --test onekeys`)

| target | base 99a98dab6 (keeper NOTES) | merge 83c08902e | e95a624a6 |
|---|---|---|---|
| timeline_core | 1613 / 0 | 1629 / 0 | 1650 / 0 |
| stria --test nle | 1394 / 0 | 1394 / 0 | 1394 / 0 |
| stria-view | 391 / 0 | 391 / 0 | 391 / 0 |
| stria --lib | 308 / 0 | 308 / 0 | 308 / 0 |
| nle cli | 60 / 0 | 60 / 0 | 60 / 0 |
| stria nle_export / media / audio / doc | 41 / 54 / 7 / 0, 0 failed | same | same |
| demux_core / av1_core | 78 / 50, 0 failed | same | same |
| stria --test onekeys | (none) | 1 / 0 | 1 / 0 |
| Stria set total | 3996 / 0 | 4013 / 0 | 4034 / 0 |

Every target WHOLE (running = test lines). On the first commit of the superseded branch (83525606c) `stria --test nle` had
one red, `striakxformkeys_p_keys_both_faces` (it read the kernel's EDIT_KEYS as text): rewritten to ask the ring door, green.
Browser and library set (`ok.trunk.sh`, run at 83525606c; aether, font_core, layout_core, css_core, h264enc_core, hevc_core,
text_host, doc_core, midden_core, palette_core are byte-identical between that commit, e95a624a6 and the base): 4691 passed,
50 failed (aether 48, font_core 1, text_host 1); the failing name sets equal the base's list (keepertrunk mt1.*.failnames)
crate by crate, 0 names added or removed.

### `cd unaos && CARGO_BUILD_JOBS=4 ./arroyo check` at e95a624a6

Worktree clean before and after (0 lines of `git status --short`), 2026-12-03T01:24:04Z to 03:09:30Z, rc=1, ran to its
final line (`check FAILED — a host gate is red or missing (./arroyo gates rc=1 ...)`).
- 98 kernel cfg legs, 98 rc=0. GATE-BRACES: 516 .rs files balance. x86_64 OK, aarch64 OK, bootloader OK, userspace x86_64 OK
  (15 crates), userspace aarch64 OK (11 crates, user-stria among them). GATE-FAMILY OK, GATE-ROOTS OK (23 binary targets).
- GATE-HOSTTESTS: kernel workspace (net, rast, una-abi) green; root workspace red at
  `dsp::video::tests::vp8_webm_decodes_to_chromiums_frames`: `test-av-384k-...webm: not cached` under
  UNAOS_VECTORS_OFFLINE=1 (a fresh tree's empty vector cache, keeper NOTES' "What GATE-HOSTTESTS now asks of a bench"). The
  cache filled from other trees (the webm sha256 032d3fd8..., sfx.flac 5f4d5855..., sfx.mp3 46364ebc...) and the check's
  own root-workspace command re-run on the same clean tree: 1134 passed 0 failed, rc 0.
- `./arroyo gates`: 26 run, 25 green; the one red row `deps` (`deps-audit --check (policy any): 90 crates, 25 failing`), red
  at 99a98dab6 and at d1e73a210 (no Cargo file touched by this branch). `oneface` findings=21 baseline=21 -> PASS.
  `./arroyo gates --selftest`: plants=26 caught=26 -> PASS (oneface's plant CAUGHT).
- Ledger (`unaos/scripts/ledger-check.sh`, non-strict, its whole-file census): 2822 findings at e95a624a6 as at d1e73a210;
  none names SR10254; the one finding the four branches add is SR1302's owner (above).

### `tests nle` in QEMU: no lane reaches it

Lane: `UNAOS_WC=1 UNAOS_VIDEO=1 UNAOS_QUARRY=1 UNAOS_KEPLER=1 UNAOS_KEPLER_TAKEOVER=1 UNAOS_QEMU_FULL=1 ./arroyo test 480`
(QUARRY: player.rs registers `tests nle` from the desktop pass chained off `quarry::live::service`; without it the fixture
is never registered, measured on a first run). One QEMU of this arc at a time; two other agents' QEMUs ran on the box (load
average 12). Banner both runs: `witness,ehcihid,kbdwit,sdw,sdhcblk,tests-at-boot,census,smolnet,nvidia-kepler,
nvidia-kepler-takeover,wc,videoplayer,quarry,sdwrite`.
- Base 99a98dab6 (worktree exec/onekeyskernel-q): serial 7,402 lines to the wall, rc=1. `:: NLE: reason=fixture-write
  (neither /home nor / took the reels) -> SKIP ::` at line 984; the root binds at line 1667 (`[vfs] root = boot volume
  ... source=global ... home=-`).
- Tip e95a624a6 (worktree exec/onekeyskernel-t): serial 7,437 lines to the wall, rc=1. The same SKIP line at 822; the root
  at 1690.
- Why no lane runs it: under `tests-at-boot` the fixture runs at registration, on the first desktop pass, before the root
  pass binds a volume, so neither `/home` nor `/` takes the reels; `TESTS.LIST` (which would run it at `[desktop] built`) is
  staged only for media builds, never for a QEMU lane; the fixture is typed (R80). The keys leg's witness line
  (`[nle] fixture keys ... edits=3/3 ...`) is therefore on no capture, before or after.
- Artifact (kernel.elf of each run, `LC_ALL=C grep -a -o -F`): `[nle] fixture keys path=` 2 / 2, `[nle] drag press ` 1 / 1,
  `[nle] edit help shown=` 2 / 1 (the base's second site was the kernel help toggle's `shown=0` line, now gone), control
  `[nle] drag click at=` 0 on the base / 1 on the tip (a string only this branch carries), `drag point removed at=` 1 on the
  tip. The video path is in both images; it is not exercised.
- Both runs are rc=1 from desktop fixtures that differ run to run under this load (both: wc-d verify bad_cache, PUMPWEDGE,
  VERDICTS, HELPVERB, OPENERS, DOCKID, DOCKPINS, MENUBATT and more; base only BRIGHTSTEP, CONSOLEPICK; tip only DOCK,
  SETTINGSMAP); none is in the Player or vplay (vplay acts only on an open EDL, and none opened).
- What is shown only by compile and host tests: every kernel key, help and pointer road this branch changed. The host tests
  that pin the core behaviour the kernel now runs are the core's (timeline_core face tests 43 / 0 at e95a624a6 among the
  1650) and the host face tests that pin each changed pointer behaviour (named in the table above).

### Owed (named, not built)
- R134 ARROWS ON UNAOS: player.rs `key_route` hands Left / Right to `edit_post` while an EDL is live, PLAYER_SEEK goes in the
  same commit, and the step words need the seek door like `seek_word` (they move the playhead and commit nothing).
- The wheel: a player.rs wheel arm into vplay calling `face::scroll`.
- The scrub's picture per tick (`edit_scrub_step` uncalled, the player.rs pass) and every scrub sound (`Effect::Scrub` has
  no kernel performer).
- Ctrl / Cmd slip on a press: keymap.rs has no Control reader (A1 for keys too).
- `tests nle` reachable on a QEMU lane: run it after the root binds (or stage TESTS.LIST for QEMU), so the keys and drag
  legs give a witness line.
- Still in vplay.rs and out of this arc's scope: edit_key's word roads (roll tool, shuttle, target, snap, meters, zoom / fit,
  edit_undo_word, AUDIO_WORDS), the `edit_*_note` family (ONENOTES), the help painter's numbers (4c), the second render and
  sound engine (step 5).
