# REVIEW ce555e22a8 (DECJOIN), against our 6d0a670f3

Everything here is READ; nothing was RUN. Lines are at ce555e22a8 unless another sha is named.
"Ours" is 6d0a670f3; "theirs" is ce555e22a8, base 671d52ace. The two trees' merge base is 544e84121.

## Answer

**Can our side take ce555e22a8 as the decoder for the later large join: YES, WITH THESE CURES.**
The decoder itself is ours, byte for byte, outside a harmless seam. The cures are about what stands round it.

1. In the three seam files take OUR side (Cargo.toml, src/lib.rs, src/nal.rs), with our h264_core.
2. In demux_core's heif.rs keep OUR bound on `Heif::data` when their `View` / `data_at` come in (H1). This one can be lost without a compile error.
3. Keep our budgeted h264 / vp8 / vp9 / av1 / pixel adapters and our av1 half of `still_room` (M1).
4. Keep both heavy-packet tests, ours on VP8 and theirs on H.265 (M2).

If their tree is to stand by itself before that join, H1 should be cured there now; it is one line.

## Findings

### HIGH

**H1. A photo's item bytes are put together with no bound on memory: a small HEIC or AVIF can ask for tens of GB and abort the program.**
- `unaos/libs/media/demux_core/src/heif.rs:229-231`: `Heif::data` calls `data_at(.., u64::MAX)`. Lines 247-252 grow a Vec by an infallible `resize` for every extent. Extents may name the same range again and again, up to 65,535 an item (`:411`).
- `libs/gneiss_pal/src/dsp/image.rs:72`: the primary GRID item's bytes are read this way with nothing asked first. 65,535 extents over 1 MB come to 64 GB.
- `image.rs:279-280`: a coded item is "paid" first (`pay_for_bytes`, `:246`), but in WORK, not bytes. By `still_room` (`:211-227`) and `hevc_core::picture_work` a box that says 8192 by 8192 has about 3.1 x 10^10 units, so about 31 GB of copies passes. `room.max_bytes` is never asked.
- `image.rs:162`: a second copy, for the colours, is not paid at all (for `hvc1` the data is not even used, `:299`).
- Reached by Facet (`handlers/facet/src/source.rs:244`) and, for AVIF in a page, Aether (`handlers/aether/src/images/mod.rs:125`). thumb_core is safe: it passes a cap (its `heif.rs:197`, `:315`).
- Not brought by the join: the base has the same calls. Our tree has the cure: at 6d0a670f3 `Heif::data` refuses extents longer together than the file, and uses `try_reserve_exact` (SR10604).
- They half know: row SR2237 says our demux_core "also holds an item's bytes to the file's length", but for-bench item 8 speaks only of time.
- Smallest cure: `heif.rs:230`, `u64::MAX` becomes `bytes.len() as u64`. That is our rule. Better, also `try_reserve_exact(len)` before the loop. Test: a grid item of 65,535 extents over one range is `TooLarge`, under `within(.., 64 MB)`.

### MEDIUM

**M1. Only H.265 is on the budget; the other decoders of that tree still allocate by what the stream says.**
- `avif_tile` (`image.rs:342-357`) calls `decode_item_planes` with no room. With no `ispe` nothing is asked before the decode; `heic_dims` is asked after it (`:354`).
- `libs/gneiss_pal/src/dsp/video/{h264,vp8,vp9,av1}.rs` take no budget either.
- They say so openly (SR2234, `room.rs:6`, for-bench item 11). It is not a regression, but "every bound from one budget" is true there of H.265 alone.
- Cure: ours, at the join. No work on our side.

**M2. A heavy VP8 packet is tested nowhere in that tree, and cannot be.**
- `DecodeError::Heavy` is made in one place, `video.rs:107-113`, which is compiled for `hevc` only and called by `hevc.rs:30` only. Their vp8_core has no budget.
- `room.rs`'s VP8 test (`everybody_draws_on_one_room`) was rewritten on H.265 too, so VP8 drawing on the room is also untested.
- Tests that should exist once vp8_core has its budget: in `handlers/stria/tests/media.rs`, `a_vp8_packet_too_heavy_is_left_out_and_the_film_goes_on` (our body at 6d0a670f3:789, the key frame that says 8000 a side), beside their H.265 one under its present name; and our `everybody_draws_on_one_room` in room.rs. The two media.rs tests have ONE name with different bodies: a merge that picks one side loses a codec.

