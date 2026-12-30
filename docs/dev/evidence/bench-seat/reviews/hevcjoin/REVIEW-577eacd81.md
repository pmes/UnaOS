# Review of exec-hevcjoin 577eacd81 (delta 8f1fd0a29..577eacd81, 27 files)

All of this is by reading, by SHA. Nothing was built, run or tested. Every size is arithmetic, not a measurement.
Paths: `hv/` = unaos/libs/media/hevc_core/src, `ht/` = unaos/libs/media/hevc_core/tests, `gp/` = libs/gneiss_pal.
"Ours" = 8f1fd0a29, "theirs" = 343eedc9f, "the join" = 577eacd81.

## Verdict

- **Push 577eacd81 and send it to the other seat as the one hevc_core: not as it stands; yes after H1.** H1 is one line. One of the twelve charges the agreement keeps was dropped, and the plan says it stays. The rest may follow later.
- **Merge into the tree that boots on a real MacBook Pro: yes.** No kernel crate links hevc_core, no guarded file changes, and the trial merge with exec-join has no conflict. H1 cannot be met there today: the only shipped caller has no live heap that can run out.

## Findings

**H1, MEDIUM. The ask of a live heap before a picture is made is gone (plan section 3, row 11).**
Ours had `self.meter.fits(2 * n)?` at hv/decoder.rs:514. The join has `hold_total` alone (hv/decoder.rs:520). budget_core says of `hold_total`: "The account is asked, and the live heap not". `fits` was the only line that looked at `Live::free` before the planes, which are then taken infallibly (`Picture::with_chroma`).
Input: a decoder with `Budget::on_live` made while 1 GB is free; later 10 MB are free; a 4K picture comes. Ours: `Refused::Memory`. The join: the `vec!` of the planes fails and the program aborts.
Who meets it: nobody shipped today. gp/src/dsp/room.rs `host()` gives `free: || usize::MAX`. A ring-3 or kernel caller would, and that is what `Live` is for.
Cure: put `self.dpb.meter.fits(2 * n)?` back after `self.settle()` in `start_picture`, or better `fits(need)`. Add a test with a `free` that returns little: no test in ht/ has one, so nothing went red.

**H2, LOW. The join refuses an honest film that both parents took, in a small room.**
The join adds their 3 bytes a sample for a waiting 8-bit picture to our larger records (42 bytes a 4x4 block for every picture; theirs has 37 for stored ones).
Input: 3840x2160, 4:2:0, 8 bits, CTB 64, six pictures stored, four of them waiting (a reorder depth of 4), in 512 MB (536.9 million bytes), at the start of the next picture:

| | six stored | four waiting | the next one | all |
|---|---|---|---|---|
| ours | 281.6 | 49.8 | 84.3 | 416 M, taken |
| theirs | 265.8 | 149.3 | 108.6 | 524 M, taken |
| the join | 281.6 | 149.3 | 109.1 | 540 M, refused |

A reorder depth of 2, the usual one, asks 465 M and is taken. After a refusal the stored pictures stay, so each picture up to the next IDR or BLA is refused too.
This is row 5 of the plan, agreed in kind; the size of it is not in the plan. A machine with 1 GB free gives Stria just this room. Cure, if wanted: 1 byte a sample where both depths are 8, as ours had; `to_frame` makes no more than that.

**H3, LOW. A slice refused for its unit's buffer does not end its picture.**
Row 4 is done in `decode_segment` only (hv/decoder.rs:569). In `nal()` (hv/decoder.rs:358) a refusal for bytes returns with `cur` still open.
Input: a picture of three slices by `decode_nal`; the second is 20 MB and there is no room for its buffer; the third is small. The third is decoded, and the picture goes out and is a reference with a hole. The caller did hear one `Refused::Bytes`.
Older than the join (ours). Cure: `self.cur = None` on that road when the unit is a slice.

**H4, LOW (tests). A green conformance run hides the fifteen SCC refusals.**
ht/conformance.rs `rext_vectors_decode_or_are_refused_by_name` takes any `Unsupported` whose text has "HEVCREXT" as well, prints a line and drops the row. "intra block copy outside the decoded region (HEVCREXT-SCC)" is such a text. So the run is green with 15 of the Recommendation's 15 SCC streams not decoded.
Older; the plan and SR10773 say it openly. Cure: accept only "separate colour planes" there, and list the fifteen as known red.

**H5, LOW (tests). The conformance test still reads a zip's own .yuv whole.**
ht/conformance.rs `fetch`: `yuv: std::fs::read(p).ok()`. For a zip that carries one at the size of ExplicitRdpcm_B_BBC_2 that is 3.7 GB, in no room at all. By the builder's 343 MB resident, that zip has none. Whether another of the 81 has one was not looked at.
Cure: compare it from a file reader, a frame at a time.

