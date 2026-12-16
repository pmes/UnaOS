# STRIAHOSTROADS (LEDGER SR1352 onward): the 66 HostRoad words, and CANCEL-DECLINES

Executor striahostroads, Opus. Worktree /home/user/exec/striahostroads, branch exec-rmbp-striahostroads, cut 672feab4d (0 dirty).
Every line number is at 672feab4d unless it says `@4d05e3395` (the bench's kernel, origin/exec-striaunited-kernel, read with
`git show`, READ-ONLY; it is based on 3644fd3ee, before SR1338 / SR1345, and names none of `Faced`, `word_road`, `Class`,
`Worded`, `class_of`). Host arms measured by a brace-count extractor over nle_face.rs (scratch tools/fnbody.py, wordarms.py).

## ALIGN

(a) CODEX handler: **Stria** (A/V, "Premiere, VLC", docs/CODEX.md:41); the editor face is Stria's (BP-handlers-14,
handlers.md:26), ONE app, ONE face core (R104, RULINGS.md:135).

(b) BP-shape-2 / BP-handlers-4 / R104. The capability: "what each of Stria's editor words does, typed, keyed or pressed". ONE
no_std core: **`unaos/libs/media/timeline_core`** (`face::words`, new siblings `face/says.rs` and `face/picks.rs`, `editor`,
`keys` read only). The two callers: (1) host `handlers/stria/src/nle_face.rs` (`Face::verb` :4998 -> `core_word` :22478 ->
`face::word_road`; `Face::key` :544 -> `face::route`); (2) on UnaOS the kernel Player's EDL mode, vplay.rs@4d05e3395
(`edit_line` / `edit_route` / `edit_word_road`), NOT edited: the hand-back gives the bench the calls. Lines that stay outside
the core, each face-only by platform: the host's `HostFacts` / `EntryVocab` impls (its Sources summary, its saved file, its
font's row fitting, its encoders' usage); the standing `info` line's wall clock (`SourceInfo.since`, `INFO_SECS`); the running
jobs Escape stops (export / loudness / proxy / normalize: threads and atomics); `reel-length`'s file length (`Sources`).
Nothing new under handlers/ is a capability: host lines are call sites, fact impls, deletions.

(c) BP rows kept, each against this diff: BP-shape-2 (every moved fn lands in timeline_core); BP-shape-4 (names: `says`,
`picks`, `WordState`, `SPELLINGS`, `cancel_live`: subsystem names); BP-handlers-4 (no new crate, no dep); BP-handlers-14 ("the
verbs are ONE `EditorState::verb` both faces call": the edit words join it; "ONE key table `timeline_core::keys` ROWS": four
rows change their Answer column, below, nothing else); BP-handlers-3 / BP-shape-8 (no kernel file). Sheet at cap, not in
FILES: the BP-handlers-14 clause (WORDROAD's word road holds every face word; HostRoad gone) is PROPOSED in the hand-back.
blueprint: shape,handlers kept=BP-shape-2,BP-shape-4,BP-handlers-3,BP-handlers-4,BP-handlers-14 changed=none.

(d) LAWS §3 (one arc, commits each green, executor branch only, every finding on one list), §4 (Opus; own fixture, no
battery), §5 (execution, go-red by mutation, no pipe scoring, counts with their sha), §8 THE SECOND MEASURE (R131). R136
(NOSEL), R134 / R135 (key table). HEAD rules 16-21.

## WHAT I EXTEND, WHAT I WILL NOT DUPLICATE

- `face::words::word_road` / `perform` / `Faced` / `Worded` (SR1345) ARE the road: every former HostRoad word becomes a row
  of an existing class; no second road, no second table. `class_of` / `editor::lookup` unchanged.
- The text fns SR1319-SR1322 moved (face::info, face::notes) are CALLED, never copied: 20 of the 66 arms are already "a core
  text fn + a host line that stores it" (table column `text`).
- `EditorState::verb` (+ nosel) is THE edit dispatch: the edit words join `verb_unnamed`'s arms there.
- The step rule `editor::slipslide_word` (SR9002: `slip-10` in THE dispatch, named by `sibling_word`, refused by the outer
  word) is the ONE step mechanism: nudge / roll join it; `face::slipslide_word`'s host-only prefix wrapper is deleted.
- `NoteFacts` (notes.rs:32) and `EntryFacts` (entry.rs:89) are THE fact traits: Faced carries them; one defaulted method added.
- `HelpTable` (face.rs:1333) is the face's key table built once: it keeps the pairs it was built from (`keys()`), so key-for /
  key-of / words read the SAME table the help reads (the host's `self.keys`, the ring's `(ring_label, word)` pairs).
- Not touched: `Route`, `Effect` (the kernel matches both exhaustively, vplay@4d05e3395 :2234-2246, :2941), `NoteState` (built
  as a struct literal in a kernel static, `BAND_NOTE`), `EntryFacts` impls, `HOST_PERFORMERS` (option K below), NOSEL's rule.

## THE PLUMBING (lands in the first commit that needs each piece)

- `Faced` (words.rs:232): `width: u32` -> `layout: view::Layout` (Copy; `layout.w` is the old width; the host passes
  `self.layout()`, which it already computes for `width`); + `facts: &'a dyn NoteFacts`, `vocab: &'a dyn EntryFacts`,
  `words: &'a mut WordState`. Host borrows: `HostFacts(&Face)` becomes `HostFacts { sources, pcache, path, clean, tc,
  labels, fit_w }` over disjoint fields (the same five answers, read from fields, so Faced's `&mut` field borrows split).
- `pub struct WordState { pub find: Option<String> }` (Default) beside `State` (String, so not in the Copy State): the word
  road's own memory. `face::State` gains `tc: Option<TcUnit>` (Copy, default None = the host's default, nle_face.rs:194).
- `NoteFacts::fit(&self, line: String) -> String { line }`: the face's row fitting (host: `words_fit`, text_host's elide over
  its row width; a face with no font measure leaves the line whole).
