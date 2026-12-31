# Review of exec-hevchold bd3c65958 (range 40b0fd397..bd3c65958, 9 commits, SR10966, SR11080, SR11081)

All READ, by SHA. Nothing was built, run or tested; every failure below is derived from the code, none was reproduced.
What H.264 says, and what x264 writes, is from memory. Line numbers are at bd3c65958.
Paths: `h4/` = unaos/libs/media/h264_core/src, `ht/` = unaos/libs/media/h264_core/tests, `us/` = unaos/crates/user-stria/src, `gp/` = libs/gneiss_pal/src/dsp/video, `st/` = handlers/stria/src, `tc/` = unaos/libs/media/timeline_core/src.

## Verdict

**Merge with the decoders: yes, with cures.** Two HIGH, five MEDIUM, nine LOW.
- H1 (work outside the meter) and H2 (STRIA.ELF loses count and hold) before the merge. Both are small.
- M1 to M3 are a few lines each and should go with them. M4 needs a decision on how a refresh film is entered. M5 is older than this range.
- No out-of-bounds read, missing index, division by zero, read of unset memory or stream-sized allocation was found on the roads that now go on.
- The core rule (a block that takes a lost or absent reference loses its picture, and that picture is stored as lost) holds on every prediction road I read, apart from M2 and M5.

## HIGH

**H1. An unreadable slice header costs a walk over the whole picture, and nothing charges for it.** h4/decoder.rs:438, :743-746.
- `c.is_whole()` walks `info` up to the first macroblock not decoded. It runs for every unreadable slice while a picture is under way.
- Where one slice has decoded all but the last macroblock, each further unit of one byte (five with its length) walks all the others. The meter takes 150 units for it (limits.rs `IN`); the walk is up to 139,264 records at level 6.2.
- Cost: 1 MB of such units is about 200,000 walks, some 3 x 10^10 records, for 3 x 10^7 units charged. My estimate is tens of seconds a megabyte. The packet's share does not end it. A caller's stop is still asked at each unit.
- Who meets it: a hostile file. The film thread of Stria or the Player stands still, and so may a thumbnail.
- New here: before, an unreadable header returned at once.
- Cure: keep a count of decoded macroblocks in `CurPic` and compare it, or charge the walk. Asking `c.torn.is_some() ||` first helps only from the second unit on, which is enough here, but the count is cleaner.

**H2. On STRIA.ELF a lost H.264 picture is neither told nor held.** us/media.rs:708-713; us/edl/source.rs:588-598; us/ahead.rs:236-247.
- `each_in` now turns the error into `Ok(None)`. Its callers cannot tell that from "waits for its order". Nothing in user-stria reads `dec.lost_pictures()`.
- Before this range the error reached them. The edit's run counted it (`damaged.refused`), said it, and handed out the last picture at that time (`hold`). The film's Player raised `errs` and `lost`.
- What a person meets now, with a damaged H.264 film:
  - an edit exported or played there repeats pictures without a word; `damaged` stays 0, and the words after an export do not mention it;
  - where the LAST pictures of the reel are lost, the run ends early. `show` answers `Error::Short` (tc/render/video.rs:435), and the edit stops with "A clip runs past the end of its file." Before, the held picture stood to the end;
  - where the FIRST picture is lost, the next good one is shown in its place (tc/render/video.rs:446), not grey. No crash.
- The ledger says "what shows a loss there is not looked at". It does not say that a count and a hold which were there are gone.
- Cure: have `each_in` report the loss beside the picture (difference of `lost_pictures()`), so that `Film::pull` counts it and calls `hold(pts)` in the order of times, as `Vid::stand` does on the host, and `ahead.rs` raises `lost`.

## MEDIUM

**M1. A lost picture that is no reference pushes good ones out too early when the buffer is full.** h4/dpb.rs:493-509.
- A good non-reference picture leaves at once (:495-498). A lost one has `output_needed` false, misses that branch, and the loop at :500 bumps everything that waits. Only then does :507 drop it. It never needed a place.
- Example: 4 references held, size 4. Pictures 4 and 8 wait, and non-reference 1 is torn. Then 4 and 8 go out, and 2 or 3 come out behind them: the order goes backwards.
- What follows on the host: `show` holds or skips the late ones (tc/render/video.rs:426-447). Good pictures of that small group are not seen at their times, and they are not in the count.
- Who meets it: one damaged B picture in a film whose buffer is full of references. By memory that is the normal state of x264 films with a B pyramid, whose stated buffer equals the reference count.
- The test for this order (ht/lost_pictures.rs:101) has 32x32 pictures at level 3, so a buffer of 16 that never fills.
- Cure: move the `!is_ref && !output_needed` return in front of the loop.

