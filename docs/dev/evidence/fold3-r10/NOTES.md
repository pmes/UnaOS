# FOLD3 ROUND TEN (SR10227) — the four red-sweep branches joined on the keeper line

Branch `exec-fold3-r10` cut at `59dd586e3` (exec-fold3-r9, round nine's tip; exec-fold3-r9 itself not moved).
Host only. Written by the round ten compile fold executor, 2026-12-01.

## Join (each `git merge --no-ff` with its own message body and trailer, in this order)

| # | branch | sha | merge | regions | resolution |
|---|---|---|---|---|---|
| 1 | exec-rmbp-redcore (SR10225) | 5eca4ce72 | 90b7798f9 | 0 | first merge onto the base |
| 2 | exec-rmbp-redview (SR10226) | 0e108bbef | 18e01b082 | 1 | LEDGER rows by SR id at the table end |
| 3 | exec-rmbp-redkeys (SR10223) | 646c3f919 | 8c9a4edcb | 1 | LEDGER |
| 4 | exec-rmbp-rednotes (SR10224) | b3eee7ea8 | 5181f959d | 2 | LEDGER; handlers.md line 104 at word grain (git merge-file, one word per line) |

Join total 4 regions, all doc. Every code meeting was git-clean: nle_face.rs (redview's play_tick and
render-result code, redkeys' KEYS rows, rednotes' autosave keep / save_noted / clear_note paths), tests/nle.rs
(redkeys, rednotes), timeline_core view.rs (redcore's edits, rednotes' finish_source NoSource), stria-view main.rs
(redview, rednotes). After each merge: `{ } ( ) [ ]`, `fn `, `#[test]` counts of every touched shared .rs file
equal parent1 + parent2 - base; every non-blank added line of each branch's diff is present in the tip (line 104
checked by word diff instead: redkeys' moved-chord words and rednotes' "face note, ... never over a standing
message, and a save joins it to its own note;" each present once). handlers.md 119 lines, line 104 paren balance
+9, one `;;`, after every merge. LEDGER: 1729 rows after this round's row (1724 at the base + 4 branch rows +
SR10227); the table ends SR10222, SR10223, SR10224, SR10225, SR10226, SR10227, each 7 real columns (pipes counted
outside CommonMark code spans), no pipe inside a code span. No kernel file and no refused file changed (diff
59dd586e3..tip names none of player.rs, keymap.rs, una-abi, xhci/mod.rs, quartzite, bandy, text.rs, audio_core,
unaos/crates/kernel).

The known meetings, as met:
- redcore's `no in or out mark is set` and the empty-timeline playhead-snap refusal: the four face tests named in
  the brief (striacropmarks_face_word_and_chords, striasplitmarksnote_face_notes, striatrimmarks_face_word,
  striaplayheadsnap_face_snaps_the_playhead) already asserted the new texts; all four went green at the join with no
  edit. No test asserts the old slash wording. EditError::LockedJoin: no exhaustive `match` on EditError outside
  timeline_core (the kernel's vplay.rs builds two variants, matches none), the join compiled with no edit.
- redkeys' four moved chords: stria-view's striakeysunbind_dump_args compares against `keys_dump` of the built-in
  map, not a literal list; it went green at the join with no edit. No redview or rednotes test types the old chord
  for a moved action (stria nle, lib and stria-view have no red that names one).
- redview / rednotes in nle_face.rs: separate hunks, both kept; the paths compose (the keep note rides `note`, the
  gap tick no longer writes `last_error`).
- bare `mark` (SR835): redview's lib tests and rednotes' nle test are different tests; both kept.

## Compile

0 compile errors on every target. Warning kinds identical to round nine's (ENTRY_ELLIPSIS never used, from SR10169,
still there; not repaired).

## Tests (runner scratch/fold3r10/r10.t1.sh = round nine's r9.t1.sh with this worktree's paths, plus
`stria --test media` and `stria --test audio`; `--no-fail-fast`)

Every target ran to its end: `running N` equals the count of test lines in each log (WHOLE on all nine).

