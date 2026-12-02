# UNAFSREPLACE (LEDGER SR10243) — SAFE-SAVE-PLAN step S2, branch exec-unafsreplace on exec-keeper d63dae472

## What was built
- `UnaFS::replace_data(inode, data, keep_version)` and `UnaFS::replace_fresh(parent, name, attributes, data)` in
  `unaos/libs/fs/unafs/src/fs.rs`; `unlink`'s step 1 and step 3 moved verbatim into `unlink_facts` and `release_inode`
  (shared by `unlink` and `replace_fresh`, unlink's operations and their order unchanged);
  `allocate_and_write_extents_as` (the existing allocator with the block class named: file data or metadata).
- No on-disk change: no record, field, flag or stamp added.
- Design and its measure: `design.md` here (MEASURE: PASS by an independent read-only agent, six text defects fixed
  before the first edit; listed in its section 6).

## Host tests (`host-tests.txt`)
- `cargo test -p unafs --no-fail-fast`: before 276 passed / 0 failed / 1 ignored (38 result lines, rc=0); after 290 /
  0 / 1 (39 result lines, rc=0). No test that passed before fails after; 14 new, all in `tests/replace_logic.rs`.

## The enumeration (`enumeration-cases.txt`)
- 48 cases: 12 `replace_data` and 12 `replace_fresh` size pairs, each under autocommit and the split path.
- Per case: N = the clean run's block writes; for every k in 0..=N, five fault modes (ErrBefore, ErrAfter, CutBefore,
  CutAfter, Torn), each on a fresh copy, remounted and checked.
- 54,930 fault runs in all, plus 48 clean runs.
- Every run passed every check in `check` (`tests/replace_logic.rs`).
- Per case the line gives how many runs landed old and new, how many answered `Err` with the instance's generation moved
  (`err_landed`: 1 per case, ErrAfter at the root-slot write), and how many answered `Err` from a stopped device with the
  new tree (`unsure_new`: 1 per case, CutAfter at the root-slot write) or the old (`unsure_old`).
- Leaks, measured three ways on every run: fsck's dry run clean; the free count equal to the old tree's or the clean
  run's; `fsck(true)` on a copy reclaimed 0 blocks.
- Also on every run: no allocated inode without a name (fsck counts those live), and no block of the old file changed
  while the op ran.
- What the crate's existing recovery reclaims after a cut is 0 blocks in every run: a cut transaction's blocks are free
  in the committed tree.

## The reader (`a_reader_planned_on_the_old_root_reads_old_until_the_generation_moves`, and every enumeration run)
- No block of the old file changed during any op in any run (the device checks the planned blocks after every write).
- In the two-replace test the second replace changed 41 (autocommit) and 21 (split) of the stale plan's blocks after
  the generation had moved twice (the `replace_fresh` rows of `host-tests.txt`): a plan's generation check is what a
  reader needs, as the kernel's split read has.

## Mutations (`mutations-red.txt`, the diffs `mutation-M*.diff`; each applied to `src/fs.rs`, the test binary run,
the file restored, `cmp` against the saved original equal)
- M1, a truncate committed before the write in `replace_data`: 8 tests red.
  `replace_data_small_*` and `replace_data_big_*` report at k=5 ErrAfter a root that is neither old nor new with
  `doc.txt` holding 0 bytes, empty.
- M2, the replace's write routed through `write_data`'s chunking entry (`chunk_span`): `replace_data_big_split` red.
  At k=1030 ErrAfter `doc.txt` holds 4194304 bytes, a prefix of the new bytes.
  Autocommit tests stay green: chunking happens only in the split path.
- M3, the old inode released by `unlink`'s own body (`unlink_staged`, ending in `maybe_commit`) before the link:
  `replace_fresh_small_autocommit`, `replace_fresh_big_autocommit` and the reader test red.
  At k=26 ErrAfter the name is absent; the old file's blocks were reused inside the op.
  The split tests stay green: there `maybe_commit` does not commit, so the release lands with the link.
