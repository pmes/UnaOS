# Review of exec-hevchold 09d6a1c1e (delta 57fb854b3..09d6a1c1e, 8 commits, SR10878, SR10879, SR10960-SR10966)

All READ, by SHA. Nothing was built, run or tested; every failure below is derived from the code, none was reproduced.
What the HEVC Recommendation, ISO/IEC 14496-12 and 14496-15 say is from memory. Line numbers are at 09d6a1c1e.
Paths: `hv/` = unaos/libs/media/hevc_core/src, `ht/` = unaos/libs/media/hevc_core/tests, `gp/` = libs/gneiss_pal/src/dsp/video, `st/` = handlers/stria/src, `tc/` = unaos/libs/media/timeline_core/src.

## Verdict

**Merge into the tree that holds 6d0a670f3: yes, with cures.** No HIGH, three MEDIUM (M1-M3), nine LOW (L1-L9).
P1, P2, P3, P11 and P13 of the last review are cured for the cases they named. P4 and P5 are cured in part (M3).
M1 should be cured before the merge: it turns files that played whole into films with false losses. M2 is two lines and may go with it. M3 may follow.

## HIGH

None.

## MEDIUM

**M1. A sample that rightly holds no picture is counted lost, and takes every held reference with it.** hv/decoder.rs:420-425 -> `lose(None)` -> `cut`, :282-283; gp/hevc.rs:62-66 (the early return for an empty packet is gone).
- It applies to a sample of parameter sets, SEI, a delimiter, an end of sequence or filler alone, all units read without an error, and to a sample of size 0.
- The last review asked for parameter sets to be exempt. Here they are lost on purpose, and the test pins that (ht/lost_pictures.rs:230, :232).
- By 14496-15 a sample is an access unit, so such files break the rule; but writers that put the VPS, SPS and PPS in a sample of their own exist, and a sample of size 0 is a known way to say "the picture before stands on". How often this occurs with H.265 I cannot say.
- How a person meets it:
  - sets alone in front of every IDR: the pictures are right, but each group counts one loss. The export and the media line say "lost" of a whole film. If the first sample is such a one, the film begins with black at that time;
  - an empty or SEI-only sample inside a group: the picture stands still to the next IRAP. In a film with one IDR at its start it stands for 600 pictures and then the film ENDS with an error (hv/decoder.rs:270-272).
- At 57fb854b3 and 6d0a670f3 both played clean, unless a picture really was missing.
- Cure: where the sample had at least one unit, and each was read without an error as a known non-VCL type (32..=40), do not call `lose`. A picture that really went missing there is still caught: `apply_rps` now refuses every reference that is not held. Zeros, reserved types and unreadable units stay as they are.
- A sample of size 0 is the seats' to decide. I would treat it the same way: a damaged block does not change the size in the table.

**M2. An IRAP picture with inter slices is still decoded over made-up references and shown as good.** hv/dpb.rs:177, :187, :208; hv/slice.rs:218-223, :285.
- `makes = irap_no_rasl || self.conceal`. Nothing refuses a P or B slice, or a non-empty "Curr" set, in a CRA or BLA picture. (An IDR carries no set, and is refused at hv/dpb.rs:369-371 as having no reference.)
- So a CRA at the start, after a seek or after an end of sequence, or any BLA, whose slices are P and whose set names pictures, gets up to 16 generated ones. It is decoded over them and shown, `lost_pictures` stays 0, and what follows refers to it.
- After an end of sequence the pictures of the old scene are still in the buffer (`first_picture` is true, so hv/decoder.rs:708 does not clear them). `nearest_held` (hv/dpb.rs:426) then conceals from the OLD scene.
- By the Recommendation (7.4.7.1, 8.3.2; from memory) an IRAP picture of the base layer has I slices only, except P slices that refer to the picture itself in screen content coding, and names nothing in StCurrBefore, StCurrAfter or LtCurr. 8.3.3 makes up only the "Foll" ones.
- A person meets it with a hostile file, or where damage in the type byte turns 0 or 1 into 16 or 17. No safety matter: the budget is asked first (`ask_missing`).
- Cure: in `apply_rps`, `makes = self.conceal`; a missing "Curr" of an IRAP picture is then a loss like any other. Better also: in `parse_slice_header`, for an IRAP type refuse a non-I slice unless `curr_pic_ref_enabled_flag`, and a non-empty "Curr" set.

