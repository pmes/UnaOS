exec-hevchold 40b0fd397: working notes (lanebench), 2026-12-31

1. Suites in a cut workspace (hevc_core, gneiss_pal), sealed, 6 GB:
   hevc_core dev 230 passed / 20 not run / 0 failed, release the
   same. sizes_heic 6 + 2 ignored, tiles_heic 13, both profiles.
2. The 20 not run: the same names as at bbd6324f7 (no vectors here).
3. The changed callers resolve without the browser crates and were
   built too: stria lost_pictures 11/0/0, nle lost_pictures 1/0/0.
