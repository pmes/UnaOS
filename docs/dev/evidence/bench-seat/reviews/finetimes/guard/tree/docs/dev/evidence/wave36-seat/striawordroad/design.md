# STRIAWORDROAD (LEDGER SR1345, SR1346, SR1347): the face word road, the entry vocabulary, the rows and small items

Executor striawordroad, Opus. Worktree /home/user/exec/striawordroad, branch exec-rmbp-striawordroad, cut 6c5b1b124 (the united
Stria line through SR1338). Every line number below is at 6c5b1b124 unless it says `vplay@5b1e3a63f` (the kernel Player at the
bench's ref origin/exec-striaunited-kernel, read with `git show`, READ-ONLY: I change no kernel file).

## ALIGN

(a) CODEX handler: **Stria** (A/V, "Premiere, VLC", docs/CODEX.md:41). The editor face is Stria's (BP-handlers-14,
docs/dev/blueprint/handlers.md:26), ONE app with ONE face core (R104, RULINGS.md:135).

(b) BP-shape-2 (shape.md, "a capability both rings need is ONE no_std core"), BP-handlers-4 (handlers.md:16, Stria's core
list names `timeline_core`), R104. The capability: "what Stria's editor face does with a word (typed, a key's, a button's,
a press's), what the entry line completes and hints, which keys open the line and close the help, and which clips the
selection's set is". The ONE no_std core: **`unaos/libs/media/timeline_core`** (`face`, new siblings `face/words.rs` and
`face/vocab.rs`, `keys`, one fn in `editor`). The two callers:
1. host: `handlers/stria/src/nle_face.rs` (`Face::verb` :5046, `Face::key` :546, `Face::entry_input` :1075 / `EntryVocab`
   :11104, the `set_clips` caller :3218). Edited here (callers and moved text only).
2. on UnaOS: the kernel Player's EDL mode, `unaos/crates/kernel/src/video/vplay.rs` (`edit_line`, `edit_route`,
   `edit_word_road`, `edit_press`, its `face::NoVocab`). NOT edited: the hand-back gives the bench the exact calls.
Lines that stay outside the core, each face-only by platform:
- the host's `EntryVocab` facts: the export words (`VIDEO_NAMES`, `nle_export::AUDIO_NAMES`, `EXPORT_ALL`), the AAC rates
  (`aac_rate_words` over `nle_export::audio_named` / `DEFAULT_AAC_KBPS` / the presets), `export_usage` and the Seq File
  offer: they name THIS face's encoders and dialog (platform: which exporter the face links);
