# DEMUX-STREAM-TABLE — design (executor striaexport, base c14639468, ledger SR1396-SR1398)

## ALIGN
(a) CODEX handler: **Stria** (A/V). demux_core is Stria's container core (BP-handlers-4/-6). Seat: `shared-core`.
(b) BP-shape-2 / BP-handlers-4 / R104:
- The capability is demux_core's streamed MP4 writer, `build::Mp4Stream`: ONE no_std core.
- Its callers, all unchanged in signature:
  - export_core, so both export faces: the host's `nle_export` and STRIA.ELF;
  - the kernel's `video/export.rs` through `MuxStream`. It is kernel-linked, and the kernel gains the smaller index
    with no line of its own.
- No line lands outside demux_core, except one figure-only document, export_core's `memory.md`.
(c) Rows:
- KEPT BP-shape-2: the work stays in the one core.
- KEPT BP-shape-10: no dependency and no feature added; demux_core keeps `[dependencies]` empty.
- KEPT BP-handlers-4.
- KEPT BP-handlers-6: the reader is untouched.
- KEPT BP-handlers-14: its export clause names `build::MuxStream`, unchanged.
(d) LAWS:
- §3: one arc, ledger rows, a sibling file past the cap.
- §5: go-red by mutation; `cmd > log`; counts carry the sha. Byte identity is measured, never argued.
- R143 (as quoted in the brief).
- R131: measure first. The probe below is that measure.

## 1. Measured (probe: counting global allocator, its own binary in scratch, `cargo run --release`, demux_core at c14639468)
The 2-hour shape: 180,000 video samples at 25 fps, an IDR every 25, and 337,500 AAC samples of 1024 frames at 48 kHz,
interleaved at each frame's end. Payloads are 1 to 3 bytes: the file's bytes are not the index.

| Mp4Stream today | 2,875 samples | 287,500 | **517,500 (2 h)** | 517,500, B pictures |
|---|---|---|---|---|
| heap after the pushes | 64.3 B/sample | 82.1 | **91.2 (47.2 MB)** | 91.2 |
| peak during the pushes | 81.4 | 103.9 | **115.5 (59.8 MB)** | 115.5 |
| peak during `finish` | 105.2 | 123.5 | **133.4 (69.1 MB)** | 136.2 (70.5 MB) |
| the moov written to the file | 8.4 | 8.1 | **8.1 (4.2 MB)** | 10.8 (5.6 MB) |

- **What each entry holds:**
  - a whole `SampleSpec`: an emptied `Vec<u8>` (24 B), dts, pts, duration and keyframe, padded to 48 B;
  - plus `sizes: Vec<u32>` and `offsets: Vec<u64>`;
  - so 60 B, then x1.5 to 2 from capacity doubling, plus the realloc overlap at the peak.
- **What `finish` costs:** it builds the whole moov in RAM, and `trak` copies the tables through every nested box
  (`fbx`, `bx`, `cat`, stbl, minf, mdia, trak, moov). The finish peak is a further 20 B/sample.
- **My memory.md figure was wrong:** "about 31 MB" is really 47 MB held, 60 MB at the push peak and 69 MB at finish.
  That correction is part of this arc.
- **What the moov actually needs per sample:**
  - `stsz`: the size (u32);
  - `stco` / `co64`: the offset (streamed: one chunk per sample);
  - `stts`: the duration, written as runs;
  - `ctts`: pts - dts, written as runs, present only when some sample differs;
  - `stss`: the keyframe indices, present only when some sample is not a keyframe;
  - the track duration: max(pts + duration);
  - `sdtp` comes from the caller's `Mp4Extras`, not from the table.
  Nothing else per sample.
- **Matroska (`MkvStream`), measured the same way:** 197 KB after the pushes for 2 hours (1.1 B per video sample: one
  24-B cue per keyframe plus the track list); finish peak 557 KB. It has the same shape and is small: no change.
- **build.rs is 2,628 lines,** past the 1,500 cap, so the new code goes in siblings (`src/build/*.rs`) and the moved
  code shrinks build.rs.

