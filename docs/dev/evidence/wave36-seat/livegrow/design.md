LIVEGROW (SR1431-SR1433): MEASURE and DESIGN. Read at my tip 7075cdda7, plus exec-rmbp-striahostroads@1ae61210d's plan of record
(onefaceframesink/design.md). No code yet; no cargo was run.

ALIGN: R104 / BP-handlers-4 and -14 (one core both faces link); R136 (core first, then the faces); the plan of record's
step 4 ("LIVEGROW (core): a growing SourceIndex and a render that waits at the buffered end; the MSE pin moves to the core
road"); R2's underrun rule (the face's clock stalls, never invented sound).

== (1) The Player's live path today (handlers/stria/src at 7075cdda7) ==
- HOW THE SOURCE GROWS: media_source.rs `MediaSourceFeed` applies demux_core::fragment `Op` records (AddSourceBuffer,
  Append, Remove, TimestampOffset, EndOfStream ...) to a `MediaSourceModel` (fragment.rs:923), the page's own model.
  `poll` (:100) tails the journal file; `push_records` (:68) takes bytes in process. `demuxer()` (fragment.rs:1088)
  REBUILDS a whole Demuxer from every buffered coded frame (`Demuxer::from_frames`) on each change: in memory, no file.
- BUFFERED END PER TRACK: `TrackBuffer::ranges` (fragment.rs:465) merges frame intervals whose gap is at most the previous
  frame's duration (1 ms floor). `SourceBufferModel::buffered` (:762) intersects its tracks; `MediaSourceModel::buffered`
  (:978) intersects the buffers, the last range stretched to the highest end once Ended. The PLAYER does not read ranges:
  its "end of buffer" is the rebuilt demuxer's packet list running out (`pump`, media.rs:761/771: `next_packet` None and
  not ended -> break).
- AT THE END OF THE BUFFER: media.rs:920 `live_stall`. When the packets are exhausted and the video queue is empty OR the
  audio is drained at the clock, it sets `waiting`, PAUSES THE CLOCK (`clock.pause`) and the device (`set_paused(true)`).
  The picture holds the last frame shown. The sound is nothing (the device is paused, not fed silence). `tick` returns
  `Tick::Idle` ("Paused or waiting", :157). THE BUS SAYS NOTHING: media_bus.rs sends no waiting message (owed:
  MediaWaiting, for PLAYERFACE).
- RESUME: media.rs:959 `refresh_live(demux, duration_ns, ended)`. It takes the rebuilt demuxer and positions it after the
  last decode time handed to a decoder per track (`Live::delivered`, set in `route` :729). If nothing was delivered since
  the last seek, it positions at the keyframe at or before that seek's target. It clears eof, and `live_stall` releases the
  clock when data is decodable again.
- SEEK: media.rs:593 records `target_ns` and clears `delivered`. `Demuxer::seek` lands on the keyframe at or before the
  target AMONG THE BUFFERED FRAMES. Inside the buffer, normal. Past the buffered end it lands on the last buffered keyframe
  before the target and decodes forward, the clock waiting until data covers it. A seek before the first buffered frame
  stays at position 0.
- A GAP BETWEEN RANGES: played through, not waited at. The demuxer table holds the frames after the gap; the clock runs on;
  the picture holds; `queue_audio` pads the audio hole with silence (media.rs:698, at most 10 s). HTML would stall at a gap;
  the Player does not.
- END OF STREAM: `Op::EndOfStream` -> `feed.ended()` -> `refresh_live(.., ended = true)` -> `pump` treats None as EOF ->
  decoder flush -> `Tick::Ended` after the last frame and the audio.
- THE PINS: handlers/stria/tests/media.rs:288 `media_source_feed_plays_appended_fmp4_waits_at_the_buffered_end_and_ends_at_end_of_stream`.
  It pins: a cut record still applies whole; 25 frames shown, then `waiting`; the clock held at or below 1 s + one display
  period, and unmoved while waiting; after the next append not waiting; after EndOfStream it ends; the counters 0..50 each
  once, in order, across the stall; the duration 2 s. media.rs:333 `webm_appended_in_chunks_parses_into_the_file_frames`
  (demux-level, unaffected). The page side: handlers/aether/tests/media2.rs:92 and :182 (unaffected).
- A FILE STILL BEING WRITTEN: the torn-last-fragment open is NOT at my tip (not in demux_core here). It belongs to the
  spans/ReadAt arc on another branch; coordinated in words below.

