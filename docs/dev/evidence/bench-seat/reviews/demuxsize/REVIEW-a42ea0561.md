# REVIEW: exec-demuxsize, 3c537aa2e..a42ea0561 (kernel question: 812e2d164..a42ea0561)

By reading only. Nothing was built or run; the builder's figures were not repeated. All code was read by sha. Line numbers are at
a42ea0561. `demux_core` = unaos/libs/media/demux_core/src, `container.rs` = unaos/libs/media/audio_core/src/container.rs,
`main.rs`, `reader.rs`, `ahead.rs`, `media.rs`, `poster.rs` = unaos/crates/user-stria/src.

## Verdict

**Yes. a42ea0561 may replace 812e2d164 as the tip to merge into the tree that boots on real hardware, and to push.**

- The kernel road at a42ea0561 is as sound as at 812e2d164: the kernel runs no changed line.
- D21 is closed. I found no loop without an end in the changed files.
- Open, all in ring 3: D30 to D37. D30, D31 and D32 should be the next work. They concern damaged or unusual files; none can stop a boot.
- The LEDGER row SR10603 says "Damage no longer ends a film without a word". D30 is a case where it still does. Correct the row or cure D30.

## 1. The kernel road

Calls into demux_core from unaos/crates/kernel (`git grep`), all in fs/filetype.rs: `mime::mime_of` (:81, :97), `mime::iso_box_header` (:468),
`mime::iso_mime` (:488), `probe` (:534). Beside them `audio_core::mime_of` (:84, :101) and `audio_core::route` (:535), which calls `probe`.
attrfacts.rs, video/quarry and the thumbnails name no demux_core function; they come through filetype.rs.

| Changed file | What the kernel's set runs of it | Changed line run |
|---|---|---|
| lib.rs | `probe` | none, text identical |
| mp4.rs | `each`, `first`, `box_at`, `box_head` | none, text identical |
| mkv.rs | `read_id`, `read_vint` | none, text identical |
| at.rs, frags.rs, moof_at.rs, table_at.rs, walk.rs | nothing | none |

- I cut each of these seven functions out of both shas and compared them byte for byte: the same. mime.rs, read.rs and audio_core/src/lib.rs are not in the diff.
- No file under unaos/crates/kernel is in the diff.
- So no changed line adds a panic, a loop, an allocation or work there.

## 2. D21 and the loops

**D21 closed.** `Back` (container.rs:832-851), used at :965 and :1006.
- `from()` errors unless the new start is strictly below the last. Both callers take a start only through it, and neither retries an error.
- Length 0: 8 turns. Length u64::MAX: 72. The length is read once, before the loop, so a source whose length changes cannot move the bound.
- Saturation at `i64::MIN` gives an equal start, which is refused.
- `LOST` is returned as an error at the open (:885), not replaced by the declared length.
- Left: a turn may read the sound up to its end, so a large made file can cost turns times its length. It ends.

Loops read against adversarial input:

| Loop | Ends because |
|---|---|
| mkv.rs:1362 `probe_find` | `lo` only moves forward; between two moves `hi` only moves back; `hi = wall` (:1364) needs `lo` to have passed `hi`; at most 128 bisecting turns |
| mkv.rs:1421 its last walk | the next place is the Cluster's end, past its start, below `lo` |
| mkv.rs:1197, :1208 `scan` | n >= 4, so the window moves at least one byte; `since` is past the candidate |
| mkv.rs:1260 `step` | an element's end is past its head |
| mkv.rs:1310 `visits_before` | the step doubles; stops at the first Cluster |
| lib.rs:1508 the walk back | each turn takes a Cluster strictly earlier in the file |
| frags.rs `block`, moof_at.rs `rows`, `trun` | box ends of at least 8 bytes; n >= 1 row |
| container.rs:910 `meet`, at.rs:413 `try_next_of` | a sample taken, or a Cluster forward, or the end |
| reader.rs:104 `FileAt::read_at`, :148 `fill` | the holder's read has an end; no bytes is a fault |

Not in sites.txt, both end: `Demuxer::cued` (lib.rs:1436, the whole Cue list on every seek) and the loop over blocks in `Frags::key_at`
(frags.rs; sites.txt calls `key_at` a bisection, but this one is linear and may read a block a turn).

## 3. D22 to D29

