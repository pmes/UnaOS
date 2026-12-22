# The join of the study line (7702dab4e) and the trunk (419d3716d)

Conflicts, all six as foreseen: the ledger (both blocks; every id of both parents is there, one row of SR1638, ours, which is the later),
vug.md's long row (both sides' edits, which do not touch: ours end before word 2,501 of the row, the trunk's begin at 3,780), the key
test (`j` in the study's keys, `v` and `g` in the shadowed ones), and three frame files.

ONE PIN MOVED, fea_core tests/peak_trust.rs, a boss r 5 on a plate, 100 N sideways, 2 elements a quarter turn. Git merged both sides
cleanly; the suite found it.
| | highest stress | where |
|---|---|---|
| the trunk alone | read on the one folded element, halfway up the boss: a false peak | the test held it, to show the peak gets no figure |
| the two joined | 9.667 MPa | the boss's root, where it stands |
SR1657 foresaw it ("there the boss still reads 248.7 MPa where its elements hold 123, and 96.7 cured": its 1 kN is ten times this load).
The trunk's mesher leaves this one element (SR1622) and our reading does not take a stress from the node where its map vanishes. The
element is still said. The test holds both halves now: the peak at the root, and a peak put on that element still without a figure.

FRAMES. Re-made on the joined tree (release): vugcut/keyed-shaft-study is the trunk's to the byte (72.06 MPa, 3.261); vugmesh/08 and
vugcut/plate-hole-tension are the trunk's but for the seconds. So all stay the trunk's. Against ours: keyed shaft 72.49 -> 72.06 MPa,
factor 3.242 -> 3.261; 08's peak 81.25 -> 81.24, its change from the coarser mesh 9.31 -> 8.40 %: the trunk's mesher (SR1618), whose
coarser mesh holds no folded element.

FOUND LATER (with SR1659), not done at the join: feamulti/frames/09 and 10 were made on this branch with its old mesher and were stale on the
joined tree. Re-made: the press fit's sleeve 86.96 -> 86.91 MPa, its factor 3.174 -> 3.176, and the shaft's one folded element is now said.
Frames 01 to 07 had been re-made by the mesher line when it merged this one; run again, 05 and 06 differ in seconds only and stand.
