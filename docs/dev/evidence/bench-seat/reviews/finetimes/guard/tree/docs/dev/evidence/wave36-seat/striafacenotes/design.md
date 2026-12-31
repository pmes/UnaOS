# STRIAFACENOTES (LEDGER SR1319 .. SR1322) — FACECORE 4c-iv INFO, 4c-v NOTES (split in two), 4c-vi EXPORT + the usage / refusal helpers: the message row's TEXT and its STORAGE into timeline_core::face

Worktree /home/user/exec/striafacenotes, branch exec-rmbp-striafacenotes, cut ebd115433 (clean: `git status --short | wc -l` = 0).
Every file:line below is at ebd115433. FOUR commits, one ledger id each, in order, each green (suites, goldens, no_std, gates,
ledger-check) before the next.

## ALIGN

(a) CODEX handler: **Stria** (docs/CODEX.md §2, A/V, "Premiere, VLC"); the NLE is Stria's (BP-handlers-14). Seam `shared-core`.
    What a note is FOR: what the editor SAYS about what just happened (an edit, a drag live and at its commit, a track move, a
    grade / envelope change, a refusal, a reading, the info lines). The same edit must say the same words on both faces.
(b) BP-shape-2 / BP-handlers-4 / R104: ONE `no_std` core, **`timeline_core`** (`unaos/libs/media/timeline_core`, `#![no_std]` +
    alloc), module **`timeline_core::face`**. face.rs is 1,444 lines (cap 1,500): the text goes in NEW siblings `face/info.rs`
    (commit 1) and `face/notes.rs` (commits 1-4; one file, < 1,500 lines, else split `face/notes_edit.rs` and said); the commit
    performer extends `face/perform.rs`. Callers: (1) the host face `handlers/stria/src/nle_face.rs` (its note fns become calls
    of the core fns or are deleted; its word roads keep their match and their field writes and take their text from the core);
    (2) the on-UnaOS face: the kernel Player's EDL band (vplay.rs, READ-ONLY here; it already links timeline_core, no Cargo
    line moves; it adopts each fn by the kernel-vs-host table I hand back), later STRIA.ELF. Lines that land OUTSIDE the core,
    each face-only:
    (i) PAINT of the message row: `paint_message` :2439, `paint_help` :2654, `paint_labelled` :6520, `paint_source_labels`
        :11627, `label_shapes` :6527, `LabelCache::line` :6482, `Labels::text` :87 (text_host fonts);
    (ii) the row's PICK ORDER over its stored lines, `message_text` :2434: it composes no text; four of its sources are host
        platform lines (the export job line, the shuttle line 4d, the source monitor line, the reel line's file summary);
    (iii) platform facts handed in through ONE trait `face::NoteFacts` (defaults = a face that has none; the kernel today):
        the reel's media summary (`nle::Sources::summary` behind `clip_reel_line` :4430), the document's path and name
        (`doc_path`), the reel lengths (`sources_len_words`), the face's timecode unit (`self.tc`, a core `view::TcUnit`
        passed as a value), export job progress as numbers (commit 4). The CLOCK stays host: the standing `info` line's
        `SourceInfo { since: Instant }` and `info_tick` are 4d's (its text moves);
    (iv) the WORD ROADS' performers (WORDROADS, next step): each `*_word` / `*_verb` keeps its word match and its writes; the
        text it writes is a core fn's answer.
    No behaviour is in one face only: every text moved is the core's; where the kernel prints a different text today the
    host's is the one behaviour (doc line on the core fn naming the pinning host test) and the table says what the bench adds.
(c) Rows kept, each checked against the diff (each commit):
    - BP-shape-2 (shape.md:14): the note fns and the note storage land in timeline_core (face/info.rs, face/notes.rs,
      face/perform.rs), the core the kernel links by path. KEPT.
    - BP-handlers-4 (handlers.md:16, Stria `timeline_core`, "the editor's one core, the one NLE6's kernel face links"): no
      second core and no host copy of a moved text fn; the host keeps adapters, paint and the facts behind `NoteFacts`. KEPT.
    - BP-handlers-6 (handlers.md:18, the editor reads a file through demux_core only): no read / demux code moves; the reel
      summary is a fact the host hands in from its `Sources`. KEPT.
    - BP-handlers-14 (handlers.md:26, ONE `EditorState::verb`, `timeline_core::keys` ROWS, `face::ring_help_rows`, the
      drag's `view::Drag` and its ONE `finish`): the commit still runs the ONE `Drag::finish`, now inside the core
      (`perform::commit`); `keys.rs` untouched; editor.rs's existing note fns (`edit_note`, `refusal_note`,
      `drag_refusal_note`, `transition_all_note` ...) are called, never copied. Statement holds; no sheet edit.
