# Review of exec-readfix f3fdfdb41 (delta 8309e0768..f3fdfdb41)

All of this is by reading, by SHA. Nothing was built, run or tested. Every size and time below is arithmetic, not a measurement.
Paths: `hv/` = unaos/libs/media/hevc_core/src, `xml` = unaos/libs/media/svg_core/src/xml.rs, `img` = libs/gneiss_pal/src/dsp/image.rs.

## Verdict

- **Push f3fdfdb41: yes.** N1 to N8 are answered. Nothing found here is worse than at 8309e0768.
- **Merge into the tree that boots on a real MacBook Pro: yes.** No kernel source and no guarded file changes; hevc_core is host only, and svg_core reaches a kernel only with
  UNAOS_SVG. N9 is the next cure, before hostile films or photos are called bounded. It is a fault of Stria and Facet, not of the boot.

## Findings

**N9, MEDIUM (older than this delta; the cloud's tree counts it). Frames that go out together are not asked for.**
hv/dpb.rs:246 `bump_all` makes a frame of every picture that waits, each by `Vec::with_capacity` (picture.rs:236). It is called with no ask from decoder.rs:273 (`flush`), :395 (end of sequence),
:497 (a new IDR) and :540 (a new size mid-stream); `make_room` (:555) does the same when a new SPS lowers the reorder depth. decoder.rs:514 sets aside `3 * n`, which is room for ONE frame.
A picture that is still a reference stays while its frame is made, so both are held.
Input: SPS 4096 x 4096, 4:4:4, 10 bits, 16 reorder pictures; 16 pictures of one block each, whose reference sets name all earlier ones; then an end-of-sequence unit. A few hundred bytes.
A picture is 145 MB, its frame 151 MB. In a room of 2.5 GB the 16 pictures fit (2.3 GB). The end of sequence then makes 2.4 GB more: 4.7 GB held.
At the worst about twice the room is held (4:4:4 above 8 bits); for 4:2:0 at 8 bits a quarter more than the room. The host's room is half the free memory, so the worst is all of it: an abort or a kill, not a refusal.
A HEIC reaches it too: `heic_tile` calls `flush` (img:346) before it counts the frames.
Stria needs no end of sequence: when a film is refused for its bytes, decode_swap.rs:107-108 calls `flush`, so it happens just when the room is full.
The extra bytes are not drawn on the shared account either, until the next ask.
Cure: count the frame of every picture with `output_needed` when a picture is asked for (decoder.rs:515, :545), as the cloud's `Dpb::bytes` does with `Picture::bytes(waits)`.

**N10, LOW (sum older, `48 * n` new). An unchecked product of two sizes from the file.** img:233-234 `item_room`: `(w + 64) * (h + 64)` and `48 * n`, on the raw `ispe`.
`heic_tile` calls it at :337, before `heic_dims` at :340. Input: one `hvc1` item whose `ispe` says 4294967295 x 4294967295. The product passes 2^64: a build with overflow checks panics; a release build wraps,
and the next lines answer "too large". `48 * n` passes 2^64 from about 2^30 a side. `avif_tile` has its check first (:304).
Cure: move the `heic_dims` lines above the decoder, or use saturating products.

**N11, LOW (older). A refused sample can spoil the good one after it.** hv/decoder.rs:258 `first_err.or_else(|| self.take_lost())` leaves `lost` in place when there was a first error.
Input: a length-prefixed picture of several slices whose work runs out at a later slice's own charge (:344 or :426), so `cur` is still there. `end_access_unit` drops it and sets `lost`.
`set_budget` does not clear it. The next sample's first unit is decoded, then answers the old `Refused(Work)` (:334), and the rest of that sample is skipped. The Annex B road in video/hevc.rs takes it, so only the
length-prefixed one is touched. Stria leaves a `Heavy` packet out and goes on (handlers/stria/src/decode_swap.rs:102), so it leaves out the next one too, perhaps a key picture. Cure: take `lost` always, then choose.

## 1. N1, hevc_core

| road | asked first |
|---|---|
| current picture | yes: `output`, `fits(2n)`, `hold_total`, `prepay` (decoder.rs:507-516). The geometry's tables (about a quarter byte a pixel, and a few words a tree block) come after `fits`, before the whole ask: small |
| missing references, both kinds | yes, by the rule that makes them (dpb.rs:163, :180); `all` grows by one picture each time |
| a refusal half way | the pictures made so far stay, and are counted by `held_bytes` |
| SAO's copy | yes, by the meter |
| frames going out | **one only: N9** |
| new size mid-stream | the new picture yes; the old ones' frames no (N9) |
| `take_lost` | makes nothing; see N11 |
| HEIF grid | a decoder a tile, dropped after it; its room is the tile's box |

ctu.rs, read whole: every buffer is a transform block (32 x 32 at most) or a palette unit (32 x 32; 64 entries, a predictor of 128, held by ps.rs:1181-1187). `num_palette_indices` is held to the unit before the list is filled.
Every loop is bounded by a block, a binarization's limit or the reference count. Each tree block is charged before it is read. The builder's word holds. No panic found.

Slice facts: 2,048 a slice, asked before the push (decoder.rs:567). By my count weights, lists and records take at most some 1,700 with the lists' doubling. `held_bytes` is worked out afresh from what is there, so it goes back on every road.
Parameter sets: 60,000 units, asked before the parse.

## 2. Against 343eedc9f: what their tree refuses and this does not

- Frames of the pictures that wait: counted there with each stored picture, not here (N9).
- One picture of 142.6 to 268 million pixels in a film: their limit is lower. A number, not a hole.
- A stream that holds 4 to 12 GB: their room is 4 GB, ours half the free memory and 12 GB at most. A number.
- A film's total work: one count for its whole life there; here a share for each packet by the player's clock (`room::Film`). A long hostile film ends there and is only slowed here.
- A slice refused for bytes: there the picture is dropped; here it stays and each later slice asks again. No loss of bound.
- `ask_missing`: the same two places, no gap. `ctbs_left`: here a charge for each tree block, the same.

This tree refuses what theirs does not: bytes of a unit, filters, hashes, parameter sets by their cost, the unit's own buffer, and a caller who left.

## 3. N2, svg_core

- Charged now: the tag's own names are pushed, then `look_up` (:563) pays, then `resolve` runs. Nothing is searched before it is paid for.
- 10 MB tag (400,000 names bound, 450,000 attributes): some 10^8 units for the order of names, 2 x 10^8 for the doubles, 5 x 10^7 for the look-ups. Under a second or so, against minutes before.
- Many small tags that each bind a name under such a parent sort again each time, and pay each time: the budget of 2^34 ends it after some 190 of them.
- Same answers: `partition_point` over (prefix, place) gives the last place of a prefix, which is what the walk from the end gave. `sorted` is dropped by a new binding and by a pop. An unbound prefix is still an error on an element
  and `Other` on an attribute. Doubles: the first 16 in the loop, the rest by the sort, as reviewed before.
- No recursion added.

## 4. N4 and N5

- Tiles are found by a sorted list; the first of a number wins, as `h.item` did. A tile past the edge is passed over before the look-up.
- `pay_for_bytes`: checked subtraction, saturating sum, asked before `h.data`. `Heif::data` refuses extents that add up to more than the file.
- 65,025 tiles: some 10^6 steps to find them. Each decoded one pays its bytes, 16 an extent, its record, three parameter sets and a slice. The allowance for each tile (`of(64, 64)`, some 650,000 units for HEVC) is above
  what a plain 64 x 64 tile of 4:2:0 costs, so an honest grid is not refused.
- `decode_sample` begins its count anew, so one tile may take the room's rest twice (its record, then its sample). Both are taken off after. A factor of two at most, once.
- A tile's own box: yes, `with_output(n)` and 48 bytes a pixel and 1 MiB. The sum is unchecked: N10.

## 5. N3

- unaos/libs/test_fetch.rs: blob 7677b6d82 at both f3fdfdb41 and 5471bbbde. The same bytes.
- The two `unsafe(link_section)` attributes put one function pointer in the list the system runs when a program ends (`.fini_array`; `__DATA,__mod_term_func` on a Mac). It prints the NOT RUN lines below libtest's count.
  The file is taken in only by h264_core/tests/common/mod.rs, and through it by hevc_core/tests/conformance.rs. Test code only; no shipped crate names it.
- h264_core and hevc_core hold one curl, mod.rs:62, after the gate at :57. No test of either runs it without the gate. `AETHER_TEST_FETCH=1` opens the gate too.
- Other crates in this tree still have curl; the ledger row SR10759 names eleven. It leaves out two: handlers/aether/tests/style_time.rs:43 (stops only for `AETHER_OFFLINE`) and tools/play-check/tests/audio_oracle.rs:55 (no gate). Older than this delta; the row wants both names.

## 6. Sentences

- img:59 "This picture is stored mirrored, ..." shown at :69 and :164. True: only the primary item's own `imir` leads there. It is said before other faults of the same file are looked for.
- img:60 "This picture is very large, ..." shown at :174, only in a grid over 64 million pixels with a tile of an odd side. True: UnaOS cannot. A grid of one column with an odd width and an even height could be halved by a small change;
  the word "yet" covers it. No file that this build could have shown gets the sentence.
- Facet shows both as they stand (handlers/facet/src/source.rs:191, :269).

## 7. Whole branch 2dd21cac8..f3fdfdb41

- player.rs, keymap.rs, una-abi, xhci/mod.rs, quartzite, bandy, video/text.rs: none touched. Kernel source: none. Every kernelwall file: the same.
- budget_core/src against ee738cd63: no difference.
- `unsafe` added: the two attributes of part 5, nothing else.

## 8. Trial merges

- exec-join 9442c38d4: tree 3929bc082, no conflicts.
- a1e165d24: tree 5271c3e61, no conflicts. It is already inside exec-join.

## Not read

- hv/intra, residual, deblock, sao, sei, level.rs beyond their diffs; inter.rs; the rest of ps.rs and slice.rs beyond the lines named.
- h264_core's own output queue: whether it has N9's fault was not looked at.
- av1_core, pixel_core, and svg_core outside xml.rs and parts of budget.rs.
- Most test bodies; the evidence files but JOIN.md's last part; whether anything builds, in this tree or in the merged ones.
