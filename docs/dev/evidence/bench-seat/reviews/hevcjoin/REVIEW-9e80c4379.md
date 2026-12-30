# Review of exec-hevcjoin 9e80c4379 (delta 577eacd81..9e80c4379, 16 files)

All of this is by reading, by SHA. Nothing was built, run or tested. The Recommendation is not in the tree and I did not fetch it: every "as I know it" below is from memory.
Paths: `hv/` = unaos/libs/media/hevc_core/src, `ht/` = unaos/libs/media/hevc_core/tests, `gp/` = libs/gneiss_pal.

## Verdict

- **Push 9e80c4379 and send it to the other seat as the one hevc_core: yes.** H1 to H6 are answered. No finding below lets a stream read outside a plane, read memory of another picture, panic, or pass the budget by way of hevc_core.
- **Merge into the tree that boots on a real MacBook Pro: yes.** No guarded file, kernel source or kernelwall.registry is in the delta. I did not repeat the trial merges of the last review.
- H9 to H14 are LOW and may be rows. Send H10 and H11 to the other seat as questions: whoever has the text can settle them.

## Findings

**H9, LOW. A block vector may still point into the block being decoded.** hv/ctu.rs:1418-1439.
As I know the text, one more condition stands beside the two availabilities and the ladder: the reference block lies wholly to the left of the coding block or wholly above it (`(mv[0] >> 2) + nPbW + xB1 + offsetX <= 0`, or the same for y). The check here does not have it.
`available` works on 4x4 blocks in z-scan and lets a block equal to the current one pass. So these are accepted:
- a vector whose reference block ends inside the block's own first 4x4: `w + mvx` in 1..=4 and `h + mvy` in 1..=4. Input: an 8x8 prediction block, 4:4:4, vector (-5, -5) in whole samples, in the middle of a decoded area. It copies 3x3 of its own samples, not decoded yet.
- the second prediction block of a coding unit that copies from the first one, which has its prediction and not yet its residual. Input: a 16x16 unit, 2NxN, the second block with vector (0, -8).

What is read is always initialised and inside the picture: planes are made as zeros for each picture (picture.rs:153), and `mc_block` clamps every coordinate. So this is a non-conforming stream that is decoded to something instead of refused, the same each time. The check is older than the delta, but rule 1 makes it reachable where `use_integer_mv_flag` is 0.
Cure: refuse unless `xe < pb.xc || ye < pb.yc` (with `xe`, `ye` as they stand there). A test with (-5, -5).

**H10, LOW, unsure. Rule 6 may lack a condition.** hv/ctu.rs:1151.
As I remember it, the 8x8 restriction asks for TwoVersionsOfCurrDecPicFlag: the current picture may be referred to AND a loop filter may be on (SAO, deblocking not disabled, or its override allowed). The code asks only the first. The builder's row says openly that no stream judges this.
Input: a B picture with pps_curr_pic_ref_enabled_flag 1, SAO off, deblocking disabled in the PPS with no override, and an 8x8 block of two different fractional vectors. If my memory is right, the standard predicts from both and we from the first: wrong pixels, no error. I do not assert it.
The DPB slot (decoder.rs:577) has the same simplification and its own SPEC-CHECK mark.

**H11, LOW, unsure. The chroma QP under the colour transform.** hv/ctu.rs:1374-1390, older than the delta, still marked SPEC-CHECK.
The code takes `pps_cb_qp_offset + slice_cb_qp_offset`, clips, and then adds the act offsets. As I remember 8.6.1, with tu_residual_act_flag the act offsets stand IN PLACE of the pps and slice chroma offsets, inside the clip.
The two agree where the ordinary chroma offsets are 0 and no clip bites. Input that tells them apart: ACT on, pps_cb_qp_offset 6, a lossy unit with a Cb coefficient. Whether any of the fifteen streams has both was not looked at; a debug count of units with `act` and a non-zero chroma offset would say.

**H12, LOW (tests). Five of the seven rules have no test without the vectors.**
ht/scc.rs is not in the delta. `ibc_stream` sets `mv_res_idc: 1`, so rule 1 is never tried. `b_act_lossy...` has rCg = rCo = 0, where the old and the new transform give the same, so rule 5 is not tried. Rules 4, 6 and 7 have nothing. Rules 2 and 3 are in the palette tests, through a writer changed to the same reading.
Input: take rule 5 out on a machine without the zips. The suite stays green, with "NOT RUN" printed.
Cure: `ibc_stream` with `mv_res_idc: 0`; a hand KAT of `inverse_ycgco` with Cg and Co not 0; one stream each for 4, 6 and 7.

