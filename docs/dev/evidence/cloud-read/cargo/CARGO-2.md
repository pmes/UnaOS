# CARGO-2: the kernel's build without cargo, run by a program of ours

Branch `exec-rmbp-cargo`, 2026-12-31. Follows CARGO-1.md. `R` is the pinned Rust source, nightly-2026-10-26; `C` is `R/src/tools/cargo`. "Test kernel" is a Linux program (ptrace) that answers UnaOS's calls. **Nothing here has run on UnaOS itself.**

| | State |
| --- | --- |
| Our runner builds the aarch64 kernel on Linux, 42 rustc | the same bytes as cargo's, in two different pairs of folders |
| The runner for `x86_64-` and `aarch64-unknown-unaos` | builds and links; 121 and 113 KB |
| The runner on the test kernel, with the rustc for UnaOS that has no LLVM | type-checks all 41 crates of the aarch64 kernel's list, 232 s |
| Those files against the released rustc's | the same, once one named cause is taken out (section 2) |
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

On the test kernel, with the rustc of `rustctarget/keep` (sha256 `39e778cff6ea...`, built at d6e6a272d3): no LLVM, optimised at level 1. The lines of the aarch64 kernel's list with `--emit=metadata`, so types and borrows are checked and no machine code is made. **All 41 crates pass, the kernel's own among them, in 232 s.**

| | rustc for UnaOS, test kernel | released rustc, Linux |
| --- | --- | --- |
| core | 48.5 s | 14.7 s |
| compiler_builtins | 7.0 s | 1.7 s |
| alloc | 9.1 s | 3.1 s |
| the kernel crate | 110.3 s | 40.4 s |
| all 41 | 232 s | 78 s |

(The unoptimised build before it needed 649 s for core.) Call 98, mapping a file, must be there: `native/testkernel` lacks it, and rustc stops after it has written core.

**The files against the released rustc's.** Without conditions none of the 41 is the same, and the cause is one: the order of the names in `doc(auto_cfg(hide(..)))`. Rust keeps them in a hash set of symbols (`R/compiler/rustc_attr_parsing/src/attributes/doc.rs:432`, `488`), so the order depends on how many names the compiler knows. `unaos/rustc` now keeps the order of the source. In core the released order is another one: 2 bytes of 52,097,870 differ, and the 16 of the crate's hash, which every crate that uses core carries on. Proof: with two names swapped in a copy of core's `lib.rs`, so that both orders are one, **41 of 41 files are the same byte for byte**.

Without the change core agrees and alloc does not, as our tree knows one name more. So no choice gives the released files in both, and the yardstick is a rustc from our own tree on Linux (section 6).

A second cause is gone: the first rustc in `keep` had been built without `CFG_DEFAULT_NEXT_SOLVER_GLOBALLY` and `CFG_DEFAULT_POLONIUS_NEXT`, which bootstrap sets for a nightly (`R/src/bootstrap/src/core/build_steps/compile.rs:1373-1377`), and used the old trait solver.

Ruled out by experiment: the folders, the number of threads, the host. The version text does matter: it is in each file and in each crate's id.

## 3. THE LISTS

In `unaos/cargo/lists`, each made with the arguments of `unaos/arroyo`. `L` is rustc for the target, `H` for the host.

