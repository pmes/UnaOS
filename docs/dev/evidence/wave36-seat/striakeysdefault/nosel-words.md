# STRIAKEYSDEFAULT (SR1312) item 8: what each editor word does with NOTHING selected

Measured at 30b243bcb by the scratch program (outside the tree) over every `Answer::Editor` word of `timeline_core::keys` ROWS: a
fixture (V1 and A1 hold A[0,20)@0 and B[0,10)@30, V2 holds B[0,10)@30), playhead 5 (over V1's first clip), `selection = None`,
then `EditorState::verb(word)` (editor.rs:2145, the ONE dispatch both faces call). `changed` = the timeline moved. The arm is the
first non-test line of editor.rs naming the word (or its leading word), at SR1312's tip; the dispatch is editor.rs:2145. The host shows a
refusal through `editor::refusal_note` (editor.rs:6471); the host face adds no fallback (nle_face.rs: the only `selection.is_none()`
read is the hover info line, :17177). No word acts on the clip under the playhead.

| word | nothing selected | timeline changed | arm |
|---|---|---|---|
| `mark-in` | Err(NoClip) | false | editor.rs:348 |
| `mark-out` | Err(NoClip) | false | editor.rs:352 |
| `zoom+` | Ok(()) | false | editor.rs:335 |
| `zoom-` | Ok(()) | false | editor.rs:331 |
| `redo` | Ok(()) | false | editor.rs:327 |
| `delete` | Err(NoClip) | false | editor.rs:322 |
| `home` | Ok(()) | false | editor.rs:356 |
| `end` | Ok(()) | false | editor.rs:360 |
| `undo` | Ok(()) | false | editor.rs:323 |
| `prev` | Ok(()) | false | editor.rs:309 |
| `next` | Ok(()) | false | editor.rs:313 |
| `prev 10` | Ok(()) | false | editor.rs:309 |
| `next 10` | Ok(()) | false | editor.rs:313 |
| `nudge-` | Err(NoClip) | false | editor.rs:365 |
| `nudge+` | Err(NoClip) | false | editor.rs:366 |
| `[` | Err(NoClip) | false | editor.rs:343 |
| `]` | Err(NoClip) | false | editor.rs:344 |
| `mark in` | Ok(()) | true | editor.rs:6821 |
| `mark out` | Ok(()) | true | editor.rs:575 |
| `mark clear` | Ok(()) | false | editor.rs:6811 |
| `slip-` | Err(NoClip) | false | editor.rs:2145 (EditorState::verb, a word parser) |
| `slip+` | Err(NoClip) | false | editor.rs:2145 (EditorState::verb, a word parser) |
| `slide-` | Err(NoClip) | false | editor.rs:2145 (EditorState::verb, a word parser) |
| `slide+` | Err(NoClip) | false | editor.rs:2145 (EditorState::verb, a word parser) |
| `slip-10` | Err(NoClip) | false | editor.rs:2145 (EditorState::verb, a word parser) |
| `slip+10` | Err(NoClip) | false | editor.rs:2145 (EditorState::verb, a word parser) |
| `slide-10` | Err(NoClip) | false | editor.rs:2145 (EditorState::verb, a word parser) |
| `slide+10` | Err(NoClip) | false | editor.rs:2145 (EditorState::verb, a word parser) |
| `mark` | Ok(()) | true | editor.rs:575 |
| `roll-` | Err(NoClip) | false | editor.rs:944 |
| `roll+` | Err(NoClip) | false | editor.rs:945 |
| `copy` | Err(NoClip) | false | editor.rs:1350 |
| `cut` | Err(NoClip) | false | editor.rs:1351 |
| `paste` | Err(NoClip) | false | editor.rs:1352 |
| `paste-insert` | Err(NoClip) | false | editor.rs:1908 |
| `track-up` | Err(NoClip) | false | editor.rs:1841 |
| `track-down` | Err(NoClip) | false | editor.rs:1842 |
| `cut-` | Ok(()) | false | editor.rs:2525 |
| `cut+` | Ok(()) | false | editor.rs:2526 |
| `marker-` | Ok(()) | false | editor.rs:2523 |
| `marker+` | Ok(()) | false | editor.rs:2524 |
| `insert` | Err(NoClip) | false | editor.rs:998 |
| `overwrite` | Err(NoClip) | false | editor.rs:999 |
| `insert-marked` | Err(NoMarks(Both)) | false | editor.rs:2655 |
| `overwrite-marked` | Err(NoMarks(Both)) | false | editor.rs:2656 |
| `xfade` | Err(NoClip) | false | editor.rs:1289 |
| `xfade-curve` | Err(NoClip) | false | editor.rs:2950 |
| `gain-` | Err(NoClip) | false | editor.rs:706 |
| `gain+` | Err(NoClip) | false | editor.rs:706 |
| `track-gain-` | Err(NoTrack) | false | editor.rs:2798 |
| `track-gain+` | Err(NoTrack) | false | editor.rs:2799 |
| `mute` | Err(NoTrack) | false | editor.rs:843 |
| `solo` | Err(NoTrack) | false | editor.rs:844 |
| `bright-` | Err(NoClip) | false | editor.rs:2009 |
| `bright+` | Err(NoClip) | false | editor.rs:2010 |
| `contrast-` | Err(NoClip) | false | editor.rs:2011 |
| `contrast+` | Err(NoClip) | false | editor.rs:2012 |
| `sat-` | Err(NoClip) | false | editor.rs:2013 |
| `sat+` | Err(NoClip) | false | editor.rs:2014 |
| `opacity-` | Err(NoClip) | false | editor.rs:1859 |
| `opacity+` | Err(NoClip) | false | editor.rs:1860 |
| `clip-off` | Err(NoClip) | false | editor.rs:6911 |
| `select-fwd` | Ok(()) | false | editor.rs:7501 |
| `select-back` | Err(Select) | false | editor.rs:7502 |
| `select-track` | Err(NoClip) | false | editor.rs:7503 |
| `select-invert` | Ok(()) | false | editor.rs:8002 |
| `select-under` | Ok(()) | false | editor.rs:8002 |
| `select-same` | Err(NoClip) | false | editor.rs:8003 |
| `pan-` | Err(NoClip) | false | editor.rs:2215 |
| `pan` | Err(NoClip) | false | editor.rs:1815 |
| `pan+` | Err(NoClip) | false | editor.rs:2216 |
| `unmark all` | Err(Marker) | false | editor.rs:885 |
| `crop-l+` | Err(NoClip) | false | editor.rs:2145 (EditorState::verb, a word parser) |
| `crop-l-` | Err(NoClip) | false | editor.rs:2145 (EditorState::verb, a word parser) |
| `crop-t+` | Err(NoClip) | false | editor.rs:2145 (EditorState::verb, a word parser) |
| `crop-t-` | Err(NoClip) | false | editor.rs:2145 (EditorState::verb, a word parser) |
| `crop-r+` | Err(NoClip) | false | editor.rs:2145 (EditorState::verb, a word parser) |
| `crop-r-` | Err(NoClip) | false | editor.rs:2145 (EditorState::verb, a word parser) |
| `crop-b+` | Err(NoClip) | false | editor.rs:2145 (EditorState::verb, a word parser) |
| `crop-b-` | Err(NoClip) | false | editor.rs:2145 (EditorState::verb, a word parser) |
| `link-av` | Ok(()) | true | editor.rs:843 |
| `unlink` | Err(NoClip) | false | editor.rs:1749 |
| `link` | Err(NoClip) | false | editor.rs:1748 |
| `unlink-all` | Ok(()) | false | editor.rs:844 |
| `pip key` | Err(NoClip) | false | editor.rs:2383 |
| `pip unkey` | Err(NoClip) | false | editor.rs:2383 |
| `source` | Err(NoClip) | false | editor.rs:4682 |
| `unload` | Ok(()) | false | editor.rs:4687 |
| `src-prev` | Err(NoSource) | false | editor.rs:4691 |
| `src-next` | Err(NoSource) | false | editor.rs:4692 |
| `src-in` | Err(NoSource) | false | editor.rs:4693 |
| `src-out` | Err(NoSource) | false | editor.rs:4694 |
| `match` | Ok(()) | false | editor.rs:7111 |
| `match-back` | Err(NoSource) | false | editor.rs:7664 |
| `dur-` | Err(Transition) | false | editor.rs:5150 |
| `dur+` | Err(Transition) | false | editor.rs:5151 |
| `env` | Err(NoClip) | false | editor.rs:5040 |
| `env-del` | Err(NoClip) | false | editor.rs:5040 |
| `env-` | Err(NoClip) | false | editor.rs:5040 |
| `env+` | Err(NoClip) | false | editor.rs:5040 |
| `reverse` | Err(NoClip) | false | editor.rs:5502 |
| `opacity-key` | Err(NoClip) | false | editor.rs:4542 |
| `opacity-unkey` | Err(NoClip) | false | editor.rs:4550 |
| `point prev` | Err(NoClip) | false | editor.rs:6337 |
| `point next` | Err(NoClip) | false | editor.rs:6338 |
| `target` | Ok(()) | false | editor.rs:3683 |
| `pan-key` | Err(NoClip) | false | editor.rs:4878 |
| `pan-unkey` | Err(NoClip) | false | editor.rs:4875 |
| `track-lock` | Err(NoTrack) | false | editor.rs:7259 |
| `split-all` | Ok(()) | true | editor.rs:7034 |
| `label` | Err(NoClip) | false | editor.rs:7307 |
| `top` | Ok(()) | true | editor.rs:7572 |
| `tail` | Ok(()) | true | editor.rs:7573 |
| `top-ripple` | Ok(()) | true | editor.rs:7574 |
| `tail-ripple` | Ok(()) | true | editor.rs:7575 |
| `extend-in` | Err(NoClip) | false | editor.rs:8077 |
| `extend-out` | Err(NoClip) | false | editor.rs:8078 |
| `dup` | Err(NoClip) | false | editor.rs:7384 |
| `dup-ripple` | Err(NoClip) | false | editor.rs:7385 |
| `split-marks` | Err(NoMarks(Both)) | false | editor.rs:7036 |
| `swap-prev` | Err(NoClip) | false | editor.rs:6938 |
| `swap-next` | Err(NoClip) | false | editor.rs:6937 |
| `fade-both` | Err(NoClip) | false | editor.rs:706 |
| `extend-in-ripple` | Err(NoClip) | false | editor.rs:8079 |
| `extend-out-ripple` | Err(NoClip) | false | editor.rs:8080 |
| `reverse-order` | Err(NoClip) | false | editor.rs:8648 |
| `select-marks` | Err(NoMarks(Both)) | false | editor.rs:8604 |
| `snapshot` | Ok(()) | false | editor.rs:8418 |
| `snapshot-restore` | Err(Snapshot) | false | editor.rs:6081 |
| `trim-marks` | Err(NoMarks(Both)) | false | editor.rs:306 |
| `crop-marks` | Err(NoMarks(Both)) | false | editor.rs:306 |
| `lift-marks` | Err(NoMarks(Both)) | false | editor.rs:8708 |
| `extract-marks` | Err(NoMarks(Both)) | false | editor.rs:8699 |
| `replace` | Err(NoClip) | false | editor.rs:8770 |
| `heal` | Err(Heal) | false | editor.rs:306 |
| `swap-prev sync` | Err(NoClip) | false | editor.rs:9051 |
| `swap-next sync` | Err(NoClip) | false | editor.rs:9050 |
| `gap-next` | Err(Gap) | false | editor.rs:9369 |
| `gap-prev` | Ok(()) | false | editor.rs:9370 |
| `gap-close` | Ok(()) | true | editor.rs:9365 |
| `transition-next` | Err(NoTransition) | false | editor.rs:9563 |
| `transition-prev` | Err(NoTransition) | false | editor.rs:9564 |
| `transition-first` | Err(NoTransition) | false | editor.rs:9999 |
| `transition-last` | Err(NoTransition) | false | editor.rs:10000 |
| `clips-up` | Err(NoClip) | false | editor.rs:6071 |
| `clips-down` | Err(NoClip) | false | editor.rs:6071 |
| `marker-left` | Err(Marker) | false | editor.rs:10599 |
| `marker-right` | Err(Marker) | false | editor.rs:10600 |
| `align-start` | Err(Align) | false | editor.rs:9766 |
| `align-end` | Err(Align) | false | editor.rs:9766 |
| `align-here` | Err(AlignNone) | false | editor.rs:9766 |
| `align-end-here` | Err(AlignNone) | false | editor.rs:9766 |
| `purge-unused` | Err(NothingUnused) | false | editor.rs:10747 |
| `in-` | Err(MarkUnset) | false | editor.rs:10035 |
| `in+` | Err(MarkUnset) | false | editor.rs:10036 |
| `out-` | Err(MarkUnset) | false | editor.rs:10037 |
| `out+` | Err(MarkUnset) | false | editor.rs:10038 |
| `marks-here` | Err(MarkUnset) | false | editor.rs:10042 |
| `marks-all` | Ok(()) | true | editor.rs:10040 |
| `goto-edit` | Err(NoUndo) | false | editor.rs:9837 |
| `goto-redo` | Err(NoRedo) | false | editor.rs:10213 |
| `clip-center` | Err(Center) | false | editor.rs:10257 |
| `mark-selection` | Err(NoClip) | false | editor.rs:9009 |
| `mark-clip` | Ok(()) | true | editor.rs:9010 |
| `mark-track` | Ok(()) | true | editor.rs:9011 |
| `select-linked` | Err(NoClip) | false | editor.rs:10731 |
| `alone` | Err(NoClip) | false | editor.rs:3434 |
| `undo-all` | Ok(()) | false | editor.rs:10311 |
| `redo-all` | Ok(()) | false | editor.rs:10312 |
| `marker-first` | Ok(()) | false | editor.rs:10934 |
| `marker-last` | Ok(()) | false | editor.rs:10935 |
| `copy-here` | Err(NoClip) | false | editor.rs:10103 |
| `attrs-copy` | Err(Attrs) | false | editor.rs:11104 |
| `attrs-paste` | Err(Attrs) | false | editor.rs:11107 |
| `mark-markers` | Err(Marker) | false | editor.rs:11162 |
| `gap-close-all` | Ok(()) | true | editor.rs:9366 |
| `gap-close-tracks` | Ok(()) | true | editor.rs:9367 |
| `gap-close-sync` | Ok(()) | true | editor.rs:9368 |
| `fill-gap` | Err(NoClip) | false | editor.rs:11040 |
| `fill-gap-before` | Err(NoClip) | false | editor.rs:11040 |
| `butt` | Err(AlignNone) | false | editor.rs:9766 |
| `track-dup` | Err(TrackDup) | false | editor.rs:10366 |
| `goto-in` | Err(MarkUnset) | false | editor.rs:10041 |
| `goto-out` | Err(MarkUnset) | false | editor.rs:10041 |
| `clip-center-marks` | Err(CenterMarks) | false | editor.rs:10269 |
| `marker-clips` | Ok(()) | true | editor.rs:11364 |
| `marker-selection` | Err(NoClip) | false | editor.rs:11613 |
| `split` | Err(NoClip) | false | editor.rs:321 |
| `{` | Err(NoClip) | false | editor.rs:345 |
| `}` | Err(NoClip) | false | editor.rs:346 |
| `zoom0` | Ok(()) | false | editor.rs:339 |
| `size` | Err(NoClip) | false | editor.rs:444 |
| `unmark` | Err(Marker) | false | editor.rs:885 |
| `gap` | Err(NoClip) | false | editor.rs:1475 |
| `close-gaps sync` | Ok(()) | true | editor.rs:1475 |
| `track+ video` | Ok(()) | true | editor.rs:1555 |
| `track-` | Err(NoTrack) | false | editor.rs:1533 |
| `freeze` | Ok(()) | true | editor.rs:2916 |

## What the kernel Player does today that the host does not (read at 30b243bcb, vplay.rs `edit_key` :2024-2040)

Before every word but the playhead / view / tool roads (`seek_word`, the fits, `snap`, `meters-reset`, the zooms, `history`,
`roll-tool`, shuttle / `stop`, `target`, `point ...`) and the undo / redo words (`edit_undo_word`, :3023), the kernel SELECTS a
clip at the playhead and then calls the same `EditorState::verb`; the host calls it on the selection as it stands:
- A pan word (`editor::pan_note_word`: the pan steps and points) acts on the top audio clip under the playhead
  (`edit_pan_target` :5210, `schedule::top(.., Audio, at)`).
- `gain-` / `gain+` / `track-gain-` / `track-gain+` act on the top audio clip under the playhead (`AUDIO_WORDS` :3201,
  `edit_target` :3206).
- `mute` / `solo` act on the highest video clip under the playhead whose track carries that flag, else the shown clip
  (`flag_target` :3181).
- `clip-off` with no clip shown acts on the highest switched-off clip under the playhead (`off_clip` :5301).
- Every other word acts on the clip the picture shows at the playhead (the highest video track with a clip there,
  `shown_clip` :2827).
- With no clip under the playhead it deselects, and `dur-` / `dur+` take the fade to black over the playhead
  (`EditorState::gap_select`, editor.rs).
The host, with nothing selected, refuses every clip word with the table above (95 `NoClip`, 6 `NoTrack`).