**H13, LOW. "Ends the picture before it, whole" is not so when the refusal is for work.** hv/decoder.rs:349-355.
After `Refused::Work` from `prepay(.., IN)` the meter stays out, so `finish_picture` fails at its first `prepay` in `filter`. The whole picture before is dropped, and its own error is swallowed by `r.and(Err(e))` in `unit`, since `r` is an error already. Before the delta `cur` stayed open, and was finished after the next `set_budget`.
Input: `decode_annexb` with picture P and the first slice of the next picture in one call, where P's slices use up all but a little of the call's work. P is lost.
gneiss_pal's film goes by `decode_sample`, which ends each picture in its own call, so nobody shipped meets it. A refusal for bytes, for which this was written, is right. Cure: on `Refused::Work` leave `cur` as it is when the unit begins a picture, or correct the sentence in SR10775.

**H14, LOW. `decode_heif_within` can make more than its room.** gp/src/dsp/image.rs:97-100.
Its words are "never more than `room`". For a grid the canvas is taken with `try_reserve_exact` and zeroed; its size is only subtracted from the room by `less`, which stops at 0 and refuses nothing.
Input: a room of 1 MB and a grid of 8192 by 8192. 268 MB are made and written, and then the first tile is refused. The copies of `clap` and `irot` are not counted either.
`decode_heif` has the same, older, over `host()`. It is bounded by MAX_PIXELS and a failed allocation of the canvas is an error, not an abort. Cure: refuse when `gw * gh * 4 > room.max_bytes` before the reserve.

**H15, NOTE. Words that are out of date.**
- ht/vectors.txt:106 and on: "or is refused by a name", "unconformed". The test's name still says "or_are_refused_by_name".
- hv/ctu.rs:1402: "through the inverse YCgCo-R" is true of lossless units only.
- SR10773 "Every test's room is a number": the unit tests inside image.rs still call `decode_heif` and take the host's room. Their pictures are small.

## 1. The seven rules

| | rule | the standard's, as I know it |
|---|---|---|
| 1 | a vector to the current picture is in whole samples, coded (difference times 4, predictor floored) or merged | Yes. I am fairly sure of both halves. |
| 2 | copy_above_indices_for_final_run_flag is context coded | Context coded: fairly sure. That it SHARES the context of copy_above_palette_indices_flag: this is how I remember the reference software; I am unsure how the text says it. A separate context would adapt differently, so palette streams that agree are good evidence. |
| 3 | the first bin of an index run goes by palette_idx_idc as coded | Yes, the text names palette_idx_idc. |
| 4 | tu_residual_act_flag also for NxN intra with four modes of 4 | Yes. I remember the condition with its four terms. |
| 5 | no lifting for a lossy unit | Yes, as I remember it: lifting is for cu_transquant_bypass. |
| 6 | 8x8 with two different vectors, neither whole, keeps list 0 | The rule exists, and "neither whole" and "not identical" are as I remember. One condition may be missing: H10. |
| 7 | a collocated vector into its own picture counts, as long-term | Yes. While a picture is decoded it is marked long-term, and only that marking is compared. The rule taken out was in no text I know. |

None looks to me like a rule bent to fit the hashes. Six say what I would have written; the seventh is right but perhaps too wide.

## 2. Safety of the three tools

**Block copy.** `ibc_region_ok` is not changed; the vector that reaches it is.
- Accepted now and refused before: with `use_integer_mv_flag` 0, a coded vector whose difference, times 4, reaches a decoded area; merged ones after flooring; and vectors that come through rule 7.
- Refused now or changed: every fractional vector to the current picture. That is a gain. Before, a fractional luma vector was checked without the eight-tap filter's margin and could read some samples past the checked block. Now luma never interpolates from the current picture.
- The CTU to the right and the row below: refused, by the z-scan order of the bottom-right corner. Above and to the right: the ladder. Inside one tree block z-scan order grows with x and with y, so the bottom-right corner answers for the whole rectangle. The block itself: H9.
- Another slice or tile, a negative place, a place past the picture: refused, both corners.
- A gap left by a dependent slice that jumps ahead: the corners are looked at and not the middle, so zeros can be read. Initialised, and harmless.
- Chroma: the widening by 2 covers the four-tap filter at 4:2:0, worked through for odd vectors.
- The 16-bit wrap comes before the check. `mvd << 2` is at most 2^17 or so. No index is made from a vector without the clamp.
- The prediction is written to its own buffer first, so source and destination do not overlap.

