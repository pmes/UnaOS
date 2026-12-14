# STRIAHOSTROADS commit N (SR1353): the runs on the commit's tree (R143: by name and compiles; the full suites run once, at the arc's last commit)

Each run gated on 1-min load < 6 and MemAvailable >= 6000 MB, one at a time, CARGO_BUILD_JOBS=2, the warm target dir.

| command | rc | counts |
|---|---|---|
| `cargo test -p timeline_core --test says --test cancel` | 0 | says 5 passed (after two write-order rows corrected from the host arms: `transition-list` and `gap-longest` take the arms' Ok path on the scene, I; and `gap-shortest` given its row); cancel 3 passed |
| `cargo test -p timeline_core --lib -- face:: keys::` | 0 | 121 passed (the face module, words, help table, info, keys) |
| `cargo test -p stria --no-fail-fast -- <71 host test names> wordroad_` | 0 | 74 passed, 0 failed: every host test (tests/nle.rs and nle_face.rs inline) that types one of the 32 moved words, found by a content census of `.verb("<word>` / `drive(.., "<word>` (the three names striadocinfo_note, striatrackinfo_note, striatracklist_note are helper fns their tests call), plus wordroad.rs's 3 |
| `cargo test -p stria-view -- <28 names>` | 0 | 28 passed |
| `cargo check -p timeline_core --tests`; `cargo check -p stria --tests`; `cargo test -p nle --no-run` | 0 | compiles; stria's warnings are the cut's set (no new one: the now-unused host `WORDS_SHOWN`, `info_say`, `marker_near` and imports were deleted) |
| `cargo check -p timeline_core --no-default-features` | 0 | no_std + alloc; go-red in gored-N.txt |
Host test expectations changed: none (changed-N.md).
