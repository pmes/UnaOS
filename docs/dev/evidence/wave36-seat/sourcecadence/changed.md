# SOURCECADENCE (SR1417): what changed

| file | change |
|---|---|
| unaos/libs/media/timeline_core/src/lib.rs | `SourceIndex::picture_times(src, from_ns, to_ns) -> Option<Vec<i64>>`, defaulted to `None`; ns from the source's start (the `keyframe_ns` clock) |
| unaos/libs/media/timeline_core/src/schedule.rs | `Cadence { Grid, Source }`, `MAX_SOURCE_STEPS`, `CadenceRefusal`, `ScheduleError::Cadence`, `schedule_cadence` (the rule, written once), `picture_ticks`, `steps_of` |
| unaos/libs/media/timeline_core/src/render.rs | `Options::{cadence, max_source_steps}`; `Renderer::new` calls `schedule_cadence`; re-exports `Cadence`, `CadenceRefusal` |
| unaos/libs/media/timeline_core/tests/cadence.rs | new: 9 tests (pictures, newest-due, grid fallback and CFR equality, refusals, edit list, lying source, mid-clip and gap, audio header order, step size) |
| handlers/stria/src/nle.rs:2902 | the Options literal gains `..Default::default()` (granted) |
| unaos/libs/media/export_core/tests/{drive.rs:20, common/mod.rs:294, planes.rs:109} | three test Options literals gain `..Default::default()` (beyond the grant; no behaviour change) |
| docs/dev/LEDGER.md | row SR1417 after SR1415 |

No kernel file and nothing under unaos/crates changed. Cargo.lock did not move.
