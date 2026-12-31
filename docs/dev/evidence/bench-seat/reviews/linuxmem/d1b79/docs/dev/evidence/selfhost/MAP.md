# From rung 6 to "UnaOS builds its own kernel and boots it"

Measured on 2026-12-30, tree `227eb2e6a` plus this branch. The wire lines are in `RUNS.txt`, the host loader's in `LDRUN-MUSL.md`.
"Guest" is QEMU with KVM, 6 GB, 6 cores. Nothing here ran on a real machine. Figures marked *estimate* were not measured.

## 1. Where it stands

`./arroyo test-selfbuild` lays a UnaFS-root card with the payloads, boots it, signs in and runs the six rungs from the boot list.
All 13 payloads were staged, `not_staged=[]`. The boot and the rungs took 207 s (run A) and 232 s (run C).

| rung | result with the kernel source as committed |
|---|---|
| 1 | SKIP when it was the first verb after the sign-in (run A), PASS in run C |
| 2, 3, 4, 5 | PASS in runs A and C |
| 6 | FAIL in both. `dyn` ok, `rustc_version` ok, `lld_dyn` skip, `rustc_hello` and `proc_macro` fail |

With one experimental kernel arm of about ten lines (`fionbio-experiment.patch`, **not in the tree**), run B printed
`rustc_hello=ok proc_macro=ok -> PASS`: the real rustc compiled and linked `hello.rs` on UnaOS and the program ran.
That is one run. Run C shows a second fault that comes and goes, so one good run does not settle it.

Rung 6's own PASS accepts `oom` for a probe and `lld_dyn=skip`. Read the fields, not only the verdict.

## 2. Causes of what was not ok

**`rustc_hello` exit=101 (run A), `proc_macro` exit=101 (runs A and C).** rustc started its linker and then panicked in std:
`process.rs:2487: called Result::unwrap() on an Err value: Os { code: 25, message: "Not a tty" }`. std sets the child's pipes to
non-blocking with `ioctl(fd, FIONBIO)`. `linuxabi/sys.rs`, syscall 16, answers `-ENOTTY` to everything but two console requests.
Any program that uses `Command::output` meets it, so cargo would too. The experiment answers FIONBIO, and both probes then passed.

**`rustc_hello` exit=1 (run C).** `error[E0463]: can't find crate for std`. The same card files were found by rustc in run A, in run B
and by the next probe of the same boot. **Cause not found.** The log has no failed call and no busy line in that span, but the
syscall trace is capped, so it could have missed one. rustc drops errors while it scans its library folder, so one failed call there
would look like this: that is a guess to test, not a finding.

**Rung 1 SKIP `tcc-hello-not-staged` (run A), rung 2 SKIP `err=Backend("busy")` (run B).** Each was the first verb after the sign-in,
while the desktop was still reading the volume. Rung 2 names the busy volume. Rung 1's `exists()` turns any error into "not staged";
the files were there, since rungs 2 and 3 used them. The lane lists rung 1 twice and judges each rung's last line. The kernel is not changed.

**`lld_dyn=skip(window)`.** The musl `rust-lld` is ET_EXEC at 0x400000 to 0x8d34000 and the image window ends at 0x4000000 (64 MiB).
Not a blocker: the static-PIE `LLD.LNX` links instead.

**Missing syscalls.** The only number the rungs met is 324 (`membarrier`), answered `-ENOSYS`; musl goes on without it.

**Memory.** No refusal and no `oom` in any run.

**`TESTS` and `BOOTLIST` counts.** They can count a rung as failed whose own line says PASS. In run C another part's line (`:: INPUTSTALL: ... -> FAIL ::`)
was printed during rung 5, which was then counted as failed; that this is the reason was not traced. The lane reads the rungs' lines only.

## 3. The steps, in order

### a. cargo
Runs since round 2. `./arroyo` stages cargo, rustc, std and rust-src of the tree's own pin, `nightly-2026-10-26`, each by sha256
(SR10798: cargo 12,184,716 bytes, rustc 109,484,884 bytes as fetched). `tests selfbuild7` builds a workspace offline:
a library, a proc-macro, and a program with a build script, five units; and runs the program.

