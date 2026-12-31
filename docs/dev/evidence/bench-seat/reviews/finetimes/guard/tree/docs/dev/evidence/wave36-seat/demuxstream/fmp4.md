# STREAM-FMP4 — fragmented MP4 as ring 3's end state: the measure (owed, NOT built)

DEMUX-STREAM-TABLE SR1398, executor striaexport, at 72e3c5735 (after SR1397). MEASURE condition 5: this file is the
fMP4 measure, for the coordinator to cut as its own arc.

## Who reads it (measured)

- **demux_core's reader** parses `moof` / `traf` / `tfhd` / `tfdt` / `trun`. See `src/mp4.rs:4` (progressive and
  fragmented), the fragment loop at `:157-158` (`parse_moof` per top-level `moof`), and `src/fragment.rs` (the MSE model).
  **Measured:** the 2-hour shape written fragmented by the one-shot, `build::mp4_with` with `fragment: 25`, opens with
  `Demuxer::open` and reads back all 517,500 samples. The same holds with `sidx` + `mfra`.
- **Stria's MSE path** (`stria::media_source::MediaSourceFeed` over `demux::fragment::MediaSourceModel`) takes a
  fragmented file as an initialization segment plus one media segment per `moof` + `mdat`
  (`handlers/stria/tests/media.rs:245-258`, `fmp4_segments`).
- **Players outside UnaOS** read fragmented MP4 as a matter of course (it is the MSE / DASH / HLS-fMP4 form). Each
  `moof` must precede its `mdat`.

## Who writes it

Only the one-shot `build::mp4_with` (`Mp4Options::fragment > 0`, `mp4_fragmented`). It holds every track whole, and it
cuts a fragment every `fragment` samples OF EACH TRACK, so with 25 the AAC fragments are 0.53 s against the video's 1 s.
A streamed writer would cut by time, at a video keyframe.

## The file's cost (measured: `probe-fmp4.rs`, output `logs/fmp4-probe.txt`, demux_core at 72e3c5735)

The 2-hour shape is 180,000 avc1 frames (an IDR every 25) and 337,500 AAC units, with payloads of 1 to 3 bytes so that
the file is its boxes. "Boxes" is the file length minus 1,035,000 B of payload.

| file | length | boxes | boxes per sample |
|---|---|---|---|
| progressive (the `moov` at the end; SR1396 / SR1397's road) | 5,204,861 B | 4,169,861 B | **8.06 B** |
| fragmented, 25 samples per track per fragment (13,500 fragments) | 11,072,885 B | 10,037,885 B | **19.40 B** |
| fragmented + `sidx` + `mfra` | 11,628,297 B | 10,593,297 B | 20.47 B |

A `trun` with four fields per sample (duration, size, flags, composition offset) costs 16 B per sample, plus each
fragment's `moof` / `mfhd` / `traf` / `tfhd` / `tfdt` headers. A streamed writer that set `trex` / `tfhd` defaults (a
constant AAC duration, video flags only when they differ) would write less. Even so, the file grows by about 5.9 MB in 2
hours over the progressive index, against a coded film of about 7 GB at 8 Mb/s.

## The writer's memory (computed from the box layout; NOT measured, nothing is built)

- **Progressive, after this arc:** 8.06 B per sample held until finish, 4.31 MB at the finish peak for 2 hours
  (measured, SR1397).
- **A streamed fMP4:** one fragment's table, i.e. its `trun` entries (16 B x (25 video + about 47 AAC) per 1 s fragment:
  about 1.2 KiB). It also needs the fragment's coded units, because the `moof` (with each `trun`'s data offset) precedes
  its `mdat`. Either:
  - hold them until the cut: about 1 s, about 1 MB at 8 Mb/s; or
  - reserve the `moof`'s bytes before the `mdat`. Its size is fixed once the fragment's sample counts are, so a writer
    that cuts at a known count, or fills the reserved space with a `free` box, holds no unit.
- **Either way, constant in the film's length.** That is the term SR1397 leaves linear (8 B/sample).

## What else it gives

- **A file playable while it grows:** each fragment is whole once written, so a tail reader or MSE can follow it.
- **The stop rule, `export_core::Export::stop`:** a cancelled or refused export is whole up to its last fragment.
  Today a progressive movie that never got its `moov` is removed, as "an unfinished movie". A partial fMP4 would be
  KEPT. That is a change to the stop rule's table and its test matrix.

## What the reader holds (measured; an observation for the bench, not this arc's)

`Demuxer::open` held **28,981,358 B for the 2-hour file (56.0 B/sample) on every road**: progressive, fragmented, and
fragmented with indexes. Its peak was 58.0 MB progressive and 73.0 MB fragmented. Fragmenting the file does not shrink
the READER's index. A player of a 2-hour export holds about 29 MB of sample index. The same compact table
(`build/table.rs`) could serve the reader. Not built, and not owed by this arc; named so the bench can cut it if it
wants (DEMUX-READ-TABLE).

## Owed: STREAM-FMP4 (recommended as ring 3's end state)

The pieces:
- a `MuxStream::Fmp4` arm. It begins after the first unit (the avcC), writes `mvex` + `trex`, cuts fragments at a
  video keyframe by time, and puts the AAC priming edit list and the chapters in the `moov` as today; `sidx` / `mfra`
  are optional;
- the one-shot `mp4_fragmented` moved onto the SR1396 `moov.rs` emitter, so `trun` / `traf` have one writer;
- the stop rule's table changed (a partial fMP4 is whole) and its test matrix extended.

Order: after DEMUX-STREAM-TABLE (this arc makes the progressive index 8 B/sample; STREAM-FMP4 makes the writer's
memory constant).
