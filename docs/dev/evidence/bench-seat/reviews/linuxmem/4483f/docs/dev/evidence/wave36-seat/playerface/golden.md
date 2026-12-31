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

# PLAYERFACE stage 1, the SOURCE half (SR1453), after the join 081122bd4 (DEMUX-READ-SPANS-PLAYER SR1434-SR1438 merged)

## The golden after the join
The compare run on the merged tree passed: every golden line is equal. The Player's new pump (`try_next_packet`,
`Opened`, `Tick::Stopped`) changed nothing it outputs on a healthy file.

## What was built
- **The Player's ONE open is handed to the editor's Sources.** `Player::open_from` builds
  `nle::Sources::from_opened("P", &mut opened)`: a one-clip ns-tick timeline (`Timebase::NANOS`), with the whole edit
  list laid as `from_media` lays it (`Sources::lay_whole`, shared). The result is kept in the Player
  (`Player::host()`). The old pump still plays. A host refusal is kept by name, and is never the Player's.
- **A container:** `Media::from_demux(demux.share())` takes the same store and tables, with no parse and no read.
  `open_reel`'s tail is now that same function.
- **A bare file:** the Player learns its length ONCE (MP3-FAST's walk, else the stated length, else its old count) and
  writes it into the open (`info.frames`). The host adopts it, and the MP3 walk from the same decoder.
- **BARE-DOOR-READER, done in this commit:** the editor's bare door holds a `media_open::BareSrc` over the file's
  `ReadAt`. It decodes through the ONE `file_at::Reader`, never the file read whole (`Media::open_at`'s bare branch no
  longer reads it into a Vec). Bytes in hand are a `Vec<u8>` `ReadAt`, through the same door. `ArcReader` and
  `open_decoder` are gone. A decode failure names the file's read fault when one ended it (`bare_fault`).

## Measured
- **`playerface_one_open_one_parse_by_the_reads`:** through a counting ReadAt, the bytes `Player::open_opened` reads
  after `Opened::from_source` equal the old Player's own open work, on every fixture:
  - the containers: 0 B;
  - v01.ogg: 26,793 B, its length;
  - a01.aac: 13,292 B, its counted length, plus 3 B: the door's ADTS head read for its HE-AAC check (`adts_rate`), a
    head read rather than a parse, which `BareSrc::open_at_sample` also makes. It is named in the test.
- **Go-red** (the host learning a bare length again, `known = None`): v01.ogg 67,162 B against 26,793 B: red.
  Restored.
- **`playerface_host_sources_over_the_one_open`:** on every fixture the host holds a video stream exactly when the Player
  has a picture, an audio stream exactly when it has sound, ns ticks, and the file's size. Each stream is laid as one
  clip.
- **Durations:** the host's is the Player's + 1 us on every fixture (e.g. 2,000,001,000 against 2,000,000,000 ns).
  `whole_ticks`' 1 us slack (key.rs: "a stream that ends a hair before a tick boundary still lasts that tick") is
  visible at ns ticks. It is named, for stage 2 to settle where the renderer's end is shown.
- **MediaInfo:** equal on every fixture. It is the golden's `info` lines, which compare equal; the Player's MediaInfo
  code is unchanged.

## EDITLISTPLAY (D5): every fixture in the tree with an edit list, and what a person would see differently
- **handlers/stria/tests/nle.rs `editmap_file(rate)`:** two edits per track, (400 ms from 1.0 s) then (400 ms from
  0.2 s).
  - The Player today plays the first media edit: 0.4 s from 1.0 s, then it ends.
  - With the whole list, the person sees 0.4 s from 1.0 s, then 0.4 s from 0.2 s: the second piece is new.
  - Its 2x (0x2_0000) variant lays rated clips. Source cadence refuses speed by name (SR1417), so stage 2 must decide:
    the one-clip Player timeline falls back to Grid for rated or reversed edits, or the Player refuses. That is named,
    not decided here.
  - `striareversehandle` (rate -1): reversed clips. The same decision applies.
- **gneiss_pal tests/audio_track.rs:** an Opus pre-skip edit (`edits: vec![(1, 0, PRE_SKIP)]`) and an AAC priming edit:
  ONE edit with media_time > 0. The whole list is the first edit, so there is no difference.
- **demux_core tests (spans.rs prog-edits, moov_bytes.rs edits and mp4a_edit_list, spans_lying.rs):** demux-level
  fixtures, never played by the Player. No person-visible difference here.

## Suites (stage 1's SOURCE half)
- **`cargo test -p stria --test playerface`, by name:** 3 passed. The golden compare is still equal with the host built.
- **`cargo test -p stria -p nle -p stria-view -p play-check --no-fail-fast`, once, through the load wait:** proxies dead,
  offline, 24 GB free; rc 101, two reds, both known and not this change's:
  - `striaentryusage_bare_word_refused_with_usage` (the container-font red);
  - play-check `audio_oracle` on bear-opus.webm at SNR -0.06 dB, the same line and number as PLAYCHECK-OPUS-ORACLE
    (onefaceframesink/preexisting-red.md, measured at c2ea43e05).
- **Every other binary green:** stria nle 1394 + the font red, media, audio and filefacts.

## Re-recorded at SR1497 (METER-FRAME-TIME), from the OLD sound path

The coordinator's ruling (A): the meter lines depended on where the old pump's decode blocks fell (a frame on a 50 ms
boundary floored 1 ns early or not). They were re-recorded from the old Player at the SR1497 commit, with each meter frame
timed from its absolute frame count. Only meter lines moved (124, the 44.1k / 22.05k fixtures; largest RMS change
0.480 dB). Every frame, PCM md5, open line and tick sequence is byte-identical. The proof is in
../meterframetime/meterframetime.md.
