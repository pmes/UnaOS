# Every network contact at test, build or gate time (SR1473; read at 536a8a797 + this commit)

Searched the whole tree (`git grep`) for `"curl"`, `"wget"`, `Command::new("curl"|"wget")`, `ureq::`, `reqwest::`,
`TcpStream::connect`, `curl -`, `wget `, `urllib.request`, `requests.get/post`, `urlopen(`, `fetch('http…')`,
`git clone` and `Invoke-WebRequest` in `.rs` / `.sh` / `.py` / `.js` / `.cjs` / `.mjs` files, plus every `build.rs`.
Not listed: product code that is a network client by design (the kernel shell's `curl`, comscan `tcp.rs`, midden_core,
vein_ring3 `tls.rs`, http_core `host.rs`, gneiss_pal `api/http.rs`, vaire `repo.rs`'s mirror clone) and docs.

## Fixed here (VIDEO-VECTORS-IN-TREE, SR1473): the same trivial shape as SR1434

| file:line (before) | what | now |
|---|---|---|
| libs/gneiss_pal/src/dsp/video.rs:429 | `curl` of WPT `test-av-384k-44100Hz-1ch-320x240-30fps-10kfr.webm` (76,501 B, BSD-3-Clause) for `vp8_webm_decodes_to_chromiums_frames`; offline: `SKIP` (a pass), or a panic under `UNAOS_VECTORS_OFFLINE=1` | reads demux_core's in-tree copy, sha256 checked; absent = FAIL |
| unaos/libs/media/demux_core/tests/common.rs:105 | `curl` of five WPT files (av1.mp4 4,019 B; vp9.mp4 6,159 B; the webm above; test-1s.webm 23,171 B; test-v-128k-320x240-24fps-8kfr.mp4 38,738 B) for `tests/samples.rs` (`oracle_public_samples_and_remuxes`, `fragmented_avc_structure`); offline: `SKIP` and return | `common::load` from `tests/data/wpt/` (NOTICE, sha256 kept); absent = FAIL |

The tree holds ONE copy, demux_core's `tests/data/wpt/` (156 KB), which both crates read. Go-red: with the webm hidden,
both tests FAIL naming the file (before: SKIP, which passes).

## Left: test-time fetchers of another shape (many or large files, or live hosts by design)

Each contacts a non-loopback host when its cache is empty, and runs under `cargo test`.

| file:line | what it fetches | offline behaviour | owed |
|---|---|---|---|
| tools/play-check/tests/audio_oracle.rs:55 | 17 Chromium `media/test/data` and WPT media files (bear*, sfx*, opus*), list `tests/data/audio-vectors.txt` | `SKIP <name>` per file | AUDIO-VECTORS-IN-TREE |
| unaos/libs/media/audio_core/tests/common/mod.rs:46 | audio_core's `tests/vectors.txt` corpus (Chromium, Xiph, conformance; `AUDIO_CORE_BIG` adds large ones) | `SKIP (offline?)` | AUDIO-VECTORS-IN-TREE (the opt-in `AUDIO_CORE_FETCH=1` is on another line, not in this tree) |
| unaos/libs/media/av1_core/tests/common/mod.rs:92 | AV1 conformance streams (vectors list) | `SKIP` | VIDEO-VECTORS-IN-TREE (conformance) |
| unaos/libs/media/h264_core/tests/common/mod.rs:56 | H.264 conformance streams | `SKIP` | same |
| unaos/libs/media/vp8_core/tests/common/mod.rs:38 | VP8 test vectors | `SKIP` | same |
| unaos/libs/media/vp9_core/tests/common/mod.rs:38 | VP9 test vectors | `SKIP` | same |
| unaos/libs/ml/infer_core/tests/common/mod.rs:50 | a model tarball (`--max-time 300`) | `SKIP` | large: an opt-in, not the tree |
| unaos/libs/net/http_core/tests/common/mod.rs:48 | http_core test corpora | `SKIP` | corpora |
| unaos/libs/net/http_core/tests/cookies_http_state.rs:29 | the http-state cookie corpus (parallel curl, `-K` list) | `SKIP` | corpora |
| unaos/libs/net/http_core/tests/h2_kats.rs:27 | hpack-test-case corpus (parallel curl) | `SKIP` | corpora |
| unaos/libs/web/html_core/tests/common/mod.rs:48 | html5lib / WPT tests | `SKIP` | corpora |
| unaos/libs/web/css_core/tests/common/mod.rs:46 | CSS test corpus | `CSS_OFFLINE` skips | corpora |
| unaos/libs/text/font_core/tests/common/mod.rs:132 | Unicode UCD files (unicodetools raw) | `SKIP`; `FONTBIDI_UCD_DIR` overrides | corpora |
| handlers/aether/tests/style_time.rs:43 | aether's listed vectors | `AETHER_OFFLINE` or curl failure is an `Err` the test handles | corpora |
| unaos/libs/sys/crypto_core/kat/mod.rs:135 | KAT files | `CRYPTO_OFFLINE` skips | corpora |
| unaos/libs/sys/tls_core/tests/m3_x509.rs:230 | `sh -c "curl … raw.githubusercontent.com/… \| python3"`: a certificate corpus | fails soft | live / corpora |
| unaos/libs/sys/tls_core/tests/m9_ct.rs:59 | CT log endpoints (`curl -g`) | `offline()` returns None | live by design |
| unaos/libs/sys/tls_core/tests/m10_revocation.rs:226 | OCSP / CRL issuer URLs over raw `TcpStream` | `None` on failure | live by design |
| unaos/libs/sys/tls_core/tests/m4_oracle.rs:232, :235 | live TLS to public hosts (port 443, or via `HTTPS_PROXY`) | `Err` | live by design |
| unaos/libs/sys/tls_core/tests/m8_negative.rs:138 | live negative TLS through `HTTPS_PROXY` | `SKIPPED: no HTTPS_PROXY / proxy unreachable` | live by design |
| unaos/libs/sys/vein_ring3/tests/veintls.rs:270 | live DNS + TLS (`connect_timeout` 8 s) | `SKIPPED: no DNS` | live by design |

## Build, image and gate time (not `cargo test`)

| file:line | what | when |
|---|---|---|
| unaos/builder/src/main.rs:317 | `curl` of the test-f sample files (`builder/testf.list`, pinned sha256) into the builder cache | image builds (`arroyo esp-*`); a failed fetch is listed as skipped |
| tools/deps-audit/run.py:194 | `urllib` GET of index.crates.io for each dependency (cache TTL; `--offline` reads the cache only) | the `deps` gate in `./arroyo gates`: the gate contacts crates.io unless the cache is fresh |
| check_crates.py:10 | `urllib` of crates.io | by hand |
| unaos/libs/media/pixel_core/fetch-vectors.sh:13, unaos/libs/media/svg_core/fetch-vectors.sh:19 | vector corpora | by hand |
| unaos/libs/text/font_core/oracle/run_fontbidi.sh:13 | UCD files | by hand (oracle) |
| unaos/libs/sys/tls_core/tests/oracle/build_openssl35.sh:10 | `git clone` of openssl | by hand (oracle) |
| unaos/libs/media/audio_core/oracle/gen-opus.sh:6, handlers/aether/src/api/encoding/gen_index.py:6 | comments describing a manual fetch | never (documentation) |

No `build.rs` in the tree fetches anything; `libs/quartzite/build.rs` matched only a licence URL.

## Loopback only (allowed)

- tools/aethervideo-check/tests/oracle.rs:61
- tls_core tests/m4_oracle.rs:108, :207 and tests/support/mod.rs:110, :237
- vein_ring3 tests/veintls.rs:86
- aether `engine_tests.rs` / `tests/net.rs` / `tests/js2026.rs` `fetch('http://127.0.0.1…')`
