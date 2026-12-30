# REVIEW 323194bbd (exec-codecsize, delta 48f9cd707..323194bbd)

Independent adversarial review, by reading only. Nothing was built, run or timed. All times and byte ratios are estimates
from the code. Paths are under `unaos/` unless they start with `docs/`.

## VERDICT

**Not as it stands. Yes, once C1 and C2 are in the same merge.**

- For the kernel the delta is an improvement: by reading I found no panic, no unbounded index and no stack risk left in
  vp8_core, and every allocation the vp8 DECODER makes is now fallible. The kernel fault that remains (C1) was there
  before, and worse. But C1 still halts the machine on a picture, so the cure is not complete without `webp.rs`.
- C2 is a NEW fault: good AV1 stills that opened at 48f9cd707 are refused.
- C3 (no work limit) breaks the house rule in all four cores. It may follow as its own piece if the seat accepts a slow
  hostile file in the meantime: by reading the work is finite per input, but large.

## FINDINGS

### C1 HIGH: a WebP still halts the kernel, in `to_rgba`
`libs/media/pixel_core/src/webp.rs:349` calls `vp8_core::yuv::to_rgba`, which is `vec![0u8; w*h*4]`
(`vp8_core/src/yuv.rs:32`), infallible. I found no kernel `alloc_error_handler`, so a refused allocation is a panic and
the machine halts. At that moment planes (1.5 B/px) and RGBA (4 B/px) are held together, 5.5 B/px.

- aarch64, 48 MiB heap: anything over about 8.7 Mpx, less what the heap already holds. **An ordinary good 4000x3000 WebP
  photo does it.** A hostile file needs roughly 15 KB (about 3.4 bits a macroblock, all skipped).
- x86, 256 MiB heap: from about 45-48 Mpx up to the 64 Mpx cap; a hostile file of roughly 75 KB.
- Reached through `crates/kernel/src/video/facet.rs:1586` (`decode_first_frame`): opening in Facet, Quick Look
  (`quarry/quicklook.rs:269`, cap `u64::MAX`), wallpaper (`wallpaper.rs:337`).

Exact lines are in "WEBP.RS" below.

### C2 HIGH: good AV1 stills from 35.7 to 67 Mpx are now "malformed" (regression)
`libs/media/av1_core/src/obu.rs:1286` refuses any frame over 35,651,584 samples as `Error::Invalid`, whatever the level.
AV1 has `seq_level_idx` 31, "maximum parameters", for exactly this: no level limit is claimed.
Input: a 45, 50 or 61 Mpx camera photo as a single-item AVIF at level 31. The host image path admits up to 2^26 pixels
(`gneiss_pal` image.rs), so such a file got to the decoder and decoded at 48f9cd707, by reading. **No Budget can lift the refusal**, because
it is a constant in the header parser and is asked before the budget.
Cure: ask the constant only when the operating point's level is not 31 (or remove it and leave area to
`Budget.max_pixels`; `compute_image_size` is not handed the sequence header today); have the still callers use `decode_item_planes_within` (`image.rs:460`) with `max_pixels` 2^26,
since `Budget::DEFAULT.max_pixels` (`budget.rs:44`) is the same constant. Add a level-31 test over 35.7 Mpx.

### C3 HIGH (house rule), MEDIUM (effect today): no core has a work limit
Bytes in against pixels decoded, by reading, none timed:

| core | cheapest input | work bought | about |
|---|---|---|---|
| vp8, key frame / WebP | ~111 KB | 64 Mpx decoded and filtered | 600 px/byte |
| vp8, later film frames | 600 B to 3 KB | up to ~40 Mpx | 65,000 px/byte |
| h264 | ~12 B, one `mb_skip_run` over a P picture | 35.6 Mpx decode, deblock, output copy | 3 Mpx/byte |
| vp9 | ~100 B, all-skip 64x64 blocks; 8 frames a superframe | 35.6 Mpx a frame | 350,000 px/byte |
| av1, coded frame | 100-200 B | 35.6 Mpx through CDEF, restoration, superres, grain | 200,000 px/byte |
| av1, `show_existing_frame` with grain | ~3 B | a whole frame grained again | 12 Mpx/byte |

**A work limit is needed in all four.** The seat's position is right. Charge per macroblock or superblock BEFORE decoding
it, and also charge what costs no coded blocks: frames inferred for a gap (C9), `show_existing_frame` output and grain,
filter passes, output copies. It must be readable and settable by the caller, and an exhausted decoder must STAY refused,
so a retrying caller pays once. Today nothing is sticky: h264 `decode_sample` goes on to the next NAL after an error.
In the kernel, vp8's `past()` cure bounds a still to its file size; I estimate a second or more for 64 Mpx, on the
caller's thread (I did not trace which thread). An animated WebP multiplies that by its frames where all are decoded.

