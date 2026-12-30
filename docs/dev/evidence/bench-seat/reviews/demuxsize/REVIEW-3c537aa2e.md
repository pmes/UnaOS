# REVIEW: exec-demuxsize, 812e2d164..3c537aa2e (whole branch 48f9cd707..3c537aa2e)

By reading only. Nothing was built or run; the builder's figures were not repeated. All code was read by sha. Line numbers are at
3c537aa2e. `demux_core` = unaos/libs/media/demux_core/src, `container.rs` = unaos/libs/media/audio_core/src/container.rs,
`reader.rs` = unaos/crates/user-stria/src/reader.rs.

## Verdict

**Not yet. One fix first: D21, two loops in container.rs that a small made file can keep turning for ever. With that cured, by reading, yes:
merge into the bench tree and push.**

- The kernel road is as sound at 3c537aa2e as at 812e2d164. Nothing here can stop a boot. D21 hangs Stria (ring 3), not the machine.
- I hold it because the hang is new in this delta and the branch's own rule is "never a hang". The cure is small.
- D22 to D25 can follow as queued work. D22 is the one a person will meet with a good file.

## Findings

### D21. A made Matroska sound hangs Stria at the open. Severity: high (ring 3, new)
- Where: container.rs:905-913 (`length`), the same shape at :947-956 (`seek`).
- The loop goes further back until it has met two packets, or the track's first one. `back` stops growing at `i64::MAX`. Nothing ends the
  loop when the search start no longer moves.
- Input: one Cluster, Timestamp 0; TimestampScale 2^62; one PCM track; two SimpleBlocks with the key flag, relative times 2 and 0, in that order.
  - The first packet's time saturates at `i64::MAX` (mkv.rs:527). The second one's is 0.
  - `end` is `i64::MAX`. Once `back` is saturated the search start is 0, and it stays 0.
  - The seek lands on the second packet each time. One packet is met, and it is not the first. The loop never ends.
