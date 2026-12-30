# REVIEW: exec-demuxsize, 540e3b18e..812e2d164 (whole branch 48f9cd707..812e2d164)

By reading only. Nothing was built or run. All code was read by sha. Line numbers are at 812e2d164 unless a sha is given.
Sizes and times are arithmetic from the code, not measurements. `demux_core` = unaos/libs/media/demux_core/src,
`audio_core` = unaos/libs/media/audio_core/src, `reader.rs` = unaos/crates/user-stria/src/reader.rs.

## Verdict

**Yes: the whole branch at 812e2d164 may be merged into the bench tree that boots on real hardware, and pushed.** The kernel road is
the same code as at 540e3b18e. I found no new panic and no `unsafe` in the delta's sources. D7 to D11 are closed.

Two conditions beside the yes:
- **The later merge with the cloud's trunk is not "two small conflicts" (D14).** It needs its own builder and its own review.
- **D13 should be the next job.** It is a regression in ring 3: slow seeks in a good film.

No finding below is reached by the kernel.

## New findings

### D13. A sparse track makes every seek read the film's fragments again. Severity: medium (regression, ring 3 and host)
- Where: demux_core/frags.rs:64 (`take` starts a new block only after 64 SAMPLES of that track; fragments are not counted), frags.rs:98
  (`block` loads all of it), mp4.rs:351 (`load_block` walks every box between the block's start and the next block's start).
  Reached from table_at.rs:1034 (`Paged::seek` asks every track), then once more by the first packet after the seek.
- Good input: a 6 h fragmented film, 2 s a fragment, with a forced-subtitle or chapter-like track of 40 samples in all. That track
  is one block that spans up to 10,800 fragments. Each seek reads up to 10,800 `moof`s twice. In user-stria every read goes through 32 KiB
  blocks (reader.rs:120-129), so about 675 MiB of file reads a seek and a reader. The film stalls at each seek.
- From where: any fragmented film past 65,536 samples (10 min at 60 pictures a second with AAC). Below that the table is in memory.
  At 540e3b18e such a film held its table and a seek read nothing. user-stria refused it past 299,593 samples.
- Hostile input: 512 such tracks over a million small fragments. One seek walks the file 512 times. No Room counts these bytes, so
  the house rule on linear work is not met there.
- Not affected: a text track with a gap sample in each fragment (64 fragments a block), and a track with no samples.
- Cure: close a block also after a number of fragments (for example 64). The entry is 40 bytes.
- No test has a sparse track. by_fragment.rs has sound missing in every third fragment only.

### D14. The merge with 5471bbbde conflicts in ten media files, not one. Severity: high for that merge, none for this branch
- I merged file by file (`git merge-file`, base 544e84121, the only merge base git names). Conflict hunks:
  aac/mod.rs 2, at.rs 9, lib.rs 17, mkv.rs 12, mp4.rs 16, heif.rs 3, table_at.rs 2, walk.rs 2, facts.rs 1, wav.rs 1.
  a656c0a5a (exec-rmbp-benchjoin) gives the same numbers. Outside media it also conflicts in files this branch did not touch.
- The builder's "two small conflicts in aac/mod.rs" is right for audio_core only. container.rs merges with no conflict.
- The two sides solved the same fault in two ways, so "keep both" is wrong in demux_core:
  - Both have a private type `Room` with different meaning. `Fetch::source` takes two arguments here and three there.
  - The cloud's cap answers `TooBig { what: "sample table" }`. `spills` (lib.rs:1535) knows only the old "larger than 1 GiB" words, so a
    long film would be refused where this branch goes over to blocks.
  - `limit` (lib.rs:798) treats every `TooBig` as final and `refused` repeats it. The cloud promises that after
    `set_table_max` the same `try_next_packet` reads on. That promise would break.
- For aac/mod.rs "keep both sides" is right. Concretely:
  - in `with_bytes`: `match units.get(0)? { Some((o, l)) if o as u64 <= data.len() => {` from here, and
    `let end = o.saturating_add(l).min(data.len() as usize);` from there;
  - in `block`: `let Some((off, len)) = self.units.get(self.next)? else { return Ok(false) };` from here, and
    `let end = off.saturating_add(len).min(self.data.len() as usize);` from there.
  - The cloud's other three saturating lines (skip and total, stop, seek) merge by themselves.

