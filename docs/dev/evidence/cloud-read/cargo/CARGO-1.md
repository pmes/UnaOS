TO COMPILE cargo FOR UnaOS, 5 THINGS ARE MISSING: sockets, a TLS and crypto library (OpenSSL today), clang and the C library behind the C crates' build scripts, about 10 C functions that are not sockets, the UnaOS lines of the libc, curl and git2 crates; 6 OF ITS CRATES NEED A C LIBRARY (curl-sys, libgit2-sys, libssh2-sys, libnghttp2-sys, libz-sys, libsqlite3-sys). OFFLINE-ONLY cargo WITHOUT ANY C LIBRARY IS not possible by upstream features, because curl, git2 and rusqlite are plain dependencies.

# CARGO-1: cargo on UnaOS, and the kernel without cargo

cargo 0.102.0 from the source of nightly-2026-10-26. The road, agreed: first rustc alone compiles the kernel on UnaOS
from a written list (section 5), then cargo, whole, when the C library, sockets and TLS are in.

| | State |
| --- | --- |
| without stand-ins | two crates stop, libz-sys and socket2, and all that depends on them is not reached |
| cargo type-checks for `x86_64-unknown-unaos` | yes, 287 packages in its graph, **with stand-ins** for the C and socket side (section 2). A check generates no code and links nothing |
| cargo built, linked or run for UnaOS | NOT RUN |
| cargo for `aarch64-unknown-unaos` | NOT RUN. blake3 compiles a C file there |
| The kernels built by rustc alone, from the lists | yes, aarch64 and x86_64, **on Linux**: the same bytes as cargo's. On UnaOS NOT RUN |

Our parts are in `unaos/cargo`: files and patches for 12 crates and for cargo itself. `lay.sh` lays them.

## 1. The 11 crates that depend on the `libc` crate

