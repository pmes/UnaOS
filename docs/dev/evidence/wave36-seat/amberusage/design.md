# AMBERUSAGE design (SR1357, SR1358) — exec-rmbp-amberusage @ 99a98dab6 — executor amberusage (Opus)

## ALIGN
(a) CODEX §2 handlers and what they are FOR. MATRIX (Files, "Finder", Spatial Asset Manager) owns the file
browser, so the live "by size" VIEW of the folder or volume a person is browsing is a Matrix view mode
(R140, R141 "yes matrix is the handler"). AMBER BYTES (Disks, The Block, WIDENED by R139: CODEX and README
clauses proposed below) owns the VOLUME side: the volume's totals, the hidden parts (kept versions, snapshots,
the file system's own overhead, the reserve), the full-save answer (R138), the fit check (R141 point 2) and
the free-up-space plan. Midden/Trash: the Trash is trash_core (BP-storage-14, owner Matrix): not touched, only
read and routed to.
(b) BP-shape-2 / BP-handlers-4 / R104: ONE no_std + alloc core, `usage_core`, at `unaos/libs/fs/usage_core`
(not amber_core: amber_core is the zero-dep block-layout core (GPT/MBR/FAT32 plans) the kernel installer
links; usage is a file-system-level capability that needs matrix_core's Volume seam, type_core's kind table,
trash_core's Trash path and, optionally, unafs; putting it in amber_core would give the installer's core
four deps it has no use for). Callers: HOST: handlers/amber_bytes (`amber usage`, `amber fit`) and
handlers/matrix (the Finder's by-size view, over its own StdVolume). ON UNAOS: Quarry (kernel
`video/quarry/*`, CHARTER Matrix, the file browser a person uses on UnaOS today) gains a "by size" view mode
linking usage_core (feature `unafs`) over the root mount, and the kernel's save / replace road (the bench's,
R138 S3) calls `usage_core::fit` / `full_save`: both OWED, no kernel file in this arc. Lines OUTSIDE the
core, each a platform arm: (1) `impl usage_core::Held for matrix::volume::StdVolume` (std::fs metadata:
st_blocks, (dev, ino), mtime: host file access); (2) amber_bytes `src/usage.rs`: argument parsing, opening
an image file into a `unafs::FileDevice`/MemDevice, printing text, encoding the PNG (pixel_core's encoder),
and the event script runner of the CLI; (3) matrix `src/usage.rs`: turning the face's `Effect::Trash` /
`Effect::Reveal` into the Finder's existing verbs (`Finder::run_verb(FsVerb::Delete, path, None, confirmed)`
/ `Finder::list(parent)`). Every behaviour (walk, sums, attribution, treemap, hit-test, drill, selection,
list pane, candidates, plan, full-save, fit check, words, painting) is in the core and tested on a core-only
face. The UnaFS adapter is NOT face-only (the host image path and the kernel both need it): it lives in the
core behind feature `unafs` (`usage_core::unafs_walk`).
(c) Rows kept, each checked against the diff: BP-shape-2 (one core, both rings; usage_core is no_std +
alloc, root workspace member, no kernel link yet — the link is owed with Quarry's mode), BP-shape-4 (no board
names), BP-shape-9 / BP-handlers-2 (charters from CODEX + R139/R140/R141, not READMEs), BP-shape-10 (deps: all
in-tree cores; no crates.io dep added), BP-shape-11 (GPL/LGPL headers), BP-handlers-1 (manifest unchanged:
CODEX is proposed, not edited), BP-handlers-4 (the shape kept: one core, host + UnaOS faces; CHANGED by adding
"Amber Bytes / Matrix `usage_core` (AMBERUSAGE SR1357)" to its list IF the line budget allows — the sheet
is at 119 lines and edits are in place; else proposed), BP-handlers-5 (no preference stored: the view's mode
and thresholds are arguments; a remembered mode is owed to Principia, `matrix.usage.mode`), BP-storage-14 (the
Trash is read and routed to trash_core's one road, never a second delete), BP-storage-21/24/25 (READ only:
`free_blocks()` usable, `reserve_blocks()`, the versions' ring/ledger; nothing in unafs/src changes),
BP-storage-6 (no format change). Changed: none in storage.md; handlers.md Amber Bytes row (§3) by exact
substring + the BP-handlers-4 list clause.
(d) LAWS governing: §0 (charter before code; invent nothing: R138-R141 quoted, Peter's open questions brought
back not guessed), §3 (one arc, files the brief names, never stash/push/rewrite; Never trash: nothing removed
except inside tests on images/trees the test built), §4 (executor builds and proves its own fixture; host only),
§5 (verification by execution: closed forms, go-red per table, a pipe never launders a verdict), §8 (Peter is
asked what the glass looks like: the frames and variants are the question).

## Rulings in force
R138 (ask, default = oldest versions), R139 (Amber Bytes shows usage graphically, helps free space, outdated
first), R140 (live, fully interactive, part of the file browser; a still only for tests / the seat), R141
(unattended writers never remove versions; a big job checks BEFORE it starts and the person is asked once
with the usage view a step away; "2 is the key ... be helpful!"; removing a kept version always needs a person
saying yes). R104 (core inserted beside host faces), R131 (measure first), R130 (no paternalism: the person
chooses; nothing hidden).

## Measured at the cut (99a98dab6)
- `amber_core` (unaos/libs/sys/amber_core): zero deps; GPT/MBR/plan/verify/recover/FAT32; Cargo.toml says
  callers kernel install/gpt.rs, tools/una-card, amber_bytes. handlers/amber_bytes: lib (bus, disks, layout,
  ops, policy, signer), bins `amber_bytes` (forensic) and `amber` (list/plan/apply/verify/recover/bus);
  deps amber_core + unafs (default-features=false). README: "deliberately not a file manager"; its safety
  rule: destructive paths need an explicit interlock (`--force`, signed plan, `--yes-i-mean-it --allow`).
- Matrix: `matrix_core::Volume` (lib.rs:76: list / stat / read; `Entry{name,kind,size}` logical size only) is
  THE I/O seam both rings implement (host `handlers/matrix/src/volume.rs` StdVolume; UNA.ELF
  `crates/user-una/src/tree.rs` PathVolume over SYS_PATH_*); `matrix_core::tree::list_dir` / `genesis` walk
  it; `Ignore::none()` (ignore.rs:48). matrix_core does NOT size a folder (logical size per file only, no
  totals, no blocks): the usage walk is an EXTENSION of its Volume seam, not a second walker of a second seam.
  The Finder (finder.rs) has no selection and no vessel draws it (README "Vessel view (design — not yet
  wired)"); its delete interlock: `Finder::delete(path, confirmed)` (finder.rs:339) answers `NeedsConfirm`
  until `confirmed`, then the ONE Trash (`TrashStore::trash` = `trash_core::trash` over `VaultTrash`,
  trash.rs), refused with no vault; never a hard delete. On UnaOS a person browses files with Quarry (kernel
  `video/quarry.rs` + `video/quarry/*.rs`, 15,783 lines, CHARTER Matrix, views: iconview, columns,
  millercols, attrcols; `ops.rs` op_delete/op_copy/op_restore_version/op_open_version).
- unafs pub READ API used (no unafs/src change): `UnaFS::{resolve_path, ls, read_inode (Inode: kind, size,
  chunks, large_attributes, mtime, versions bytes), inode_block, stat, free_blocks, reserve_blocks,
  map_block_total, superblock.block_count, snapshot_index, open_snapshot -> SnapshotView{ls, read_inode},
  version_ledger, versions, get_attribute}` and `unafs::fs::versions::decode_ring` (pub: the ring's extents).
  The refcount map is private (no pub per-block refcount): references are RECONSTRUCTED from every holder
  (live chunks + large attrs, each version's extents, each snapshot's reach).
- trash_core: `trash_dir(home)`, `entries(fs, home)` (id, name, orig, when, by) over its `TrashFs` seam.
- Probe (scratch crate, path-dep on unafs at the cut, 8 MiB MemDevice, BLOCK_SIZE 4096, 2048 blocks,
  reserve 64; logs probe.log / probe2.log, copied to evidence):
  * unlink plain 3-block file: free +4 = 3 data + 1 inode block.
  * unlink 4-block file with 2 versions: free +7 = |live ∪ v1 ∪ v2| = 6 distinct blocks + 1 inode block
    (v1 kept=1, v2 kept=1; the union, not the sum of `kept`, is what unlink returns).
  * DROPSPLIT (hold_fresh on, autocommit off): a write on a full volume returns `again = {drop: true}` with
    ONLY the oldest-version drop staged; stage / write_staged / flip lands it: the pub-API way to remove
    exactly the oldest version and observe it alone. `free_blocks()` SATURATES at 0 inside the metadata
    reserve (fs.rs:1049), so the first run read +1 for a 2-block version: an exact test starts at
    free_blocks() >= 1 (filled to one free block, not into the reserve).
  * FINDING for the bench (R141 point 1): with versioning on, an unattended appending fill on a full volume
    silently removed another file's kept version (nospace_room on the autocommit path, fs.rs:2175): exactly
    what R141 forbids. Not this arc's file; handed back.
  * Snapshots: create cost 4 blocks; unlink of a file a snapshot pins: free −5; snapshot drop: +13. A
    snapshot pins every block it reaches, metadata included, through the PRIVATE `snapshot_blocks`
    (fs.rs:3268): its exact return is not computable from the pub API (STOP item S1).
- Ledger-check at the cut: `GATE-LEDGER: RED — 2960 finding(s) across 5 file(s), 3734 rows`.
- handlers.md is at 119 lines (cap): no new row; the Amber Bytes §3 row and BP-handlers-4 edited in place.

## STOP items for the seat (rule before PASS, or PASS with my default)
S1 SNAPSHOTS. Exact "space returned" on a volume holding snapshots needs a pub read fn the lib lacks:
`pub fn snapshot_blocks(&mut self, generation: u64) -> Result<Vec<u64>, FileSystemError>` (the existing
pub(crate) set, by generation) — or `pub fn refcount(&mut self, block: u64) -> u32`. MY DEFAULT (no unafs
edit): snapshots are a part counted from their DATA reach (blocks only a snapshot's files hold); their pinned
metadata stays inside "overhead (incl. snapshot-pinned metadata)"; on a volume with snapshots every
candidate whose blocks a snapshot also reaches is marked `Returns::Pinned{by: gen}` (frees nothing until
that snapshot goes), and "drop snapshot S" is `Returns::AtLeast(n)` (its data-only blocks), excluded from the
smallest-set arithmetic of the full-save answer and the fit check (which use only exact figures). Every
figure carries its exactness; nothing claims a number it cannot prove.
S2 HOST TOTALS. std has no statvfs (no libc dep in matrix/amber_bytes): `amber usage <folder>` on the host
sums the folder exactly (in the host's st_blocks units) but cannot state the VOLUME's used/free; the
sum-to-used identity is asserted on UnaFS images (and on UnaOS). MY DEFAULT: no new dep; the host folder view
says "volume totals: not read on this host"; the fit check on a host folder answers from the caller's
`free` if given, else `Unknown`.

## The core: `usage_core` (unaos/libs/fs/usage_core), no_std + alloc, forbid(unsafe)
Deps: matrix_core (Volume, Kind, join), type_core (kind class from `by_extension`), trash_core (`trash_dir`),
una-abi (trash-time key literal, already trash_core's dep); optional `unafs` (default-features=false) under
feature `unafs`. Dev-deps for tests: unafs (std, MemDevice), pixel_core (PNG pin).
Modules, each with a one-line CHARTER doc ("CHARTER: Amber Bytes — shared-core (R139); the by-size view is
Matrix's face (R140)"):
1. `held.rs` THE WALK SEAM: `pub trait Held: matrix_core::Volume { fn held(&mut self, path) -> Option<Facts>;
   fn totals(&mut self) -> Option<Totals>; fn hidden(&mut self) -> Hidden { Hidden::default() } }`.
   `Facts{id: u64, mtime: u64, size: u64, own: Blocks, versions: Vec<Version>, trashed_at: Option<u64>}`;
   `Blocks::Runs(Vec<(u64 start, u64 len)>)` (UnaFS: physical runs, so shared blocks are seen) or
   `Blocks::Count(u64)` (host: st_blocks in `unit` bytes; hard links deduped by id). `Version{seq, mtime,
   size, kept, runs}`. `Totals{unit, block_count, free, reserve}`. `Hidden{snapshots: Vec<SnapReach>, meta_min}`.
   `MemHeld` fixture impl in the core (as matrix_core's MemVolume), for core-only tests and the 1M-entry budget test.
2. `unafs_walk.rs` (feature `unafs`): `UnaFsHeld<'a, D>` over `&mut UnaFS<D>`: Volume via `ls`/`read_inode`;
   Facts: own = live `chunks` ∪ `large_attributes` + the inode block (`inode_block`), a directory's own = its
   entry-list chunks + inode block; versions from `decode_ring(&inode.versions)`; `trashed_at` from
   `get_attribute(una:trash-time)`; totals from block_count / free_blocks / reserve_blocks; hidden: snapshots
   via `snapshot_index` + `open_snapshot(..).ls/read_inode` data reach, `meta_min = map_block_total`.
3. `model.rs` THE USAGE MODEL. `build(vol, root, &Budget) -> Result<Usage, Refusal>`. Attribution, exact and
   stated: every physical block is attributed ONCE, by holder priority: the live file (or directory) >
   that file's versions newest-first > a snapshot (lowest generation) . UnaFS has no cross-file sharing (no
   reflink: measured, a file's blocks are held only by its own inode, its ring and snapshots), so one
   `attributed` bitmap of block_count bits (block_count/8 bytes, inside the budget) decides it in one pass.
   Parts (labelled, the whole volume): Files (the tree), KeptVersions (per file and summed), Trash (the subtree
   at `trash_core::trash_dir(home)` for every `/home/<u>`: its own cell, never inside the home's folder cell),
   Snapshots (data reach only, S1), Overhead (= used − attributed: inode maps, refcount maps, btree / catalog
   nodes, roots, snapshot-pinned metadata; asserted >= `meta_min`), Reserve (`reserve_blocks`), Free. Identity
   ASSERTED (debug and a returned `check()`): Files + KeptVersions + Trash + Snapshots + Overhead + Reserve +
   Free = block_count, with used = block_count − free − reserve; at the reserve (free_blocks() = 0, saturated)
   the model says `at_reserve` and the identity is reported as an inequality, never as exact.
   BUDGET: `Budget{max_entries, max_nodes, top_n, max_depth, max_bitmap_bytes}`; the walk counts every entry
   (sums exact) but RETAINS at most top_n children per folder (by blocks, ties by name) and max_depth levels;
   the rest is one `Everything else (k items)` node whose size is the exact sum. `Refusal::Budget{seen, limit}`
   is returned BEFORE allocating past a limit (entries counted before push; the bitmap size checked before
   `vec!`); `Refusal::Walk(path)` for an unreadable root. Memory: retained nodes x size_of::<Node>() + bitmap +
   one directory listing; measured and reported (heap need for the UnaOS face).
4. `class.rs` COLOUR CLASS: `Class{Folder, Media, Documents, System, Other, Versions, Trash, Snapshot,
   Overhead, Reserve, Free, Smaller}` from type_core's MIME (`image/ video/ audio/` = Media; `text/`,
   `application/pdf`, office types = Documents; ELF / `/apps`, `/lib`, `/system` = System). AGE: `Age{Days7,
   Days30, Days365, Older, Unknown}` against a caller `now` (never a core clock). The face maps classes to
   palette_core tokens (ACCENTS / SURFACE / LINE rows), no literal colour in the core beyond those tokens.
5. `treemap.rs` THE GEOMETRY: squarified treemap (Bruls, Huizing & van Wijk 2000, RECALLED from memory, no
   network) into an integer rect. Children ordered by (blocks desc, name). Exact tiling: rows are cut at
   ROUNDED CUMULATIVE boundaries (each edge = round(prefix_sum x span / total)), so adjacent cells share edges,
   cells are pairwise disjoint and their areas sum to the rect exactly. Tolerance: |cell area − share x
   rect area| <= (cell w + cell h) px (one px of rounding per edge), asserted. Minimum cell: items whose share
   is below `min_px` x `min_px` merge into one "Smaller items (k)" cell whose area is their exact share.
   Aspect: worst aspect ratio per level measured on the fixtures and PINNED (squarified's promise is
   empirical, not a bound: say so). Stability: (i) identical tree -> identical layout (pinned); (ii) a change
   inside folder X moves no cell outside X's rect unless X's own share moves; measured max sibling-edge shift
   for a 1 % change pinned on the fixture; no stronger claim. `hit(x, y) -> Option<Path>`; nested layout to
   `depth` levels (a folder cell shows its children inside a 1 px frame and a label band when tall enough).
   Hidden-part variants: `Show::Inline` (versions drawn inside their file's cell, Trash/Snapshots/Overhead as
   volume-level cells) or `Show::Separate` (the hidden parts as their own top-level cells) or `Show::Off`.
6. `candidates.rs` OUTDATED FIRST: ranked `Candidate{what: Path / VersionRef / TrashItem / Snapshot, kind,
   why: Why{Oldest version (age), In Trash since, Large and not opened since (caller threshold), Snapshot age},
   returns: Returns{Exact(blocks) | Pinned{by} | AtLeast(blocks)}, undo: Undo{Restorable (Trash: restore) |
   No (version drop, empty Trash, unlink)}}`. Kinds computed truthfully: kept versions oldest first (lowest
   seq anywhere: the lib's own order, ledger `(oldest_seq, inode)`), Trash items (oldest trashed first),
   snapshots (S1), large files not modified for `min_age_days` with size >= `min_blocks` (BOTH caller
   arguments, no core constant). LEFT OUT, said in the hand-back: duplicates (needs content hashing, a
   platform cost: proposed as size-then-hash owed with its cost), caches (no rule in the tree names a path a
   cache: matrix_core's BUILD_NOISE names build output `target`/`.git`/`node_modules`, not caches; "rebuildable
   build output" proposed as a kind for Peter). "Returns" is EXACT by simulation: `plan(&[CandidateId]) ->
   Plan{steps: [(id, returns_cumulative)], total, irreversible: [ids]}` decrements a per-file reference
   multiset in the given order and counts blocks reaching zero (a version's blocks shared with a newer version
   free only when both go; a file with versions returns |live ∪ ring| + 1 inode block, NOT its size alone).
   NOTHING is removed by the core; the plan is data.
7. `fullsave.rs` THE FULL-SAVE QUESTION (R138, a person's own direct save only, R141 point 3):
   `full_save(&Usage, need_blocks) -> SaveAnswer{short_by, default: Vec<VersionRef> (the smallest oldest-first
   prefix whose cumulative exact return >= short_by), removes: [(path, seq, age)], enough: bool, alternatives:
   [Option]}`; the doc and type say a person must choose (`SaveAnswer` has no "apply").
8. `fit.rs` THE FIT CHECK (R141 point 2, "the key"): `fit(&Facts or &Totals, Job, &Options) -> FitAnswer`.
   `Job{need: Need::Bytes{bytes, files} | Need::Unknown, margin_blocks (caller), other_volume: bool}`; need in
   blocks = Σ ceil(bytes/unit) + files (one inode block each: measured) + 1 (the lib's own write margin,
   fs.rs:2109 `need = blocks + 1`) + margin_blocks. Answer: `Fits{free_after}` | `Short{need, free, short_by}`
   | `Unknown{free}`; OPTIONS ordered as a person would want gone first: Empty the Trash (exact, can undo item
   by item until emptied: no), Remove kept versions oldest first (exact, the age of the oldest; never
   automatic: R141), each large old item the model found (named, exact), Use another volume (when the caller
   says one exists); `smallest: Option<Vec<usize>>` = the smallest combination of options (by count, then by
   space removed) that makes the job fit, computed exactly over the ≤ 2^k subsets with k ≤ 16 options (k is
   bounded by top-N; past 16 the greedy order is used and said); `missing_after_all` = how much would still be
   missing after everything removable is gone (the honest "this will not fit here"). COST: totals-only O(1)
   (no walk: callable before every job); options need a Usage (built once by the view; the caller passes
   it or gets the "open the usage view" option). `words(&FitAnswer, units) -> Words{title, body, options}`:
   plain-language lines pinned in tests ("This needs 2.1 GB. 1.4 GB is free: 700 MB more is needed.",
   "Emptying the Trash frees 900 MB, enough on its own.", "Nothing here frees enough: 300 MB would still be
   missing. Use another volume."). A grown-mid-job estimate is R141 point (1): the writer stops; partial output
   is each job's (owed per handler, below).
9. `face.rs` THE INTERACTIVE VIEW, a state machine driven by Input-style events (the timeline_core::view /
   vug-view shape: core state + `Layout` + `hit` + paint into an RGBA canvas): `Face::new(usage, w, h)`;
   `Face::input(Input) -> Vec<Effect>` with `Input{Move{x,y}, Press{x,y,button,mods}, Release{x,y},
   Key(Key{Enter, Back, Esc, Up, Down, Space, Delete, Char(c)}), Resize{w,h}}`. Behaviour, all in the core:
   hover shows what a part is and holds (the status line: name, class, size held, share, age; for a file with
   versions: "plus N kept versions, M blocks"); click selects (Cmd/Ctrl toggles, Shift adds a range in the
   list); double-click or Enter on a folder drills in; Back/Esc or the breadcrumb drills out; the FILE LIST
   PANE (right) lists the current folder's children by size with bars, and ONE selection set drives both
   panes (selecting in one selects in the other: R140's pairing, recalled from WinDirStat / Disk Inventory X
   / GrandPerspective / DaisyDisk / Baobab / SpaceSniffer, no network); `c` opens the candidates panel
   (outdated first) for the current folder or volume; `m` cycles the mode (by kind / by age); `h` cycles the
   hidden-parts variant; Delete on a selection emits `Effect::Trash(paths)` (never removes: a request the face
   routes to Matrix's interlocked road), `r` emits `Effect::Reveal(path)`, `v` on a file with versions emits
   `Effect::Versions(path)` (the list the face shows from the model). `paint(&Face, &mut Rgba, Option<&mut dyn
   Text>)`: a minimal RGBA fill/frame painter in the core (two fns over a byte buffer; timeline_core's Canvas
   is the media core's and layout_core::boxpaint is the CSS engine's rounded-box painter: linking either into
   a file-system core drags a domain in for two rect fills; I name this so the seat can rule it), colours from
   palette_core tokens, labels only through the caller's `Text` hook (no font in the core; the pinned PNGs are
   label-free, so their sha does not depend on a host font).

## Faces (outside the core: the platform arms only)
- handlers/amber_bytes: `src/usage.rs` + bin `amber` verbs: `amber usage <folder|image.unafs> [--depth N]
  [--top N] [--old-days D --min-mb M] [--plan id,id] [--png out.png --script "events"]` (text: the tree with
  sizes and bars, the hidden parts, the candidates with exact returns, `--plan` printing the removal plan;
  NEVER removing: no `--apply` in this arc, the README's interlock rule); `amber fit <image|--free B> --need B
  [--files n] [--margin blocks]` printing the words. Image adapter = usage_core feature `unafs`. Folder adapter
  = matrix's StdVolume (amber_bytes gains `matrix` and `usage_core` path deps; matrix pulls bandy/gneiss_pal:
  compile weight stated, no new crates.io dep), PNG through `pixel_core::png::encode` (the in-tree encoder).
- handlers/matrix: `src/volume.rs` gains `impl usage_core::Held for StdVolume` (st_blocks x 512 in unit 512,
  (dev, ino) id, mtime; totals None: S2); `src/usage.rs`: `UsageView{face, finder}` binding the face to the
  Finder: `Effect::Trash(paths)` -> `Finder::run_verb(FsVerb::Delete, p, None, false)` (answers
  `NeedsConfirm`: the existing interlock) and only a person's confirm re-issues with `confirmed: true`;
  `Effect::Reveal(p)` -> `Finder::list(parent_rel(p))`. README: the by-size view mode section.
- UnaOS face (OWED, no kernel file): Quarry's "by size" view mode (a `video/quarry/sizeview.rs`, CHARTER
  Matrix — shared-core) linking usage_core with `unafs` over the root mount under the read hold
  (`with_unafs_read`), events from Quarry's router into `Face::input`, `Effect::Trash` into `fs::trash::trash`
  (the one body, BP-storage-14), pixels from `usage_core::face::paint`, labels through `video::text`. Not an
  AMBER.ELF: the tree's pattern for the file browser on UnaOS is Quarry (kernel app file, charter Matrix);
  Amber Bytes' volume pane (Settings > Storage) shows `fit`/totals/candidates from the same core. Heap need
  measured on the fixture and on a synthetic 1,000,000-entry MemHeld walk under the default budget.

## Tests (host; default thread count)
usage_core (tests/*.rs, core-only + feature unafs):
T1 sums: fixture UnaFS image built in the test (a home with documents, a media folder, a big old video, a
Trash with items, files with kept versions, one snapshot in a second fixture): parts sum to block_count
exactly; overhead >= map_block_total; folder totals = Σ children; go-red: a mutated attribution (versions
counted twice) fails the identity.
T2 returns ARE free-block deltas, on the lib's own API in the test: unlink a plain file, a file with versions
(|live ∪ ring| + 1), each Trash item and `trash_core::empty` (via matrix's Vault/trash_core in the test), and
the OLDEST version through DROPSPLIT (filled to free_blocks() = 1, not into the reserve): `free_after −
free_before == candidate.returns` for each; go-red: a candidate computed from `kept` sums instead of the
union fails on the versioned file. Snapshot fixture: `Pinned` and `AtLeast` checked against the measured
−5 / +13 shape (the inequality the model claims holds).
T3 full-save: the core's default set == the versions the lib actually drops for a save needing N on the
fixture (DROPSPLIT rounds observed one by one), and frees >= N; smallest prefix (dropping its last member
no longer suffices).
T4 fit: fits exactly (free_after 0); short by one block; one option alone suffices; smallest combination of
two; none suffices (missing_after_all exact); Unknown; the words for each case pinned verbatim.
T5 treemap: every fixture level tiles the rect (Σ areas = w x h, pairwise disjoint, assert), area tolerance,
worst aspect pinned, hit(centre) == cell for every cell, "Smaller items" area exact, determinism, the 1 %
stability shift pinned; go-red: a float-rounded tiler (edges not from cumulative sums) leaves a gap.
T6 face: a scripted event sequence (hover the video, drill into media, select two in the treemap and see them
selected in the list, toggle one from the list, open candidates, Delete -> exactly one Effect::Trash with the
selection, drill out, mode by age, hidden parts separate) asserts the state after every event.
T7 budget: 1,000,000-entry MemHeld refuses BEFORE allocating past max_entries (allocation counted by a
counting allocator in the test), and with a sufficient budget retains <= max_nodes with exact
"Everything else" sums; heap high-water reported.
T8 no_std: `cargo build -p usage_core --no-default-features` for a no_std target is not available on this
host-only seat; instead a `#![no_std]` crate attribute + a test that the crate compiles with `default-features
= false` from a no_std dev crate (`tests/no_std_check`), go-red: a `std::` path inserted fails it. (If the
seat prefers, the bench's `./arroyo check` covers it at the kernel link: owed.)
T9 PNG pinned: the fixture's frame 01 (by kind, label-free) encoded with pixel_core's encoder, sha256 pinned.
amber_bytes tests/usage_cli.rs: `amber usage` on a built image prints the identity line and the candidates;
`--plan`; `amber fit` words; `--png` writes the pinned PNG; nothing on the image changes (sha256 before ==
after).
matrix tests/usage_view.rs: StdVolume Held on a tempdir tree (hard link counted once); the face's Delete
routed to `Finder::run_verb(Delete, confirmed=false)` == `NeedsConfirm`, and with confirmed on a vault the
test built the item lands in the Trash (trash_core) — the only removal, on the test's own vault.

## Evidence (docs/dev/evidence/wave36-seat/amberusage/)
design.md, probe logs, baseline and after test name lists, gates.log, ledger-check before/after, frames
`frame-01-open.png` … `frame-07-drillout.png` (the scripted interaction, one line each in frames.md), variants
`variant-kind.png`, `variant-age.png`, `variant-hidden-separate.png`, heap.txt. PNGs are files, not published.

## Files and the shape of each change
- NEW unaos/libs/fs/usage_core/{Cargo.toml, README.md, src/{lib,held,unafs_walk,model,class,treemap,
  candidates,fullsave,fit,face,paint}.rs, tests/*.rs}.
- ROOT Cargo.toml: one member line `"unaos/libs/fs/usage_core"` beside its siblings; Cargo.lock as cargo writes.
- handlers/amber_bytes/{Cargo.toml (usage_core, matrix, pixel_core path deps), src/usage.rs, src/lib.rs
  (`pub mod usage;`), src/bin/amber.rs (the two verbs), tests/usage_cli.rs, README.md (the widened charter
  clause per R139 + the verbs)}.
- handlers/matrix/{Cargo.toml (usage_core dep), src/volume.rs (the Held impl), src/usage.rs, src/lib.rs
  (`pub mod usage;`), tests/usage_view.rs, README.md (the by-size view section)} — this widens the brief's
  file list per the seat's R140 message; named here for the PASS.
- docs/dev/LEDGER.md: rows at the table end (SR1357 core, SR1358 faces), owner `rmbp (Amber Bytes)` /
  `rmbp (Matrix)`, status `fixed-unflown — ...`; docs/dev/blueprint/handlers.md: the Amber Bytes §3 row and
  the BP-handlers-4 list, by exact substring, no new line; evidence dir.
- NOT touched: unafs/src, trash_core/src, matrix_core/src, CODEX, RULINGS, exec-branches.txt, any kernel or
  unaos/crates file.

## Commit split
SR1357 `usage: AMBERUSAGE — the usage core: model, hidden parts, outdated-first plan, full-save answer, fit
check, treemap and the interactive face` (usage_core + root member + lock + its tests + ledger row + handlers.md
BP-handlers-4 clause). SR1358 `amber_bytes, matrix: AMBERUSAGE faces — amber usage / amber fit and the
Finder's by-size view over the one core` (the two handlers, READMEs, evidence, frames, ledger row, the Amber
Bytes §3 row). Both carry the MEASURE line; gates and ledger-check before each.

## Proposed clauses (hand-back; CODEX is Peter's file)
CODEX §2 Amber Bytes Technical Role: "**The Block.** Partitioning (GPT), Formatting, Block-level recovery; and
where a volume's space went: its usage drawn as a picture, the hidden parts (kept versions, snapshots, the
file system's own share), the check before a big job and the help to free space, outdated things first (R139,
R141)." CODEX §2 Matrix: unchanged text; the by-size view is a mode of its Finder (R140). README (amber_bytes):
replace "It is deliberately **not** a file manager" with "It is not a file manager (Matrix is): it answers
where a volume's space went and what freeing it would return, and the file browser shows that answer as its
by-size view (R139, R140)."

## Owed (named, not built)
Quarry by-size mode + kernel link (UnaOS face); the callers of `fit` (exact calls in the hand-back): the
kernel replace/save road (the bench's, R138 S3) and its nospace_room unattended-drop finding (R141 point 1),
Stria `nle_export::export` / `export_as` / `export_png` (handlers/stria/src/nle_export.rs:502/516/552), Matrix
`Finder::copy` / `Finder::mv` (finder.rs:261/302) and Quarry `ops::op_copy` (quarry/ops.rs:188), Geode's
kernel backup (`fs/geodew.rs` `plan` -> `write`, which already measures its exact length: the first caller),
Aether downloads (handlers/aether/src/chrome/downloads.rs), Vug's Make output; each job's partial-output rule;
S1 pub fn; duplicates (size-then-hash, cost to be measured); Principia key for the remembered view mode;
the `--apply` interlock arc.
