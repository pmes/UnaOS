# A fourth ten parts (SR1872)

Drawn from memory of common parts, by hand, before trying any: `drawn/`, as `.vug.txt` so that no test takes them for finished parts, committed before the first was opened. Four build
as drawn, four after a change, two stop. Each that stands is in `parts/` and `frames/`; its volume is held to a hand sum or to points counted in the drawing
(`run/fourth-ten-count.rs.txt`, written apart from the program).

| part | as drawn: features built | then | mm3 | without the program |
|---|---|---|---|---|
| 1 universal-joint cross | 5 of 5 | | 19,027.5616 | 19,027.5616, by hand |
| 2 lifting eye | 1 of 7, stops at line 9, the neck | changed: 6 of 6 | 31,065.396 | 31,065.625, 200 million points |
| 3 hose barb | 5 of 5 | | 2,210.7457 | 2,210.7457, by hand |
| 4 shaft for a half-round key | 1 of 4, stops at line 27, the key's seat | **stops**; without the seat 3 of 3 | 20,838.184 | not counted, no part |
| 5 piston | 5 of 5 | | 104,077.700 | 104,077.237, 40 million |
| 6 connecting rod | 1 of 11, stops at line 9, the small eye | changed: 10 of 10 | 34,374.035 | 34,373.996, 200 million |
| 7 spindle nose | 8 of 8 | | 148,425.988 | 148,425.706, a thousand million |
| 8 timing-belt pulley | 8 of 9, stops at line 31, the hub's end edge | the name written whole: 9 of 9 | 21,010.0585 | 21,010.0585, by hand |
| 9 banjo bolt | 8 of 9, stops at line 41, the thread's note | the name written whole: 9 of 9 | 3,755.115 | 3,755.116, a thousand million |
| 10 valve body | 1 of 7, stops at line 36, the neck | **stops**, as in the third ten | | SR1819 |

A line that waits on a stopped one is counted as not built; to see past each stop the drawing was tried again with that line changed or left out, all in `tried/`.

## What stops, and whether it should

- **The half-round key's seat (4), SR1874.** On the taper: "a round hole across a taper must pass wholly inside it: this one breaks out through the side or the point". On a straight
  shaft the same: "a round face and a round face cut into each other there along an edge that is not built". A true limit, read in the code: where two rounds cross, the edge is followed round
  the narrower one, and here neither passes through the other. What it needs is only the short piece of the edge between the seat's two flat cheeks, and there the edge is plain: at an
  angle t round the shaft it stands sqrt(9.5^2 - (R cos t - 14)^2) from the middle of the seat. Read, not tried.
- **The eye's neck (2), SR1875.** Drawn 16 mm wide on a ring 14 mm thick; the sentence says to make it narrower, and at 12 it builds. A neck wider than its ring is a true limit.
- **The roots where the rod's web meets the big eye (6), SR1873.** Two ways, both refused. Rounded after the join: a rounding takes a round face only while it is whole (brep_core
  src/fillet/mod.rs `cut_guard`), and the join has cut it. Drawn in the web's outline: two round faces that only touch along a line, which the cut does not take (a flat that ends so is taken
  since SR1751). The first said to ease the edge "before cutting the keyway or slot", and there was neither: a new sentence.
- **The root between the neck and the ring (2).** The edge there is two halves of one, and no name tells them apart. Under that it is SR1817's: an edge that is neither straight nor round.
- **The small eye before the web (6).** My order, not the program: "the body would be in 2 pieces". With the web first it builds.
- **A short name that fits two (8, 9).** Right to refuse, and it did not help: `sentences.md`, H. It names both now, and to write one of the two is what mends it, which a test does with
  the names from the sentence itself (doc_core tests/ten_fourth.rs `a_name_that_fits_two_is_answered_with_both`). On the screen a click picks the whole name.

None is a false refusal such as SR1820's was. Go-reds: `gored/sr1872-*.txt`, three.
