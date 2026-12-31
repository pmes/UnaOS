# CARGO-3: after the link, several at once, and lists that last

Branch `exec-rmbp-cargo`, 2026-12-31. Follows CARGO-2.md. The runner is `unaos/crates/user-rustc-list`. **Nothing here has run on UnaOS itself**; everything ran on Linux with the pinned nightly-2026-10-26, unless a line says otherwise.

| | State |
| --- | --- |
| Strip, flat image, symbol file, resources, in Rust and run by the runner | the same bytes as `llvm-objcopy`, `llvm-nm` and `una-res`, @AFTER@ |
| Several rustcs at once | the same bytes; the aarch64 kernel in @T1@ with one and @T4@ with four |
| Lists | @N@, all in the new form; four of the bootloader are still to be made, on another machine (section 3) |
| Stale lists | a list lasts until a file that cargo takes the graph from changes. The runner checks them and refuses |
| cargo with the real libc and socket2 crates | type-checks for x86_64- and aarch64-unknown-unaos (section 6) |
| The runner for UnaOS | builds and links for both processors; 890 and 780 KB, of 1.26 MB for Linux |

## 1. AFTER THE LINK

What unaos/arroyo does to the linker's output, and what does it now. Each is a record of the list, done after the last rustc.

| Record | arroyo | Ours |
| --- | --- | --- |
| `strip <program> <path>` | `llvm-objcopy --strip-all`, every program of ring 3 | `dynobj_core::rewrite::strip` |
| `text <program> <path>` | `llvm-objcopy -O binary --only-section=.text`: `user_blob.bin` and its three siblings, `hello.bin` | `rewrite::flat` with a section |
| `flat <program> <path>` | `llvm-objcopy -O binary`: `kernel8.img` | `rewrite::flat` |
| `symbols <program> <path>` | `llvm-nm -n -C --defined-only`: `kernel.syms`, `APPS/<NAME>.syms`, `APPS-ARM/<NAME>.syms` | `rewrite::symbols`, `rust_name::demangle` |
| `resources <folder> <path> <build>` | `una-res stamp`: icon, name, version in five programs | the same source, `tools/una-res/src/lib.rs` |

- **No second ELF reader** (R104). `unaos/libs/sys/dynobj_core` read ELF already; it has `section.rs`, `rewrite.rs` and `rust_name.rs` more, behind its feature `alloc`, so what the kernel links is as before. una-res was a program only and is a library with a thin program now.
- `kernel.elf` for x86_64 and aarch64, `BOOTX64.EFI` and `BOOTAA64.EFI` are the linker's output, copied. Nothing is to be written for them.
- `--oformat=binary` (CARGO-2.md) is not used: it would need a second link of the kernel, as `kernel8.img` and the ELF are both wanted. `flat` reads the one that is there.
- `rust_name::demangle` gives what LLVM's demangler gives, also where that gives up and leaves the name as it is: the file must be the same. The old `_ZN` names are not read, as this compiler writes none.
- The symbol files are for `tools/flame` on the bench and are on no medium. They are here because arroyo makes them.

**Not a step that makes bytes**: the checks of the window (`user_elf_window_check`, Python), of the flat file's first bytes, of `.rodata` and of the banner. They do not change a file and are not in the runner.

**Missing.** `system/witness-owners.txt`, a table that `scripts/witness-owners.py` writes from the source text for DIAG: Python, and not from the linker's output. The media (FAT, partition table) come from `builder`, which is Rust, and from `scripts/make-fat-img.sh` with `mkfs.vfat` and `mcopy`; on UnaOS the installer's own code writes volumes, and no list has them.

## 2. SEVERAL AT ONCE

`-j <n>`; without it, `std::thread::available_parallelism`, which is call 94 on UnaOS. Threads of std and one lock: a thread takes the first rustc in the list that has all it needs. After a failure no more are started, and those that run come to their end.

@TIMES@

- **What holds it back is the shape of the graph.** core, compiler_builtins, alloc, then many small crates, then the kernel alone. The kernel's crate is most of the time and nothing runs beside it.
- Each rustc also starts threads of its own for the parts of a crate, and the runner does not share them out as cargo does with its jobserver. On UnaOS the memory of four rustcs at once is to be watched before the time: `-j 1` is there for that.

## 3. THE LISTS

`unaos/cargo/lists.sh <work-dir> all | <name>...` makes them. It takes the image lines, the feature sets, the linker arguments and the build id out of unaos/arroyo as it stands, so none is written down twice. "Files" are the results whose SHA-256 the maker noted, with cargo and LLVM's tools, and the runner's are compared with.

