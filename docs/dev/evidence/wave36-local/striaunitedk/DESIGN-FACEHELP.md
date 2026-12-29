# STRIAUNITEDK, part 2 (LEDGER SR10259): the kernel face adopts timeline_core's help state, entry line and history note (SR1316-SR1318)

Branch `exec-striaunited-kernel` at 4fb324394: the merge of origin/exec-rmbp-striafacehelp ebd115433 (SR1316 6c2d3176d, SR1317
3a2a5d732, SR1318 ebd115433) onto ace4e4013. Line numbers are vplay.rs at 4fb324394. The x86 kernel cargo check of that tree is
rc 0. vplay.rs constructs `face::Input` (Key, Press, Move, Release) and matches on it nowhere, so `Input::Word` / `Input::SelectAll`
need no arm.

## ALIGN

(a) CODEX handler: **Stria** (A/V, docs/CODEX.md:41); the editor face is Stria's (handlers.md:26), ONE app (R104).

(b) Capability: "what Stria's editor face does with its help overlay, its entry line and its history note". Its ONE `no_std` core is
**`unaos/libs/media/timeline_core`**, module `face`:
- children `face::help` (`HelpState`, `help_input`, `help_search`, `HelpAct`, `Searched`),
- `face::entry` (`EntryState`, `entry_input`, `entry_hint`, `Entered`, `NoVocab`, `not_a_word_note`),
- `face::preview` (`history`, `history_note`, `history_word`, `is_history_note`, `stack_note`, `Note`, `PreviewAt`, `Picked`, `REDO_SEP`),
- `face::route` (`dispatch`, `ORDER`, `Road`, `Event`, `Surfaces`).

The two callers:
1. the host `handlers/stria/src/nle_face.rs` (already adopted in SR1316-1318);
2. the kernel Player's EDL band `unaos/crates/kernel/src/video/vplay.rs`. This arc changes this caller only.

Nothing moves into the core. vplay.rs gains no rule: every decision is a core call. vplay.rs adds input plumbing (building the
ring `Event`, holding the states in `Edit`, the lock), performing the answers (repaint, the band note, running a word), and painting.

(c) What I will NOT duplicate:
- no help filter, query or dismiss rule
- no entry key, caret, recall or completion rule
- no history text or clear rule
- no stack-layer threshold
- no input order: the walk is `face::dispatch` over `face::ORDER`, answered per `Road`, so the order is the core's

(d) Data and locks:
- `Edit` (vplay.rs:1979, under the `EDIT` mutex) gains `hs: face::HelpState` and `entry: face::EntryState`. The existing
  `help: face::HelpTable` is renamed `help_table`. All three are built at both `Edit` constructions (vplay.rs:2003 edit_seed and
  the nleplan fixture).
- `static HELP_SHOWN` (vplay.rs:3584) is deleted.
- Lock order stays EDIT -> BAND_NOTE (never reversed).
- Router depth (`edit_verb`, `edit_press`, `edit_drag_move`) only `try_lock`s EDIT, as `edit_live` and `edit_press` do today.
- The pass (`edit_key`, `edit_drag_end`) locks it.
- The history note lives where the kernel's notes live, `BAND_NOTE` (the host's lives in its one `note`; 4c-v NOTES moves the storage).

(e) Platform facts kept, each named in the QUEUE block:
- **Role::Tracks has no message row** (`view::Layout::with_message` needs a preview band). So `face::history`'s pointer pick
  (`pick_at`) never lands on the kernel: every press or click while the history note stands answers `Picked::Clear`. The note is
  painted in the ruler row.
- **player.rs `key_route` (guarded) takes Space, Left and Right before `edit_post`.** So the entry line cannot type a space or move
  the caret with Left/Right; the help query cannot type a space.
- **player.rs `edit_post` (guarded) posts only a byte `vplay::edit_verb` answers.**

## The cuts (each its own commit; a QEMU fixture leg each)

### Cut (i): HelpState in Edit

