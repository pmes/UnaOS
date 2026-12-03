# UnaFS replace verbs and result contract — independent review 4

Subject: branch exec-unafsreplace at 211ecbe09, detached worktree `/root/unaos-bench/scratch/cloud/wave36/rev-unafs`, crate `unaos/libs/fs/unafs`.
Nothing was committed, switched or pushed. The worktree's only change is one untracked file, `unaos/libs/fs/unafs/tests/zz_review4_faults.rs`.
All runs: host cargo, `--release`, the brief's env. Line numbers are at 211ecbe09.

## VERDICT

FALSE ANSWER: 2 case(s) under the device contract as the code and FOR-S3 state it (clauses W, F, R).
Both need a failed write that leaves "other bytes" on the medium, which clause F names as permitted.
Both disappear when S (each 512 B sector lands whole or not at all) is made a condition of the answers.

NO FALSE ANSWER FOUND under W, F, R and S together, in these populations:
- replace verbs, single fault, every index: 33,842 runs. 17 scenes x 3 device shapes; every write index x 7 write faults x 7 after-fault behaviours, every flush index x 2 flush faults x 7, every read index x a read error.
- replace verbs, 2 to 4 random faults per run: 20,400 runs (400 per scene and shape, seed 13896553454461808151).
- a 9 MiB replace on a 48 MiB volume, sampled: 2,326 runs (89 of 2,313 write indexes, both flushes, autocommit and split, write-through shape only).
- barrier flush error then a power cut at a slot write: 640 runs.
- seven Result ops read by the FOR-S3 section 2 rule: 35,464 runs (v7, v7 with versioning, v6; autocommit on, and autocommit off then `commit_answer`).
- inside those, 26,432 `Doubt::resolve` calls on the answers' own doubts, each judged against a fresh mount.

Outside the contract I found one more way to a false certainty (a doubt resolved through another device) and confirmed the weak-device cases FOR-S3 lists.
One liveness defect: an instance that says Settled and refuses every replace on a healthy device.

