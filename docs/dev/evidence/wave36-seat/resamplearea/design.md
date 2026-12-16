# RESAMPLE-AREA (SR1411-SR1413) — measured, designed, built

MEASURE: PASS (the seat) on the one-message design (callers, the pin count by a dry run, the cost). Conditions 1-6 answered here.

## What exists (measured at 85672260e and the kernel at a764e87ca)
yuv_core::scale had TWO resamplers: `nearest_rows` and `area_rows` (rmbp-ledger B980: whole-pixel boxes, planar, the
kernel Player's `vid filter area`). The kernel calls both and reaches timeline_core's `place_step` and `paint_in`. No
existing body changes in this arc: `box_rows` and `Canvas::blit_policy_area` are new, so the kernel's pixels and every caller
that does not opt in are byte-identical by construction.

## SR1411: the exact box
`yuv_core::scale::box_rows<const N>` (N = 4 RGBA, 1 a plane): overlaps in units of 1 / (sw * dw) are integers, an output's
weights sum to exactly sw (rows: sh), out = round_half_up(S / (sw * sh)), one rounding. u32 horizontal partials (< 2^24),
u64 sums (< 2^40), u64 positions. Streaming: each source pixel read once (at most two output columns / rows). The
division is `Recip` (one exact reciprocal per call: m = ceil(2^(n + l) / d), l = ceil(log2 d); floor(N * m / 2^(n + l)) =
floor(N / d) for every N < 2^n; proof in the doc comment; tested exhaustively for d <= 4096, N < 2^12, and at the extremes
d = 2^32, N = 2^40 - 1). An integer ratio takes a branch-free horizontal path (the same S). Outside its precondition it
returns false and writes nothing (tested); `Canvas::blit_policy_area` then falls to `blit_policy` (tested, byte for byte).
Up and mixed stretches stay nearest.

## Condition 4: box_rows (N = 1) against area_rows
At integer ratios (2, 3, 4, 5, 7, 8, 9 tested) the bytes are identical: both are round_half_up of the box mean.
At a non-integer ratio they differ: area_rows' boxes are whole pixels of unequal width ([0,2) [2,4) [4,7) at 7 -> 3), so a
pixel's weight depends on where it falls (one 210 pixel at 3 gives 105), where box_rows weighs by real coverage (90).
RESAMPLE-AREA-ONE (owed): area_rows as a call into box_rows keeps the kernel's bytes only at integer ratios; at the others
the kernel Player's `vid filter area` pixels would change (they would become the exact ones). It waits for the Player's
retirement or the seat's word.

## Condition 3: cost, and the live rule
See cost.txt: 4K -> 1080p 37.5 -> 22.4 ms (release). Still over 20 ms: owed RESAMPLE-AREA-FAST; a live render uses area up
to 2^22 source pixels, nearest above (SR1412); offline always area.

## SR1412: the renderer's fit (built)
render/video.rs `fit_pic` and `reel_rgba`'s fit through `blit_policy_area` by the live rule (`AREA_LIVE_MAX_PIXELS` = 2^22:
offline always area, live area up to it, nearest above). 4 pins moved, sent before the commit (pins-1412.md).

## SR1413: the host face's preview band (built; nle_face.rs granted)
`view::fit_area` (new, view.rs): the still at Letterbox's placed size (area up to the live bound, nearest above; `None`
when nothing shrinks). handlers/stria/src/nle_face.rs, the lines changed: the band closure in `Face::paint_role` fits the
playhead still by `view::fit_area` before `paint_labelled` / `paint_in` (the painter's blit is then a 1:1 copy); `pace_small`
is `view::fit_area`. Pins: `striapacetail_queue_held_small` unchanged (sizes only); `striapacetail_small_paints_same` moved
(old: the small still paints as the free `paint_in` of the full one, nearest; new: the small still IS the band's fit, and
paints as it). New: `resamplearea_band_paints_the_area_fit` (the face painting the full frame equals the face painting its fit).

## Owed (what a person still sees meanwhile)
- RESAMPLE-AREA-FAST: a 4K source while playing live stays nearest (sparkles) until u32 accumulators / SIMD bring 22 ms down.
- RESAMPLE-AREA-HEADS (161 tests hit): the timeline's clip-head thumbnails stay nearest (static: aliased, no shimmer).
- RESAMPLE-AREA-EXPORT (28): proxies, half-size and scaled-preset exports stay nearest.
- RESAMPLE-AREA-PIP (8, kernel-shared place_step: sibling _area fns): a shrunk picture-in-picture sparkles in motion.
- RESAMPLE-AREA-MIXED: a stretch shrinking one axis and growing the other stays nearest.
- RESAMPLE-AREA-ONE: area_rows as a call into box_rows (equal at integer ratios; the kernel's bytes move at the others).
- Matrix's BusPreviews opts in through `Canvas::blit_policy_area` when it lands.
