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
