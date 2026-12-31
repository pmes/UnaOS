# STRIAFACEHELP (LEDGER SR1316 cut i, SR1317 cut ii, SR1318 cut iii) — FACECORE 4c-i HELP, 4c-ii ENTRY, 4c-iii HISTORY: the help overlay's state and roads, the entry line, and the history note's life into timeline_core::face

Worktree /home/user/exec/striafacehelp, branch exec-rmbp-striafacehelp, cut 0274a9afb (clean). Every file:line below is at
0274a9afb. THREE commits, one per cut, in order, each green (suites, goldens, no_std, gates, ledger-check) before the next.

## ALIGN

(a) CODEX handler: **Stria** (docs/CODEX.md §2 row Stria, A/V, "Premiere, VLC"); the NLE is Stria's (BP-handlers-14). Seam:
    `shared-core`. What this arc builds: the bodies of the `Road::Rest` row's help and entry roads and the `HistoryPick` row's
    note clear, transcribed from the host face into the face core: (i) the keys help overlay's state (shown, the query) and
    its roads (the pointer while shown, typing / BackSpace / Enter / chord, the `help <q>` search and its no-match rule, the
    toggle, the dismiss, which rows show); (ii) the entry line (open with seed text, caret, edit keys, recall, Tab completion,
    the hint, accept as ONE word for the face's word road, cancel); (iii) the history note (its text, `history [<n>]`, the
    stack note, and its clear-and-re-offer on a word, a key or select-all).
