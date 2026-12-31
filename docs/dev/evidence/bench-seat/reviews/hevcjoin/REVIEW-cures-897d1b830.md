# Review of exec-hevchold 51abb8143..897d1b830 (8 commits, 33 files)

Paths at 897d1b830: `h4/` = unaos/libs/media/h264_core/src, `h5/` = unaos/libs/media/hevc_core/src, `ht/` = the tests of either crate, `us/` = unaos/crates/user-stria/src, `st/` = handlers/stria/src, `tc/` = unaos/libs/media/timeline_core/src.

**READ** = from the code. **RAN** = I ran it. What H.264 and H.265 say is from memory.

What was run, all on the host, one at a time, none cut short:
- The branch's own tests, in the worktree: h264_core `lost_pictures` (25 passed) and `sizes_h264` (16 passed); hevc_core `lost_pictures` (20 passed) and `torn_entries` (2 passed).
- Copies of both commits, made with `git archive` inside the build folder (`target/probe/head`, `target/probe/old`). There I added a probe test for each crate, took cures out one at a time, and ran the new tests over the old source. The worktree was not changed; `git status` there is empty.
- NOT run: anything of Stria, STRIA.ELF, timeline_core, export_core, nle or play-check; the conformance vectors; the other test files of the two crates. All I say of those is READ.

## Verdict

**May it be named to the other seat: yes, with cures.** One HIGH, three MEDIUM, eight LOW.
- F1 (HIGH) is NEW in this range and is in both decoders: an old picture is shown for a missing one and nothing is counted. The code before this range counted it. Cure it before the join.
- F2 and F3 are older than this range, but they stand right beside cure (a). If they are not cured, write them down.

## 1. Faults

### HIGH

**F1. An empty entry sample behind a group of one, then an I, recovery-point or CRA picture: the old group's picture answers, count 0.** RAN, both codecs.
- Where: h4/decoder.rs:356 and :547; h5/decoder.rs:507 and :729.
- What happens: the empty marked sample right behind a marked picture is now only `owed`. The next picture settles the debt if it is an entry one OR is marked, and then nothing is let go of. But a non-IDR I picture, a recovery point and a CRA leave the older references in place. Only IDR (and BLA) pictures clear them.

| Stream (m = marked) | At 51abb8143 | At 897d1b830 |
|---|---|---|
| H.264: IDR(50) m, empty m, I unmarked, P taking frame_num 0 | P lost, 2 counted | P shown with luma 50 (right: 60), 0 counted |
| H.264: the same, the I behind a recovery point of 0 and marked | P lost, 2 counted | shown with 50, 0 counted |
| H.264: the same, with an unmarked picture seen earlier in the film | 2 counted | shown with 50, 0 counted |
| HEVC: IDR(50) m, empty m, CRA (marked or not), RASL taking order counts 0 and 4 | RASL lost, 2 counted | RASL shown with 60 (right: 65), 0 counted |
| HEVC: the same, with an unmarked picture seen earlier | 2 counted | shown with 60, 0 counted |

- So the file need not mark every sample. The third and fifth rows are films where the decoder already knows (`mixed`) that the marks mean something.
- Cure: when `owed` is taken by a picture that does not itself clear the references (not IDR, not BLA), let go of them and set `missing`, unless the file has marked everything so far (`!mixed`) and this picture is marked and is no recovery point or CRA. That leaves only the stated limit.

### MEDIUM

**F2. An allowed gap INSIDE a refresh still gives blank samples shown as right.** RAN. h4/decoder.rs:696-701; h4/inter.rs:112.
- The new guard acts only when `settled`, that is after the named picture. The named picture itself is decoded with `settled` false: its block takes the inferred frame, `took` is set, and h4/decoder.rs:697 takes the other branch and never asks.
- Stream: gaps allowed, a point at 8 with count 3, picture 10 not in the file. Picture 11 is shown with three quarters at luma 0, and 12 to 17 are wrong as well; none is counted. The same if 11 itself is missing: 12 becomes the named one and is wrong. Both for a film entered at 8 and for one that lost picture 5.
- The same at 51abb8143. With gaps forbidden it is right.
- Cure: at the named picture, call it lost if a block took an inferred frame that belongs to a gap and not to the entry's blank. If the refresh was gapped, do not set `from`.

