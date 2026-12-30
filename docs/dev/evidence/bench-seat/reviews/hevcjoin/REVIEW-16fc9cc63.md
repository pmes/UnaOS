# Review of exec-hevcjoin 16fc9cc63 (delta f8e1a5065..16fc9cc63, 3 commits, SR10870 and SR10871)

By reading, by SHA. Nothing was built, run or tested.
Paths: `hv/` = unaos/libs/media/hevc_core/src, `ht/` = unaos/libs/media/hevc_core/tests, `gp/` = libs/gneiss_pal.

## Verdict

**The branch may be closed at 16fc9cc63: yes.** No HIGH. One MEDIUM, older than the delta and outside the rule it states. Four LOW.

## Findings

**H31, MEDIUM, older. hv/decoder.rs:709: a picture with blocks missing is dropped only if a unit FAILED while it was open. With no failure it is still filtered, stored, shown and referred to with a hole.**
Roads, all with `torn` = None:
- The second slice never comes: lost in transport, or its NAL type damaged into a reserved one (:474 answers Ok). Nobody gets an error.
- A slice address that skips blocks. No error.
- A new first slice, AUD, EOS, end of sample or flush after half a picture. No error.
- A GOOD VPS or SPS between two slices (:435, :441). The half picture is stored at once; only then does the second slice answer "slice segment without its picture's first segment" (:525). This is the ledger's symptom with a good set in place of a broken one.
- A refused, unread first slice of the next picture (:388-390) takes the picture before it as "whole" without asking `is_whole`.
The hole is samples of 0, not uninitialised memory (hv/picture.rs:153, `vec![fill; ..]`): a wrong picture, not a disclosure.
A HEIC with a missing slice comes back as a good photograph (gp/src/dsp/image.rs:359-366).
The delta's words ("among whose units one failed") are kept, so this does not hold the branch. It needs a ledger line, and a decision: drop, or show and tell.

**H32, LOW, new. hv/decoder.rs:262: `Err(lost.unwrap_or(e))` lets an earlier picture's loss hide a later `Refused(Work | Stopped)`.**
Chunk: the torn picture's loss is `Invalid`; the loop reads on; a later unit is refused for work. The caller is told `Invalid`. gneiss_pal then says Corrupt and not Heavy (gp/src/dsp/video/hevc.rs:28-34, video.rs:106-111). `decode_sample` gives Work and Stopped the first place (:281-283). On the same line, a loss `l` met by the very unit that fails is dropped without a word.

**H33, LOW, new. hv/decoder.rs:264: a loss for Work or Stopped at a picture's end no longer ends the chunk.** The next unit asks the budget again, so the work stays bounded, but `decode_sample` stops there and this does not.

**H34, LOW, older (H25 / H19). gp/src/dsp/video/hevc.rs:81-87: `flush` still never asks `take_lost`.** The new loss does not come out there: `decode` ends each access unit and asks first (:72-73).

**H35, LOW. The tests leave roads out:** a broken unit as the LAST of a chunk with the other slice in the next chunk (the reason for `i + 1 < units.len()`); a torn picture ended by AUD or EOS; a hole at a skipped address; H32's order of errors; a later P picture that refers to a dropped one.

H27 of the last review is answered: a loss inside `make_room` is an `l` with `r` Ok, and the later slices are read.

## 1. The rule

How it knows: a map, not a count. `ctb_slice` has one entry a block, NO_SLICE at the start (hv/picture.rs:160), written at each block's start (hv/ctu.rs:178). `is_whole` asks that every entry is written (:56-58). Overlapping slices write the same entry twice and cannot hide a hole. An entry is written before its block is decoded, but any error inside a slice drops the picture (:687-689), so no half-decoded block is counted. The address is held under the picture's size (hv/slice.rs:207).

