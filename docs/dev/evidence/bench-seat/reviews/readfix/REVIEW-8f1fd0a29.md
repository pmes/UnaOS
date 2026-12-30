# Review of exec-readfix 8f1fd0a29 (delta f3fdfdb41..8f1fd0a29)

All of this is by reading, by SHA. Nothing was built, run or tested. Sizes are arithmetic, not measurements.
Paths: `hv/` = unaos/libs/media/hevc_core/src, `img` = libs/gneiss_pal/src/dsp/image.rs, `ae/` = handlers/aether.

## Verdict

- **Push 8f1fd0a29 as the final tip: yes.** N9, N10 and N11 are answered in shipped code; no new fault was found there. N12 to N15 are in tests, in one evidence file and in words. Correct N12's sentence at the join.
- **Merge into the tree that boots on a real MacBook Pro: yes.** No kernel source, no guarded file and no registry changes. Merging with exec-join 9614c7b20 has no conflicts.
- Until the join with the trunk, run Aether's tests sealed from the network (N12).

## Findings

**N12, MEDIUM (tests only; older than this delta, but the delta brings a file that says otherwise). Aether's own tests still ask other machines, with no knob.**
docs/dev/evidence/benchowed/test-network.txt, "By a name server", says aether's look-ups are refused by `gneiss_pal::api::dial::may_look_up` and by the loopback guard. Neither exists in this tree
(no `may_look_up`, no `set_guard`). The ledger row SR10759 and ae/tests/loopback/mod.rs:5 do say that the guard is missing; the evidence file is the wrong one.
Input: `cargo test -p aether` on a machine with a network and no knob. The list is that of commit 5b320418d, which cured it in the trunk (30 requests); the same lines still stand here:
- ae/src/engine_tests.rs:163 `invalid.test.domain.for.test`; :272 `cdn.example.org`, an audio element;
- ae/src/engine_tests.rs, the `img_alt_*` tests (`missing.png` under example.com, :4451 to :4707 and on), `img_autowidth_aspect_video_source_unchanged` (`a.mp4`);
- ae/tests/data/headerband/google-home.html, loaded at engine_tests.rs:3998 and :4230: www.gstatic.com, a real third party;
- ae/src/pdf/tests.rs (`pagesave.example`: mhtml_save_as, complete_folder, fetch_stub); ae/tests/devtools.rs:8 (`devtools.test`).
Cure: the join takes the trunk's files. Until then one line at the head of the evidence file: "aether's part is not true of exec-readfix".

**N13, LOW (tests). Some tests that did not run are still counted as passed.** test-count.py sees a NOT RUN line, or the word SKIP / SKIPPED in capitals, or a line that begins "skipped: ". It cannot see a silent `return`.
- unaos/libs/fs/exfat_core/tests/image.rs:22 says "image KATs skipped": with EXFAT_FIXTURE unset, six tests count as passed.
- handlers/comscan/tests/discovery.rs:179 says "skip: no IPv6 loopback".
- unaos/libs/fs/unafs/tests/replace_review3.rs:141 "no /dev/full on this host: skipped".
- ae/src/fonts/mod.rs and libs/text_host/src/raster.rs: a bare `return` where a font is absent, no word at all.
All but the unafs one are cured at 5471bbbde, in files this branch did not take. So a count from this tree is a little too high. The script's own text promises less than the reader may think: "says so by a line".

**N14, LOW (tests). A gate in the builder tool.** unaos/builder/src/main.rs:339 runs curl for each fetched row of testf.list with no knob, whenever an image is built (:1631, :1755). The one `#[test]` that calls it (:2987) lists generated rows only, so no
`cargo test` reaches the network by it. `./arroyo test` builds an image, and does, on an empty cache. unaos/arroyo has curl of its own for fonts, firmware and toolchains (:4184, :4346, :4363, :10297, :13230).

**N15, NOTE. Small things in words and numbers.**
- hevc_core/Cargo.toml:15 still says the count "is 156"; the line above says 155.
- `hashes` and `dpb.generated` (hv/dpb.rs:364) grow for a film's whole life; no shipped caller takes them, and `held_bytes` does not count them. Some 16 bytes a picture, 4 a made reference: a few MB in two hours. Older.
- When a sample has an ordinary error first and is then refused at its end, the caller hears the ordinary one (hv/decoder.rs:261, h264_core decoder.rs:163). Stria ends the run on a corrupt packet and goes on after a heavy one. The answer was the same before.
- The adapters' `flush` (gneiss_pal dsp/video/hevc.rs, h264.rs) never asks `take_lost`. In h264_core a frame refused in a flush is dropped with no word in Stria's log. Older.

## 1. N9 and Cargo.toml

Each stored picture with `output_needed` now counts `limits::shown`: its cropped samples, three bytes each when either depth is above 8, one otherwise. That is what `to_frame` makes, and it now makes nothing beside it.

| road | the frame is asked before it is made |
|---|---|
| ordinary bump (`store`, `make_room`) | yes. Its own picture asked `one + 3n` (decoder.rs:516, and again at each slice); from the store on it is counted as waiting |
| `flush`, end of sequence, new IDR, new size mid-stream (`bump_all`) | yes: every one was counted while it waited |
| pictures made for lost references | never go out, so not counted |

- No double count: `bump` pushes the frame on `out` and clears `output_needed` in one step; `out` counts it from then.
- Returned: `next_frame`, `take_frames` and `reset` settle again. `held_bytes` is worked out afresh from what is there each time, so nothing can add up over a film.
- Two hours of 4K, 4:2:0, 10 bits, six stored pictures: a picture is some 47 MB, its frame some 37 MB. All six waiting: some 590 MB, and at most some 220 MB more in the queue. It was some 360 MB. The room is half the free memory, 12 GB at most,
  so 2 GB of free memory is enough. Picture 170,000 costs what picture 10 does.