1. `fn ring_word(b) -> Option<&'static str>`: the pure `face::word` on the ring byte (today's `edit_verb` body, vplay.rs:2015-2017).
2. `pub fn edit_verb(b)`, player.rs's door predicate:
   - `ring_word(b)` first.
   - Else, while the help shows or the entry line is open: `Some(TYPING)` for any non-zero byte, a local `const TYPING: &str = "typing"`
     (EDIT `try_lock`ed; busy means no). It is the door's yes and nothing else: no road reads the word.
   - Without this, Return (0x0A), BackSpace (0x08), Tab (0x09) and the unbound punctuation never reach the face's typing roads.
   - The doc comment names the owed proper predicate: player.rs `edit_post` asks `vplay::edit_takes(b)`, NLE-KERNEL-TYPING-DOOR.
3. `edit_key(path, b, ms)` (vplay.rs:2034) becomes the core's input walk for one ring key:
   - `ev = Event { input: Some(Input::Key(KeyIn::Ring(b))), from: Surfaces::default() }`; under `EDIT.lock()`,
     `face::dispatch(&ev, |road| ...)` with an exhaustive match on `Road`, no wildcard.
   - `Leave | StaleGrab | SourceScrub | SourceRuler | SourceDrag | XformSplit | Bin | PreviewMeter | Crop | Xform | PreviewHistory`
     answer `None`. This face has none of those roads; one comment lists why.
   - `Takes` is never offered (dispatch answers it).
   - `HistoryPick` (cut iii) and `Rest` (help, then entry) answer.
   - `Band` records "run the key's word" and answers.
   - The closure writes into a local `enum Next { Done(Option<u64>), Key, Line(String) }`.
   - After the lock drops:
     - `Next::Key` runs today's road: `face::route(ring_word(b)?, e.hs.shown)` and the exhaustive Route match.
     - `Route::Dismiss`: `hs.hide()`, then repaint and the wire line `[nle] edit <verb> not applied (help hidden)`, as today.
     - `Route::Verb("help")`: `hs.toggle()`, repaint, wire `[nle] edit help shown=<0|1> rows=<n> cols=<n> at=<tick>`.
       `n = hs.rows(&help_table).len()`.
4. `Road::Rest`, help part: `face::help_input(&ev, &mut e.face, &mut e.hs, &e.help_table)`.
   - `Some(HelpAct::Taken(r))`: repaint when r. Wire `[nle] help typed query=<q|->` when the query changed.
   - `Some(HelpAct::Refused(n))`: `band_note_set(n)`, repaint.
   - `None`: go on.
   - This replaces the kernel's "any key dismisses". A typed character now narrows the query, BackSpace widens it, and
     Return / a chord dismisses, as on the host.
   - `?` reaches `Route::Dismiss` through the key road.
   - Escape's row is `Faces::Host`, so Escape still does not dismiss here (named, unchanged).
5. Band press: `edit_press` (vplay.rs:2425) walks the same `face::dispatch` with `Input::Press`:
   - `Rest` → `help_input`: `Taken(false)`, `st.buttons = true`. The press is taken (`true`): the Player captures the pointer.
   - `Band` → today's `face::press` body.
6. Band release: `edit_drag_end` (vplay.rs:2497) offers `Input::Release` to `help_input` first. `Taken(true)`: the help hides,
   repaint, `None` (no seek).
7. `help_show` / `help_hide` become `help_toggled` / `help_hidden(verb)`, performing on `&mut Edit`.
8. Paint: `help_over(px, l, &e.help_table, &e.hs)` (vplay.rs:3672):
   - `rows = hs.rows(table)`.
   - `hs.query_line()` is drawn on the band's first line, and the rows start one pitch lower when it is drawn (the host's
     `paint_help_query`).
9. The word road's `help <q>`: `face::help_search` (cut ii's accepted line reaches it):
   - `Toggle` → `hs.toggle()`
   - `Refused(n)` → band note
   - `Shown` → repaint
10. Fixture leg `help` replaces today's `route` leg (vplay.rs:5438-5448):
    - `?` shows; `s` narrows (the rows fewer, query `s`); BackSpace widens (all rows, no query); `?` dismisses through the route.
    - `?` shows again; a band press is taken (`edit_press` true, still shown); the release hides.
    - `?` again; Return (0x0A) dismisses.
    - The `r` assertion goes: under the help, `r` now narrows the query, which is the host's one behaviour.
    - Witness lines `[nleplan] help ...`, then the leg's `help=1` in the verdict.

### Cut (ii): EntryState in Edit (ABSENT on the kernel until now)

1. `Route::Entry(_)` (vplay.rs:2044, today `return None`) performs `e.entry.open(verb)`, repaint, wire `[nle] entry open line=<line>`.
   - The ring door answers no `enter` row today: `enter` and `enter goto` stay `Faces::Host` until a goto performer exists.
   - So the arm is reached by the fixture through the same fn (`edit_entry_open(path, act)`) the arm calls.
2. `Road::Rest`, entry part, after the help part: `face::entry_input(&ev, &mut e.entry, &face::NoVocab, &e.st.timeline)`.
   - `Taken(r)`: repaint when r.
   - `Accept(line)`: `Next::Line(line)`.
   - `Cancelled`: repaint (no header hold on this face).
