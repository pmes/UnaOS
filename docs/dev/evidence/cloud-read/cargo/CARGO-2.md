# CARGO-2: the kernel's build without cargo, run by a program of ours

Branch `exec-rmbp-cargo`, 2026-12-31. Follows CARGO-1.md. `R` is the pinned Rust source, nightly-2026-10-26; `C` is `R/src/tools/cargo`. "Test kernel" is a Linux program (ptrace) that answers UnaOS's calls. **Nothing here has run on UnaOS itself.**

| | State |
| --- | --- |
| Our runner builds the aarch64 kernel on Linux, 42 rustc | the same bytes as cargo's, in two different pairs of folders |
| The runner for `x86_64-` and `aarch64-unknown-unaos` | builds and links; 121 and 113 KB |
| The runner on the test kernel, with the rustc for UnaOS that has no LLVM | @TK@ |
| Those files against the released rustc's | the same, once two named causes are taken out (section 2) |
| Lists | 32: the kernels (aarch64, x86_64, Pi 4), both bootloaders, user_blob, the x86 `hello.bin` and 25 ELF programs of ring 3 |
| Machine code by a rustc on UnaOS | NOT RUN: needs LLVM |

## 1. THE RUNNER

`unaos/crates/user-rustc-list`, one source for UnaOS and Linux, std and our own SHA-256:

```
rustc-list <rustc> <list> <source root> <output root> [<how many>]
```

It starts one rustc per record, in order, with the record's folder and environment, stops at the first failure with the line's number, and passes on what rustc prints. It prints the time of each, the count, and size and SHA-256 of each result. It is not a build system: it runs everything every time.

The list (`main.rs` describes the records) has two roots, `{SRC}` and `{OUT}`. `rustc-list.py make` writes it with cargo, `gather` copies what it reads.

- **Same bytes in any folder** needs `--remap-path-prefix`, which the lists have: for each root, the folder it had where the list was made. Those four paths are the only ones of that machine in a list, and rustc never opens them; it writes them into the program in place of the real ones, as cargo's build does. Runs in two pairs of folders gave `dc72b267ab59...`, cargo's own, in 148 s and 156 s.
- **In parallel** (not written): every record names the records whose results it reads, so a `-j` needs only to start what is ready. It must also share out rustc's own threads, which cargo does with a jobserver.
- rustc writes its `.d` file before it makes the output folder, so the runner makes the folder, as cargo does.

## 2. rustc FOR UnaOS, STARTED BY THE RUNNER

On the test kernel, with the rustc of `rustctarget/keep`: no LLVM, not optimised, one record after the other. The list's lines with `--emit=metadata` in place of the link, so types and borrows are checked, and no machine code is made.

| | rustc for UnaOS, test kernel | released rustc, Linux |
| --- | --- | --- |
| core | 649 s | 19 s |
| compiler_builtins | 111 s | 2 s |
| alloc | 130 s | 4 s |
| the 37 other library crates | 843 s together | |
| the kernel crate | @TKRN@ | 49 s |

The newer test kernel (`native/testkernel`) stopped the first run after core was written, since it lacks call 98, mapping a file.

**Every byte that differs from the released rustc has a cause:**

1. **Two variables missing when that rustc was built**: `CFG_DEFAULT_NEXT_SOLVER_GLOBALLY` and `CFG_DEFAULT_POLONIUS_NEXT`, which `R/src/bootstrap/src/core/build_steps/compile.rs:1373-1377` sets for a nightly. `rustctarget/env.sh` runs cargo itself and does not. So that rustc uses the old trait solver. `libcore.rmeta` is 1,776 bytes shorter. Proof: the released rustc with `-Znext-solver=coherence -Zpolonius=off` writes the same 52,096,094 bytes.
2. **A slip in Rust**: `R/compiler/rustc_attr_parsing/src/attributes/doc.rs:432` keeps the names of `doc(auto_cfg(hide(..)))` in an `FxHashSet<Symbol>`, and line 488 walks it in hash order. The order depends on how many names the compiler knows, and our tree adds `unaos`. In alloc three names come in another order; 11 crates that use alloc have its hash. Proof: the released rustc with one more name (`--check-cfg 'cfg(target_os, values("unaos"))'`) writes our alloc. An `FxIndexSet` would keep the order of the source, which the released rustc happens to write. Not changed here: it is for `unaos/rustc`, and worth a report upstream.

With both conditions given to the released rustc, @SAME@.

Ruled out: the folders, the number of threads, the host. A stage 1 of our tree on Linux writes alloc's names in our order too. It is no yardstick for whole files: its version ends in "(built from a source tarball)", which is in every file.

## 3. THE LISTS

In `unaos/cargo/lists`, each made with the arguments of `unaos/arroyo`. `L` is rustc for the target, `H` for the host.