**H6, LOW (tests and words). "Every test's room is a number" (SR10773) is not true of the HEIC tests.**
gp/tests/tiles_heic.rs and the `decode_heif` tests of sizes_heic.rs go through `room::host()`. `a_grid_of_two_hundred_million_pixels_is_shown_smaller` has no `within` around it and is the largest single test (section 5).

**H7, NOTE. "Once out it stays out" has one road round it.**
When a slice stops at `ctbs_left` (hv/ctu.rs:233), `FilmWork::over` is not set, since the tree blocks that were done do fit (hv/decoder.rs:612). The next unit's bytes then buy more. Theirs is the same. A slice's tree blocks cost far less than its bytes buy, so I found no stream that gains by it. Cure: set `over` there, or soften the comment.

**H8, NOTE. Small things.**
- ht/sizes_hevc.rs `an_8k_picture_is_decoded_by_default`: see section 4; its last assertion no longer speaks of the default.
- `MAX_PICTURE` says "no level has one". Level 8.5 states no limit, for stills. A HEIC past 142.6 million samples in one item is refused by gneiss_pal's own limit anyway.
- `dpb.generated`, `dpb.concealed` and `hashes` grow for a film's life and are not counted. Older (N15).

## 1. The bounds, one by one

Plan section 2 (theirs):

| row | state | where |
|---|---|---|
| 1 picture past 142,606,336 | present | decoder.rs `start_picture`, before anything is asked or made |
| 2 one count for the film | present; tighter to begin with | limits.rs `FilmWork`; spent in `nal`, `start_picture`, `decode_segment`, dpb.rs `ask_missing` |
| 3 stays over after another budget | present | `set_budget` touches the meter only; H7 |
| 4 later slices of a refused picture | present for the slice's own room; H3 for its unit's buffer | decoder.rs `decode_segment` |
| 5 three bytes a sample, copy and frame together | present, tighter than theirs | limits.rs `shown`, `beside`, `made`; H2 |
| 6 4 GiB | not taken, as agreed | |

Plan section 3 (ours):

| | charge | state | where |
|---|---|---|---|
| 1 | a unit's bytes | present | decoder.rs `nal`, `prepay(.., IN)` |
| 2 | deblocking, SAO | present | deblock.rs `deblock_within`, sao.rs `sao_within` |
| 3 | the hash | present | decoder.rs `filter` |
| 4 | parameter sets | present | decoder.rs `decode_rbsp` |
| 5 | length prefixes | present | decoder.rs `decode_sample` |
| 6 | a call by itself | present | `meter.begin` in each entry |
| 7 | a prediction at its dearest | present | ctu.rs:237; dpb.rs `ask_missing` |
| 8 | the unit's buffer | present | decoder.rs `nal` |
| 9 | scans and tree records | present, now asked before `Geometry::new` | limits.rs `made` |
| 10 | a dependent slice | present | decoder.rs `decode_segment`, before the branch |
| 11 | a shared account | present | `hold_total` draws on it |
| 11 | a live heap that is empty | **lost for the picture**; still asked for the unit's buffer and SAO's copy | H1 |
| 12 | a caller who left | present | every `count` |

What the plan does not list, file by file:
- transform.rs and ctu/palette_cu.rs are the same blobs as theirs (d59abdaa0, 129e1967b). cabac, inter, intra, level, palette, ps, sei, slice and tables do not differ between the three. MAX_POC is 2^29 with its refusal.
- Their refine counts in `ask_missing` (a sixteenth of the luma) are in `BLOCK`'s last byte. Their `waiting` and `current` are `held_bytes`. Their 2,048 bytes a slice are `SLICE_BYTES`. No other check of theirs is without its counterpart.
- Against ours, the only check that went is H1. `apply_rps` asks the same through `ask_missing`: `beside` is set just before it, and `bytes()` grows by what each made picture holds.
- `deblock_picture` and `sao_picture` are public again, with a meter that refuses nothing. No shipped code calls them.

## 2. The units

- No conversion of the film's limits was made. PLAN section 5 and limits.rs keep their unit: 4 a luma sample, 2^22 a byte, 2^31 to begin with. The 2^26 and 2^35 of the brief are not in the code.
- One conversion is there: `max_work / 16`. In 4:2:0 a picture costs the meter 1.5 x (30 + 6 + 5 + 2 + 2) = 67.5 a luma sample; over 4 that is 16.9. 16 is right, and the `min` with 2^31 can only tighten.
- Monochrome costs the meter 11 a unit, so there the sixteenth could bite first. Each byte of the stream buys 4 million, the hvcC's included, so no honest still or film meets it.
- An 8K picture needs 34 bytes. The least honest one is about 120.
- No limit became looser.