== (2) What the renderer assumes today that a growing source breaks (timeline_core at 7075cdda7) ==
| assumption | where | breaks how |
|---|---|---|
| the schedule is built once over the range | render.rs:302-303 `schedule` / `audio_runs` in `Renderer::new` | a clip "to the source's end" has no end yet |
| `SourceIndex::duration` fixed | schedule.rs:192 `check` (src_out <= duration), :373 handle room | duration grows; ticks become available |
| the first step of a scheduled range seeks | schedule.rs:146-180 (`v_next` None at range start -> `seek_for` Some) | scheduling only a new tail reopens every run at the seam |
| `Video::End` = the range's end | render.rs `video` (no step left) | must be End only at end of stream |
| a picture pull `Ok(None)` = the stream's end | render/video.rs `pull` sets `done`; `show` -> `Error::Short` | must be "not yet" while growing |
| an audio read `Ok(None)` = the stream's end | render/sound.rs `fill`: `done` -> `Short`, or soft: what there is | the same; and `soft` (the sinc's reach) accepts a short tail |
| the sound stream is sample-continuous and a chunk is built whole | sound.rs `mix_chunk`: each layer's `take` DRAINS its buffer | a wait mid-chunk after one layer drained would lose samples |
| pre-roll: open at the keyframe at or before t - preroll | sound.rs `open` | unchanged (a growing source still has its start) |
| RENDERGUARD-PTS: a block past the asked sample waits; a block past the run is the run's end | sound.rs `fill` `pend` | unchanged and composes: the run's end grows with the schedule |
| offline `render_all` runs to the range's end | render.rs:422 | an export needs an end |
| a keyframe at or before t exists, else `NoStream` | video.rs `frame` / sound.rs `open` | a seek into the not-yet-buffered tail |

