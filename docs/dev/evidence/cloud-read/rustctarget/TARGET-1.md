# TARGET-1: x86_64-unknown-unaos and aarch64-unknown-unaos built into rustc

`unaos/rustc/` holds the targets as the Rust project would take them: three new source files and the platform page, and
`rustc.patch` for their own lines, against the pinned source `76456a688bc0` (1.101.0-nightly).

    unaos/rustc/lay.sh <rustc-src> <out-dir>        # their tree + the target + unaos/std; writes nothing in <rustc-src>
    unaos/rustc/mkpatch.sh <rustc-src> <out-dir>    # take edits back; --list shows the lines per file

Laid on the seat's machine at
`/root/unaos-bench/fetched/rust-src-2026-10-26/rustc-nightly-src`. The copy takes 740 MB: `vendor/` and
`src/llvm-project` are links.

## One static file per program, and objects that it may load

Three demands met in one spec, and no two conflict:

| Demand | Fields |
| --- | --- |
| programs are one static file | `crt_static_default`, `crt_static_respected` |
| rustc makes proc-macro objects for UnaOS (`dynload/DYNLOAD-1.md`) | `dynamic_linking`, `crt_static_allows_dylibs`, `relocation_model: Pic`. With `Pie` the object does not link |
| `rustc_driver` is not a dynamic library | none of its own: bootstrap asks whether the target links programs statically by default. MISSING-1, section 5 |

VxWorks and Linux on WebAssembly have the same three `crt_static` fields.

The model was first `static`, **which was wrong**: programs sit at `0x10000200000`, and it makes 32-bit addresses (rust-lld
refuses 20 relocations as out of range; the std builder found it). Then `pie`, until proc-macro objects needed `pic`.
rustc's consistency test accepts `pic` because the target now has dynamic linking.

**Static PIE** is the default since the kernel's loader passed its test on both processors (`exec-waitpid` 5a9cf6951): `position_independent_executables`,
`static_position_independent_executables`, `relro_level: Full`, and no `--image-base`. rustc links with `-static -pie --no-dynamic-linker -z text -z relro -z now`.
A program at the old address, with the same std: `-C link-args="--no-pie --image-base=0x10000200000"` (aarch64: `0x7840200000`).
`-C relocation-model=static` is not that form: its code has 32-bit addresses on x86_64, and the link fails at that address.

As `rustc_target` writes them, the targets say what the two JSON files in `unaos/` say; the text differs in
the description and in fields that name a default.

## New files

| Path in their tree | What |
| --- | --- |
| `compiler/rustc_target/src/spec/base/unaos.rs` | what holds for UnaOS on any CPU |
| `compiler/rustc_target/src/spec/targets/x86_64_unknown_unaos.rs` | the target; tier 3, `host_tools: false`, `std: true` |
| `compiler/rustc_target/src/spec/targets/aarch64_unknown_unaos.rs` | the same for aarch64, by `exec-rmbp-arm64`: its fields are explained in `arm64/ARM64-1.md` |
| `src/doc/rustc/src/platform-support/unaos.md` | one page for both, with the two building sections rewritten for a built-in target |

Shape: Motor OS (base file, `x86_64-unknown-none-elf` for LLVM) with Hermit's linker lines (`rust-lld`, no C compiler).

| Field | Why |
| --- | --- |
| the two `position_independent` fields, no `--image-base` | the kernel places and relocates a program |
| `relro_level: Full` | the loader makes `PT_GNU_RELRO` read-only; every address is known at the start, so the tables can be in it |
| no `panic_strategy` | the default, unwind: std has an unwinder (`unwind/UNWIND-1.md`) |
| `max-page-size=0x1000`, `stack-size=0x100000` | whole 4 KiB pages; the loader reads the stack's size from `PT_GNU_STACK` |
| `disable_redzone` | as in the JSON |
| `linker: rust-lld`, `Gnu(Cc::No, Lld::Yes)` | no C toolchain exists for the system |
| `exe_suffix: ".ELF"` | UnaOS's names in `/apps/` |
| `has_thread_local: true`, no `singlethread` | std on threads (`0b87ce349c`). **The target now needs that std**: without `singlethread` rustc sets `target_has_threads`, and the earlier std stops with "Using no_threads implementation on a target with threads" |
| families | the default: none |