| Crate | A UnaOS part in the crate serves | Truly wants a C library |
| --- | --- | --- |
| gix-sec | yes, written: who owns a file | |
| gix-config-value | yes, written: `~user/` in a path is not known | |
| anstyle-hyperlink | nothing needed: libc only on Unix (the host's name in a `file:` link) | |
| gix-tempfile | nothing needed: libc only with its feature `signals`, which is off | |
| curl | | the Rust side of curl-sys; also opens its sockets through socket2 |
| git2 | | the Rust side of libgit2-sys |
| curl-sys | | compiles curl 8.21; wants sockets and TLS |
| libgit2-sys | | compiles libgit2 1.9.6; wants sockets and TLS |
| libssh2-sys | | compiles libssh2; wants sockets and OpenSSL's crypto |
| libnghttp2-sys | | compiles nghttp2 (HTTP/2); wants only `htonl` and its kind |
| libz-sys | | compiles zlib; plain C |

libsqlite3-sys compiles SQLite too, without the `libc` crate. cargo, cargo-util, cargo-util-terminal and cargo-credential use
`libc` under `cfg(unix)` only and have UnaOS parts now. **So cargo does wait for llvm-libc.**

What the compiled C asks for, against the 877 functions of our llvm-libc at `fe7117d09f`. The objects are the host's
(gcc, Linux headers), so this is an estimate, not a build:

| Library | Lacks |
| --- | --- |
| SQLite | `mremap` (optional), `utimes` |
| nghttp2 | `htonl htons ntohl ntohs` |
| curl | sockets, `htonl`..., `explicit_bzero`, a TLS library |
| libgit2 | sockets, `inet_pton`, `gai_strerror`, `getpgid getppid getpwuid_r`, `sigismember sigpending sigwait`, `utimes`, a TLS library |
| libssh2 | `connect recv send socket`, a crypto library |

`utimes` and `htonl` have been added to our llvm-libc since (`101226d727`).

Without C by upstream's features: no. In `src/tools/cargo/Cargo.toml`, `curl` (line 177), `curl-sys` (178), `git2` (183), `git2-curl`
(184), `libgit2-sys` (199) and `rusqlite` (207) are not optional, and the features (288-296) only choose how they are built. cargo that can leave them out
would be a change to propose upstream. It is not assumed here.

## 2. The list

"Stood in" says exactly what the check used in place of the real thing. The stand-ins are in a scratch folder only.

| Crate | Needs | cargo uses it for | The real way | In the check |
| --- | --- | --- | --- | --- |
| libc 0.2.186 | C types and constants for UnaOS | the five C crates, curl, git2 | a `unaos` module that says what our llvm-libc's headers say | stood in: `size_t ssize_t off_t time_t mode_t nfds_t pollfd POLLIN POLLPRI POLLOUT SEEK_* fd_set sockaddr timeval stat free malloc atexit strlen`; layouts guessed |
| socket2 0.6.4 | a `sys/unaos.rs` over sockets | curl's handler opens every socket with it | written when the kernel has 121 to 131 | stood in: empty types; `Socket::new` panics |
| curl 0.4.50 | paths as C strings, socket numbers, `poll` | all downloads | `cfg` lines beside Unix; the socket number of a `Socket` | stood in: the lines; the number panics |
| curl-sys, libssh2-sys | `openssl-sys` under `cfg(unix)` only | downloads, git over ssh | lines in Cargo.toml and lib.rs | stood in: the lines, without OpenSSL |
| git2 0.21.0, libgit2-sys | same; paths | git dependencies | same | stood in: the lines, and two empty functions that would start OpenSSL |
| libsqlite3-sys | clang, llvm-libc | `global_cache_tracker`: when each download was last used, so that old ones can be deleted | build it | nothing stood in: `cargo check` ran its build script on the host |
| getrandom 0.4.3 | random bytes | tempfile, hash seeds | **written**: 56 | real |
| jobserver 0.1.34 | tokens shared with rustc | limits parallel work | **written**: a pipe; both ends go to the child under the same numbers (`CommandExt::handle`), no-wait reads (120), POLL (89). `available` is Unsupported | real |
| filetime 0.2.29 | set a file's times | fingerprints | **written** on std's `set_times` (119) | real |
| tempfile 3.27.0 | unnamed files, persist | atomic writes, credentials | **written**; persist without overwriting is Unsupported (section 3) | real |
| same-file 1.0.6 (walkdir) | which file is this | loops in folder walks | **written**: volume and file number | real |
| memmap2 0.9.11 | file maps | gix's pack files | **written** | real |
| url 2.5.8, tar 0.4.46 | paths as bytes | registries; unpacking .crate files | **written**; tar makes no symlinks and sets no owner or mode | real |
| home 0.5.12, is_executable 1.0.6 | `$HOME`; is this a program | `~/.cargo`; `cargo --list` | **written**: std's `home_dir`; the ELF magic | real |
| cargo-util, cargo, cargo-util-terminal, cargo-credential | two pipes read at once, E2BIG, console | everywhere | **written** (section 4) | real |

Nothing needed: `walkdir` (through same-file), `hostname`/`gethostname`, `rand`, `flate2` (its Rust half), `tracing`, `anstream`, `ctrlc` (cargo has none), and:

- `os_info` says "Unknown": seen only in `cargo version --verbose` and bug reports.
- `opener` (`cargo doc --open`) starts `xdg-open`, or a shell script it carries. It fails with an error on UnaOS until there is a way to open a page.
- `shell-escape` quotes the Windows way on what is not Unix. It only changes how commands are printed.
- `supports-hyperlinks` reads environment variables. Terminal width is not known, so the progress bar uses its default.
- `cargo-credential-libsecret`, `-macos-keychain`, `-wincred` are built for their own systems only. `cargo:token` and `cargo:token-from-stdout` work anywhere.

### Questions that were asked

- **File times.** cargo without them builds, with warnings at most (`cargo-util/src/paths.rs:725-740` only logs a failure); what is fresh is then judged worse.
- **The time 0.** No ordinary path sets it. tar turns 0 into 1 (`tar-0.4.46/src/entry.rs:492`); registry unpacking and `cargo package` write 1153704088
  (`src/sources/registry/mod.rs:1049`, `src/ops/cargo_package/mod.rs:932`). The rest copy a file's own time or use now (`compiler/mod.rs:565, 583`, `custom_build.rs`,
  `fingerprint/mod.rs:2036`). Only a volume that keeps no modified time would make cargo read 0 and try to set it: a logged warning.
