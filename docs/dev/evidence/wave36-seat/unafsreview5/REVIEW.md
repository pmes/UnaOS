# UnaFS replace verbs and result contract — independent review 5

Subject: exec-unafsreplace at 734772117 (code 58b372ef1, tests 2e06ba7f9), read-only checkout `/root/unaos-bench/scratch/cloud/wave36/rev-unafs5`.
Compared with 211ecbe09 (`rev-unafs`). Nothing committed, pushed or published; `rev-unafs5` was not written to.
All runs: host cargo, `--release`, one at a time. Line numbers are at 58b372ef1 unless said.

## VERDICT

**PASS WITH CONDITIONS.** No false certainty was found. All sixteen of my mutations are red in the bench's suite. The gate catches my seven old plants and misses both new ones.

| # | Condition | Blocks S3 start? |
|---|---|---|
| C1 | `VolumeAtRisk` is answered for volumes that are whole: 5,315 of 5,798 at-risk answers in the single-fault pass had every cut image mounting with the right file. FOR-S3 then tells S3 that "a resolve cannot help until the medium is repaired", which is false for these. | No, but S3 must not ship that sentence or the word "repair" on this answer as it stands (see finding 1). |
| C2 | The API gate does not see a public route that never names `UnaFS`: a `pub fn` on `Doubt` that clears `write_failed` / `carried`, and a `pub` field on `Doubt`, both pass (G8, G9). | No. Neither route exists at the tip. |
| C3 | Two residues of the doubt binding give a certainty through another disk (finding 3). One is documented; one is not. | No, if S3 resolves only inside the hold and through a device it just built, as the sheet says. |
| C4 | Two FOR-S3 sentences are still wrong (step 7). | No; they must be corrected before S3 copies them. |

The bench's own claims, checked by one full run of its suite on the tree (`logs/bench-suite-rerun.log`, 2026-12-14, `cargo test --offline --release -p unafs --no-fail-fast`, rc=0, 55 minutes):
- crate suite: 374 passed, 0 failed, 2 ignored. Confirmed (47 targets; the doc-test target has 0 tests).
- `fault_kinds_every_write_and_read_index`: `runs=17854 … unmountable-and-said=488 FALSE=0`. Confirmed. The same line says `at-risk answers=1012`.
- its edited copy of my file: 11 of 11. Confirmed.
- An earlier attempt on 2026-12-03 timed out under machine load at rc=124 (`logs/bench-suite.log`); it is superseded.

## Populations and counts (all at 58b372ef1)

A failed write may now leave any bytes. My oracle is unchanged: a fresh mount of every image a cut could leave. An unmountable image is accepted only under an at-risk answer.

| Pass | Runs | False of the medium | Notes |
|---|---|---|---|
| Replace verbs, one fault, every index (`r5_inside_contract_every_write_flush_read`) | 51,671 | 0 | 17 scenes x 3 shapes; 10 write faults (three new: other bytes landing at the next flush, zeros, a sector mix) x 7 after-fault behaviours; flush and read faults as before; 46,520 resolves judged |
| Replace verbs, 2–4 random faults (`r5_inside_contract_random_multi_fault`) | 20,400 | 0 | seed 13896553454461808151; other-bytes kinds included |
| Two faults at block 0 and the root block (`r5_two_faults_at_block0_and_the_root_block`) | 44,100 | 0 | 17 scenes x 4 shapes; first write 7 kinds, one of the next three writes (the put-back among them) 5 kinds, then healthy / next flush fails / next read fails |
| Seven Result ops by the FOR-S3 rule (`r5_result_ops_by_the_for_s3_rule`) | 54,952 | 0 | 8 error kinds |
| 9 MiB replace, sampled (`r5_big_replace_sampled`) | 2,326 | 0 | write-through shape |
| Barrier flush error then a cut at the slot write | 640 | 0 | |
| `grow` under write faults (`r5_grow_under_write_faults`) | 864 | 0 | every write x 8 kinds x 4 posts, two faults at block 0 / root writes, 3 shapes |
| `set_key_slot` under write faults | 192 | 0 | |
| `recover` under write faults | 288 | 0 | a clean volume: one write, the root slot |
| My original review-4 file, unchanged, on the new code | 11 tests | 10 pass, 1 fails | see step 2 |

