# TABLE-DEFAULT (SR1509): paged is the default for the `_at` opens

## The change

- demux_core at.rs: `OpenOptions::default().paged_table = true`. A progressive MP4 opened over a source (`open_at`, or
  an index open that opens it whole) reads its sample table where it lies. `paged_table: false` is the explicit opt-out
  (the whole table expanded).
- A memory open is UNCHANGED: `Demuxer::open*` over bytes takes `at::mem_opts()` (the whole table; the bytes are held
  anyway). lib.rs: the three memory-open sites (open_with, from_frames, open_indexed).
- The scan `paged_is_the_default_and_no_caller_outside_reads_an_empty_accessor` (demux_core tests/spans_table.rs) reads
  the src of every crate outside demux_core that links it and names a Demuxer (handlers/stria, libs/gneiss_pal,
  audio_core, thumb_core, export_core, timeline_core, tools/nle, tools/play-check; at least 10 files) and reds on a call
  of `.samples(`, `.track_samples(`, `.samples_from(`, `.keyframe_before(`, `.first_sample(` on a line whose CODE
  (comments and strings blanked) names neither `indexed()` nor `in_memory()`. `#[cfg(test)]` modules are skipped. The
  kernel tree is not scanned: TABLE-CALLERS-KERNEL (design.md). Controls inside the test: a bare call, a guard only in a
  comment, a guard only in a string are found; a real branch is not; a cfg(test) module is skipped.
- Guards moved onto a real branch: gneiss_pal audio_track.rs `Timing::of`'s index arm; audio_core container.rs
  `units_of` (every whole table, memory or paged, through `try_track_samples`; an index open its window); stria nle.rs
  `held_track` (the branch on the call's own line).

## Measured: held bytes after the open and open time, the 2-hour progressive film

demux_core testkit `film(b)` (180,000 avc1 frames at 25 fps, 337,500 AAC units: 517,500 samples; the payload a function
of the offset), through each door at the DEFAULT options; stria tests/table_default.rs, release, a counting global
allocator; held = live bytes after the open with the opened value alive; open time the median of 3 runs. "Before" is the
same tree with the default set back to false (then restored, sha256 identical).

| door | B pictures | held before | held after | open ms before | open ms after |
|---|---|---|---|---|---|
| the Player (`Opened::from_source` + `Player::open_opened`) | no | 60,126,133 B | 2,273,949 B | 109 | 40 |
| the Player | yes | 60,126,101 B | 2,276,733 B | 81 | 55 |
| the editor (`Sources::add_at`; `add_file`, tools/nle, the face) and export (it renders those Sources) | no | 28,984,038 B | 111,438 B | 59 | 3 |
| the editor / export | yes | 28,984,038 B | 114,254 B | 50 | 7 |

Reads at open (one run): the Player 131 calls / 4,203,301 B before, 147 / 4,586,568 B after (no B pictures; with B
pictures 175 / 5,643,317 B before, 325 / 10,379,848 B after: the Player's picture list and the road's picture times
read the `ctts` pages); the editor 135 / 4,240,689 B before, 19 / 303,956 B after (65 / 1,777,236 B with B pictures).
The Player keeps its picture list (8 B a picture, 1.44 MB for 180,000) beside a table of about 0.1 MB. Not measured:
the largest committed MP4 vector as is (named in the design; not run).

## Every test that takes the opt-out, and why it needs the whole table

| test | file | why |
|---|---|---|
| the spans oracle `open_src` (every_fixture / every_packet_and_payload answers alike over bytes and over a source; every_lying_file_is_answered_alike_over_a_source) | demux_core tests/spans_src/mod.rs | it compares a source open's WHOLE table with the bytes open's line for line (a paged table answers EMPTY by contract); paged == whole is spans_table's |
| a_progressive_film_holds_its_table_only | demux_core tests/spans_heap.rs | it pins what the WHOLE table holds (SR1477's before figure) |
| an_element_above_the_cap_is_refused_naming_its_size_and_the_cap | demux_core tests/spans.rs | the cap is on an element read WHOLE; a paged open reads the moov box by box, so the moov read whole is the whole table's |
| the whole side of every paged == whole comparison (7 opens: page cache, lies, accessors, fixtures, first pts, the 2-hour film) | demux_core tests/spans_table.rs (`whole()`) | the side the paged answer is held to |

audio_core tests/paged_door.rs:73 (named before measuring) stays green without an opt-out: its "whole" side now opens
paged too, so that one assertion compares paged with paged. FINDING for the seat: it no longer compares against a whole
table; an opt-out there would restore it (not taken: audio_core is not this arc's file list).

## The Player's one-open pin (the seat's ruling C)

handlers/stria/tests/playerface.rs `playerface_one_open_one_parse_by_the_reads`, OLD: the bytes the Player's open reads
after `Opened::from_source` == the old Player's own work (0 B for a container). On the paged default it read 1,200 B
(pattern+pcm mp4): table pages, not a parse. NEW, on the default path the Player ships, told apart by WHAT was read (the
counting reader logs each read; a read inside a sample-table list's body is a page):
1. the parse reads after the open == the old Player's own work (containers 0 B; v01.ogg 26,793 B; a01.aac 13,295 B);
2. the page reads touch only the video track's lists, each body read at most three times (the Player's picture list,
   the road's picture times, the first run's set index); pattern+pcm mp4 pinned at 1,200 B.
Go-reds: the recorded second parse (the host learning a bare length again, `known = None`): v01.ogg 67,162 B, red;
every track's pages read at open (`track_bytes` per track in the Player's open): stsz 800 B against a 212 B body, red.

## Go-reds (each applied alone, seen red, reverted, sha256 identical)

- the default back to false: the scan red (paged is the default);
- an unguarded `d.track_samples(0).count()` in thumb_core poster.rs: the scan red, naming poster.rs:26;
- the same call with `// d.indexed()` after it: the scan red (a guard in a comment is no guard);
- T1 reverted (the poster on `track_samples`) under the paged default: thumb_core red (amberthumbs: poster rule, 7 GB
  film poster, peak memory, cancel);
- the reel's fault note dropped (`table_fault`): table_callers' picture-times test red;
- `busy_again` stripped of its retry: table_callers' Busy test red.
