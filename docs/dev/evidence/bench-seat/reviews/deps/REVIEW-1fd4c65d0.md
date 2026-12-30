# REVIEW exec-deps 227eb2e6a..1fd4c65d0

By reading only. Nothing built, run or fetched. Lines are at 1fd4c65d0.

## Verdicts

- Push: YES. No defect found that a push alone makes worse. The deps gate stays red at this commit (finding 3).
- Merge into the boot tree before the MacBook Pro boot: NO, until finding 1 is changed and the runs at the end are done.

## Findings

### 1. HIGH. An image build starts an LLVM build by itself
unaos/arroyo:4188 reads `UNAOS_SELFBUILD5_LLD:-1`; the build is lines 4190-4207. The version moved to 23.1.8 (4166), so any
existing 22.1.8 LLD.LNX fails `_sb5_lld_ok` (4183) and is stale.
Reached through build_user_vug_x86 (3955) -> build_user_linux_hello_x86 -> build_selfbuild_x86 (3974) -> 4107, from launch_x86_64 (4998),
test_x86_64 (6143), esp_x86 (10374), vm_image (10443), fat_img (10493) and install_ssd_leg (10697).
So a plain QEMU `test` can start it too, not only a card build. The file's own estimate is about an hour on 4 idle cores.
The build-when-missing default is older than this branch (227eb2e6a:4185). The version move is what makes it fire on hosts that had the file.
Safe default: build only when asked: `[ "${UNAOS_SELFBUILD5_LLD:-0}" != "1" ]` takes the skip arm at 4189, which keeps the older file.

### 2. MEDIUM. The same step deletes the working linker first, and its rebuild fails on a host that built 22.1.8 in this tree
4191 removes LLD.LNX before the fetch. 4200 uses `-B "$ld/build"`, a directory without the version in its name, while `-S` has it.
CMake refuses a build directory whose cache names another source directory. Result: no LLD.LNX, and a try again at every image.
Cure: put the version in the build directory name; remove the old file only after the new one passes.

### 3. MEDIUM. The deps gate is red at this commit
outside.toml has 9 probed rows behind, none with a ruling: Pi boot firmware, MT7925, Unicode data twice, IDNA, CLDR, FreeType, Mozilla roots,
Bootstrap page. The ledger row SR10820 says so openly. The crate half reads 0 failing.

### 4. MEDIUM. The gate can be green while something is behind
- outside.py:55 `check` never looks at `asked`. A table nobody refreshes stays green for ever.
- outside.py:45-46: a row with `none` can never fail, and needs no ledger row. 17 of 46 rows use it, among them test262, WPT and wycheproof
  (commit pins). A wait in pins.toml needs a reason and a ledger id; `none` needs only a sentence.
- `pinned` and `latest` are plain text. `at` ties a row to the file, but for commit pins nothing ties the version word to the commit.
- outside.py:97 accepts a LOWER answer than the stored `latest`, so a short upstream reply can turn a red row green. It does print the move.
- Pins with no row: unaos/builder/testf.list (fetched at image time, by sha256, from `main` branches);
  unaos/libs/sys/tls_core/tests/oracle/build_openssl35.sh:8 (openssl-3.5.9, by tag, no digest);
  unaos/libs/media/audio_core/oracle/gen-opus.sh:6 (opus v1.5.2); the Noto files of font_core/oracle/run_fontbidi.sh;
  the UCD 8 and 9 rows in infer_core/vectors.txt.
- cxx-qt, cxx-qt-lib, cxx-qt-build: held at 0.9 by pins.toml `until = "0.10.0"` (SR31). They count as 0 failing. `--check` prints no line
  for them. A release above 0.10.0 re-opens them. DEPS.md does say "3 behind, 3 pinned".
- The refresh itself is not quiet: a silent upstream prints NO ANSWER, returns 1 and leaves `asked` alone.

### 5. MEDIUM. The gate does reach the network
arroyo:15479 passes only `--check`. run.py:196-204 then asks index.crates.io for every crate whose cache is older than 24 h.
On a failed fetch with a cache present (run.py:206-207) it uses the old answer and prints nothing. Older than this branch.
The new outside half is offline. Cure: pass `--offline` in the gate and fail on an old cache.

### 6. MEDIUM. Every media build now fetches fonts first, with no knob
arroyo:10304 (kfont_noto_releases, 10254) tries GitHub before the host's own Noto package. Before, a host with the package fetched nothing.
Each zip and each face is checked by SHA-256 and refused on mismatch. Once target/fonts-noto is filled it does not fetch again.
The new glyph shapes for four scripts were not looked at, by the builder's own ledger row (SR10821).

### 7. MEDIUM. Console, stop screen and window text changed shape
noto-sans-mono-bitmap 0.4.0: its changelog says letters about 7% larger, a new shared baseline, vertical hinting, raster widths unchanged.
Cells stay the same size, by reading. All 95 glyphs are still demanded at compile time (font.rs:214). SR10812 says nobody looked at them.

### 8. LOW. A failed self-build can stage an old product as the new one
arroyo:4096-4103 (busybox) and 4060-4073 (tcc): staleness is judged by the checkout, not the product. If the fetch succeeds and the
build fails, the old PROBE.LNX stays, the log says "not staged", and the next run finds the checkout at the pin and keeps the old file.
Also 4053: with no network a good musl 1.2.5 LIB is deleted, where it was kept before.

### 9. LOW. busybox 1.38.0 is labelled unstable by its own site
arroyo:3987, outside.toml:58. The rule is latest stable. The table's match takes any x.y.z tag, so the row reads "current".
The commit message argues the old pin was itself a development commit newer than 1.36.1, so going back would be a downgrade. Needs a ruling.

