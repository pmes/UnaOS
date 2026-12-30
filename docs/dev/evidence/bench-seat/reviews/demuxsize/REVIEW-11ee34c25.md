# REVIEW: exec-demuxsize, 48f9cd707..11ee34c25

By reading only. Nothing was built or run. All code was read by sha. Line numbers are at 11ee34c25 unless a sha is given.
Times and sizes below are estimates from the code, not measurements.

## Verdict

- **9b7f5e799 alone: yes.** It can be merged into the tree that boots on real hardware, and cherry-picked alone. It is one
  commit on 48f9cd707. Its code change is in mime.rs only; the rest is two LEDGER lines (a text conflict is possible) and two
  new test files, whose twelve other tests are still ignored there. It closes the SR2060 halt. It leaves D2 open.
- **11ee34c25: yes for the kernel half, not yet for the whole.** The kernel half is mime.rs plus the box walk in mp4.rs. It is
  better than the base in every place I read, and it closes D2. Cure D1 first: it refuses good films that open today.
  D3 and D4 should follow. They are not new faults.

## Findings

### D1. Good QuickTime films with several PCM tracks are now refused. Severity: high (regression, ring 3)
- Where: lib.rs:1327-1328 (`Room::take` asks `table_room(self.held, more)`, with `held` summed over every track).
  Callers: mp4.rs:833, table_at.rs:660 and :676, one Room per file at mp4.rs:242 and table_at.rs:636.
- Before: base table_at.rs:658/:674 and base mp4.rs:667/:685 asked `table_room(0, n)`, so the cap was per track.
- The cap is 1 GiB / 56 bytes = 19,173,961 samples. QuickTime PCM (`sowt`, `twos`) states one sample per audio frame.
- Input: a .mov with two mono 48 kHz PCM tracks, longer than about 200 seconds. Four tracks: about 100 seconds. Eight: about 50.
  Each such track alone opened before, up to about 400 seconds.
- On a paged open the cap is asked of the wrong number: no table of samples is allocated there. The old per-track cap already
  had that flaw; the sum makes it bite sooner. This breaks the house rule "a limit that refuses a good file is a defect".
- QuickTime chapters of the same file use the same Room (mp4.rs:1374) and can be lost with it.
- Cure: keep the byte bound (`n > len`) summed over the file. Ask the 1 GiB cap only where samples are really held, and not on
  a paged open. Add a test: two fixed-size PCM tracks of 10,000,000 samples each, paged, must open.

### D2. 9b7f5e799 alone still lets a file size a kernel list. Severity: medium for that commit; closed at 11ee34c25
- Where: 9b7f5e799 mime.rs `iso_moov_kind`, through `mp4::boxes` (base mime.rs:63-70).
- Input: a file with a 4 MiB `moov` of empty 8-byte boxes. The list is 524,288 entries of 32 bytes = 16 MiB, about 24 MiB while
  the Vec grows, beside the 4 MiB read. The aarch64 kernel heap is 48 MiB. The allocation is infallible: a refusal halts.
- Already present in the base. 11ee34c25 replaces the list with a walk that allocates nothing.

### D3. A cue-less Matroska seek that walks back is not linear. Severity: medium (ring 3 hang, already present)
- Where: mkv.rs:1105-1173 (`resync`, `prev_visit`), driven by lib.rs:1205-1234. The comment at lib.rs:1200 says "linear".
- Each step back rescans at least 64 KiB forward, and each small Cluster met on the way copies a window of up to 32 KiB.
  `add_visit` (lib.rs:1100) also inserts near the front of two lists each time.
- Input: a 1 MB .webm with no Cues, about 30,000 Clusters of about 32 bytes, no keyframe on the reference track; seek to the end.
  Estimate: about 2,000 windows a step, 30,000 steps, 1 to 2 TB copied. That is minutes at best.
- Reached with `cueless_lazy: true`: handlers/stria media_open.rs:106 and nle/mod.rs:199, user-stria poster.rs:210,
  thumb_core poster.rs:83. The kernel does not link this road.
- Cure: keep every Cluster found by the forward scan, not only the last, and scan one buffer without copying per Cluster.

### D4. Overlapping spans in an index are each counted against a fresh Room. Severity: medium to low (ring 3, already present)
- Where: mkv.rs:839, mkv.rs:1267, mp4.rs:1241 (a new Room per span).
- Input: Cues naming N Clusters nested so that each runs to the end of the file. Each `load_next` reads the tail again and
  appends it to the order. Work and held samples grow with the square of the file as it plays.
- "No more samples than file bytes" holds per span there, not per file. Cure: hold one Room in the open demuxer, or refuse a
  span that runs past the next span's start.

