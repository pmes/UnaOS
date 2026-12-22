# BIGWIN evidence (LEDGER SR10276)

| file | what it is |
|---|---|
| x86.txt | the clean x86 `wc` lane at the final code tip: fixture lines, every `[wc-d] verify` FAIL that remains, FAIL lines by fixture |
| pi.txt | the Pi image at the final code tip, booted by hand in raspi4b |
| x86-earlier.txt | earlier runs: 686e3db05 (39 verify FAILs), ac3081988 and ac8f51ec5 |
| gored.txt | the red runs: one with eight mutations, then the isolated ones |
| typecheck.txt | rc and feature list of every set at the final code tip |

## Departures from DESIGN.md and CONDITIONS-REST.md

1. The entry's pending-to-shown exchange and the wm row's swap happen under one `WINDOWS` hold (condition 1 has them apart):
   with a gap, two presents racing could install a run already freed.
2. All runs live on one list with a state (live, leaving, retired); there is no second list for retired ones.
3. One sweep of a slot's runs at teardown replaces per-path frees: what a killed task left is found by slot.
4. Condition 10's `PACE_PENDING` is `PACE_LOCK_PENDING`: the first name was taken.
5. Pacer copies are freed under both of their locks, without the quiet and in-flight steps: a lock's holder is the only reader.
6. When a lock is not free at the close, the pair's charge moves to the kernel's books at once and the `held` line is printed
   then; the design waits for the wedge latch.
7. Each pacer copy names the surface it is of, so a pass with another snapshot reads the surface itself.
8. A refused pacer pair is said once per window.
9. The resize rule went into BP-video-8, not BP-video-7 (that row is the window cap).
10. The fixture line gained `pacer=` and `edge=`; there is no `SKIP(no-wc)` line, because without `wc` the test is not registered.
11. A region with no hole says `reason=window`, not `reason=cap`; `[surf] retire held` has a fourth cause, `present-inflight`.
12. aarch64 stores checksum 0 for a CREATE2 present (not summed: the read would be outside a hold).
13. `on_panel` (not in the design): a CREATE2 window is clamped to the panel at create, tile and swap.
14. A syscall buffer inside a CREATE2 surface answers -EFAULT on both arches.
15. The leg that ran out of quiet moments prints `inflight=unjudged(no-quiet)`; condition 4 words it `fail(no-quiet)`.
16. Legs `quiet`, `inflight` and `kzero` run on x86 only.
17. Condition 14's text change in the sbrkceil design (a scratch file outside this worktree) was not made.
18. B1's una-abi comment edits outside the tail block were not made (the task allowed the tail only).
