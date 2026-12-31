# LLVM's C library on UnaOS, first port

**Can Rust's std and LLVM's C library live in one program? Yes.** `unaos/llvm-libc/check/trial` is one static x86_64
program with a Rust `main`. Two `std::thread`s each call one C function that uses a `_Thread_local` variable, `malloc`,
`errno`, a `pthread_mutex`, `pthread_once`, thread-specific data and `printf`. The C library also starts a thread of its
own, and Rust catches a panic at the end. It links with nothing unresolved, and nothing in std had to change beyond the
three weak hooks std already has (`_start`, `exit`, `__cxa_thread_finalize`). It ran right each time on the std
builder's test kernel, which is a Python program on Linux that answers UnaOS's calls. **It was never booted on UnaOS.**

All of this is x86_64. Branch `exec-rmbp-llvmlibc`; std from `exec-rmbp-native` at 1425371933.

## How the two share a program

- **Start.** The linker takes the C library's `_start` (`crt1.o`, strong) over std's (weak). It sets up the first
  thread's thread-local data, the stack guard, arguments, environment and constructors, and calls the `main` that rustc
  writes. std's own start code does not run.
- **Threads.** A std thread has standard ELF thread-local data, laid out by std from the program's own table, so C's
  `_Thread_local` works there at once. The C library's record of the thread is a thread-local variable too, filled on
  first use (`adopt_calling_thread`). There is no call that std has to make.
- **End of a thread.** std drops its thread-locals, then calls `__cxa_thread_finalize`, which runs C++'s
  thread-local destructors and pthread's thread-specific ones. Seen in the trial, in that order.
- **End of the program.** `std::process::exit` calls C's `exit`, which writes out the streams.
- **Nothing else is shared.** Two allocators (dlmalloc in std, Scudo in C) and two sets of output buffers. Lines from
  the two appear in order because both write at each newline.

What could have collided, from the linker's map:

| Name | Outcome |
|---|---|
| `memcpy`, `memmove`, `memset`, `memcmp`, `strlen` | Both have them. compiler_builtins' are weak and stand first, so they are used by both sides and the C library's stay out. No duplicate. C then has the simpler versions; whether that costs speed was not measured. |
| `_Unwind_*` | One provider, the Rust `unwinding` crate. LLVM's libunwind is not linked. |
| `__tls_get_addr` | Not called. The linker turns that code into the static form; the name stays in the symbol table with no use. |
| `main`, `_start`, `exit` | As above. |

One cost: each thread's thread-local data is 52 KiB (0xcf00 bytes), nearly all of it the C library's tables of 1024
thread-specific values and 1024 exit functions, and Scudo's cache. std's threads pay it too in a program that has both.

## What is written

- `unaos/llvm-libc/libc`: 160 files, 8,556 lines, at the paths they have in LLVM's tree. System calls, futex, threads
  and thread-local data, clocks, files and folders, start code, signals, spawn, the bodies of 87 functions, the headers'
  numbers, and the configuration.
- `unaos/llvm-libc/compiler-rt`: 4 files, 340 lines, Scudo's memory and thread hooks.
- `unaos/llvm-libc/llvm-libc.patch`: **+262 -52 lines of theirs in 68 files**, each with its reason in `LINES.md`.
  Three of them mend faults that every system has: `exit` did not write out the streams, thread-specific destructors
  ran once instead of in rounds, and a thread the library did not start had no record.
- `kernel-headers/`, `abi-facts.c`: the kernel's numbers for C, and a program that prints them for
  `unaos/std/abi-check.sh`'s comparison.
- `build.sh`, `lay.sh`, `mkpatch.sh`, `check/`.
- `unaos/llvm`: clang's, LLVM's and the C++ runtimes' lines for the target (see its `LINES.md`). New since its first
  report: `-fno-plt` by default on x86_64, and Scudo and CMake's system name in the cache file. **No clang was built.**

## What builds

`build.sh`, offline, in two to three minutes with clang 18, no warning or error and no version check changed: `crt1.o`,
`libc.a`, `libm.a`. 877 entry points: 609 in libc, 268 in libm. With every object of both archives forced into one link,
one strong name is missing: `__umodti3`, for `fmodl`, which compiler-rt's builtins have. A C program that uses `fmodl`
needs those builtins; Rust programs have them already.

clang 18 alone was enough for the whole C library. It stops at the names that `unaos/llvm` adds: without them the
flags of that target are given by hand in `build.sh`.

## Memory

Scudo reserves with protection 0, opens with 97 and gives back with protection 0 or 96, as the kernel charges. On x86_64
a size class has 4 GiB of addresses. On aarch64 the regions are 256 MiB each and not in one run, the values Scudo has
for Fuchsia's 39-bit riscv64, to fit 29 GiB; nothing on aarch64 was compiled. Pages of a size class that is still in
use are not given back.

## The first boot

`hello.ELF` beside this file, from `unaos/llvm-libc/check/hello.c`. One PASS or FAIL line for each thing; exit code =
number of FAIL lines; `hello.expected.txt` has all of its output.
`build.sh` makes the same bytes from any folder (sha256 6254169b...).

- Start: `hello.ELF /var/tmp/hello-c.txt`, the whole path of a file it may write and remove. Without a word it uses
  `hello-c.txt` in the current folder and needs 115.
- It ends early without 2, 56, 90, 95, 96, 97 or 102. A FAIL line without 94, 100, 101, 105, 108 or 114. It also makes 5
  and 117 and goes on without them.

## Not done

- **aarch64**: the start and thread entry stop with `#error`; the rest was never compiled.
- **Answer "not supported"**, because the kernel has no such thing: signals, `fork`, `exec*`, `link`, `symlink`,
  `chmod`, `chown`, `alarm`, `setsid`, shared memory, `msync`, resource limits, and `fcntl` beyond what handles do.
- **Not in the library at all**: sockets, `epoll`, `select`, `termios`, `ioctl`, `readv`/`writev`, the `*at` family,
  scheduler calls, `usleep`, `umask`, `getpwnam_r`, `getpwuid_r`. `regex` and `swprintf` are left out because LLVM's
  own are stubs that never work. LLVM 23 has no `sinh`, `cosh`, `tanh`, `erf` for double.
- C++ (libc++, libc++abi) was not built on it.
- LLVM's own tests of the C library were not run for UnaOS; they need a program runner for it.

## Cannot be known without a boot

- Anything the test kernel answers more kindly than the real one: it uses Linux's memory, futexes and threads.
- Most of the calls are in no kernel that can be started yet: of the 103 facts compared with the std branch's una-abi, 21
  are the same, none differs, and 82 the kernel does not have.
- `START_INFO` 3, the arguments of any length, is in no kernel branch. Until then the arguments page is used.
- Whether 24 MiB opened at once by `hello.ELF`, and 52 KiB for each thread, suit the real memory limits.

## For anyone who links C for UnaOS

**Do not link with LLD 18**, the one installed here. When it turns a GOT load into a constant in a static program above
2 GiB it writes only 32 bits of the address, with no message. The first `hello.ELF` crashed on it. The nightly's
`rust-lld` (23.1.4), which rustc uses, checks the range and is right.