- M4, the fresh inode created without its attributes: the four `replace_fresh_*` enumeration tests red ("the fresh
  inode's rows").

## An older build reads it (`older-build-read.txt`)
- `tools/unafs` built from the clean tree at d63dae472 (before the change) read two 48 MiB images the verbs wrote
  (split path, a 4 MiB + 1 block + 37 B replace):
  - `replace_data` with `keep_version`: `ls`, `stat`, `attr-get owner` (alice, unchanged), `versions` (2 kept, the
    newest the replaced 12388 bytes), `get` (bytes equal the new contents), `get --version 0` (equal the replaced
    contents), `fsck` clean, `fsck --repair` on a copy reclaimed 0;
  - `replace_fresh` over the existing name: owner erin, 0 versions, bytes equal, `fsck` clean, repair reclaimed 0.

## `./arroyo check` (`arroyo-check.txt`)
- `cd unaos && CARGO_BUILD_JOBS=4 ./arroyo check`, whole, to its end, at 70567155d with a clean tree: rc=1.
- 98 of 98 kernel cfg legs rc=0; GATE-BRACES balanced; userspace x86_64 (15 crates) and aarch64 (11) OK; 23 of 25 gates green.
- Every red is one the brief names as inherited:
  - GATE-HOSTTESTS: gneiss_pal `audio_track`, two tests whose fixture downloads failed (curl exit 22);
  - GATE-FAMILY (+current +release +sample);
  - GATE-ROOTS (crates/user-linux-rust);
  - gates `status` and `deps`.
- The root-workspace host suite stops at that first failing binary, so the unafs tests were run separately (above).

## What S3 must know
- Read in `design.md` sections 2-4 and in the LEDGER row SR10243.

# UNAFSCONTRACT (LEDGER SR10245) — the result contract the S2 review failed, on exec-unafsreplace at 5ff1c6ca3

## Why
- The S2 review (~100,000 fault runs; scratch/fold/NOTES.txt "S2 REVIEW") held the verbs and failed the contract.
- D1: a slot write that lands and answers an error, then a failed read in the unwind's reload, left `root_generation()` unmoved, the device up and the NEW file on the medium, so "Err with the generation unmoved = not landed" was false.
- D3: `Ok` inside a caller's open transaction meant staged; a split drop answered `Ok(())` / `Ok(0)` having replaced nothing.
- D4: a failed version keep left the ROCOMPAT `versions` bit in RAM for the next unrelated commit.
- D5: `replace_fresh` published `Replaced` also when only staged, and never named the old id.

## Design and measure
- `contract-design.md` here (the scratch copy is scratch/unafscontract/design.md).
- An independent read-only agent measured it against the code: round 1 `MEASURE: FAIL` (the v6 -> v7 migration's second commit could turn a landed replace into NotLanded; the migration test seam reached `commit_flip` ungated; three prose slips).
- All five were fixed in the design before the first edit; round 2 `MEASURE: PASS` with three nits, folded (section 8 of the design).

## What was built (`unaos/libs/fs/unafs/src/fs.rs`)
- `Replaced<T>` (`#[must_use]`, not a `Result`): `Landed(T)`, `Staged(T)`, `RunAgain`, `NotLanded { cause, unwound }`, `Unknown { cause, doubt }`; `replace_data -> Replaced<()>`, `replace_fresh -> Replaced<u64>`; one mapping, `replace_txn`.
- `Landing` (Landed / NotLanded / Unknown(Doubt)) and `UnaFS::last_commit()`: the fate of the last `commit` / `stage` / `flip`, monotone within one call (`note_landing`).
- `Doubt` (the old and new root records) and `Doubt::resolve(device)` / `UnaFS::resolve()`: one read of the root block through `root::read_active`.
- `commit_flip` arms a `Doubt` before its slot write; `txn_unwind` settles an armed one by reading the slots back before it reloads.
- `Standing` (Settled / Poisoned / Unknown) and `UnaFS::standing()`, `UnaFS::doubt()`; `FileSystemError::MustRemount`, returned by `write_gate` first on a non-Settled instance; `flip` and the migration test seam now pass `write_gate`.
- Today's poison (measured): `refmap.poison()` made every allocation answer `NoSpace`, nothing else refused, and the next unwind that could read cleared it. Now a non-Settled instance is never reloaded again, its refmap stays poisoned, and only a new mount is Settled.
- D4: every unwind ends with `self.rocompat = self.root.rocompat()`.
- D5: `replace_fresh` publishes only on `Landed`: `Unlinked:<name>` on the old id, then `Replaced:<name>` on the new. `unlink`'s staged event is left as it is.
- D6 (found by the new read-fault enumeration): one failed refcount-map leaf read inside a replace made `nospace_room` take it for a full volume, drop the oldest version on the volume and land. `no_space_or_fault` now answers an I/O error for a `NoSpace` that a leaf read fault produced, for every op that goes through `nospace_room` (replace_data, replace_fresh, write_data, truncate_data).
- No on-disk change: no record, field, flag or stamp.

## Left as it is (listed)
- The other mutating verbs keep `Result<_, FileSystemError>`; they share the refusal, the queries, the ROCOMPAT restore and D6, not a per-op three-way answer.
- `unlink` publishes after its `maybe_commit` also when staged.
- Reads on a Poisoned or Unknown instance are not refused (they answer from RAM); FOR-S3.md says to remount first.
- Ops outside `nospace_room` (create_file, set_attribute, ...) still answer `NoSpace` for a refcount-map read fault.

## Host tests (`contract-host-tests.txt`)
- `cargo test -p unafs --no-fail-fast`: before 290 passed / 0 failed / 1 ignored (39 result lines, rc=0); after 310 / 0 / 1 (40 result lines, rc=0).
- New: `tests/replace_review.rs` (17: the reviewer's 18 `review_*` attacks less R5, which has no code, plus the unlink fingerprint) and 3 in `tests/replace_logic.rs` (a poisoned unwind refuses until remount; a kept version larger than the bound is dropped at once and drops another file's version first; a v6 volume whose first commit is a replace answers Landed when the second migration commit fails).
- The harness both files share: `tests/common/replace_harness.rs` (the fault device now fails reads too and records slot writes; `judge` is the answer rule; `split_drive` is the kernel driver's shape on the new contract).

## The enumeration (`contract-enumeration.txt`)
- The author's 48 cases, every run judged: Landed => the remount shows the new tree; NotLanded => the old; Unknown only when a fault hit at or after a root-slot write, and then `resolve()` with the power back and `Doubt::resolve` on the medium answer the remount's side; a Poisoned or Unknown instance refused a change with `MustRemount` and wrote nothing.
- Write faults (every write k x 5 modes): 54,930 runs; Landed 11,056; NotLanded 43,730; Unknown 144 (resolve: new 48, old 96).
- Read faults (every read of the clean run, alone): 673 runs; NotLanded 673.
- A write fault in ErrBefore / ErrAfter at every k, then every later read failing (the unwind's reload included): 44,576 runs; Landed 240; NotLanded 44,240; Unknown 96 (resolve: new 48, old 48).
- In all: 100,179 runs; Landed 11,296; NotLanded 88,643; Unknown 240; 77,150 left the instance Poisoned and 240 Unknown, every one refusing.
- The reviewer's two-fault enumeration: 17,209 runs; Landed 2,324; NotLanded 14,729; Unknown 156 (resolve: new 52, old 104).
- The reviewer's other enumerations (many versions, large attributes, big directory, space threshold, snapshot / identical / zero, extent wall, spill boundary, back to back, inode-map leaf edge): 26,630 runs; Landed 7,294; NotLanded 19,213; Unknown 123.
- `review_generation_not_enough`: 54 runs; the reviewer's case reached 3 times per path, each answering Unknown with `resolve()` Landed and the new file on the remount.
- The space threshold (15-block replace of a 20-block file): replace_data first lands with 15 usable blocks free, replace_fresh with 16, on both paths.
- The unlink fingerprint: writes=24 fnv=fee120ae5470eed3, the same value measured at d63dae472 (before the S2 refactor) in a throwaway worktree, removed after.

## Mutations (`mutations-contract-red.txt`, `mutation-M5..M8.diff`; both contract binaries run whole, fs.rs restored, cmp equal)
- M5 report NotLanded when the root read failed: 8 of 17 replace_logic tests and 11 of 17 replace_review tests red (first: `data empty->1blk Auto write k=6/7 CutAfter: NotLanded(...) but the medium holds the new tree`).
- M6 report Landed before the slot write is issued: 8 and 11 red (`... k=6/7 ErrBefore: Landed but the medium holds the old tree`).
- M7 leave the instance writable after a poisoned unwind: 9 and 11 red (`a Poisoned instance did not refuse with MustRemount`), `a_poisoned_unwind_refuses_every_change_until_remount` among them.
- M8 skip restoring the ROCOMPAT word: `review_rocompat_leak_after_unwind` and `review_rocompat_leak_write_data_baseline` red.

## For S3
- `FOR-S3.md` here: the rules `splitwrite::run` must follow, with its lines.

## The LEDGER row's gate
- `unaos/scripts/ledger-check.sh` reads SR10245: with its status set to a bogus word for one run it printed `docs/dev/LEDGER.md:2113: SR10245 status ... does not begin with one of open · fixed-unflown · flown · landed · dropped`; restored, no finding names SR10243 or SR10245 (strict=off on this branch; the gate's other findings are inherited).

## `./arroyo check` (`contract-arroyo-check.txt`)
- `cd unaos && CARGO_BUILD_JOBS=4 ./arroyo check`, whole, to its end, at 9c33e3632 with a clean tree: rc=1.
- 98 of 98 kernel cfg legs rc=0; GATE-BRACES balanced; userspace x86_64 (15 crates) and aarch64 (11) OK; host suites green (root workspace 20 crates, kernel workspace net and rast); gates 23 of 25 green.
- Every red is one the brief names as inherited: GATE-FAMILY (+current +release +sample), GATE-ROOTS (crates/user-linux-rust), gates `status` and `deps`.
- GATE-HOSTTESTS was green on this run (the inherited download and "Text file busy" reds did not fire).
