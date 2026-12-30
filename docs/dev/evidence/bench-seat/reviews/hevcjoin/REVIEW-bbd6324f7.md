# Review of exec-hevcjoin bbd6324f7 (delta 16fc9cc63..bbd6324f7, 2 commits, SR10872 and SR10873)

By reading, by SHA. Nothing was built, run or tested.
Paths: `hv/` = unaos/libs/media/hevc_core/src, `ht/` = unaos/libs/media/hevc_core/tests, `gp/` = libs/gneiss_pal/src/dsp, `st/` = handlers/stria/src.

## Verdict

**The branch may be CLOSED at bbd6324f7: yes.** No HIGH. One MEDIUM, older, outside the letter of the rule. Four LOW. H31 is answered; H32 is answered for the case it named, with a small rest (H42).

## Findings

**H41, MEDIUM, older. hv/decoder.rs:526-540: slices of two pictures can fill one map, and the mix is stored as whole.**
A later slice goes to whatever picture is open. Nothing holds its `slice_pic_order_cnt_lsb` to the open picture's, and nothing refuses an address whose block is already there (hv/ctu.rs:178 writes over it; hv/slice.rs:206-209 checks only the size).
- Picture A lost its last slice, B lost its first: A's top and B's bottom make a full map. One picture is shown, and nobody hears of a loss.
- A is whole, B lost its first slice: B's later slices are decoded over A.
Reach: only where nothing ends A between them (no delimiter, no end of sample or access unit). `decode_sample` and gneiss_pal end the picture at every packet (gp/video/hevc.rs:69-72), so it needs direct `decode_annexb` / `decode_nal` use, or one packet that holds several pictures.
The map is full, so the rule as ordered is kept. It wants a ledger line. Cure: drop the picture when a later independent slice's POC bits differ, or when a segment writes a block that is already written.

**H42, LOW, the rest of H32. hv/decoder.rs:263-266 and :376: a picture's loss for Work or Stopped is still hidden by the error of the very unit that ended it.**
Road: a whole picture, then a BROKEN VPS or SPS. `ends_before` (:488-492) runs the filters; they run out of work; `lost` = Work. The unit answers `Invalid`.
- `decode_annexb` takes `l` at :263 and drops it at :265.
- `unit` answers `r.and(Err(e))` (:376): the `Invalid` wins. In `decode_sample` a later unit is refused for work and puts it right; if the set was the last unit, nothing does.
- gneiss_pal cannot mend it (gp/video/hevc.rs:74): the loss is already taken.
The person is told "corrupt" and not "heavy". The work stays bounded. Cure: `first(first(lost, l).err(), Some(e))` at :265, and `first(r.err(), l)` in `unit`.

**H43, LOW, new. st/nle/mod.rs:539-541: a picture lost at the stream's end is a log line only.**
The run then ends as a good one, so an export can finish short of a picture with no word to the person. budget_core says of its own words "for a log, never for a person" (budget_core/src/lib.rs:344). A packet that is too heavy in mid-stream gives `again` (st/decode_swap.rs:102-105), so the last picture stands; the tail has not even that. The log is better than before, and it is the house's way for Heavy. The caller should carry a count of lost pictures to the export's end. Owed, not a stop.
Several losses in one flush are told as one (`Option`; hv/out.rs:44 and hv/decoder.rs:200).

**H44, LOW, new consequence. A hole in mid-stream is now an error of the packet, and ends Stria's run.**
`decode_sample` answers `Invalid`, gneiss_pal says Corrupt, st/decode_swap.rs:121 passes it on, st/nle/mod.rs:519 makes it `RenderError::Decode`. Before, such a film played with a black patch. A slice that failed to decode already did this, so it is consistent, but more damaged films stop now. The owner of Stria should know it.

**H45, LOW. Tests leave out:** a picture with dependent segments, tiles or wavefronts under the new rule; a size that the block does not divide; Stopped; H41; H42.

## 1. Where a picture ends

There is one store, `finish_picture` (hv/decoder.rs:711-733, `dpb.store` at :732), and it asks `is_whole` first, with no condition before it.

| the end | place | short picture |
|---|---|---|
| a new first slice | :499-500 | dropped |
| a VPS or SPS, good or broken | :437, :443, :490 | dropped |
| a delimiter | :455 | dropped |
| end of sequence or stream | :459, before `bump_all` | dropped |
| end of access unit, of a sample | :301, :294 | dropped |
| flush | :309, before `bump_all` | dropped |
| the next first slice refused unread | :390-392 | dropped (`whole` is set, but the map is asked first) |
| a picture that waited for work | :382-383 | dropped; it could only wait if its map was full (:717) |
| a failed unit, chunk goes no further | :259-261 | dropped |
| a slice that errs, or is refused | :394, :530, :536, :646, :651, :675, :690 | dropped |
| reset | :217 | forgotten, by order |

