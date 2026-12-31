# DEMUX-NOCUES-LOADMIN (LEDGER SR1532): a load before the first Cluster reads the first Cluster, no probe

MEASURE: PASS — a measured defect (no design round; the brief's line).

## The defect (measured in SR1528, tablefollow/player.md)

stria `Media::from_demux` loads an index open's first span with `load_at(i, i64::MIN)`. On a cue-less lazy open that ran
`load_at_probed` -> `mkv::probe_find` with target 0: from the head's first Cluster, with no later Cluster known, the far
arm probed from the middle of the file (606,317 B of parse after the Player's open where its pin is 0).

## The fix (demux_core src/lib.rs, the NOCUES tail block)

`load_at_probed`: a target before the first Cluster's Timestamp (in ns, compared in i128) loads `visits[0]`, the head's
first Cluster validated at open (no Cluster can start earlier: every resync starts at or after it), through
`load_first_visit` (one `read_cluster`: the Cluster and its duration peek), the window `0..1`, the cursor at its start.
Any other target is the probe as before.

## Measured (tests/spans_nocues.rs `a_load_before_the_first_cluster_reads_the_first_cluster_with_no_probe`)

| file | after the open, `load_at(0, i64::MIN)` |
|---|---|
| plain 10 s fixture (pattern + PCM) | 2 calls / 65,536 B (pinned); before the fix 13 calls / 167,936 B |
| every NOCUES fixture (8) | within the first two Clusters plus one 32 KiB window; the whole play from the load equals the walk's |
| the testkit 2-hour WebM at 8 Mb/s | 27 calls / 884,736 B (pinned; under one Cluster of 1,000,000 B and more: block headers only) |

The five existing NOCUES tests are unchanged and green (logs/sr1532-spans_nocues.txt, 6 passed).

Go-red (applied alone, reverted, sha256 identical): the fix reversed: red, `plain: 13 calls / 167936 B after the open
(bound 110229)` (logs/sr1532-go-red.txt). no_std: `cargo check -p demux_core` rc=0 (logs/sr1532-nostd.txt).

Rows: BP-handlers-6 kept, its DEMUX-MKV-NOCUES clause extended in place (one phrase); BP-handlers-4, BP-shape-2,
BP-shape-10 kept (the core only, no dependency). The kernel tree is not touched.