### D15. A film written as one fragment is refused past about an hour, and costs more to hold. Severity: medium
- Where: reader.rs:42 (`TABLE_SAMPLES_MAX` = 299,593) and reader.rs:278.
- Good input: a recorder that writes one `moof` for the whole recording. At 30 pictures a second with 48 kHz AAC that is 77 samples a
  second, so the limit is 65 minutes. A 2 h recording has about 553,000 and is refused. At 540e3b18e the same file was refused too.
- Words shown: "unsupported container feature: its sample table is larger than this program holds". They do not say what to do.
- demux_core itself opens such a file, as one block. The cap is the player's own.
- **The figure behind the cap is now wrong.** It is 16 MiB divided by 56 bytes. A block holds runs of 72 bytes, counted double
  for growth (frags.rs:92): up to 43 MB a reader, not 16 MiB, and main.rs:649 counts three readers. A 45-minute file of this kind passes the
  cap and then asks about 86 MiB of the room; at 540e3b18e it asked 56 MiB. The program's window is 64 MiB.
  It is a refusal by name, not a crash.

### D16. The player refuses every Matroska or WebM file above 96 MiB. Severity: high for the product, old, not in this delta
- Path: main.rs `Session::open` -> `Src::demux` (reader.rs:244) -> `table_cap` (:245) -> the first four bytes are the EBML magic (:272) ->
  `if len > EXPANDED_MAX` (:273). `len` is `self.at.len()`, the length of the whole FILE. It does not bound an index or a header.
- So the answer is exact: yes, any .mkv or .webm above 100,663,296 bytes is refused before it is parsed. That is 100 seconds
  at 8 Mb/s, or about 7 minutes at 2 Mb/s. Ordinary Matroska films do not play. An edit's reels take the same road (edl/source.rs:214).
- Seen: "unsupported container feature: its sample table is larger than this program holds".
- Quick Look and the facts pass are not refused. They open a Matroska by its head (poster.rs `open`, `open_indexed_at`). So a person sees
  a picture of a film that then will not play. The road that cures it is in the program already.
- MP4 is not affected: a progressive MP4 of any length passes `table_cap` at 0.
- It was so at 48f9cd707. It is queued as LONGFILMCAPS. I would rank it above the other half of that row.

### D17. A live recording with one frame a fragment still costs memory for every fragment at the open. Severity: low to medium (old)
- Where: mp4.rs:184 (`top_whole` keeps 32 bytes for every top-level box). frags.rs:17 says such a recording "has no entry a frame".
- Input: 60 pictures and 47 sound units a second, each its own `moof` and `mdat`: 214 boxes a second. The list passes 1,048,576 boxes after
  82 minutes. Its next size is 64 MiB. user-stria's largest heap block is 32 MiB, so the open answers "no memory for the file's tables".
- It is asked fallibly. mp4.rs:272 also collects 8 bytes a `moof` infallibly.

### D18. `rewind` on an index open no longer reaches the start. Severity: low (regression, no caller today)
- Where: lib.rs:507 sets the cursor to 0, but `let_go` (lib.rs:965) may have dropped the front of the window.
- Input: `open_indexed`, play past 1,048,576 samples, `rewind`: the next packet is from the last reloaded span. `position` jumps
  back as well. `git grep` finds one `rewind` of a demuxer outside the crate (reader.rs:312), and it is not on an index open.
- Cure: `rewind` loads span 0 when the window does not begin there. Until then the doc should say it.

### D19. Fragment times that go backwards make a seek place the other tracks wrongly. Severity: low
- Where: frags.rs:126 (`count_dts` bisects the blocks by decode time and so assumes they rise).
- Input: two recordings joined end to end, the second one's `tfdt` starting at 0 again. A seek finds the picture's keyframe by a scan of
  every block (right), then finds the sound by bisection over times that fall once. The sound can land in the other recording.
- It stays in bounds and it ends. Playing from the start is as before. The table in memory did not bisect.

### D20. Small ones. Severity: low
- table_at.rs:1152: `run_at` walks from the checkpoint at each call. A hostile `stts` with 10 million entries of count 0 costs 10 million
  steps for each 16 KiB of PCM. It only slows a made file, in ring 3.
- container.rs:552: a QuickTime sound whose `stsz` states size 1 for 16-bit frames opens with length 0 and plays nothing, without a word. The old
  door did the same. From memory, not looked up, some old QuickTime files are written this way.