| List | L | H | Source read | Run by the runner on Linux |
| --- | --- | --- | --- | --- |
@LISTS@

- **user_blob.bin needs no objcopy.** `-C link-arg=--oformat=binary` makes rust-lld write the flat file itself. For all four programs of the crate (51, 128, 74 and 4,076 bytes) it is byte for byte what `llvm-objcopy -O binary --only-section=.text` gives; the linker script already drops everything else. `user-blob.list` is made so. For the Pi 4 kernel's list, `user_blob` goes to `{SRC}/UnaOS/unaos/target/user_blob.bin` first.
- `kernel8.img` is the Pi 4 kernel after `llvm-objcopy -O binary`. Whether the linker's flat file is equal there was not tried.
- What arroyo does to the ring-3 programs after the link, stripping, resources and symbol files, is not in the lists.
- Not made: the feature variants of `user-vug`, the Jetson kernels, the bootloader with features. The same command makes them.
- A list is of one commit: the kernels have `UNAOS_GIT_SHA` in them, and a new crate or feature needs a new list.
- `user-holocron` for x86_64 is built by arroyo (4586) but has no row in its check table (6396).

**The bootloader is not reproducible, with cargo either.** lld writes the time into an EFI file, and a debug id that comes from the name of rustc's temporary folder. The same link twice: 10 to 12 of 108,544 bytes differ. With `-C link-arg=/Brepro -C link-arg=/DEBUG:NONE`: none. With `/Brepro` alone: 20. Both lists run here to the end, on a machine that did not make them; equal bytes can only be shown with those flags, which are the kernel seat's to decide.

**The two bootloaders were made on another machine**, by these lines. Here cargo stops at `r-efi-alloc 2.1.0`, which is not in this machine's registry, and nothing was downloaded. The bootloader does not name it: std's own `Cargo.toml` does, for UEFI, and cargo wants every package of std's lock file for the target there, even if `-Z build-std` leaves std out. On a **Linux** machine whose cargo has built the bootloaders before (one procedural macro is in the list by its file name, `.so` on Linux and `.dylib` on macOS), at the top of the repository:

```
export RUSTUP_TOOLCHAIN=nightly-2026-10-26; unset RUSTFLAGS
for a in x86_64 aarch64; do
  unaos/cargo/rustc-list.py make unaos/cargo/lists/bootloader-$a.list <empty scratch folder>/$a unaos/crates/bootloader --target $a-unknown-uefi -Z build-std=core,compiler_builtins,alloc -Z build-std-features=compiler-builtins-mem
done
git add unaos/cargo/lists/bootloader-x86_64.list unaos/cargo/lists/bootloader-aarch64.list
```

`<empty scratch folder>/x86_64` and `/aarch64` must not exist yet, and can go afterwards. These are the arguments of `builder/src/main.rs:1231` and `unaos/arroyo:4898`, without the features of `UNAOS_IVB` and `BOOTLOADER_FEATURES`. The two lists are all there is to commit.

To see that a list gives cargo's bytes, once for each:

```
CARGO_TARGET_DIR=<scratch>/runner cargo build --release --offline --manifest-path unaos/crates/user-rustc-list/Cargo.toml
unaos/cargo/rustc-list.py gather <scratch>/sources unaos/cargo/lists/bootloader-*.list
<scratch>/runner/release/rustc-list "$(rustc --print sysroot)/bin/rustc" unaos/cargo/lists/bootloader-x86_64.list <scratch>/sources <scratch>/out
```

For every list but the bootloaders', the last SHA-256 printed is to be the one in the list's line `# cargo made`.

## 4. WHAT IS TO BE BROUGHT ALONG

A UnaOS machine without a network needs one folder, `{SRC}`. `unaos/cargo/rustc-list.py gather <folder> <list>...` makes it on a machine that has built the same thing once; nothing is downloaded. It has:

- `crates/<name>-<version>`: the packages below, unpacked, as cargo keeps them. `Cargo.toml` and `.crate` files are not read;
- `rust-src/library`: the `rust-src` part of the toolchain, 83 MB on the disk;
- `UnaOS`: this repository's files under `unaos` and `libs`.

For the aarch64 kernel that is about 200 MB on the disk. rustc reads 40.6 MB of it.

| | Packages | Files | Bytes |
| --- | --- | --- | --- |
| kernel, aarch64 and Pi 4 | 12 | 4,054 | 5,998,182 |
| kernel, x86_64 | 26 | 4,566 | 10,487,157 |
| bootloaders | 18 (aarch64: 17, no font8x8) | 658 | 6,012,202 |
| ring-3 programs | 5 | 280 | 2,761,543 |
| all | 44 | 5,361 | 18,362,266 |

