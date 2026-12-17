# TABLE-CALLERS: what is owed (the kernel's callers, the cue-less opens)

## TABLE-CALLERS-KERNEL (the bench's; the kernel tree was not touched)

Calls of an accessor that answers EMPTY on a paged open, census at 72627c11f, each with its twin:

| site | call | twin |
|---|---|---|
| unaos/crates/kernel/src/video/vplay.rs:618, :922 | `track_samples(..)` min pts (vpts0, a reel's origin) | `first_pts(i)` |
| vplay.rs:845 | `track_samples(..).take(8)` (the poster probe line) | `try_track_samples(i).take(8)` |
| vplay.rs:952 | `keyframe_before` (a reel's keyframe) | `key::keyframe_ns` |
| vplay.rs:1162, :4820 | `samples_from` (the editor's reads) | `try_samples_from` |
| unaos/crates/kernel/src/video/player.rs:1568-1569, :2074 | `track_samples(i)` count, a ctts flag | `Track::sample_count`, `try_survey()` `.reordered` |
| player.rs:1750, :1883, :2175 | `track_samples(i)` units | `try_track_samples(i)` |
| unaos/crates/user-stria/src/main.rs:329 | `track_samples(i)` min pts (vpts0) | `first_pts(i)` |
| the kernel's `SourceIndex` impl (timeline_core's trait, `picture_times`) | answers `Option` | a read fault there is kept and refused by name, the host's rule (stria `Media::table_fault`, SR1508) |

Today these open with `Demuxer::open` over bytes in hand (a memory open), which the flip leaves whole: nothing changes on
the kernel until it opens over a source; when it does, each row moves first (or the open passes `paged_table: false`).

## SR1510 NOCUES-CALLERS: owed, not built

- Posters (thumb_core): tried at this branch's tip d8d9a1e34 and reverted, not committed. `open_indexed_at` +
  `cueless_lazy` for every film, the rule reading an index open through its cursor: thumb_core
  `amberthumbs_film_7gb_poster_reads_its_index_and_a_few_samples` read 70,321 B (99,774 B with the cursor for every
  open) against its pinned 64 KiB; the index open reads the index and its first and last positions, which a paged
  `open_at` of that film does not. Owed SR1510-POSTER: the lazy open for a MATROSKA head only (MP4 stays `open_at`,
  paged), with a cost test on a cue-less film (2 calls / 33,280 B by NOCUES' table) and the 7 GB pin unchanged.
- The Player (SR1510-PLAYER, the seat's Q4 conditions): not started. The design passed: a Matroska opened by
  `open_indexed_at` + `cueless_lazy`; a seek past the visited Clusters fires `MediaWaiting { waiting: true }`, walks
  forward a bounded number of loads per tick (cancelled by a newer seek and by close), then `waiting: false`; RoadSink's
  ordinals exact (a test seeks to the end of a cue-less film, pins reads per tick and the ordinal a whole-walk open
  gives); both playerface goldens untouched, else the Player stays on `open_at` for Matroska.
- Export and the editor must not take the lazy open (decided, as built): they open through `Media::open_reel` with
  `cueless_lazy` off, so a cue-less reel is walked whole at add and every seek is exact from memory. NOCUES-EDITOR stays
  owed.

## TABLE-CALLERS-KERNEL, added by tablefollow (SR1527, SR1529)

- The kernel's poster (vplay.rs `poster_task`, THUMB-POSTER-KERNEL) opens a film over bytes: a cue-less Matroska is walked
  whole. The host poster now probes the head and opens a Matroska by `open_indexed_at` + `cueless_lazy` (thumb_core
  poster.rs, SR1527); the kernel mirrors it when it calls thumb_core's `rule` (whose signature is now `&mut Demuxer`).
- SR1510-PLAYER stopped (SR1528, tablefollow/player.md): the host Player stays on `open_at` for Matroska; the kernel Player
  likewise until NOCUES-EDITOR and DEMUX-NOCUES-LOADMIN land.
- `demux_core::facts::chapters_at(&dyn ReadAt)` (SR1529) is the chapters of a file over a source, a read fault named: a kernel
  open over a source reads its chapters through it, never `chapters_of` over the bytes.

## WALK-KERNEL, added by striafollow (SR1546, SR1550)

- WALK-LOADS-BY-BYTES-KERNEL: the kernel Player, when it walks a cue-less reel (it opens Matroska over bytes today), walks
  through `Demuxer::walk_bytes` (SR1550) with the host gate's rule (stria media/walkgate.rs `walk_aim` / `walk_budget`:
  80% of its share, a byte budget from its measured time per byte), never a loads-only call.
- CHAPTERS-AT-SCAN-KERNEL: `facts::chapters_at` now takes the walk record's end (`Demuxer::walked_past`) and answers
  `Chapters::NotYet` for a Matroska whose Clusters nothing passes (SR1546): a kernel open over a source asks again once
  walked, never reads "not yet" as none.
- CHAPTERS-AFTER-WALK-KERNEL (SR1556): when a kernel open over a source answers `Chapters::NotYet`, the kernel face asks
  `facts::chapters_at(src, walked_past)` ONCE when that reel's walk first reaches the Segment's end and lays the answer as
  the open would (host: stria nle/walk.rs `LateChapters`, `Sources::with_walked_chapters`); a fault there is named, never
  read as none. The kernel opens Matroska over bytes today (`chapters_of` walks every Cluster in hand), so nothing is owed
  until it opens one lazily.
