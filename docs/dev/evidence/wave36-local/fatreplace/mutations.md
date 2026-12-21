# FATREPLACE mutations (each run: `UNAOS_QEMU_FULL=1 ./arroyo test-fat sf 300`, the same lane as the witness)

The first four (M1-M4, below) were applied to `unaos/crates/kernel/src/fs/fat/replace.rs`. From R12 on, some
mutations are in `unaos/crates/kernel/src/fs/fat.rs` (R12 P1; R14 P1, D1a, B1, B2, S1, S2, S3); each table names the
function it mutates. The scripts (`exec/scratch/fatreplace/mut/apply.py`, `apply14.py`) apply one mutation, and the
good files are restored afterwards, checked by `cmp`.
Each must turn the witness red. The excerpt files hold each run's KELF line and its FATREPLACE lines.

| id | mutation | witness | what went red |
|---|---|---|---|
| M1 | publish through a deferred write: `publish_if` does not write the slot, and the slot is written only after the old chain's free | `cases=13 … mixed=41 … desc_mixed=2 … stale_refused=0 clobbered=2 … -> FAIL` | first bad case `mode=1 k=12 answer=replaced medium=chain-freed`: the swap answered Replaced while the next reader found the entry naming a freed chain |
| M2 | skip the compare in `publish_if` (`if false && !slot_matches(..)`) | `… mixed=0 … clobbered=2 … -> FAIL` | in both concurrent-grow legs the swap overwrote a descriptor-style grow that landed before the publish |
| M3 | free the old chain before the publish (`free_chain(old.first)` at the head of `publish_if`) | `publish_at=12 cases=13 … mixed=41 … desc_mixed=2 … clobbered=2 … -> FAIL` | first bad case `mode=1 k=12 answer=unsure medium=chain-freed` |
| M4 | `write_grow`'s publish without its compare (`publish_dirent_if`) | `… mixed=1 … desc_reverts=2 stale_refused=0 … -> FAIL` | the stale descriptor's grow republished the old chain over the swap (the reader leg's replace no longer reads NEW) |

The un-mutated tree on the same lane gives `… mixed=0 reader_mixed=0 desc_mixed=0 desc_reverts=0 stale_refused=1
clobbered=0 … -> PASS ::` (README.md).

M1 and M3 report `cases=13`, not 52, because the case loop counts only cases whose reset succeeded. Once the
mutated swap had left freed chains named, `put_file`'s resets failed, and each failed reset was counted as mixed.

The four runs were made on the replace commit (816ffc5fc, before the create path was added). The create path adds no
line to the four mutated sites (`publish_if`, `free_chain`, `publish_dirent_if`).

## R12: all eight on the tip a08e83b94, the same lane

A mutated file is restored by copy after each run, and the tree was clean before each one. The excerpts are
`r12-mutation-<id>-excerpt.log`. Every run's witness ends `-> FAIL ::`.

| id | mutation | red on |
|---|---|---|
| M1 | deferred publish | `mixed=41 … contended=interleaved nametie=false fence=false`, first bad `mode=1 k=12 answer=replaced medium=chain-freed` |
| M2 | swap compare skipped | `clobbered=2 … nametie=false` |
| M3 | old chain freed before the publish | `mixed=41 …`, first bad `mode=1 k=12 answer=unsure medium=chain-freed` |
| M4 | `write_grow` without its compare | `mixed=1 desc_reverts=2 stale_refused=0 …` |
| L1 | `vol_lock` always grants | `contended=interleaved`, and nothing else |
| G1 | the name dropped from the publish compare | `nametie=false`, and nothing else |
| R1 | `seq_read` never re-runs | `fence=false fence_attempts=1`, and nothing else |
| P1 | x86 `with_fat_lock` without `FAT_MUTATION` | `xclaim=bad xclaim_dup=50`, and nothing else |

The un-mutated tip, the same lane, the same build line: `… contended=blocked nametie=true fence=true fence_attempts=2
xclaim=ok xclaim_claims=800 xclaim_dup=0 spacer=true … -> PASS ::` (README).

## R13: C1 on the tip 336ba82a5, the same lane

| id | mutation | red on |
|---|---|---|
| C1 | put back the re-run in `publish_staged` (`if choose(&slots).map(\|c\| c.short) != Some(staged.short) { return Ok(PublishNew::NoRoom); }`) | `… spacer=true stagechoice=false … -> FAIL ::`, every other counter as in the PASS |

The script is `exec/scratch/fatreplace/mut/c1.py`. The good file was restored by copy afterwards, and the tree read
clean.

## R14: every mutation on the tip 44529177a (code 9a7300fc9), the same lane

Each run applied one mutation by `exec/scratch/fatreplace/mut/apply14.py`, ran the lane once, and restored the good
files by copy (checked by `cmp`); the tree read clean before each run and after the last. The runner waited for no
`qemu-system` and at least 6 GB free before each run, but other seats' QEMUs started during some runs, so these runs
did not all hold one QEMU at a time. Excerpts: `r14-mutation-<id>-excerpt.log` (the KELF line, the `[fatreplace]`
lines and the witness). Every field listed is the one that differs from the PASS; the rest read as in the PASS.

| id | mutation | red on |
|---|---|---|
| M1 | deferred publish | `mixed=1 desc_mixed=1 stale_refused=0 contended=unfinished fence=false dirrace=lost-answer lostpub=nocb stalewriters=ok,setup,ok caller=trash:bad` |
| M2 | swap compare skipped | `clobbered=2 nametie=false` |
| M3 | old chain freed before the publish | `mixed=41 desc_mixed=2 stale_refused=0 clobbered=2 contended=unfinished nametie=false fence=false dirrace=lost-answer lostpub=nocb stalewriters=ok,setup,ok` |
| M4 | `write_grow` without its compare | NOT SHOWN: the run stalled early in the boot (serial log 723 lines, `completion verdict 'truncated'` at 300.8 s), no witness line. Not re-run (no repeat runs, R113). M4 was red at a08e83b94 (R12 table above). |
| L1 | `vol_lock` always grants | `contended=nowait` |
| G1 | name dropped from the publish compare | `nametie=false` |
| R1 | `seq_read` never re-runs | `fence=false` |
| P1 | x86 `with_fat_lock` without `FAT_MUTATION` | `xclaim=bad` (xclaim_dup=90) |
| C1 | `publish_staged` re-runs the choice | `stagechoice=false` |
| D1a | `dir_lock_body` without `DIR_MUTATION` | `dirrace=lost-entry lostpub=nocb stalewriters=ok,setup,ok` |
| D1b | no read-back before the old chain's free | `lostpub=chain-freed stalewriters=ok,setup,ok` |
| K1 | volume slot keyed by the source's name | `alias=split` |
| B1 | `claim_run` without its rollback | `claimfault=diverged` |
| B2 | `set_fat_entry_inner` without its rollback | `claimfault=tail` |
| S1 | `create_slot_write` without its free re-check | `stalewriters=erased,ok,ok` |
| S2 | both delete compares off | `stalewriters=ok,erased,ok` |
| S3 | `move_entry` without its source re-check | `stalewriters=ok,ok,moved` |

`stalewriters=…,setup,…` under M1/M3/D1a/D1b: leg (b)'s setup failed on the state the earlier mutated legs left; it is
red, but it is not leg (b)'s own compare that shows it.

Reading the R14 table (R14 review item 7): L1 (`contended=nowait`) is one run, and one run cannot separate the
mutation from a contender that simply never reached the slot in time; it shows the leg's field, not the cause. K1
(`alias=same` -> `split`) shows the slot keying function only, not a write that landed unordered.

## R15: M4 once at the code tip 1bdb6fe2d, the same lane

M4 had no red at 44529177a (that run truncated). It was run once at 1bdb6fe2d (`exec/scratch/fatreplace/run15b.sh`:
apply by `apply14.py M4`, one lane run, restore by copy; the tree read clean after). No other `qemu-system` was
running at its start. Excerpt: `r15-mutation-M4-excerpt.log`.

| id | mutation | red on |
|---|---|---|
| M4 | `write_grow`'s publish without its compare | `mixed=1 desc_mixed=1 desc_reverts=2 stale_refused=0 reader_leg_lost=4 claimfault=tail`, first bad `reader leg: replace` -> FAIL |

M4 went red, as a mutation should. `claimfault=tail` also went red under M4; its cause was not examined. The M4 build
log carries two `rustc --explain E0133` notes; the kernel built and booted, and the notes were not examined.

Not re-run this round: the other sixteen R14 mutations. C1's pattern no longer applies at 1bdb6fe2d (the duplicate
scan moved inside the DIR hold, review item 4); it was not re-targeted.