@LISTS@

New: the image lines of the x86_64 bench, the Zenbook, the Orin and the Pi (`scripts/image-line*.env`), the Jetson without a line, user-vug as pinlo, pinhi and kvug on both processors.

**The bootloader's crates are not all on this machine** (`r-efi-alloc 2.1.0`), so cargo cannot make its lists here; the runner can run them. Its two lists of before are in the new form, changed by a script: the inputs added, the remap arguments in one record. They still give the bytes that cargo gave. arroyo builds four more, by `UNAOS_IVB`, `UNAOS_BOOTDIAG` and `UNAOS_JB8_LEVER`. For the kernel seat's machine, at the tip of this branch:

```
export RUSTUP_TOOLCHAIN=nightly-2026-10-26
unaos/cargo/lists.sh <empty scratch folder> bootloader-x86_64 bootloader-x86_64-ivb bootloader-aarch64 bootloader-aarch64-bootdiag bootloader-aarch64-jb8lever bootloader-aarch64-both
git add unaos/cargo/lists/bootloader-*.list
```

**Knobs that the source reads with `option_env!`** (`UNAOS_FBW`, `UNAOS_BEAM` and their kind) are in a list as they were when it was made, like its features. A list is of one image line; the list names those it read.

## 4. LISTS THAT LAST

**What made a list stale**, and what became of it:

| | Now |
| --- | --- |
| `UNAOS_GIT_SHA`, new in every commit | not in a list. The list has `value UNAOS_GIT_SHA` and `{UNAOS_GIT_SHA}` in its place, and the runner wants `UNAOS_GIT_SHA=<value>`. The five programs with resources take the same one |
| a source file changed, came or went | nothing. rustc finds modules by itself, and a list names only each crate's first file |
| the graph: a crate, a feature, a version, a build script | the list is to be made again, and the runner says so |
| the four paths of the maker's machine | in one record, `every`, and not on each line. A list made elsewhere differs in that line and in the hashes of `{OUT}`'s folders |

**How the runner knows**: `input <SHA-256> <path>` for each file that cargo takes the graph from: the `Cargo.toml` of our crates and of their workspace, `Cargo.lock` of the workspace and of the standard library, `.cargo/config.toml`, `rust-toolchain.toml`, `build.rs` and what a build script names in `rerun-if-changed`. With `-` in place of the sum the file is not to be there: a new `build.rs` or `.cargo/config.toml` counts too. The runner reads them first, names each that is another one, and stops. `--despite-changes` goes on.

**Why so.** One sum over everything would make each commit's list stale, for nothing: rustc reads the sources itself. A warning would be passed over, and the program would be built of the wrong features without a word; so it refuses. The kernel's `Cargo.toml` changed in 442 of this repository's 16,310 commits; in the others the committed list stays as it is.

Tried: @STALE@

**What it does not see**: a list that needs `user_blob.bin` says so in a line for the reader, and the runner does not check that the file is from today. Run `user-blob` first.

## 5. MAKING A LIST ON UNAOS

@ROAD@

## 6. THE STAND-INS OF CARGO-1

`unaos/cargo/lay.sh` lays `vendor/libc-0.2.186` by `unaos/libc-crate/lay.sh` and `vendor/socket2-0.6.4` by `unaos/socket2/lay.sh`; both were stood in before. cargo type-checks with them, x86_64 and aarch64. Nothing was linked. The build scripts' C files were compiled against Linux's headers, and a type-check does not use what comes out.

Still stood in, in a scratch folder only. All of them sit on C libraries:

| Crate | What it needs |
| --- | --- |
| curl-sys 0.4.90 | `any(unix, target_os = "unaos")` for the socket's type and `sockaddr`; `openssl-sys` for UnaOS in its `Cargo.toml`, which has it for unix; **`fd_set`, which our libc crate has not** |
| curl 0.4.50 | the lines for paths and `pollfd`; `src/easy/handler.rs`, `cvt`: a socket2 socket as a `curl_socket_t`. That is a C int and our raw handle is 64 bits, so it is the number that our C library's `socket()` gives, once it has one |
| libssh2-sys 0.3.2 | the socket's type; `openssl_sys::init` |
| libgit2-sys 0.18.7, git2 0.21.0 | their OpenSSL start; the lines for paths |
| OpenSSL | a target of its own, CARGO-1.md section 4 |

To link, curl, libgit2, libssh2, nghttp2, zlib, sqlite and OpenSSL have to be built for UnaOS, and the C library they are built on has no socket functions yet.
