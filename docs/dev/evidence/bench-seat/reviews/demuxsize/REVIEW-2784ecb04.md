# REVIEW: exec-demuxsize, a42ea0561..2784ecb04 (round 7)

By reading only. Nothing was built or run; the builder's figures were not repeated. All code was read by sha. Line numbers are at
2784ecb04. `lib.rs`, `mkv.rs`, `at.rs` = unaos/libs/media/demux_core/src, `container.rs` = unaos/libs/media/audio_core/src,
`main.rs`, `ahead.rs`, `reader.rs`, `words.rs`, `edl/` = unaos/crates/user-stria/src.

## Verdict

**Yes. 2784ecb04 may replace a42ea0561 as the tip to merge into the tree that boots on real hardware, and to push.**

- The kernel road at 2784ecb04 is as sound as at a42ea0561: no line it runs, and no constant, type or helper it uses, has changed.
- D30 to D37 are closed as they were written. What is left is D38 to D44, all in ring 3. None can stop a boot, and I found no loop without an end.
- Next work, in this order: D38 (joined recordings), D39 (one false time silences the sound), MKVLATESOUND.

## 1. The kernel road

Calls from unaos/crates/kernel, all in fs/filetype.rs: `mime::mime_of` (:81, :97), `mime::iso_box_header` (:468), `mime::iso_mime` (:488),
`probe` (:534); beside them `audio_core::mime_of` (:84, :101) and `audio_core::route` (:535), which calls `probe`.

| What the road runs | Compared with a42ea0561 |
|---|---|
| mime.rs, read.rs, mp4.rs, audio_core/src/lib.rs, both Cargo.toml | not in the diff |
| `probe` (lib.rs); `each`, `first`, `box_at`, `box_head` (mp4.rs); `read_id`, `read_vint` (mkv.rs) | cut out of both shas, the md5 of each pair is equal |
| Types it uses: `Format`, `TrackKind`, `Error`, `Reader` | unchanged. `Why` gained two variants; the kernel does not name it |
| Constants | the delta adds two in mkv.rs (`CLUSTER_CHILDREN`, `TAIL`) and changes none; the road uses neither |
| unaos/crates/kernel | not in the diff |

The kernel names no by-Cluster open and no `open_demuxed`.

## 2. D30 to D37

| | State | Where, and what is left |
|---|---|---|
| D30 | closed | mkv.rs:453, :471 make an element of unknown size damage; :448 ends a Cluster at a new file's head; :1334 goes into the next Segment. Inputs A, B, C are handled. Input D (joined files): the packets come, the player does not show them (D38) |
| D31 | closed for a hole above 0.1 s | container.rs:975, :1093. Left: D39, D40 |
| D32 | closed | `Why::Missing`, words.rs `SOUND_NOT_FOUND` |
| D33 | closed | container.rs:867 `AFAR`, lib.rs:1525. A sound that begins late still costs the film up to it (queued) |
| D34 | closed | ahead.rs:220, media.rs:694, main.rs:957: a seek takes the words back; a sound that stops has its own five |
| D35 | closed | lib.rs:130, :134, :136 `TooMany` |
| D36 | closed | mkv.rs:1117: 64 sample points, "much" from 7 on. Coarse, enough for a sentence |
| D37 | closed for the film road and the edit's open | |

### The loops, on adversarial input

| Input | What bounds it |
|---|---|
| A Matroska head, then 0xFF to the end | the open scans the rest at most twice (`next_visit`, then `resync`, mkv.rs:1642, :1645). Linear, no memory by size. The road is older than this delta |
| 0xFF after some Clusters | `over_damage` scans once; lib.rs:1402 marks the end, so it is not scanned again |
| False Cluster ids every 4 bytes | at most 8 steps a candidate; one search ends at 8 times the file and 1 MiB (at.rs:317), as an error that is remembered (`refused`) |
| `cat` of 10,000 tiny recordings | playing is linear. A seek may ask one header a Cluster (mkv.rs:1485), linear for each seek |
| Sizes of 2^56 - 2 | over the parent: refused by `el_at`. 2^56 - 1 is "unknown": damage inside a Cluster |
| Unknown-size Clusters or Segments inside each other | a Cluster ends at the next Cluster's id; a Segment moves the place past its head (mkv.rs:1335) |
| Damage in every Cluster | `load_cluster` resyncs from the element before the damage, which is past the Cluster's head: always forward, each stretch scanned once |

- The 16,384 cap holds: `thin` runs before each load and each seek (lib.rs:1051, :1475). One search may still hold more until the next, at most 4,194,304, asked fallibly. As before.
- `try_next_until` (at.rs:421) takes a sample, answers `Later`, moves one Cluster on, or ends. `look` (container.rs:1093) asks once more with no limit after a `Later` that owes nothing, so it cannot turn on the spot.

### D31: can a file make hours of silence

- Yes, up to 24 h between two seeks (container.rs:869). Every seek gives a new 24 h.
- It is a count. A block is at most 4,096 frames (container.rs:871, :1088). No buffer is sized by a number from the file.
- Times are trusted: see D39.

