# Review of the cures, exec-hevchold bd3c65958..51abb8143 (12 commits, 26 files)

All READ, by SHA. Nothing was built, run or tested; every failure below is derived from the code and none was reproduced.
What H.264 and H.265 say, and what x264 and other writers do, is from memory. Line numbers are at 51abb8143.
Paths: `h4/` = unaos/libs/media/h264_core/src, `ht/` = its tests, `h5/` = unaos/libs/media/hevc_core/src, `us/` = unaos/crates/user-stria/src, `gp/` = libs/gneiss_pal/src/dsp/video, `st/` = handlers/stria/src, `tc/` = unaos/libs/media/timeline_core/src, `dx/` = unaos/libs/media/demux_core/src.

## Verdict

**To be merged with the decoders and named to the other team: yes, with cures.** No HIGH, three MEDIUM, nine LOW.
- Both HIGH findings of the first report are closed.
- A1 (a black-based picture shown as good) breaks the decided rule and came with the cure of M4. It is one line and should go in before the merge.
- A2 and A3 may follow the merge if they are written down. The other team should be told of A3, for it is in the HEVC decoder too.

## 1. The twelve points

| Point | Judgement | The lines that decide it |
|---|---|---|
| H1 header walk | CLOSED | `is_whole` compares two numbers (h4/decoder.rs:830-832). The count rises in `begin_mb` (h4/mb.rs:271), behind `undecoded` (decoder.rs:843), so once a macroblock |
| H2 STRIA.ELF count and hold | CLOSED | us/avc.rs:92-97, :118-127; us/edl/source.rs:592-644; us/ahead.rs:225-227 |
| M1 full buffer | CLOSED | h4/dpb.rs:503-505, and the loop at :506-517 |
| M2 refresh too early | CLOSED | h4/decoder.rs:672 asks `nal_ref_idc != 0` and the distance |
| M3 number after MMCO 5 | CLOSED | h4/decoder.rs:708 |
| M4 seek to a refresh point | CURE MADE A NEW FAULT | the entry works (:555, :565-568, :674-680), but A1 and A2 come with it |
| M5 inferred frames in B lists | CLOSED | h4/dpb.rs:255-258 |
| N1 marked entry without a picture | CLOSED IN PART | h4/decoder.rs:324-340 and h5/decoder.rs:485-501 do what was asked. Without a mark nothing tells (in the ledger), and A3 is new |
| N2 reserved types | CLOSED | h5/decoder.rs:612; h4/decoder.rs:406 |
| N3 empty sample in a group | CLOSED IN PART | by choice: still neither counted nor marked, now written in SR10876; new is that the film's end is kept (st/nle/mod.rs:576-580) |
| Torn RASL counted | CLOSED | h5/decoder.rs:312-314, :450-453, :718-720 |
| 16 held at the bound | CLOSED | st/nle/mod.rs:598-602, :531-543, :572-574 |

**H1, work near it.** The check is not charged, but it now costs the same whatever the picture's size.
- What else an unreadable header does is small: `lose`, `forget` and `flush` walk 17 pictures at most (decoder.rs:216-230).
- A picture that began is charged at its end even when torn (:658). A slice is charged (:747), a frame of a gap too (:631).
- I found no other place near it where a few bytes buy a walk over a picture. HEVC's `is_whole` walks (h5/decoder.rs:95), but only when a picture is taken away or a chunk ends (:414, :939), so once a picture.

**H2, road by road.**

| Road | Does the count reach the caller | First picture lost | Last picture lost |
|---|---|---|---|
| STRIA.ELF, a film played | yes: `errs` and `lost` (us/ahead.rs:225, :252) | the next good one is the first drawn | the last good one stays on the window |
| STRIA.ELF, an edit played | yes, in words at its end | grey of the track's size (us/edl/source.rs, `hold`) | held to the reel's end: `waiting(end)` gives every owed time |
| STRIA.ELF, export | yes: "N pictures ... were left out" (us/budget/words.rs:179-186; us/export.rs:188) | as above | as above |
| STRIA.ELF, small pictures | counted aside by design (source.rs:386) | as above | as above |
| STRIA.ELF, Quick Look poster | no; it shows a good picture or none | see L5 | does not arise |
| Host preview, render, export, still | yes: st/decode_swap.rs:103-115, st/nle/mod.rs:550-552 | black of the stream's size (:560-564) | held (`drain`, :542) |
| Host thumbnails | yes: handlers/matrix/src/thumbs.rs:213-215 | goes on at the next keyframe | does not arise |

- STRIA.ELF's preview does not mark a held picture. The ledger says so.
- Its export counts packets and not exported frames, and says "left out" where the picture before was in fact repeated. Pictures lost on the way from the keyframe to the clip's start are counted too.

## 2. Findings

### HIGH

None.

### MEDIUM