| List | L | H | Source read | Our runner on Linux, against cargo's bytes |
| --- | --- | --- | --- | --- |
| bootloader-aarch64 | 16 | 6 | 915 files, 21.3 MB | same, 57 s |
| bootloader-x86_64 | 17 | 6 | 973 files, 21.8 MB | same, 54 s |
| kernel-aarch64 | 42 | 0 | 2,000 files, 40.6 MB | same, 275 s |
| kernel-pi4 | 42 | 0 | 2,019 files, 43.2 MB | same, 312 s |
| kernel-x86_64 | 52 | 2 | 2,203 files, 47.9 MB | same, 294 s |
| user-abiprobe-x86_64 | 4 | 0 | 602 files, 16.3 MB | same, 24 s |
| user-aether-aarch64 | 31 | 0 | 1,206 files, 27.6 MB | same, 163 s |
| user-aether-x86_64 | 31 | 0 | 1,261 files, 28.0 MB | same, 160 s |
| user-big-x86_64 | 5 | 0 | 688 files, 18.5 MB | same, 21 s |
| user-blob | 7 | 0 | 550 files, 15.9 MB | same, 19 s |
| user-blob-x86-x86_64 | 4 | 0 | 602 files, 16.3 MB | same, 22 s |
| user-diag-x86_64 | 11 | 0 | 803 files, 19.6 MB | same, 49 s |
| user-elf-aarch64 | 4 | 0 | 547 files, 15.9 MB | same, 32 s |
| user-holocron-aarch64 | 10 | 0 | 738 files, 19.1 MB | same, 41 s |
| user-holocron-x86_64 | 10 | 0 | 793 files, 19.5 MB | same, 27 s |
| user-lumen-aarch64 | 14 | 0 | 798 files, 20.6 MB | same, 58 s |
| user-lumen-x86_64 | 14 | 0 | 853 files, 21.0 MB | same, 53 s |
| user-micring3-x86_64 | 4 | 0 | 602 files, 16.3 MB | same, 24 s |
| user-midden-aarch64 | 15 | 0 | 793 files, 20.7 MB | same, 57 s |
| user-midden-x86_64 | 15 | 0 | 848 files, 21.1 MB | same, 53 s |
| user-net-x86_64 | 10 | 0 | 795 files, 19.5 MB | same, 31 s |
| user-prefs-x86_64 | 4 | 0 | 602 files, 16.3 MB | same, 20 s |
| user-pulse-aarch64 | 4 | 0 | 547 files, 15.9 MB | same, 21 s |
| user-pulse-x86_64 | 4 | 0 | 602 files, 16.3 MB | same, 19 s |
| user-stat-aarch64 | 4 | 0 | 547 files, 15.9 MB | same, 20 s |
| user-stat-x86_64 | 4 | 0 | 602 files, 16.3 MB | same, 19 s |
| user-stria-aarch64 | 16 | 0 | 840 files, 22.0 MB | same, 62 s |
| user-stria-x86_64 | 16 | 0 | 895 files, 22.4 MB | same, 62 s |
| user-una-aarch64 | 23 | 0 | 869 files, 21.8 MB | same, 70 s |
| user-una-x86_64 | 23 | 0 | 924 files, 22.2 MB | same, 74 s |
| user-vug-aarch64 | 4 | 0 | 547 files, 16.1 MB | same, 19 s |
| user-vug-x86_64 | 4 | 0 | 602 files, 16.5 MB | same, 22 s |

- **user_blob.bin needs no objcopy.** `-C link-arg=--oformat=binary` makes rust-lld write the flat file itself. For all four programs of the crate (51, 128, 74 and 4,076 bytes) it is byte for byte what `llvm-objcopy -O binary --only-section=.text` gives; the linker script already drops everything else. `user-blob.list` is made so. For the Pi 4 kernel's list, `user_blob` goes to `{SRC}/UnaOS/unaos/target/user_blob.bin` first.
- `kernel8.img` is the Pi 4 kernel after `llvm-objcopy -O binary`. Whether the linker's flat file is equal there was not tried.
- What arroyo does to the ring-3 programs after the link, stripping, resources and symbol files, is not in the lists.
- Not made: the feature variants of `user-vug`, the Jetson kernels, the bootloader with features. The same command makes them.
- A list is of one commit: the kernels have `UNAOS_GIT_SHA` in them, and a new crate or feature needs a new list.
- `user-holocron` for x86_64 is built by arroyo (4586) but has no row in its check table (6396).

**The bootloader was not reproducible, with cargo either.** lld wrote the time into the EFI file, and a debug id that comes from the name of rustc's temporary folder: 10 to 12 of 108,544 bytes from one link to the next. The kernel seat put `/Brepro` and `/DEBUG:NONE` into `unaos/crates/bootloader/.cargo/config.toml` (`/Brepro` alone is not enough), and both lists give cargo's bytes, on their machine and on this one.

**The two bootloaders were made on another machine**, by these lines. Here cargo stops at `r-efi-alloc 2.1.0`, which is not in this machine's registry, and nothing was downloaded. The bootloader does not name it: std's own `Cargo.toml` does, for UEFI, and cargo wants every package of std's lock file for the target there, even if `-Z build-std` leaves std out. On a **Linux** machine whose cargo has built the bootloaders before (one procedural macro is in the list by its file name, `.so` on Linux and `.dylib` on macOS), at the top of the repository:

```
export RUSTUP_TOOLCHAIN=nightly-2026-10-26; unset RUSTFLAGS   # the variable would replace the flags of config.toml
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

The last SHA-256 printed is to be the one in the list's line `# cargo made`.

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

## 6. THE SAME WITH A LINUX rustc FROM OUR TREE

