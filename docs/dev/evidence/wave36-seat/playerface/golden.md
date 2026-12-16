# PLAYERFACE stage 1, the GOLDEN half (SR1453): the old Player's outputs, recorded once

- **Recorded from:** the OLD Player at **07fc7d8d6** (SR1452 on the JOIN 8dba0283b), with no src change.
  `PLAYERFACE_RECORD=1 cargo test -p stria --test playerface` wrote handlers/stria/tests/golden/playerface.txt (1000
  lines, 74,367 bytes).
- **Compared:** a run without the variable re-records and compares. It passed, so the recording is deterministic.
- **The rule (C2):** the golden is NEVER regenerated from the new path. The cut-over stages reproduce it, or name and explain
  each difference in their own evidence.

## The harness (tests/playerface.rs; kept, so anyone can re-derive the golden from the old Player)
- **The clock:** a 50 Hz display, one `tick` per 20 ms of a `ManualTime`.
- **The capture device:** accepts up to 0.5 s, plays exactly rate/50 frames per tick (48 kHz 960, 44.1 kHz 882,
  22.05 kHz 441), plays nothing while paused, drops what it holds on `flush`, and keeps what it played. "Heard" is what it
  played.
- **Recorded per scenario:**
  - the open line (`open_line(info)`);
  - every presented frame: ordinal, pts, size, md5 of its RGBA (or of its I420 planes, for the planes-taking sink);
  - the heard PCM: its length, and the md5 of each second of stereo f32 LE;
  - every meter window (peak L/R, RMS L/R, exact float text);
  - the tick sequence, run-length.

## Fixtures and scenarios
Each fixture is played from 0 to `Ended`, and again from a seek to 0.700007 s:
- the pattern with PCM, as MP4 and as MKV;
- the video-only pattern MP4;
- the mp4v stand-in;
- a stereo WAV at 44.1 kHz;
- a bare mono AIFF at 22.05 kHz (built in the test);
- a bare Ogg Vorbis (audio_core's v01.ogg);
- a bare ADTS AAC (audio_core's a01.aac).

The three pattern fixtures also run once through a planes-taking sink.

## Not recorded here (listed, not skipped)
- **Opus in WebM:** audio.rs builds it from audio_core's Opus .bit KATs, inside that test binary.
- **The HEVC KAT and the AV1 reels:** their vectors are not in the tree.
- **MSE live:** stage 5 (SR1457) records its own golden, against the old Player, before it cuts.

## Owed
- **The SOURCE half of SR1453:** the Player opening through `Opened::from_path` into the host Sources (one open). It
  waits for DEMUX-READ-SPANS-PLAYER (SR1438), as ordered.
- **AUDIO-VECTORS-IN-TREE:** the exact list of offline skips is skips-offline.txt (166 SKIP lines across 10 audio_core
  test binaries). Also there: gneiss_pal's audio_track test, which contacts a host itself.
