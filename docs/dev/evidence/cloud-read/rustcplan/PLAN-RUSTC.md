TO BUILD rustc FOR UnaOS WE NEED: the Rust source at our nightly's commit, 4.5 GB (here); a C library: LLVM's own, about 48 small OS bodies, 9 absent functions and the layers under them; the kernel pieces in order: large programs, memory calls, thread calls, one handle table with files and folders, start-a-program and pipes, writable-then-executable memory; THE WHOLE ROAD IS months of work for two seats, ten steps.

# The plan: rustc, LLVM, lld and cargo, native on UnaOS

Every part is the real one, built from the Rust project's own source and written so that they can take
it. Nothing has been built yet. Sizes are my estimates unless marked [measured]. `R/` is
`rustc-nightly-src/`. Lists: Appendix A (every C name the Linux build asks for), Appendix C (the C
library work, call by call, build settings).

## 1. The source and the machine

- Commit 76456a688, LLVM 23.1.4 [measured, `rustc -vV`]. The archive holds everything: LLVM 1.4 GB,
  the outside crates 2.4 GB, compiler 44 MB, library 83 MB. Of the separately kept parts we need
  LLVM, cargo and backtrace. Not needed: gcc, enzyme, tpde, rustc-perf, the books [read: `R/.gitmodules`].
- No second download. The build normally fetches an older compiler to start from; it can use our
  installed nightly instead: `build.rustc`, `build.cargo`, `build.local-rebuild`,
  `llvm.download-ci-llvm = false` [read: `R/bootstrap.example.toml:301,306,489,75`].
- This cloud machine can build the C++ side: 4 cores, 25 GB free. The whole rustc needs more room:
  30 GB for an ordinary build [read: `rustc-dev-guide/src/building/prerequisites.md:18`]; I would
  allow 100 GB. The bench machine has it.

## 2. How a target joins Rust

- One line in `supported_targets` and one new file [read: `R/compiler/rustc_target/src/spec/mod.rs`,
  dev guide `building/new-target.md`]. Motor and Managarm are recent small precedents. Our JSON target
  becomes that file, and changes: threads on, panics that unwind, dynamic libraries allowed.
- Third-tier rules: a named maintainer, MIT or Apache licence, a documentation page, no burden on
  others [read: `R/src/doc/rustc/src/target-tier-policy.md`].
- Our std files already sit where Rust wants them (`library/std/src/sys/*/unaos.rs`). To add: a line in
  `library/std/build.rs`, and unwinding in `library/unwind`, `panic_unwind` and `personality`, with the
  pure Rust `unwinding` crate as Xous does. std needs no C library, and the `libc` crate stays empty.
- rustc is normally one big shared library (`R/compiler/rustc_driver/Cargo.toml`). On UnaOS it is
  linked as one static program: expected to be a small change, not tried. The build system needs a few
  UnaOS lines (`R/src/bootstrap/src/core/build_steps/llvm.rs:925`, `R/compiler/rustc_llvm/build.rs:487`).
- **Proc macros need a loader.** rustc runs them by loading a shared library, and there is no accepted
  static way in this tree [read: `R/compiler/rustc_metadata/src/creader.rs:641-651`]. A macro library
  carries its own std, so a small loader in our std is enough, with no help from the C library.

## 3. What the C++ side needs

LLVM must have threads, localization and wide characters, a combination LLVM's own recipe for this
library leaves off, so expect to repair their code as well as write ours. 46 of the names have no
kernel call (signals, links, file locks, permissions, file times, sockets and so on): each says
"not supported", and by my reading LLVM works without them. C++ threads and Rust threads can live in
one program if both keep one written rule for the thread block; the std seat settles how, before step 5.

## 4. The road

Kernel seat = K; std and toolchain seat = S. Weeks are for one seat.

| | What is made | Who | What you SEE | Size | After |
|---|---|---|---|---|---|
| 1 | The kernel calls: threads, one handle table, files and folders, memory, start a program, pipes, wait | K | One std test program on UnaOS: threads, files, a child program, all passing | 2-4 weeks; partly done | |
| 2 | clang and lld that know the name `unaos`; compiler-rt; the first piece of llvm-libc | S | A C program, built by our clang, prints on the UnaOS console | 2-3 weeks | |
| 3 | Large programs: far above 64 MiB, big stacks, memory paid for at first touch, given back | K | A program with a 200 MB image starts, uses 2 GB and gives it back | 2-4 weeks | 1 |
| 4 | Rust's std complete: native threads, unwinding, the target written inside the Rust tree | S | Rust's own std tests run on UnaOS; a panic is caught; a program built by a rustc that has `unaos` built in | 3-5 weeks | 1 |
| 5 | The rest of llvm-libc, then libunwind, libc++abi, libc++ | S | A C++ program with streams, an exception and threads, some started by Rust | 5-9 weeks | 1, 2 |
| 6 | LLVM and lld | S | lld ON UnaOS links a program, and that program runs | 3-5 weeks | 3, 5 |
| 7 | rustc, built on Linux for UnaOS; the crates that know only Unix and Windows taught UnaOS | S | rustc ON UnaOS compiles hello, links it with lld, it runs. Then the aarch64 kernel crate by crate: it uses no proc macro [measured] | 5-9 weeks | 4, 6 |
| 8 | The loader for proc macros; writable-then-executable memory | S, K | rustc ON UnaOS builds and runs a proc macro, then the x86_64 kernel crates that need two of them | 3-5 weeks | 7 |
| 9 | cargo, with the C libraries it carries (curl, libgit2, SQLite, OpenSSL); file locks; sockets behind the C names | S, K | `cargo build` ON UnaOS makes the UnaOS kernel, and the machine boots it | 4-8 weeks | 8 |
| 10 | Rust's own build run on UnaOS; the same tools for aarch64 | S, K | UnaOS builds its own rustc and cargo, and those build the kernel again: the same bytes. Then the same on the Pi and Orin | 5-10 weeks | 9 |

Steps 1 and 2 start now, side by side; 3 beside 4 and 5. Added up: 34 to 62 seat-weeks, so
**roughly six months to a year with two seats**, if nobody is pulled away. LLVM is built for x86_64 and aarch64 from step 2, so aarch64 programs
can be MADE early; the tools RUN there in step 10. Each step's changes go out in the form Rust and LLVM
accept. Good first gifts, useful to all: the double maths functions, `usleep`, `umask`, the user lookups.

## 5. What you must decide

- May the small file of UnaOS call numbers carry a licence that LLVM and other people's C programs can
  include? It is under GPL now [read: `unaos/crates/una-abi/Cargo.toml:20`]. I read your ruling "must follow their
  standards" as yes.

The download and the C library are settled; nothing else needs you.

## 6. What I do not know

- Whether rustc links as one static program without surprises. Step 7 finds out; if not, the step 8
  loader has to come first and be bigger.
- How many faults wait in libc++ and llvm-libc with everything switched on. Largest doubt in the sizes.
- How much memory a native rustc needs here. Compiling our kernel took 1.1 GB at most in one program
  through the Linux layer [measured]; the image kernel 3.2 GB.
- The exact terms of calls 82-117, which may still change. Appendix C lists seven things to ask of them.
- How our kernel's own network calls fit the C socket names in step 9: not read.