**F3. Behind any recovery point, a block that names a picture that is not held is given another one, and it is shown as right.** RAN. h4/inter.rs:112-114 (`p.or(self.dpb.first())`); the same for temporal direct at :218-222 (READ).
- `p` is `None` there, so `p.is_some_and(non_existing)` is false and the guard lets it through, though this too was "never there".
- Stream: a film with nothing torn, one recovery point at 8, gaps forbidden; picture 13's list command names number 4, which has slid out. 13 is shown, 0 counted. The same film without the recovery point: 13 is lost and counted.
- The same at 51abb8143. It needs damage in a header, or a hostile stream, but it is on for good in every film that has such points.
- Cure: when `settled`, `None` is `ABSENT`; in temporal direct likewise.
- Beside it, by design and in the ledger (SR11080): when `settled`, a real picture that is held and lost is taken and its taker shown, since the stream says so.

**F4. A film entered at a refresh that does not end shows nothing, for as long as it lasts, and no words say so.** RAN for 700 pictures: 0 shown, 0 lost, `goes_on` true, lead-in 700. h4/decoder.rs:702-711.
- Now there is a figure, which there was not. But `LOST_RUN` does not bound it, and by READ no sentence for a person carries it. Any count under 65,536 is taken, and pictures that are no reference never end it.
- Cure: past `LOST_RUN` silent pictures, count them as lost.

### LOW

- **F5. Missing entry pictures that nobody counts any more.** RAN (H.264; the first also HEVC). Counted 1 at 51abb8143, 0 now, though no wrong picture is shown: the empty sample is the film's last; the next picture is a marked IDR in a film with mixed marks; the next picture is a P whose blocks are all its own (`missing` is cleared at h4/decoder.rs:716).
- **F6. Lead-in pictures behind one already shown.** RAN: where the point's own picture is whole, it is shown, and those behind it that take the blank are silent (lead-in 2). By READ, `early` (tc/render/video.rs:396) asks for a picture shown before its time, so the render's and the export's figure stays 0 while the picture stands still.
- **F7. Leading pictures of an open group at a clip's start** (I with a point of 0, then a B) are neither lost nor lead-in. RAN: 1 shown, 0, 0. They lie before the entry in time, so nothing on screen stands for them.
- **F8. A real loss may be called a lead-in.** An allowed gap inside a refresh that the film was entered at makes its takers `silent`. READ.
- **F9. `lead_in=` in STRIA.ELF counts the same pictures again at each seek**, for `Decoder::reset` does not set it back (us/ahead.rs:225). The host counts each time once (st/nle/mod.rs:617). READ.
- **F10. One key, two meanings.** `lead_in` is output frames in `nle` and film pictures in `play-check`. READ.
- **F11. `followed: k.mixed || !k.keys` after a reset:** the `mixed` / `keys` half has no test (section 2).
- **F12.** `led` is not set back by `reset`. Harmless: it is read only where `entry` is there, and both are set together. READ.

I found no crash, endless loop, read out of bounds or allocation without a limit in the new lines (READ). `Turns::next` reads a packet or gives something at every turn; `Ready::Dropped` goes round again as the old loop did. The lead-in set holds one entry a sample at most.

## 2. The three cases

### (a) A gap in frame_num
- Does what the commit says for a gap BEHIND a refresh that is over. RAN.
- Beside it, not covered: F2 and F3.

### (b) The lead-in
- The core counts as the commit says. RAN. The way to the editor's reports is as described, by READ.
- Beside it, not covered: F4, F6, F7, F8. The first two make "a clip that starts inside a refresh says how many" untrue in part.

### (c) Every sample marked; torn entries
- Empty samples in an all-marked file cost nothing now, behind an I picture too. RAN.
- The commit message says "The next picture tells: such a file marks it too." It does not tell where the next one is an I, a recovery point or a CRA: F1.

### Can each new test fail?

RAN: each cure taken out of the copy by itself, and the new tests over the source of 51abb8143.

| Test | Without its cure | Over 51abb8143 |
|---|---|---|
| `a_gap_behind_a_refresh_is_not_shown_as_right` | red | red |
| `a_film_may_be_entered_where_a_refresh_begins` (new lines) | red, for the count and for `led` | red (stub returned 0) |
| `a_marked_sample_without_a_picture_behind_a_group_of_one` (both) | red | red |
| `a_missing_picture_is_not_counted_twice` (both) | red | red |
| `a_mark_alone_is_no_loss` (both, changed) | red | red |
| `an_empty_sample_in_a_file_that_marks_every_one_costs_nothing` | red | red |
| `a_missing_first_picture_is_lost_at_its_own_time` (both) | red | green: it guards a fault that commit 9bcc0135c made and 1c834f116 cured |
| `a_recovery_point_goes_with_its_picture`, `a_loss_behind_new_order_counts_is_told`, `two_losses_in_one_chunk_are_two` | red | green: they guard older cures, as the ledger says |
| `an_older_group_does_not_answer_for_a_torn_entry_picture` (the 70 tears) | not red for any cure of THIS range | **green** |