3. `Next::Line(line)` runs the accepted line through the kernel's word road:
   - First `face::help_search` (cut i.9).
   - Then, when `line` is a word the key road answers: its `&'static` spelling, looked up in `face::VERBS` and `keys::ROWS` verbs.
     Plumbing only: `route` takes `&'static str`. Then `face::route` and the same Route match as a key.
   - Else the word road with the line (`edit_word_road`, below).
4. `edit_word_road(path, verb: &str, ms, line: bool)` is today's `edit_key` tail (vplay.rs:2047-2085), moved whole.
   - When `line` and the editor answers no word (`r == None`), `band_note_set(face::not_a_word_note(verb))`, as the host's accept.
5. Paint: while the line is open, the band note row shows `e.entry.line()` and, after it, `face::entry_hint(&e.entry, &NoVocab,
   &tl)`, instead of the note. This is the host's `message_text` order (the entry line first) and its `paint_entry_hint`.
   - `band_note_paint` gains an `Option<String>` override.
6. Fixture leg `entry`:
   - open with `enter` → line `_`
   - type `s`,`p`,`l` → hint `N: split ...` (the core's)
   - Tab → `split` (the core's completion)
   - Return → Accept → the split runs: clips +1, saved
   - reopen, type `q`,`z`, Return → `qz: not a face word` on the note
   - reopen, Escape → closed
   - Witness `[nleplan] entry ...`, verdict `entry=1`.

### Cut (iii): the history note's life

1. `edit_history` (vplay.rs:3102) reads `face::history_word(verb)`:
   - `Ok(n)` → `band_note_set(face::history_note(st, n))`: the undo line plus the redo part. Today it is the bare `history_line`
     on the wire.
   - `Err(t)` → band note `t`.
   - The wire keeps `[nle] history: ...` (band_note_set prints `[nle] note <line>`).
   - View-only: no save, no seek.
2. `Road::HistoryPick` on a key and on a press:
   - `face::history(&ev, &mut e.face, &e.st, &at, &note)`, where `note = Note { text: BAND_NOTE (try_lock'd under EDIT),
     shown: true, sep: REDO_SEP, hit: None }`.
   - `at = PreviewAt { help: hs.shown, labels: true, split: false, face: l, preview: l, role: Role::Tracks, master: false,
     still: None, picture: &mut |_| None }`.
   - Answers:
     - `Clear` → `band_note_clear()`, repaint, `None` (the input goes on: the host's re-offer)
     - `Off` → taken
     - `Undo(k)` / `Redo(q)` → `Next::Line("undo k" / "redo q")`. Unreachable here (no message row) but performed as the host does.
3. `face::stack_note(st.playhead, || Ok(step))` in `view_band`, over the one-tick step `view_stack` already computes
   (vplay.rs:5038).
   - `view_stack` returns the step with the pixels, so nothing schedules twice.
   - It is painted in the band note row when no entry line and no note stand (the host's `message_text` order: the note before
     the stack note).
4. Fixture leg `history`:
   - `h` after the fixture's edits → the note starts `history: ` and holds the undo entries
   - a key (`l`) → the note cleared, and the key still ran (the shuttle line)
   - `history 99` through the line → the refusal note
   - `stack_note` at the fixture's playhead → none (one video layer)
   - Witness `[nleplan] history ...`, verdict `history=1`.

## Shown at the end

- The x86 kernel check per commit.
- `./arroyo gates` (oneface ≤ 20).
- The QEMU lane on the final tip (the three legs plus the existing ones; `wc` in the banner; artifact strings with
  `LC_ALL=C grep -a -o -F`).
- One whole `./arroyo check` on the committed clean tip, under the memory rule.

The re-targeting code (edit_target / shown_clip / flag_target / edit_pan_target / off_clip / gap_select / edit_undo_word) is untouched.
player.rs, keymap.rs and una-abi are untouched.

## The measure

`MEASURE: PASS` (measurer ab8224445b7013637, opus, read-only, at 4fb324394). Its five minor points, taken in the cut:
1. The release walks `face::dispatch` with `Input::Release` too, not a hand call to `help_input`.
2. `edit_press`'s `band_note_clear()` moves after the walk, so HistoryPick on a press reads the note.
3. The history wire line becomes `[nle] note history: ...`, and the doc comment at vplay.rs:3099 says so.
4. On metal no line holding a space can be typed (player.rs takes Space). The fixture types `b' '` through `edit_key` directly, and
   the QUEUE line says so beside the Space fact.
5. A cited line was stale (with_message is at view.rs:1061); nothing hangs on it.
