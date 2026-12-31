# SR1442 — the small-load rule proved (it was owed at SR1430)

`Singular::SmallLoad` fires when the peak node is in an element touching a face load's face of area below one
element's face (size², with size the measured (V / N)^(1/3)). SR1421 shipped it documented but unproved; this commit
proves it.

## The fixture (fea_core tests/peak_trust.rs)

- A plate 10 x 10 x 2 with its corner (10, 10) chamfered by a 0.4 mm leg. The chamfer face is 0.566 x 2 = 1.131 mm².
- Fixed at x = 0, with 200 MPa pressure on the chamfer. Swept road, h 5.
- 594 DOF, size 1.386 mm, size² 1.922 mm². 0.11 s dev.

The peak is 159.88 MPa at (9.6, 10, 0), on the chamfer, not on the held face's flag. The rule fires with area
1.1314 mm², and the one sentence has no number:

"the highest stress is under a load on a face smaller than one element, where the stress grows as the mesh is refined;
it is not a reliable number: spread the load over a larger face or read the stress a little away from it"

## Is the sentence true on this fixture? Measured in release, the same study at four levels (a probe, not committed)

| h | DOF | size² (mm²) | peak (MPa) | where | patch gap | rule fires |
|---|---|---|---|---|---|---|
| 5 | 594 | 1.922 | 159.88 | (9.6, 10, 0) | 341 % | yes |
| 2.5 | 1,476 | 0.977 | 161.81 | (9.6, 10, 2) | 343 % | no (the face now spans an element) |
| 1.25 | 8,565 | 0.252 | 161.88 | (10, 9.6, 0) | 275 % | no |
| 0.625 | 58,887 | 0.063 | 183.49 | (9.59, 9.59, 2) | 251 % | no |

The peak grows at each level and does not settle, and the recovered and reported fields never agree near it. "it is
not a reliable number" holds here.

What this does not show: from h 2.5 the face is resolved by size and the rule is silent, while the peak is still
unresolved. It then sits where the pressure stops at the chamfer's edges. There the person reads the free figure, "the
recovered and reported peaks agree within 343 %", which says plainly that the peak is not trustworthy. A rule for a
loaded face's edge is not claimed by this arc.

## Go-red (sr1442-gored-smallload-off.txt)

With the rule off, the peak reads as a number (`singular` None) and the test fails: "the small-load rule fires: None".
The rule was then reverted.