- **No new decoder test is unable to fail.** But the 70 tears do not test this range: the 26 are caught by the older rule, since an unmarked picture stands before each tear. None of the 14 films has a group of one before a CRA or an I, so F1 passes by them. By READ it would go red if the marks were not read at all: its own unmarked leg shows those 26.
- In that test, the count is not asserted for "IDR pictures only", and the comment says so.
- **Not tested:** `k.mixed || !k.keys`. With `followed` always true after a reset, every test of both `lost_pictures` files and of `torn_entries` stays green (RAN).
- Stria's tests, by READ: `a_clip_that_begins_inside_a_refresh_says_so` and the lead-in line of `an_edit_goes_to_the_films_last_sample` can fail. The second runs the real `turns.rs` and `avc.rs`, but its own `Feeder`, so `Film::read`, `Film::hold` and `led` in us/edl/source.rs have no test.
- The stub in stria_ahead.rs answers 0 always, so us/ahead.rs:225 and the end line's `lead_in=` have no test. Neither have the JSON keys.

## 3. The text of the limit

h4/decoder.rs:281-284, h5/decoder.rs:409-412, and SR10967 in the ledger. What it lists is true: unmarked streams and samples not in the file (RAN for HEVC by `torn_entries`; READ for H.264, where no test pins it), and an empty entry sample in an all-marked file (READ).

**It is not complete.** It leaves out:
- F1: files that do not mark every one, where the next picture is an I, a recovery point or a CRA.
- F5: a missing entry that is not counted, though nothing wrong is shown.

Two sentences of the ledger are therefore not true in every case:
- SR10967: "the next picture tells ... then the missing one is counted once, with the first that is lost": not where the next is as in F1 or F5.
- SR11080: "a block that takes a frame of an allowed gap takes one that was never there: its picture is lost and counted" holds only behind the named picture. The sentence does say "behind a refresh that is over"; F2 is not said.

## 4. What a person can see

There is no new or changed sentence in words. The new output, verbatim:

| Text | Where | True in every case? |
|---|---|---|
| ` lead_in=` and a number | us/main.rs:1057, the end line, when above 0 | As a count of pictures not shown, yes, but repeated at each seek (F9). The comment beside it, "the film begins inside a refresh; no loss", is not: a seek into one does it too, and F8 may be a loss |
| `,"lead_in":` and a number | tools/nle/src/main.rs:204, `render` and `export` | It is the frames shown before their time. It leaves out those of F6 |
| `,"lead_in":` and a number | tools/play-check/src/main.rs:311 | The film's pictures, each time once. True, but for F8 |

Texts that did not change but now come at other times (READ):
- "an access unit without a picture" (h4/decoder.rs:360, h5/decoder.rs:511) no longer comes for an empty marked sample right behind a marked picture. For the first sample of an all-marked film that is empty it still comes, and calls a dropped sample a loss; the test's comment accepts that.
- "a picture it needs is lost" now comes for the takers of a gap behind a refresh. True there.
- `lost_words()` says nothing of a lead-in. An export whose head shows a later picture tells a person nothing; the ledger says a sentence is owed.

## 5. Outside the three cases

- The edit's loop moved from us/edl/source.rs to us/edl/turns.rs, in the same commit as the lead-in. By READ it behaves as before: `told_to` and `shown_to` became options, and "something is held" is now "something was given", which is the same here.
- Three tests for older cures (recovery point, MMCO 5 entry, two losses in one chunk).
- The comment in ht/sizes_h264.rs.
- 897d1b830 writes `Cell::new(false)` for `Default::default()`: no change in what it does.
- The ledger rows of SR10966, SR10967 and SR11080, and the new SR11083.

## 6. The open items of REVIEW-cures-51abb8143.md

Read after my own reading of the diff and before my probes were written.

