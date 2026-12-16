# STRIANOSEL (SR1338): the kernel Player's re-targeting and the core call that replaces it (vplay.rs READ-ONLY at 3644fd3ee)

**THE BEHAVIOUR CHANGE ON UnaOS, FIRST.** Today the kernel Player SELECTS a clip at the playhead before almost every editing key
(`edit_key`, vplay.rs:2058-2061), so on UnaOS every word acts on the shown clip even with nothing selected, the remove / move
words included. When the bench deletes that pre-select and calls `EditorState::verb(word)` with the selection as the person left
it, the core's R136 rule answers instead: the KIND-2 words (delete, cut, copy, nudge, slip, slide, roll, dup, swap, the one-frame
trims `[ ] { }`, extend, align, clips-up / -down, track-up / -down, gap, fill-gap, replace, copy-here, link / unlink) STOP acting on
the shown clip with nothing selected and refuse `<word>: no such clip; select the clip it acts on` (the band's click selects);
the kind-1, kind-3 and track words act as before or better (below). This arc changes no kernel file; until the bench deletes the
pre-select the kernel behaves exactly as at the cut (the rule is a no-op with a selection).

| kernel fn | what it does today | the core call that replaces it |
|---|---|---|
| the pre-select block in `edit_key` (:2058-2061) | before every word but the playhead / view / tool roads and undo / redo, selects a clip at the playhead (the fns below), else `gap_select` | delete it: `EditorState::verb(word)` with the person's selection; `nosel` resolves kinds 1 / 3 / track and kind 2 refuses (the change above) |
| `shown_clip` (:2914) | `schedule::top(Video, at)`: the clip every other word acts on | `EditorState::acting_clip(NoSel::Attr(Aim::Video / Either))`, pass one = `schedule::top_in` (identical with no target set). Its other use, `present_policy` (the presented frame's size policy), is not an edit target and stays |
| `edit_target` (:3291) | gain step words -> `schedule::top(Audio, at)`, else `shown_clip` | kind 3 audio (`gain-`, `gain+`) and track audio (`track-gain-`, `track-gain+`) through `acting_clip` |
| `edit_pan_target` (:5270) | pan words -> `schedule::top(Audio, at)` | kind 3 audio (`pan-`, `pan`, `pan+`, `pan-key`, `pan-unkey`) |
| `flag_target` (:3268) | `mute` / `solo`: the highest video track with a clip at `at` that is muted / solo, else `shown_clip` | track kind (T2): the `target` track when set, else the highest track holding a clip under the playhead, muted or not (video first, then audio). DIFFERENCE: with V2 shown and V1 already muted, `flag_target` unmutes V1 (the highest MUTED track); T2 mutes V2, and a second press unmutes V2 |
| `off_clip` (:5361) | `clip-off` with nothing shown: the highest switched-off video clip | `acting_clip` pass two (the highest target track's clip under the playhead, off or on a muted track), for EVERY kind-3 word |
| `EditorState::gap_select` (editor.rs:5621, called vplay.rs:2060) | no clip at the playhead: deselect; `dur-` / `dur+` select the fade to black over the playhead | the deselect: nothing (a nothing-selected word resolves or refuses by itself). The dur half: owed NOSEL-TRANSITION (the transition words' rule); the bench keeps `gap_select` for `dur-` / `dur+` until it lands |
| `edit_undo_word` (:3110) | undo / redo skip the pre-select (keep the selection) | nothing: it goes with the pre-select |
| the `edit_*_note` family (ONEFACE baseline step 3) | read `st.selection` after the word | read `EditorState::acting()` and append `face::notes::acted_tail(&st)` (as the host does, G1), else they print nothing after a playhead-clip edit once the pre-select is gone; the bench's ONENOTES step |
