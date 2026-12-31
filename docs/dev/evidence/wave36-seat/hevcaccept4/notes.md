exec-hevchold 40b0fd397: working notes (lanebench), 2026-12-31

1. Suites in a cut workspace (hevc_core, gneiss_pal), sealed, 6 GB:
   hevc_core dev 230 passed / 20 not run / 0 failed, release the
   same. sizes_heic 6 + 2 ignored, tiles_heic 13, both profiles.
2. The 20 not run: the same names as at bbd6324f7 (no vectors here).
3. The changed callers resolve without the browser crates and were
   built too: stria lost_pictures 11/0/0, nle lost_pictures 1/0/0.
4. Question A, named shapes (shapes.txt): every well-formed shape is
   the same in both decoders. Told as a loss, and played whole
   before: a sample of its own that holds nothing but units of
   reserved or unspecified types (10, 11, 22, 24, 31, 41 to 63) or a
   slice of layer 1. It lets go of every reference.
5. Question B (torn-films.txt): an IDR sample that is absent, of size
   0 or an SEI alone, where the group before kept its own IDR to its
   end: the next P is decoded over the OLD IDR and shown, nothing told.
   The same with sets and a zeroed IDR slice on the Annex B road.
6. Bound (bound.txt): 600 goes on, 601 ends; a good IDR brings
   goes_on back in the core.
7. The vector-less failures of thumb_core (3) and matrix (1) read an
   mp3 that is git-ignored and fetched; they do not touch H.265.
