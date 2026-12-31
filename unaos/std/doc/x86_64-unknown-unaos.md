# `x86_64-unknown-unaos`

**Tier: 3**

UnaOS programs with the standard library, on x86_64.

## Target maintainers

To be named when the target is offered to the Rust project. Tier 3 needs at least one.

## Requirements

- Cross-compiled only: there are no host tools for UnaOS.
- `core`, `alloc` and `std` build. `std` calls the kernel directly (`syscall`, in `sys/pal/unaos`); there is no libc.
  The calls, their numbers and layouts are in the `unaos-abi` crate.
- The kernel must have the call that sets a thread's pointer (`SYS_THREAD_PTR`, 90): without it no program of `std`
  starts. Any other call from 82 to 117 that it does not have is an `Unsupported` error from the part of `std` that
  needs it, and never a success that is not true. Memory, sleeping, the console and program arguments then use the
  kernel's older calls.
- Programs are ELF files, linked by `rust-lld` at the fixed address `0x10000200000`. The first thread's stack is as
  large as `PT_GNU_STACK` says, 1 MiB. A static-PIE form of the target is ready for a kernel that relocates programs.
- Thread-local data is laid out as the x86-64 ELF rules say (variant II). Of the 64 bytes from the thread pointer on,
  the first word is the thread pointer itself; the second is left zero for the system's loader of shared objects.
- The CPU baseline is `x86-64` (SSE2). Panics unwind; `panic = "abort"` works too.
- `extern "C"` is the System V AMD64 convention.

What `std` does on a kernel that has all of its calls:

| Part | State |
| --- | --- |
| `alloc` | Supported: `std`'s own dlmalloc over memory mappings, given back when free |
| `thread`, `thread_local!`, `sync`, `available_parallelism` | Supported. A thread's name is not told to the kernel |
| `env::args`, `env::vars`, `env::current_exe`, `env::set_current_dir` | Supported |
| `env::current_dir` | Supported. An error in a program that has no folder, as when nobody is logged in |
| `io::stdin`, `io::stdout`, `io::stderr`, `io::pipe`, `is_terminal` | Supported |
| `std::os::unaos::io` | The kernel's handles, owned, borrowed and raw, of files, pipes, the standard streams and a child's |
| `fs`: files, folders, `read_dir`, `rename`, `try_clone`, `set_len`, `sync_all` | Supported, as far as the volume is: `rename` onto a file that exists is Unsupported on a FAT volume. `sync_all` also answers `Ok` for a disk that has everything but cannot say that it is on the medium |
| `fs`: times of a file | Read, where the volume keeps them. Setting them is Unsupported |
| `fs`: links, locks, making a file read-only | Unsupported |
| Paths | UTF-8 only; another path is an `InvalidFilename` error |
| `process` | Supported: arguments, variables, a folder, all three streams inherited, piped, from files or empty, exit code, `kill`. Arguments and variables together may be 2 MiB, or the error is `ArgumentListTooLong` |
| `ExitStatus::code` | `None` for a child that was killed or ended by a fault |
| `time` | Supported. `SystemTime` steps by 1 s, and `SystemTime::now` panics if the clock was never set |
| `net` | Unsupported |
| Unwinding | Supported, by the `unwinding` crate. It finds the tables of the program or shared object it is linked into, and of no other |
| Backtraces | Unsupported |

## Building the target

The target is not built into `rustc`. UnaOS's repository carries it as a target file, UnaOS's own files of `std`, and a
patch to the rest of `library/`. For the pinned nightly:

```text
unaos/std/lay.sh <out-dir>
```

makes `<out-dir>/toolchain`, a copy of the installed toolchain whose `rust-src` has the target. In the Rust tree it
would be built like any other, with `target = ["x86_64-unknown-unaos"]` in `bootstrap.toml`.

## Building Rust programs

Rust does not ship compiled artifacts for this target. Use the toolchain above with, in the program's
`.cargo/config.toml`:

```toml
[build]
target = "<path>/unaos/x86_64-unknown-unaos.json"

[unstable]
build-std = ["std", "panic_unwind"]  # and "panic_abort" for a program with panic = "abort"
json-target-spec = true
```

```text
export RUSTC=<out-dir>/toolchain/bin/rustc
export RUSTFLAGS=--remap-path-prefix=<out-dir>/toolchain/lib/rustlib/src/rust=/rustc/<commit>
<out-dir>/toolchain/bin/cargo build --release --offline
```

## Testing

Copy the program to `/apps/` on a UnaOS system volume and start it from the shell. `unaos/crates/user-std-check`, with
`user-std-child`, checks these parts of `std`, and exits with 0 only if nothing is wrong and the kernel lacks exactly
what it was told on the command line that it lacks.

The Rust test suite does not run on the target: its runner needs a remote test server for UnaOS, which does not exist.

## Cross-compilation toolchains and C code

There is no C library or C toolchain for UnaOS yet, so C code that expects one cannot be linked. `std` is ready for one
in the same program: its `_start` is weak, so that a C library's own is taken, `exit` calls C's `exit` if there is one, and
at the end of a thread `__cxa_thread_finalize` is called if there is one.
