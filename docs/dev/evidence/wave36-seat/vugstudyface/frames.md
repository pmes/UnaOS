# VUGSTUDYFACE — the study screen, frame by frame

Each frame is the state of the study screen (`vugface_core::study`) after the keys and clicks named in its `.txt`,
painted by the face core's own raster (the pixels any face draws). The test that writes them is
`vessels/vug-view/tests/study_frames.rs`, and every state it shows is asserted in vugface_core's tests/study_*.rs.
Each `.txt` holds the keys, then every text run the screen drew (upper-cased, as the bitmap font draws). `[panel]`
marks the study panel's runs.

| frame | size | what the person did | what the screen says |
|---|---|---|---|
| 01-no-study-yet | 960x600 | `x` on a body with no study | "no study of the body yet: Enter makes one (it asks for the material first)" |
| 02-material-chooser | 960x600 | Enter | the library's five materials, each with its published figures and units |
| 03-picking-a-face | 960x600 | steel-s235, + support, fixed, the pointer over the end face | the face tinted; "[swept extrude s1l2]: plane, 40.00 mm²" |
| 04-a-study-set-up | 960x600 | a click; + load, bearing, a click on the hole, -2000 0 0 | the study's rows, the faces tinted moss (support) and clay (load) |
| 05-mid-solve | 960x600 | `r` | the bar at the solve's fraction; "solving: factoring the stiffness (the direct solve), 36 %, about 1.2e9 multiply-adds" |
| 06-lug-result | 960x600 | the result, a click near the hole | cividis 0.59 to 299.1 MPa, the peak, three sentences, the safety below 1, the pinned reading |
| 07-round-hole-result | 960x600 | `x`, `r` on the round-hole bar (h 10 / quarter 2) | its result; the coarser check refused in words (quarter 1) |
| 08-bracket-singular | 960x600 | `x`, `r` on the L-bracket | "peak: not a reliable number"; the legend's top "above 39.63 MPa"; the sentence; the safety not given |
| 09-lug-stale | 960x600 | h edited after the run | the model plain; "the result is out of date ..."; no figure of the old result |
| 10-refused-no-support | 960x600 | `r` with no support | fea_core's free motions in words; "add a support (fixed holds a face completely)" |
| 11-refused-too-big | 960x600 | `r` under limits of 100 elements | doc_core's TooLarge; "a coarser h asks for less (Enter on the study row edits h)" |
| 12-lug-deformed | 960x600 | `v` | "shape: deformed, displacements drawn 100 times their size" |
| 13-lug-result-640x480 | 640x480 | the lug at the narrow size | everything inside the frame; the sentences paged: "lines 1-17 of 19: PageDown / PageUp" |
| 14-bracket-singular-640x480 | 640x480 | the bracket at the narrow size | the peak's label wrapped under the ring, clear of the legend |
| 15-plate-at-the-floor | 960x600 | `x`, `r` on the bending plate 120 x 60 x 2 (FEA-SCALE SR1470) | solved on multigrid at the rounding floor; the one line "solved as far as the arithmetic allows: the forces balance to 2 parts in a billion" under fea_core's peak sentence; the coarse-mesh line names the 2 mm faces |