- `HelpTable { rows, keys: Vec<(String, &'static str)> }` (private field) + `pub fn keys(&self)`; `host()` keeps its argument,
  `ring()` its `pairs`. `keys_for_in` / `action_of_in` (nle_face.rs:20120 / :20126, pure) move to face.rs beside it.
- `Plan` for a Core word: `perform::verb`'s rule over the word (save iff the timeline changed, seek iff the playhead moved,
  else repaint). The 13 SR1345 Own rows keep "never saves, never seeks, document byte-equal" (their test stays, scoped to
  them); `Own::at_press(self) -> bool` names exactly those 13, so the kernel's press-time call (SR1345 item 6) keys on it.

## PER-WORD TABLE (66 rows; host arm at 672feab4d; class after; core fn; text fn; NOSEL; kernel call; noticed on UnaOS)

Kernel call for every Core / Editor row once the bench adopts `word_road` (SR1345's call, vplay `edit_line` / `edit_route`):
`face::word_road(w, Faced { .., layout: band layout, facts: &face::NoFacts, vocab: &face::NoVocab, words: &mut e.words })`.
"noticed" is against today's kernel (4d05e3395: every one of these is "not a face word").

| # | word | host arm | class after | core fn | text fn | commit |
|---|---|---|---|---|---|---|
| 1 | words | words_verb :16933 | Core(Note) | says::words | says (WORDS_SHOWN, key_actions, words_noun, words_syntax moved) + facts.fit | N |
| 2 | key-for | key_for_verb :16517 | Core(Note) | says::key_for over HelpTable::keys | says | N |
| 3 | key-of | key_of_verb :17770 | Core(Note) | says::key_of over HelpTable::keys | says + keys::help_phrase | N |
| 4 | stats | timeline_info_word :14229 | Core(Note) | info::stats_said | info (exists) | N |
| 5 | clip-info | clip_info_word :16208 | Core(Note) | info::clip_info_said + face::hovered_clip(layout) | info | N |
| 6 | track-info | track_info_word :16258 | Core(Note) | info::track_info_said + track_info_hover_row(layout) | info | N |
| 7 | sources-info | sources_info_word :16468 | Core(Note) | info::sources_info_said | info | N |
| 8 | doc-info | doc_info_word :16627 | Core(Note) | info::doc_info_said(facts) | info | N |
| 9 | view-info | view_info_word :16546 | Core(Note) | info::view_info_note(layout) | info | N |
| 10 | playhead-info | playhead_info_word :16411 | Core(Note) | says | playhead_info_line / _time / _track moved to info.rs | N |
| 11 | undo-info | undo_info_word :16353 | Core(Note) | info::undo_info_note(facts.saved()) | info | N |
| 12 | marks-info | marks_info_word :16275 | Core(Note) | info::marks_info_note | info | N |
| 13 | transition-info | transition_info_word :16371 | Core(Note) | info::transition_info_line | info | N |
| 14 | marker-info | marker_info_verb :16393 | Core(Note) | info::marker_info_note | info | N |
| 15 | used | used_word :15123 | Core(Note) | EditorState::used | says (the four lines) | N |
| 16 | unused | unused_word :15262 | Core(Note) | Timeline::unused_sources | says | N |
| 17 | transitions | transitions_word :15163 | Core(Note) | notes::transitions_line | notes | N |
| 18 | markers | markers_verb :15349 | Core(Note) | EditorState::markers_note | editor | N |
| 19 | gaps (+ `gaps all|longest|shortest`) | gaps_word :16066, gaps_arg_word :16314 | Core(Note); longest / shortest Core(Pick) | gap_words_track, track_gaps, common_gaps | says (gaps_len, gaps_at, gaps_extreme moved) + notes::gaps_note_label | N |
| 20 | selection | selection_note_word :16099 | Core(Note) | notes::selection_note | notes | N |
| 21 | marker-list | marker_list_verb :16797 | Core(Note) | info::marker_near, editor::jump_tc | says | N |
| 22 | transition-list | transition_list_word :17225 | Core(Note) | notes::transition_list_line | notes | N |
| 23 | track-list | track_list_word :17333 | Core(Note) | notes::track_list_line | notes | N |
| 24 | selection-list | selection_list_word :17355 | Core(Note) | notes::selection_label, jump_tc | says | N |
| 25 | source-list | source_list_word :17398 | Core(Note) | says (source_clip_counts moved) | says | N |
| 26 | clip-list | clip_list_word :17548 | Core(Note) | says (clip_list_track moved) | says + info::clip_info_reel / _time / _track | N |
| 27 | clipboard-info | clipboard_note_word :17827 | Core(Note) | notes::clipboard_note | notes | N |
| 28 | used-prev | used_step_word :15709 | Core(Pick) | EditorState::used_step | says | N |
| 29 | used-next | used_step_word :15709 | Core(Pick) | EditorState::used_step | says | N |
| 30 | gap-longest | gap_word :15008 -> gap_longest_word :17251 | Core(Pick) | gaps_extreme + seek | says | N |
| 31 | gap-shortest | as 30 | Core(Pick) | as 30 | says | N |
| 32 | info | info_verb :4345 | Platform(Plat::InfoLine) | info::info_said(facts) | info | N |
| 33 | close-sync | gaps_three_note_verb :7554 | Editor (spelling of `close-gaps sync`) | editor::SPELLINGS | host note arm kept (EDITOR-NOTES owed) | E |
| 34 | close-all | gaps_more_note_verb :7522 | Editor (spelling of `close-gaps all`) | editor::SPELLINGS | as 33 | E |
| 35 | speed (and bare `rspeed`) | verb_unnamed :303 speed_verb :3423, rspeed_cycle :9132 | Editor | speed_word, speed_verb, next_speed, SPEED_CYCLE, rspeed_cycle into editor.rs arms | refusal_note (as today) | E |
| 36 | title | verb_unnamed :304 add_title :3191 | Editor | add_title, TITLE_SECS into editor.rs (title_text is notes') | refusal_note | E |
| 37 | nudge-10 | verb_unnamed :305 slip_word :7270 via face::slipslide_word | Editor (step rule) | editor::slipslide_word extended | sibling_word names `nudge -10` (as today) | E |
| 38 | nudge+10 | as 37 | Editor | as 37 | `nudge +10` | E |
| 39 | roll-10 | as 37 | Editor | as 37 | `roll -10` | E |
| 40 | roll+10 | as 37 | Editor | as 37 | `roll +10` | E |
| 41 | swap-prev-sync | swap_sync_button_alias :19632 | Editor (spelling of `swap-prev sync`) | editor::SPELLINGS | refusal_note (form word, as today) | E |
| 42 | swap-next-sync | as 41 | Editor | as 41 | as 41 | E |
| 43 | duration-ripple | duration_ripple_alias :21147 + duration_word :14913 | Editor (spelling of `duration- ripple`) | editor::SPELLINGS | host duration_word note (EDITOR-NOTES owed) | E |
| 44 | duration+ripple | as 43 | Editor | as 43 | as 43 | E |
| 45 | in | mark_verb :2324 (+ source_in_out :11816) | Core(Marks) | mark_toggle, set_marks (the ONE commit), edl::tc_entry; a source loaded -> `mark in` through EditorState::verb | says (the two refusals), notes::usage_tail over vocab | E |
| 46 | out | as 45 | Core(Marks) | as 45 | as 45 | E |
| 47 | title-ink-edit | title_ink_edit_word :19127 | Core(EntryEdit) | selected_title_style + EntryState::open | notes::title_ink_line; TITLE_INK_EDIT_REFUSAL moved | E |
| 48 | title-size-edit | as 47 | Core(EntryEdit) | as 47 | notes::title_size_line; TITLE_SIZE_EDIT_REFUSAL moved | E |
| 49 | retitle-edit | retitle_edit_word :19986 | Core(EntryEdit) | selected_title_style + EntryState::open | notes::retitle_line; RETITLE_EDIT_REFUSAL moved | E |
| 50 | clip-pick | clip_pick_word :18010 | Core(Pick) | EditorState::select | says + info::clip_info_note | P |
| 51 | source-select | source_select_word :18067, _noted :18094 | Core(Pick) | face::select_source | says | P |
| 52 | transition-pick | transition_pick_word :17715 | Core(Pick) | select_transition | says + info::transition_info_line | P |
| 53 | marker-pick | marker_pick_verb :18158 | Core(Pick) | jump_targets, seek | says + info::marker_info_note | P |
| 54 | deselect-track | deselect_track_word :17971 | Core(Pick) | EditorState::deselect_track | says + info::track_info_count | P |
| 55 | select-at-markers | select_at_markers_verb :16740 | Core(Pick) | EditorState::select_at_markers | says | P |
| 56 | select-view | select_view_word :17010 | Core(Pick) | info::view_shown(layout), select_many | says | P |
| 57 | view-selection | view_selection_word :17446 | Core(Pick) | view_selection_span moved, Layout::row0_showing -> st.row0, st.view | says + info::view_info_time | P |
| 58 | goto | goto_verb :9922 | Core(Pick) | goto_target moved, edl::tc_entry / tc_delta, seek | notes::GOTO_USAGE, usage_tail(vocab) | P |
| 59 | tc | tc_verb :3487, tc_set :5483 | Core(Tc) | State.tc (moved from Face.tc) | vocab::tc_units, tc_unit_of moved | P |
| 60 | find-prev | find_step_word :14140 | Core(Find) | WordState.find (moved from Face.find_text), EditorState::find | says | P |
| 61 | find-next | as 60 | Core(Find) | as 60 | says | P |
| 62 | find-clip | find_clip_word :13871 | Core(Find) | EditorState::find, notes::find_marker_refusal | notes::FIND_CLIP_USAGE | P |
| 63 | grade-slider | grade_slider_verb :19429 | Core(GradeSlider) | State.grade_slider (already core) | GRADE_SLIDER_CH / _USAGE moved | P |
| 64 | rows-up | rows_scroll_word :15536 | Core(Rows) (extended) | view::row0_step(layout) -> State.row0 | `<w>: <e>` | P |
| 65 | rows-down | as 64 | Core(Rows) | as 64 | as 64 | P |
| 66 | reel-length | reel_length_verb :20437 | Platform(Plat::Open) | reads the reel's file length (Sources::duration, seq_added), then set_source_lengths | its REEL_LENGTH_* | P |

Counts of the 66: Core 52 (Note 27, Pick 13, Marks 2, EntryEdit 3, Tc 1, Find 3, GradeSlider 1, Rows 2), Editor 12 (rows
33-44), Platform 2 (`info` InfoLine, `reel-length` Open). WORDS after: Editor 289, Core 65, Platform 52 (406). Class::HostRoad: EMPTY and DELETED (with Worded::HostRoad) in commit P.
Noticed on UnaOS once the bench adopts the road: every list / info word says its line ("used: 2 clips of A overlap 13..23",
"marks-info: ..."); picks and selects move the selection / playhead and say so; in / out mark at the playhead or a typed tc;
`goto 00:00:01:00` seeks; `tc` toggles the band's readout unit (`e.face.tc`; the band must read it: kernel call
`view::tc_readout(.., e.face.tc)`); find-clip / find-next keep the text across words; rows-up / rows-down scroll the band's
rows; grade-slider arms the slider; `info` and `reel-length` say `<w>: not on this face yet` (the kernel lacks the standing
line's clock and the reel's file length): a Plat the kernel lacks shows `not_here_note`, and the kernel may instead show
`info::info_said(.., &NoFacts)`'s text as a band note (its call, no core change).

## MEASURED DEPARTURES FROM THE BRIEF'S PREMISES (the seat rules each in MEASURE)

Q1 NOSEL rows. SR1338's coverage test (tests/nosel.rs:318) is TWO-WAY over keys ROWS rows with `Answer::Editor`: it forces a
row for those and FORBIDS a row for any other word. So VERBS-only edit words (`speed`, `title`, spellings) CANNOT take a NOSEL
row; they keep `nosel_kind` None = `verb_unnamed` unchanged (with nothing selected `speed` refuses `NoClip` as today). R136
would class `speed` kind 3 (a clip attribute): owed NOSEL-VERBS (widen the coverage to WORDS' Editor rows), not built here.
Q2 the four step rows. keys.rs:1017 holds `Answer::Editor` exactly when EditorState::verb answers a ROWS word. Moving
nudge±10 / roll±10 into the dispatch therefore forces: keys rows :159 :160 :181-184 `Answer::Face` -> `Answer::Editor`
(Faces stay Host: no ring byte), and NOSEL rows `nudge-10`, `nudge+10`, `roll-10`, `roll+10` = `NoSel::Need` (as their one-frame
rows). Consequence: with NOTHING selected their refusal becomes kind 2's `needs_selection_note` ("nudge-10: no such clip;
select the clip it acts on") instead of "nudge-10: <NoClip>". No host test pins the nothing-selected text (grep: nle.rs:6375
pins `roll+10: <err>` WITH a selection: unchanged); keys pins that read the Answer column change (listed per commit).
PROPOSED: build it (R136-consistent). Alternative: none that keeps the dispatch the one owner.
Q3 spellings. Two rewrite behaviours are PINNED today: the steps refuse and name by the OUTER word (nle.rs:6375 `roll+10:`),
the swap buttons by the FORM (nle.rs:30811 / :30818 `swap-next sync`). So two mechanisms, each existing: the STEP rule
(slipslide_word, above) and ONE SPELLINGS table `editor::SPELLINGS: &[(&str, &str)]` = swap-prev-sync, swap-next-sync,
duration-ripple, duration+ripple, close-sync, close-all -> their forms, resolved by `editor::spelled(v)` at the head of
`EditorState::verb` BEFORE arming and at the host's one place (Face::verb :5000, where swap_sync_button_alias sits): a
spelling IS its form, named and refused as it. Consequence (unpinned, grep at 672feab4d finds no history pin):
duration±ripple, close-sync, close-all undo entries are named by the form (`duration- ripple`, `close-gaps sync`,
`close-gaps all`) as swap's are, instead of the button word. Notes and refusals: byte-identical (they use the form today).
Q4 in / out are NOT Editor: their refusals are composed strings (`in: tick 5 is not before the out mark 3`, `in: <tc
message><usage tail>`) an `EditError` cannot carry; through EditorState::verb the host's error path would print
`refusal_note` and change pinned text. They become Core(Marks): the word road performs the host arm and commits through
`EditorState::set_marks` (the ONE commit); plan.save true when the marks changed.
Q5 HOST_PERFORMERS (option K). `tc` (Performer::Timecode), `find-next` (Find), `enter goto` (EntryLine: "the goto word") name
performers this arc moves into the core. Flipping their rows to Both changes the kernel's keys (0x74 `t`, 0x06 Ctrl+f, 0x07
Ctrl+g would route to the editor before the bench adopts the road) and the ring help (counts, reason rows, HELP_REST_FNV). This
arc keeps those rows and reasons as they are and names owed KEYROWS-HOSTROADS (flip the three rows, drop the three performers,
re-pin), for the bench's adoption commit. Q: or flip here?
Q6 ledger ids: the brief mints SR1352-SR1355; with the coordinator's CANCEL commit and NOSEL-TRANSITION the arc is FIVE or SIX
commits. PROPOSED: SR1352 CANCEL, SR1353 N, SR1354 E, SR1355 P, SR1356 NOSEL-TRANSITION (if it rides). Grant SR1356?