| the picture ends short by | what happens |
|---|---|
| an erring unit between slices, `decode_annexb`, not the last unit | dropped (:256); its error is the call's |
| the same, last unit of the chunk | kept open, torn; judged at its end |
| the same, `decode_nal` or `decode_sample` | read on; at its end dropped if a block is missing, else kept |
| a broken VPS or SPS | torn, then ended (:486-490): dropped if short |
| a slice that errs in its header or data | dropped at once (:528, :534, :644, :649, :673, :688) |
| a slice that errs before its header (empty, no PPS id, forbidden bit) | torn; as an erring unit |
| a slice refused by the budget | dropped (:392) |
| new first slice, AUD, EOS, end of sample, flush, no failure before | OUTPUT WITH A HOLE (H31) |
| a good VPS or SPS in the middle | OUTPUT WITH A HOLE (H31) |
| a good PPS in the middle | nothing: the picture has its own copy (:633) |
| an address that skips blocks | OUTPUT WITH A HOLE (H31) |
| `make_room` evicting | an old frame is lost and told; the picture under decoding is untouched |

"Its bound" (:481) is the size of the kept error: `Error` is a `&'static str` or a `Refused` (hv/lib.rs:120-130), so the clone holds no buffer. The words are right. Only the first error is kept.
Cost: `is_whole` walks the map once at a picture's end, and once for the error that ends a chunk. Not a multiplier.

## 2. References to a dropped picture

It never enters the DPB. A later picture that names it gets a generated one (hv/dpb.rs:173-176, :190-193, budget asked first), filled with grey and then copied from the nearest held picture if the shape fits (hv/dpb.rs:384-396). It is noted in `generated`. No uninitialised memory. The dependents are shown, concealed, not dropped: the older policy.

## 3. `take_lost`

It is an `Option`, not a count: no overflow, and several losses in one call are told as one. `reset` clears it, `set_budget` takes it.
Callers in the tree: gneiss_pal hevc.rs `decode` asks (Annex B) or gets it as the answer (samples); image.rs:361 asks after its flush; hevc.rs `flush` does not (H34). Stria's kernel program has no HEVC in the part read. play-check's uses are tests of whole pictures.

## 4. Conformant streams

By reading, none loses a picture. `torn` needs a unit that answered an error, and even then a full map keeps the picture. Dependent segments, tiles and wavefront rows all pass through `start_ctb`; the map is by raster address, so the tile order does not matter. The end bit on the last block returns Ok before the "past the last CTB" check (hv/ctu.rs:253-259). Units of other layers return Ok before they are parsed (:410).

## 5. The new test

- Red on the old code by construction: the old `finish_picture` stored the half picture, so `shown` would be [0, 1] and not [1], for all three kinds.
- The stream is right by reading: 32 by 32 with blocks of 16 gives four; the second slice has address 2 in 2 bits and no dependent flag, which the PPS has off; each slice writes two blocks, end bit 0 then 1. Type 1 with no IDR before it is not a conformant start, but the decoder takes it.
- `[0x80]` is a broken VPS (reserved bits not 0xffff). For SPS and PPS it relies on the reader's answer past the end, which I did not follow.
- The last case (whole picture, broken set, more units) guards the keep; it is not a red one.

## 6. The test change in tiles_heic.rs

No assertion is weakened or lost. The two 8,192-side decodes have tests of their own, with the same rooms and sizes. The row-more case keeps its 20 s and 32 MB. `within` runs the child by the test's name, and the name given matches the function in each. The new decodes have no clock: a hang there is caught by nobody but the runner.

## 7. The rest

No new `unsafe`, `unwrap`, index or unchecked sum in shipped lines. `i + 1` is of a list's index. The list of units in `decode_annexb` is as before.

## Not read

- The Recommendation; any stream; the 15 streams' and rext's runs; the builder's logs.
- hv/ deblock, SAO beyond its NO_SLICE lines, inter, intra, palette, transform, sei; the forward concealment; most of slice.rs and ps.rs.
- The bit reader past its end; budget_core's bodies; Facet and Stria's handler above gneiss_pal.
- The rest of LEDGER.md, LAWS.md, and the buffers gate's own rule. Whether it builds.
