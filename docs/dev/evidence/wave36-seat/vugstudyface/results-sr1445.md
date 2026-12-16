# SR1445 — the result on the model, under MEASURE C1, C3, C5, C6, C8, C9

VUGSTUDYFACE, commit 3 of 5. The proof is vugface_core tests/study_result.rs, run by name in dev: 7 passed in 30.1 s.
The largest solve is the lug at h 5 / 4 (6,246 DOF).

## Colours from values

- cividis' nine stops are pinned. `ramp(1/16)` is [9, 44, 95], half way between the first two stops, rounded per
  channel.
- On the lug, every node's colour is `ramp((value − lo) / (top − lo))`.
- On a manufactured field (von Mises = x, the top set to 60): every colour is `ramp(x / 60)`.
- The fill's mix:
  - equal depths give the corners' mean;
  - unequal depths weigh the nearer corner more: [0.5, 0.5, 0] at 1/z [1, 3, 1] of a black and a [200, 100, 40] corner
    gives [150, 75, 30].

## Pick to value (C2)

- The reading at a node is that node's own von Mises and displacement, to the printed digits: "at (45.89, 0, 2.000) mm:
  von Mises 48.61 MPa, displacement 0.003367 mm [-0.003289 0.000719 -0.000050] mm".
- A click at the node's pixel pins a reading ("pinned at ..."); Escape unpins first.

## Stale and two studies (C8)

The document holds two studies on the lug.
- With t1's result shown, Right moves to t2: no field, no legend bar, no ring. The free area is pixel-for-pixel the
  plain frame's.
- Left back to t1 shows its result again.
- An edit (the bearing retyped) makes it stale:
  - the words: "the result is out of date: the model or the study changed after it ran; r runs it again";
  - the free area is again the plain frame's;
  - no run anywhere says "von Mises" or "displacement".
- `u` makes it current again.
- Found while making the frames, and fixed before this commit: a PINNED reading of a stale result was still listed in
  the panel. A result reading is now shown only while its result is current.

## C1: a singular peak's number appears nowhere

The L-bracket's raw peak is 40.4522 MPa, printed "40.45" or "40.5".
- The colour top is 39.6266 MPa, the highest nodal value outside the zone. The zone holds the peak node.
- No text run on the frame contains either printed form.
- The legend's top label is "above 39.63 MPa", every label ends in MPa, and the marker reads "peak: not a reliable
  number (below)".
- A reading at the peak node gives the singular sentence and no figure.
- The safety line is "factor of safety: not given: it governs at the same point as the peak, which is not a reliable
  number".

## C3: the safety band

With E 5 %, the band is [0.95238, 1.05263]. Each edge was tested 1e-9 either side:
- below: "below 1 by more than the estimate 5.00 %: the part yields at the peak";
- inside: "close to 1: within the estimate 5.00 %, it cannot be said whether the part yields";
- above: "above 1 by more than the estimate 5.00 %: the part does not yield".

With no companion: "within the patch gap 5.00 % (no coarser mesh was checked)". The lug at 2000 N reads "factor of
safety 0.7858 against yield 235 MPa (steel-s235, recalled): below 1 by more than the estimate 2.06 %: the part yields at
the peak".

## C5 and C6

Every text run lies inside the frame and on its own side of the panel edge, at 960x600 and 640x480. The cases: the lug
result, the bracket result, the material chooser, and a refusal. The model rectangle lies left of the panel.
- What makes it hold:
  - sentences that do not fit page with PageDown / PageUp, the last line naming what is left ("lines 1-17 of 19:
    PageDown / PageUp" at 640x480);
  - the peak label never runs into the legend's column; it wraps under the ring when there is no room beside it.
- `v` says "shape: deformed, displacements drawn 100 times their size".

## C9: every sentence has its glyphs

295 sentences were walked through `raster::has_glyph`, upper-cased as drawn:
- every PeakTrust variant;
- the safety words;
- every material line;
- every step prompt of every support and load kind;
- the keys;
- both results' lines, labels, notes and runs;
- a refusal;
- the stale words.

No character lacks a glyph.

## Go-reds (gored-*.txt), each run by name and reverted

- **stale-off** (the text not compared): the stale test fails.
- **other-study-shown** (the study id not compared): the stale test fails on the other study.
- **singular-off** (the zone rule off): the C1 test fails; the marker says "peak 40.45 MPa".
- **ramp-reversed**: the colour test fails at its first stop.
- **pick-centroid** (equal weights): the pick test fails; the reading is no longer the node's own value.
- **scale-unsaid** (the deformed note without the scale): the C1 test's C6 check fails.
- **band-off** (the lower edge at 1): the C3 test fails.
- **glyph-percent-off** (`%` removed from the font): the C9 test fails, naming `%`.
- **frame-under-panel** (the model rectangle to the frame's edge): the C5 test fails.