| Item | Now |
|---|---|
| A1 blank frame behind a refresh | CLOSED IN PART. Behind the named picture: yes (RAN). Inside the refresh: no (F2) |
| A2 a clip that starts inside a refresh | CLOSED IN PART. There is a figure. No words, no bound (F4), and the clip still shows a later picture at its head |
| A3 empty sample behind an I in an all-marked file | CLOSED (RAN), but THE CURE MADE A NEW FAULT (F1) |
| L1 missing one counted twice | CLOSED (RAN) |
| L2 STRIA.ELF tells one loss where the core counts two | OPEN; avc.rs is not touched |
| L3 a damaged header that reads as another kind | OPEN, in the ledger |
| L4 the two programs differ past the bound | OPEN |
| L5 STRIA.ELF's poster has no `lost()` | OPEN; poster.rs is not touched |
| L6 the self-test does not name its packets | OPEN; selftest.rs is not touched |
| L7 parameter sets, then a gradual refresh (HEVC) | CLOSED IN PART: where the refresh picture is marked, `!self.key.marked` spares it; unmarked it is still lost (READ) |
| L8 the comment in sizes_h264.rs | CLOSED |
| L9 random damage does not reach the new states | OPEN; mutated.rs is not touched, and `Key` has grown |
| Tests missing: old L1, L2, L5; A1; A2; A3 | CLOSED; those in the decoder crates go red without their cures (RAN) |
| Tests missing: edl/source.rs, media.rs | CLOSED IN PART: the loop only |
| Tests missing: `Mend` moved over an MMCO 5 | OPEN; I saw none |
| Open point 1 (may a film be passed over in silence) | Answered with a figure; the words are owed |
| Open point 3 (interlaced or SP by damage; the long-term place; `broken_link_flag`) | OPEN, in the ledger |
| Open point 4 (a sample that is not in the file) | OPEN, now written as the limit |

---

# SECOND LOOK: f4fc79fb1

Range `897d1b830..f4fc79fb1`. READ = from the source; RAN = run here. No run counted below was cut short.
Probes are in `target/probe/{head,new,fix}/unaos/libs/media/*/tests/{probe,wide_long,diffs}.rs` (head = 897d1b830, new = f4fc79fb1, fix = f4fc79fb1 with the cures tried below). The worktree was not changed; its status is empty (RAN).

**Answer: yes with cures.** F1 to F4 are closed for every shape of the first look. No HIGH is left. Two MEDIUM: S1 (new, right pictures lost), S2 (old, a wrong picture that is not told).

## 1. F1 to F4

| | state | my old probes at f4fc79fb1 (RAN) | nearest shape (RAN) |
|---|---|---|---|
| F1 | closed for the probed shapes; a neighbour is open (S2) | H.264: picture 3 no longer shown as 50; lost 2. HEVC: the RASL no longer shown as 60; lost 2 | S2, S5, and section 3 |
| F2 | closed; the cure costs right pictures beside it (S1) | gap at 10, at 11, at 13 and 14, gaps allowed or not, torn before or entered: no luma 0 shown; 11 or 12 to 18 are counted | gap at 10, 11 takes 9 and not the gap: 11 to 18 shown, some with an unmade stretch. That is the ledger's own limit (only who takes the frame sees it), same at 897d1b830 |
| F3 | closed | 13 naming a picture not held: lost 1, with and without a recovery point | temporal direct: section 4 |
| F4 | closed; the bound is too low for some sound films (S3) | 700 pictures: 0 shown, lead-in 28, lost 672, `goes_on` false | S3 |

### S1 MEDIUM (new): a gap just BEFORE a recovery point now spoils the refresh
H.264, gaps allowed, nothing torn, picture 7 not in the file, recovery point (3) at 8. RAN:
- 897d1b830: lost 8, 9, 10; 11 to 18 shown, each right (50).
- f4fc79fb1: lost 8 to 18; the film is back only at the next point, 16, whose named picture is 19.
- The same with 6 and 7 missing. With only 6 missing it is not so.

Cause (READ): the frame of the gap is made with `missing` false, as gaps are allowed, so `ref_pic` (inter.rs:112) refuses it. The point's own picture is then torn and `mend` is dropped. A loss just before the point is what the point is there for. Nothing wrong is shown, and the losses are counted.

Cure, tried on a copy (RAN): `Mend` and `Over` carry `since`, the `next_id` when the point began, and inter.rs:112 reads `over.settled || !p.missing && p.id > over.since`. 11 to 18 are shown again, and the F2 probes answer as at f4fc79fb1.

### S2 MEDIUM (older than this range, not in the limit text): `trusted` false in a file whose marks are mixed
`empty()` returns false at once when the last marked picture was no entry one, though an unmarked picture was seen. RAN at both commits:
- HEVC `[IDR 40 m][P][IDR 50 m][TRAIL, order 4, keeps 0, m][empty m][P of order 0]`: the last is shown as 50, lost 0.
- H.264 with a marked P that has no recovery point: shown as 55, lost 0.