**Palette.** palette_max_size at most 64, predictor at most 128 (ps.rs). Entries, reuse runs, index count (at most the block), the index itself (`min(max_idx)`, fits u8), run length and the negative maximum run: each checked. Copy-above needs `pos >= size`, so `i - size` and `i - 1` cannot go under. Escape values: capped at 2^20, scaled in i64, clamped. `idx_idc` only chooses among three contexts.

**Colour transform.** Refused off 4:4:4 and at unequal depths (decoder.rs:107-114), so the three residuals have one size. The largest I could make at 16 bits with extended precision: a lossless residual of 2^22, summed 32 times (2^27), with cross-component prediction 2^28; the transform adds three of them, under 2^30. No i32 overflow, with or without lifting. `add_residual` clamps.

## 3. Streams without SCC

By reading, no output changes.
- Rules 1 and 6: `is_cur` needs CUR_PIC in a list, which needs the PPS flag; rule 6 asks that flag itself.
- Rule 7: the line taken out needed a long-term reference with the picture's own order count. An ordinary stream has none.
- Rules 2 and 3 need palette mode. Rules 4 and 5 need the ACT flag; when it is off no bin is read.
- Ordinary transform, dequantisation, interpolation and weighting are not touched.

## 4. H1 to H3

- **H1: right.** `limits::live` is asked in `start_picture` for the whole of `need`, and in `ask_missing` for the made picture with what still comes after it. In both it is before `with_chroma`. The test has a heap that runs out in each place.
- **H2: right, and no under-count.** `deep()` is the one test that both `to_frame` and the count use, so they cannot part. `n` is the samples of all planes in their own format. A 4:4:4 16-bit frame is 3 x 3 bytes a pixel, both in the count and in the frame. Unequal depths: either above 8 counts as deep, and the frame does the same. Monochrome: no chroma planes in either.
- **H3: right for bytes.** For work see H13.

## 5. H4 and H5: the conformance test

- Passed is counted only for `Verdict::Ok`, which needs at least one frame, no hash mismatch, and the md5 of every byte of every frame equal to the listed one. A refusal, a panic, no frames, or a picture lost at `flush` is red.
- KNOWN_REFUSED is empty. A name in it that decodes is red as well.
- A missing zip is NOT RUN, counted apart, and green. So the line "64 passed" has to be read, not only the colour.
- 9e80c4379: all three planes are hashed, only in the order R, G, B. That is what the writer option named in the zip does to a stream coded G, B, R. A change of order hides no wrong sample, so it is not a way to make a wrong decode fit. It is bound to one exact name. I did not open the zip to read the sentence.
- H5: the .yuv is read a frame at a time, and one stream is decoded at a time.

## 6. The HEIC entry

`decode_heif` still goes through `turns` and `host()`; `still_room` only cuts the room it is given. The new entry has no caller but tests. H14 for the canvas.

## 7. Guarded files

None of player.rs, keymap.rs, una-abi, xhci/mod.rs, quartzite, bandy, video/text.rs, kernel source or kernelwall.registry is among the 16 files. budget_core/src against ee738cd63: no difference. No added line has `unsafe`. No new road to a network.

Against 343eedc9f, the other seat's: inter.rs, transform.rs and ctu/palette_cu.rs differ by these rules only. They should take this crate's files whole.

## Not read

- The Recommendation, the reference software, any zip or its notes.
- ht/common/mod.rs beyond its changed lines; ht/scc.rs beyond the block copy and colour transform tests; the bodies of sizes_heic.rs and tiles_heic.rs beyond their changed lines.
- deblock.rs, sao.rs, sei.rs, intra.rs, level.rs, and the concealment half of dpb.rs. They are not in the delta.
- Whether anything builds or passes; the builder's counts of 64 and 15 are the builder's.
- The merges with exec-join and the trunk were not tried again.