| | State | Where, and what is left |
|---|---|---|
| D22 | closed | mkv.rs:1372-1388 bisects unknown sizes. 16,384 remembered (lib.rs:1339); the first, the last and the window stay, indices are moved right |
| D23 | closed | mkv.rs:742, :766 |
| D24 | closed | mkv.rs:1193: no limit by Cluster |
| D25 | **part** | sized Clusters: yes (mkv.rs:1479). D30 and D31 are left |
| D26 | **part** | lib.rs:1819. D32 |
| D27 | closed with Cues | without Cues a heuristic (mkv.rs:1335, :1419). When it is wrong it lands early, never late |
| D28 | closed | lib.rs:1392 reads the Cluster it found; :1372 drops what lay inside a read one |
| D29 | closed | all six items; a sound without key flags is slow, queued |

The bisection:
- Equal times: it goes to the last Cluster with that time. A target below the first time loads the first Cluster.
- Times that go back: the search stops there and answers an earlier Cluster. Right, or early, and it ends.
- A false Cluster in a payload must pass (mkv.rs:1106-1174): the ID; a size inside the Segment; a Timestamp of 1 to 8 bytes before any Block; a first Block that
  names a declared track; and for a stated size a Segment-level element right after it. A candidate of unknown size skips the last test. That takes a made
  file, or a film stored inside a film.

## 4. Findings

### D30. Damage inside a Cluster can still end the film without a word, and close the rest of it. Severity: medium
- Where: mkv.rs:446-491 (`parse_cluster`). A child element of unknown size gets its parent's end and is passed over. It is not treated as damage.
- The bytes `FF FF` read as such an element, so a sector filled with 0xFF is enough when an element should begin in it.
- Input A: a browser's WebM (Clusters of unknown size), one hour, 0xFF bytes over an element's head at 10:00. The parent's end is the Segment's end.
  - `load_cluster` answers "this Cluster ends at the end of the file". The film ends at 10:00 as if finished. `damage()` stays false.
  - lib.rs:1372 then drops every later Cluster it knew, and the damaged one's end is now the file's end. `probe_find` stops at mkv.rs:1368, so every later
    seek past 10:00 lands at 10:00 again, until the film is opened anew.
- Input B: a sized Cluster: the rest of that one Cluster is lost, nothing is said.
- Input C: the same with `A3 FF`: one Block of the rest of the film. The read asks that much memory and the person reads "there is not enough free memory to go on", which is false.
- Input D, no damage: two browser recordings put end to end with `cat`. The second one's Segment has no size and is passed over. The film ends without a word.
- Cure: in `parse_cluster` an unknown-size child is `Invalid`, and an EBML header or a Segment ends an unknown-size Cluster. Then the D25 road does the rest.
- The damage test (by_cluster.rs) writes zeros and one oversized Block, never 0xFF.

### D31. After a skipped part the sound runs ahead of the pictures. Severity: medium
- Where: container.rs:979 (`packet`) hands on the next packet whatever its time. main.rs:829 makes the clock from the frames played. Pictures go by their own times.
- Input: a film with Opus sound and 5 s Clusters, one Cluster damaged at 1:00:00. The sound of 1:00:05 plays at 1:00:00. The picture stands 5 s. From there the sound is 5 s
  early until the person seeks. Several damaged Clusters add up.
- A seek puts it right, since places are then taken from the times.
- New in effect: before this round such a film ended there.
- Cure: in `packet`, when a packet's time is past the expected place by more than the rounding, give silence for the gap. Test it with a missing Cluster.

### D32. A late, short sound is called damaged. Severity: medium to low
- Where: lib.rs:1819-1828 gives `None`, container.rs:870 makes it `Invalid("matroska: no audio packets")`, `why` makes that `Damaged`.
- What is missed: a sound that is not in the first 64 Clusters, nor in the last one, nor in the one Cluster asked at each sixteenth of the film.
- Input: a 3 h film with 5 s Clusters and one sound clip from 30:00 to 38:00. The places asked are 11:15 apart (22:30, 33:45), so this one is found; a clip from 35:00 to 44:00 is not.
- The film plays silent and the bar says "The sound is damaged, so it cannot be played." That is false. A track that is declared and empty, in a whole file, is told the same.
- Acceptable as a limit once the sentence is true. Say "Stria found no sound in this film." and keep `Damaged` for damage. The Cues, or one more look when the film is played, could find the rest.

