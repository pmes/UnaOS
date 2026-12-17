# PLAYERFACE stage 3 (SR1456): a seek is a new road from the target

Host only. Since SR1454 (pictures) and SR1455 (sound), a file's seek is a new `PlayerRoad` from the target over the
same parts (LONGPLAY-SEEK: no in-renderer seek). The seek keeps:
- the device flush and `clock.seek`;
- the meters reset;
- ordinals from the host table (`vpts`: the samples before the shown picture);
- the covering picture first, and the last picture at or past the end;
- a container's audio pre-roll (100 ms, the old rule), and a bare file's exact sample restart.

The golden's seek scenarios (seek to 700.007 ms on every fixture) are equal: 1000 lines, at SR1454 and at SR1455. So are
media.rs's seek pins (`seek_inside_a_frame_shows_the_covering_frame`, `seek_lands_on_the_frame_and_ordinal`, the SWAPBACK
seeks) and audio.rs's `seek_flushes_the_ring_so_the_target_sample_plays_next`.

## C3: the seek's cost is not above today's

`tests/playerface_seek.rs` uses only the public API. It ran on the tree at 1e535c03d (the Player before any cut) and on
this one, alternated: two rounds in dev, five in release (budget-1456-seek.txt). Each figure is ms from `seek` to the
first picture shown, paused, over eleven targets forward and back, best of three passes inside each run.

| | old best | new best | ratio | old mean | new mean |
|---|---|---|---|---|---|
| **release** | | | | | |
| pattern + pcm mp4, 60 s | 0.939 | 0.959 | 1.02x | 0.992 | 0.995 (1.003x) |
| pattern 720p, 10 s | 8.994 | 9.074 | 1.01x | 9.388 | 9.394 (1.001x) |
| H.264 720p, 10 s | 42.246 | 41.772 | 0.99x | 43.090 | 42.581 (0.99x) |
| **dev** | | | | | |
| pattern + pcm mp4, 60 s | 11.432 | 11.371 | 0.99x | | |
| pattern 720p, 10 s | 157.952 | 155.637 | 0.99x | | |
| H.264 720p, 10 s | 532.306 | 527.129 | 0.99x | | |

The release figures move ±5% from round to round on BOTH trees. Pair by pair, the new road was cheaper in rounds 3, 4
and 5 of the 60 s file. A seek costs what it did. A seek in a 2-hour film was measured at 0.68 ms by LIVEPLAY
(SR1482's evidence) on the same windowed road.

## What this stage deletes

A file's seek no longer resets or reseeds a decoder of the Player's own, nor reopens its bare decoder: it holds none
(SR1454 / SR1455). The seek's old arms (`vdec.reset`, `reseed_video`, the `File` arm's `open_at_sample`) serve live sessions
only; stage 5 deletes them with the rest of the old pump.
