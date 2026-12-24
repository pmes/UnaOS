# A third ten parts

Drawn from memory of common parts, by hand, before trying any. Four build as first drawn; six stop, each at one line. The list is the product: nothing was cured for them but one
sentence.

| part | as drawn | mm3 | counted, 40 million points | frame |
|---|---|---|---|---|
| 05 bearing cap | builds | 50,038.976 | 50,038.854 | frames/05-bearing-cap.png |
| 07 cam | builds | 19,325.123 | 19,324.981 | frames/07-cam.png |
| 09 crank throw | builds | 83,772.345 | 83,772.091 | frames/09-crank-throw.png |
| 10 spur gear, straight flanks | builds | 17,579.756 | 17,579.833 | frames/10-spur-gear.png |

| part | stops at | why | what builds instead | row |
|---|---|---|---|---|
| 01 pipe tee | line 9, the branch | as wide as the run | a branch of 33.8 mm on 34 | SR1816 |
| 02 reducing tee | line 15, the rounding | the edge is where two round faces cross | the same tee, that edge square | SR1817 |
| 03 manifold block | line 13, the first drilling | as wide as the gallery it meets | all drillings 9 mm | SR1816 |
| 04 knob | line 18, the first scallop | cuts the domed top beside its middle | a flat top | SR1818 |
| 06 corner bracket | line 50, the relief hole | just reaches the line where each bend begins | the hole half a millimetre further in | SR1820 |
| 08 valve body | line 36, the neck | a ring on a ball across the ball's own line | the body without its neck | SR1819 |

The drawings that stop are in `tried/`, with the one that builds instead, as `.vug.txt`, so that no test takes them for finished parts; remove `.txt` to open one. The volumes of the
ones built instead were not checked another way. `run/counted.txt` has the counts of the refused parts too, for whoever builds them. Tests: doc_core tests/ten_third.rs.

**A suspected false refusal.** The corner bracket's relief hole at 5 and at 5.8 mm is said to "only just touch another face of the body (sub-face sample on a boundary)". It is centred
8 mm from the corner, on the line where the two sheets' edges meet, and the bends end at 5 mm, so it stays 0.5 and 0.1 mm clear of them and touches nothing. Moved half a millimetre in,
6 mm wide, it builds. Not traced. To see it: `tried/06-false-touch-5.vug.txt` and `tried/06-false-touch-5.8.vug.txt`, line 50 of each. SR1820.

**Found on the way.** A shaft end sawn through its axis, cured (`sr1814.md`); a saddle's rounding that advised about a keyway (SR1817, `sentences.md`, E).