**M3. Two places still show a held picture without a word: the editor's preview, and the Player.**
- Preview: st/nle_face/ripplethree.rs:635-639, tracklockall.rs:367-368, gestures.rs:208, exportpresets.rs:200 all go through `preview` or `frame_in`, which drop the flag (undostatusjump.rs:331-333, :343-345). Whoever steps onto a lost picture sees the one before it, unmarked. P4's cure asked for a word on the message row. The ledger does not list this as open: SR10962 says "none of its own".
- The reel line does count, once the reel is selected, but does not say that THIS picture is a stand-in.
- Player: `summary_line` is read only when a film is opened (st/media_bus.rs:222, :306), when nothing is lost yet. So "n pictures lost" never reaches a person there. The ledger says so (PLAYER-LOST-LIVE); the title of c6b2277ee claims more than it does.
- Cure: the preview keeps `preview_told`'s flag and puts `FRAME_LOST` on the message row; a ledger row until then. The Player needs a field in bandy, which is guarded: the seats' decision.

## LOW

**L1. An unread picture of a type nobody's order count depends on costs the group.** hv/decoder.rs:282-283. `cut` is now set for every type. Pictures of types 0, 2, 4, 6, 7, 8, 9 never move prevTid0Pic (:705), so losing one unread cannot put the next order count a cycle off, and what needs it finds it missing. In a film with B pyramids many pictures are of these types. At 57fb854b3 only what needed them was lost. The ledger names the cost (HEVC-CUT-DEAR), not that this part of it is avoidable. Cure: `self.cut |= ty.is_none_or(|t| !matches!(t, 0 | 2 | 4 | 6..=9))`.

**L2. The black picture is outside every budget.** st/nle/mod.rs:433-441. Up to 2^26 samples, about 100 MB for each run, from an SPS of a few bytes and torn slices; under Adopt 268 MB of RGBA on top. It was 256 on a side before, so a bound was loosened. It is made once a run (`held` keeps it). A real picture of that size asks the one room first (gp/../room.rs:74); this one does not. Cure: ask that room, and stand nothing on a refusal.

**L3. The bound in `black` is not the decoder's.** st/nle/mod.rs:435-436 says "past what any of our decoders gives"; hevc_core's `MAX_PICTURE` is 142,606,336 (hv/limits.rs:45), more than twice 2^26. A torn start of a film between the two shows nothing, where a small black picture stood before. Cure: the same constant, or correct the comment.

**L4. `shown_size` may read the wrong parameter set.** hv/decoder.rs:907-908. Between calls no picture is under decoding, so it takes the stored SPS of the lowest id, not the active one. A stream with SPS 0 and 1 of two sizes that uses 1 gets black of the size of 0: P3 again for that stream. Cure: remember the id of the last SPS a slice named, and prefer it.

**L5. Losses that had no time on the screen are counted and stood for.** hv/decoder.rs:276, :284; st/decode_swap.rs:107-115.
- A torn picture with pic_output_flag 0 is counted and gets a held picture at its time.
- RASL pictures behind a first CRA are dropped in silence in a whole film; if anything was lost unread after that CRA, `skip_rasl` is false and they count as losses.
- Only the numbers are wrong. Cure: count `begun == Some((_, false))` apart; keep `skip_rasl` for types known not to be IRAP and for non-VCL samples.

**L6. An Annex B chunk without units forgets the slice before it.** hv/decoder.rs:360-384. `before` is taken from `sliced` and given back only inside the loop. Chunk with a slice, chunk of zeros, `end_access_unit`: a good picture is stored and a loss counted, with `cut`. The adapter gives one chunk a unit, so no caller meets it today. Cure: `self.sliced = before` when `units` is empty.