### D33: what bounds the open for a hostile file

- `length` goes back 16 MiB at most before it answers "far"; the scans double, so about 32 MiB plus the Clusters it lands in.
- It turns again only while it meets a single packet, at most the turns of `Back` (72). A packet must lie within 16 MiB each time.
- Not bounded by a constant: a film in one Cluster (all its Block heads are read each turn) and a sound that begins late. Both are linear in the file for one turn.

## 3. MKVLATESOUND

- **As on the base.** At 48f9cd707 the sound was counted from its first packet too (`starts` begins at 0). This branch did not bring it. It does make such films above 96 MiB open for the first time.
- The pictures are counted from their own first picture as well (ahead.rs:113, :151). So the error is the difference of the two first times, not the sound's first time.
  The queue row speaks only of the sound. A cure that adds the sound's first time alone would break a film where both begin at 10 s.
- How common, by general knowledge, not measured:
  - Browser recordings: tens of milliseconds. Harmless.
  - Films remuxed with a sound delay: some hundred milliseconds up to a second or more. Not rare. Seen as wrong lips from about 0.1 s on.
  - A sound that begins minutes in: rare. It plays at a wholly wrong time.
- It need not hold this merge. Cure it before people are told that Stria plays their Matroska films. The hole's silence can carry it.

## 4. Findings

### D38. Joined recordings: the second one's pictures are not shown, and the person is told the computer is too slow. Severity: medium
- Where: ahead.rs:151-154 and main.rs:945, :1590 (`SLOW_WORDS`, main.rs:135).
- Input: two browser recordings of 10 minutes put together with `cat`. The second one's times begin at 0 again.
- The sound goes on, because it is counted by packets. The clock says 10:00 and more. Each picture of the second film has a time of 0:00 and more, so `want` is false for all. The last picture of the first film stands for 10 minutes.
- Each such picture counts as dropped, so the window says "This computer is too slow to show every picture of this film." That is false.
- Before this delta the film ended there. The builder's "joined recordings play on" is so for the packets (the test in by_cluster.rs compares packets), not for the player.
- Also: when the first file states its Segment's size (most files not from a browser), the second is never met, and nothing is said.
- Cure: when a Cluster's time goes back at a new Segment, add the time so far to what follows, for both tracks. Until then, end the film there and say so.

### D39. One false time makes the sound silent, for up to a day. Severity: medium to low
- Where: container.rs:975, :1133, :1152. The jump of one Block's time is believed, and nothing holds it against the film's length.
- Input: a 1 h film, one Cluster at 0:10:00 whose Timestamp has a high bit flipped. The bytes are well formed, so it is no damage. Its first sound packet seems days late.
- 24 h of silence are owed. The sound is gone until the person seeks. Nothing is said. Before this delta the sound played on (the picture stood still then too).
- With a smaller false time (65 s) the silence is 65 s; the next Cluster's right time is then earlier than the place, which is never corrected, so the sound stays 65 s late.
- Cure: owe no more than what is left of `total`, and believe a jump only when the next Cluster's time agrees.

### D40. Many small holes still add up. Severity: low to medium
- Where: container.rs:975. The jump is taken against the Block before, so a hole under 0.1 s is let go and then forgotten (`late` of the next one starts from there).
- Input: a recorded call that lost one 60 ms packet every 10 s. After an hour the sound is about 21 s early. A seek puts it right. As on the base.
- Cure: when the lateness since the last seek passes 0.1 s, owe it, however it came about.

### D41. Sums of places can wrap. Severity: low
- Where: container.rs:1022 (`m.at + m.len`), :1074 (`l.at + l.len`), :1182, :1189, :1191, :1196 (`base + ...`). `at` was a sum of packet lengths; now it also holds holes, which come from the file's times.
- Input: a made PCM file with a rate near 4,000,000,000 and three Blocks at times 0, 2^62 ns and 2^62 ns + 1 s: the place reaches the end of 64 bits.
- STRIA.ELF is built without overflow checks: a wrong place, no panic. A debug build (host tests, host tools) panics. Use saturating sums.

### D42. An edit whose sound finds no memory is called damaged or unreadable. Severity: low
- Where: edl/source.rs:459 makes every cause but damage and kind an `Error::Demux`; edl/play.rs:201 says of it "A file this edit uses is damaged or could not be read."
- Input: an edit whose sound packet is refused memory. The sentence is false. Hand on `Error::Room`, or say EDIT_ROOM.

### D43. A packet is copied once more, and that copy is not asked fallibly. Severity: low
- Where: container.rs:1146 (`data.clone()`). The bytes are needed for Vorbis only, to know the block size before.
- Input: a made file with one sound Block of 30 MB. The reader asks for it fallibly, then the copy may end the program when the heap is short. Other copies behind it (container.rs:317) were like that already.
- Cure: keep the length's one input (the first bytes), not the packet.