(d) LAWS: §3 (one arc, the blueprint front gate, executor branch, never stash / rewrite / push), §4 (Opus), §5 (verification by
    execution: suites before and after, identical name sets, go-red by mutation per table and for no_std; logs + rc, never a
    pipe), §8 R131 (this design before any edit). R104 (the core inserted, the host face kept), R106 / rule 19 (`./arroyo gates`
    before each commit), R108 (the face stays a surface, an input stream and a resize: no widget API).

## M1 at ebd115433 (the population, measured; scripts and outputs in my scratch, copied to the evidence dir)

- The brief's lists re-measured by brace count (`spans.py`): 4c-iv INFO 42 / 420, 4c-v NOTES 87 / 803, 4c-vi EXPORT 5 / 33,
  other 20 / 193 — identical to remeasure-4c-rest.txt (that list was taken at this tree).
- The one-face census (`census.py`: every non-test host fn whose body has `format!` / `String::from` / `.to_string()` /
  `push_str`): **393 fns / 5,694 lines** (116 test modules / 7,320 lines excluded). Of these, 102 are on the brief's lists
  (1,124 lines; the other 52 listed fns build no string themselves), 141 are word roads (`*_word` / `*_verb` / `*_words`,
  2,501 lines: their inline refusal / success text is WORDROADS'), 57 platform (export, job, proxy, seq, watch, keys file,
  bus: 893), 2 paint, and **25 unlisted text fns (199 lines)** the name list missed: `ticks_note` :2379, `audio_line` :3255,
  `loudness_line` :4031, `loudness_progress_line` :4821, `lost_text` :5387, `tc_set` :5592, `shuttle_line` :6875,
  `list_entry_note` :7579, `loudness_reading_line` :8562, `marker_jump_name` :9498, `normalize_progress_line` :10824,
  `entry_name` :11331, `gain_env_del_note` :11566, `opacity_key_del_note` :12316, `normalize_progress_line_second` :12636,
  `entry_usage` :13892, `reel_named` :14564, `marks_loop_line` :15881, `marks_playhead_text` :16977, `playhead_info_line`
  :17182, `around_no_tc` :17714, `source_select_noted` :19234, `track_moved_note` :19804, `track_drop_note` :19894, and
  `verb_unnamed` :294 (the dispatch, not text). 66 more under "other" carry a say / reading (`eta_words_of` :2979,
  `normalize_lufs_say` :9819, `stale_say` :13845, `drag_live` :18772, `grade_slider_live` :20654, `changed_what` :16565,
  `transition_len_phrase` :22968, `undo_jump_status` :22891, ...). THIS ARC builds the brief's lists plus the unlisted fns a
  listed fn needs (named per commit below); the rest is handed back measured (NOTES-MORE) with the WORDROADS population.
