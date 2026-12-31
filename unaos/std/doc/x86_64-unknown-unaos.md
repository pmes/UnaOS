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
  `Command::output` also need `SYS_WAIT_PID` (82). On a kernel without it they answer `Unsupported`; `status` has started
  the child by then, `output` has not.
- Programs are ELF files, linked by `rust-lld` at the fixed address `0x10000200000`, with a 1 MiB stack. Code, data,
  heap and stack share 64 MiB. The kernel does not relocate programs, so there are no position-independent
  executables and no shared libraries.
- The CPU baseline is `x86-64` (SSE2). Panics abort.
- `extern "C"` is the System V AMD64 convention.

What `std` does today. "Unsupported" is an error from the call, never a success that is not true.

| Part | State |
| --- | --- |
| `alloc` | Supported (dlmalloc over the kernel's heap call) |
| `env::args`, `env::vars` | Supported. A program starts with no variables; a child cannot be given any |
| `env::current_exe` | Unsupported |
| `io::stdout`, `io::stderr` | Supported for UTF-8 text. Other bytes, and a `flush` inside a character, are `InvalidData` errors. As everywhere, an error in what was never flushed is not reported at the end of the program |
| `io::stdin` | Supported. Special keys (Page Up, Ctrl with a digit) arrive as single bytes of 0x80 and above, which `read_line` refuses |
| `fs`: open, read, write, seek, append, metadata, remove | Supported. Two programs that append to one file at the same moment can overwrite each other |
| `fs`: `create_new`, and `create` without `truncate` for a file that is not there | Supported on UnaFS, Unsupported on FAT |
| `fs::read_dir` | Supported. A folder with more than 32 KiB of names that keeps changing is a `ResourceBusy` error |
| `fs`: names with a line break | `InvalidFilename`. In a listing, a file that another program gave such a name can appear as two files; only some of these can be told and are errors |
| `fs::rename` | Supported on UnaFS, Unsupported on FAT. It does not replace a file that exists: `AlreadyExists` |
| `fs`: folders made or removed, links, permissions, locks, `sync_all`, set times, cut to a length other than 0 | Unsupported |
| Relative paths, `env::current_dir` | Supported when a user is logged in; an error that says so otherwise |
| `time` | Supported. `Instant` steps by 1 ms, `SystemTime` by 1 s; `SystemTime::now` panics if the clock was never set |
| `process`: start, `kill` | Supported |
| `process`: exit status | Supported on a kernel with `SYS_WAIT_PID` |
| `process`: child's stdin | `Stdio::piped()` and `Stdio::null()`. `Stdio::inherit()` is Unsupported, **and it is the default of `spawn` and `status`**, so these need one of the other two |
| `process`: child's stdout and stderr inherited | Supported if this program writes to the console. Unsupported if its own output is a pipe, which is so in every child that `std` starts. In the first moments of a program that was started with a pipe, the kernel may not say so yet: a child started then is `Ok` and its output goes only to the console |
| `process`: child's stdout or stderr piped | Unsupported by themselves, and so is plain `Command::output`: a child has one output stream. `std::os::unaos::process::CommandExt::stderr_to_stdout` pipes both as one |
| `process`: variables, another folder, `Stdio::null()` for output, files or other pipes as stdio | Unsupported |
| `thread::spawn` | Unsupported. The target is single-threaded; `sleep` and `yield_now` work |
| `net` | Unsupported |
| Unwinding, backtraces | Unsupported |

About a child's pipe:

- Reading fails with an error if the child wrote more than 64 KiB ahead of the reader, because the kernel drops what does
  not fit. What a child writes to a pipe is also printed on the console.
- Every child takes one of the 8 pipes the whole system has, until its output is read to the end or it has been waited
  for. Without a free one, starting it is a `WouldBlock` error. So is a file the kernel's loader refuses.
- The byte 4 cannot be sent to a child. Writing to a child waits while its input is full or it holds the keyboard.
- The end of a child's input is refused by the kernel in the same two cases. `std` then tries again whenever the program
  reads, writes, sleeps, waits or starts a child, and **a program does not end, by a panic either, before each child whose
  input it writes has been told the end or has ended itself**. If the kernel kills the program or it faults, such a child
  waits for ever.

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
export RUSTFLAGS=--remap-path-prefix=<out-dir>/toolchain/lib/rustlib/src/rust=/rustc/<commit>
<out-dir>/toolchain/bin/cargo build --release --offline
```

## Testing

Copy the program to `/apps/` on a UnaOS system volume and start it from the shell. `unaos/crates/user-std-check` is a
program that checks these parts of `std`, and exits with 0 only if nothing is wrong and UnaOS lacks exactly what the
program lists as lacking.

The Rust test suite does not run on the target: many of `std`'s tests start threads, and the runner needs a remote test
server for UnaOS, which does not exist.

## Cross-compilation toolchains and C code

None. There is no C library and no C toolchain for UnaOS, so C code cannot be linked into programs that expect one.