**M2. Refresh is declared complete one picture too early where non-reference pictures are in the film.** h4/decoder.rs:594-596.
- The recovery point names a REFERENCE picture by its frame_num. The code asks `frame_num == m.at` of any picture.
- A non-reference picture carries the frame_num of the next reference one. So a B picture decoded just before the named picture matches: it is shown and counted good although `took` is set, and `from` becomes its order count.
- Who meets it: a film with intra refresh and B pictures, after a loss: one or more pictures with a stretch of old damage, called good.
- Cure: `cur.sh.nal_ref_idc != 0 && cur.sh.frame_num == m.at`.

**M3. The frame number is not set to 0 after "forget all" (MMCO 5).** h4/decoder.rs:619-630, h4/dpb.rs:429-435.
- The order counts and `prev_ref_frame_num` are reset, `cur.pic.frame_num` is not. By 7.4.3 the picture counts as having frame_num 0 from then on.
- Later, `wrap` (dpb.rs:225) gives it a wrong number. A reordering command or an MMCO that names it finds nothing, and the default P order is wrong once the numbers pass it.
- Older than this range. What is new: a healthy film of this kind now loses pictures (`NO_REF`, dpb.rs:303), or takes another good picture for the named one and shows it.
- It is a candidate for SR11081: MR2_TANDBERG_E fails exactly with "names a missing short-term picture". I did not look into the vector, so this is a guess to try first.
- Cure: `cur.pic.frame_num = 0` in the `if mmco5` block.

**M4. A seek to a refresh point does not start the film there, and counts losses in a healthy film.** h4/decoder.rs:495-504, h4/inter.rs:111-115, h4/decoder.rs:600-601.
- After `reset` the first picture is a P with frame_num above 1. The gap process fills the buffer with inferred frames, and list 0 begins with one.
- `ref_pic` refuses inferred frames even with `over` set. An empty buffer gives `NO_REF`, refused as well. So the picture is torn, and as a reference it sets `mend` to `None`.
- The film comes back only behind the NEXT refresh point: the held picture stands for up to a period and a stretch, and all of these count as lost.
- The ledger has only the case of a film's very first picture (H264-ENTRY-AT-REFRESH).
- Whether a person meets it depends on whether the file marks refresh points as keyframes. By memory, MP4 files made by x264 do.
- Cure: behind a recovery point let `over` accept inferred frames too (they have grey samples, `source()`), and give an empty list the same blank. Until the named picture, count these as passed over and not as lost where the film was entered there (`fresh`).

**M5. Inferred frames stand in B lists with order count 0.** h4/decoder.rs:550, :566, h4/dpb.rs:250-259.
- With order count type 0 an inferred frame has no order count. By memory, 8.2.4.2.3 leaves such frames out of the initial B lists. Here they sort at 0, between the real ones.
- Every index behind it is one off. The block then takes the inferred frame (a false loss) or the wrong good picture (shown, not counted).
- Who meets it: a film with gaps allowed (temporal layers taken out) that has B pictures and order count type 0. Healthy, but uncommon.
- The list fault is older. The loss is new, and the claim "a picture whose blocks take none is right to the bit" does not hold there.
- Cure: leave `non_existing` pictures out of `before` and `after` when `poc_type == 0`. Please check the clause first.

## LOW

**L1. `recovery` outlives its picture.** h4/decoder.rs:192-199, :500-502. `lose`, and an error before :502, leave the count, and the next picture is taken for the refresh point, one or more too late. The stretch the lost one should have renewed may then pass as right. Mostly saved by the gap that follows, which puts an inferred frame first in the list. Cure: clear it in `lose` and take it at the top of `start_picture`.

**L2. `entry` survives MMCO 5.** h4/decoder.rs:619-626, :750-752. Order counts begin again at 0, so later losses with a count under `entry` are "passed over": not shown, not counted, the call answers Ok. Needs a film entered at a non-IDR picture. A hostile entry count near 2^31 does the same to a whole film. Cure: `entry = None` on MMCO 5.

