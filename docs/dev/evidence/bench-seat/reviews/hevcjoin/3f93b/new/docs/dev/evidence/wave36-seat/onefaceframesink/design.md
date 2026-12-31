# ONEFACE-FRAMESINK (SR1415-SR1417): MEASURE and DESIGN — one playback engine for Stria

Measured read-only: the host single-file Player at 00eac8ae0 (handlers/stria/src/{media,media_bus,media_source,decode_swap}.rs,
2,185 lines); the renderer at 85672260e (`git show`, timeline_core/src/render{.rs,/video,/sound,/guard,/seq,/budget}.rs).

ALIGN: R104 (one capability, ONE core both faces link); BP-handlers-4 / BP-handlers-14 (timeline_core is Stria's one core);
R136's road (core first, then the faces); GATE-ONEFACE row ONEFACE-FRAMESINK (SR1414).

## (1) The Player, fn by fn, against `render::Renderer`

| Player (handlers/stria/src/…) | what it does | renderer at 85672260e |
|---|---|---|
| media.rs:305 `open`, :323 `open_from` | the whole file in memory; demux (`Demuxer::open_indexed` / wav); a bare audio file through `audio_core` (`open_audio_file`, :286) | Source-driven (`Source::open_video` / `open_audio` per run). LACKS: the bare-audio-file reel (mp3 / flac with no container) in the HOST Source (nle.rs opens wav or `open_indexed` only); a face-side Source gap, not core |
| media.rs:103 `MediaInfo`, :1244 `open_line`, :1255 `summary_line`, :1228 `bitrate_of`, :1309 / :1322 | the facts and the person's info line | `Source::facts` / `render::Facts`; the info lines are FACE-ONLY and already shared with the editor (nle.rs:702-708 `striainforeel` calls the same fns) |
| media.rs:761 `pump`, :728 `route`, :649 `insert_frame`, VIDEO_AHEAD 4 | the decode loop: packets to decoders, the frames reordered into pts order | `VideoRun` / `AudioRun` per decode run (pictures in presentation order); ALREADY DOES IT |
| media.rs:991 `tick`: `sched.decide(head_pts, next_pts, now)` | the late-frame rule: gneiss_pal `avsync::Scheduler` (wait / drop / present) per SOURCE frame, `on_display_tick` | `video(now)`: newest due STEP wins, earlier steps dropped; the editor's host pace (nle_face.rs:9504-9560 `PlayPace`) already runs the SAME `avsync::Scheduler` over rendered stills. ALREADY DOES IT (engine + the editor's pace) |
| media.rs:416 `MasterClock::select`, :807 `feed_audio` `clock.on_audio_played` | the clock: audio-master (device frames consumed), wall clock without a device | the renderer has no clock by design (the face passes `now`); the editor's `play.sync.clock` (AudioClock) is the face's. FACE-ONLY (device) |
| media.rs:682 `queue_audio`, :676 `audio_next_ns` | blocks placed by pts, overlap dropped, a gap padded | `sound()` / `mix_chunk` by sample index (`sound::samples`, RENDERGUARD-PTS); ALREADY DOES IT |
| media.rs:188 `to_stereo` | every channel count down to stereo f32 (centre / surrounds x 1/sqrt 2) | STRIA-CHANNEL-MAP (SR1393 / SR1394): a reel of `from` channels into the project's `to`, BS.775's 1/sqrt 2 in Q16 (`DOWNMIX_Q16`); ALREADY DOES IT (a project of 2 channels for a stereo device) |
| media.rs:541 `set_volume`, :587 `set_muted` | a gain on the device feed, zeros when muted | none (clip gain is an edit, not a live control). FACE-ONLY: an output stage after `PcmSink` |
| media.rs:552 `set_rate` (0.25..4, WSOLA, pitch kept; 0 holds) | the playback rate | clip speed with kept pitch (rate_q16, `pitch`) is a render of another timeline; LACKS a live rate on a running render. Proposed: rate = a new render at the clip's speed from the clock's position (a seek), CORE unchanged, measured in step 5 |
| media.rs:593 `seek` (+ :1095 `reseed_video`, :669 `release_held`) | the keyframe at or before, decode forward silently; the frame COVERING the target shown first (`held`); audio pre-roll 100 ms (AUDIO_PREROLL_NS) | a new `Renderer` over `range` from the target: the schedule's keyframe at or before, the sound's pre-roll (`sound::open`, t - pre-roll). ALREADY DOES IT (to be held to the covering-frame rule by a parity test) |
| media.rs:881 `due_levels`, :905 `window_rms` (50 ms windows, peak and RMS via `audio_core::meter`) | the meters | none in the renderer (`PcmSink::track` gives the sums); the editor meters its own stream. FACE-ONLY today; the ONE meter is `audio_core::meter` both use |
| media.rs:314 `open_live`, :959 `refresh_live`, :920 `live_stall`, :952 `waiting`; media_source.rs | MSE: a demuxer of appended segments, hold at the buffered end, resume, end at endOfStream | LACKS: a growing source (a `SourceIndex` whose duration and keyframes grow, a render that WAITS at the buffered end instead of ending). CORE FIRST |
| media.rs:1041 `edit_map_of`, :492 `edit_segments` | the edit list laid by `Timeline::lay_edit_list` (reported); playback follows the FIRST media edit only | a timeline laid from the edit list plays EVERY edit. ALREADY DOES IT (a behaviour difference, below) |
| decode_swap.rs (`DecodeSwap`, `SetIndex`, `open`), media.rs:1115 `AudioSwap` | the stand-in decoders and swap-back | the editor's Source (nle.rs:329-388) ALREADY uses the same DecodeSwap / AudioSwap; `Event::StandIn`. ALREADY DOES IT |
| media.rs:44 `trait FrameSink { present(&Frame, ordinal); levels; levels_rms }` | where frames and meters go | `render::FrameSink { present(out_t, w, h, rgba); wanted; stop; takes_planes; present_planes }`. THE DUPLICATE (the gate's row) |
| media_bus.rs (`MediaService`, `BusSink`; MediaPoster / Opened / Frame / Ended / Error / Pause / Resume / Stop / Seek / Rate / Volume / Mute) | Aether's media element over the bus (aether-shell spawns the service; tools/aethervideo-check) | FACE-ONLY (the bus); stays |

Callers (3): the bus service (vessels/aether-shell/src/main.rs:1086, Aether's `<video>` / `<audio>` and MSE `mediasource:` sessions;
tools/aethervideo-check/src/main.rs:187); tools/play-check/src/main.rs:239 (direct). NOT callers: the Stria vessel (stria-view
plays through the editor road; it borrows only `media::resonance_out`), Matrix (no `MediaPoster` in this tree).

## (2) Playing file F in the Player vs a one-clip timeline of F through the renderer

| case | Player | renderer | right, and why |
|---|---|---|---|
| frame pick | each SOURCE picture at its own pts | each timeline STEP on the timeline's tick grid | the Player for a file: a file's own cadence is the truth (see VFR). The renderer LACKS a source-cadence schedule. CORE FIRST |
| late frame | `Scheduler::decide` per frame (drop when the next is due) | `video(now)` newest due wins; the editor adds the SAME `Scheduler` on stills | the same rule (one `avsync::Scheduler`) |
| seek inside a frame | the covering frame shown first (`held`, HTML semantics) | the step at the target: the picture whose interval holds it | the same rule; a parity test pins it in step 5 |
| audio start | audio-only: 100 ms pre-roll; else the keyframe | the sound's pre-roll in `sound::open` | the same rule, two constants: one (the core's) |
| end of file | ends when the last frame AND the audio have played (a soundtrack may outlast the picture) | the range's end; a one-clip timeline lays V and A as two linked clips of their own lengths | the same, provided the timeline keeps both lengths (step 5 builds it so) |
| no audio / no video | audio-only: meters pace the ticks; a picture-only file: wall clock | no audio: `format()` None (the face clocks by wall); no video: `video()` End | the same |
| variable frame rate | honest (pts) | resampled onto a fixed grid (repeats / drops) | the Player. CORE FIRST (source cadence) |
| size switch mid-stream | the new size presented as decoded (`av1inbandsize_player_presents_the_new_size_once`) | `Event::Size`; with `SizePolicy` adopt the reel's own size is kept | the same with adopt (the file player's policy) |
| channel counts | `to_stereo`, f32 | BS.775 Q16 into the project's count | the core's: ONE rule, integer-exact, both faces. A file of 5.1 played into stereo moves by at most the rounding (pins listed in step 5) |
| sample format | f32 to the device | PCM16 | the core's for the export; live playback of 16-bit is transparent, but the meters' RMS reads it: `meterplayer_rms_*` moves in step 5 (listed then) |
| HDR / colour tags | `Frame::to_rgba_colour(colour, chroma)` | yuv_core's ONE conversion (COLOURONE) or planes with their colour | the same kernel (COLOURONE SR328); pinned on both (`nleprobehdrwire_editor_and_player_*`) |
| edit lists | plays the FIRST media edit only, reports all | plays every edit | the renderer: an MP4 edit list is the presentation (a behaviour change a person sees; Peter's sentence in step 6) |
| growing file (MSE) | holds at the buffered end, resumes | ends at the index's end | the Player. CORE FIRST |
| playback rate | live, WSOLA, pitch kept | a clip speed (a new render) | the same sound (audio_core's stretch); the live control is the face's seek into a new render |

## (3) Pins on the Player
About 50 tests (handlers/stria/tests/media.rs 41, audio.rs 1, nle.rs the editor-vs-Player parity ones), by what they pin:
- clock / sync: `utp1_with_pcm_audio_plays_through_resonance_on_the_audio_clock`,
  `playback_rate_scales_the_clock_and_the_frames`, `wsola_time_stretch_keeps_the_pitch`;
- seek: `seek_lands_on_the_frame_and_ordinal`, `seek_inside_a_frame_shows_the_covering_frame`, the `swapbackseek*`,
  `swapbackspancache*` and `swapbackseekids*` tests;
- bus and poster: `poster_is_frame_zero_while_paused`, `bus_verbs_poster_play_end`,
  `bus_audio_only_session_opens_without_a_picture_meters_and_ends`, `striainfobitrateface_bus_*`;
- MSE: `media_source_feed_plays_appended_fmp4_waits_at_the_buffered_end_and_ends_at_end_of_stream`;
- stand-ins: `codec_without_decoder_plays_the_labelled_stand_in`, `hevcdepthcore_12bit_*`, `swapback_player_*`,
  `nlestandinaudio_unknown_audio_codec_*`;
- colour and in-band switches: `colourone_player_main10_*`, `av1playercolour_*`, `av1inbandswitch_player_*`,
  `av1inbandsize_player_*`, `vp9inband*`;
- meters: `meterplayer_rms_of_a_stereo_sine_through_the_players_sink`;
- info: the `striainfobitrate*` / `striainfoaudiobitrate*` tests and `hevclevelline_open_*`;
- order: `demuxwire_player_plays_a_bframe_mkv_in_decode_order`;
- edit list: `editmap_the_player_reports_the_same_segment_boundaries`.

## The end state
The Player is a thin face over the renderer.
- **It builds a one-clip Timeline from the file's facts:** linked V and A clips at their own lengths, laid by its edit list,
  `SizePolicy` adopt.
- **It drives `Renderer::video(now)` / `sound()` with the editor's pace:** the one `avsync::Scheduler` on stills and the
  AudioClock.
- **What stays face-side:** its window and device (volume, mute, the f32 device feed), its meters (`audio_core::meter`) and
  its bus verbs.
- **What goes:** its decode loop (`pump`, `route`, `insert_frame`, `queue_audio`), its clock rule, its seek policy and its
  sink trait.
- **Three things the core lacks are added to the CORE first,** so both the editor and the Player get them: a source-cadence
  schedule (VFR), a growing source (MSE: wait at the buffered end), and the bare-audio-file reel in the host Source (a
  Source gap, face-side, shared by the editor).

## Steps (each its own arc; the pins of each named when it is designed)
1. **SR1415 FRAMESINK (this design's commit): the Player presents through `render::FrameSink`.**
   - `media::FrameSink` is deleted. `Player::tick(&mut self, sink: &mut dyn timeline_core::render::FrameSink) -> Tick`
     presents each due frame as `present(f.pts_ns, w, h, &rgba)`. `out_t` is in ns: the Player's timeline is ns ticks, as
     EDITMAP lays it.
   - The RGBA is made in the Player by the SAME call the bus sink makes today: `f.to_rgba_colour(self.colour(), chroma_of)`,
     so every pixel is byte-identical.
   - The ordinal is no longer a sink argument: `Player::ordinal()` gives the last presented frame's ordinal.
   - The meters leave the picture sink: `Player::take_levels() -> Option<(i64, Vec<[f32; 2]>, Vec<[f64; 2]>)>`, read after
     each tick (pull, no new trait).
   - Adapted (sink code only): media_bus.rs `BusSink`, tools/play-check `Capture`, and the test sinks (audio.rs `Meters`;
     media.rs `RecSink`, `CountSink`, `RmsSink`, `RgbaSink`, `Av1InBandSwitchSink`, `Av1InBandSizeSink`,
     `Vp9InBandSwitchSink`).
   - Every assertion value stays byte-identical. A sink that read the raw `Frame` (its width, height, pts) reads
     `(out_t, w, h)`. A sink that converted itself now receives the RGBA the bus sent. Any test that read a `Frame`'s
     `Pixels` beyond those is listed before it changes.
   - The gate: ONEFACE-FRAMESINK's baseline row is deleted (23 -> 22).
2. **SR1416 FILEFACTS:** the Player's open reads the reel's facts through the host Source (`render::Facts`, the editor's
   road), and the host Source learns the bare audio file (the editor can import an mp3 / flac). The info pins stay; the
   editor gains import (an expectation listed).
3. **SR1417 SOURCECADENCE (core):** a one-clip render whose steps are the source's own picture times (VFR honest), with a
   core test against the Player's frame list on a VFR fixture.
4. **(id owed) LIVEGROW (core):** a growing `SourceIndex` and a render that waits at the buffered end; the MSE pin moves to
   the core road.
5. **(id owed) PLAYERFACE:** the Player's engine replaced by the renderer and the editor's pace. Its decode loop, clock rule
   and seek policy are deleted. The pins that move are listed then (the meters' RMS on PCM16, the 5.1 downmix rounding).
6. **(id owed) EDITLISTPLAY:** a file's whole edit list plays (a sentence for Peter).

## The ring-3 app (for the bench)
user-stria has the same two engines on the bench's line (a file player with its own bar, decode and clock, and the editor's
road). The same end state applies: its player becomes a one-clip timeline through `timeline_core::render` over its ring-3
Source, paced by the same Scheduler rule. Its first step is the same as SR1415's: present through `render::FrameSink` and
delete any sink trait of its own. Nothing it needs that the core lacks (source cadence, a growing source) is built in the app:
it waits for the core steps 3 and 4, which are no_std + alloc like the rest of render.

## Tests and commit split (step one only: SR1415, one commit)
- **The change:** `media::FrameSink` deleted, `Player::tick` on `render::FrameSink`, `Player::ordinal` / `Player::take_levels`,
  the sinks adapted (bus, play-check, the test sinks), and the baseline row deleted.
- **Before the commit:** the whole stria binaries (media, audio, nle and the lib) plus tools/play-check and
  tools/aethervideo-check built (`--no-run`). Every Player pin is byte-identical in its assertion values; the sink code
  changes are listed old -> new.
- **New test:** `oneface_framesink_player_presents_through_the_render_sink`. The RGBA the Player hands
  `render::FrameSink` equals `Frame::to_rgba_colour` under the Player's colour, and `ordinal()` counts as before.
- **Gates:** `oneface-check` 23 -> 22 (no STALE), with a go-red: re-declaring the trait goes NEW. Then `./arroyo gates`
  once. The full stria run (R143) happens once at this commit.

## As built (SR1415), and the seat's decisions
- MEASURE: PASS covered step 1 only; steps 2-6 each get their own design (this file is their plan of record).
- play-check: the seat's decision B. Its `--i420-oracle` / `--md5` read the decoder's own pixels by a DIRECT decode of the
  file (its demuxer, `decode_swap::open`, `DecodeSwap`), compared at the pts the Player's run presented; the run keeps the
  timing, the ordinals (`Player::ordinal`), the `--frame` counter, fnv and PNG (the RGBA the Player hands, the bus's call).
- Owed RENDER-PLANES-HI (the seat's C): `render::Planes` carries only 8-bit 4:2:0; a 10/12-bit form (a 10-bit export would
  want it too) is a core arc of its own.
- `stria::media` re-exports `timeline_core::render::{FrameSink, Planes}` (the same items, a path, not a declaration), so a
  caller of the Player (tools/play-check) names the sink without a new dependency.
