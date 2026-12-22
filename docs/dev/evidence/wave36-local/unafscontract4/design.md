# UNAFSCONTRACT4 design (LEDGER SR10258) — the fourth S2 review's four defects

Base: exec-unafsreplace a017829bd (code 211ecbe09). Review: origin/exec-rmbp-sheets
docs/dev/evidence/wave36-seat/unafsreview4/REVIEW.md. Line numbers are at 211ecbe09.

## ALIGN

- The ONE crate that holds the capability: `unafs` (unaos/libs/fs/unafs). Every answer about the medium (Landed,
  NotLanded, Unknown, a resolve, the standing) is decided in `src/fs.rs`; the refcount-map fault in `src/refmap.rs`.
- Its callers: the kernel (`unaos/crates/kernel/src/fs/unafs.rs`, fs/rootdisk.rs, fs/unafsgrow.rs, fs/bootdisk.rs,
  install/*), tools/unafs, tools/unafs_bench, handlers/geode tests, handlers/vaire. A grep of every caller tree for
  `Replaced::`, `commit_answer`, `flip_answer`, `stage_answer`, `CommitFate`, `resolve_doubt`, `.standing()`,
  `Doubt`, `Landing::` finds no use outside the crate (only `if let FileSystemError::Incompatible` matches and
  wildcard matches on `FileSystemError`).
- Lines outside the crate: none in code. Docs only: FOR-S3.md (evidence of the branch), LEDGER.md row SR10258,
  docs/dev/blueprint/storage.md only if an anchored line moves (checked by GATE-BLUEPRINT), unafs-records.md only if
  it states the device contract (checked by grep before the commit). No kernel line changes: one new
  `FileSystemError` variant is added; every match on that type outside the crate has a wildcard arm (measured:
  tools/unafs/src/main.rs:111-120 `e =>`; the kernel uses `if let` only); `./arroyo check` compiles the kernel to
  confirm.
- What is not duplicated: the one settle path (`txn_unwind` -> the instance's settle -> `Doubt::resolve`) stays the
  only place a failed root-slot write is judged; the new block-0 path is one helper every block-0 rewrite goes through
  (migration, grow, set_key_slot, replace_key_slot), not a copy per site. The existing fault device
  (`tests/common/replace_harness.rs` `Dev`) is extended, not replaced.

## The rule this arc adds (one sentence per site class)

R0. After any write of a block an answer depends on (a root-slot write, a block-0 rewrite) that RETURNED AN ERROR, the
crate flushes and reads the block back. If it holds the old bytes or the new bytes, the answer is decided as today. If
it holds neither (other bytes; no valid record equal to the old or the new root and none later), the crate puts the
OLD bytes back once (one write, a flush, a read-back). If the read-back then holds the old (or new) bytes, the answer
is decided from that. If the crate cannot show it — the settle's flush or read fails, the put-back write, flush or
read fails, or the bytes are still neither — the doubt is `at_risk` and the answer is never Landed and never a plain
NotLanded: it carries the new cause `FileSystemError::VolumeAtRisk` ("the volume may not mount until it is
repaired"), the instance becomes `Standing::Unknown` (every later change `MustRemount`), and `Doubt::at_risk()` is
true. A write that returned Ok whose FLUSH failed is not at risk: under W the block holds the bytes written (in a
cache or on the medium); losing them to a power cut is S (crash consistency), stated, not detected.

R1 (a call's doubt is bound to the commit that carried the call's change). In a call with more than one commit (the
v6 -> v7 migration: the MIGRATE commit carries everything staged, the flag-clear commit carries nothing new), once a
commit of the call landed, the doubt HANDED TO THE CALLER for a later commit of the same call carries
`carried = (that landed root, that commit's identity)`. The rules for a doubt with `carried`:
- it never answers NotLanded: its `old` is (or descends from) the landed save, so "not saved" is never true of it.
- active record == the carried root: Landed when the carried identity reads back, else Unknown (`Read` on a read
  error, `Neither` on a mismatch). active == the doubt's new root: Landed when the doubt's own identity reads back,
  else Unknown. Anything else: the classification of steps 1-3 and 6 (Unknown with its `why`).
- the instance's own settle in `txn_unwind` never uses `carried`: it resolves the plain commit doubt (old, new, this
  commit's identity), so "this commit landed" (active == new: `root = new`, `commits += 1`, `readbacks += 1`) stays
  apart from "the call's save is on the medium" (active == the carried root == old: NotLanded FOR THIS COMMIT ->
  reload, Settled, `migrate_pending` read back from the medium; the call still answers Ok through `call_landed`).
  `carried` is attached only when that settle ends Unknown and the doubt goes into the call's answer.
The landed commit's identity is kept by moving the `Written` record aside in `commit_flip` (no copy) for the rest of
the call; it is dropped at the next call's entry. Between calls each commit is its own call (`commit_answer` resets
`call_landed` at entry), so the drop commits of `nospace_room` and the replace's own commit never share a doubt.

Precision (stated, not false): R0 cannot tell from the crate whether the device's slot write touched one sector or the
whole block, so after a slot write that returned Err and a settle whose flush or read failed it answers at_risk even
on a sector-precise device (a v6 flag-clear commit there answers Unknown{VolumeAtRisk} where Landed would have been
true; a drop commit NotLanded{VolumeAtRisk}). Conservative, never a false Landed or NotLanded.

## Defect 1 — v6 migration: block-0 rewrite errs with other bytes; answer Landed; fresh mount InvalidMagic

Measurement (re-run here, step 1 log): `r4_v6_landed_then_block0_holds_other_bytes` at write 7 of `v6/data/auto`:
`verb=Landed standing=Settled commits=1 fresh mount sees NoMount("Superblock(InvalidMagic)")`. Path: fs.rs:1706
`write_superblock` (:1716-1721, write + flush, `?`) -> `commit_answer` :1655-1660 unwinds -> `answer` :1675
`Err(_) if self.call_landed => Ok`. The format has ONE superblock (block 0) and no backup (superblock.rs:156-173;
fs.rs:973-977 writes it once at format); a v6 superblock over a MIGRATE root and a v7 superblock over it both mount
(root.rs:51-55). So block 0 cannot be made redundant without a format change; it can be checked and put back.

Rule: R0 at block 0. Order of the migration stays: (1) the MIGRATE commit (the new structures), (2) the single
block-0 write, (3) the flag-clear commit. Step (2) goes through `rewrite_block0(new, old)`:
- write `new`, flush: Ok -> New.
- else flush, read block 0, SHA-256 of it: == digest(new) -> New (the write landed after its error); == digest(old) ->
  Old; else write `old`, flush, read back: == old -> Old, == new -> New; any error or still neither -> AtRisk.
- New: the migration goes on (superblock in RAM = v7). Old: the migration stops here as today (MIGRATE root under the
  v6 superblock mounts; the next commit finishes it): the call answers Landed (its first commit landed and the medium
  mounts). AtRisk: the instance records a doubt (old root = before the first commit, new = the MIGRATE root, the
  first commit's identity kept for this case, block-0 digests v6 and v7, `at_risk`), becomes Unknown, and the call
  answers `CommitError { cause: VolumeAtRisk, fate: Unknown(doubt) }` -> `Replaced::Unknown`; a Result op answers
  `Err(VolumeAtRisk)`.
- `answer()` (fs.rs:1669-1681) changes: a doubt with `at_risk` on an instance that is Unknown wins over
  `call_landed` (Landed is never given while the instance knows the medium may not mount).
- The same helper serves grow (fs.rs:5683-5692), set_key_slot (:1765-1769) and replace_key_slot (:1784-1788): each
  restores the old block 0 on a failed write; Old -> the op's Err as today (RAM reverts); New -> treated as written
  (Ok for the key slots: the slot is on the medium; grow goes on); AtRisk -> Err(VolumeAtRisk), instance Unknown.
- The instance keeps block 0 AS READ (4096 bytes, `b0`): at format (the bytes written), at mount (the bytes read,
  before the v8 stamp is rewritten in RAM), and after each block-0 rewrite that ended New (the new bytes) or Old
  (unchanged). The put-back writes exactly these bytes, and "== old" compares with them (never a rebuild through
  `block0()`, which need not round-trip a volume written by another build). The doubt records the SHA-256 of `b0`
  (and, for a migration, of the v7 bytes the rewrite writes).

Fix sites: fs.rs `migrate_maps`, `write_superblock` (becomes the helper), `answer`, `grow_once`, `set_key_slot`,
`replace_key_slot`, `mount_keyed`, `format_with_version`, the `UnaFS` struct (two fields: `b0` (block 0 as read,
4096 bytes) and `landed_written` (the identity of the call's landed commit, R1)).

Tests: the reviewer's `r4_v6_landed_then_block0_holds_other_bytes` and `r4_result_ops_by_the_for_s3_rule` turn green;
the enumeration (below) covers every write index of the v6 scenes with old / new / zeros / two torn mixes; a new
test `b0_rewrite_put_back_or_at_risk` in tests/fault_kinds.rs drives the repair write itself to fail (two faults) and
asserts `Unknown` + `VolumeAtRisk` + `at_risk()`, never Landed; `migration_second_commit_at_risk_resolves_landed` (v6, RMW: the flag-clear commit's slot write leaves
zeros, then the settle's read fails / the put-back fails) asserts Unknown + VolumeAtRisk and, on the healed medium
after a repair, a resolve of the answer's doubt that is Landed, never NotLanded; and the key-slot and grow block-0 writes at every
fault kind (fresh mount opens with the old or the new block 0; AtRisk only when the repair also failed).

## Defect 2 — whole-block slot write errs with other bytes over the root block; NotLanded{MustRemount} (v6: Landed)

Measurement: step 1 log, `r4_inside_contract_every_write_flush_read` WFR-ONLY lines with `rmw=true` (the trait
default `write_sector_in_block`, storage.rs:177-192, read-modify-writes block 1, so a failed slot write can destroy
both slots). fs.rs:1971 the slot write; :1974 its flush; `txn_unwind` :4434-4451 resolves with `Doubt::resolve`, which
answers Unknown when `read_active` finds no valid slot (:800); then `nospace_room` :2849-2856 maps the drop commit's
doubt to `MustRemount` -> `replace_txn` :3018 NotLanded; on v6 `answer` :1675 -> Landed.
Also measured by reading: OTHER bytes over the old record's sector (not a sector mix: in the RMW path the old and the
new block are identical in that sector, storage.rs:188-191, so a mix of the two leaves the old record whole) with the
inactive sector left as it was (the record BEFORE the old one, generation old-1, valid) make `read_active` pick that
older record: the volume mounts one commit back and today's resolve answers Unknown (`Neither`). The enumeration's
`ErrStaleZero` kind (old block with the old record's sector zeroed) drives it; the mix kinds stay as the "torn mix"
the brief names and are expected to settle as old or new.

Rule: R0 at the root block, inside the instance's settle (the only caller of the immediate resolve is `txn_unwind`):
- the slot write's own error is recorded in the armed state (`armed.write_failed`), distinct from a flush error after
  an Ok write; R0's "cannot show" applies only when `write_failed`.
- `Doubt::resolve` (below) classifies why it could not settle (`Unsettled`). When the instance's settle sees, after a
  flush and reads that worked, that the root block holds no valid record equal to the old or the new root and no
  later one (`NoRoot`, or an active record older than the old root: `Behind`), it writes the OLD record into the old
  root's slot (`root::write_slot(active_slot, old)`: on a sector device one sector, on an RMW device the block with
  the other sector as found), flushes, and resolves again. The old root is the committed root: writing it back can
  only restore what the medium held before this commit.
- never the slot that holds the only valid root: the repair writes only the old record into its own slot and runs
  only when the root block holds no valid old or new record; when the new record is valid and active, nothing is
  written (Landed by its identity, or Unknown).
- if the second resolve still cannot show old or new active (or the repair write / flush failed), the doubt is
  `at_risk` and the call answers with cause `VolumeAtRisk` (R0).
- `nospace_room` (:2839, :2854) keeps `VolumeAtRisk` as the cause instead of folding it into `MustRemount`; the
  replace then answers `NotLanded { cause: VolumeAtRisk, .. }`: the replace issued no slot write of its own (its file
  is the old one wherever the volume mounts), and the cause says the volume may not mount. FOR-S3 section 8 gives it
  its own words ("not saved; the volume may need repair before it opens"), separate from plain NotLanded; the
  enumeration's oracle accepts an unmountable medium only for VolumeAtRisk. A drop doubt is never
  handed to the caller as the replace's doubt (resolving it would answer for the drop; SR10250 x8).
- What cannot be detected (S stays a stated condition): a power cut during a write (no error is returned to anyone)
  that leaves other bytes in block 1 or block 0. That is crash consistency, stated as S on `BlockDevice`, `Doubt` and in
  FOR-S3, with the sites named (block 1 on an RMW device: both slots; block 0: the superblock) and what the driver must
  give (a single-sector root write, which the kernel's sector adapter already issues, and a sector that lands whole or
  not at all).

Tests: the enumeration with the RMW shape at every write index and kind; the reviewer's inside test keeps 0 FALSE and
its WFR-ONLY count drops to 0 (printed); `slot_repair_write_fails_is_at_risk` (two faults: the slot write leaves zeros,
the repair write fails) asserts Unknown + VolumeAtRisk + `at_risk()`.

## Defect 3 — Doubt::resolve answers through any device

Measurement: `r4_doubt_resolved_through_an_older_copy_of_the_volume`: own device Landed, the older copy NotLanded.
fs.rs:787-802: NotLanded on `rec == self.old` alone. What the format stores that identifies a volume (read):
- the superblock (superblock.rs:160-173): magic, version, block_size, block_count, root_inode, catalog_inode — no
  UUID, no creation stamp; two volumes of one size formatted by this crate have byte-identical superblocks. On a keyed
  volume sector 1 of block 0 holds the key slot, whose salt and wrapped key are per volume (keyslot.rs).
- the root record (root.rs:119-138): generation, map block numbers, counts, flags; FNV checksum.
- the commit's IDENTITY: SHA-256 of every tree block the commit wrote (`Written`, fs.rs:464-523), RAM only.
So the format has no volume identity for an unkeyed volume. What can bind a doubt to the medium the commit wrote:
the commit's own blocks. They were written and passed the barrier flush BEFORE the slot write (fs.rs:1823), so on
the medium the commit wrote they hold the commit's bytes; on an older copy of the volume they hold whatever those free
blocks held before.

Rule (`Doubt::resolve`, writes nothing):
1. flush; error -> Unknown(`Flush`).
2. read block 0: error -> Unknown(`Read`); SHA-256 not the block 0 the doubt recorded (or, for a migration doubt,
   its v7 form): not a superblock (magic or parse fails) -> Unknown(`Superblock`); a different superblock ->
   Unknown(`OtherVolume`).
3. `read_active`: error -> Unknown(`Read`); no valid slot -> Unknown(`NoRoot`).
4. active == old: NotLanded only when EVERY identity block reads back with its digest (the commit's blocks are on
   this device: it is the medium the commit wrote); a missing identity or a mismatch -> Unknown(`OtherVolume`),
   a read error -> Unknown(`Read`).
5. active == new: Landed only when every identity block reads back (as today); else Unknown(`Neither`).
6. active generation below the old root's: Unknown(`Behind`) (generation went backwards: an older copy, or the
   rollback of defect 2 on the instance's own device). Else Unknown(`Neither`) (a later commit).
`Doubt::why() -> Option<Unsettled>` and `Doubt::at_risk() -> bool` are new read-only accessors; `Landing` and
`CommitFate` keep their variants.
Residue (FOR-S3): a copy that holds the commit's blocks byte-for-byte (taken after the barrier) cannot be told from
the medium — on it NotLanded is true of that copy; a commit that wrote no tree block (empty identity) binds by block 0
and the records only.

Tests: the reviewer's repro turns green; `resolve_through_another_volume_is_unknown` (tests/fault_kinds.rs): an
older copy, a second volume formatted the same size, a copy whose generation is behind; each answers Unknown with the
named `why`, never Landed or NotLanded; and the enumeration resolves every Unknown on the real medium (must settle).

## Defect 4 — one read error on a refcount-map leaf latches the instance

Measurement: `r4_settled_instance_refuses_after_one_read_fault` at read 1: first NotLanded{Io, unwound=false}, then
4 x NotLanded and `create_file` `Err(NoSpace)`. refmap.rs:306 `ensure` refuses while `fault` is set and :430
`allocate` answers None; the fault is cleared only by `take_fault` (commit_stage fs.rs:1839) or a reload;
`txn_guard` (fs.rs:2197-2206) does not unwind when the op staged nothing (epoch unchanged), so the fault outlives the
call; `no_space_or_fault` (:2874-2881) maps NoSpace to Io only inside `nospace_room`, so `create_file` answers NoSpace.

Rule: a refmap fault belongs to the call that met it.
- `txn_guard` exit, the op answered Err with a fault recorded: a NoSpace becomes
  `Storage(Io("refcount map leaf unreadable"))` (any op, not only inside `nospace_room`). Then:
  - nothing was staged when the call began (`has_staged()` false at entry; every autocommit call, and the first op of
    a caller's transaction): the open transaction (only this call's) is unwound — the reload builds a fresh map with
    no fault; the replace verbs answer `unwound: true`. The next call reads the leaf again.
  - something was staged before the call (a caller's open transaction, autocommit off): nothing is unwound and the
    fault stays, exactly as today (fs.rs:2193-2197 keeps its promise that a refusal does not discard the caller's
    staged work). That transaction cannot land: its `commit_answer` refuses at `take_fault` (:1839), answers
    NotLanded (true about everything it staged) and unwinds, which clears the fault. No silent discard, and no latch
    beyond the transaction that met the fault.
- `txn_guard` entry: a fault recorded with nothing staged (a read outside any transaction recorded it) is dropped:
  with no staged change there is no count it could have made incomplete.
- the reload can fail (the device still failing): the instance is then Poisoned and every change answers
  `MustRemount` — its own answer, the only permanent latch.

Tests: the reviewer's repro turns green; `open_transaction_keeps_its_work_and_its_fault` (autocommit off: two ops
staged, a third meets the fault -> Err(Io), the caller's `commit_answer` answers NotLanded, the next transaction
lands); `one_read_fault_is_one_call` (fault_kinds.rs): every read index of a
replace, then 4 replaces Landed, `create_file` Ok, never NoSpace; and a create_file whose first allocation meets the
read fault answers Io (not NoSpace) and the next create_file is Ok.

## Survivors and the gate

- M6 (fs.rs:1823 barrier error swallowed) and M12 (:693): the reviewer's `r4_barrier_flush_error_then_a_cut_at_the_
  slot_write` and `r4_inside_contract_random_multi_fault` (in tests/zz_review4_faults.rs, committed).
- M16 (:1848): `r4_inside_contract_random_multi_fault`.
- M11 (:806-808): a test seam `UnaFS::test_identity_cap(Option<usize>)` under the non-default `test-device` feature
  (Written stops recording past the cap, as a refused allocation does); test `incomplete_identity_never_settles`:
  slot write errs after landing, and errs never landing; both answer Unknown; under M11 one answers Landed and one
  NotLanded.
- M14 (:2854): test `drop_commit_doubt_answers_mustremount`: full versioned volume, the drop commit's slot write Ok,
  its flush fails and the settle's flush fails -> the replace answers NotLanded{MustRemount}; under M14 the cause is
  the I/O error.
- API gate (contract_api.rs): G2 and G6 — every `pub fn` in ANY impl block whose signature names `UnaFS` is
  classified (not only impls of `UnaFS`); G3 — every trait impl whose header names `UnaFS` is classified; G5 — the
  feature closure of `default` (transitively through every feature it lists) must not reach `test-device`, and no
  Cargo.toml in the repository other than the crate's own dev-dependency turns `test-device` on. Each plant is run
  against the gate (red) and the gate restored (green).

## Step 3 — the enumeration

`tests/fault_kinds.rs` over the extended harness `Dev` (new modes: `ErrZeros`, `ErrMixON`, `ErrMixNO`; new shape
flag `rmw`: the slot write as the trait default read-modify-write). Verbs: replace_data, replace_data keep_version,
replace_fresh, split replace_data (the harness's split driver), create_file + write_data then commit_answer
(create, commit), each on v7, on v6 (migration), and on a full versioned volume (drop commit). Shapes: write-through
and write-back x sector slot and RMW slot. Faults: every write index x {old, new, zeros, mixON, mixNO}; every read
index x a read error. Per run: the answer; a FRESH mount of the medium (write-back: with the cache dropped and with
it landed); the pair judged: Landed -> new whole, NotLanded -> old whole, Unknown -> old or new whole and
`resolve_doubt` on the same medium and `Doubt::resolve` through a fresh device of it answer Landed iff new and
NotLanded iff old; an unmountable medium only with `VolumeAtRisk` / `at_risk()` (listed by site). Other files must
read back whole in every mountable image. Prints the run count and one line per run (scene, shape, fault, answer).
The answers this arc changed: the same test file and harness run once in a throwaway worktree at 211ecbe09 (the two
new-API calls, `at_risk()` and the `VolumeAtRisk` match, stubbed to `false` by one sed), its per-run lines diffed
against the run on the fixed tree; every differing (verb, write index, fault) is listed in the evidence.

## FOR-S3 lines

15, 20, 47, 54-60, 72, 79, 130, 167 corrected to what the code and tests show; a section "Answers to
S3-KERNEL-REPLACE.md section 9".

## MEASURE

Round 1: FAIL (multi-commit doubt: Landed over no root / NotLanded for a save commit 1 landed; MixNO claim false; R0
contradiction; block-0 bytes; txn_guard discarding a caller's transaction). Round 2: FAIL (F1 carried doubt falling
through to NotLanded; F2 txn_unwind applying a carried Landed). Round 3: MEASURE: PASS (independent read-only agent,
opus): "Inside W, F and R, I find none." Residue named by the measurer: a copy holding the commit's blocks byte-for-byte;
devices that break W, F or R; a power cut tearing block 1 (RMW) or block 0 (S).
