# STRIAWORDROAD (SR1345-SR1347): the kernel Player's calls, for the bench

Read at origin/exec-striaunited-kernel **4d05e3395** (vplay.rs), READ-ONLY: this arc changes no kernel file. Line numbers are
that ref's (re-read after the bench moved from 5b1e3a63f: it merged 3644fd3ee, adopted the core's NoteState, `perform::commit`
and the core's note text, and landed the typing door). The census was first taken at 5b1e3a63f (kernel-census.txt) and taken
again at 4d05e3395 (kernel-census-4d05e3395.txt, 147 lines): the same answer at both. The bench has not merged 6c5b1b124
(STRIANOSEL) yet; the arms that go with that merge (its pre-select and re-targeting) are marked NOSEL below.

## KERNEL LINES THAT STOP COMPILING

NONE. Content census of every pub item this arc changes, removes or extends, over `unaos/crates` at the bench's ref
(kernel-census.txt, 121 lines):
- `face::State` gains `fit`: the kernel builds it only as `timeline_core::face::State::default()` (vplay.rs:2005, :5800).
- `face::notes::NoteState`: the kernel now builds it as a struct literal in a static (vplay.rs:4941, `BAND_NOTE`); this arc does
  not change `NoteState`.
- `EntryFacts` loses `args` / `usage` / `arg_hint` and gains five defaulted methods: no `impl EntryFacts` in the kernel; it
  passes `face::NoVocab` (vplay.rs:2131, :2145, :5007, :5927), a unit struct that still implements the trait.
- `Performer::Cancel` removed, `HOST_PERFORMERS` 8 -> 6, `NoRingKey`: no kernel reference.
- `face::route`: same signature and the same `Route` variants (vplay.rs:2234-2246 matches them exhaustively); `face::Effect`
  unchanged (vplay.rs:2941). `help_search`, `history_word`, `entry_input`, `entry_hint`, `entry_text`: unchanged.
- New items only: `face::words` (`WORDS`, `class_of`, `word_road`, `Faced`, `Worded`, `Class`, `Own`, `Plat`, `refit`,
  `not_here_note`), `face::vocab`, `EditorState::set_clips`.

## Per item: the kernel fn or arm today, the core call that replaces it, what a person on UnaOS notices

