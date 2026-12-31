# KEYNAMECORE (SR1399): the test runs at this commit's tree (R143: the full four-crate run once, here)

Gated runner (load < 6, MemAvailable >= 6000 MB), one at a time, CARGO_BUILD_JOBS=2.

| command | rc | counts |
|---|---|---|
| `cargo test -p timeline_core --no-fail-fast` | 0 | 1798 passed, 0 failed, 15 binaries (keys:: 14: the 13 before and keynamecore_reexports_are_the_items) |
| `cargo test -p stria --no-fail-fast` | 101 | 1807 passed, 1 failed: `striaentryusage_bare_word_refused_with_usage` (the known font red) |
| `cargo test -p stria-view` | 0 | 391 passed |
| `cargo test -p nle` | 0 | 60 passed |
| `cargo test -p keyname_core` | 0 | 1 passed (keynamecore_ring_round_trips) |
| `cargo check -p timeline_core --no-default-features` | 0 | no_std + alloc, 10 warnings (unchanged) |
| `cargo check -p keyname_core` | 0 | no_std, no alloc, 0 warnings |

Before the full run: `cargo test -p timeline_core --lib keys::` rc 0, 14 passed. ROWS_PIN (keysdefault_rows_pin),
HELP_REST_FNV (keyrulings_host_help_rest_unchanged), KEYSDEFAULT_RING_HELP, RING_UNREACHED_PIN and the fold test pass with
their bodies byte-identical (move-proof.md).

Go-red (no_std): `pub fn zz_plant() -> std::vec::Vec<u8>` appended to keyname_core/src/lib.rs -> `cargo check -p keyname_core`
rc 101 (E0433: no `std`); restored by copy, sha256 -c OK, rc 0.