**L7. Pictures missing from the file in a whole cycle are not seen.** hv/dpb.rs:174-176, :197-199. P2's cure needs a loss the decoder saw. If the samples themselves are not in the file, and their number is a multiple of MaxPicOrderCntLsb (16 at the least), the next picture can match an old one and be shown over it. Nothing in the slice tells; the sample times could. Rare: a ledger line, no cure asked.

**L8. Tests that are missing or pin the wrong thing.**
- P11's cure (`skip_rasl` after a lost CRA, hv/decoder.rs:284) has no test: no film in ht/lost_pictures.rs loses a CRA. Taking the line out leaves all green, by reading.
- P13's cure (luma 0 on a full-range track, st/nle/mod.rs:440) has no test either; nor has `black` answering `None`.
- `a_sample_without_a_picture_is_a_lost_one` pins M1 for sets and SEI.
- No test has an IRAP picture with P slices (M2), two SPS ids (L4), or a change of size while a picture is held.

**L9. House rules.** The new tests write under `std::env::temp_dir()`, which is /tmp unless TMPDIR says otherwise (handlers/stria/tests/lost_pictures.rs, the export, still and media-line tests); LAWS.md section 3 forbids /tmp. tools/nle's new test uses CARGO_TARGET_TMPDIR, which is right.

## The questions

**1. P1, road by road.**

| Sample | Answer | Where |
|---|---|---|
| length 0; zeros; Annex B without units | lost, `cut` | hv/decoder.rs:420-425 |
| only sets, SEI, delimiter, filler | lost, `cut`: too much (M1) | the same |
| slice under a reserved type; slices of another layer only | lost | `slice_of` :888-893 |
| slice whose header fails | lost once, also with further slices behind it | :526-532 |
| one-byte unit, forbidden bit, temporal id 0 | lost at the end of the sample | :420-425 |
| garbage behind the last unit that breaks a length | the whole sample is lost before its first unit is read, though its picture may be whole; as at 57fb854b3 | :392-395 |
| garbage in Annex B behind a whole picture | the picture stays | :363-373 |

No road was found on which a picture goes missing without a loss, apart from L7. `pic_output_flag` 0 and a RASL picture skipped after a first CRA are not counted: the slice is seen, the answer is Ok (:526-532, :638-640). The parameter sets `reseed` feeds alone do count on the decoder, but `reset` clears `cut` and the run after them, and callers take differences (st/decode_swap.rs:209-214, :103-107): harmless.

**2. P2.**
- "What needs that picture" is StCurrBefore, StCurrAfter and LtCurr (hv/dpb.rs:180-210): right. A missing "Foll" costs nothing until a picture has it in "Curr". Other layers are dropped whole (hv/decoder.rs:548). The marking is applied before the refusal (:216-225), so an old picture does not stay marked.
- Propagation: a held stand-in lives only in the caller and never enters the buffer. A picture that lacks a reference is not stored. The one road left to a made-up reference is M2.
- Buffer: a lost picture is never stored, so slots do not leak. `absent` stays within `reorder`, 16 at most (:300-306); `clear` empties it. `make_room` ends, since each `bump` takes one away. I see no overflow.
- Order: `cut` lets all that waits go out at once (hv/decoder.rs:758-761). A good picture ahead in time can then leave before the times of the lost ones, which come after it in `pending` with earlier times. `show` (tc/render/video.rs:430-447) passes them unseen or shows the same held picture: no wrong picture found.

**3. P3.**
- A change of size while holding: the held picture keeps its old size until the next good one. Under Adopt the size changes there, as it would in a whole film.
- No SPS read: the track's size; if that is 0 as well, nothing stands and the run reads on (st/nle/mod.rs:537-539). It ends at the end of the file or at the bound.
- Hostile size: a side is at most 16888 (hv/ps.rs:753), the area is bounded twice; L2 and L3 remain. The arithmetic in `shown_size` is in u64 with checked subtraction: no wrap.
- Format and depth: always 8-bit 4:2:0. The renderer turns every picture into RGBA or takes the planes with their own strides, so a 10-bit or 4:4:4 film is not disturbed. An export gets RGBA.

