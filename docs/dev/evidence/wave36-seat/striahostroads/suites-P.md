# STRIAHOSTROADS commit P (SR1355): the runs on the commit's tree (R143: by name and compiles)

| command | rc | counts |
|---|---|---|
| `cargo test -p timeline_core --test picks --test edits --test says --test cancel --test nosel` | 0 (after the says coverage loop was narrowed to the rows face::says performs) | picks 7, edits 7, says 5, cancel 3, nosel 10 |
| `cargo test -p timeline_core --lib -- face::words face::drag::facedrag_state keys:: strianosel kslip` | 0 | 24 passed (the opening-state KAT gains `tc: None`; the at-press forms gain rows-up / rows-down) |
| `cargo test -p stria --no-fail-fast -- <52 host test names> striaclipfind striafindnext wordroad_` | 0 | 57 passed: every host test that types one of the 17 words or presses t / F3 / Ctrl+f / Ctrl+g / Alt+Shift+Page_Up/Down (content census; striadeselecttrack_fire is a helper) |
| `cargo test -p stria-view -- <10 names>` | 0 | 10 passed |
| `cargo check -p timeline_core --tests`, `cargo check -p stria --tests`, `cargo test -p nle --no-run` | 0 | compiles; stria's warnings are the cut's set (the now-unused host imports and `view_shown` deleted) |
| `cargo check -p timeline_core --no-default-features` | 0 | no_std + alloc |
`Face::layout` now calls the core's ONE rule (`face::picks::lay`, the same chain): every host test reads it; the full suites
run once at the arc's last commit (R143).
