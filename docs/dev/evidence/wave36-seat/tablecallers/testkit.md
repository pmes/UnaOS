# TESTKIT (SR1511): callers' private reader fixtures replaced by demux_core's testkit (SR1488)

Census of the brief's four crates' tests at 72627c11f (every `impl ReadAt for` and every copy of the kit's films):

| crate | file | fixture | the kit's | moved |
|---|---|---|---|---|
| gneiss_pal | tests/paged_timing.rs | `Src(Vec<u8>)`, 32 KiB a call | `testkit::Src::new(bytes, 32 * 1024)` | yes |
| stria | tests/longplay.rs | `SECONDS`, `CALL_MAX`, `sizes`, `pay`, `Fmp4` (+ mfra) and its counting `ReadAt` | `testkit::{Fmp4, SECONDS}` | yes (diff -w against src/testkit.rs: equal but `alloc::vec!` and where `pay` sits) |
| stria | tests/spans_player.rs `BusyOnce`, `Counted` | wrappers over another source (busy once at a call; a byte counter over a `ReadAt`) | none (the kit's `Src` owns its bytes) | no |
| stria | tests/playerface.rs `Counted` | a byte counter whose figure a pinned budget reads | none equal | no |
| thumb_core | tests/common `Probe`, `Stretched`, `Repeated` | a trip flag, a free-box stretch, a repeated pattern | none | no |
| timeline_core | — | no reader fixture | — | — |

Dev edge only: `demux_core = { path, features = ["testkit"] }` under `[dev-dependencies]` in handlers/stria (it was
already a dev-dependency there; the feature added) and libs/gneiss_pal (new dev line; demux_core is already a normal
dependency). Cargo.lock unchanged (git diff empty). `cargo tree -e normal,build,features --offline` for stria and
gneiss_pal: `testkit` 0 hits; the control `-e dev,features` for stria: 1 hit. deps gate: 91 crates, 36 failing, as before.

Run: `cargo test -p gneiss_pal --test paged_timing` 1 passed; `cargo test -p stria --test longplay` 4 passed.
Owed (not in this brief's four crates): audio_core tests/spans_door.rs and tests/paged_door.rs (their fault words differ
from the kit's `Src::failing`).
