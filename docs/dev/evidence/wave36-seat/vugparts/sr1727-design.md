# SLANTED-MOUTH-RIM (SR1727): the design. Nothing of it is built

**Refused today:** a collar whose rim runs across the mouth of a hole drilled at a slant (brep_core tests/band_flange.rs:244, `CROSS_NEAR`). By the same
rule, a slanted hole that crosses a shaft's end edge, read in the code and not tried.

**What is missing** is one kind of point: where a ring round a pipe's wall meets a round hole at a slant to it. The rest of the road is there: the two
mouth curves, the pieces, the printed edges (SR1726).

**The point.** On the ring, at angle t, the square of the distance from the hole's axis less the hole's radius squared is a wave of two turns: at most four
zeros, no square roots that give them. SR1755 needed the same for a rounding's own seam and solves it (src/bool/near.rs `seam_in`): a bound on the wave
and on its slope says of a stretch that it is empty, that it holds one crossing, halved to rounding, or that it must be halved itself; one still
undecided under Tol.lin is a touch, and refused as every touch is.

**Measured** (`run/sr1727-slant.py.txt`): 20,000 random pipes and holes, leaning 1 to 70 degrees from square. Zeros: none 9,148, two 9,345, four
1,507. The worst point is 3.6e-14 mm off the hole. At most 604 stretches looked at.

**What to build**, about 40 lines and 120 of tests:
1. `seam_in`'s solver taken out as `ring_in(circle, cylinder)`; `seam_in` calls it.
2. `mouth_at`: a hole at a slant asks it on the ring its flat has on the wall, and keeps the points on its own mouth (today's filter).
3. A rim itself (a ring's edge against the hole's wall) asks it too, in `edge_meets`, where the answer is `Open` today. Without this the mouth's point is
   found and the rim's is not, and the two would not share a corner.

**The question for the seat.** Step 3 can serve that pair only, or every circle against every leaning cylinder. The second also cures a slanted hole across a
shaft's end edge, and turns more pins: every `CROSS_NEAR` whose edge is a circle. I would build the first, count what the second turns, and send that.

**Checks:** a collar at five heights over holes leaning 10, 30 and 60 degrees, either body first, against the pipe with its hole plus the ring less what the
hole takes of it, over slices; three chords; STEP out and back; a rim that only touches the mouth stays refused.
**Pin:** band_flange.rs:244, refused -> built.
