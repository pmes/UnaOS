# `x86_64-unknown-unaos`

**Tier: 3**

UnaOS programs with the standard library, on x86_64.

## Target maintainers

To be named when the target is offered to the Rust project. Tier 3 needs at least one.

## Requirements

- Cross-compiled only: there are no host tools for UnaOS.
- `core`, `alloc` and `std` build. `std` calls the kernel directly (`syscall`, in `sys/pal/unaos`); there is no libc.
  Its numbers and layouts are in the `unaos-abi` crate.
- The kernel must have the path calls, `SYS_SPAWN_PATH` and the pipe calls. `Child::wait`, `Command::status` and
  `Command::output` also need `SYS_WAIT_PID` (82); on a kernel without it they answer `Unsupported`.
- Programs are ELF files, linked by `rust-lld` at the fixed address `0x10000200000`, with a 1 MiB stack. Code, data,
  heap and stack share 64 MiB. The kernel does not relocate programs, so there are no position-independent
  executables and no shared libraries.
- The CPU baseline is `x86-64` (SSE2). Panics abort.
- `extern "C"` is the System V AMD64 convention.

What `std` does today:

| Part | State |
| --- | --- |
| `alloc` | Supported (dlmalloc over the kernel's heap call) |
| `env::args`, `env::vars` | Supported. A program starts with no variables; a child cannot be given any |
| `env::current_exe` | Unsupported |
| `io::{stdin, stdout, stderr}` | Supported. Output is UTF-8 only; stdout and stderr are one stream |
| `fs`: open, read, write, seek, append, list, metadata, remove, rename | Supported. Appending is not atomic between programs. `rename` does not replace a file that exists: it answers `AlreadyExists` |
| `fs`: folders made or removed, links, permissions, locks, `sync_all`, set times, cut to a length other than 0 | Unsupported |
| `time` | Supported. `Instant` steps by 1 ms, `SystemTime` by 1 s; `SystemTime::now` panics if the clock was never set |
| `process`: start, pipe to stdin and stdout, `kill` of a piped child | Supported |
| `process`: exit status | Supported on a kernel with `SYS_WAIT_PID` |
| `process`: variables, another folder, `Stdio::null` for output, files as stdio, a separate stderr | Unsupported |
| `thread::spawn` | Unsupported. The target is single-threaded; `sleep` and `yield_now` work |
| `net` | Unsupported |
| Unwinding, backtraces | Unsupported |

Reading a child's stdout fails with an error if the child wrote more than 64 KiB ahead of the reader, because the
kernel drops what does not fit.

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
build-std = ["std", "panic_abort"]
json-target-spec = true
```

```text
export RUSTC=<out-dir>/toolchain/bin/rustc
<out-dir>/toolchain/bin/cargo build --release --offline
```

## Testing

Copy the program to `/apps/` on a UnaOS system volume and start it from the shell. `unaos/crates/user-std-check` is a
program that checks each part of `std` listed above and exits with the number of failures.

The Rust test suite does not run on the target: most of `std`'s tests start threads, and the runner needs a remote test
server for UnaOS, which does not exist.

## Cross-compilation toolchains and C code

None. There is no C library and no C toolchain for UnaOS, so C code cannot be linked into programs that expect one.
