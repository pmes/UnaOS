# UNAFSPERMIT (SR10262) — DESIGN, to be measured before any code

Round 1 below is kept as written; facts it got wrong are marked [R2] and corrected in the ROUND 2 section at the end.
Round 1 MEASURE: FAIL (independent measure at 64e44bd3b).

Status: design only. No code until an independent read-only measure passes (LAWS: MEASURE). Base: exec-unafsreplace
at the UNAFSCONTRACT5 tip. Rulings: R138, R139, R141 (docs/dev/RULINGS.md at 71a6c63b5), R143 (a tree is tested once).
Cloud material read by ref, nothing fetched: `origin/exec-rmbp-amberusage` (ba1bd9326) —
`docs/dev/evidence/wave36-seat/amberusage/finding-unattended-drop.md`, `design.md` (STOP S1), and
`unaos/libs/fs/usage_core/src/{fit.rs, fullsave.rs, unafs_walk.rs, model.rs}`.

## ALIGN (what the code does today, read at this branch)

P1. `nospace_room` (src/fs.rs:3222) wraps `write_data_staged` (:3157), `truncate_data` (:3330), `replace_data_staged`
    (:3482) and `replace_fresh` (:3585). [R2: :3330 is `truncate_data_staged`, :3585 is `replace_fresh_staged`.] On `NoSpace`, with `self.versioning && own`, it unwinds, calls
    `version_drop_oldest` (versions.rs:486, the oldest version ANYWHERE, lowest `seq`), commits that drop
    (autocommit) or stages it with `take_again` (split), and runs the op again, up to `RING_MAX` (8) times. Nothing
    reads who the writer is. This is the cloud's finding (probe1: an appending fill removed another file's version).
P2. `versions_bound` (versions.rs:444) runs after every kept version (fs.rs:3137 write, :3386 truncate/replace,
    :3525 replace_fresh, versions.rs:368 restore) [R2: :3386 is `truncate_data_once` (truncate only); :3525 is
    `replace_data_once`; `replace_fresh` has no bound call]: while the rings keep more than `version_bound_blocks()` (10 %),
    it drops the oldest version anywhere. Also unasked.
P3. `version_keep` (versions.rs:423) drops the SAME file's oldest entry when its ring passes `RING_MAX` (:429-433).
    [R2: not the only other removal site; see ROUND 2, R2-2.]
P4. Snapshots are never dropped to make room (no `snapshot_drop` on any room path); only an explicit
    `snapshot_drop` / `snapshot_drop_enqueue` removes one.
P5. The kernel arms versioning on every bound mount (`versions_armed`, crates/kernel/src/fs/unafs.rs:3866), so every
    kernel writer (diskfull::write_root, VFS write/truncate, the stores) has P1 and P2 today.
P6. `snapshot_blocks(imap_block, imap_leaves)` is `pub(crate)` (fs.rs:4658); fsck and the drop use it.
P7. UNAFSCONTRACT5 counts every landed ring removal in `CommitStats::versions_dropped` (P1, P2 and P3 sites) and
    hands a drop commit's doubt back as `DropInDoubt` / `DropVolumeAtRisk`.
