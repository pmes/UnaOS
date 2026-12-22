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
  landed drop followed by an op that fails by an I/O fault ([R3] a short charge is ruled out by R3-B1); it is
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
| permit, drop lands, op fails by an I/O fault (the only such row, R3-B1) | the op's CONTRACT5 answer; `last_permitted` names the k | +k | as above | drop + op's |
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

# ROUND 3 (after MEASURE: FAIL at 73752d5a3 on B1 and B2)

Supersedes round 2 where they differ. Line numbers at 73752d5a3 (crate code as at 64e44bd3b). Design only; nothing ran.

## R3-B1. "Drop lands, op short" is ruled out by the pre-check

(a) `replace_fresh`'s need adds every large attribute. `create_file_with_attrs_inner` (fs.rs:3982-4016) spills each
    attribute that is large (Vector > 64 entries, Blob or String > 256 bytes) through `allocate_and_write_extents` of
    its `codec::serialize` bytes, and writes the inode block, BEFORE the data. New need (fs.rs:3584):
    `blocks(data) + sum over large attrs of ceil(serialize(v).len() / BLOCK_SIZE) + ROOM_MARGIN_REPLACE_FRESH`.
    The "is large" test moves to one private `fn attr_spills(&AttributeValue) -> bool` used by both lines, so the
    charge and the spill cannot disagree. Test `room_threshold_per_verb` (tests/room_permit.rs, the form of
    tests/replace_review.rs:483 `review_space_threshold`): for each verb (write_data, write_data extending past
    HELDCAP on the split path, truncate_data growth, replace_data keep false/true, replace_fresh with two large
    attributes) x (Path::Auto, Path::Split): a volume whose versions are all listed in the permit and whose free count
    AFTER the drop is exactly `need` -> the op lands (Landed / Ok, bytes and attributes as asked); the same volume one
    block shorter -> NoSpace, nothing removed, `versions_permitted` +0. The enumeration also asserts: no run answers
    NoSpace after a landed permitted drop.
(b) The check is signed. `free_blocks()` saturates (fs.rs:1807-1809) and would hide a reserve deficit. The pre-check is
    `refmap.free_blocks() as i128 - reserve_blocks() as i128 + freeable(prefix) as i128 >= need as i128`.
    `drop_versions` reports freed the same way: `Result<i64, _>`, the change of the map's own count
    (`refmap.free_blocks()` after minus before, unsaturated); negative when the listed blocks were shared and the drop
    commit's metadata cost more. Signature (replaces R2-4's):
    `pub fn drop_versions(&mut self, permit: RoomPermit) -> Result<i64, FileSystemError>;`
