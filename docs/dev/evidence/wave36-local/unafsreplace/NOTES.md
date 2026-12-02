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

# UNAFSCONTRACT2 (LEDGER SR10246) — the result contract the second S2 review failed, on exec-unafsreplace at d5c16dc43

## Why
- The second independent review (scratch/fold/NOTES.txt "S2 SECOND REVIEW"; scratch/unafsreview2/NOTES.txt, zz_review2.rs) found that the verbs held under every run and the contract did not: a caller could still be told something false.
- Its seven defects: r5 a failed flush after an Ok slot write read back from a write-back cache as Landed (the old file after a cut); r2/r2b a late `Doubt::resolve` answered Landed for another commit with an equal root record; r9 a read-back-landed commit did not move `commit_stats().commits` (the kernel's restart fence); r7 reads on a Poisoned or Unknown instance showed a tree that did not land; r4 a write that errors and lands later made NotLanded false, with the assumption unstated; r8 eight entry points answered `NoSpace` and `reclaim_drain` Ok on a Poisoned instance; r10/r14 `last_commit()` started Landed and could name another operation's commit.

## Design and measure
- `contract2-design.md` here (the scratch copy is scratch/unafscontract2/design.md).
- One independent read-only agent measured it against the code and the reviewer's notes, asked specifically for a NEW way a caller could be told something false.
- Round 1 FAIL (refusing reads would make the unchanged kernel fold `MustRemount` into "no such path"; `commit_answer` on a non-Settled entry; grow, flip after a read-back landing, the fence and SD are half closed).
- Round 2 FAIL (grow's stop against the Result-op rule; a mid-op `NoSpace` from a poisoned allocator; the read view's invariant and fields; `migrate_pending`).
- Round 3 FAIL (the Err clause with a landed version drop; grow's wording on v6; `fsck(true)` as a second mid-op exit).
- Round 4 FAIL (the precedence of `MustRemount` over a drop commit's own error).
- Round 5 `MEASURE: PASS`, no remaining findings.
- Every finding was fixed in the design before the first edit to the tree (sections 11 to 14).

## What was built (the crate; no kernel file; no record, field, flag or stamp)
- The device contract (W, F, E, R) on `BlockDevice` (`src/storage.rs`) and on `Doubt` (`src/fs.rs`), cited by `Landing`, `Replaced`, BP-storage-29 and unafs-records.md.
- `Doubt` carries the commit's identity (`Written`: the (block, digest) of every tree block the instance wrote for the transaction, recorded at `write_fresh`, `hold_block`'s spill, `DeviceStore::write`, `commit_stage`, and the staged blocks in `flip`); `Doubt::resolve` = flush, `read_active`, old -> NotLanded, new -> every identity block must read back, else Unknown.
- `commit_flip` counts `slot_writes_issued` before the slot write; Landed only after the flush after it returned Ok.
- `txn_unwind` settles the armed doubt through `resolve`; a Landed settlement sets the root and counts the commit before the reload, keeps `unwinds` when the reload worked (a staged commit's flip answers Landed), and the call answers Ok.
- `commit_answer`, `stage_answer`, `flip_answer` -> `CommitError { cause, fate: NotLanded / Unknown(doubt) / Refused }`; `commit`, `stage`, `flip` are those with `map_err`; `last_commit` removed.
- `read_gate`: the read view on a non-Settled instance (flush, `load_committed`, the same fields the unwind installs, refmap poisoned); any unwind on a non-Settled instance drops it; `inode_block` answers None before it.
- `write_gate` first in every public mutating entry point (the eight the review named, `reclaim_drain`, `snapshot_drop`, `snapshot_drop_enqueue`, `grow`, `grow_interrupted_before_superblock`); `fsck(false)` takes `read_gate`.
- `grow` re-runs itself after a read-back-landed GROW commit; `fsck(true)` stops unless Settled after `reindex_names` and unwinds on every error after its first change; `nospace_room` returns `MustRemount` on every non-Settled exit and a failed drop's own error while Settled; `migrate_pending` follows the reload and clears only when the migration finished.

## Host tests (`contract2-host-tests.txt`)
- `cargo test -p unafs --no-fail-fast` (debug): before 310 passed / 0 failed / 1 ignored (40 result lines, rc=0); after 336 / 0 / 1 (44 result lines, rc=0).
- Every test that passed before passes after; 26 new.
- New files: `tests/replace_review2.rs` (20: the reviewer's r2..r14 adapted, r2c, r7b, r12b, r15, grow), `tests/replace_cache.rs` (3), `tests/contract_api.rs` (3).

## The enumerations (`contract2-enumeration.txt`; release, `--nocapture`; every run judged against the remount of the medium taken after a cut)
- `replace_logic` (the 48 cases): write faults 54,930 runs (Landed 11,056, NotLanded 43,730, Unknown 144: resolved new 48, old 96); read faults 673 (NotLanded 673); a write fault then every later read failing 55,296 (Landed 192, NotLanded 44,240, Unknown 10,864: resolved new 10,816, old 48).
- The write+read count grew from 44,576 (SR10245) because a resolve now reads the identity blocks too; a failed identity read is Unknown (the conservative answer), resolved through the revived device to the medium's side.
- `replace_review` (the first review's enumerations): 43,839 runs (Landed 9,618, NotLanded 33,942, Unknown 279).
- `replace_review2`: r12 v6 every fault 440 (Landed 82, NotLanded 322, Unknown 36); r13 full versioned volume 660 (Landed 88, NotLanded 546, Unknown 26).
- `replace_cache`, the replace verbs (5 cases x autocommit and split, every write k x 5 modes, every write k ErrBefore/ErrAfter with later flushes failing, every flush f failing once and from f on): write-through 1,026 (Landed 215, NotLanded 751, Unknown 60: resolved new 30, old 30); write-back 1,026 (Landed 215, NotLanded 751, Unknown 60: resolved new 0, old 60).
- `replace_cache`, the Result ops (create_file, write_data, set_attribute, rename, unlink, truncate_data; both devices): 1,122 runs (Ok 132, Err with the op's doubt 72, Err not landed 918), each by the Result-op rule.
- In all 157,890 judged replace runs: Landed 21,466, NotLanded 124,955, Unknown 11,469.
- `contract_api`: 91 public fns classified (Mutate 38, Read 22, Accessor 19, Config 6, Lifecycle 5, Resolve 1); 152 mutate calls on Poisoned and Unknown instances, autocommit on and off, each `MustRemount` with zero reads and zero writes; 46 reads each equal to a new mount's answer, and `MustRemount` on a stopped device.
- The reviewer's cases: r2 and r2b (records equal in every field) resolve Unknown; r4 Drain -> Landed and true, Fail -> Unknown, Lie (outside the contract) -> NotLanded and the late landing makes it false, recorded as the assumption's price; r5 write-back with every flush failing once or from then on: no Landed with the old file after the cut; r7 reads show the medium's tree; r9 a read-back landing moves `commits` and `slot_writes_issued`; r14 12 runs, each NotLanded with the old file and `commits` moved by the drop only; r15 a third valid record is Unknown in the instance and late.

## Mutations (`mutations-contract2-red.txt`; five contract binaries in release, files restored and compared byte-equal)
- MA Landed on a failed flush (`commit_flip` ignores its flush error): 3 red (r5, the write-back replace enumeration, the Result ops).
- MA2 `resolve` reads back without its flush: 4 red (r4, r5, the write-back enumeration, the Result ops).
- MB `resolve` compares only the root record fields: 2 red (r2, r2b).
- MC reads on a Poisoned instance from RAM (no read view): 3 red (the API read test, r7, r7b).
- MD `name_index_mark` without `write_gate`: 2 red (the API mutate test, r8).
- ME `slot_writes_issued` counted after the slot write returned Ok: 1 red (r9).
- MF a valid record that is neither old nor new taken as NotLanded: 2 red (r15, r3).

## For S3
- `FOR-S3.md` here, rewritten whole: the device contract with what SD, AHCI and NVMe must do; the restart fence rule (`slot_writes_issued` unmoved and Settled); the autocommit path and the split path; discard inside the same hold after a resolve through the instance's device; Busy cases; the person's words.

## What stays an assumption for the kernel step
- The device contract. SD breaks E and F on a CMD24 DATA_DONE or programming-busy timeout until S3 changes its flush or its failure mode; until then NotLanded and the read view can be wrong on SD after such a timeout.
- The restart fence still uses `commits` (counts read-back landings now) and not `slot_writes_issued`; a Busy after an N2 or Unknown slot write still discards the instance and reruns the closure until S3.
- The kernel does not yet discard a non-Settled instance; its reads take the read view or answer `MustRemount`, which fs/vfs.rs folds into NoSuchPath.
- The identity digest is 64 bits and not cryptographic: a different block content matches with probability about 2^-64 for data not crafted against it.

## The LEDGER row's gate
- `unaos/scripts/ledger-check.sh` reads SR10246: with its status set to a bogus word for one run it printed `docs/dev/LEDGER.md:2114: SR10246 status `bogusword — probe` does not begin with one of open · fixed-unflown · flown · landed · dropped`; restored, no finding names SR10243, SR10245 or SR10246 (the only line naming one is GATE-BRANCH's census of this executor branch's tip, `exec-unafsreplace d5c16dc43 ... UNREGISTERED`, inherited: an executor branch closes only by a fold line).

## `./arroyo check` (`contract2-arroyo-check.txt`)
- `cd unaos && CARGO_BUILD_JOBS=4 ./arroyo check`, whole, to its end, at da5af9567 with a clean tree: rc=1.
- 98 of 98 kernel cfg legs rc=0; GATE-BRACES balanced (516 files); userspace x86_64 (15 crates) and aarch64 (11) OK; host suites green (root workspace 20 crates, kernel workspace net and rast); gates 23 of 25 green.
- Every red is one the brief names as inherited: GATE-FAMILY (+current +release +sample), GATE-ROOTS (crates/user-linux-rust), gates `status` and `deps`.
- No kernel file needed an edit: the crate signatures the kernel calls (`commit`, `stage`, `flip`, `commit_stats`, the reads) are unchanged.
