# STRIAUNITEDK, part 4 (LEDGER SR10259): the kernel face adopts STRIANOSEL (SR1338, R136)

Branch `exec-striaunited-kernel` at 997e83140: the merge (no rebase, no conflict) of origin/exec-rmbp-strianosel 6c5b1b124
onto 0ba5ba363. Line numbers are vplay.rs at 997e83140. Read first: the cloud seat's
docs/dev/evidence/wave36-seat/strianosel/kernel-retarget.md (what replaces what), nosel-table.md (198 rows),
changed-expectations.md. Premise: vplay.rs is only a caller. The kernel's re-targeting (a clip chosen for the word before
`EditorState::verb`) is a second copy of a rule the core now owns (`EditorState::verb` -> `nosel`): it is deleted and the
kernel calls the core. Peter's ruling (R136, "whatever others do on nothing selected") changes behaviour on UnaOS: with
nothing selected the kind-2 words refuse `<word>: no such clip; select the clip it acts on`.

## ALIGN

(a) CODEX handler: **Stria** (A/V, docs/CODEX.md:41); the editor face is Stria's, ONE app (R104). Seam `shared-core`.

(b) Capability: "which clip or tracks an editor word acts on when nothing is selected". The ONE `no_std` core is
**`unaos/libs/media/timeline_core`**: `editor::{NOSEL, nosel_kind, NoSel, CutForm, Aim, Why, Acted}`,
`EditorState::{verb (-> nosel), cut_tracks, acting_clip, acting, acted}`, `schedule::top_in`,
`face::notes::{clip_words, acted_tail, needs_selection_note, nothing_to_cut_note}`, `editor::refusal_note` (now says what a
kind-1 / kind-2 refusal needs). Callers: the host face (adopted by the cloud seat in SR1338, G1 / G2) and the kernel
Player's EDL mode, vplay.rs (this part changes only this caller and its fixture). Nothing moves into the core; nothing in the
core or the host is edited. ONEFACE guards `acting_clip`, `cut_tracks`, `nosel_kind`, `NOSEL`: the kernel declares none.

(c) What the kernel holds today, and what each becomes:

| kernel today (997e83140) | becomes |
|---|---|
| `edit_word_road`'s pre-select (2275-2283): unless `edit_undo_word(verb)`, `top = edit_pan_target(..).unwrap_or_else(mute/solo -> flag_target, else edit_target).or_else(clip-off -> off_clip)`; `Some` -> `st.select(t, i)`, `None` -> `st.gap_select(verb, at)` | DELETED. The word goes to `edit_word` -> `EditorState::verb` with the selection as the person left it; `nosel` answers kinds 1 / 2 / 3 / track. The `edit_undo_word` gate goes with it. |
| `st.gap_select(verb, at)` (2281) | the deselect goes (a nothing-selected word resolves or refuses by itself). The dur half stays until NOSEL-TRANSITION (the cloud seat's): with nothing selected, a word of the core's Transition kind (`nosel_kind(verb) == Some(NoSel::Transition)`, no word test restated: `gap_select` itself acts only for `dur-` / `dur+`) and no clip shown at the playhead (`shown_clip`, the schedule's own winner), `st.gap_select(verb, at)` picks the fade to black over the playhead, as today. NAMED CHANGE: `dur-` / `dur+` over a SHOWN clip with nothing selected used to act on the shown clip the pre-select chose; now it is the core's Transition kind (unchanged rule: it refuses with nothing selected). Owed with NOSEL-TRANSITION, not decided here. |
| `edit_undo_word` (3415) | DELETED (its only caller is the pre-select). |
| `flag_target` (3576) | DELETED: `mute` / `solo` are the core's Track kind (T2: the `target` track, else the highest track holding a clip under the playhead, video first). The ONE behaviour difference, accepted by the seat: V2 shown and V1 already muted, `Q` now mutes V2 (flag_target unmuted V1). |
| `edit_target` (3599) | DELETED: `gain-` / `gain+` / `track-gain-` / `track-gain+` are the core's Attr(Audio) / Track(Audio) kinds through `acting_clip`. |
| `edit_pan_target` (5616) | DELETED: the pan words are Attr(Audio). |
| `off_clip` (5711) | DELETED: `acting_clip`'s pass two (the highest target track's clip under the playhead, off or on a muted track) serves `clip-off` and every kind-3 word. |
| `shown_clip` (3216) | KEPT for `present_policy` (3227: the presented frame's size policy, not an edit target) and the dur half above; its doc comment and the tail-block comments that name the deleted fns are corrected. |
| `edit_size_note` (3183, serial), `edit_opacity_note` (4444, serial) read `st.selected()` | read `st.acting()` (the selected clip, else the acted one), as the host's G1 reads it. |
| `edit_audio_note` (3608) reads `st.selection` | the clip from `st.acting()`; the serial line's track / clip indices from the selection, else `st.acted()`'s `Acted::Clip { at }` (a read of the core's record, no rule); the band line `audio_line(word, &clip, &set)` as now. |
| `edit_pan_note`, `laid_note` (`edit_note`), `edit_label_note` | unchanged: the core's `pan_note`, `laid_line`, `label_note` read `acting()` themselves (SR1338). |
| no tail today | after a word that answered `Ok` (changed or not), the host's G1 composition: `t = face::notes::acted_tail(st)`; when not empty the band note becomes `<note or the word><t>` (nle_face.rs Face::verb and the key road's `Route::Editor` arm). One helper `acted_tail_note(st, verb)` called in both `Some(Ok(()))` arms after the note fns (after `laid_note` on the changed arm). A refusal gets no tail (the core's refusal_note is the text). |
| `edit_refused` (5363): `refusal_note(verb, &why)` | unchanged; with nosel it now reads `<word>: no such clip; select the clip it acts on` for a kind-2 word and the nothing-to-cut text for a kind-1 word (the core's). |

What I will NOT duplicate: no word -> kind table, no clip pick, no track pick, no cut-track rule, no note text in vplay.rs.
The `<note><tail>` composition is the host's inline code (no core fn composes it): named as a QUEUE row for the cloud seat
(NLE-NOSEL-TAIL-COMPOSE: both faces append `acted_tail` by hand).

(d) Data and locks: all of it under the EDIT lock `edit_word_road` already holds; `BAND_NOTE` taken after EDIT (order EDIT ->
BAND -> BAND_NOTE unchanged). `Acted` is the core's session state inside `EditorState`. No new static, no new lock.

(e) Fixtures (every existing kernel leg that relied on the pre-select is re-stated):
- `tests nleplan` (vplay.rs): help, seek (`m`: Same), shuttle, scrub, point (selects explicitly), entry (selects (0,0) before
  `split`), history, badge: no pre-select reliance. NOTES leg (9): `v` ran on whatever the entry leg left selected; it now
  deselects first and wants `audio_line("gain-", acting, set) + acted_tail` (`gain -1.0 dB on A1 clip 1`). The `l` after it
  still clears that note (`clear_on`).
- NEW leg (10) `nosel`, on the nleplan EDL after the notes leg, nothing selected (`deselect`), playhead at tick 100 (inside
  V1's and A1's clips; the entry leg's split is at 20). Each want is read from the core BEFORE the key, never written by hand:
  (i) KIND 1: `s` (split) acts: `want = st.cut_tracks()` before; after, clips == before + want.len(), `acted() == Some(Cut {
  tracks: want, skipped: [] })`, nothing selected;
  (ii) KIND 2: `]` refuses: timeline unchanged, band error == `refusal_note("]", &NoClip)` and == `needs_selection_note("]")`;
  (iii) KIND 3: `v` (gain-): `p = st.acting_clip(NoSel::Attr(Aim::Audio))` before; after, that clip's gain is one step down,
  nothing selected, `acted_tail(st)` == ` on <clip_words(p)>` (not empty), band note == `audio_line("gain-", acting, set) +
  tail`;
  (iv) T2, last (after the badge leg): the leg writes a second EDL at the same path (V1 and V2 each holding a clip over tick
  10, V1 muted) and seeds `Edit.st` from it; `Q` mutes V2 and leaves V1 muted (flag_target would have unmuted V1).
  Wire: `[nleplan] nosel cut: ... need: ... attr: ... mute: ...`, verdict field `nosel=`.
- GO-REDS (QEMU, scratch copies, restored byte-identical): N1 = the deleted pre-select block put back verbatim (with its
  five fns): (i) red (a selection: `acted` None), (ii) red (`]` acts on the shown clip), (iii) red (no tail), (iv) red
  (flag_target unmutes V1). N2 = the `acted_tail_note` calls removed: (iii) red, and the notes leg (9) with it (its want carries the tail).
- `tests nle` (player.rs, GUARDED, not edited): keys_leg types `s ] u` with nothing selected. Under R136 `]` refuses, `u`
  undoes the split: `edits=1/3`, `keys=FAIL`. The restatement, for Peter's approval, verbatim:
  - before (player.rs:1664-1666):
    ```
            for (k, w) in [b's', b']', b'u'].into_iter().zip(want.iter()) {
                super::edit_post(crate::pal::Event::Key(k));
                super::edit_pass();
    ```
  - after:
    ```
            for (k, w) in [b's', b']', b'u'].into_iter().zip(want.iter()) {
                if k == b']' {
                    let _ = vplay::edit_select_at(&path, 0, 8); // R136 (STRIANOSEL SR1338): `]` needs the clip chosen; the right half, as the old pre-select chose it
                }
                super::edit_post(crate::pal::Event::Key(k));
                super::edit_pass();
    ```
  - vplay.rs gains the fixture door it calls now (unused until then): `pub fn edit_select_at(path: &str, t: usize, at: i64)
    -> bool` = under EDIT, `e.path == path` and `e.st.select_at(t, at).is_ok()`, `BAND_DIRTY` set. The leg's other checks
    (`u` back to `split`, `f` on the selected half's reel NLEFXA, KEY_EDL, KEY_VIEW_KAT) are unchanged by it.
  Until approved the runs show `keys=FAIL` with this cause; it is not a regression in the lane comparison (coordinator).
- `tests nle` drag leg: its presses select (a click), no reliance.

(f) Shape of the cut: ONE commit (the deletion, the note reads, the tail helper, the fixture door, the nleplan legs); its body
names the deleted line counts. Shown by compile (x86 kernel check) before the run set; the run set is shared with part 5.

## MEASURE

`MEASURE: PASS` (measurer a99cb4e9bb60f342d, opus, read-only, at cc9225181). Its non-blocking notes, taken: (1) `@` (`seqrate`,
handled in the kernel's `edit_word`) loses the pre-selected shown clip and refuses NoClip with nothing selected (as the host):
named in the commit body; (2) the dur gate reads `nosel_kind(verb) == Some(NoSel::Transition)`, no word test; (3) leg (iii)'s
want is the core's answer on a clone (`nosel_want`: the timeline, the note, the tail), leg (iv)'s track is
`acting_clip(NoSel::Track(Aim::Either))` read before `Q`; (4) N2 reds the notes leg too (text above); (5) `edit_select_at` is
`pub` in the `pub mod vplay`, reachable, so no dead-code warning: kept now, as the coordinator asked.