(c) `m(b)` counts references from the PREFIX's versions only, over the deduplicated block set: for prefix P,
    `freeable(P) = |{ b : b in a block of P's extents, refcount(b) == m_P(b) }|`, `m_P(b)` = the number of extent
    references to `b` from versions in P; each block counted once. `freeable` is recomputed per prefix (it grows
    with the prefix, so the first prefix that passes is the shortest). Test `prefix_counts_only_its_own_references`:
    file f keeps v1 (older) and v2 sharing k blocks, both listed; need is met by v1's private blocks; v1 alone is
    removed, v2 stays, and `freeable({v1})` excludes the k shared blocks (asserted through `drop_versions`' freed).
(d) A permitted room-making is sized for the WHOLE write. In `write_data_staged` (fs.rs:3154-3162) the need passed to
    the permitted room-making is `(data.len() as u64).div_ceil(BLOCK_SIZE) + ROOM_MARGIN_WRITE_DATA`, not the
    HELDCAP chunk's (`chunk_span`, fs.rs:3173-3187). With no permit the need stays the chunk's (unchanged). So an
    extending write split in chunks cannot spend the drop on chunk 1 and answer NoSpace on chunk 2 (covered by (a)'s
    split-path row).
Failure table: the "short charge" wording is removed (round 2's table and R2-1 edited in place); the only row with
versions gone and the save not made is a landed drop followed by an I/O fault.

## R3-B2. No store loses its contents on a full volume

The kernel's `MountTable::put_file` (fs/vfs.rs:4003-4011) unlinks an existing file before it creates and writes, so a
NoSpace answer leaves no old copy. `put_file_atomic` (fs/vfs.rs:4038-4060) writes `<path>.new`, reads it back, and only
then unlinks and renames; any failure before the unlink leaves `path` as it was. This arc makes NoSpace reachable where
a version used to be removed, so every store that rewrites a file moves to `put_file_atomic` in this arc.

Every `.put_file(` call site in crates/kernel/src at 73752d5a3: 29 (27 outside vfs.rs). `put_file_atomic` call sites:
4 (prefs.rs:497, :1870, video/settings.rs:4880, video/textedit.rs:479), each keeps the old copy. Binding callers:
prefs `write_all` (prefs.rs:195-196; callers :945, :954, :965, :1768, :1990, :2198, :2413), trash `write_file`
(fs/trash.rs:135-136; trash_core lib.rs:374, :418), export `write_file` (video/export.rs:313-315; video/vplay.rs:2411,
the NLE's EDL save). The measurer's 35 may count bindings or atomic sites differently; every site is below.

| # | site | file written | keeps old copy on NoSpace | change |
|---|---|---|---|---|
| 1 | bootwit.rs:176 | `boot.last` count, rewritten each boot | no | C1 |
| 2 | bootwit.rs:192 | `boot.<n>` witness, rewritten by each flush of a boot | no | C2 |
| 3 | bootwit.rs:216 | `diag.<n>.md`, read, appended, rewritten | no | C3 |
| 4 | prefs.rs:196 | `write_all`: selftest restores, `restore_domain` | no | C4 |
| 5 | sonde.rs:823 | next free name, nothing overwritten (sonde.rs:601) | yes (no old file) | none |
| 6 | selfdiag.rs:150 | ring-3 `PATH_W_TRUNC` (selfdiag kernels): a caller's file | no | C5 |
| 7 | selfdiag.rs:239 | fixture source, a compile-time constant re-laid each run | no | none: fixture |
| 8 | selfdiag.rs:241 | fixture owners table, constant | no | none: fixture |
| 9 | selfdiag.rs:302 | `<fp>~dgn` temp | yes (temp) | none |
| 10 | selfdiag.rs:304 | copy-back over the fixture source; the bytes stay in `~dgn` on failure | no | none: fixture |
| 11 | selfdiag.rs:323 | `diag.0.md` under the fixture's scratch dir | no | none: fixture |
| 12 | shell.rs:572 | the `write` verb: a person's direct save | no | C6 |
| 13 | drivers/hda_play.rs:430 | `TEST.WAV`, synthesized each run | no | none: fixture |
| 14 | video/panicscreen.rs:386 | the boot's panic log, a new name per boot | yes (no old file) | none |
| 15 | video/panicscreen.rs:397 | `/var/log/panic.last` marker | no | C7 |
| 16 | video/panicscreen.rs:474 | `/var/log/boot.last` count | no | C8 |
| 17 | video/panicscreen.rs:581 | probe, written then unlinked | yes (scratch) | none |
| 18 | fs/vfs.rs:4040 | `put_file_atomic`'s `<path>.new` | yes (`path` untouched) | none |
| 19 | fs/vfs.rs:4053 | `put_file_atomic`'s direct write on a volume with no rename (FAT) | no | none: not UnaFS; no rename there |
| 20 | fs/trash.rs:136 | the Trash index (trash_core lib.rs:374, :418) | no | C9 |
| 21 | video/shotmask.rs:414 | `<stem>.MSK`, empty then streamed by `write_all_at` | no | none here: QUEUE finding F1 |
| 22 | drivers/ehci/bthid.rs:2489 | a bond's store file, rewritten on re-pair | no | C10 |
| 23 | video/player.rs:863 | `PLAYERFX.WAV` fixture | no | none: guarded file, fixture |
| 24 | video/player.rs:1360 | NLE fixture reels and EDL | no | none: guarded file, fixture |
| 25 | video/player.rs:2030 | `size_leg` test files | no | none: guarded file, fixture |
| 26 | video/export.rs:289 | export output, empty then streamed | no | none here: QUEUE finding F1 |
| 27 | video/export.rs:314 | `write_file`: the NLE's EDL save (vplay.rs:2411), a person's save | no | C11 |
| 28 | video/quarry/columns.rs:1190 | `Q2NOTE.MD` test leg | no | none: fixture |
| 29 | video/quarry/ops.rs:1307 | "name (version N)" copy a person asked for | no | C12 |

Rows that lose the old copy today: **24**. After C1-C12: 12, none a store: 7 fixtures (#7, 8, 10, 11, 13, 28 and
#25's test), 2 guarded fixtures (#23, 24), FAT's no-rename path (#19), and the two streaming writers (#21, #26).
F1 (QUEUE, not this arc): an output streamed by `write_all_at` (mask, export) cannot use `put_file_atomic` (it needs
the whole body); it should stream to `<out>.new` and rename at its close, as `put_file_atomic` does.

The lines (before -> after; every one line-neutral; the trailing comments kept):
- C1 bootwit.rs:176 `let _ = mt.put_file(&last_path(), format!("{}\n", n).as_bytes(), crate::fs::vfs::KERNEL_PRINCIPAL);`
  -> `let _ = mt.put_file_atomic(&last_path(), format!("{}\n", n).as_bytes(), crate::fs::vfs::KERNEL_PRINCIPAL);`
- C2 bootwit.rs:192 `let ok = mt.put_file(&witness_path(n), &text, crate::fs::vfs::KERNEL_PRINCIPAL).is_ok();`
  -> `let ok = mt.put_file_atomic(&witness_path(n), &text, crate::fs::vfs::KERNEL_PRINCIPAL).is_ok();`
- C3 bootwit.rs:216 `mt.put_file(&p, &all, crate::fs::vfs::KERNEL_PRINCIPAL).is_ok()`
  -> `mt.put_file_atomic(&p, &all, crate::fs::vfs::KERNEL_PRINCIPAL).is_ok()`
- C4 prefs.rs:196 `store_mt().put_file(p, b, crate::fs::vfs::KERNEL_PRINCIPAL).map(|_| ()).map_err(..)`
  -> `store_mt().put_file_atomic(p, b, crate::fs::vfs::KERNEL_PRINCIPAL).map(|_| ()).map_err(..)` (the `map_err`
  closure unchanged)
- C5 selfdiag.rs:150-151 `let w = mt.put_file(path, data, who).map_err(|e| errno(&e))?;` /
  `return Ok((Vec::new(), w as i64));` -> `mt.put_file_atomic(path, data, who).map_err(|e| errno(&e))?;` /
  `return Ok((Vec::new(), data.len() as i64));` (put_file's count is `data.len()` on success: write_all_at)
- C6 shell.rs:572 `match mt.put_file(&path, data, SHELL_PRINCIPAL) {`
  -> `match mt.put_file_atomic(&path, data, SHELL_PRINCIPAL).map(|_| data.len()) {`
- C7 video/panicscreen.rs:397 `let marked = mt.put_file(MARKER, &m[..ml], crate::fs::vfs::KERNEL_PRINCIPAL).is_ok();`
  -> `let marked = mt.put_file_atomic(MARKER, &m[..ml], crate::fs::vfs::KERNEL_PRINCIPAL).is_ok();`
- C8 video/panicscreen.rs:474 `let _ = mt.put_file(last, &d[..k], crate::fs::vfs::KERNEL_PRINCIPAL);`
  -> `let _ = mt.put_file_atomic(last, &d[..k], crate::fs::vfs::KERNEL_PRINCIPAL);`
  (C7/C8 run on the panic path after `heap_free` (panicscreen.rs:355); the swap adds one `format!` and a read-back.)
- C9 fs/trash.rs:136 `self.0.put_file(path, bytes, P).map(|_| ()).map_err(err_s)`
  -> `self.0.put_file_atomic(path, bytes, P).map(|_| ()).map_err(err_s)` (the coordinator's ":135" is the fn line)
- C10 drivers/ehci/bthid.rs:2489 `let file = mt.put_file(&p, line.as_bytes(), K);`
  -> `let file = mt.put_file_atomic(&p, line.as_bytes(), K);` (only `Err` is read, :2490)
- C11 video/export.rs:314 `...put_file(path, body, crate::fs::vfs::KERNEL_PRINCIPAL).map(|n| n as u64).map_err(..)`
  -> `...put_file_atomic(path, body, crate::fs::vfs::KERNEL_PRINCIPAL).map(|_| body.len() as u64).map_err(..)`
- C12 video/quarry/ops.rs:1307 `t.put_file(&dst, &bytes, P).map_err(err_s)?;`
  -> `t.put_file_atomic(&dst, &bytes, P).map_err(err_s)?;`
None of these files is guarded. K3 of round 2 is replaced by this table. What `put_file_atomic` does not change: the old
file is still unlinked and a new inode renamed over it, so its owner/grant rows and its versions go on a successful
save as they do today (UnaFS: `release_inode`); that is S3's road (`replace_fresh` below), not this arc.

## R3-C. Conditions written in

C-1. `replace_fresh` carries the ring AND keeps the contents it replaces as the newest kept version (when the volume
     keeps versions, `versions_armed`; else unchanged). In `replace_fresh_once` (fs.rs:3649) the old inode's ring
     bytes and ledger row move to the new inode, then the old inode's `chunks` are pushed as one `VersionEntry`
     through `version_keep` (references move: the old inode gives up its `chunks`, so no incref, no decref; `kept` =
     the old file's data blocks). No new data block is spent, so the need of R3-B1(a) is unchanged by it; the ring and
     ledger rewrites are metadata. Ring cap: under T2(a) the push can make 9 entries; the file's own oldest goes, its
     references are released, counted in `versions_dropped` (never in `versions_permitted`), and the face says so.
     Under T2(b) nothing goes and a ring longer than `RING_MAX` needs the v8 format change (versions.rs:194); until
     the owner rules, (a) is what the code does. R2-2's "the replaced contents are not added as a version" is
     withdrawn. Test `replace_fresh_keeps_the_replaced_contents_as_newest` (bytes of the newest version == the old
     file's; ring len +1; at 8 entries: oldest gone, `versions_dropped` +1).
C-2. After a `replace_fresh` the old versions are read under the NEW inode's `owner` and `grants:<p>` rows: the crate
     sets exactly `attributes` (fs.rs:3541) and does not copy them. The save road must carry the old file's owner and
     grant rows onto the new inode by passing them in `attributes`. The crate does not enforce it (a fresh save that
     changes the owner is a supported call: tests/common/replace_harness.rs:404 `new_attrs` sets another owner). The
     caller must do it: today no kernel code calls `replace_fresh` (grep at 73752d5a3: no caller outside the crate),
     so the duty is S3's save road, written into FOR-S3 §5 and into `replace_fresh`'s rustdoc in commit 4. Test
     `replace_fresh_versions_follow_the_new_owner` records the behaviour.
C-3. Commit order: K1 lands WITH the commit that changes the behaviour (round 2 had it in commit 6, so the K1 leg would
     fail on commits 3-5 if run). New order:
     1. tests/room_permit.rs, the named test only (go-red).
     2. `ROOM_MARGIN_*` consts, `attr_spills`, the large-attribute charge (R3-B1(a)), the seq rule.
     3. Kernel B2 lines C1-C12 (behaviour unchanged while room suffices; on NoSpace the old file stays).
     4. The permit (R2-1 with R3-B1(b)(c)(d), R2-4 with `i64`, R2-5, R2-6, R2-10), `replace_fresh` carrying the ring and
        keeping the replaced contents, AND kernel K1 + K2, AND every R2-9 test in its new form, AND the rest of
        room_permit.rs. The crate suite is green here; K1's leg agrees with the crate from this commit on.
     5. `snapshot_blocks` runs + its test.  6. The API gate.  7. FOR-S3 §5/§8, evidence, LEDGER, QUEUE (F1).
     Kernel commits 3 and 4 are compiled by the seat's one `./arroyo check` on the merge (R143).

## R3-D. `snapshot_blocks` doc (replaces R2-11's)

```rust
/// Every block this snapshot pins, metadata included: data, version rings, inode blocks, the spill index; as merged
/// runs (start, length), sorted, not overlapping within one generation. Runs of two generations may overlap,
/// because snapshots share blocks. Read only. `SnapshotNotFound(generation)` for an unknown generation.
pub fn snapshot_blocks(&mut self, generation: u64) -> Result<Vec<(u64, u64)>, FileSystemError>;
```

## R3-E. O3 corrected

O3: the cloud CAN compute what dropping a snapshot returns: the blocks in that snapshot's runs that are in no other
snapshot's runs and not reached by its live walk, from `snapshot_blocks` of every retained generation plus the live
walk. The one gap is the live tree's spill-index blocks, which the cloud's walk does not see; such a block can be
counted as returned when the live tree still holds it. No crate count is needed for the rest.

# ROUND 3 CONDITIONS (measurer + seat)

Round 3 (3cf79efdd) measured PASS with these conditions; they bind the build and supersede round 3 where they differ.

1. `replace_fresh` also charges the new inode's own extent spill (`write_inode` in `create_file_with_attrs_inner`,
   fs.rs:4016: many small inline attributes leave little room for inline extents) through the same encoder as
   `attr_spills`; `room_threshold_per_verb` adds an attribute set that spills the inode and a parent directory large
   enough that its rewrite nearly spends the reserve; "no run answers NoSpace after a landed permitted drop" must hold
   there, or the charge adds the directory record (built: the charge adds the directory's rewrite).
2. When the empty prefix already passes and the op still answers NoSpace, the charge is wrong: a debug assertion,
   nothing removed, never a loop.
3. (seat) A permit is REFUSED on a chunked op: `nospace_room` ignores a permit when `chunk_span` split the write; only
   `replace_data`, `replace_fresh` and the unsplit `write_data` carry one. Round 3's "sized for the whole
   data.len()" is DROPPED for the split path. Tested.
4. `drop_versions` returns a named struct: `map_change: i64` (the refmap's unsaturated free count after minus
   before), `data_free_change: u64` (the change in `free_blocks()`, what a person can use), `removed: Vec<(u64,u64)>`.
   The negative `map_change` case is tested.
5. (seat) C5 (selfdiag.rs:150-151) does NOT move to `put_file_atomic`: it becomes the in-place form the non-selfdiag
   path uses (x86 syscall.rs:30934: truncate(path, 0) then write), so selfdiag and normal kernels behave alike, owner
   and grant rows are kept, and no `<path>.new` of the caller's is touched. Its own selfdiag-kernel test (one run).
6. (seat) C9 (trash.rs:136) is DROPPED: the index file is only used on volumes with no object identity (FAT), where
   nothing was masked, and a temp copy can fail on a full volume after the move already happened.
7. Evidence states what `put_file_atomic` costs the other stores: the whole new size is needed while the old exists;
   on a full volume the old copy is kept and the store says nothing beyond the `[fs] full` line and the toast;
   bootwit's `boot.last` unchanged means the next boot reuses its number.
8. C7/C8 (panicscreen): `put_file` kept for the panic marker (C7 dropped); only `boot.last` (C8) atomic, and only if
   the panic path's hold and heap budget cover the swap (read; if not, both stay and the evidence says so).
9. The QUEUE entry for the two streaming writers (export.rs:289, shotmask.rs:414) says this arc makes the loss
   reachable (an export over an existing name on a full volume loses the old output and leaves a partial new one) and
   that export should call fit before it starts.
10. Carried ring: the push of the replaced contents under the cap removes that file's own oldest version, counted in
    `versions_dropped`, never `versions_permitted`, also when a permit was in force (the listed drop lands first on the
    old id, then the push). `replace_fresh_keeps_the_replaced_contents_as_newest` asserts carried entries keep their
    seq and the ledger row moves to the new id. Documented: `replace_fresh` now keeps the replaced data blocks, so a
    volume fills faster.
11. `./arroyo check` ONCE on commit 4's tree (the kernel lines), LAWS line 309.
Runs (binding): the go-red test red at commit 1, then green; `cargo test --release -p unafs` once at the last commit;
the named mutation ("the removal ignores the list") once; the selfdiag test of item 5 once; the kernel FILEVERSIONS
leg (K1) once on its lane. No other mutations, no repeats.

# BUILD (round 3 conditions as built, the seat's additions, review 6's places)

Built on exec-unafsreplace, ee3215633 to b893f9da8 (the last code commit; line numbers are read there) plus the
evidence commit. The public API is final at ae566be2e.

## Conditions 1-11, where they are
1. replace_fresh's charge (`replace_fresh_need`, fs.rs:3873): data + ROOM_MARGIN_REPLACE_FRESH + every spilled
   attribute (`attr_spills`, the same encoder `create_file_with_attrs_inner` uses) + the new inode's extent spill (its
   inline room after inline attributes, at worst one extent per data block) + the carried ring's store + the parent
   directory's rewrite. `room_threshold_per_verb` sweeps a base with a 240-char-name directory at >= 0.9 of the
   reserve; "no NoSpace after a landed permitted drop" holds there (asserted per run).
2. The empty prefix with the op still short: `debug_assert!` (fs.rs:3380), NoSpace, nothing removed, no loop.
3. SEAT: a chunked write (`chunk_span` split it) REFUSES a permit: only replace_data, replace_fresh and the unsplit
   write_data (`whole`, fs.rs:3291) carry one. Round 3's "sized for the whole data.len()" for the split path is
   DROPPED. Test: `split_write_refuses_a_permit`.
4. `drop_versions` -> `DroppedVersions { map_change: i64, data_free_change: u64, removed }`; the negative map_change
   case: `drop_versions_map_change_can_be_negative` (a snapshot pins the removed blocks).
5. SEAT: selfdiag.rs:150-151 is the in-place form (truncate to 0 or create, then write_all_at), as x86 `path_write_as`;
   `tests selfdiagtrunc` (selfdiag.rs tail) checks the object id, the owner and `grants:` rows and an untouched
   `<path>.new`.
6. SEAT: trash.rs:136 (the trash index) is NOT moved: the index file is used only on volumes with no object identity
   (FAT), where nothing was masked, and a temp copy can fail on a full volume after the move already happened.
7. What put_file_atomic costs the stores it now serves (bootwit :176/:192/:216, prefs :196, shell :572, panicscreen
   :474, bthid :2489, export :314, quarry ops :1307): the whole new size is needed while the old file still exists
   (`<path>.new` is written and read back first). On a full volume the old copy is KEPT and the store says nothing
   beyond the `[fs] full` line and the toast. bootwit's boot.last unchanged means the next boot reuses its number
   (its witness and diag file overwrite this boot's under the same n). put_file_atomic's swap is unlink then rename
   (fs/vfs.rs:4044-4050): the old file's kept versions are released with it (place 4 below).
8. C7/C8 (panicscreen): the panic marker (:397) stays put_file; boot.last (:474) is atomic. Read: heap_free
   (panicscreen.rs:337) waits for the heap (budget hz/20) and LOCKREG's release_task (:354) frees the dying task's
   locks first; the swap adds one format! and a 24-byte read-back, inside that budget.
9. QUEUE: the two streaming writers (export.rs:289, shotmask.rs:414): row filed (QUEUE §3, UNAFSPERMIT-F1).
10. The ring cap's push under a permit: counted in versions_dropped, never versions_permitted
    (`replace_fresh_keeps_the_replaced_contents_as_newest`: carried entries keep their seq, the ledger row moves to
    the new id). replace_fresh now KEEPS the replaced data blocks, so a volume that saves this way fills faster
    (rustdoc on replace_fresh).
11. `./arroyo check` ran once, on f9ffeaef3's tree (RUNS.md).

## The seat's addition: permit_frees
`permit_frees(&mut self, &RoomPermit) -> Result<PermitFrees, FileSystemError>` (fs.rs:3555), PermitFrees
{ data_free_change, live, stale }. One function holds the arithmetic (`permit_freeable`, fs.rs:3519), called by the
pre-check (`permit_prefix`, fs.rs:3502) and by permit_frees. The drop's own commit rewrites metadata copy-on-write;
that nets to zero unless a snapshot pins the old metadata (then the drop frees less: DroppedVersions::map_change).

## Review 6: every place a kept version is removed, and who says yes
| place | site (HEAD) | this round |
|---|---|---|
| (1) room drop, every leg incl. the split op's fresh_hold leg (64e44bd3b fs.rs:3227 `own`) | nospace_room fs.rs:3353 | COVERED: removes only listed versions, only inside a permit |
| (2) the 10 % bound (64e44bd3b versions.rs:444-448) | deleted | removes nothing; P2's :3525 is replace_data_once (corrected in R2-13) |
| (3) the ring cap of 8 | version_keep versions.rs:432 | COUNTED (versions_dropped), NOT covered: QUEUE row UNAFSPERMIT-RINGCAP |
| (4a) whole ring released with a replaced-fresh inode | replace_fresh_once -> versions_carry versions.rs:488 | COVERED: the ring is carried, nothing released |
| (4b) whole ring released with an unlinked inode, and through put_file_atomic's unlink-then-rename | unlink fs.rs:4568 -> release_inode fs.rs:4625 -> versions_release versions.rs:512 | NOT counted, NOT covered: QUEUE row UNAFSPERMIT-UNLINKRING |
| (5) restore_version | versions.rs:348 (keeps the replaced contents through version_keep) | the bound is gone; the ring cap as (3): QUEUE row UNAFSPERMIT-RESTORECAP |

## Not done in this round
- The stale-seq test: written in the review round below, and red on the old code.
- FINDING, the fresh charge is not tight. Measured on the review files' volume (512 blocks, a 6-block doc with one
  6-block version; `replace_fresh_on_the_review_volume_never_drops_then_refuses`): the op itself fits from 7 free
  blocks, its charge is 12. So a permit is refused, with nothing removed, on a volume up to 5 blocks (20 KiB) short of
  the charge although the save would have fitted. The charge is taken before the drop, so it also counts the ring
  entry the drop would remove, and it charges metadata against the room above the reserve although metadata may spend
  the reserve. Kept as measured (it errs to "nothing removed"); a tighter charge needs its own measurement.

## Review of 1272959a1: what changed
- L2: `permit_pick` (one pass, a version that frees nothing is skipped) and `drop_cost` (metadata blocks whose refcount
  is above 1) replace `permit_prefix` / `permit_freeable`.
- L1: `StreamOut` (fs/vfs.rs): stream to `<out>.new`, swap a whole file in, remove the partial on failure. Used by the
  export, the shot mask and `cp -f`. Quarry's copy takes a free name (`unique_name`) and never overwrites.
- L4: `put_file_atomic` CANNOT keep the ring: its swap puts a new inode under the name. `MountTable::save_file` goes by
  the crate's `replace_data` (same inode, one transaction) on UnaFS and falls back to `put_file_atomic` elsewhere. Used
  by TextEdit, the shell's `write` and the EDL save. `mv -f` moves another inode over the name and cannot use it: QUEUE
  UNLINKRING-SAVE proposed the crate's `rename_over`: built, next section.
- Stale seq: `seq_floor` = (root generation + 1) * 2^20, taken by the ledger rebuild and by `version_keep` when the
  ledger is lost. No format change. OPEN: a volume from before SR154 (no versions flag) with a lost ledger and an empty
  ring looks like a fresh one, and its count starts at 1.
- The link: `_start` was declared as a fn (fs/bootdisk.rs) and as data (prof.rs, mmu_wxn.rs); LLVM renamed one when
  they met in a codegen unit. One declaration now.

## UNLINKRING-SAVE: every save keeps the history
- Crate: `rename_over` shares `rename`'s body (`rename_once`), `replace_fresh`'s carry (`versions_carry`) and the room
  permit (`nospace_room`). Its charge (`rename_over_need`) is metadata counted as data, so a permit is refused early
  rather than spent for nothing.
- DECISION, the moved file's own ring (`mv -f` of a file with versions): merged with the replaced file's, oldest number
  first, under the one cap of 8. Dropping it would remove versions without a yes (R141).
- The merge can remove up to 9 versions at once without a yes, counted: QUEUE UNAFSPERMIT-RINGCAP.
- DECISION, access rows (review N2, N4): when the replaced file has an owner, the name keeps its `owner` and `grants:` rows
  exactly, whoever owned the file moved in, and they are set inside the swap's transaction. Otherwise replacing Alice's
  document with Bob's makes Bob the owner of her history and lets his grantees read it.
  A replaced file with NO owner row is the exception: the moved file keeps its own rows. Its history was public already,
  and dropping the moved file's owner would publish a private file by moving it.
- A move never takes the moved file from its owner (review C1): when the moved file has an owner and the name would give it
  another, the person asking must be that owner, or the kernel at its console. A write grant on it is not enough. The write
  checks of both files are asked as the person too, so a read-only grant does not replace a file.
- The read check on the replaced file is asked as the logged-in person (`vfs::asker`), not as the kernel the shell and the
  Linux layer write as. What changes at the join with exec-pathauth / exec-quarryprincipal is listed at that function.
- DECISION, who makes history (review N3, `vfs::Keep`): a person's save does. A Linux program adds at most one version per
  open (shared by duplicates, forked children and mappings of that open) or rename, and only to a file that already has
  versions. Before, the Linux layer's 4 KiB writes made one version each: 32 KiB rewritten in place pushed out all eight.
  O_TRUNC spends the open's version whether or not there was anything to keep. Exports and shot masks keep none.
  The cost: the first Linux edit of a document saved only once keeps no copy of it.
- System stores that opt out (`put_store_atomic`): bootwit.rs x3 and panicscreen.rs (a new file or number per boot is
  their history), prefs.rs x3 (rewritten at every change of a setting), bthid.rs (a replaced link key must not stay
  readable), video/settings.rs (a report remade on request), video/quarry/ops.rs (an opened version's scratch copy).
  The trash index is written on FAT only and has no versions.
- The accounts store: on a FAT boot volume it is a FAT file. On an x86 UnaFS root it is `/system/USERS.DAT`, beside the
  bonds' `/system/BTBOND.DAT` (fs/sysleaf.rs). There it keeps no history only because `sysleaf::publish` unlinks the live
  leaf before its rename; the reason it must stay so is written at that function. (This page said "FAT only" before.)
- `put_file` (unlink, then create) still drops a history. Its callers are fixtures, records under names nothing holds
  (sonde.rs), selfdiag's and panicscreen's own artifacts, and temps.
- On FAT nothing changed: no versions there, the two-step swap stays, and the Linux rename(2) over a file still refuses.
