# REVIEW: exec-demuxsize, 11ee34c25..540e3b18e (whole branch 48f9cd707..540e3b18e)

By reading only. Nothing was built or run. All code was read by sha. Line numbers are at 540e3b18e unless a sha is given.
Sizes and times are estimates from the code, not measurements. `demux_core` = unaos/libs/media/demux_core.

## Verdict

**Yes: the whole branch at 540e3b18e may be merged into the tree that boots on real hardware.** On the kernel road I found no
panic, no list sized by the file inside demux_core, and no hang. It must go in whole (9b7f5e799 alone still leaves D2).

**D7 should be cured next.** It is a regression in ring 3: the cure of D1 removed the only cap in front of an older unbounded list
in audio_core. It can end a program or fill a host's memory. It is not reached by the kernel.

The first review already used D6 for its small items. New findings therefore start at D7.

## New findings

### D7. A long PCM file now opens, and audio_core then lists every sample without a cap. Severity: high for ring 3 and the host, none for the kernel (regression)
- Where: unaos/libs/media/audio_core/src/container.rs:490 (`units_of` collects `try_track_samples` into a `Vec<Sample>`, 56 bytes
  each, infallible), called at :404 for PCM; a second list at :409.
- Why now: at 48f9cd707 a paged track of more than 19,173,961 samples was refused at open (table_at.rs:658 there). At the tip
  table_at.rs:671 allows as many samples as the file has bytes, plus 1,048,576. That is right for demux_core, which holds a run.
  audio_core was not changed and expands the run.
- Good input: one hour of 48 kHz mono 16-bit PCM in a QuickTime or MP4 file typed as a sound (345 MB). 172.8 million samples x 56 bytes
  = 9.7 GB, more while the list grows, plus 1.4 GB for `starts`. Before: a refusal by name.
- Hostile input: a sparse 500 MB file, one chunk, `stsz` size 1 and count 500,000,000. About 28 GB. The strip's 4 MiB read budget does
  not stop it, because a constant size reads almost nothing.
- Callers with no check in front: thumb_core/src/strip.rs:41 (the Matrix thumbnail worker, inside that process) and
  user-stria/src/poster.rs:177 (preview of a file with no picture track). The Stria player and its cut lists on UnaOS ask
  `reader::table_cost` first and refuse by name (main.rs:649, edl/source.rs:217).
- Cure: ask a sample cap in `units_of` before the list is made, with `try_reserve`; better, a run form in `PcmSource` for a constant
  size. The demux_core tests cannot see this fault: they never open the sound.

### D8. 1,048,576 samples without bytes is too few for a 12-hour track at 30 a second. Severity: medium by the house rule, rare in practice (regression, ring 3)
- Where: at.rs:126 (`RUN_MAX`), asked at lib.rs:1433-1441 from mp4.rs:1019 and mkv.rs:589.
- Input: a fragmented MP4 with a metadata or text track of 12 h x 30 a second = 1,296,000 empty samples, each `trun` with no
  per-sample field, default size 0. It opened at 48f9cd707 (cap 19,173,961). The limit is reached at 9 h 42 min.
- A whole open refuses the file, pictures and sound too. An index open is worse: it opens, and at that point `load_next` takes the
  refusal as the end of the stream for every track (lib.rs:928-934), with no error shown.
- Not affected: a `trun` that states sizes (its box pays), a `stsz` table of zeros, and tx3g or WebVTT gaps, which have 2 and 8 bytes.
- Cure: at least 5,184,000 (4 x 12 h x 30), for example 1 << 23, about 450 MiB expanded and asked fallibly; or count the limit per
  span. A track over the limit should be left out by name, not end the film.

### D9. An index open now stops at 19,173,961 samples in one play-through. Severity: low (regression, ring 3)
- Where: lib.rs:937 and :1235. The base had no such check in `load_next`.
- Input: a fragmented file with a `sidx` whose 48 kHz PCM track states one sample per audio frame, played for 400 s with no seek.
  `try_next_packet` then answers an error each time. A seek starts a new window and clears it.
- Coded sound and video do not get there: 107 samples a second is about 49 hours. QUEUE DEMUXFRAGRUNS says an index open "expands
  one span at a time"; it should also say that the window is never trimmed.

### D10. A false Cluster header costs up to 32 KiB of reading per 16 bytes. Severity: medium to low (ring 3, already present)
- Where: mkv.rs:1096 (`cluster_at` reads 4 bytes at the stated end) through at.rs:250 (a jump forward of at most 32 KiB refills the
  whole window). Reached from `scan` (mkv.rs:1120) and `last_visit` (mkv.rs:1323). `Room::read` does not count these reads.