| Package | Version | Files | Bytes | Licence | aarch64 | x86_64 | bootloader | ring 3 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| bit_field | 0.10.3 | 15 | 49,220 | Apache-2.0 OR MIT |  | x | x |  |
| bitflags | 1.3.2 | 39 | 96,177 | MIT OR Apache-2.0 |  | x |  |  |
| bitflags | 2.13.2 | 65 | 246,063 | MIT OR Apache-2.0 |  | x | x |  |
| byteorder | 1.5.0 | 15 | 185,495 | Unlicense OR MIT |  | x |  |  |
| cfg-if | 1.0.5 | 15 | 26,441 | MIT OR Apache-2.0 | x | x | x |  |
| const_fn | 0.4.12 | 16 | 49,153 | Apache-2.0 OR MIT |  | x |  |  |
| fdt | 0.1.5 | 25 | 101,542 | MPL-2.0 | x | x |  |  |
| font8x8 | 0.3.1 | 24 | 288,456 | MIT | x | x | x | x |
| hash32 | 0.3.1 | 17 | 28,316 | MIT OR Apache-2.0 |  | x |  |  |
| heapless | 0.9.3 | 54 | 661,409 | MIT OR Apache-2.0 |  | x |  |  |
| lazy_static | 1.5.1 | 22 | 43,162 | MIT OR Apache-2.0 | x | x |  |  |
| libm | 0.2.16 | 156 | 668,247 | MIT |  |  |  | x |
| linked_list_allocator | 0.10.6 | 16 | 92,776 | Apache-2.0 OR MIT | x | x |  |  |
| lock_api | 0.4.14 | 11 | 207,640 | MIT OR Apache-2.0 | x | x |  |  |
| log | 0.4.34 | 24 | 252,098 | MIT OR Apache-2.0 |  |  | x |  |
| managed | 0.8.0 | 14 | 67,148 | 0BSD |  | x |  |  |
| noto-sans-mono-bitmap | 0.3.2 | 3849 | 4,673,992 | MIT | x | x |  |  |
| proc-macro2 | 1.0.107 | 34 | 270,290 | MIT OR Apache-2.0 |  |  | x |  |
| ptr_meta | 0.3.2 | 10 | 25,615 | MIT |  |  | x |  |
| ptr_meta_derive | 0.3.2 | 9 | 12,036 | MIT |  |  | x |  |
| quote | 1.0.47 | 36 | 136,867 | MIT OR Apache-2.0 |  |  | x |  |
| rustversion | 1.0.23 | 40 | 78,162 | MIT OR Apache-2.0 |  | x |  |  |
| scopeguard | 1.2.0 | 12 | 35,545 | MIT OR Apache-2.0 | x | x |  |  |
| slotmap | 1.1.1 | 20 | 301,299 | Zlib |  |  |  | x |
| smallvec | 1.16.3 | 12 | 145,191 | MIT OR Apache-2.0 |  |  |  | x |
| smoltcp | 0.14.0 | 135 | 2,189,657 | 0BSD |  | x |  |  |
| spin | 0.12.3 | 23 | 200,894 | MIT | x | x |  |  |
| spin | 0.9.9 | 24 | 187,273 | MIT | x | x |  |  |
| spinning_top | 0.2.5 | 13 | 65,100 | MIT OR Apache-2.0 | x | x |  |  |
| stable_deref_trait | 1.2.1 | 10 | 24,355 | MIT OR Apache-2.0 |  | x |  |  |
| syn | 3.0.6 | 105 | 2,364,467 | MIT OR Apache-2.0 |  |  | x |  |
| taffy | 0.15.0 | 68 | 1,358,350 | MIT |  |  |  | x |
| uart_16550 | 0.9.0 | 29 | 258,651 | MIT OR Apache-2.0 |  | x |  |  |
| ucs2 | 0.3.3 | 14 | 33,539 | MPL-2.0 |  |  | x |  |
| uefi | 0.41.0 | 129 | 1,392,523 | MIT OR Apache-2.0 |  |  | x |  |
| uefi-macros | 0.20.0 | 28 | 36,158 | MIT OR Apache-2.0 |  |  | x |  |
| uefi-raw | 0.17.0 | 75 | 390,781 | MIT OR Apache-2.0 |  |  | x |  |
| uguid | 2.2.1 | 23 | 63,467 | MIT OR Apache-2.0 |  |  | x |  |
| unicode-ident | 1.0.26 | 27 | 339,897 | (MIT OR Apache-2.0) AND Unicode-3.0 |  |  | x |  |
| volatile | 0.4.6 | 12 | 47,628 | MIT OR Apache-2.0 |  | x |  |  |
| volatile | 0.6.1 | 20 | 75,361 | MIT OR Apache-2.0 | x | x |  |  |
| x86_64 | 0.15.5 | 51 | 507,541 | MIT OR Apache-2.0 |  | x |  |  |
| xmas-elf | 0.10.0 | 16 | 70,996 | Apache-2.0 OR MIT |  |  | x |  |
| zero | 0.1.3 | 9 | 13,288 | Apache-2.0 OR MIT |  |  | x |  |
All are permissive but two: **fdt and ucs2 are MPL-2.0**, which asks that their own files stay under it and that their source is offered. noto-sans-mono-bitmap is MIT and says that the font in it is under the SIL Open Font License. **taffy has no licence file in its package**, only the word MIT in its `Cargo.toml`, so its text would have to be added.

