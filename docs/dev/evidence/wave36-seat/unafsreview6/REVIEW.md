# UNAFSCONTRACT5 — independent review six

Subject: `unaos/libs/fs/unafs` at **64e44bd3b** (origin `exec-unafsreplace`). Read and run on 2225f9857;
`git diff --stat 2225f9857 64e44bd3b -- unaos/libs/fs/unafs/src` is empty, so every run below stands for 64e44bd3b's
code. Between the two only `tests/fault_kinds.rs` (+47 lines), the evidence files and the UNAFSPERMIT design moved.
Nothing of the bench's was changed; nothing was committed or pushed.

## Verdict: PASS WITH CONDITIONS

The contract as CONTRACT5 states it is true of the code in every run I made: 0 false answers in 160,059 runs of
the five enumerations of my own file (amended, section 3), and the three states of a failed root-slot or block-0 write (WHOLE / UNCHECKED /
DAMAGED) each said only where it is true. Five conditions, each closed by one commit. None needs a change to `src/`.

| # | Condition | The one commit | Blocks S3? |
|---|---|---|---|
| K1 | FOR-S3 gives the retry of the look (line 141) and the words (line 181) but no bound and no end: how many resolves in the hold, and what happens to the doubt after. | FOR-S3 §5: "at most two resolves per doubt, both inside the hold: one through the mounted device, one through a device just built. No wait and no loop in the hold. Still Unknown: the §8 words, discard the instance; the doubt ends with it (nothing resolves it later); the next mount is the look, and what it finds is not an answer about this save." | S3 must not write the resolve path before this is in. |
| K2 | An at-risk answer that carries NO doubt has no state and no retry: `Err(VolumeAtRisk)` from a Result op under autocommit, `grow`, `set_key_slot`, and `Replaced::NotLanded { cause: VolumeAtRisk }` (the v6 migration's block-0 rewrite). The caller cannot read `damaged()` (the doubt is held privately, fs.rs:2075-2079; the API gate forbids a getter), so DAMAGED and UNCHECKED are the same answer to it. FOR-S3 lines 142-143 and 180-182 do not say what such a caller tells or does. | FOR-S3 §8, one bullet: "cause `VolumeAtRisk` with no doubt in the answer: there is nothing to resolve. Result op: may or may not have been done, and the volume may not open. NotLanded: not saved, and the volume may not open. Discard the instance in the hold; the next mount is the look." | S3 must not map this answer before it is in. |
| K3 | `CommitStats::versions_dropped` rustdoc (fs.rs:368-370: "A drop whose commit is in doubt is not counted") is false on a v6 volume: the room drop rides the migration's first commit, lands, and IS counted, while the answer's cause is `DropVolumeAtRisk(doubt)` / `DropInDoubt(doubt)` for the block-0 rewrite or flag-clear commit after it (71 answers in my pass). A caller following FOR-S3 lines 141 and 180 tells "removed N" and also "may or may not have removed the oldest". | Rustdoc + FOR-S3 line 180: "when the count already moved (N > 0) the doubt in `Drop…(doubt)` is the migration's, not the drop's: say N removed, and say nothing more about versions whatever the doubt resolves." (Or, in code, answer plain `VolumeAtRisk` / the Unknown there; the words are enough.) | No; before S3 writes the "N removed" words. |
| K4 | Two FOR-S3 sentences still false (C4's residue). Line 141: "…never Landed or NotLanded, except through a byte copy of the commit's blocks or a same-size blank unkeyed volume answering `Behind` (both Unknown)" — the byte copy answers NotLanded (line 89 says so; run: `r5_doubt_volume_binding`, device E). Line 92: "`NotLanded` with the instance Unknown (a version drop's commit in doubt, cause `MustRemount`)" — the cause is now `DropInDoubt` / `DropVolumeAtRisk`. | FOR-S3: correct both sentences. | No; before S3 copies them. |
| K5 | In the bench's tree nothing fails under eight of the mutations it listed and did not run: N5, N6, N7, N8, N9, N10, N15, N17 (section 4). They survive the bench's stages by its own account or were never run, and they survived my review-5 tests too. | Take `zz_review5_faults.rs` from this review in place of the unedited one and drop the `--skip r5_notlanded_after_a_version_drop_landed` (Cargo.toml comment, `tests/review5_heavy.sh`): the amended test is green and the new pins are red under each of the eight. | No. |

## 1. Review five's conditions

| | State at 64e44bd3b | Basis |
|---|---|---|
| C1 at-risk answered for a whole volume | **Closed in code.** Residue closed in words once K1 and K2 are in. | section 2 |
| C2 API gate missed a public `Doubt` route | **Closed in code.** | `result_types_have_no_unclassified_public_route` is red under G8 (`pub fn forget_risk(&mut self)`: "Doubt::forget_risk"), G9 (`pub write_failed`: "Doubt.write_failed") and my own G11 (a trait impl ON Doubt, `impl Not for Doubt`: "Doubt::Not::not"). G10 as the bench wrote it (`derive(Default)`) does not compile (`RootRecord: Default` not satisfied, fs.rs:807-808), so it proves nothing; the gate pins each result type's derive list, so a derive that did compile would show. |
| C3 two binding residues | **Open in code, closed in words.** | `r5_doubt_volume_binding` re-run: a sibling volume with the identical save at the same clock answers Landed for both doubts; a copy holding the commit's blocks under the old root answers NotLanded for both; every other foreign device Unknown (OtherVolume / Neither / Behind / Superblock). FOR-S3 line 89 names the copy, line 141 now names the sibling and gives the rule (resolve only in the hold, through the mounted device or one just built). The format still has no volume identity. |
| C4 two FOR-S3 sentences | **One closed, one half closed.** | Line 142 and §9.3 ("a resolve cannot help until repaired") are corrected and true. Line 141 gained the sibling case but kept "(both Unknown)" for the byte copy: K4. |

## 2. The split: WHOLE / UNCHECKED / DAMAGED

Code read whole (`src.diff`, 734772117..2225f9857): `Doubt::damaged()`, `at_risk()`, `whole_look`, the classifying
loop in `txn_unwind`, `block0_now`, `rewrite_block0`.

My own run, `r6_whole_unchecked_damaged_are_true` (new): 6 scenes x 4 device shapes x every block-0 and root-block
write x 8 error kinds x 32 after-fault behaviours (healthy; next n reads fail, n = 1..12 and all; next n flushes fail,
n = 1..8 and all; both, 1..3 each) x an optional second failed write on the put-back.

| | Count | Judged |
|---|---|---|
| runs | 23,808 | |
| not at risk (Landed, NotLanded, plain Unknown incl. WHOLE) | 14,568 | every cut image mounts and reads the right file: **FALSE = 0** |
| DAMAGED | 832 | on a volume every image of which is whole: **0** (now asserted). With one write fault only: **0** (now asserted): the put-back repairs it. |
| UNCHECKED | 8,408 | 7,040 on a volume every cut image of which is whole |
| every certainty a resolve gave afterwards (device as left, device healed) | | matches the images: FALSE = 0 |

- **WHOLE is true in every case enumerated.** No WHOLE (or other not-at-risk) answer met a cut image that a fresh mount
  disagrees with. `r5_at_risk_is_answered_for_a_volume_that_is_whole` (review 5's repro) is green unedited: cause the
  I/O error, `at_risk() = false`, medium Old.
- **DAMAGED is true**: never said of a volume whose every image is whole.
- **UNCHECKED is honest at the moment of the answer**: it is said only when the device answered none of the looks
  the crate makes (the answering look and up to three classifying looks). Asserted now: no UNCHECKED when the device
  fails at most two reads, two flushes, or one of each after the fault. It is not "the volume is damaged": 7,040 of the
  8,408 are on whole volumes whose device was not answering.
- The single-fault pass of my file still counts 2,124 at-risk answers on volumes whose every cut image is whole
  (review 5: 5,315). That pass does not break them down by what the device did after the fault; the split pass does,
  and there every such answer is UNCHECKED with a device that answered no look.
- **The residue of C1**: in 1,636 UNCHECKED answers the very next look through the device as left answers at once
  (e.g. slot write fails, then exactly 4 reads fail: the crate's four looks are spent, the fifth succeeds). Any finite
  number of looks has this edge. It is closed by the caller's resolve, not by the crate.
- **What a caller and a person get.** With a doubt in the answer (`Replaced::Unknown`, `CommitFate::Unknown`,
  `DropInDoubt`, `DropVolumeAtRisk`): the retry of the look is `resolve_doubt` in the hold (FOR-S3 line 141; a second
  through a device just built), the state is `damaged()` (line 142), the words are line 181 ("…the save may or may not be
  on the medium; the device did not answer.") and line 180 for the drop doubt. Those lines are true of the code.
- **Must the bound be a rule? Yes (K1).** The resolve runs inside the `MOUNT` hold; each one is a flush and reads on a
  device that is not answering. The document implies two resolves and then the words, but does not say that a third is
  not made, that nothing waits, or that the doubt ends with the instance. S3 will otherwise choose a number.
- **Without a doubt in the answer there is no retry and no state (K2).** `r6_at_risk_answers_without_a_doubt`:
  `create_file` on a v6 volume, block-0 write and put-back leaving other bytes: `Err(VolumeAtRisk)`, standing Unknown,
  nothing to resolve, the medium does not mount.

## 3. The version-drop (K8a) claim, and my review-5 test

**The claim holds on the code.** `RefMap::allocate` hands out only blocks free in both the current and the frozen
view (refmap.rs:425-452), so a block freed by a drop is allocatable only after the flip that lands the drop. On a full
volume the drop must land before the save spends its room; "versions before == versions after NotLanded" cannot be met.

**I amended my own test** `r5_notlanded_after_a_version_drop_landed` to the truthful contract, and it is green:

- 7 scenes (the six full-versioned scenes, and a new one where the oldest kept version is ANOTHER file's), 2 device
  shapes, every write index x 8 error kinds x 7 after-fault behaviours, power cuts, every flush: 20,080 runs (Landed 1,327, NotLanded 17,613, Unknown 1,140), FALSE = 0.
- Every answer: the other files' contents unchanged in every cut image that mounts.
- NotLanded (and Landed / Unknown of a `keep_version = false` replace_data): `versions_dropped` after minus before ==
  the kept versions that left the medium, in every cut image: checked in 44,116 cut images; 9,714 NotLanded answers report N > 0.
- Left-out population 1, the drop itself in doubt: 1,034 answers (453 at risk), counted and looked at. Each image holds the reported loss or one more; the
  drop's doubt was resolved on the healed device and through a fresh device of each cut image, and every certainty
  checked (Landed = one more gone than reported; NotLanded = none).
- Left-out population 2, cut images that do not open: 93, each under an at-risk answer.
- New: a second save on the still-Settled instance after a NotLanded: the count over both calls == the real loss
  (4,739 runs).
- Finding inside population 1 (K3): 71 answers on the v6 scene hand back a "drop in doubt" for a drop the same
  call already counts as removed. In all 71 the doubt resolves Landed (kept versions 1 -> 0, reported 1); none resolves NotLanded while the count says removed (0 of 623), so no contradiction reaches a person today, only a doubled sentence.

`versions_dropped` is the count of ring removals that landed (room drop, volume bound, ring cap). It does not count
the versions released with an unlinked or replaced-fresh inode (rustdoc fs.rs:364-366 says so).

## 4. Figures: taken or re-derived

Taken from the bench's logs at this code, not re-run (R143):
- fault_kinds: 17,854 runs, FALSE = 0 per state (Landed 1,636; NotLanded 15,302; WHOLE 264; UNCHECKED 456; DAMAGED 92);
  at-risk 604, 420 on volumes where every image mounts; at 64e44bd3b 11 passed, `RESOLVE Unknown WHOLE: resolves=792
  certain-and-a-fresh-mount-agrees=792`, and a WHOLE with fewer than 3 of 3 is a FALSE (read in the diff: fault_kinds.rs
  `one()`, the `agree != 3` push).
- My file unedited: 51,671 single-fault runs FALSE = 0, at-risk 2,317; the excluded test red alone.
- The suite: 400 passed, 0 failed, 2 ignored.

Re-derived by my own runs:
- The split's truth: 23,808 new runs (section 2).
- The version identity: section 3.
- The binding table (C3), the at-risk-on-a-whole-volume repro (green), the gate under G8, G9, G11.
- X14 under the bench's new killer (64e44bd3b `fault_kinds.rs` copied into my scratch crate):
  `migration_second_commit_at_risk_resolves_landed` is red under X14.
- The full pass of my amended file, once: `cargo test --release --features review5-heavy --test zz_review5_faults -- --nocapture`, rc=0, 24 passed, 0 failed, 0 filtered, 1,068 s. INSIDE 51,671 FALSE = 0 (at-risk 2,317, of them 2,124 on volumes whose every cut image is whole; the same figures as the bench logged for the unedited file); RANDOM 20,400 FALSE = 0; TWO-FAULT 44,100 FALSE = 0 (at-risk 3,240, 0 whole); split 23,808 FALSE = 0; drop 20,080 FALSE = 0.

Mutations the bench did not run (patterns from its `mutate5.py`, applied to my scratch copy only), against my tests:

| Mutation | My review-5 tests + first review-6 tests | After the pins added in this review |
|---|---|---|
| N1 classification removed | red: `r5_at_risk_is_answered_for_a_volume_that_is_whole` | |
| N4 WHOLE look ignores block 0 | green, every printed count identical | green (equivalent) |
| N5 no put-back in the classifying looks | green | red: `r6_whole…` (DAMAGED after one write fault) |
| N6 damage not recorded | green | red: `r6_whole…` (UNCHECKED where the device answers) |
| N7 `damaged()` always false | green | red: `r6_whole…` |
| N8 no look after a failed put-back | green | red: `r6_whole…` (DAMAGED on a whole volume: 60) |
| N9 block 0 looked at once | green | red: `r6_whole…` |
| N10 block-0 why always damage | green | red: `r6_whole…` (DAMAGED on a whole volume: 720) |
| N11 drop doubt not handed | red: the amended drop test | |
| N12 drop at-risk not split | red: `r6_whole…`, the drop test, `r5_two_faults…` | |
| N13 not counted at the flip | red: the drop test | |
| N14 not counted at the settle | red: the drop test | |
| N15 not zeroed on unwind | green | red: the drop test (second save) |
| N16 added, not taken | red: the drop test | |
| N17 ring cap not counted | green | red: `r6_ring_cap_drop_is_counted` (new) |
| G8, G9 | red: the bench's gate | |
| G10 | does not compile; not a test of the gate | |

Real holes before this review's pins: N5, N6, N7, N8, N9, N10, N15, N17 — none of them gives a false Landed /
NotLanded, each makes a state or a count untrue. They are closed in my file only (K5).

The bench's survivor reasons:
- X16 (unreachable arm): accepted by reading; `drop_cause` is reached only from fs.rs:3254 and :3273, neither with `VolumeAtRisk`. Not run.
- X17 (only the cause text on a non-Settled instance): accepted; the answer and the medium are the same. The rule it changes ("MustRemount wins on a non-Settled instance") is then held by no test.
- X14: accepted as closed; red under the new killer (my run).
- X11 alone: accepted (my review-5 finding). X10+X11 together was not run by anyone as one mutation.
- N1 ("more conservative"): the reason is the review-5 defect itself; the mutation is red under my test, which is now in the bench's runner. Accepted as closed.
- N4 (equivalent under F): accepted; identical counts in 23,808 + 20,080 runs.
- N5 ("more conservative, no FALSE"): **not accepted as stated.** No answer becomes false, but the medium becomes worse: DAMAGED 832 -> 1,852 in the split pass and cut images that do not open 93 -> 285 in the drop pass. The put-back in the classifying looks repairs volumes; nothing asserted it. Now pinned (K5).

## 5. Input to UNAFSPERMIT (not a condition): where a kept version is removed without a person's say

Lines at 64e44bd3b. "Counted" = in `versions_dropped`.

| # | Place | Reached from | Counted | UNAFSPERMIT design covers it? |
|---|---|---|---|---|
| 1 | Room drop: `nospace_room` fs.rs:3222, loop :3232, `version_drop_oldest()` :3244 (versions.rs:486 -> `drop_oldest_in` :459, removal :474-476). Oldest version ANYWHERE: another file's. Autocommit: its own commit :3264. Split: returned staged :3258-3262. Also taken by a caller's own empty transaction (`own`, :3227: `fresh_hold && !has_staged()`). | `write_data_staged` :3157, `truncate_data_staged` :3330, `replace_data_staged` :3482, `replace_fresh_staged` :3585 | yes | Yes: E1, E3, E5. The `fresh_hold` leg of `own` is not named in the design; it goes through the same loop. |
| 2 | Volume bound: `versions_bound` versions.rs:444-448 -> `drop_oldest_in`. Oldest anywhere, after every kept version. | fs.rs:3137 (`write_data_inner`), :3386 (`truncate_data_once`), :3525 (`replace_data_once`), versions.rs:368 (`restore_version`) | yes | Yes: E2, under STOP item T1. The design's P2 labels :3386 "truncate/replace" and :3525 "replace_fresh"; at the tip :3525 is `replace_data_once`, and `replace_fresh` calls no bound. |
| 3 | Ring cap: `version_keep` versions.rs:429-433, the same file's oldest when a ninth is kept. | fs.rs:3133, :3382, :3521, versions.rs:362 | yes | **No**: E4 leaves it unchanged (STOP item T2). |
| 4 | Whole ring released with the inode: `versions_release` versions.rs:497-507 via `release_inode` fs.rs:4293/:4298. | `unlink` fs.rs:4265; `replace_fresh` over an existing name fs.rs:3646-3649 | **no** | **No, not mentioned.** `unlink` is the person's own act. `replace_fresh` is a save: it removes EVERY kept version of the file it replaces, uncounted, and no FOR-S3 sentence tells S3 so. |
| 5 | `restore_version` versions.rs:347: keeps the current contents as a version, so it runs places 2 and 3. | a person's restore | yes | Through 2 (covered) and 3 (not). |

No snapshot is dropped on any room path (only `snapshot_drop` / `snapshot_drop_enqueue`, fs.rs:5007 / :5026).

One more fact for the design's failure table ("permit, drop commit in doubt: +0 until `d` resolves Landed"): today
`resolve_doubt` (fs.rs:1745-1747) only looks; it never moves `versions_dropped`. After a drop doubt resolves Landed the
count stays where it was and the caller adds one.

## 6. Write margins (for the cloud's `UNAFS_COSTS`)

`write_data` +1 at fs.rs:3156; `truncate_data` +2 at fs.rs:3329; `replace_data` +2 at fs.rs:3481; `replace_fresh` +3
at fs.rs:3584 (each the `let need = …saturating_add(n)` line handed to `nospace_room`). A single `write_margin: 1` is
right for `write_data` only.

## 7. Not covered

- The bench's 17,854-run enumeration, its 51,671-run pass of my unedited file and its 400-test suite were not re-run.
- X16, X17, X10+X11 were not run as mutations.
- The UNAFSPERMIT design was read for section 5 only, not reviewed.
- Nothing ran in a kernel or on hardware; `./arroyo check` was not run.
- The S3 sheet was not re-read against FOR-S3 in this round.

## Files

- This review: `/root/unaos-bench/scratch/cloud/wave36/unafsreview6/REVIEW.md`
- My test file, amended (24 tests): `/root/unaos-bench/scratch/cloud/wave36/unafsreview6/zz_review5_faults.rs`
- Mutation runners and patterns: `/root/unaos-bench/scratch/cloud/wave36/unafsreview6/mut/` (`run6.sh`, `run6b.sh`, `apply6.py`, `mutate5_bench.py` with my G11 added)
- Logs: `/root/unaos-bench/scratch/cloud/wave36/unafsreview6/logs/` (`tip-full.log`, `tip-r6-pins.log`, `mut/SUMMARY`, `mut2/SUMMARY`)
