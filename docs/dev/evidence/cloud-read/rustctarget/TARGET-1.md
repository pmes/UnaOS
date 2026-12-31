# TARGET-1: x86_64-unknown-unaos built into rustc

`unaos/rustc/` holds the target as the Rust project would take it: two new source files and the platform page, and
`rustc.patch` for their own lines, against the pinned source `76456a688bc0` (1.101.0-nightly).

    unaos/rustc/lay.sh <rustc-src> <out-dir>        # their tree + the target + unaos/std; writes nothing in <rustc-src>
    unaos/rustc/mkpatch.sh <rustc-src> <out-dir>    # take edits back; --list shows the lines per file

Laid on the seat's machine at
`/root/unaos-bench/fetched/rust-src-2026-10-26/rustc-nightly-src`. The copy takes 740 MB: `vendor/` and
`src/llvm-project` are links.

## The relocation model is `pie`

Our JSON left it at the default, `pic`, and rustc's own consistency test refuses that for a target with neither dynamic
linking nor position-independent executables (`spec/consistency.rs:266`). I then set `static`, as the test's message
says, **and that was wrong**: I had not linked a program with it. Our programs sit at `0x10000200000`, and the static
model makes 32-bit addresses. The std builder found it; reproduced here: rust-lld refuses 20 relocations, `R_X86_64_32`
and `R_X86_64_32S`, as out of range.

`RelocModel::Pie` makes position-independent code that still links at the one fixed address. The test accepts it: it forbids
only `Pic` here. No other target in their tree uses `Pie`, and none uses the large code model for x86 either: no
x86-64 target in the tree is linked at a fixed address above 4 GiB. I took `Pie` because the large model pays
with a 64-bit address load at each reference, and because the step to `Pic` and static PIE, once the kernel's loader
applies `R_X86_64_RELATIVE`, changes no generated code of ours.

Compared as `rustc_target` writes them, the built-in target and `unaos/x86_64-unknown-unaos.json` at `0b87ce349c` differ
only in the description.

## New files

| Path in their tree | What |
| --- | --- |
| `compiler/rustc_target/src/spec/base/unaos.rs` | what holds for UnaOS on any CPU |
| `compiler/rustc_target/src/spec/targets/x86_64_unknown_unaos.rs` | the target; tier 3, `host_tools: false`, `std: true` |
| `src/doc/rustc/src/platform-support/x86_64-unknown-unaos.md` | our page, with the two building sections rewritten for a built-in target |

Shape: Motor OS (base file, `x86_64-unknown-none-elf` for LLVM) with Hermit's linker lines (`rust-lld`, no C compiler).

| Field | Why |
| --- | --- |
| `relocation_model: Pie`, `--image-base=0x10000200000` | the kernel's loader applies no relocations and places a program there |
| `max-page-size=0x1000`, `stack-size=0x100000` | whole 4 KiB pages; the loader reads the stack's size from `PT_GNU_STACK` |
| `disable_redzone` | as in the JSON |
| `linker: rust-lld`, `Gnu(Cc::No, Lld::Yes)` | no C toolchain exists for the system |
| `exe_suffix: ".ELF"` | UnaOS's names in `/apps/` |
| `has_thread_local: true`, no `singlethread` | std on threads (`0b87ce349c`). **The target now needs that std**: without `singlethread` rustc sets `target_has_threads`, and the earlier std stops with "Using no_threads implementation on a target with threads" |
| `dynamic_linking`, PIE, families | the defaults: none |

## Their lines we change

+15 -4 in 10 files. Six lines are the target; the rest is their documentation and tests.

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
If `unaos-abi` is ever taken from crates.io, tidy's `PERMITTED_STDLIB_DEPENDENCIES` needs its name.

## Checks

| Check | Result |
| --- | --- |
| `x.py test tidy`, offline, installed toolchain as stage 0, on the tree with target and std | PASS. Nothing asked for the network |
| the same without the assembly test's three lines | FAILS, naming `x86_64_unknown_unaos` |
| tidy's parts that need git history or `rustfmt.toml` | NOT RUN: the source archive has neither |
| `cargo test -p rustc_target`, their consistency test of every target | 342 pass, ours among them. It failed with `pic` |
| links, through a JSON with exactly the built-in values, std at `0b87ce349c`: a program with threads, files, a child and thread-local variables | links at the fixed address, no relocations left; a thread-local is one read of `fs:0` and an offset, no call |
| the same program with `static` | FAILS as above |
| `std-check` with those values | does not compile at `0b87ce349c` (3 errors: `stderr_to_stdout` is gone). With the std of `7eefcd3757` and `singlethread` added, the one thing that std needs: links, no relocations, `elf-entry-check.sh` PASS |
| running any of these | NOT RUN |
| `elf-entry-check.sh` on the first program | FAIL, and a false alarm: `_start` is now 13 bytes ending in a jump, and the script reads the `int3` padding after it as instructions. The script needs to stop at the jump |
| rustfmt on the two files | clean, with `unaos/std/rustfmt.toml`, which is not their file |
| the assembly, UI and rustdoc tests changed above | NOT RUN: they need a built rustc. The expected texts are edited by hand |
| a rustc that has the target built in | NOT RUN: no LLVM build in this job |

## Left out

- **`aarch64-unknown-unaos`.** std has no aarch64 system calls, and the kernel puts programs elsewhere there. The base file
  is ready for it.
- **Maintainers' names** on the page. Tier 3 demands at least one.

## Their advice on the order

`target-tier-policy.md`, "Adding a new target": first offer a minimal target without std, so that the crates `cc` and
`libc` can learn the name from rustc, then std. The target here stands alone for that: `lay.sh --no-std`.
