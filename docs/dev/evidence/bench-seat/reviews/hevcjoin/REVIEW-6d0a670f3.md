# Review of exec-hevcjoin 6d0a670f3 (delta bbd6324f7..6d0a670f3, 1 commit, SR10874)

By reading, by SHA. Nothing was built, run or tested.
Paths: `hv/` = unaos/libs/media/hevc_core/src, `ht/` = unaos/libs/media/hevc_core/tests.
What the Recommendation says is from memory; its text was not opened.

## Verdict

**The branch may be CLOSED at 6d0a670f3: yes.** No HIGH, no MEDIUM. Four LOW. H41 is answered.

## Findings

**H46, LOW. hv/decoder.rs:563-567 (and :559-561): a WHOLE picture is dropped for a slice that is not its own.**
A has all its blocks; B lost its first slice; B's second slice arrives with nothing between. It is refused before it writes anything, yet A is dropped (`cur = None`) though A is undamaged, and what refers to A gets a stand-in.
This is what was ordered ("a refused slice makes the open picture torn"), and the test pins it (ht/budget_hevc.rs, "all blocks written, then three again"). But it is at odds with the rule at `finish_picture` (:738-741): one that has all its blocks is kept, whatever came between.
Before this commit A was written over, so it is no step back. Cure, if wanted: where the open picture `is_whole`, finish it, then answer the error. The seat's to decide.

**H47, LOW. hv/decoder.rs:71-75: the comment says that only the packet's end or a delimiter parts two IDR halves. More does.**
By 7.4.2.4.4 a PPS or a prefix SEI (also types 41-44 and 48-55) after a picture's last slice begins a new access unit, and none may stand between the slices of one picture. Here a good PPS (:478-483) and a prefix SEI (:506) leave no mark, so IDR halves with one of them between are still joined.
A flag on `CurPic`, set by these units and asked in `takes`, would catch it at no cost. Both seats decided that a good PPS there ends nothing; the flag would refuse only the later slice, but it does change that decision. At the least the comment should be put right.

**H48, LOW. Tests leave out:** two or more slices in a picture with tiles (raster address falls, tile scan grows); a foreign dependent segment; two pictures that differ only in a reference picture set, pic_output_flag or no_output_of_prior_pics_flag. ht/ has no stream with tiles and more than one slice segment outside the vectors, and the vectors were not run by the other seat. Run the conformance vectors with tiles, wavefronts and dependent segments once where they exist: that is the guard for question 2.

**H49, LOW, cosmetic. ht/budget_hevc.rs:678-681:** the new test was put between `a_picture_behind_a_dropped_one_has_a_missing_reference` and its doc line. That line now heads the wrong test.

## 1. The place

- `decode_slice` is called once (:465), `decode_segment` twice: the first slice (:554), every later one (:570) behind `takes` (:563). `decode_nal`, `decode_sample`, `decode_annexb` and hvcC units all go through `nal` / `nal_within` / `decode_rbsp`. No road around was found.
- A skipped RASL slice returns at :532 before the check: it writes nothing, and the open picture stays as it is.
- Layers above 0 return at :442.
- Refused: `cur = None`, and the call answers the error. `decode_sample` keeps it as its first error; `decode_annexb` ends there. Told once.

## 2. Conformant streams: none found that is refused

- Fields compared (:81, :83, PPS id at :559): those the Recommendation wants equal in every slice segment header, slice_temporal_mvp_enabled_flag among them. No field that may differ is compared (slice type, SAO, QP, lists, weights, deblocking, collocated index are left alone).
- num_long_term_pics is held by the length of `long_term`. The short-term set and lt_idx_sps are compared as derived values: the milder side.
- Dependent segments: `inherit` (hv/slice.rs:118-127) copies the independent segment's fields, so POC and sets are equal by construction. What is really compared is type, TemporalId, PPS id, no_output_of_prior_pics_flag, address.
- `indep` is always there: the first segment cannot be dependent (hv/slice.rs:202), and a first segment that fails leaves no picture.
- **The order's premise is to be put right:** slice_segment_address is a RASTER address, not a tile-scan one. What must grow is its tile-scan value. The code does this: `rs_to_ts[rs]` against `last_ts` (:87, :679), and the map is asked by raster address, as `start_ctb` writes it (hv/ctu.rs:178). Units are right.
- Wavefronts change no address. Colour planes, whose addresses repeat, are refused at :615.
- NAL type and TemporalId are one for all slices of a picture. Layers above 0 never reach the check.
- A stream that repeats a slice (not conformant) now loses the picture.

## 3. "No block already written"

Asked before any block is written. It looks at the first block only, and that is enough: a segment runs on in tile scan, each starts behind the start of the one before on a free block, so every block from there on is free. A segment that runs past the end is an error and the picture is dropped (:720).

## 4. What still joins

- The other must-be-equal fields are all compared already. No header field is left that would tell more: the rest may differ between slices of one picture.
- For IDR halves and a foreign dependent segment the slices themselves tell nothing more. The units between them do: H47.
- Two pictures with equal POC lsb and equal sets (two CRA pictures, for example) join too; the comment's "where nothing written differs" covers it.

## 5. The tests

Red on bbd6324f7 by construction: there each refused case decodes and answers Ok (halves of 0 and 1; trailing and IDR, both ways; two sublayers; the three address cases). Guards, not red: two whole pictures, two IDR halves, the access unit's end. Each case runs by Annex B and by sample; `decode_nal` alone is not called.
The older two-segment tests (ht/common/mod.rs:1395, ht/inter.rs:2263-2366) use the same POC and sets in both segments: none should turn red.

## 6. Arithmetic, panics, allocation

- `rs_to_ts[rs]` and `ctb_slice[rs]` (:87), `rs_to_ts` (:679): rs is below size_in_ctbs (hv/slice.rs:207), read with the picture's own SPS, and both tables have that size. The first segment's address is 0.
- No sum, no allocation, no unsafe. The comparison is at most 16 short-term and 32 long-term entries a slice.

## Not read

- The Recommendation's text. Any stream. The builder's logs. Whether it builds.
- hv/ dpb, deblock, sao, inter, intra, palette, transform, sei; most of ps.rs; the rest of ctu.rs.
- The conformance walker, most other tests, gneiss_pal and Stria, the rest of LEDGER.md.
