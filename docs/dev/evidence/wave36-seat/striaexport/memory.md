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
| **MP4 index: `build::Mp4Stream`'s per-sample entry** (`SampleSpec` with its data emptied, 48 B, + its size u32 + its offset u64 = 60 B) | 2 h at 25 fps + AAC 48 kHz: 180,000 + 337,500 = 517,500 samples, about 31 MB (up to 2x while its Vecs double) | **YES: the one term that grows** |
| Matroska index: one CuePoint per video keyframe (24 B) | 2 h, 1 s GOP: about 173 KiB | yes, small |
| the encoder's `PicStat` per picture (`h264enc_core/src/rc.rs:544`, 32 B) | 2 h: 5.8 MB | yes (the two-pass records; kept on every stream today) |
| the names of the files created (`Export::abandon`) | one per file: the muxed file, the WAV; a PNG sequence one per frame | per file |

The MP4 index is the one term that grows with the film: the `moov` written at the end must list every sample. Owed
**DEMUX-STREAM-TABLE** (demux_core, not this arc's files). There are two ways down:
1. **Several audio samples per chunk / per sample.** About 2/3 of the entries are the 1024-frame audio samples. Larger
   PCM16 packets (or AAC samples grouped in chunks, keeping a per-chunk offset only) cut the entries and the `stco` with them.
2. **A compact entry.** Keep the size (u32), a delta-coded duration, the composition offset (i32) and a flag bit instead
   of a whole `SampleSpec` (about 13 B instead of 60 B): about 7 MB for 2 h.

Two-pass without holding the film:
- Pass 1 is `drive` into an `Export` over `export_core::Discard`, which writes nothing. It keeps only the encoder's
  `PicStat` records (32 B a picture: 5.8 MB for 2 h).
- Pass 2 plans from them (`H264Encoder::with_two_pass`) and streams as above.
- The cost is a second render. Exercised by `striaexport_two_pass_holds_no_film`: the records of a Discard pass equal
  those of a pass that wrote its whole film, and the second passes' files are byte-equal.

STRIAEXPORT C3 (SR1377): the host walks the same road (`export_core::drive` into `export_core::Export`, the muxed file
streamed): `Mux::AtFinish`, which held every coded unit and the whole PCM until finish, is deleted. One road, the table
above, on both faces.
