REVIEW: FAIL

exec-striahome at ed8ec9601, non-merge commits fb0823754, f92683c00, 8119f4f06, 4f04b5bb9 (docs), ed8ec9601. Read by sha;
logs x86-run15..19 read with awk. Nothing built or run. "Inference" marks what I conclude rather than read.
Paths: US = unaos/crates/user-stria/src, K = unaos/crates/kernel/src, M = unaos/libs/media.

The reader is sound and does not cause the pacing loss. The FAIL is for B1 and B2, both small and both in US.

## Blockers

B1. The film can show 2 of 82 pictures with broken sound, and the film leg passes it.
    US/main.rs:765 is `pass = !fault && shown > 0`; K/striaapp.rs:126 asks only `PASS` and `frames > 0`. `late_max_ms` and
    `drift_ms` cover shown pictures only, so run19 reads late_max_ms=10 with 80 dropped. The sound is not judged either:
    the film's stream closed with underruns=42 in run19 and 35 in run18 (0 in runs 15 to 17). The mixer counts one per 10 ms
    period (K/audio/mixer.rs:246, PERIOD_US), so about 420 ms of gaps, while the end line says `audio=ok`.
    Mechanism and fix: section 3. Floor: section 3.5.

B2. STRIAPREFIXTWICE is real: wrong output for a header-stripped Matroska film.
    demux_core puts `frame_prefix` in front of the payload on every packet road (M/demux_core/src/lib.rs:474 packet_at;
    at.rs try_packet_at and packet_of), and US/main.rs:670-676 puts it there again. The prefix is non-empty only for
    Matroska ContentCompAlgo 3 (mkv.rs:381); the test film has none, so no leg sees it. Older than these commits.
    Fix: pass `p.data`, delete the branch and the `prefixed` buffer. Section 4 names two siblings outside this cut.

## 1. The reader (US/reader.rs)

- Short read: `fill` loops. `from_kept` answers at most to the block's end; demux_core `read_exact` (at.rs) loops on it,
  as does `Src::head`. audio_core's `Reader` passes a short count up; I did not read every bare-format caller.
- 0 bytes inside the length: `Gone(EIO)`. Offset past the end: `Ok(0)`, and `read_exact` refuses the range first as
  `Truncated`. File grown, shrunk or re-stamped: the stat before each block differs, `Gone` "changed".
- EIO / EBUSY / EAGAIN: at most 8 tries, 720 ms, for the stat and again per chunk (US/sys.rs); then `Gone`. No endless
  retry. A failed fill keeps no block.
- Where a fault lands: film pictures set `cut`; film sound ends silently in `Sound::block` (US/media.rs:474) but
  `file.fault()` still makes the end line FAIL `read-fault`. EDL runs return `Error::Demux` / `Error::Decode`, `edl stop`.
  One road escapes: condition 1.
- Limit: a same-size rewrite inside FAT's 2 s mtime step, or between the stat and the read of one block, is not seen (FAT
  gives no id: K/fs/vfs.rs FatBackend::stat). Blocks of two versions could then mix. The header says the mtime part.
- Cache: 8 blocks of 32 KiB, least recently used evicted, 256 KiB plus cursors admitted before the open (`Found::cost`).
  The sample table is NOT admitted before it is allocated: conditions 2 and 3.
- Over 24 MiB the person sees "Over the 24 MiB file cap."; wire `over-file-cap cap_kib=24576`. In an EDL such a reel
  reads "Could not read <path> (code N)", which does not name the cap: condition 4.

## 2. Admission after the deletions

| deleted check | what covers it now |
|---|---|
| film side > 16384 | side > render::MAX_SOURCE_SIDE (65536) refused by name, then checked w*h*bpp against the room |
| reel side > 16384 (Reels::load) | `guard_probe` -> Renderer::new -> Error::Size, before the sums; scheduled reels only |
| same, unscheduled reel | not judged by side; its size still enters the checked `sums`; no decoder opens for it |
| programme side > 16384 | the core's raster limit (guard.rs `Dims::raster`, `raster_of_reel`) at the real Renderer::new |
| Unfit::Wrap | `sums` returns None -> `over-room need_kib=overflow` |
| reel class(file size) | `Found::cost` before the open; the table after it |

