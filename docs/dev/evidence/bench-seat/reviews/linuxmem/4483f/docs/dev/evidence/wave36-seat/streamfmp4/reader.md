# The READER's memory, as measured (STREAM-FMP4 design probe, for DEMUX-READ-SPANS / DEMUX-READ-TABLE)

Measured at e7074884f with a counting global allocator (`probe-readidx.rs`, `logs/readidx.txt`; the 2-hour figures
also in `../demuxstream/logs/fmp4-probe.txt`). The 2-hour shape: 180,000 avc1 frames at 25 fps (an IDR every 25) and
337,500 AAC units, 517,500 samples, payloads of 1-3 B. Heap figures leave out the file's own bytes. Nothing here is
built.

`logs/readidx.txt` prints the two indexed opens' heap as wrapped u64s. The probe subtracted the file's length from a
heap base taken AFTER the file was allocated. The figures below add that length back, for example 11,466,257 B (the
mfra file) - 10,462,405 B = 1,003,852 B. The progressive line, which falls back to a full open, printed 23,776,497 B
over the file; it is the 28,981,358 B of the earlier probe once the same correction is made.

| open | heap held | its peak |
|---|---|---|
| progressive, `Demuxer::open` (and `open_indexed`, which falls back to it) | **28,981,358 B: 29.0 MB, 56 B a sample** | 57,961,414 B: **58 MB at the merge** |
| fragmented (1 s fragments) + `mfra` for both tracks, `open_indexed` (20,700 index points) | **1,003,852 B** | 1,181,446 B |
| fragmented + `sidx`, `open_indexed` (7,200 points) | **313,228 B** | 372,340 B |
| one `load_at` window of an indexed open (one fragment, 50 samples) | +2,800 B | +6,448 B |
| fragmented, `Demuxer::open` (the full table) | 28,981,358 B, as progressive | 73.0 MB |

- **The table costs 56 B a sample** (`size_of::<demux_core::Sample>()` = 56), in one merged `order: Vec<Sample>`, so the
  merge peak is about twice the held table.
  - Its callers read it as a slice: `samples()`, `track_samples()`, `samples_from()`.
  - That is 61 call sites in 7 crates: stria, aether devtools, the kernel's bt/avdtp, sbc_core, audio_core mp3, and
    demux_core fragment.rs.
  - A compact reader table (`build/table.rs`'s shape: about 8 B a sample, 4.3 MB at 2 h) means an iterator API, or a
    window of decoded `Sample`s over the compact table: **DEMUX-READ-TABLE**.
- **A fragmented file with an index already gives today's reader one fragment's table.** `open_indexed` holds the index
  (0.3-1.0 MB at 2 h) plus a window of about 2.8 KB, with no reader change. The streamed fragmented export
  (STREAM-FMP4) writes the `mfra` (clock track only: 7,200 points at 2 h, about the sidx's 0.3 MB).
- **EVERY open takes the WHOLE FILE as a `Vec<u8>`** (`Demuxer::open(data: Vec<u8>)`, `open_indexed`, `open_partial`).
  For a 2-hour export at 8 Mb/s that is about 7.2 GB in memory before any table. A reader that reads spans from a file
  handle matters more to ring-3 PLAYBACK than either table: **DEMUX-READ-SPANS**.
