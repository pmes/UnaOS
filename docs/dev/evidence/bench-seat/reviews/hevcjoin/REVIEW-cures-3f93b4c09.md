# Review of exec-hevchold f4fc79fb1..3f93b4c09 (10 commits)

READ = from the source or the standard's text. RAN = run here, on the host, one job at a time.

Trees are `git archive` copies under `3f93b/`: `old` = 6d0a670f3 (the boot tree's), `mid` = f4fc79fb1, `tip` and `new` = 3f93b4c09, `mut` = tip with one line changed at a time, `fix` = tip with two cures tried. Probes: `3f93b/{probe264,more264,gapin,cutmid,marks,probe265}.rs`. Output: `3f93b/{p264,e264,f264,p265}-*.txt`, `mut.txt`, `stria.txt`.

The builder's worktree stands at 3f93b4c09 but has uncommitted changes in three files of handlers/stria/tests. Those are not in this review. I wrote nothing there.

Paths: `h4/` = unaos/libs/media/h264_core/src, `h5/` = unaos/libs/media/hevc_core/src.
"Sound" = no byte of the stream is damaged or missing. All probe films are written by hand, 32x32.

## Verdict: NO, not as it stands

The shapes of the other seat's evidence are closed. But sound films that 6d0a670f3 shows now show nothing, or end. With H1 to H3 cured: yes.

| | severity | new in this range | what |
|---|---|---|---|
| H1 | HIGH | yes (cf0a9eb78) | H.264: a sound film with a gap before each recovery point, whose refreshes overlap, never shows a picture after a seek, and ends |
| H2 | HIGH | no | HEVC: a sound film begun at, or sought to, a gradual refresh shows nothing and ends; 6d0a670f3 shows all of it |
| H3 | HIGH | no, but a commit title says it is cured | both codecs: the bound still ends sound films after a seek, and damaged ones whose next entry picture is whole |
| M1 | MEDIUM | no | H.264: a new decoder whose first picture is not an entry one ignores every later recovery point |
| L1-L5 | LOW | | section F |

## A. The seek regression

**diff.txt / bound.txt: closed.** RAN: refreshes of 3, 14, 60 and 120 numbers, 1 to 50 pictures a number, in bound.txt's six cases (whole, begun at the 2nd point, sought to it, the last reference before it zeroed / absent / of size 0). Of 138 rows none ends and none shows a wrong picture at the tip; each row begun at or sought to the point has lost 0. At f4fc79fb1 the long ones end, as bound.txt says. I rebuilt these films from the text of bound.txt. I did not run the other seat's own tool, nor the dice films of diff.txt.

### H3. A bound remains, and it ends sound films (RAN)

| film | 6d0a670f3 | tip |
|---|---|---|
| H.264, IDR every 700, sought to 20 behind one | right 1400, wrong 680, to its end | shows 0, ENDS at 600 |
| HEVC, the same | right 1400, wrong 680, to its end | shows 0, ENDS at 600 |
| H.264, points 1000 numbers apart, count 14, sought to 16 behind one | right 997, wrong 987 | shows 0, ENDS at 627 |
| H.264, points 250 apart, count 100 or 20, 5 pictures a number, sought behind a refresh | right 4985, the rest wrong | shows 0, ENDS at 600, or 791 where points were seen before |
| H.264, begun at a point of 3, with 600 or more non-references at ONE number | refused at its first picture | shows 0, ENDS at 602 |
| damaged: H.264 and HEVC, IDR every 700, ONE loss | ends at the loss | ENDS 600 later |

- In each of these the next IDR, point or named picture is whole, and a decoder that goes on is right again there.
- So the title "a seek in a sound film never ends it" does not hold. The open item the builder names (one loss, points far apart) is only one of these.
- How a seek lands there (READ): an MP4 without `stss` marks every sample as sync, and `key_at` in demux_core's table_at.rs then takes any sample. Where a file's marks are right, a seek lands on an entry picture, and rows 1 to 4 do not arise.
- What "ends" is (READ): in the host's road, `Vid::pull` (handlers/stria/src/nle/mod.rs) sets `fault` and answers `RenderError::Decode`. STRIA.ELF passes over the packet and goes on. So the two programs differ.

### The standard (READ, in the two PDFs)

- **H.264 D.2.8.** Output is right, or nearly, from the REFERENCE picture whose frame_num is the point's plus recovery_frame_cnt, modulo MaxFrameNum; the range is 0 to MaxFrameNum - 1. The builder reads this rightly. NOTE 3 (what is not available is taken as mid-level grey) is a "should", and is followed.
- **H.264 7.4.3.** Without gaps, frame_num is PrevRefFrameNum + 1 modulo MaxFrameNum, so it moves only behind a reference picture. Read rightly. The clause sets no limit on how many non-reference pictures share a number. The builder's own comment says so, and the code then sets 600.
- **Where points stand.** D.2.8 does not say. The factor two is a guess, as the builder says.
- **Is ending the film ever asked for?** Not in any clause I read: D.2.8, 7.4.3 and 8.2.5.2 of H.264, D.3.8 of H.265. 8.2.5.2 (NOTE 2, NOTE 4) says that a decoder should infer an unintentional loss; it does not say to stop. The rest of the texts I only searched by words.

### What it should do

Keep decoding, show what is right, count the rest, and end where the file ends. The film's length is the bound. `goes_on` should be false only for what no later picture can mend.

RAN with `goes_on` always true in both crates: every film of the table comes back at its next entry picture, point or named picture, none shows a wrong picture, and the losses are counted. Four tests go red, and each pins the bound itself:
- H.264: `a_film_torn_all_through_has_an_end`, `a_refresh_without_an_end_is_not_passed_over_for_ever`, `a_film_whose_refreshes_are_all_torn_has_an_end`;
- HEVC: `a_film_torn_all_through_has_an_end`.

The other use of 600, `silent &= self.run.lost < LOST_RUN`, should go with it: it calls pictures of a sound lead-in lost. If a person should hear early that no picture comes, that is a message and not an end.

## B. S1 and S2

| | state | nearest shape (RAN) |
|---|---|---|
| S1 | closed for its own shapes, at the cost of H1. With 7, 6 and 7, 15, or 13 to 15 missing only the point's own refresh is lost (the builder's test) | overlapping refreshes with a gap before the point: H1 |
| S2, H.264 | closed: `[IDR m][P][IDR m][P m][empty m][P 1]` has lost 2, nothing wrong shown | the same without the unmarked P: 55 shown, lost 0. The limit text has it (a file that marks every one) |
| S2, HEVC | closed: the builder's test has the shape, and is red over the old source | the same limit (READ) |

