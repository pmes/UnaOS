# For the Rust project, kept here: not sent

Nothing is published until the owner says so. The change is in `unaos/rustc/rustc.patch`, file `compiler/rustc_attr_parsing/src/attributes/doc.rs`; it names no
system and stands alone. Found by comparing metadata of a rustc for UnaOS with the released nightly's (the cargo builder).

**Title**: Keep the source order of the names in `#[doc(auto_cfg(hide(...)))]`

**Description**:

`parse_auto_cfg` collects the names of one `hide(...)` or `show(...)` in an `FxHashSet<Symbol>`, then walks the set and enters each into
`CfgHideShow::values`, an `FxIndexMap`. `Symbol` hashes by its index, so the order of the walk depends on how many symbols were interned before: on
which names the compiler knows, and on its command line. The map keeps that order, and it is written into crate metadata and into rustdoc's JSON output.

So two compilers that differ in one unrelated pre-interned symbol write different metadata for the same source, and so does one compiler with and
without a `--check-cfg` that brings a new name. `alloc`, with three names in its `#![doc(auto_cfg(hide(...)))]`, shows it, and through `alloc`'s hash so does every crate above it.

Use an `FxIndexSet`: the names stay in the order in which they are written. The `#[allow(rustc::potential_query_instability)]` on the loop is no longer needed.

**To see it**:

    #![feature(doc_cfg)]
    #![doc(auto_cfg(hide(no_a, no_b, no_c, no_d, no_e, no_f, no_g, no_h, test, target_os)))]
    pub fn f() {}

`rustc --crate-type lib --emit metadata`, once plain and once with `--check-cfg 'cfg(target_os, values("zzqx1", "zzqx2", "zzqx3"))'`. The two `.rmeta`
differ with the nightly of 2026-10-26 and are the same with this change. Done here, on Linux.

**Test**: none is added. A run-make test that does the above would be the shape, if they want one.

## Checked here (not part of the description)

`x.py test` for the attribute's tests needs LLVM, which this machine does not build: NOT RUN. In its place, the changed rustdoc against the released one of
the same commit, on the files of those tests: the 12 in `tests/rustdoc-ui` with the attribute (doctests left out) print the same; for 9 files of
`tests/rustdoc-html` the pages are the same but for the version text; `tests/rustdoc-json/doc_cfg.rs` gives the text its test asks for. Tidy passes.

On a machine with LLVM: `python3 x.py test --stage 1 --no-fail-fast tests/rustdoc-ui/doc-cfg.rs tests/rustdoc-ui/doc-cfg-2.rs tests/rustdoc-ui/doc-cfg-3.rs
tests/rustdoc-ui/doc-cfg-4.rs tests/rustdoc-ui/lints/doc_cfg_hide.rs tests/rustdoc-ui/lints/doc_cfg_hide-2.rs tests/rustdoc-html/doc-cfg tests/rustdoc-json/doc_cfg.rs`