### D33. A sound much shorter than its film makes the open read the rest of the film. Severity: medium to low (good file)
- Where: container.rs:964 (`length`): the seek to the end walks back to the sound's last packet (lib.rs:1508) and scans every byte on the way
  (`visits_before`). `meet` then goes forward to the end again.
- Input: a 4.5 GB, 3 h film whose sound track stops at 0:10. By reading, about 4 GB scanned, and the Blocks' heads again, at the open, on the program's thread.
- It ends and is linear. It was so at 3c537aa2e. The eight ways of mkv_long.rs all have a full-length sound.
- Cure: take the declared length when the walk back is long, and find the end when it is played.

### D34. "The film stopped" can be false or go stale. Severity: low
- ahead.rs:222: a seek that fails says it. A second seek may play on, but the words stay in the bar for good (main.rs:1568).
- ahead.rs:138: it is about the pictures. When one picture's packet is refused memory, the sound goes on under "The film stopped".
- media.rs:717 gives `say_sound` in the middle of a sound: "The sound is damaged, so it cannot be played" after an hour of it. Use "The sound stopped: ...".
- container.rs:983 and :990 make every fault `Io`, so a lack of memory there is told as "The sound could not be read."

### D35. "Too large" is said of small files. Severity: low
- lib.rs `Error::why`: a count over a cap (`count of samples without bytes`, `more than 512 tracks`, `a sample table larger than 1 GiB`) is `TooLarge`.
- Input: a file of 300 bytes with a `trun` of 70 million empty samples: "This file is too large for Stria to open."

### D36. One sentence for damage, however much is skipped. Severity: low
- A made file with every Cluster damaged but the last plays its last seconds and says "Part of this file is damaged. That part is skipped." once.
- It is said, so not silent. Better: count the skipped time and, past a tenth of the film, say "Much of this file is damaged. Those parts are skipped."
- Bytes behind the last Cluster that are neither zero nor an element (mkv.rs:1252) also set it, though nothing of the film is missing.

### D37. Raw program words still reach the person. Severity: low
- main.rs:650, :718, poster.rs:178: `Sound::new`'s "audio: no rate or no channels". main.rs:726: "no sound decoder for ... in Matroska".
- edl/play.rs:284, :289: `edl: {:?}`, `schedule: {:?}`. exec-codecsize already replaces these in its table.

## 5. The sentences

| Sentence | Shown by | True there |
|---|---|---|
| The file could not be read. | main.rs:642, :648; `say` on `Read` | yes |
| This file needs N MiB of memory to open; M MiB is free. | main.rs:637, :665 | yes, see below |
| There is not enough free memory ... Close something and try again. | `say`, main.rs:646, :691 | the first half yes; the advice **not always**: a picture size the file states may need more than Stria can ever have |
| This file is too large for Stria to open. | `say` on `TooLarge` | **not always**, D35 |
| The file is damaged, so it cannot be played. | `say` on `Damaged` | yes; a half-copied file could still play in part (queued) |
| Stria cannot play this kind of file. | `say` on `Kind` | yes |
| There is no picture and no sound in this file. | main.rs:731 | yes |
| Part of this file is damaged. That part is skipped. | main.rs:950 | yes, but for two recordings joined at Segment level (mkv.rs:1279) and D36 |
| The film stopped: ... (four) | ahead.rs:138, :222 | **not always**, D34, D30 C |
| The five sound sentences | main.rs:722, media.rs:717, poster.rs:179 | "damaged" **not always**, D32, D34 |
| Not a format Stria plays. | main.rs:647, poster.rs:169 | **not always**: also a damaged WAV or FLAC; in poster.rs also a read fault or no memory |

**N MiB.** For MP4 without a listed sound and for Matroska, N is three readers' windows and lists. File-stated counts alone do not drive it: `cost_is_ours` is false when a stated count is in it.
One part follows the file: the Cue list. Cues of up to 64 MiB can make it hundreds of MiB, and Stria would then really hold that. Past 1 GiB the plain sentence is shown,
so a hostile file does not show "needs 4096 MiB"; at exactly 1 GiB it shows 1024. The figures help nobody choose what to do. Keep them on the wire.