**These lines are for ef88c5a388**, its lists and its runner. Since then the lists have another form (CARGO-3.md, section 4): a kernel's list wants `UNAOS_GIT_SHA=<value>` behind the two folders, and the sums of (2) belong to the older list.

For the kernel seat's machine, which has `stage1/bin/rustc` with LLVM, built by `x.py` at d6e6a272d3. In the repository, at the tip of `exec-rmbp-cargo`:

**First, the version.** For a source tarball `x.py` adds "(built from a source tarball)" to it (`R/src/bootstrap/src/core/session.rs:366`), and the version goes into every crate's id, so into symbol names and the order of code. In `bootstrap.toml`, under `[build]`, add `description = ""` and run the same `x.py build` again; LLVM is not built again. `rustc --version` must then say exactly `rustc 1.101.0-nightly (76456a688 2026-10-25)`.

```
export RUSTUP_TOOLCHAIN=nightly-2026-10-26
W=<empty scratch folder>; OURS=<build>/x86_64-unknown-linux-gnu/stage1/bin/rustc; LAID=<the tree laid for x.py>
E=docs/dev/evidence/cloud-read/cargo; NIGHTLY="$(rustc --print sysroot)"
"$OURS" --version
CARGO_TARGET_DIR=$W/runner cargo build --release --offline --manifest-path unaos/crates/user-rustc-list/Cargo.toml
RUN=$W/runner/release/rustc-list
unaos/cargo/rustc-list.py gather $W/src unaos/cargo/lists/kernel-aarch64.list unaos/cargo/lists/kernel-x86_64.list
for c in core alloc compiler-builtins; do diff -r "$LAID/library/$c" $W/src/rust-src/library/$c; done
export PATH="$PATH:$NIGHTLY/lib/rustlib/x86_64-unknown-linux-gnu/bin"
```

The runner takes the rustc as its first argument and rust-src from `{SRC}/rust-src`, which `gather` copies from the nightly. The `diff` shows that it is the same as our tree's: one line in `compiler-builtins/compiler-builtins/build.rs`, which no list runs, and nothing else. `PATH` is for `rust-lld`, if the stage 1 has none of its own.

**(1) The linked kernels.**

```
for a in aarch64 x86_64; do
  "$RUN" "$NIGHTLY/bin/rustc" unaos/cargo/lists/kernel-$a.list $W/src $W/nightly-$a > $W/nightly-$a.log 2>&1; tail -2 $W/nightly-$a.log
  "$RUN" "$OURS" unaos/cargo/lists/kernel-$a.list $W/src $W/ours-$a > $W/ours-$a.log 2>&1; tail -2 $W/ours-$a.log
  n="$(find $W/nightly-$a -type f -name unaos_kernel)"; o="$(find $W/ours-$a -type f -name unaos_kernel)"
  cmp -l "$n" "$o" | wc -l
  python3 $E/elf-sections.py "$n" | diff $E/kernel-$a.sections - && echo "the nightly's kernel is the one made here"
  python3 $E/elf-sections.py "$o" | diff $E/kernel-$a.sections -
done
```

`kernel-$a.sections` is of the kernels made here with the nightly: `dc72b267ab59...` (aarch64) and `576b59e73bb2...` (x86_64). `elf-sections.py` prints a hash for each section, and the texts of `.comment`.

Expected of the last `diff`: only `.comment`, and there only the line "Linker: LLD 23.1.4 (/checkout/src/llvm-project/llvm f738f3b0...)", which the linker of a tarball build writes without the commit. With another length of that line, everything after it in the file moves, and `cmp -l` counts very many bytes: the sections decide, not that number. How to read it:

| Differs | Means |
| --- | --- |
| `.comment` alone | the names of the tools. The kernel in memory is the same |
| `.strtab`, `.symtab` too, and no section marked `memory` | symbol names, so crate ids: the version text or `-Cmetadata` differ |
| `.text`, `.rodata`, `.data`, `.rela.dyn` ... | a real difference of the compiler or its LLVM. A finding |

For the last, the same list again with `--emit=...,llvm-ir` added on both sides tells whether it comes before LLVM or in it.

x86_64 also needs the stage 1's own std for Linux, for its two procedural macros.

**(2) The metadata files against those of the rustc for UnaOS.** `kernel-aarch64.rmeta.sha256` has the 41 that it wrote on the test kernel. The flags have to be the same, so also the backend that makes nothing:

