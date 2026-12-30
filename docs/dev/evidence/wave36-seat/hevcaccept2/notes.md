# HEVCACCEPT2: notes, exec-hevcjoin read at f8e1a5065 (the tip the seat fetched, the same commit)

How it was run. The tree at f8e1a5065 does not resolve offline here: `image` 0.25.10 wants `exr`, which is not in this container's registry (aether's
dependency alone). So `libs`, `unaos/libs`, `unaos/crates/una-abi`, `Cargo.lock` and the toolchain file were taken by `git archive` into a scratch workspace whose
root manifest is theirs with the members cut to `hevc_core` and `gneiss_pal`: same sources, same lock versions, same profile. No product code and no test changed.
Sealed to loopback, `ulimit -v 6000000`.

| suite | profile | passed | not run | failed |
|---|---|---|---|---|
| hevc_core, whole | dev | 212 | 20 (all "is not here, and is fetched only with UNAOS_TEST_FETCH=1") | 0 |
| gneiss_pal sizes_heic | dev | 6 | 2 (`#[ignore]`: "red: LEDGER SR2113, the bench's file") | 0 |
| gneiss_pal tiles_heic | dev | 9 | 0 | **1** |
| gneiss_pal sizes_heic, the two ignored ones too | release | 8 | 0 | 0 |
| gneiss_pal tiles_heic | release | 10 | 0 | 0 |

The red: `a_canvas_past_the_room_is_not_made`, twice, the second time alone at load 3.6: "HANG, stopped after 10 s: SIZES read in 0 ms". The bounded read is done at
once; then the child goes on to the test's last line (tiles_heic.rs:173), a whole decode of 8192 by 8192 in an unoptimised build, under the same 10 s clock.