## 3. The meter over a long film

- `held_bytes` is worked out afresh from what is there and `settle` puts the meter to it after every unit, frame taken, flush and reset. Nothing is added up over the film, so held memory returns to its steady state. Picture 170,000 costs what picture 10 does.
- No picture is counted twice. A waiting picture counts its planes and its frame-to-be. `bump` makes the frame and clears the mark in one step; from then `out` counts it. The picture under decoding is in `cur` and not in the DPB. In `start_picture`, `cur` is empty, so `beside` holds the queue, the unit and the ask, each once.
- One thing is asked for that never exists all at once: SAO's copy together with the frame (2 bytes a sample). That was theirs and is agreed.
- Two hours, 4K, 8-bit 4:2:0, 512 MB: steady, at 465 million bytes asked with a reorder depth of 2; refused with a depth of 4 and a full DPB (H2). 640 MB is enough for every depth, 10 bits too.
- The film's work: the bytes of any real 4K film buy it many times over.

## 4. The test files

ht/sizes_hevc.rs, 20 changed lines: 1 import; 2 error names (`Refused::Bytes`, `Refused::Work`); 1 name (`max_output`), on a line whose room also changed; the rest rooms. gp/tests/sizes_heic.rs, 5: 3 error names, 2 rooms.
At 36428ba83: 5 and 3 lines, and the six other files unchanged, as the builder says.

