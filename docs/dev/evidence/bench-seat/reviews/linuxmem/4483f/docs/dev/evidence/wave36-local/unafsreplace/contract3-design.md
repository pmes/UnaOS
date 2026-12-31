# UNAFSCONTRACT3 (LEDGER SR10250) — design, before any edit

Branch exec-unafsreplace at ab81964f8, worktree exec/unafsreplace. Scope: the crate `unaos/libs/fs/unafs`, `tools/unafs`
(it does not use `FileDevice` for a mount; `dump.rs` reads raw through it), the docs, and the kernel lines the D6 field
change forces (listed after the build, one per line). No on-disk change: no record, field, flag or stamp; the digest stays
in RAM. Inputs read: LAWS.md, blueprint/storage.md (BP-storage-29, the section 5 row at :102), the branch evidence
(NOTES.md, contract2-design.md, FOR-S3.md), scratch/fold/NOTES.txt "S2 THIRD REVIEW", scratch/unafsreview3 (NOTES.txt,
zz_review3.rs x1..x11, collide.py, mm3.py, mmprev.py, run logs).

## D1 — whose doubt is it

What was false. `UnaFS::doubt()` / `UnaFS::resolve()` answer about the instance's pending doubt, which can belong to a
commit that is not the caller's: the second commit of the v6 -> v7 migration (fs.rs `migrate_maps` :1584, after the
first commit carried everything and `call_landed` made the call answer Ok), a version-drop commit (`nospace_room`
:2712, before the op's own commit ran; the op answers NotLanded / Err(MustRemount)), and `snapshot_drop`'s drain commit
(:4372, after the enqueue commit carried the drop). FOR-S3 section 5 told the kernel "Unknown: call fs.resolve() ...
Landed / NotLanded is the person's answer": x8 shows it would say "not saved" for a saved file. The records doc's
Result-op rule ("Err with standing Unknown ... = doubt() carried them") was false for snapshot_drop (D3).

The change (type level).
- `UnaFS::doubt()` and `UnaFS::resolve()` are REMOVED from the public API (no kernel caller: grep of
  unaos/crates, tools, handlers, vessels finds none). The private field `doubt` stays only for `answer()`, which builds
  the `CommitFate::Unknown(doubt)` of the call that just made it.
- A `Doubt` value reaches a caller only inside the answer that carried it: `Replaced::Unknown { doubt }` and
  `CommitError { fate: CommitFate::Unknown(doubt) }` (and `Landing::Unknown(doubt)`, the same doubt handed back by its own
  `resolve`). Nothing else in the public API returns a `Doubt` (the API gate test lists `doubt`, `resolve`,
  `last_commit` as names that must not exist).
- Why each of those carried doubts is the call's own: `answer()` runs only inside `commit_answer` / `stage_answer` /
  `flip_answer`, which start on a Settled instance (else `Refused`) and reset `call_landed`; within one call the only
  commits are the call's own (the migration's two, of which the first carries everything: once it landed the call
  answers Ok whatever the second does). `own_commit` takes the replace's doubt from its own `commit_answer`. A
  version-drop commit runs outside both (`nospace_room` calls `commit()` and maps a non-Settled exit to `MustRemount`
  before the replace's own commit), so its doubt is never carried.
- The rule, stated on every involved item (`Replaced`, its `Landed` / `NotLanded` / `Unknown`, `CommitFate`,
  `CommitError`, `Doubt`, `Doubt::resolve`, `Landing`, `Standing`, `UnaFS::standing`, `commit_answer`) and in FOR-S3:
  the verb's or call's own answer is final; resolve only a doubt that the answer itself carried; `standing()` decides
  only whether the instance may be used again (Settled: yes; Poisoned / Unknown: discard it), never what a call did.
- A Result op (`Result<_, FileSystemError>`) carries no doubt: its `Err` with standing Unknown and a cause that is not
  `MustRemount` means its own commit is in doubt (D3 proves that for the single-commit ops), and the person is told "may
  or may not have been applied". A caller that needs a resolvable answer runs the op with autocommit off and lands it
  through `commit_answer` (the split path's shape): that answer carries the doubt.
- Why the mistake cannot recur: there is no function that hands out the instance's pending doubt, so a caller cannot
  resolve a doubt its answer did not carry; a new public function returning one would have to be classified in the API
  gate (D6), whose FORBIDDEN list names `doubt` and `resolve`.
- x8 in the suite (tests/replace_review3.rs), three shapes, each judged against the medium after a cut:
  (a) v6 replace, the second migration commit's slot write ErrBefore with the read-back failing: the verb answers
  Landed, the medium holds the save, standing Unknown, and the answer carries no doubt; (b) a replace on a full
  versioned volume whose version-drop commit's slot write ErrBefore with the read-back failing: the verb answers
  NotLanded { MustRemount }, the medium holds the old file, standing Unknown; (c) snapshot_drop whose drain commit's
  slot write ErrBefore with the read-back failing: Err with `commits` moved, standing Unknown, the snapshot gone on the
  medium (the D3 rule says "on the medium").
- The harness (`finish`) and replace_cache stop calling `fs.resolve()`: an Unknown answer is resolved through its own
  `doubt` (on the instance's device as left, then revived); the Result-op enumeration counts Err + Unknown as "may or
  may not" and runs a second arm, autocommit off + `commit_answer`, whose `Unknown(doubt)` must resolve to the medium.

## D2 — the commit identity

What was false. `block_digest` (fs.rs :432) is an unkeyed invertible 64-bit multiply-xorshift; collide.py and x6 find a
second preimage by solving the last word, so a save crafted after a doubt can make a LATE `Doubt::resolve` answer Landed
while the medium holds other bytes. The docs said a late resolve answers "Unknown, never a wrong certainty".

The change.
- The identity entry becomes `(block, SHA-256(block as u64 little-endian || the block's 4096 bytes))`, computed with
  `crypto_core::sha2::Sha256` (fs.rs `block_digest` -> `[u8; 32]`; `Written.v: Vec<(u64, [u8; 32])>`; `Doubt.ident:
  Option<Vec<(u64, [u8; 32])>>`). Same block set, same recording sites (`write_fresh`, `hold_block`'s spill,
  `DeviceStore::write`, `commit_stage`, the staged blocks at flip), RAM only, no on-disk change.
- crypto_core: already a dependency of the crate (Cargo.toml, VOLKEY B684), `#![no_std]`, `#![deny(unsafe_code)]`, zero
  dependencies, no features needed for `sha2` (its `alloc`/`std` features are for other conveniences), and already
  linked by the kernel (unaos/crates/kernel/Cargo.toml:4007). No new crate.
- Cost per commit: (8 + 4096) bytes hashed per tree block the transaction wrote (data, inode, extent, node, map
  blocks), 40 bytes of RAM per entry instead of 16. Measured on the host (release, MemDevice) for a 4 MiB replace,
  before and after, and recorded in the evidence. On the split path the staged blocks are hashed where they are
  noted today (`flip_inner`); if the measured cost there is material, `StagedCommit` carries the digests computed in
  `write_staged` (outside the caller's lock) in a `core::cell::OnceCell`, filled once from `s.blocks` and only read by
  `flip`, so they cannot disagree with the bytes; the decision and the numbers go in the evidence.
- The claim, as it can be said now: a resolve (early or late) answers Landed only when the active record equals the
  commit's record and every identity block reads back with its SHA-256 digest; a late Landed that is false would need
  a block with different bytes and an equal SHA-256 digest, so the statement is "Unknown or the truth, barring a SHA-256
  collision". No other qualifier.
- Why it cannot recur: the identity is a cryptographic digest; x6 (the old digest's crafted second preimage, recomputed
  in the test from a copy of the old function) must now answer Unknown and is in the suite.

## D3 — the Result-op rule and the multi-commit ops

What was false. "Any other Err = no commit carrying them landed" (records doc :574-578, FOR-S3 section 2, rustdoc of
`CommitStats`/`grow`): `snapshot_drop` is enqueue commit (carrying the drop) then drain commit (fs.rs :4368-4373); a
drain commit that fails (NotLanded, or Unknown) answers Err after the drop landed (x7).

The census (to be measured by a test, `tests/replace_review3.rs` `multi_commit_census`, which counts
`slot_writes_issued` for every Mutate entry point of the API gate on a clean v7 and a clean v6 volume, autocommit on):
by reading, every Result op issues ONE commit carrying its changes (two on v6, the first carrying everything and the
second's failure unable to change the answer), plus up to `RING_MAX` version-drop commits BEFORE its own on a full
versioned volume (write_data, truncate_data, replace_data, replace_fresh); `snapshot_drop` two; `grow` two (plus the
migration's on v6, plus a re-run after a read-back landing); `fsck(true)` / `recover` one or two (the name-index rebuild,
then the refcount rebuild); `set_key_slot` / `replace_key_slot` none (block 0, not a commit); `stage` none (the
migration's on v6); `reclaim_enqueue` ONE (the review named it multi-commit; the census decides, and the doc states what
it measures).

The rule, as it can be said now (records doc, rustdoc on `CommitStats` and each multi-commit op, FOR-S3):
- Single-commit Result ops: `Ok` = the commit carrying the change landed. `Err` with cause `MustRemount`, or with
  standing Settled or Poisoned = it did not land. `Err` with standing Unknown and a cause that is not `MustRemount` =
  that commit is in doubt and no answer carries its doubt: "may or may not". `commits` moved across an `Err` = only
  version-drop commits landed (versions, never the op's file).
- `snapshot_drop` (exact through the counter, no signature change: the kernel calls it at shell.rs:7744 and
  fs/unafs.rs :2025, :2134, :2266, :2405): `Ok` = both landed; `Err` with `commits` moved = the drop is on the medium
  (the enqueue commit landed; the blocks drain at a later `reclaim_drain` or the next mount); `Err`, `commits` unmoved,
  standing Unknown, cause not `MustRemount` = the enqueue commit is in doubt ("may or may not"); any other `Err` = the
  snapshot is still on the medium. Proved by an enumeration (every write k x {ErrBefore, ErrAfter} with the read-back
  failing and not, each judged against the medium after a cut), x7 adapted.
- `grow`, `fsck(true)`, `recover`: `Err` with `commits` moved = a commit of theirs landed; a new mount and the op again
  finish it (unchanged wording, now listed with snapshot_drop as the multi-commit ops).
- Making `snapshot_drop` answer which commits landed in its type would change a signature the kernel calls (no kernel
  file in scope): stated, not done; the counter rule is exact and tested.

## D4 — the device contract, and the crate's own device

What was false. (1) The host `FileDevice` (src/storage.rs :281-283) answers `sync_all` errors once and Linux then marks
the pages clean, so a later `sync_all` returns Ok without the data (x1 with a device that forgets): clause F broken by
the crate's own device. (2) FOR-S3 section 1 named only emmc2 and asserted AHCI / NVMe facts unaudited against the
contract; the rMBP card (sdhc.rs), the Orin (sdmmc_tegra.rs) and USB were absent.

The weakest contract (replaces W, F, E, R on `BlockDevice`, `Doubt`, BP-storage-29, the records doc, FOR-S3):
- W — a write that returned Ok is what later reads of that block return until it is written again.
- F — `flush` returns Ok only when every write issued before it is settled on the medium: each write that returned Ok
  is on the medium, and each write that returned an error is on the medium in some form (whole, torn, or other bytes)
  or will never reach it. After an Ok flush nothing issued before it changes the medium.
- R — a read returns the bytes on the medium, or the bytes of a write that returned Ok and is not yet flushed; an error
  is an error, never other bytes.
- E is dropped. Why it is redundant: every answer that names the medium is decided after a flush that returned Ok
  (Landed by its own flush: the slot write Ok + that flush Ok, W/F; N2: the failed slot write, a flush Ok, the old record
  read back, so by F the slot write never reaches the medium; Landed by read-back: a flush Ok, then the record and every
  identity digest read back, F/R; the read view: a flush Ok, then a reload, F). E adds nothing to any of them, and it
  forbids a harmless case: a write that errored AFTER its bytes reached the medium (the AHCI read-back mismatch,
  block.rs :3749-3757, port up) breaks E and keeps F; the crate answers it correctly because the resolve reads what is
  there after the flush.
- Shown by the existing suite: `Mode::ErrAfter` and `Mode::Torn` on a device that stays up (replace_logic, replace_cache,
  replace_review, replace_review2, x4) are exactly writes that errored and reached the medium with no failure of the
  device: in contract under {W, F, R}, outside it under E; every one of those runs is judged against the medium and
  passes. The design records the counts from the rerun enumerations under this contract.
- Why the old E text cannot be said now: it was a condition the crate never needed; stating it made a device look
  out of contract when it was not, and the kernel step would have spent work satisfying it.

`FileDevice` (the crate's own part).
- A public `storage::Latch<D: BlockDevice>`: after the first write or flush that answers an error, every later read,
  write, sector write and flush answers `Io("device failed earlier: <first error>")` until the device is reopened (a new
  value); `block_count` and `set_cipher` pass through. `FileDevice` becomes `Latch` over the private file backing (its
  public constructors and `set_cipher` unchanged), so it keeps F: after a failed write or `sync_all` no later flush can
  answer Ok on this value.
- Tests: x1 (the forgetting device) raw reproduces the out-of-contract false Landed (kept as the recorded price), and
  under `Latch` answers Unknown with the old file on the medium; a `FileDevice` on `/dev/full` (write ENOSPC; fsync
  EINVAL, measured on this host): after a failed write a read fails; after a failed flush a read fails; a reopened value
  works.
- tools/unafs: `dump.rs` opens `FileDevice::open_read_only` and only reads; its behaviour is unchanged unless a read
  follows a failed write or flush, which it never issues.

The device table for FOR-S3 section 1 (every cited line re-read at ab81964f8; the SD specification's single-block write
busy bound is 250 ms; `SdSectorDevice::flush` fs/unafs.rs:372-375 issues a real flush only for an `ahciroot` AHCI port
and the NVMe, and returns Ok for every other handle at :374):
- Pi, drivers/emmc2.rs `write_block_512` :798-865: W kept (DAT0 wait :857 then CMD13 :861-863 before Ok). F broken:
  the DATA_DONE timeout :843-845, a data-phase error :848-850 and the programming-busy timeout :857-859 return Io while
  the card may still program the block, and the next flush is the no-op Ok (:374). A CMD13 failure after DAT0
  released (:861-863) is an error whose block is already settled: F kept. R kept by the mount device
  (fs/unafs.rs :308, :354-357). False answer today: a slot write that times out then lands is read back as the old root
  after the no-op flush, the crate answers NotLanded, the kernel says "not saved" while the save reaches the card; the
  instance then reuses blocks the landed root references (corruption after reboot).
- rMBP card, drivers/sdhc.rs CMD24 `write_block_512` :2790-2917 and CMD25 :3690-3790: W kept (DAT0 wait, CMD13 error
  mask and CURRENT_STATE tran :2899-2916, :3771-3790). F broken: transfer-complete timeout :2847-2857, data error
  :2860-2867, programming-busy timeout :2873-2884, CMD13 state not tran :2909-2916 (single); :3716-3727, :3730-3740,
  :3746-3755, :3782-3790 (multi): Io while the card may still program; `abort_data_transfer` (:1661-1665: CMD12 and a
  host CMD/DAT reset) does not stop the card's programming; the next flush is the no-op Ok. Same false answer as the Pi.
- rMBP with ahciroot, drivers/ahci.rs `issue_f` :460-560: a timeout marks the port (:543) and stops it (:549); every
  later command is refused at :462, so no flush can answer Ok this boot: F kept. A task-file error :552-557 is a
  completed command: F kept (assumed from ATA semantics, unverified on metal). The read-back mismatch
  (drivers/block.rs :3749-3757) errs with the port up: F kept (the next FLUSH CACHE EXT, ahci.rs :1017 via
  block.rs :3718-3721 and fs/unafs.rs :373, settles it); it breaks only the old E. W rests on the drive honouring FLUSH
  CACHE EXT. False answer today: none from the device; the base kernel turns the crate's Unknown (port marked after a
  slot write) into "save failed" (the VFS Err), which is false when the drive completed the write.
- Orin, arch/aarch64/sdmmc_tegra.rs `write_block_rw` :3752-3811 (reached by `tegra_sd_write_block_512` :3817-3833 and
  drivers/block.rs `tegra_sd_write_through` :2536-2551 under `sdwrite`): W broken: no CMD13 after CMD24, so a
  programming-phase failure (ECC, generic error, WP skip) returns true (:3803-3810) and the write answers Ok while the
  block is not on the card. F broken: the DAT0 busy bound is `DATA_TIMEOUT_MS` = 200 (:499, used at :3806), below the
  250 ms the specification allows, and the WRITE_RDY / DATA_DONE timeouts (:3783-3786, :3793-3796) and a data error
  (:3799-3802) return false while the card may still program; the next flush is the no-op Ok. False answers today:
  "saved" (Landed) for a slot write the card rejected; "not saved" (NotLanded) for a write that took 200-250 ms and
  landed, with the block-reuse risk after it.
- Zenbook NVMe, drivers/nvme.rs `submit` :204-260: a timeout sets `DEAD` (:240-246) and every later command is refused
  (:206-211), so no flush answers Ok this boot: F kept for the boot; the timed-out command is not aborted and can still
  complete before power is lost. The read-back mismatch (drivers/block.rs :4079-4085) errs with the controller up: F
  kept (NVM Flush, nvme.rs :720-727 via block.rs :4107-4109, settles it). False answer today: the base kernel says "save
  failed" for a timed-out slot write that completes (the crate answers Unknown, which is true).
- USB mass storage (the x86 boot stick on the Global handle, drivers/block.rs `write_block` :1413-1431; the Pi's Usb
  handle; any UnaFS volume on a USB disk): no SYNCHRONIZE CACHE anywhere under drivers/ or fs/ (grep, 0 hits; control:
  `storage_write10` at drivers/xhci/mod.rs:12185), and the flush is the no-op Ok (:374): W's durability and F broken for
  a device with a volatile cache (an Ok WRITE(10) may be lost at a cut after the crate answered Landed: "saved" for a
  save that is gone); a WRITE(10) that fails or times out (:1423-1430) may land later (false NotLanded).

## D5 — coverage

What was false. "Every mutation is red" for the suite: N1b (identity truncated to half), N1c (staged blocks not joined
at flip), N2 (the read view's flush result ignored), N6 (a read-back Landed not marking the call landed) were green
before the reviewer's x9 / x9b / x10 / x11.

The change. tests/replace_review3.rs carries x1..x11 adapted (x1 as the latch test, x6 now Unknown, x7 the D3 rule, x8
the three D1 shapes, x9 / x9b / x10 / x11 unchanged in what they assert), the multi-commit census, the snapshot_drop
enumeration, the Result-op autocommit-off arm, and the digest cost bench (`#[ignore]`, run once for the evidence). Then
every mutation is rerun against the new code with a scratch script (patterns ported where the code moved, each port
named): the reviewer's N1, N1b, N1c, N2, N3 (fixed so it compiles), N4, N4b, N4c, N5, N6, N7, N8, N9 and the earlier
passes' 22 (A1-A8, P6-P8, R1, R3-R5, MA, MA2, MB-MF), plus new ones for this arc (D1: an instance resolve
reintroduced is caught by the API gate's FORBIDDEN list; D2: the digest truncated to 8 bytes / to a constant; D3:
snapshot_drop's drain error counted as not landed by the rule; D4: the latch not set on a flush error; D6: each
planted shape). Each must be red; N7 and N9 were the reviewer's control and benign case (green): each is rerun and
reported with its result and, if green, why no test can tell it apart (named as an equivalent mutant, not as red).

## D6 — the API gate and the field routes

What was false. tests/contract_api.rs derived the public API by matching `impl<D: BlockDevice> UnaFS<D> {` at a line
start and `    pub fn ` in four named files: it misses `impl<D: BlockDevice + X>`, `impl<D> ... where`, `pub unsafe fn`,
`pub const fn`, any other file, trait impls, and the public fields `UnaFS::device` and `UnaFS::superblock`, which are
routes to write the medium (or the RAM superblock a block-0 rewrite persists) with no gate at all.

The change.
- Fields private. New public items: `superblock(&self) -> &Superblock` (Accessor), `device(&self) -> &D` (Accessor:
  every `BlockDevice` write takes `&mut`), `into_device(self) -> D where D: Default` (Lifecycle: ends the instance, its
  `Drop` flush runs on the default left behind; used where kernel tests take the image with `mem::take`),
  `device_mut_for_test(&mut self) -> Result<&mut D, FileSystemError>` (Mutate: `write_gate` first, so `MustRemount` on a
  non-Settled instance and `ReadOnly` on a read-only mount, before any I/O; rustdoc: fixtures only, writes through it
  bypass the commit protocol), and `test_device_mut(&mut self) -> &mut D` compiled only under a new non-default
  feature `test-device`, which only the crate's own tests enable (a self dev-dependency, the shape crypto_core already
  uses for its `std` tests); no shipped build compiles it.
- The derivation: the test reads every `.rs` file under `src/` (directory walk at test time), strips comments, string
  and char literals, and parses every `impl` header up to its `{` with `<...>` nesting: an inherent impl whose self type
  is `UnaFS` (any generics, any bounds, any `where`) contributes every item at depth 1 whose visibility is exactly `pub`
  followed by any of `const`, `async`, `unsafe`, `extern "..."` and `fn`; a trait impl for `UnaFS` contributes its fns as
  `Trait::name`. The struct `UnaFS` body is parsed and every field must be private. Free `pub fn`s whose signature names
  `UnaFS` are listed too (`grow`, `encipher` if it does) and classified. A FORBIDDEN list (`doubt`, `resolve`,
  `last_commit`) must be absent; the `test_device_mut` item must sit under `#[cfg(feature = "test-device")]` and the
  feature must not be in `default`.
- The planted shapes (each run once, red, then removed; recorded in the evidence): `impl<D: BlockDevice + Clone>
  UnaFS<D>` with a mutating pub fn; `impl<D> UnaFS<D> where D: BlockDevice`; `pub unsafe fn`; `pub const fn`; a pub fn in
  an `impl` in another file (src/query.rs); a `pub` field; and a control: a `pub(crate) fn` (must stay green).
- Kernel: the fields were used in kernel source (`fs.superblock.X` in fs/unafs.rs, fs/rootdisk.rs, fs/unafsgrow.rs,
  fs/bootdisk.rs, install/ahciroot.rs, install/unafsmirror.rs, keyring.rs, tests.rs; `fs.device` in keyring.rs,
  tests.rs, fs/unafsgrow.rs and the K8b fixture in fs/unafs.rs). The smallest edit: `.superblock.` -> `.superblock().`,
  `core::mem::take(&mut fs.device)` -> `fs.into_device()`, `fs.device.as_bytes()` / `.map.len()` -> `fs.device()...`,
  `fs.device.resize_blocks(n)` and the K8b raw `read_block(&mut fs.device ...)` -> `device_mut_for_test()`, and
  `m.device = MemDevice::new()` -> `drop(m.into_device())`; every changed line is listed in the evidence and the commit
  body. No kernel behaviour changes (the fixtures run on Settled instances, where the gated accessor answers Ok). The
  other host crates that read the fields (tools/unafs, tools/unafs_bench, handlers/geode tests, handlers/vaire) get the
  same mechanical edit.
- Why the route cannot reopen: the gate parses every impl of `UnaFS` in every source file and the struct's fields; a new
  mutating entry point must be classified and is then called on Poisoned and Unknown instances and must refuse before
  any I/O.

## D7 — stale docs

- blueprint/storage.md :102 (section 5 row) still says the kernel reads errors through `UnaFS::last_commit`: rewritten to
  name the answers (`Replaced`, `commit_answer` / `stage_answer` / `flip_answer`) and FOR-S3; BP-storage-29 gets a
  CHANGED by UNAFSCONTRACT3 clause (D1-D6, the weakest contract, the API) in the same commit as the code.
- FOR-S3 section 5's "until S3 lands the kernel never discards a non-Settled instance" is false: write_root
  (fs/unafs.rs :3801-3806), the truncate shrink (fs/vfs.rs :1937), set_attrs (fs/vfs.rs :2088-2091), the ACL persist
  (fs/unafs.rs :1136-1143) and restore_version (fs/unafs.rs :3910) call `request_mount_discard` on any Err; unlink
  (fs/vfs.rs :1943-1957), rename (:1968-1990), create / mkdir (:1852-1892), remove_dir (:2014-2032), remove_attr
  (:2035-2044), set_attr (:2049-2059), create_files_batch (:2102-2130) and splitwrite's `Stage::Whole(Err)`
  (fs/unafs.rs :4234) and `Flip::Err` (:4288) do not; and a commit landed by read-back whose reload failed answers Ok
  with the instance Poisoned, which no path discards (liveness: every later change answers MustRemount until a
  remount).
- FOR-S3 is rewritten whole: section 1 the weakest contract and the device table above; the answers and the D1 rule;
  every mutating VFS path with what it must read (write, truncate, unlink, rename, create, mkdir, remove_dir,
  remove_attr, set_attr, set_attrs, ACL rows, create_files_batch, restore_version, the split driver), the multi-commit
  ops with their rules, and the reviewer's work list in order (verb's answer final; the fence on slot_writes_issued and
  Settled; discard in the same hold on every mutating path, with a resolve only of an answer's own doubt; split
  MustRemount / I/O from NoSuchPath in vfs; the SD / card / tegra CMD24 timeout paths: wait DAT0 and CMD13 or latch
  failed, CMD13 on tegra, busy bound at least 250 ms; Unknown = "may or may not be saved"; USB flush (SYNCHRONIZE
  CACHE); FileDevice latch (done here); the stronger digest (done here)).

## Gates of this arc

- Before: `cargo test -p unafs --no-fail-fast` (debug, to its end) and `cargo test -p unafs-cli --no-fail-fast`.
- After: the same, the release enumerations with `--nocapture` (runs per answer, each judged against the medium after a
  cut), the mutation runs, then `cd unaos && CARGO_BUILD_JOBS=4 ./arroyo check` whole on the committed tip with a clean
  tree.
- LEDGER: SR10246's row corrected in place where it overclaims ("never a wrong certainty", the E clause, the Result-op
  rule), a new row SR10250 where `ledger-check.sh` reads it (probed with a bogus status word, then restored).
- Evidence appended under docs/dev/evidence/wave36-local/unafsreplace/ (contract3-*.txt / .md, this design copied).
- Words: no "proven", "verified", "confirmed", no bare "atomic", "safe", "by construction"; each added statement on its
  own line.

## ROUND 2 — corrections after `MEASURE: FAIL` (round 1). Each item below SUPERSEDES the sentence it names above.

R2.1 (finding 1, split-path drop and chunk flips). Superseded: D1's "so its doubt is never carried". On the split path
a version drop is a staged commit of its own (fs.rs :2706-2711: `again = { drop: true }`, the replace answers
`RunAgain`, `write_data` answers Ok with `take_again().drop`), and its `flip_answer` (or the `commit_answer` after a
failed `write_staged`) carries the DROP's doubt; a HELDCAP chunk's flip carries only that chunk (a prefix). The rule, as
it can be said: a commit call's answer (and its doubt) is the fate of exactly what that call landed — after `RunAgain` /
`take_again()` with `drop`, the stage carries only a version drop and its answer, doubt included, says nothing about the
op, which has not run: the op's answer is NotLanded ("not saved", the old file untouched) whatever the drop's fate, and
the instance's standing decides whether it may be used again; after a chunk, the flip answers for that chunk's prefix.
The driver already holds the type-level fact (the verb's `RunAgain`, `OpAgain::drop` / `OpAgain::chunk()`), so no new
type is added; stated on `StagedCommit`, `flip_answer`, `stage_answer`, `OpAgain`, `Replaced::RunAgain` and in FOR-S3
section 4. Test: x8 gets a fourth shape, (d) the split path on a full versioned volume with the drop's flip slot write
ErrBefore and the read-back failing: `split_drive` (the kernel driver's model) answers NotLanded, the medium holds the
old file, standing Unknown.

R2.2 (finding 3). Superseded: D1's "A caller that needs a resolvable answer runs the op with autocommit off and lands it
through commit_answer". It holds only for the ops whose one commit is `maybe_commit` (they stage and return with
autocommit off) and only with the hold off and nothing staged before (then `nospace_room`'s `own` is false: no drop):
create_inode, write_data (no chunking with the hold off), truncate_data, mkdir, create_file, create_files_batch,
set_attribute, unlink, rmdir, rename, remove_attribute, set_times, restore_version, name_index_build_step,
name_index_mark, name_index_drop, reclaim_enqueue. It does NOT hold for the ops that call `commit()` themselves
whatever autocommit says: snapshot_create (fs.rs :4244), snapshot_drop_enqueue (:4420), snapshot_drop, reclaim_drain
(:4481), sync_metadata (:2039), reindex_names (nameindex.rs :306), fsck(true) / recover (fsck.rs :219, :251), grow
(refuses autocommit off). The docs say exactly this list. The harness arm runs only the six ops of replace_cache's
result_ops (all in the first list).

R2.3 (finding 5). The multi-commit rules get the first-commit-in-doubt arm: `grow`, `fsck(true)`, `recover`: `Err` with
`commits` moved = a commit of theirs landed (a new mount and the op again finish it); `Err`, `commits` unmoved, standing
Unknown, cause not `MustRemount` = their first commit is in doubt ("may or may not"); any other `Err` = none landed.
`set_key_slot` / `replace_key_slot` are not commits: `Ok` = block 0 written and flushed; `Err` = block 0 may hold the
old or the new slot (and, if the write errored after reaching the medium torn, see R2.5). `mount` commits too (the
reclaim drain, fs.rs :1107-1109): a mount that answers Err may have landed the drain commit (the queue emptied); it is
listed in the census as a Lifecycle with that note.

R2.4 (finding 6b). Superseded W: "W — a write that returned Ok is what later reads of that block return until it is
written again; it is durable (survives a power cut) only after a flush that returned Ok (F)." The AHCI and USB rows
then read: AHCI durability rests on F through FLUSH CACHE EXT; USB breaks F (the flush is Ok with nothing drained).

R2.5 (finding 6a, mountability). The three clauses are what every ANSWER needs. They are not what crash consistency
(the volume mounts to the old tree or the new) needs: that rests on the root flip being ONE 512 B sector write that
lands whole or not at all (the kernel adapter's `write_sector`; the default `write_sector_in_block`, storage.rs
:173-190, used by `MemDevice` and `FileDevice`, rewrites the whole 4 KiB root block, so on a host device a torn or
garbled failed slot write can damage the active slot too). This is stated as a separate assumption (S: a sector write
lands whole or not), and the sentences that claim crash consistency get it as their condition: replace_data rustdoc
(fs.rs :2825-2827), unafs-records.md (~:548-549: a failed slot write leaves the old tree (N2) or is Unknown, never "the
new one" by itself), BP-storage-29's opening, set_key_slot (fs.rs :1621-1622) and replace_key_slot (:1652), the grow
comment (:5540-5541), the commit_body barrier comment (:1688-1698: "decorative" and "synchronous-to-medium" replaced by
what the table shows), read_gate's caveat (:1384-1385: clause F only). The kernel comment fs/unafs.rs :361-371 says the
same false thing; it is a kernel file outside this arc's edit scope, so FOR-S3 names it for S3.

R2.6 (finding 6c). Superseded: "until the device is reopened ... so it keeps F". The latch is per FILE for the rest of
the process: a registry of failed files keyed by (st_dev, st_ino) on unix (canonical path elsewhere); a later
`FileDevice::open` / `open_read_only` of a failed file in the same process answers every call with the latch error. A
new process that opens a file after a write error is outside the contract (Linux reports a writeback error only to a
descriptor open when it happened, errseq, and may serve clean cached pages that never reached the disk); stated on
`FileDevice` and in FOR-S3, not claimed.

R2.7 (finding 7). Superseded: the scope sentence about tools/unafs. `FileSystem = UnaFS<FileDevice>` (lib.rs :91) is
mounted read-write by tools/unafs (src/main.rs :23, :101, :517, :737, :870), handlers/mica (src/main.rs :75, :96) and
handlers/vaire (src/lib.rs :355, src/usync.rs :326, :330). The change for all of them: after a write or flush error on
an image file, every later call on that file in the process answers an error (before, later calls could succeed and a
later flush could answer Ok with the data lost). Their own tests run in the after-gate (tools/unafs's `unafs-cli`; the
root workspace host suites in `./arroyo check`).

R2.8 (finding 8). Superseded D2's "No other qualifier". The claim: "under the device contract, and with nothing writing
the volume outside this crate's commits, a resolve answers Landed only for the commit's own tree; a false late Landed
would need a SHA-256 collision". Blocks reachable from the active root and outside the identity are old-tree blocks,
kept unchanged by copy-on-write (K8a: a commit never writes a block the committed root reaches); a raw writer would
break that, which is why D6 removes every shipped raw write route (R2.9).

R2.9 (finding 9). Superseded D6's `device_mut_for_test`: there is NO shipped mutable device route. Public:
`superblock()`, `device()` (both `&`), `into_device(self) -> D where D: Default`, `read_block_raw(&mut self, block,
buf) -> Result<(), FileSystemError>` (class Read: `read_gate` first, then one device read; for the K8b fixture's raw
look at a snapshot's blocks), and `test_device_mut()` only under the non-default feature `test-device` (the crate's own
tests). Kernel fixtures: keyring.rs and fs/unafsgrow.rs resize the image between `into_device` and a remount
(keyring.rs reordered so the key slot is set after the remount, on the grown device, before the grow); fs/unafs.rs K8b
uses `read_block_raw`; tests.rs uses `device()` and `drop(m.into_device())`. Every changed kernel line is listed. The
API gate parser: lifetimes vs char literals, raw strings, nested block comments, path-qualified self types (last
segment), every `type X = UnaFS<...>` alias found in src/ counted as the type, trait impls; `macro_rules!` bodies are
scanned and must not name `UnaFS` (asserted; today one macro, codec.rs :464, does not). Planted shapes add: an impl
through the `FileSystem` alias, an impl with a path-qualified self type, an impl with a lifetime parameter; the control
`pub(crate) fn` must stay green.

R2.10 (finding 10). Citations corrected: sdhc CMD24 is `write_block_512` from sdhc.rs :2746 (the failure paths
:2847-2857, :2860-2867, :2873-2884, :2909-2916); CMD25 from :3596 (failure paths :3716-3727, :3730-3740, :3746-3755,
:3782-3790); AHCI's FLUSH CACHE EXT is issued by `flush_at` (ahci.rs :1017, the fn) through `issue_f`. The tegra busy
bound in the S3 work list becomes "at least 500 ms" (the SD specification's write busy bound is 250 ms for SDSC/SDHC and
500 ms for SDXC; emmc2 and sdhc already use 500, emmc2.rs :106, sdhc.rs :279), not 250.

R2.11 (finding 11). FOR-S3's path list adds the shell verbs `snap create` (shell.rs :7730) and `snap drop`
(shell.rs :7744, which reports every Err as a failure: false after a drain-commit failure, x7; S3 reads it by the
snapshot_drop counter rule).

## ROUND 3 — corrections after `MEASURE: FAIL` (round 2). Each item SUPERSEDES the sentence it names.

R3.1 (chunked write_data). Superseded in R2.1: "the op's answer is NotLanded ('not saved', the old file untouched)
whatever the drop's fate". Now: after `RunAgain` (replace_data / replace_fresh, which never chunk) the op has not run:
NotLanded, the old file untouched, whatever the drop's fate. After `take_again()` with `drop` and `chunk = Some(c)` (a
chunked split `write_data`, fs.rs :2621-2647), the earlier chunks have landed: the write as a whole is NotLanded and the
file holds its old contents plus the prefix `c.done` bytes already landed, whatever the drop's fate. Stated on
`OpAgain`, `write_data` and in FOR-S3 section 4; x8(d) covers the replace shape.

R3.2. Added to R2.2's second list (they commit whatever autocommit says): the doc(hidden) seams
`grow_interrupted_before_superblock` (fs.rs :5574) and `migrate_interrupted_before_superblock` (fs.rs :5593). The docs
carry both lists in full.

R3.3 (S). Superseded R2.5's S: "S — each 512 B sector a device write covers lands whole (the old bytes or the new) or
not at all". The root flip is one sector; a block-0 rewrite (set_key_slot, replace_key_slot, grow, the migration) is
eight, sector 0 rewritten byte-identical. Every crash-consistency sentence gets "under the device contract and S" (or
is rewritten to the answers): the R2.5 list plus replace_fresh's rustdoc (fs.rs :2965-2967), fs.rs :210-211, :1500-1501,
:3499, :4362-4364, :4449-4450, :5447, :5464-5466. The default `write_sector_in_block` rewrites the whole root block, so
on a host device S of the root sector is S of that block's eight sectors.

R3.4 (latch). Superseded R2.6's "a later open ... answers": EVERY call of EVERY `FileDevice` value checks the process
registry first (a value opened before another value's failure is refused from its next call), and a failure records
the file there. Key: (st_dev, st_ino) on unix, the canonical path elsewhere. Stated inexactness: a file created later in
the same process that reuses a failed file's (st_dev, st_ino) is refused too (a spurious refusal, never a false
answer). A new process is outside the contract (R2.6 unchanged).

R3.5 (mount). Added to R2.3: `mount` can answer Ok with the instance Poisoned (the drain commit landed by read-back and
the reload failed, fs.rs :4298-4334 then :1107-1111); FOR-S3 says to read `standing()` after every mount and discard a
non-Settled one.

R3.6. `Replaced::Unknown`'s rustdoc (fs.rs :832-834: "(or UnaFS::resolve)", "never a wrong certainty") is rewritten
under D1/D2 like the rest.

R3.7 (round-3 nit, the measurer's PASS note). `write_data`'s own drop with `chunk = None` (a split write that is not
chunked, or a drop before its first chunk landed, fs.rs :2645): the op has not run and the file is untouched, whatever
the drop's fate. Said in so many words on `OpAgain` and in FOR-S3 section 4.

## MEASURE: PASS (round 3, after two FAIL rounds). Measurer: one independent read-only agent; no remaining findings;
"Sentences stronger than the code: none found."