- `Listed` (container.rs:590) has no cap of its own. It is asked fallibly, 16 bytes for each stretch the file states.
- lib.rs:1143: `first_sample` answers `None` for bytes in hand that went over to runs, so `first_bytes` does too (at.rs:438). Only the
  in-band colour of such a film is lost.
- `load_block` copies all tracks (at most 512) for each block and allocates them infallibly.

## 1. D7 to D11

| | State | Where |
|---|---|---|
| D7 | closed | container.rs:62 (`PcmRuns` for every whole open), :552 (one size: nothing listed), :494 (a cap and fallible growth for coded tracks) |
| D8 | closed | at.rs:127 (67,108,864), runs.rs, mp4.rs:1139; a limit met in play is an error, lib.rs:976 and :991 |
| D9 | closed | lib.rs:795 and :965 (the played part is let go); leaves D18 |
| D10 | closed | at.rs:291 (`peek` leaves the window alone), at.rs:304 (`spend`: 8 file lengths and 1 MiB, then an error) |
| D11 | closed | the 50,000 frames are explained in the test, the doc of `paged_table` is corrected, `StreamSurvey::listed` is new |

D12 (the FAT cluster list) is queued as FATCHAINHEAP, not touched.

## 2. The kernel road

**At 812e2d164 it is as sound as at 540e3b18e.** Nothing in this delta changes code that sniffing runs.
- Identical files: demux_core mime.rs and read.rs, kernel fs/filetype.rs, audio_core lib.rs. No kernel file is in the delta.
- The kernel calls `mime_of`, `iso_box_header`, `iso_mime` and `probe`. From files that did change they use `probe` (lib.rs:334),
  `each`, `first`, `box_at` and `box_head` (mp4.rs:49-100), and `read_id` and `read_vint` (mkv.rs). No hunk touches those functions.
- I read mime.rs and the box walk again: sizes are added checked, a box is a slice only through `get`, each step moves on, nothing is
  listed. The bounds in the previous review stand.
- The new code is linked into the kernel and not called there. The kernel also uses `audio_core::resample`, which is unchanged.

## 3. audio_core

- Layouts: `pcm_ok` lets 8, 16, 24, 32 and float 32, 64 through; 0 or 7 bits, 0 channels or rate 0 are refused by name (container.rs:544).
  So bytes a frame are never 0.
- `sowt`, `twos`, `ipcm` and `fpcm` come this way. `lpcm` is not an entry this reader knows (mp4.rs:625). A WAV through `open_wav` takes the
  `Listed` form. Bare WAV, AIFF and CAF files take other readers, which are unchanged.
- A size smaller than a frame gives 0 frames: `block` ends and `seek` does not divide. A size that is no whole number of frames is read a
  sample at a time, its last bytes dropped, as before.
- Multiplications in `find` are held by `run_at`, which gives only samples inside the file. The total saturates.
- A table that names bytes past the end of the file now fails when it is reached, with the cursor kept. The old door refused it at the open. A
  block is all or nothing, so up to 16 KiB before the fault are not played.
- Seek is exact to the frame. It was to the container sample.
- **Is a good file's sound the same?** By reading yes: the same `pcm_sample` over the same bytes in the same order. Only the block sizes differ.
  The new tests hold 16-bit little-endian mono and stereo to expected values. No new test holds 8, 24 or 32 bit, float or big-endian to the old
  door's output. That test is worth adding.
- aac/mod.rs: the list of units became `Units`: a list, or a demuxer of its own that is asked for one unit at a time. Reason: a 6 h film
  listed a million units. A read fault keeps the cursor.

## 4. Fragments by block

- Memory at rest, a track: 40 bytes x (samples / max(64, samples a fragment)), up to twice that while it grows. For 6 h at 2 s a
  fragment: 10,800 entries, 432 KB a track. A reader adds one block a track: at most 144 bytes for each listed sample of the largest block.
- The peak at the open is the first try (65,536 samples of 56 bytes, then dropped) and 32 bytes a top-level box.
- A million fragments of one sample: 15,625 entries (0.6 MB), but 64 MB for the box list, 128 MB while it grows, asked fallibly (D17).
  Work at open: each `moof` at most three times, plus one step a declared track for each. Linear in the file, with at most 512 as a factor.
