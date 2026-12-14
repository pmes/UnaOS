# STRIAUNITEDK, part 5 (LEDGER SR10259): the kernel face calls STRIAWORDROAD (SR1345-SR1347)

Branch `exec-striaunited-kernel` at aa5dcc04a (the clean merge ac0c63617 of origin/exec-rmbp-striawordroad 672feab4d, after part
4 and the approved keys_leg line). Line numbers are vplay.rs at aa5dcc04a. Read first: the cloud seat's
docs/dev/evidence/wave36-seat/striawordroad/kernel-calls.md and kernel-census-4d05e3395.txt (KERNEL LINES THAT STOP COMPILING:
none; the merge builds, x86 kernel check rc 0). SCOPE (Peter's correction, 2026-12-14, through the coordinator): the editor
leaves the kernel for STRIA.ELF in the next job, so this part is DELETIONS and CALL-THROUGHS only: no new kernel-side
editor machinery, the minimum test that shows the adopted behaviour.

## ALIGN

(a) CODEX handler: **Stria** (A/V, docs/CODEX.md:41); the editor face is Stria's, ONE app (R104). Seam `shared-core`.

(b) Capability: "what answers an accepted word". The ONE `no_std` core is **`unaos/libs/media/timeline_core`**, module
`face::words` (`WORDS`, `class_of`, `word_road`, `Faced`, `Worded`, `Class`, `Own`, `Plat`, `refit`, `not_here_note`), plus
`EditorState::set_clips` and the keys ROWS now answering 0x1B (`cancel`) and 0x8E (`enter`) on the ring. Callers: the host face
(the cloud seat's SR1345-1347) and the kernel Player's EDL mode, vplay.rs (this part changes only this caller and its fixture).
Nothing moves into the core; nothing in the core or the host is edited.

(c) What the kernel holds, and what each becomes:

| kernel today (aa5dcc04a) | becomes |
|---|---|
| `edit_word_road` (2265) head arms: `help` (2266), `roll-tool` -> `edit_roll_tool` (3374), `target` -> `edit_target_key` (5515), `seek_word` -> `edit_jump` (4058), `edit_fit` (3311) + `edit_fit_mark` (4024), `snap` -> `edit_snap` (4091), `meters-reset`, `zoom*` -> `edit_zoom` (2382), `edit_history` (3425), `point ` -> `edit_seekpt` (5487) | ONE call: `face::word_road(verb, Faced { ed: &mut e.st, st: &mut e.face, help: &mut e.hs, table: &e.help_table, entry: &mut e.entry, notes: &mut BAND_NOTE.lock(), width: band_layout(path)'s w })` under EDIT (order EDIT -> BAND -> BAND_NOTE). `Worded::Done(plan)` -> `BAND_DIRTY` when `plan.repaint`, the help's wire line when the word's class is `Own::Help` (from the state, no toggle), `None`. `Platform(Shuttle(w))` -> `shuttle_key(path, w, ms)`; `Platform(Stop)` -> `shuttle_key(path, "stop", ms)`; `Platform(Play)` -> `shuttle_key(path, "shuttle+", ms)` is NOT the same act, so `play` is the not-here note (the kernel's play toggle is player.rs's `Act::Toggle`, out of this caller's reach); `Platform(Meters)` -> `meter_reset(at)`; `Platform(SeqRate)` -> the editor road (`edit_word`'s seqrate arm); `Platform(Cancel)` -> `edit_drag_take()`; any other `Platform` and `HostRoad` -> `band_note_set(not_here_note(verb))`; `NotAWord` -> `band_error_set(not_a_word_note(verb))`; `Editor` -> today's editor road (seek, `edit_word`, `perform::verb`'s plan, notes, save). The eleven fns above and the arms are DELETED; `target`, `zoom+` / `zoom-` / `zoom0`, the jumps and `point prev` / `point next` are Editor words on that road (save iff the timeline changed, seek iff the playhead moved, else repaint: `perform::verb`); the road's still-Ok arm calls `laid_note(st, verb)` (the core's ONE `editor::edit_note`: `target: V1|off`, which `target` needs since it never changes the timeline and so never reaches the changed arm, where `laid_note` runs today; the host's `target_verb`, nle_face.rs:7976) and sets the core's `jump_refusal(verb)` on the error line as the host does (nle_face.rs:6081). The road seeks the editor to the shown tick BEFORE `word_road` (`st.seek(tick_of(ms))`, as today), so a fit anchors at the shown frame. `width` is the band's last painted width (`band_layout`); with none (no band painted yet, or BAND busy: `band_layout` is a try) an `Own::Fit` word is NOT handed to `word_road` (the core's `EditorState::fit(0, ..)` returns Ok and would squeeze the view to its minimum): the caller keeps today's refusal, `[nle] edit <w> at=<tick> refused (no view)` on serial and the error line. A core row for the cloud: `fit` should refuse w=0 (QUEUE NLE-CORE-FIT-ZERO). A Done plan carries no seek: a paused band repaints through `BAND_DIRTY` (the old fit re-presented through the seek door). |
| `edit_line` (2203): `help_search` then `edit_word_road` | `edit_word_road(path, line, ms, true)` alone (`Own::Help` takes `help <q>` inside `word_road`). |
| `edit_route` (2234): `Route::Verb(w) / Editor(w)` -> `edit_word_road`; `Route::Cancel` -> `return None` | unchanged for Verb / Editor (the same `word_road`); `Route::Cancel` -> `edit_drag_take(); None` (the core's cancel road: a live drag dropped; its release then lands as the core's click, as on the host). |
| `Edit.view`, `Edit.fit` (1983-1984) and `edit_refit` (4031) in `view_band` | DELETED; `e.face.view` / `e.face.fit` (the core's `State`); on a band width change `view_band` calls `face::words::refit(&mut e.face, &mut e.st, &mut BAND_NOTE, w)` (the width change is the caller's event, the rule is the core's). |
| `edit_verb` (2041) = `ring_word(b)` | ESCAPE, measured by reading the chain: today `ring_word(0x1B)` is none, so player.rs `edit_post` declines Escape and the x86 chain goes on: the doors after `player::key_route` in `quarry::key_route` (live.rs:2129: textedit / settings / activity / console / uvc / facet / quarry) are each gated on their own window's focus and do not take it while the Player is focused; then `user_input_route` (syscall.rs:5703) enqueues it to the active ring-3 slot. The doors BEFORE the player (syscall.rs:7319: launcher, appswitch, shortcuts overlay, shotsel, the Softy flyout's Esc, `strip::key_escape` for open menus, quarry) run first and are not affected. With 0x1B on the ring the editor would now take every Escape while an EDL is live, and that last taker would lose it. THE SEAT'S RULE, kept in the caller from the core's own state (no table): `edit_verb` declines a word whose `face::route(w, false)` is `Route::Cancel` unless a drag is live (`e.face.drag`, read by `EDIT.try_lock`; busy -> taken). The help up and the entry line open are `edit_text_up` (TEXT_UP), which player.rs already asks first, so Escape reaches `help_input` / `entry_input` / `Route::Dismiss` there. The core row for the cloud: `face::route` has no "decline" answer for a Cancel with nothing to cancel (QUEUE NLE-KERNEL-ESC-DECLINE). |
| `Pressed::Verb(w)` -> `press_word_post` (2702), run on the pass | when `face::class_of(w)` is `Class::Core(_)`: `word_road(w, ..)` at router depth under the EDIT try-lock `edit_press` holds, BAND_NOTE by `try_lock` (busy: posted as today); else posted as today. |
| `edit_audio_note`'s `set` (st.set clips by hand) | `st.set_clips()`. |
| `help_toggled` (3904) | DELETED (its callers were the deleted arms and `edit_line`); its wire line `[nle] edit help shown= rows= cols=` moves into the `Done` arm for an `Own::Help` word. `help_hidden` (Route::Dismiss) stays. |