### D44. A tail over 4 KiB is still called damage. Severity: low
- Where: mkv.rs:1304. Input: a whole film with 5 KiB of another program's data behind it: "Part of this file is damaged. That part is skipped." Nothing of the film is missing.

## 5. The sentences

| Sentence (words.rs) | Shown when | Can it be false |
|---|---|---|
| OPEN_ROOM | need over room (main.rs:638, :666, :692); no memory at the open | no |
| OPEN_LARGE | a side over the limit (main.rs:683) | no |
| OPEN_LONG | over the file cap; an element over its cap | no |
| OPEN_EMPTY, OPEN_READ | empty; a read refused | no |
| OPEN_KIND | neither a container nor a sound known | no |
| OPEN_NOTHING | no tracks; or no picture and a sound nothing plays | no |
| OPEN_DAMAGED | a known container, bytes damaged | a half-copied film could still play in part (queued) |
| OPEN_OTHER, OPEN_PARTS | a kind not read; a count over a limit | no |
| FILM_NONE, FILM_NONE_STILL | no decoder for the pictures; the same on the card | no |
| FILM_MUTE | no decoder for the sound, or a rate that cannot be played | no |
| FILM_SKIPPED, FILM_SKIPPED_MUCH | damage passed over; from 7 of 64 points on | D44 |
| PICTURES_* (5) | a packet of the pictures failed, or a seek did | no |
| SOUND_* (5) | the sound does not open, by cause | no |
| SOUND_NOT_FOUND | declared, none met where it was looked for | no |
| SOUND_STOP_* (5) | the sound failed while it played | no |
| EDIT_ROOM, _SIZE, _CLIP, _SHORT, _WAY, _TEXT, EXPORT_ROOM, `edl` | the edit's open, a stop, the export | no |
| EDIT_FILE | a file of the edit fails | D42 |
| EDIT_DAMAGED | the end of an edit, with packets lost or damage passed over | as FILM_SKIPPED: the damage may lie outside the clips used |
| SLOW_WORDS (main.rs:135, not in words.rs) | pictures dropped or late | D38 |

**The mapping is complete and one to one.** 18 constants and `edl` are in both tables with the same text. The other 22 are all in the mapping file, and none of
their names is taken in exec-codecsize's budget/words.rs at 6861f363d. Not in either table: SLOW_WORDS and "This edit stopped."; the mapping file does not name them.

### The merge with exec-codecsize (6861f363d, base 48f9cd707)

- Both changed eight files of user-stria: ahead.rs, edl/play.rs, edl/source.rs, main.rs, media.rs, poster.rs, reader.rs, selftest.rs; outside it LEDGER.md, QUEUE.md and demux_core's tests/sizes_kit/mod.rs.
- `git merge-tree` (it writes no file of the tree) shows conflicts: main.rs 23, edl/play.rs 7, edl/source.rs 7, poster.rs 5, ahead.rs 2, LEDGER.md 1. The longest is 63 lines. No conflict is shown in media.rs, reader.rs and selftest.rs.
- **Look at reader.rs by hand although git joins it:** both have a function that picks the open's sentence (`say`, `unopened`), and this branch took out `table_cap`.
- Middling hard. It needs its own builder and review. The words are easy. The care goes to main.rs (`open`, `news`) and to ahead.rs, which the other branch largely rewrote: `said` and its reset at a seek (ahead.rs:220) must live on.

## 6. Tests, panics, guarded files

- Added in shipped code: no `unwrap()`, `expect(`, `panic!`, `unreachable!`, `todo!`, `assert` or `unsafe`. The new `drain`, `truncate` and index uses are held by a check before them, by reading. D41 is the one place that can panic, in debug builds.
- The hostile-file tests are real tests with asserts: `ff_damage_does_not_end_the_film` (five kinds of damage, sized and unsized, seeks in the same open),
  `a_sound_waits_for_its_pictures_over_a_skipped_cluster` (frame by frame for PCM), `a_sound_much_shorter_than_its_film_...` (bytes asserted under 96, 48 and 128 MiB, loose beside the 33 MB reported), `a_sound_not_found_is_not_called_damaged`.
- Missing: joined recordings in the player (D38), a false Timestamp (D39), many small holes (D40), false Cluster ids in bulk with the new passes.
- Guarded files (player.rs, keymap.rs, una-abi, xhci/mod.rs, quartzite, bandy, video/text.rs): none in 48f9cd707..2784ecb04.

## Not read

- table_at.rs, frags.rs, moof_at.rs, heif.rs, wav.rs, vtt.rs, fragment.rs, chapters.rs, runs.rs, survey.rs: not in the delta.
- type_core and pixel_core on the kernel's road; the rest of audio_core's sniffing. Not in the delta.
- The codecs, `audio_core::Decoder`'s own seek, ahead.rs past line 430, the editor beyond the lines named, face/ and export.rs, selftest.rs.
- LEDGER row SR10603 past its first part. Of exec-codecsize only its table, its list of files and the conflicts.
- No figure was measured. No merge was made.