F4 of the first look: its bound is replaced by the one of H3.

## C. What the range broke, and the boot tree against the tip

### H1. The cure of S1 throws away a refresh that is still running (RAN)

h4/decoder.rs, `start_picture`: `if point.is_some() { self.mend = None; }`. It is meant for an earlier refresh that is over. It drops one that is still running too, and the new `Mend` has `entry` false.

Film: gaps allowed, a point every 8 numbers, and the picture right before each point not in the file and referred to by none (what is left when a droppable layer is taken out; 8.2.5.2 allows it). Sought to a point, 980 pictures:

| recovery_frame_cnt | 6d0a670f3 | f4fc79fb1 | 3f93b4c09 |
|---|---|---|---|
| 3 | right 977, wrong 3 | right 977, lead-in 3 | the same as f4fc79fb1 |
| 7 | right 977, wrong 3 | right 973, lead-in 7 | **right 0, lost 973, ENDS** |
| 12 | right 977, wrong 3 | right 969, lead-in 11 | **right 0, lost 973, ENDS** |
| 20 | right 977, wrong 3 | right 962, lead-in 18 | **right 0, lost 973, ENDS** |

- The same when the film begins at the point. The same after ONE loss in a film played from its start, count 7 and up: 12 right of 1050, and it ends; f4fc79fb1 had 1030 to 1041 right.
- With only one such gap the refresh starts again: 7 or 12 pictures of a sound film are called lost.
- It needs a refresh that is not over when the next gap and point come. No test has that.
- Tried (RAN): drop the earlier one only if it is over (`m.from.is_some()`). All of the above answer as at f4fc79fb1, and no test of lost_pictures goes red. The price: a REAL loss right before an overlapping point costs 15 pictures and not 7 (count 7), 20 and not 12 (count 12).
- The whole cure: keep every point that is still running, each with its own `since` and `entry`, and come back at the first whose named picture is reached without a gap behind that point having been taken.

### H2. HEVC does not know a recovery point (RAN; older than this range)

Film: one IDR, then every 16th picture intra but no IRAP one, its reference set naming the picture before it.

| | 6d0a670f3 | tip |
|---|---|---|
| begun at such a picture (984) | right 984 | shows 0, lost 984, ENDS at 600 |
| sought to one (840) | right 840 | shows 0, lost 840, ENDS at 600 |
| one loss at 20 (1000) | ends at 20 | right 20, never comes back, ENDS at 620 |

- My film has no SEI in it. READ: hevc_core reads no recovery point, so one would change nothing. The first line of diff.txt has the same with the other seat's film: "a film cut from a gradual refresh: shown 0 of 24", where 6d0a670f3 showed 24.
- H.265 D.3.8 (READ): when decoding starts at a recovery point the decoder works as if that picture were the first in the bitstream, and NOTE 3 expects missing references to be taken as grey.
- The ledger has the gap as HEVC-NO-IRAP (SR10960), but not that such a film played before.
- Cure: read SEI 6 in HEVC and give it the rule H.264 has. Without a bound (H3) alone it does not come back (RAN).

