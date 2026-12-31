# DEMUX-TEST-KIT (LEDGER SR1488): ONE test kit other crates use, never in a product build

## The form (the smallest honest one)

- `demux_core::testkit` (src/testkit.rs, no_std + alloc, CHARTER line) behind the feature `testkit`, OFF by default.
  It holds what demux_core's own tests had as private copies: the counting source `Src` (tests/spans_src), the generated
  2-hour films `Fmp4` (+ mfra) and `Webm` without Cues with `sizes` / `SECONDS` / `CALL_MAX` (tests/spans_heap), and
  the progressive `Film` written by `build::Mp4Stream` over the `Keep` sink (tests/spans_table), one `pay(off)`.
- ONLY a dev-dependency turns it on. demux_core's own tests take it through the crate itself:
  `[dev-dependencies] demux_core = { path = ".", features = ["testkit"] }` (cargo's way to give a crate's own tests a
  feature; resolver 2 keeps dev features out of normal builds). Another crate's tests add the same line with their path.
- Cost: one line in the root Cargo.lock (demux_core's dependency list gains `demux_core`, the dev edge). The kernel
  workspace and every `unaos/crates/user-*` lock are unchanged (`cargo metadata --offline --locked` rc 0 in each).
- Held by logs/sr1488-cargo-tree.txt: the product tree (root workspace, normal + build edges, every target), the kernel
  workspace and user-stria resolve demux_core with `default` only (testkit hits 0; user-aether does not link it); the
  control (dev edges) shows `feature "testkit"`; the go-red (testkit in `default`) shows it in the product tree.
- The kit compiles inside the no_std lib (`cargo check -p demux_core --features testkit` rc 0).

## Moved onto it (demux_core's own tests)

tests/spans_src/mod.rs (`pub use demux_core::testkit::Src`), tests/spans_heap.rs (the films, `sizes`, `SECONDS`,
`CALL_MAX`), tests/spans_table.rs (`film`). Every test of those binaries passes unchanged in what it asserts (the
measured pins of spans_heap and spans_table hold on the kit's generators).

## Owed (other crates' tests, not edited here)

- handlers/stria/tests/longplay.rs (on exec-rmbp-striarender, not in this tree): its verbatim copy of the counting
  reader and the generated film -> `demux_core::testkit` through a stria dev-dependency with the feature.
- unaos/libs/media/audio_core/tests/spans_door.rs and tests/paged_door.rs, libs/gneiss_pal/tests/paged_timing.rs: each
  carries a small `Src` of its own -> `demux_core::testkit::Src`.