**L3. A forbidden gap does not let waiting pictures out.** h4/decoder.rs:496-499. `lose` does (:195), for the reason in its own comment. If a whole IDR sample is missing, the new count starts low and good new pictures may leave before old ones. Cure: `dpb.flush` before `forget`.

**L4. Damage in a slice header may read as "not supported".** h4/ps.rs:645, :652, :660. Slice types 3, 4, 8 and 9 and the field flag answer `Unsupported`. The host then shows the test pattern up to the next keyframe (st/decode_swap.rs:123), to the end in a film with one IDR. As before, and SR10965 (P8) has the same for HEVC. Cure: once a picture under these sets was shown, call it a loss.

**L5. Two lost pictures in one Annex B chunk may count once.** h4/decoder.rs:183-189, :451-456. `counted` is cleared only where a picture is under way. After a delimiter closed the first lost one, the second is not counted, nor in `lost_run`. The adapters give one access unit a packet, so no caller meets it today. Cure: clear it wherever `finish_picture` ran for a new access unit.

**L6. A command on an absent picture leaves the long-term place occupied.** h4/dpb.rs:408-419. "Short to long" with no target does nothing, and the picture that held that index stays. Normally it is flagged lost by then. Cure: free the index either way.

**L7. `broken_link_flag` and `exact_match_flag` are not read.** h4/decoder.rs:1037-1040. Behind a spliced entry with a broken link, the leading pictures predict from another scene and are shown as good. As before this range.

**L8. Two of the three changed size tests hold less than before** (question 4).

**L9. A doc comment is on the wrong test.** ht/lost_pictures.rs:346. "Every picture torn: ..." stands over `a_refusal_of_work_stands_before_a_broken_unit`; it belongs to `a_film_torn_all_through_has_an_end` (:368).

## The questions

**1. Safety, place by place.**

| Place | What happens now | Where |
|---|---|---|
| Reordering to an absent picture | `NO_REF` (usize::MAX) in the list; the inner loop skips it before it indexes | h4/dpb.rs:301-309, :322 |
| More commands than places | refused; 67 commands at most, lists of 33 | dpb.rs:286, ps.rs:742 |
| A block takes `NO_REF` or an index past the list | `get`, then `ABSENT` or an error | inter.rs:109-110 |
| Lost picture with `over` | its planes and motion were filled at birth (0 / 128, -1), and sizes agree, since a new size clears the buffer | picture.rs:198-202, decoder.rs:477-482 |
| Inferred frame | never read for prediction any more; `source()` has real planes | inter.rs:111-115 |
| Direct, spatial | needs list 1 entry 0 through `ref_pic`; length asked before the index | inter.rs:151-156, :194 |
| Direct, temporal | the co-located reference not in list 0 is `ABSENT` | inter.rs:206-219 |
| Implicit weights | distance 0 gives `None`, no division | inter.rs:461-469 |
| Explicit weights | index held to 31 | inter.rs:334 |
| MMCO on absent pictures | ignored (L6) | dpb.rs:397-420 |
| Gap, both ways | 16 inferred frames at most, one set of samples, charged | decoder.rs:534-574 |
| Too many references | the sliding window runs until they fit | dpb.rs:361-370, :455 |
| Fields, MBAFF | refused by name; no lost field of a pair exists | ps.rs:658-665 |
| Order counts | i64, refused past 32 bits | dpb.rs:50-118 |
| Output | a lost picture is never output; the buffer cannot wedge, since `bump` answering false breaks the loop; the order can go backwards (M1, L3) | decoder.rs:641, dpb.rs:500-506 |
| Loops | H1 | |

**2. Correctness of "lost".**
- It propagates: a lost picture is stored with `lost` (decoder.rs:603, :642), and P skip, direct, implicit and explicit references all go through `ref_pic`. An IDR, or a picture that takes nothing, ends it.
- Marked good though wrong: M2, M5 and in rare cases L1. Also: damage that still parses to a whole picture is shown as good. No decoder can see that from the syntax alone.
- Deblocking and intra prediction stay inside the picture: fine.
- False losses: M3, M4, M5. Long-term references without MMCO 5 look right. An allowed gap in a P-only film loses only what takes an inferred frame, as it should.
- Recovery: a count of 0 is left to the picture itself (right for an I picture). A torn reference picture before the named one cancels the wait for it: right. Too early: M2.

