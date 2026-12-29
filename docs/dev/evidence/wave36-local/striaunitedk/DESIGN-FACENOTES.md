# STRIAUNITEDK, part 3 (LEDGER SR10259): the kernel face adopts STRIAFACENOTES (SR1319-SR1322)

Branch `exec-striaunited-kernel` at c45225ca9: the merge (no rebase, no conflict) of origin/exec-rmbp-striafacenotes 3644fd3ee
onto 342d168e8. Line numbers are vplay.rs at c45225ca9. The cloud seat's table: docs/dev/evidence/wave36-seat/striafacenotes/
kernel-vs-host.txt (read first). Premise: vplay.rs is only a caller; a kernel copy of a note, line or refusal the core now owns
is deleted; nothing is built a second time. The re-targeting (edit_target, shown_clip, flag_target, edit_pan_target, off_clip,
gap_select, edit_undo_word) is NOT touched. player.rs / keymap.rs are not touched.

## ALIGN

(a) CODEX handler: **Stria** (A/V, docs/CODEX.md:41); the editor face is Stria's, ONE app (R104). Seam `shared-core`.

(b) Capability: "what Stria's editor face says about what just happened, and where that text is stored and cleared". The ONE
`no_std` core is **`unaos/libs/media/timeline_core`**, module `face`: `face::notes` (`NoteState` with its ONE writer `set`, ONE
clear `clear`, ONE rule `clear_on`; `Said`; `NoteFacts` / `NoFacts`; `audio_line`, `transition_note`, `gain_env_del_said`,
`opacity_key_del_said`, `track_moved_note`, `grade_slider_line`), `face::perform::commit` (the ONE `Drag::finish` and its notes),
`face::info` (the info lines), and editor.rs's existing note fns (`refusal_note`, `drag_refusal_note`, `edit_note`,
`EditorState::{pan_note, label_note}`, `Timeline::{locked_line, track_removed_note}`). Callers: the host face (adopted by the
cloud seat in SR1319-1322) and the kernel Player's EDL band, vplay.rs (this part changes only this caller and its fixture).
Nothing moves into the core; nothing in the core or host is edited.

(c) What the kernel holds today, and what each becomes:

| kernel today (c45225ca9) | sort (cloud table) | becomes |
|---|---|---|
| `static BAND_NOTE: Mutex<Option<String>>` (4878): one slot; `band_note_set` / `band_note_store` / `edit_say` write it; `band_note_clear` (4888) is called at a band press (2639), at the head of every word (2242), by `edit_unchanged` (5409), and by `face_history`'s arms (2082-2094) | ABSENT: "the note's storage and clear rule" -> `face::NoteState` | `static BAND_NOTE: Mutex<face::notes::NoteState>`. Writes go through `NoteState::set` (a note) or `.error` (a refusal); the history pick's `Clear` is `NoteState::clear`; THE clear rule is `NoteState::clear_on(Some(&ev.input), &mut e.face)` run once in `face_walk`'s `Road::Rest` arm (the host's place, nle_face.rs:260). The kernel's own clears at 2639, 2242 and 5409 go. |
| the error line | host: no input clear. Set on a refusal (`verb_unnamed`, nle_face.rs:313-316: `Err` sets, `Ok` leaves it). Cleared only by NAMED writers: the gain words' `track_gain_note` (21403), track-lock (14263), label (14319), grade (19625), the opacity step (4771); the pan word does NOT (5111). And the SERVED host takes it after every bus message once the frames are fired (`face.notes.error.take()` + `log::warn!`, nle_face.rs:399, stria-view main.rs:349): a refusal is painted in the frames that answer its message, then dropped. | a word's `Err` sets `error` (the kernel's `refusal_note` text, unchanged; the host's `"{word}: {e}"` for the audio and lock words differs: QUEUE row); a word's `Ok` leaves it, except the named clearing writers the kernel performs (gain via `audio_line`, track-lock, label; grade when reached); an accepted line no road takes sets it (`not_a_word_note`); `Searched::Refused` / `HelpAct::Refused` / the history word's refusal set it. The serve loop's take is COPIED as the host's, decided out loud: the band's paint (`view_band`) takes `error` after it painted a frame that shows it and writes it on the wire (`[nle] error <e>`, the host's `log::warn!`), so a refusal shows in the frame that answers it and is gone from the next one, as on the served host. Without the take a refusal would stand over every later note (the paint picks `error` first). |
| the band's row text (`band_note_paint`, 4915) | host `message_text` order: entry line, error, info, xform, preset, note | entry line (unchanged), then `error`, then `note`, then the stack note. The kernel stores no info / xform / preset line (they stay `None`): named. |
| `release_arm` Commit (2774-2800): `d.finish_note(st, &view::note_ticks)`, `d.finish`, `changed`, `drag_note_say`, `drag_refused`, `edit_say("drag ...")`, `edit_unchanged` | HOST-IS-THE-ONE -> `face::perform::commit` | `let (plan, r) = perform::commit(&mut e.face, st, &mut BAND_NOTE.lock(), d, None)` for every kind (Marquee included): the ONE finish and the notes in the host's order; `plan` replaces `released(&arm, ..)` for this arm. The kernel keeps its serial wire line (`[nle] drag <w> from= to= snapped= clips= undo=`, or `refused (<e>)`, or `unchanged`), wire only. `drag_note_say` and `drag_refused` go. |
| `release_arm` EnvDel / OpacityDel (2814-2820): `drag point removed at= undo=` on the band | ABSENT -> `gain_env_del_said` / `opacity_key_del_said` | the `Said` written as the host writes it (`Note` -> `set`, `Error` -> `error`, nle_face.rs:11384, 12129); the wire line stays serial. |
| `release_arm` Track / Graded (not reached: no header column, no grade slider) | ABSENT -> `track_moved_note` / `grade_slider_line` | written as the host writes them (Track: `error = track_moved_note(..)`, nle_face.rs:18803; Graded: `Ok` -> error None + `set(grade_slider_line)`, `Err` -> `drag_refusal_note`, nle_face.rs:19622); wire lines stay serial. |
| `Released.quiet` (ignored) | host: `notes.clear()` when quiet (nle_face.rs:489) | `edit_drag_end` clears the note when the release is quiet, before the arm. |
| `edit_pass_plan`'s `edit_say(<line> saved=)` (2859-2861): the kernel's wire words on the band | the kernel's own words where the host shows the core's | serial only (`[nle] <line> saved=`). |
| `edit_say` for marquee (2781) and size (3136) | host: no line | serial only, the wire text byte-identical. |
| `edit_audio_note` (3553): serial field dump | HOST-IS-THE-ONE -> `notes::audio_line` | for the gain words (`editor::gain_step_word`, the kernel's existing gate), `error = None` + `set(st.selected().map(|c| audio_line(verb, &c, &set)))` as the host's `clip_audio_verb` (nle_face.rs:3216), `set` the selection set's clips; the field dump stays serial. |
| `edit_dur_note` (4129) | HOST-IS-THE-ONE -> `notes::transition_note` | `set(transition_note(st))` (host nle_face.rs:10240, no error clear); the serial line stays. |
| `edit_opacity_note` (4383) | the host's line is inline text in nle_face.rs:4771 (`opacity: <n> %`), no core fn | serial only, unchanged; QUEUE row (the core lacks the opacity step note). |
| `edit_track_note` (3448) | HOST-IS-THE-ONE -> `Timeline::track_removed_note` | `set(gone)` when the removal named one (host `track_remove_verb`, nle_face.rs:3898); the count line stays serial. |
| `edit_lock_note` / `edit_label_note` / `edit_pan_note` | SAME-TEXT | the core's text also `set` on the band (host nle_face.rs:14264, 14320, 5111); lock and label clear `error` first (14263, 14319), pan does not (5111); serial lines stay. |
| `edit_size_note` | HOST-IS-THE-ONE (host notes no size line) | serial only. |
| `laid_note` (4893), `edit_refused` (5302) | SAME-TEXT | unchanged text; written through `NoteState::set` / `.error`. |
| info words, word-road notes (close-gaps, marks, selection, link, clipboard, razor, transitions, nudge, goto, save), drag live line, track drop / grade live lines, export lines | ABSENT | NOT added in this part (the core has no word-road dispatcher both faces call; adding them is new behaviour, not a copy deleted): QUEUE rows by name. |

What I will NOT duplicate:
- no note storage or clear rule in vplay.rs: `NoteState` and `clear_on` are the core's;
- no drag finish or drag note order: `perform::commit`;
- no note text: every band line is a core fn's answer; where no core fn exists (opacity step, size) the band says nothing and
  a QUEUE row names the gap;
- the selection set's clips (`set` for `audio_line`) is read from `EditorState::set` as the host's `set_clips` reads it
  (nle_face.rs:3233): a state read, named for the cloud seat (no core fn answers it).

(d) Data and locks:
- `BAND_NOTE` keeps its place and lock order: EDIT -> BAND -> BAND_NOTE (never reversed). Router depth (`face_history` under
  `edit_press`) only `try_lock`s it; the pass locks it.
- `perform::commit` takes `&mut face::State` (in `Edit`), `&mut EditorState` (in `Edit`) and `&mut NoteState` (the BAND_NOTE
  guard): all under EDIT, BAND_NOTE taken after.
- `NoteState::clear_on` takes `&mut face::State`: under EDIT in `face_walk`. `face_walk` gains its depth from its caller
  (`edit_press`: router depth, BAND_NOTE `try_lock`; `edit_key` / `edit_drag_end`: the pass, `lock`). A busy try skips the
  whole rule (the note, xform / preset and the `drag_noted` reset) and says so on the wire (`[nle] note clear skipped (busy)`).
- Today `face_history` try-locks only its read (2076); its arms (2082-2094) and the press clear (2639) call
  `band_note_clear()`, a blocking `BAND_NOTE.lock()` at router depth. After the cut the history arms write through the same
  depth rule as `clear_on` (tried at a press).
- `edit_close` (2296) resets the whole `NoteState` (`NoteState::default()`: error too), not `clear()`.
- `perform::commit` with `tc = None` reads note ticks through `note_tick(.., None)` = `view::note_ticks`, the text today's
  `finish_note(st, &view::note_ticks)` gives. Its `notes.error = None` fires only on a `drag_note_text` answer, so an older
  refusal can stand under a later finish note: the host's behaviour, kept.
- The `history` `Note.text` is `NoteState.note` (the host's `notes.note`).

(e) Cuts (each builds; each commit carries the MEASURE line):
1. **storage**: BAND_NOTE becomes `NoteState`; writers through `set` / `.error`; `clear_on` at `Road::Rest`; the kernel's own
   clears go; the paint order; error set / cleared per the table; the fixture reads the row text the way the band paints it.
2. **commit**: `release_arm` Commit through `perform::commit`; EnvDel / OpacityDel / Track / Graded through the core's notes;
   `quiet` clears; `edit_pass_plan`, marquee and size lines serial only; `drag_note_say` / `drag_refused` deleted.
3. **word notes**: audio / dur / track / lock / label / pan put the core's text on the band; opacity and size stay serial.
4. **docs**: QUEUE rows (opacity step note, the audio / lock refusal wording (`{word}: {e}` on the host), info words, word-road notes, drag live line, export lines, the info / xform /
   preset lines the kernel never stores); LEDGER SR10259 part 3; NOTES; the deleted line counts.

(f) Evidence: the x86 kernel cargo check per commit; `tests nleplan` gains a `notes` leg: a drag commit's note is the core's
(`perform::commit`'s `NoteState.note`, compared with the core run on a clone), a refusal stands on `error` until the band paints it
(the fixture has no job, so no paint) and the next acting input keeps it while it clears the note (`clear_on`), a gain word's note is `audio_line`'s. Mutation runs A and B again
(A: scrub / help_search / badge; B: TYPING, help=0), plus a notes go-red (the `clear_on` call deleted -> the leg red). Lane on the
final tip, fault families against the base, whole `./arroyo check` with UNAOS_MEDIA_VECTORS, gates.

## MEASURE

First measure `MEASURE: FAIL` (acb121c0f96fe0ded, opus): the error-line policy was not the host's (a word's `Ok` does not
clear `error` on the host; the pan word does not; the served host takes `error` after every bus message). Rewritten above: only
the host's named clearing writers clear it; the serve loop's take is copied, decided out loud. Its minor points are taken: the
Player-close reset (2296), the router-depth wording and the depth rule for `clear_on`, the `tc = None` tick text, the older
refusal under a later finish note (kept), the marquee wire text byte-identical, the audio / lock refusal wording as a QUEUE row.

Re-measure: `MEASURE: PASS` (acb121c0f96fe0ded, opus, read-only, at f92c6dbdb's text). Its points, to take in the cut:
- the take runs inside `view_band`'s EDIT `try_lock`, under the same BAND_NOTE guard `band_note_paint` reads (EDIT ->
  BAND_NOTE), so the error taken is the one painted; a busy try keeps it for the next paint;
- the take writes `[nle] error <e>` once, inside the take, not at each refusal site;
- one edge is not copied, on the record: the host also takes `error` after a message that painted no frame (`face.on`
  false), so that refusal is never shown; the kernel's stands until its next paint;
- the opacity step stays serial-only, so its `Ok` does not clear `error` as the host's 4771 does: listed with the
  opacity-step QUEUE row;
- the `notes` leg gains a paint-path assertion (the take: `error` None after, the `[nle] error <e>` wire line).