- the performers of the PLATFORM words (the transport's clock and audio device, the file system: save / open / relink /
  sequences / frame stills, the export engine and queue, the loudness / normalize / proxy engines, the bin Surface's sort
  sink, the meters' audio-fed hold): each face's own arm, asked for by the core as data;
- the HOST-ROAD words (63, listed in the table file): host code today, NOT built by this arc and NOT face-only by nature;
  the core classifies each and names it owed (WORDROADS: NOTES-MORE for the note / list words, WORDROADS-EDIT for the
  host-only edit arms). This arc builds no new one-face capability; it moves the one-face decisions the bench measured into
  the core and makes every remaining gap a named row instead of a silent "not a face word".

(c) BP rows kept, each checked against the planned diff:
- BP-shape-2 (shape.md:2 table row 2): every new fn and table lands in timeline_core; nothing new under handlers/ is a
  capability (host lines are call sites, platform facts, deletions). KEPT.
- BP-shape-4 (subsystem names): new names are `words`, `vocab`, `word_road`, `class_of`, `WORDS`, `set_clips`: no board. KEPT.
- BP-handlers-4 (handlers.md:16): timeline_core stays Stria's one editor core; no new crate, no new dep. KEPT.
- BP-handlers-14 (handlers.md:26): "the verbs are ONE `EditorState::verb` both faces call" stays true (the word road answers
  `Editor` and the face calls `EditorState::verb`, through nosel); "ONE key table `timeline_core::keys` ROWS"; the kernel's
  "ring bytes through `timeline_core::face::word`'s ring door and its help through `face::ring_help_rows`" unchanged (two
  rows change `Faces`, which the door reads as data). KEPT. The sheet is at its cap (119 lines) and not in my FILES: the
  clause naming `face::words` (WORDROAD) and `face::vocab` is PROPOSED to the seat for the fold, not written.
- BP-handlers-3 / BP-shape-8 (kernel CHARTER): no kernel file touched. KEPT.
blueprint line: `blueprint: shape,handlers kept=BP-shape-2,BP-shape-4,BP-handlers-3,BP-handlers-4,BP-handlers-14 changed=none`.

(d) LAWS: §3 (one arc, milestones each green and committed; commits only on my executor branch; ledgers, every finding on
one list), §4 (Opus; the executor proves its own fixture, runs no battery), §5 (verification by execution: go-red by
mutation; no pipe scoring; counts with their sha), §8 THE SECOND MEASURE (R131: this design before any edit; `MEASURE:`
in every commit body). HEAD rules 16-21.

## THE BENCH'S ITEMS, MEASURED AT 6c5b1b124

(1) NO SHARED FACE WORD ROAD — a core defect, confirmed.
- Host: an accepted line runs `Face::verb` (nle_face.rs:5046): `grade_slider_verb`, the swap alias, `undo_jump_verb`,
  `history_rows_verb` (:5893), then `verb_unnamed` (:293), whose line :297 (18,494 bytes) calls 153 face handlers before the
  `match` with `"play"` (:299) and `"help"` (:304) and the editor's `self.state.verb(v)` (:310).
- Kernel (vplay@5b1e3a63f): `edit_line` (:2180) runs `help_search`, then `edit_word_road` (:2240), which decides face state
  by hand: `help` (:2241), `roll-tool`, `target` (`edit_target_key` :5468), the fit words (`edit_fit` :3239, `edit_fit_mark`,
  `edit_refit`), `snap` (`edit_snap` :4041), `meters-reset` (`meter_reset` :5031), `zoom*` (`edit_zoom` :2338), the jump
  words (`edit_jump` :4008), `point ` (`edit_seekpt` :5440), `seqrate` (`edit_word` :5358), `history` (`edit_history`
  :3353); every other word goes to `EditorState::verb`.
- The core has ONE classifier for KEY words only: `face::route` (face.rs:214) over `Route` (:162): help shown -> Dismiss;
  `help` -> Verb; `entry_text` -> Entry; VERBS / slip-slide / `crop-` / `pip key|unkey` / `close-gaps sync` / top-tail /
  swap-sync -> Verb; `shuttle±` -> Shuttle; `stop` -> Stop; 14 listed words -> Editor; `cancel` -> Cancel. No word-level road.
- MEASURED by a read-only probe (scratch, `EditorState::verb` on a two-track fixture, each word bare, with clip (0,0)
  selected, and as `<w> 1`): the face's word population is VERBS (342) + the ROWS-only words (47) + the argument heads
  (ENTRY_ARGS / ENTRY_USAGE / `usage_of`: 5 not already present) = 394 words; 271 are answered by `EditorState::verb` bare,
  selected or as `<w> 1`, 123 are not (112 VERBS, 10 ROWS-only, and `rtrim`, which answers only as `rtrim in 1`: 272 Editor).
- The bench's examples, measured on BOTH faces: a typed `play` runs on the host (:299) and is not-a-word on UnaOS; a typed
  `stop`, `shuttle+`, `shuttle-`, `cancel`, `enter` is not-a-word on BOTH faces today (the host's `Face::verb` has no arm
  for them: they reach `EditorState::verb` -> None -> `usage_refusal`): those are KEY-only words today.
- Duplicated decisions measured, word by word: `help` (host :304 + `help_search_verb` :4334; kernel :2241 + `edit_line`),
  `roll-tool` (host `roll_tool_verb` :7287: flip `core.roll_tool`, drop `core.drag`; kernel `edit_roll_tool`: the same two
  writes), `snap` (host `snap_verb` :4787: flip `core.snap_off` + note `snap: on|off`; kernel `edit_snap`: the same flip, a
  wire line), `zoom-fit` / `zoom-sel` (host `fit_verb` :3490 + `fit_mark` :5575 + `refit_on_resize` :5579; kernel `edit_fit`
  + `edit_fit_mark` + `edit_refit`: the same `EditorState::fit(w, sel)`, the same `(sel, scale, view)` memory, the same refit
  rule, the view in `core.view` on the host and in `Edit.view` on the kernel), `history` (host `history_rows_verb`, kernel
  `edit_history`: both `face::history_word` + `face::history_note`), `target` / `zoom±0` / the jumps / `point prev|next`
  (both faces: `EditorState::verb`; the kernel's arms exist only to avoid a save or to seek, which `face::perform::verb`
  (perform.rs:120) already answers: save iff changed, seek iff the playhead moved, repaint otherwise: NOT a core defect, an
  adoption item), `meters-reset` (both: `view::MeterHold::clear` on a hold each face feeds from its audio: platform-held),
  `seqrate` (both: `seq::rerate` over the reel's file count, a file-system fact: platform).

(2) ENTRY_ARGS / entry_usage live in the host — a core defect, confirmed. `ENTRY_ARGS` (nle_face.rs:12487, 15 rows over
`ArgKind` Reel / Policy / Ease / Word(WordList) / Track), `WordList` (:12883: Tc, Export, Kind, Mark, Edge), `arg_values`
(:12490), `arg_kind` (:21040), `arg_matches` (:21061), `aac_rate_hint` (:21071), `AAC_RATE_RULE`, `ENTRY_USAGE` (:13690:
goto, export, tc, in, out), `entry_usage` (:13699), `IN_USAGE` / `OUT_USAGE` (:14045), `TC_OFF`. Every list but Export reads
the core already (`Timeline.sources`, `SizePolicy::ALL`, `Ease::ALL`, `TcUnit::ALL`, `edl::kind_codes`,
`editor::MARK_WORDS` / `EDGE_WORDS`, `face::notes::track_labels`, `notes::goto_usage` / `tc_usage`); Export and the AAC rates
read the host's encoder tables. The core's `EntryFacts` (entry.rs:89) asks the face for the whole vocabulary (`args`,
`usage`, `arg_hint`, `offer`), so the kernel, passing `NoVocab`, gets no argument completion and no usage but the editor's.

(3) THE OPENER ROW — a core row, confirmed. keys.rs:275 `Ctrl+Return` -> `enter` is `Faces::Host`; `ring_byte(Return, CTRL)`
= 0x8E (keys.rs:537, :552); `HOST_PERFORMERS` (:867) names `("enter", Performer::EntryLine)` whose reason (:858) says the
UnaOS face lacks "the entry line's paint and the goto word": the line and its paint exist on the kernel since the bench's
SR10259 part 2 (`Edit.entry`, `entry_over`). Stale. `Ctrl+g` (`enter goto`, :273, byte 0x07) still needs the goto word,
which stays host-road (below): that row stays Host and its reason is reworded to the goto word alone.

(4) THE ESCAPE ROW — a core row, confirmed. keys.rs:141 `Escape` -> `cancel` is `Faces::Host`, `("cancel",
Performer::Cancel)`; ring 0x1B (NAMED :447). With it `Both`, ring 0x1B -> `cancel` -> `route(_, shown=true)` = `Dismiss`
(closes the help), else `Route::Cancel`. The core's `help_input` leaves Escape to the key road (help.rs), the open entry line
takes it first (`entry_input`): unchanged.

(5) `perform.rs:9` — NOT a defect. The line (perform.rs:9-10) says the host reads `repaint` and `sound` of a `Plan` and not
`save` / `seek`: measured, the host calls `perform::clicked` / `pressed` / `released` / `moved` / `commit` (nle_face.rs:348,
:467, :494, :499, :521) and reads only `repaint` / `sound`; its document is saved by its dirty flag (`clean` vs the
timeline) and its picture is painted at the playhead every paint, so `save` / `seek` have nothing to drive there. One Plan,
two performers of different platforms: the doc line is accurate. No change.

(6) PRESS TIMING (the bench's NLE-KERNEL-BADGE-TIMING) — a core gap that commit A closes; the rest is a kernel call. The host
runs `Pressed::Verb(w)` at the press (`self.verb(w)`, nle_face.rs:462); the kernel posts the word and runs it on the pass at
the RELEASE (vplay@5b1e3a63f `PRESS_WORD`, `edit_drag_end`) because a word may save and router depth may not save. The core
does not say which words never save. After A it does: every `Class::Core` word is performed on the face's states and never
saves (`Plan.save` false by construction, asserted), so the kernel may run `face::word_road` for such a `w` at router depth
under the EDIT try-lock it already holds. Deliverable: the call (hand-back table), no further core code.

(7) NO WORD-ROAD DISPATCHER BOTH FACES CALL — ONE item with (1): the same missing road seen from the kernel. Built once, in A.

(8) NO CORE FN FOR THE SELECTION SET'S CLIPS — a core gap, confirmed. Host `set_clips` (nle_face.rs:3235, one line:
`state.set` -> each `(t, i)`'s clip) with one caller (:3218, `audio_line` for the clip audio words). The kernel composes none:
its `edit_audio_note` reads only `st.selection` (vplay@5b1e3a63f). `EditorState` has `set` and `timeline` and no reader of the
pair. Built in C.

NOSEL-HELP (owed by SR1338): of NOSEL's 43 kind-3 / track rows (editor.rs:16241), six HELP phrases (keys.rs:675-828) still say
the selection: `opacity-` "selection 10 % more transparent", `opacity+` "selection 10 % more opaque", `clip-off` "switch the
selection off / on", `track-lock` "lock / unlock the selected clip's track", `label` "step the selection's colour label",
`fade-both` "clear both fades of the selection". The other 37 say "the clip" and are true either way: unchanged. Pinned by
handlers/stria/tests/nle.rs:20172 (track-lock) and :21107 (fade-both).

## WHAT I EXTEND, WHAT I WILL NOT DUPLICATE

- `face::route` stays THE key road and becomes a projection of the ONE table: its body reads `class_of` (no second list).
  The 14-word Editor list in `route` goes (it is `Class::Editor` and not a face-road word). The face-road predicate (VERBS,
  slip-slide, `crop-`, `pip key|unkey`, `close-gaps sync`, top-tail, swap-sync) stays: it is the host face's choice to send a
  key's editor word through its note-wrapping word road (`Route::Verb`) rather than plainly (`Route::Editor`), a host note
  concern, not a class.
- `nosel_kind`'s lookup shape (exact word, then its first token, then the row whose word less a trailing `-` / `+` is the
  head) is SHARED, not copied: one private `fn lookup<T: Copy>(table: &[(&str, T)], word) -> Option<(&'static str, T)>` in
  editor.rs beside NOSEL, `nosel_kind` and `class_of` both call it (`pub(crate)`).
- `EntryFacts` (entry.rs:89) is THE trait; it is narrowed to the platform facts, never doubled.
- `perform::Plan` is the plan a core-performed word returns (no new plan type); `notes::Said`, `NoteState` are the note
  storage (the core writes the face's `NoteState` the way each host arm writes it today, per word).
- Not touched: `Effect` and `Route` variants (the kernel matches both exhaustively, vplay@5b1e3a63f `edit_effect`,
  `edit_route`: a new variant would break the kernel build the moment this lands; the word road returns its own enum, and
  `Route` / `Effect` keep their meaning for the key and pointer roads). `EditorState::verb`, NOSEL, the re-targeting: as is.

## COMMIT A — SR1345 THE FACE WORD ROAD (`timeline_core::face::words`)

CHARTER line: "Stria — shared-core. What answers an accepted word, for both faces: ONE table `WORDS`, ONE lookup `class_of`,
ONE road `word_road`."

New file `unaos/libs/media/timeline_core/src/face/words.rs` (~550 lines with tests; face.rs gains `pub mod words;` and one
`pub use`, and its `route` body shrinks: face.rs stays under 1,500):

```rust
pub enum Class {
    Editor,            // EditorState::verb answers it (through nosel); the face runs it on its editor road
    Core(Own),         // a face word the core performs here, on the face's core states
    Platform(Plat),    // a face word whose performer is the platform's: the face performs it, or says it has no such piece
    HostRoad,          // a face word whose road is still the host face's own (WORDROADS); no core performer yet
}
pub enum Own { Help, RollTool, Snap, Fit, Entry, History, Headers, RippleAll, Rows }
pub enum Plat { Play, Shuttle(&'static str), Stop, Loop, Cancel, Meters, SeqRate, Sequence, Document, Open, Export,
                Measure, Proxy, Still, Bin }
pub const WORDS: &[(&str, Class)] = &[ /* 394 rows: one per word of VERBS, of ROWS, and of the argument heads */ ];
pub fn class_of(word: &str) -> Option<(&'static str, Class)>      // the shared lookup over WORDS
pub struct Faced<'a> { pub ed: &'a mut EditorState, pub st: &'a mut State, pub help: &'a mut HelpState,
                       pub table: &'a HelpTable, pub entry: &'a mut EntryState, pub notes: &'a mut NoteState, pub width: u32 }
pub enum Worded { Editor, Done(Plan), Platform(Plat), HostRoad, NotAWord }
pub fn word_road(w: &str, f: Faced) -> Worded
pub fn refit(st: &mut State, ed: &mut EditorState, w: u32) -> Option<Result<i64, EditError>>   // the fit memory's rule
pub fn not_here_note(w: &str) -> String                       // "<w>: not on this face yet"
```

The classes (the full row list goes in the evidence file word-table.md; read row by row, not generated unread):
- Editor: the 272 words `EditorState::verb` answers (bare, selected, `<w> 1` or `<w> in 1`).
- Core(Own), 13 words, each the host arm moved whole (the kernel's copy then deleted by the bench):
  `help` (bare: `HelpState::toggle`; `help <q>`: `help_search` -> Toggle / Refused -> `notes.error` / Shown; the host's
  `help_search_verb` and `"help"` arm), `roll-tool` (flip `roll_tool`, drop `drag`), `snap` (flip `snap_off`, `notes.set("snap:
  on|off")`), `zoom-fit` / `zoom-sel` (`EditorState::fit(width, sel)` -> `st.view` and the fit memory, now a `State` field
  `fit: Option<(bool, (u32, u32), Option<(i64, i64)>)>`; refused -> `notes.error = "<w>: <e>"`; `refit` is the
  `refit_on_resize` / `edit_refit` rule), `enter` / `enter goto` (`EntryState::open`), `history` / `history <n>`
  (`history_word` -> `notes.error = None; notes.set(history_note)` as the host's `track_gain_note`, or `notes.error =
  refusal`), `headers` (flip `headers`), `ripple-all` (flip `ripple_all`), `rows+` / `rows-` / `rows0` (`view::row_step`).
  Each answers `Done(Plan { repaint: true, save: false, seek: None, sound: None })`; never saves (asserted for every Own).
- Platform(Plat), 46 words: Play `play`; Shuttle `shuttle-` / `shuttle+`; Stop `stop`; Loop `loop`, `loop-marks`,
  `play-around`, `play-marks`, `through-marks`; Cancel `cancel`; Meters `meters-reset`; SeqRate `seqrate`; Sequence `seq`,
  `seq-holes`, `seq-retry`, `seq-relink`, `seq-edit`; Document `save`, `recover`, `changed`, `undo-saved`, `redo-saved`,
  `goto-saved`; Open `open-recent`, `relink-edit`; Export `export`, `export-skip`, `export-clear`, `export-list`, `export-up`,
  `export-down`, `export-drop`, `export-again`, `export-presets`, `preset`, `export marker`, `export markers`; Measure
  `loudness`, `normalize`; Proxy `proxy`, `proxy-off`, `proxy-all`; Still `frame`; Bin `bin-sort`, `bin-filter`.
- HostRoad, 63 words (owed WORDROADS, by group): the note / list / info words (NOTES-MORE: `info`, `stats`, `selection`,
  `*-info`, `*-list`, `markers`, `transitions`, `used`, `unused`, `used-prev|next`, `gaps`, `gap-longest|shortest`,
  `clipboard-info`, `key-for`, `key-of`, `words`, `close-all`, `close-sync`), the pick / select words whose arm is host
  (`clip-pick`, `source-select`, `transition-pick`, `marker-pick`, `deselect-track`, `select-at-markers`, `select-view`,
  `view-selection`), the host-only edit arms (WORDROADS-EDIT: `in`, `out`, `goto`, `speed`, `title`, `nudge-10`,
  `nudge+10`, `roll-10`, `roll+10`, `swap-prev-sync`, `swap-next-sync`, `duration-ripple`, `duration+ripple`,
  `title-ink-edit`, `title-size-edit`, `retitle-edit`), the host-state words (`tc` readout, `find-prev|next`, `grade-slider`,
  `rows-up|down`).

`face::route` (face.rs:214), rewritten over the table, same outputs: shown -> Dismiss; `class_of(act)?`: Core(Entry) ->
`Entry(entry_text(act)?)`; Platform(Shuttle) -> Shuttle; Platform(Stop) -> Stop; Platform(Cancel) -> Cancel; Editor and not a
face-road word -> Editor; every other class -> Verb.

Host (nle_face.rs), callers only:
- `Face::verb`: the `history_rows_verb` call (:5049) becomes ONE `face::word_road(v, Faced { .. })` call: `Done(plan)` ->
  `return plan.repaint` (the host repaints every answered word; true); `Platform(Plat::Shuttle|Stop|Cancel)` -> the key road's
  arms, moved into one `fn transport(&mut self, p)` both `key` and `verb` call (so a typed `stop` / `shuttle±` / `cancel` is
  performed as the key's); `Editor | HostRoad | NotAWord | Platform(_)` -> the existing chain, unchanged.
- Deleted from the host (now the core's): `roll_tool_verb`, `snap_verb`, `fit_verb`, `fit_mark`, the `zoom_fit` field (into
  `State.fit`), `headers_verb`, `ripple_all_verb`, the step half of `rows_word` (`rows_scroll_word` stays), `history_rows_verb`,
  the `"help"` arm and `help_search_verb`. `refit_on_resize` -> `face::words::refit`. `key`'s Shuttle / Stop / Cancel arms ->
  `transport`.
Tests (timeline_core, `face::words::tests`):
- `words_table_covers_the_population`: every VERBS word, every ROWS verb and every argument head has EXACTLY one row; no row
  twice; every row's word is in the population (the NOSEL coverage shape).
- `words_editor_rows_are_the_dispatch`: an Editor row is answered by `EditorState::verb` in one of the four forms; a
  non-Editor row in none (so no word has two meanings).
- `words_route_is_the_table`: `route` == a transcription of today's `route` (`route_reference`, kept in the test) for every
  row, both help states.
- `words_core_words_never_save` (every Own: Done, `save` false, `seek` None) and one KAT per Own (help toggle / search /
  refused, roll-tool drops the drag, snap note text, fit success / refusal text / memory / refit at a new width, entry open,
  history note / refusal, headers, ripple-all, rows).
- `words_through_dispatch`: a face over `face::dispatch` with `Input::Word` (Band answers through `word_road`): one word of
  each class (`split` Editor, `snap` Core, `play` Platform, `clip-info` HostRoad, `qz` NotAWord).
- go-red per table: a row deleted from WORDS reds the coverage test; a Platform row re-classed Editor reds the dispatch test;
  `route`'s Editor arm dropped reds the route test (temporary mutations, restored by `cmp`, in gored.txt).
Host oracle: the stria suite. Expectations that change (a word wrongly not-a-word): a typed `stop`, `shuttle+`, `shuttle-`,
`cancel`, `enter`, `enter goto` now act (each listed before / after with its test if one pins the old refusal).
ONEFACE rows (after A): `stria | distinct | word_road class_of WORDS not_here_note` and `stria | word | refit`
(census at my tip; a plant in handlers/stria reds `new=1`, removed -> `new=0`).

## COMMIT B — SR1346 THE ENTRY VOCABULARY (`timeline_core::face::vocab`)

New file `face/vocab.rs` (~300 lines with tests), CHARTER "Stria — shared-core. The entry line's argument vocabulary and
usage text; the face's platform lists enter through EntryFacts". Moved whole from the host: `ArgKind`, `WordList` (Tc, Kind,
Mark, Edge; Export = the face's list through the trait), `ENTRY_ARGS` (15 rows), `arg_kind`, `arg_values`, `arg_matches`,
`AAC_RATE_RULE`, `aac_rate_hint` (the rule's text core, the rates and the default kbps the face's), `ENTRY_USAGE` (goto, tc, in,
out in the core; export through the trait), `entry_usage`, `IN_USAGE`, `OUT_USAGE`, `TC_OFF`.
`EntryFacts` (entry.rs:89) becomes the platform facts only, every method defaulted (a face with no exporter):
`export_words(&self, tl) -> Vec<String>`, `aac_rates(&self, tl) -> Vec<String>`, `default_aac_kbps(&self) -> Option<u32>`,
`export_usage(&self) -> Option<String>`, `offer(&self, line) -> Option<String>`. entry.rs's `complete` / `arg_complete` /
`entry_hint` call `vocab::arg_matches` / `vocab::entry_usage` / `vocab::aac_rate_hint`. `NoVocab` stays (still compiles in
the kernel unchanged) and now completes every core argument.
Host: `EntryVocab` implements the five facts from its tables; the moved items are deleted and the host reads the core
(`pub use` for the three pub consts its other code reads: `IN_USAGE`, `OUT_USAGE`, `TC_OFF`); `usage_tail` / `refusal_usage`
call `vocab::entry_usage(&EntryVocab, w)`. Host entry tests stay the oracle: their EXPECTED values are unchanged byte for
byte; a test that called a moved private fn calls the core fn with the host's facts (each such call site listed).
Kernel: keeps `NoVocab` (it has no export word and no Seq dialog: its platform facts are none); after B its line completes
reels, policies, eases, tc units, kind codes, mark / edge words and tracks, and hints goto / tc / in / out and the editor's
usage lines. That is the deliverable; no kernel facts type is needed.
Tests: the host's entry KATs transcribed with their names into `face::vocab::tests` (`striaentryargs_*`,
`striaentrywords_rows_read_the_parsers_lists` minus its export lines, `striaentryhint_*`, `striaentryusage_*`,
`striaentryargaacrate_*` over a test facts holding a fixed export list) and a `vocab_novocab_core_vocabulary` KAT; go-red: a
row dropped from ENTRY_ARGS reds the transcribed KAT.
ONEFACE rows: `stria | distinct | ENTRY_ARGS ENTRY_USAGE arg_matches aac_rate_hint arg_values` and `stria | word |
entry_usage arg_kind` (plant / red / remove as A). `entry_usage` is named in the SR1322 registry comment as a host adapter
that stays: it moves now, so the comment's list loses it (one comment edit).

## COMMIT C — SR1347 THE ROWS AND SMALL ITEMS

- keys.rs:141 Escape and :275 Ctrl+Return: `Faces::Host` -> `Faces::Both`. `HOST_PERFORMERS` loses `cancel` and `enter`
  (8 -> 6); `Performer::Cancel` goes when no row names it; `Performer::EntryLine`'s reason -> "need the goto word, not on this
  face yet (WORDROADS)" (Ctrl+g stays Host). The test tables that pin these rows (`keysdefault_tests`, the row table at
  keys.rs:1373, the Faces / performer equivalence at :1288, the help reason rows) are updated and each change listed; the
  unreached pin (:1080) counts bytes, not faces: unchanged (asserted).
- `EditorState::set_clips(&self) -> Vec<Clip>` in editor.rs beside `set` (it reads only the editor's own `set` and
  `timeline`: the fn sits with its data). Host `set_clips` deleted, its caller reads `self.state.set_clips()`. New test file
  `tests/setclips.rs`: the fn against a transcription of the host's one line on a table: a single clip, a set of two on one
  track, a linked pair, a set across tracks, a set holding a locked track's clip (listed, as the host lists it).
- NOSEL-HELP, ONE wording for kind 3 and track: "the selection, or the clip under the playhead". The six phrases:
  `opacity-` "the selection, or the clip under the playhead, 10 % more transparent"; `opacity+` "... 10 % more opaque";
  `clip-off` "switch the selection, or the clip under the playhead, off / on"; `track-lock` "lock / unlock the track of the
  selection, or of the clip under the playhead"; `label` "step the colour label of the selection, or of the clip under the
  playhead"; `fade-both` "clear both fades of the selection, or of the clip under the playhead". Written by hand. Pins
  updated: stria tests/nle.rs:20172 and :21107, and any paint golden the runs name (each listed before / after).
- Items (5) and (6): no code (above); (6)'s call goes in the hand-back.
Tests: ring side `face::dispatch` with `Input::Key(KeyIn::Ring(0x8E))` -> `Route::Entry("")` / the line opens; `Ring(0x1B)`
with the help shown -> `Dismiss`, without -> `Cancel`; host side `KeyIn::Host { "Ctrl+Return" }` / `"Escape"` the same;
`set_clips` table; help phrase pins; go-red: a row put back to Host reds the ring test.
ONEFACE row: `stria | word | set_clips` (plant / red / remove).

## PER COMMIT

Cargo (each run: `uptime` 1-min load < 6 and `free -m` available >= 6000, one at a time, CARGO_BUILD_JOBS=2,
CARGO_TARGET_DIR=.../tgt-striafacepress, CARGO_INCREMENTAL=0, debug off, TMPDIR=.../wave36/tmp, `timeout 3000`):
`cargo test -p timeline_core`, `cargo test -p stria --no-fail-fast`, `cargo test -p stria-view`, `cargo test -p nle`, full
before the first commit and after each; filtered while iterating. no_std: `cargo check -p timeline_core --no-default-features`
per commit with a go-red (a planted `std::` path in a temporary edit, restored). `./arroyo gates` before each commit (`deps`
the known red at 6c5b1b124: 90 crates, 34 failing; ONEFACE new=0, stale=0); `ledger-check.sh` RED count before / after
(2960 at 6c5b1b124). LEDGER rows SR1345 / SR1346 / SR1347 at the table's end (7 cells, `rmbp (Stria)`, `fixed-unflown`).
Evidence: docs/dev/evidence/wave36-seat/striawordroad/ (design.md, word-table.md, changed-expectations.md, suites.md,
gored.txt, oneface-plant.txt, gates.txt, ledger-check.txt, kernel-calls.md). Known red not mine:
`striaentryusage_bare_word_refused_with_usage` (container fonts).

## THE KERNEL, PER ITEM (for the bench; vplay@5b1e3a63f)

| item | kernel today | the core call | what a person on UnaOS notices |
|---|---|---|---|
| (1)/(7) a typed line | `edit_line` help_search + `edit_word_road` | `face::word_road(line, Faced{..})`: Editor -> the editor road (`st.verb` + `perform::verb`); Done -> repaint, the NoteState's note / error to the band; Platform(Play/Shuttle/Stop) -> `shuttle_key`; Meters -> `meter_reset`; SeqRate -> `edit_word`'s arm; Cancel -> drop the drag; other Platform -> `not_here_note`; HostRoad -> `not_here_note`; NotAWord -> `not_a_word_note` | typed `stop`, `shuttle±`, `play`, `cancel`, `enter` act; `snap` shows `snap: on/off`; a host-only word says "not on this face yet" instead of "not a face word" |
| (1) a key's `Route::Verb` | `edit_word_road`'s head arms | the same `word_road` call | none (same behaviour, one road) |
| (1) arms deleted | `verb == "help"`, `"roll-tool"`/`edit_roll_tool`, `"target"`/`edit_target_key`, `edit_fit`/`edit_fit_mark`/`edit_refit` (+ `Edit.view`, `Edit.fit` -> `e.face.view`, `e.face.fit`), `"snap"`/`edit_snap`, `zoom*`/`edit_zoom`, `seek_word`/`edit_jump`, `point `/`edit_seekpt`, `edit_history` | Core words through `word_road`; target / zoom / jump / point through the editor road and `perform::verb` (their notes: `editor::edit_note`, `jump_refusal`, kept on that road) | none beyond the row above |
| (2) entry vocabulary | `face::NoVocab` | unchanged call; the core now holds the vocabulary | Tab completes reels, policies, eases, tc units, transition codes, mark / edge words, tracks; the hint shows goto / tc / in / out usage |
| (3) opener | no ring row | none: 0x8E -> `ring_word` "enter" -> `Route::Entry` -> `edit_entry_open` (exists) | Ctrl+Return opens the entry line (player.rs `edit_post` posts 0x8E: `edit_verb` now answers it) |
| (4) Escape | no ring row | none for the help: 0x1B -> "cancel" -> `Dismiss` -> `help_hidden`; `Route::Cancel` arm: `return None` -> drop the live drag (`e.face.drag.take()`) | Escape closes the help (if player.rs `key_route` does not take 0x1B first: the bench's measure) |
| (5) perform.rs:9 | n/a | none | none |
| (6) press timing | `PRESS_WORD` posted, run at the release | at router depth: `if let Some((_, Class::Core(_))) = face::class_of(w) { face::word_road(w, ..) }` under the held EDIT try-lock, else post as today | the snap badge turns snap on at the press, as on the host |
| (8) the set's clips | `edit_audio_note` reads `st.selection` only | `notes::audio_line(verb, &c, &st.set_clips())` if the band names the gain line | the gain / fade line can name the whole set |
| NOSEL-HELP | `HelpTable::ring` | none | the help says "the selection, or the clip under the playhead" for the six words |

## OWED AFTER THIS ARC (named, not built)
WORDROADS-EDIT (the 16 host-only edit arms above, and bare `rspeed` / `rspeed_cycle`, `speed_verb`, `add_title`, `slip_word`
which live in the host over EditorState), NOTES-MORE (the note / list words), the pick / select arms, `tc` / find /
grade-slider / rows-scroll host state, the ripple-all row (its word is core-performed after A; whether the kernel's drag
honours `State.ripple_all` is the bench's measure), BP-handlers-14's WORDROAD / VOCAB clause (sheet at cap, seat's fold),
NOSEL-TRANSITION, 4d SHUTTLE, 4e METERS, USERKEYMAP.
