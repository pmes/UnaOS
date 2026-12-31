# TARGET-1: x86_64-unknown-unaos built into rustc

`unaos/rustc/` holds the target as the Rust project would take it: two new source files and the platform page, and
`rustc.patch` for their own lines, against the pinned source `76456a688bc0` (1.101.0-nightly).

    unaos/rustc/lay.sh <rustc-src> <out-dir>        # their tree + the target + unaos/std; writes nothing in <rustc-src>
    unaos/rustc/mkpatch.sh <rustc-src> <out-dir>    # take edits back; --list shows the lines per file

Laid on the seat's machine at
`/root/unaos-bench/fetched/rust-src-2026-10-26/rustc-nightly-src`. The copy takes 740 MB: `vendor/` and
`src/llvm-project` are links.

## One fault found in our JSON target: please change it

rustc's own consistency test refused the JSON's fields as they are: **with relocation model `pic` (the default) a target
must have dynamic linking or position-independent executables.** Ours has neither, on purpose. The built-in target says
`relocation_model: Static`. `unaos/x86_64-unknown-unaos.json` still lacks `"relocation-model": "static"`. I did not change
it: it changes the bytes of every program built with it, and the file is in use on `exec-rmbp-native`.

Apart from that line and the description, the two are the same: compared as JSON written by `rustc_target` itself.

## New files

| Path in their tree | What |
| --- | --- |
| `compiler/rustc_target/src/spec/base/unaos.rs` | what holds for UnaOS on any CPU |
| `compiler/rustc_target/src/spec/targets/x86_64_unknown_unaos.rs` | the target; tier 3, `host_tools: false`, `std: true` |
| `src/doc/rustc/src/platform-support/x86_64-unknown-unaos.md` | our page, with the two building sections rewritten for a built-in target |

Shape: Motor OS (base file, `x86_64-unknown-none-elf` for LLVM) with Hermit's linker lines (`rust-lld`, no C compiler).

| Field | Why |
| --- | --- |
| `relocation_model: Static`, `--image-base=0x10000200000` | the kernel's loader applies no relocations and places a program there |
| `max-page-size=0x1000`, `stack-size=0x100000` | whole 4 KiB pages; the loader reads the stack's size from `PT_GNU_STACK` |
| `disable_redzone` | as in the JSON |
| `linker: rust-lld`, `Gnu(Cc::No, Lld::Yes)` | no C toolchain exists for the system |
| `exe_suffix: ".ELF"` | UnaOS's names in `/apps/` |
| `has_thread_local: false`, `singlethread: true` | true of today's kernel and std. **Both flip together** when std has `SYS_SET_TP` and `SYS_THREAD_START` (90, 91): with `singlethread` left on, LLVM may turn atomics into plain loads and stores, and a program with threads would be wrong |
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
| `cargo test -p rustc_target`, their consistency test of every target | 342 pass, ours among them. It failed before the relocation model was set |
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