## COMMIT C — SR1352 CANCEL-DECLINES (the coordinator's item; does not wait)

MEASURED today:
- Key, host side (`Face::key` :544): `help_cancel_grab` (:18699: help shown and act `cancel` -> drop a held header), then
  `face::route("cancel", shown)`: shown -> `Dismiss` -> `help.hide()`, returns TRUE; else `Route::Cancel` -> `transport(Cancel)`
  (:22507) = `bin_carry_cancel() | find_cancel() | (core.drag.take() || drop_track_grab() || cancel_export() ||
  cancel_loudness() || cancel_proxy() || cancel_normalize())`: returns FALSE when none ended -> `key` false -> the host
  ALREADY declines Escape with nothing live. The entry line takes Escape first (Road order; entry.rs:172 `Cancelled`; ring
  0x1B maps to it, entry.rs:610; closed line: None, :431).
- Typed, host: `core_word` (:22484): `Worded::Platform(Cancel)` -> `transport(Cancel)`, then `Some(true)` ALWAYS: a typed
  `cancel` with nothing live is taken silently (wordroad.rs:60 pins the `true`).
- Kernel@4d05e3395: ring 0x1B -> `cancel` -> `route`: help shown -> `Dismiss` -> `help_hidden` (taken); else `Route::Cancel`
  -> `return None` (:2244: declined; its live drag is NOT dropped).