- **Stopping jobs.** On a failed build cargo waits for the others (`job_queue/mod.rs:936`). Its only kill is of a credential helper that misbehaves
  (`util/credential/process.rs:109`), where std's kill is right. A request from the keyboard reaches all descendants, so `util/job.rs` has nothing to set up. 86 has no user here.
- **E2BIG.** cargo has its own handling, `imp::command_line_too_big` in cargo-util's `process_builder.rs`: on `ArgumentListTooLong` it starts rustc again with an argument file.
- **Locks** (118) through std's `File::lock` family only; a volume without locks is taken as "go on without", as on other systems.

## 3. ASKS OF THE KERNEL

Ordered or written already, and cargo's parts are written to them: 83 with extra handles, 84, 89, 118, 119, 120. Open:

| Ask | For | Until then |
| --- | --- | --- |
| The owner's user id in `FileStat` | gix-sec: git's rule not to trust another user's repository | says "not owned", so git asks for `safe.directory` |
| Rename that fails if the target exists (a flag) | tempfile's `persist_noclobber` | Unsupported; I found no call of it in cargo or its gix crates |
| The console's width | the progress bar | default width |
| Sockets, 121 to 132 | all downloads, `cargo fix` | see below |
| Peak memory of a child (optional) | a figure cargo reports for each rustc (`compiler/mod.rs:529`) | left out |

Symlinks and hard links are not needed: cargo copies where they are refused.

**`unaos/std/doc/sockets-shape.md`, read against the crates.** What it says of socket2, curl, libgit2 and cargo holds, with these remarks:

- curl: `HAVE_PIPE` alone decides, since `lib/socketpair.c:49` tests it before `HAVE_SOCKETPAIR` (87). `USE_UNIX_SOCKETS` and `HAVE_SYS_UN_H` must go because curl
  then wants `sys/un.h`. curl-sys sets all three for whatever is not Windows (`build.rs:404-408`).
- cargo's lock has socket2 0.6.4, not 0.6.5. cargo's path uses one function of it: `Socket::new` (`curl-0.4.50/src/easy/handler.rs:284`).
- cargo connects to 127.0.0.1 too, for `cargo fix` (`util/lockserver.rs`, `util/diagnostic_server.rs`).

The kernel seat's two questions:

- *ENOTSUP for `KEEP_EVERY` and `KEEP_COUNT`*: harmless. curl's `tcpkeepalive` returns nothing and only traces a failure (`lib/cf-socket.c:177-, 286-290`); it runs only if
  asked for (1218), and the default is off (`url.c:409`). cargo's own code never asks; gix does (`gix-transport-0.62.0/src/client/blocking_io/http/curl/remote.rs:421, 551`).
  libgit2 sets `SO_KEEPALIVE` on IPv4; idle, interval and count only under `__linux__`, unread (`streams/socket.c:196-218`).
- *No ECONNREFUSED on a connected datagram socket*: nothing relies on it. curl's IPv6 probe opens a v6 datagram socket and closes it (`lib/hostip.c:289-303`), no more. HTTP/3 is not
  built in. libgit2 and libssh2 open none. I found no use of `TOS_V4`, flow labels or v6 groups in the three.
- A consequence: once v6 sockets open at all, curl asks for v6 addresses. CONNECT to a far one without a v6 network must be ENETUNREACH at once; libgit2 stops at a timeout without trying the next address (`socket.c:235`).

## 4. OpenSSL for UnaOS: what its build needs

Nothing is written or tried; this is from `vendor/openssl-src-300.6.1+3.6.3`, the version in cargo's lock.

**1. perl and make, on the machine that builds it.** `openssl-src` runs `perl ./Configure`, then `make depend`, `make build_libs`, `make install_dev` (`src/lib.rs`). Configure,
the headers, every assembly file and the Makefile come out of perl. Cross-built on Linux this costs nothing. **For cargo to rebuild itself on UnaOS, UnaOS needs perl, make and a
shell**, or `OPENSSL_NO_VENDOR` with a library built before (`openssl-sys-0.9.117/build/main.rs`).

