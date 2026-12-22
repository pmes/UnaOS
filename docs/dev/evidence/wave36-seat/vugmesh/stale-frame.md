# vugthin/frames/02-enclosure-studied: a stale frame, re-made

The frame and its release-only test (vessels/vug-view/tests/thin_frames.rs) held a figure the tree no longer draws.

| | old frame | the tree now |
|---|---|---|
| peak von Mises | 50.26 MPa | 20.57 MPa |
| patch gap at the peak | 77.1 % | 5.18 % |
| factor of safety against yield 276 MPa | 5.491 | 13.42 |

CAUSE: SR1555 (89545a104), VOLMESH-THIN-FILLET, the only commit between 902dff798 and c10bb09fd that changes what the general
mesher returns. Shown by running, not by reading (run/vugthin-02-enclosure-cure-off-and-on.txt): the same study on this tree
with SR1555's cure switched off (`GeneralOptions::curved_cure` false) gives 69,461 T10, 9 rounds, peak 50.260 MPa at
(77.699, 3.691, 22.803), gap 77.10 %, the old frame; with it on, 69,897 T10, 8 rounds, 20.569 MPa at (76.467, 2.383,
28.633), 5.18 %. The cure peels one element its own curved mid nodes had folded and the rounds after it differ, so the
finished mesh is another one. The old peak sat on the enclosure's upright corner, 7 mm under the lip. Whether the peeled
element was the one carrying it was not measured; the old mesh's own 77 % says its stress there was not settled.

The old frame was not a wrong claim by the screen: it said the peak could be off by 77 %.

vugmesh's own commits do not move it again: SR1565 never freezes this surface, SR1577 gives the same mesh, and SR1567 moves some
of its nodes (sr1567.md) but not the peak or the gap at the figures printed (run with the lift off: 20.569, 5.18 %).

Also recorded at 50.26 MPa, true of the tree they were written on: vugthin/sr1542.md, vugshell/sr1552.md.