**A1. Behind a completed refresh, a picture made from the blank frame of an allowed gap is shown as good.** h4/decoder.rs:569-574, :591, :671-683; h4/inter.rs:110-116.
- Once `mend.from` is set, `over` stays on for every later picture, until an IDR, a torn reference picture or a gap the stream forbids. An ALLOWED gap does not end it.
- `ref_pic` now accepts an inferred frame when `over` is on. Before this range it refused one there.
- So: refresh done, some samples missing, the next P's reference 0 is the inferred frame. The block takes luma 0, `took` is set, and nobody asks it, since `from` is there. The picture is called good and not counted, and so are those behind it.
- Who meets it: a film with gaps allowed AND intra refresh (video calls and webcams with temporal layers), damaged after its first refresh. Uncommon, but the person sees black smears with no word.
- Cure: end the mend on every gap once `from` is set (`if !sps.gaps_allowed || mend.from.is_some() { mend = None }`), or let `over` take an inferred frame only if it is `missing`.

**A2. A clip that starts inside a refresh shows a picture from its future, and nothing says so.** h4/decoder.rs:555, :677-680, :685; tc/render/video.rs:446.
- An entry at a refresh point gives nothing until the named picture, silently. The first report asked for "passed over and not lost", so the core does what was asked.
- The editor goes to the keyframe before the clip's start. If that is a refresh point and the start lies before the named picture, `show` has no last picture and answers the first one that comes: the named one, repeated from the clip's start.
- `lost_pictures` stays 0, so preview, render, export and still say nothing, on both programs. Before this range these were counted.
- Who meets it: a healthy x264 film with intra refresh in an edit; up to a whole refresh of frames at a clip's head. By memory x264's MP4 marks those points as sync samples.
- The same silence has no bound: `count` may be as large as 65,535 (:554), `lost_run` does not rise, and a hostile film shows nothing with a count of 0.
- Cure: let the core say how many it passed over at an entry, and have the editor either count them where the time is inside the clip or start one refresh point earlier. Past `LOST_RUN` silent ones, count them.

**A3. In a file that marks every sample, an empty sample right behind an I picture costs its group.** h4/decoder.rs:329-336; h5/decoder.rs:490-497; dx/mp4.rs:1017, :1094-1105, :1220.
- `trusted` is taken from the last marked picture alone. Behind an I picture it is true, so an empty marked sample is a lost entry picture: counted, and all references go.
- With one IDR in the film, all that follows is lost, and past 600 the film ends. In an all-intra film each such sample is one false loss.
- `a_mark_alone_is_no_loss` steps around exactly this place (`tag % 10 > 1`, in both crates).
- Who meets it: a file without `stss`, or fragments whose default flags say "sync", that has empty samples for dropped frames (screen and camera recordings). Healthy, but rare.
- Cure: trust the marks only after an UNMARKED sample with a slice was seen since the last marked one, or have the demuxer say that a track marks everything.

### LOW

**L1. A missing entry picture may be counted once too often.** h4/decoder.rs:287-291, :333-336; h5/decoder.rs:448-457, :494-497. After marked parameter sets alone, `owed` stays set when the next sample is cut short or garbage. That one is counted, and the next P counts the missing one again. Cure: clear `owed` in both places.

**L2. STRIA.ELF tells one loss where the core counts two.** us/avc.rs:92-96. When `missing` is added, the core's count rises by 2; `take_loss` gives one and one time is owed. The host marks one frame as well (st/decode_swap.rs:115). Cure: pass the difference on.

**L3. A slice whose damaged header reads as another kind is silent.** h4/decoder.rs:406; h5/decoder.rs:612. Types 6 and up (H.264) or 32 and up (HEVC) are now no loss. A reference picture is caught by what needs it, a non-reference one is not. The ledger has it for HEVC (SR10967); H.264 with gaps allowed is the weaker case.

**L4. Past the bound the two programs differ.** The host ends the film at the 601st loss. STRIA.ELF's edit goes on to the reel's end with the held picture and a count (us/edl/source.rs, the `Err(e)` arm with `owe`). It does not hang. Say which is meant.

**L5. STRIA.ELF's poster does not skip to the next keyframe behind a loss.** us/poster.rs:268-287 has no `lost()`, which the shared rule asks (thumb_core/src/poster.rs:36, :52). A film whose first picture is torn uses up its 8 samples and gets no poster. Cure: answer `lost()` from `take_loss`.

**L6. The self-test's reference leg does not name its packets.** us/selftest.rs:406 calls `decode_pic` without `packet(..)`, so an empty H.264 packet still reads as the end there. Self-test only.

**L7. A marked parameter-set sample followed by a gradual refresh loses that picture (HEVC).** h5/decoder.rs:714-716 accepts only an IRAP; H.264 accepts a recovery point too (h4/decoder.rs:521). Needs an unusual writer. Cure: accept a picture behind a recovery point SEI.

