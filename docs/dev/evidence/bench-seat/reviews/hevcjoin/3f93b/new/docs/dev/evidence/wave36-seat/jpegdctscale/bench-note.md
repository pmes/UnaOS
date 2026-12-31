# JPEG-DCT-SCALE — for the bench (C7)

1. Run once on this change, where the fetched vectors are (`unaos/libs/media/pixel_core/fetch-vectors.sh`, or `PIXEL_VECTORS=<dir>`): `cargo test -p pixel_core --test jpeg_kat --test oracle_digests`.
2. They SKIP on the cloud seat (no `tests/vectors/`): `jpeg_kat::jpeg_second_opinion_psnr` (every fetched JPEG), `jpeg_kat::jpeg_refusals_and_orientation` (testimgari.jpg, Landscape_6.jpg, testorig.jpg), `oracle_digests::chromium_pinned_digests` (28 JPEG entries of `tests/oracle_digests.txt` among the others).
3. They exercise the full decode only (`decode`, unchanged and pinned here by `jpeg_scaled::jpegdctscale_full_decode_pinned_before_any_change`); a red there means the parse split moved a byte the in-tree pin did not see.