The 17 scenes: small file (replace_data, replace_data keeping a version, replace_fresh, a caller's open transaction, split replace_data, split replace_fresh); a six-extent file; a full versioned volume that drops a version (autocommit, split with RunAgain and resume_again, keep-version, replace_fresh); v6 volumes that migrate on first commit (autocommit, split, replace_fresh, open transaction); v6 and full versioned together (autocommit, split).
The 3 device shapes: volatile write cache with single-sector slot write; write-through; volatile cache with the trait-default whole-block slot write.
The oracle: after every answer, every image a power cut could leave (nothing of the cache, all of it, the root block alone, all but the root block, three random subsets in random order) is mounted fresh on the crate's `MemDevice` and the file is read.

## Findings

### 1. v6 volume: `Landed` while the medium does not mount (inside W, F, R; outside S)

- Scenario: first commit on a v6 volume is a replace; the migration's block-0 rewrite answers an error and leaves other bytes in block 0; the device stays up.
- Told: `Replaced::Landed`, standing Settled, `commits` = 1. The same for the seven Result ops (`Ok`) and for `commit_answer` (`Ok`).
- Medium: a fresh mount fails with `Superblock(InvalidMagic)`.
- Test: `r4_v6_landed_then_block0_holds_other_bytes` in `tests/zz_review4_faults.rs`.
- Reproduce (from the worktree root, brief env): `cargo test --offline --release -p unafs --test zz_review4_faults -- r4_v6_landed --nocapture`
- Output: `[r4 v6] write 7 (slot writes [6, 8]) answers Err with other bytes on the medium: verb=Landed standing=Settled commits=1 fresh mount sees NoMount("Superblock(InvalidMagic)")`
- Code: `migrate_maps` fs.rs:1706 (`write_superblock` fails after the first commit landed), then `answer` fs.rs:1675 (`Err(_) if self.call_landed => Ok`), then `replace_txn` fs.rs:3014.
- Counts: 196 of 35,464 Result-op runs (all v6, all at the block-0 write); part of the 445 lines the single-fault pass filed as "W, F, R kept, S broken".
- Class: inside the contract as written. storage.rs:132-139 and fs.rs:717-734 say every answer is true for a device that keeps W, F, R, and F allows a failed write to be on the medium as "other bytes". S is stated only as a condition of crash consistency.
- A failed write that respects S (never lands, lands whole, lands at the next flush, first half new) gave no false answer at this index.

### 2. Whole-block slot write: `NotLanded` (or v6 `Landed`) while the medium has no valid root (inside W, F, R; outside S)

- Scenario: a device whose sector write is the trait default (read-modify-write of the 4 KiB root block: `MemDevice`, `FileDevice`). A root-slot write answers an error and leaves other bytes over the block, so both slots are gone.
- Told, full versioned volume, the version-drop commit's slot write: `NotLanded { cause: MustRemount }`. FOR-S3 section 8 gives the words "not saved; the old file is untouched".
- Told, v6 volume, the second migration commit's slot write: `Landed`.
- Medium: a fresh mount fails with `CorruptVolume("no valid root record")`.
- Test: `r4_inside_contract_every_write_flush_read`, lines tagged `WFR-ONLY` in `logs/r4-inside.log` (scenes `full-versioned/*` and `v6*` with `rmw=true`).
- Output: `[full-versioned/data/auto through=false rmw=true w={10: ErrGarbage} ...] answer NotLanded(MustRemount unwound=true): told NotLanded; a fresh mount of the medium (cut image 'none') sees NoMount("CorruptVolume(\"no valid root record\")")`
- Code: `nospace_room` fs.rs:2849-2856 maps the drop commit's doubt to `MustRemount`; `replace_txn` fs.rs:3018 answers NotLanded. For v6: `answer` fs.rs:1675.
- Class: as finding 1. The replace's own slot write in the same state answers Unknown, which is true.

### 3. A doubt resolved through another device answers with certainty (outside the crate's contract)

- Scenario: an `Unknown` answer whose commit did land; the doubt is resolved through a device holding the volume as it was before the save.
- Told: `Landing::NotLanded`.
- Medium: the volume holds the save.
- Test: `r4_doubt_resolved_through_an_older_copy_of_the_volume`.
- Reproduce: `cargo test --offline --release -p unafs --test zz_review4_faults -- r4_doubt_resolved --nocapture`
- Output: `[r4 wrong-device] own device: resolve=Landed, a fresh mount sees New; the older copy: resolve="NotLanded"`
- Code: `Doubt::resolve` fs.rs:787-802 is public, takes any `BlockDevice`, and answers NotLanded on record equality alone (fs.rs:792). The superblock carries no volume identity (superblock.rs:162-172).
- Counts in the single-fault pass: 1,482 certain answers through the pristine image, 858 of them NotLanded while a cut image of the real medium holds the save.
- Class: outside. The rustdoc says "the volume's device"; the type cannot check it. Real behaviour it models: a mirror (`install/unafsmirror.rs`), a restored image, a second disk written from the same installer image, or a handle that now names another disk (the kernel's own comment at fs/unafs.rs:227-231 says the Global row can be clobbered by another enumeration). FOR-S3 section 5 tells S3 to carry a doubt out and resolve it later through a rebuilt device.

### 4. Liveness: a Settled instance refuses every replace after one read error

- Scenario: one read error on a refcount-map leaf inside a replace; the device is healthy before and after.
- Told: first replace `NotLanded` (true). Standing Settled. The next four replaces all `NotLanded { Io("refcount map leaf unreadable"), unwound: false }`; `create_file` answers `Err(NoSpace)` on a volume that is not full.
- Medium: unchanged and healthy; no answer about landing is false.
- Test: `r4_settled_instance_refuses_after_one_read_fault`.
- Reproduce: `cargo test --offline --release -p unafs --test zz_review4_faults -- r4_settled_instance --nocapture`
- Output: `[r4 sticky] read fault at read 1: first=Ok(NotLanded("Storage(Io(\"refcount map leaf unreadable\")) unwound=false")) standing=Settled; then on the healthy device 4 replaces=[... 4 x NotLanded ...] create_file=Err(NoSpace) write_data=Ok(())`
- Code: `RefMap::allocate` refmap.rs:430 returns None while a fault is recorded; `no_space_or_fault` fs.rs:2874-2881 reports it and does not clear it; `txn_guard` fs.rs:2197-2206 does not unwind when nothing was staged; the fault is taken only in `commit_stage` fs.rs:1839. The refusal ended when another op (`create_file`) unwound.
- Why it matters for S3: FOR-S3 line 72 says Settled means the instance may be used again, and section 5 tells S3 to discard on the standing, not on the Err. With that rule a save loop that only calls `replace_data` is refused until something else unwinds. Today `write_root` discards on any Err, which hides it.
- Counts: 33 of the 33,842 single-fault runs.

### Outside the contract: the weak devices (confirmed, as FOR-S3 section 1 says, plus one case it does not list)

Test `r4_outside_contract_weak_devices` (never asserts; `logs/r4-outside.log`). One fault at every write or flush index, 17 scenes x 2 shapes.

| Device behaviour | Runs | Lines false of the medium | What the caller is told | Real device |
|---|---|---|---|---|
| write answers Ok, never lands (W broken) | 566 | 621 | Landed; file corrupt or old | Orin card without CMD13 |
| write answers Ok, cached, dropped by an Ok flush (F broken) | 566 | 627 | Landed; file corrupt or old | cache lost under a no-op flush |
| write answers Err, lands later (F broken) | 566 | 938 | NotLanded for a save that lands; or a later Landed over a reused block | SD CMD24 / CMD25 timeout |
| write answers Err, bytes stay readable from a cache (R broken) | 566 | 52 | Landed by read-back; medium holds the old file | a cache filled by a failed write |
| flush answers Ok and drains nothing (F broken) | 128 | 59 | Landed; lost at a cut | USB without SYNCHRONIZE CACHE |
| flush answers Err and drops the cache, next flush Ok | 128 | 0 | none false with this model | fsync-once without a read cache |

The case FOR-S3 does not list: a timed-out write of a TREE block (not the slot).
The replace answers NotLanded (true) and the instance stays Settled; the next replace reuses the block and answers Landed; the late write then lands over it.
Output: `[small/data/auto ... w={0: ErrLate} ...]: Settled instance reused: third replace told Landed, the medium (cut 'all') sees Other("doc.txt holds 12299 bytes that are neither")`.
The kernel's read-ahead window keeps R on the mount device: fs/unafs.rs:308 and :354-357 invalidate it on a failed write (read, not executed).

### Observations (no false answer)

- Same bytes saved again: a commit that never landed, then the identical save after a remount with the same clock stamp; the first commit's doubt then resolves `Landed`. With the clock one second later it resolves Unknown. Test `r4_late_resolve_after_the_same_bytes_are_saved_again`; 1,360 such Landed in the single-fault pass. True of the bytes on the medium, not of the first commit. S3 must not read a late Landed as "the first save survived".
- Other bytes saved instead (one byte differs, same size): every late resolve answered Unknown.
- NotLanded after a version drop: contents old, the file's kept version gone. Test `r4_notlanded_after_a_version_drop_landed` prints `versions of doc.txt 1 -> 0`. The rustdoc says this (fs.rs:902-903); FOR-S3 section 8's words do not.
- No split op answered Unknown from HOLD 1 in any split scene (FOR-S3 line 113 holds in these runs).
- The read view of a non-Settled instance never returned bytes a fresh mount did not read (under S).

## Baseline

The seat's run in `rev-unafs-logs/suite.log` had stopped inside `tests/replace_logic.rs` with no process left. I ran the suite again in release, in two parts because the first was cut by a 30-minute background limit:
- `logs/baseline-release.log`: 31 targets ok, from the first target through `replace_cache`; cut during `replace_logic` (14 of 17 passed at the cut).
- `logs/baseline-release-part2.log`: `replace_logic` 17 passed (2,015 s), `replace_review` 17, `replace_review2` 20, `replace_review3` 15 (1 ignored), `reserve_logic`, `snapshot_logic`, `snapshot_read`, `soul_logic`, `time_logic`, `tree_logic`, `versions`, `xts` ok; rc=0.
- Not run: the doc-tests, and the debug profile the seat's run used.

## Mutations

One at a time in a scratch copy (`mut/unafs`, target dir `tgt-rev-unafs-mut`), against the author's seven contract binaries: `replace_logic`, `replace_cache`, `replace_review`, `replace_review2`, `replace_review3`, `contract_api`, `commit_split`.
"Quick" = those binaries without the five `_big_` tests. The unmutated copy is green on the quick set (`logs/mut-M0.log`).

| # | Mutation (file:line) | Author's seven binaries | Reviewer's tests |
|---|---|---|---|
| M1 | no flush before the read-back (`Doubt::resolve` fs.rs:788) | caught: `replace_verbs_write_back_every_write_and_flush`, `r4_a_write_that_lands_after_its_error_under_the_device_contract`, 8 failed lines | not run |
| M2 | no flush after the slot write (fs.rs:1974 removed) | caught: `r5_a_failed_flush_on_a_write_back_device_is_never_landed_by_the_cache`, 8 failed lines | not run |
| M3 | the verb answers the instance's pending doubt (fs.rs:3018) | caught: `r13_full_volume_drop_commit_faults`, 6 failed lines | not run |
| M4 | resolve compares the generation only (fs.rs:792-793) | caught: `r15_a_valid_record_that_is_neither_old_nor_new_is_unknown` | not run |
| M5 | the latch never latches (storage.rs `Latch::note`) | caught: `x1b_file_device_latches_its_first_write_or_flush_error_for_the_file`, `x1_a_flush_that_fails_and_forgets_...` | not run |
| M6 | the pre-flip barrier flush error swallowed (fs.rs:1823) | NOT CAUGHT (quick and the five `_big_` tests, rc=0) | caught: `r4_barrier_flush_error_then_a_cut_at_the_slot_write` 40 lines, `r4_inside_contract_random_multi_fault` 421 lines |
| M7 | the post-slot flush error swallowed (fs.rs:1974) | caught: `r5_...`, 8 failed lines | not run |
| M8 | `answer` ignores `call_landed` (fs.rs:1675) | caught: `a_v6_volume_whose_first_commit_is_a_replace_answers_landed_...`, `r12_v6_volume_replace_every_fault`, 7 failed lines | not run |
| M9 | the read view installed without a flush (fs.rs:1505) | caught: `x10_read_view_never_serves_an_unflushed_slot_from_the_cache` | not run |
| M10 | `slot_writes_issued` counted after the write (fs.rs:1969) | caught: `r9_commits_count_every_landed_commit_and_issued_counts_every_slot_write` | not run |
| M11 | a missing identity reads as a match (fs.rs:806-808) | NOT CAUGHT (quick and the five `_big_` tests, rc=0) | not caught (no test can make the state) |
| M12 | `write_staged`'s flush error swallowed (fs.rs:693) | NOT CAUGHT (quick and the five `_big_` tests) | caught: `r4_barrier_...` 13 lines, random 57 lines |
| M13 | the failed-file registry not consulted (storage.rs `FileDevice::shared`) | caught: `x1b_file_device_latches_...` | not run |
| M14 | a drop commit's error keeps its cause on a non-Settled instance (fs.rs:2854) | NOT CAUGHT (quick and the five `_big_` tests, rc=0) | not caught (barrier, random, big); the inside and Result-op passes were not run on it |
| M15 | an unsettled doubt leaves the instance Settled and reloads (fs.rs:4446-4448) | caught: 46 failed lines | not run |
| M16 | the whole commit does not record held blocks in the identity (fs.rs:1848) | NOT CAUGHT (quick and the five `_big_` tests) | caught: random 62 lines, all "resolve after OTHER bytes saved: told Landed" |

Logs: `logs/mut-<name>.log` (quick), `logs/mut-M6-big-tests.log`, `logs/mut-M11-big-tests.log`, `logs/mut-M6-reviewer-tests.log`, `logs/mut-M12-...-big-and-reviewer.log`, `logs/mut-M14-...`, `logs/mut-M16-...`, summaries `logs/mut-summary-quick.txt`, `logs/mut-survivors.txt`.
The six mutations the brief names are M1, M2 (and M7), M3, M4, M5, M6 (and M12).

### M6 and M11

Both are gaps in the tests. The code at the tip is right in both places.

M6 (and M12, its split-path twin). The barrier's job is ordering: the tree must be durable before the root sector names it.
A swallowed barrier error does not change any Landed or NotLanded answer on a device that keeps F, because the flush after the slot write settles everything or the commit is answered Unknown. That is why every answer-judging test stays green.
What it breaks is the medium after a cut: the root sector can land without its tree, and the volume then mounts to neither file.
The author's fault device cannot express that: its cut drops the whole write-back cache (`tests/common/replace_harness.rs`, `self.cache.clear()` on a cut) and never lands a subset, and no `_big_` test arms a flush fault (grep of `flush_fault` in `replace_logic.rs` and `replace_review.rs`: 0 hits).
Executed evidence: on the tip `r4_barrier_flush_error_then_a_cut_at_the_slot_write` is green (640 runs, 0 lines); on M6 it prints 40 lines such as `answer Unknown; a fresh mount of the medium (cut image 'root-only') reads neither file: NoMount("CorruptVolume(\"map node checksum mismatch\")")`, and one `told NotLanded` with the same unmountable medium on the full versioned scene.
The line the suite does not hold: fs.rs:1815-1823 ("every fresh block must be on the medium before the root flip") and `write_staged` fs.rs:693.

M11. `ident` is `None` only when `Written::note` or `Written::ident` could not allocate (`try_reserve` fs.rs:484, :498, :517). No test, the author's or mine, can make an allocation fail, so the branch at fs.rs:806-808 never runs.
The contract sentence it carries ("a missing identity ... is Unknown", fs.rs:780-781, and `Doubt::ident_blocks` fs.rs:764-766) is held by no test.
It needs a seam that makes the identity incomplete (for example a test-only cap on `Written`) before a test can hold it.

M14: the sentence "the instance may be Unknown because a version-drop commit is in doubt (`cause` is then `MustRemount`)" (fs.rs:903-904, FOR-S3 line 81) is held by no test on the branch at fs.rs:2849-2856. I did not find which runs reach that branch; the other mapping at fs.rs:2835-2840 was not mutated.

M16 is the more serious survivor. With it, the split driver's fallback (`write_staged` failed, then `commit_answer`) builds a doubt without the data and inode blocks, and a late resolve answers Landed after a different contents of the same shape was saved.
The author's suite has no run that takes that fallback into a doubt and then saves other bytes; my random pass found it 62 times.

### API gate plants

Each plant applied to the scratch copy, `cargo test --release --test contract_api` (logs `logs/gate-G*.log`, summary `logs/gate-summary.txt`).

| # | Plant | Result |
|---|---|---|
| G1 | inherent `pub fn pending(&self) -> Option<Doubt>` on `UnaFS` | red: `every_public_fn_is_classified` |
| G2 | `impl Doubt { pub fn of<D>(fs: &UnaFS<D>) -> Option<Doubt> }` | NOT CAUGHT (5 passed) |
| G3 | `impl<D> From<&UnaFS<D>> for Option<Doubt>` | NOT CAUGHT (5 passed) |
| G4 | `test_device_mut` under `cfg(any(feature = "test-device", debug_assertions))` | red: `test_device_mut_is_behind_a_non_default_feature` |
| G5 | `"test-device"` added to the `std` feature list (default pulls `std`) | NOT CAUGHT (5 passed) |
| G6 | `impl StagedCommit { pub fn force_flip<D>(&self, fs: &mut UnaFS<D>) }` writing the root slot | NOT CAUGHT (5 passed) |
| G7 | free `pub fn` in `versions.rs` returning `&mut D` from `&mut UnaFS<D>` | red: `every_public_fn_is_classified` |

The gate reads impls whose self type is `UnaFS` and free fns that name it. It does not read associated fns of other types, trait impls for other types, or features that enable `test-device` transitively (`contract_api.rs:932-934` checks only the `default` line).
The claim "an API gate scans every src file" is true of the files and false of the routes: three ways to hand out the instance's doubt or write its root slot pass it.
None of these routes exists at the tip; the gate would not stop one from arriving.

## The API gate and the kernel side

- Public routes to a `Doubt`: `Replaced::Unknown`, `CommitFate::Unknown` inside `CommitError`, `Landing::Unknown`. No other public fn returns one. `Doubt`'s fields are private; `old()`, `new_root()`, `ident_blocks()` read it.
- `UnaFS::device` and `UnaFS::superblock` are `pub(crate)` (fs.rs:366, :369). `test_device_mut` sits under `#[cfg(feature = "test-device")]` (fs.rs:1487).
- Feature leak, executed: `cargo tree -e normal,build -i unafs` shows `unafs ... default,std` for every host consumer; with dev edges it shows `default,std,test-device`. Both workspaces use resolver 2. A `cargo test` over the whole host workspace therefore builds the lib with `test_device_mut` for every member in that invocation; no non-test build has it.
- `Latch::inner_mut` (storage.rs:319) and `btree::DeviceStore::new` (btree.rs:331, writes unrecorded in the identity) are public, but nothing public hands out the instance's device or refcount map mutably.
- Kernel: `git diff ab81964f8 211ecbe09 -- unaos/crates/kernel` is 76 lines in 8 files, all field-to-accessor edits and fixtures (`into_device`, `read_block_raw`).
- Kernel callers of the contract: none. A grep of `unaos/crates/kernel/src`, `tools`, `handlers`, `vessels` for `Replaced::`, `commit_answer`, `flip_answer`, `stage_answer`, `CommitFate`, `resolve_doubt`, `.standing()`, `slot_writes_issued` finds no use. No caller can turn one answer into another yet; the base kernel still reads `commit()` / `flip()` errors as FOR-S3 sections 4 to 6 describe.

## FOR-S3.md, sentence by sentence

False or unprovable:
- Line 15, "every answer about the medium holds only under it" (W, F, R): false without S. Findings 1 and 2; fs.rs:1706, :1675.
- Line 20, "The suite shows it: `Mode::ErrAfter` and `Mode::Torn` ... every such run is judged against the medium and passes": the suite's Torn keeps sector 0 new (`tests/common/replace_harness.rs`, `block[512..].fill(0xE7)`); it never puts other bytes in block 0's first sector or over the other root slot.
- Line 47, "the next boot's resolve reads the medium as it is then": no doubt survives a boot. `Doubt` is RAM only (FOR-S3 line 130 says so; fs.rs:747-751 has no persistent form).
- Line 54-60, the list of false answers a person can be given today: incomplete. A timed-out tree-block write followed by block reuse gives a false Landed on a later save (the weak-device table above).
- Line 72, "`standing()` decides only whether the instance may be used again (Settled: yes": false for the instance of finding 4; refmap.rs:430.
- Line 79, "a resolve (early or late) answers Unknown or the truth": holds for the bytes; a late Landed can name a commit that never landed (the same-bytes observation). The sentence also assumes the device is the volume's, which the type does not check (finding 3; fs.rs:792).
- Line 130, "resolve it before any remount through a device built the same way (`SdSectorDevice::open_on(handle)`)": nothing checks that the handle still names the same disk; fs/unafs.rs:227-231.
- Line 167, "NotLanded: not saved; the old file is untouched": the contents are; versions (this file's or another's) can be gone (`versions 1 -> 0`), and under finding 2 the volume may not mount.

Checked and found to hold:
- Kernel line citations I opened at the tip all match: fs/unafs.rs :372-375, :792, :806, :814, :826, :829, :842-866, :895, :996, :1015, :3996-3997, :4147-4153, :4171-4179, :4191, :4195-4262; emmc2.rs :843-863; sdmmc_tegra.rs :499, :3799-3810; nvme.rs :204-211, :240-246; ahci.rs :460-462, :541-557; no SYNCHRONIZE CACHE under drivers/ or fs/ (grep, 0 hits).
- Lines 76-78 and 81 (Landed, NotLanded, Unknown, and the standings that can follow each): hold in every run under S.
- Lines 85-87 (the single-commit Result-op rule): hold in 35,268 of 35,464 runs; the other 196 are finding 1.
- Line 113 and 117 (HOLD 1 never answers Unknown; a drop's flip in doubt answers NotLanded for the replace): hold in the split scenes.
- Line 136 (the read view): holds under S.

Not checked: the remaining driver line ranges in section 1 (sdhc.rs, block.rs), sections 3 to 6 beyond the cited lines, and every sentence about `snapshot_drop`, `grow`, `fsck(true)`, `recover`, key slots and ciphered volumes.

## Not covered, and why

- `snapshot_drop`, `grow`, `fsck(true)`, `recover`, `snapshot_create`, `reclaim_drain` and their counter rules: not enumerated; time went to the replace verbs and the single-commit ops.
- Keyed and ciphered volumes, partition offsets, `BlockAdapter`: not run.
- A mount whose reclaim drain commits, and a doubt resolved after such a mount: not run (no scene with a pending queue).
- Chunked split `write_data` past 4 MiB and its `OpAgain` cursor: not run.
- The 9 MiB replace on the cached device shape: stopped after 20 minutes on one pass; only the write-through shape is reported.
- `FileDevice` on a real failing file: only through the author's tests under mutations M5 and M13.
- The kernel: nothing built or booted (no arroyo, no QEMU). Kernel statements are from reading at the tip.
- Debug profile and doc-tests of the author's suite.
- Two faults were combined only at random and in the barrier test; no exhaustive pair enumeration.

## Files

- Tests: `/root/unaos-bench/scratch/cloud/wave36/rev-unafs/unaos/libs/fs/unafs/tests/zz_review4_faults.rs` (untracked, 11 tests).
  Expected on the tip: 6 pass (`r4_inside_contract_every_write_flush_read`, `r4_inside_contract_random_multi_fault`, `r4_outside_contract_weak_devices`, `r4_big_replace_sampled`, `r4_barrier_flush_error_then_a_cut_at_the_slot_write`, `r4_late_resolve_after_the_same_bytes_are_saved_again`); 5 fail as repros (`r4_v6_landed_then_block0_holds_other_bytes`, `r4_doubt_resolved_through_an_older_copy_of_the_volume`, `r4_settled_instance_refuses_after_one_read_fault`, `r4_notlanded_after_a_version_drop_landed`, and `r4_result_ops_by_the_for_s3_rule` on the 196 lines of finding 1).
- Logs: `/root/unaos-bench/scratch/cloud/wave36/unafsreview4/logs/` — `r4-inside.log`, `r4-random.log`, `r4-big.log`, `r4-barrier.log`, `r4-resultops.log`, `r4-outside.log`, `r4-repros.log`, `r4-sticky.log`, `baseline-release.log`, `baseline-release-part2.log`, `mut-*.log`, `mut-summary-quick.txt`, `gate-*.log`, `gate-summary.txt`.
- Mutation scripts: `/root/unaos-bench/scratch/cloud/wave36/unafsreview4/mut/mutate.py`, `mutate2.py`, `runmut.sh`; scratch copies `mut/`, `mut-b/` (M6), `mut-c/` (M11).
- Seed override: `R4_SEED`; scene filter: `R4_SCENE`; random runs per scene: `R4_RANDOM`.