Route: a file that marks the first picture of a gradual refresh as a key (in HEVC the core does not use the recovery point, READ), then an IDR sample that is empty, while the old IDR is still held and the number fits.

Cure, tried in both crates (RAN): `if self.every && !self.mixed { return false; }`, without `!self.trusted ||`. Both shapes: lost 2, nothing wrong shown. No test of lost_pictures or torn_entries went red.
Price (READ): a file that marks all but a few pictures would then count its dropped samples. If that is not wanted, the shape belongs in the limit text.

### S5 LOW (new): false losses in files that mark all
RAN: ten marked I pictures that are no IDR ones, an empty sample behind each: all 10 shown at both commits, lost 0 before, 9 now. `[IDR m][empty m][I m][P m of the IDR][P m]`: the two P were shown right, now lost (lost 3). HEVC the same with a CRA and its RASL (lost 2). In stream this cannot be told from F1. It lasts only until the first marked picture that is no entry one (READ). The limit text says it only for "an IDR picture that is marked next": it should say that before a CRA, an I or a recovery point the loss is counted and older pictures are let go of, though nothing may be missing.

## 2. Does any cure lose pictures that were right?
Yes: S1 and S5 above; S3 changes counts, and in one case ends the film. In sound streams, none found.

RAN at both commits, compared by frame hash, shown, lost and lead-in:
- **The tree's own film** (wpt, 48 frames): no marks, the container's marks, all marked, all marked with an empty sample behind each: 48 shown, lost 0, lead-in 0, hash f09a60a440756d92, all eight runs.
- **Streams made by h264enc_core** (temporal and spatial direct): `fixtures_same` ok at f4fc79fb1.
- **H.264 conformance streams** already on this disk (`exec/scratch/deps/dl/h264`, read only, nothing fetched): 42 streams, 7076 access units, each whole with no marks, entries marked and all marked, and entered at up to 5 places: **no difference**. Five of them are refused whole at both commits (CAMA1_Sony_C, CVFI1_Sony_D, FM1_BT_B, FRExt2_Panasonic, Hi422FR1_SONY_A); the other 37 count 0 lost when played whole. With an empty marked sample put behind each picture, 9 streams differ: 8 have the same pictures and false counts of 16 or 29; CABAST3_Sony_E falls from 25 shown to 2 (S5: its pictures all begin with an I slice).
- **HEVC conformance streams**, the unpacked ones under 3 MB: 26 streams, 2144 access units, the same without the "no marks" run, up to 2 entries: **no difference**, also with the empty samples; 0 lost when played whole.

These compare the two commits, not the reference pictures. By a simple look at the first message of each supplement, none of the 42 H.264 streams has a recovery point, so F2 to F4 rest on made streams only.

## 3. The named shape: marked parameter sets alone, their own picture missing
RAN at both commits, still wrong: H.264 `[IDR 50 m][sets m][I + point m][P of the IDR]`: 50 shown, right 60, lost 0; HEVC with a CRA: the RASL 60, right 65, lost 0.

**How a file gets there** (READ, reasoning): a muxer or a stream dump that writes parameter sets as a sample of their own and flags it as key; the packet with the IDR picture is lost, so no sample stands for it; the next key is a CRA, an I or a recovery point. The old IDR must still be held and the numbers must fit.

**It cannot be told in the stream**: `[IDR][sets m][I m][P of the IDR]`, a sound file, gives the decoder the same bytes as the damaged one (RAN: the same answer, there right). Letting go of the old pictures would lose right ones there. Smallest cure: leave the code and complete the text. A real one needs the samples' times from the caller, as the text already says for other cases. LOW, once the text says it.

## 4. The F4 bound
- **Field pairs** (READ): interlaced streams are refused (ps.rs), so they do not reach this count. If they did, a pair shares one frame_num: a reference pair and three B pairs are 8 pictures a number, above 4.
- **recovery_frame_cnt 0** (READ): makes no `Mend`; the bound is not used. Only the 600 of `passed` holds.
- **A refresh of 120 numbers, entered at its point** (RAN; the bound is 496):

| pictures a number | 897d1b830 | f4fc79fb1 |
|---|---|---|
| 1, 3, 4 | lost 0, lead-in 120, 360, 480 | the same |
| 5 | lost 0, lead-in 600 | lost 104, lead-in 496 |
| 8 | lost 0, lead-in 960 | lost 464 |
| 10 | lost 0, lead-in 1200 | lost 704, **`goes_on` false** |
| count 150, 5 a number | lost 0 | lost 150 |
| count 200, 4 a number | lost 0 | lost 200 (the cap of 600) |

