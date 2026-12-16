# SR1446 — the frames, for Peter

VUGSTUDYFACE, commit 4 of 5.

vessels/vug-view/tests/study_frames.rs writes the frames: 5 tests, by name in dev, passing in 45.7 s.
- Each test is under 60 s.
- The largest solve is the lug at h 2.5 / 8 (18,189 DOF on the document's swept road; about 20 s of solve in dev).

Each frame is painted by the face core's own `raster::render` and encoded by pixel_core, with a words file beside it:
the keys, then every text run the screen drew. The output is frames/:
- 12 frames at 960x600;
- the two narrow ones at 640x480 (C5);
- 28 files in all.

The index is frames.md; for-peter.md shows them in order, one line each on what Peter is looking at and which key got
there.

Four defects were found by looking at the frames, each fixed in the code before SR1443 was committed:
- the sentence block covered the part. Now the model is framed between the legend column, the panel and the
  sentences, and the coarse-mesh flags are one sentence per kind.
- the peak label at 640x480 ran into the legend. It now wraps under the ring, clear of the legend's column.
- measured counts printed as 2.0000000000000013. They are now whole numbers.
- a stale result's pinned reading was still listed, and the sentences at 640x480 were cut off. Both are now proved in
  SR1445.
