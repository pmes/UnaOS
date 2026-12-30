# HEVCACCEPT: the joined hevc_core (exec-hevcjoin 9e80c4379) read for acceptance

Against ours at 343eedc9f (the same files stand on trunk 715290e13). Every run sealed to loopback, `ulimit -v 6000000`, one test binary at a time.
No product code and no test was changed. The instruments are in `probe/`; they built against the tree by path.

## Verdict: ACCEPT WITH NAMED CHANGES

Nothing we agreed on is broken. A stream without screen content decodes as ours does. Three changes are asked (A1 to A3); the rest is for the record.

| | severity | what | whose | asked |
|---|---|---|---|---|
| A1 | high | One packet of many tiny pictures takes time by the square of their number: 720,067 bytes, 80,000 pictures of 8 by 8: 78.6 s; ours 16.9 s. Cause: `Decoder::held_bytes` goes through every waiting frame (`self.out`), and is called several times a unit. | both; the join is 4.6 times worse | count the bytes of `out` as frames enter and leave |
| A2 | medium, at the merge | `gneiss_pal/src/dsp/image.rs` was cut from an older trunk (merge base 544e84121). It refuses mirrored photos and has no `decode_heif_item`, `coded_colours`, colour profile, wide colours or HDR (SR1680, SR1698, SR1699, SR1788, SR1830, SR1834). Trunk's thumb_core tests and Matrix call the first two. PLAN.md says "image.rs: ours". | the merge | three-way merge, never one side whole |
| A3 | low | An intra block copy may read its own block, or an earlier block of its own coding unit (section 5) | both, the same function | refuse a source that meets the coding block |
| A4 | low | A HEIC with a box is held to (w + 64)(h + 64) pixels and no longer to MAX_PIXELS as well: at a box of 8192 by 8192 a stream may have 68.2 million, ours 67.1. The result is refused after. Not in PLAN.md. | the join | `.min(MAX_PIXELS)` in `item_room`, or a line in the plan |
| A5 | low | Two tests say only "not `Unsupported`" (decode.rs:268, sizes_hevc.rs:76). A refusal for room was `Unsupported` in ours and is `Refused` now, so it would pass there. Seen today: neither is refused for room. | the join | say `Refused` there too |
| A6 | low | `an_8k_picture_is_decoded_by_default` asserts `for_host_of(16 GiB)`, not `for_host()`: the default is judged by no test here. By arithmetic the asserted bytes (2.97 GB) need 5.9 GB free. | the join | none, if the plan says it |
| A7 | record | None of the seven screen-content rules is judged on this machine: 64 of 64 RExt and SCC vectors are not here | here | the bench's own 64 of 64 stands on its word |

A1 at length (release, overflow checks on, load 6; the call has the work Stria gives one packet of a 1080p film):

| pictures | bytes | ours | join |
|---|---|---|---|
| 20,000 | 180,067 | 0.85 s | 2.75 s |
| 40,000 | 360,067 | 4.0 s | 17.4 s |
| 80,000 | 720,067 | 16.9 s | 78.6 s |

The share of work ends it at some 170,000 pictures (1.6 MB), some six minutes by arithmetic, not run. The caller's stop does end it. The frames counted 5.1 MB there
and 32 MB were resident: the `Frame` itself and the allocator are not counted, in ours either.

## 1. The tests at 36428ba83

decode, inter, main10, rext, scc, syntax: byte-equal to 343eedc9f (blob ids compared). The changed lines of the two sizes files:

| file | line | change | verdict |
|---|---|---|---|
| sizes_hevc.rs | 12 | imports `Refused` | name |
| | 156 | `max_pixels` to `max_output` | name |
| | 198 | the sentence for bytes to `Refused(Refused::Bytes)` | name |
| | 218 | the sentence for work to `Refused(Refused::Work)` | name |
| | 534 | `for_host()` to `max_bytes: 4 << 30, ..for_host()` | the agreed 4 GiB, written out |
| sizes_heic.rs | 47, 137 | the sentence for pixels to `TooLarge` | name |
| | 93 | the sentence for bytes to "over the budget: bytes held" | name |

No bound is loosened in them.

| suite | passed | not_run | failed |
|---|---|---|---|
| hevc_core, whole | 190 | 20 | 0 |
| gneiss_pal sizes_heic (features hevc,av1; the two marked `ignore` run too) | 8 | 0 | 0 |

