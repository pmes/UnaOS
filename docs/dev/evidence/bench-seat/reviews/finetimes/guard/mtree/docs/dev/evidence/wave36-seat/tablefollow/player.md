# SR1510-PLAYER (SR1528): STOPPED under the seat's Q4 condition

The condition (tablecallers/design.md, the seat's verdict): "If ordinals cannot stay exact or a golden moves: STOP, keep
the Player on open_at for Matroska, report SR1510-PLAYER owed." Measured, then stopped; no product code.

## What was measured (handlers/stria, the probe reverted; logs/sr1528-player-probe.txt)

`Opened::from_source` switched to `Demuxer::open_indexed_at` + `cueless_lazy` for a Matroska head (probe on 8 bytes):

1. The Player's engine is the editor's road (`Sources::from_opened` over the Player's one open, then `PlayerRoad`). Its
   index arms (`held_track`, `picture_times_in`'s index arm, `SetIndex`) read the LOADED WINDOW only. On the 2 s
   pattern+pcm Matroska (no Cues) the road's `picture_times` over the whole source answered 10 times against the whole
   walk's 50. The road's cadence and RoadSink's ordinals come from those lists, so they cannot stay exact unless the
   editor's index arms hold the visited Clusters' pictures: NOCUES-EDITOR's machinery (SR1531, ruled not built).
2. `Media::from_demux` (handlers/stria/src/nle.rs:218) loads an index open's first span with `load_at(i, i64::MIN)`. On a
   cue-less lazy open that runs the seek's probe (`load_at_probed` -> `probe_find` -> `resync`), which reads from the
   middle of the file: `playerface_one_open_one_parse_by_the_reads` read 606,317 B of parse after the open where its pin
   is 0 (red). Owed DEMUX-NOCUES-LOADMIN (demux_core): a target before the first Cluster loads the head's first Cluster
   with no probe.

The playerface goldens (tests/golden/playerface.txt, playerface_live) open bytes in hand (`Player::open` ->
`Opened::from_bytes`, a memory open): they never exercise `from_source`, so they could not have caught either finding.
Stated so a later arc does not read "goldens equal" as cover for this door.

## Owed

SR1510-PLAYER after NOCUES-EDITOR (the visited-Cluster list in the editor's index arms, which the Player's road reads)
and DEMUX-NOCUES-LOADMIN; the Q4 conditions stand as written.