- Input: a .webm with no Cues and no Duration whose last 8 MiB are 16-byte false Clusters: a Timestamp, a block of a declared track,
  and a stated end just past the window that is not a Segment element. About 524,000 candidates x 32 KiB = 17 GB read at open,
  over a source that is not in memory. The scan is linear, but the factor is about 2,000.
- Cure: read the 4 bytes at the stated end with a small read that leaves the window alone, and count them in the Room.

### D11. Small ones. Severity: low
- `mse_frames_in_order` was halved from 100,000 to 50,000 frames in this delta. The commit message does not say so or why.
- Bytes in hand whose tables together pass 19,173,961 samples now open paged (lib.rs:368). `samples()` and `track_samples()` are then
  empty on a memory open. The doc of `paged_table` (at.rs) still says a memory open is unchanged. I found no caller outside
  tests that breaks: they use the fallible forms.
- `try_survey` gives empty `keyframes` and `composition_offsets` for a very long PCM track (table_at.rs:1280). It is documented. No field
  on the result tells it apart from a track with none.
- `mp4::parse` with many tracks can still ask 56 bytes of memory per byte of a hostile file, up to 1 GiB a track. It is asked fallibly.
  The base was the same.

### D12. Outside this branch: the FAT reader's cluster list can fill the aarch64 kernel heap. Severity: medium (already present, not in the delta)
- Where: kernel fs/fat.rs:2975-2989 (`collect_chain` pushes 4 bytes per cluster from the file's start, infallible).
- Input: a FAT32 stick with 512-byte clusters and a file of 2 GiB or more whose `moov` is at the end. The read at `moov` lists over
  4 million clusters: a 32 MiB list, and 16 MiB more while it grows, in a 48 MiB heap. A refused allocation halts.
- Not by a folder listing: that reads offset 0 only, and the facts pass skips volumes without attributes. Opening the file, Quick Look
  or a drop reaches it through `type_of_checked`. Any read near the end of such a file does the same. It deserves its own job.

## 1. D1-D5

| | State | Where |
|---|---|---|
| D1 | closed in demux_core; opened D7 | table_at.rs:652 (a Room per track, no 1 GiB cap on a paged run); lib.rs:368 (bytes in hand fall back to paged) |
| D2 | closed (since 11ee34c25) | mime.rs `iso_moov_kind`, mp4.rs:48 and :63: no list |
| D3 | closed for real Clusters; D10 is left | lib.rs:1248, mkv.rs:1120 and :1188 |
| D4 | closed | lib.rs:968 (one Room per window), mp4.rs:1273, mkv.rs:847 and :1294 |
| D5 | closed | kernel fs/filetype.rs:463 and :473 |

The bounds, each asked before allocation:
- **Tables**: `entries` (mp4.rs:682) divides what is left of the box by the entry size, so nothing can overflow. `stsz`, `stco` and `co64`
  do the same inline. The right number.
- **A constant size above 0**: file length plus what is left of `run_max` (lib.rs:1433). A track of 1-byte samples fits exactly. The
  chunk arithmetic is checked (mp4.rs:821 and the lines around it).
- **`sample_size` 0 with a count in `stsz`**: that form means a table follows, so the rule is box bytes / 4. Only a `trun` with no
  per-sample field and a Matroska fixed lace of empty frames can state empty samples for free. Those use `run_max`.
- **A count of 2^32-1**: refused before any allocation in all the forms the test names. The subtractions in `constant` cannot go below 0.
- **Paged runs**: `walk_once` (table_at.rs:809) steps from run to run and always moves on. Its checkpoints are at most the runs plus one,
  or one per 8,192 samples. I compared its results with the old loop for times, order flags and keyframe times: equal.

## 2. Fragmented MP4

- A 10-minute phone or browser recording is **not** affected. AAC is one entry per 1,024 audio frames: 28,125 entries for 10 minutes at
  48 kHz, against a limit of 19,173,961 per track. That limit is about 113 hours of AAC.
- Only PCM with one entry per audio frame is refused past 400 s. The same cap, per track, stood at 48f9cd707 (mp4.rs:921 there).
- Good files that opened at 48f9cd707 and are refused at the tip: those of D8. D9 opens and stops later. By the limits also
  a file of more than 512 tracks or with a stripped header over 64 KiB; I know of no real one.

This does not stand in the way of a boot.

## 3. The kernel road at the tip

- The kernel calls `mime_of`, `iso_box_header`, `iso_mime` and `probe` only.
- **Listing a folder**: at most 32 files, 512 bytes each, at most 64 boxes per sniff.
- **The facts pass** (volumes with attributes, 4 files a pass, 256 a folder), per file: 512 bytes, up to 64 headers of 16 bytes, up to
  63 `ftyp` of 1 KiB, one `moov` of up to 4 MiB. About 4.1 MiB read.
- **Memory**: 4 MiB for the `moov` when the read reserves exactly. Up to about 12 MiB for a moment where the read grows its list
  (UnaFS fallback `chunked`, fs/unafs.rs:5854). demux_core adds nothing. This is inside 48 MiB. The `Vec` itself is infallible in places,
  so a heap that is already nearly full can still halt there; that is older than this branch.
- **Steps**: at most 524,288 box headers for a 4 MiB `moov`. Each box is looked at once, on its own level (`trak`, `mdia`, `hdlr`).
- **Panics**: none found. `iso_walk`, read whole: the offset is held by subtraction, the end is a checked add, and
  `off + hl` cannot wrap because the header's bytes were read from inside the file. In `box_head`, `to - p` and `p + size` are held by
  the loop's test and the size check.

## 4. D3's cure

- Memory: at most 4,194,304 positions of 56 bytes (235 MB), about twice that while two lists are merged, asked fallibly.
- Overlapping or backward Clusters: the list is kept by position without repeats, and each step back goes to a strictly lower
  position, so it ends. Total reading is held to 8 file lengths plus 1 MiB. A false Cluster inside a payload can be remembered
  and played, or stop the walk as "out of order". That needs a complete valid Cluster inside a payload, so only a made file. The base could
  already remember one.
- Good files: with Cues this code is not used. Without Cues the same Cluster is chosen as before. A good walk back uses about 3 file
  lengths of the 8.

## 5. D4's cure

I found no good file that meets the limit. Repeated index positions are removed first (mkv.rs:801 and the same step in mp4.rs). An index that
points before the first `moof` is not used, and the file opens whole (mp4.rs:1198-1214). For MP4 only `moof` bytes are counted. Playing
through once counts each Cluster once.

## 6. The new tests

- By their own logic these fail on 11ee34c25: `empty_samples_in_a_run` (200,000 samples in under 1 KB: `Truncated`),
  `pcm_of_twelve_hours_and_eight_tracks` (2,073,600,000 samples over the 1 GiB cap), `pcm_in_hand_past_a_table_of_samples` (20,160,000 in
  all, over the summed cap), `cues_name_clusters_inside_each_other` (20,000 nested Clusters, quadratic, past 2 s).
- `empty_samples_in_a_table`, the 4-hour film and `counts_without_a_table_allocate_nothing` pass there too. The builder says so.
- Do the good-file tests check times and seeks?
  - 200,000 empty samples, run and table: yes. Every pts, dts, duration and size, the length, and four seeks.
  - 12 h x 8 PCM: yes, in part. Count and length of all tracks, time and offset of each last sample, one seek on track 3, one chapter.
  - 4 h film: thin. Three counts and one seek on the picture track. No time on any of the 8 sound or 30 subtitle tracks.
- Missing: a 12-hour empty track (D8), and any test that opens the sound of a long PCM file through audio_core (D7).

## 7. Public API

No signature changed since 48f9cd707. New: `TRACKS_MAX`, `at::RUN_MAX`, and the public field `OpenOptions::run_max`. A struct literal that
names every field would stop compiling; every use found by `git grep` in the tree ends in `..`. No caller needed a change to compile. The
callers in audio_core needed one for behaviour (D7).

## 8. Guarded files

None is in `git diff --name-only 48f9cd707..540e3b18e`. The branch touches three docs files, kernel fs/filetype.rs, and demux_core src and
tests. No new `unsafe` in src; the test file has a test allocator with `unsafe`.

## Not read

- heif.rs, wav.rs, vtt.rs, mkv/chapters.rs, colour.rs and the build files (unchanged in this delta; see the first review).
- fragment.rs past the segment parser, apart from its delta. survey.rs beyond its delta.
- audio_core's and pixel_core's own sniffers, which the kernel also runs on the same 512 bytes.
- `unafs::read_from_extents_via`, exFAT, PTP and MTP reads: how they grow their lists.
- How Matrix maps a file's type to a sound strip beyond `PreviewKind::Sound`, and whether its process has a memory limit.
- The older tests in full, and the fuzz run's behaviour on either sha.