## 2. Design (the written file byte-identical on BOTH roads: no box changes)
**D1 — ONE moov writer, streamed (SR1396).** The trak / mvhd / udta emitter moves to `src/build/moov.rs` and writes
into an `Out`:
- `VecOut`: the one-shot `mp4_with` / `mp4_fragmented`, writing into the same `Vec`.
- `SinkOut`: `Mp4Stream::finish`, through a fixed 64 KiB buffer, flushed to the `Sink`.

Each box writes a placeholder size, its body, then patches the size: inside the buffer when the header is still there,
else by `write_at` (the Sink already patches the mdat size). It reads the per-sample facts from ONE `Table` (D2). The
one-shot builds its `Table` from its `MediaTrack`s. So the box bytes come from one emitter on both roads: today's two
callers of `trak` become one writer, not two, and the finish peak drops by the moov and its copies.

**D2 — the compact streamed table (SR1397)**, in `src/build/table.rs`:
- **Sizes:** u32, 4 B/sample.
- **Offsets:** u32 delta from the track's previous sample, 4 B/sample. A delta of 4 GiB or more escapes to a side list
  of (index, u64), empty in practice.
- **Durations and pts - dts:** runs (count, value). They grow only on a change: constant video and audio cost one run.
  With B pictures the composition runs alternate, up to 8 B per video sample.
- **Keyframes:** nothing while every sample is a keyframe (audio); else the keyframe indices (video: 4 B per IDR).
- **The track duration:** one running max.
- **Storage** is `Blocks<T>`: fixed blocks of 8,192 entries, allocated exactly. No Vec doubling and no realloc copy, so
  the peak is the final size plus less than one block per table.

Bytes per sample, after (`Blocks` granularity aside):
| track | today | after |
|---|---|---|
| video, no B | ~91 (60 + doubling) | **8.16** (8 + 4/25 for the IDR list) |
| video, B pictures | ~91 | up to **16.16** (+ the alternating composition runs) |
| AAC (sizes vary) | ~91 | **8** |
| PCM16 (constant packets) | ~91 | **8** |

- **2 hours (517,500 samples):** after the pushes about **4.17 MB**; push peak = the same + under 0.2 MB of open
  blocks; finish peak = that + the 64 KiB buffer, **under 4.5 MB**. With B pictures, add 1.44 MB: **under 6 MB**.
- **Today:** 47 / 60 / 69 MB.
- **Growth:** linear, slope 8.0 B per (no-B) sample.

**D3 — no Vec doubling:** `Blocks<T>`, as above. Its outer pointer list grows by doubling, but it holds one pointer per
8,192 samples (about 500 B for 2 hours).

**Not taken: (2) several samples per chunk.** It would change `stsc` / `stco` bytes (the file moves) to save at most
about 4 B per audio sample, and the index is already 8 B. A player sees standard `stsc` runs; ffmpeg writes them.
demux_core's one-shot writes one sample per chunk by default (`Mp4Options::chunk` 0 -> 1), as the stream does.
MEASURED-NOT-NEEDED.

## 3. Fragmented MP4 as ring 3's end state (NOT built here; owed STREAM-FMP4)
- **Who reads it:**
  - demux_core's reader parses `moof` / `traf` / `tfhd` / `tfdt` / `trun` (mp4.rs:4-13, the fragment loop at :157;
    `fragment.rs`).
  - Stria's MSE path plays fragmented files (handlers/stria/tests/media.rs:245-258 cuts one at its boxes).
- **Who writes it:** `mp4_fragmented`, one-shot only: it holds every track.
- **What it would give:**
  - constant memory: one fragment's table, plus its coded units, since a `moof` precedes its `mdat` (about 1 s of video,
    about 1 MB at 8 Mb/s);
  - a file playable while it grows;
  - under the stop rule, a cancelled export that is WHOLE up to its last fragment: it would be kept, not removed.
- **Its cost:**
  - a `MuxStream::Fmp4` arm (begin after the first unit: the avcC; fragments cut at a video keyframe; mvex + trex;
    the AAC priming edit list and the chapters in the moov as today; sidx / mfra optional);
  - the one-shot `mp4_fragmented` onto the same `moov.rs` emitter;
  - a change to the stop rule's table (a partial fMP4 is whole).
- **Recommendation:** the right end state for ring 3, after this arc. This arc makes the progressive stream's index
  8 B/sample. STREAM-FMP4 makes it constant.

