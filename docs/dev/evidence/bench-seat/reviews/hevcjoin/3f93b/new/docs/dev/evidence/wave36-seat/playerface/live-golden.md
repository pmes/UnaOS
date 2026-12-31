# PLAYERFACE LIVE golden (SR1457): recorded from the OLD Player, before the live session moves

tests/playerface_live.rs records the live (MSE) session from the OLD Player at f06f436de (the live session still plays
its own pump there): `PLAYERFACE_LIVE_RECORD=1 cargo test -p stria --test playerface_live`.

It reproduces: two more runs without the recorder were equal. Never regenerated from the new path (C1).

Each scenario feeds fragmented-MP4 segments through `MediaSourceFeed` and plays on a manual 60 Hz clock. It records:
- the frames (ordinal, pts, size, md5);
- the ticks, run-length, with `W` where `Player::waiting()`;
- the clock at each hold;
- the heard PCM (md5 per second) and the meters.

The scenarios:
1. A video stream: one second appended, the hold at the buffered end (31 refreshes waiting, the clock still), the next
   second, endOfStream.
2. A picture and PCM 48 kHz through a capture device: the same, the device held with the clock.
3. Both seconds appended, a seek back to 0.5 s while live, then endOfStream.

217 lines. Not recorded here: a gap between buffered ranges. The old Player pads silence through a gap (up to 10 s), and
PLAYER-GAP-RULE (decided) STALLS there instead, so the gap is pinned on the new road by its own test, not by this golden.