- The live things Escape ends (all of them, measured, in the host's order): (1) a bin carry `face::bin_carry_cancel` (core
  State); (2) the find text `find_text` (host String until commit P, then WordState); (3) the live drag `core.drag` (core);
  (4) a held header `face::drop_track_grab` (core); (5)-(8) the running export / loudness / proxy / normalize jobs (host
  threads and atomics: PLATFORM). Help shown and the entry line open are ended by their own roads before the cancel road.
BUILT: ONE core answer `face::words::cancel_live(st: &mut State, ed: &mut EditorState, l: &Layout, words: Option<&mut
WordState>) -> Cancelled { ended: bool, header_note: bool }`: (1) | (2) | ((3) || (4)), the host's order and short-circuits
exactly; `ended` false = nothing core-live. The platform's jobs stay the face's performer, run only when the core ended none
of (3)/(4) (today's `||` chain). The typed word: `word_road` stays `Platform(Cancel)` (the jobs make it platform); the face
performs `cancel_live` then its jobs; when neither ended anything a typed `cancel` writes the core's note
`notes::nothing_to_cancel_note()` = `cancel: nothing to cancel` (taken: the entry line consumed it) instead of silence.
DECLINE, per face, through what exists (no Route / Effect variant): host `Face::key` returns false (already: unchanged), so
`face::dispatch`'s offer answers `Some(false)` and dispatch returns false; kernel `edit_route`'s `Route::Cancel` arm: `let c =
face::cancel_live(&mut e.face, &mut e.st, &layout, None); if c.ended { BAND_DIRTY; Some(repaint) } else { None }` (None =
declined, as today; the caller-side decline lines the bench added for "nothing live" go: the bench names them).
Changed host expectations: a typed `cancel` with nothing live now leaves the note `cancel: nothing to cancel` (was none);
wordroad.rs:60's `true` unchanged; Escape keys unchanged (already declined). Each listed before / after in changed-C.md.
TESTS (tests/cancel.rs): Escape on the ring (`KeyIn::Ring(0x1B)`) and the host (`KeyIn::Host{"Escape"}`) through
`face::dispatch` in the four states: help up -> Dismiss (taken), entry open -> Cancelled (taken), drag live -> drag gone
(taken), nothing -> DECLINED (false); `cancel_live` table (each live thing alone, two together: the host's `|` / `||`
order); typed `cancel` note. Go-red: `cancel_live` answering `ended: true` always reds the nothing row. Kernel call and the
bench's decline lines it deletes: in the hand-back (the bench names the earlier taker; its comment goes in the test).
ONEFACE: `stria | word | cancel_live nothing_to_cancel_note`.

## COMMIT N — SR1353 THE NOTE / LIST / INFO WORDS (rows 1-32)

- face/says.rs (new, CHARTER "Stria — shared-core. What the list and info words say: the core text and the note each writes"):
  `pub enum Line { Note(String) /* notes.set, error kept */, Info(String) /* error cleared, then notes.set: the host's
  info_say */, Error(String) }`, `pub fn said(w: &str, f: &mut Faced) -> Option<Line>` (None: not this word's form ->
  NotAWord), one fn per word transcribed from its host arm (each arm's own write order: e.g. `markers` / `marker-info` /
  `view-info` write Note, `used` / `gaps` write Info, `key-for` with no arg writes Error); the moved host fns listed in the
  table; `words` / `key-for` / `key-of` FIRST in the file (the seat's order).
- face/words.rs: `Own::Note`, `Own::Pick` (rows 28-31 here: seek -> plan.seek), `Plat::InfoLine`; rows reclassed; the
  plumbing above (Faced layout / facts / vocab / words, HelpTable::keys, NoteFacts::fit).
- Host: the 31 arms deleted (from the line-296 chain and their fns); `core_word` passes the new Faced fields; `Platform(InfoLine)`
  -> the existing standing-line performer (`info_verb`'s storage half, its text from `info::info_said`); HostFacts split.
- Tests (face::says::tests): one KAT per word transcribed from the host's own tests with their names (striawords_*,
  striakeyfor_*, striakeyof_*, striaused_*, striaunused_*, striagaps*, striamarkerlist_*, striaselectionlist_*,
  striasourcelist_*, striacliplist_*, striaplayheadinfo_*, striagaplongest_* ...), on a core-only face; `Line` write order per
  word against the host's arm (a reference table); through-the-face: `face::dispatch` with `Input::Word("used")` on a
  core-only face with NoFacts; go-red one per table.

## COMMIT E — SR1354 THE EDIT WORDS (rows 33-49)

- editor.rs: `SPELLINGS` + `spelled` (Q3) at the head of `verb`; `slipslide_word` takes `nudge` / `roll` prefixes (Q2; nudge_words /
  usage_of still refuse the one-token forms: ops.rs:2536, editor.rs:15685 unchanged); speed / rspeed cycle / title arms moved
  into `verb_unnamed`'s chain (their consts with them).
- keys.rs: the four step rows Answer::Editor; editor NOSEL: four Need rows (Q2).
- face/words.rs: rows 33-44 Editor; `Own::Marks`, `Own::EntryEdit` (performers transcribed; refusal consts moved to notes.rs).
- Host: deleted `swap_sync_button_alias`, `duration_ripple_alias` (its caller reads `editor::spelled`), the close-sync /
  close-all first lines of gaps_three / gaps_more (they then see the form), speed_word / speed_verb / next_speed / rspeed_cycle
  / add_title / TITLE_SECS (re-exported where other code reads them), mark_verb / mark_arg / source_in_out (into Own::Marks),
  title_ink_edit_word / retitle_edit_word; `face::slipslide_word` reduced to `editor::slipslide_word` (one fn, re-export).
- Tests: the host's edit KATs transcribed (striaclipspeed_*, striatitleclip_*, strianudge_*, striarollkeys_* (the
  `roll+10: <err>` pin), striaclipswapsyncbutton_* (name + refusal), striaclipdurstepripplebuttons_*, striamarks*_in_out_*,
  striadropframeface_*, striatitleinkfield_*, striatitlesizefield_*, striaretitleedit_*) through `EditorState::verb` /
  `word_road`; NOSEL coverage (forced); through-the-face `Input::Word("nudge+10")`; go-red per table.