- Reached from `Session::open` (main.rs:701, the program's thread), Quick Look of a sound-only file (poster.rs:177) and an edit's reel
  (edl/source.rs:239). A file of a few hundred bytes is enough.
- Good files end the loop: once the search start is before every packet, the seek answers with the first keyframe.
- Cure: leave both loops when the search start is the same as in the last round (or `back` is `i64::MAX`), and take what was met. Add this file as a test
  of `open_demuxed`. The fuzz in demuxsize.rs opens demuxers only, not a sound over them.

### D22. In a recording with unknown-size Clusters a seek reads the film up to its target. Severity: medium (good file)
- Where: mkv.rs:1284-1299 (`probe_find`). When a Cluster's end is not known, the next one is looked for byte by byte, then the next. There is
  no bisection on this road.
- Input: a browser's MediaRecorder WebM. One hour at 2.5 Mb/s is 1.1 GB. A seek to 0:50 from a fresh open reads about 0.9 GB. The Clusters met are
  remembered by that demuxer only; the sound has its own and reads them again. Both seeks run on the program's thread, so the window stands still.
- Worse: the same file with a Duration written in afterwards, Clusters unchanged (some web tools do this; from memory, not looked up). `last_visit` is
  then not run, so the sound's `length` (container.rs:904) walks the whole file at the open.
- "8 to 10 MB a seek" holds for known sizes only. The 4.49 GB test film has known sizes. The "unknown sizes" case in by_cluster.rs is a 10 s film
  and checks content, not bytes read.
- It ends, and it is linear in the file. Cure: when `hi` is far, bisect with `resync` here too.

### D23. "Cues only hint" does not hold for where the SeekHead points. Severity: medium to low
- Where: mkv.rs:757-758. `el_at(f, at, seg.end)?` returns the error of a bad element header from `parse_index`, and lib.rs:873 refuses a file above 96 MiB.
- Input: a good 200 MB film whose SeekHead names a Cues position that now holds zeros. Read: "The file is damaged, so it cannot be played."
  Without the SeekHead the same film opens.
- Cure: treat every error but `Read` there as "no Cues", as `cue_hints` already does.

### D24. A film without Cues and with Clusters over 16 MiB cannot be sought. Severity: medium to low
- Where: mkv.rs:1172 with `RESYNC_MAX` (at.rs:145). A probe that lands inside a Cluster longer than 16 MiB gives up with `NOT_A_CLUSTER`.
- Input: a remux at 80 Mb/s with 5 s Clusters (50 MB each) and no Cues. It opens and plays; a far seek is an error and the pictures end.
- With no Duration either, `last_visit` looks at 8 MiB only, then `probe_find(..)?` (mkv.rs:1460) fails and the film is refused as damaged.
- With Cues it is right: the Cluster the Cues name stands (lib.rs:1409).
- Cure: for a by-Cluster open let the limit grow with the file, or step on from a known Cluster by size.

### D25. A damaged Cluster in the middle ends the film without a word. Severity: medium to low
- Where: lib.rs:990-998 and :1331-1334. Damage is noted in `index_ok` and answered as `Ok(None)`, the same as the end.
- Input: a 2 GB film with one bad Block size, or 4 KiB of zeros on a Cluster's edge, at 1:00:00. It plays one hour and ends as if finished.
  ahead.rs sets `cut` only on an `Err`, though its comment says "never a shorter film that passes".
- `end_window` also sets the window's end past every Cluster known so far, so one more ask can go on from a much later place. Stria does not ask again.
- Before, such a file was refused at the open. Cure: `index_trusted` is false then; let Stria read it and say so, or `resync` to the next Cluster.
- Same family: a live WebM without Duration, cut inside its last Cluster, is refused at the open (mkv.rs:1465, `load_cluster(..)?`).

### D26. A sound that starts late can be called absent. Severity: low
- Where: lib.rs `first_by_cluster`, the `FIRST_CLUSTERS` test. After 64 Clusters without the track, only the LAST Cluster is asked.
- Input: a sound that begins at 6 minutes in 5 s Clusters, with a short last Cluster of pictures only. Answer: "no audio packets"; the film is silent.
  main.rs:709 puts a note in the bar. For a video track the first time then becomes 0.

### D27. Cluster times that go back: without Cues a seek can land wrong. Severity: low
- Where: mkv.rs:1279 and :1337-1345. Two recordings joined, 0-100 s and 0-50 s. A seek to 70 s that probes the second one first ends at its 50 s.
  The error `CLUSTERS_OUT_OF_ORDER` is raised only when a probe happens to see the fall. It always ends.
- With Cues it is right at first. After the second recording was visited, `lo` is the last known Cluster by POSITION with a time at or before
  the target, so the Cues lose. Cure: when the Cues name a place, begin from it.

### D28. A Cue that names a false Cluster inside a Block is played. Severity: low (made files)
- Where: lib.rs:1319-1338. The next Cluster found at the last one's end is put in the list, but the one READ is the list's next entry. A false
  Cluster inside the last one sorts before it and is read instead.
- It is bounded by the window's room and it ends. Cure: read the index `add_visit` returned.

### D29. Small ones. Severity: low
- container.rs:826: `samples_of(..) - skew` can overflow for a made file (rate near 2^32, negative times, a length that failed): a debug panic, 0 in release.
- A sound track whose blocks carry no key flag has no keyframe, so each seek walks back to the start and forward again. It is correct and slow. No test.
- container.rs `seek_packet`: a read fault in an Opus seek becomes "cannot seek".
- mkv.rs:606: `sz as u32`: a Block of 4 GiB or more is cut without a word. Old.
- `exact: true` is stated for PCM packets of mixed lengths and for Vorbis with 64-sample blocks, where the grid is finer than the 1 ms tick.
- poster.rs:244 subtracts two file times unchecked; it now runs at every Matroska open. Debug builds only.

## 1. The kernel road

**As sound as at 812e2d164.** No file under unaos/crates/kernel is in the delta. mime.rs, read.rs and audio_core/src/lib.rs are identical.
- The kernel calls `mime_of`, `iso_box_header`, `iso_mime`, `probe`, `audio_core::mime_of` and `audio_core::route`.
- From the changed files these reach `probe` (lib.rs), `each`, `first`, `box_at` and `box_head` (mp4.rs), `read_id` and `read_vint` (mkv.rs). Their text is the same in both shas.
- For Matroska the kernel reads the EBML head through `ebml_mime` only. No Cluster, Cues or window code is reached.

## 2. The Matroska window

| Question | Answer, by reading |
|---|---|
| What of the Cues is trusted | Only that a place may hold a Cluster. It is validated, and its time is read from the Cluster |
| Cues past the end, before the first Cluster | Dropped (mkv.rs:853). Too large or broken Cues: none used |
| Bounds of a seek | bisection halves; 8 file lengths for Clusters read and scans back; 8 for false headers |
| Window | A Cluster's samples are all held, then let go when played out. 4,096 is not a cap on one Cluster |
| A Cluster of a million tiny Blocks | about 57 bytes a sample, more while merging; cap 19,173,961 a track, asked fallibly. `window_bytes` does not count it, so the admission is too low for a made file. A good Cluster spans 65 s at most at a 1 ms tick |
| One 2 GiB Block | asked fallibly when read; an error, not a panic |
| Lacing | sizes summed checked, empty fixed laces at most 1,048,576 a window |
| Unknown sizes | end at the next Segment-level element. D22 |
| Void, CRC-32 | skipped, inside and between Clusters |
| Timestamp scale 0 | read as 1 (mkv.rs:237) |
| Negative relative times | kept signed, sums checked |
| BlockGroups | a ReferenceBlock makes it no keyframe; DiscardPadding goes to the last frame |
| Tracks appearing mid-file | not read; their blocks are skipped |

| Good film | Opens, length, plays, seeks | Test |
|---|---|---|
| Cues at the end | yes | by_cluster.rs, mkv_long.rs (4.49 GB) |
| Cues at the front | yes, same road | none |
| No Cues, known sizes | yes, but D24 | both files |
| MediaRecorder: no Cues, no Duration, unknown sizes | opens and plays; slow seeks, D22 | 10 s film, each trait; not bytes read, not all three on a film with pictures |

AAC, FLAC, AC-3 and MP3 sound in Matroska still has no decoder (container.rs:316), so many ordinary .mkv films open silent with a note. Old.

## 3. Fragments

- D13 closed: frags.rs starts a new block after 128 fragments, or 4 without a sample. A seek reads one block a track, plus one where a block's
  keyframes straddle the target. Made files can straddle many; it stays linear in the file.
- D15 closed: moof_at.rs reads rows through the window. The count is held against the box at its row size (`Truncated`), `data_offset` is signed and
  checked, and the three base rules match `parse_moof`. A `traf` of an undeclared track is passed over in both. No unchecked sum found.
- D17 closed: `Top` keeps the `moov` and two offsets. D18 closed: `rewind` reads span 0 again. D19 closed for MP4 (`falls`, tested). D20 done.

## 4. What bounds held bytes now

- MP4: samples past 65,536 go to blocks; a block is at most 4,096 entries of 72 bytes. `held_max` is what the admission counts.
- Matroska: the window (section 2) and the list of Clusters met. `Demuxer::share` still copies these infallibly (queued, SR10607).
- ahead.rs, poster.rs, edl/source.rs and selftest.rs all open through `Src::demux`, so all have the same options. selftest.rs lists every picture time of its own reel only.
- A stated count still asks memory in one place: a coded sound other than AAC in a paged MP4 (MP3) is listed, 56 bytes a unit, fallibly, at most 1 GiB. It is admitted first.
- `EXPANDED_MAX` (96 MiB) now bounds one thing: the longest Matroska opened whole when no Cluster is found by its head.

## 5. The five sentences

| Sentence | Where | True there? | Suggest |
|---|---|---|---|
| "This film needs N MiB of memory to open; M MiB is free." | main.rs:654 | N is what Stria would ask. For an MP3 track it is 56 bytes times a count the file states, bounded by the file's length or 67 million: a small made file can show 4,096 MiB. Not "anything", but no help. N is always above M | "There is not enough free memory to open this film. Close something and try again." Numbers on the wire only |
| "There is not enough free memory to open this film." | `TooBig` | **Not always.** Also shown for a header over the 64 MiB cap and for counts over a cap, with memory free | "This film is too large for Stria to open." |
| "The file is damaged, so it cannot be played." | `Truncated`, `Invalid` | **Not always.** False in D23 and D24 | cure those; keep the words |
| "Stria cannot play this kind of file." | `Unsupported` | **Not always.** `NO_ROOM` ("no memory for the file's tables") is an `Unsupported`, so a lack of memory is told as a wrong kind | give `NO_ROOM` the memory sentence |
| "The file could not be read." | `Read` | yes | keep |

"Film" is also said of a sound-only .mka. Old words nearby still say "the room is N KiB" (main.rs:629, :680, edl/source.rs:198).

## 6. The join with exec-benchowed (5471bbbde)

`git merge-tree` names 20 files. The hunk counts in the note are right for all eleven media files.

| File | In the note |
|---|---|
| audio_core aac/mod.rs (2), container.rs (8) | yes; container.rs incomplete, see below |
| demux_core at.rs (9), lib.rs (17), mkv.rs (12), mp4.rs (16), table_at.rs (2), walk.rs (2), facts.rs (1), wav.rs (1), heif.rs (3) | yes |
| Cargo.lock, docs/dev/LEDGER.md, docs/dev/QUEUE.md, docs/dev/blueprint/vug.md | **no** |
| kernel fs/trash.rs, trash_core src/lib.rs and tests/core.rs, vugface_core src/lib.rs, type_registry_core tests/stamp.rs | **no** |

The nine others are not files this review's delta changed, except LEDGER and QUEUE. The note should name them.

**Following the note does not keep all of SR1581:**
- **The packet after a damaged one.** The note keeps our `Fn(packet, previous packet)` and gives a damaged packet the size of the one before. But the
  NEXT packet then sees damaged bytes as its previous packet, reads no size and counts 0. Half the lost time is lost again. The walk must carry the last
  good block size as state, set anew after a seek.
- **Honest paddings inside the sound.** Theirs takes each packet's padding off the index. `meet` adds full lengths and `length` cuts only the last. The note speaks of lying paddings only.
- **`due()`.** The note keeps it in the queue. In plain play packets come from the demuxer, not the queue, so `packet` must work out the length itself.

What following it does keep: edit times (`scaled`), `ns_to` capped, CodecDelay (opus/mod.rs merges alone), the 64 KiB refusal (`PREFIX_MAX`, mkv.rs:385). The prefix is copied
once a packet by Cluster, not once in all; there is no walk of every packet at the open, so B16's cost does not come back there.

This needs its own builder and review, as D14 said. The three sound tests must run over a `by_cluster` open.

## 7. exec-codecsize (764f0baf5)

`git merge-tree` names one conflict: **docs/dev/LEDGER.md**. ahead.rs, main.rs, poster.rs and edl/source.rs merge by themselves. I did not see a break to the build in the
merged text; it was not compiled. The code join is mechanical. Three points of design remain:
- Their rule is that nothing keeps the window from a key. Pictures are sought on the worker there. The sound's seek stays on the program's thread, and with
  this branch it reads Clusters (D22: up to the whole film).
- Their stop flag is asked by decoders, not by a demuxer's search. A long Matroska search cannot be cancelled by a second seek or the close.
- Their shared account does not know the demuxers' windows. The admission counts them first, so good files fit. Leave the readers' growth out of what the account hands to decoders.
- Their "times that restart" plays joined recordings on; D27 decides where a seek in them lands.

## 8. Tests, panics, API, guarded files

- Tests assert content, times and held bytes: mkv_long.rs (picture numbers, every sound frame, 4 MB at open and 6 MB in play), by_cluster.rs (packet for packet against the
  whole walk, four windows, lying Cues), by_fragment.rs (sparse track 128 KB a seek, one fragment, joined recordings), pcm_long.rs (thirteen layouts, to the bit).
- Missing: D21's file; bytes read with unknown sizes; Clusters over 16 MiB; a SeekHead that lies; a Cue into a Block; Cluster times that go back; a late sound; negative relative times by Cluster.
- No `unwrap`, `expect`, `panic!`, `assert` or `unsafe` is added in shipped code. New `unsafe` is a test allocator only. Indexing read in the new code is held by a check before it, but for D29's arithmetic.
- API: `most_listed` is gone, no caller left. New: `by_cluster`, `try_seek_track`, `key_time`, `try_next_of`, `WINDOW_MAX`, three `OpenOptions` fields. I found no struct literal without `..`.
- Good files' sound: by Cluster it is held block for block and seek for seek to the listed door, for Opus, Vorbis and PCM.
- Guarded files (player.rs, keymap.rs, una-abi, xhci/mod.rs, quartzite, bandy, video/text.rs): none is in `git diff --name-only 48f9cd707..3c537aa2e`.
- The local `hw-rmbp` ref (15c10a4d9, October) conflicts with this branch in Cargo files, arroyo, bootfat.rs, unafs.rs and docs, none of them media. I do not know which tip the bench merges into.

## Not read

- heif.rs, wav.rs, vtt.rs, colour.rs, fragment.rs, chapters.rs, runs.rs, survey.rs (unchanged in this delta); table_at.rs beyond its delta and the accessors.
- The codecs, `audio_core::Decoder` above `Source`, and `Sound::seek`. The player's face beyond the calls named.
- exec-codecsize's decoder crates and the second half of its ahead.rs; exec-benchowed's demux_core beyond its conflicts and container.rs. The nine conflicts outside the media files were listed, not read.
- The older tests, except where named. The claims about MediaRecorder and other muxers are from memory.