### C4 MEDIUM: the QUEUE's instruction can be followed into a new refusal
`docs/dev/QUEUE.md:407` (CODECSIZE-WEBP-BUDGET) tells the next builder to use `to_rgba_within`. With `Budget::DEFAULT`
(128 MiB, `vp8_core/src/budget.rs:28`) that refuses good pictures over about **24.4 Mpx** (5.5 B/px).
The room must be at least 6 bytes a pixel of `MAX_PIXELS`. Also, no kernel figure for room exists to pass: a decode that
takes nearly the whole heap without failing can make the next infallible allocation elsewhere in the kernel fail.

### C5 MEDIUM: other infallible allocations on the same kernel road
- `webp.rs:376` `raw.to_vec()` and `webp.rs:381` `.collect()`: the alpha plane, 1 B/px.
- `webp.rs:101` `frames[0].rgba.clone()`: a second whole canvas (animated path).
- `webp.rs:511` `Vec::with_capacity(ngroups)` and `webp.rs:703` `vec![..; 1 << FAST_BITS]`: up to 4096 groups of five
  codes at ~1 KB each, 20 MB or more from a VP8L file of ~41 KB. This can halt a 48 MiB machine by itself.
All older than this delta.

### C6 MEDIUM: every STRIA decoder is given the whole room
`crates/user-stria/src/media.rs:429` with `budget.rs:71`. An edit opening N decoders lets each hold all of `room()`.
Input: an edit of two films whose streams are larger than their containers say. The cores then answer errors, but the next
small infallible allocation (sound, interface) ends STRIA. Ring 3 only; the machine lives.
Sharing: give each decoder its ADMITTED cost (`media::state`, class-rounded) plus an equal part of the unclaimed rest,
divided by the most decoders live at once. An equal split alone would refuse a 4K film beside a small one.

### C7 MEDIUM: defaults under the 4x headroom rule
- vp8 128 MiB (`vp8_core/src/budget.rs:28`): a 4K film holds ~53 MB, 2.4x. An 8K VP8 film needs ~210-260 MB and is
  refused where it played before (the host uses `Decoder::new()`). Suggest 512 MiB for `Decoder::new`, with the key-frame
  road keeping its own figure.
- h264 1 GiB: 4K with 16 references ~383 MB, 2.8x. It holds the largest legal level by my estimate (~760 MB).
- vp9 1.5 GiB: holds the legal maximum (~1.3 GB). av1 2 GiB: holds 4:2:0 at the maximum; 8K 4:4:4 with eight distinct
  references may be refused (rare).
The h264, vp9 and av1 figures are under 4x but bounded by the standard's levels, so I would accept them. All are far too
loose for ring 3, which correctly passes its own `max_bytes`.

### C8 LOW: refusals are worded wrongly and shown unevenly
- `webp.rs:359` turns out-of-memory and over-budget into "malformed": a person is told a good photo is broken.
- STRIA shows the labelled stand-in picture only for AV1; over-budget vp8, vp9 and h264 surface as a decode error string.
- vp8's text reads "vp8: malformed (vp8: over the decode budget)".

### C9 LOW: one small h264 slice makes many whole pictures
`h264_core/src/decoder.rs:321-328`. A frame_num gap in a slice of ~12 bytes makes up to `max_num_ref_frames` (16 at most;
the default budget lets about 10 through at the largest size) pictures of ~94 MB, each zeroed. Bounded, and no longer a
loop over the gap. Charge it under C3.

### C10 LOW: thin fixtures, and a likely merge clash
- "Good streams bit-identical" rests on one or two small films a core. No pinned hash covers 10-bit, 4:4:4, film grain or
  superres, though those paths were edited.
- `sizes_kit/mod.rs` is a new file here; the finder's branch and the demux builder may carry their own copies.

## WEBP.RS: the exact lines (item 3)

Today: `decode_key_frame_strict` (default budget, fallible), then `to_rgba` (infallible, halts). Replace
`webp.rs:348-349` with:

```rust
    // 6 bytes a pixel hold the planes (1.5) and the RGBA (4) of the largest picture this crate admits; the heap answers
    // for the rest. Twice the pixels: vp8_core counts whole macroblocks, and `rgba_len` has already held w x h.
    let room = vp8_core::Budget { max_pixels: 2 * crate::MAX_PIXELS as u64, max_bytes: 6 * crate::MAX_PIXELS as u64 };
    let yuv = vp8_core::decode_key_frame_within(vp8, &room).map_err(vp8_err)?;
    let mut rgba = vp8_core::yuv::to_rgba_within(&yuv, &room).map_err(vp8_err)?;
    drop(yuv); // before the alpha plane is taken
```

Replace `vp8_err` (`webp.rs:359`) with:

```rust
fn vp8_err(e: vp8_core::Error) -> Error {
    if e.over_budget() {
        return Error::TooLarge;
    }
    match e {
        vp8_core::Error::Truncated => Error::Truncated,
        vp8_core::Error::Malformed(vp8_core::budget::NO_MEMORY) => Error::OutOfMemory,
        vp8_core::Error::Malformed(m) => Error::Malformed(m),
    }
}
```

In `decode_alpha`, replace the two arms' last lines (`webp.rs:376`, `:381`) with:

```rust
            let mut v = Vec::new();
            v.try_reserve_exact(raw.len()).map_err(|_| Error::OutOfMemory)?;
            v.extend_from_slice(raw);
            v
```
```rust
            let mut v = Vec::new();
            v.try_reserve_exact(px.len()).map_err(|_| Error::OutOfMemory)?;
            v.extend(px.iter().map(|p| (p >> 8) as u8));
            v
```

Not compiled. `vp8_core::budget` is a public module and `Error::OutOfMemory` exists in pixel_core. **Do not pass
`&Budget::DEFAULT` to `to_rgba_within`** (C4). Give the C5 lines at :101, :511 and :703 the same `try_reserve_exact`
treatment.

Then, as a second step: a `pixel_core` entry that takes `max_bytes` from its caller, with `room.max_bytes` the smaller of
the two, and the kernel passing for example half its free heap. After this step a 12 Mpx photo on the Pi is refused in
words and the machine goes on; showing it needs a scaled decode, which is separate work.

## THE OTHER ITEMS

**2. vp8_core, read whole except the numbers in tables.rs and consts.rs. No panic found by reading.**
- End of data: `past()` is asked after the header and every macroblock. It is looser than libvpx's own test, so I found no
  stream libvpx accepts that this refuses. Partition sizes go through `data.get`; the count is at most 8, in a fixed array.
- Segment ids, filter levels and quantiser indices are clamped; coefficients, edge samples and the last column's
  above-right are in range; odd sizes and 1x16383 are fine; scaling bits are ignored.
- Inter prediction cannot be reached from a WebP: the key-frame tag is checked first, and key frames read intra modes only.
- A change of size drops the references first; a failed allocation leaves no half-made state.
- Stack: roughly under 10 KB of the 64 KiB.
- Bytes: 8192x8192 needs ~124.6 MB against 134.2 MB and is asked before the first allocation. A still holds one frame
  buffer, not five. Trifle: `max_pixels` counts whole macroblocks, so 8191x8193 is refused under the default.

**4. h264, av1, vp9: the changed lines were read.** Apart from C2, no new fault found. Sides and area are asked before
products, crops saturate, weights and denominators are ranged, tile groups come once and in order, references are checked
per block before prediction, and vp9 asks `overran` twice a block. Some small infallible allocations remain, all bounded
(av1 noise stripes, output lists, h264 slice and parameter-set lists).

**5. What a person sees on refusal:** C8. Defaults: C7. Sharing: C6.

**6. user-stria is mostly plumbing, not only.** Behaviour also changes: the vp8 reset keeps its budget; vp9 drops an earlier
superframe picture; h264 now reports dropped output frames as errors. Films with cut-off partitions or tiles now give an
error where zeros were decoded before.

**7. Tests.** By their logic, at least two a core fail at 48f9cd707, and the evidence files agree: vp8 4 red, h264 9, av1 14,
vp9 2. Hashes are asserted in all four fixture tests, against values stated as taken at 48f9cd707. `sizes_kit` is a new
111-line test-only runner (child process, capped allocator, clock). Its `unsafe impl GlobalAlloc` is in tests only; the
cores add no `unsafe`.

**8. Cargo.lock:** dev-dependency edges only: h264_core to demux_core and h264enc_core, vp8_core to demux_core. No new crate.

**9. Guarded files:** none of them is in the delta's file list.

## THE BUILDER'S UNSURE POINTS

- AV1 level 31: refusing is wrong (C2).
- AV1 frame size not compared with the sequence maximum: harmless; area and budget hold it.
- VP9 has no limit on a side: harmless by reading. Sides are at most 65,536, the above-row arrays are counted in the
  budget, and the builder tests 65,536x544.

## NOT READ, OR SKIMMED

- vp8_core: the numbers in tables.rs and consts.rs. pixel_core `webp.rs` 820-1011.
- h264: unchanged code in mb, cabac, cavlc, intra, inter, deblock, most of decoder, dpb and ps.
- av1: unchanged code in modeinfo, mvpred, predict, inter, transform, loopfilter, cdef, restoration, tables, and most of
  decode.rs. vp9: unchanged code in modeinfo, intra, transform, loopfilter, probs, and parts of decoder.rs and inter.rs.
  **Older faults in these would not have been seen.**
- h264 and av1 `sizes` tests and av1 and vp9 `mutated` tests: not line by line.
- Kernel allocator internals, the thread Facet and Quick Look decode on, the kernel's optimisation level, and STRIA's
  `player.rs` handling of a decode error.
