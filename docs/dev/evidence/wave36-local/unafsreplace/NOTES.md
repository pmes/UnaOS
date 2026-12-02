# UNAFSREPLACE (LEDGER SR10243) — SAFE-SAVE-PLAN step S2, branch exec-unafsreplace on exec-keeper d63dae472

## What was built
- `UnaFS::replace_data(inode, data, keep_version)` and `UnaFS::replace_fresh(parent, name, attributes, data)` in
  `unaos/libs/fs/unafs/src/fs.rs`; `unlink`'s step 1 and step 3 moved verbatim into `unlink_facts` and `release_inode`
  (shared by `unlink` and `replace_fresh`, unlink's operations and their order unchanged);
  `allocate_and_write_extents_as` (the existing allocator with the block class named: file data or metadata).
- No on-disk change: no record, field, flag or stamp added.
- Design and its measure: `design.md` here (MEASURE: PASS by an independent read-only agent, six text defects fixed
  before the first edit; listed in its section 6).

## Host tests (`host-tests.txt`)
- `cargo test -p unafs --no-fail-fast`: before 276 passed / 0 failed / 1 ignored (38 result lines, rc=0); after 290 /
  0 / 1 (39 result lines, rc=0). No test that passed before fails after; 14 new, all in `tests/replace_logic.rs`.

## The enumeration (`enumeration-cases.txt`)
- 48 cases: 12 `replace_data` and 12 `replace_fresh` size pairs, each under autocommit and the split path.
- Per case: N = the clean run's block writes; for every k in 0..=N, five fault modes (ErrBefore, ErrAfter, CutBefore,
  CutAfter, Torn), each on a fresh copy, remounted and checked.
- 54,930 fault runs in all, plus 48 clean runs.
- Every run passed every check in `check` (`tests/replace_logic.rs`).
- Per case the line gives how many runs landed old and new, how many answered `Err` with the instance's generation moved
  (`err_landed`: 1 per case, ErrAfter at the root-slot write), and how many answered `Err` from a stopped device with the
  new tree (`unsure_new`: 1 per case, CutAfter at the root-slot write) or the old (`unsure_old`).
- Leaks, measured three ways on every run: fsck's dry run clean; the free count equal to the old tree's or the clean
  run's; `fsck(true)` on a copy reclaimed 0 blocks.
- Also on every run: no allocated inode without a name (fsck counts those live), and no block of the old file changed
  while the op ran.
- What the crate's existing recovery reclaims after a cut is 0 blocks in every run: a cut transaction's blocks are free
  in the committed tree.

## The reader (`a_reader_planned_on_the_old_root_reads_old_until_the_generation_moves`, and every enumeration run)
- No block of the old file changed during any op in any run (the device checks the planned blocks after every write).
- In the two-replace test the second replace changed 41 (autocommit) and 21 (split) of the stale plan's blocks after
  the generation had moved twice (the `replace_fresh` rows of `host-tests.txt`): a plan's generation check is what a
  reader needs, as the kernel's split read has.

## Mutations (`mutations-red.txt`, the diffs `mutation-M*.diff`; each applied to `src/fs.rs`, the test binary run,
the file restored, `cmp` against the saved original equal)
- M1, a truncate committed before the write in `replace_data`: 8 tests red.
  `replace_data_small_*` and `replace_data_big_*` report at k=5 ErrAfter a root that is neither old nor new with
  `doc.txt` holding 0 bytes, empty.
- M2, the replace's write routed through `write_data`'s chunking entry (`chunk_span`): `replace_data_big_split` red.
  At k=1030 ErrAfter `doc.txt` holds 4194304 bytes, a prefix of the new bytes.
  Autocommit tests stay green: chunking happens only in the split path.
- M3, the old inode released by `unlink`'s own body (`unlink_staged`, ending in `maybe_commit`) before the link:
  `replace_fresh_small_autocommit`, `replace_fresh_big_autocommit` and the reader test red.
  At k=26 ErrAfter the name is absent; the old file's blocks were reused inside the op.
  The split tests stay green: there `maybe_commit` does not commit, so the release lands with the link.
- M4, the fresh inode created without its attributes: the four `replace_fresh_*` enumeration tests red ("the fresh
  inode's rows").

## An older build reads it (`older-build-read.txt`)
- `tools/unafs` built from the clean tree at d63dae472 (before the change) read two 48 MiB images the verbs wrote
  (split path, a 4 MiB + 1 block + 37 B replace):
  - `replace_data` with `keep_version`: `ls`, `stat`, `attr-get owner` (alice, unchanged), `versions` (2 kept, the
    newest the replaced 12388 bytes), `get` (bytes equal the new contents), `get --version 0` (equal the replaced
    contents), `fsck` clean, `fsck --repair` on a copy reclaimed 0;
  - `replace_fresh` over the existing name: owner erin, 0 versions, bytes equal, `fsck` clean, repair reclaimed 0.

## `./arroyo check` (`arroyo-check.txt`)
- `cd unaos && CARGO_BUILD_JOBS=4 ./arroyo check`, whole, to its end, at 70567155d with a clean tree: rc=1.
- 98 of 98 kernel cfg legs rc=0; GATE-BRACES balanced; userspace x86_64 (15 crates) and aarch64 (11) OK; 23 of 25 gates green.
- Every red is one the brief names as inherited:
  - GATE-HOSTTESTS: gneiss_pal `audio_track`, two tests whose fixture downloads failed (curl exit 22);
  - GATE-FAMILY (+current +release +sample);
  - GATE-ROOTS (crates/user-linux-rust);
  - gates `status` and `deps`.
- The root-workspace host suite stops at that first failing binary, so the unafs tests were run separately (above).

## What S3 must know
- Read in `design.md` sections 2-4 and in the LEDGER row SR10243.