The pictures shown at the end are the same in each row, as my probe plays on; a host that ends at `goes_on` false ends a sound film.

**S3 LOW** (rare streams): 4 a number plus 16 is right for up to three B pictures and up to 146 numbers, and wrong above. Cure, tried (RAN): count what comes without a new frame_num, not the whole refresh: `left` starts at LOST_RUN and is set back to it whenever `frame_num` changes. All rows give lost 0; the 700 pictures that stay at one number are still bounded (601 passed over). The named picture ends it after `count` numbers. `a_refresh_without_an_end…` then goes red, as it pins 28 and 672: its numbers must follow.

## 5. Tests
RAN in the worktree, one at a time, all green: h264 lost_pictures 33, sizes_h264 16, mutated 2, fixtures_same 2, structure 10, budget_h264 9; hevc lost_pictures 22, torn_entries 3, decode 14, inter 64, main10 5, rext 27, scc 21, sizes_hevc 21, budget_hevc 18, syntax 10. Not run: the `conformance` tests (they fetch), and Stria's.

**Can the new tests fail?** RAN over the source of 897d1b830: red are 7 in H.264 (a_missing_picture_is_counted…, a_gap_inside_a_refresh…, an_older_group_does_not_answer_behind_a_picture…, a_picture_that_is_not_held…, what_the_marks_mean…, pictures_before_the_entry…, a_refresh_without_an_end…) and 3 in HEVC (a_missing_picture_is_counted…, an_older_group… behind_a_cra, … where_groups_are_of_one).

**Mutants of the new lines** (RAN, 40; lost_pictures, and torn_entries for HEVC). 27 went red. These 13 stayed green (`reset()` is one mutant for each field):

| line | H.264 | HEVC |
|---|---|---|
| temporal direct, the `settled` filter (inter.rs:217) | green | does not apply |
| `!p.missing` without `over.settled` (inter.rs:112) | green | does not apply |
| `missing` counted in `reset()` | green | green |
| `missing` counted with the next loss | green | red |
| `new` in `Key::gone` | green | green |
| `alone` in `Key::gone`, the Sets arm | green | green |
| `mixed` in the first test of `empty()` | green | green |
| `reset()` keeps `mixed` / `keys` | red / red | green / green |

A green one here says that these two test files do not hold the line, not that the line is wrong. The first is the one to cure.

**The stream for temporal direct** (RAN, right luma 50): the refresh film (point at 8 naming 11), nothing torn, then
- 11: P, reference, own samples 80;
- 12: P, reference, frame_num 12, order 13, all copies, its first reference moved to picture 9 (`slice_with(.., Some(3), &[])`);
- 13: B, no reference (head 0x01, slice type 6), frame_num 13, order 12, `direct_spatial_mv_pred_flag` 0, num_ref_idx override 0, four skipped blocks.

List 1 begins with 12, whose blocks refer to 9, and 9 is not in list 0 (one entry, 11). At 897d1b830, 13 is shown as 65, lost 0; at f4fc79fb1 it is lost, lost 1. The kit writes the flag as 1, so the test needs a B slice with 0: `ue(0) ue(6) ue(0) u(4,13) u(8,24) u(1,0) u(1,0) u(2,0) ue(0) ue(4)` behind head 0x01.

## 6. The limit text against the code (READ, with the runs above)
True: no marks; a sample not in the file; an empty entry sample where all are marked; the dropped one before a marked IDR; the last sentence. To mend:
1. Sets alone: "is not seen either" should say that **an older picture may be shown there, uncounted**.
2. S2 is missing: after a marked picture that is no entry one, an empty marked sample says nothing, also where the file leaves others unmarked.
3. S5 is missing: before a marked CRA, I or recovery point the loss is counted though the sample may be a dropped one.

## 7. The LOW ones of the first look (READ)
F9, F10, L5 and L6: closed. L9: closed for H.264. F8: closed, such a gap's takers are counted as lost (RAN: entered at 8, 10 missing: lost 8). F6 and F7: unchanged (RAN). F11: gone with `followed`; the kept marks have a test, but see the HEVC column above. F5: the core counts the missing ones at `flush()` and `reset()`, but Stria reads the count around `decode` only, so its user is still not told of those. L2 (one told where the core counts two): open.