```
grep '^target' unaos/cargo/lists/kernel-aarch64.list | grep -v $'\t--emit=dep-info,link\t' |
  sed $'s/\t--emit=[^\t]*/\t--emit=metadata/; s/$/\t-Zunstable-options\t-Zcodegen-backend=dummy/' > $W/metadata.list
"$RUN" "$OURS" $W/metadata.list $W/src $W/metadata > $W/metadata.log 2>&1; tail -1 $W/metadata.log
sums="$PWD/$E/kernel-aarch64.rmeta.sha256"; (cd $W/metadata && sha256sum --quiet -c "$sums" && echo "41 of 41")
```

Expected: 41 of 41. If none is right, look at the version first.

For x86_64 there are no such files: two of its crates are procedural macros, which the rustc without LLVM cannot make, and what depends on them cannot be checked.

**(3) What came of (1) for aarch64, and why the names differ.** The kernel seat ran it with a stage 1 from our tree at 2613d2a414: every section marked `memory` is the same bytes. `.comment` differs (the released linker has its checkout in its name), and `.symtab` and `.strtab`: 3,388 of 7,534 names. All of them end in `.llvm.<number>`, and without that ending both lists are the same.

ThinLTO gives a local name that ending when another module needs it (`getPromotedName`, `llvm/lib/Transforms/Utils/FunctionImportUtils.cpp`). The number is the first 64 bits of a SHA-1 over the module's bitcode, **from behind the identification block** (`ModuleBitcodeWriter::write` and `writeModuleHash`, `llvm/lib/Bitcode/Writer/BitcodeWriter.cpp`). So the text of that block, `"LLVM" LLVM_VERSION_STRING`, is not hashed. **Its length is**: the module has the offset of each function and of its symbol table, and these count from the start of the block (`bitcodeStartBit`).

- The released LLVM writes `LLVM23.1.4-rust-1.101.0-nightly`: bootstrap builds LLVM with `LLVM_VERSION_SUFFIX` (`src/bootstrap/src/core/build_steps/llvm.rs:700`).
- Ours comes in by `llvm-config` and was built without it: `LLVM23.1.4`. `rustc -vV` shows 23.1.4 for both.
- LLVM's revision, which the released one also has, is not in this hash.

Shown here, without a compiler from our tree: in a copy of the released `libLLVM` the length of that one string was changed from 31 to 10, two bytes in all, and the kernel of this list compiled with it.

| | released | released, the string cut | the kernel seat's |
| --- | --- | --- | --- |
| `.strtab` | 713,950 | 714,124 | 714,124 |
| names that differ from the released one's | | 3,388 of 7,534 | 3,388 of 7,534 |
| different numbers | 72 | 72 | 72 |
| sections in memory | | the same bytes | the same bytes |

The lines, with `n` and `o` from (1); `llvm-nm` is in the released toolchain:

```
llvm-nm "$n" | sort > $W/n.nm; llvm-nm "$o" | sort > $W/o.nm
wc -l < $W/n.nm; comm -23 $W/n.nm $W/o.nm | wc -l                                          # 7534, 3388
for f in n o; do grep -o '\.llvm\.[0-9]*$' $W/$f.nm | sort -u | wc -l; done                 # 72, 72
cmp <(sed 's/\.llvm\.[0-9]*$//' $W/n.nm) <(sed 's/\.llvm\.[0-9]*$//' $W/o.nm) && echo same
sha256sum $W/o.nm                                                                          # see below
<the llvm-config of bootstrap.toml> --version                                               # 23.1.4, with no suffix
```

If the string is the only cause, `o.nm` is `1e9f9dd6c8e0476ce776df0b0a4fbb5ea4b375b7098bd8f8964f25b605581089`, and our kernel's `.strtab` is `effe3b5e206c3bf9387bbbe13067fdc7d0fbf9121c16cb61da1a247ae98f09c5`, `.symtab` `7775b2a869093d6fda7610b53bcb2e4e1b48269057ef62c688437552288dee8d`. Those are the names and numbers of the kernel made here.

**To be rid of it**: `-DLLVM_VERSION_SUFFIX=-rust-1.101.0-nightly` in the CMake line of our LLVM. `llvm.version-suffix` in `bootstrap.toml` does it only for an LLVM that bootstrap builds itself. It means building LLVM again, for names that are on no medium but the ELF's own table, so it is not worth a build of its own; with the next one, yes. **The LLVM for UnaOS and the one for Linux must have the same suffix**, or the milestone's two kernels differ in this too. Today both have none.

The sentence for the milestone: *the same kernel in every loaded byte; 3,388 local names differ in LLVM's module number, because our LLVM's version text is shorter than the released one's.*