What I will NOT add: no word table, no class test beyond calling `class_of`, no transport. The Escape decline is the one
caller-side rule the seat ordered, from the core's `route` and `State::drag`.

(d) Locks: `word_road` runs under EDIT; BAND (width) by `band_layout` and released; BAND_NOTE locked on the pass, tried at
router depth. Lock order EDIT -> BAND -> BAND_NOTE unchanged. `text_up_mark` after `word_road` (help / entry may change).

(e) Tests, the minimum that shows the adopted behaviour (tests nleplan):
- (12) `opener`: with nothing up, `edit_verb(0x1B)` is none (the decline); 0x8E through the door opens the entry line (by the
  KEY, not `edit_entry_open`), `history 1` typed through the door (the space reaches it), Return runs the word road: the band
  note == `face::history_note(st, 1)`. Then a HostRoad word (the first `WORDS` row of `Class::HostRoad`) seeded on the line and
  Returned: the note == `not_here_note(w)`, the timeline and the undo depth unchanged.
- The badge leg (8) is re-stated: `snap` is `Own::Snap`, run at the press: snap on at the press, nothing posted (closes
  NLE-KERNEL-BADGE-TIMING if the run shows it).
- GO-REDS: W1 = `edit_verb` without the decline (opener's decline check red); W2 = the 0x8E row answered as none in
  `edit_verb` (opener red); W3 = the press's Core call removed (badge red: snap at the release, posted).
- The `target` note: the opener leg also presses `~` (target) and wants the band note == `editor::edit_note(st, "target")` (pins the measure's FAIL).
- The ring help count (`[nle] edit help shown=1 rows=`) is read from the run and stated; nleplan pins no count.

(f) Shape: ONE commit; its body gives the deleted line counts.

## MEASURE

First read: `MEASURE: FAIL` (measurer a4e205b24c2d9938d, opus, read-only, at c12c9ab6a): deleting `edit_target_key` and sending
`target` down the editor road dropped its `target: V1|off` note (the still-Ok arm never calls `edit_note`). Fixed above: the
still-Ok arm calls `laid_note` (the core's `edit_note`), and the opener leg pins the note. Its non-blocking notes taken: the seek
before `word_road`, the width when no band is painted, the Done plan's repaint. It found the Play mapping right (the not-here
note: `shuttle_key` cannot toggle play; the host's `core_word` also leaves `Plat::Play` to its own road) and the Escape decline
justified (the host's `transport(Cancel)` is false when nothing drops).

Second read: `MEASURE: FAIL` (a4e205b24c2d9938d, at ab073c79c): the width-0 claim was false (`fit(0, ..)` succeeds and squeezes the
view). Fixed above: no width -> the caller keeps the `no view` refusal for an `Own::Fit` word. The first FAIL's fix was found
correct (laid_note overwrites no other note; `~` 0x7E is target's ring row). A third read is owed before the cut.
