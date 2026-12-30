# Review of exec-hevcjoin cf58f4990 (delta 9e80c4379..cf58f4990, 8 commits, 10 files)

By reading, by SHA. Nothing was built, run or tested. The Recommendation was not at hand: what is said of it is from memory.
Paths: `hv/` = unaos/libs/media/hevc_core/src, `ht/` = unaos/libs/media/hevc_core/tests, `gp/` = libs/gneiss_pal.

## Verdict

- **Push: yes. Merge into the boot tree: yes.** Nothing HIGH or MEDIUM found. Three LOW findings, all fit for rows.
- H9, H13 (for work) and H14 are answered in the code. H10 and H11 are answered as I remember the text; they still want the text.

## Findings

**H16, LOW. A flush while a whole picture waits puts pictures out of order, and says nothing of the one kept.** hv/decoder.rs:280-284, 660-663.
`flush` calls `finish_picture`, which returns early when the work is out, and then `bump_all` empties the DPB all the same.
Sequence: pictures of order 0, 4 and 2 are decoded, 4 waits in the DPB, 2 is whole and not ended; the next picture's first slice is refused for work.
`flush()` gives 0 and 4. After `set_budget` the next unit ends picture 2, and it comes out after 4.
If the caller stops after that flush, picture 2 never comes and `take_lost()` is None (the test at ht/budget_hevc.rs asserts that None). The decode call itself did answer `Refused(Work)`, so the caller was told once.
Before the delta picture 2 was dropped. Cure: in `flush`, either do not bump while `whole` is still set, or drop the picture and set `lost`. `end_access_unit` does not bump and is right as it is.

**H17, LOW (tests). Two of the three filter terms of `two_versions` have no test.** hv/ps.rs:905-908; ht/scc.rs, tests `i_` and `m_`.
Both tests turn only `pps_deblocking_filter_disabled_flag`. The kit writes the override flag as 0 whenever deblocking is disabled (ht/common/mod.rs, PPS writer), and no SCC test sets SAO.
Take `sample_adaptive_offset_enabled_flag` or `deblocking_filter_override_enabled_flag` out of the function: the suite stays green, by reading.
Cure: `m_` twice more, with deblocking disabled and SAO on, and with deblocking disabled and the override allowed.

**H18, LOW (tests). `r_` tries only half of the rule it is named for.** ht/scc.rs, test `r_`; hv/ctu.rs:1386-1391.
It sets the PPS's Cb offsets at QP 26. Not tried: Cr, the slice's ordinary offsets, the slice's act offsets for chroma, and "inside the clip".
Put the act offsets back after the clip, but still in place of the ordinary ones: `r_` stays green. Input that tells: QpY 51 and an act offset of +6 (51 inside the clip, 57 after it).

**Notes, no action needed.**
- A stop (`Refused::Stopped`) at the next picture's first slice still drops the whole picture before it; only a refusal for work keeps it. The caller has gone away in that case.
- A new budget that is itself too small for the filters loses the kept picture, with an error. A half-filtered picture cannot be taken up again, so that is right.
- `k_` has no opposite case: NxN with one chroma mode other than 4, where the flag must not be read.

## 1. House rules

- The changed lines add no `unsafe`, no loop, no index from the stream and no new allocation.
- `act_qp_offset[c]`: c is 0 to 2 in arrays of 3. PPS and slice act offsets are each held to -12..12 at parse, so the sum cannot wrap; the chroma QP ends in 0..51+off.
- `xe`, `ye` in the new check are the values already used by the line above it.
- `gw * gh * 4`: `heic_dims` has held both sides and the product before it.

## 2. `two_versions` and the DPB

**No slot can be missing.** There is no table of slots.
- `Dpb::pics` is a Vec, and the picture under decoding is not in it: it is `Decoder::cur` until `store`. Block copy reads `cur.pic` through the marker `CUR_PIC` (hv/inter.rs:482), never through an index into the DPB.
- `CUR_PIC` is put into the lists by `with_curr`, which still asks the PPS flag alone (hv/decoder.rs:582). That is right: it is another question.
- The function's one effect on the DPB is the number given to `make_room` (hv/decoder.rs:586). With filters off, one more older picture may stay before a bump. It changes when a picture goes out.
- Reference indices are looked up by picture order after `make_room`, for each slice, so a bump cannot leave a stale one.
- `make_room` cannot loop for ever: each turn outputs a picture or breaks. A limit of 0 is guarded by `is_empty`.
- Memory: `start_picture` asks for the bytes really held plus the new picture, not for a count of slots. One more picture held is counted.