| item | kernel today | the core call | what a person notices |
|---|---|---|---|
| (1)/(7) a typed line | `edit_line` (:2203): `help_search`, then `edit_word_road(path, line, ms, true)` (:2265) | `face::word_road(line, face::Faced { ed: &mut e.st, st: &mut e.face, help: &mut e.hs, table: &e.help_table, entry: &mut e.entry, notes: &mut notes, width: band_w })` under EDIT, then: `Worded::Editor` -> today's editor road (`st.verb` + `perform::verb`); `Done(plan)` -> `BAND_DIRTY` when `plan.repaint`, `notes.error` / `notes.note` to `band_note_set` (the band's own `NoteState` since 4d05e3395, `BAND_NOTE` :4941); `Platform(Play / Shuttle(w) / Stop)` -> `shuttle_key(path, w, ms)`; `Platform(Meters)` -> `meter_reset` (:5105); `Platform(SeqRate)` -> `edit_word`'s seqrate arm (:5419); `Platform(Cancel)` -> `edit_drag_take()` (:2952); any other `Platform` and `HostRoad` -> `band_note_set(face::not_here_note(line))`; `NotAWord` -> `face::not_a_word_note` | a typed `stop`, `shuttle+`, `shuttle-`, `play`, `cancel`, `enter` acts (before: "not a face word"); `snap` says `snap: on` / `snap: off`; a word the host has and UnaOS lacks says `<w>: not on this face yet` instead of "not a face word" |
| (1) a key's `Route::Verb(w)` / `Route::Editor(w)` | `edit_route` (:2245) -> `edit_word_road(path, w, ms, false)` | the same `word_road` call | nothing: the same behaviour on one road |
| (1) arms deleted | `edit_word_road`'s head: `verb == "help"` (:2266, `help_toggled` :3910 stays as the Done performer), `"roll-tool"` / `edit_roll_tool` (:2267, :3354), `"target"` / `edit_target_key` (:2267, :5521), `edit_fit` / `edit_fit_mark` / `edit_refit` (:2275; :3291, :4030, :4037) with `Edit.view` and `Edit.fit` (-> `e.face.view`, `e.face.fit`; the refit is `face::words::refit(&mut e.face, &mut e.st, &mut notes, w)`), `"snap"` / `edit_snap` (:4097), `zoom*` / `edit_zoom` (:2363), `seek_word` / `edit_jump` (:4064), `"point "` / `edit_seekpt` (:2284, :5493), `edit_history` (:3405). NOSEL (go with the bench's 6c5b1b124 merge, not with this arc): the pre-select before `st.verb` (:2276-2282: `edit_pan_target` :5616, `flag_target` :3576, `edit_target` :3599, `off_clip` :5711, `st.gap_select` :2281) and `shown_clip` (:3216) where only the re-targeting reads it | Core words through `word_road`; `target`, `zoom+` / `zoom-` / `zoom0`, the jumps and `point prev` / `point next` are Editor words: the editor road and `perform::verb`'s plan (save iff the timeline changed; seek iff the playhead moved; else repaint) answer what those arms did; their notes (`editor::edit_note`, `jump_refusal`) stay on that road | nothing beyond the row above |
| (2) the entry vocabulary | `face::NoVocab` | unchanged: the vocabulary is the core's now | Tab completes reels, size policies, eases, tc units, transition codes, mark / edge words and track labels; the hint shows the goto / tc / in / out usage and the editor's usage lines (no export words: this face has no exporter) |
| (3) the opener | no ring row for Ctrl+Return | none: ring 0x8E -> `ring_word` "enter" -> `edit_verb` (vplay.rs:2041) answers -> player.rs `edit_post` (player.rs:2303 at 4d05e3395, the typing door's predicate) queues it -> `face::route` -> `Route::Entry("")` -> `edit_entry_open` (exists) | Ctrl+Return opens the entry line |
| (4) Escape | no ring row for Escape | none for the help: ring 0x1B -> "cancel" -> `route(_, shown = true)` = `Dismiss` -> `help_hidden`; the `Route::Cancel` arm (:2244, `return None`) becomes `edit_drag_take(); None` | Escape closes the help. MEASURE ON THE BENCH: while an EDL is live `edit_verb(0x1B)` now answers, so player.rs posts Escape to the editor; whatever took a declined Escape after `key_route` before (the x86 key door chain, syscall.rs:7319) no longer sees it while an EDL is open |
| (5) `perform.rs:9` | n/a | none | none |
| (6) press timing | `Pressed::Verb(w)` posts `PRESS_WORD` (:2683, :2773), run on the pass at the release (`edit_drag_end` :2729) | at router depth, EDIT already try-locked: `if let Some((_, face::Class::Core(_))) = face::class_of(w) { face::word_road(w, ..) }` (a Core word never saves, never seeks, leaves the timeline, undo stack and selection byte-equal: `words_core_words_never_save_or_touch_the_document`), else post as today | the snap badge turns snap on at the press, as on the host |
| (8) the set's clips | `edit_audio_note` (:3608) reads `st.selection` only | `face::notes::audio_line(verb, &c, &st.set_clips())` where the band names the gain / fade line | the gain / fade line can name the whole set |
| NOSEL-HELP | `HelpTable::ring` | none | the help reads "clip 10 % more transparent", "switch the clip off / on", "lock / unlock the clip's track", "step the clip's colour label", "clear both fades of the clip" |
| the ring help count | `ring_table()` (:3939) | none | with 0x1B and 0x8E arriving: 95 keyed rows + 8 reason rows = 103 (was 93 + 9 = 102: Cancel's reason row goes); the `[nle] edit help shown=1 rows=` wire line moves with it |
