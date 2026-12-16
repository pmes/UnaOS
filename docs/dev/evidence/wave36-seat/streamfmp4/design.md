# STREAM-FMP4 — design (executor striaexport, base e7074884f, ledger SR1403-SR1406)

## ALIGN
- **Handler:** Stria (A/V). **Seat:** shared-core.
- **One writer, R104 / BP-shape-2:** demux_core's streamed fragmented MP4 is ONE no_std writer. It is a
  `MuxStream::Fmp4` arm over a new `build::Fmp4Stream`, and its `moof` / `traf` / `trun` come from ONE emitter that the
  one-shot `mp4_fragmented` moves onto too. export_core gains the choice; the stop rule gains its row.
- **Kernel:** it calls only `MuxStream::begin` / `track` / `respec` / `push` / `finish`, by method, with no match on
  `MuxStream` or `Container` (video/export.rs:111, :291, :720 at a764e87ca). A new arm therefore changes no kernel line.
  `Container` stays {Mp4, Mkv}, the extension rule: a fragmented MP4 is an `.mp4`, a layout and not a container.
- **Rows kept:** BP-shape-10 (no dependency; NO feature, see section 8), BP-handlers-4/-6 (the reader untouched), and
  BP-handlers-14.
- **LAWS:** §3 (a sibling past the cap, ledger rows), §5 (go-red each; counts carry the sha), R131 (measured first:
  the probes below), R139 (a failed write leaves nothing), R143.

## 0. Measured for this design (scratch probes, demux_core at e7074884f; output in evidence `logs/`)
1. **Every-offset cut** (`cut.rs`): the one-shot's fragmented file (100 frames with B pictures + AAC, 8 fragments,
   10,117 B) cut at EVERY byte of its last fragment. There was no panic on any open.
   - `Demuxer::open` / `open_indexed`: the whole file is REFUSED for every cut from +8 to the end
     (`Invalid("box size outside its parent")`, or `Truncated` for cuts inside the trun); 275 samples only for cuts
     +0..+7.
   - `open_partial`: the whole fragments read (275) when the cut is in the last `mdat`, plus each whole sample past it,
     BUT it is refused for every cut inside the last `moof` (+16..+279).
   - **So the reader does NOT stop cleanly at a torn moof. The WRITER must never leave one** (section 5).
2. **The reader's heap** (`readidx.rs`, 2-hour shape; `size_of::<Sample>()` = 56):
   - progressive: 29.0 MB (`open_indexed` falls back to a full open);
   - fragmented + `mfra`: 1,003,852 B held (20,700 index points, both tracks);
   - fragmented + `sidx`: 313,228 B (7,200 points);
   - a `load_at` window: 50 samples (one fragment), +2,800 B.

   The file's own bytes are not counted: every open takes the file as a `Vec<u8>`.
3. **From DEMUX-STREAM-TABLE** (fmp4.md): today's one-shot fragmented boxes cost 19.40 B/sample against 8.06
   progressive (every trun field per sample, both tracks).

