# UNAFSPERMIT (SR10262) — DESIGN, to be measured before any code

Status: design only. No code until an independent read-only measure passes (LAWS: MEASURE). Base: exec-unafsreplace
at the UNAFSCONTRACT5 tip. Rulings: R138, R139, R141 (docs/dev/RULINGS.md at 71a6c63b5), R143 (a tree is tested once).
Cloud material read by ref, nothing fetched: `origin/exec-rmbp-amberusage` (ba1bd9326) —
`docs/dev/evidence/wave36-seat/amberusage/finding-unattended-drop.md`, `design.md` (STOP S1), and
`unaos/libs/fs/usage_core/src/{fit.rs, fullsave.rs, unafs_walk.rs, model.rs}`.

## ALIGN (what the code does today, read at this branch)

P1. `nospace_room` (src/fs.rs:3222) wraps `write_data_staged` (:3157), `truncate_data` (:3330), `replace_data_staged`
    (:3482) and `replace_fresh` (:3585). On `NoSpace`, with `self.versioning && own`, it unwinds, calls
    `version_drop_oldest` (versions.rs:486, the oldest version ANYWHERE, lowest `seq`), commits that drop
    (autocommit) or stages it with `take_again` (split), and runs the op again, up to `RING_MAX` (8) times. Nothing
    reads who the writer is. This is the cloud's finding (probe1: an appending fill removed another file's version).
P2. `versions_bound` (versions.rs:444) runs after every kept version (fs.rs:3137 write, :3386 truncate/replace,
    :3525 replace_fresh, versions.rs:368 restore): while the rings keep more than `version_bound_blocks()` (10 %),
    it drops the oldest version anywhere. Also unasked.
P3. `version_keep` (versions.rs:423) drops the SAME file's oldest entry when its ring passes `RING_MAX` (:429-433).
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
  fn); fsck.rs:323 and the two fs.rs callers follow the rename.
- `RoomPermit` and `with_room_permit` go into the API gate (tests/contract_api.rs): `with_room_permit` as Mutate,
  `snapshot_blocks` as Read; `RoomPermit` joins RESULT_TYPES so a `pub` field or a constructor other than
  `versions` is red (G-plants: a `pub versions` field; a `Default` derive; a `pub fn all()`).
- No new `FileSystemError` variant: refusals are `NoSpace`, which every caller already maps.

## Where the permit is enforced (in the crate; no caller can skip it)

E1. `nospace_room`: the retry loop also requires a permit in force with at least one listed version still kept;
    `room` = blocks those listed versions hold (not the whole ledger); it drops through E3, never
    `version_drop_oldest`.
E2. `versions_bound`: drops only through E3, so without a permit it removes nothing (the bound becomes a reported
    figure, `version_bound_blocks()` vs `version_census()?.kept`). STOP item T1 below.
E3. One removal site, `drop_permitted_in(ledger) -> Result<bool, _>`: the lowest-`seq` listed version still in its
    ring is removed (`ring.remove(i)` at its index, its extents decref'd, the ledger row reset, `txn_versions_dropped
    += 1`). `version_drop_oldest` and `drop_oldest_in` are deleted, so no path removes an unlisted version.
E4. `version_keep`'s ring cap (P3) is unchanged in this round: STOP item T2.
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

None required for the rule: the kernel holds no permit, so every kernel writer gets `NoSpace` where it silently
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
- T1 (STOP, Peter's): with no permit the 10 % bound removes nothing, so versions may grow past it until a person's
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