## 5. THE SHAPES OF THE THREE KERNEL ASKS

**(a) "Is this file mine": two bits in `FileStat`, no change of size.**

- Who asks: only gix-sec (`R/vendor/gix-sec-0.16.0/src/identity.rs`, `is_path_owned_by_current_user`), called by `R/vendor/gix-0.90.0/src/open/repository.rs:113`, `167`, `400`. It decides how far a git repository's own configuration is trusted. cargo gets there from `C/src/ops/cargo_package/vcs.rs:55` and `C/src/sources/path.rs:835`. For its git dependencies cargo states full trust itself (`C/src/sources/git/oxide.rs:277`), and it turns the check in libgit2 off (`C/src/bin/cargo/main.rs:387`). Nothing breaks without it: our gix-sec answers "not mine".
- What there is: `SYS_WHOAMI` (61) has a numeric user id, but a file's owner is a principal, as text: UnaFS's attribute `owner`, compared as text in `fs/vfs.rs:1683`. It can be `kernel`, `system` or a program. A numeric owner would be an invention.
- The ask: `STAT_HAS_OWNER` (the file has an owner) and `STAT_OWNED` (it is the caller's principal) in `flags`, from calls 104 and 105. Neither: not known, as on FAT, and we answer "not mine". A grant is not ownership.

**Taken by the kernel seat as written**: 87 is `SYS_FILE_RENAME_NEW`, 88 `SYS_CONSOLE_SIZE` with `ENOTTY`, and the flags are 16 and 32. std has them, and cargo uses the first and third since 71d7603883: `cargo-util-terminal` asks `terminal_size()`, gix-sec `is_owned()`. Type-checked for x86_64-unknown-unaos with the stand-ins of CARGO-1.md; in no kernel yet. No crate in the graph asks for the host name. `terminal_size` 0.4.4, by which clap asks, has no UnaOS lines, so help text is wrapped at clap's default.

**(b) A rename that fails if the target exists: a new call.** The name proposed is `SYS_FILE_RENAME_NEW`.

- 113 has four arguments, and the x86 convention has four registers: a flag does not fit. The new call has the same four.
- `EEXIST` if anything has the new name, and then nothing has changed. Otherwise 113's errors. The check and the rename are one step against every other call that makes a name in that folder.
- In std it is `std::fs::rename_noreplace` (unstable, issue 161427, `R/library/std/src/fs.rs:3223`), which std has for UnaOS by call 87.
- **No caller**: a search of cargo, its vendored crates and the compiler finds none. tempfile's `persist_noclobber` is called by its own tests only; gix-lock, gix-odb and gix-pack use `persist`, which replaces, and that is 113. It is the last of the three.

**(c) The console's width and height: a query on a handle, and no notice of a change.**

- cargo asks again at every drawing of its progress bar (`C/src/util/progress.rs:257`, `266`, `314`), on Unix by `TIOCGWINSZ` on standard error, on Windows by `GetConsoleScreenBufferInfo` (`C/crates/cargo-util-terminal/src/shell.rs:639-722`). It has no handler of SIGWINCH. It uses the columns only; clap asks for both.
- The ask: `SYS_CONSOLE_SIZE(handle)`, columns in the low 32 bits, rows in the high; 0 is "not known", as for a serial line. It must work on handles 1 and 2. For a pipe, a file or a socket an error: `ENOTTY` is not in una-abi yet and says it best; `ENOTSUP` is there. `EBADF` for no such handle.
- Without it cargo builds, and shows no progress bar unless `term.progress.width` is set.

**arroyo as a native Rust program**: section 6 of CARGO-1.md shows nothing against it. The lanes that build start programs, move files and check bytes, and `builder/src/vm_image.rs` already makes a disk image without outside tools. It still leaves: cargo and rustc; git, for the build's id and the source archive; llvm-nm, llvm-objcopy and llvm-strip, or our own code that reads and writes ELF; code for FAT, partition tables and gzip; HTTPS for the downloads. The lanes for tests, QEMU and the self-build were not read for this.