Seeds: `R4_SEED` default (0x5eed000420261202) and the per-test xors printed in the logs.

## Step 1 — what the four fixes do

**Other bytes after a failed write (findings 1 and 2 of review 4).**
- Block 0: every rewrite goes through `rewrite_block0` (fs.rs, the fn after `migrate_maps`). Write and flush; on an error it flushes, reads block 0 and compares its mount view (`b0_view`: superblock and key slot parsed as a mount parses them, re-encoded, SHA-256). New bytes: carry on. Old bytes: the write's own error. Anything else, or an unreadable block: write the old bytes back once, flush, read back. If neither shows, `VolumeAtRisk` and the instance goes Unknown.
- Root block: `commit_flip` marks `write_failed` when the slot write itself errs. `txn_unwind` resolves; if the answer is `NoRoot` or `Behind` and the write failed, it writes the old record back into its own slot once and resolves again.
- `answer` puts an at-risk doubt ahead of `call_landed`, so Landed is not given while the instance holds one. `drop_cause` keeps `VolumeAtRisk` through a version drop.
- Where it cannot detect: a power cut (no call returns an error), and any failed write whose read-back or put-back also fails. Those are the at-risk answers. A put-back write that errs is not looked at again, even if it landed.

**Where S is stated now.** storage.rs trait doc and the `Doubt` rustdoc: S is only about a power cut, at the root block (the whole block on a read-modify-write device) and block 0. FOR-S3 section 1 says the same.

