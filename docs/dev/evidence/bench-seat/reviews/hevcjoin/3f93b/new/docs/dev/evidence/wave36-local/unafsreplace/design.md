# UNAFSREPLACE (SAFE-SAVE-PLAN step S2) — design

Branch exec-unafsreplace, base exec-keeper d63dae472. All line numbers below are read at d63dae472.

## ALIGN

- The ONE place that holds this capability: the UnaFS crate, `unaos/libs/fs/unafs` (`src/fs.rs` for the two verbs,
  `src/versions.rs` untouched in shape, `tests/replace_logic.rs` new). No second implementation anywhere.
- Who calls it later: the kernel's native UnaFS backend (`unaos/crates/kernel/src/fs/unafs.rs` / the VFS UnaFS adapter),
  at step S3, and nothing else. `tools/unafs` may call it later; not in this step.
- No line lands outside the crate except the docs this rule set requires in the same commit: the blueprint storage sheet,
  `docs/dev/OS/09_FILESYSTEM/unafs-records.md` (it lists the callers of `allocate_data` and the ops that unwind, both
  change), one LEDGER row SR10243, and the evidence under `docs/dev/evidence/wave36-local/unafsreplace/`. No kernel
  file, no ABI, no app, no on-disk format change.
- Governing rows:
  - LAWS §3 "The blueprint is the front gate": an invariant changes only by an arc that says so and edits the sheet in
    the same commit. LAWS §8 THE SECOND MEASURE (R131): this design is measured before the first edit; the commit body
    carries the MEASURE line. LAWS §5 "Verification comes from execution": every claim below is held by a host test that
    runs the real crate; each named hazard is shown red by mutation. LAWS §3 "Never `git stash`", "Nothing durable
    lives in a round's scratch" (evidence goes to `docs/dev/evidence/`).
  - BP-storage-6 (on-disk version 7; every bump INCOMPAT): kept. No record, field, flag or stamp is added; the verbs
    write only through the existing encoders (`write_inode`, `rewrite_data_inner`, `index_apply`, `version_keep`).
  - BP-storage-11 is the row that describes whole-file writes TODAY: preferences are written as `.new` through
    `MountTable::put_file_atomic`, read back, then swapped by unlink + rename. That is the kernel's path and S2 does not
    change it: the row stays true after this commit and is NOT edited here. It is edited in the S3 commit that moves the
    kernel's whole-file writers onto these verbs (the swap then becomes one `replace_data` / `replace_fresh`), in the same
    commit as that behaviour change. This commit adds §5 "Ruled, unbuilt / open" a line naming that owed S3 edit.
  - BP-storage-24 (an overwrite is never the only copy; what makes a version): CHANGED in this commit — `replace_data`
    with `keep_version` makes one version of the replaced contents; `replace_fresh` releases the old inode's versions as
    `unlink` does. This WEAKENS the row's headline for these verbs, said outright: `replace_data(keep_version = false)`
    on a versioning mount, and `replace_fresh` over an existing name, leave the new contents as the only copy (the
    caller asked for it: the plan's `/system` stores keep no old password hashes).
  - BP-storage-25 (DISKRESERVE: data blocks may not take the metadata reserve; a failed mutation unwinds): CHANGED in
    this commit only in its caller list — the replaced contents' blocks are DATA blocks (`alloc_data_block`), and both
    verbs unwind through `txn_guard`.
  - A new row BP-storage-29 states the two verbs' invariant and names `tests/replace_logic.rs` as what holds it.

## 1. How it works today (measured)

Transaction core (`src/fs.rs`):
- `txn_guard` :1573-1582 — runs one public op; on `Err`, if the refcount epoch moved or the inode map grew AND something
  is staged (or the map grew), `txn_unwind` :3448-3475 reloads root, imap, refmap from the committed root on disk and
  clears the held set. With autocommit off this discards everything staged since the last commit.
- `maybe_commit` :1120-1125 commits only when autocommit is on.
- `commit` :1132-1148 → `commit_inner` :1256-1262 (on error `txn_unwind`) → `commit_body` :1267-1284:
  `commit_stage` :1291-1411 (0b: every held block written :1302-1314; 1: imap dirty leaves relocated to fresh blocks;
  2: refmap relocates its own leaves; 3: leaves and nodes serialized and written; the new `RootRecord` with generation
  +1), then the barrier `flush` :1281, then `commit_flip` :1415-1436: ONE 512 B `write_slot` into the INACTIVE slot
  (`src/root.rs:240-248`, through `write_sector_in_block`), `flush`, and only then the RAM bookkeeping (root, slot,
  freeze). `read_active` (`src/root.rs:216`) mounts the newer slot whose magic, FNV checksum and non-zero generation
  hold (`from_sector` :183); a torn slot is `None` and the other slot wins.
- Split commit: `stage` :1442-1474 (steps 0-3 captured, not written), `StagedCommit::write_staged` :544-550 (blocks +
  flush), `flip` :1480-1501 (Lost / Landed / Restage / the one root write). `has_staged` :1504-1506.
- Allocation: `alloc_block` :1555 (metadata, may spend the reserve), `alloc_data_block` :1561-1564 (refused at the
  reserve, `refmap.rs:479`). K8a: `RefMap::allocate` (`refmap.rs:429`) hands out only blocks free in the FROZEN view
  too, so a block released in a transaction is never reused before the flip that lands the release (fs.rs :2172-2174).
- `write_fresh` :1585-1598: with `hold_fresh` on the block is held in RAM (`hold_block` :455, spill past
  `FRESH_HOLD_MAX` = 2048 :408), else written to the device at once (to a block free in the committed tree).
- `write_inode` :1755-1776: CoW of the inode block (fresh block, release of the old one and its spill index).

Truncate — `truncate_data` :2219 → `txn_guard` → `truncate_data_staged` :2223-2227 → `nospace_room` →
`truncate_data_once` :2229-2285: equal size returns at once with NOTHING staged (:2231-2233); grow writes zeros through
`write_data_inner` then `maybe_commit`; shrink: `file_block_map`, versions held when `versioning` (:2248-2249),
blocks past the end released, a partial tail CoW'd with `alloc_block` (:2267), `version_keep`, `write_inode`,
`versions_bound`, then `maybe_commit` (:2284) — the commit is INSIDE `truncate_data_once`.

Write — `write_data` :2098 → `txn_guard` → `write_data_staged` :2107-2116: `chunk_span` :2126-2141 picks the part;
`nospace_room` runs `write_data_inner` + `maybe_commit`; `chunk_done` :2146. `chunk_span` chunks (one `CHUNK_BLOCKS` =
1024-block part per staged commit, `OpAgain` to the driver) iff hold on, autocommit off, len > 4 MiB, `!has_staged()`
(:2130) and the write extends the file (`offset >= size`, :2136). `write_data_inner` :2030-2093: versions kept iff
`versioning && kind == File && offset < size` (:2051); every touched block CoW'd with `alloc_data_block` (:2073);
`emit_extents`; `write_inode`; `versions_bound`.

Create — `create_file` :2476 → `add_entry` :2699-2736: refuses an existing name (:2716), `create_inode_inner` :1905
(push imap id, `write_inode`), name facts, `index_apply`, parent rewritten (`rewrite_data_inner` :3662-3675 →
`allocate_and_write_extents` :3696-3729, `alloc_block`), `maybe_commit`. `create_file_with_attrs_inner` :2612-2648
(used by `create_files_batch`) folds the attributes into the FIRST inode write and returns their index facts.

Unlink — `unlink` :2864 → `unlink_staged` :2868-2922: entry found (`NotFound`), directory refused (`IsADirectory`);
(1) `index_apply(facts_of(inode) + name_facts)`, (2) parent rewritten without the entry, (3) large attributes, data
extents, `versions_release` (`versions.rs:491`), spill index and inode block released, `imap_clear`; `maybe_commit`
(:2910). Ids are never reused (`create_inode_inner` takes `imap.len()`).

Rename onto an existing name is refused `FileExists` (:3069-3071, :3075-3077). Not touched.

Versions (`src/versions.rs`): `version_hold` :411 increfs the current extents; `version_keep` :419 pushes the ring entry
(ring of 8, ledger row, ROCOMPAT `VERSIONS`); `versions_bound` :439 drops the lowest `seq` anywhere past 10 % of the
volume. `nospace_room` :2175-2208 on `NoSpace` with `versioning` and an own transaction drops the oldest version
anywhere and retries (autocommit: each drop its own commit; split op: the drop returned staged with `OpAgain{drop}`).

fsck (`src/fsck.rs:126`): leaks = blocks in use and unreachable; every ALLOCATED imap slot is a root (:267-325), so an
inode with no name is NOT reported; the dry run checks presence only, `fsck(true)` rebuilds magnitudes and reports
`reclaimed_blocks`.

## 2. The two verbs

### 2.1 `replace_data(inode_id, data: &[u8], keep_version: bool) -> Result<(), FileSystemError>`

`txn_guard(|fs| fs.replace_data_staged(..))`. Body:
1. `self.chunk = None` (a driver's chunk cursor never outlives into a replace).
2. `need = blocks(data) + 2`; `nospace_room(need, |fs| { fs.replace_data_once(id, data, keep)?; fs.maybe_commit() })`.
3. `replace_data_once`:
   a. `inode = read_inode(id)`; `Directory` → `IsADirectory`; any kind but `File` → `NotFound` (system objects, symlinks
      are never replaced through this verb). `data.len() > volume_bytes()` → `NoSpace`.
   b. `map = file_block_map(&inode, blocks(inode.size))` (bounded; hostile extents err).
   c. versions: `keep = keep_version && (inode.size > 0 || !inode.chunks.is_empty())`; `held = version_hold(&inode)`
      when `keep` (references taken before anything is released). `keep_version` decides for this op whatever the
      mount's `versioning` flag says; an empty old file keeps no version (as `restore_version` :357).
   d. THE WRITE first: `chunks = allocate_and_write_extents_as(data, Data)` — the existing CoW allocator, generalised by
      one parameter so the replaced contents' blocks are DATA blocks (`alloc_data_block`, refused at the reserve); the
      directory/attribute callers keep `alloc_block`. Never chunked: the verb does not go through `chunk_span`.
   e. THE TRUNCATE after it, in RAM only: every non-zero `map` block released (`free_block`), counted as `released`. No
      commit. Writing before releasing keeps the reserve check exact (`allocate_data` reads the current view's free
      count, which would include released-but-frozen blocks; measurer's finding 3), as `rewrite_data_inner` does.
   f. `inode.chunks = chunks; inode.size = data.len(); stamp_data`; `version_keep(&mut inode, held, released)` when
      kept; `write_inode`; `versions_bound` when kept.
   The inode id, its attributes (`owner`, `grants:*`, every other row), its index facts and every directory entry are
   unchanged: only `chunks`, `size`, `mtime/ctime` and (kept) `versions` change. One commit (`maybe_commit` in the
   closure) or, split, one staged commit.

Why not `truncate_data` + `write_data`: `truncate_data_once` commits inside itself (:2284) — the hazard the plan names
(an empty file between two commits); and on an EMPTY old file the truncate stages nothing (:2231-2233), so in the split
path `write_data`'s `chunk_span` would chunk a write over 4 MiB (`!has_staged()` holds) and a cut between chunks would
leave a PREFIX of the new bytes. The direct body above has neither: one transaction, no chunking path.

### 2.2 `replace_fresh(parent_id, name: &str, attributes: &BTreeMap<String, AttributeValue>, data: &[u8]) -> Result<u64, FileSystemError>`

`txn_guard(|fs| fs.replace_fresh_staged(..))`; `self.chunk = None`; `need = blocks(data) + 3`; `nospace_room` around
`replace_fresh_once` + `maybe_commit`; returns the new id (0 only when a split op returned early for a version drop,
`take_again()` = `Some(drop)`: the driver lands the drop and reruns, the rerun returns the id). `replace_fresh_once`:
1. `parent = read_inode(parent_id)`, not a `Directory` → `NotADirectory`; `entries = ls(parent)` when `size > 0`.
2. `old = entries.position(name)`; an old `Directory` → `IsADirectory` (as `unlink`), nothing staged.
3. NEW INODE FIRST, WITH ITS ROWS: `new_id = create_file_with_attrs_inner(attributes, parent_id, name, &mut facts)` —
   the attributes (`owner`, `grants:*`, ...) are in the inode's FIRST write, before any data block exists;
   `facts += name_facts(new_id, name)`.
4. DATA: `write_data_inner(new_id, 0, data)` when non-empty (data blocks via `alloc_data_block`; no version: size 0).
5. INDEX: old present → `removes = facts_of(old_inode) + name_facts(old_id, name)`; `index_apply(&removes, &facts)`.
6. THE LINK: `entries[old].inode_id = new_id` (kind File), or a new entry pushed and sorted; parent rewritten
   (`rewrite_data_inner`).
7. RELEASE, AFTER THE LINK (old present): the old inode's large attributes, data extents, versions (`versions_release`),
   spill index and inode block, and its imap slot — `unlink_staged`'s step 3 moved VERBATIM into a helper
   `release_inode(&inode, id)` that `unlink_staged` now calls at the same point (same operations, same order: unlink's
   I/O is byte-identical). Step 1 of unlink (the facts) is likewise one helper `unlink_facts(&inode, id, name)`.
std builds publish a `FileEvent` `Replaced:<name>` on `system/fs/change` after the commit, as `unlink` publishes
`Unlinked` (fs.rs:2912-2919). One transaction, one commit: the old link with the old inode, or the new link with the new inode — never neither, never
both (the only directory record naming `name` is rewritten once). Name absent: create-with-contents, the new file is
never visible empty.

### 2.3 Inside a split op (the kernel's HOLD 1: autocommit off, `hold_fresh` on)

Both verbs write nothing to the medium (every block held, under `FRESH_HOLD_MAX`), stage once, flip once. `nospace_room`'s
`own` (:2180) is true when nothing was staged before the verb, so a full versioned volume's drop is returned as its own
staged commit (`OpAgain{drop}`) exactly as `write_data` does; the replace itself is the next, single, staged commit.
Data above ~8 MiB spills held blocks to the device (`held_direct`), still unreferenced until the flip (K8a): same
atomicity, more I/O under the lock; S3 must know.

## 3. Versioning and the reserve inside the verbs

- `replace_data`, `keep_version = true`, old non-empty: exactly one new version, newest, `size`/`mtime` the old ones,
  `kept` = the old file's block count; subject to the existing bounds (ring of 8 drops the file's oldest; the 10 %
  volume bound drops the lowest `seq` anywhere — a version larger than 10 % of the volume is dropped at once, as for
  `write_data` today). `keep_version = false`: no new version; the file's existing versions stay. `keep_version = true`
  on a mount with `versioning` off still keeps the version, and so (through `version_keep`) creates the ledger row and
  sets the existing ROCOMPAT `VERSIONS` bit (`versions.rs:432`): a pre-SR154 reader then mounts that volume read-only.
- `replace_fresh`: the new inode has none; the old inode's are released with it (as `unlink`).
- Reserve: the replaced contents' blocks are data (`alloc_data_block`); inode, directory, catalog, maps may spend the
  reserve. Under K8a the old blocks stay allocated until the flip, so a replace needs room for the NEW contents while
  the old still exist: a file can be refused `NoSpace` though the new bytes are no larger than the old. On `NoSpace`
  with `versioning` on and versions enough to make the room, `nospace_room` drops the oldest version anywhere (each drop
  its own commit; the file's contents untouched) and retries; otherwise `NoSpace`, nothing committed, `txn_guard`
  unwinds (the committed tree, its free count and every file unchanged; `no_space_kind()` says Reserve or Full).

## 4. Failure table (write k of N fails; "old" = the committed tree before the call)

Autocommit path (the verb's own blocks go to the device during the op, then the commit):
| where k falls | ErrBefore | ErrAfter | Cut before / after / torn | remount shows | verb returns |
|---|---|---|---|---|---|
| a data/inode/dir/index block (op) | write refused → op `Err` → `txn_guard` unwinds | block landed (free in old) → `Err` → unwind | device stops → `Err`; unwind reload fails → allocator poisoned (instance only) | old | `Err` (instance generation unchanged) |
| a map leaf/node (commit steps 1-3) | `commit_inner` unwinds | same | same | old | `Err` |
| the root slot (commit step 5) | slot not written → unwind → old | slot landed → `Err` → unwind reloads NEW | before: old; after: new; torn: the slot is garbage, the other slot (old) wins | old / new / old / new / old (ErrBefore, ErrAfter, CutBefore, CutAfter, Torn) | `Err`; after ErrAfter the instance's `root_generation()` has moved (it reloaded the new root): the caller can tell |
| k = N (no fault) | — | — | — | new | `Ok` |

Split path (driver = the kernel's `splitwrite::run` shape): the op writes nothing; `write_staged` failing makes the
driver commit whole through the mount device (`holds_staged` → `commit`), which with a one-shot fault then lands NEW
and returns `Ok`; a cut there leaves old. The flip's slot write behaves as the root row above.

Invariant held by every row: the medium's newest valid root names the old tree or the new tree; every block a cut
transaction wrote is free in the old tree (no leak: free count equal to the old tree's); no reader of the old root reads
a changed block (nothing reachable is overwritten). The verb's `Ok` means landed. An `Err` means not landed EXCEPT when
the failure hit at or after the root slot write — then the caller's instance shows the new generation when it could
reload, and when the device died it cannot know ("unsure", S3's third answer).

Refusals (nothing staged, nothing unwound beyond what `txn_guard` already does): `NotFound` (no inode / not a file),
`IsADirectory`, `NotADirectory`, `NoSpace` (after the version drops above).

## 5. How it is shown (`tests/replace_logic.rs`, real crate over a RAM block device)

- A fault device (shared base image + per-run overlay of written blocks, cheap to clone) that counts block writes
  (`write_block` and `write_sector_in_block` each one) and fails write k in five ways: ErrBefore, ErrAfter, CutBefore
  (that write and all later I/O fail), CutAfter, Torn (the block lands as garbage — a root-slot write: that 512 B slot
  garbage, the other intact — then the device stops). Remount = `UnaFS::mount` on the medium.
- Per case: N from a clean run; for every k in 0..=N and every mode: fresh copy, run, remount, assert contents exactly
  old or exactly new; owner/grant rows (old for `replace_data`, given for `replace_fresh`); versions per §3 for the side
  that landed (in the full-volume cases, version-drop commits that `nospace_room` landed before the replace are
  allowed: every other file's contents stay byte-identical, its versions may lose the oldest); the verb's result consistent (Ok ⇒ new; Err with device alive and generation unmoved ⇒ old; Err with the
  generation moved ⇒ new; device dead ⇒ either, counted); every other file byte-identical (data, attributes, versions);
  `fsck(false).is_clean()`; free count equal to the old tree's (old side) or the clean run's (new side); `fsck(true)` on
  a copy reclaims 0 blocks; no allocated imap id without a name (fsck cannot see that one).
- Sizes: empty, one block, several blocks (3 blocks + 100 B), over the chunk threshold (4 MiB + 1 block + 37 B); pairs
  growing, shrinking, same size, to/from empty, to/from over-threshold; `replace_fresh` with the name absent too.
  Both paths: autocommit on, and the split path driven as the kernel does (op under hold, `take_again`, stage, write,
  flip; write failure → whole commit; Restage → commit; Lost → rerun).
- Reader: a reader plans (extents + generation) before the call; at every write k it reads the planned blocks off the
  medium: bytes are exactly old; after the call, generation unmoved ⇒ its bytes stand, moved ⇒ it re-plans and reads
  exactly new; a second replace that reuses the released blocks moves the generation, so a stale plan is always caught.
- Full volume (versioning off and on), refusals, and the old-build read (images written by the verbs read and fsck'd
  by `tools/unafs` built from d63dae472).
- Mutations (each run, red recorded, restored): M1 a truncate committed before the write in `replace_data` (the old
  blocks released and an emptied inode written and `commit()`ed ahead of step d); M2 the replace's write routed through `write_data`'s chunking entry (`chunk_span`), i.e. the guard
  that keeps it out of chunking dropped; M3 the old inode released by `unlink`'s own body (`unlink_staged`, which ends
  in `maybe_commit`) before the new link is written; M4 the fresh inode created without its attributes (no owner row).

## 6. MEASURE

Independent read-only measurer (Opus agent a491ba238c6f40bc5), given this file and the crate: `MEASURE: PASS`, with six
text defects, all fixed above: the root-slot cell (five modes), BP-storage-24's headline weakened said outright, write
before release (reserve check exact), the ROCOMPAT side effect of `keep_version` on a non-versioning mount, the
full-volume assertion allowing landed version drops, the `FileEvent` of `replace_fresh`.