**M3. for-peter.md promises more than the code does.**
- "One bad moment in an H.265 film no longer has to end it." Only a packet too HEAVY is left out (`decode_swap.rs:102`). A torn picture (a lost slice, a hole) is `Corrupt` (`hevc.rs:32`), falls to `decode_swap.rs:121`, and ends the run at `nle/mod.rs:519`.
- The rule holds (dropped, told, never shown), but a film that used to show a hole now stops there, mid-film. At the film's end it is only logged (`nle/mod.rs:539`).
- Our tree does the same: these hunks are ours. It is a decision for the seat, not a fault of the join.
- Smallest cure: the sentence now. If wanted later, an arm for a lost picture that holds the last one, as Heavy does.

### LOW

**L1. A second shape still joins, and for-bench names only one.** `decoder.rs:71-75` (our words) says a DEPENDENT slice segment of another picture is joined as well. Its header is inherited from the open picture (`slice.rs:211-215`), so the comparison at `:83` is always true for it. That works for ordinary trailing pictures with different POCs, not only IDR. Neither their probe nor our test (`tests/budget_hevc.rs:707-718`) has it. Cure: one more case in that table, stating today's answer.

**L2. A thumbnail may wait 30 s for memory and not hear that nobody wants it.** `decode_heif_item` (`image.rs:316-318`) goes through `room::turns` with no asker, so each call may wait `Asker::WAIT` anew (`room.rs:116`), and thumb_core looks at its cancel flag only between tiles. It needs H.265 memory to be short while others hold some. Cure: Matrix wraps the call in `room::until` with an asker its flag ends, or `Asker::at_once()`.

**L3. `annexb_units` is theirs, not ours.** The seam re-exports it from their h264_core (`hevc_core/src/nal.rs:13`). It makes a list of all start codes and then a second one by that count, both infallible and outside the meter (`decoder.rs:285`). It costs some 8 to 16 bytes for each 3-byte start code, empty units included; ours lists only units that are not empty. Bounded by the packet; gone when our h264_core comes. The units given are the same.

**L4. Small buffers beside the budget, the same in our tree.** The RGBA of a decoded still (`video.rs:76`); the second canvas of a cut (`image.rs:147`); `param_set_ids` (`hevc.rs:228-252`). `vui_colours` (`image.rs:304`) is theirs alone. Also `hashes`, `generated` and `concealed` in the decoder grow for the length of a film: no caller outside tests takes them. All bounded by the file or the picture.

**L5. `Clap::rect` can overflow an i64** (`demux_core/src/heif.rs:89-93`): a panic in a dev build. thumb_core's `heif.rs:221` gives it the grid's raw 32-bit size. Base code, cured in ours with i128 (SR10604). Keep ours.

**L6. Comments that are false in that tree.** `decode_swap.rs:101` ("as STRIA.ELF does") and `room.rs:82` ("as STRIA.ELF gives it"): their `user-stria/src/media.rs` has no budget and returns an error. True again after the join.

**L7. play-check's oracle passes over what it cannot decode.** `tools/play-check/src/main.rs:145` drops errors, there is no flush after `:149`, and `:296` skips a shown picture it finds no frame for. Lost pictures are not counted as decoded, but they are not reported either. Not touched by the join.

## Check 1: hevc_core, theirs against ours

Same path in both trees, `unaos/libs/media/hevc_core`. Files that differ, all of them:

| file | hunk | verdict |
|---|---|---|
| Cargo.toml | +2: a comment, and `budget_core` as a dependency | harmless |
| src/lib.rs | `Budget`, `Refused` re-exported from budget_core, not through h264_core | same types, same names |
| src/lib.rs | the `h264_core::Error::Refused` arm is out | right for their h264_core; with ours the match no longer covers all arms, so it fails to COMPILE: loud |
| src/nal.rs | `each_length_prefixed` is no longer re-exported; a copy stands at the end | same body as ours; its error is hevc_core's own type, and only decoder.rs:308 and :310 call it |

- No hunk weakens the rule, allocates, or adds a way to panic. `p + n` cannot overflow on a 64-bit target, and the body is ours.
- decoder.rs, dpb.rs, out.rs, limits.rs and all tests are identical. seam.diff.txt has the same changed lines as the real diff.
- What hevc_core uses of h264_core beyond the seam: `cabac.rs` and `bits.rs` are the same blobs; the `Frame` fields are the same; `unescape` does the same; `annexb_units` is L3.
- budget_core's Cargo.toml and src equal ours. Our `tests/buffers.rs` is left out, as they say.
- Public API: h264_core and the kernel do not use hevc_core, so nothing of ours breaks.