- **Linker.** cargo's configuration names `/apps/LLD.LNX` (static PIE) in place of `cc`. The kernel's log shows it started for the
  proc-macro (a shared object) and for the build script. The `gcc-ld/ld.lld` wrapper is not used.
- **Not answered.** A build meets two numbers that get `-ENOSYS`: 324 `membarrier` (each rustc) and 326 `copy_file_range` (cargo,
  once). Both programs go on without.
- **Record locks.** SQLite, in which cargo keeps its last-use data, asks for `fcntl` locks. They were refused and cargo warned `disk I/O error`;
  answered since SR10803.
- **Limits.** 16 processes and 64 threads live at once. A fork is copy-on-write but copies page tables and the loader's tables,
  about 3 MB for a rustc. A pipe holds 64 KiB.
- **Existence before permission.** `mkdir` on a folder that is there is EEXIST whatever the parent's rights (SR10804). std's
  `create_dir_all` failed for any target directory straight in the home folder.

### b. An offline build
Needs: every crate on the disk. Exists: no vendor folder. The kernel workspace has 87 packages, 45 from the registry, 32 MB unpacked, none from
git. rust-src for build-std is 80 MB.

The packer (exec-rmbp-selfcard) leaves `docs/dev/evidence` out of SRC.TGZ: 151.5 MB, 5,169 files. By the cloud's count 20 test files
(aether, doc_core, vugface_core, vug-view) compile evidence files in, so those tests do not build from a card's source. No product code does.
Not cured.

