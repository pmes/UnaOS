# ONEFACE-STRUCTS (SR1414): what the extended gate found at 3dc80af7e, and where each finding went

Measured read-only first (measure.py, measure-3dc80af7e.txt), then by the built gate: exactly the same 11 keys (the three
associated-type bindings, `type Error` at handlers/stria/src/nle_export.rs:106 / :118 and unaos/crates/kernel/src/video/export.rs:497,
are excluded by the rule: a `type` counts only when `pub`).

OWED, baselined (unaos/scripts/oneface.baseline; shrink-only: each row goes STALE and is deleted by the arc that removes it):
- `oneface|handlers/stria/src/media.rs|FrameSink`: ONEFACE-FRAMESINK. The host player's picture sink beside timeline_core
  render::FrameSink; whether the host presents through the core's sink is the render line's call.
- `oneface|unaos/crates/kernel/src/video/export.rs|Report`: ONEFACE-KEXPORTREPORT. Retires with the kernel Player (the bench's
  STRIAHOME landing): do not build it twice.
- `oneface|unaos/crates/kernel/src/video/vplay.rs|Facts`: ONEFACE-KFACTS. Retires with the kernel Player (the bench's STRIAHOME
  landing): do not build it twice.

SAMENAME, registered (unaos/scripts/oneface.registry; each reason what the face type IS, checkable against the file):
- user-stria bar.rs `Hit`, main.rs `Line`, main.rs `Refusal`, media.rs `Sound`;
- the kernel's audio/mixer.rs `Source`, audio/mod.rs `Source`, video/player.rs `Drag`, video/player.rs `State`.

THE FOUR user-stria ROWS ARE MEASURED AT THE CLOUD'S BASE (3dc80af7e). The bench has rewritten unaos/crates/user-stria on its own
line (exec-striahome). When that landing merges, the four rows are re-measured: a row whose type is gone fails the gate as
`ONEFACE: STALE samename stria <file>:<Name>  — that face type is gone: delete the registry `samename` row`, and a new
same-name type there fails as NEW until it is registered (with its reason) or named owed.

Also registered: `stria | distinct | ring_key ring_byte` (keyname_core's names, KEYNAMECORE SR1399, outside rule 3's single
core; census at 3dc80af7e: no declaration outside keyname_core).