## Check 2: the callers

- **gneiss_pal hevc.rs** is identical to ours. An error is answered before a frame is given (`:80`); a loss at the flush is kept for `take_lost`.
- **decode_swap.rs and engine.rs** are identical to ours; **nle/mod.rs** differs by one line, the image sequence reader. A lost picture is not shown. For a heavy packet the last GOOD picture stands again, or grey if there was none.
- **References**: a dropped picture is never stored (`decoder.rs:743-747`). What refers to it gets a concealed stand-in made from the nearest held picture; that is our design.
- **image.rs, stills**: `take_lost` is asked (`:388`) and exactly one frame is wanted (`:393`).
- **thumb_core / Matrix**: an error gives no thumbnail; `held()` gives only what the flush gave. A loss is not said, and not shown.
- **still_core**: TIFF only, no H.265. It asks the three numbers before the work, as before; no meter, and it says so.
- **Facet**: words only.
- **Budget bypassed**: H1, M1, L3, L4.

## Check 3: the sixth picture

- It is "two IDR pictures, which have no POC to compare": blocks 0 and 1 of one IDR, then blocks 2 and 3 of another, in one packet (probe.txt; our test, `budget_hevc.rs:717`). Their count is right: six shapes gave a mixed picture in hevcaccept3/probe.txt, and five are refused now.
- What a hostile stream gets: one picture made of two halves, shown, stored as a reference, answered Ok with no loss told. The author of the file could have coded that same picture honestly.
- Memory: nothing. The map is full, no block is written twice, the slice is read against the open picture's own SPS and PPS copies, and the work is counted.
- The real cost is to an honest damaged stream: a wrong picture nobody is told of. A decoded picture hash would show it, but gneiss_pal never reads the hashes.
- See L1 for the other shape.

## Check 5: `buffers_beside_the_meter_say_their_bound`

- `budget_core/src/lib.rs:1106-1141` walks `unaos/libs` for crates that link budget_core or state an `open` count, compares each crate's unbounded lines with that count, and asserts `read >= 5` (`:1139`).
- The red is the COUNT, not a crate over its number. The 5 is there so that a walk that finds nothing cannot pass.
- It points at a real gap all the same. Decoders in their tree not on the budget: h264_core, vp8_core, vp9_core, av1_core, pixel_core. In ours the first four link it. gneiss_pal links it but lies outside `unaos/libs`, so it is not read.
- The test belongs at workspace level. Our `tests/buffers.rs` and the `buffers` gate in arroyo are that; the copy in src is the older one. Cure at the join: none, the count is met. Later, drop the src copy.

## Check 6: unaos/

- As worded, "nothing under unaos/" would be false: 37 files change there, all under `unaos/libs` (hevc_core, still_core, thumb_core, demux_core's test kit, budget_core). I found no such sentence in for-bench.md; design.md says only that no kernel and no ring-3 program links hevc_core.
- Under `unaos/crates` nothing changes. `kernel/src/video/player.rs` is the same blob as in their base (0718aa83b). No manifest under `unaos/crates` names hevc_core, still_core, thumb_core or budget_core.

## Check 7: scope, and claims

Not the H.265 join itself:
- d72adea10 and 705b119a9: still_core's TIFF budget moved to budget_core. Announced in design.md (d), its own commits, the same three limits. Harmless.
- b3d6269a9: a cut, turn or mirror at half size (`image.rs:140-154`), new code of neither side, with four tests. Needed to put our half size and their `View` together.
- e94d50486: Facet's sentences for a refusal.
- e27722cc7 is called "docs" but also edits four files of code crates: hevc_core's three seam files and still_core's Cargo.toml. Comment lines only.

Claims the tree does not bear out, or bears out in part:
- for-peter's "one bad moment" (M3).
- for-peter's "a small photo file made to do harm could crash whoever opened it. Now it opens like any other": true of SR2113's file, not of H1's.
- for-bench item 12 leaves out the dependent segment (L1).

Borne out by reading: items 1 to 4, 5 (the missing `Decoder::new`), 9, 10 (neither crate links budget_core), 11, and 12's five of six.
Not judged, since nothing was run: every suite count, every time, the lock and gate results.