== DESIGN: the core waits; the face says only "more arrived" and "this is the end" ==
THE SHAPE: SOURCE-LEVEL, not a new outcome on pull / read. The renderer already holds `&S` at every call that pulls. A
new enum variant on `pull` / `read` would change their signatures and break every impl (host, both test harnesses, the
bench's ring-3). A Source-level default changes none.
- `render::Growth { Fixed, Growing, Ended }`. `Source::growth(&self, src: SourceId) -> Growth`, with default `Fixed`.
  - `Fixed`: today, byte for byte.
  - `Growing`: more may arrive. A run's `Ok(None)` (pull or read), or a `keyframe_ns` of None, means NOT YET.
  - `Ended`: no more will come (end of stream). `Ok(None)` is the end, as today.
- RUN CONTRACT (doc-only, no signature change): a run of a source that answers `Growing` may return `Ok(None)` and, once
  the source has grown, MUST continue in order on the next pull / read (the face re-positions its decoder in the new data,
  as `refresh_live` does today). A `Fixed` source's runs are never pulled after `Ok(None)`.
- RENDERER (additive):
  - `Video::Waiting { at: i64 }`: the step `at` cannot be shown yet. NOTHING is presented and `next` does not advance; the
    same call later continues from the same step. With a clock, steps already due are still dropped as today; a dropped
    step that reaches the buffered end also waits.
  - `Sound::Waiting { at: u64 }`: the stream frame it stopped at. NOTHING is written, and no silence is invented as the
    film's. THE FACE'S CLOCK STALLS: an audio-clocked face's device runs dry, it pauses the device (R2's underrun rule,
    the Player's `live_stall` today); a wall-clocked face stops advancing `now` while the renderer says Waiting.
  - `Renderer::grow(&mut self, src: &S, idx: &dyn SourceIndex)`: the face's "more arrived". It re-reads `duration` and
    extends the render (below). It is a no-op when nothing grew.
  - "This is the end": the face's Source starts answering `Ended`. The next `Ok(None)` is the end; `Video::End` and
    `Sound::End` come after the last step.
- HOLD AND RESUME, EXACT:
  - Video: `show` / `back` treat `Ok(None)` under `Growing` as not-done (`done` stays false; nothing is consumed). `frame`
    returns `Waiting`, and the step is retried whole. The mix and stack runs follow the same rule: a step waits if any of
    its runs waits, and presents nothing partial.
  - Sound: a chunk is two-phase. First every layer is FILLED to the sample its take will need (`fill` only appends, so it
    is idempotent). If any layer waits, the chunk returns Waiting with nothing drained. Only then are the layers taken.
    `soft` (the sinc's reach, the kept stretch) WAITS while `Growing`, and reads short only once `Ended` or `Fixed`.
  - Reversed, rated, kept-pitch layers, a dissolve and a crossfade wait like any other (no refusal). A reversed window
    reads its run's high end first, so it waits for the data up to that end.
  - Offline `render_all` / `render_video_all` on a range touching a `Growing` source: refused at the call by name,
    `Error::Growing { src }` ("an export needs the source's end"). A new Error variant: the host's `from_core` and export
    drive.rs's `DriveFail` gain one arm each (as RENDERGUARD's did), and the bench's ring-3 match is noted.
- DURATION GROWING (`grow`):
  - A LIVE CLIP is a clip whose `src_out` equals its source's duration at `Renderer::new` (or at the last `grow`) and that
    is the last on its track. `grow` extends every live clip and the range by the duration's increase, in WHOLE TICKS
    (`SourceIndex::duration`'s whole ticks: a partly buffered last tick is not a tick yet).
  - It then schedules ONLY the new tail `[old_end, new_end)` over the extended timeline, and splices it in at the seam (in
    render.rs; schedule.rs is untouched):
    - video: when the seam's first tail step continues the last step (same source and slot, src_t the continuation), its
      `seek` is cleared;
    - audio: when the tail's first run continues the last run (the same layers, contiguous), the runs MERGE (`len`
      extended).
  - What was played is never rebuilt. Anything else at the seam keeps the schedule's seek: still byte-exact by the
    keyframe and pre-roll rules, just a reopen.
  - The split-equivalence test proves the seam.
- SEEK INTO THE NOT-YET-BUFFERED: a new `Renderer` over a range starting at `t`. When `keyframe_ns(t)` is None: `Growing`
  -> `Waiting` (the open is retried on the next call); `Ended` / `Fixed` -> `Error::NoStream`, today's named refusal.
- A GAP (a pts jump inside a run): today's rules. The picture holds; the sound's hole is silence (fill's hole). This is
  the Player's behaviour, not HTML's stall-at-gap.
- END OF STREAM: `Ended`, as above; RENDERGUARD-PTS's "a block past the run is the run's end" composes (the run's end
  grows with `grow`).
- SOURCECADENCE (another executor, in schedule.rs / Options): steps from the source's own picture times. Composition: a
  cadence schedule grows the same way. `grow` schedules the tail on the cadence's times as the pictures arrive. I add
  only to render.rs, additively, and name my lines. If SOURCECADENCE lands first, `grow`'s tail scheduling calls whatever
  schedule entry it adds.
- THE SPANS READER (another executor, in demux_core, at design-pass; coordinated in words only): a ReadAt whose `len()`
  is fixed at open cannot see a file still being written. I recommend a `grow(new_len)` step on the reader (keeps its
  parsed index; re-reads only the tail) over a re-open (re-parses). A torn last fragment stays torn until the next grow.
  The face's Source answers `Growing` while the file is open for writing and `Ended` when the writer closes it.

== TESTS (render/tests.rs plus a growing synthetic source; one go-red each) ==
- SPLIT EQUIVALENCE (the proof): the synthetic source made to grow. Its runs see an `avail` limit (frames up to tick k,
  samples up to sample s) and answer `Ok(None)` past it under `Growing`. The source is fed in pieces at EVERY step
  boundary and at mid-step and mid-chunk splits (1, 7, CHUNK - 1, CHUNK + 1 samples). Calling `grow` and retrying through
  every `Waiting`, the frames and the PCM equal the whole source's render byte for byte. Covered: a cut, a dissolve, an
  audio crossfade, a reversed run, a rated (sinc) run and a kept-pitch run.
- A wait in the middle of a dissolve, of a crossfade and of a reversed run: Waiting, nothing presented or written, then
  resumed exact.
- The stop seam during a wait: a render dropped mid-wait and a fresh `Renderer` from the waiting tick give the frames of
  the uninterrupted one.
- `Fixed` is byte-identical: the whole render:: suite unchanged.
- `render_all` on a `Growing` source: `Error::Growing` by name.
- A seek into the tail: `Waiting` until it arrives; under `Ended`, `NoStream`.
- The size and pts guards (RENDERGUARD) unchanged under growth; the lies tests pass.
- Go-reds: `done` set on `Growing`; the chunk drains before the all-ready check; `soft` reads short while `Growing`; the
  seam keeps its seek; the merge skipped; `render_all` admitted.
- HOST, if cheap (SR1433): the MSE pin's fixture (2 s fMP4, two fragments) through `MediaSourceFeed` into a test Source
  over `feed.demuxer()` (the host's decoders); the renderer holds after 25 steps and resumes to 50, each once. Not cheap
  if the host Source needs a growing demuxer it does not have: then it is owed to PLAYERFACE, and the Player is not
  switched in this arc.

== COMMIT SPLIT ==
- SR1431 (core: wait and resume): `Growth`, `Source::growth`, `Video::Waiting`, `Sound::Waiting`, the hold rules in video
  and sound (the two-phase chunk, `soft` under growth), `Error::Growing` plus the two face arms (nle.rs `from_core`,
  export_core drive.rs's `DriveFail` and its `Video` match arm, unreachable offline). Tests: split equivalence at a fixed
  range, the mid-mix waits, the stop seam, `Fixed` unchanged.
- SR1432 (core: duration growing and seek): `Renderer::grow`, the live clip, the tail splice (seek cleared, runs merged),
  seek into the tail. Tests: split equivalence while the duration grows, at every step boundary.
- SR1433 (host proof, if cheap): the MSE fixture through the renderer.

== THE LINES I ADD (render*.rs, additive) ==
- render.rs: `Growth`; `Source::growth` (default); `Video::Waiting`; `Sound::Waiting`; `Error::Growing`; `Renderer::grow`
  and its splice; `video` / `sound` / `render_all` returning Waiting / refusing; a `Renderer` field for each live clip.
- render/video.rs: `pull` / `show` / `back` not-done under Growing; `frame`'s keyframe None under Growing.
- render/sound.rs: `fill` under Growing (`soft` waits); `mix_chunk`'s all-ready phase before any take.
- No line in schedule.rs.
- Outside render*.rs: export_core drive.rs (one `Video` arm and one `DriveFail` arm) and nle.rs `from_core` (one arm).
