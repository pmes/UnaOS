# STRIAEXPORT — what the export sink holds (the bench sizes the ring-3 window from this file)

Scope: `export_core::Export` on `Mux::Stream` (the ring-3 road, through `export_core::drive`), for a 1920x1080 H.264 +
AAC-LC stereo 48 kHz export of any length. The renderer's own peak is STRIARENDER's
(`docs/dev/evidence/wave36-seat/striarender/memory.md`: 47.5 MiB for its 3-track worst case); the decoders' reference frames
are the source's. Sizes are from the structures at 848a7708c + STRIARENDER C3/C4 (ae22e8e9d), on x86_64; counted, not
measured at run time.

| item | bytes | grows with the film? |
|---|---|---|
| h264enc_core `Encoder` planes `src` / `rec` / `refp` / `fwd` (`h264enc_core/src/lib.rs:442-448`) at 1920x1088 4:2:0 | 4 x 3,133,440 = 12.5 MB | no |
| + its `crop` planes and per-macroblock grids (8160 MBs) | about 4 MB | no |
| + B pictures held (`bframes` b, 0..=4) | b x 3.13 MB | no |
| the RGBA road's one I420 (`I420::from_rgba_in`); 0 on the planes road | 3.13 MB, transient per frame | no |
| AAC: `pend` (under 1024 x 2 samples), the held frame, the MDCT state | under 64 KiB | no |
| PCM16 carry (the frames short of a 1024-frame packet) | at most 4 KiB | no |
| PCM met before the first video unit (the encoder's reorder delay, b frames) | b x 7.5 KiB | no |
| coded units | 0: each written as it comes out (`MuxStream::push`); `Export::held()` reads (0, < 1024) (test `striaexport_stream_holds_no_unit`) | no |
| **MP4 index: `build::Mp4Stream`'s sample table** | 2 h at 25 fps + AAC 48 kHz (180,000 + 337,500 = 517,500 samples). BEFORE, MEASURED at c14639468 (a counting allocator, DEMUX-STREAM-TABLE SR1396): 47.2 MB held after the pushes (91.2 B/sample: a whole `SampleSpec` 48 B + size 4 B + offset 8 B, times the Vecs' doubling), 59.8 MB at the push peak, **69.1 MB at finish** (70.5 MB with B pictures: the moov built in RAM and copied box by box). The earlier "about 31 MB" here was wrong. AFTER, MEASURED at SR1397 (`demux_core/tests/stream_heap.rs`): 4,248,544 B held (8.21 B/sample, exactly the table's closed form), the push peak the same within 3 B, **4,314,656 B at finish** (the 64 KiB write buffer over the held); with B pictures 5,698,432 held, 5,764,544 at finish | **YES: the one term that grows** (after: linear, 8.06 B/sample in this shape) |
| Matroska index: one CuePoint per video keyframe (24 B) | 2 h, 1 s GOP: about 173 KiB | yes, small |
| the encoder's `PicStat` per picture (`h264enc_core/src/rc.rs:544`, 32 B) | 2 h: 5.8 MB | yes (the two-pass records; kept on every stream today) |
| the names of the files created (`Export::abandon`) | one per file: the muxed file, the WAV; a PNG sequence one per frame | per file |

The MP4 index is the one term that grows with the film: the `moov` written at the end must list every sample.
**DEMUX-STREAM-TABLE** (demux_core, SR1396-SR1398, `docs/dev/evidence/wave36-seat/demuxstream/`) takes it down by a compact
entry (u32 size, u32 offset delta, durations and composition offsets as runs, keyframe indices only when some sample is
not one, fixed blocks with no doubling) and a moov written straight to the sink at finish; the file is byte-identical.
Several audio samples per chunk: measured not needed. Constant memory needs fragmented MP4: owed STREAM-FMP4.

Two-pass without holding the film:
- Pass 1 is `drive` into an `Export` over `export_core::Discard`, which writes nothing. It keeps only the encoder's
  `PicStat` records (32 B a picture: 5.8 MB for 2 h).
- Pass 2 plans from them (`H264Encoder::with_two_pass`) and streams as above.
- The cost is a second render. Exercised by `striaexport_two_pass_holds_no_film`: the records of a Discard pass equal
  those of a pass that wrote its whole film, and the second passes' files are byte-equal.

STRIAEXPORT C3 (SR1377): the host walks the same road (`export_core::drive` into `export_core::Export`, the muxed file
streamed): `Mux::AtFinish`, which held every coded unit and the whole PCM until finish, is deleted. One road, the table
above, on both faces.