Without `--features hevc`, sizes_heic builds, runs 0 tests and exits 0. That is no pass.

NOT RUN, 20, all in tests/conformance.rs, each "is not here, and is fetched only with UNAOS_TEST_FETCH=1": amp_a_samsung_7, amvp_a_mtk_4, cip_a_panasonic_3,
dblk_a_main10_vixs_4, dblk_a_sony_3, initqp_b_main10_sony_1, ltrpsps_a_qualcomm_1, merge_a_ti_3, merge_f_mtk_4, mvclip_a_qualcomm_3, mvedge_a_qualcomm_3,
poc_a_bossen_3, rext_vectors_decode_or_are_refused_by_name (64 streams), rps_a_docomo_5, sao_a_mediatek_4, tmvp_a_ms_3, wp_a_main10_toshiba_3, wp_a_toshiba_3,
wpp_a_ericsson_main10_2, wpp_a_ericsson_main_2.

## 2. The tests at the tip 9e80c4379

| suite | passed | not_run | failed |
|---|---|---|---|
| hevc_core, whole (budget_hevc has 12, was 9) | 193 | 20, the same | 0 |
| gneiss_pal sizes_heic / tiles_heic (features hevc,av1) | 8 / 7 | 0 | 0 |

The lines changed since 36428ba83: 61 in the six files (decode 6, inter 38, main10 1, rext 12, scc 2, syntax 2), one kind: `for_host()` to `for_host_of(64 << 20)`, 32 MB.
sizes_hevc has 16: twelve of that kind, `2 << 30` twice, `16 << 30` twice. sizes_heic has 8 added and 3 removed: rooms, and a wrapper of 512 MB.

Does a test judge less? A copy of hevc_core that prints every refusal with its test's name was run over all of them. Refusals came in 14 tests of hevc_core, each of
which is about a refusal and names it or its size. In none of the 61 changed places was anything refused. So no test passes because its room is small.
What is judged less: A5 and A6. conformance.rs judges more than before: a stream refused by name is red now.
tests/common/mod.rs, the palette writer, follows rules 2 and 3 of section 5, so scc.rs shows only that writer and reader agree.

## 3. Every bound ours had

The same blob in both, so every refusal in them is equal: ps.rs (each header range, 16,888 a side, 16 pictures of a set), slice.rs, sei.rs, level.rs, cabac, intra,
palette, tables. nal.rs differs by one re-export. ctu.rs and palette_cu.rs keep each of their 11 and 6 refusals.

| ours at 343eedc9f | in the join | |
|---|---|---|
| one picture's pixels, `max_pixels`, 142,606,336 | start_picture: `MAX_PICTURE` the same, whatever the budget, and `max_output` | tighter |
| bytes held at once, before a picture is made: scans, planes, facts, SAO's copy, the frame | `made` + `beside` by `hold_total`, and a live heap asked | tighter by the unit's buffer and the heap |
| a frame at 3 bytes a sample | 3 above 8 bits, 1 at 8 | looser, stated (SR10775), and right: such a frame has no 16-bit planes |
| waiting pictures' frames, `Dpb::bytes` | the same, with the row above | equal |
| frames not yet taken | `held_bytes` | equal in bytes; time: A1 |
| `for_host` 4 GiB | half the free memory, 12 GiB at most | looser, agreed |
| film's work: 2^31, 2^22 a byte, 4,096 a unit, one count, over is over, through `reset` | `FilmWork`: the same numbers, through `reset` and `set_budget`; a sixteenth of the budget's work if less | tighter |
| three passes a picture and one for each concealed picture | the same | equal |
| `ctbs_left` | the same, and each tree block charged to the call | tighter |
| `ask_missing`: bytes, three passes | the same, with what is beside the DPB, the heap, and the call's work | tighter |
| 2,048 bytes a slice; the picture ends when refused | the same, dependent slices too | tighter |
| a slice that fails ends its picture | the same, and one refused before it was read (SR10775) | tighter |
| MAX_POC 2^29 (SR2109), long-term distance 2^20 and MAX_POC | the same | equal |
| a new size, format or depth empties the DPB; 16 wait at most | the same | equal |
| no queue in the adapter, one frame a packet (SR2108) | the same | equal |
| HEIC held to its box, (w + 64)(h + 64) and MAX_PIXELS; 48 bytes a pixel and 1 MB (SR2114) | the box yes, MAX_PIXELS no | looser: A4 |
| HEIC without a box: MAX_PIXELS, 48 bytes a pixel | the same, 64 MB beside | equal, all but |
| exactly one picture an item; heic_dims before and after | the same | equal |

