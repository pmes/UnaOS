STOPPED BY ORDER, UNFINISHED. At 2f2d2b184: no count of all my findings; of those rerun, the waiting queue is closed and the list below is left.

Read: worktree `r5/tree`, detached at 2f2d2b1845; only `libs/fs/unafs/src`, `crates/kernel/src/fs` were read. Target folder `tgt-r5`. The probes are mine: files of
rounds 3 and 4, and `queue3`, `names`, h11 of `healthy` new. Release, one job at a time, nothing booted. "Before" = 0e28f524b (REPORT-4). Outputs: `round5/`.

## What ran, and what it showed
| finding | before | at 2f2d2b184 | |
|---|---|---|---|
| false alarms, healthy volumes on an ordinary mount | 0 of 17,626 | 0 of 17,626 (same recipes and old images) | holds |
| a waiting queue called unclean | 85 of 85; by `mount_view` after a cut 150 of 150 | 0 of 85; 0 of 150 | CLOSED |
| fsck(true) with a waiting queue, then a start: blocks given back twice | always | 0 on every road (q1, r1; a failed call in a drop: 17 live instances; cuts 0 of 280) | CLOSED |
| the same after one bit in the snapshot list and accept | 681 of 681 too low, 617 overwritten | 0 and 0 | CLOSED |
| k04: one bit in a waiting queue, a plain start: a live file overwritten | 181 of 3,584 | 0 of 3,584 | CLOSED |
| w6: a snapshot with one flipped inode bit dropped: a new file lands on a live one | 33 of 1,120 | 0 of 1,120; **33 again when the look is refused** (fault 1) | NARROWER |
| x: a flipped name or number in a folder, then delete, write, replace, rename, rmdir through it | v7: others lost or changed 229; v5 check clean 219 | v7: all refused, 0 lost. v5: 199 of 2,560 (folder), 19 to 23 of 384 (root). Check clean 0 in both | v7 CLOSED, v5 NARROWER |
| y: one bit in the times trailer, no way out | 28 bits a file | 0 of 192 | CLOSED |
| z: a folder's size 0 reads as empty; the next create drops the names | yes | refused, seen, nothing dropped | CLOSED |
| n7: a name that leads to no inode, accept | refused, 2,340 | taken, 2,340, no file missing | CLOSED |
| plain repair gives back a block in use (sweep2) | 0 of 77,606 | 0 of 77,606 | holds |
| n1: accept all that is named | 22,546 unclean; 5,269 not mended so | 22,686; 4,465. No other inode lost | NARROWER |
| n5: one bit in a file, then an ordinary delete: another file lost | 55 of 4,800; with attributes 53; with versions 403 of 4,534 | 55 of 4,798; 53; 403 of 4,532 | UNCHANGED |
| n6: one bit in the root's own parent word (bytes 76 to 83) | check, repair, accept all answer an error: 63 bits | the same 63; and kind bits (8,0), (8,1) | UNCHANGED |
| n3: a deleted damaged file with versions, held for good | 411; beside a healthy file with a hole 1,422 | 411; 1,394 | UNCHANGED |
| N2: root or folder accepted while a snapshot holds the damaged record: empty until that is given up | 488 / 486 | 488 / 486 | UNCHANGED |
| w1: a change of a damaged file refused, still so after accept | 684 | 685 | UNCHANGED |
| k01: way out beside a healthy file with a hole | none | none | UNCHANGED |
| k07: owner row said to be surely absent | 40 | 40 | UNCHANGED |
| w8: a lost piece written over reads as zero | 4,092 bytes | 4,092 bytes | UNCHANGED |
| one bit renumbers a snapshot, clean | 24 of 627 | 24 of 627 | UNCHANGED |
| damaged names a repair stamps into inodes | 13,088 | 12,986 | UNCHANGED |
| f01, f02, f04, f05, g02, g03 (order of times) | fault | fault, same figures | UNCHANGED |
| w5: older volumes | 0 of 1,310,760 | 0 of 393,228, then stopped | holds so far |
w2, w4 and w9 hold as before. FAT and `meta.rs`: their text did not change since 0e28f524b, so those findings stand; not rerun.

## New at this commit
1. **A drop goes on unlooked** (`fs.rs`, `reclaim_drain_looked(false)`). When the look before a drop is not allowed (the kernel's clock hook answers no where interrupts are masked on a task) the
   blocks are given back as before the cure: w6 is 33 of 1,120 again (RUN with a hook that always answers no). By the code the same holds when the look takes over 1 s (READ, not run). Cure: `snapshot_drop` passes `true`, as a mount does; the queue then waits.
2. A mount whose look never ends in 1 s leaves the queue each time. With a hook that runs out: four starts, still waiting, no false alarm (0 of 500), and it drained at the first start in time.
   So on a volume too large for the look, that space comes back only by `unafs fsck --repair`, which the warning says. Named, not a loss.
3. One bit in the root's inode, then ordinary creates: `alive` no longer read right in 42 of 1,600, with or without a queue (`queue3`, first form). The family of n5, not of the queue. That form did not check that the first read was right, so the count is an upper bound; the output file was overwritten by a later build that failed.

## The suite and the ignored tests
**Neither the suite nor any ignored test was run at 2f2d2b184.** Their account (63 runs, 520 passed, 0 failed, 16 ignored) is untested by me. READ only, the 16: seven in `time_faults.rs` (a03, a04, a11: fault 4; b01, b04: 6; a09, b02: 9);
six heavy ones, ignored in dev only; three that measure or make something (`bench_rows`, `digest_cost_4mib_replace`, `make_the_view_volume`). b03 is no longer ignored.
At 0e28f524b: dev to its end, 506 passed, 0 failed, 17 ignored; release stopped at 43 targets, 331 passed, 0 failed.

## Not run
The suite, dev and release; the 16 ignored tests; w3 (not at 0e28f524b either); the rest of w5; `names` (every flipped bit of a folder's list, then one plain repair: does every file come back) and
the corrected `queue3` with r6 (does a damaged waiting queue ever get clean): both failed to compile, `FsckReport::first` is private there, take `summary`-like text of your own; the hook check; FAT.

## To take it up again
Nothing was deleted. Scratch `/root/unaos-bench/scratch/cloud/wave36/advtime/`: `r5/tree` and `r4/tree` (detached git worktrees at 2f2d2b184 and 0e28f524b, still registered), `r5/p` + `p.sh` (probes, `tgt-r5`),
`r5/ws` + `ws.sh` (the cut suite, `tgt-r5-ws`, never built), `r5/leg2.sh` (the rest of the leg, in order; also `round5/rest_of_the_leg.sh.txt`), `r5/leg1.log` (what ended when).
First mend the two probes above, then `bash leg2.sh`.