**4. P4, P5.** Marked: a saved still, `nle frame`, the export's line, both JSON lines, play-check, the reel line. Not marked: the preview, frame steps, the slip and transition views, the Player (M3). The film's thumbnail skips lost pictures and takes the first clean one, by design.

**5. The bound.** One good picture and then 600 lost, over and over, never trips it (hv/decoder.rs:271, :877). It ends with the file, and each packet and the whole film are held to their work, so the CPU is bounded by the file's length, not endless. The counters are u64 and grow by one a call: not saturating, and no overflow within reach. `LostAt` (st/nle/mod.rs:166-170) holds at most one time a sample. A seek sets the run of 600 back.

**6. Panics and loops.** No new indexing on stream values, no new `unwrap` on input, no endless loop found. Loosened: the size of the black picture (L2). Turned the other way: concealment is off by default, which is stricter. No other check of 57fb854b3 was weakened.

**7. Tests, by reading.** Each of these would go red without its cure:
- `a_sample_without_a_picture_is_a_lost_one`, `a_reference_that_is_not_there_is_a_lost_one`;
- `an_old_picture_does_not_answer_for_a_lost_one`: the first two of its three cases carry P2. The third (an empty sample) goes red without P1's cure;
- `halves_of_two_pictures_are_not_joined`, with either close taken out;
- `black_has_the_streams_own_size`, `a_zeroed_sample_is_held_over`, `a_saved_still_says_that_it_stands_for_a_lost_picture`, `the_media_line_counts_the_lost_pictures_once`;
- tools/nle `a_run_that_met_a_loss_says_so_in_words_and_in_its_json`.

Without a test: L8, and play-check's key and the editor's word order, which the ledger says itself.
`a_cra_ends_the_gap` was changed so that its CRA keeps picture 1. That is right: the old film relied on a picture its own CRA had dropped.

**8. Guarded files: UNCHANGED.** None of the 28 paths contains player.rs, keymap.rs, una-abi, drivers/xhci/mod.rs, quartzite, bandy or video/text.rs.

**9. The concealment code.**
- What it is: `generate_missing` makes a grey picture for a missing reference; `conceal_from` copies the nearest held picture into it; `conceal_motion` moves it along that picture's motion; `conceal_forward` refines it from later pictures (hv/dpb.rs:410-839).
- "Only in its tests" is true of the switch: `set_conceal` has no caller outside hevc_core's tests. It is not true of the code: an IRAP picture with a "Curr" set reaches all of it with the switch off (M2). With M2's cure the sentence becomes true.
- Cost of leaving it: `conceal_forward` is called at each picture's end and returns at once on an empty list. `keep_weights` (hv/decoder.rs:800, hv/dpb.rs:652) copies every slice's weight table into its picture; as far as I read, only concealment uses it. The rest is upkeep: some 400 lines and 45 tests (the author's count), and a public switch that brings back smeared pictures counted as good.
- My advice: cure M2, then take the code out, or put the switch behind a test feature. The seats' decision.

## Only READ, and not read

- Read: the whole diff; hv/decoder.rs from line 95 on; hv/dpb.rs up to 560 and `conceal_forward`; the slice header parser up to the weights; the adapter; st/decode_swap.rs; `Vid`; the renderer's `show`, `pull` and `frame`; the poster rule; ht/lost_pictures.rs.
- Not read: the Recommendation's text; the author's logs; whether it builds or its tests pass; ctu, inter, intra, sao and deblock; most of ps.rs; the H.264 encoder's answer to a change of size.

## Open points

1. For the seats: does a sample of size 0 mean "lost" or "the last one stands on" (M1)?
2. For the seats: the concealment code, keep or take out (question 9).
3. A film with intra refresh and no later IRAP picture ends 600 pictures after one loss, and one that begins behind its first picture never starts. In the ledger as HEVC-NO-IRAP. Since this range it also applies where no loss was seen; before, such a film was shown, concealed.
4. P6, P7, P8 and the log half of P14 are open in the ledger as SR10965, H.264 as SR10966: not cured here, and not claimed to be.