Gone: none. The reverse: the bench's twelve (PLAN.md section 3) are all there: unit bytes, filters, hash, sets, prefixes, one call, a prediction, the unit's
buffer, scans, dependent slices, account and heap, stop.

## 4. transform.rs and ctu/palette_cu.rs

- transform.rs: ten lines added, none changed. `inverse_ycgco` is new and is called for a lossy unit with the adaptive colour transform. Our 32-bit transform
  (SR1684) stands byte for byte, so its samples and its speed are ours.
- palette_cu.rs: four lines. The final-run flag is read in the context of the copy-above flag, not as a bypass bit. `idx_idc` keeps the index as coded, set
  where an index is read, and chooses the context of the run after it, where ours took the index after its adjustment.
- Who is touched: only streams with a palette or the colour transform. A palette stream of two entries or more reads its bits differently, so what ours
  decoded to some picture now decodes to another. Which is right only the vectors say.
- Without vectors: the md5 vectors were NOT RUN. In their place each file of section 6 was decoded by both decoders. Of 6,441,903 files with no screen
  content switched on, every one that neither refused for its room gave the same frames, sample for sample, and the same answer.
- Speed: not measured. The one timing test (inter.rs) compares two interpolations. PLAN.md's table is the bench's.

## 5. The seven rules of SR10774

Read against the code's own comments. The standard's text is not here.

| rule | where | what | can a hostile stream use it | verdict |
|---|---|---|---|---|
| 1 | ctu.rs `prediction_unit` | a vector to the current picture is whole samples, merged or coded | no: rounded before the region check | cannot tell |
| 2 | palette_cu.rs | the final-run flag shares a context | no: one bit, runs checked as before | cannot tell; the writer was changed with the reader |
| 3 | palette_cu.rs | a run's context by the coded index | no: the index is at most `max_idx` | cannot tell, as 2 |
| 4 | ctu.rs `transform_unit` | the colour transform flag also for NxN intra with four modes 4 | no: `check_supported` holds it to 4:4:4 and equal depths | agrees with what the code's own comments cite |
| 5 | transform.rs | no lifting where the unit is lossy | no: sums of residuals, no overflow seen | cannot tell; the arithmetic undoes a plain YCgCo in the planes' order G, B, R |
| 6 | ctu.rs `prediction_unit` | an 8x8 block of two unlike, not whole vectors keeps the first | no: the region check comes after | cannot tell; the bench leaves open whether a loop filter must be on |
| 7 | inter.rs `col_mv` | a collocated intra block copy vector counts | no: the vector is checked where it is used | cannot tell |

`ibc_region_ok` has one caller, and every inter block goes through it. It asks two corners. Both must be in the decoded part of the same slice and tile, and since
the order of blocks grows to the right and down, what lies between is there too. Reads are clamped to the picture. New planes are zeros, so no old memory shows. It is ours
unchanged, and it accepts two things it should not by its own comment ("decoded region"); both were built and run (`probe/overlap.txt`):

1. The source ends in the block's own first 4x4 square: the check compares 4x4 squares and takes an equal one. A 16x16 block with the vector (-12, -12) is
   accepted, and its last 4x4 samples are 0, read before they were written. This is the open case the bench names.
2. The second prediction block of a coding unit copies from the first: accepted. That source is a prediction whose residual is not added yet.

Neither reads outside the picture nor differs from run to run. The harm is a wrong picture from a stream that is likely not legal.

## 6. The hostile pass

The reader's own runner was not committed, so a new one was written: `probe/mutate.rs`, with no product change. Seeds: 252 streams under 8 KB that the crate's
own tests build (every format, P and B pictures, screen content). One to four edits, two in three of them in the last 40 percent. Room 64 MB, optimised,
overflow checks and debug assertions on, 30 minutes, two threads.

| files | with frames | panics | slowest | most live bytes |
|---|---|---|---|---|
| 6,639,559 | 1,459,718 | 0 | 171 ms | 64.1 MB of 67.1 |

197,656 had screen content switched on; 9,867 of those came out other than ours, as they should. 22,190 were refused for their room. No seed is long, which is
why A1 needed a file of its own.

## Not done

Vectors, a speed table, any stream over 64 KB but those of A1. `./arroyo gates` was not run, as the brief says.