Newly admitted: sides of 16385 to 65536 that fit the room. The core admits those by design. I found no size that was
refused before and now reaches unchecked arithmetic. Error::Size and Error::Count are named refusals
(US/edl/play.rs `render_refusal`). The dims leg tests the wrap and the core's guard separately; either failing reds it.

## 3. The pacing

3.1 When it began. The film fell from 37 shown (run16) to 5 (run17), before the reader and both merges. The sound gaps
    are new after them (run18 on).
| run | code | film shown/dropped | film underruns | live shown | live_late max | c_ms |
|---|---|---|---|---|---|---|
| 15 | 5449a8800 | 31/51 | 0 | 7 | not reported | 11 |
| 16 | bd7321aab | 37/45 | 0 | 4 | 267 | 15 |
| 17 | 049159467 | 5/77 | 0 | 4 | 253 | 20 |
| 18 | f92683c00 | 3/79 | 35 | 1, timeout | 0 | 53 |
| 19 | 8119f4f06 | 2/80 | 42 | 4 | 1103 | 37 |

3.2 The kernel does rebuild the table. Both K/selfdiag.rs:110 (`path_fulfil`) and K/fs/attrsys.rs:141, 212 (`do_stat`)
    call `shell::vfs_mount_table()` (K/shell.rs:7440 -> fs/bootdisk.rs:1350 `bind`). The disk survey is cached
    (bootdisk.rs:587), so the table is mostly small allocations. The larger cost, by reading: every FatBackend operation
    calls `fat::mount_source` (fat.rs:1645: sector 0, then the partition scan) and walks the path again. One reader block
    is a stat, then a stat and a read: two tables, three FAT mounts, three walks. With UnaFS built in,
    `unafs_state` -> `locate_on` adds a partition scan per table (this lane printed unafs=unbuilt).
    Measured by the reader line: 92 ms / 7 blocks = 13 ms each (film); 18 and 9 ms (reel).

3.3 Reads are not run19's loss. 92 ms over a 2744 ms film. In the ref leg c_ms rose 20 -> 37 over 97 units, about 1.6 s,
    against 124 ms of reel reads across three legs. Run18 is different: there each small read paid the two calls.
    Decode does wait on reads (no read-ahead), so a miss costs up to half a 33 ms frame. At 4 Mb/s a film needs about 15
    blocks a second, 200 ms in every second, so the kernel cost will matter for real films. This one is 0.64 Mb/s.

3.4 Why it collapses (inference from the code and the figures).
    a. `pull_video` (US/main.rs:645) decodes up to 8 packets in a pass and judges all of them against the clock read at
       the start of the pass. The film's frame is 33 ms. Once a packet costs about that, a pass takes about 270 ms, the
       clock moves 8 frames, and the next pass decodes 8 pictures that are all late. It drops them and is late again.
       Nothing forces a picture out, so a decoder at about real time shows almost nothing.
    b. The sound is fed once per pass, at most 6 blocks, and the mixer ring holds 200 ms (SRC_CAP 9600 at 48 kHz). A
       longer pass can empty it. That fits the 35 and 42 underruns.
    c. The live leg asks for more than this guest has. Its own bound counts 87 units of c for an 800 ms edit
       (selftest.rs `800 + 87 * c`), so real time needs c <= 9 ms. At 37 the work is 3.2 s. Lateness of 1103 ms needs no
       other cause.
    What I cannot name is why c_ms rose from 11 to 37. vp8_core did not change between 9aeab93cc and ed8ec9601, nor did
    US/media.rs. I found no new per-packet work of that size in the ref leg. The builder records host load 6 to 9.

