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

# UNAFSCONTRACT3 (LEDGER SR10250) — the third S2 review's findings closed, on exec-unafsreplace at ab81964f8

## Why
- The third independent review (scratch/fold/NOTES.txt "S2 THIRD REVIEW"; scratch/unafsreview3/NOTES.txt, zz_review3.rs x1..x11, collide.py) found the verbs and the in-transaction answers true under the device contract, and seven narrower defects.
- D1: the instance's pending doubt (`UnaFS::doubt()` / `resolve()`) could belong to a commit that was not the caller's (the v6 -> v7 migration's second commit, a version drop's commit, `snapshot_drop`'s drain); FOR-S3 told the kernel to resolve it and give that answer for the save.
- D2: `block_digest` was an unkeyed invertible 64-bit mix; a second preimage is one solve of the last word, so a late resolve could answer a false Landed for crafted data.
- D3: "any other Err = no commit carrying them landed" was false for `snapshot_drop`.
- D4: the host `FileDevice` broke clause F (Linux marks pages clean after an fsync error); FOR-S3 named only emmc2 and audited no other driver against the contract.
- D5: four of the reviewer's mutations (N1b, N1c, N2, N6) were green on the suite before x9 / x9b / x10 / x11.
- D6: the API gate matched one source shape in four files; the public fields `device` and `superblock` were ungated routes to the medium.
- D7: storage.md :102 named `last_commit`; FOR-S3's discard facts were wrong; its path list covered saves only.

## Design and measure
- `contract3-design.md` here (the scratch copy is scratch/unafscontract3/design.md).
- One independent read-only agent measured it against the code and the reviewer's notes, asked to name any sentence still stronger than the code.
- Round 1 FAIL: a split-path version-drop flip carries the drop's doubt (the design said a drop's doubt is never carried); twelve findings (the autocommit-off rule's op list, the grow/fsck first-commit arm, the RMW slot write and sector atomicity, W's durability wording, the latch across reopen, tools/unafs mounting FileDevice, the digest claim's conditions, a shipped mutable device route, parser gaps, citations, the shell `snap` verbs).
- Round 2 FAIL: "the old file untouched" after a drop flip is false for a chunked write_data whose earlier chunks landed; five smaller findings.
- Round 3 `MEASURE: PASS`, "Sentences stronger than the code: none found"; one nit (write_data's drop with no chunk cursor) folded in as R3.7.

## What was built (crate; no record, field, flag or stamp; the kernel lines are the D6 accessors only)
- D1: `UnaFS::doubt()` and `UnaFS::resolve()` removed; a `Doubt` reaches a caller only inside `Replaced::Unknown` / `CommitFate::Unknown`; `UnaFS::resolve_doubt(&doubt)` settles an answer's doubt through the instance's device; the rule (answer final, resolve only the carried doubt, standing decides only reuse) on `Doubt`, `Landing`, `CommitFate`, `CommitError`, `Standing`, `Replaced` and its variants, `standing`, `commit_answer`, `flip_answer`, `OpAgain`; the gate's FORBIDDEN list names `doubt`, `resolve`, `last_commit`.
- D2: `block_digest` = SHA-256(block LE || bytes) via `crypto_core::sha2` (already a dependency, no_std, linked by the kernel); `Written` and `Doubt` carry `[u8; 32]`; the staged blocks' digests are computed in `StagedCommit::write_staged` (outside the caller's lock) into a `OnceCell` the flip reads.
- D3: the Result-op rule rewritten on `CommitStats`, `snapshot_drop`, `grow`, fsck and in unafs-records.md: single-commit ops ("may or may not" for an Err with standing Unknown and a cause that is not MustRemount), the four multi-commit ops read by `commits`; `snapshot_drop`'s answer made exact through the counter (no signature change: the kernel calls it).
- D4: the contract is W, F, R (E dropped) plus S for crash consistency, on `BlockDevice`, `Doubt`, the module doc and every crash-consistency sentence; `storage::Latch<D>` latches the first write or flush error; `FileDevice` is a `Latch` over the file plus a process registry keyed by (st_dev, st_ino), checked by every call of every value.
- D5: tests/replace_review3.rs: x1 (raw device reproduces the out-of-contract false Landed; under `Latch` the answer is Unknown and true), x1b (`FileDevice` on /dev/full), x2..x11 adapted, the multi-commit census, snapshot_drop over every fault, x8 in four shapes, the digest bench (`#[ignore]`).
- D6: fields `device` and `superblock` crate-private; `superblock()`, `device()`, `into_device()`, `read_block_raw()`, `resolve_doubt()`; `test_device_mut()` only under the non-default `test-device` feature (self dev-dependency); tests/contract_api.rs scans every `.rs` under src/ (comments, strings, raw strings, char literals blanked; every impl of the type or an alias, any qualifier; trait impls; free fns naming the type; fields; macro bodies) and carries the planted-shape scanner test.
- D7: FOR-S3.md rewritten whole (the weakest contract, the per-driver table with the false answers today, whose doubt, every mutating kernel path, the reviewer's nine-item work list in order); storage.md BP-storage-29 CHANGED clause and the section-5 row; unafs-records.md.
- Kernel (D6 only, line-neutral, `contract3-kernel-lines.txt`): `.superblock.` -> `.superblock().`; `core::mem::take(&mut fs.device)` -> `fs.into_device()` (the `drop(fs)` after it a comment); keyring.rs and fs/unafsgrow.rs resize the image between `into_device` and a remount (keyring.rs sets the key slot after the remount, before the grow); the K8b fixture reads raw blocks through `read_block_raw`; tests.rs reads through `device()`. Host crates edited the same way: tools/unafs, tools/unafs_bench, handlers/geode tests, handlers/vaire.

## The digest's cost (`bench-cost.txt`)
- Bytes hashed per commit: 4104 per tree block the transaction writes; a 4 MiB replace writes 1031 blocks (`last_commit_blocks=1031`), 4,231,224 bytes.
- Host, release, MemDevice, median of 21 runs: `replace_data` of 4 MiB 0.851 ms before, 11.854 ms after (+11.0 ms); hashing 1030 blocks alone: old mix 0.656 ms, SHA-256 11.132 ms.
- On the split path the staged blocks are hashed in `write_staged`, with the caller's lock released; the whole-commit path (aarch64 and every non-`wc` x86 build) hashes inside the commit's hold.

## The enumerations (`contract3-enumeration.txt`; release, `--nocapture`; every run judged against the remount of the medium taken after a cut)
- `replace_logic` (the 48 cases): write faults, and a write fault then every later read failing, 110,226 runs (Landed 11,248, NotLanded 87,970, Unknown 11,008, every Unknown resolved to the medium's side); read faults 673 (NotLanded 673). The same counts as SR10246: the change moved no answer.
- `replace_review` (the first review's): 2fault 17,209 runs (Landed 2,324, NotLanded 14,729, Unknown 156); the per-case lines are in the file.
- `replace_review2`: r12 v6 every fault 440 (Landed 82, NotLanded 322, Unknown 36); r13 full versioned volume 660 (Landed 88, NotLanded 546, Unknown 26); r14 12 runs, each NotLanded with the old file.
- `replace_cache`, the replace verbs: write-through 1,026 (Landed 215, NotLanded 751, Unknown 60: resolved new 30, old 30); write-back 1,026 (Landed 215, NotLanded 751, Unknown 60: resolved new 0, old 60).
- `replace_cache`, the Result ops (six ops, both devices, autocommit and the autocommit-off + `commit_answer` arm): 2,244 runs (Ok 264; Err with a doubt or "may or may not" 144; Err not landed 1,836); every staged-arm doubt resolved to the medium through the answer's doubt and through `resolve_doubt`.
- `replace_review3`: snapshot_drop every write fault x 5 modes x 3 read-back states, v7 and v6: 480 runs (ok 4, err-dropped 208, err-kept 242, err-maybe 26), each by the counter rule; x4 20 runs, 0 wrong; x8 four shapes as the design states; x6 Unknown; the census (reclaim_enqueue 1 commit, snapshot_drop 2, grow 2; on v6 every single-commit op 2).
- `contract_api`: 100 public items classified (Mutate 38, Read 23, Accessor 20, Config 6, Lifecycle 9, Trait 2, TestOnly 1, Resolve 1); 152 mutate calls on Poisoned and Unknown instances, each `MustRemount` with zero reads and writes; 48 reads each equal to a new mount's, and `MustRemount` on a stopped device; 12 planted scanner shapes found, the pub(crate) / private / field / macro controls hold.

## Mutations (`mutations-contract3-red.txt`)
- The reviewer's four that were green before their tests: N1b red (x9, x9b), N1c red (x9b), N2 red (x10), N6 red (x11).
- The reviewer's others: N1 7 red, N3 3, N4 2, N4b 1, N4c 2, N5 1, N8 1; N7 and N9 green, as in the review (its control and its benign case).
- N7 (the identity not cleared at an unwind) is an equivalent mutant for every answer: the stale entries name blocks the failed transaction wrote, which still hold those bytes unless a later write in the next transaction rewrote them, and that later entry wins in `Written::ident`; no resolve can differ.
- N9 (`unwinds` bumped after a read-back landing whose reload worked) is equivalent for every answer a driver can observe: the flip that landed answers Landed on its own path, and a second flip of that stage is never issued (`in_flight` is false after any landing).
- The earlier passes' 22 (A1-A8, P6-P8, R1 ported, R3-R5, MA, MA2, MB-MF): all red.
- This arc's C1-C7: all red (C1 by the gate's FORBIDDEN list; C2 and C3 by x6 and r2/r2b; C4 by r9; C5 by x1; C6 by x1b; C7 by the split enumerations).
- The D6 planted shapes (an impl with extra bounds, a where clause, `pub unsafe fn`, `pub const fn`, an impl in src/query.rs, an impl through the `FileSystem` alias, a `pub` field): each red by `every_public_fn_is_classified`; the control (`pub(crate) fn`) green.

## Host tests (`contract3-host-tests.txt`)
- `cargo test -p unafs --no-fail-fast` (debug, to its end): before (ab81964f8) 336 passed / 0 failed / 1 ignored (44 result lines, rc=0); after (211ecbe09) 353 / 0 / 2 ignored (45 result lines, rc=0); every test that passed before passes after; 17 new; the new ignored one is the digest bench.
- `cargo test -p unafs-cli --no-fail-fast`: 4 / 0 before and after (rc=0).

## `./arroyo check` (`contract3-arroyo-check.txt`)
- `cd unaos && CARGO_BUILD_JOBS=4 ./arroyo check`, whole, to its end, at 211ecbe09 with a clean tree: rc=1.
- 98 of 98 kernel cfg legs green; GATE-BRACES balanced (516 files); userspace x86_64 (15 crates) and aarch64 (11) OK; host suites, kernel workspace (net, rast) green; gates 23 of 25 green.
- Every red is one the brief names as inherited: GATE-HOSTTESTS (one root-workspace test, gneiss_pal `api::claudecode::tests::the_second_turn_resumes_the_same_cli_session`, "Text file busy (os error 26)"), GATE-FAMILY (+current +release +sample), GATE-ROOTS (crates/user-linux-rust), gates `status` and `deps`.

## The LEDGER row's gate
- `unaos/scripts/ledger-check.sh` reads SR10250: with its status set to a bogus word for one run it printed `docs/dev/LEDGER.md:2115: SR10250 status `bogusword — probe — built and host-teste` does not begin with one of open · fixed-unflown · flown · landed · dropped`; restored (the file copied back and compared), no finding names SR10243, SR10245, SR10246 or SR10250 (the one line naming this branch is GATE-BRANCH's census of its tip, inherited: an executor branch closes only by a fold line).

## What stays an assumption for the kernel step
- The device contract: today the Pi, the rMBP card, the Orin and USB break it on the paths FOR-S3 section 1 names (the Orin also W); their fixes need metal.
- S (a sector lands whole or not) for crash consistency.
- The fence, the discard on the standing, the answer mapping on every mutating path, and the NoSuchPath fold are S3's (FOR-S3 sections 3 to 6).
