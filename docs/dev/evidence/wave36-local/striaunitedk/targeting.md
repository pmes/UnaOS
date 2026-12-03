# STRIAUNITEDK (SR10259): the kernel's re-selection, per ring word (NOT YET: measured, not cut)

Scratch harness `tgt` (a path dependency on timeline_core at 30b243bcb, not in the tree; its source is reproduced in the design's Targeting section by rule). "today" = vplay.rs `edit_key`'s re-selection (`edit_pan_target` / `flag_target` / `edit_target` / `off_clip`, else `gap_select`) then the verb; "after" = nothing selected (`face::route` then `EditorState::verb` on the selection, the host's road); "clicked" = the V1 clip under the playhead selected first (a lower clip than the one shown). CHANGED = the timeline changed; moved = the playhead; sel = the selection.

fixture: 25 fps; V1 A10..30@0 B10..30@20 A40..60@40, dissolve 4 at 20; V2 B50..60@10; A1 A10..30@0 B10..30@20; playhead 14 (V2 shown)
| key | word | today selects | today | after (nothing selected) | after (V1 clip clicked) | lost |
| `0x05` | `clip-off` | Some((1, 0)) | CHANGED | refused(NoClip) | CHANGED | YES |
| `0x08` | `delete` | Some((1, 0)) | CHANGED+sel | refused(NoClip) | refused(Transition) | YES |
| `0x1c` | `next` | Some((1, 0)) | moved | moved | moved |  |
| `0x1d` | `prev` | Some((1, 0)) | moved | moved | moved |  |
| ` ` | `play` | Some((1, 0)) | not-a-verb | not-a-verb | not-a-verb |  |
| `"` | `track-gain+` | Some((2, 0)) | CHANGED | refused(NoTrack) | CHANGED | YES |
| `#` | `split-all` | Some((1, 0)) | CHANGED+sel | CHANGED+sel | CHANGED+sel |  |
| `$` | `pan-` | Some((2, 0)) | CHANGED | refused(NoClip) | CHANGED | YES |
| `%` | `pan+` | Some((2, 0)) | CHANGED | refused(NoClip) | CHANGED | YES |
| `&` | `pan-unkey` | Some((2, 0)) | refused(PanKey) | refused(NoClip) | refused(PanKey) |  |
| `(` | `roll-` | Some((1, 0)) | refused(NoClip) | refused(NoClip) | CHANGED |  |
| `)` | `roll+` | Some((1, 0)) | refused(NoClip) | refused(NoClip) | CHANGED |  |
| `*` | `dur+` | Some((1, 0)) | refused(Transition) | refused(Transition) | refused(Transition) |  |
| `,` | `slip-` | Some((1, 0)) | CHANGED | refused(NoClip) | CHANGED | YES |
| `.` | `slip+` | Some((1, 0)) | CHANGED | refused(NoClip) | CHANGED | YES |
| `1` | `bright-` | Some((1, 0)) | CHANGED | refused(NoClip) | CHANGED | YES |
| `2` | `bright+` | Some((1, 0)) | CHANGED | refused(NoClip) | CHANGED | YES |
| `3` | `contrast-` | Some((1, 0)) | CHANGED | refused(NoClip) | CHANGED | YES |
| `4` | `contrast+` | Some((1, 0)) | CHANGED | refused(NoClip) | CHANGED | YES |
| `5` | `sat-` | Some((1, 0)) | CHANGED | refused(NoClip) | CHANGED | YES |
| `6` | `sat+` | Some((1, 0)) | CHANGED | refused(NoClip) | CHANGED | YES |
| `8` | `opacity-` | Some((1, 0)) | CHANGED | refused(NoClip) | CHANGED | YES |
| `9` | `opacity+` | Some((1, 0)) | unchanged | refused(NoClip) | unchanged |  |
| `:` | `track-gain-` | Some((2, 0)) | CHANGED | refused(NoTrack) | CHANGED | YES |
| `B` | `nudge+` | Some((1, 0)) | CHANGED | refused(NoClip) | refused(Overlap) | YES |
| `C` | `xfade-curve` | Some((1, 0)) | refused(Transition) | refused(NoClip) | refused(Transition) |  |
| `D` | `overwrite-marked` | Some((1, 0)) | refused(NoMarks(Both)) | refused(NoMarks(Both)) | refused(NoMarks(Both)) |  |
| `F` | `track-lock` | Some((1, 0)) | CHANGED | refused(NoTrack) | CHANGED | YES |
| `G` | `close-gaps sync` | Some((1, 0)) | unchanged | unchanged | unchanged |  |
| `J` | `dup` | Some((1, 0)) | CHANGED+sel | refused(NoClip) | refused(Overlap) | YES |
| `K` | `point prev` | Some((1, 0)) | refused(NoPoint) | refused(NoClip) | refused(NoPoint) |  |
| `L` | `point next` | Some((1, 0)) | refused(NoPoint) | refused(NoClip) | refused(NoPoint) |  |
| `M` | `unmark` | Some((1, 0)) | refused(Marker) | refused(Marker) | refused(Marker) |  |
| `N` | `label` | Some((1, 0)) | CHANGED | refused(NoClip) | CHANGED | YES |
| `P` | `pip unkey` | Some((1, 0)) | refused(XKey) | refused(NoClip) | refused(XKey) |  |
| `Q` | `mute` | Some((1, 0)) | CHANGED | refused(NoTrack) | CHANGED | YES |
| `R` | `track-` | Some((1, 0)) | CHANGED+sel | refused(NoTrack) | CHANGED+sel | YES |
| `S` | `solo` | Some((1, 0)) | CHANGED | refused(NoTrack) | CHANGED | YES |
| `T` | `track+ video` | Some((1, 0)) | CHANGED | CHANGED | CHANGED |  |
| `V` | `gain+` | Some((2, 0)) | CHANGED | refused(NoClip) | CHANGED | YES |
| `W` | `insert-marked` | Some((1, 0)) | refused(NoMarks(Both)) | refused(NoMarks(Both)) | refused(NoMarks(Both)) |  |
| `Y` | `unlink` | Some((1, 0)) | unchanged | refused(NoClip) | unchanged |  |
| `Z` | `redo` | None | unchanged | unchanged | unchanged |  |
| `[` | `[` | Some((1, 0)) | CHANGED | refused(NoClip) | refused(Negative) | YES |
| `]` | `]` | Some((1, 0)) | CHANGED | refused(NoClip) | CHANGED | YES |
| `^` | `pan-key` | Some((2, 0)) | CHANGED | refused(NoClip) | CHANGED | YES |
| `_` | `dur-` | Some((1, 0)) | refused(Transition) | refused(Transition) | refused(Transition) |  |
| ``` | `split-marks` | Some((1, 0)) | refused(NoMarks(Both)) | refused(NoMarks(Both)) | refused(NoMarks(Both)) |  |
| `a` | `reverse` | Some((1, 0)) | CHANGED | refused(NoClip) | CHANGED | YES |
| `b` | `nudge-` | Some((1, 0)) | CHANGED | refused(NoClip) | refused(Negative) | YES |
| `c` | `xfade` | Some((1, 0)) | refused(Transition) | refused(NoClip) | refused(Transition) |  |
| `d` | `overwrite` | Some((1, 0)) | CHANGED+moved+sel | refused(NoClip) | refused(Transition) | YES |
| `e` | `freeze` | Some((1, 0)) | CHANGED+sel | CHANGED+sel | CHANGED+sel |  |
| `f` | `size` | Some((1, 0)) | CHANGED | refused(NoClip) | CHANGED | YES |
| `g` | `gap` | Some((1, 0)) | CHANGED | refused(NoClip) | CHANGED | YES |
| `i` | `mark-in` | Some((1, 0)) | CHANGED | refused(NoClip) | CHANGED | YES |
| `m` | `mark` | Some((1, 0)) | CHANGED | CHANGED | CHANGED |  |
| `o` | `mark-out` | Some((1, 0)) | CHANGED | refused(NoClip) | refused(Transition) | YES |
| `p` | `pip key` | Some((1, 0)) | CHANGED | refused(NoClip) | CHANGED | YES |
| `s` | `split` | Some((1, 0)) | CHANGED+sel | refused(NoClip) | CHANGED+sel | YES |
| `u` | `undo` | None | unchanged | unchanged | unchanged |  |
| `v` | `gain-` | Some((2, 0)) | CHANGED | refused(NoClip) | CHANGED | YES |
| `w` | `insert` | Some((1, 0)) | CHANGED+moved+sel | refused(NoClip) | CHANGED+moved+sel | YES |
| `y` | `link-av` | Some((1, 0)) | CHANGED | CHANGED | CHANGED+sel |  |
| `{` | `{` | Some((1, 0)) | CHANGED | refused(NoClip) | refused(Transition) | YES |
| `}` | `}` | Some((1, 0)) | CHANGED | refused(NoClip) | refused(Transition) | YES |
words=66 lost_when_nothing_selected=39