**The older texts.** "Not a format Stria plays." should be "This file is damaged, or of a kind Stria cannot play."
"Could not read it (code N)." should be "This file could not be read.", the code on the wire. "Over the N MiB file cap." should be "This file is too large for Stria."

### Overlap with exec-codecsize (4abe92306, budget.rs `words`)

Its rule is right: every sentence in one table. At the merge, move this branch's sentences there and let `say`, `say_stop` and `say_sound` pick from it.

| Case | This branch | exec-codecsize | Use |
|---|---|---|---|
| No memory for a file | This file needs N MiB ...; There is not enough free memory ... | OPEN_ROOM: This file needs more memory than Stria has. | **OPEN_ROOM**: true whether the machine or the program is the limit |
| No memory for an edit | There is not enough free memory to open this edit ... | EDIT_ROOM: This edit needs more memory than Stria has. | **EDIT_ROOM** |
| Not readable | The file could not be read. | OPEN_READ: This file could not be read. | **OPEN_READ** |
| Too large | This file is too large for Stria to open. | OPEN_LONG: This file is too large for Stria. | **OPEN_LONG**; for counts (D35) "This file has more parts than Stria can open." |
| Damaged | The file is damaged, so it cannot be played. | OPEN_KIND: This file is damaged, or of a kind Stria cannot play. | **This branch's**, as "This file is damaged, so it cannot be played." The cause is known |
| Another kind | Stria cannot play this kind of file. | OPEN_KIND | **This branch's** |
| A bare file nobody knows | Not a format Stria plays. | OPEN_KIND | **OPEN_KIND**: the cause is not known there |
| Nothing in it | There is no picture and no sound in this file. | OPEN_NOTHING: Stria found nothing in this file that it can play. | **OPEN_NOTHING**: true in more cases |
| Empty | The file is empty. | OPEN_EMPTY: This file is empty. | **OPEN_EMPTY** |
| Picture size over the limit | WxH is larger than N a side: not played. | OPEN_LARGE: The pictures of this film are too large for Stria. | **OPEN_LARGE** |
| No decoder for the pictures | No decoder for X: a test picture is shown. | FILM_NONE | **FILM_NONE** |
| The sound does not play | five by cause; no sound decoder for X ... | FILM_MUTE: Stria cannot play the sound of this film. | **FILM_MUTE** for another kind; **this branch's** for damaged, not read, no memory |
| Parts of an edit damaged | Parts of this edit are damaged and could not be shown or heard. | EDIT_DAMAGED: Some parts of this edit are damaged and were not shown or heard. | **EDIT_DAMAGED**; `passed_over` must feed its count |
| Damage passed over; the film stopped | this branch only | none | keep, with D34 |

## 6. Tests, panics, guarded files

- D21's file is a test: `a_sound_whose_times_cannot_be_searched_is_refused_in_bounded_steps` counts reads, cuts off at 5,000 and asserts under 1,000.
- The changed sounds are a test, not a one-off: `changed_sounds_end_in_bounded_steps`, 3,000 files of a fixed seed, asserts under 60,000 reads. The 301 is printed, not asserted.
- Bytes read are asserted for eight ways to write the film, unknown sizes and 20 MiB Clusters included.
- Missing: 0xFF damage (D30), sound against picture after a skipped Cluster (D31), a short sound (D33), the sentence for a late one (D32).
- The search of the diff 812e2d164..a42ea0561 for `unwrap()`, `expect(`, `panic!`, `unreachable!`, `todo!`, `assert` and `unsafe` in shipped code finds none added.
- Slices, `drain` ranges and `clamp` in the new code are held by a check before them, by reading.
- Guarded files (player.rs, keymap.rs, una-abi, xhci/mod.rs, quartzite, bandy, video/text.rs): none in 48f9cd707..a42ea0561.

## Not read

- table_at.rs, mp4.rs and at.rs beyond their deltas and the functions named; heif.rs, wav.rs, vtt.rs, fragment.rs, chapters.rs, runs.rs, survey.rs.
- type_core, pixel_core and the rest of audio_core's sniffing on the kernel road (not in the delta).
- The codecs, `audio_core::Decoder` above `Source`, ahead.rs past line 260, the editor beyond the lines named, selftest.rs.
- Of exec-codecsize only the sentence table and its uses. No merge was tried.
- The tests of pcm_long.rs, by_fragment.rs and demuxsize.rs. No figure was measured.
