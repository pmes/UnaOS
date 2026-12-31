# WALK-LOADS-BY-BYTES (LEDGER SR1550): the walk aims below its share and is bounded by bytes

MEASURE: PASS — a measured overshoot of the control (19 of 166 calls over the share on an idle box) and its cure.

## As built

- demux_core walk.rs: `Demuxer::walk_bytes(to_ns, loads, max_bytes)` stops after the Cluster that brings the call's bytes
  to `max_bytes`. A Cluster is read whole, so a call passes its budget by at most that one Cluster. `walk(to, loads)` is
  `walk_bytes(.., u64::MAX)` ("no limit": every spans_walk pin unchanged). `walked_bytes()` is the record's span (a
  contiguous prefix). The core stays clockless and no_std (`cargo check -p demux_core` rc=0).
- stria nle/walk.rs: `Sources::walk_source_bytes` (a Busy asked again spends only what is left); `walk_source` is its
  no-limit form.
- stria media/walkgate.rs (named tail block): `WALK_AIM_PERCENT` 80, `walk_aim(share)`, `walk_budget(per_byte_ps, aim)`.
  The gate measures time per byte by the per-Cluster rule (up at once, down by a quarter a call). Each call gets
  `walk_loads(per_load, aim)` loads and `walk_budget(per_byte, aim)` bytes; before any measure there is no byte limit
  (`WALK_LOADS_FIRST` bounds the first call). `Player::walk_bytes_measure()` is a measure.

## Proofs

- demux_core spans_walk `a_walk_call_passes_its_byte_budget_by_at_most_one_cluster`: 60 Clusters, one of 10,000,212 B
  (20x the 500,211 B rest), budget 1,500,633 B: 20 calls, each under the budget before its last Cluster, past it by at
  most 9,500,001 B (under the 20x Cluster). Go-red: the byte stop removed: call 0 walks 39,512,660 B, red.
- stria nocues_player `a_far_seek_over_unequal_clusters_passes_the_share_by_at_most_one_cluster` (60 s, the Cluster of
  pictures 750..780 20x the rest, seek to 55 s): debug, longest call 10.20 ms against the share 10 ms + the 20x Cluster
  15.30 ms (at the walk's own 1.275 ns/B); the call holding the 20x Cluster walked it alone (12,000,252 B). Release: longest
  call 1.44 ms. Go-red: the call's bounds removed (no byte budget, loads at the maximum): 38.59 ms against 22.65 ms, red.
  A single 20x Cluster is bounded by one Cluster's time under the loads-only control too. The byte budget's own effect
  is with Clusters of many sizes, where a per-Cluster estimate is wrong by their size ratio.

## The far seek on the 2-hour 8 Mb/s film, re-pinned (release, logs/sr1550-measure-release*.txt)

| | before (SR1535 / SR1548 rerun) | after (aim 80%) |
|---|---|---|
| ticks | 187 / 167 | 217, 216, 218, 213 (four runs) |
| seconds at 50 Hz | 3.7 / 3.3 | 4.3-4.4 |
| longest walk call | 14.59 / 10.54 ms | 12.40, 9.71, 10.94, 8.17 ms (four runs; the box at load about 3, another executor) |
| calls over the 10 ms share | 19 of 166 | 0 of 213 in the run with the per-call print |

Per-call distribution after (logs/sr1550-walk-calls-release.txt, a temporary per-call print, reverted and sha-checked):
p50 7.87 ms, p90 8.00, p99 8.04, max 8.17: the aim holds. A call over the share in the other runs is a single spike with
the calls around it at the aim, which no choice of loads can bound (wall time on a shared box). The cost is 16% more ticks
to reach the end, the price of the 20% left in the share.

Runs: spans_walk 7 (1 ignored, as at the cut), nocues_player 7 (2 ignored), nocues_editor 6, playerface 10.
Kernel mirror: named in tablecallers/owed.md (WALK-LOADS-BY-BYTES-KERNEL). Rows: BP-handlers-6 kept, its NOCUES clause
extended in place; BP-handlers-4 / BP-shape-2 kept (the budget is the core's, the clock the face's).
