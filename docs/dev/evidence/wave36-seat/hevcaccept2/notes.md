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

## The probes of the report, again (`probe.txt`; release, overflow checks and debug assertions on, load 4 to 5)

80,000 pictures of 8 by 8 in one sample of 720,067 bytes: **0.193 s** at f8e1a5065; ours at 222374180 20.3 s in the same run (at 9e80c4379 it was 78.6 s, on another
container). 40,000: 0.114 s, 20,000: 0.050 s: it grows with the number now. The frames are counted at 42.5 MB, over the 19 MB they added to the resident size.
The two overlap streams, the source that ends in the block's own first 4x4 square and the second prediction block that copies from the first, are both refused
by name; the control is accepted, the same samples as before. The mutation run (30 minutes) and the refusal printer of the first report were not run again.

## The named changes, by reading at f8e1a5065

| change | in | where |
|---|---|---|
| 1, a running count of the waiting frames' bytes | yes | `Out`, hevc_core/src/out.rs:13; asked at decoder.rs:180 |
| 3, an intra block copy refuses a source that meets its coding block | yes | ctu.rs:1439 |
| 6, `item_room` and MAX_PIXELS | yes, otherwise than asked: the box is held to MAX_PIXELS, the stream has room to the next multiple of 64 a side and none beside it (their note says so, worst 5.4 % over) | gneiss_pal/src/dsp/image.rs:245 to 248 |
| 7, the two tests that said "not `Unsupported`" | yes: one asks for `Ok(())`, the other for `Truncated`, and a third decodes the same picture whole | decode.rs:274, sizes_hevc.rs:77, :84 |

## Does ours have the hole of `make_room`?

No, not by that way. Ours calls `make_room` at decoder.rs:466 and it answers nothing: `Dpb::bump` (dpb.rs:240) makes the frame and pushes it on a plain `VecDeque`, with no ask
that could be refused, so no loss is noted and `decode_annexb` goes on. The price is the other fault, 20 s for the sample above, and a list that grows without asking.

The wider way in is in both, by reading, not run: `decode_annexb` stops at the first unit that errs (ours decoder.rs:186 to 191, theirs :238 to 244), and a unit
that is no slice and does not parse, a PPS between two slices of one picture (ours :298), leaves the picture begun as it is. The slices after it are not read, and the next
picture or a flush stores it short (ours `finish_picture`, :532). The caller was told the error; the picture carries no mark. `decode_sample` reads on after
an error (ours :194 to 208) and has no such hole.