P8. The cloud's `UNAFS_COSTS` (unafs_walk.rs:26) has `write_margin: 1`, which matches `write_data` (+1, fs.rs:3156)
    but not `truncate_data` (+2, :3329), `replace_data` (+2, :3481) or `replace_fresh` (+3, :3584). (Finding for the
    cloud seat; nothing here changes the crate's charges.)

## The rule (R138 + R141, as the crate enforces it)

- Removing a kept version to make room needs a person's yes. The yes is carried INTO the crate as a `RoomPermit`
  naming the exact versions the person agreed to remove (R138: the person chooses; the default offered is the
  oldest, `usage_core::fullsave::full_save(..).removes`). No permit = no removal.
- A person's own direct save: the save road asks `full_save(&usage, bytes, new_files, Who::Person)`, shows what the
  default removes, and on a yes calls the save inside `with_room_permit`. Removed: exactly the permitted versions
  the save needs, oldest `seq` first, no others.
- An unattended job (`Who::Unattended`) and a system store (`Who::System`): no permit, ever (R141 points 1 and 4).
  Out of room, the write stops: `Err(NoSpace)` / `Replaced::NotLanded { cause: NoSpace, .. }`. Before a big job,
  `fit(.., Who::Unattended)` says what is needed and free and that kept versions hold N blocks a person can free
  (R141 point 2); the crate gives N through the existing `version_census()?.kept`.
- What each is told on refusal: the person, when the permitted set was not enough: `NoSpace` after the permitted
  drops that landed (the count is `versions_dropped`, CONTRACT5), so the face says "not saved; N of the versions you
  chose were removed; still short by S" and offers the usage view (R139/R140). The unattended job / store:
  `NoSpace`, `versions_dropped` unmoved, no root-slot write issued (`slot_writes_issued` unmoved): "the volume is
  full; nothing was removed".

## API (crate `unafs`, exact signatures)

```rust
/// A person's yes to removing exactly these kept versions to make room (R138/R141). (inode id, version `seq`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoomPermit { versions: Vec<(u64, u64)> }        // private field: built only by `RoomPermit::versions`

impl RoomPermit {
    /// The versions the person agreed to remove. Duplicates are ignored; order is not significant (the crate
    /// removes oldest `seq` first).
    pub fn versions(v: impl IntoIterator<Item = (u64, u64)>) -> RoomPermit;
    /// The listed versions (for the face to echo).
    pub fn listed(&self) -> &[(u64, u64)];
}

impl<D: BlockDevice> UnaFS<D> {
    /// Run `f` with `permit` in force; the permit is cleared when `f` returns (also on Err, and on a panic unwinding
    /// through `f` the instance is not reused — it holds no permit after). There is no setter: a permit never outlives
    /// the call it was given for, so an unattended path cannot inherit one.
    pub fn with_room_permit<R>(&mut self, permit: RoomPermit, f: impl FnOnce(&mut Self) -> R) -> R;

    /// The blocks the retained snapshot `generation` pins (every block its tree reaches, metadata included), sorted,
    /// no duplicates. Read only (`read_gate`). `SnapshotNotFound(generation)` if no such snapshot.
    pub fn snapshot_blocks(&mut self, generation: u64) -> Result<Vec<u64>, FileSystemError>;
}
```
- The existing `pub(crate) fn snapshot_blocks(imap_block, imap_leaves)` is renamed `snapshot_reach` (one name per
  fn); fsck.rs:323 and the two fs.rs callers follow the rename. [R2: fsck.rs:342 (323 is the line on the cloud's
  ref); the fs.rs callers are :4799 and :5050.]
- `RoomPermit` and `with_room_permit` go into the API gate (tests/contract_api.rs): `with_room_permit` as Mutate,
  `snapshot_blocks` as Read; `RoomPermit` joins RESULT_TYPES so a `pub` field or a constructor other than
  `versions` is red (G-plants: a `pub versions` field; a `Default` derive; a `pub fn all()`).
- No new `FileSystemError` variant: refusals are `NoSpace`, which every caller already maps. [R2: one variant is
  added for a nested permit; see R2-6.]

## Where the permit is enforced (in the crate; no caller can skip it)

E1. [R2: replaced by R2-1, all or nothing.] `nospace_room`: the retry loop also requires a permit in force with at least one listed version still kept;
    `room` = blocks those listed versions hold (not the whole ledger); it drops through E3, never
    `version_drop_oldest`.
E2. [R2: replaced by R2-5, the bound never removes.] `versions_bound`: drops only through E3, so without a permit it removes nothing (the bound becomes a reported
    figure, `version_bound_blocks()` vs `version_census()?.kept`). STOP item T1 below.
E3. One removal site, `drop_permitted_in(ledger) -> Result<bool, _>`: the lowest-`seq` listed version still in its
    ring is removed (`ring.remove(i)` at its index, its extents decref'd, the ledger row reset, `txn_versions_dropped
    += 1`). `version_drop_oldest` and `drop_oldest_in` are deleted, so no path removes an unlisted version.
E4. `version_keep`'s ring cap (P3) is unchanged in this round: STOP item T2. [R2: see R2-2.]
E5. The split path: the permit is on the instance for the closure's span, so a driver that runs inside
    `with_room_permit` gets `RunAgain` drops of listed versions only; outside it, `NotLanded { NoSpace }`.

## The first red test (from the cloud's finding, probe1)

`permit_unattended_fill_keeps_another_files_version` (tests/room_permit.rs, debug-leg cheap): 8 MiB `MemDevice`
volume, versioning on; file `c` written 4 blocks then 2 blocks at 0 (one version, kept 2); file `fill` appended one
block at a time until `Err(NoSpace)`. Asserts: `c` still lists its version (seq, kept 2), `versions_dropped` across the
fill is 0, and the last answer is `NoSpace`. RED on the base today (probe1: `c versions=[]`).
Its mutation: E1's permit requirement removed (the loop condition back to today's) -> red by this test.
Also in the same file (not the named one): a person's save inside `with_room_permit` with the full-save default
removes exactly the listed versions and lands; a permit naming a version of file A never removes one of file B; the
permit is gone after the closure (a write after it with no room answers NoSpace); `snapshot_blocks` equals fsck's
reach for each retained snapshot and `SnapshotNotFound` for an unknown generation.

## Failure table against the UNAFSCONTRACT5 answers

| case | answer | versions_dropped | slot writes |
|---|---|---|---|
| no permit, room short | `Err(NoSpace)` / `NotLanded{NoSpace, unwound: true}` | +0 | +0 (no drop commit issued) |
| permit, drop commit lands, retry lands | `Ok` / `Landed` | +k (the listed versions removed) | drop(s) + save |
| permit, drop lands, retry's slot write fails | CONTRACT5 unchanged (`NotLanded` / `Unknown{doubt}`) | +k | as CONTRACT5 |
| permit, drop commit in doubt | `NotLanded{DropInDoubt(d) / DropVolumeAtRisk(d)}` (CONTRACT5) | +0 until `d` resolves Landed | as CONTRACT5 |
| permit exhausted, still short | `NoSpace` after the landed drops | +k | the landed drops only |
| unattended write past the 10 % bound (T1 default) | `Ok`, nothing removed | +0 | the save only |

The enumeration of UNAFSCONTRACT5 (fault_kinds.rs) runs its `full-versioned` scenes inside `with_room_permit` with
every version listed (so its drop paths and their identity check stay exercised) and adds one scene without a permit
(every answer NoSpace-or-truthful, versions_dropped 0).

## Kernel lines

[R2: WRONG — the kernel lines are not zero; see R2-3.] None required for the rule: the kernel holds no permit, so every kernel writer gets `NoSpace` where it silently
dropped a version before (P5) — that is R141 points 1 and 4, and `diskfull`'s existing note carries the words. The
person's save road (Matrix / the save verb) and geodew's `plan()` calling `fit` are the cloud's and S3's: each
becomes a call-through (`with_room_permit(permit, |fs| fs.replace_data(..))`) when that road is built; not in this
round. The UnaFS-side change is the crate and its tests only.

## Commit order

1. tests/room_permit.rs with the named test, RED on the base (the go-red, recorded with its failing line).
2. `RoomPermit`, `with_room_permit`, E1-E3, E5 (fs.rs, versions.rs); the named test goes green.
3. `snapshot_blocks` pub by generation + the rename; its tests.
4. The API gate entries and G-plants; fault_kinds scenes under a permit and the no-permit scene.
5. Evidence, LEDGER SR10262, QUEUE; FOR-S3 §8 words for the person and the unattended job.
Runs (R143, once each on the final source): the crate suite in release with the heavy feature; the enumeration;
the mutation list (E1 removed, E2 back to `drop_oldest_in`, E3 ignoring the list, the permit not cleared after the
closure, the API G-plants). `./arroyo check` is the seat's on the merge.

## Not covered

- The person's ask itself (the face, the words, the usage view a step away): the cloud's (R139/R140).
- T1 [R2: decided by the rulings, R2-5] (STOP, Peter's): with no permit the 10 % bound removes nothing, so versions may grow past it until a person's
  save asks. Default here: report only. The alternative (the bound keeps removing as retention) contradicts R141's
  "always needs a person saying yes" as read.
- T2 (STOP, Peter's): the per-file ring cap (8) still removes that file's own oldest version when a 9th is kept.
  Default here: unchanged, read as retention of the file being saved, not as making room; it is counted in
  `versions_dropped`.
- Snapshot space returned exactly: `snapshot_blocks` gives the pinned set; what a drop RETURNS also needs the blocks
  no other holder reaches (refcount 1). The cloud computes that against the live tree and the other snapshots;
  the crate adds no refcount read in this round.
- P8's margin mismatch is reported to the cloud, not changed here.
- `restore_version` with a permit-less bound (T1) keeps every version it restores over.

---

# ROUND 2 (after MEASURE: FAIL at 64e44bd3b; the seat's decisions 1-13)

Everything below supersedes round 1 where they differ. Line numbers are at 64e44bd3b.

## R2-13. The four citation errors of round 1, corrected

1. P2 `:3386` is `truncate_data_once` (truncate only), not "truncate/replace".
2. P2 `:3525` is `replace_data_once`; `replace_fresh` calls no `versions_bound`.
3. "fsck.rs:323" is the line on `origin/exec-rmbp-amberusage`; here the caller is fsck.rs:342, and the two fs.rs callers
   are :4799 (`snapshot_create_inner`) and :5050 (`snapshot_drop_enqueue_inner`).
4. P1 `:3330` / `:3585` are `truncate_data_staged` / `replace_fresh_staged`, not `truncate_data` / `replace_fresh`.

## R2-2. Every removal site of a kept version (round 1 named two)

| site | reached from | round 2 |
|---|---|---|
| `drop_oldest_in` via `version_drop_oldest` (versions.rs:459, :486) | `nospace_room` (fs.rs:3244) | DELETED; replaced by the permitted drop (R2-1) |
| `drop_oldest_in` via `versions_bound` (versions.rs:444) | fs.rs:3137, :3386, :3525, versions.rs:368 | the bound removes NOTHING (R2-5) |
| ring cap in `version_keep` (versions.rs:429-433) | every kept version; also `restore_version` (versions.rs:362) | owner's question T2 (below) |
| `versions_release` (versions.rs:497) via `release_inode` (fs.rs:4298) | `unlink_staged` (fs.rs:4265) | the person's own act when a person deletes the file |
| the same, via `release_inode` | `replace_fresh_once` (fs.rs:3649) | CHANGED: the ring is CARRIED to the new inode |

- `replace_fresh` carries the ring: the old inode's `versions` bytes and its ledger row move to the new inode (the
  extents' references move with them: no incref, no decref); `release_inode(&old)` then releases a ring that is empty.
  The replaced contents are not added as a version (unchanged: `replace_fresh` has no `keep`). A safe save never
  discards the file's history. (CONTRACT5's enumeration identity: `released` becomes 0 for `replace_fresh`.)
- `unlink`: releasing a deleted file's versions is the person's act when a person deletes the file. The kernel's
  `MountTable::put_file` (fs/vfs.rs:4003-4011) is unlink-then-create-then-write: every store that writes through it
  releases that file's versions AND, if the write then answers NoSpace, has already lost the old file. That is the
  caller's defect, moved off by the safe-save work (S3: `replace_data` / `replace_fresh`, and prefs' existing
  `put_file_atomic`); the crate does not hide it and cannot see it.
- T2, the ring cap (the owner's question). Either answer fits this design:
  (a) the cap stays: when a 9th version is kept, the file's own oldest goes; counted in `versions_dropped` (the
  "other" count, R2-10), never in the permitted count; the face says so when it happens.
  (b) the cap goes: then `version_keep` never removes, and a ring longer than `RING_MAX` is a FORMAT change —
  `decode_ring` refuses `count > RING_MAX` (versions.rs:194), so a new `RING_MAX`, or a ring without a cap, needs a
  version bump (v8) and a reader that accepts it; not in this round.

## R2-1. All or nothing, checked before the first removal

In `nospace_room` (and the split path's staged drop), on `NoSpace` with a permit in force for this op:
1. `freeable` = the exact blocks the listed versions free together: for every block their extents reference, with
   `m(b)` = the number of references from the listed versions, the block counts iff `refcount(b) == m(b)` (every
   reference to it is a listed version). Not `kept`: a snapshot pins version extents (fs.rs:4696) and
   `restore_version` shares blocks between the live file and a version (versions.rs:358).
2. The listed versions are taken oldest `seq` first; the needed set is the shortest such prefix with
   `free + freeable(prefix) >= need`.
3. If even the whole list gives `free + freeable < need`: answer `NoSpace`, nothing removed, `versions_permitted` +0,
   no drop commit issued (no slot write).
4. Else ONE drop commit removes every version of the needed prefix (no `RING_MAX` cap on permitted drops), then the
   op runs. The permit is consumed (R2-6).
- `need` is the verb's charge (R2-7), an upper bound for the op. The only row with "versions gone, save not made" is a
  landed drop followed by an op that fails for another cause (a fault, or `NoSpace` if the charge was short); it is
  answered as CONTRACT5 answers that op, and the removed versions are reported (R2-10).
- A refcount-map read fault while computing `freeable` answers `Storage(Io)` (CONTRACT5 D6), nothing removed.

## R2-4. The person's direct verb

```rust
/// Remove exactly the listed versions that still exist, in ONE commit, and nothing else; the blocks that commit
/// freed (`free_blocks()` after minus before). A pair no longer kept is skipped (R2-8, stale pair). Its commit is
/// answered as CONTRACT5's drop: in doubt -> Err(DropInDoubt(d)) / Err(DropVolumeAtRisk(d)), d naming the whole set.
pub fn drop_versions(&mut self, permit: RoomPermit) -> Result<u64, FileSystemError>;
```
So the usage view can act on a person's yes before a big job (R141 point 2). It takes the permit by value: nothing
is left on the instance. Unattended jobs never run inside a permit and never call it (the rule; the crate cannot tell
who is calling, so the rule is the caller's, R2-6 makes a permit unable to outlive its one op).

## R2-5. The 10 % bound never removes

`versions_bound` is deleted from the four call sites; `version_bound_blocks()` stays as a reported figure, with
`version_census()?.kept` beside it. With or without a permit nothing is removed for the bound (R141 point 1, R138, R139:
removing a kept version always needs a person's yes; a full volume is answered by helping the person free space).

## R2-6. Permit scope

```rust
impl<D: BlockDevice> UnaFS<D> {
    /// Run ONE top-level op with `permit`. The permit is consumed by the first room-making of the first top-level
    /// mutating call `f` makes (a call that needs no room does not consume it — but see below), then cleared. A guard
    /// (`PermitGuard`, private, `Drop` clears `self.permit`) holds it, so a panic caught around `f` cannot leave it set.
    /// Nested: `Err(FileSystemError::RoomPermitNested)`, `f` not run.
    pub fn with_room_permit<R>(&mut self, permit: RoomPermit, f: impl FnOnce(&mut Self) -> R) -> Result<R, FileSystemError>;
}
```
- "One top-level op": the crate marks the permit spent when the FIRST top-level mutating call inside `f` returns,
  whatever it did (an unrelated write first spends it without using it: R2-8's test). So the permit belongs to the
  call it was given for.
- New variant `FileSystemError::RoomPermitNested` (every match outside the crate has a wildcard: CONTRACT5 A10).
- The permit is read ONLY by `nospace_room`'s room-making and by `drop_versions`; never by `commit`, `stage`, the v6
  migration's commits, `snapshot_*`, `grow`, `recover` or `fsck(true)`. The migration commit therefore cannot spend it.

## R2-7. The charges, one source of truth

```rust
pub const ROOM_MARGIN_WRITE_DATA: u64 = 1;    // fs.rs:3156  need = blocks + 1
pub const ROOM_MARGIN_TRUNCATE: u64 = 2;      // fs.rs:3329  need = growth + 2
pub const ROOM_MARGIN_REPLACE_DATA: u64 = 2;  // fs.rs:3481  need = blocks + 2
pub const ROOM_MARGIN_REPLACE_FRESH: u64 = 3; // fs.rs:3584  need = blocks + 3
```
exported from `unafs` (lib.rs) and used at those four lines. The two lines for the cloud:
- "UnaFS's room charge is per verb: write_data +1, truncate_data +2, replace_data +2, replace_fresh +3, exported as
  `unafs::ROOM_MARGIN_*`; `UNAFS_COSTS.write_margin: 1` under-counts a safe save by one or two blocks."
- "Please make `Costs` take the margin per verb (or the fit's `Job` name its verb) and read it from those consts, not
  a number in usage_core."

## R2-10. Counting and naming what was removed

- `CommitStats::versions_permitted: u64` — versions removed by a permit (R2-1 drop commit, `drop_versions`), added
  when that commit lands (take-and-zero as CONTRACT5's count). `CommitStats::versions_dropped` (CONTRACT5) now counts
  only the OTHER removals (the ring cap while T2 keeps it). The two never mix.
- `pub fn last_permitted(&self) -> &[(u64, u64)]` — the (inode id, seq) pairs the last landed permitted commit
  removed (empty before any); the face echoes them ("the versions you chose").
- One drop commit carries the whole needed set, so one doubt names it: its resolve Landed = all of them are gone,
  NotLanded = none.
- FOR-S3 §8 becomes: NotLanded after a permitted drop: "not saved; your current file is untouched; the versions you
  chose were removed". NotLanded without a permit on a full volume: "not saved; the volume is full; nothing was removed".

## R2-11. `snapshot_blocks`: runs, and why not `refcount`

```rust
/// The blocks the retained snapshot `generation` pins, metadata included, as merged runs (start, length), sorted,
/// not overlapping. Read only. `SnapshotNotFound(generation)` for an unknown generation.
pub fn snapshot_blocks(&mut self, generation: u64) -> Result<Vec<(u64, u64)>, FileSystemError>;
```
The crate-private `snapshot_reach(imap_block, imap_leaves)` keeps its duplicates (the drain decrefs exactly that
multiset). ONE is picked: `snapshot_blocks` as runs. Reason, from usage_core at ba1bd9326: `unafs_walk.rs`
`snapshots()` already builds each snapshot's DATA runs through `open_snapshot`; what it cannot see is the snapshot's
pinned METADATA (design.md S1), which only the crate can enumerate. `refcount(block)` alone would not give that set,
and per-block calls over a volume are O(blocks) crate calls. What runs alone do NOT give is exactness of "dropping S
returns N" (a block also held by the live tree or another snapshot returns nothing): `fullsave.rs` / `fit.rs` use only
exact figures, so the cloud keeps "drop snapshot S" as `AtLeast(data-only runs)` until an exact count is asked for
(open point O3).

## R2-12. Sequence numbers and the permit's keys

`version_keep` takes `seq = max(ledger.next_seq, newest seq in this ring + 1)` and sets `ledger.next_seq = seq + 1`
(today versions.rs:425-426 take `ledger.next_seq` alone, so a ledger rebuilt or put back behind a ring can hand out a
`seq` a ring already holds, and an (inode, seq) pair would name two versions). The face builds a permit from the inode
ids its walk read with the versions, never by resolving paths at save time (a rename between the ask and the save
would point the pair at another file).

## R2-3. Kernel lines (named; before -> after)

K1. crates/kernel/src/tests.rs:2310-2322, FILEVERSIONS' bound leg. Before: `big.bin` written 3 times (60 blocks), then
    `bound = wrote_big && ledger_kept <= fs.version_bound_blocks() && versions_on(doc).is_empty() &&
    versions_on(big).len() == 1 && fsck clean`. After: `bound = wrote_big && ledger_kept > fs.version_bound_blocks() &&
    versions_on(doc).len() == 8 && versions_on(big).len() == 2 && fsck clean` (the bound is reported, nothing removed),
    the comment at :2309 says so, and the wire keeps `bound=ok` with the meaning "reported, removed nothing".
    (The doc count is 8 after the restore leg: the ring cap, T2(a).) Line-neutral edit of the same lines.
K2. crates/kernel/src/fs/vfs.rs:1937, the truncate shrink. Before: `fs.truncate_data(id, size).map_err(|_| {
    request_mount_discard(); VfsError::Backend("unafs-truncate") })?;` After: `fs.truncate_data(id, size).map_err(|e|
    match e { ::unafs::FileSystemError::NoSpace => VfsError::Backend(crate::fs::unafs::diskfull::NOSPACE), _ => {
    crate::fs::unafs::request_mount_discard(); VfsError::Backend("unafs-truncate") } })?;` — a shrink on a full volume
    (it needs +2 for the CoW tail) now meets NoSpace where a version used to go; it is told as `-ENOSPC` like `write`,
    and an unwound NoSpace (instance Settled) no longer discards the mount.
K3. No line, behaviour named: every kernel store writes through `put_file` -> `write_root` -> `write_or_full`
    (fs/unafs.rs:3778): on NoSpace it counts ENOSPC, prints `[fs] full vol=.. op=write -> ENOSPC`, arms the full toast,
    answers `Backend(NOSPACE)`, and `write_root` discards the mount. Per store, after this round (no permit, no drop):
    - prefs: `write_all` (prefs.rs:195) answers `Err("write ..")`; the prefs save (`put_file_atomic`, :497) keeps the
      old file. 
    - trash index: `write_file` (fs/trash.rs:135) answers `Err(..)`; the trash op fails and the old index is gone
      (put_file's unlink, R2-2).
    - selfdiag: `put_file` errors map through `errno` (selfdiag.rs:35, `attrsys::errno_of`); the verb fails with it.
    - bootwit: `let _ =` / `.is_ok()` (bootwit.rs:176, :192, :216): the witness or count is not written; boot goes on;
      the old `last` file is gone (unlink first).
    - panicscreen: `ok = false` / `marked = false` (video/panicscreen.rs:386, :397, :474, :581): nothing written.
    - geodew: `Vol::put` (fs/geodew.rs:91) answers `"nospace"`; `plan()` asks `fit` first (the cloud's).
K4. Every kernel `match` on `FileSystemError` has a wildcard (CONTRACT5 A10), so `RoomPermitNested` needs no arm.

## Failure table (against the CONTRACT5 answers)

| case | answer | versions_permitted | versions_dropped | slot writes |
|---|---|---|---|---|
| no permit, room short | `Err(NoSpace)` / `NotLanded{NoSpace, unwound: true}` | +0 | +0 | +0 |
| permit, `free + freeable < need` | same as above, nothing removed | +0 | +0 | +0 |
| permit, drop commit lands, op lands | `Ok` / `Landed` | +k (one commit) | +0 (+1 if T2(a) caps) | drop + op |
| permit, drop lands, op fails (fault or short charge) | the op's CONTRACT5 answer; `last_permitted` names the k | +k | as above | drop + op's |
| permit, drop commit NotLanded | `NotLanded{cause}` (CONTRACT5 `drop_cause`) | +0 | +0 | drop's |
| permit, drop commit in doubt | `NotLanded{DropInDoubt(d) / DropVolumeAtRisk(d)}`, `d` names the whole set | +0 until `d` resolves Landed | +0 | drop's |
| `drop_versions`, lands | `Ok(freed)` | +k | +0 | 1 |
| nested permit | `Err(RoomPermitNested)`, `f` not run | +0 | +0 | +0 |
| any write past the 10 % figure | as without the bound, nothing removed | +0 | +0 | the op's |

## R2-8. Tests (tests/room_permit.rs unless named)

The named test: `permit_unattended_fill_keeps_another_files_version` (round 1). Its mutation: **the removal ignores the
list** (the permitted drop removes the oldest version anywhere instead of the listed ones) — red because the fill has
no permit at all and still must remove nothing; a second mutation, "no permit check", is red by the same test.
Also:
- `unattended_overwrite_past_the_bound_keeps_another_files_version`: two files, the overwrite pushes kept past 10 %,
  the other file's version stays.
- `short_permit_removes_nothing`: listed versions free less than needed -> NoSpace, every listed version still kept,
  `versions_permitted` +0, `slot_writes_issued` +0.
- `permit_longer_than_eight`: nine-plus listed versions across files, one drop commit removes the needed prefix.
- `stale_pair_is_skipped`: a pair whose version is already gone (and one whose seq is reused under the old
  `next_seq` rule, R2-12) removes nothing else.
- `unrelated_write_inside_the_scope_spends_the_permit`: a write that needs no room first, then the save: the save
  answers NoSpace, nothing removed.
- `nested_permit_is_refused`.
- `permitted_and_other_counts_stay_apart`: a permitted drop and a ring-cap removal in one session; each counter moves
  by its own.
- `drop_versions_removes_exactly_the_list_in_one_commit` (commits +1, `last_permitted` == the list).
- `replace_fresh_carries_the_ring`.
- `snapshot_blocks_runs_equal_the_reach_set` (merged `snapshot_reach` == runs; unknown generation answers
  `SnapshotNotFound`).
- `permit_cleared_after_a_caught_panic` (`catch_unwind` around `with_room_permit`, then a full write answers NoSpace).

## R2-9. Existing tests that break, and their new form

| test | why it breaks | new form |
|---|---|---|
| tests/versions.rs:142 `bound_drops_the_oldest_version_anywhere` | the bound removes nothing | `the_bound_is_reported_and_removes_nothing` |
| tests/versions.rs:324 `a_full_volume_spends_the_oldest_version_before_it_refuses_an_overwrite` | no permit -> NoSpace | two halves: no permit NoSpace + versions intact; permit listing the oldest -> lands, exactly it removed |
| tests/replace_logic.rs:444 `a_full_versioned_volume_spends_old_versions_then_replaces` | no permit | inside `with_room_permit` listing every version; commits +2 (one drop, one replace) |
| tests/replace_logic.rs:530 `a_kept_version_larger_than_the_bound_is_dropped_at_once_...` | the bound removes nothing | `a_kept_version_larger_than_the_bound_is_kept_and_reported` |
| tests/commit_split.rs:550 `a_full_volume_drop_is_its_own_staged_commit` | no permit | the drive inside a permit; ONE staged drop of the needed prefix |
| tests/replace_review.rs:845 `review_split_drop_returns_ok_without_replacing` | no permit | inside a permit |
| tests/replace_review2.rs:658 `r13_full_volume_drop_commit_faults` | no permit | inside a permit; every fault answer unchanged otherwise |
| tests/replace_review2.rs:704 `r13b_full_volume_reaches_the_drop` | no permit | inside a permit |
| tests/replace_review2.rs:717 `r14_a_landed_drop_then_a_failed_retry_is_notlanded_and_nothing_names_the_drop` | now something names it | inside a permit; asserts `last_permitted` names the drop and `versions_permitted` +k |
| tests/zz_review4_faults.rs:1543 `r4_notlanded_after_a_version_drop_landed` | no drop: versions unchanged | my CONTRACT5 change reverted to the reviewer's `assert_eq!(before, after)`, plus `versions_dropped` +0 |
| tests/zz_review5_bench.rs:1112 `bench5_notlanded_after_a_version_drop_tells_the_count` | no drop | two tests: no permit (NotLanded{NoSpace}, versions unchanged, counts +0); permit listing all (all-or-nothing outcome asserted against a fresh mount) |
| tests/zz_review5_faults.rs:1622 `r5_notlanded_after_a_version_drop_landed` (reviewer's, unedited) | it now PASSES (nothing removed) | the by-name exclusion is removed from Cargo.toml and tests/review5_heavy.sh |
| tests/fault_kinds.rs `full-versioned/*` scenes | no permit | run inside a permit listing every version; a no-permit copy of each scene added; the identity becomes `before + pushed - after == reported_permitted + reported_other` |
| crates/kernel/src/tests.rs:2310-2322 | K1 | K1 |

## Commit order (each commit compiles; its suite state stated)

1. tests/room_permit.rs with the named test only (it uses `write_data` and `versions()` only). Suite: RED by that one
   test, everything else as at 64e44bd3b (the go-red, its failing line recorded).
2. `ROOM_MARGIN_*` consts used at the four lines; `version_keep`'s `seq` rule (R2-12). Suite: as commit 1.
3. `RoomPermit`, `PermitGuard`, `with_room_permit`, `drop_versions`, `RoomPermitNested`, R2-1, R2-5, R2-6, R2-10,
   `replace_fresh` carrying the ring, the deleted `version_drop_oldest` / `drop_oldest_in` / bound calls, AND every
   test of R2-9 in its new form, AND the rest of room_permit.rs. Suite: green (the reviewer's r5 test included).
4. `snapshot_blocks` runs + the `snapshot_reach` rename + its test. Suite: green.
5. The API gate: `RoomPermit` into RESULT_TYPES, `with_room_permit` / `drop_versions` (Mutate), `snapshot_blocks`
   (Read), `last_permitted` (Accessor), the pinned table; G-plants (a `pub versions` field on RoomPermit; a
   `Default` derive; a `pub fn all()`; a pub setter of the permit). Suite: green.
6. Kernel K1, K2. Compiled by the seat's one `./arroyo check` on the merge (R143); a host `cargo check` of the kernel
   is not available here.
7. FOR-S3 §8 words, evidence, LEDGER SR10262, QUEUE. Runs once on the final source (R143): crate suite release with
   the heavy feature (no skip left), the enumeration, the mutation list (the removal ignores the list; no permit check;
   the permit not cleared; nested allowed; all-or-nothing removed (drop one at a time); the bound removing again;
   replace_fresh releasing the ring; the seq rule reverted; the G-plants).

## Open points

- O1 (T2, the owner): the ring cap stays (a) or goes (b, a format change). The design fits either.
- O2: the face (Matrix / Amber Bytes) and the save road are the cloud's and S3's; the permit's API is all this round
  gives them.
- O3: the exact space a snapshot drop returns: `snapshot_blocks` gives the pinned set; exactness needs a count the
  crate would compute (blocks whose every reference is that snapshot) — not in this round; the cloud keeps AtLeast.
- O4: `put_file`'s unlink-first (K3) loses a store's old file on NoSpace; moved off by S3's safe-save work, not here.
- O5: a person's permit given to a call that then needs no room is spent unused (R2-6); the face asks again next time.