## Their lines we change

For the x86_64 target alone, +15 -4 in 10 files, and one or two lines more in five of them for aarch64; what `rustc.patch` has beyond them is in MISSING-1, section 5. Six lines are the target; the rest is their documentation and tests.

| File | + - | Why |
| --- | --- | --- |
| `compiler/rustc_target/src/spec/mod.rs` | 2 0 | the list of targets; the `Os` list, from which `--check-cfg` takes its known `target_os` values |
| `compiler/rustc_target/src/spec/base/mod.rs` | 1 0 | names the base file |
| `src/librustdoc/clean/cfg.rs` | 1 0 | "UnaOS" in documentation; the match has no default, so it does not compile without it |
| `src/bootstrap/src/core/sanity.rs` | 1 0 | `STAGE0_MISSING_TARGETS`: the older compiler that starts the build does not know the target. They remove such lines at the next version |
| `src/doc/rustc/src/platform-support.md`, `SUMMARY.md` | 2 0 | the row and the page |
| `tests/assembly-llvm/targets/targets-elf.rs` | 3 0 | tidy demands an assembly test for every target |
| `tests/ui/check-cfg/well-known-values.stderr`, `cfg-crate-features.stderr` | 3 3 | the printed list of `target_os` values, and "18 more" to "19 more" |
| `tests/rustdoc-html/doc-cfg/all-targets.rs` | 2 1 | the documentation test that names every system |

Not needed: bootstrap's skip that Motor has (`sanity.rs`, `target.contains("motor")`), `library/unwind`, tidy's lists.
If std ever takes `unaos-abi` from crates.io, tidy's `PERMITTED_STDLIB_DEPENDENCIES` needs its name.

## Checks

| Check | Result |
| --- | --- |
| `x.py test tidy`, offline, installed toolchain as stage 0, with everything laid | PASS |
| the same without the assembly test's three lines | FAILS, naming `x86_64_unknown_unaos` (seen on the first version) |
| tidy's parts that need git history or `rustfmt.toml` | NOT RUN: the source archive has neither |
| `cargo test -p rustc_target`, their consistency test of every target | 343 pass, with both targets as static PIEs |
| `std-check` with exactly the built-in values, but still `panic=abort` | links: static, no interpreter, no relocations, `elf-entry-check.sh` PASS |
| a proc-macro object with the same | links: a shared object that needs no library. `main` was left undefined by the std of that hour; std has since made it weak |
| a program with thread variables, a table of functions, a caught panic, by the installed rustc with the flipped JSON files, both processors | PIE: `DYN`, no interpreter, `BIND_NOW`, 503 (x86_64) and 495 (aarch64) relocations, all relative. Fixed form: `EXEC` at the two addresses, by link arguments alone |
| the same four files through the kernel's own rule (`elf_core`, `native_gate`, at 5a9cf6951), on Linux | PASS |
| the same on the test kernel, x86_64 | both forms run; a backtrace of the PIE has names when it has a build ID |
| the same on UnaOS, and aarch64 anywhere | NOT RUN |
| the assembly, UI and rustdoc tests changed above | NOT RUN: they need a built rustc. The expected texts are edited by hand |
| a rustc that has the target built in | NOT RUN: no LLVM build in this job |

## Left out

- **Maintainers' names** on the page. Tier 3 demands at least one.

## Their advice on the order

`target-tier-policy.md`, "Adding a new target": first offer a minimal target without std, so that the crates `cc` and
`libc` can learn the name from rustc, then std. The target here stands alone for that: `lay.sh --no-std`.