## COMMIT P — SR1355 PICKS, SELECTS AND THE HOST-STATE WORDS (rows 50-66), HostRoad DELETED

- face/picks.rs (new, CHARTER "Stria — shared-core. The pick / select / find / goto words: what they select or seek, and their
  lines"): the Pick and Find performers (rows 50-58, 60-62); `Own::Tc` (State.tc; the host's paint reads `self.core.tc`),
  `Own::GradeSlider`, `Own::Rows` takes rows-up / rows-down through `view::row0_step(&f.layout, w)`, `Plat::Open` for
  reel-length. `cancel_live` now reads WordState.find (2), the host's `find_cancel` deleted.
- `Class::HostRoad` and `Worded::HostRoad` deleted; `not_here_note` doc: Platform only.
- Host: Face.tc -> core.tc (field path), Face.find_text -> words.find (field path): ONE reversible script (rename-hostroads.py,
  `forward` / `reverse`, code only, never after `//`), run over nle_face.rs, handlers/stria/tests/*.rs, stria-view main.rs;
  proof `reverse` reproduces each old file (cmp rc 0), kept in evidence.
- handlers/stria/tests/wordroad.rs: the HostRoad arm of its class match goes (every row still typed into the real Face::verb).
- Tests: transcribed KATs (striaclippick_*, striasourceselect_*, striatransitionpick_*, striamarkerpick_*,
  striadeselecttrack_*, striaselectatmarkers_*, striaselectview_*, striaviewselection_*, striagotomore_*, striatcset_*,
  striafindnext_*, striaclipfindmarker_*, striagradeslider_*, striarowskeys_*); words coverage counts (Editor 289, Core 65,
  Platform 52, HostRoad gone); through-the-face per group; go-red per table.

## COMMIT T — SR1356 NOSEL-TRANSITION (if the seat rides it; else owed by name)

Measured: `xfade` / `xfade-curve` / `dur-` / `dur+` are NOSEL `Transition` (editor.rs:16292, :16341): with nothing selected
`nosel` runs `verb_unnamed` unchanged: `dur*` refuse `EditError::Transition` (`transition_dur_verb` :1243 reads
`selected_transition`), `xfade` acts on the selected clip's audio cut (`toggle_audio_xfade`, :1292). Recalled (not looked up):
Premiere, Final Cut and Resolve apply / adjust a transition at the edit point nearest the playhead on the targeted tracks.
BUILT: ONE rule beside `acting_clip`, `EditorState::acting_cut(&self) -> Result<(usize, i64), EditError>`: on the target
tracks (`target`, else every unlocked track holding a cut), the cut at the playhead, else the nearest (tie: the earlier);
`nosel` lends it: `dur-` / `dur+` / `xfade-curve` select the transition on that cut (none: Transition, as today), `xfade` lends
the clip whose out point is that cut (its arm unchanged); nothing selected after; one undo step; `Acted::Cut` names it.
Kernel: vplay's gap_select dur half (bench's line) goes. Tests: tests/nosel.rs rows (at a cut, between two cuts, nearest,
tie, target track, locked, no cut).

## PER COMMIT (gates)

Cargo (each: `uptime` 1-min load < 6, `free -m` available >= 6000, one at a time, CARGO_BUILD_JOBS=2, CARGO_TARGET_DIR=
.../tgt-striafacepress, CARGO_INCREMENTAL=0, debug off, TMPDIR=.../wave36/tmp, `timeout 3000`): `cargo test -p timeline_core`,
`-p stria --no-fail-fast`, `-p stria-view`, `-p nle`, full before the first commit and after each; filtered while iterating.
no_std `cargo check -p timeline_core --no-default-features` + go-red per commit. `./arroyo gates` (deps the known red; ONEFACE
new=0, each moved fn registered with a plant red then removed, a stale baseline row deleted and named); ledger-check RED count
before / after. LEDGER rows at the end (7 cells, `rmbp (Stria)`, `fixed-unflown`). Evidence:
docs/dev/evidence/wave36-seat/striahostroads/ (design.md, word-table.md, changed-*.md, suites-*.md, gored-*.txt,
oneface-plant-*.txt, gates-*.txt, ledger-check-*.txt, kernel-calls.md with "KERNEL LINES THAT STOP COMPILING" at the sha).
Known reds not mine: striaentryusage_bare_word_refused_with_usage (fonts), av1playercolour_untagged_720p_* (load).

## KERNEL LINES THAT STOP COMPILING (predicted; re-run at each commit over `git grep` at 4d05e3395)

NONE predicted: `Faced`, `Worded`, `Class`, `Own`, `Plat`, `word_road` (changed) are not named at 4d05e3395; `face::State` gains
`tc` and is built only by `default()` (vplay :2005, :5800); `HelpTable` gains a private field, built by `HelpTable::ring`;
`NoteState`, `Route`, `Effect`, `EntryFacts`, `NoVocab`, `HOST_PERFORMERS` unchanged; `NoteFacts` gains a defaulted method
(no kernel impl); `face::slipslide_word` keeps its name (0 kernel hits either way); `keys::ROWS` rows change a field value only.

## OWED AFTER (named)
EDITOR-NOTES (Editor words whose success note only the host composes: close-gaps sync / all, duration*), NOSEL-VERBS (Q1),
KEYROWS-HOSTROADS (Q5), the bench's adoption of `word_road` + `cancel_live`, BP-handlers-14's clause (sheet at cap).
