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

**To see it** (`rustc` of 2026-10-26, `library/alloc`): compile `alloc` twice, the second time with `--check-cfg 'cfg(target_os, values("unaos"))'`
added, and compare the two `.rmeta`. The cargo builder measured this; not repeated here.

**Test**: none is added. One that fails without the change needs an exact number of interned symbols, so it would stop testing with the next new symbol.
The existing tests of the attribute (`tests/rustdoc-ui/doc-cfg*`, `tests/rustdoc-ui/lints/doc_cfg_hide*`, `tests/rustdoc-html/doc-cfg/`,
`tests/rustdoc-json/doc_cfg.rs`): TESTRESULT
