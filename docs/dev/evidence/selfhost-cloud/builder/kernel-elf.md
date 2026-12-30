# The kernel ELF that steps 7 and 9 were measured on

Built once, 2026-12-30, never started, not in the tree.

- tree: 5201ba8f4 (its kernel source is 4ddd9daaa's), nightly-2026-10-26
- size 27,693,288 bytes, sha256 d6be98aeef4ff558a3798d63e411f7f61e50358e1b5962be395b16a99d502aa7
- folder: unaos/crates/kernel
- environment: `set -a; . unaos/scripts/image-line.env; set +a` with UNAOS_WIFI_FW_PATH=/nonexistent (the kernel does not
  read it), UNAOS_GIT_SHA not set, CARGO_INCREMENTAL=0,
  `RUSTFLAGS="-C panic=abort -C force-frame-pointers=yes"`
- CARGO_HOME: the unpacked VENDOR.TGZ and nothing else; no network
- command, as the builder itself starts it, with `--offline --locked` added:

      cargo build --release --target ../../x86_64-unaos.json \
        -Z build-std=core,compiler_builtins,alloc \
        -Z build-std-features=compiler-builtins-mem -Z json-target-spec \
        --features "$(cat ../../builder/recorded/image-line.features)" --offline --locked

UNAOS_GIT_SHA and the source's path are in the image, so another checkout gets other bytes; what is measured (62 of 62
features, 33,338 symbols, the instruction boundaries) does not hang on them.

To ask it again: `UNAOS_KERNEL_ELF=<file> cargo test -p unaos-builder kernel_gates entry_check` in unaos/, with the loader
beside it at EFI/BOOT/BOOTX64.EFI. For the entry gate on the 17 programs as
they are staged: UNAOS_STAGED_ELFS=<file>:<file>:... (UNAOS_ELF_OUT, for strip and symbols, wants them as linked.)

## Again, on the tree joined with unite

- tree: 64d4ca9e5, same folder, environment and command; CARGO_HOME: the pack of 78 crates and nothing else
- sha256 bff048b70534a1dc31321c4fe63d8df2da8238f36409fda433384b6b2457fc17; 4 min 55 s on 2 jobs
- the gates' tests on it: as on the first, all green