### 10. LOW. Pi boot firmware has no digest
arroyo:12011-12013, 13403: fetched by tag, no sha256. Older than this branch. The new table states it.

### 11. LOW. Layout and SVG moved with the engine tests not run
taffy 0.17 reworked block, flex and grid inside, including the scrollable overflow rectangle. layout_core 458 passed by the ledger;
Aether's host tests were not run (SR10815, SR10816), nor the WPT svg pages. In render/mod.rs:6138-6147 an empty group now answers a zero box.

### 12. LOW. Stale words
bootloader/src/main.rs:220 says uefi 0.41. linuxabi/selfbuild5.rs:11 says LLVM 22.1.8.

## The kernel and the loader, by reading

uart_16550 0.10.0: no source line of ours changed. serial.rs:29 still opens 0x3F8 with Config::default(). The crate's diff touches only
the divisor arithmetic, the removed prescaler and a baud-rate read-back. At the default clock and 115200 the divisor is still 1.
The diff shows no change to the init order, FIFO or interrupt enable. An absent port still returns an error, which `.ok()` turns into None.

uefi 0.42.0: no source line of ours changed. Differences that reach our loader:
- exit_boot_services reserves room for 32 extra map entries, not 8 (safer). Order and the two tries are the same.
- After a failed exit, reset may return; the crate then spins instead of undefined behaviour.
- The panic handler prints through the logger. The loader's logger is the crate's own, switched off at exit, so a panic after exit prints nothing.
- FileInfo now errors when firmware claims more bytes than the buffer holds; before it was cut short.
- Raw protocol `mode`, `media` and `edid` pointers became `*mut`; same layout.
Our loader calls none of the functions that became unsafe or changed their return type (memory attributes, network, partition info, reset).
No difference found in page allocation, GOP mode set or file reads beyond the above.

## Other majors, by reading

- wgpu 31: `is_srgb` became `has_srgb_suffix` with the same body. `texture_binding_view_dimension: None` is the plain default. acquire() keeps every arm.
- ringbuf 0.6: same split, try_push, try_pop and push_slice at our call sites.
- sysinfo 0.40: a host it cannot read now gives no cores instead of a value. Same refresh call.
- resvg 0.51: fonts go through a resolver; the same families are set. New nesting limit of 1024.
- gtk4 / glib: vug has no source change and is in no workspace. The commit says it was type-checked in a scratch copy.

## Lock files

- No downgrade found in any of the five.
- Kernel workspace (unaos/Cargo.lock): no new crate. The build scripts seen there (crc32fast, thiserror) were there before; crc32fast is the host image builder's.
- Root, new: fearless_simd, filtra, filtra_core, filtra_kernels, filtra_types (resvg/usvg); macro_rules_attribute and its proc-macro, pulled by
  wgpu-types; pastey (proc-macro; macro_rules_attribute, av-scenechange); rustc-hash (taffy, naga, wgpu-core); synstructure, yoke, yoke-derive
  (proc-macro), zerofrom, zerofrom-derive (proc-macro), under read-fonts, skrifa and harfrust; wgpu-sync; two renamed
  wgpu-core-deps crates; windows-link (a second version).
- user-aether, new: rustc-hash (taffy).
- No git source. No pre-release left; rsa moved from 0.10.0-rc.18 to 0.10.0. Whether any version is yanked was not looked up.

## Pins

- rustc, std, LLVM and Noto: sha256, refused on mismatch. tinycc, busybox and musl: commit id.
- No patch or config that names musl 1.2.5 was found by search.
- The staged rustc moved from 2026-07-15 to 2026-12-30. The ledger does not say its host steps (LIB/rustc under ldrun) were run.

## What the refresh sends

User-Agent `deps-audit` for pages and `git` for tags, plus the public addresses in the table. No project, owner or machine name in what the code sets.
The user's own git configuration also applies to `git ls-remote`; it was not read.

## Tests and lints

No assertion weakened. usage_cli.rs and ls_visit.rs use public readers for private fields. ls_visit.rs also drops `usize` from a literal and
shortens a comment to bring a registered size down: kernelwall.registry:44 now says 974704.
No new `allow`, no feature gate added or removed in the diff. The unused pollster warning was cured by moving the dependency.

## Run before the merge and the boot

1. Flip the default of finding 1. Until then set UNAOS_SELFBUILD5_LLD=0 on every image and test verb.
2. `./arroyo esp-x86` with the MacBook's own knob line, reading the SELFBUILD summary and the FONTS lines.
3. The x86 QEMU boot again on the merged tree. The ledger reports rc 1 with three FAIL lines laid to other branches; compare with a capture at 227eb2e6a.
4. A look at a screenshot: console, window titles, stop screen, one line in each of the four scripts.
5. `tests selfbuild`, `selfbuild3`, `selfbuild5` and the rustc test on UnaOS.
6. Aether's host tests.
7. esp-arm in QEMU before the Jetson. Keep the last good card for every machine.

## Not read

- uefi network, SCSI, PCI, TCG and HII parts; uefi-raw beyond the console, boot, block and serial bindings; most of the uefi device-path change.
- taffy's algorithms beyond the start of the flex diff; the insides of resvg, usvg, wgpu, naga, ringbuf, sysinfo, gtk4 and glib beyond our call sites.
- The minor lock moves, crate by crate (tokio, rustls, rustix, crypto-bigint, zune-jpeg and the rest).
- The changelogs of musl 1.2.6, busybox 1.38.0, LLVM 23 and the new nightly.
- The glyph bytes themselves. The upstream hashes against their servers (no network). DEPS.md row by row.
- The builder's run logs; its test counts are quoted from the ledger and commits.