| target | round nine r9.f1 | round ten r10.f1 (join) | round ten r10.f2 (after the repair) |
|---|---|---|---|
| timeline_core | 1600 passed / 12 failed | 1612 / 0 | (not rerun; no change) |
| stria --test nle | 1337 / 34 | 1365 / 7 | 1367 / 5 (1372 run, WHOLE) |
| stria-view | 370 / 10 | 380 / 0 | (not rerun; no change) |
| stria --lib | 296 / 5 | 301 / 0 | (not rerun; no change) |
| tools/nle | 39 / 0 | 39 / 0 | (not rerun; no change) |
| stria --test nle_export | 41 / 0 | 41 / 0 | (not rerun; no change) |
| demux_core | 78 / 0 | 78 / 0 | (not rerun; no change) |
| stria --test media | not run | 53 / 0 | (not rerun; no change) |
| stria --test audio | not run | 7 / 0 | (not rerun; no change) |

Tests run: nle 1371 -> 1372 (redkeys' striakeysonce_no_chord_bound_twice); every other target the same count.
The known flake nlerawexport_adopt_reel_letterboxed_raw_planar (nle_export) passed in r10.f1; the target was warm.

Failing names: 61 -> 7 at the join, 7 -> 5 after the repair.

### Newly green at the join (54; each in one branch's own report or in the join list it named)
- timeline_core (12, redcore): `editor::striaplayheadsnap_tests::striaplayheadsnap_nearest_tie_earlier_and_refusals`,
  `striacommitresult_trackdup_locked_keeps_the_set`, `striaextendripple_refusals_change_nothing`,
  `striaextractxfadelocks_locked_joins_stay`, `striaselectmarks_refusals`, `striatoptailkeys_extend_refusals_change_nothing`,
  `striatoptailkeys_extend_words_are_the_trim_ops`, `striatoptailreverse_extend`,
  `striatransitionallmore_track_label_by_kind_and_number`, `striatrimmarks_trims_to_the_marks`,
  `view::striatrackheightfit_tests::striatrackheightfit_no_measure_or_no_room_drops`,
  `view::striazoomfitrulerlabels_tests::striazoomfitrulerlabels_squeezed_measured`
- stria --test nle (27): `striaautosavecap_declined_autosave_kept_on_save`, `striaautosavekeepread_keep_note_never_hides_an_error`,
  `striabinmonitorunusedlay_click_lays_an_unused_sequence_reel`, `striacliphealmore_face_key_and_through`,
  `striaclipoffkernel_e_is_clip_off_on_the_host_keys`, `striacropmarks_face_word_and_chords` (redkeys + redcore),
  `striadragpreviewsource_face_source_change_rebuilds_picture`, `striadragshownsource_face_unload_key_replays`,
  `striaentrymore_closed_entry_takes_nothing`, `striaentryusage_bare_word_refused_with_usage`, `striaexportqueuelist_key_skips`,
  `striafillgappartial_face_word`, `striakeyslive_dump_of_a_reset_table_starts_with_reset`,
  `striakeysunbind_dump_loads_back_to_the_same_table`, `striakstackpaint_one_step_serves_note_and_badges`,
  `striaktarget_face_a_steps_the_target_and_notes`, `strianoteone_one_note_one_rule`, `striaplayaroundmore_alt_a_fires_the_word`,
  `striaplayheadsnap_face_snaps_the_playhead` (rednotes + redcore), `striaplaymarkskeys_chords_reach_the_words`,
  `striarazorkernel_keys_and_help`, `striaredosavedkey_chord_walks_forward_to_the_save`,
  `striareversekeys_chord_reverses_the_run_and_help_names_it`, `striasplitmarksnote_face_notes` (rednotes + redcore),
  `striatracklockall_key_help_and_note`, `striatrimmarks_face_word` (rednotes + redcore), `striausedstepkeys_chords_fire_the_step_words`
- stria-view (10): `striakeysunbind_tests::striakeysunbind_dump_args` (redkeys), the eight play-around / play-loop button
  tests (`striaplayaround_do_word_and_button`, `striaplayaroundasym_do_token_carries_the_pair`,
  `striaplayaroundfrac_do_token_carries_tenths`, `striaplayaroundframes_do_token_carries_frames`,
  `striaplayaroundlen_do_token_carries_the_seconds`, `striaplayaroundmore_do_length_and_key`,
  `striaplayaroundtc_do_token_carries_a_timecode`, `striaplayaroundtoken_colon_pair_plays_like_the_spaced_form`),
  `striaplayloop_tests::striaplayloop_witness_loop_field` (redview)
- stria --lib (5): `striaentryusage_refusals_and_rows`, `striaentryusagekernel_one_table` (redview),
  `striamatchkeys_chords_fire_match_and_match_back` (redkeys), `striapacetail_tail_bounded`, `striapacetail_tail_drains` (redview)

### Newly red (0)
None at the join, none after the repair.

### Repaired after the join (1 commit, 80bb77356; 2 names green)
- `striatoptailkeys_keys_fire_the_words_and_help_names_them`, `striaextendkeys_keys_fire_the_ripple_words_and_help_names_them`
  (tests/nle.rs): both seek the face to 40 for extend-out / extend-out-ripple on A[23,33)@25, but the synth fixture
  ends at 35 and `EditorState::seek` clamps to the timeline's end (NLE6), so the playhead stood at A's own out edge
  and the word was refused `no such clip`. This is the unreachable-playhead mistake redcore corrected in four
  timeline_core extend tests (`striaextend_reach`, SR10225), so the face copy follows it: new helper
  `striaextend_face_reach` adds one video track holding the fixture's loaded B 0..50 at 10 (to 60), used only for
  the cases whose playhead is past 35. No editor code changed; NLE-EXTEND-PAST-END (redcore's finding) stays owed.
  Run alone: 2 / 0.

### Still red (5; all waiting on the owner, untouched)
- `striaclipdurnoteall_note_after_a_length_word`: after an undo that restores a length the note reads
  `undo: 0 back, 1 forward`, the test wants `duration: 10 (00:00:00:10)` (rednotes C5: which line stands after an undo
  that restores a length; the joined-line build ade4021cb was reverted, ready).
- `striadragnotetc_face_transition_note`: the note reads `transition: 00:00:00:07 long`, the test wants
  `transition-out: 4 -> 7` (drag-note wording).
- `striakdragnotes_face_trim_note`: `trim: B out by -00:00:00:02` against `trim-out: 20 -> 18` (drag-note wording).
- `striatransitionkernel_edge_drag_note`: `transition: 00:00:00:07 long` against `transition: 00:00:00:07 (7 ticks)`
  (drag-note wording).
- `striadragshowncost_shown_built_once_per_change`: two builds of the drag preview after one event at tick 12, the
  test wants one (DRAG-SHOWN-TWO: does a seek rebuild the drag preview).

## Judgement calls
- The two extend key tests were in the brief's "remain red" list with an instruction to correct them if the same
  unreachable-playhead mistake was in the test; it was (the failure text is `no such clip` from a clamped playhead),
  so they were corrected the way redcore did and are no longer red.
- The reach track is added only for cases with a playhead past 35, so the top / tail / extend-in cases run on the
  fixture as written.
- stria media and audio were added to the runner (the brief names all stria targets); round nine did not run them,
  so they have no round nine count.

## ledger-check.sh (run standalone on the tip before the commit, exit 1)
The findings that name this round's rows are of the classes round nine met: `owner Stria not in orin · pi · rmbp ·
shared-gate · zenbook` once per row SR10223 .. SR10227 (the same finding stands on hundreds of earlier Stria rows),
and GATE-BRANCH `UNREGISTERED` for the four red-sweep branch refs (their tips are now reachable only from
exec-fold3-r10, which is on no track; registering them in docs/dev/exec-branches.txt is not this round's job).

## Not run
No kernel leg (`./arroyo check` not run; timeline_core and demux_core link into the kernel Player, and the line's
vplay.rs repair SR10217 is separate work), no QEMU, no metal. Host cargo only.