Expectations whose meaning moved. None makes a fault pass today:
1. `an_8k_picture_is_decoded_by_default`, the last assertion: it spoke of `for_host()`, the default every caller has. It now speaks of `for_host_of(16 << 30)`, 8 GB. On a machine with 4 GB free the real default is 2 GB and the assertion would be false of it. Its `max_work` part compares two units (16 a luma sample against the meter's 68) and is true of nearly anything.
2. `a_film_of_small_pictures_ends`: `max_work: 1 << 28` was their film unit and is the meter's here, so the film begins with 2^24, a sixteenth. That is tighter. It still ends by the film's count: each call's work (106 million) is under 2^28, and each unit's 10 bytes buy less than its picture costs.
3. `a_film_with_every_reference_of_its_level_is_decoded`: 4 GiB is written out. The two parts, 256 and 85 MB, are as before.

Rooms that might hide a bound:
- `a_picture_past_every_level_is_refused` has 8 GB, and the picture needs some 3.4, so the memory bound is not what answers: the size is. That is the bound under test. The 512 MB cap of the child would catch its loss, and budget_hevc.rs has a twin that asserts `Refused::Output` itself.

The six others: 61 lines (6, 38, 1, 12, 2, 2), each only `for_host()` to `for_host_of(64 << 20)`, which is 32 MB. Their pictures are small, and those that must decode would go red if refused. The two that take any error but `Unsupported` (decode.rs:268) have pictures of a few KB.

This tree's own tests of the two sizes files are in budget_hevc.rs and tiles_heic.rs. I miss none by name. Two of sizes_heic.rs are `ignore`d with "red: LEDGER SR2113", as in theirs; tiles_heic.rs has them unmarked.

## 5. The memory kill

The account is right by reading. 150 frames of 2560x1600, 4:4:4, 12 bits: 3 bytes a sample in the `Frame` (narrowed and whole) is 5.5 x 10^9, 5.15 GiB. `yuv_bytes` of each is 3.7 x 10^9, and `out.concat()` makes them again: 6.9 GiB. Together 12 GiB; killed at 9. The decoder's 311 MB fits its DPB. The test at the tip hashes each frame as it comes and keeps none.

Can a test still hold more than 1.5 GB:
- One test alone: not by my arithmetic, unless a zip carries its .yuv (H5).
- One test program: yes, `conformance` may. Its 19 single vectors and the RExt walk run side by side, each in a room of 512 MB. If all were 1080p at some 85 MB, with 343 MB beside them, that is about 2 GB on 20 threads; many are smaller. The rooms alone would allow 10 GB. Name `--test-threads` in the run, or share one `Account` in the test.

The largest three:
1. `conformance` as a program: 1 to 2 GB on 20 threads.
2. tiles_heic.rs `a_grid_of_two_hundred_million_pixels_is_shown_smaller`: about 0.75 GB. The first `p` (198 MB) lives on under the second; the canvas of 8192x8192 is 268 MB, and its cut or turned copy 265.
3. `an_8k_picture_is_decoded_by_default`: about 0.27 GB (picture 200 MB, frame 53), in a child capped at 768 MB. `a_call_of_small_pictures_ends` is allowed 1,024 MB and holds one 8K picture.

Outside this delta: h264_core's tests/conformance.rs keeps all frames and the package's whole yuv, the same shape of fault with smaller streams.

## 6. The adapter

gp/src/dsp/video/hevc.rs and image.rs follow the one crate. Besides `new` for `with_budget`, one shipped change: `hvcc_ptl` has 32 MB for its parameter sets, which is plenty. No queue in the adapter; `next_frame` gives one a packet (SR2108). `Film::within` begins with sixteen pictures' work, so the film's own count begins with some 38 pictures of 1080p.

Where the rooms are made, and what I would name (for a later change):
- **Stria**: gp/src/dsp/video.rs:160 calls `HevcDecoder::new`, which takes `room::host()`. Name it from the track's size: 640 MB for 4K, 160 MB for 1080p, 2.5 GB for 8K, and never more than `host()`.
- **Facet**: handlers/facet/src/source.rs:263 calls `decode_heif`; the room is made in image.rs `still_room`. Keep its 48 bytes a pixel, with a cap of 1.5 GB: one HEVC picture of 64 million pixels asks some 0.9 GB and its RGBA 0.27. AV1's own need at that size must be looked at first.
- Aether's pictures (handlers/aether/src/images/mod.rs:136) take the same road and would have the same cap.

## 7. The fifteen SCC streams

hv/ctu.rs:1144, by `ibc_region_ok` at ctu.rs:1406. All three trees have it alike, from SR357, before either seat's budget work.
1. The check has the form of the Recommendation's own constraint on a vector into the current picture: both corners available, and the ladder of tree blocks. I see no bound that is too tight in it, so a conforming stream should pass and it should not be loosened.
2. The likelier fault is the vector that reaches it. ctu.rs:1137 scales the coded difference by 4 only under `use_integer_mv_flag`, and the merge road rounds only then. As I remember the text, a vector to the current picture is in whole samples whatever that flag says. Unscaled, it is a quarter of its length, lands in the block itself and is refused.
3. That is from memory: I did not read the Recommendation. The crate's own test sets `mv_res_idc: 1`, so it never tries the other case. Try `flag || ctx.is_cur(..)` at both places against the fifteen md5s.

## 8. The kernel wall

unaos/libs/sys/crypto_core/kat/mod.rs is compiled by two things: crypto_core/tests/kat.rs (`#[path = "../kat/mod.rs"]`) and tools/crypto-check/src/main.rs:13, a host tool. crypto_core's src has no `mod kat`, only a comment (prf80211.rs:66), and it has no build script. The kernel links crypto_core (unaos/crates/kernel/Cargo.toml:4019), its `src` only. So **no test_fetch code is in the kernel or any image**.
The new red fits the gate's INCLUDES rule: kat/mod.rs:14 names a file outside its crate by `#[path]`, and the gate walks the crate's folder and not what is compiled. It came with ours, not with this delta. I did not run the gate or see its output.

## 9. Guarded files

None of player.rs, keymap.rs, una-abi, xhci/mod.rs, quartzite, bandy, video/text.rs, unaos/crates or kernelwall.* is in the delta. No added line has `unsafe`; hevc_core forbids it. budget_core/src against ee738cd63: no difference. No test gains a road to a network; conformance.rs still goes by `may_fetch`.

## 10. Trial merges

- exec-join 227eb2e6a: 0 conflicts anywhere. It already holds 8f1fd0a29; no `hevc_core::Decoder::with_budget` is left in the merged tree.
- origin/exec-rmbp-unite 54bb45f79: 86 conflicted files, 15 of them here. Take the join's side for hevc_core whole, src and tests.
  - gp/src/dsp/image.rs: content, the hard one: the grid loop and rooms against their `imir`, ICC and HDR
  - gp/src/dsp/video/hevc.rs: content, take the join
  - gp/tests/sizes_heic.rs: both added, take the join
  - hv/ctu.rs, hv/decoder.rs, hv/dpb.rs, hv/picture.rs: content, one line each, take the join
  - ht/conformance.rs, decode.rs, inter.rs, main10.rs, rext.rs, scc.rs, syntax.rs: content, take the join
  - ht/sizes_hevc.rs: both added, take the join
  - No conflict is shown, but the merged tree keeps their hv/budget.rs, which the join does not have: delete it by hand.

## Not read

- The Recommendation (section 7 is partly from memory).
- The bodies of inter.rs, rext.rs, decode.rs and scc.rs tests beyond their changed lines and scc.rs's block copy tests; common/mod.rs.
- hv/ files that are alike in all three trees, but for the parts named; transform.rs and palette_cu.rs only as blobs.
- What the 81 zips hold; the sizes of most streams (my 1080p is an assumption).
- The other 71 conflicts with the trunk, and the text of any conflict hunk.
- Stria's own handling of a refusal. Whether anything builds or passes. The timing table was not checked.
- While counting the merges I wrote one small temporary file in /dev/shm and removed it; that was outside the folder I was given.