- Seek: the keyframe by a scan of the entries, the others by bisection, then one block read a track. D13 is the exception.
- Block edges: the index is `partition_point(k <= wanted) - 1`, and a block's first time is in memory. A block that reads back with another count
  is an error by name. I found no edge that is wrong.
- `tfdt` absent: the block's stored first time stands in for it. Right, and tested ("no tfdt, 700 a fragment").
- `sidx`: `open_at` does not read it, so a lying one does nothing in the player. An index open still checks that a span begins with a
  `moof`, and says so.
- A torn last fragment is dropped and an earlier one past the end refuses the file. Both are tested.

## 6. Caps

| Cap | Asked of | Generous? | Past it |
|---|---|---|---|
| 67,108,864 samples of no bytes | a `trun` of size 0, a window | 6 x 48 h at 60 a second | `TooBig`, in play too |
| 1,048,576 empty laced frames | Matroska fixed laces | no codec writes them | `TooBig` |
| 1,048,576 samples sharing bytes | size above 0 past the file's length | no real file | `TooBig` |
| 65,536 samples expanded | fragments | not a limit: the file goes over to blocks or runs | nothing seen |
| 1,048,576 in a window | index opens | not a limit: played samples go | D18 |
| 19,173,961 units | a listed coded sound track | 113 h of AAC | `Unsupported` |
| 299,593 listed samples a fragment | user-stria | **no**: 65 min in one fragment | D15 |
| 96 MiB of file | user-stria, Matroska | **no** | D16 |

## 7. Tests

- They assert content. pcm_long.rs: every frame of the first and last second for 1 h and 12 h, both layouts, bytes held and bytes read. The 6 h film:
  a second of pictures and sound units by number at 0, at the middle and at the end, the seek's time, 12 MB at open, 2 MB in play.
  by_fragment.rs compares every answer with the whole table at forty places. long_sound.rs checks loudness by hour and bytes held.
- In the 6 h film the decoded sound itself is counted, not compared: it is coded silence.
- Missing: a sparse track (D13), one large fragment near the player's cap (D15), times that go back (D19), and any test of `table_cap` or `table_cost`.
- **thumb_core's three failing sound cases are on the base, not from this branch.** tests/thumbs.rs and tests/common are identical at
  48f9cd707. The two vectors they read are in neither tree, and `read` unwraps (tests/common/mod.rs). By the house standard they should print NOT RUN.
  5471bbbde already has that form, so the join brings the cure.

## 8. Panics, unsafe, API, guarded files

- No `unwrap`, `expect`, `panic!` or `assert` is added in any src file. New `unsafe` is only in test allocators.
- Indexing and subtraction: read in runs.rs, frags.rs, table_at.rs, container.rs and the changed parts of lib.rs, mp4.rs, mkv.rs and at.rs. Each is held by a
  check before it. Divisions are by a frame of at least 1, a size above 0, or a sample's frame count of at least 1.
- New in public: `most_listed`, `EXPAND_MAX`, `Demuxer::run_at`, `window_bytes`, `one_size`, `StreamSurvey::listed`. `RUN_MAX` has a new value.
  No signature changed. No caller needed a change to compile, as far as `git grep` shows.
- Behaviour changed without a signature: a fragmented MP4 over a source is now paged past 65,536 samples, and `samples()` is then empty.
  The callers I found outside the crate use the fallible forms, or ask `indexed` or `in_memory` first. handlers/stria `held` (nle/road.rs:429)
  promises a memory open's whole table. It is empty for bytes in hand with more than 65,536 one-size samples in fragments.
- Guarded files: none is in `git diff --name-only 48f9cd707..812e2d164`.

## Not read

- heif.rs, wav.rs, vtt.rs, colour.rs, walk.rs, mkv/chapters.rs and fragment.rs (unchanged in this delta; see the earlier reviews).
- mkv.rs beyond its delta. The part of the cue-less walk between lib.rs:1300 and :1365.
- The rest of audio_core (codecs, mp3, the bare file readers) and `audio_core::mime_of`.
- The decoder's own seek arithmetic above `Source`. How the editor and Aether behave in play over a paged fragmented film, beyond their calls.
- The cloud's demux_core changes, apart from the conflict hunks, `Room`, and its cap error. Kernel conflicts of that merge.
- The older tests, except where named. No test result of the builder was repeated.
