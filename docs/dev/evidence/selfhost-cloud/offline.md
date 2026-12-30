# Building UnaOS with nothing fetched

Measured 2026-12-30 at 54bb45f79 with the tree's pin (`nightly-2026-10-26`) on the cloud host, for the self-hosting work.
Every build was sealed (`unshare -n`, loopback alone), with a `CARGO_HOME` that held one `config.toml` and nothing else, and
sources from a vendor directory in scratch. Nothing vendored is committed.

**Answer: yes.** Every workspace of the tree builds with `cargo --offline --locked` from vendored sources. One thing must be
known first: a plain `cargo vendor` breaks every `build-std` build, and the kernel is one. The cure is a copy, below.
The kernel crate itself was not compiled here (the bench's); everything it depends on was.

## What was built

| workspace | lock | registry crates in it | result, sealed, vendored |
|---|---|---|---|
| `.` (the root: libs, handlers, vessels, tools) | `Cargo.lock` | 441 | `cargo build --workspace`: rc 0, 398 crates compiled, 19 min at 2 jobs, target 1.6 GB |
| `unaos/` members `net`, `rast`, `una-abi`, `boot-info`, `xusb-fw`, `builder` | `unaos/Cargo.lock` | 45 | rc 0 |
| `unaos/crates/bootloader`, `x86_64-unknown-uefi`, build-std | the same | | rc 0, 23 crates |
| the kernel's dependencies, `x86_64-unaos.json`, build-std | the same | | rc 0, 46 crates; with the features of `image-line.env` 22 more, rc 0 |
| the kernel's dependencies, `aarch64-unaos.json`, build-std | the same | | rc 0, 47 crates |
| 20 `unaos/crates/user-*`, each a workspace | one each | 6 different in all | rc 0, all 20 |
| `unaos/libs/media/temple_core` | its own | 0 | rc 0 |
| `tools/orin-xhci-repro`, `aarch64-unknown-uefi` | its own | 15 | rc 0 |
| `handlers/helm` | **none** | 0 | rc 0 (built from a copy; cargo writes a lock) |

How the kernel's dependencies were built without the kernel: a copy of its `Cargo.toml` in scratch with an empty `lib.rs`, so the crates, the features and the profile are its own.
The feature list for the image line was read out of `builder/src/main.rs` by the plain `is_ok` lines; a feature armed in another way is not in it.

`unaos/builder/Cargo.lock` and `unaos/crates/kernel/Cargo.lock` are read by nobody: both crates are members of `unaos/`, and cargo uses `unaos/Cargo.lock`.

Not built: the Qt, AppKit and Windows faces and other optional features of the root; tests and their dev-dependencies (they are in the vendor
directory, since the locks name them); `--release` of the root; the aarch64 bootloader; the user programs for aarch64 where an x86 script exists.

## What blocks a build with nothing fetched

1. **`build-std` with a vendor directory** (kernel, bootloader, every `user-*`). `cargo vendor` writes a config that replaces crates.io by our
   directory, and cargo then looks there for std's own dependencies too: `no matching package named rustc-literal-escaper found`, at once.
   cargo cannot vendor them here: `cargo vendor -s .../library/Cargo.toml` offline fails, 13 of std's crates are not in the registry cache.
   They do not have to be fetched: `rust-src` carries them, 31 directories, 21 MB, in `lib/rustlib/src/rust/library/vendor`. Copied beside ours (24 were new, 7 the same byte for byte) every build passes.
   It must be done again whenever the toolchain pin moves. With the registry cache instead of a vendor directory the question does not come up.
2. **The toolchain is not on the volume.** arroyo stages the musl rustc of 2026-07-15 (`SELFBUILD6_RUSTC_DATE`, 1.99.0) and `rust-lld` and std. The tree's pin is
   2026-10-26 (1.101.0). Not staged at all: `cargo`, `rust-src` with its `vendor`, and `llvm-objcopy`, `llvm-nm`, `llvm-strip`, which arroyo calls. `cargo`'s musl host build was not looked at.
3. **Proc-macros and build scripts are host programs.** rustc loads a proc-macro as a shared library and cargo runs a build script, so both must be linked and run on UnaOS. The
   kernel needs 2 proc-macros and 3 build scripts (table below); the root needs 10 and 48. Linking them asks for `cc` unless rustc is told to use `rust-lld` itself.
4. **C, for the root only.** Three crates compile C and assembly with `cc` (which ran `cc1` 431 times and `as` 419), then `ar`: `aws-lc-sys` (446,787 lines of C, 1,136,572 of assembly, in the crate) and `ring`, both under `rustls`, both
   only for `lumen` and `una`; and `blake3`, only for `sentinel`. **No crate of the kernel, the bootloader or any ring-3 program holds a line of C.**
5. **System libraries, for the root only**, found by `pkg-config` (35 runs): `alsa` for `resonance` and the seven that use it (`stria`, `stria-view`, `phonolite`, `nle`, `play-check`, `aethervideo-check`, `aether-shell`);
   `gtk4`, `libadwaita-1`, `pango`, `cairo`, `cairo-gobject`, `gdk-pixbuf-2.0`, `graphene-gobject-1.0`, `glib-2.0`, `gobject-2.0`, `gio-2.0` for `una`. `aws-lc-sys` asks for `libcrypto` and `openssl` and goes on without.
   With other features: `gtksourceview-5`, `libspelling-1`, Qt 6.

Not blocks: no git dependency anywhere; no build script fetches (none ran a tool but `rustc`, `cc`, `ar` and `pkg-config`; `cmake`, `python3`, `perl`, `nasm`, `bindgen` and `git` were never started);
no crate missing from the registry cache for any lock of the tree; no crate that needs std where its target has none.
101 of the root's 265 crates have no `no_std` mark, so the root as a whole builds for a target with std or not at all. `unaos/arroyo` and the builder fetch files that are not crates
(format samples, fonts, firmware, tcc, musl, LLVM); the builder goes on without its samples when offline. Those are not counted here.

## The smallest set for a first self-build

| to build | registry crates | their Rust lines | size | proc-macros | build scripts |
|---|---|---|---|---|---|
| kernel, x86_64, no features | 20 | 97,858 | 8.0 MiB | `const_fn`, `rustversion` | `const_fn`, `rustversion`, `libm` |
| the same, image-line features | 26 | 183,307 | 11.2 MiB | + `thiserror-impl` | + `proc-macro2`, `quote`, `thiserror` |
| kernel, aarch64, no features | 19 | 154,004 | 10.0 MiB | `thiserror-impl` | `libm`, `proc-macro2`, `quote`, `thiserror` |
| kernel (no features) and bootloader, x86_64 | 34 | 238,516 | 13.2 MiB | `const_fn`, `rustversion`, `uefi-macros`, `ptr_meta_derive` | 5 |
| image line, bootloader and `builder` | 40 | 260,943 | 14.1 MiB | 5 | 7 |

With them go `core` (177,793 lines), `alloc` (69,640) and `compiler_builtins` (55,193) from `rust-src`, and the tree's own crates: 22 beside the kernel for no features (118,000 lines), 35 for the image line (241,000).
The kernel crate is 626,657 lines. All 20 ring-3 programs together add 4 crates, all for `user-aether`: `taffy`, `slotmap` with its build script, `version_check` for that script, and `smallvec`.
`cargo vendor` of `unaos/Cargo.lock` gives 45 crates, 17 MB of bytes and 34 MB on disk in 5,400 files.

**The cut that pays most.** On x86_64 every host program of the kernel's own build comes from three crates. `x86_64` 0.15.5 brings `const_fn` and `rustversion` (the kernel names it on 206 lines
in 45 files). `libm` has a build script that only prints settings (22 lines of `audio_core` and `unafs` name it). `thiserror`, in `unafs`, brings `thiserror-impl`, `syn`, `quote`, `proc-macro2` and `unicode-ident` (54 lines). Without
those three, building the kernel loads no proc-macro, runs no build script and links no host program: rustc, cargo and `rust-lld` are the whole list. The bootloader's two come with `uefi`.

