# REVIEW: PASS WITH CONDITIONS — FIXTURESAFE, `7b3ecf991..75f252f5a`

Read by sha, worktree HEAD 75f252f5a. No repo file was edited, nothing was built, no lane and no gate was run. Two small
text scans of my own ran over the source (registration names; function signatures). "Read" below means read in the source.
Paths are under `unaos/crates/kernel/src/` unless they start with `unaos/`.

The change is a large improvement on its base. Do not land it until blockers B1-B3 are closed: one fixture can still destroy
a person's trashed files, the gate has a parser hole that hides a real call, and most lanes that require these lines have
not been run.

## Blockers

**B1. UNDOMOVE still destroys a person's trashed items.** `tests.rs:2146-2150`: the clean-up takes every Trash entry whose
`orig` starts with `<home>/UndoMoveTest`, restores it, then `op_delete`s it for good. There is no "before" snapshot and no
`/` boundary. TRASHTOAST has the snapshot (`tests.rs:4662`, `:5427`); this one was missed.
- Lost: an item trashed from `<home>/UndoMoveTest/…`, and any sibling with that prefix (`<home>/UndoMoveTest.txt`,
  `UndoMoveTest-notes`), when no `UndoMoveTest` folder exists now, so the SKIP at `:2116` does not fire.
- Not lost: an item whose `orig` is exactly the folder, or whose original place is occupied. `restore` refuses it
  (`unaos/libs/fs/trash_core/src/lib.rs:358`). The line then says FAIL.
