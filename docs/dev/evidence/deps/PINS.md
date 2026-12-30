# PINS: outside things the tree pins that are not crates

Written by `tools/deps-audit/run.py --outside-md` from `tools/deps-audit/outside.toml`; change that file, not this one.
Upstreams asked 2026-12-30. Line numbers are as at the writing. Crates are in `docs/dev/DEPS.md`.

| name | pinned | where | source, and address read | how the bytes are pinned | latest stable | state |
|---|---|---|---|---|---|---|
| Rust toolchain | nightly-2026-12-30 | `rust-toolchain.toml:5` | https://static.rust-lang.org/dist/channel-rust-nightly.toml | one date with the two rows below | 2026-12-30 | current |
| rustc and musl std staged for the self-build | 2026-12-30 | `unaos/arroyo:4316` | https://static.rust-lang.org/dist/channel-rust-nightly.toml | two tarballs by SHA-256; moves with the toolchain | 2026-12-30 | current |
| LLVM (LLD.LNX) | 23.1.8 | `unaos/arroyo:4166` | https://github.com/llvm/llvm-project.git | source tarball by SHA-256; follows the compiler | 23.1.8 | current |
| musl | 1.2.6 | `unaos/arroyo:3992` | https://git.musl-libc.org/git/musl | commit id; fetched from github.com/kraj/musl | 1.2.6 | current |
| busybox | 1.38.0 | `unaos/arroyo:3987` | https://git.busybox.net/busybox | commit id; fetched from github.com/mirror/busybox; busybox.net labels every x.y.0 'unstable' | 1.38.0 | current |
| tinycc | 0.9.28rc | `unaos/arroyo:3985` | https://repo.or.cz/tinycc.git | commit id of 2026-10-03; the last release is of 2017, going to it would be a downgrade | 0.9.27 | ahead of the last release |
| Noto Sans Arabic | 2.013 | `unaos/arroyo:10248` | https://github.com/notofonts/arabic.git | release zip and face by SHA-256 | 2.013 | current |
| Noto Sans Hebrew | 3.001 | `unaos/arroyo:10249` | https://github.com/notofonts/hebrew.git | release zip and face by SHA-256 | 3.001 | current |
| Noto Sans Devanagari | 2.007 | `unaos/arroyo:10250` | https://github.com/notofonts/devanagari.git | release zip and face by SHA-256 | 2.007 | current |
| Noto Sans Thai | 2.002 | `unaos/arroyo:10251` | https://github.com/notofonts/thai.git | release zip and face by SHA-256 | 2.002 | current |
| Noto Sans CJK | 2.004 | `unaos/arroyo:10355` | https://github.com/notofonts/noto-cjk.git | Ubuntu .deb by SHA-512, face by SHA-256 | 2.004 | current |
| Inter | 4.1 | `unaos/firmware/fonts.pins:12` | https://github.com/rsms/inter.git | in fonts/, SHA-256 | 4.1 | current |
| JetBrains Mono | 2.304 | `unaos/firmware/fonts.pins:15` | https://github.com/JetBrains/JetBrainsMono.git | in fonts/, SHA-256 | 2.304 | current |
| Noto Sans | 2.015 | `unaos/firmware/fonts.pins:18` | https://github.com/notofonts/latin-greek-cyrillic.git | in fonts/, SHA-256 | 2.015 | current |
| Raspberry Pi boot firmware | 1.20260521 | `unaos/arroyo:12011` | https://github.com/raspberrypi/firmware.git | tag, no digest; arroyo says the tag matches the bench bootloader | 1.20260915 | **behind** |
| MediaTek MT7925 Wi-Fi firmware | 20261016232915 | `unaos/firmware/mt7925.pins:11` | https://gitlab.com/kernel-firmware/linux-firmware/-/raw/main/WHENCE | SHA-256 of files the operator keeps; no bytes in the tree | 20261126112940 | **behind** |
| Broadcom b43 firmware | 5.100.138 | `unaos/firmware/b43.pins:9` | broadcom-wl driver package | SHA-256 of files the operator keeps |  | nothing newer to look for: cut from one named driver package |
| NVIDIA driver package (Kepler firmware) | 325.15 | `unaos/scripts/kepler-bunker.sh:19` | http://us.download.nvidia.com/XFree86/Linux-x86_64/325.15/ | fetched by the operator |  | nothing newer to look for: extract_firmware.py knows the archive order of this package only |
| Unicode data (edit_core) | 17.0.0 | `unaos/libs/text/edit_core/tools/gen_tables.py:2` | https://www.unicode.org/Public/UCD/latest/ReadMe.txt | generated tables, inputs by SHA-256 | 18.0.0 | **behind** |
| Unicode data (font_core) | 17.0.0 | `unaos/libs/text/font_core/oracle/gen_ucd.py:1` | https://www.unicode.org/Public/UCD/latest/ReadMe.txt | generated tables, inputs by SHA-256 | 18.0.0 | **behind** |
| Unicode IDNA table (html_core) | 16.0.0 | `unaos/libs/web/html_core/tools/gen_idna.py:9` | https://www.unicode.org/Public/UCD/latest/ReadMe.txt | generated table | 18.0.0 | **behind** |
| CLDR (js_core) | 46.0.0 | `unaos/libs/web/js_core/tools/gen_cldr.py:55` | https://github.com/unicode-org/cldr-json.git | generated tables | 49.1.0 | **behind** |
| FreeType source (font_core hint tables) | 0.20.1 | `unaos/libs/text/font_core/oracle/vectors.txt:43` | https://index.crates.io/fr/ee/freetype-sys | freetype-sys crate by SHA-256 | 0.24.0 | **behind** |
| Mozilla root certificates (certifi) | 2026.7.22 | `system/trust/SOURCE:1` | https://pypi.org/pypi/certifi/json | SHA-256; tools/trust-bundle --repin | 2026.11.20 | **behind** |
| Certificate Transparency log list | 750ecf97c4ca | `system/trust/SOURCE:5` | https://github.com/chromium/chromium | SHA-256; tools/trust-bundle --repin |  | nothing newer to look for: a list reissued all the time, not a release |
| all-MiniLM-L6-v2 model | 913d7300ceae | `tools/una-models:26` | https://chroma-onnx-models.s3.amazonaws.com/all-MiniLM-L6-v2/onnx.tar.gz | SHA-256 |  | nothing newer to look for: one archive without versions |
| all-MiniLM-L6-v2 F16 weights (test) | 0.1.1 | `unaos/libs/ml/infer_core/vectors.txt:7` | https://registry.npmjs.org/@lat.md%2fembed-minilm-fp16 | SHA-256 | 0.1.1 | current |
| Bootstrap stylesheet (aether test) | 5.3.3 | `handlers/aether/tests/vectors.txt:11` | https://github.com/twbs/bootstrap.git | SHA-256 | 5.3.9 | **behind** |
| Readability page (aether test) | 0.6.0 | `handlers/aether/tests/vectors.txt:7` | https://github.com/mozilla/readability.git | SHA-256 | 0.6.0 | current |
| pyca/cryptography vectors | 51.0.1 | `unaos/libs/sys/crypto_core/kat/vectors.txt:10` | https://github.com/pyca/cryptography.git | commit id and SHA-256; the 38 files compared byte-equal at the 51.0.1 tag | 51.0.1 | current |
| NIST ACVP vectors | 1.1.0.44 | `unaos/libs/sys/crypto_core/kat/vectors.txt:91` | https://github.com/usnistgov/ACVP-Server.git | commit id of the tag and SHA-256 | 1.1.0.44 | current |
| rust-cssparser vectors | 0.38.0 | `unaos/libs/web/css_core/tests/vectors.txt:3` | https://github.com/servo/rust-cssparser.git | commit id and SHA-256; the 13 files compared byte-equal at v0.38.0 | 0.38.0 | current |
| resvg vectors | 0.51.0 | `unaos/libs/media/svg_core/tests/vectors.txt:1` | https://github.com/linebender/resvg.git | commit id and SHA-256; the file compared byte-equal at v0.51.0 | 0.51.0 | current |
| wycheproof vectors | 3fa63dd0344a | `unaos/libs/sys/crypto_core/kat/vectors.txt:49` | https://github.com/C2SP/wycheproof | commit id and SHA-256 |  | nothing newer to look for: the project makes no releases |
| html5lib-tests | 9329e64694e7 | `unaos/libs/web/html_core/vectors.txt:5` | https://github.com/html5lib/html5lib-tests | commit id and SHA-256 |  | nothing newer to look for: the project makes no releases |
| test262 | 7ab7fafa0003 | `unaos/libs/web/js_core/tests/test262.rs:19` | https://github.com/tc39/test262 | commit id |  | nothing newer to look for: the project makes no releases |
| web-platform-tests | da1f6d20caf4 | `handlers/aether/tests/wpt_dom.rs:65` | https://github.com/web-platform-tests/wpt | commit id |  | nothing newer to look for: the project makes no releases |
| argon2 reference vectors | f57e61e19229 | `unaos/libs/sys/crypto_core/kat/vectors.txt:27` | https://github.com/P-H-C/phc-winner-argon2 | commit id and SHA-256 |  | nothing newer to look for: a commit id; the last release is 20190702 |
| av1_core test files | SHA-256 list | `unaos/libs/media/av1_core/tests/vectors.txt:6` | the address on each line | SHA-256 for each file |  | nothing newer to look for: single files whose hosts give them no version |
| vp8_core test files | SHA-256 list | `unaos/libs/media/vp8_core/tests/vectors.txt:4` | the address on each line | SHA-256 for each file |  | nothing newer to look for: single files whose hosts give them no version |
| vp9_core test files | SHA-256 list | `unaos/libs/media/vp9_core/tests/vectors.txt:6` | the address on each line | SHA-256 for each file |  | nothing newer to look for: single files whose hosts give them no version |
| h264_core test files | SHA-256 list | `unaos/libs/media/h264_core/tests/vectors.txt:14` | the address on each line | SHA-256 for each file |  | nothing newer to look for: single files whose hosts give them no version |
| hevc_core test files | SHA-256 list | `unaos/libs/media/hevc_core/tests/vectors.txt:17` | the address on each line | SHA-256 for each file |  | nothing newer to look for: single files whose hosts give them no version |
| audio_core test files | SHA-256 list | `unaos/libs/media/audio_core/tests/vectors.txt:5` | the address on each line | SHA-256 for each file |  | nothing newer to look for: single files whose hosts give them no version |
| pixel_core test files | SHA-256 list | `unaos/libs/media/pixel_core/tests/vectors.txt:3` | the address on each line | SHA-256 for each file |  | nothing newer to look for: single files whose hosts give them no version |
| QEMU machine type | pc-q35-10.0 | `unaos/arroyo:10747` | the host's own QEMU |  |  | nothing newer to look for: nothing is fetched; a machine type the host's QEMU offers |
