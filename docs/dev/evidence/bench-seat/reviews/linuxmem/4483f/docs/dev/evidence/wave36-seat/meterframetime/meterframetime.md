# SR1497 METER-FRAME-TIME: each meter frame timed from its absolute frame count

The coordinator's ruling (A) at SR1455. The old Player's `queue_audio` timed frame `i` of a decoded block as
`t0 + floor(i * 1e9 / rate)`, with `t0 = base + floor(F * 1e9 / rate)` floored at the block's start. A frame exactly on
a 50 ms meter boundary therefore fell 1 ns early (into the previous window) or not, depending on where the decode blocks
happened to fall. The meter lines were an artefact of the pump's block sizes, not a behaviour. The road (SR1455) chunks
differently and showed it: every heard sample was equal, and 125 meter lines were not.

**Fix (the old sound path only):** frame `i` is timed at `base + floor((F + i) * 1e9 / rate)`, independent of chunking.

## The golden, re-recorded FROM THE OLD PLAYER at this commit

At this commit the Player's sound is still the old pump's; its pictures come from the road, which was proved equal to the
old ones at SR1454. The golden was recorded with `PLAYERFACE_RECORD=1`, never from the new sound path (C1). The proof
(golden-diff.txt, made by goldendiff.py over playerface-before-SR1497.txt and the new tests/golden/playerface.txt;
golden.diff is the raw diff):

- 1001 lines before and after, aligned one to one.
- Every frame line (412), heard-PCM md5 line (27), `heard` count (14), open (`info`) line (19), `frames`/`levels` count
  (19 + 19) and tick sequence (19) is **byte-identical**.
- **124 of the 450 meter (`l`) lines changed, all in the non-48 kHz fixtures:**

  | scenario | lines changed |
  |---|---|
  | wav 44.1k | 38 |
  | aiff 22.05k | 13 |
  | ogg vorbis 44.1k | 58 |
  | adts 44.1k | 15 |

  At 48 kHz every block start lands on a whole nanosecond, so nothing moved.
- Every changed line keeps its window time.
- 15 of them also changed a peak. Each is bounded by the adjacent windows' old peaks, and the reverse: a boundary frame
  now counted in the window its time is in (checked by the script).
- **Largest RMS change: 0.480 dB** (ogg vorbis, the window at 2.25 s): a transient's boundary frame changing windows.
  The 0.002 dB measured at SR1455 was the 48 kHz pattern fixture only; on these fixtures a single frame crossing a
  boundary can carry a transient.

## The existing meter pins

The values each pin reads were printed, run with the old timing and the new (pins-before.txt / pins-after.txt):
- tests/media.rs `meterplayer_rms_of_a_stereo_sine_through_the_players_sink` (RMS and peaks of every window);
- tests/audio.rs `audio_only_opus_webm_plays_stereo_exact_with_meters_and_ends` (exact window peaks);
- the 20-window pin;
- `mute_zeroes_the_device_while_the_clock_runs_on`;
- `bus_audio_only_session_opens_without_a_picture_meters_and_ends` (the SR1415 Levels counts).

**All five are byte-identical: no pin moves.** All are 48 kHz.

## Bench note: the kernel player's meter path

By reading `unaos/crates/kernel/src/video/vplay.rs` `meter_feed` / `band_meters` (no kernel edit):
- The kernel pushes each run's frames straight into an `audio_core::meter::Meter` (a ring of per-frame powers, counted
  in FRAMES) and reads `peak_db` / `rms_db` when the band paints.
- It assigns no per-frame nanosecond time and has no 50 ms window cut, so it has **no floor artefact**. Its readings
  depend only on the frames pushed, whatever the block boundaries.