`Dpb::generate_missing` (hv/dpb.rs:396) also puts a picture in the DPB, with an empty map. It is the stand-in for a missing reference and is never output (:394). No road was found that stores or shows a short map.

## 2. Conformant streams

By reading, none loses a picture.
- The test is exact: `all` entries differ from NO_SLICE (:60). It is no count, so there is no sum to check and overlap cannot stand in for a hole.
- The map has width_ctbs times height_ctbs entries (hv/picture.rs:149), each rounded UP from the coded size (hv/ps.rs:681-686). Blocks cut by the right and bottom edge are entries. The crop is set later and is not used (hv/decoder.rs:616).
- Every block goes through `start_ctb` by raster address (hv/ctu.rs:175-179, :212, :263): tile order, wavefront rows and dependent segments do not matter. The end bit on the last block returns before the "past the last CTB" check (:253-259).
- A gap that a later slice fills is judged only at the picture's end.
- A VPS, SPS, delimiter or end of sequence cannot stand between a conformant picture's slices. A PPS cannot either, and ends nothing here.
- HEVC fields are pictures of their own.
- Skipped RASL pictures leave `cur` empty for all their slices (:502-504).

## 3. After a drop

- The POC is absent. `prev_tid0_poc` keeps the dropped picture's value, which is right for the next POC. The RPS and the bump were applied at its start.
- A later picture that names it gets a generated one: the budget is asked first (hv/dpb.rs:175, :192), 16 at most a picture (:164). It stays in the DPB as a reference, so the next picture finds it: one made for each loss, not one for each referrer.
- `ref_index` answers an error, not an index (:220). Lists are built per slice for the open picture, so no old index is used. No panic and no index past the end was found.
- If the stream's first picture is the dropped one, those behind it are shown over grey until the next IRAP. That is the older policy.
- `is_whole` is not charged. It runs once for each picture's end and once for the error that ends a chunk: no multiplier.

## 4. The order of refusals

`first` (:743-749) is right: Work or Stopped beats any other error, whichever came first. An EARLIER loss no longer hides a later refusal, in `decode_annexb` and in `decode_sample`. "Always" is not so: H42.
The comment at :267 holds for Work, which the meter keeps (budget_core/src/lib.rs:520-526). For Stopped it holds only while the caller's `stop` goes on saying yes (:463-465); nothing is latched.

## 5. The second commit

- `take_lost` on the trait has a default of `None`; hevc and h264 pass the core's on. h264_core has it (h264_core/src/decoder.rs:190).
- gp/video/hevc.rs:74-77: the packet's own error first, Work and Stopped before it. Right.
- The two Stria edits are three lines each, after the flush and before the frames are used. `log` is a dependency already. They change no value and no order: small enough to read as right.
- Host callers of a `VideoDecoder` flush found by name: these two. The ring-3 Stria uses no HEVC, and asks H.264's `take_lost` already (unaos/crates/user-stria/src/media.rs:704).
- Guarded files: none is among the 8 files.

## 6. The tests

- `a_picture_with_a_hole_is_dropped`: red on 16fc9cc63 by construction. No unit failed in the hole cases, so the old condition on `torn` kept the picture and the call answered Ok. "All four" and "a good picture set" are guards, not red ones.
- Covered: a missing middle slice, a skipped address, delimiter, end of sequence, VPS, SPS, flush, access unit, sample, a refused unread first slice, the order of refusals, and a broken last unit of a chunk with the other slice in the next one (this last was kept before too: a guard).
- `a_picture_behind_a_dropped_one_has_a_missing_reference`: the case of 3 blocks is red on the old code.
- `the_frames_of_waiting_pictures_are_counted` now codes all 256 blocks. No assertion is weaker.
- gneiss_pal's test does not compile without the new method; its first assertion would be red as well.

## Not read

- The Recommendation. Any stream. The builder's logs. Whether it builds.
- hv/ deblock, sao, inter, intra, palette, transform, sei; `conceal_motion` and `conceal_forward`; most of ps.rs and slice.rs.
- The other hevc_core tests, gneiss_pal's and Stria's tests: whether one of them has a picture with a hole and is red now. Stria's nle tests were not run by the builder; they should be, before the merge.
- timeline_core above `RenderError`; Stria's export end; Facet; the rest of LEDGER.md and LAWS.md; the buffers gate's rule.