Memory: `core` at release takes 1,062 MiB in one rustc (`syscalls.md`). What the kernel crate takes was not measured; it is three and a half times `core` in lines.

**Added 2026-12-30, after the cut (SELFCUT, LEDGER SR2196 to SR2200).** Two counts above are short.
1. The image line has two more build scripts: `smoltcp` 0.14.0 and `heapless` 0.9.3, with `managed`, `hash32`, `byteorder` and `stable_deref_trait`. The builder pushes
   the feature `smolnet` unless `UNAOS_NOSMOLNET` is set (`unaos/builder/src/main.rs:1163`), and this sheet's feature list was read from the plain `is_ok` lines alone, as it says under
   "What was built". On by default and missed the same way: `ehcihid`, `kbdwit`, `sdwrite`, `sdw`, `sdhcblk`; those bring no crate.
2. `compiler_builtins` has a build script, from `rust-src`, and `build-std` runs it in every kernel build. So "runs no build script and links no host program" was not reachable by the three cuts.
`thiserror` and `libm` are gone from the closure since. What is left: x86_64 plain `const_fn`, `rustversion` (each a proc-macro with a build script) and `compiler_builtins`; the image line
those and `smoltcp`, `heapless`; aarch64 plain `compiler_builtins` alone (`docs/dev/evidence/wave36-seat/selfcut/host-programs.txt`, read from cargo's own unit graph).

## The whole vendor directory

| | crates | Rust lines | C lines | assembly lines | bytes | proc-macros | build scripts |
|---|---|---|---|---|---|---|---|
| every lock of the tree together | 476 | 9,013,186 | 508,102 | 1,321,905 | 614 MB, 710 on disk, 32,847 files | 26 | 85 |
| the root's lock | 441 | 8,692,496 | 508,102 | 1,321,905 | 598 MB, 679 on disk, 27,900 files | 23 | 81 |
| of these, used by a Linux build of the root | 265 | 4,151,357 | 490,358 | 1,321,905 | 210 MB | 10 | 48 |
| `unaos/`'s lock | 45 | 344,423 | 0 | 0 | 17 MB | 5 | 9 |

`cargo vendor` takes what a lock names, whatever the machine: 176 of the root's crates are for Windows, macOS, Android, the browser and features that are off (`windows` alone 108 MB). Lines are newlines counted, blanks and comments in them, C with its headers.

The proc-macros of a Linux build of the root: `bytemuck_derive`, `clap_derive`, `document-features`, `futures-macro`, `glib-macros`, `gtk4-macros`, `serde_derive`, `thiserror-impl` 2, `tokio-macros`, `zerocopy-derive`.

## The recipe

```
cargo vendor --offline --locked --versioned-dirs --manifest-path Cargo.toml -s unaos/Cargo.toml -s <each other workspace> DIR > config.toml
cp -rn $(rustc --print sysroot)/lib/rustlib/src/rust/library/vendor/* DIR/
```

`config.toml` in `CARGO_HOME`, then `cargo build --offline --locked`. `--versioned-dirs` matters: std's directories are named so. The scripts are in `tools/` (`vend.sh`, `bb.sh`, `rootb.sh`, `census.py`).

## Crate by crate

`kernel`: K in the x86_64 kernel with no features, I added by the image line, F by some other feature. `host`: used by a Linux build of the root. `asks for`: tools named as build-dependencies, `pc:` a
library asked of `pkg-config`. Lines include the crate's tests and examples as published. A build script with nothing under `asks for` only looks at the compiler and prints settings, or writes a file of Rust.

| crate | kernel | host | proc-macro | build script | asks for | Rust lines | C and asm lines | KiB | locked by |
|---|---|---|---|---|---|---|---|---|---|
| adler2-2.0.1 |  | linux |  |  |  | 551 |  | 40 | root |
| aead-0.6.1 |  |  |  |  |  | 893 |  | 63 | root |
| aes-0.9.3 |  |  |  |  |  | 4,419 |  | 282 | root |
| aes-gcm-0.11.1 |  |  |  |  |  | 7,822 |  | 399 | root |
| aho-corasick-1.1.5 |  | linux |  |  |  | 20,937 |  | 821 | root |
| allocator-api2-0.2.21 |  | linux |  |  |  | 8,053 |  | 290 | root |
| alsa-0.11.0 |  | linux |  |  |  | 13,167 |  | 450 | root |
| alsa-sys-0.4.0 |  | linux |  | yes | pkg-config, bindgen, pc:alsa links=alsa | 14,849 | 1 | 473 | root |
| android_system_properties-0.1.6 |  |  |  |  |  | 244 |  | 17 | root |
| anstream-1.0.0 |  | linux |  |  |  | 2,714 |  | 122 | root |
| anstyle-1.0.14 |  | linux |  |  |  | 1,782 |  | 75 | root |
| anstyle-parse-1.0.0 |  | linux |  |  |  | 1,450 |  | 104 | root |
| anstyle-query-1.1.5 |  | linux |  |  |  | 268 |  | 30 | root |
| anstyle-wincon-3.0.11 |  |  |  |  |  | 676 |  | 45 | root |
| anyhow-1.0.104 |  | linux |  | yes |  | 5,854 |  | 234 | root |
| arrayref-0.3.9 |  | linux |  |  |  | 550 |  | 31 | root |
| arrayvec-0.7.8 |  | linux |  |  |  | 3,535 |  | 132 | root |
| ash-0.38.0+1.3.281 |  | linux |  |  |  | 127,759 |  | 5014 | root |
| async-channel-2.5.0 |  | linux |  |  |  | 2,296 |  | 93 | root |
| autocfg-1.5.1 |  | linux |  |  |  | 1,364 |  | 63 | root |
| aws-lc-rs-1.18.1 |  | linux |  | yes |  links=aws_lc_rs_1_18_1_sys | 32,641 |  | 1207 | root |
| aws-lc-sys-0.45.0 |  | linux |  | yes | cc, cmake, pkg-config, bindgen links=aws_lc_0_45_0 | 421,876 | 1,583,359 | 65712 | root |
| base16ct-1.0.0 |  |  |  |  |  | 613 |  | 37 | root |
| base64-0.23.1 |  | linux |  |  |  | 9,503 |  | 399 | root |
| bit-set-0.10.0 |  | linux |  |  |  | 1,917 |  | 85 | root |
| bit-vec-0.9.1 |  | linux |  |  |  | 3,866 |  | 144 | root |
| bit_field-0.10.3 | K |  |  |  |  | 1,072 |  | 50 | orin-xhci-repro, unaos |
| bitflags-1.3.2 | F |  |  |  |  | 2,147 |  | 98 | unaos |
| bitflags-2.13.2 | K | linux |  |  |  | 6,383 |  | 246 | root, orin-xhci-repro, unaos |
| blake3-1.8.7 |  | linux |  | yes | cc | 9,474 | 33,757 | 1622 | root |
| block-buffer-0.12.1 |  | linux |  |  |  | 1,191 |  | 59 | root |
| block2-0.6.2 |  |  |  |  |  | 3,141 |  | 128 | root |
| bstr-1.13.1 |  | linux |  |  |  | 11,804 |  | 1645 | root |
| bumpalo-3.20.3 |  |  |  |  |  | 10,771 |  | 417 | root |
| bytemuck-1.25.2 |  | linux |  |  |  | 5,516 |  | 230 | root |
| bytemuck_derive-1.12.1 |  | linux | yes |  |  | 3,061 |  | 112 | root |
| byteorder-1.5.0 | F |  |  |  |  | 5,893 |  | 183 | unaos |
| byteorder-lite-0.1.0 |  | linux |  |  |  | 5,049 |  | 143 | root |
| bytes-1.12.1 |  | linux |  |  |  | 13,178 |  | 396 | root |
| cairo-rs-0.22.9 |  | linux |  |  |  | 9,934 |  | 325 | root |
| cairo-sys-rs-0.22.9 |  | linux |  | yes | system-deps, pc:cairo, pc:cairo-gobject | 1,899 |  | 88 | root |
| cc-1.6.0 |  | linux |  |  |  | 10,028 | 15 | 461 | root |
| cfg-expr-0.20.10 |  | linux |  |  |  | 7,232 |  | 297 | root |
| cfg-if-1.0.5 | K | linux |  |  |  | 234 |  | 28 | root, orin-xhci-repro, unaos |
| cfg_aliases-0.2.2 |  | linux |  |  |  | 399 |  | 24 | root |
| chacha20-0.10.2 |  | linux |  |  |  | 3,580 |  | 158 | root |
| chacha20poly1305-0.11.0 |  |  |  |  |  | 619 |  | 132 | root |
| chrono-0.4.45 |  | linux |  |  |  | 34,241 |  | 1339 | root |
| cipher-0.5.2 |  |  |  |  |  | 2,804 |  | 128 | root |
| clang-format-0.3.0 |  |  |  |  |  | 240 |  | 25 | root |
| clap-4.6.7 |  | linux |  |  |  | 4,338 |  | 286 | root |
| clap_builder-4.6.7 |  | linux |  |  |  | 28,992 |  | 963 | root |
| clap_derive-4.6.7 |  | linux | yes |  |  | 4,575 |  | 181 | root |
| clap_lex-1.1.1 |  | linux |  |  |  | 810 |  | 46 | root |
| cmake-0.1.58 |  | linux |  |  |  | 1,253 |  | 72 | root |
| cmov-0.5.4 |  |  |  |  |  | 2,259 |  | 114 | root |
| codespan-reporting-0.11.1 |  |  |  |  |  | 4,721 |  | 256 | root |
| codespan-reporting-0.13.1 |  | linux |  |  |  | 5,354 |  | 292 | root |
| color_quant-1.1.0 |  | linux |  |  |  | 490 |  | 22 | root |
| colorchoice-1.0.5 |  | linux |  |  |  | 115 |  | 23 | root |
| colored-3.1.1 |  | linux |  |  |  | 2,924 |  | 147 | root |
| combine-4.6.8 |  |  |  |  |  | 16,745 |  | 574 | root |
| concurrent-queue-2.5.0 |  | linux |  |  |  | 3,062 |  | 107 | root |
| console-0.16.6 |  | linux |  |  |  | 4,423 |  | 161 | root |
| const-oid-0.10.2 |  | linux |  |  |  | 7,255 |  | 366 | root |
| const_fn-0.4.12 | K |  | yes | yes |  | 696 |  | 50 | unaos |
| constant_time_eq-0.4.2 |  | linux |  |  |  | 2,199 |  | 116 | root |
| convert_case-0.6.0 |  |  |  |  |  | 2,305 |  | 81 | root |
| core-foundation-sys-0.8.7 |  |  |  |  |  | 5,610 |  | 233 | root |
| coreaudio-rs-0.14.2 |  |  |  |  |  | 4,545 |  | 211 | root |
| cpal-0.18.2 |  | linux |  | yes |  | 23,807 |  | 1051 | root |
| cpubits-0.1.1 |  |  |  |  |  | 462 |  | 32 | root |
| cpufeatures-0.3.1 |  | linux |  |  |  | 656 |  | 48 | root |
| crc32fast-1.5.2 |  | linux |  | yes |  | 2,124 |  | 131 | root |
| crc32fast-1.5.3 |  |  |  | yes |  | 2,054 |  | 142 | unaos |
| crossbeam-deque-0.8.8 |  | linux |  | yes |  | 3,703 |  | 135 | root |
| crossbeam-epoch-0.9.21 |  | linux |  | yes |  | 5,337 |  | 204 | root |
| crossbeam-utils-0.8.23 |  | linux |  | yes |  | 5,484 |  | 202 | root |
| crunchy-0.2.4 |  |  |  | yes |  | 292 |  | 13 | root |
| crypto-bigint-0.7.5 |  |  |  |  |  | 50,950 |  | 1699 | root |
| crypto-common-0.2.2 |  | linux |  |  |  | 853 |  | 54 | root |
| crypto-primes-0.7.2 |  |  |  |  |  | 5,936 |  | 480 | root |
| ctr-0.10.1 |  |  |  |  |  | 1,261 |  | 64 | root |
| ctutils-0.4.2 |  |  |  |  |  | 3,483 |  | 146 | root |
| curve25519-dalek-5.0.0 |  |  |  | yes | rustc_version | 35,200 |  | 1412 | root |
| curve25519-dalek-derive-0.1.1 |  |  | yes |  |  | 614 |  | 42 | root |
| cxx-1.0.205 |  |  |  | yes | cc links=cxxbridge1 | 6,204 | 2,035 | 742 | root |
| cxx-build-1.0.205 |  |  |  |  |  | 13,043 | 1,446 | 464 | root |
| cxx-gen-0.7.202 |  |  |  |  |  | 11,353 | 1,449 | 403 | root |
| cxx-qt-0.9.1 |  |  |  | yes |  links=cxx-qt | 1,074 | 500 | 70 | root |
| cxx-qt-build-0.9.1 |  |  |  |  |  | 2,460 | 94 | 114 | root |
| cxx-qt-gen-0.9.1 |  |  |  |  |  | 23,940 | 2,282 | 916 | root |
| cxx-qt-lib-0.9.1 |  |  |  | yes |  links=cxx-qt-lib | 26,530 | 6,585 | 1169 | root |
| cxx-qt-macro-0.9.1 |  |  | yes |  |  | 86 |  | 14 | root |
| cxxbridge-cmd-1.0.205 |  |  |  |  |  | 11,715 | 1,446 | 414 | root |
| cxxbridge-flags-1.0.205 |  |  |  |  |  | 22 |  | 15 | root |
| cxxbridge-macro-1.0.205 |  |  | yes |  |  | 10,486 |  | 365 | root |
| dasp_sample-0.11.0 |  | linux |  |  |  | 1,927 |  | 64 | root |
| data-url-0.3.2 |  | linux |  |  |  | 954 |  | 134 | root |
| der-0.8.2 |  |  |  |  |  | 16,300 |  | 553 | root |
| digest-0.11.3 |  | linux |  |  |  | 2,984 |  | 137 | root |
| directories-6.0.0 |  | linux |  |  |  | 944 |  | 82 | root |
| dirs-7.0.0 |  | linux |  |  |  | 440 |  | 55 | root |
| dirs-sys-0.5.0 |  | linux |  |  |  | 469 |  | 32 | root |
| dispatch2-0.3.1 |  |  |  |  |  | 6,894 |  | 287 | root |
| dlib-0.5.3 |  | linux |  |  |  | 409 |  | 28 | root |
| document-features-0.2.12 |  | linux | yes |  |  | 1,072 |  | 51 | root |
| dotenvy-0.15.7 |  | linux |  |  |  | 2,391 |  | 85 | root |
| dunce-1.0.5 |  | linux |  |  |  | 305 |  | 24 | root |
| ecdsa-0.17.0 |  |  |  |  |  | 3,350 |  | 159 | root |
| ed25519-3.0.0 |  |  |  |  |  | 1,093 |  | 67 | root |
| ed25519-dalek-3.0.0 |  |  |  |  |  | 4,783 |  | 277 | root |
| either-1.18.0 |  | linux |  |  |  | 2,423 |  | 93 | root |
| elliptic-curve-0.14.1 |  |  |  |  |  | 5,348 |  | 224 | root |
| encode_unicode-1.0.0 |  |  |  |  |  | 5,102 |  | 231 | root |
| equivalent-1.0.2 |  | linux |  |  |  | 113 |  | 20 | root |
| errno-0.3.14 |  | linux |  |  |  | 472 |  | 39 | root |
| euclid-0.22.14 |  |  |  |  |  | 18,480 |  | 550 | root |
| event-listener-5.4.2 |  | linux |  |  |  | 3,349 |  | 145 | root |
| event-listener-strategy-0.5.4 |  | linux |  |  |  | 660 |  | 56 | root |
| fastrand-2.5.0 |  |  |  |  |  | 1,512 |  | 74 | root |
| fatfs-0.3.6 |  |  |  |  |  | 7,057 |  | 272 | unaos |
| fdeflate-0.3.7 |  | linux |  |  |  | 2,276 |  | 108 | root |
| fdt-0.1.5 | K |  |  |  |  | 1,742 |  | 102 | unaos |
| ff-0.14.0 |  |  |  |  |  | 932 |  | 73 | root |
| fiat-crypto-0.3.0 |  |  |  |  |  | 99,806 |  | 4582 | root |
| field-offset-0.3.6 |  | linux |  |  | rustc_version | 545 |  | 35 | root |
| find-msvc-tools-0.1.14 |  | linux |  |  |  | 2,749 |  | 116 | root |
| flate2-1.1.10 |  | linux |  |  |  | 8,741 |  | 347 | root |
| float-cmp-0.9.0 |  | linux |  |  |  | 1,180 |  | 47 | root |
| foldhash-0.2.0 |  | linux |  |  |  | 1,128 |  | 84 | root |
| font-types-0.12.6 |  | linux |  |  |  | 3,701 |  | 130 | root |
| font8x8-0.3.1 | K |  |  |  |  | 10,635 |  | 284 | unaos, user-aether, user-lumen, user-midden, user-stria, user-una |
| fontconfig-parser-0.5.8 |  | linux |  |  |  | 1,846 |  | 246 | root |
| fontdb-0.24.0 |  | linux |  |  |  | 2,919 |  | 286 | root |
| fs_extra-1.3.0 |  | linux |  |  |  | 12,514 |  | 428 | root |
| futures-0.3.34 |  | linux |  |  |  | 9,118 |  | 361 | root |
| futures-channel-0.3.34 |  | linux |  |  |  | 3,877 |  | 141 | root |
| futures-core-0.3.34 |  | linux |  |  |  | 840 |  | 48 | root |
| futures-executor-0.3.34 |  | linux |  |  |  | 1,671 |  | 68 | root |
| futures-io-0.3.34 |  | linux |  |  |  | 561 |  | 36 | root |
| futures-macro-0.3.34 |  | linux | yes |  |  | 698 |  | 41 | root |
| futures-sink-0.3.34 |  | linux |  |  |  | 240 |  | 25 | root |
| futures-task-0.3.34 |  | linux |  |  |  | 820 |  | 41 | root |
| futures-util-0.3.34 |  | linux |  |  |  | 26,312 |  | 877 | root |
| gdk-pixbuf-0.22.0 |  | linux |  |  |  | 3,348 |  | 130 | root |
| gdk-pixbuf-sys-0.22.9 |  | linux |  | yes | system-deps, pc:gdk-pixbuf-2.0 | 1,258 | 86 | 65 | root |
| gdk4-0.11.5 |  | linux |  |  |  | 22,616 |  | 871 | root |
| gdk4-sys-0.11.5 |  | linux |  | yes | pkg-config, system-deps, pc:gtk4 | 9,919 | 2,860 | 532 | root |
| getrandom-0.2.17 |  | linux |  |  |  | 1,997 |  | 130 | root |
| getrandom-0.3.4 |  |  |  | yes |  | 2,920 |  | 177 | root |
| getrandom-0.4.3 |  | linux |  | yes |  | 2,947 |  | 185 | root |
| ghash-0.6.0 |  |  |  |  |  | 175 |  | 30 | root |
| gif-0.14.2 |  | linux |  |  |  | 3,309 |  | 147 | root |
| gio-0.22.10 |  | linux |  |  |  | 67,857 |  | 2343 | root |
| gio-sys-0.22.9 |  | linux |  | yes | system-deps, pc:gio-2.0 | 20,047 | 904 | 802 | root |
| gl_generator-0.14.0 |  |  |  |  |  | 3,374 |  | 123 | root |
| glib-0.22.10 |  | linux |  |  |  | 58,238 |  | 1910 | root |
| glib-build-tools-0.22.8 |  |  |  |  |  | 59 |  | 7 | root |
| glib-macros-0.22.9 |  | linux | yes |  |  | 11,451 |  | 436 | root |
| glib-sys-0.22.9 |  | linux |  | yes | system-deps, pc:glib-2.0, pc:gobject-2.0 | 9,607 | 1,007 | 447 | root |
| globset-0.4.20 |  | linux |  |  |  | 3,405 |  | 126 | root |
| glow-0.17.0 |  | linux |  |  |  | 54,094 |  | 2025 | root |
| glutin_wgl_sys-0.6.1 |  |  |  | yes |  | 59 |  | 16 | root |
| gobject-sys-0.22.9 |  | linux |  | yes | system-deps, pc:gobject-2.0 | 3,586 | 181 | 153 | root |
| gpu-allocator-0.28.0 |  | linux |  |  |  | 5,572 |  | 244 | root |
| graphene-rs-0.22.8 |  | linux |  |  |  | 5,383 |  | 185 | root |
| graphene-sys-0.22.9 |  | linux |  | yes | system-deps, pc:graphene-gobject-1.0 | 2,281 | 105 | 100 | root |
| group-0.14.0 |  |  |  |  |  | 1,256 |  | 65 | root |
| gsk4-0.11.5 |  | linux |  |  |  | 9,044 |  | 314 | root |
| gsk4-sys-0.11.5 |  | linux |  | yes | system-deps, pc:gtk4 | 3,462 | 210 | 157 | root |
| gtk4-0.11.5 |  | linux |  |  |  | 170,012 |  | 5475 | root |
| gtk4-macros-0.11.5 |  | linux | yes |  |  | 2,216 |  | 100 | root |
| gtk4-sys-0.11.5 |  | linux |  | yes | system-deps, pc:gtk4 links=gtk-4 | 26,067 | 1,298 | 1105 | root |
| half-2.7.1 |  | linux |  |  |  | 8,867 |  | 337 | root |
| harfrust-0.12.0 |  | linux |  |  |  | 34,329 |  | 1526 | root |
| hash32-0.3.1 | F |  |  |  |  | 410 |  | 30 | unaos |
| hashbrown-0.16.1 |  | linux |  |  |  | 24,676 |  | 848 | root |
| hashbrown-0.17.1 |  | linux |  |  |  | 25,236 |  | 874 | root |
| heapless-0.9.3 | F |  |  | yes |  | 20,246 |  | 651 | unaos |
| heck-0.5.0 |  | linux |  |  |  | 864 |  | 44 | root |
| hex-0.4.3 |  | linux |  |  |  | 817 |  | 44 | root |
| hkdf-0.13.0 |  |  |  |  |  | 583 |  | 203 | root |
| hmac-0.13.0 |  |  |  |  |  | 548 |  | 79 | root |
| hybrid-array-0.4.15 |  | linux |  |  |  | 3,883 |  | 145 | root |
| iana-time-zone-0.1.65 |  | linux |  |  |  | 3,099 |  | 180 | root |
| iana-time-zone-haiku-0.1.2 |  |  |  |  | cc | 93 | 67 | 20 | root |
| ignore-0.4.33 |  | linux |  |  |  | 8,902 |  | 324 | root |
| image-0.25.10 |  |  |  |  |  | 37,680 |  | 1387 | root |
| image-webp-0.2.4 |  | linux |  |  |  | 8,670 |  | 317 | root |
| imagesize-0.15.0 |  | linux |  |  |  | 2,766 |  | 118 | root |
| indexmap-2.14.2 |  | linux |  |  |  | 15,647 |  | 522 | root |
| indicatif-0.18.6 |  | linux |  |  |  | 9,604 |  | 346 | root |
| indoc-2.0.7 |  |  | yes |  |  | 1,260 |  | 63 | root |
| inout-0.2.2 |  |  |  |  |  | 893 |  | 47 | root |
| is_terminal_polyfill-1.70.2 |  | linux |  |  |  | 50 |  | 23 | root |
| itoa-1.0.18 |  | linux |  |  |  | 574 |  | 52 | root |
| jni-0.22.4 |  |  |  | yes |  | 18,211 |  | 876 | root |
| jni-macros-0.22.4 |  |  | yes | yes | rustc_version | 8,637 |  | 326 | root |
| jni-sys-0.3.1 |  |  |  | yes |  | 1,501 |  | 65 | root |
| jni-sys-0.4.1 |  |  |  |  |  | 1,413 |  | 66 | root |
| jni-sys-macros-0.4.1 |  |  | yes |  |  | 195 |  | 11 | root |
| jobserver-0.1.35 |  | linux |  |  |  | 2,452 |  | 104 | root |
| js-sys-0.3.106 |  |  |  |  |  | 19,074 |  | 853 | root |
| khronos-egl-6.0.0 |  | linux |  | yes | pkg-config, pc:egl | 3,398 |  | 133 | root |
| khronos_api-3.1.0 |  |  |  |  |  | 108 |  | 6479 | root |
| kurbo-0.13.1 |  | linux |  |  |  | 19,638 |  | 687 | root |
| lazy_static-1.5.1 | K |  |  |  |  | 560 |  | 45 | unaos |
| libadwaita-0.9.2 |  | linux |  |  |  | 56,125 |  | 1802 | root |
| libadwaita-sys-0.9.2 |  | linux |  | yes | system-deps, pc:libadwaita-1 | 8,930 | 300 | 389 | root |
| libc-0.2.190 |  | linux |  | yes |  | 133,623 |  | 4531 | root |
| libloading-0.8.9 |  | linux |  |  |  | 2,897 |  | 124 | root |
| libm-0.2.16 | K | linux |  | yes |  | 19,852 |  | 667 | root, unaos, user-aether, user-stria |
| libredox-0.1.25 |  |  |  |  |  | 1,285 |  | 45 | root |
| libspelling-0.5.0 |  |  |  |  |  | 776 |  | 48 | root |
| libspelling-sys-0.5.0 |  |  |  | yes | system-deps, pc:libspelling-1 links=libspelling | 528 | 51 | 43 | root |
| link-cplusplus-1.0.12 |  |  |  | yes | cc links=cplusplus | 102 | 5 | 24 | root |
| linked_list_allocator-0.10.6 | K |  |  |  |  | 1,767 |  | 92 | unaos |
| linux-raw-sys-0.12.1 |  | linux |  |  |  | 479,901 |  | 16579 | root |
| litrs-1.0.0 |  | linux |  |  |  | 5,215 |  | 205 | root |
| lock_api-0.4.14 | K | linux |  |  |  | 5,425 |  | 204 | root, unaos |
| log-0.4.34 |  | linux |  |  |  | 6,342 |  | 249 | root, orin-xhci-repro, unaos |
| mach2-0.6.0 |  |  |  |  |  | 4,798 |  | 185 | root |
| managed-0.8.0 | F |  |  |  |  | 1,714 |  | 67 | unaos |
| memchr-2.8.3 |  | linux |  |  |  | 15,824 |  | 581 | root |
| memmap2-0.9.12 |  | linux |  |  |  | 4,527 |  | 182 | root |
| memoffset-0.9.1 |  | linux |  |  | autocfg | 1,012 |  | 40 | root |
| miniz_oxide-0.8.9 |  | linux |  |  |  | 6,948 |  | 279 | root |
| miniz_oxide-0.9.1 |  | linux |  |  |  | 7,299 |  | 292 | root |
| mio-1.2.4 |  | linux |  |  |  | 13,942 |  | 501 | root |
| moxcms-0.8.1 |  |  |  |  |  | 42,813 |  | 1529 | root |
| naga-30.0.1 |  | linux |  | yes | cfg_aliases | 119,035 |  | 4663 | root |
| naga-types-30.0.1 |  | linux |  |  |  | 642 |  | 43 | root |
| ndk-0.9.0 |  |  |  |  |  | 9,813 |  | 393 | root |
| ndk-context-0.1.1 |  |  |  |  |  | 100 |  | 7 | root |
| ndk-sys-0.6.0+11769913 |  |  |  |  |  | 104,472 | 91 | 3407 | root |
| noto-sans-mono-bitmap-0.3.2 | K |  |  |  |  | 15,797 |  | 5014 | unaos |
| ntapi-0.4.3 |  |  |  | yes |  | 20,896 |  | 698 | root |
| num-derive-0.4.2 |  |  | yes |  |  | 1,354 |  | 64 | root |
| num-traits-0.2.19 |  | linux |  | yes | autocfg | 8,209 |  | 271 | root |
| num_enum-0.7.6 |  |  |  |  |  | 1,749 |  | 102 | root |
| num_enum_derive-0.7.6 |  |  | yes |  |  | 1,383 |  | 77 | root |
| objc2-0.6.5 |  |  |  | yes |  | 28,918 |  | 1155 | root |
| objc2-app-kit-0.3.2 |  |  |  |  |  | 116,524 |  | 4630 | root |
| objc2-audio-toolbox-0.3.2 |  |  |  |  |  | 28,685 |  | 1326 | root |
| objc2-avf-audio-0.3.2 |  |  |  |  |  | 16,455 |  | 710 | root |
| objc2-cloud-kit-0.3.2 |  |  |  |  |  | 13,579 |  | 562 | root |
| objc2-core-audio-0.3.2 |  |  |  |  |  | 4,617 |  | 259 | root |
| objc2-core-audio-types-0.3.2 |  |  |  |  |  | 3,285 |  | 183 | root |
| objc2-core-data-0.3.2 |  |  |  |  |  | 9,360 |  | 393 | root |
| objc2-core-foundation-0.3.2 |  |  |  |  |  | 40,647 |  | 1492 | root |
| objc2-core-graphics-0.3.2 |  |  |  |  |  | 22,711 |  | 796 | root |
| objc2-core-image-0.3.2 |  |  |  |  |  | 20,048 |  | 854 | root |
| objc2-core-text-0.3.2 |  |  |  |  |  | 18,871 |  | 784 | root |
| objc2-core-video-0.3.2 |  |  |  |  |  | 6,706 |  | 301 | root |
| objc2-encode-4.1.0 |  |  |  |  |  | 2,437 |  | 94 | root |
| objc2-foundation-0.3.2 |  |  |  |  |  | 78,448 |  | 2929 | root |
| objc2-io-kit-0.3.2 |  |  |  |  |  | 53,519 |  | 2678 | root |
| objc2-io-surface-0.3.2 |  |  |  |  |  | 2,305 |  | 95 | root |
| objc2-metal-0.3.2 |  |  |  |  |  | 41,130 |  | 1781 | root |
| objc2-quartz-core-0.3.2 |  |  |  |  |  | 7,109 |  | 265 | root |
| once_cell-1.21.4 |  | linux |  |  |  | 3,950 |  | 151 | root |
| once_cell_polyfill-1.70.2 |  |  |  |  |  | 51 |  | 23 | root |
| option-ext-0.2.0 |  | linux |  |  |  | 91 |  | 23 | root |
| ordered-float-5.5.0 |  | linux |  |  |  | 4,569 |  | 176 | root |
| p256-0.14.0 |  |  |  |  |  | 4,181 |  | 263 | root |
| p384-0.14.0 |  |  |  |  |  | 2,377 |  | 200 | root |
| pango-0.22.9 |  | linux |  |  |  | 10,233 |  | 345 | root |
| pango-sys-0.22.9 |  | linux |  | yes | system-deps, pc:pango | 4,075 | 442 | 193 | root |
| parking-2.2.1 |  | linux |  |  |  | 622 |  | 36 | root |
| parking_lot-0.12.5 |  | linux |  |  |  | 5,257 |  | 213 | root |
| parking_lot_core-0.9.12 |  | linux |  | yes |  | 3,698 |  | 144 | root |
| pico-args-0.5.0 |  | linux |  |  |  | 1,432 |  | 55 | root |
| pin-project-lite-0.2.17 |  | linux |  |  |  | 5,647 |  | 242 | root |
| pkg-config-0.3.34 |  | linux |  |  |  | 1,539 |  | 77 | root |
| png-0.18.1 |  | linux |  |  |  | 13,624 |  | 556 | root |
| pollster-1.0.1 |  | linux |  |  |  | 172 |  | 27 | root |
| poly1305-0.9.1 |  |  |  |  |  | 3,032 |  | 175 | root |
| polycool-0.4.0 |  | linux |  |  |  | 1,448 |  | 80 | root |
| polyval-0.7.3 |  |  |  |  |  | 1,565 |  | 92 | root |
| portable-atomic-1.15.0 |  | linux |  | yes |  | 28,367 |  | 1277 | root |
| portable-atomic-util-0.2.8 |  |  |  | yes |  | 4,903 |  | 210 | root |
| presser-0.3.1 |  | linux |  |  |  | 786 |  | 72 | root |
| primefield-0.14.0 |  |  |  |  |  | 2,501 |  | 100 | root |
| primeorder-0.14.0 |  |  |  |  |  | 2,899 |  | 119 | root |
| proc-macro-crate-3.5.0 |  | linux |  |  |  | 594 |  | 42 | root |
| proc-macro2-1.0.107 | I | linux |  | yes |  | 7,706 |  | 267 | root, orin-xhci-repro, unaos |
| profiling-1.0.18 |  | linux |  |  |  | 558 |  | 44 | root |
| ptr_meta-0.3.2 |  |  |  |  |  | 618 |  | 26 | orin-xhci-repro, unaos |
| ptr_meta_derive-0.3.2 |  |  | yes |  |  | 197 |  | 13 | orin-xhci-repro, unaos |
| pxfm-0.1.30 |  |  |  |  |  | 102,970 |  | 3754 | root |
| qoi-0.4.1 |  |  |  |  |  | 1,978 | 1,478 | 163 | root |
| qt-build-utils-0.9.1 |  |  |  |  |  | 3,776 |  | 200 | root |
| quick-error-2.0.1 |  | linux |  |  |  | 1,379 |  | 64 | root |
| quote-1.0.47 | I | linux |  | yes |  | 3,366 |  | 137 | root, orin-xhci-repro, unaos |
| r-efi-5.3.0 |  |  |  |  |  | 9,081 |  | 289 | root |
| r-efi-6.0.0 |  |  |  |  |  | 9,096 |  | 294 | root |
| rand-0.10.3 |  | linux |  |  |  | 10,365 |  | 434 | root |
| rand_core-0.10.1 |  | linux |  |  |  | 1,371 |  | 75 | root |
| range-alloc-0.1.5 |  |  |  |  |  | 714 |  | 41 | root |
| raw-window-handle-0.6.2 |  | linux |  |  |  | 1,984 |  | 90 | root |
| raw-window-metal-1.1.0 |  |  |  |  |  | 731 |  | 51 | root |
| rayon-1.12.0 |  | linux |  |  |  | 28,849 |  | 906 | root |
| rayon-core-1.13.0 |  | linux |  | yes |  links=rayon-core | 7,406 |  | 284 | root |
| read-fonts-0.41.0 |  | linux |  |  |  | 103,753 |  | 3691 | root |
| redox_syscall-0.5.18 |  |  |  |  |  | 4,670 |  | 155 | root |
| redox_users-0.5.3 |  |  |  |  |  | 1,715 |  | 64 | root |
| regex-1.13.1 |  | linux |  |  |  | 12,130 |  | 720 | root |
| regex-automata-0.4.18 |  | linux |  |  |  | 68,447 |  | 2680 | root |
| regex-syntax-0.8.11 |  | linux |  |  |  | 58,528 |  | 1647 | root |
| renderdoc-sys-1.1.0 |  | linux |  |  |  | 710 |  | 47 | root |
| resvg-0.48.1 |  | linux |  |  |  | 4,762 |  | 220 | root |
| rfc6979-0.6.0 |  |  |  |  |  | 578 |  | 47 | root |
| rgb-0.8.53 |  | linux |  |  |  | 2,585 |  | 93 | root |
| ring-0.17.14 |  | linux |  | yes | cc, nasm on Windows links=ring_core_0_17_14_ | 28,240 | 187,516 | 7614 | root |
| ringbuf-0.5.3 |  | linux |  |  |  | 4,930 |  | 178 | root |
| roxmltree-0.20.0 |  | linux |  |  |  | 6,177 |  | 260 | root |
| roxmltree-0.21.1 |  | linux |  |  |  | 6,345 |  | 268 | root |
| rsa-0.10.0-rc.18 |  |  |  |  |  | 9,306 |  | 400 | root |
| rustc-hash-1.1.0 |  | linux |  |  |  | 148 |  | 25 | root |
| rustc_version-0.4.1 |  | linux |  |  |  | 880 |  | 44 | root |
| rustix-1.1.5 |  | linux |  | yes |  | 72,448 |  | 2339 | root |
| rustls-0.23.46 |  | linux |  | yes |  | 49,591 |  | 1774 | root |
| rustls-pki-types-1.15.1 |  | linux |  |  |  | 4,103 |  | 166 | root |
| rustls-webpki-0.103.15 |  | linux |  |  |  | 10,040 |  | 408 | root |
| rustversion-1.0.23 | K |  | yes | yes |  | 1,478 |  | 80 | root, unaos |
| same-file-1.0.6 |  | linux |  |  |  | 950 |  | 36 | root |
| scopeguard-1.2.0 | K | linux |  |  |  | 624 |  | 36 | root, unaos |
| scratch-1.0.9 |  |  |  | yes |  | 130 |  | 25 | root |
| sec1-0.8.1 |  |  |  |  |  | 1,417 |  | 80 | root |
| semver-1.0.28 |  | linux |  |  |  | 3,031 |  | 131 | root |
| serde-1.0.229 |  | linux |  | yes |  | 17,306 |  | 552 | root |
| serde_core-1.0.229 |  | linux |  | yes |  | 12,150 |  | 387 | root |
| serde_derive-1.0.229 |  | linux | yes |  |  | 8,975 |  | 330 | root |
| serde_json-1.0.154 |  | linux |  | yes |  | 23,380 |  | 748 | root |
| serde_spanned-1.1.2 |  | linux |  |  |  | 374 |  | 35 | root |
| serdect-0.4.3 |  |  |  |  |  | 1,056 |  | 79 | root |
| sha2-0.11.1 |  | linux |  |  |  | 3,036 |  | 139 | root |
| shlex-2.0.1 |  | linux |  |  |  | 840 |  | 58 | root |
| signal-hook-registry-1.4.8 |  | linux |  |  |  | 1,332 |  | 68 | root |
| signature-3.0.0 |  |  |  |  |  | 798 |  | 59 | root |
| simd-adler32-0.3.10 |  | linux |  |  |  | 1,958 |  | 83 | root |
| simd_cesu8-1.2.0 |  |  |  |  | rustc_version | 1,791 |  | 549 | root |
| simdutf8-0.1.5 |  |  |  |  |  | 3,130 |  | 130 | root |
| simplecss-0.2.2 |  | linux |  |  |  | 3,000 |  | 99 | root |
| siphasher-1.0.4 |  | linux |  |  |  | 1,794 |  | 73 | root |
| skrifa-0.44.0 |  | linux |  |  |  | 37,981 |  | 1427 | root |
| slab-0.4.12 |  | linux |  |  |  | 2,609 |  | 80 | root |
| slotmap-1.1.1 |  | linux |  | yes | version_check | 9,373 |  | 296 | root, user-aether |
| smallvec-1.16.2 |  | linux |  |  |  | 4,165 |  | 144 | root |
| smallvec-1.16.3 |  |  |  |  |  | 4,149 |  | 143 | user-aether |
| smoltcp-0.14.0 | F |  |  | yes |  | 60,908 |  | 2151 | unaos |
| socket2-0.6.5 |  | linux |  |  |  | 8,270 |  | 296 | root |
| sourceview5-0.11.2 |  |  |  |  |  | 20,462 |  | 674 | root |
| sourceview5-sys-0.11.2 |  |  |  | yes | system-deps, pc:gtksourceview-5 | 4,589 | 193 | 198 | root |
| spin-0.12.3 | K |  |  |  |  | 5,126 |  | 199 | unaos |
| spin-0.9.9 | K |  |  |  |  | 4,920 |  | 185 | unaos |
| spinning_top-0.2.5 | K |  |  |  |  | 295 |  | 65 | unaos |
| spirv-0.4.0+sdk-1.4.341.0 |  | linux |  |  |  | 5,526 |  | 252 | root |
| stable_deref_trait-1.2.1 | F |  |  |  |  | 202 |  | 25 | unaos |
| static_assertions-1.1.0 |  | linux |  |  |  | 1,133 |  | 65 | root |
| strict-num-0.1.1 |  | linux |  |  |  | 785 |  | 26 | root |
| strsim-0.11.1 |  | linux |  |  |  | 1,473 |  | 55 | root |
| subtle-2.6.1 |  | linux |  |  |  | 1,440 |  | 57 | root |
| svgtypes-0.16.1 |  | linux |  |  |  | 6,105 |  | 219 | root |
| syn-2.0.119 |  | linux |  |  |  | 65,391 |  | 2262 | root |
| syn-3.0.6 | I |  |  |  |  | 66,973 |  | 2319 | orin-xhci-repro, unaos |
| syn-3.0.9 |  | linux |  |  |  | 67,002 |  | 2319 | root |
| sysinfo-0.39.6 |  | linux |  |  |  | 32,611 | 197 | 1104 | root |
| system-deps-7.0.8 |  | linux |  |  |  | 3,252 |  | 145 | root |
| system-deps-9.0.0 |  | linux |  | yes |  | 4,431 |  | 270 | root |
| taffy-0.15.0 |  |  |  |  |  | 30,932 |  | 1333 | user-aether |
| taffy-0.15.1 |  | linux |  |  |  | 31,082 |  | 1341 | root |
| target-lexicon-0.13.5 |  | linux |  | yes |  | 3,281 |  | 122 | root |
| tempfile-3.27.0 |  |  |  |  |  | 4,544 |  | 186 | root |
| termcolor-1.4.1 |  |  |  |  |  | 2,572 |  | 91 | root |
| thiserror-1.0.69 |  |  |  | yes |  | 2,279 |  | 99 | root |
| thiserror-2.0.21 | I | linux |  | yes |  | 2,808 |  | 126 | root, unaos |
| thiserror-impl-1.0.69 |  |  | yes |  |  | 2,051 |  | 82 | root |
| thiserror-impl-2.0.21 | I | linux | yes |  |  | 2,468 |  | 97 | root, unaos |
| tiny-skia-0.12.0 |  | linux |  |  |  | 18,801 |  | 801 | root |
| tiny-skia-path-0.12.0 |  | linux |  |  |  | 7,082 |  | 218 | root |
| tinyvec-1.13.3 |  | linux |  |  |  | 8,172 |  | 269 | root |
| tokio-1.54.1 |  | linux |  |  |  | 148,030 |  | 4963 | root |
| tokio-macros-2.7.2 |  | linux | yes |  |  | 1,558 |  | 66 | root |
| toml-1.1.8+spec-1.1.0 |  | linux |  |  |  | 9,281 |  | 322 | root |
| toml_datetime-1.1.2+spec-1.1.0 |  | linux |  |  |  | 1,398 |  | 72 | root |
| toml_edit-0.25.15+spec-1.1.0 |  | linux |  |  |  | 10,212 |  | 353 | root |
| toml_parser-1.1.5+spec-1.1.0 |  | linux |  |  |  | 7,607 |  | 239 | root |
| toml_writer-1.1.3+spec-1.1.0 |  | linux |  |  |  | 1,134 |  | 74 | root |
| typenum-1.20.1 |  | linux |  |  |  | 40,601 |  | 1205 | root |
| uart_16550-0.9.0 | K |  |  |  |  | 5,841 |  | 256 | unaos |
| ucs2-0.3.3 |  |  |  |  |  | 428 |  | 34 | orin-xhci-repro, unaos |
| uefi-0.41.0 |  |  |  |  |  | 37,459 |  | 1372 | orin-xhci-repro, unaos |
| uefi-macros-0.20.0 |  |  | yes |  |  | 324 |  | 39 | orin-xhci-repro, unaos |
| uefi-raw-0.17.0 |  |  |  |  |  | 11,425 |  | 389 | orin-xhci-repro, unaos |
| uguid-2.2.1 |  |  |  |  |  | 1,138 |  | 65 | orin-xhci-repro, unaos |
| unicode-bidi-0.3.18 |  | linux |  |  |  | 5,814 |  | 262 | root |
| unicode-ident-1.0.26 | I | linux |  |  |  | 2,128 |  | 334 | root, orin-xhci-repro, unaos |
| unicode-script-0.5.8 |  | linux |  |  |  | 4,146 |  | 263 | root |
| unicode-segmentation-1.13.3 |  |  |  |  |  | 8,961 |  | 661 | root |
| unicode-vo-0.1.0 |  | linux |  |  |  | 275 |  | 29 | root |
| unicode-width-0.1.14 |  |  |  |  |  | 22,765 |  | 2207 | root |
| unicode-width-0.2.2 |  | linux |  |  |  | 23,920 |  | 2318 | root |
| unit-prefix-0.5.2 |  | linux |  |  |  | 778 |  | 29 | root |
| universal-hash-0.6.1 |  |  |  |  |  | 157 |  | 26 | root |
| untrusted-0.9.0 |  | linux |  |  |  | 536 |  | 44 | root |
| usvg-0.48.1 |  | linux |  |  |  | 19,373 |  | 660 | root |
| utf8parse-0.2.2 |  | linux |  |  |  | 263 |  | 35 | root |
| version-compare-0.2.1 |  | linux |  |  |  | 1,826 |  | 64 | root |
| version_check-0.9.5 |  | linux |  |  |  | 1,242 |  | 60 | root, user-aether |
| volatile-0.4.6 | K |  |  |  |  | 896 |  | 48 | unaos |
| volatile-0.6.1 | K |  |  |  |  | 1,578 |  | 76 | unaos |
| walkdir-2.5.0 |  | linux |  |  |  | 3,181 | 25 | 112 | root |
| wasi-0.11.1+wasi-snapshot-preview1 |  |  |  |  |  | 2,413 |  | 130 | root |
| wasip2-1.0.4+wasi-0.2.12 |  |  |  |  |  | 18,797 |  | 1188 | root |
| wasm-bindgen-0.2.129 |  |  |  | yes |  | 8,226 |  | 291 | root |
| wasm-bindgen-futures-0.4.79 |  |  |  |  |  | 235 |  | 33 | root |
| wasm-bindgen-macro-0.2.129 |  |  | yes |  |  | 75 |  | 27 | root |
| wasm-bindgen-macro-support-0.2.129 |  |  |  |  |  | 12,743 |  | 528 | root |
| wasm-bindgen-shared-0.2.129 |  |  |  | yes |  links=wasm_bindgen | 685 |  | 38 | root |
| wayland-sys-0.31.11 |  | linux |  | yes | pkg-config, pc:wayland-client, pc:wayland-cursor, pc:wayland-egl, pc:wayland-server | 766 |  | 39 | root |
| web-sys-0.3.106 |  |  |  |  |  | 227,268 |  | 11157 | root |
| web-time-1.1.0 |  |  |  |  |  | 777 |  | 66 | root |
| weezl-0.1.12 |  | linux |  |  |  | 3,826 |  | 174 | root |
| wgpu-30.0.1 |  | linux |  | yes | cfg_aliases | 39,947 |  | 1795 | root |
| wgpu-core-30.0.1 |  | linux |  | yes | cfg_aliases | 51,703 |  | 1923 | root |
| wgpu-core-deps-apple-30.0.1 |  |  |  |  |  | 3 |  | 40 | root |
| wgpu-core-deps-emscripten-30.0.1 |  |  |  |  |  | 3 |  | 35 | root |
| wgpu-core-deps-windows-linux-android-30.0.1 |  | linux |  |  |  | 3 |  | 42 | root |
| wgpu-hal-30.0.1 |  | linux |  | yes | cfg_aliases | 55,281 |  | 2215 | root |
| wgpu-naga-bridge-30.0.1 |  | linux |  |  |  | 326 |  | 33 | root |
| wgpu-types-30.0.1 |  | linux |  |  |  | 15,579 |  | 651 | root |
| which-8.0.6 |  |  |  |  |  | 2,709 |  | 122 | root |
| winapi-0.3.9 |  |  |  | yes |  | 180,148 |  | 6816 | root |
| winapi-i686-pc-windows-gnu-0.4.0 |  |  |  | yes |  | 25 |  | 49896 | root |
| winapi-util-0.1.11 |  |  |  |  |  | 1,015 |  | 46 | root |
| winapi-x86_64-pc-windows-gnu-0.4.0 |  |  |  | yes |  | 25 |  | 52073 | root |
| windows-0.62.2 |  |  |  |  |  | 1,834,672 |  | 111614 | root |
| windows-collections-0.3.2 |  |  |  |  |  | 2,372 |  | 100 | root |
| windows-core-0.62.2 |  |  |  |  |  | 4,115 |  | 151 | root |
| windows-future-0.3.2 |  |  |  |  |  | 3,234 |  | 133 | root |
| windows-implement-0.60.2 |  |  | yes |  |  | 1,141 |  | 56 | root |
| windows-interface-0.59.3 |  |  | yes |  |  | 762 |  | 43 | root |
| windows-link-0.2.1 |  |  |  |  |  | 39 |  | 17 | root |
| windows-numerics-0.3.1 |  |  |  |  |  | 1,193 |  | 49 | root |
| windows-result-0.4.1 |  |  |  |  |  | 891 |  | 44 | root |
| windows-strings-0.5.1 |  |  |  |  |  | 1,366 |  | 56 | root |
| windows-sys-0.52.0 |  |  |  |  |  | 384,514 |  | 21057 | root |
| windows-sys-0.61.2 |  |  |  |  |  | 334,283 |  | 17786 | root |
| windows-targets-0.52.6 |  |  |  |  |  | 55 |  | 20 | root |
| windows-threading-0.2.1 |  |  |  |  |  | 284 |  | 28 | root |
| windows_aarch64_gnullvm-0.52.6 |  |  |  | yes |  | 9 |  | 3802 | root |
| windows_aarch64_msvc-0.52.6 |  |  |  | yes |  | 9 |  | 5104 | root |
| windows_i686_gnu-0.52.6 |  |  |  | yes |  | 9 |  | 12911 | root |
| windows_i686_gnullvm-0.52.6 |  |  |  | yes |  | 9 |  | 4005 | root |
| windows_i686_msvc-0.52.6 |  |  |  | yes |  | 9 |  | 5444 | root |
| windows_x86_64_gnu-0.52.6 |  |  |  | yes |  | 9 |  | 12413 | root |
| windows_x86_64_gnullvm-0.52.6 |  |  |  | yes |  | 9 |  | 3802 | root |
| windows_x86_64_msvc-0.52.6 |  |  |  | yes |  | 9 |  | 5104 | root |
| winnow-1.0.4 |  | linux |  |  |  | 46,278 |  | 1323 | root |
| wit-bindgen-0.57.1 |  |  |  | yes |  | 5,920 | 22 | 281 | root |
| wnaf-0.14.1 |  |  |  |  |  | 718 |  | 47 | root |
| x25519-dalek-3.0.0 |  |  |  |  |  | 760 |  | 144 | root |
| x86_64-0.15.5 | K |  |  |  |  | 12,937 |  | 501 | unaos |
| xmas-elf-0.10.0 |  |  |  |  |  | 2,200 |  | 71 | unaos |
| xml-rs-0.8.29 |  |  |  |  |  | 6,885 |  | 255 | root |
| xmlwriter-0.1.0 |  | linux |  |  |  | 1,116 |  | 30 | root |
| zero-0.1.3 |  |  |  |  |  | 354 |  | 14 | unaos |
| zerocopy-0.8.59 |  | linux |  | yes |  | 31,133 |  | 1676 | root |
| zerocopy-derive-0.8.59 |  | linux | yes |  |  | 44,600 |  | 1903 | root |
| zeroize-1.9.0 |  | linux |  |  |  | 1,811 |  | 82 | root |
| zlib-rs-0.6.8 |  |  |  |  |  | 17,812 |  | 774 | root |
| zmij-1.0.23 |  | linux |  | yes |  | 2,373 |  | 106 | root |
| zune-core-0.5.3 |  | linux |  |  |  | 3,206 |  | 123 | root |
| zune-jpeg-0.5.15 |  | linux |  |  |  | 9,737 |  | 368 | root |
