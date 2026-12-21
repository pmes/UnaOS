# SR1510-POSTER (SR1527): a Matroska head's poster opens by its head

The PASS stands (tablecallers/design.md §5, the seat's verdict). thumb_core poster.rs `film`: the first 8 bytes read
through the counted door (`Counted`: the budget and the cancel flag hold for it as for every read) and handed to
demux_core's `probe`; a Matroska head opens with `Demuxer::open_indexed_at` + `cueless_lazy`, everything else (MP4)
stays the paged `open_at`. `rule` takes `&mut Demuxer` (its only callers are in thumb_core): a table open reads the first
`SAMPLES` samples from its table as before; an index open reads the video track's first `SAMPLES` samples in decode
order through its cursor (`try_next_packet`, other tracks' packets skipped), a cursor fault Unreadable. The decode
step is one fn (`step`) both arms use. A Matroska WITH Cues opens by its index too (it reads its first Cluster, not
every Cluster).

## Measured (thumb_core tests/thumbs.rs, debug, the testkit's generated 2-hour cue-less WebM, a face whose decoder
answers a picture for the first packet)

| film | before (HEAD 99461c067) | after |
|---|---|---|
| cue-less WebM 1 Mb/s, 907,178,653 B | Nothing(OverBudget): the whole walk passes the 16 MiB budget | poster after 8 calls / 197,128 B |
| cue-less WebM 8 Mb/s, 7,207,178,653 B | (the walk: 180,001 calls, 5.9 GB, spans_heap) | 32 calls / 954,024 B (pinned) |
| cue-less WebM 32 Mb/s, 28,807,178,653 B | | 86 calls / 1,055,880 B |
| the 7 GB MP4 (VP9, moov at the end) | 8 reads / 37,041 B | 9 reads / 37,049 B (the probe's one read of 8 B; the 64 KiB pin unchanged) |
| no picture in reach (same MP4) | 15 reads / 38,519 B | 16 reads / 38,527 B |

The open itself is NOCUES' 2 calls / 33,280 B; the rest is the cursor visiting the FIRST Cluster (one second of film), so
the calls grow with the bitrate inside that one Cluster and never with the length. The test bounds the bytes at every
bitrate by the first Cluster plus four 32 KiB reads, and pins 8 Mb/s exactly.

Go-red (alone, reverted, sha256 identical 5b201203…): the Matroska arm removed (every film `open_at`): red,
`1 Mb/s: Nothing(OverBudget)`. Logs: logs/sr1527-*.txt.

Rows: BP-handlers-6 kept, its DEMUX-MKV-NOCUES clause extended in place (one sentence); BP-handlers-4 kept (thumb_core is
the core; no face code). The kernel's poster (vplay.rs `poster_task`) is owed.md's.
