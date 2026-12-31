# CARGO-2: the kernel's build without cargo, run by a program of ours

Branch `exec-rmbp-cargo`, 2026-12-31. Follows CARGO-1.md. `R` is the pinned Rust source, nightly-2026-10-26; `C` is `R/src/tools/cargo`.

## 3. THE LISTS

**The two bootloaders are to be made on another machine.** Here cargo stops at `r-efi-alloc 2.1.0`, which is not in this machine's registry, and nothing was downloaded. The bootloader does not name it: std's own `Cargo.toml` does, for UEFI, and cargo wants every package of std's lock file for the target there, even if `-Z build-std` leaves std out. On a **Linux** machine whose cargo has built the bootloaders before (one procedural macro is in the list by its file name, `.so` on Linux and `.dylib` on macOS), at the top of the repository:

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

The last SHA-256 printed is to be the one in the list's line `# cargo made`.

## 5. THE SHAPES OF THE THREE KERNEL ASKS

**(a) "Is this file mine": two bits in `FileStat`, no change of size.**

- Who asks: only gix-sec (`R/vendor/gix-sec-0.16.0/src/identity.rs`, `is_path_owned_by_current_user`), called by `R/vendor/gix-0.90.0/src/open/repository.rs:113`, `167`, `400`. It decides how far a git repository's own configuration is trusted. cargo gets there from `C/src/ops/cargo_package/vcs.rs:55` and `C/src/sources/path.rs:835`. For its git dependencies cargo states full trust itself (`C/src/sources/git/oxide.rs:277`), and it turns the check in libgit2 off (`C/src/bin/cargo/main.rs:387`). Nothing breaks without it: our gix-sec answers "not mine".
- What there is: `SYS_WHOAMI` (61) has a numeric user id, but a file's owner is a principal, as text: UnaFS's attribute `owner`, compared as text in `fs/vfs.rs:1683`. It can be `kernel`, `system` or a program. A numeric owner would be an invention.
- The ask: `STAT_HAS_OWNER` (the file has an owner) and `STAT_OWNED` (it is the caller's principal) in `flags`, from calls 104 and 105. Neither: not known, as on FAT, and we answer "not mine". A grant is not ownership.

**(b) A rename that fails if the target exists: a new call.** The name proposed is `SYS_FILE_RENAME_NEW`.

- 113 has four arguments, and the x86 convention has four registers: a flag does not fit. The new call has the same four.
- `EEXIST` if anything has the new name, and then nothing has changed. Otherwise 113's errors. The check and the rename are one step against every other call that makes a name in that folder.
- In std it is `std::fs::rename_noreplace` (unstable, issue 161427, `R/library/std/src/fs.rs:3223`), which answers "unsupported" on UnaOS today.
- **No caller**: a search of cargo, its vendored crates and the compiler finds none. tempfile's `persist_noclobber` is called by its own tests only; gix-lock, gix-odb and gix-pack use `persist`, which replaces, and that is 113. It is the last of the three.

**(c) The console's width and height: a query on a handle, and no notice of a change.**

- cargo asks again at every drawing of its progress bar (`C/src/util/progress.rs:257`, `266`, `314`), on Unix by `TIOCGWINSZ` on standard error, on Windows by `GetConsoleScreenBufferInfo` (`C/crates/cargo-util-terminal/src/shell.rs:639-722`). It has no handler of SIGWINCH. It uses the columns only; clap asks for both.
- The ask: `SYS_CONSOLE_SIZE(handle)`, columns in the low 32 bits, rows in the high; 0 is "not known", as for a serial line. It must work on handles 1 and 2. For a pipe, a file or a socket an error: `ENOTTY` is not in una-abi yet and says it best; `ENOTSUP` is there. `EBADF` for no such handle.
- Without it cargo builds, and shows no progress bar unless `term.progress.width` is set.

**arroyo as a native Rust program**: section 6 of CARGO-1.md shows nothing against it. The lanes that build start programs, move files and check bytes, and `builder/src/vm_image.rs` already makes a disk image without outside tools. It still leaves: cargo and rustc; git, for the build's id and the source archive; llvm-nm, llvm-objcopy and llvm-strip, or our own code that reads and writes ELF; code for FAT, partition tables and gzip; HTTPS for the downloads. The lanes for tests, QEMU and the self-build were not read for this.
