# STRIAHOSTROADS commit E (SR1354): the runs on the commit's tree (R143: by name and compiles)

| command | rc | counts |
|---|---|---|
| `cargo test -p timeline_core --test edits --test nosel --test says --test cancel` | 0 | edits 7, nosel 10 (its per-word table gains the four step rows: 198 -> 202), says 5, cancel 3 |
| `cargo test -p timeline_core --lib -- keys:: face::words slipslide strianosel striatcentry nudge speed title kslip` | 0 | 76 passed (no keys pin moved: the Answer column is in no pin; keys.rs's answered-iff-Editor test agrees) |
| `cargo test -p stria --no-fail-fast -- <55 host test names> ; -- wordroad_` | 0 | 55 + 3 passed: every host test that types `in` / `out` / `speed` / `rspeed` / `title` / the spellings / the title fields or presses the ±10 step chords (content census; nle5dexportrange_face and striatitlestylehover_face are helpers) |
| `cargo test -p stria-view -- <10 names>` | 0 | 10 passed |
| `cargo check -p timeline_core --tests`, `cargo check -p stria --tests`, `cargo test -p nle --no-run` | 0 | compiles; stria's warnings are the cut's set |
| `cargo check -p timeline_core --no-default-features` | 0 | no_std + alloc |