- The storage at the cut: `pub last_error` :163 (616 non-test + 133 inline-test refs; 2,095 lines in tests/nle.rs; 50 in
  vessels/stria-view/src/main.rs), `pub note` :164 (172 + 40; 895 in tests/nle.rs; 49 in stria-view), `xform_note` (11),
  `preset_note` (5); one writer `set_note` :14778 (21 refs; 145 direct `self.note = ` writes bypass it), `track_gain_note`
  :22523 (error cleared, note set; 12 callers). Clear rules: `laid_clear` :6250 and `clear_note` :8703 (both at
  `Road::Rest` :262, with `self.xform_note = None; self.preset_note = None;` unconditional), `drag_note_spared` :18092 (reads
  and resets `core.drag_noted`), and SR1318's `face::history` Clear arm (`face/preview.rs:410`, performed by
  `history_picked`). `last_error` has NO input clear: every answer sets or clears it, and every note writer that sets `note`
  clears it (`drag_note` :18045, `track_gain_note`, `timeline_info_word` :14644, 40+ word roads), `message_text` reads it
  first: **the same road** (the message row's two stored lines). So both move.
- The release's Commit arm at the cut (`released` :486, arm :502-505): `drag_transition_len` (t0), `gain_env_land` :10770,
  `Drag::finish_note` with `note_tick` :22536 (the tc unit), `finish_drag` :10092 (= `d.finish`), then `gain_env_drag_note`
  :10777, the finish note, `drag_move_note` :17270 -> `drag_note` -> `drag_note_text` :18054, `pan_drag_note` :8576 ->
  `pan_reading` :10537, refusal `editor::drag_refusal_note`. The kernel's twin: vplay.rs `release_arm` (`d.finish_note(st,
  &view::note_ticks)`, `d.finish`, `changed = st.timeline != before`, `perform::released`).

## THE ONE SHAPE (chosen for every cut)

**A core fn takes the outcome (or the word) plus the states it reads (before and / or after) and the facts, and answers the
text.** The outcomes (`Pressed`, `Moved`, `Released`/`ReleaseArm`, `Binned`, `Pictured`, `Clicked`) gain NO text fields:
`State` and `Moved` are `Copy` (`State` holds a `Drag`) and their tests compare them; a note needs the state AFTER the face
performed the outcome (the committed timeline), which the outcome cannot hold when it is returned; and a face that paints no
note (the kernel's serial wire today) would allocate a String on every pointer move. So: `fn <name>(outcome, &EditorState
[, before], &dyn NoteFacts) -> Option<String>` for outcome notes; `fn <name>(&EditorState / &Timeline, ..) -> String` for
readings; a word road's text through `fn <word>_said(ed, v, facts) -> Option<Said>` where `pub enum Said { Note(String),
Error(String) }` (None: not this word), the host keeping its writes exactly as today (which field it writes is the road's
behaviour, pinned by host tests; e.g. `track_moved_note` writes a SUCCESS into `error`, kept). The ONE place the core also
PERFORMS is the commit (below), because the brief moves `Drag::finish` there.

## COMMIT 1 — 4c-iv INFO (LEDGER SR1319)

Mechanism extended: `face::{State, hovered_clip}`, `view::{Layout, tc_readout, TcUnit}`, `edl::timecode`, `Timeline::{info,
reel_places, source_by_reel, track_label, track_number}`, `EditorState::{selected, selection, undo_depth, redo_depth}`.
NOT duplicated: the timecode is `edl::timecode` / `view::tc_readout` (no second formatter); the reel summary is the host's
ONE `Sources::summary` behind the fact; the info line's clock stays the host's.

1. `face/notes.rs` (NEW, `CHARTER: Stria — shared-core`, the message row's text and storage): `pub trait NoteFacts { fn
   reel_summary(&self, ed: &EditorState, c: &Clip) -> Option<String> { None } fn doc_path(&self) -> Option<String> { None }
   fn doc_name(&self) -> Option<String> { None } fn reel_lengths(&self, ed: &EditorState) -> Option<String> { None } fn tc(&self)
   -> Option<TcUnit> { None } }` + `pub struct NoFacts;` (impl with the defaults: the kernel's face today) + `pub enum Said`.
   THE OMISSION RULE (doc on the trait, test (2)): a clause that names a fact the face lacks is dropped from the sentence;
   where the whole answer IS the fact the host's own absent-fact text answers (`info: <reel>: no media summary`, `doc: untitled`
   — the host's wording for a document with no path); never an empty string, never a panic.
2. `face/info.rs` (NEW, `CHARTER: Stria — shared-core`, the info lines): the 42 INFO units by kind —
   - MOVE (host fn deleted; a `pub` one re-exported from `stria::nle_face` by `pub use`): `info_line` :14587,
     `reel_places_line` :14603, `info_time` :14579, `clip_info_len` :16823, `clip_info_note` :16810, `clip_info_reel` :18626,
     `clip_info_time` :16818, `clip_info_track` :16831, `doc_info_holds` :18200, `doc_info_tc` :18214, `marks_info_note`
     :16956, `track_info_count` :16934, `track_info_fades` :17765, `track_info_gaps` :17454, `track_info_label` :16919,
     `track_info_line` :16904, `track_info_more` :17435, `track_info_paired` :17747, `track_info_time` :16929,
     `transition_info_label` :17125, `transition_info_line` :17104, `transition_info_more` :17561, `transition_info_reel`
     :17574, `transition_info_tc` :17119, `view_info_more` :17781, `view_info_time` :17376, `doc_info_name` :19096 (over
     `facts.doc_name()`), `clip_info_hover` :17291 and `track_info_hover_row` :17727 (over `face::hovered_clip` / the
     `Layout` the host passes);
   - ADAPTER (the word road stays host: match + writes; its text from `<word>_said`): `clip_info_word` :16791, `doc_info_word`
     :17466, `doc_info_path_word` :18181, `marker_info_verb` :17139, `marks_info_word` :16943, `sources_info_word` :17228,
     `timeline_info_word` :14631, `track_info_word` :16878, `transition_info_word` :17093, `undo_info_word` :17064,
     `view_info_word` :17349, `info_verb` :4440 (its standing-line storage and `Instant` stay host: 4d);
   - STAYS (storage, no text): `info_text` :4461, `info_pending` :4468 (the standing info line's accessors, 4d's clock).
   Unlisted fns a listed one needs, moved with it: `playhead_info_line` :17182, `marks_playhead_text` :16977, `reel_named`
   :14564, `marker_jump_name` :9498 (if `marker_info_verb` reads it), `around_no_tc` :17714 (if read).
3. `face.rs`: doc bullet 4c-iv; `pub mod info; pub mod notes;` + one `pub use` line each (face.rs <= 1,452).
4. `nle_face.rs`: the moved fns deleted / re-exported, the adapters call the core, `struct HostFacts<'a>(&'a Face)` impl
   `NoteFacts` (summary through `clip_reel_line`'s `Sources::summary` + `seq_marks_fact`, `doc_path`, reel lengths, `self.tc`).
5. LEDGER SR1319 row; evidence dir `docs/dev/evidence/wave36-seat/striafacenotes/`.

## COMMIT 2 — 4c-v-a NOTES: the STORAGE, the COMMIT, the outcome notes (LEDGER SR1320)

Mechanism extended: `face::{State, Event, Input, ReleaseArm, Moved, Released}`, `face::perform::{Plan, released, moved}`,
`face::preview::{history, Picked::Clear}` (SR1318's clear: its performer now calls the ONE clear), `view::Drag::{finish,
finish_note, shown, gain_env_landing, track_gain_note}`, `editor::drag_refusal_note`. NOT duplicated: one finish (the
kernel's `release_arm` adopts `perform::commit`); one clear rule; the history pick keeps its own arm (it re-offers the input),
its note clear is `NoteState::clear`.

1. `face/notes.rs`: `#[derive(Debug, Clone, Default, PartialEq, Eq)] pub struct NoteState { pub error: Option<String>, pub
   note: Option<String>, pub xform: Option<String>, pub preset: Option<String> }` (held BESIDE `face::State`, which is `Copy`,
   like HelpState / EntryState). `impl NoteState`: `set(&mut self, line: Option<String>)` (THE writer of `note`: the host's
   `set_note` callers and its 145 direct writes go through it), `clear(&mut self)` (note = None: the history Clear's
   performer and `released`'s quiet arm), and THE RULE `clear_on(&mut self, input: &Input, st: &mut State)`: `xform` and
   `preset` cleared on every input that reaches the Rest row (today's :262 statements); `note` cleared iff the input is
   ACTING (a word `Input::Word`, a press, select-all, a key that is a named key (more than one char, not text) or a one-char
   text) and is not a click while the surface sends buttons; `st.drag_noted` reset. Proof it equals today's two fns in
   their order (`laid_clear` then `clear_note`): laid_clear's set (Input, button down, click when !buttons, a BOUND named
   key, a BOUND one-char text) is inside clear_note's acting set; on a click, laid_clear clears when !buttons first, so
   `drag_note_spared`'s keep (drag_noted && click) only ever applies when buttons is set, where both already keep; union =
   the rule above. The table test holds it against a reference transcribed from the two host fns (every Input x buttons x
   drag_noted x bound/unbound x note/none). `pub fn acting(input) -> bool` (the host's `acting` :8692, which `Road::Band`'s
   `seq_follow_owed` also reads, becomes a call).
2. `face/perform.rs` (extended, not bypassed): `pub fn commit(st: &mut State, ed: &mut EditorState, notes: &mut NoteState,
   d: Drag, tc: Option<TcUnit>) -> (Plan, Result<(), EditError>)`: the host's arm transcribed in order — t0, the envelope
   landing, `finish_note` read BEFORE (through `notes::note_tick(tl, t, tc)`: `tc_readout` with a unit else `note_ticks`),
   `before = ed.timeline.clone()`, the ONE `d.finish(ed)`; Ok: the envelope note, the finish note, the drag note (error
   cleared, `st.drag_noted = true`), the pan note; Err: `notes.error = drag_refusal_note(&e)`; returns
   `released(&ReleaseArm::Commit(d), ed, ed.timeline != before)` (the kernel's `changed`). `Plan` gains NO field (vplay.rs
   builds it only as `Plan { repaint, ..plan }`, so a field would compile, but none is needed: the note is in `NoteState`).
   `ReleaseArm::Commit`'s doc (face/drag.rs:120-123) rewritten: "the performer is `perform::commit`: it runs the ONE
   `Drag::finish` and writes the notes; a face with no note row passes a NoteState it never paints".
3. Outcome notes (MOVE into `face/notes.rs`, host fns deleted or one-line): `drag_note_text` :18054, `drag_note_len` :18084,
   `drag_note` :18045 (into `commit`), `drag_move_note` :17270, `drag_note_spared` :18092 (into `clear_on`), `gain_env_drag_note`
   :10777, `pan_drag_note` :8576 (+ `pan_reading` :10537), `move_note` :16729 (also read by `move_note_word`), `track_drag_text`
   :19887, `grade_slider_line` :20613, `grade_note` :4900; the unlisted outcome notes they need: `drag_live` :18772 (the live
   line `<note> ..`), `track_drop_note` :19894 (`Moved::Header`), `grade_slider_live` :20654 (`Moved::Grade`),
   `track_moved_note` :19804 (text only; `meters_follow` stays host, 4e), `grade_slider_note` :20661, `gain_env_del_note`
   :11566, `opacity_key_del_note` :12316, `audio_line` :3255, `db_words` :3250, `track_drag_words` :19796,
   `drag_transition_len` :18100, `gain_env_land` :10770, `note_tick` :22536. Storage fns: `set_note` -> `NoteState::set`,
   `clear_note` / `laid_clear` -> `NoteState::clear_on`, `track_gain_note` -> one line `{ notes.error = None; notes.set(l) }`.
4. `face.rs`: doc bullet 4c-v-a; `pub use notes::{NoteState, ..}`.
5. `nle_face.rs`: `pub last_error` + `pub note` + `xform_note` + `preset_note` -> `pub notes: timeline_core::face::NoteState`
   (`self.last_error` -> `self.notes.error`, `self.note = X` -> `self.notes.set(X)`, reads -> `self.notes.note`); Rest's
   :262 three clears -> `self.notes.clear_on(&input, &mut self.core)`; `history_picked`'s clear -> `self.notes.clear()`;
   `released`'s Commit arm -> `let (plan, _) = face::perform::commit(&mut self.core, &mut self.state, &mut self.notes, d,
   self.tc); true` (the host's answer stays `true`, as today); the move / header / grade arms take their text from the core.
6. FIELD PATHS (counted in the commit body): tests/nle.rs `face.last_error` -> `face.notes.error` (2,095 lines),
   `face.note` -> `face.notes.note` (895), the inline tests (173), and **vessels/stria-view/src/main.rs (49 + 50 lines) —
   NOT in my FILES list: I ask the seat's grant for field paths only in that file** (no stria-view behaviour moves). Without
   the grant the storage cannot move (the field is `pub` and read there), and I build commit 2 without the storage move and
   say so.
7. LEDGER SR1320.

## COMMIT 3 — 4c-v-b NOTES: edit / word notes, refusals, readings (LEDGER SR1321)

Mechanism extended: `editor::{edit_note, refusal_note, label_note, select_note, transition_all_note, markers_note,
fill_gaps_note}`, `Timeline::{track_word, track_label}`. NOT duplicated: a text the editor already words is called.

1. `face/notes.rs` (MOVE, the rest of the listed 4c-v, by group):
   - gaps: `gaps_note_label` :16596 (text); ADAPTERS `gaps_note_verb` :5679, `gaps_all_note_verb` :6269, `gaps_more_note_verb`
     :7704, `gaps_three_note_verb` :7737, `gaps_keep_all_note_verb` :20867;
   - marks / markers: `mark_text` :15696, `marks_note` :15684, `marker_line` :11925, `mark_span_note` :15808 (adapter),
     `sync_markers_note` :22299;
   - selection / move / link / labels: `selection_label` :16669, `changed_label` :16557, `move_note_label` :16741,
     `label_tag` :14532, `link_split_text` :20912, `select_same_note` :18373; ADAPTERS `selection_note_word` :16637,
     `move_note_word` :16711, `link_note_word` :16377, `label_word` :14515, `clipboard_note_word` :18930;
   - transitions: `transition_note` :8110, `transition_kind_label` :15622, `transition_list_line` :18270, `transitions_line`
     :15637, `transition_seek_line` :15292, `transition_step_note` :10397 (adapter), `transition_all_note_word` :14790 (adapter);
   - razor / straddle: `razor_skip_note` :22279, `razor_locked_text` :22284, `straddle_note` :18677, `razor_note_word` :18155
     (adapter);
   - titles / placement / pan: `title_text` :3214, `title_ink_line` :20287, `title_size_line` :20356, `title_style_note`
     :10130, `placement_note` :9535, `pan_line` :5180, `xform_note_verb` :6632 (adapter: writes `notes.xform`), `nudge_line`
     :3636, `laid_line` :6241;
   - lists / readings: `track_list_line` :18403, `track_labels` :22185, `depths_text` :22885, `clip_reel_line` :4430 (over
     `facts.reel_summary`), `reel_line` :2430 / `reel_line_clip` :21742 (one-line), `retitle_line` :21199, `goto_note` :15399 /
     :15706, `seq_offer_text` :20542, `roll_tool_note` :7397, `ripple_all_note` :9016, `note_no_picture` :1986 (text; the
     player's `play` field read stays), `save_noted` :19068 (text; the save stays), `note_keep` :6027 (file NAME passed in);
   - STAYS (named, reason): `message_text` (pick order, ALIGN (ii)), `watch_note` :12806 (the reel watch's storage:
     platform), `doc_text` :5041 (the EDL file the save writes: platform), `proxy_line_take` :19932 (the proxy job: its text
     moves only if it is pure; else NOTES-MORE), `text` :87 / :12736 / :22825 (a paint impl and two test helpers: mis-listed by
     name), `paint_labelled` / `paint_source_labels` / `label_shapes` (paint).
2. `nle_face.rs`: the moved fns deleted / one-line; adapters call `<word>_said`.
3. LEDGER SR1321.

## COMMIT 4 — 4c-vi EXPORT lines + the usage / refusal helpers (LEDGER SR1322)

1. `face/notes.rs`: `export_line` :2895, `export_line_passes` :23610, `export_presets_line` :13441, `export_usage` :2718,
   `job_line` :2908 (over a plain `JobLine { done, total, name, passes, .. }` the host fills from its job: the progress is a
   platform fact), `waiting_note` :7595, `running_note` :11347, `again_stale_note` :21900, `note_unreachable_presets`
   :20843, `picked_line` :8180 (texts over numbers / names handed in); helpers `goto_usage` :13873, `tc_usage` :13878,
   `usage_tail` :14246, `usage_refusal` :14260, `refusal_usage` :14268, `find_marker_refusal` :23002, `marker_move_refusal`
   :16401, `preset_name_refusal` :14765, `preset_plan_refusal` :23664, `recover_refusal` :22252, `straddle_refusal` :18682,
   `pan_reading` (moved in commit 2); `frame_message` :3143 (a read of the stored lines: stays a host accessor over
   `notes`). STAYS: `paint_help`, `paint_message` (paint), `doc_timeline` / `saved_timeline` / `slip_clip_timeline` (timeline
   values, no text: mis-listed by name), `LabelCache::line` / `LufsRun::line` (paint cache; normalize progress: 4e).
2. LEDGER SR1322.

If a commit proves larger than measured I split it at a group boundary above and say so; what does not fit is handed back
measured (the brief's rule).

## TESTS (every commit)

(1) HOST ORACLE TABLE, in the core (`face::info::faceinfo_tests`, `face::notes::facenotes_*`): for each moved fn, the strings
    the host suite asserts today for it (found by the fn's fixed prefix, e.g. `stats:`, `info:`, `track:`, `move:`, `trim:`,
    `slip:`, `env:`, `transition:`, `export:` in tests/nle.rs and the inline tests), the scene rebuilt on an `EditorState`
    (press / drag / release / word), the expected string transcribed byte for byte with the host test's name on the row;
    a scene that needs host machinery (a job, a file, a decoded reel) is counted as host-pinned, its host test the oracle.
    Commit 2's table also holds `NoteState::clear_on` against the reference transcription of `laid_clear` + `clear_note` +
    `drag_note_spared` (every Input variant x buttons x drag_noted x bound x note), and `perform::commit` against the host
    arm (move, trim in/out, slip, slide, transition edge, gain env, pan point, opacity point, track gain, a refusal; the plan
    = `released`'s).
(2) NO-FACTS FACE (the kernel today): every moved fn called with `NoFacts` (no summary, no path, no tc, no lengths) answers a
    non-empty sentence by the omission rule; a table over every fn name with its NoFacts answer pinned.
(3) GO-RED, one per table, logged .txt, file restored by sha256: commit 1 `info_line`'s `+<n>` overflow clause dropped;
    commit 2 the click-with-buttons exception dropped from `clear_on`; commit 3 `select_same_note`'s plural dropped; commit 4
    `job_line`'s pass count dropped.

## GUARDS (every commit)

SUITES: baselines at ebd115433 before any edit (RUNNING since 08:05: `cargo test -p timeline_core`, `-p stria --no-fail-fast`,
`-p stria-view`, `-p nle`; CARGO_TARGET_DIR tgt-striafacepress, `free -m` >= 6000 before each); after each commit identical
pass / fail NAME sets but the new core tests; the only expected red `striaentryusage_bare_word_refused_with_usage`;
`git diff --exit-code -- handlers/stria/tests/face_goldens.txt` empty (a changed golden is a STOP); a host test EXPECTATION
change is a STOP-and-report (field paths are not expectations; counted). NO_STD: `cargo check -p timeline_core
--no-default-features` rc 0 per commit, go-red by a temporary `use std::time::Instant;` in the new module, restored by sha256.
GATES: `./arroyo gates` per commit (deps the known red; ONEFACE only down), `bash unaos/scripts/ledger-check.sh` RED count
before / after (my rows add none). ONE-FACE CHECK after each commit: `grep -n 'format!\|String::from\|\.to_string()\|push_str'
handlers/stria/src/nle_face.rs` restricted to message-row text fns (census.py re-run): what remains, each with its reason.
FILES only: face.rs, face/{info,notes,perform,drag,preview}.rs (drag.rs: the Commit doc; preview.rs: the history Clear doc
line), nle_face.rs, tests/*.rs (field paths), stria-view main.rs (field paths, IF GRANTED), LEDGER.md, the evidence dir,
oneface.baseline only if a row goes stale. No kernel file, no user-stria, no keys.rs row, no editor.rs / view.rs change
expected (a text that must sit beside its data would be said first).

## GATE-ONEFACE: proposed registry lines (NOT edited without the seat's word)

Today's vocabulary catches only the kernel's `edit_*_note`. After this arc these names have no host declaration (deleted or
`pub use`), so these rows would red a note fn reappearing in a face (rule 2 in `handlers/stria`, rule 1 in a Stria-tied
kernel file):
```
stria | word | *_info_line *_info_more *_info_label *_info_time *_info_tc *_info_reel   # the info lines (face/info.rs)
stria | word | info_line reel_places_line                                             # the stats lines
stria | word | drag_note_text drag_note_len *_drag_note track_drag_words track_drag_text # the drag / track notes
stria | word | grade_slider_line audio_line db_words                                   # the readings
stria | word | export_line export_line_passes job_line                                 # the export lines
stria | word | *_refusal *_usage                                                       # the refusals and usage tails
```
(each row's census in the kernel taken before landing; a generic name kept `word`, never `distinct`).

## For the bench, and the hand-back

The kernel-vs-host table (vplay.rs read-only: its `[nle]` lines, `snap_word`, `edit_undo_word`, `AUDIO_WORDS`, the striaunitedk
second copies) sorted same-text / host-is-the-one-behaviour / ABSENT with the core fn per row; 4d SHUTTLE and 4e METERS
re-measured at my tip with a commit split each; the WORDROADS population grouped by performer kind with counts; NOTES-MORE (the
unlisted text fns above not moved here) measured.