## 1. Layout (the moov FIRST, the film's length unknown)
`ftyp` (today's: isom / iso6 / av01 / mp41), then `moov`, then `moof` + `mdat` per fragment, then `mfra` at finish
(optional, see below).

- **When the moov is written:** at the FIRST fragment's cut, not at `begin`. By then both tracks exist: the avcC comes
  with the first video unit, and export_core declares the audio track at its first packet, inside the first second by
  drive's order. A track declared after the moov is out is refused by name ("fragmented: track N declared after the
  first fragment").
- **mvhd / tkhd / mdhd duration: 0. No `mehd`.** NOT patched at finish: then **finish makes NO write below the end and
  the fMP4 sink is APPEND-ONLY.** That holds for the muxed file alone; the WAV header and progressive MP4 still patch.
  - demux_core's reader: `declared_ns` gives None for 0 and no `mehd`; track durations come from the samples
    (lib.rs open_with), measured by the probes above.
  - Players, RECALLED with medium confidence: ffmpeg / mpv / VLC and Chromium (ffmpeg's demuxer) take the duration from
    the fragments, and from `mfra` when present. Firefox's MP4 parser walks the moofs. A player that trusts only
    mvhd may show no duration or a growing one.
  - The alternative is a `mehd` written at finish: one 8-byte write below the end, which buys a declared duration and
    loses append-only. Not recommended; offered.
- **`mvex`:** a `trex` per track with sample_description_index 1 and defaults: duration (video tb.num, AAC 1024, PCM
  1024), size 0, flags (video non-sync 0x01010000, audio sync 0x02000000).
- **AAC priming edit list:** `elst` [(segment_duration 0, media_time = priming, rate 1)].
  - Duration 0 because the length is unknown. demux_core reads it as the shift with no gapless end (mp4.rs:320-323:
    `play_ns` only when dur > 0). The end trim (at most 1023 frames, 21 ms) is lost on this road; stated.
  - Players, RECALLED with medium confidence: ffmpeg writes and honours a zero-duration elst in fragmented files.
- **AAC `esds`:** biggest unit and average rate unknown at the moov, so it carries the bound rather than the measure:
  - bufferSizeDB = 768 B x channels (6144 bits per channel, ISO 14496-3's frame maximum);
  - maxBitrate = `aac_max_bitrate`;
  - avg = the asked kbps.

  No `respec` on this road: Export states the spec at the track's creation.
- **Video `btrt`:** the encoder hint's (buffer, max), with avg = the asked kbps when the stream is rate-controlled;
  otherwise no btrt. Today's btrt avg is measured at finish.
- **colour `colr` / `mdcv` / `clli`:** known at the first frame (Export fixes it before the first unit): in the moov,
  as today.
- **Chapters:** `udta` / `chpl` in the moov, known at begin (`Options::chapters`), as today.
- **`sidx`:** NOT written. It must precede the fragments it indexes (its first_offset is unsigned), so a streamed
  writer would need a write below the end.
- **`mfra`:** appended at finish, with tfra for the video track only (the audio track's when there is no video): 7,200
  entries for 2 h, against 20,700 for both tracks. The reader's `open_indexed` uses any track's points.
  - Cost: the WRITER holds 16 B per fragment (time u64, offset u64): 115 KB at 2 h, 1.15 MB at 20 h. That is the one
    term that grows. Off: memory is constant but `open_indexed` falls back to a full open.
  - **Recommendation: ON** (Stria's editor opens with `open_indexed`, nle.rs:158).

## 2. The fragment rule
- **Target 1 s.**
  - **With video:** a fragment is cut when a video KEYFRAME unit is pushed and the held video spans at least 1 s. The
    keyframe opens the next fragment. The encoder's default GOP is fps frames (export_core options.rs:80: an IDR a
    second), so fragments are 1 s by default and scenecut IDRs never cut sooner than 1 s.
  - **Hard cap**, so memory is bounded whatever the GOP: 10 s of media OR 16 MiB of held units, whichever comes first.
    The cut then falls at the next video unit, and that fragment opens on a non-sync sample, which its flags say.
  - **Audio-only** (an audio movie, or a PNG / raw video beside it): cut every 1 s of audio (47 AAC units, or 47
    1024-frame PCM packets at 48 kHz).
  - **Video-only:** the keyframe rule.
- **Interleave:** one `traf` per track, the video's samples then the audio's in the `mdat`. The one-shot writes them the
  same way: per track, contiguous.
  - drive's order guarantees that Export pushes each video unit, then the audio due by that frame's end
    (`stream_pcm`'s rule). So at a cut, the closing fragment holds the audio due up to the cutting keyframe's dts.
  - The audio tail after the last frame goes into the final fragment at finish.
- **B pictures:** a `trun` composition offset per sample (version 1, signed), as the one-shot writes it. An IDR ends
  the encoder's reorder window, so a fragment cut at a keyframe never splits a B group.
- **trun fields:** only what varies within the traf.
  - A constant duration goes to `tfhd` default_sample_duration.
  - Constant flags (audio) go to the default flags; video uses first_sample_flags + default non-sync.
  - Composition offsets only when one is non-zero.
  - Video therefore costs 4 B per sample (8 with B pictures) and audio 4 B, plus about 200 B per fragment. ESTIMATED
    about 3.5 MB for 2 h (6.8 B/sample) against 8.06 progressive; measured at build.
  - The reader takes tfhd defaults (mp4.rs:786-790).

## 3. Memory: HOLD the fragment, write it whole (chosen)
- **What is held:** one fragment's units (their `SampleSpec`s moved in, no copy) and its trun entries (16 B a sample,
  in Vecs reused from fragment to fragment, never shrunk). At the cut, ONE pass writes moof + mdat header + units
  through SinkOut's 64 KiB buffer (units of 64 KiB or more go straight through).
- **Closed form:** held = Σ units in the fragment + 16 x samples + the Vecs' capacity (the largest fragment met) + 64
  KiB during the write (+ 16 B per fragment for `mfra`).
  - At 8 Mb/s with 1 s fragments: about 1 MB.
  - With the cap: at most 16 MiB + 64 KiB, whatever the length.
  - Progressive, after DEMUX-STREAM-TABLE: 4.3 MB at 2 h, 43 MB at 20 h.
- **The other choice, rejected:** reserve the moof's bytes and write units through.
  - Memory would be about 2 KiB, but the count is unknown until the cut, so the moof would be reserved at a maximum and
    padded with `free`, then filled by a write BELOW the end once per fragment.
  - Until then a tail reader sees zeros where the moof goes, and a crash leaves a torn moof: the very case §0.1 shows
    the reader refuses whole.
  - Holding the fragment keeps every fragment whole the moment it lands, and append-only.
- **Proof:** a counting-allocator test at 10 s, 2 h and 20 h shapes (fixed per-frame sizes): **the three peaks equal**
  with mfra off, and with mfra on, peak = the same + 16 B x fragments exactly.

## 4. THE DEFAULT (you decide). The options and their costs
Compatibility, RECALLED:
- **Fragmented MP4:** plays in Chrome / Firefox / Safari, VLC, mpv / ffmpeg, recent QuickTime and Windows' player
  (medium-high confidence). Older hardware players, some TVs and car units, and older editors may show no duration, not
  seek, or not play (medium confidence, no list I would stand behind). Upload sites remux or transcode and accept it
  (medium).
- **Progressive with moov at the end (today's):** universal for local files. Web streaming of a moov-at-end file waits
  for the moov (a range request).

The options:
- **A. Progressive stays the default; fragmented is a named choice** ("can be played while it is being written; safe if
  interrupted").
  - Cost: one more road to test; the person chooses.
  - Memory: 8 B/sample on progressive, constant on fMP4.
- **B. Fragmented the default.**
  - Cost: the compatibility tail above.
  - Gain: every export is safe if interrupted.
- **C. Fragmented while running, SEALED to progressive at finish.**
  - Append a progressive moov whose stco points into the existing mdats, and relabel the first moov and every `moof` as
    `free` (one 4-byte write per fragment: 7,200 writes at 2 h; plus the moov append).
  - No media copy, but the compact table must be held all run (8 B/sample: no longer constant).
  - The seal is not atomic: between the relabel and the new moov the file has no valid moov.
  - Cancelled before the seal: an fMP4, whole up to its last fragment.
- **D. Faststart** (the moov moved to the front).
  - Needs a read-back (export_core's `Files` has no read) and a rewrite of the whole file: 7.2 GB at 2 h and 8 Mb/s,
    read + write, or a temp file of the same size.
  - Not cheap, and today's progressive is not faststart either.

**My recommendation is A** (your lean), with C named as a later cut if the safety must be the default.

## 5. The stop rule (export_core `Export::stop`)
- **A fragmented movie is "whole" from its FIRST written fragment** (`MuxStream::fragments()` > 0 marks it).
- **Cancelled / Failed: KEPT.** The held, unwritten fragment is DROPPED, not written: the file is whole up to its last
  complete fragment, and no truncate is needed.
  - Because the writer appends a fragment only once it is complete, no stop leaves a torn fragment. Every fragment is
    written in one pass, and Cancelled / Failed happen between pushes.
  - A crash mid-write could tear one. The §0.1 measure says the reader then refuses the file. A reader fix
    (open_partial stopping at a torn moof) is outside these files: named owed, DEMUX-TORN-MOOF.
- **Before its first fragment: removed,** as today's unfinished movie.
- **WriteFailed: everything removed** (R139), unchanged.
- **The words in Left:** `Left` gains `movie: Option<(String, u64)>`, the kept fMP4 and the ns it holds. `words()` then
  reads "1 partial file left (movie.mp4: the first 1:23)". The other words are unchanged.

## 6. Proof (R143: tests by name while building; suites ONCE at the last commit)
- **First, before any move:** moov_bytes gains the one-shot fragmented cases (B pictures, AAC + its edit list, colour +
  btrt, chapters, sdtp, sidx, mfra). They are pinned on e7074884f and committed alone, as SR1403 step 1. The two
  fragmented pins from c14639468 stay.
- **mp4_fragmented onto the one emitter:** every pin green unedited. Go-red: one trun byte.
- **The streamed fMP4 parsed back:**
  - the same tracks, dts / pts, sizes, keyframes, data, chapters and colour as the PROGRESSIVE stream of the same
    units;
  - the edit list's shift the same; the duration 0 stated;
  - with and without B pictures, AAC, PCM, video-only, audio-only.
- **The every-offset cut test on the streamed file:**
  - cut at each fragment boundary, `open` reads exactly the fragments before it;
  - after `Export::stop(Cancelled)` at every unit count of a short export, the kept file opens with `open` (not
    `open_partial`), whole.
- **Memory:** 10 s / 2 h / 20 h peaks equal (mfra off); the mfra term exact.
- **Append-only:** a sink that REFUSES any write below its end takes the whole fMP4 export. Go-red: a mehd patch
  turns it red.
- **export_core through drive:** the six-output x cause matrix gains the fMP4 row (kept on Cancelled / Failed, removed
  on WriteFailed, `Left::words`). Go-red each: a fragment written torn on stop; the held fragment flushed; and so on.
- **no_std**, with a go-red.

## 7. The READER (question 7): measured shape, NOT built
- **Today:** a full open holds 56 B per sample in one merged `order: Vec<Sample>`: 29.0 MB for 2 h, 58 MB at the
  merge peak.
  - The callers read it as `&[Sample]` / iterators: `samples()`, `track_samples()`, `samples_from()`. That is 61 call
    sites across 7 crates (stria, aether devtools, the kernel's bt/avdtp, sbc_core, audio_core mp3, demux_core
    fragment).
- **A compact reader table** (the build/table.rs shape: about 8 B a sample, giving 4.3 MB at 2 h) would mean either
  changing `samples() -> &[Sample]` to an iterator for every caller, or keeping a window of decoded `Sample`s over the
  compact table. That is a reader arc of its own (DEMUX-READ-TABLE), touching those 7 crates.
- **A fragmented file with an index already does better, today, with no reader change.** `open_indexed` holds
  1,003,852 B (mfra, both tracks) or 313,228 B (sidx), plus one fragment's window: 50 samples, 2.8 KB. That is the
  current fragment's table only, as asked. With mfra for video only (as proposed), the points match sidx's 7,200 (about
  0.3 MB).
- **What dominates playback is not the table.** Every open takes the WHOLE FILE as a `Vec<u8>`: 7.2 GB for 2 h at
  8 Mb/s. A reader that reads spans from a file handle is the change that matters to ring-3 playback, more than either
  table. Named, not owed by this arc: DEMUX-READ-SPANS.

## 8. Feature: none
The fMP4 code is no_std and dependency-free, and the kernel never constructs it, so its linker drops it. A feature
would be one more for the bench to ratchet, for no kernel byte. If the bench prefers it gated, `fmp4`
(default-off for the kernel, on for export_core) is a two-line change.

## 9. Files and commits (after PASS)
- **SR1403** `demux_core: STREAM-FMP4 — the one fragment emitter`.
  - Step 1: the moov_bytes fragmented pins on e7074884f, committed alone.
  - Step 2: `src/build/frag.rs` (new: the moof / traf / trun / mfra emitter over `moov::Out`); `mp4_fragmented` moved
    onto it (build.rs shrinks).
- **SR1404** `demux_core: STREAM-FMP4 — the streamed fragmented MP4`. `Fmp4Stream` in `src/build/fmp4.rs` (new) and the
  `MuxStream::Fmp4` arm (`MuxStream::begin_fragmented(sink, FragRule)`). Tests: `tests/fmp4_stream.rs` (parse-back,
  cuts, append-only) and `tests/fmp4_heap.rs` (its own counting binary).
- **SR1405** `export_core: STREAM-FMP4 — the choice and the stop rule's row`.
  - `Options::fragmented` (default false under option A) and sink.rs: the AAC spec at creation, the extras before the
    first cut, the movie whole from its first fragment, `Left`'s movie and words.
  - Tests: stop / stream / drive. memory.md: the fMP4 row.
  - Under A, the host face does NOT offer it yet. If you want it offered: `export_as_with`'s Options literal gains
    `fragmented` (nle_export.rs:214) and its two callers pass the face's choice (nle_face.rs:2229, :5111).
- **SR1406:** evidence `docs/dev/evidence/wave36-seat/streamfmp4/`, the owed list (DEMUX-TORN-MOOF, DEMUX-READ-TABLE,
  DEMUX-READ-SPANS, the seal C if wanted), and the one final run.
- Each commit gets a LEDGER row at the end, gates, ledger-check and whole binaries. Nothing under unaos/crates,
  timeline_core, or handlers (unless you ask for the face line).

## 10. Decisions I need from you
1. The default (section 4): A / B / C.
2. `mfra` ON (115 KB at 2 h, 1.15 MB at 20 h in the writer) or OFF (constant).
3. `mehd` absent (append-only, recommended) or patched at finish.
4. The host face offering the choice now, or later.