**L8. A test's comment says the opposite of its numbers.** ht/sizes_h264.rs, `a_frame_number_under_another_count_is_answered`: "the two before it are shown" stands over an assertion of 1 frame shown and 2 lost.

**L9. The random damage still goes through `decode_nal` alone.** ht/mutated.rs calls neither `decode_sample`, `decode_annexb` nor `set_key`, so the new states (`Key`, `Mend` at an entry) get no random damage.

## 3. The container's mark (question 2)

- **What a mark can do.** It has an effect only on an access unit WITHOUT a slice (h4/decoder.rs:328-337). One with a slice only sets `trusted`. So marking every packet does not drop references at each packet.
- **Healthy films with open-GOP, I or recovery-point pictures marked as sync:** no picture is lost by the mark. An I picture or a recovery point counts as an entry one (:521); any other marked picture only makes the marks untrusted.
- **Marking all, hostile:** empty marked samples drop the references: held pictures and a true count, nothing wrong shown. The writer of the file could have had that anyway.
- **Marking none:** N1 is as it was. The old picture answers and is shown as good, count 0. The tests pin this and the ledger says it.
- **Which marks are read.** All of them, into one `keyframe` flag, and all are treated alike from there on:
  - `stss`, and none at all means every sample is marked (dx/mp4.rs:1017, :1094-1105);
  - the fragment's sample, first-sample and default flags, by the non-sync bit (dx/mp4.rs:1200-1220, dx/moof_at.rs:166);
  - Matroska's SimpleBlock bit, or a BlockGroup without a ReferenceBlock (dx/mkv.rs:495, :557); of a laced block the first frame only (:645).
  - I saw no reading of `stps` or of the sample groups `rap ` and `roll`. Such pictures are unmarked, which costs nothing here.
- The host's reseed feeds parameter sets as a marked packet and then resets, which clears `owed` (st/decode_swap.rs:210-214; h4/decoder.rs:187). Fine.

## 4. The state changes and films that were bit-exact (question 3)

- **M3** acts only behind an MMCO 5. I see no way for it to make a right film wrong.
- **M5** acts only with order count type 0 and an inferred frame in the buffer. A healthy film of that kind with B pictures changes, as it should.
- **M1** changes the output order of healthy films too: a non-reference picture is asked again after each one moved out. As far as I remember, that is C.4.5.2 and what the reference decoder does. It changes order, not samples.
- Not exercised by the vectors, or not known to me to be:
  - fields and MBAFF: refused by name (h4/ps.rs:658-663), so nothing changes;
  - MMCO 5 together with "current to long-term" in one picture, and long-term references made after an MMCO 5;
  - `max_long_term_frame_idx`: it is set and used for freeing, but an index above it is not refused (h4/dpb.rs:446-455). As before;
  - MMCO 5 inside a refresh (h4/decoder.rs:710-713), and right behind an open-GOP entry (:709);
  - MMCO 5 followed by a gap; MMCO 5 with order count types 1 and 2 and B pictures.

## 5. Safety of the new lines (question 4)

| Place | Reading |
|---|---|
| `ref_pic` with `over` | `get`, then `first()`, then an error. No index (h4/inter.rs:108-118) |
| Inferred frame as reference | goes through `source()`, whose planes and motion are filled; the motion index is asked first (:152-157) |
| Temporal direct, reference not found | index 0, asked again by `ref_pic` (:217-225) |
| `frame_num + max - 2`, `since`, `max - gone` | `max` is at least 16; wrapping subtraction, then modulo (h4/decoder.rs:567, :669, :711) |
| Parameter sets changing inside a refresh | answered by 29af31354 |
| Order `i64::MIN` in the sort | only compared, never negated (h4/dpb.rs:258-263) |
| Division | none new; distance 0 gives `None` (h4/inter.rs:470) |
| Allocation | one blank picture at an entry, asked of the budget (h4/decoder.rs:598-602) |
| `owed` in avc.rs | 17 at most where the caller asks `waiting` after each packet, as `Film::pull` does |
| Loops | `place`, `waiting`, `drain` and the tail each shrink something at every turn |

I found no out-of-bounds read, unset memory, division by zero or unbounded loop in the new lines.

## 6. Tests (question 5)

By reading, red without the cure:

| Cure | Test |
|---|---|
| H1 | `an_unreadable_slice_costs_its_own_bytes` (a clock of 10 s) |
| M1, M2, M3 | `a_lost_picture_takes_no_place_in_a_full_buffer`, `the_picture_a_recovery_point_names_is_a_reference`, `a_picture_that_forgets_the_others_has_number_0` |
| M4, M5, old L3 | `a_film_may_be_entered_where_a_refresh_begins`, `a_frame_of_a_gap_is_in_no_list_of_a_b_slice`, `a_gap_lets_what_waits_out_first` |
| H2 | stria_avc.rs (avc.rs itself) and stria_ahead.rs `a_lost_picture_is_counted` |
| N1, N2, RASL | `a_marked_sample_without_a_picture_lets_go_of_the_old_ones` (both crates), `a_sample_that_is_rightly_no_picture_costs_nothing`, `a_torn_picture_that_was_not_to_be_shown_is_not_counted` |
| N3, 16 held | `a_sample_with_no_picture_shifts_nothing`; `a_film_torn_all_through_ends` now asks for exactly 600 |

No test that I found:
- us/edl/source.rs and us/media.rs: the count in `Damaged`, the grey first picture, the tail at `told_to`, the export's words. The test in stria_avc.rs has its own copy of the loop.
- The first report's L1 (`recovery` outliving its picture), L2 (`entry` over an MMCO 5) and L5 (two losses in one chunk). Commit 7d661f810 says the tests of all points are there.
- `Mend` moved over an MMCO 5; an allowed gap behind a refresh (A1); a clip starting inside a refresh (A2); an empty sample right behind an I picture in an all-marked file (A3).

**The two weaker size tests** are now as tight as before, and tighter. `a_small_picture_is_answered` asserts that the headers were read, that the picture's memory is held and the exact error. `a_frame_number_under_another_count_is_answered` asserts the exact error and both counts.

## 7. The empty packet in STRIA.ELF (question 6)

- The end is told apart by `packet(..)`: called for every packet of the file, not for the end (us/ahead.rs:206-208; us/edl/source.rs:629; us/poster.rs:277). `feed` takes the flag, so it does not leak into the next call (us/avc.rs:71).
- **Waiting for ever: no.** An empty packet still moves the reader on. `Pictures` ends when no packet comes and nothing is ready (ahead.rs:214-216). A run of empty packets is as long as the file's table and no longer.
- **Running past the end: no.** `drained` is set once, before the last flush, and the reader is not asked again (source.rs, `pull`). The tail gives one more picture at `told_to`, sets `shown_to`, and the next call answers the end.
- If every sample is empty there is no picture to hold, and the run ends as too short: an error, not a hang.
- While the stand-in plays, the flag may stay set, but the end does not reach `feed` there (us/media.rs:579, :629), and `reset` clears it.
- I agree with the builder that this is read and type-checked only.

## 8. Guarded files (question 7)

Not touched. None of the 26 paths contains player.rs, keymap.rs, una-abi, drivers/xhci/mod.rs, quartzite, bandy or video/text.rs.

## 9. Where the builder and the first report differ on the standard (question 8)

All of this rests on memory of ITU-T H.264 and H.265, not on the text.

- **M5: the builder is right, and the first report's cure was too wide.** 8.2.5.2 makes inferred frames where gaps are ALLOWED, and only those are left out of the initial B lists with order count type 0. Where gaps are forbidden a missing number is a loss, for which the standard has no list rule. A real picture was there, and leaving it out would shift every index behind it. Keeping it as "the earliest" is a guess of the decoder's own, and a safe one: all that was held is marked lost at that moment, so a wrong place mostly ends in a loss.
- **M2:** both say that the recovery point names a reference picture by frame_num. I remember D.2.8 so too. `>=` instead of `==` is right where the named number is skipped.
- **M3:** both agree. After MMCO 5 the picture counts as having frame_num 0 (7.4.3). MR2_TANDBERG_E coming right speaks for it.
- **M4:** the standard promises right pictures from the recovery point on and says nothing of what to show before. Silence there is a choice of this project and not a rule (A2).
- **N2:** H.265 has decoders ignore reserved types. Keeping 22 to 31 and 10 to 15 as losses is stricter than the text, on purpose and written down.

## 10. Only READ, and not read

- Read: the whole diff but for some of the ledger's text; h4/decoder.rs, h4/inter.rs and the lists, marking and output of h4/dpb.rs; the changed parts of h5/decoder.rs with their surroundings; avc.rs whole, the changed parts of ahead.rs, media.rs and edl/source.rs; `Vid`; `DecodeSwap::decode` and `reseed`; the poster rule; where the demuxers set `keyframe`; the new tests.
- Not read: the text of either Recommendation; h5/dpb.rs; the conformance vectors or any log of them. "29 bit-exact" is the builder's word.

## 11. Open points

1. A2: may a film be passed over in silence inside an edit, or only when it is played from its start? That is a decision, not a repair.
2. A3 leans on how common empty samples in all-marked files are. I know of the shape and have no such file at hand.
3. Still open from the first report, as the builder says: L4 (interlaced or SP by damage reads as not supported), L6 (a command on an absent picture leaves the long-term place), L7 (`broken_link_flag`).
4. A sample that is not in the file at all, where that sample was an IDR: still unseen in both codecs. In the ledger.