**2. A target in OpenSSL.** A new file `Configurations/50-unaos.conf`, as Haiku has (`50-haiku.conf`). The parent should be `BASE_unix`. `BSD-generic64` is the nearest in what it
describes (plain ELF, pthreads, `cc`), but it switches on `devcryptoeng` and `-pthread`, which we would then take back. A template and two targets:

| Field | Value | Why |
| --- | --- | --- |
| `CC`, `CFLAGS`, `cflags` | `cc`, `-Wall -O3`, the thread define | openssl-src passes our clang in `CC` |
| `lib_cppflags` | `-DL_ENDIAN` | |
| `bn_ops` | `SIXTY_FOUR_BIT_LONG` | `long` has 64 bits |
| `thread_scheme` | `pthreads` | in our llvm-libc; its rwlock, key, once, atfork are there |
| `dso_scheme`, `shared_target` | left out | libraries are static |
| `asm_arch`, `perlasm_scheme` | `x86_64` and `elf`; `aarch64` and `linux64` | as `BSD-x86_64`, `BSD-aarch64` (10-main.conf:1082-1096); `linux64` names the ELF dialect of the assembly |
| `sys_id` | left out | then `OPENSSL_SYS_UNIX` (`e_os2.h:31`) |

**3. The line in openssl-src.** `src/lib.rs`, the `match target` that ends in "don't know how to configure OpenSSL for": `"x86_64-unknown-unaos" => "unaos-x86_64"`, and the same for aarch64.
`"x86_64-unknown-freebsd" => "BSD-x86_64"` is the pattern. The `.conf` file goes into the crate's `openssl` folder.

**4. Options.** openssl-src already passes `no-shared no-module no-tests no-comp no-zlib`, and `no-dso` by a feature. For UnaOS add, where it does so for musl:

- `no-async`: async needs `getcontext`, `makecontext`, `swapcontext`. Our C library has none. musl gets the same option for the same reason.
- `no-engine`, as musl has. `no-dso` always.
- `no-ui-console`: it wants `termios.h` and `tcgetattr`. Only a password prompt is lost.
- syslog: `crypto/bio/bss_log.c` includes `syslog.h`, which we lack. OpenSSL has `NO_SYSLOG` for it.
- Assembly: x86_64 needs nothing from the system (`cpuid`). **aarch64 does**: without `getauxval`, `crypto/armcap.c` finds the processor's features by running instructions and catching
  SIGILL, with `sigsetjmp`. UnaOS has no signals. So either `getauxval(AT_HWCAP)` in our C library, plus our name in armcap.c's list (it tests for glibc, Android and BSD by name), or `no-asm` there at first, which is slow but right.

**5. Random numbers.** `providers/implementations/rands/seeding/rand_unix.c`, `syscall_random`, calls `getentropy`, which our C library has. A trap: the reference is **weak**, and a weak reference does not take a function
out of a static library. If nothing else uses it, OpenSSL goes on to `/dev/urandom`, which does not exist, and has no seed. WASI has a line there that calls it directly; UnaOS needs the same.

**6. Sockets.** `include/internal/sockets.h` wants `sys/socket.h`, `netinet/in.h`, `netinet/tcp.h`, `arpa/inet.h`, `netdb.h`, `sys/ioctl.h`, `sys/select.h` and `sys/un.h` (`NO_SYS_UN_H` leaves the last out), and
`crypto/bio` calls `getaddrinfo` and `getnameinfo`. curl hands OpenSSL its own BIO, but libssl is compiled with all of this. `no-sock` exists; whether curl and libgit2 build against it I did not check.

**7. Else.** `getuid`, `geteuid` for `OPENSSL_issetugid` (there), `mlock` and `sys/mman.h` for secure memory (`crypto/mem_sec.c`; no `mlock` in ours). `openssldir` decides where the root certificates are looked for: a place on UnaOS, and the certificates, have to be chosen.

