# The staged musl rustc and rust-lld under the host loader (ldrun)

Run on 2026-12-30 on the build host, offline. ldso_core at `0ee515dcc` (`src/bin/ldrun.rs`, feature `host`), tree `227eb2e6a`.
Staged objects: rustc 1.99.0-nightly (da80ed070 2026-07-14), host x86_64-unknown-linux-musl, LLVM 22.1.8.
Library path: `target/LIB/dyn` (musl `libc.so`, `libgcc_s.so.1`). `T` is `unaos/target`.

## Refusals by name

None. No run below printed a loader refusal, so there is no refusal line to quote.

| run | exit | what it printed | wall | peak RSS |
|---|---|---|---|---|
| `rustc --version` | 0 | `rustc 1.99.0-nightly (da80ed070 2026-07-14)` | 0.02 s | 64688 KiB |
| `rustc -vV` | 0 | host `x86_64-unknown-linux-musl`, LLVM 22.1.8 | 0.02 s | 66532 KiB |
| `rustc -C codegen-units=1 -O hello.rs`, linked by the host's `ld.lld` | 0 | the result printed `hello from rustc on ldso_core: sum=55` | 0.14 s | 191984 KiB |
| `rustc -O hello.rs`, linked by the staged `rust-lld`, itself under ldrun | 0 | the same line | 0.18 s | 194340 KiB |
| `rustc --crate-type proc-macro pm.rs` | 0 | nothing | 0.16 s | 197440 KiB |
| `rustc user.rs --extern pm=libpm.so` (dlopen of the proc-macro) | 0 | the result printed `proc_macro: derived Hello for Probe` | 0.08 s | 170176 KiB |
| `rustc bad.rs` (a type error, on purpose) | 1 | `E0308`, the normal diagnostic | 0.04 s | 167180 KiB |
| `rust-lld -flavor gnu --version` | 0 | `LLD 22.1.8 (... 52ed14fc...) (compatible with GNU linkers)` | 0.00 s | 43740 KiB |

`--stats` for rustc: objects=4 pages_mapped=57014 relocs=265481 lookups=13882 file_bytes_read=9612423 load_ms=19 to 21.
`--stats` for rust-lld: objects=3 pages_mapped=35337 relocs=912 lookups=819.

No cargo was run: no recipe stages one.

## Where the program-header table is

| object | e_phoff | first PT_LOAD | table inside a PT_LOAD |
|---|---|---|---|
| `bin/rustc` (9528 bytes, DYN) | 64 | offset 0, 0x998 bytes | yes |
| `lib/librustc_driver-3a02c43c96fe1fbd.so` (231826648 bytes, DYN) | 64 | offset 0, 0xd8b8cc8 bytes | yes |
| `rust-lld` (163725336 bytes, EXEC at 0x400000) | 64 | offset 0, 0x86989e9 bytes | yes |

The driver as it is in the upstream archive, before the recipe strips it, also has e_phoff 64 inside its first PT_LOAD.
So "program-header table out of range" is not met by this musl nightly. The musl build of the tree's own pin (2026-10-26) was not looked at: it is not on this machine.

## The kernel's loader on the same objects

The kernel face loaded the same rustc with the same counts (pages_mapped=57014 relocs=265481 lookups=13882), in 5.4 to 7.3 s in QEMU against 0.02 s here.
It skipped `rust-lld`: `skip(window): ET_EXEC at 0x400000..0x8d34000 is outside the image window 0x10000..0x4000000`.

# Again, on the pin's toolchain and the cloud's loader

Run on 2026-12-30 on the build host, offline. ldso_core from 715290e13 with our SR10242 kept (`Space::open` may answer an
error). Staged objects: rustc 1.101.0-nightly (76456a688 2026-10-25), cargo 1.101.0-nightly (cad07cf8e 2026-10-23), LLD
23.1.4, all host x86_64-unknown-linux-musl. Library path as before.

Refusals by name: **none**. No run printed a loader refusal.

| run | exit | what it printed | wall | peak RSS |
|---|---|---|---|---|
| `rustc --version` | 0 | `rustc 1.101.0-nightly (76456a688 2026-10-25)` | 0.04 s | 39384 KiB |
| `rustc -C codegen-units=1 -O hello.rs`, host `ld.lld` | 0 | the result printed `hello from rustc on ldso_core: sum=55` | 0.19 s | 154796 KiB |
| the same, linked by the staged `rust-lld` under ldrun | 0 | the same line | 0.21 s | 157972 KiB |
| `rustc --crate-type proc-macro pm.rs` | 0 | nothing | 0.15 s | 164820 KiB |
| `rustc user.rs --extern pm=libpm.so` (dlopen) | 0 | the result printed `proc_macro: derived Hello for Probe` | 0.08 s | 137608 KiB |
| `rustc bad.rs` (a type error, on purpose) | 1 | the normal diagnostic | 0.07 s | 130740 KiB |
| `rust-lld -flavor gnu --version` | 0 | `LLD 23.1.4 (...f738f3b0...) (compatible with GNU linkers)` | 0.00 s | 21056 KiB |
| `cargo --version` | 0 | `cargo 1.101.0-nightly (cad07cf8e 2026-10-23)` | 0.02 s | 16860 KiB |

| object | bytes | type | e_phoff | RELRO | IRELATIVE relocations |
|---|---|---|---|---|---|
| `bin/rustc` | 9528 | DYN | 64 | yes | 0 |
| `lib/librustc_driver-dee6c51b44641aa9.so` | 237877968 | DYN | 64 | yes | 0 |
| `bin/cargo` | 47119328 | DYN | 64 | yes | 0 |
| `rust-lld` | 165843672 | EXEC at 0x400000 to 0x8ee7e18 | 64 | yes | 0 |
| `LIB/dyn/libc.so` (relinked by our recipe) | 1699024 | DYN | 64 | yes | 0 |

So on musl neither the far program-header table nor IFUNC is met. libc.so starts with its RELRO locked.
The loader's own host tests: 6 + 2 + 14 pass. `tests/toolchain.rs` fails here before it reaches the loader: its fixture
`fixtures/gnu/build.sh` links the host's static glibc and ld.lld answers `duplicate symbol: __modf_avx` (this host's libc.a
and libm.a both hold it).