## 4. Proof plan (R143: by name while building; demux_core, export_core, stria, nle suites ONCE at the last commit)
- **Byte identity, pinned BEFORE any edit:** a new `tests/moov_bytes.rs`. Its first run is on today's code, and that
  run's digests become the pins. It covers:
  - FNV-1a of `mp4_with` over a matrix: progressive, chunk 1 and 3, co64, `edits`, `edit_lists`, `sdtp`, colour, btrt,
    chapters; fragmented with sidx and mfra;
  - `Mp4Stream`: with and without B pictures, an AAC `respec`, chapters, past 4 GiB (co64, the size only, a counting
    sink).
  Every existing test also stays green unedited: demux_core's `stream_kats` (`streamed_moov_is_the_one_shot_moov`,
  `streamed_interleave_is_the_one_shot`), the `chpl` kats, `stream_chpl.rs` (0xdaa58ef064234b9e), export_core,
  stria's nle_export pins, and nle.
- **Heap: `tests/stream_heap.rs`, its own binary with a counting `#[global_allocator]`:**
  - N = 1,000, 100,000 and 1,000,000 no-B samples in the 2-hour shape;
  - bytes per sample after the pushes pinned (8.16, video and AAC mixed: the exact closed form over `Blocks`
    granularity);
  - growth linear: (h(1e6) - h(1e5)) / 9e5 within 0.1 of 8.0;
  - push peak == the final size within one block per table;
  - finish peak <= final + 64 KiB + a fixed small term;
  - the 2-hour shape: finish peak under 4.5 MB (no B) and under 6 MB (B).
- **Go-reds:**
  - `Blocks` replaced by a doubling Vec: the peak == final test reds;
  - offsets stored as u64 per sample: the bytes-per-sample pin reds;
  - one byte of the emitter changed (an stsc field): a `moov_bytes` digest reds;
  - finish building the moov in a Vec: the finish-peak test reds.
- **no_std:** `cargo build -p demux_core` (the crate is `#![no_std]`), with a go-red: a planted std use.
- **Kernel closure:** no dependency, no feature, no public signature changed. `Mp4Stream` / `MuxStream` / `Sink` /
  `mp4_with` / `mux` keep their APIs, and `MediaTrack` and `SampleSpec` keep their fields. Nothing under unaos/crates
  changes; the bench rebuilds the kernel as always.
- **export_core `memory.md`:** the MP4-index row and the 2-hour figure corrected from the measure (before 47 / 60 /
  69 MB; after under 4.5 MB). No test pins those figures.

## 5. Files and commits
- **SR1396 `demux_core: DEMUX-STREAM-TABLE — one moov writer, streamed at finish`:**
  - new `src/build/moov.rs` (the `trak` / `mvhd` / `sample_entry` / `udta_chpl` emitter moved out of build.rs, over
    `Out` and `Table`);
  - build.rs: the moved code deleted, `mp4_with` / `mp4_fragmented` / `Mp4Stream::finish` call it;
  - `tests/moov_bytes.rs` (pins measured first); `stream_heap.rs` with the finish-peak test.
- **SR1397 `demux_core: DEMUX-STREAM-TABLE — the compact streamed sample table`:** new `src/build/table.rs`
  (`Blocks`, `Table`, the streamed push); `Mp4Stream` onto it; `stream_heap.rs` (the push and size tests, the 2-hour
  shape).
- **SR1398 `export_core: DEMUX-STREAM-TABLE — the window's figures`:** export_core `memory.md` corrected; evidence
  under `docs/dev/evidence/wave36-seat/demuxstream/` (this design, the probe and its output, suites, gates, ledger);
  owed STREAM-FMP4. Plus the one final run.
- Each commit gets a LEDGER row at the end (7 cells, `rmbp (Stria)`, `fixed-unflown`) and the MEASURE line;
  `./arroyo gates` and ledger-check run per commit.

## 6. Not moved / not changed
- The Matroska stream (measured small).
- The reader.
- The one-shot's sample model (`MediaTrack` keeps `SampleSpec`; the one-shot holds its data anyway).
- `stsc` / `stco` layout (road 2, not taken).
- fMP4 (owed STREAM-FMP4).
- Nothing in unaos/crates, timeline_core or handlers.
