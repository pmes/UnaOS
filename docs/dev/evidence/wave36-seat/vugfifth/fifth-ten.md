# A fifth ten parts (SR1986)

`MEASURE: PASS`, by message, with two conditions: try the lines after each stop, and list a changed part as changed beside the line as drawn.

Named in one list before any was drawn (`named.md`), all ten drawn before any was opened (`drawn/`, their sums in `run/drawn.sha256`). A line is a feature or a thread's note. "As drawn" counts the lines built up to the first stop, "in all" the
lines that build once the stopped ones are changed or left out. What stands is in `parts/` and `frames/`.

| part | as drawn | in all | mm3 | without the program |
|---|---|---|---|---|
| 1 threaded adapter, M20 x 1.5 outside, M10 inside | 6 of 9, stops at line 40 | 9 of 9, one changed | 12,436.895 | 12,437.024 |
| 2 sheet-metal tray clip, three bends and a hem | 5 of 5 | | 5,046.947396 | 5,046.947396, by hand |
| 3 cast lever bracket, 2 degrees of draft | 2 of 10, stops at line 28 | 8 of 10, two left out | 71,448.775 | 71,448.849 |
| 4 spring clip | 3 of 3 | | 792.007513 | 792.007513, by hand |
| 5 stepped cam | 5 of 5 | | 20,572.962 | 20,572.663 |
| 6 motor shaft | 6 of 8, stops at line 34 | 7 of 8, one moved, one left out | 63,424.146 | 63,423.983 |
| 7 dovetail slide | 3 of 9, stops at line 31 | 9 of 9, two moved | 110,771.575 | 110,771.514 |
| 8 pump impeller | 5 of 8, stops at line 24 | 7 of 8, one left out | 47,100.437 | 47,101.062 |
| 9 lateral wye | 4 of 11, stops at line 18 | 10 of 11, one left out | 135,260.381 | 135,260.590, 400 million points |
| 10 rod end | 1 of 9, stops at line 9 | 9 of 9, two changed | 7,867.265 | 7,867.230 |

By hand, or 40 million points counted from the drawing by a program that holds none of ours (`run/fifth-ten-count.rs.txt`). The furthest from its count is 1.5e-5.

## Each stop: the line as drawn, what was done, and whether it should stop

- **1, line 40.** `hole way on=ad face=[operand 1 [extrude cap_end 0 0]] at=[0 0] d=6 depth=thru`: a 6 mm drill through the pointed bottom of an 8.5 mm hole: "that cut leaves a round face in a shape that is not built". **A false refusal.** Tried on a
  plain bar at nine placings of the seams, both orders: refused in all. The boolean turns away any ring on a cone that comes to its point (brep_core src/bool/mod.rs `whole_ring`). Changed: the tap hole drawn with a flat bottom, `tip=118` left out. SR1987.
- **3, line 28.** `fillet rim ..`, the foot's top rim: "fillet chain: a wall not perpendicular to the face". The walls lean by the draft. A limit, though every face of the answer is a plain round or a ring. Left out. SR1988. BUILT since: `parts/03-cast-lever-rim-and-root.vug`, `-rim-and-web.vug`; the drawing now stops at line 41 only.
- **3, line 41.** `fillet webfoot ..`, the web's two feet: "that edge cannot be rounded or chamfered yet". Not the draft: a plain web against a plain upright boss is refused the same (`tried/a-plain-web-straight-boss.vug.txt`). Both faces are flat;
  only the wall the edge ends at is round. A limit, and the one met soonest. Left out. SR1989. BUILT since, with the boss's own foot left square: `parts/03-cast-lever-web-feet.vug`; the two together meet three roundings in a corner, SR2105.
- **6, line 34.** `hole key on=shaft face=[swept revolve n5] ..`: the ring's groove had cut that wall in two, "is 2 faces of the body", with both names whole. Right to refuse. Moved: the keyway before the groove.
- **6, line 35.** `fillet lips ..`, the lips of a keyway with round ends. Owed before, as expected. At the round ends the edge is where two rounds cross, and no rolled ball leaves a face of the five kinds there. The straight lips alone are refused too,
  as they end on those rounds. My own words for the slot's walls were wrong at first (`swept revolve` for `swept extrude`). Left out. SR1993.
- **7, line 31.** `hole ma on=slide face=[swept extrude b6] at=[-30 10] ..`: the cross slot had cut the top in two; right to refuse, as in 6. Moved: both holes before the slot, and `at=[10 10]`, since on a side face `at` starts at an end of the side and I had
  written the sketch's x. On a body drawn against its sketch's normal it starts at the segment's END, which the note in doc_core src/hole.rs does not say; the count found it.
- **8, line 24.** `fillet feet ..`, the vanes' feet: a foot along an arc that runs into the hub. One alone: "two edges run into each other there without an angle between them", which names no fault a person can see. SR1989 with 3's. BUILT since for the vanes' sides: `parts/08-pump-impeller-vane-feet.vug`; with the straight free ends in the list it is refused in words that say so, SR2105.
- **9, line 18.** `fillet saddle ..`: SADDLE-ROUND (SR1817), as expected.
- **10, line 9.** `extrude shank .. length=40 as=join into=eye`, a shank exactly as thick as its eye: "two edges run into each other there without an angle between them". The crossing just touches both rims of the eye. A limit. Changed: the eye 14 thick for 12. SR1994.
- **10, line 43.** The M8 thread's note in a 6.8 mm hole: "M8 x 1.25 is tapped in a hole 6.647 to 6.75 mm wide, and this one is 6.8 mm; bore it 6.75 mm". **A false refusal**: 6.8 is the drill every chart gives for M8. The program takes d - P and no more. Changed: 6.75. SR1990.
