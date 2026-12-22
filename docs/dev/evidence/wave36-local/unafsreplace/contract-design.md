# UNAFSCONTRACT (LEDGER SR10245) — design

Branch exec-unafsreplace at 5ff1c6ca3. Line numbers below are read at 5ff1c6ca3 (`unaos/libs/fs/unafs/src/fs.rs`
unless named). Answers the S2 review (scratch/fold/NOTES.txt "S2 REVIEW", D1, D3, D4, D5).

## 0. The one place

- The UnaFS crate, `unaos/libs/fs/unafs`: `src/fs.rs` (the transaction core, the two verbs), `src/root.rs` (read
  only: `read_active` :216, `RootRecord` :118, `PartialEq`), `tests/replace_logic.rs` (extended) and a second file
  `tests/replace_review.rs` (the reviewer's tests, adapted).
- Docs in the same commit as the behaviour: rustdoc; `docs/dev/OS/09_FILESYSTEM/unafs-records.md` (the replace
  section, the list of ops that unwind); `docs/dev/blueprint/storage.md` BP-storage-24, -25, -29; LEDGER SR10243 (in
  place) and SR10245 (new); evidence under `docs/dev/evidence/wave36-local/unafsreplace/`, and `FOR-S3.md` there.
- No kernel file. No on-disk change: no record, field, flag or stamp. Nothing below writes anything new to the medium;
  `Doubt::resolve` READS one block (the root block, through the existing `root::read_active`).
- Not duplicated: the root-slot choice stays `root::read_active` (the one rule a mount uses); the reload stays
  `load_committed` :811; the write refusal stays the ONE check `write_gate` :1033 (extended, not copied); the commit's
  single slot writer stays `commit_flip` :1415 (the only caller of `root::write_slot`, measured by grep: fs.rs:1417).

## 1. Today (measured)

- The commit point is ONE 512 B `write_slot` into the inactive slot in `commit_flip` :1417, then `flush` :1421; the RAM
  bookkeeping :1424-1434 runs only after both returned Ok. Every error path out of `commit_flip` reaches `txn_unwind`
  :3646: `commit_inner` :1256-1261 (from `commit` :1139, `migrate_maps` :1165/:1171, the test seam
  `migrate_interrupted_before_superblock` :4874) and `flip` :1494-1499.
- `txn_unwind` reloads root, imap and refmap with `load_committed` (which calls `read_active`, :817). When that fails it
  calls `refmap.poison()` :1664 and warns. What a poisoned instance does today: `RefMap::allocate` returns `None` while
  `poisoned` (refmap.rs:430), so every allocating op answers `NoSpace` (a misleading word); nothing else refuses —
  `write_gate` does not look at it, and a commit with nothing dirty would still flip a root; the flag is not queryable;
  and the next successful `txn_unwind` replaces the refmap (`carrying` copies only `short`, refmap.rs:506) and so
  silently clears it. There is no "until remount".
- The S2 contract (rustdoc :2304-2306) tells a caller: `Ok` = landed; `Err` = not landed unless `root_generation()`
  moved. The reviewer's case (`review_generation_not_enough`): the slot write lands and answers an error (ErrAfter),
  `commit_inner`'s unwind reload hits a read error, the refmap is poisoned, `self.root` was never updated (the
  bookkeeping did not run) so `root_generation()` has not moved, the device is up, and the medium holds the NEW file.
- `txn_guard` :1573-1581 unwinds a failed op when it moved the epoch and left something staged, or grew the inode map: inside a caller's open
  transaction (autocommit off) that discards everything the caller staged before the call; a refusal that staged
  nothing discards nothing. The caller is not told which.