The two lists side by side, for the x86_64 kernel, the bootloader and the builder (ours by `cargo tree --offline --locked`,
2026-12-30; the cloud's is `docs/dev/evidence/selfhost-cloud/offline.md` at 715290e13):

| | the cloud | here |
|---|---|---|
| the lock, `unaos/Cargo.lock` | 45 crates, 17 MB, 34 MB on disk | 45 crates, 17.2 MB, 31.7 MiB on disk |
| used by the three | 40 crates, "14.1 MiB" | 40 crates, 14.2 MB, **without** the feature `smolnet` |
| used by the three, as `./arroyo esp-x86` builds them | not counted | **45 crates, 17.2 MB** |

The five: `smoltcp` 0.14.0 (2.19 MB), `heapless` 0.9.3 (0.66 MB), `managed` 0.8.0 (0.07 MB), `hash32` 0.3.1 (0.03 MB),
`stable_deref_trait` 1.2.1 (0.02 MB): 2.97 MB in all, the network stack and what it brings.
Why they differ: the cloud read the features out of `builder/src/main.rs` by the `is_ok()` lines, and says so. `smolnet` is on
unless told not to (`UNAOS_NOSMOLNET`, line 1182, an `is_err()` line). So the image line needs all 45. The rest of the
difference, 32 against 17 MB, was ours: disk blocks and not bytes.

### c. Memory
**With today's rule the kernel build needs a machine with 8 GB or more.**
rustc on the kernel crate peaked at 2,537 MiB resident on our host (one process, 118 s, 6 threads, release, this lane's features).
The cloud measured 3,019 MiB on theirs, with glibc's shared pages in it, for the image line's features.
All Linux programs TOGETHER get at most half the frame pool, and the kept file pages count in it: every frame is an ask of
`usermem::global_room` (`usermem.rs:245`, asked in `linuxabi/vm.rs:201`). The first 96 MiB of a process may come from the kernel heap. In a
6 GB guest (pool 5,874 MiB) that is about 2,985 MiB: such a rustc fits with little left, or not. On 8 GB it is about 3.9 GiB, on 16 GB about 7.9 GiB.
An earlier text here said a process may use the whole pool: that is `vm::limit_pages`, which the shared rule overrides. The cloud's reader found it.
A rustc of that size has not run on UnaOS. The proposed rule is `DESIGN-USERMEM.md`; it is not built.

### d. Disk
Room: the card builder lays content + 25% + 512 MiB, at least 4 GiB. Needed: tree 282 MB (162 MB is docs), crates 32 MB, rust-src 80 MB,
toolchain 530 MB, kernel and program output 392 MB: about 1.3 GB, so it fits. The files are written one at a time, and the
kernel is 20 MB, under the 128 MiB bound of `ftruncate`.
Speed is the weak point. In the guest a program file was read at about 2.7 MiB/s (818320 bytes in 285 ms), and the volume's small commits
wrote about 2.3 MiB/s (112 commits, 10.6 MiB). The rustc driver alone is 232 MB. These are QEMU figures, not the MacBook's SSD.
`rustc hello.rs` took 178 s in the guest and 0.14 s on the host in round 1. Split by phase in round 2 (`cost.rs`, SR10795), one
compile and link of hello with std on the 26 October toolchain, KVM, 6 GB guest, one run each; ms, and disk commands of one
512-byte sector each (`drivers/ahci.rs:684`):

| | first: none kept | first: warm | now: cold | now: warm |
|---|---|---|---|---|
| total ms | 192634 | 106205 | 130919 | **36111** |
| page faults, ms (count) | 94397 (29389) | 40548 (29373) | 93703 (28582) | 5401 (28594) |
| of these, reading pages (reads) | 74405 (22476) | 36045 (6521) | 81973 (7344) | 3719 (1200) |
| all calls, ms (count) | 96868 (4033) | 65064 (4027) | 36460 (4344) | 30135 (4571) |
| munmap (the output's write-back) | 50782 | 34583 | 9044 | 5471 |
| readlink | 15071 | 10557 | 2747 | 2603 |
| open + openat | 9732 | 7007 | 8423 | 8064 |
| stat | 6016 | 4222 | 3200 | 3024 |
| ftruncate | 2787 | 2008 | 3661 | 2991 |
| execve (with the loader) | 8139 | 3723 | 4725 | 3492 |
| getdents64 | 1413 | 1042 | 1431 | 1432 |
| **disk commands** | 1256588 | 975227 | 678464 | **214344** |

"First" and "now" are two boots; other builds loaded the host more in the second (load 11 to 12), so the disk commands compare
better than the ms. Cured: a file's pages and a name's answer are kept, a mapped file's changed pages go home in runs of 256.
Left in the warm run: 0.17 ms of wall time for each disk command. The driver's one sector a command is with the storage builder
(exec-storage); this table is what its gain is read against. The target of 10 s is not met.

A cargo build of the five units took 389 s in the same guest with one job (2,343,104 disk commands). By call: `sendfile` 133 s for 33
calls, `open` 52 s, `execve` 25 s, `stat` 23 s. `sendfile` is how std copies a file; it wrote 4 KiB at a time, and each write
is a commit of the volume. A piece is 256 KiB since, and in the next boot the same build took 326 s with 1,597,066 disk commands, `sendfile` 14 s.

**What must be on the card for the kernel build**, laid by `./arroyo` under `UNAOS_SELFBUILD_KERNEL=1` (SR10884; nothing fetched, 148 MB):

| path | what | from |
|---|---|---|
| `/lib/src/unaos` | the kernel's sources: `unaos/` as committed. The docs are not in it: nothing the kernel compiles names a file outside `unaos/` | `git archive HEAD unaos` |
| `/lib/src/vendor` | the 45 crates of `unaos/Cargo.lock`, and those of std's own beside them: 76 folders | `cargo vendor --offline --versioned-dirs` out of cargo's cache, then rust-src's `library/vendor` |
| `/lib/rustc/lib/rustlib/src` | rust-src, for `-Z build-std=core,compiler_builtins,alloc` | the pin's own component; laid since round 2 |
| `/lib/rustc/bin`, `/apps/LLD.LNX` | rustc, cargo, the linker | as for rung 7 |
| `/lib/src/.cargo/config.toml` | offline; the vendor folder in the place of crates.io; one job; no incremental files; `/apps/LLD.LNX` as linker of `x86_64-unaos`, `x86_64-unknown-uefi` **and of the host's programs** (build scripts, proc-macros: the `[host]` table, since a build with `--target` hands them no flags); `UNAOS_GIT_SHA` | `unaos/fixtures/selfbuild8` |
| `/lib/src/features` | the image line's features | the builder itself (`--features-only`) under `scripts/image-line.env`, without the lines that need a file of the bench |
| `/lib/src/EXPECT` | the four sums of the host's twin | `./arroyo selfbuild-expect` |

The sources are read where they lie and belong to the system; all that a build writes goes to the person's home.
No `cc` is asked for: rustc would, had it no linker named.

### e. External tools
Left to the cloud's exec-rmbp-selftools.

### f. Threads and cores
Needs: nothing more for a first build. Every Linux process is pinned to the verb's core, `sched_getaffinity` answers one CPU, and the futex table
relies on one core. rustc's threads take turns, so a second job gains nothing. Using more cores means a futex table and a fault path
that hold across cores: large, and later.

### g. aarch64
There is no Linux personality on aarch64: no rung runs there.
Pi 4: can take a kernel built on an x86 UnaOS (cross build), not build one.
Orin: the same. A native build needs the personality ported and the aarch64 musl toolchain staged.

### h. Security
Holds today: every file call goes through the volume's access rules as the signed-in person (`anon` without a session); no network sockets; of device
files only `/dev/null`, `/dev/zero` and, with a hardware source of random numbers, `/dev/urandom`; a file mapping cannot be writable and executable.
`getrandom` draws from the kernel's generator (`rand::drbg_fill`); where the processor has no RDRAND, as in QEMU's `qemu64`, that is seeded from timing jitter
and there is no `/dev/urandom`.
Open: addresses are not randomised; RELRO is not re-protected; `getuid` answers 0, so a program
believes it is root. A build script and a proc-macro run any code as the person, with the person's whole home: a build should
get a principal that sees only its source and output folders. A built kernel must be checked before it is installed, and the old one kept bootable.

### Kernel face of the loader (`linuxabi/ldso.rs`)
RELRO by the trampoline's own `mprotect`: nothing new here, but `tramp.S` and `tramp_bytes.rs` change, so the kernel is rebuilt. TLS of
a dlopened object, copied at first `__tls_get_addr`: nothing new. Initial-exec objects: one new method of the `Space` trait,
`thread_pointers()`, is ours to write; until then such a dlopen is refused by name. The staged rustc needs none of the three to compile hello and use a proc-macro.

### Last step: install and boot
Needs: the kernel image written to the boot partition from UnaOS, the old one kept, a restart. Not looked at in this round.

## 4. The next three rungs

**SELFBUILD7: rustc is dependable, then cargo runs.** (Round 2; the ledger has the result.) Goal: rustc compiles hello ten times out of ten,
and the staged cargo builds a two-crate project with a build script, offline. Work: FIONBIO, the E0463 fault, `utimensat`, `linkat`, `statfs`,
mtime by descriptor, the cargo recipe. Size: medium.
`:: SELFBUILD7: rustc_runs=10/10 cargo_version=ok build=ok crates=2 build_rs=ok fresh=ok enosys=[] ms=<n> -> PASS ::`

**SELFBUILD8: one real crate of the kernel's tree, fast enough.** Goal: the pinned nightly and build-std compile `core` and one `no_std` crate of the tree
for the kernel's target, from sources on the volume. Work: the pin's rustc and rust-src staged, the vendor folder, and the time per file page
measured and cut. Size: medium to large.
`:: SELFBUILD8: pin=ok build_std=ok crate=<name> out_sha=<8hex> read_mib_s=<n> peak_mib=<n> ms=<n> -> PASS ::`

**SELFBUILD9: the kernel.** Goal: UnaOS builds `kernel.elf` from its own disk, and that kernel boots. Work: the arroyo steps the
kernel needs, run without bash or replaced; the install and the way back. Size: large.
`:: SELFBUILD9: crates=<n>/<n> kernel_bytes=<n> sha=<8hex> peak_mib=<n> ms=<n> installed=ok booted=<sha> -> PASS ::`

## 5. The build container

It is Ubuntu 26.04 and has no cmake, ninja or clang. There the recipe prints `not staged LLD.LNX reason=tool missing: cmake`, and without clang it
cannot stage `LIB/dyn` and `LIB/rustc`. This round used the host system's own copies, read-only at `/run/host/usr/bin` (cmake 4.3.0, ninja 1.13.2, clang
22.1.8), through wrappers in a scratch folder. Nothing was fetched or installed for that. The packages `cmake`, `ninja-build` and `clang` would
make the container do it alone. That is the owner's choice.
The static `ld.lld` is built once and kept as `target/LLD.LNX`: its build folder is 926 MB, and its last 185 steps took 219 s at `-j4` with a peak of 2.3 GiB in one process.