### D5. The kernel's box walk lets an offset wrap. Severity: low (already present, not in this delta)
- Where: kernel fs/filetype.rs:462 (`off + 8 > size`) and :465 (`size - off`). `end` is never held against the file size.
- Input: a 16-byte `ftyp`, then a box with 32-bit size 1, type `mdat`, 64-bit size 2^64-20. Then `off` = 2^64-4 and `off + 8` = 4.
- In the release kernel the sum wraps and a read at that offset is asked. FAT, exFAT, UnaFS (split read), PTP and MTP all answer
  no bytes for it, and the walk ends with the head's answer. So no harm today. A kernel built with overflow checks panics.
  I found no overflow-checks setting for the kernel.
- The builder's SR10601 row calls this road bounded. Cure: stop when `off >= size || size - off < 8`.

### D6. Small ones. Severity: low
- lib.rs:561 `from_frames` gives an empty order, silently, when memory is refused, while the tracks still state samples.
- `Error::Truncated` from `room.take` in the Matroska block reader costs one extra read of up to 256 KiB, and the error may then
  be named as a too-long lace table.

## The questions asked

1. **SR2060.** Closed. `mime_of` uses a checked add, a `get` slice and a 64-box limit, and always advances. The folder road:
   quarry/columns.rs `listing_mime` reads 512 bytes, only for unknown extensions, at most 32 a listing, and never calls
   `iso_walk`. The kernel uses only `mime_of`, `iso_box_header`, `iso_mime` and `probe`.
2. **SR2061-SR2064 and the 31 sites.** I read SR2061 to SR2064 as closed: stsz mp4.rs:692-832, trun mp4.rs:996, chapters
   mp4.rs:1374, stripped frames fragment.rs:154, heif.rs:145, :295, :356, stsc mp4.rs:789, BlockGroup mkv.rs:453, ds64
   wav.rs:91-103, vtt.rs:70, clap in i128, buffered ends saturating. I found none of the 31 further sites open, except that the
   walk-back claim (D3) does not hold. `demux_core` has no Ogg reader; Ogg is in `audio_core`, outside this delta, and not read.
3. **Limits.** 512 tracks and a 64 KiB stripped header are generous. "Samples <= file bytes" is right for zero-size samples
   listed one by one, since each has a 4-byte entry. It can refuse several fixed-size-1 tracks over the same bytes, which I do not
   expect in real files. The 1 GiB cap is the one asked of the wrong number (D1).
4. **Work.** Linear where I read, except D3 and D4. Folder of 10,000 hostile files: at most 32 sniffs of 512 bytes for the
   listing itself. The facts pass is the heavier road (quarry/attrcols.rs): at most 256 files queued a folder, 4 files a pass, each
   up to 64 header reads and one 4 MiB read. That is up to 16 MiB a pass and 1 GiB a folder, only on volumes with attributes
   (UnaFS). The pass runs inside Quarry's service, which the render service and the click router call, so the desktop waits for
   each pass: about 0.2 s at 100 MB/s, about 0.8 s at 20 MB/s. Not changed by this delta. No hang found.
5. **Tests.** The builder's new file has 19 cases and a fuzz run. Six checked against the base logic; all should fail there:
   `sr2061_stsz_states_samples` (76 MB `vec!` over a 48 MB cap), `sr2064_vtt_hours` (unchecked product),
   `sr2063_block_groups_by_tracks` (no track cap, so not the error asked), `heif_extents_repeat` (unbounded join),
   `mime_moov_of_empty_boxes` (16 MB list over a 6 MB cap), `mkv_seek_heads_named` (about 11 billion compares in 2 s; this one
   depends on the machine). I cannot say by reading whether the fuzz run fails on the base. The other seat's 13 tests: the diff
   from 77c3da327 removes the 13 `#[ignore]` lines and nothing else; sizes_kit/mod.rs is identical.
6. **Good files.** No public signature changed; `TRACKS_MAX` is new. The stsc cursor, merge order and duration fill read as
   equal to the old ones. The one behaviour change found for good files is D1.
7. **Guarded files.** None in `git diff --name-only`. The delta is three docs files and demux_core only. No new `unsafe` in
   src; the test file has a test allocator with `unsafe`.
8. **Red `./arroyo check`.** This delta does not touch those files. wmcap.rs and elessarapp.rs are the same blobs at both shas,
   and the named lines are `use` lines and a test registration that name nothing in demux_core. Look for the cause elsewhere.

## Not read

- survey.rs, facts.rs, key.rs, colour.rs, testkit.rs and the build*.rs files; heif.rs outside lines 40-520.
- The other 14 new tests (13 cases and the fuzz run) against the base; the older tests in full.
- Ogg and the rest of `audio_core`, which the kernel also links and calls on file heads.
- user-stria poster.rs beyond its open call, so I cannot say whether it has a deadline against D3.
- The UnaFS fallback read (`lockhold::chunked`) at the D5 offset.