- Split op with a version drop: `nospace_room` :2194-2198 returns `Ok(())` with `again = Some(drop)` and nothing of the
  replace staged; the verbs then answer `Ok(())` / `Ok(0)` (`replace_fresh_staged` :2401's `id = 0`).
- D4: `version_keep` (versions.rs:419) calls `mark_rocompat` :1041, which ORs `ROOT_FLAG_VERSIONS` into `self.rocompat`;
  `txn_unwind` restores root, imap, refmap but not `rocompat`, so the bit stays in RAM and the next commit writes it
  (`commit_stage` :1408) — also from `write_data` / `truncate_data` (their version path).
- D5: `replace_fresh` :2382-2388 publishes `Replaced:<name>` on `inode:<new>` whenever `txn_guard` returned Ok, so also
  when the change is only staged; the old id is not named. `unlink` :3077-3086 publishes `Unlinked` after its
  `maybe_commit`, so also when staged.

## 2. The types (new, `src/fs.rs`, re-exported where `FlipOutcome` is)

```rust
/// The two roots of a commit whose root-slot write was issued and failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Doubt { old: RootRecord, new: RootRecord }   // accessors: old(), new()
impl Doubt {
    /// Re-read the root slots (`root::read_active`) through `device`: the active record equal to `new` = Landed,
    /// equal to `old` = NotLanded, anything else (no valid slot, another record, a read error) = Unknown(self).
    pub fn resolve<B: BlockDevice>(&self, device: &mut B) -> Landing;
}

/// Where a commit attempt left the medium.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Landing { Landed, NotLanded, Unknown(Doubt) }

/// What this instance knows of the medium.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing { Settled, Poisoned, Unknown }

/// What `replace_data` / `replace_fresh` answer. `#[must_use]`, not a `Result`: no `?`, no `unwrap`; the caller
/// matches, and the value of a success is reachable only through `Landed` or `Staged`.
#[must_use]
#[derive(Debug)]
pub enum Replaced<T> {
    Landed(T),
    Staged(T),
    RunAgain,
    NotLanded { cause: FileSystemError, unwound: bool },
    Unknown { cause: FileSystemError, doubt: Doubt },
}
```
`FileSystemError` gains ONE variant, `MustRemount` (the distinct refusal; no on-disk meaning). Kernel matches on
`FileSystemError` were read: every one has a `_` arm (geodew.rs:54, vfs.rs:2029, landing.rs:329), so it compiles; the
kernel then sees `MustRemount` where a poisoned mount said `NoSpace` (FOR-S3 says so).

New instance state (RAM only): `standing: Standing` (Settled at format and mount), `doubt: Option<Doubt>` (kept while
Unknown), `armed: Option<Doubt>` (set by `commit_flip` just before its slot write, cleared after its flush), `last:
Landing` (the fate of the last `commit` / `stage` / `flip` call).

New public queries: `standing()`, `doubt()`, `last_commit()`, `resolve(&mut self) -> Option<Landing>` (`None` = no slot
write in doubt; else `doubt.resolve(&mut self.device)`; it never changes `standing`).

## 3. Every state and transition

Standing:
- Settled -> Settled: every landed commit; every unwind whose reload worked and whose armed slot write (if any) read
  back as the new or the old record.
- Settled -> Poisoned: an unwind whose reload (`load_committed`) failed, with no slot write in doubt or with the doubt
  answered by the root read (Landed or NotLanded) and the reload after it failing. RAM is not the medium.
- Settled -> Unknown: an unwind with a slot write armed whose root read (`Doubt::resolve`) answered Unknown (the read
  failed, or the active record is neither the old nor the new). `doubt` keeps it.
- Poisoned / Unknown -> (nothing): no transition out on this instance (both poison the refmap on entry). `txn_unwind` on a non-Settled instance skips the
  reload (so a later read that works cannot silently un-poison it, as it does today) and does only its bookkeeping;
  the refmap stays poisoned (the second wall: no allocation even on a path that skips the gate). Only a new mount (a new
  instance) is Settled again. `resolve()` answers; it does not unlock.
- The refusal: `write_gate` checks `standing` FIRST: not Settled = `Err(MustRemount)`. `write_gate` already guards
  `txn_guard` (every public mutation, :1574), `commit` :1134, `stage` :1443, `set_key_slot` :1215, `replace_key_slot`
  :1239, `fsck(true)` (fsck.rs:131) and the mount's drain :800. `flip` gains the same check at entry (it writes a root
  slot and today has no gate), and so does the `#[doc(hidden)]` test seam `migrate_interrupted_before_superblock`
  :4865-4875 (it reaches `commit_inner` -> `commit_flip` with no gate today). With those two, every caller of
  `commit_flip` is behind `write_gate` (callers: `commit_inner` from `commit`, `migrate_maps` (inside `commit`), the
  seam; and `flip`). So a non-Settled instance can never issue another root-slot write.

Landing of one commit attempt (`last`):
- `commit()` / `stage()` / `flip()` set `last = NotLanded` at entry (a refused or failed attempt that issued no slot
  write is NotLanded — true: the inactive slot was not written, the active one never is).
- `commit_flip`: `armed = Some(Doubt{old: self.root, new})` before `write_slot`; after `flush` Ok: `armed = None`,
  `last = Landed`, bookkeeping. An error returns with `armed` still set.
- `txn_unwind` (Settled only) takes `armed`: `Some(d)` -> `fate = d.resolve(&mut self.device)`; `standing` and `doubt`
  move on `fate` itself (before and independent of `note_landing`), then `note_landing(fate)`: Landed (the read-back
  is the new record), NotLanded (the old record), Unknown (-> standing Unknown, `doubt = Some(d)`, `refmap.poison()`,
  no reload). Then,
  unless Unknown, the reload as today; its failure -> Poisoned (`last` keeps what the root read said).
- `flip` returning `Landed` without a write (a commit since carried it) or `Restage` / `Lost` leaves `last = NotLanded`
  for THAT call (it issued no slot write; Landed-without-write is visible in its own `FlipOutcome`).
- `last` never goes DOWN within one `commit()` call: once a commit_flip of that call landed (`last = Landed`), a later
  attempt in the same call (only `migrate_maps`: its first `commit_inner` :1165 lands everything staged, the superblock
  rewrite :1168 and the second `commit_inner` :1171 follow) cannot set it back to NotLanded or Unknown — the staged
  changes rode the first commit. The second attempt's own doubt still moves `standing` (Unknown / Poisoned), so the
  instance refuses; only the answer about the staged changes stays Landed. Implemented in one setter `note_landing`
  (`if self.last != Landed { self.last = fate }`), the only writer of `last` besides the entry resets.

The verbs (`replace_data -> Replaced<()>`, `replace_fresh -> Replaced<u64>`), one shared wrapper `replace_txn`:
- Inside: `unwinds0 = self.unwinds`; an `Own<T>` record is captured by the op closure: `made: Option<T>` (set when
  `replace_*_once` returned), `commit: Option<Landing>` (set only when the op ran its OWN commit, i.e. autocommit on:
  `own_commit` = `commit()` then `commit = Some(self.last)`; autocommit off: `None`, nothing committed). `nospace_room`
  resets both on each attempt.
- Mapping after `txn_guard` returns:
  - `Ok`, `self.again` is a drop -> `RunAgain` (split op only; nothing of the replace is staged; the drop is).
  - `Ok`, `commit = Some(Landed)` -> `Landed(made)`.
  - `Ok`, `commit = None` -> `Staged(made)` (autocommit off: the caller's open transaction or a split op).
  - `Err(cause)`, `commit = Some(Landed)` -> `Landed(made)` (the slot write answered an error and the root slots read
    back the new record: the medium holds the new tree and the instance reloaded it).
  - `Err(cause)`, `commit = Some(Unknown(d))` -> `Unknown { cause, doubt: d }`.
  - `Err(cause)` otherwise (no own commit attempted, or its fate NotLanded) -> `NotLanded { cause, unwound: self.unwinds
    != unwinds0 }`.
  - The `Ok` arm with `made = None` and no drop cannot occur (every `Ok` path through the closure sets `made`, the
    drop path sets `again`); it answers `NotLanded { CorruptVolume("replace: no answer"), unwound }` and carries a
    `debug_assert!`, never a success.
- `nospace_room` loops only while `standing == Settled` (an Unknown/Poisoned instance never drops a version).

## 4. Why a caller cannot be told something false

- `Landed` is produced only from `last == Landed`, and `last == Landed` is set only (a) after `write_slot` AND `flush`
  returned Ok, or (b) by `Doubt::resolve` reading the active root record byte-equal (`RootRecord: PartialEq`, eight fields: generation, both maps' blocks and leaf counts, next inode, free count, flags; the checksum is checked by
  `from_sector` before a record is returned at all) to the record this commit wrote. Under the device
  contract the crate already rests on (fs.rs :1273-1280: every write synchronous to medium; a read answers what the
  medium holds) both mean the medium's active root is the new tree.
- `NotLanded` is produced only when (a) no slot write of the replace's own commit was issued (the inactive slot was
  not written; the active slot is never written, so the medium's committed root is the one before), or (b) the
  read-back after a failed slot write is the OLD record (the new record is not in the slot that wins).
- Everything else after an issued slot write is `Unknown`: a failed root read, a dead device, or a record that is
  neither. A failed RELOAD after a known root read keeps the known answer and only poisons the instance.
- The reviewer's case: ErrAfter on the slot write -> armed doubt -> `Doubt::resolve`'s read fails -> `last =
  Unknown(d)`, standing Unknown -> `Replaced::Unknown`. It can no longer be NotLanded, and `resolve()` (or
  `Doubt::resolve` on a fresh device) answers Landed once the medium reads.
- `Staged` cannot be read as landed: it is a different variant, used exactly when the op ran no commit.
- `RunAgain` carries no id and no value.
- `unwound` comes from the instance's own unwind counter, not from a guess: true = this instance's open transaction
  (everything staged before the call, by anyone) was discarded back to the committed root.
- Resolve's limit, stated: `Doubt::resolve` compares records; it is exact only while no OTHER commit has landed on the
  volume since the doubt (a different commit can write a record equal in every field). The doubting instance cannot
  commit (gate); a new mount must resolve before its first commit. FOR-S3 carries the rule.
- The verb's answer is about the replace only. After `NotLanded` the instance may still be Poisoned (a failed reload)
  or Unknown (a version-drop commit's slot write in doubt in `nospace_room`, which never contains the replace):
  `standing()` says whether it may go on, and every mutation on it answers `MustRemount`.

## 5. D4, D5, D3

- D4 at the cause: `txn_unwind` ends with `self.rocompat = self.root.rocompat()` — the ROCOMPAT word of the root this
  instance holds as committed, which is the word at transaction start (or the new root's after a Landed read-back,
  which carries the bit if that commit did). Shared by every unwinding op (write_data, truncate_data, replace_data).
- D5 decided: `replace_fresh` publishes (std builds only) when the answer is `Landed`, and only then: first
  `Unlinked:<name>` on `inode:<old id>` when a name was replaced (the old id goes away, as `unlink` says it), then
  `Replaced:<name>` on `inode:<new id>`. `Staged` publishes nothing: the crate cannot see the flip that lands it; the
  driver that lands it is the one that can say it (the kernel is no_std and has no bus here). This deliberately
  differs from `unlink`, which publishes after its `maybe_commit` also when staged; `unlink` is left as it is (listed).
- D3: rustdoc on both verbs, the records doc, BP-storage-24/-25/-29 and the LEDGER row state: `Landed`/`Staged`/
  `RunAgain`/`NotLanded{unwound}`/`Unknown`; that a failed replace inside a caller's open transaction discards that
  whole transaction when it had staged anything (`unwound = true`); that a `keep_version` version larger than the
  versions bound (10 % of the volume) is dropped at once, and the bound drops the OLDEST versions anywhere first, so a
  save can drop other files' oldest versions (and, past `nospace_room`, on a full volume); that `replace_fresh` needs
  room for one block more than the contents at the threshold (its new inode block; measured by the threshold test),
  spends the metadata reserve for large attributes (they are metadata, `alloc_block`), gives the file a new creation
  time, invalidates the old id (`NotFound`) and carries only the attributes passed.

## 6. Tests (held by execution)

- `tests/replace_logic.rs`: the fault device gains read faults (fail read j, device up), records slot writes and
  whether a fault hit at or after one. Every run asserts: `Landed` => the remount shows new; `NotLanded` => old;
  `Unknown` only when a fault hit at or after a root-slot write, and then `resolve()` with the device revived answers the
  remount's side (and with the device still stopped answers Unknown); after Unknown/Poisoned a mutation answers
  `MustRemount` and writes nothing; `Staged`/`RunAgain` never final from autocommit or the driver. The split driver
  (the kernel's `splitwrite::run` shape) maps flip/commit errors through `last_commit()`. The enumeration: every write k
  x 5 modes x 48 cases; every read j of the clean run failing; every write k in ErrBefore/ErrAfter followed by every
  read after it failing (the unwind's reads). Counts per answer printed and recorded.
- `tests/replace_review.rs`: the reviewer's 18 `review_*` tests and the unlink I/O fingerprint, adapted:
  `review_generation_not_enough` asserts Unknown (never NotLanded) and that `resolve()` answers Landed with the new
  file on the remount; `review_caller_open_transaction` asserts Staged, then `NotLanded{unwound: true}` with the
  caller's file gone; `review_split_drop_returns_ok_without_replacing` asserts `RunAgain` for both verbs;
  the rocompat tests assert no leak (replace and write_data); the two-fault enumeration asserts the answer-remount rule.
  The fingerprint: a stable FNV-1a over unlink's write sequence, pinned to the value measured at d63dae472 (before
  the S2 refactor) and at the tip.
- New: the poisoned unwind refuses (`MustRemount`, `standing() == Poisoned`) and stays refusing after a later good read;
  a version larger than the bound is dropped at once and drops another file's version first.
- Mutations (each run, red recorded, restored): M5 report NotLanded when the root read failed; M6 report Landed
  before the slot write is issued; M7 leave the instance writable after a poisoned unwind (`write_gate` ignores
  `standing`); M8 skip restoring the ROCOMPAT word.

## 7. Left as it is (listed, not changed)

- The other mutating verbs keep their signatures (`Result<_, FileSystemError>`). They share the core for free: a
  non-Settled instance refuses them (`MustRemount`), `standing()` / `doubt()` / `resolve()` / `last_commit()` are
  queryable after any of them, the ROCOMPAT restore applies to them. NOT given to them: a per-op three-way answer.
  For them `Err` with `standing() == Settled` still means "the instance reloaded what the medium holds", and a moved
  `root_generation()` can be a version-drop commit, not the op (write_data, truncate_data, restore_version).
- `unlink`'s event on a staged op (D5).
- Reads on a Poisoned/Unknown instance are not refused: they answer from RAM, which may be the transaction in doubt.
  FOR-S3: drop such an instance and remount before any read.

## 8. Measure round 1 (FAIL) and the fixes

- HIGH: `migrate_maps`' second commit could set `last` back to NotLanded after the first landed the replace -> `last`
  is monotone within a `commit()` call (section 3, `note_landing`); test: a v6 volume's first commit is a replace whose
  second migration slot write fails, the answer Landed.
- MEDIUM: the test seam `migrate_interrupted_before_superblock` reached `commit_flip` ungated -> gated.
- LOW: Unknown now poisons the refmap; RootRecord equality prose; `txn_guard`'s `grew` clause; the :4874 citation.
- Round 2: MEASURE: PASS, three nits folded: the 'nine' word; standing/doubt move on the root read's own fate before
  `note_landing`; the test seam resets `last` at entry like `commit()`.