**Reading the half-written picture.** Not changed. Both filters run in `finish_picture`, after every slice, whatever the flags say. So block copy sees unfiltered samples in every case. `ibc_region_ok` guards it in every case too.
The 8x8 rule touches only blocks whose two vectors are both fractional. Vectors to the current picture are whole, so the blocks now predicted from both lists never read the current picture.

**PPS and SPS alone, and slices that differ.** This is right. A slice can only have less than the PPS and SPS allow:
- SAO in a slice needs the SPS flag.
- Deblocking in a slice needs the PPS not to disable it, or the override to be allowed. Both are terms of the function.
- So where it says false, no slice can filter. Where it says true and every slice turns its filters off, the answer stays true, as I remember the definition: it is one value for the picture.

**A PPS that changes.** The picture keeps its own copy of PPS and SPS from its first slice. Another PPS id in a later slice is refused and the picture dropped. The same id sent again in mid-picture changes only later pictures.

## 3. A block is not copied from itself

- The check is `xe < xc || ye < yc`, with the chroma widening in `xe` and `ye`. This is the condition as I remember it, term by term.
- It uses the coding unit's corner, not the prediction block's, so the second half may not copy from the first.
- Not yet decoded area, the next tree block, outside the picture, another slice or tile: refused by the two corner tests and the ladder, as before.
- Still open from the last review, harmless: only corners are looked at, so a hole left by a slice that jumps ahead can be read in the middle. It holds zeros.
- Constrained intra prediction: the check does not ask it. I remember no such condition for block copy, and am not sure.

## 4. The two asks

**The whole picture.**
- `whole` is set only when a first slice was refused unread; it is cleared by `reset`, and by `finish_picture` unless it returns early.
- `prepay(0, 0)` does no work and answers `Work` only when the meter is out.
- Work out is latched until `set_budget`, and every entry begins with `begin`, which refuses. So no later slice can reach the kept picture before it is ended. `nal` ends it first of all, so the refused picture's other slices are not added to it.
- The filters, the hash and SAO's copy ask before they work, as before. The kept picture stays in `held_bytes`.
- The one gap is `flush`: H16.

**The canvas.** Asked before the reserve, for whole and halved grids; the refusal returns before anything is made. No good picture is lost by it: a room that small went to 0 bytes before, and the first tile was refused. `clap` and `irot` copies are still not counted, and the row says so.

## 5. The tests

By reading, each of these goes red with its rule out: `i_` (deblocking term), `j_`, `k_`, `l_`, `m_`, `n_`, `o_`, `p_`, `r_` (replacement against addition), the budget test and the canvas test.
- `l_` guards itself: it asserts Cg > 1, without which lifting would give the same.
- `m_` checks both sides, and compares with a stream of one vector, not with a copied formula.
- `o_` and `p_` pass the old corner tests and the ladder, so only the new line refuses them.
- `q_` depends on the adaptation of a context; I followed the idea and not every bin.
- They pin a reading. For the two recalled rules nothing here says the reading is right, and the rows say so.

## From memory of the standard

- TwoVersionsOfCurrDecPicFlag: the PPS flag, and SAO in the SPS or deblocking not disabled in the PPS or its override allowed. Fairly sure.
- That the 8x8 restriction asks this flag. Fairly sure.
- That the DPB fullness test takes one off by the same flag. Less sure; it moves output time only.
- Chroma under the colour transform: act offsets in place of the PPS and slice ones, inside the clip, CuQpOffset kept. Fairly sure. +5, +5, +3 as coded: sure.
- Luma: the code has a floor of 0 and no ceiling. I am not sure whether the text also has a ceiling of 51 + QpBdOffset. Older than the delta; ask it when someone has the text.
- The "not from itself" condition: fairly sure.

## Not read

- The Recommendation, the reference software, any conformance stream. The builder's 15 of 15 and its counts are the builder's.
- intra.rs, transform.rs, sei.rs, most of deblock.rs, level.rs and limits.rs; the merge and AMVP code in inter.rs; most of palette_cu.rs.
- The CABAC encoder of the test kit, and older tests except where the delta calls them.
- Whether it builds. No trial merge was made.
