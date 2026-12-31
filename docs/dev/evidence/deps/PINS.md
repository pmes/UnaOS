# PINS: outside things the tree pins that are not crates

Written by `tools/deps-audit/run.py --outside-md` from `tools/deps-audit/outside.toml`; change that file, not this one.
Upstreams asked 2026-12-30 or later. Line numbers are as at the writing. Crates are in `docs/dev/DEPS.md`.

| name | pinned | where | source, and address read | how the bytes are pinned | latest stable | state |
|---|---|---|---|---|---|---|
| Rust toolchain | nightly-2026-12-30 | `rust-toolchain.toml:5` | https://static.rust-lang.org/dist/channel-rust-nightly.toml | one date with the two rows below | 2026-12-30 | current |
| rustc and musl std staged for the self-build | 2026-12-30 | `unaos/arroyo:4336` | https://static.rust-lang.org/dist/channel-rust-nightly.toml | two tarballs by SHA-256; moves with the toolchain | 2026-12-30 | current |
| LLVM (LLD.LNX) | 23.1.8 | `unaos/arroyo:4177` | https://github.com/llvm/llvm-project.git | source tarball by SHA-256; follows the compiler | 23.1.8 | current |
| musl | 1.2.6 | `unaos/arroyo:3992` | https://git.musl-libc.org/git/musl | commit id; fetched from github.com/kraj/musl | 1.2.6 | current |
| busybox | 1.38.0 | `unaos/arroyo:3987` | https://busybox.net/ | tag by commit id; busybox.net calls 1.38.0 unstable. The tree was on a snapshot of 2024-07 before | 1.36.1 | held since 2026-12-30: ahead of the newest stable (1.36.1); returns to stable at the first stable release at or above it (the seat) |
| tinycc | 0.9.28rc | `unaos/arroyo:3985` | https://repo.or.cz/tinycc.git | commit id of 2026-10-03 | 0.9.27 | held since 2026-12-30: ahead of the newest stable (0.9.27, of 2017); returns to stable at the first stable release at or above it (the seat) |
| Noto Sans Arabic | 2.013 | `unaos/arroyo:10268` | https://github.com/notofonts/arabic.git | release zip and face by SHA-256 | 2.013 | current |
| Noto Sans Hebrew | 3.001 | `unaos/arroyo:10269` | https://github.com/notofonts/hebrew.git | release zip and face by SHA-256 | 3.001 | current |
| Noto Sans Devanagari | 2.007 | `unaos/arroyo:10270` | https://github.com/notofonts/devanagari.git | release zip and face by SHA-256 | 2.007 | current |
| Noto Sans Thai | 2.002 | `unaos/arroyo:10271` | https://github.com/notofonts/thai.git | release zip and face by SHA-256 | 2.002 | current |
| Noto Sans CJK | 2.004 | `unaos/arroyo:10380` | https://github.com/notofonts/noto-cjk.git | Ubuntu .deb by SHA-512, face by SHA-256 | 2.004 | current |
| Inter | 4.1 | `unaos/firmware/fonts.pins:12` | https://github.com/rsms/inter.git | in fonts/, SHA-256 | 4.1 | current |
| JetBrains Mono | 2.304 | `unaos/firmware/fonts.pins:15` | https://github.com/JetBrains/JetBrainsMono.git | in fonts/, SHA-256 | 2.304 | current |
| Noto Sans | 2.015 | `unaos/firmware/fonts.pins:18` | https://github.com/notofonts/latin-greek-cyrillic.git | in fonts/, SHA-256 | 2.015 | current |
| Raspberry Pi boot firmware | 1.20260521 | `unaos/arroyo:12040` | https://github.com/raspberrypi/firmware.git | tag and SHA-256 of the four files; arroyo says the tag matches the bench bootloader | 1.20260915 | held since 2026-12-30: it must match the bootloader of the bench board, and a new one needs a boot on that board (the owner, after a boot on the Pi) |
| MediaTek MT7925 Wi-Fi firmware, patch | 20261126112940 | `unaos/firmware/mt7925.pins:11` | https://gitlab.com/kernel-firmware/linux-firmware/-/raw/main/WHENCE | SHA-256; the operator fetches the files, no bytes in the tree | 20261126112940 | current |
| MediaTek MT7925 Wi-Fi firmware, RAM code | 20261126113102 | `unaos/firmware/mt7925.pins:12` | https://gitlab.com/kernel-firmware/linux-firmware/-/raw/main/WHENCE | SHA-256; the operator fetches the files, no bytes in the tree | 20261126113102 | current |
| Broadcom b43 firmware | 5.100.138 | `unaos/firmware/b43.pins:9` | https://raw.githubusercontent.com/mbuesch/b43-tools/master/fwcutter/fwcutter_list.h | SHA-256 of files the operator keeps; the newest package is the newest one b43-fwcutter can cut | 6.30.163.46 | held since 2026-12-30: cut from a driver package the owner keeps; another cut needs that package and a boot on the MacBook Pro (the owner) |
| NVIDIA driver package (Kepler firmware) | 325.15 | `unaos/scripts/kepler-bunker.sh:19` | https://download.nvidia.com/XFree86/Linux-x86_64/ | fetched by the operator; 470 is the last branch that drives a Kepler card, so its newest is the newest for us | 470.256.02 | held since 2026-12-30: extract_firmware.py knows the archive order of this package only; another needs a boot on the MacBook Pro (the owner, after a boot on the MacBook Pro) |
| Unicode data (edit_core) | 18.0.0 | `unaos/libs/text/edit_core/tools/gen_tables.py:2` | https://www.unicode.org/Public/UCD/latest/ReadMe.txt | generated tables, inputs by SHA-256 | 18.0.0 | current |
| Unicode data (font_core) | 18.0.0 | `unaos/libs/text/font_core/oracle/gen_ucd.py:1` | https://www.unicode.org/Public/UCD/latest/ReadMe.txt | generated tables, inputs by SHA-256 | 18.0.0 | current |
| Unicode IDNA table (html_core) | 18.0.0 | `unaos/libs/web/html_core/tools/gen_idna.py:21` | https://www.unicode.org/Public/UCD/latest/ReadMe.txt | generated table | 18.0.0 | current |
| CLDR (js_core) | 49.1.0 | `unaos/libs/web/js_core/tools/gen_cldr.py:55` | https://github.com/unicode-org/cldr-json.git | generated tables | 49.1.0 | current |
| FreeType (font_core hinter, ported) | 2.15.0 | `unaos/libs/text/font_core/src/hint/mod.rs:4` | https://github.com/freetype/freetype.git | the source the hinter is a port of; its tables are generated from the release's archive, by SHA-256 | 2.15.0 | current |
| Mozilla root certificates (certifi) | 2026.11.20 | `system/trust/SOURCE:1` | https://pypi.org/pypi/certifi/json | SHA-256; tools/trust-bundle --repin | 2026.11.20 | current |
| Certificate Transparency log list | 2026-12-30 88a6de0c76f5 | `system/trust/SOURCE:5` | https://github.com/chromium/chromium | SHA-256; tools/trust-bundle --repin | commit 2026-12-30 88a6de0c76f5 | current |
| all-MiniLM-L6-v2 model | SHA-256 | `tools/una-models:26` | https://chroma-onnx-models.s3.amazonaws.com/all-MiniLM-L6-v2/onnx.tar.gz | SHA-256 | same; 1 of 1 are over 4 MB and were only asked for | current |
| all-MiniLM-L6-v2 F16 weights (test) | 0.1.1 | `unaos/libs/ml/infer_core/vectors.txt:7` | https://registry.npmjs.org/@lat.md%2fembed-minilm-fp16 | SHA-256 | 0.1.1 | current |
| Bootstrap stylesheet (aether test) | 5.3.9 | `handlers/aether/tests/vectors.txt:11` | https://github.com/twbs/bootstrap.git | SHA-256 | 5.3.9 | current |
| Readability page (aether test) | 0.6.0 | `handlers/aether/tests/vectors.txt:7` | https://github.com/mozilla/readability.git | SHA-256 | 0.6.0 | current |
| pyca/cryptography vectors | 51.0.1 | `unaos/libs/sys/crypto_core/kat/vectors.txt:10` | https://github.com/pyca/cryptography.git | commit id and SHA-256 | 51.0.1 | current |
| NIST ACVP vectors | 1.1.0.44 | `unaos/libs/sys/crypto_core/kat/vectors.txt:91` | https://github.com/usnistgov/ACVP-Server.git | commit id of the tag and SHA-256 | 1.1.0.44 | current |
| rust-cssparser vectors | 0.38.0 | `unaos/libs/web/css_core/tests/vectors.txt:3` | https://github.com/servo/rust-cssparser.git | commit id and SHA-256 | 0.38.0 | current |
| resvg vectors | 0.51.0 | `unaos/libs/media/svg_core/tests/vectors.txt:1` | https://github.com/linebender/resvg.git | commit id and SHA-256 | 0.51.0 | current |
| wycheproof vectors | 2026-11-09 d5f724a21e44 | `unaos/libs/sys/crypto_core/kat/vectors.txt:49` | https://github.com/C2SP/wycheproof | commit id and SHA-256 | commit 2026-11-09 d5f724a21e44 | current |
| html5lib-tests | 2026-11-05 c5495c539ca8 | `unaos/libs/web/html_core/vectors.txt:12` | https://github.com/html5lib/html5lib-tests | commit id and SHA-256 | commit 2026-11-05 c5495c539ca8 | current |
| test262 | 2026-12-20 3bdf15a6e251 | `unaos/libs/web/js_core/tests/test262.rs:19` | https://github.com/tc39/test262 | commit id | commit 2026-12-20 3bdf15a6e251 | current |
| web-platform-tests | 2026-12-30 70b4854e7f37 | `handlers/aether/tests/wpt_dom.rs:65` | https://github.com/web-platform-tests/wpt | commit id | commit 2026-12-30 70b4854e7f37 | current |
| argon2 reference vectors | 2021-06-25 f57e61e19229 | `unaos/libs/sys/crypto_core/kat/vectors.txt:27` | https://github.com/P-H-C/phc-winner-argon2 | commit and SHA-256. The newest commit, not the release: it is 27 commits past 20190702, the newest release, and a pin is never moved down | commit 2021-06-25 f57e61e19229 | current |
| av1_core test files | SHA-256 list | `unaos/libs/media/av1_core/tests/vectors.txt:6` | the address on each line | SHA-256 for each file | same | current |
| vp8_core test files | SHA-256 list | `unaos/libs/media/vp8_core/tests/vectors.txt:4` | the address on each line | SHA-256 for each file | same | current |
| vp9_core test files | SHA-256 list | `unaos/libs/media/vp9_core/tests/vectors.txt:6` | the address on each line | SHA-256 for each file | same | current |
| h264_core test files | SHA-256 list | `unaos/libs/media/h264_core/tests/vectors.txt:10` | the address on each line | SHA-256 for each file | same; 27 of 42 are over 4 MB and were only asked for | current |
| hevc_core test files | SHA-256 list | `unaos/libs/media/hevc_core/tests/vectors.txt:15` | the address on each line | SHA-256 for each file | same; 5 of 83 are over 4 MB and were only asked for | current |
| audio_core test files | SHA-256 list | `unaos/libs/media/audio_core/tests/vectors.txt:5` | the address on each line | SHA-256 for each file | same; 10 of 146 are over 4 MB and were only asked for | current |
| pixel_core test files | SHA-256 list | `unaos/libs/media/pixel_core/tests/vectors.txt:3` | the address on each line | SHA-256 for each file | same | current |
| test-f sample files (image) | SHA-256 list | `unaos/builder/testf.list:29` | the address on each line | SHA-256 for each file | same | current |
| play-check audio files | SHA-256 list | `tools/play-check/tests/data/audio-vectors.txt:10` | the address on each line | SHA-256 for each file | same | current |
| audio track files (in the tree) | SHA-256 list | `libs/gneiss_pal/tests/data/audiotrack-vectors.txt:5` | the address on each line | SHA-256 for each file | same | current |
| demux_core files (in the tree) | SHA-256 list | `unaos/libs/media/demux_core/tests/data/vectors.txt:4` | the address on each line | SHA-256 for each file | same | current |
| infer_core model and UCD 8 and 9 (test) | SHA-256 list | `unaos/libs/ml/infer_core/vectors.txt:8` | the address on each line | SHA-256; the model was made with those two UCD versions | same; 1 of 4 are over 4 MB and were only asked for | current |
| HTML entity list | SHA-256 list | `unaos/libs/web/html_core/vectors.txt:11` | the address on each line | SHA-256 for each file | same | current |
| font_core Noto and Indic cluster files (test) | SHA-256 list | `unaos/libs/text/font_core/oracle/vectors.txt:35` | the address on each line | SHA-256 for each file | same | current |
| merkle proof vectors | 2026-07-27 5362033c6992 | `unaos/libs/sys/tls_core/vectors.txt:44` | https://github.com/transparency-dev/merkle | commit id and SHA-256 | commit 2026-07-27 5362033c6992 | current |
| web-platform-tests URL files | 2026-12-09 db49fbe837e0 | `unaos/libs/net/http_core/vectors.txt:5` | https://github.com/web-platform-tests/wpt | commit id and SHA-256 | commit 2026-12-09 db49fbe837e0 | current |
| http-state vectors | 2017-08-09 155e45c6168e | `unaos/libs/net/http_core/vectors.txt:12` | https://github.com/abarth/http-state | commit id and SHA-256 | commit 2017-08-09 155e45c6168e | current |
| hpack-test-case vectors | 2019-05-31 8a1406e7d14b | `unaos/libs/net/http_core/vectors.txt:20` | https://github.com/http2jp/hpack-test-case | commit id and SHA-256 | commit 2019-05-31 8a1406e7d14b | current |
| Unicode data (js_core) | 18.0.0 | `unaos/libs/web/js_core/tools/ucd.txt:1` | https://www.unicode.org/Public/UCD/latest/ReadMe.txt | generated tables, inputs by SHA-256 | 18.0.0 | current |
| IANA time zones (js_core) | 2026f | `unaos/libs/web/js_core/tools/gen_tz.py:25` | https://github.com/eggert/tz.git | generated table, by tag | 2026f | current |
| Public Suffix List (psl_core) | 2026-12-23 | `unaos/libs/net/psl_core/src/table.rs:3` | https://publicsuffix.org/list/public_suffix_list.dat | generated table, input by SHA-256 | 2026-12-23 | current |
| WHATWG encoding indexes (aether) | 2024-10-04 2c3853e461af | `handlers/aether/src/api/encoding/gen_index.py:5` | https://github.com/whatwg/encoding | generated table, input by commit id and SHA-256 | commit 2024-10-04 2c3853e461af | current |
| AV1 specification tables (av1_core) | 2023-06-12 5e04f3f75e73 | `unaos/libs/media/av1_core/src/tables.rs:4` | https://github.com/AOMediaCodec/av1-spec | commit id; generated table. The newest commit, not the release: it is 62 commits past v1.0.0-errata1, the newest release, and a pin is never moved down | commit 2023-06-12 5e04f3f75e73 | current |
| OpenSSL (tls_core test oracle) | 4.1.1 | `unaos/libs/sys/tls_core/tests/oracle/build_openssl35.sh:7` | https://github.com/openssl/openssl.git | tag | 4.1.1 | current |
| RFC 8448 traces (Botan) | 3.14.1 | `unaos/libs/sys/tls_core/vectors.txt:7` | https://github.com/randombit/botan.git | SHA-256 | 3.14.1 | current |
| RFC 8448 secrets (s2n-tls) | 1.7.17 | `unaos/libs/sys/tls_core/vectors.txt:12` | https://github.com/aws/s2n-tls.git | SHA-256 | 1.7.17 | current |
| RFC 8448 keys (Mbed TLS) | 4.3.0 | `unaos/libs/sys/tls_core/vectors.txt:16` | https://github.com/Mbed-TLS/mbedtls.git | SHA-256 | 4.3.0 | current |
| wycheproof vectors (tls_core) | 2026-11-09 d5f724a21e44 | `unaos/libs/sys/tls_core/vectors.txt:23` | https://github.com/C2SP/wycheproof | commit id and SHA-256 | commit 2026-11-09 d5f724a21e44 | current |
| libopus (audio_core answers) | 1.6.1 | `unaos/libs/media/audio_core/oracle/gen-opus.sh:6` | https://github.com/xiph/opus.git | tag; its decodes are in the tree as MD5 | 1.6.1 | current |
| faad2 (audio_core answers) | 2.11.4 | `unaos/libs/media/audio_core/oracle/gen-aac.sh:3` | https://github.com/knik0/faad2.git | tag; its decodes are in the tree | 2.11.4 | current |
| FFmpeg (audio_core HE-AAC answers) | 9.1 | `unaos/libs/media/audio_core/oracle/gen-aac.sh:39` | https://github.com/FFmpeg/FFmpeg.git | release; its decodes are in the tree | 9.1 | current |
| HarfBuzz, by uharfbuzz (font_core answers) | 0.57.0 | `unaos/libs/text/font_core/oracle/vectors.txt:36` | https://pypi.org/pypi/uharfbuzz/json | release; its answers are in the tree | 0.57.0 | current |
| fontTools (font_core answers) | 4.69.1 | `unaos/libs/text/font_core/oracle/vectors.txt:6` | https://pypi.org/pypi/fonttools/json | release; its answers are in the tree | 4.69.1 | current |
| freetype-py (font_core answers) | 2.5.1 | `unaos/libs/text/font_core/oracle/vectors.txt:44` | https://pypi.org/pypi/freetype-py/json | release; the Python binding only: its own FreeType is replaced by the one in the FreeType row | 2.5.1 | current |
| fluster suites (hevc_core) | 0.8.0 | `unaos/libs/media/hevc_core/tests/vectors.txt:9` | https://github.com/fluendo/fluster.git | tag; addresses and frame MD5s copied from its lists | 0.8.0 | current |
| libsbc (sbc_core, ported) | 2022-09-13 6e505650145c | `unaos/libs/media/sbc_core/src/sbc.rs:8` | https://github.com/google/libsbc | commit id | commit 2022-09-13 6e505650145c | current |
| BLAKE2 vectors | 2023-02-12 ed1974ea8343 | `unaos/libs/sys/crypto_core/kat/vectors.txt:63` | https://github.com/BLAKE2/BLAKE2 | commit and SHA-256. The newest commit, not the release: it is past 20190724, the newest release, and a pin is never moved down | commit 2023-02-12 ed1974ea8343 | current |
| libvpx tables (vp8_core) | 1.17.0 | `unaos/libs/media/vp8_core/tools/gen_tables.py:15` | https://github.com/webmproject/libvpx.git | tag; generated table | 1.17.0 | current |
| libvpx tables (vp9_core) | 1.17.0 | `unaos/libs/media/vp9_core/tools/gen_tables.py:13` | https://github.com/webmproject/libvpx.git | tag; generated table | 1.17.0 | current |
| Certificate Transparency log list (m9_ct test) | 2026-12-30 88a6de0c76f5 | `unaos/libs/sys/tls_core/tests/m9_ct.rs:30` | https://github.com/chromium/chromium | commit id and SHA-256; goes with the certificates captured that day | commit 2026-12-30 88a6de0c76f5 | current |
| web-platform-tests, HTML tree tests | 2026-11-16 8746bafe086e | `unaos/libs/web/html_core/vectors.txt:26` | https://github.com/web-platform-tests/wpt | commit id and SHA-256 | commit 2026-11-16 8746bafe086e | current |
| web-platform-tests, selector tests (css_core) | 2026-12-29 b293ac2c420c | `unaos/libs/web/css_core/tools/wpt-fixtures.mjs:19` | https://github.com/web-platform-tests/wpt | commit id and SHA-256; fixtures in the tree | commit 2026-12-29 b293ac2c420c | current |
| Chromium (font_core answers) | 159.0.8154.112 | `unaos/libs/text/font_core/oracle/vectors.txt:7` | https://googlechromelabs.github.io/chrome-for-testing/last-known-good-versions.json | widths, line starts and rasters by the oracle/ scripts, frozen in the tree | 159.0.8154.112 | current |
| Chromium (css_core and aether style answers) | 159.0.8154.112 | `unaos/libs/web/css_core/tests/oracle/01-blog-article.json:1` | https://googlechromelabs.github.io/chrome-for-testing/last-known-good-versions.json | 27 pages by tools/oracle.mjs; the version is written in each | 159.0.8154.112 | current |
| Chromium (html_core answers) | 159.0.8154.112 | `unaos/libs/web/html_core/tests/data/eyes/SOURCE.txt:7` | https://googlechromelabs.github.io/chrome-for-testing/last-known-good-versions.json | 22 pages by tests/oracle/outer_html.cjs, and html5lib's documents live | 159.0.8154.112 | current |
| Chromium (pixel_core animation answers) | 159.0.8154.112 | `unaos/libs/media/pixel_core/tests/anim_kat.rs:19` | https://googlechromelabs.github.io/chrome-for-testing/last-known-good-versions.json | 14 animations by oracle/chromium-anim-raw.cjs, every frame the same as ours | 159.0.8154.112 | current |
| OpenJPEG (pdf_core JPEG 2000 answers) | 2.5.4 | `unaos/libs/web/pdf_core/tests/jpx.rs:6` | https://github.com/uclouvain/openjpeg.git | answers written by oracle/gen_images.py | 2.5.4 | current |
| ImageMagick (writes the pdf_core image answers) | 7.1.2-39 | `unaos/libs/web/pdf_core/tests/fax.rs:7` | https://github.com/ImageMagick/ImageMagick.git | answers written by oracle/gen_images.py | 7.1.2.39 | current |
| libtiff (pdf_core fax answers) | 4.7.2 | `unaos/libs/web/pdf_core/tests/fax.rs:6` | https://gitlab.com/libtiff/libtiff.git | answers written by oracle/gen_images.py | 4.7.2 | current |
| FFmpeg (audio_core AAC tables) | 9.1 | `unaos/libs/media/audio_core/src/aac/tables.rs:4` | https://github.com/FFmpeg/FFmpeg.git | tables, compared by oracle/check-ffmpeg-tables.py | 9.1 | current |
| dcraw (raw_core camera matrices) | 9.28 | `unaos/libs/media/raw_core/src/matrix.rs:20` | https://dechifro.org/dcraw/dcraw.c | table | 9.28 | current |
| Mesa (Raspberry Pi 4 shader words) | 26.3.3 | `scripts/pi-v3d9-qpu-gen.c:1` | https://gitlab.freedesktop.org/mesa/mesa.git | words by scripts/pi-v3d*-qpu-gen.c, the same as the recorded ones | 26.3.3 | current |
| Chromium (aether: scripts, forms, innerText, text widths) | 159.0.8154.112 | `handlers/aether/tests/script_oracle.rs:10` | https://googlechromelabs.github.io/chrome-for-testing/last-known-good-versions.json | 20 pages, 7 forms, the innerText pages and 200 widths, asked again | 159.0.8154.112 | current |
| Chromium (aether engine tests) | 158.0.8127.36 | `handlers/aether/src/engine_tests.rs:30972` | https://googlechromelabs.github.io/chrome-for-testing/last-known-good-versions.json | 1,135 answers typed beside the tests; no program asks for them again (QUEUE AETHERCHROMIUM159) | 159.0.8154.112 | **behind**: pinned 158.0.8127.36, latest stable 159.0.8154.112 |