3.5 Smallest fix: ring 3, US/main.rs, no kernel change.
    - Bound a `pull_video` pass by time (about one frame) instead of 8 packets, so the sound is fed between packets.
    - Re-read the clock for each packet.
    - Never let more than 250 ms of film pass without a picture: when the last shown picture is older than that, convert
      and show the next decoded one even if late.
    Floor for the film leg, all three printed on the end line:
    - shown * 4 >= shown + dropped, else FAIL `film_reason=pace` (the QUEUE's proposal). Runs 15 (38%) and 16 (45%) pass;
      17, 18 and 19 fail.
    - `film_gap_ms`, the largest film time between two shown pictures: FAIL over 500. With the 250 ms rule this holds on a
      slow machine too, so it judges the code and not the host.
    - `film_underruns`: FAIL over 10 (100 ms of silence).
    If the ratio alone misses and the film's own cost per packet exceeds its frame time, print UNSHOWN, never PASS.
    Then run 049159467 and the new tip back to back on a quiet machine; that separates host load from merged-core cost.
    Kernel side, a QUEUE row and not this cut: one FAT mount per SYS_PATH_READ, later an open-file handle.

## 4. STRIAPREFIXTWICE siblings (not this cut)

- K/video/vplay.rs:632-637 has the same double prefix over `d.next_packet()`.
- M/audio_core/src/container.rs reads Matroska sound through `sample_data` / `read_sample`, which carry no prefix, and the
  crate never names `frame_prefix`: a header-stripped Opus or Vorbis track loses its prefix. Cloud-owned.

## 5. ONEFACE on vplay.rs|Next

Rule 3 of oneface-check.py (SR1414, from the cloud) reads every public type of timeline_core as its vocabulary and flags
the same name in a kernel file tied to Stria. `render::Next` (render.rs:1094) is a renderer step, Video or Audio. The
kernel's private `enum Next` (vplay.rs:2053, from 0fb0942e2) is what the input walk left for its caller: Done, Band, Line.
They share only the name; no behaviour is copied. Resolution: one registry row, not a baseline row (the baseline is for
duplicates that will be removed):
`stria | samename | unaos/crates/kernel/src/video/vplay.rs:Next  # what face_walk left for its caller (Done, Band, Line), not render::Next, a renderer step`
Renaming the enum also works but edits a kernel file for a name.

## 6. Guarded files

None changed by the five non-merge commits. They touch US, its Cargo.lock, scripts/oneface.registry and docs only.

## Conditions the builder can carry without a new decision

1. US/edl/source.rs:195-199: the audio probe ends in `.unwrap_or((t.sample_rate, t.channels))`, so a read fault there is
   replaced by the container's rate, and `open_audio` then keeps `a.rate`. For AAC with SBR that can be half the real
   rate: wrong pitch, no error. `preroll` (:107) also hides a fault. Keep `Src.file` on the Reel and refuse `reel-read`
   if `fault() != 0` at the end of `Reels::load`; keep the fallback for non-read errors only.
2. `table_cost` counts one table, but `Demuxer::share` clones the whole expanded `order` (lib.rs:416). The film holds
   three (the picture's, `s.share`, the sound's) plus the sound's own sample list; each EDL run holds another. Multiply by
   the copies held, or share the table behind an Arc in demux_core (cloud).
3. The table is allocated before it is admitted. A small fragmented MP4 can state up to demux_core's TABLE_MAX (1 GiB) in
   a `trun`, and on a paged MP4 (`table_cost` 0) the sound door still collects 56 B a sample (container.rs `units_of`).
   This ends in the program's named oom or the kernel's kill, not a refusal. Older than these commits. Owed from the
   cloud: a table cap in OpenOptions, set from the room. Until then, add the audio track's sample_count * 56 for a paged
   open, and say the limit in QUEUE STRIAFILECAP.
4. An EDL reel over 24 MiB: map E2BIG to the film's "Over the 24 MiB file cap." and `over-file-cap reel=`.
5. runs-cut1.txt round 5: add the film's underruns (0, 0, 0, 35, 42) and that the picture drop began at run17, the sound gaps at run18.
6. QUEUE STRIAPREFIXTWICE: add the two siblings of section 4. STRIALIVEPACE: add 3.4 and the c <= 9 ms figure.

## Not checked

- No build, no run: the fixes and the floors are by reading.
- The merges' own content (demux_core, audio_core, timeline_core, bandy) beyond the paths named here.
- Host load during the runs, beyond the builder's note.
- The aarch64 lane. The x86 `witness` hook in `vfs_mount_table` (x86bind_witness) and what it costs per call.
- Decoder allocations when a stream's own header is larger than the container states.
