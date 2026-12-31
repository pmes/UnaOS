# `*-unknown-unaos`

**Tier: 3**

UnaOS programs with the standard library.

Target triplets available so far:

- `x86_64-unknown-unaos`
- `aarch64-unknown-unaos`

## Target maintainers

To be named when the target is offered to the Rust project. Tier 3 needs at least one.

## Requirements

- Cross-compiled only: there are no host tools for UnaOS.
- `core`, `alloc` and `std` build. `std` calls the kernel directly; there is no libc. The calls, their numbers and
  layouts are in the `unaos-abi` crate, the same for both processors.
- The kernel must have the call that sets a thread's pointer (`SYS_THREAD_PTR`, 90): without it no program of `std`
  starts. Any other call from 82 to 145 that it does not have is an `Unsupported` error from the part of `std` that
  needs it, and never a success that is not true. Memory, sleeping, the console and program arguments then use the
  kernel's older calls.
- Programs are ELF files, linked by `rust-lld` as static PIEs: the kernel chooses the address, applies the relocations,
  which are all relative, and makes `PT_GNU_RELRO` read-only. A kernel that does not needs programs at its fixed address:
  `-C link-args="--no-pie --image-base=<address>"`, with the address from the table below. That needs no other `std`.
  `-C relocation-model=static` is not that form: on `x86_64` its 32-bit addresses do not reach so far.
- The first thread's stack is as large as `PT_GNU_STACK` says, 1 MiB.
- Panics unwind; `panic = "abort"` works too.
- A loader of shared objects must follow this `std`'s rule for the end of a thread: the word that is left for it (below) is
  zero, or points to a structure that begins with a function, which `std` calls with that pointer until the word is zero. UnaOS's
  own, `unaos-dl`, does so since `std` does; an older one beside this `std` crashes when a thread ends.

What the processors do differently:

| | `x86_64-unknown-unaos` | `aarch64-unknown-unaos` |
| --- | --- | --- |
| CPU baseline | `x86-64` (SSE2) | Armv8.0-A with floating point and NEON, little endian; atomics without LSE |
| `extern "C"` | System V AMD64 | AAPCS64; x18 is an ordinary register that calls do not keep |
| The address for a program that is not position-independent | `0x10000200000` | `0x7840200000` |
| A call of the kernel | `syscall`, number in rax, arguments in rdi, rsi, rdx, r10, answer in rax | `svc #0`, number in x8, arguments in x0 to x5, answer in x0; the kernel keeps every other register |
| Thread pointer | FS base | `TPIDR_EL0` |
| Thread-local data | ELF variant II: it ends at the thread pointer. The first word from there is the thread pointer itself | ELF variant I: it begins after two words from the thread pointer |
| Left zero for the system's loader of shared objects | the second word from the thread pointer | the first word from the thread pointer |

On `aarch64` the kernel must let programs use the vector registers, have pages of 4 KiB, and make written code visible to
the instruction cache when pages become executable (`SYS_PROTECT`, `SYS_MAP_FILE`): programs do no cache maintenance.

What `std` does on a kernel that has all of its calls:

| Part | State |
| --- | --- |
| `alloc` | Supported: `std`'s own dlmalloc over memory mappings, given back when free |
| `thread`, `thread_local!`, `sync` | Supported. A thread's name is not told to the kernel |
| `available_parallelism` | The cores that the kernel places a program's threads on; it may keep one of the machine's for itself |
| `env::args`, `env::vars`, `env::current_exe`, `env::set_current_dir` | Supported |
| `env::home_dir` | The signed-in user's, as the kernel says it; `HOME` is not asked. `None` when nobody is signed in: such a program has no home, its current folder is `/`, and its files belong to `anon` |
| `env::temp_dir` | `TMPDIR`, or the folder that the kernel has for the user: nobody else's programs may look into it, and it is empty after a restart. On a system without such folders (its root is a FAT) it is `/var/tmp`, where nothing can be made |
| `env::current_dir` | Supported. An error if the kernel knows no folder for the program |
| `io::stdin`, `io::stdout`, `io::stderr`, `io::pipe`, `is_terminal` | Supported |
| `std::os::unaos::io` | The kernel's handles, owned, borrowed and raw, of files, pipes, sockets, the standard streams and a child's. `HandleExt::set_nonblocking`: a read or a write that would wait is `WouldBlock`, through this handle and not through its duplicates. `HandleExt::terminal_size`: the console's lines and columns, as far as the kernel knows them |
| `std::os::unaos::process` | `CommandExt::handle` gives a child more handles than its three streams, under numbers of the parent's choice. It gets no others. `ChildExt::stop` asks a child and all that comes from it to stop, as Ctrl-C does; `kill` ends the child itself |
| `std::os::unaos::ffi`, `std::os::unaos::fs` | `OsStrExt` and `OsStringExt`, as on Unix; `MetadataExt`: a file's volume, its number there, and whether it is the user's own (`is_owned`). `volume_stat`: how much a volume holds, and how much of that is free |
| `MetadataExt::is_owned` | A new file is its maker's, with three exceptions: in a folder of the system's it is the system's; a file that was there keeps its owner when it is opened with `create`; and a file renamed over another gets the other's owner. `None` on a volume without owners, such as FAT |
| `fs`: files, folders, `read_dir`, `rename`, `rename_noreplace`, `try_clone`, `set_len`, `sync_all` | Supported. `sync_all` also answers `Ok` for a disk that has everything but cannot say that it is on the medium |
| `fs::Dir` | A folder's handle, which stays with the folder when it is renamed. A path that leads out of the folder by `..` is an `InvalidInput` error; an absolute one begins at `/`. Folders are only read, so opening one for writing is an `IsADirectory` error |
| `fs::remove_dir_all` | Goes from handle to handle, so a folder that someone puts in the place of another is not emptied for it. On a kernel without those calls (`SYS_FILE_OPEN_AT`, 140, to `SYS_RENAME_AT`, 144), and on a volume that cannot do it, such as exFAT, it goes by whole paths |
| `fs`: times of a file | Read and set, where the volume keeps them, as finely as it does; Unsupported if it does not. A time that the volume cannot express is an `InvalidInput` error: outside 1980 to 2107 on FAT, and the very first second of 1970 on UnaOS's own volume |
| `fs`: `File::lock` and the others | Supported. They hinder only other locks. To make a shared lock exclusive, `lock` gives it back first; a `try_lock` that fails keeps it |
| `fs`: links, making a file read-only | Unsupported |
| Paths | UTF-8 only; another path is an `InvalidFilename` error |
| `process` | Supported: arguments, variables, a folder, all three streams inherited, piped, from files or empty, exit code, `kill`. Arguments and variables together may be 2 MiB, or the error is `ArgumentListTooLong` |
| `ExitStatus::code` | `None` for a child that was killed or ended by a fault |
| `time` | Supported. `SystemTime` is as fine as the kernel tells it (147; without that call whole seconds). While the clock is not set it begins with 1970 at the machine's start and runs on, and jumps when the clock is set: `std::os::unaos::time::wall_clock_is_set()` |
| `net`: TCP, UDP, timeouts, options, multicast | Supported, IPv4 and IPv6, as far as the machine has them: `::1` always. A read that takes too long is `WouldBlock`, as on Unix. A listener needs no option to take the port of an old connection, and never takes another listener's |
| `net`: whether a program may | The person at the machine is asked before a program reaches another one. No is a `PermissionDenied` error |
| `net`: names | The kernel resolves them, and knows `localhost` |
| `net::hostname` | Supported |
| `is_x86_feature_detected!` | As on every system: the processor's word and `xgetbv`. AVX is there if the kernel keeps its registers |
| `is_aarch64_feature_detected!` | What the kernel says. On one that does not, only what every program of the target may use |
| Unwinding | Supported, by the `unwinding` crate. It finds the tables of the program or shared object it is linked into, and of no other |
| Backtraces | Supported, with names and lines from the program's own file and those of the objects it loaded, if they are not stripped and have the build ID of the code that runs (the linker's `--build-id`). A loader makes its objects known by the C function `dl_iterate_phdr`. Where there are no names, `RUST_BACKTRACE=full` shows addresses and `RUST_BACKTRACE=1` leaves the frames out |

## Building the target

The targets are not built into `rustc`. UnaOS's repository carries them as target files, UnaOS's own files of `std`, and a
patch to the rest of `library/`. For the pinned nightly:

```text
unaos/std/lay.sh <out-dir>
```

makes `<out-dir>/toolchain`, a copy of the installed toolchain whose `rust-src` has the targets. In the Rust tree it
would be built like any other, with `target = ["x86_64-unknown-unaos", "aarch64-unknown-unaos"]` in `bootstrap.toml`.

## Building Rust programs

Rust does not ship compiled artifacts for these targets. Use the toolchain above with, in the program's
`.cargo/config.toml`:

```toml
[build]
target = "<path>/unaos/x86_64-unknown-unaos.json"  # or aarch64-unknown-unaos.json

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