- Rare, but it is the exact fault this change exists to remove. The allow-list row (`fixture-unlink.allow:48`, "the restored
  items from it is the run's") gives a reason that is false.
- Fix: take the names before the run, skip them, and match `base/`. The same filter is used for `leftovers` at `:2152`.

**B2. The gate cannot see a function whose signature contains `;`.** `unaos/scripts/fixture-unlink-gate.sh`, `functions()`:
it scans for the first `{` or `;`, and on `;` treats the function as having no body. An array type such as `[&[u8]; 4]` in
the arguments is enough.
- Live miss: `video/player.rs:2026` `size_leg(… tus: [&[u8]; 4])`, with `put_file` at `:2030` and `unlink` at `:2041`. No
  allow-list row names `size_leg` and the gate is silent. QUEUE.md:113 lists it by hand.
- My scan found 804 functions with `;` in the signature; `size_leg` is the only one holding a sink today.
- Fix: count `(` and `[` depth before accepting `;`. Add a control with an array argument, and a `size_leg` row.

**B3. The changed lines were flown on one lane only.** `lane-verdicts.txt` is one x86 wc run at 6c26079eb: a FAT root,
`store=index`, lane rc=1. No evidence was found for these specs, which REQUIRE lines from changed fixtures:

| spec | lines |
|---|---|
| pi4-regression.spec | :406 K4-write, :424 K8b, :435 K8c, :2054 vfsroute, :2503 LFNMV |
| x86-default.spec | :270, :409, :415 FAT-LFN family, :488 LFNMV |
| x86-fat.spec | :354-356 FATREPLACE (forbids SKIP) |
| x86-zenbook.spec | :100-101 UNAFSX86-T (forbids SKIP) |
| x86-login.spec / arm-login.spec | :461 / :131 DIRNS |
| x86-holocron.spec | :61 HCRON round trip |
| x86-witness.spec | :1647 PLAYWAV |

The new SKIPs turn a REQUIRE red if anything earlier leaves a name or a snapshot. Fly at least pi4, one x86 UnaFS-root lane,
x86-default, x86-fat, one login lane and holocron. No spec file changed in the range, so none was relaxed.

## Conditions

1. **Delete only what a successful create made.** `tests.rs:2151` (UNDOMOVE) and `:4741` (UNDOKEYS) call `op_delete(&base)`
   whether or not `op_mkdir` succeeded. The check before it is `stat(..).is_ok()`, so a busy or I/O error reads as "absent";
   mkdir then fails and the person's tree is deleted. DRAGDROP (`video/quarry/dragdrop.rs:412`, `:624`) and QUARRYIO
   (`video/quarry/columns.rs:759`) return first and are fine. Fix before landing, with B1.
2. **Same pattern in the raw FAT fixtures.** FATGROW, FAT-LFN, x86 DIRNS and FATREPLACE (`fs/fat/replace.rs:1475`, `:1695`,
   `:2210`, `:2248`) use the raw `create_dir` (`fs/fat.rs:3444`, `:3568`), which does not refuse a taken name. Comments that say
   it does are wrong. A failed pre-check could give a duplicate entry, and the DIRNS scrub would then remove the person's.
   Make any error other than NotFound a SKIP, and correct the comments.
3. **FAT-LFN's line is false.** `fs/fat.rs:6151` says "the next boot's pre-teardown removes it". This change removed that. One
   string; I found no spec that pins it. Fix before landing.
4. **Some taken names print FAIL, not SKIP.** Nothing of the person's is touched, but the rule is SKIP:
   - FILEOPEN: `video/quarry/live.rs:4418-4448`, a taken name gives `staged=0`.
   - TEXTEDIT: `video/textedit.rs:623`, "no candidate".
   - TRASHTOAST empty leg: `tests.rs:5417`, returns false.
   - FILETYPES: `fs/assoc.rs:691-696`, `probe-refused`.
   - UNAAPP trash leg: `unaapp.rs:259-268` answers `skip`, but the verdict requires `trash_word == "ok"`.
5. **Say what a leftover is.** After a killed run the folder stays and the fixture SKIPs for ever. The line is only
   `reason=folder-exists path=…`. Add "yours, or left by a stopped run; remove it to run this test".
6. **The planted-file leg has not been shown red.** Owed, and cheap: put one `let _ = empty();` in TRASHRM and watch it say
   LOST. The plant is also laid at `fs/trash.rs:328`, after the TRASH legs have run their empties (`:442`, `:455`), so it
   cannot catch those or TRASHTOAST's. Lay it before the first Trash leg. `unlaid` should not end in PASS.
7. **"Witness-only" is not a safety reason.** All four image lines set `UNAOS_WITNESS=1` (`unaos/scripts/image-line.env:19`,
   `-pi.env:20`, `-orin.env:19`, `-zenbook.env:27`). Those rows are on the cards people boot. Correct the census and allow-list.
8. **`tests player` and `tests nle` need a guard or an owner ruling** (point 4).
9. **Gate, cheap closures** (point 5): `register_root`/`defer_polled`; rename and truncate sinks; control for the count path.

## Point 1 — `fs/fixture.rs`

- `Fx::open` stats, then creates as the kernel. FAT create holds the volume lock and refuses any existing name
  (`fs/vfs.rs:1452-1475`). UnaFS create resolves first (`fs/vfs.rs:1875`) and `add_entry` refuses too. Same code on both arches.
  As read, it is exclusive.
- A FILE of that name also gives `folder-exists`; it is untouched. Only the word is off.
- Names are fixed, not unguessable. `own_tree` and `own_listing` claim everything in the folder at close, so a file a person or
  another program drops in during the run is deleted. The window is short. Queue.
- `Fx::own` accepts any path when built with `names_in("/")`, so close would remove it. No misuse found.
- Folder names I saw are distinct. PLAYFX is shared by PLAYWAV, PUMPHDA and SINKALL, which run one after another. A name on
  two volumes gives two separate `Fx` values.
- A killed run leaves the folder and, for Trash fixtures, possibly one item in the person's Trash. No later run removes it.

## Point 2 — "fixed" rows read (more than 20)

Acts only on its own names, as read: TRASH, TRASHRM, TRASHTOAST, QUARRYOPS, QUARRYIO, QUARRYLIVE, UNPLUG, SELFBLD1-6, PLAYWAV,
ATTRSURF, FILETYPE, OPENERTRUST/APPTRUST, NAMEINDEX(TX), ROOTACL, K4, K8a, K8b, K8c, F2, UNAFSX86-T, UNAFSLOCK, UNAFSGROW, VFS2,
RMDIR-UNAFS, ABIMAGE, KELFSTAGE, HCRON, STORM, LFNMV, layout.mv, UNAAPP, SDWRITE, SELFDIAG, WINDOW2.
FATREPLACE: every root name `run` writes is in `OWN_ROOT_NAMES` (`fs/fat/replace.rs:1096`).
Exceptions are B1 and conditions 1 and 2.

UNINSTALL (`install/uninstall.rs:325-331`): the dock pins text comes back the same, but if the key was unset it is now stored
as today's default list (`video/dock.rs:3427`). Later changes to the default will not reach that person. Queue.

Weaker than before:

| fixture | what is no longer tested |
|---|---|
| QUARRYOPS | home refusal asks `ns_check` (`video/quarry/ops.rs:63`), not `op_delete`; a lost guard in `op_delete` would pass |
| TRASH | legs run in a nested home; the person-home path is touched only by TRASHRM |
| Trash empty | the product `empty()` on the session home is run by no fixture |
| MACHINESTORE | no longer probes the real `general` file |
| K8b, K8c, UNAFSX86 | SKIP on any volume that holds a snapshot |
| FAT-LFN | SKIPs from the second boot, taking FAT-LFN-DEL and -MV with it |

These are fair trades, but say so in the ledger. SKIP lines read print SKIP, never PASS. Two softer cases: a skipped APPTRUST
copy leg and an `unlaid` plant both still end in PASS.

## Point 3 — Trash

- `emptied=1` now empties only `<home>/TRASHFX/.Trash` (`fs/trash.rs:368-455`).
- TRASHRM works from a before-snapshot and the names the Trash gave (`:312-339`). TRASHTOAST purges by name, and sets the undo
  journal aside. On a FAT root the index is rewritten with the other rows kept.
- By reading, the person's items survive every leg of these three. UNDOMOVE is the exception (B1).
- Cosmetic: TRASHTOAST tells the Dock the Trash is empty and shows a "Trash emptied" toast. The tile is wrong until its next read.
- The UnaFS (attribute) Trash store was not flown; the evidence is `store=index`.
- Not running the old code against the plant is acceptable only with the mutation in condition 6.

## Point 4 — rows left

- **PREFS fixtures** (`prefs.rs:890` and its neighbours): the reason is true, the danger is understated. PREFS-FIXTURE writes
  bad content into the person's `general` settings and restores it. Power loss between the two loses their settings. It is on
  every image line. Queue high.
- **Ring-3 boot batteries** (`arch/x86_64/syscall.rs:22259`; about 25 names on aarch64): they run at boot with witness on, and
  delete fixed 8.3 names in the boot FAT root (FRESH, DELME, DEFER, GROW .BIN and others). A person is unlikely to own these.
  Queue. `u10_preflight_absent` also ignores whether the name is a folder.
- **loginst rows**: the image-line files say never on media, and none of the four sets it.
- **installdemo on aarch64** (`install/mod.rs:413`): x86 needs `tests-at-boot`; other arches do not. There it writes the global
  disk if it is blank or has an eligible partition. The Pi and Orin image lines do not set the knob. A hand-built card with it
  would write a disk unasked. The base had this too. Queue high; the fix is one `cfg`.

**`tests player`** (`video/player.rs:835-918`). It uses TEST.WAV read-only if one exists. If none exists it writes
`/home/PLAYERFX.WAV`, or `/PLAYERFX.WAV` if that fails, and unlinks it at the end. It also unlinks the name after a failed
write (`:867`). A person loses a file of that name, and nothing else.

**`tests nle`** (`:1336` on; x86 with the video player). The folder is `/home` itself, not the user's folder, or `/` if the
first set of writes is refused. It overwrites these and leaves them behind:
- Reels: NLEFXA, NLEFXB, NLEFXC, NLEFXD, NLEFXE, NLEFXG `.MP4`.
- Lists: NLEFX, NLEKEY, NLEDRG, NLESZ, NLESZF, NLESZS, NLESZA, NLEPXL, NLEPXF, NLEPXS `.EDL`.
- Exports: NLEFX, NLEFXR, NLESZ, NLESZF, NLESZS, NLEPXL, NLEPXF, NLEPXS `.MP4`, and NLEFXK.MKV.
- It unlinks NLESZA.MP4 (`:2041`), and the exporter unlinks its own output on failure (`video/export.rs:306`).

Plain `tests` with no name runs both.

*Smallest player.rs change, to ask the owner for:* PLAYER opens `Fx::open(&mt, "/home", "PLAYERFX")`, else `"/"`, uses
`fx.file("PLAYERFX.WAV", …)`, and closes at the end. NLE opens a folder `NLEFX` the same way, passes `fx.dir()` as `dir`, then
`own_tree` and `close`. Every NLE leg already takes `dir`.

*Without editing player.rs (proposal, not built):* a small table in `tests.rs`, consulted by `run` (`tests.rs:112`) just before
it calls `player` or `nle`. If any listed name exists in `/home` or `/`, print `-> SKIP reason=name-exists name=…` and do not
call. If all were absent, call, then unlink exactly the listed names now present. They were absent before, so they are the
run's. The fixtures keep their full meaning. A stat error other than "no such path" must count as present. Runs under
`tests-at-boot` go through `register`, so the wrapper must sit there too. The cost is a name list that must track player.rs.

## Point 5 — the gate

A real gate for what it covers: exact counts, re-checked rows, seven controls that run first, exit 2 on a failed control, and
two red runs on file. With B2 open it is not sound. No control covers the count path or registered names.

Twenty-five entries, judged against the code read:

| entry | judgement |
|---|---|
| tests.rs undomove_selftest | **false** (B1) |
| tests.rs undokeys_selftest | overstated (condition 1) |
| replace.rs movewin (2 rows) | overstated: raw `create_dir` does not refuse a taken name |
| replace.rs run (2 rows), remove_own_dirs | holds after the name check |
| aarch64 dirns_scrub | holds if the pre-check did not error |
| player.rs fixture | incomplete: omits the NLE files and merges same-named functions; `size_leg` missing |
| prefs.rs selftest, unset_selftest | description true; "witness-only" misleads |
| x86 u10_preflight_absent | same |
| nameindex.rs tx_clear | holds |
| rootacl.rs machine_store_leg | holds |
| unafs.rs k4, k8a, k8b (drop), f2 | hold |
| unafsgrow.rs persist | holds |
| vfs.rs rmdir_unafs, vfs2_fat | hold |
| shell.rs lfnmv_witness, storm_fat_writer | hold |
| unaapp.rs acl_leg | holds |
| quarry/columns.rs quarryio, dragdrop.rs selftest | hold |
| abimage.rs selftest | holds |

Not seen by the gate:
- *Close before landing:* B2. Also `register_root` and `defer_polled` in the `REG` pattern (one line; no live miss found).
- *Next, cheap:* sinks for `.rename(`, `.truncate(` and `write_whole(`. This needs an allow-list pass.
- *Queue:* helpers in other files, closures given to `register`, method calls, raw `.write(`, ring-3 batteries. The rule that
  any `fx` token in the statement counts as safe is loose.

## Point 6 — builder's notes

- FAT-LFN text: fix before landing (condition 3). Leaving `/LFNTEST` by design is acceptable.
- `x86-wc.spec:904` wants the old TRASH shape (`index_ok=3`). It was stale before this change. Queue; it is a one-line fix, and
  until then that lane does not hold the TRASH line.
- aarch64 `installdemo`: queue high (point 4).

## Point 7 — guarded files

None of player.rs, keymap.rs, una-abi, xhci/mod.rs, quartzite, bandy, video/text.rs, audio_core is in the diff. No spec is either.

## Point 8 — TESTSVERBSHIPS, facts

- The verb is in every build. With `login` it is refused until first-boot setup is done (`tests.rs:145`).
- A person at the shell, or anything typing over the serial door, can run one fixture, or all of them with plain `tests`.
- Fixtures open and close windows, play sound, change settings and restore them, and stage and unstage an image.
- I found no product feature that needs the verb. Its users are bench flights and typed lanes: `test_zenbook`
  (`unaos/arroyo:10722`), `unaos/scripts/typist.sh`, `pi4-desktop.inject`, twoboot.
- Most QEMU lanes use `tests-at-boot` and run fixtures at registration, so they do not need the verb.
- Gating on `witness` changes nothing on today's image lines, because all four set it. It would only help an image built without.
- Gating on `tests-at-boot` would break the typed lanes and every bench flight.
- Middle road to consider: keep the verb, and make plain `tests` refuse without a name or an explicit `all`.

## What I did not check

- I did not run the gate, the lanes, or any build. I took the builder's red and green transcripts as given.
- I did not read all 72 rows to the end, nor all allow-list rows; the sample is above.
- I did not trace every early return in player.rs, so the NLE list could miss a name.
- I did not trace whether an earlier pi4 fixture leaves a snapshot before K8b. The lane will show it.
- I did not check whether fixtures that close windows can lose unsaved text in a person's open TextEdit window.
- I read LAWS.md only in part.