**3. Dropping all references.**
- `lose(true)` lets all that waits go out, then marks the held ones lost. They leave through the sliding window or the next IDR, so what is held stays within the buffer's size.
- Old good pictures are shown once, in order. A forbidden gap does not flush (L3).
- The count is one an access unit (L5 apart). `recovery` (L1) and `entry` (L2) are the state that leaks.

**4. The three expectations in sizes_h264.rs.**

| Test | Before | Now | Judgement |
|---|---|---|---|
| `a_small_picture_is_answered` :66 | 1 frame shown, half a picture | 0 frames, 1 lost | a true consequence, but weaker as a control: a refused header gives the same numbers. Assert the error's words too |
| `a_frame_number_under_another_count_is_answered` :232 | Ok | an error that is no refusal | a true consequence; any parse error would satisfy it. Assert that the error is "a picture it needs is lost" |
| `a_gap_is_one_picture_however_long` :256-258 | 3 frames, two of them blank | 1 frame, 2 lost | a true consequence; the memory bound is still pinned |

**5. Tests.** By reading, all ten go red without the cures: each asserts a count, a picture not shown or an error order that 40b0fd397 did not give. `ht/mutated.rs` damages films only through `decode_nal`, so the new sample and Annex B roads (`Holds`, `lose`) get no random damage.

The five most valuable missing ones:
1. A large picture all but whole, then a megabyte of unreadable slices, against a clock (H1).
2. A torn non-reference B with the buffer full of references: order and count (M1).
3. Intra refresh with non-reference pictures, and a `reset` followed by a refresh point (M2, M4).
4. Long-term references and MMCO 5 with a loss, and direct mode, spatial and temporal, whose co-located picture is lost or absent (M3, M5). Weighted and implicit prediction may ride along.
5. STRIA.ELF's run over a film with its first, a middle and its last picture torn: count, hold, end (H2).

**6. The callers.**
- gneiss_pal: a loss is `Ok(None)` or an earlier picture, and the count rises (gp/h264.rs:115-120). An empty packet goes through the core and costs nothing. The end after 600 is an error, as for HEVC.
- Host Stria: preview, render, export and still share `Vid`, which holds the last picture. If the first is lost it shows black of the stream's own size (st/nle/mod.rs:540-545): no crash, but not "the previous picture", since there is none. The person is told in the export line, the still's words and the message row; the test at handlers/stria/tests/lost_pictures.rs:145 covers render, Player, preview and still, not an export.
- Thumbnails (handlers/matrix/src/thumbs.rs:213-215) read the count: fine. STRIA.ELF's poster does not, but it can only show a good picture.
- STRIA.ELF: H2.

**7. The HEVC edits.** hevc_core/src/decoder.rs:377-378 calls the shared `annexb_stray` for the two conditions it had in line; the refused-budget case keeps its old answer. nal.rs:13 exports it. No change of behaviour by reading. A chunk without units is walked twice.

**8. Guarded files.** Not touched. None of the 18 paths contains player.rs, keymap.rs, una-abi, drivers/xhci/mod.rs, quartzite, bandy or video/text.rs.

## Only READ, and not read

- Read: the whole diff; h4/decoder.rs, h4/dpb.rs and h4/inter.rs whole; the slice header parser; h4/picture.rs from line 60; the splitter in h4/nal.rs; the adapter; `VDec`, the edit's `Film` and `ahead.rs` in part; `Vid`, `DecodeSwap`; `show`; the new tests and the changed ones.
- Not read: the text of the Recommendation; most of h4/mb.rs and the CABAC tables; deblocking; the conformance vectors and any log of them. Whether it builds or the tests pass I cannot say.

## Open points

1. SR11081: try M3 first.
2. M4 and H264-ENTRY-AT-REFRESH are one question: may a film be shown, or silently waited for, from a refresh point on?
3. A film with one IDR and no recovery points still ends 600 pictures after a loss. Stated by the author.
4. H1's seconds are an estimate; a clock on test 1 above would settle them.
5. M2, M4, M5 and the full-buffer case in M1 lean on what I remember of the standard and of x264.
