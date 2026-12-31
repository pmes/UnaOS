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