**8. The Rust crates.** `openssl-sys`: nothing in `find_vendored.rs` is per target; `find_normal.rs` is not used with `vendored`. The `openssl` crate has no part per system (only one test's line names Windows).
The real edit is that `openssl-sys` is a dependency under `cfg(unix)` in curl (Cargo.toml:145), curl-sys (82), git2 (200), libgit2-sys (73) and libssh2-sys (59), beside `openssl-probe`, which finds the certificates. cargo's feature is `vendored-openssl` (288).

## 5. The kernel compiled by rustc alone

`unaos/cargo/kernel-rustc-list.py` lets cargo build the kernel, writes down every rustc that cargo starts, and leaves a plain list: one line, one rustc, with its environment. Its `run` runs a list without
cargo. It is for the first native compile only; the file says so.

| | aarch64 | x86_64 |
| --- | --- | --- |
| List | `unaos/cargo/kernel/aarch64.list` | `unaos/cargo/kernel/x86_64.list` |
| Features (arroyo's defaults) | `sdwrite` | `ehcihid,kbdwit,sdw,sdhcblk,smolnet,sdwrite` |
| rustc runs | **42** | **54** |
| of them for the host: procedural macros | **0** | **2** (`const_fn`, `rustversion`) |
| Build scripts left out | 1 | 5, which started rustc 3 times to ask it things |
| Files from build scripts, in the list | 0 | 3 (1 KB) |
| Source read | 2,000 files, 40.6 MB | 2,203 files, 47.9 MB |
| Crates: ours, crates.io, rust-src | 27, 12, 3 | crates.io: 26 |
| Run without cargo, on Linux | same bytes as cargo's | same bytes as cargo's |

Of the 40.6 MB, 19.6 are our `.rs` files, 17.8 rust-src, 1.7 crates.io.

What the build scripts do, and whether fixed flags can replace them. In the lists they are replaced:

| Script | Does | Fixed flags? |
| --- | --- | --- |
| compiler_builtins (both) | prints cfgs for the target and the optimisation level | yes, per target and profile. No C is compiled |
| const_fn | asks `rustc --version`; writes `version`; one cfg | yes, per compiler version |
| rustversion | asks `rustc --version`; writes `version.expr` | yes, per compiler version |
| heapless | tries to compile a probe; no cfg for us | yes, per target |
| smoltcp | writes `config.rs` from `SMOLTCP_*` variables | yes, the defaults |

Variables that our crates read while compiling: `UNAOS_GIT_SHA`, `UNAOS_PPI`, `UNAOS_XHCI_PICK` (x86), and `OUT_DIR` in const_fn, rustversion and smoltcp. rustc writes these into its dep-info, so this is complete for `env!` and `option_env!`; a
procedural macro could read others unseen. `CARGO_PKG_*` and `CARGO_MANIFEST_DIR` are passed as cargo does. The list holds the git id of the day it was made.

What the UnaOS machine needs for the aarch64 list: rustc, **`rust-lld`** (the last rustc starts it as a program), rust-src, 12 unpacked crates, this repository (the kernel even reads `unaos/arroyo`, `tests.rs:2901`), and something that reads the list; `run` is Python.
x86_64 needs also: rustc loading two procedural macros as dynamic libraries.

Not covered: the Pi 4 image and the armed Jetson image. They include `target/user_blob.bin` (`arch/aarch64/syscall.rs:3327`), a program that arroyo builds first with cargo and `llvm-objcopy`. The x86 bootloader and the ring-3 programs have no list either.

## 6. WHAT ELSE THE KERNEL BUILD RUNS

Lines are of `unaos/arroyo` unless another file is named. **arroyo is a bash script of 15,468 lines: bash comes first.** Uses in tests, QEMU and the self-build lanes are left out.

**Only the kernel file** (`x86`: 3747-3768; `aarch64`: 4830-4860)

| Tool | Where | For |
| --- | --- | --- |
| git, sha256sum, cut | 113-116 | the build's id |
| dirname, mkdir, rm | 43, 2936 | |
| cargo | 3750, 4849 | |
| rustc `--print sysroot` | 3541, 3739, 4841 | finding the LLVM tools |
| llvm-nm (rustup's llvm-tools) | 3538-3570, 3739 | the check that `.rodata` holds no code; the symbol file |
| awk, sort, sed, grep, wc, tr | 3541-3570, 3665-3719 | those checks |
| llvm-objcopy, head, od, tr, mv | 11728-11780 | `user_blob.bin`, for the sets that need it |

**A bootable x86 card** (`esp_x86`, 10095-10156), besides:

| Tool | Where | For |
| --- | --- | --- |
| cargo, once for each of some 14 ring-3 programs | 3776, 3911, 4460, 4741 and on | the programs on the card |
| cargo run -p una-res | 4450 | puts resources into a program |
| llvm-objcopy, llvm-strip, python3 | 3778, 3915, 4463; 3813, 4738 | their files; python3 checks the program's window |
| cargo run (the builder) | 10111 | runs cargo again: `builder/src/main.rs:345` (kernel), `1231` (bootloader, `x86_64-unknown-uefi`) |
| curl | 10055; `builder/src/main.rs:320` | fonts; test files |
| apt-get, dpkg-deb, or ar and tar; id, sudo | 10031-10033, 10060 | fonts, if missing |
| git archive, gzip | 9822-9841 | the source on the card |
| cargo run tools/unafs | 9916-9944 | the UnaFS volume |
| bash make-fat-img.sh | `builder/src/main.rs:2784`, 10129 | the image |
| mkfs.vfat, mcopy, sfdisk, dd, truncate, python3 | `scripts/make-fat-img.sh` 371, 380, 396, 386, 370, 189 | inside it |
| hdiutil, diskutil, newfs_msdos | same, 267-324 | the same on macOS |
| bash banner-cert.sh | `scripts/` | od, tr, awk, grep, cut |

**A Pi 4 card** (`kernel8`, 11897-13120), besides: llvm-objcopy (11913, 11931, 12920), curl (12956, firmware), python3 (13101), and `scripts/make-pi-img.sh`: mkfs.fat 327, mcopy 328-332, dd 269-, tar 218, gzip 227, find 215.

`vm_image` (10161-) is the exception: `builder/src/vm_image.rs` writes its partition table and file system in Rust, with fatfs, without outside tools.

**From cargo the kernel build uses**: `-Z build-std=core,compiler_builtins,alloc`, `-Z build-std-features=compiler-builtins-mem`, `-Z json-target-spec` (121), custom JSON targets, RUSTFLAGS (127), the built-in UEFI targets, `.cargo/config.toml` in each
crate, workspaces with `exclude`, `--features`, `--manifest-path`, `cargo run`. No git dependencies, no registry but crates.io.

**Where the packages come from.** `cargo metadata --offline` on `unaos/Cargo.toml`: 68 packages, 30 paths in this repository and **38 from crates.io, read from `~/.cargo/registry`. None is vendored in the repository.** Default features only; with the optional ones the lock file has 43 from
crates.io (smoltcp and heapless come so). The ring-3 programs have 23 more workspaces, which bring it to 47. A native build needs these on the disk: `cargo vendor` once, on a machine with a network, or cargo with one.

The 38: bit_field, bitflags (2 versions), byteorder, cfg-if, const_fn, crc32fast, fatfs, fdt, font8x8, lazy_static, libm, linked_list_allocator, lock_api, log, noto-sans-mono-bitmap, proc-macro2, ptr_meta, ptr_meta_derive, quote, rustversion, scopeguard, spin (2), spinning_top, syn, uart_16550, ucs2, uefi, uefi-macros, uefi-raw, uguid, unicode-ident, volatile (2), x86_64, xmas-elf, zero.
Build scripts: const_fn, crc32fast, libm, proc-macro2, quote, rustversion, and our unaos-xusb-fw. Procedural macros: const_fn, ptr_meta_derive, rustversion, uefi-macros.

## 7. Compiles, and would be wrong or differ when run

- With `SYS_FILE_LOCK` missing on a volume, two cargos in one folder do not see each other. cargo then goes on without a lock, as on NFS.
- A .crate file with a symlink in it fails to unpack with a clear error.
- `cargo install` and `cargo package` set no executable bit. UnaOS has none; a program is known by its ELF header.
- The credentials file is not restricted to its owner (`context/mod.rs`, `set_permissions` does nothing on what is not Unix).
