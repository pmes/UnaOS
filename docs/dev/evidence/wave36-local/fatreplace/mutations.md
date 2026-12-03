# FATREPLACE mutations (each run: `UNAOS_QEMU_FULL=1 ./arroyo test-fat sf 300`, the same lane as the witness)

Each mutation is applied to `unaos/crates/kernel/src/fs/fat/replace.rs` alone. The script
`exec/scratch/fatreplace/mut/apply.py` applies it, and the good file is restored afterwards, checked by `cmp`.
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