### M1. A new decoder that does not start at an entry picture (RAN; the same at f4fc79fb1)

H.264, a point every 16 numbers, count 3:
- begun at a point: right 621 of 624;
- begun ONE picture before a point: right 0 of 625, ENDS; four behind a point: right 0 of 620, ENDS;
- the whole film with only its first IDR's header unread: right 0 of 640, ENDS, with 39 whole points in it;
- the cut four behind a point, in a decoder that has decoded before: right 605.

Cause (READ): the first loss clears `fresh`, so no later point is an `entry`; `next_id` is still 0, so each picture is refused with "stream starts with a predicted picture". Cure: a point is an entry as long as nothing was decoded. Any recording that starts where it likes is this case. 6d0a670f3 refused it too, so it is no step back.

Beside it: a film begun at a P picture of intra blocks with recovery_frame_cnt 0 shows 0 of 40, though D.2.8 has it right from that picture on. The ledger says "a point of count 0 mends nothing".

### Hostile streams

- **Memory: the larger bound pins none.** READ: `Run` is a few counters, and a lead-in picture is not kept for output. RAN: at most 5776 bytes held at 32x32, both at f4fc79fb1 (1,201 pictures) and at the tip (306,001).
- **Time:** the most pictures without a good one is 600 x 2 x the longest count, and 600 more. RAN with 8 bits of frame_num and a count of 255: 306,001 pictures, 3 MB, 3.8 s; f4fc79fb1 stopped at 1,201. With 16 bits it is about 78.6 million pictures, some 790 MB of file at 10 bytes each (arithmetic, not run).
- That is no new danger: one good picture in each 600 already bought a stream any length. But READ: `Vid::pull` in the host loops until it has a picture, so this wait lies inside one call, and it puts one time in a `BTreeSet` for each such picture. The answer is a loop that can be left, not an end to the film.

## D. The bandy change

- One field, `lost_pictures: u64` in `MediaFrame`, with `serde(default, skip_serializing_if)`, its helper `none_lost`, the doc line, and the literals in the tests of bandy and aether. media_bus.rs fills it. Nothing else.
- **At 0** (RAN): the JSON is the old one, byte for byte.
- **At non-zero** (RAN): `,"lost_pictures":7` stands at the end, so the bytes are not the old ones; the bandy of f4fc79fb1 reads the message and passes over the field. READ: no `deny_unknown_fields`, and I found no binary serde format in the manifests.
- RAN: `smessage_kats`, 243 passed. It has no case above 0 (L2).
- No face reads the field yet; the ledger says so (READ).

## E. The tests

- RAN at the tip, all green: h264_core lost_pictures 43, sizes_h264 16, mutated 2, structure 10, budget_h264 9; hevc_core lost_pictures 24, torn_entries 3, decode 14, inter 64; bandy smessage_kats 243; stria lost_pictures 15.
- NOT run: aether, nle, export_core's own, the conformance vectors, the other test files, any build for a board, QEMU.
- **Can each new test fail? Yes.** RAN over the source of f4fc79fb1: 7 H.264 tests and 1 HEVC go red. The new ones that stay green there (`the_named_picture_does_not_take_the_blank_frame`, `a_film_whose_refreshes_are_all_torn_has_an_end`, `temporal_direct_does_not_take_another_picture`, `a_missing_picture_is_counted_with_the_next_loss_or_by_a_seek` in both crates) go red when their line is taken out.
- **The 13 mutants: all red** (RAN).
- **The bus test** (RAN): red with the count replaced by 0.
- **The other new lines** (RAN): red for the factor two in both places, the turns, `longest`, the grey fill, S1's line, and the silent count. Green:
  - `self.run.anew()` in `reset()`: no test has a seek behind a run of losses (L3);
  - in inter.rs `>` made `>=`, and `!p.missing` taken out. READ: probably neither changes what it does.

## F. LOW

- **L1**: the price of S2 (RAN): a SOUND film that marks all its pictures but one, with one sample of size 0. f4fc79fb1 shows 7 of 7; the tip shows 4 and loses the rest up to the next IDR. The limit text says so.
- **L2**: no wire test of `lost_pictures` above 0.
- **L3**: no test for `run.anew()` at a seek.
- **L4**: `nle` now prints the lead-in words on stderr; no test in tools/nle has them (READ).
- **L5**: handlers/stria/tests/lost_pictures.rs: the doc line of `an_export_tells_of_a_loss` now stands over the bus test (READ).

The grey entry frame (073ec7128) follows D.2.8, NOTE 3, in luma and chroma (READ; the builder's test looks at luma).