- 8K: four times that, some 2.4 GB, so nearly 5 GB of free memory where some 3 GB did before. Only a film that keeps all six waiting. A number, not a fault.
- The shared account gives a frame's room back between two calls and draws it again at the next ask: one frame late at most, a decoder.

What the caller does. Stria: refused bytes are `Unsupported` (dsp/video.rs `over`): it flushes (now inside the room), shows the stand-in, and tries the real decoder again at the next keyframe. Facet's HEIC: "too large"; its one picture asks no more than before.

Cargo.toml: the comment that GATE-BUFFERS reads goes from 156 to 155, for `to_frame` lost one uncounted buffer line. No dependency changes.

## 2. N10 and N11

- N10: `heic_dims` comes before the decoder is made; `item_room` saturates in all three places; `still_room`'s product saturates, and its other product is of two 32-bit numbers in 64 bits, then held to the most. `avif_tile` had its check first.
- N11: `take_lost` is now called whether or not there was a first error. `set_budget` clears `lost`: work that ran out belongs to the old budget. Every road that sets it (`finish_picture`) is inside a call that takes it before `set_budget` can come,
  except `flush` and `end_access_unit`, where the caller is told to ask. No refusal that should stop the stream is hidden: a spent meter refuses the next `begin` by itself until a new budget comes, and a stop is asked again at each call.
- h264_core and N9: `Outbox::push` asks for each frame, `flush` too, and drops the one that does not fit. Bounded.

## 3. crypto_core/kat/mod.rs

Test-only. It is taken by `#[path]` in crypto_core/tests/kat.rs and in tools/crypto-check, a tool run by hand. crypto_core's own `src` does not name it. Changed: the fetch asks the gate, and a skip is noted by name. tools/crypto-check has the gate too.

## 4. The fetch gates

- unaos/libs/test_fetch.rs: the same blob as at 5471bbbde. Of the files taken, all are byte-equal but six.
- av1_core tests/common, m1_headers, m5_inter and font_core fvar, hint_oracle: the differences are the readers' newer calls (`with_budget`, one size argument, one more test in fvar). The gate's own lines are the same.
- ae/tests/loopback/mod.rs: the gate only. This weakens the guard, not the gate: N12.
- By curl or git, gated: audio_core, av1_core, vp8_core, vp9_core, h264_core (hevc_core by it), infer_core, http_core (three places), tls_core m3 and m9, crypto_core, font_core, css_core, html_core, js_core, play-check, aether's style_time, wpt_apis, wpt_dom.
- By a socket, gated: tls_core m4 (:234, :237) and m8 (:141), http_core host_e2e, vein_ring3 veintls (:276).
- tls_core m10_revocation.rs:226 connects to whatever its certificate names; the test writes 127.0.0.1 there. No gate needed.
- fetch-vectors.sh of pixel_core and svg_core, run_fontbidi.sh, gen_cldr.py, gen_tz.py: no test calls them.
- **Still without the knob: N12 (aether) and N14 (image builds).** What Chromium itself asks when a test starts it was not read.

## 5. test-count.py

It counts libtest's own result line for each binary, and takes from it the tests with a NOT RUN line or a SKIP word in their shown output. Ignored and filtered tests are not run. A binary that ends without a result, dies after it, or has a NOT RUN line of no known
test gives no count and exit 2. An early `return` is seen only if the test says a word it knows: N13. It errs to the safe side once: pixel_core facetanim_kat.rs:92 prints "0 SKIP" when all ran, and counts as not run.
It is not wired in: its text names `./arroyo host-tests`, which this tree's arroyo does not have.

## 6. Whole branch 2dd21cac8..8f1fd0a29 (100 files)

- player.rs, keymap.rs, una-abi, xhci/mod.rs, quartzite, bandy, video/text.rs: none touched. Nothing under unaos/crates. kernelwall.registry and its seed: the same.
- budget_core/src against ee738cd63: no difference.
- `unsafe` added: the two link-section attributes of test_fetch.rs, test code. None in shipped code.

## 7. Trial merges

- exec-join 9614c7b20: 0 conflicted files. It already holds f3fdfdb41.
- origin/exec-rmbp-unite 54bb45f79 (the trunk's joined tree): **86 conflicted files**: 3 docs, 30 tests, 53 shipped source (Cargo.lock among them). 85 of the 86 conflict between exec-join and the trunk without this delta; the one it adds is ae/tests/loopback/mod.rs.
  This branch itself touched 20 of them since 2dd21cac8.

What the join will cost:
1. hevc_core is the hard one: two budgets for the same decoder (8 hunks in decoder.rs, 3 in dpb.rs, 1 each in ctu.rs and picture.rs), with image.rs (11) and video/hevc.rs (3) after it. Take one tree whole, not hunk by hunk.
2. pdf_core, demux_core, pixel_core, av1_core and thumb_core conflict because of exec-join's older work, not this delta; that is most of the hours, and one kernel file (fs/trash.rs, one hunk) is among them.
3. Tests and docs are cheap: the trunk already holds 5471bbbde, so take its loopback/mod.rs and Aether tests whole, and keep both sides' new tests in the sizes_* files.

## Not read

- The bodies of most tests, and Aether's 40,000 lines of engine tests beyond the lines named; N12's list is from 5b320418d's own evidence, matched to this tree by its addresses.
- hv/ beyond decoder.rs, dpb.rs, limits.rs, to_frame and the head of sao; h264_core beyond decoder.rs and dpb.rs.
- The oracle scripts (node, python) beside the tests; docs/ beyond the rows named.
- Whether anything builds or passes, here or in a merged tree. The conflicts were counted and not resolved.
