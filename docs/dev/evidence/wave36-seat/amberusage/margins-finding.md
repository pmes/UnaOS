# Per-operation margins: what the lib does (AMBERTRUE SR1381, measured; nothing built)

Measured at exec-rmbp-amberusage 075d3b7af, unafs as at 99a98dab6 (unafs/src untouched).
Probe source: `probe-margins.rs.txt`. Output, verbatim: `probe-margins.txt`.

## What was measured
For each operation, a fresh 8 MiB unafs volume on a MemDevice (in memory, built by the probe) was filled to an
exact free-block count. The probe then tried the operation with versioning off and on, and recorded the
smallest free count at which it lands.

- Append, overwrite and truncate-grow of k blocks all land with **exactly k blocks free**, for k = 1, 4, 10
  (with versioning on, and for append and truncate-grow with it off too). Overwrite with versioning off
  lands with even less (k = 4 at 1 free, k = 10 at 4 free), because it reuses the file's own blocks.
- The file's own metadata comes out of the safety reserve, not out of `free`.
- At this base, unafs has `write_data` and `truncate_data` only. `replace_data` and `replace_fresh` do not exist
  here (they appear at 64e44bd3b), so Replace and ReplaceFresh were not measured.

## What it means
- `write_data`'s `+1` (fs.rs:2109) and `truncate_data`'s `+2` (fs.rs:2225) are not where the allocator refuses.
  They are `nospace_room`'s give-up test (fs.rs:2175): the lib tries dropping kept versions only when
  `free + room >= need`.
- So `fit` with margin 1 is **conservative by one block, never optimistic**. At free = k it says
  "short by 1" and the lib lands. It never says the job fits when the lib would refuse it.
- The margin matters only to whether the lib will **try dropping versions** at all, which is the full-save answer.
- The T3 test (SR1358) matched the lib's drops because, for those version sizes, the two thresholds coincided
  (k - free = 3 vs k + 1 - free = 4, with cumulative returns 1, 2, 4).

## Owed: USAGE-MARGINS (not built; no change to fit or full_save arithmetic in SR1381)
To be built on unafs's pub consts and the permit road at the bench's measured sha. The starting design:
- **(a) FIT:** the job fits iff data blocks <= free. The per-op margin is not added to the verdict. The answer carries
  "the file system may also want n blocks of its own room (its write check)" as an AtLeast note.
- **(b) FULL-SAVE:** versions are dropped only if `free + every version's room >= data + margin(op)` (the lib's
  precheck). The default is the oldest-first prefix whose return reaches `data - free`. It is refused
  ("the file system will not make room") when `free + all room < data + margin`. The per-op margins are
  Write 1, Truncate 2, Replace 2, ReplaceFresh 3, held once and replaced by unafs's pub consts. Write and
  Truncate are proven against the lib; Replace and ReplaceFresh stay AtLeast until the lib that has them is the base.