**The doubt's volume binding.** No format change. A doubt carries the SHA-256 of block 0's mount view (plus the view a block-0 rewrite of the same call tried). A resolve needs block 0 to match, and both Landed and NotLanded need every block of the commit's identity to read back.
- It tells apart: a disk with another superblock or key slot (other size, other version, keyed differently): `OtherVolume`. A blank disk: `Superblock`. An older copy of the same volume, or a sibling from the same image, that lacks the commit's blocks: `OtherVolume` (old root active) or `Neither`. A copy whose active root is older than the doubt's old root: `Behind`. The same volume after a later commit: `Neither`.
- It cannot tell apart: two unkeyed volumes of one size by block 0 (byte-identical; the test only passes because the commit's blocks are missing). A copy that holds the commit's blocks under the old root answers NotLanded. A sibling on which the same bytes were saved at the same clock stamp answers Landed. Both executed, finding 3.

**The refcount-map read fault.** The latch is gone from the caller's view. `txn_guard` drops a recorded fault at entry when nothing is staged, maps `NoSpace` to `Storage(Io)` when a fault is recorded, and unwinds the failing call's own transaction at exit when nothing was staged before it. Inside a caller's open transaction the fault stays until that transaction's commit refuses.

**The one changed assertion in my test.** I asserted `before == after` (the version count is unchanged after NotLanded). The bench's copy asserts `before == after || landed > 0`.
- It is a weakening of the assertion, and a correct correction of what the test should demand. My assertion was a repro of FOR-S3's old words "the old file is untouched". The design cannot keep the version (the drop must land before its room can be spent), the rustdoc now says so, and FOR-S3 section 8 now says versions may be gone.
- It is weak as a test: `landed` is `commits` since mount, so any landed commit satisfies it. It does not check that the commits that landed are drops, or how many versions went.
- My unchanged assertion still fails on the new code, as it should: `versions of doc.txt 1 -> 0`.

## Step 2 — my suite on the new code

Original file (from `rev-unafs`, byte-identical, run in a scratch copy of the new crate; `logs/step2-original-suite.log`): 10 pass, 1 fails.
- Now passing, failed before: `r4_v6_landed_then_block0_holds_other_bytes` (write 7 now `Landed` with a fresh mount reading New), `r4_doubt_resolved_through_an_older_copy_of_the_volume` (now Unknown), `r4_settled_instance_refuses_after_one_read_fault`, `r4_result_ops_by_the_for_s3_rule`.
- Still failing: `r4_notlanded_after_a_version_drop_landed`, on my unchanged assertion.
- The bench's edited copy: 11 of 11 pass in the full-suite run on the tree (`logs/bench-suite-rerun.log`).

## Step 3 — the sixteen mutations on the new source

Re-anchored (`mut/mutate.py`): M1, M4, M8, M10, M11, M14, M15 needed new anchors because the code changed shape; M14 now mutates `drop_cause`, which both old sites share. Nine applied unchanged.
Suite: the bench's quick stage plus `replace_cache` and `commit_split`; the heavy stage (`fault_kinds_every…`, `r4_inside_contract_*`, `r4_result_ops…`, `replace_review`) only when quick is green. Unmutated copy: quick green.

| # | Mutation | Result | First failing tests |
|---|---|---|---|
| M1 | no flush before the read-back | red, quick (14 lines) | `resolve_through_another_volume_is_unknown`, `replace_verbs_write_back_every_write_and_flush` |
| M2 | no flush after the slot write | red, quick (15) | same two |
| M3 | verb answers the instance's pending doubt | red, quick (8) | `drop_commit_doubt_answers_mustremount`, `r13_full_volume_drop_commit_faults` |
| M4 | resolve compares the generation only | red, quick (2) | `r15_a_valid_record_that_is_neither_old_nor_new_is_unknown` |
| M5 | latch never latches | red, quick (3) | `x1b_…`, `x1_…` |
| M6 | barrier flush error swallowed | red, quick (7) | `replace_verbs_write_back_every_write_and_flush`, `r5_a_failed_flush…`, `r4_barrier_…` |
| M7 | post-slot flush error swallowed | red, quick (14) | as M1 |
| M8 | `answer` ignores `call_landed` | red, quick (11) | `b0_rewrite_put_back_fails_is_at_risk`, `r12_v6_volume_replace_every_fault` |
| M9 | read view without a flush | red, quick (2) | `x10_read_view_…` |
| M10 | slot writes counted after the write | red, quick (2) | `r9_commits_count_…` |
| M11 | missing identity reads as a match | red, quick (2) | `incomplete_identity_never_settles` |
| M12 | `write_staged` flush error swallowed | red, quick (4) | `replace_verbs_write_back_every_write_and_flush`, `r4_barrier_…` |
| M13 | failed-file registry not consulted | red, quick (2) | `x1b_…` |
| M14 | drop commit's error keeps its cause | red, quick (2) | `drop_commit_doubt_answers_mustremount` |
| M15 | unsettled doubt leaves the instance Settled | red, quick (45) | many |
| M16 | whole commit does not record held blocks | green in quick; red in heavy | `r4_inside_contract_random_multi_fault` (65 lines), `r4_inside_contract_every_write_flush_read` |

Sixteen of sixteen red. M16 is held only by my two review-4 enumerations, which are ignored under debug; `fault_kinds_every_write_and_read_index` and `replace_review` stay green under it.

A correction to review 4: its "big" confirmations for M6 and M11 ran in second and third copies of the crate sharing one target dir. Cargo's unit hash does not include the copy's path, so a run there can execute a binary built from another copy. I saw exactly that today (a stale test binary from another copy ran in the unmutated control) and restarted with one copy. The review-4 quick-stage results are unaffected; its two "big" confirmations may have run another copy's binary.

## Step 4 — the bench's five survivors

Rebuilt from their descriptions (`mut/mutate2.py`).

- **X8** (block 0's first read-back skipped): "precision only" is true. It is killable: `r5_x8_block0_write_that_errs_after_landing_finishes_the_migration` passes on the tip (fresh mount superblock version 7, one block-0 write) and fails on X8.
- **X10** (exit unwind removed): killable alone. `r5_x10_x11_a_read_fault_belongs_to_the_call_that_met_it` asserts `unwound == true` on the call that met the fault; red on X10.
- **X11** (entry drop removed): not killed. I looked for a fault recorded outside a guarded call with nothing staged (a read error at each of 50 read indexes of a dry `fsck`, then a replace): 0 of 50 left a fault. With the exit unwind in place I found no input that needs the entry drop. It is redundant today. With both removed together (`logs/x-X10X11-both.log`) the review-4 defect is back and three of my tests go red, so "each covers the other" is true. The one test that kills the pair is `r5_settled_instance_refuses_after_one_read_fault` (or `r5_one_read_error_recovers…`); X10 alone needs the `unwound == true` assertion; nothing I built needs X11 alone.
- **X12** (fault unwinds a caller's transaction too): "no test reaches the branch" was true of the bench's tests and the branch is reachable. `r5_x12_a_read_fault_inside_a_callers_open_transaction` reaches it: a 160 MiB volume with about 21 used refcount leaves, the leaf cache cut to its 16-page minimum and cycled by a dry `fsck`, a staged create, then a 64-block replace that runs into an evicted leaf whose block is unreadable. Tip: `NotLanded(unwound=false)`, staged work kept, the caller's commit NotLanded, then a replace lands. X12: `unwound=true, staged=false`, and the caller's commit answers Ok for an empty transaction. Red on X12.
- **X15** (a carried doubt may fall through to the old-root comparison): dead code, by reading and by execution. `carried` is set in one place (`txn_unwind`) to `(a.old, …)` and the doubt's `old` is the same `a.old`, so the carried check returns first. A panic planted in the branch did not fire in 74 tests over the v6 scenes (`logs/x-P15-*.log`). It is a guard for a future doubt whose carried root differs from its old root; none can be built today.

## Step 5 — new attacks

**Finding 1 (C1). `VolumeAtRisk` for a volume that is whole.**
- Scenario: single-sector device (the kernel adapter's shape); the replace's slot write answers Err and never reaches the medium; the next flush fails once. Nothing on the medium changed.
- Told: `Replaced::Unknown { cause: VolumeAtRisk }`, `doubt.at_risk() == true`.
- Medium: a fresh mount reads the old file.
- Test: `r5_at_risk_is_answered_for_a_volume_that_is_whole` (fails by design).
- Reproduce: drop `zz_review5_faults.rs` into `unaos/libs/fs/unafs/tests/`, then `cargo test --offline --release -p unafs --test zz_review5_faults -- r5_at_risk_is --nocapture`
- Output: `[r5 at-risk] slot write Err (never lands), next flush fails once: cause=VolumeAtRisk doubt.at_risk=true; the medium is unchanged, a fresh mount reads Old`
- Code: `Doubt::at_risk` is `write_failed && why ∈ {Flush, Read, Superblock, NoRoot, Behind}`. `Flush` and `Read` say only that the look failed.
- Counts: single-fault pass 5,798 at-risk answers, 5,315 with every cut image whole, 558 unmountable images under an at-risk answer. Two-fault pass 27,390 / 20,904 / 6,486. `grow` 264 / 160. `recover` 96 / 64. `set_key_slot` 48 / 20.
- It is not a false certainty: the text says "may not mount … could not be checked". It is false against "never answered for an intact volume".
- The same doubt, resolved again once the device answers, settles: in `r5_doubt_volume_binding` the NOT-LANDED doubt has `at_risk=true` on the answer and its own resolve then answers NotLanded. So FOR-S3's "a resolve cannot help until the medium is repaired" is wrong for these.
- A put-back write that errs after landing also leaves at-risk on a repaired block (22 sampled lines `why=NoRoot`, post Healthy): the unwind does not look again after a failed put-back.
- `NotLanded { cause: VolumeAtRisk }` (a version-drop commit) carries no doubt, so the caller cannot resolve it at all.

**Finding 2. Unmountable outcomes are all said.** In every pass above, no image that fails to mount came with Landed, a plain NotLanded, a non-at-risk Unknown, a Settled standing, or a certain resolve. This is the bench's claim over wider populations than `fault_kinds.rs`: two faults, flush faults, a failing read-back, other bytes landing late, the read-modify-write shape at every write index, `grow`, `set_key_slot`, `recover`.

**Finding 3 (C3). The binding, executed** (`r5_doubt_volume_binding`; two doubts of one save, one whose commit landed and one whose commit did not; each through ten devices).

| Device | LANDED doubt | NOT-LANDED doubt |
|---|---|---|
| the medium itself | Landed | NotLanded |
| older copy of the same volume | Unknown(OtherVolume) | Unknown(OtherVolume) |
| sibling from the same image, other bytes saved | Unknown(Neither) | Unknown(Neither) |
| sibling, same bytes saved, clock +1 s | Unknown(Neither) | Unknown(Neither) |
| same volume after a later commit | Unknown(Neither) | Unknown(Neither) |
| fresh volume, same geometry | Unknown(Behind) | Unknown(Behind) |
| blank disk | Unknown(Superblock) | Unknown(Superblock) |
| fresh volume, other size | Unknown(OtherVolume) | Unknown(OtherVolume) |
| copy holding the commit's blocks under the old root | **NotLanded** | NotLanded |
| sibling, same bytes saved, same clock stamp | Landed | **Landed** |

- The copy-with-blocks residue is documented (FOR-S3 line 89). It tells "not saved" for a saved file through that copy.
- The sibling residue is not documented as a cross-volume case: a doubt whose commit never landed resolves Landed through a different disk that received the identical save. FOR-S3 line 88 covers only the same volume saved again.
- In the single-fault pass, a resolve through the volume as it was before the save gave a certainty 0 times (was 1,482).
- A side effect: a resolve through a same-size fresh volume returns `Behind`, which counts as "about the medium", so the returned doubt says `at_risk()` about a disk that is not the volume.

**Finding 4. Liveness, both ways** (`r5_one_read_error_recovers_and_an_unreadable_block_never_lies`).
- One read error at each read index of four scenes (57 indexes): whenever the instance stayed Settled (53), the next replace on the healthy device landed. 0 Settled-but-refusing lines in the 51,671-run pass (was 33).
- A block that stays unreadable (29 distinct blocks, 3 replaces each): no answer contradicted a fresh mount; afterwards the medium mounted on a healthy device and took a replace. The instance does not keep telling Landed on a failing device.

## Step 6 — the API gate

| Plant | Review 4 | Now |
|---|---|---|
| G1 inherent `pub fn` returning the pending doubt | red | red |
| G2 `impl Doubt { pub fn of(fs: &UnaFS<D>) }` | not caught | red |
| G3 `impl From<&UnaFS<D>> for Option<Doubt>` | not caught | red |
| G4 `test_device_mut` under `any(feature, debug_assertions)` | red | red |
| G5 `test-device` pulled in by `std` | not caught | red |
| G6 `impl StagedCommit { pub fn force_flip(&self, fs: &mut UnaFS<D>) }` | not caught | red |
| G7 free `pub fn` in another module returning `&mut D` | red | red |
| **G8** new: `impl Doubt { pub fn forget_risk(&mut self) }` clearing `write_failed`, `carried`, `why` | — | **NOT CAUGHT** (5 passed) |
| **G9** new: `pub carried` field on `Doubt` | — | **NOT CAUGHT** (5 passed) |

G8 and G9 aim at what the fix added: a `Doubt` now carries the facts that decide `at_risk()` and "never NotLanded". The gate lists a route only when an impl header or a signature names `UnaFS`, and checks `pub` fields of `UnaFS` only. With either plant a caller can strip `carried` and have a doubt whose call landed resolve NotLanded. At the tip all eight `Doubt` fields are private and its `pub fn`s take `&self`.

## Step 7 — FOR-S3 as corrected

The eight sentences (old numbering):
- 15: now true. Answers hold under W, F, R; S is a power-cut condition only. Held by every pass above.
- 20: replaced by a description of `fault_kinds.rs`. Its counts are confirmed (17,854 runs, 488 unmountable lines, 0 false).
- 47: now true ("no doubt survives a reboot").
- 54-60: now true; the tree-block timeout case is added.
- 72: now true. "Settled is usable" held in every run.
- 79: corrected to "the truth about the BYTES" with the residue named. Still incomplete: it does not name a Landed through a different disk that holds the identical save (finding 3).
- 130 (now line 141): still wrong. It says a resolve through another disk is "never Landed or NotLanded, except through a byte copy of the commit's blocks or a same-size blank unkeyed volume answering `Behind` (both Unknown)". The byte copy answers NotLanded (line 89 of the same file says so; executed), and a sibling with the identical save answers Landed.
- 167: now true (contents old; versions may be gone; `VolumeAtRisk` has its own words).

New and wrong: line 142 and section 9 point 3, "an answer with cause `VolumeAtRisk` / `at_risk()` … a resolve cannot help until the medium is repaired". By the code a resolve looks again and settles when the device answers (finding 1).

Section 9 against the sheet (`/home/user/exec/sheets/docs/dev/evidence/wave36-seat/S3-KERNEL-REPLACE.md`; it is not in this tree):

| Point | Sheet | FOR-S3 | Right by the code |
|---|---|---|---|
| 1 one entry choosing the verb | adds `MountTable::replace` | no conflict | both; the crate does not route |
| 2 `standing()` once after the closure | one site | agrees | both |
| 3 resolve in the hold, no `Doubt` to callers | resolve, then a fresh device | agrees, adds "at-risk is not settled by any resolve" and "`carries_landed()` never NotLanded" | the sheet's flow is right; FOR-S3's first addition is wrong (a resolve can settle an at-risk doubt), its second is right (`look`, the `carried` branch) |
| 4 `Unsure(Unsettled)` where a driver does not settle | written at 211ecbe09, no `VolumeAtRisk` | says the sheet must map it | FOR-S3. The sheet's `NotLanded{cause}` row (its lines 265-266) would map `VolumeAtRisk` to `Kept(Io("slot-write"))`, "old file untouched", and `Unknown{VolumeAtRisk}` to `Unsure`, "each complete"; both are wrong when the volume may not mount. The sheet's `Unsettled` also now collides in name with the crate's `Unsettled` enum |
| 5, 6, 7, 9 | kernel only | no objection | nothing in the crate decides them |
| 8 `NoSpace` through one note | one mapping | consistent | both; a read fault now answers `Storage(Io)` (held by `r5_x10_x11…` and the Result-op pass) |
| 10 kept as FOR-S3 says | "the words (§8)" unchanged | §8 changed | FOR-S3; the sheet must take the new §8 |

Also: the sheet cites fs.rs line numbers of 211ecbe09 (`:884`, `:1481`, `:1641`, `:2005`, `:2069`, `:3000`, `:3122`); they have moved at 58b372ef1.

## Not covered

- `snapshot_drop`, `snapshot_create`, `reclaim_drain` and their counter rules; a mount whose drain commits.
- Keyed and ciphered volumes (only `set_key_slot` on an unkeyed one); `replace_key_slot`; partition offsets; `BlockAdapter`.
- Chunked split `write_data` past 4 MiB.
- The 9 MiB replace on cached shapes; exhaustive pairs of faults away from block 0 and the root block (random only).
- `FileDevice` on a real failing file.
- The kernel: nothing built or booted. Sheet and FOR-S3 kernel statements were read, not run.
- The debug profile; the bench's own 32-mutation pass was read, and only its five survivors and the ones matching my sixteen were re-run.
- Whether any real driver can return the "other bytes" shapes; they are F-permitted and that is all I assume.

## Files

- This report: `/root/unaos-bench/scratch/cloud/wave36/unafsreview5/REVIEW5.md`
- New test file: `/root/unaos-bench/scratch/cloud/wave36/unafsreview5/zz_review5_faults.rs`. It drops into `unaos/libs/fs/unafs/tests/` beside `zz_review4_faults.rs` (21 tests). On the tip 19 pass; 2 fail by design: `r5_at_risk_is_answered_for_a_volume_that_is_whole` (finding 1) and `r5_notlanded_after_a_version_drop_landed` (my unchanged review-4 assertion).
- Logs: `/root/unaos-bench/scratch/cloud/wave36/unafsreview5/logs/` — `step2-original-suite.log`, `r5-quick.log`, `r5-heavy.log`, `tip-r5-new.log`, `mut-*-quick.log`, `mut-M16-*-heavy.log`, `mut-summary.txt`, `x-*.log`, `x-summary.txt`, `gate-*.log`, `bench-suite-rerun.log` (the full suite), `tip-r5-outside.log`, `x-X10X11-both.log`.
- Mutation scripts: `/root/unaos-bench/scratch/cloud/wave36/unafsreview5/mut/` (`mutate.py` the sixteen, `mutate2.py` the X mutants, the probe and G1–G9, `runmut.sh`, `runx.sh`); the one scratch copy is `mutw/a/b/c/unafs` (that depth keeps `contract_api`'s manifest scan inside the copy).
- `logs/mut-summary-ABORTED-stale-binary.txt` and the first `mut-M0/M1/M2` logs are from the run I stopped (stale binary from a second copy); they are superseded.