(b) BP-shape-2 / BP-handlers-4 / R104: ONE `no_std` core, **`timeline_core`** (`unaos/libs/media/timeline_core`, `#![no_std]`
    + alloc), module **`timeline_core::face`**. face.rs is 1,423 lines (cap 1,500), so the new roads go in NEW siblings:
    `face/help.rs` (cut i), `face/entry.rs` (cut ii); cut iii extends `face/preview.rs` (749 lines) beside its `history`
    pick. Callers: (1) the host face `handlers/stria/src/nle_face.rs` (`Face::offer`'s Rest / HistoryPick rows, `Face::key`'s
    Dismiss / Entry arms, `verb`'s `help` / `history` words call the core fns; the old host fns become adapters + paint);
    (2) the on-UnaOS face: the kernel Player's EDL band (vplay.rs, READ-ONLY here; it holds `HELP_SHOWN` and has no entry
    line and no history note; the bench adopts each cut with the fns named in the kernel tables below), later STRIA.ELF. The
    kernel already links timeline_core: no Cargo.toml / Cargo.lock line moves. Lines that land OUTSIDE the core, each
    face-only:
    (i) the host input source: `Face::event` (bandy `SMessage` -> `face::Event`): cut iii adds the word message
        (`SMessage::Input { target: SURFACE }`) as `Input::Word` and `BrowserSelectAll` as `Input::SelectAll`;
    (ii) PAINT: `paint_help` (the columns over `HelpState::rows`, the query line `HelpState::query_line`), the message row's
        entry line (`EntryState::line`) and `paint_entry_hint` (over the core's `entry_hint`) stay host (text_host fonts);
    (iii) host-only facts handed in: the help's `HelpTable` (already one cached core value, SR1312, built from the host's key
        table / keys file); the entry's candidate VOCABULARY through ONE trait `face::EntryFacts` (`ENTRY_ARGS` /
        `arg_matches`: the export formats and AAC rates of `nle_export`, the tc units of the host's `TcUnit`; the usage table
        `ENTRY_USAGE` / `entry_usage` (goto / export / tc / in / out: host word roads); the AAC rate hint; the Seq File
        offer's run note: the host's file scan) — the completion and hint MACHINES move, the host word lists stay with their
        word roads (WORDROADS); the history note's storage is the face's ONE `note` (4c-v NOTES moves the note);
    (iv) performing the outcome: the word road `Face::verb` (an accepted entry line, `help` blank search, `undo <k>`),
        `last_error` / the note (text the core returns), `drop_track_grab` (the Escape's header drop, SR10040), the re-offer
        `self.on(msg)`.
    No behaviour is in one face only: every decision moved is the core's; where the kernel differs today the host's is the
    one behaviour (doc line on the owning core fn naming the pinning host test) and the kernel tables say what the bench adds.
    GATE-ONEFACE: no key / help / note TABLE is declared outside the core; the help rows stay `HelpTable`; no registry or
    baseline edit expected (a stale row, if reported, is deleted and said).
(c) Rows kept, each checked against the diff (each commit):
    - BP-shape-2 (shape.md:14): HelpState / EntryState and their roads land in timeline_core (face/help.rs, face/entry.rs,
      face/preview.rs), a core the kernel links by path. KEPT.
    - BP-handlers-4 (handlers.md:16, Stria `timeline_core` "the editor's one core, the one NLE6's kernel face links"): no
      second core, no host copy of a moved road; the host keeps adapters, paint and its vocabulary behind `EntryFacts`. KEPT.
    - BP-handlers-6 (handlers.md:18, the editor reads a file through demux_core only): no read / demux code moves; the stack
      note's step stays `schedule::stack_step` over the host's `Sources` index, handed in. KEPT.
    - BP-handlers-14 (handlers.md:26: ONE `EditorState::verb`, `timeline_core::keys` ROWS, `face::ring_help_rows` for the
      kernel's help): the accepted line still goes through the face's ONE word road; `keys.rs` rows unchanged (Faces stay
      Host for `enter` / `enter goto`, reason text only, cut ii); `ring_help_rows` / `HelpTable::ring` unchanged; the history
      line stays `EditorState::history_line` / `redo_history`. Statement holds; no sheet edit (handlers.md stays 119 lines).
(d) LAWS: §3 (one arc, the blueprint front gate, executor branch, never stash / rewrite / push), §4 (Opus), §5 (verification
    by execution: suites before and after, identical name sets, go-red by mutation per table and for no_std; a pipe launders
    a verdict: logs + rc), §8 R131 (this design before any edit). R104 (the core inserted, the host face kept), R106 / rule
    19 (`./arroyo gates` before each commit), R108 (the face stays a surface, an input stream and a resize: no widget API).

## M1 at 0274a9afb (closure-cut0274.txt in my scratch: spans by brace count)

| cut | units / lines (host) | moves to the core | stays host |
|---|---|---|---|
| i HELP | 14 / 162 (brief: 14 / 120 at 8f337e86a; +paint_help 55) | `help_input` :2638 (20), `help_type_input` :6787 (29), `help_action` :6780, `help_search_verb` :4400 (17), `help_filter` (in :4392), `help_field`'s word :7962, `help_query_text` :7970, the `help` toggle (verb :305) | `paint_help` :2660 (55), `help_query_line` / `paint_help_query` (paint), `help_cancel_grab` :20159 (the cancel road's header drop under help: WORDROADS), `help_matching` (pub, one-line call) |
| ii ENTRY | 25 / 273 (brief: 20 / 261) | `entry_open` :11335, `entry_input` :11342 (24), `EntryEd` :11954, `byte_at`, `caret_line` :11975, `verb_matches`, `entry_edit` :11993 (39), `entry_caret_key` (16), `entry_insert` (18), `entry_delete` (12), `entry_recall` (24), `entry_complete` (19), `entry_caret`, `word_at` :12933, `entry_arg_complete` :12945 (28), `hint_list` :14184, `entry_hint` :14195 (17), `ENTRY_HIST`, `ENTRY_HINT_SHOWN` | `paint_entry_hint` :14214 (paint), `entry_usage` :14179 + `ENTRY_USAGE`, `arg_matches` :22450 / `ENTRY_ARGS` / `arg_values` / `WordList` / `aac_rate_hint`, `seq_offer_keep` / `seq_offer_hint` :20864 (behind `EntryFacts`) |
| iii HISTORY | 8 / 80 (brief: 6 / 78) | `history_rows_verb` :5982, `history_note` :20287 + `with_redo` :8753 + `REDO_SEP` :8748, `stack_note` :10840 (its rule), `history_pick`'s clear arms :7716 | `history_road` / `history_picked` (adapters: the facts and the performer), the note storage |

Fields (non-test / test reads at the cut): `help` 17 / 0, `help_query` 11 / 0, `entry` 20 / 13, `entry_ed` 26 / 4; tests/nle.rs
reads only the pub accessors (`help_shown()`, `help_query()`, `entry()`, `entry_caret()`, `entry_hint()`, `stack_note()`),
all KEPT. Test field-path edits: cut i 0, cut ii the 17 inline lines (`f.entry = Some(..)` -> `f.entry.text = Some(..)`,
`f.entry_ed = EntryEd::default()` -> the core state's fields), counted in the commit; cut iii 0.

`face::State` derives `Copy`: a String cannot join it, so each new state is a value BESIDE it, the face holding both (the
`HelpTable` shape of SR1312).

## CUT i — 4c-i HELP (commit 1, LEDGER SR1316)

Mechanism extended (by name): `face::{Event, Input, KeyIn, State, route, Route::Dismiss, HelpTable}`, `keys::{HELP,
appkit_private}`. NOT duplicated: the rows are `HelpTable::rows()` (no second builder); the dismiss of a key stays `route`'s
`help_shown` arm; no paint moves; no lock, no static (data by `&mut`).

1. `face/help.rs` (NEW; doc: `CHARTER: Stria — shared-core`, the help overlay's state and roads):
   - `#[derive(Debug, Clone, Default, PartialEq, Eq)] pub struct HelpState { pub shown: bool, pub query: Option<String> }`
     (the host's `help` / `help_query`, NLE5DKEYSHELP SR744 / STRIAHELPSEARCH SR874).
   - `impl HelpState`: `toggle(&mut self)` (the word `help`: shown flips, query cleared — verb :305), `hide(&mut self)`
     (`Route::Dismiss`'s performer), `rows<'a>(&self, t: &'a HelpTable) -> Vec<(String, &'static str)>` (`help_rows_shown`
     :4422: the table's rows, filtered by the query when one is set; with no query exactly `t.rows()`), `query_line(&self) ->
     Option<String>` (`find: <q>_`, :7970).
   - `pub fn help_filter(rows, q) -> Vec<..>` (:4392's filter, ASCII case-insensitive on keys, phrase and the phrase's action
     word) + private `help_action` (:6780, over `keys::HELP`).
   - `pub fn no_match_note(q: &str) -> String` (`help: no key matches "<q>"`, the one text of :4410 and :6807).
   - `pub fn help_field_word(q: &str) -> String` (:7962: blank -> `help`, else `help <q>`; the host's ConsoleInput arm calls
     the word road with it).
   - `pub enum Searched { Toggle, Refused(String), Shown }` and `pub fn help_search(hs, t, v) -> Option<Searched>` (:4400:
     `None` unless `v` is `help <words>`; a blank query -> `Toggle` (the host runs the word `help`); no row matches -> the
     note, the state untouched; else shown with the query).
   - `pub enum HelpAct { Taken(bool), Refused(String) }` and `pub fn help_input(ev: &Event, st: &mut State, hs: &mut
     HelpState, t: &HelpTable) -> Option<HelpAct>`: `help_input` :2638 and `help_type_input` :6787 transcribed into ONE fn,
     `None` while hidden: Press -> `st.buttons = true`, `Taken(false)`; Release -> hide, `Taken(true)`; Click while
     `!st.buttons` -> hide, `Taken(true)`; Key Host `BackSpace` (not text) -> pop (empty -> None), `Taken(true)`, or
     `Taken(false)` with no query; Key Host `Return` / `KP_Enter` or a chord (Ctrl / Alt / Meta / Super with a non-modifier
     last part, the :6800 predicate verbatim) -> hide, `Taken(true)`; Key Host text, one char, not `?`, not control, not
     AppKit private -> narrow, or `Refused(no_match_note(q))` leaving the query; anything else `None` (Escape and `?` reach
     the key road's Dismiss). The two host fns' message sets are disjoint (pointer vs key) and `clipboard_key`, which sat
     between them in Rest, takes neither (BrowserCopy / BrowserPaste only), so one call at `help_input`'s place is the same
     order (the table test holds it).
   - THE ONE BEHAVIOUR doc line on `help_input`: the kernel band dismisses on any key and has no query and no pointer arm
     today; the host's is the one behaviour, pinned by `striahelpsearchlive_typing_narrows_backspace_widens`,
     `striahelpsearchlive_no_match_keeps_the_filter`, `striahelpsearchlive_escape_and_question_close` and the SR744 pointer
     pins (`nle5dkeyshelp_*`).
   - `#[cfg(test)] mod facehelp_tests` (TESTS).
2. `face.rs`: module doc bullet 4c-i; `pub mod help;` + `pub use help::{help_field_word, help_filter, help_input,
   help_search, no_match_note, HelpAct, HelpState, Searched};` (3 lines; face.rs stays under 1,450).
3. `face/route.rs`: `Road::Rest`'s doc names the core's `help_input` (help_type_input folded in) and the roads still the
   host's with the cut that moves each (entry 4c-ii; the note / watch / preview-resize / clipboard roads 4c-v and the platform).
4. `handlers/stria/src/nle_face.rs`: `help: bool` + `help_query` -> `help: timeline_core::face::HelpState` (17 + 11 reads ->
   `self.help.shown` / `self.help.query`); `help_input` = adapter (event, `face::help_input`, `Refused(t)` -> `last_error =
   t`); `help_type_input` deleted (its call removed from Rest); verb's `help` arm = `self.help.toggle()`; `key`'s Dismiss =
   `self.help.hide()`; `help_search_verb` = adapter over `face::help_search`; `help_rows_shown` / `help_query_text` /
   `help_field` one-line calls; `help_matching` = `face::help_filter(&help_rows_in(KEYS), q)`; `help_action` /
   `help_filter` deleted (moved); `paint_help` reads `self.help.rows(&self.help_table)` (paint unchanged).
5. LEDGER SR1316 row; evidence dir `docs/dev/evidence/wave36-seat/striafacehelp/` (this design, logs).

TESTS (cut i, `face::help::facehelp_tests`, the host's numbers through the core over `HelpTable::host(KEYS)`):
- `facehelp_typing_narrows_and_question_dismisses` (striahelpsearchlive_typing_narrows_backspace_widens: `?` shows it via
  `route("help", false)` = `Verb("help")` + toggle; typed `sli` -> query `sli`, rows = `help_filter(rows, "sli")`, fewer;
  three BackSpace -> no query, rows = the table; a fourth `Taken(false)`; then `route("help", true)` = Dismiss -> hidden).
- `facehelp_no_match_keeps_the_filter` (`slip` + `z` -> `Refused("help: no key matches \"slipz\"")`, query `slip`).
- `facehelp_enter_and_chords_dismiss` (Return, KP_Enter, Ctrl+x dismiss; `Shift_L`, `Control_L` alone do not).
- `facehelp_pointer_while_shown` (press taken and nothing begins, `buttons`; release dismisses; a click-only click
  dismisses; a click while buttons are sent is not taken). Unknown mods equal Known(0) at the press.
- `facehelp_search_word` (`help slip` shown with the query; `help zzzq` refused, untouched; `help  ` -> Toggle; `help` and
  `helpx` -> None) and `help_field_word`.
- `facehelp_kernel_no_query` (`HelpState::default()` toggled: `rows(&HelpTable::ring(&|_| true)) == ring_help_rows(&|_| true)`:
  exactly what the kernel shows today).
- TABLE `facehelp_input_table`: every Input variant (Key Host BackSpace / Return / KP_Enter / Ctrl+x / Shift_L / text `s` /
  text `?` / text control / AppKit private, Key Ring, Press Known(0) / Unknown, Release, Click with buttons off / on, Move,
  Scroll, Resize) x shown / hidden x query none / `s`: `help_input` equals a reference transcribed from the two host fns
  (state after and answer). GO-RED: the `?` exclusion dropped in the typing arm -> red in the table and the dismiss test
  (logged .txt), file restored byte-identical (sha256), green.

## CUT ii — 4c-ii ENTRY (commit 2, LEDGER SR1317; built after commit 1 is green)

Mechanism extended: `face::{Event, Input, KeyIn, entry_text, route, Route::Entry, VERBS}`, `keys::{appkit_name,
appkit_private}`, `editor::usage_of`. NOT duplicated: the seed rule stays `entry_text`; the completion list for the first
word is `VERBS`; the argument vocabulary is the host's ONE table behind `EntryFacts`; no paint moves.

1. `face/entry.rs` (NEW; `CHARTER: Stria — shared-core`, the entry line):
   - `#[derive(Debug, Clone, Default, PartialEq, Eq)] pub struct EntryState { pub text: Option<String>, pub caret:
     Option<usize>, pub hist: Vec<String>, pub back: Option<(usize, String)>, pub tab: Option<(String, usize)> }` (the host's
     `entry` + `EntryEd` minus `seq_offer`, which stays a host field: the Seq File dialog's file scan).
   - `pub const ENTRY_HIST: usize = 16; pub const ENTRY_HINT_SHOWN: usize = 3;` (host `pub use`s them).
   - `impl EntryState`: `open(&mut self, act) -> bool` (`entry_open` :11335 over `entry_text`), `line(&self) ->
     Option<String>` (`entry_line` :11367 / `caret_line` :11975: `<text>_` / `<before>|<after>`), `caret(&self) -> usize`
     (:12129), `insert(&mut self, t) -> bool` (:12051; public: the Seq File press inserts its folder, :20758).
   - `pub trait EntryFacts { fn args(&self, tl: &Timeline, verb: &str, k: usize, prefix: &str) -> Vec<String> { Vec::new() }
     fn usage(&self, verb: &str) -> Option<String> { editor::usage_of(verb).map(String::from) } fn arg_hint(&self, verb: &str,
     k: usize, prefix: &str) -> Option<String> { None } fn offer(&self, line: &str) -> Option<String> { None } }` (defaults:
     a face with no vocabulary of its own; the host impl: `arg_matches`, `entry_usage`, `aac_rate_hint`, the seq offer).
   - `pub enum Entered { Taken(bool), Accept(String), Cancelled }` and `pub fn entry_input(ev, es, facts, tl) ->
     Option<Entered>`: `entry_input` :11342 with `entry_edit` :11993 first, transcribed: `None` while closed or for a
     non-key; Text (tab reset; one AppKit private char -> its caret key or `Taken(false)`; else insert); Key (tab reset
     unless Tab; Return / KP_Enter: history push (dedupe last, cap ENTRY_HIST), caret / back reset, the text taken and
     trimmed -> `Accept(line)` (empty: `Taken(true)`); Escape: caret / back reset, closed -> `Cancelled`; Tab -> complete;
     Left / Right / Home / End / KP_* / Delete / Up / Down -> the caret keys; BackSpace -> delete before; any other key
     `Taken(false)`). Private: `caret_key`, `delete`, `recall`, `complete` (VERBS prefix cycle), `arg_complete` (:12945 over
     `facts.args`), `byte_at`, `word_at`, `verb_matches`.
   - `pub fn not_a_word_note(line) -> String` (`<line>: not a face word`, :11351).
   - `pub fn entry_hint(es, facts, tl) -> Option<String>` (:14195: `facts.offer(line)` first, then the word under the caret:
     first word -> `facts.usage` else `hint_list(verb_matches)`; an argument -> `hint_list(facts.args)` else `facts.arg_hint`
     else `facts.usage(verb)`); `hint_list` moves.
   - THE ONE BEHAVIOUR doc line on `entry_input` (no kernel entry line: ABSENT; pinned by `striaentrymore_*`,
     `striagotomore_chords_open_the_entry_line`, `striaentryargs_*`).
   - `#[cfg(test)] mod faceentry_tests`.
2. `face.rs`: doc bullet 4c-ii; `pub mod entry;` + re-exports (3 lines).
3. `keys.rs`: `Performer::EntryLine`'s reason -> "need the entry line's paint and the goto word, not on this face yet (the
   line is face::entry, 4c)"; the rows `enter` / `enter goto` STAY `Faces::Host` (reason below); HOST_PERFORMERS unchanged.
   Why not Both: the core now performs the line, but the UnaOS face lacks (1) its paint (the band has no message row text
   line) and (2) a performer for the accepted words: `goto` is the host's word road (`goto_verb`, WORDROADS), not an
   `EditorState::verb` word. What the bench adds to flip them: hold an `EntryState` per open EDL beside `face` in
   `vplay::Edit`; in `edit_key`, while `text` is some, offer the byte to `face::entry_input` (as `Input::Key(Ring(b))`
   needs a ring arm: printable byte -> insert, 0x0A Return, 0x08 / 0x7F BackSpace, 0x1B Escape, the arrows; NOT built here,
   it is new behaviour for the ring) before `face::word`; perform `Route::Entry(t)` by `EntryState::open`; perform
   `Accept(line)` through its word road; paint `EntryState::line()` + `entry_hint` on the band. Until then Host, and the
   test `keysdefault_no_ring_reasons_are_the_fold` stays green (reason text is data).
4. `nle_face.rs`: `entry: Option<String>` + `entry_ed: EntryEd` -> `entry: timeline_core::face::EntryState` +
   `seq_offer: Option<(String, usize, usize, u64)>`; `entry_input` = adapter (`Accept(l)` -> `if !self.verb(&l) {
   last_error = not_a_word_note(&l) }`, `Cancelled` -> `drop_track_grab()`); `key`'s Entry arm / `entry_open` ->
   `self.entry.open`; `entry_line` / `entry` / `entry_caret` / `entry_hint` one-line calls (`struct EntryVocab<'a>` impl
   EntryFacts over `arg_matches`, `entry_usage`, `aac_rate_hint`, the seq offer); `carry_session` (:21436) carries
   `EntryState { text: None, ..take(old.entry) }` and `seq_offer` (the same carry); the seq dialog lines (:20756, :20865,
   :20871) read `self.entry.caret` / `self.seq_offer`; deleted (moved): `EntryEd`, `entry_edit`, `entry_caret_key`,
   `entry_insert`, `entry_delete`, `entry_recall`, `entry_complete`, `entry_arg_complete`, `caret_line`, `byte_at`,
   `verb_matches`, `word_at`, `hint_list` (a remaining host caller of `byte_at` / `word_at`, if the build finds one, imports
   the core's). Inline test field paths: 17 lines, counted.
5. LEDGER SR1317; evidence beside cut i's.

TESTS (cut ii, `face::entry::faceentry_tests`, the host's numbers):
- `faceentry_goto_opened_typed_completed_accepted` (striaentrymore_tab_completes_verbs: `enter` + `got` + Tab -> `goto`, ` 4`,
  Return -> `Accept("goto 4")`, closed, history `["goto 4"]`; `enter goto` seeds `goto `, `1`, Tab refused (a space), Return
  -> `Accept("goto 1")`; the seek is the host word road's, pinned there by the same host test).
- `faceentry_escape_cancels_only_the_line` (Escape -> `Cancelled`, text None, caret / back reset, hist kept, the timeline,
  selection and playhead untouched).
- `faceentry_caret_and_recall` (striaentrymore_caret_edits_in_place / _history_recalls_fired_lines numbers).
- `faceentry_arg_complete_and_hint` (a test EntryFacts: reels; the hint's count / first three; the usage first).
- TABLE `faceentry_input_table`: every Input variant (the help table's keys plus Tab, Up, Left, Delete, Escape, text `ab`,
  AppKit U+F702) x entry open / closed x help shown / hidden, walking `help_input` then `entry_input` (the Rest order):
  equals a reference transcribed from the host's `help_input` / `help_type_input` / `entry_input` / `entry_edit`. Unknown
  mods equal Known(0) at a press. GO-RED: Return's history push removed -> red (logged), restored by sha256.

## CUT iii — 4c-iii HISTORY (commit 3, LEDGER SR1318)

Mechanism extended: `face::preview::{history, preview_history, Note, Picked}`, `EditorState::{history_line, redo_history}`,
`schedule::stack_step`. NOT duplicated: the pick stays `pick_at`; the note storage stays the face's one note (4c-v).

1. `face.rs`: `Input` gains `Word(&'a str)` (a word the face's word road takes: the host's `SMessage::Input { target:
   SURFACE }`) and `SelectAll` (doc lines); `word`'s exhaustive arm lists them (None). Doc bullet 4c-iii.
2. `face/preview.rs`: `pub const REDO_SEP: &str = " || redo: ";` `pub const HISTORY_NOTE: &str = "history: ";`
   `pub fn history_note(ed, n) -> String` (`with_redo(history_line(n), n)`, :8753 + :20287), `pub fn history_word(v) ->
   Option<Result<usize, String>>` (`history` -> Ok(HISTORY_N); `history <n>` -> Ok(n) in 1..=UNDO_MAX, else Err(`history:
   "<arg>" is not a count 1..=<max>`), :5982), `pub fn stack_note(ph, step: impl FnOnce() -> Result<Option<Step>,
   ScheduleError>) -> Option<String>` (:10840: `stack: <n> layers` above two, `stack: refused (<e>)`); `history` (the
   HistoryPick row) gains the clear: while the note is the history note, `Input::Word` / `Input::Key` / `Input::SelectAll`
   -> `Picked::Clear` (:7722-7728), a press / click as now. THE ONE BEHAVIOUR doc lines (kernel: the `h` wire line, no note,
   no pick: pinned by `striaundomore_pick_misses_and_clears`, `striafacenotehistory_line_on_note`, `striastacktool_message_names_the_layers`).
3. `face/route.rs`: `Road::HistoryPick`'s doc: the core's `history` (pick and clear); the face performs (note cleared, input
   re-offered). The sweep's input list gains `Word` and `SelectAll` (each row's real fn answers them as before: none of
   the pointer rows takes them).
4. `nle_face.rs`: `event` maps the two messages; `history_pick` = `self.history_road(msg, false).and_then(|p|
   self.history_picked(msg, p))` (the guard and clear arms go: the core's); `history_rows_verb` + verb's `history` arm =
   adapter over `face::history_word` (`Ok(n)` -> `track_gain_note(Some(face::history_note(&self.state, n)))`, `Err(t)` ->
   `last_error`); `history_note` / `with_redo` one-line or deleted; `REDO_SEP` = `pub use` of the core's; `stack_note` =
   `face::stack_note(ph, || cached-or-stack_step)`.
5. LEDGER SR1318; evidence.

TESTS (cut iii, in `face::preview::facepreview_tests` style, new `facehistory_*`):
- `facehistory_shown_picked_cleared_reoffered` (striaundomore numbers: 3 commits, `history_note(ed, 9)`; a press on entry
  `2` -> `Undo(2)`; with the note standing a key -> `Clear`, a word -> `Clear`, select-all -> `Clear`, a move / scroll /
  release / resize -> None; a non-history note -> None).
- `facehistory_word_and_note` (`history` -> HISTORY_N, `history 3`, `history 0` / `history x` refusal text byte-exact;
  `history_note` with redo entries after REDO_SEP as `with_redo` wrote them).
- `facehistory_stack_note` (two layers None, three `stack: 3 layers`, a refusal named, ph < 0 None).
- TABLE `facehistory_input_table`: every Input variant x note history / other / none x labels on / off: `history` equals a
  reference transcribed from host `history_pick`. Unknown mods equal Known(0). GO-RED: SelectAll dropped from the clear arm
  -> red (logged), restored by sha256. The faceroute sweep reds nowhere with the two new inputs (dispatch = reference).

## GUARDS (every commit)

SUITES: baselines at 0274a9afb before any edit (`cargo test -p timeline_core`, `-p stria --no-fail-fast`, `-p stria-view`,
`-p nle`; RUNNING NOW, CARGO_TARGET_DIR tgt-striafacepress, `free -m` >= 6000 before each); after each commit: identical
pass / fail NAME sets but the new core tests; the only expected red `striaentryusage_bare_word_refused_with_usage`;
`git diff --exit-code -- handlers/stria/tests/face_goldens.txt` empty (a changed golden is a STOP); a host test expectation
change is a STOP-and-report. NO_STD: `cargo check -p timeline_core --no-default-features` rc 0 per commit, go-red by a
temporary `use std::time::Instant;` in the new module (E0433), restored by sha256. GATES: `./arroyo gates` per commit (deps
the known red; ONEFACE only down), `bash unaos/scripts/ledger-check.sh` RED count before / after (the pre-repair ledger,
about 2,960; my rows add none). Commits: `stria: STRIAFACEHELP — move the editor face's help overlay state and roads into
timeline_core::face (4c-i)`, `stria: STRIAFACEENTRY — move the editor face's entry line into timeline_core::face (4c-ii)`,
`stria: STRIAFACEHISTORY — move the history note's life into timeline_core::face (4c-iii)`; bodies = the cut's design + the
ledger row + the MEASURE line. FILES only: face.rs, face/{help,entry,preview,route}.rs, keys.rs (cut ii reason text),
nle_face.rs, LEDGER.md, the evidence dir (oneface.baseline only if stale; no kernel file, no user-stria, no test expectation).

## For the bench: kernel versus host per cut (vplay.rs read-only at 0274a9afb)

| cut / piece | kernel today | host (= the core) | sort | the core fn the bench calls |
|---|---|---|---|---|
| i shown / hidden | `static HELP_SHOWN` (:3583), `help_show` / `help_hide` (:3596, :3607) | `HelpState.shown` | host-is-the-one-behaviour (same rule: route's Dismiss) | `face::HelpState` held in `vplay::Edit` beside `face`; `Route::Verb("help")` -> `toggle()`, `Route::Dismiss` -> `hide()`; `route(verb, hs.shown)` |
| i rows | `ring_help()` -> `ring_help_rows` per paint (:3625) | `HelpState::rows(&HelpTable)` | with no query exactly `table.rows()` | `HelpTable::ring(&pred)` once per EDL + `hs.rows(&table)` |
| i query, typing, no-match, search | none (any key dismisses) | narrow / widen / refuse | host-is-the-one-behaviour | `face::help_input` (a ring byte answers None: the kernel keeps today's dismiss) |
| i pointer while shown | none (a band press acts under the help) | press eaten, release / click dismisses | host-is-the-one-behaviour | `face::help_input` before `edit_press` |
| ii entry line | none (`Route::Entry` -> None, :2043) | the whole line | ABSENT (paint; ring arm; goto word road) | `EntryState`, `entry_input`, `entry_hint`, `EntryState::line` |
| iii history line | `h` prints `history_line(HISTORY_N)` on the wire (:3101) | the note with redo entries | host-is-the-one-behaviour (text) | `face::history_note(st, HISTORY_N)` |
| iii pick / clear | none (no note on the band) | pick, clear on word / key / select-all | ABSENT | `face::history` |
| iii stack note | none | `stack: <n> layers` | ABSENT | `face::stack_note` |

## OWED (inside the ledger rows) and the hand-back

4c-iv INFO, 4c-v NOTES, 4c-vi EXPORT re-measured at my tip (lists in the hand-back); 4d, 4e, WORDROADS (the host vocabulary
behind `EntryFacts`, `help_cancel_grab`, the goto word), FACECORE-RING-ENTRY (the ring arm of `entry_input`), the kernel
adoption rows above (bench), A1.
