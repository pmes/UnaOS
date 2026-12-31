# STRIAHOSTROADS commit E (SR1354): changed expectations and behaviour

Host test expectations changed: NONE (suites-E.md; every host test of these words passed unchanged).

Core test lines (the seat's Q2 rows): unaos/libs/media/timeline_core/tests/nosel.rs TABLE gains ("nudge-10" | "nudge+10" |
"roll-10" | "roll+10", "Err(NoClip)", false, "") after their one-frame rows, its count 198 -> 202; src/face/words.rs tests' class
counts (277, 44, 51, 34) -> (289, 49, 51, 17).

Behaviour that moves (the seat's rulings; no test pinned the old):
- Q2: with NOTHING selected, `nudge-10` / `nudge+10` / `roll-10` / `roll+10` refuse with kind 2's note
  ("nudge+10: no such clip; select the clip it acts on") instead of "nudge+10: no such clip" (refusal_note over their new
  NoSel::Need rows). The keys rows (keys.rs: the Ctrl+Left / Ctrl+Right and the four roll chords) read Answer::Editor; Faces
  stay Host (no ring byte); no keys pin moved.
- Q3: `duration-ripple`, `duration+ripple`, `close-sync`, `close-all` name their undo step by their form (`duration- ripple`,
  `duration+ ripple`, `close-gaps sync`, `close-gaps all`), as `swap-*-sync` did; a content search of every test at 672feab4d
  found no history pin for any of the four.
- On UnaOS (once the face sends typed words to `EditorState::verb` / `word_road`): bare `rspeed` cycles with a ripple, `speed`,
  `title`, the spellings and the step words answer; `in` / `out` / the title fields are performed by the word road.
