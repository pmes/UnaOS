# PINS: outside things the tree pins that are not crates

Written by `tools/deps-audit/run.py --outside-md` from `tools/deps-audit/outside.toml`; change that file, not this one.
Upstreams asked 2026-12-30. Line numbers are as at the writing. Crates are in `docs/dev/DEPS.md`.

| name | pinned | where | source, and address read | how the bytes are pinned | latest stable | state |
|---|---|---|---|---|---|---|
| Rust toolchain | nightly-2026-12-30 | `rust-toolchain.toml:5` | https://static.rust-lang.org/dist/channel-rust-nightly.toml | one date with the two rows below | 2026-12-30 | current |
| rustc and musl std staged for the self-build | 2026-12-30 | `unaos/arroyo:4336` | https://static.rust-lang.org/dist/channel-rust-nightly.toml | two tarballs by SHA-256; moves with the toolchain | 2026-12-30 | current |
| LLVM (LLD.LNX) | 23.1.8 | `unaos/arroyo:4177` | https://github.com/llvm/llvm-project.git | source tarball by SHA-256; follows the compiler | 23.1.8 | current |
| musl | 1.2.6 | `unaos/arroyo:3992` | https://git.musl-libc.org/git/musl | commit id; fetched from github.com/kraj/musl | 1.2.6 | current |
| busybox | 1.38.0 | `unaos/arroyo:3987` | https://busybox.net/ | tag by commit id. busybox.net calls 1.38.0 and 1.37.0 unstable and 1.36.1 (2023-05) its newest stable; the tree was already past that one, so going there would be a downgrade | 1.36.1 | current: ahead of the last release |
| tinycc | 0.9.28rc | `unaos/arroyo:3985` | https://repo.or.cz/tinycc.git | commit id of 2026-10-03; the last release is of 2017, going to it would be a downgrade | 0.9.27 | current: ahead of the last release |
| Noto Sans Arabic | 2.013 | `unaos/arroyo:10268` | https://github.com/notofonts/arabic.git | release zip and face by SHA-256 | 2.013 | current |
| Noto Sans Hebrew | 3.001 | `unaos/arroyo:10269` | https://github.com/notofonts/hebrew.git | release zip and face by SHA-256 | 3.001 | current |
| Noto Sans Devanagari | 2.007 | `unaos/arroyo:10270` | https://github.com/notofonts/devanagari.git | release zip and face by SHA-256 | 2.007 | current |
| Noto Sans Thai | 2.002 | `unaos/arroyo:10271` | https://github.com/notofonts/thai.git | release zip and face by SHA-256 | 2.002 | current |
| Noto Sans CJK | 2.004 | `unaos/arroyo:10380` | https://github.com/notofonts/noto-cjk.git | Ubuntu .deb by SHA-512, face by SHA-256 | 2.004 | current |
| Inter | 4.1 | `unaos/firmware/fonts.pins:12` | https://github.com/rsms/inter.git | in fonts/, SHA-256 | 4.1 | current |
| JetBrains Mono | 2.304 | `unaos/firmware/fonts.pins:15` | https://github.com/JetBrains/JetBrainsMono.git | in fonts/, SHA-256 | 2.304 | current |
| Noto Sans | 2.015 | `unaos/firmware/fonts.pins:18` | https://github.com/notofonts/latin-greek-cyrillic.git | in fonts/, SHA-256 | 2.015 | current |
| Raspberry Pi boot firmware | 1.20260521 | `unaos/arroyo:12040` | https://github.com/raspberrypi/firmware.git | tag, no digest; arroyo says the tag matches the bench bootloader | 1.20260915 | held since 2026-12-30: it must match the bootloader of the bench board, and a new one needs a boot on that board (the owner, after a boot on the Pi) |
| MediaTek MT7925 Wi-Fi firmware | 20261016232915 | `unaos/firmware/mt7925.pins:11` | https://gitlab.com/kernel-firmware/linux-firmware/-/raw/main/WHENCE | SHA-256 of files the operator keeps; no bytes in the tree | 20261126112940 | held since 2026-12-30: the files are the owner's and are not in the tree; the pin follows them (the owner, when the new files are there) |
| Broadcom b43 firmware | 5.100.138 | `unaos/firmware/b43.pins:9` | broadcom-wl driver package | SHA-256 of files the operator keeps |  | held since 2026-12-30: cut from a driver package the owner keeps (the owner) |
| NVIDIA driver package (Kepler firmware) | 325.15 | `unaos/scripts/kepler-bunker.sh:19` | http://us.download.nvidia.com/XFree86/Linux-x86_64/325.15/ | fetched by the operator |  | held since 2026-12-30: extract_firmware.py knows the archive order of this package only; another needs a boot on the MacBook Pro (the owner, after a boot on the MacBook Pro) |
| Unicode data (edit_core) | 18.0.0 | `unaos/libs/text/edit_core/tools/gen_tables.py:2` | https://www.unicode.org/Public/UCD/latest/ReadMe.txt | generated tables, inputs by SHA-256 | 18.0.0 | current |
| Unicode data (font_core) | 18.0.0 | `unaos/libs/text/font_core/oracle/gen_ucd.py:1` | https://www.unicode.org/Public/UCD/latest/ReadMe.txt | generated tables, inputs by SHA-256 | 18.0.0 | current |
| Unicode IDNA table (html_core) | 18.0.0 | `unaos/libs/web/html_core/tools/gen_idna.py:21` | https://www.unicode.org/Public/UCD/latest/ReadMe.txt | generated table | 18.0.0 | current |
| CLDR (js_core) | 49.1.0 | `unaos/libs/web/js_core/tools/gen_cldr.py:55` | https://github.com/unicode-org/cldr-json.git | generated tables | 49.1.0 | current |
| FreeType source (font_core hint tables) | 0.24.0 | `unaos/libs/text/font_core/oracle/vectors.txt:42` | https://index.crates.io/fr/ee/freetype-sys | freetype-sys crate by SHA-256 | 0.24.0 | current |
| Mozilla root certificates (certifi) | 2026.11.20 | `system/trust/SOURCE:1` | https://pypi.org/pypi/certifi/json | SHA-256; tools/trust-bundle --repin | 2026.11.20 | current |
| Certificate Transparency log list | 2026-12-30 | `system/trust/SOURCE:5` | https://github.com/chromium/chromium | SHA-256; tools/trust-bundle --repin | commit of 2026-12-30 | current |
| all-MiniLM-L6-v2 model | SHA-256 | `tools/una-models:26` | https://chroma-onnx-models.s3.amazonaws.com/all-MiniLM-L6-v2/onnx.tar.gz | SHA-256 | same | current |
| all-MiniLM-L6-v2 F16 weights (test) | 0.1.1 | `unaos/libs/ml/infer_core/vectors.txt:7` | https://registry.npmjs.org/@lat.md%2fembed-minilm-fp16 | SHA-256 | 0.1.1 | current |
| Bootstrap stylesheet (aether test) | 5.3.9 | `handlers/aether/tests/vectors.txt:11` | https://github.com/twbs/bootstrap.git | SHA-256 | 5.3.9 | current |
| Readability page (aether test) | 0.6.0 | `handlers/aether/tests/vectors.txt:7` | https://github.com/mozilla/readability.git | SHA-256 | 0.6.0 | current |
| pyca/cryptography vectors | 51.0.1 | `unaos/libs/sys/crypto_core/kat/vectors.txt:10` | https://github.com/pyca/cryptography.git | commit id and SHA-256 | 51.0.1 | current |
| NIST ACVP vectors | 1.1.0.44 | `unaos/libs/sys/crypto_core/kat/vectors.txt:91` | https://github.com/usnistgov/ACVP-Server.git | commit id of the tag and SHA-256 | 1.1.0.44 | current |
| rust-cssparser vectors | 0.38.0 | `unaos/libs/web/css_core/tests/vectors.txt:3` | https://github.com/servo/rust-cssparser.git | commit id and SHA-256 | 0.38.0 | current |
| resvg vectors | 0.51.0 | `unaos/libs/media/svg_core/tests/vectors.txt:1` | https://github.com/linebender/resvg.git | commit id and SHA-256 | 0.51.0 | current |
| wycheproof vectors | 2026-09-02 | `unaos/libs/sys/crypto_core/kat/vectors.txt:49` | https://github.com/C2SP/wycheproof | commit id and SHA-256 | commit of 2026-11-09 | current |
| html5lib-tests | 2026-06-22 | `unaos/libs/web/html_core/vectors.txt:5` | https://github.com/html5lib/html5lib-tests | commit id and SHA-256 | commit of 2026-11-05 | current |
| test262 | 2026-09-23 | `unaos/libs/web/js_core/tests/test262.rs:19` | https://github.com/tc39/test262 | commit id | commit of 2026-12-20 | current |
| web-platform-tests | 2026-10-05 | `handlers/aether/tests/wpt_dom.rs:65` | https://github.com/web-platform-tests/wpt | commit id | commit of 2026-12-30 | current |
| argon2 reference vectors | 2021-06-25 | `unaos/libs/sys/crypto_core/kat/vectors.txt:27` | https://github.com/P-H-C/phc-winner-argon2 | commit id and SHA-256 | commit of 2021-06-25 | current |
| av1_core test files | SHA-256 list | `unaos/libs/media/av1_core/tests/vectors.txt:6` | the address on each line | SHA-256 for each file | same | current |
| vp8_core test files | SHA-256 list | `unaos/libs/media/vp8_core/tests/vectors.txt:4` | the address on each line | SHA-256 for each file | same | current |
| vp9_core test files | SHA-256 list | `unaos/libs/media/vp9_core/tests/vectors.txt:6` | the address on each line | SHA-256 for each file | same | current |
| h264_core test files | SHA-256 list | `unaos/libs/media/h264_core/tests/vectors.txt:10` | the address on each line | SHA-256 for each file | same | current |
| hevc_core test files | SHA-256 list | `unaos/libs/media/hevc_core/tests/vectors.txt:15` | the address on each line | SHA-256 for each file | same | current |
| audio_core test files | SHA-256 list | `unaos/libs/media/audio_core/tests/vectors.txt:5` | the address on each line | SHA-256 for each file | same | current |
| pixel_core test files | SHA-256 list | `unaos/libs/media/pixel_core/tests/vectors.txt:3` | the address on each line | SHA-256 for each file | same | current |
| QEMU machine type | pc-q35-10.0 | `unaos/arroyo:10776` | https://gitlab.com/qemu-project/qemu.git | a setting, no bytes | 11.2 | held since 2026-12-30: nothing is fetched: it is the machine every building host's own QEMU must offer, so it moves when all of them do (the seat, when every host that builds has the newer QEMU) |
| test-f sample files (image) | SHA-256 list | `unaos/builder/testf.list:29` | the address on each line | SHA-256 for each file | same | current |
| play-check audio files | SHA-256 list | `tools/play-check/tests/data/audio-vectors.txt:10` | the address on each line | SHA-256 for each file | same | current |
| audio track files (in the tree) | SHA-256 list | `libs/gneiss_pal/tests/data/audiotrack-vectors.txt:5` | the address on each line | SHA-256 for each file | same | current |
| demux_core files (in the tree) | SHA-256 list | `unaos/libs/media/demux_core/tests/data/vectors.txt:4` | the address on each line | SHA-256 for each file | same | current |
| infer_core model and UCD 8 and 9 (test) | SHA-256 list | `unaos/libs/ml/infer_core/vectors.txt:8` | the address on each line | SHA-256; the model was made with those two UCD versions | same | current |
| tls_core RFC 8448 and ECDSA vectors | SHA-256 list | `unaos/libs/sys/tls_core/vectors.txt:7` | the address on each line | SHA-256 under each address | same | current |
| HTML entity list | SHA-256 list | `unaos/libs/web/html_core/vectors.txt:13` | the address on each line | SHA-256 for each file | same | current |
| font_core Noto and Indic cluster files (test) | SHA-256 list | `unaos/libs/text/font_core/oracle/vectors.txt:35` | the address on each line | SHA-256 for each file | same | current |
| merkle proof vectors | 2026-09-21 | `unaos/libs/sys/tls_core/vectors.txt:43` | https://github.com/transparency-dev/merkle | commit id and SHA-256 | commit of 2026-09-21 | current |
| web-platform-tests URL files | 2026-10-04 | `unaos/libs/net/http_core/vectors.txt:6` | https://github.com/web-platform-tests/wpt | commit id and SHA-256 | commit of 2026-12-09 | current |
| http-state vectors | 2017-08-09 | `unaos/libs/net/http_core/vectors.txt:12` | https://github.com/abarth/http-state | commit id and SHA-256 | commit of 2017-08-09 | current |
| hpack-test-case vectors | 2019-05-31 | `unaos/libs/net/http_core/vectors.txt:20` | https://github.com/http2jp/hpack-test-case | commit id and SHA-256 | commit of 2019-05-31 | current |
| Unicode data (js_core) | 18.0.0 | `unaos/libs/web/js_core/tools/ucd.txt:1` | https://www.unicode.org/Public/UCD/latest/ReadMe.txt | generated tables, inputs by SHA-256 | 18.0.0 | current |
| IANA time zones (js_core) | 2026f | `unaos/libs/web/js_core/tools/gen_tz.py:25` | https://github.com/eggert/tz.git | generated table, by tag | 2026f | current |
| Public Suffix List (psl_core) | 2026-12-23 | `unaos/libs/net/psl_core/src/table.rs:3` | https://publicsuffix.org/list/public_suffix_list.dat | generated table, input by SHA-256 | 2026-12-23 | current |
| WHATWG encoding indexes (aether) | 2026-05-21 | `handlers/aether/src/api/encoding/gen_index.py:5` | https://github.com/whatwg/encoding | generated table, input by commit id and SHA-256 | commit of 2026-05-21 | current |
| AV1 specification tables (av1_core) | 2023-06-12 | `unaos/libs/media/av1_core/src/tables.rs:4` | https://github.com/AOMediaCodec/av1-spec | generated table, input by commit id | commit of 2023-06-12 | current |
| OpenSSL (tls_core test oracle) | 4.1.1 | `unaos/libs/sys/tls_core/tests/oracle/build_openssl35.sh:7` | https://github.com/openssl/openssl.git | tag | 4.1.1 | current |
