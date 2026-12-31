# UNAFSCONTRACT5 design (LEDGER SR10261) — the fifth S2 review's four conditions

Base: exec-unafsreplace 734772117 (code 58b372ef1, tests 2e06ba7f9). Review: origin/exec-rmbp-sheets (tip b47c990f2)
`docs/dev/evidence/wave36-seat/unafsreview5/REVIEW.md` and `zz_review5_faults.rs` (read with `git show`, not merged).
Line numbers are at 734772117 unless said. Crate: `unaos/libs/fs/unafs` only; no kernel line, no on-disk change.

## ALIGN — every claim about today's code this design rests on

A1. `Doubt` has eight private fields: `old`, `new`, `ident`, `b0`, `b0_alt`, `write_failed`, `carried`, `why`
    (src/fs.rs:780-795). `carried` is `Option<(RootRecord, Option<Vec<..>>)>` (:792).
A2. `Doubt::at_risk()` = `write_failed && why.is_some_and(about_the_medium)` (:871-873); `about_the_medium` is
    `Flush | Read | Superblock | NoRoot | Behind` (:823-825). `Flush` and `Read` say only that the look failed.
A3. `Doubt::look` (:913-942): flush (:914), block 0 against `b0`/`b0_alt` (:915-921), `read_active` (:922-926), the
    carried check `active == carried root` (:927-931), `active == new` (:932-934), `active == old` with the inner
    `if self.carried.is_some() { return Err(Neither) }` (:935-938, the reviewer's X15), Behind/Neither (:941).
A4. `carried` is set in exactly one place, `txn_unwind` :4816, to `(a.old, landed_written.ident())`, on the doubt `u`
    whose `old` is the same `a.old` (:4781). Every other `Doubt { .. }` literal sets `carried: None` (:1935, :2009,
    :4787). So a carried root always equals the doubt's `old`, and :936-938 cannot be reached (`grep -n "carried" src/fs.rs`).
A5. The instance's settle (`txn_unwind` :4771-4869): ONE resolve (:4790); on `NoRoot`/`Behind` after a failed slot
    write, the put-back of the old record (:4794-4803); a put-back write or flush that errs answers
    `d.unsettled(why)` without looking again (:4800). The settle never retries a look whose flush or read failed.
A6. `answer` (:1876-1891): an at-risk doubt on an Unknown instance answers `cause: VolumeAtRisk`, `fate: Unknown(d)`,
    ahead of `call_landed` (:1883-1885); otherwise `call_landed` -> Ok (:1886); Unknown doubt -> the passed cause
    (:1887); else NotLanded (:1888).
A7. `rewrite_block0` (:1954-1982): write+flush; on error one read-back (`block0_now` :1985-1990, which returns `None`
    on a flush OR read error without saying which); put-back only when the put-back write+flush is Ok (:1970); every
    other outcome `Block0::AtRisk(dn)` (:1981). `migrate_maps` builds the block-0 doubt with `why: Some(Superblock)`
    whatever happened (:1928-1937) and returns `Err(VolumeAtRisk)` (:1939). `block0_at_risk` (:2001-2013) the same
    for grow/key slots; `rewrite_block0_op` (:2083-2093) answers `Err(VolumeAtRisk)`.
A8. A version-drop commit inside `nospace_room` is run by `self.commit()` (:3181), which drops the fate
    (`commit_answer().map_err(|e| e.cause)`, :1827); the error becomes `drop_cause(standing, e)` (:3186, :3205-3211):
    `VolumeAtRisk` kept, else the cause on Settled, else `MustRemount`. `replace_txn` turns any `Err(cause)` with no own
    commit fate into `Replaced::NotLanded { cause, unwound }` (:3361). So a drop commit in doubt reaches the caller as
    `NotLanded { MustRemount | VolumeAtRisk }` and its doubt is lost.
A9. `Replaced` has five variants (:1070-1102) and `NotLanded { cause, unwound }` exactly two fields; the reviewer's
    file matches every variant and `NotLanded`'s fields without `..` (zz_review5_faults.rs:579-588 `fin_of`) and matches
    `Err(FileSystemError::VolumeAtRisk)` as a unit variant (:2190, :2263, :2322). So neither `Replaced` nor the
    `VolumeAtRisk` variant can change shape while that file goes in unedited.
A10. `FileSystemError` derives `Error, Debug` only (src/fs.rs:88), no `Clone`/`Copy`/`PartialEq`. Outside the crate
    every match on it has a wildcard arm or is a `matches!`: tools/unafs/src/main.rs:111-120, :871-874 (`e =>`),
    kernel fs/geodew.rs:49-54 (`_ =>`), fs/vfs.rs:2024-2030 (`_ =>`), handlers/holocron/src/unafs_store.rs:169 and
    vessels/una-installer/src/landing.rs:328 (wildcards), the rest `matches!` (grep over the repo of
    `FileSystemError::` outside `unaos/libs/fs/unafs/`). tools/unafs wraps it with `anyhow::Error::new(e)` (needs
    `Send + Sync + 'static`).
A11. The commit records held blocks into the identity at :2148 (`self.written.note(*b, bytes)`, the whole-commit arm of
    `commit_stage`'s held loop :2144-2159). Mutation M16 removes it.
A12. The API gate (tests/contract_api.rs) records `pub` fields only for a `struct` whose name is UnaFS or an alias
    (:425-441), and for an impl of another type lists a `pub fn` only when its signature names UnaFS (:463-479,
    `sig_fns` :540-573). A `pub fn forget_risk(&mut self)` on `impl Doubt` (G8) or a `pub carried` field on
    `struct Doubt` (G9) names no UnaFS: neither is seen.
A13. `tests/zz_review4_faults.rs:1568-1569`: `let landed = fs.commit_stats().commits; assert!(before == after || landed
    > 0)` — `commits` since mount.
A14. FOR-S3 (docs/dev/evidence/wave36-local/unafsreplace/FOR-S3.md): line 141 ends "never Landed or NotLanded, except
    through a byte copy of the commit's blocks or a same-size blank unkeyed volume answering `Behind` (both Unknown)";
    line 142 "an answer with cause `VolumeAtRisk` (or a doubt with `at_risk()`): a resolve cannot help until the medium
    is repaired"; section 9 point 3 (:199-200) "an answer with cause `VolumeAtRisk` / `at_risk()` is not settled by any
    resolve until the medium is repaired". Line 88/89 name the same-volume late Landed and the copy-with-blocks residue.
A15. The format has no volume identity: superblock.rs:160-173 holds magic, version, geometry, two inode ids; an unkeyed
    volume's block 0 is the same bytes for every volume of one size (FOR-S3 :89). Every block a `Doubt::resolve` reads
    (block 0, block 1, the identity blocks) is byte-identical on a sibling that received the identical save at the same
    clock stamp (review finding 3, row "sibling, same bytes saved, same clock stamp").
A16. `./arroyo check` runs `cargo test -p unafs` in the DEBUG profile (unaos/arroyo:9440-9443); the review-4 file's
    five heavy enumerations carry `#[cfg_attr(debug_assertions, ignore)]` for that reason (zz_review4_faults.rs:1028,
    :1096, :1139, :1252, :1493). The review-5 file has no such attribute (grep: 0 hits) and holds 51,671 + 20,400 +
    44,100 + 54,952 + ... runs.

## The contract after this arc (C1)

MEASURE round 1 FAILED this section (a look that settles the answer turns four doubt-producing tests into panics; an
unchecked cause without "VolumeAtRisk" loses the signal on the split driver's drop flip). Revised:

Three states of a doubt whose write (root slot, block 0) itself returned an error:

| state | what the crate saw | `at_risk()` | new `damaged()` | cause on the answer | what a resolve does |
|---|---|---|---|---|---|
| WHOLE | the answer's look failed, but a later CLASSIFYING look read block 0 as the volume's (`b0`/`b0_alt`) and the root block holding a valid record of generation >= old's | false | false | the I/O error (plain Unknown) | settles it when the device answers |
| UNCHECKED | no look read the blocks (every flush or read failed) | true | false | `VolumeAtRisk` | looks again: settles, or finds it DAMAGED |
| DAMAGED | a look read the block and saw it not whole (`Superblock`, `NoRoot`, `Behind`), after the crate's own put-back | true | true | `VolumeAtRisk` | cannot settle it (a resolve writes nothing); the volume needs repair before it mounts |

1. CLASSIFY, NEVER SETTLE, BY A SECOND LOOK. The settle (`txn_unwind`) keeps its one answering look (and the put-back) as
   today: its Landing is the answer. When that ends Unknown with `why` `Flush` or `Read` after a failed write, up to TWO
   more looks run only to CLASSIFY the doubt (round 2 point 3: WHOLE is defined by what the look READ, not by a `why`
   list): a look whose flush returned Ok, whose block-0 view is `b0` or `b0_alt`, and whose `read_active` returned
   `Some(rec)` with `rec.generation >= old.generation` marks the doubt WHOLE (`write_failed` cleared; its meaning becomes
   "the write in doubt returned an error AND no look since read the block whole"). A classifying look that sees `NoRoot`
   or `Behind` on a root-slot doubt runs the R0 put-back first (old record into its slot, flush) and classifies again
   (round 2 point 2: DAMAGED is only said after the crate's own put-back); a block 0 that is not a superblock, or a root
   block still not whole after the put-back, records that `why` (DAMAGED); looks that keep failing leave it UNCHECKED. The
   answer stays Unknown with the same doubt in every case — WHOLE is never Landed or NotLanded until a resolve reads the
   medium (seat ruling 3) — so every test that builds a doubt this way still gets one, and its own resolve settles it.
   Under F a look after an Ok flush reads what is final, so WHOLE is never wrong. The reviewer's case (slot write Err,
   next flush fails once) then answers Unknown, cause `Storage(Io)`, `at_risk()` false — what
   `r5_at_risk_is_answered_for_a_volume_that_is_whole` accepts. Rustdoc: on a doubt a resolve returns, `at_risk()` /
   `damaged()` describe that look through that device only.
2. LOOK AFTER A PUT-BACK. A put-back write (root record or block 0) that errs is followed by a look instead of
   `unsettled(why)`: it may have landed. Under F the look is final.
3. THE CAUSE (unchanged rule, new meaning): every answer whose doubt is `at_risk()` carries a cause naming VolumeAtRisk
   (A6 kept; the split driver's drop flip and the reviewers' oracles read only the cause); `damaged()` tells the two at-risk
   states apart: DAMAGED = no resolve helps; UNCHECKED = resolve again, it settles when the device answers. A WHOLE doubt
   is ordinary doubt. Result routes unchanged (`VolumeAtRisk` for an at-risk doubt).
4. BLOCK 0. `block0_now` retries up to three looks (under F a later look is final; New / Old decide whether the
   migration goes on, both read from the medium);
   `Block0::AtRisk` carries the `why` (`Superblock` when it read other bytes after the put-back: DAMAGED; `Flush`/`Read`
   when it could not look: UNCHECKED); the block-0 doubts get that `why` instead of a fixed `Superblock`.
5. THE VERSION-DROP COMMIT CARRIES ITS DOUBT (autocommit path, and the Result ops through `nospace_room`: the drop commit
   is that call's own commit). `nospace_room` runs the drop commit with `commit_answer()`; `CommitFate::Unknown(d)`
   becomes the op's error carrying the DROP's own doubt (never the save's; SR10250 x8 holds: `own.commit` is reset on
   each try, :3404-3405):
   - `FileSystemError::DropInDoubt(Box<Doubt>)` — the op's own change did not land; a version drop it committed is in
     doubt and the doubt is not `at_risk()`. Resolve it:
     Landed = the drop landed (versions gone), NotLanded = it did not (versions kept), Unknown = not yet.
   - `FileSystemError::DropVolumeAtRisk(Box<Doubt>)` — the same with the drop's doubt `at_risk()` (`damaged()` says
     whether a resolve can settle it). The name carries VolumeAtRisk: on `NotLanded` the cause is the only place the
     at-risk signal can live (A9).
   `Box`: `FileSystemError` is in every `Result` of the crate. `drop_cause` keeps its arms for a drop that fails before
   its commit (:3167-3172). The split path is unchanged: the drop flip answers `CommitFate::Unknown(d)` with cause
   `VolumeAtRisk` when at risk, and FOR-S3 section 4 tells S3 to keep that doubt and its cause for the person.

## C2 — the gate sees the result types whatever they name

`contract_api.rs`: a second scan, `RESULT_TYPES` = Doubt, Landing, Replaced, CommitFate, CommitError, Standing,
Unsettled, StagedCommit, OpAgain, CommitStats, FlipOutcome, FileSystemError. For each: every `pub` field of its struct (any `pub` at depth 0 not
followed by `(`), every `pub fn` of an inherent impl of it, every fn of a trait impl for it, listed as `Type::name` /
`Type.field`, and checked against a pinned table `RESULT_API` (names and pub fields allowed today; CommitError's
`cause`, `fate`; CommitStats' counters; Doubt: none). A name not in the table, or in the table and not in the source,
is red. Doubt's listed fns must take `&self` (a `&mut self` pub fn on Doubt is red even if someone adds it to the
table). The self-test `the_scanner_finds_every_impl_shape` gains G8 (`impl Doubt { pub fn forget_risk(&mut self) .. }`
-> `Doubt::forget_risk`) and G9 (`pub struct Doubt { .., pub carried: .. }` -> `Doubt.carried`). The mutation pass
plants G1-G9 into the real `src/` and runs the gate: each must be red. Derives: the scanner reads the `#[derive(..)]` of
`struct Doubt` and pins it to `Debug, Clone, PartialEq, Eq` (a `Default` would let a caller forge a doubt).

## C3 — the sibling residue

No cheap binding closes it: every block a resolve reads is byte-identical on the sibling (A15); only a per-volume value
WRITTEN at format time (a format change) could tell them apart, and that is out of this arc. So: documented in the
`Doubt::resolve` rustdoc, FOR-S3 section 2 and section 5 as a CROSS-VOLUME case: "a doubt whose commit never landed
resolves Landed through a different disk that received the identical save at the same clock stamp; a resolve through
a copy holding the commit's blocks under the old root answers NotLanded". The rule S3 must follow (FOR-S3 section 5):
resolve only inside the same MOUNT hold, through the instance (`resolve_doubt`) or through a device built in that hold on
the same handle; never through a device or image obtained another way, never after the hold. `at_risk()` / `damaged()`
of a returned doubt describe the device the look went through (a same-size fresh volume answers `Behind`).

## C4 — FOR-S3

Line 141: replace the parenthesis with what the code does: through another disk Unknown (`OtherVolume`, `Behind`,
`Superblock`, `Neither`), except two residues that give a certainty: a copy holding the commit's blocks under the old
root (NotLanded) and a sibling that received the identical save at the same clock stamp (Landed). Line 142 and section
9 point 3: split by the table above — DAMAGED (cause `VolumeAtRisk` on a doubt-carrying answer, or `damaged()`): no
resolve settles it, the volume needs repair; UNCHECKED (`at_risk()` and not `damaged()`): resolve again in the hold, it
settles when the device answers; no "repair" wording on it. Section 2 and section 8 gain the drop doubt
(`DropInDoubt` / `DropVolumeAtRisk`), section 4 the split path's drop flip doubt (keep it and its cause), and the
meaning of `damaged()`.

## The review's other items

- X15: `carried` becomes `Option<Option<Vec<(u64, [u8; 32])>>>` (the landed commit's identity only; its root IS `old`,
  A4). `look`: `active == new` -> the doubt's identity -> Landed; `active == old` -> with `carried`, the carried identity
  -> Landed (never NotLanded), without it the doubt's identity -> NotLanded. The dead branch (:936-938) has no form left.
  Dead today, shown by execution: a `panic!` planted in :936-938 at 734772117, then the quick stage and
  `fault_kinds_every_write_and_read_index`; it must not fire. Logged in the evidence.
- X8, X10, X12: the reviewer's `r5_x8_*`, `r5_x10_x11_*`, `r5_x12_*` are in zz_review5_faults.rs; the mutation pass
  re-runs X8, X10, X12 (and X10+X11 together) with that file in the quick stage: each must be red.
- The review-4 assertion (A13): `commits` is read before and after the replace call; asserted
  `before - after == commits_after - commits_before` (each landed drop removed exactly one version; doc.txt holds the
  volume's only version) and the NotLanded cause is not a drop cause. "Any landed commit since mount" no longer passes.
- M16: a quick test in tests/fault_kinds.rs: a split replace committed whole (`commit_answer` after `Staged`, the
  driver's Restage path) whose slot write errs after landing with every later flush failing (UNCHECKED doubt), then the
  doubt resolved through the medium with ONE held block (a block in the doubt's identity that the stage held) zeroed:
  must be Unknown. Under M16 the held block is not in the identity and the resolve answers Landed.

## The two review-5 tests that fail on the base

- `r5_at_risk_is_answered_for_a_volume_that_is_whole`: goes green through change 1 (the classifying look reads the
  volume whole: Unknown, cause `Storage(Io)`, `at_risk()` false).
- `r5_notlanded_after_a_version_drop_landed`: CANNOT go green without a false answer, and the design does not try. It
  asserts NotLanded AND the version count unchanged after the replace's own slot write fails on the full volume. The
  drop must land before its room is spent (K8a, src/fs.rs:3136-3138: a block freed in a transaction is never
  re-allocated before the flip that lands the release); the replace then writes its new data into the dropped
  version's blocks (4 free blocks, 6 needed, the scene's `base_full(6, 4)`), so when its slot write fails the version's
  bytes are gone from the medium: no code can keep the version and answer NotLanded truly. The only ways to make the
  assertion pass are a false certainty (keep the version record over overwritten blocks; or not say NotLanded). The
  reviewer says the same (REVIEW.md step 1: "a correct correction of what the test should demand ... The design cannot
  keep the version"; step 2: "still fails on the new code, as it should"). This conflicts with the brief's "21 tests,
  all green"; it is handed back as an open point. Proposal: the file goes into tests/ byte-identical; its target is
  declared in Cargo.toml with `required-features = ["review5"]` (an empty feature, not in `default`, reaching no other
  feature) so the debug leg of `./arroyo check` does not run 170,000 debug-profile fault runs (A16) and the by-design
  red does not break the check; it runs with `--release --features review5`, 20 green, 1 red by design, recorded. Cost, stated: the gated target
takes all 21 tests (the X8/X10/X12 killers included) out of `./arroyo check`'s debug leg; the mutation pass and the
release suite run them.


## Seat rulings of 2026-12-14 (after round 2), built into this design

R-1. Versions dropped are told, from the crate's own knowledge. `Replaced` cannot change shape while the reviewer's file
   goes in unedited (A9: it matches every variant and `NotLanded`'s fields without `..`), so the count rides where
   `commits` already rides for the same question: a new counter `CommitStats::versions_dropped` — the kept versions
   removed by commits of this instance that LANDED (a full volume's room drop `version_drop_oldest`, the volume bound
   `versions_bound`, the ring cap in `version_keep`: every `ring.remove` in versions.rs; NOT versions released with an
   unlinked file). Counted per transaction (`txn_versions_dropped`, incremented at each removal) and added to the stats
   only where the transaction lands: `commit_flip` after its flush returned Ok, and the settle's read-back Landed in
   `txn_unwind`; the per-transaction count is TAKEN (zeroed) where it is added, as `txn_blocks` is at fs.rs:2298-2299, so
   the v6 migration's second `commit_flip` and the next commit of a caller's open transaction never add it twice; zeroed
   by every unwind. A drop whose commit is in doubt is NOT counted: that is `DropInDoubt` /
   `DropVolumeAtRisk`, whose doubt's resolve says whether the versions went. The caller reads `versions_dropped` before
   and after the call (inside the hold), for every answer: Landed, NotLanded, Unknown. FOR-S3 section 8: NotLanded =
   "not saved; your current file is untouched; the oldest N kept versions were removed to make room" with N that
   difference (N = 0: nothing else said); Landed after drops the same second clause.
R-1b. Tests: (i) a bench file `tests/zz_review5_bench.rs` that copies the reviewer's harness (device, scenes, oracle) and
   runs the same scene as `r5_notlanded_after_a_version_drop_landed`: asserts NotLanded, contents Old, and the reported
   `versions_dropped` difference == versions before - after on a fresh mount (`version_census().versions`); (ii) the
   enumeration (`fault_kinds_every_write_and_read_index`): for every Landed / NotLanded answer, on both cut images,
   `before + pushed - released - after == reported` (`pushed` = 1 for a Landed keep-version replace of a non-empty file,
   else 0; `released` = the replaced inode's ring length on a Landed `replace_fresh`, whose old inode's versions go with
   it through `versions_release` and are not "dropped"); a mismatch is a FALSE. Not checked, and counted apart under R-3:
   an image that does not mount (only under a VolumeAtRisk / at-risk answer, already accepted at fault_kinds.rs:322);
   a NotLanded whose drop commit is in doubt (`DropInDoubt` / `DropVolumeAtRisk`, or on the split path the shared
   driver's NotLanded with the instance Unknown, which discards the flip's doubt, replace_harness.rs:622-626): there the
   image may or may not hold the drop and the count is the doubt's to settle. FOR-S3 section 8 says that N can include
   the version a keep-version save just made, when the bound or the ring cap drops it at once.
R-1c. The reviewer's file goes into tests/ UNEDITED. `r5_notlanded_after_a_version_drop_landed` stays red by the
   reviewer's design (the cloud seat amends it); it is excluded BY NAME, alone, with the reason beside the exclusion.
R-2. Where it runs (replaces the `required-features` proposal of round 1). The file cannot be split without editing it,
   so: its target is declared in Cargo.toml with `required-features = ["review5-heavy"]` (an empty feature, not in
   `default`; the declaration carries a comment with the heavy command and the one `--skip`, with its reason); the heavy
   stage (the same release stage the review-4 enumerations use: the evidence's release suite run and the mutation pass's
   heavy stage) runs `cargo test --release -p unafs --features review5-heavy --test zz_review5_faults -- --skip
   r5_notlanded_after_a_version_drop_landed`. The three killer tests (`r5_x8_*`, `r5_x10_x11_*`, `r5_x12_*`) are copied
   with their harness into the bench file `tests/zz_review5_bench.rs`, which is NOT gated, so `./arroyo check`'s debug
   leg keeps them (with R-1b (i)). The evidence says which stage runs what.
R-3. The enumeration prints per state (Landed, NotLanded, NotLanded with a drop variant, Unknown WHOLE-or-plain,
   UNCHECKED, DAMAGED): answers and FALSE (0 required), with the at-risk population split (UNCHECKED vs DAMAGED, and how
   many of each had every image mount whole), plus "NotLanded with a drop in doubt" and "image unmountable, version
   identity not checked" for comparison with the reviewer's 5,315 of 5,798.
R-4. Every match on `FileSystemError` across the workspace was read (A10): all have a wildcard; `./arroyo check` compiles
   the kernel to show it; if a kernel match needed an arm, only that arm, each line listed in the commit body.

## MEASURE log

Round 1 FAIL (look must classify, not settle; at-risk cause must keep VolumeAtRisk). Round 2 FAIL (put-back before
DAMAGED; WHOLE by what the look read; wording). Round 3 FAIL (count taken at the add; identity needs `released`;
drop-in-doubt NotLanded and unmountable images counted apart; WHOLE row wording). Round 4 (fresh read-only opus,
authorised by the seat): MEASURE: PASS, seven [MINOR] points, written in below as M4-1..M4-7.

## Round 4 minor points, written in

M4-1. A classifying look with any outcome other than WHOLE, a put-back case, or a damage `why` (e.g. `OtherVolume` from
   block 0) leaves the doubt UNCHECKED with its `why` unchanged.
M4-2. `released` is taken AT the release (the replaced inode's ring length when `replace_fresh` releases it, after any
   landed drop), not from the scene's start; the harness reads it as: versions of the old doc on the image just before
   the answer's own commit — in practice the identity is checked as `before + pushed - released - after == reported`
   with `released` = (doc's ring length before the call) - (versions of doc dropped by the call's landed drops), which
   the harness computes as max(0, ring_before - reported) for replace_fresh only.
M4-3. v6 drop commit = the migration: when its first commit landed (counted) and block 0 then goes AtRisk, the answer is
   DropVolumeAtRisk for a drop that did land and is counted; the count is true; such runs are in the drop-in-doubt
   population the enumeration counts apart.
M4-4. DAMAGED with `Behind`: the volume mounts, showing an older tree; the wording is "the volume needs repair before it
   mounts, or (Behind) mounts an older tree".
M4-5. A10 also: handlers/geode/src/lib.rs, kernel shell.rs:7768, fs/unafs.rs:1467/:1488, video/filesearch.rs:291,
   video/login.rs:3383-3386 are `match` on a `Result` with other arms; the check compiles them.
M4-6. WHOLE is after an Ok flush; the gate's RESULT_API pins `CommitStats.versions_dropped`; enum variants are not
   pinned by the gate.
M4-7. Line references spot-checked by the measurer.

## Order of commits

1. this design; 2. C1 (changes 1-5) + X15 restructure + the tests it moves; 3. C2 gate + G8/G9; 4. the review-5 file,
the M16 test, the review-4 assertion; 5. FOR-S3, evidence, LEDGER SR10261, QUEUE.
Runs (one cargo at a time, CARGO_BUILD_JOBS=4, --test-threads=2): crate suite --release; fault_kinds enumeration
(17,854 runs: FALSE count, at-risk split DAMAGED / UNCHECKED, plain Unknown); review-4 and review-5 files; the
mutation list on the new source (X1..X23 as applicable, M6, M12, M16, X8, X10, X11, X12, X10+X11, G1-G9);
`./arroyo check` from unaos/.
