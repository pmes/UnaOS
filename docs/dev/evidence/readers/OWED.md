# What the review of exec-codecsize 90e728f4a leaves

Review: C72 to C79. Done on exec-readers, outside the three files that conflict with exec-demuxsize: C75, and the first half of C74.
The rest is in `user-stria/src/edl/play.rs` or its joins, or waits for something else. After the demux merge, in this order:

| | What | Where | Cure |
|---|---|---|---|
| C79 (MEDIUM) | `stria export` ends with 0 on damage the demuxer passed over | exists only after the merge: `Reels::passed_over()` | Into `Damaged::left()` (edl/source.rs), so the sentence, the wire and `End.whole` (export.rs) have it; the end of play asks `left().played()` alone. In the merge itself |
| C72 | "less sharp" can be said when no picture was | play.rs, the test of `store.shrink() > 1` in `tick` | `Store::due` (pace.rs) notes that it gave a picture with `k > 1`; `tick` asks that and not the setting |
| C73 | that sentence is written over by "had to pause" and does not come back | play.rs, the two blocks after `Turn` | The second waits until `note.0`, as the first does. Then "once an edit, 6 s" in codecsize/sentences.md is so |
| C74, rest | `spare` is read while the old store still holds its buffer | play.rs `make_room` | `self.store.clear()` before `spare` |
| C77 | a picture paused on stays soft | play.rs, the pause in `set_playing` | `self.still \|= self.store.shrink() > 1` before the store is cleared (after C72: ask whether the picture shown was a small one) |
| C78 | no test joins the parts | `from_store`, the exit code (C65), the count of silence (C67) | A renderer over numbers in handlers/stria/tests that drives play.rs's own loop, not a copy of it. Large: a round of its own |
| C76 | two copies of the buffers gate's tests, and they disagree | budget_core `src/lib.rs` `mod tests`, `tests/buffers.rs` (the gate) | Delete the two in `src` when the freeze at ee738cd63 ends. Until then only tests/buffers.rs counts |

Also from the review: the wall row for budget_core with `ceiling=40000`, or KERNEL as a `dep` row on the day a kernel file names the crate (its section 3), and a
line in LAWS.md on `seat:` rows. The seat's. C21 as written in C21.md does not make a kernel file name budget_core, so the class stays APP-DEBT after it.
