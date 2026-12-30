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
Needs: a cargo that runs on UnaOS. Exists: none. **No arroyo recipe stages a cargo**; rustc is staged, cargo is not.
A recipe for the tree's own pin (`nightly-2026-10-26`) would fetch
`https://static.rust-lang.org/dist/2026-10-26/cargo-nightly-x86_64-unknown-linux-musl.tar.xz`,
sha256 `2b6574ad5c388448c7c107ac17fb888a91640f90ced296069a2aab3233445534` (from the local rustup manifest, which gives no size).
The staged rustc is another nightly (2026-07-15, 1.99.0) than the tree's pin (1.101.0). Building the tree needs the pin's rustc too:
`rustc-nightly-x86_64-unknown-linux-musl.tar.xz` of 2026-10-26, sha256 `3d491411df85acc0e1e86446736457868ecb98566c7d9c9db7d8478029ddb100`.

From the kernel side: about 130 syscalls are answered; every other one gets `-ENOSYS` and one `[linuxabi] enosys nr=` line. A strace of a small
offline cargo build on the host used three that linuxabi lacks: `utimensat` (280), `linkat` (265), `statfs` (137). Also: `fstat` by
descriptor gives mtime 0 and path mtimes are whole seconds, which cargo's freshness check reads; there is no `/dev/null`.
At most 16 processes and 12 threads live at once. A fork is copy-on-write but copies page tables and the loader's tables, about 3 MB for a
rustc. A pipe holds 64 KiB. The host-side list comes from the cloud's exec-rmbp-selfsurf.

### b. An offline build
Needs: every crate on the disk. Exists: no vendor folder. The kernel workspace has 87 packages, 45 from the registry, 32 MB unpacked, none from
git. rust-src for build-std is 80 MB.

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
rustc on the kernel crate, on the host, peaked at **2597736 KiB (2.5 GiB)** RSS in one process, over 118 s with 6 threads, release
profile, default codegen units, features of this lane. A process may use 96 MiB plus the whole user frame pool: 5874 MiB in the 6 GB guest. So one such rustc fits
a 6 GB guest and the 16 GB MacBook Pro. Two at once also fit 16 GB. Memory does not block. A rustc of that size has not run on UnaOS.

### d. Disk
Room: the card builder lays content + 25% + 512 MiB, at least 4 GiB. Needed: tree 282 MB (162 MB is docs), crates 32 MB, rust-src 80 MB,
toolchain 530 MB, kernel and program output 392 MB: about 1.3 GB, so it fits. The files are written one at a time, and the
kernel is 20 MB, under the 128 MiB bound of `ftruncate`.
Speed is the weak point. In the guest a program file was read at about 2.7 MiB/s (818320 bytes in 285 ms), and the volume's small commits
wrote about 2.3 MiB/s (112 commits, 10.6 MiB). The rustc driver alone is 232 MB. These are QEMU figures, not the MacBook's SSD.
`rustc hello.rs` took 178 s in the guest and 0.14 s on the host, with 48200 file page faults over rung 6. How much of that is
the disk and how much is the fault path was not split.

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
Holds today: every file call goes through the volume's access rules as the signed-in person (`anon` without a session); no network sockets; no device
files; a file mapping cannot be writable and executable.
Open: `getrandom` is a xorshift over the clock and is not fit for keys; addresses are not randomised; RELRO is not re-protected; `getuid` answers 0, so a program
believes it is root. A build script and a proc-macro run any code as the person, with the person's whole home: a build should
get a principal that sees only its source and output folders. A built kernel must be checked before it is installed, and the old one kept bootable.

### Kernel face of the loader (`linuxabi/ldso.rs`)
RELRO by the trampoline's own `mprotect`: nothing new here, but `tramp.S` and `tramp_bytes.rs` change, so the kernel is rebuilt. TLS of
a dlopened object, copied at first `__tls_get_addr`: nothing new. Initial-exec objects: one new method of the `Space` trait,
`thread_pointers()`, is ours to write; until then such a dlopen is refused by name. The staged rustc needs none of the three to compile hello and use a proc-macro.

### Last step: install and boot
Needs: the kernel image written to the boot partition from UnaOS, the old one kept, a restart. Not looked at in this round.

## 4. The next three rungs

**SELFBUILD7: rustc is dependable, then cargo runs.** First line of the work: no recipe stages a cargo. Goal: rustc compiles hello ten times out of ten,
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
