# FOLD3 ROUND NINE (SR10222) — batch three families and four repair ports joined on the keeper line

Branch `exec-fold3-r9` cut at `bc930d641` (exec-fold3, round eight's tip; exec-fold3 itself not moved).
Host only. Written by the round nine compile fold executor, 2026-12-01.

## Join (each `git merge --no-ff`, in this order)

| # | branch | sha | regions | resolution |
|---|---|---|---|---|
| 1 | exec-rmbp-fam5edit | c919d2201 | 0 | first merge onto the base |
| 2 | exec-rmbp-fam5face | 741dc668a | 3 | LEDGER rows by SR id; L104 at word grain; tests/nle.rs tail: fam5edit's STRIASELECTMORELOCK block first, closed by its own brace, then fam5face's four blocks whole (the first keeps its leading blank line as written) |
| 3 | exec-rmbp-fam5view | 435d302b8 | 2 | LEDGER; L104 |
| 4 | exec-rmbp-fam5cli | 17bc9ed65 | 2 | LEDGER; L104 |
| 5 | exec-rmbp-portcore | b92ac6c69 | 1 | LEDGER: SR10220 moved from after SR10163 to SR id order at the table end |
| 6 | exec-rmbp-portpreview | f39851ddc | 1 | LEDGER: SR10221 likewise |
| 7 | exec-rmbp-portkeys | 629a9a569 | 1 | LEDGER: SR10218 likewise |
| 8 | exec-rmbp-porthelp | 72bbbb9ce | 1 | LEDGER: SR10219 likewise (porthelp had its one commit on bc930d641 when reached; merged) |

Join total 11 regions, the 7 famplan5 named plus the 4 port LEDGER rows. Every code meeting was git-clean
except the one planned tests/nle.rs tail. After each merge: `{ } ( ) [ ]`, `fn `, `#[test]` counts of every
touched shared .rs file equal parent1 + parent2 - base; handlers.md 119 lines, line 104 paren balance +9, one
`;;`. After the four family merges L104's sha256 prefix is 9ae142a21a6b4120, equal to famplan5's
`l104/all.composed.txt`. LEDGER: 1723 rows (1694 at the base + 25 family rows + 4 port rows); the rows after
SR10163 run SR10164 .. SR10192 (less 10168 10178 10182 10187), SR10218, SR10219, SR10220, SR10221, each 7 real
columns, no pipe inside backticks. The 5 duplicate ids (SR118 SR699 SR838 SR857 SR865) are the base's own.
No kernel file and no refused file changed (diff bc930d641..tip names none of player.rs, keymap.rs, una-abi,
xhci/mod.rs, quartzite, bandy, text.rs, audio_core, unaos/crates/kernel).

## Compile

0 compile errors on every target. One new warning kind against round eight: `constant ENTRY_ELLIPSIS is never
used` (nle_face.rs), from SR10169 STRIAELIDEFOLD itself (elide_hint now calls `view::elide`); present on
exec-rmbp-fam5face alone, not a join meeting; not repaired.

## Tests (runner scratch/fold3r9/r9.t1.sh = round eight's r8.t7.sh with this worktree's paths; `--no-fail-fast`)

Every target ran to its end: `running N` equals the count of test lines in each log (WHOLE on all seven).

| target | round eight r8.fN | round nine r9.f1 | tests run r8 -> r9 |
|---|---|---|---|
| timeline_core | 1582 passed / 15 failed | 1600 / 12 | 1597 -> 1612 |
| stria --test nle | 1321 / 43 | 1337 / 34 | 1364 -> 1371 |
| stria-view | 370 / 10 | 370 / 10 | 380 -> 380 |
| stria --lib | 288 / 7 | 296 / 5 | 295 -> 301 |
| tools/nle | 35 / 0 | 39 / 0 | 35 -> 39 |
| stria --test nle_export | 40 / 0 | 41 / 0 | 40 -> 41 |
| demux_core | 75 / 0 | 78 / 0 | 75 -> 78 |

Failing names: 75 -> 61. Every test the 25 batch three members added runs green.
After the two comment / doc commits the nle target was run again (r9.f2): 1337 / 34, the same 34 names.

### Newly green (14; exactly the four port reports' names)
- timeline_core (portcore): `striakfreeze_tests::striakfreeze_held_ticks`, `strialinkslide_linked_drag_does_not_snap_to_its_mates`, `view::striakstereowave_tests::striakstereowave_peaks_bytes_matches_finish`
- stria --test nle (portpreview): `striaslipview_slip_drag_shows_the_new_first_and_last_frame`, `striaslipviewmore_word_slip_holds_its_pair`, `striaproxyoff_esc_cancels_the_job`
- stria --test nle (portkeys): `striagainenvdrag_keys_free`, `striagainenvdrag_face_drag_and_keys`, `striakeyboardmap_refusals`
- stria --lib (portkeys): `nle_face::striasourceplay_tests::striasourceplay_alt_chords_drive_the_source_words`, `nle_face::striasourceplay_tests::striasourceplay_ruler_press_seeks_the_source`
- stria --test nle (porthelp): `striatcset_t_key_cycles_and_help_names_it`, `striasnapmore_help_names_the_key_and_n_under_help_only_dismisses`, `striakeyboardmap_dismiss_through_overlay`

### Newly red (0)
None.

### Still red (61; all in round eight's list, none touched)

**tc r8 15 r9 12**
- `editor::striaplayheadsnap_tests::striaplayheadsnap_nearest_tie_earlier_and_refusals`
- `striacommitresult_trackdup_locked_keeps_the_set`
- `striaextendripple_refusals_change_nothing`
- `striaextractxfadelocks_locked_joins_stay`
- `striaselectmarks_refusals`
- `striatoptailkeys_extend_refusals_change_nothing`
- `striatoptailkeys_extend_words_are_the_trim_ops`
- `striatoptailreverse_extend`
- `striatransitionallmore_track_label_by_kind_and_number`
- `striatrimmarks_trims_to_the_marks`
- `view::striatrackheightfit_tests::striatrackheightfit_no_measure_or_no_room_drops`
- `view::striazoomfitrulerlabels_tests::striazoomfitrulerlabels_squeezed_measured`

**nle r8 43 r9 34**
- `striaautosavecap_declined_autosave_kept_on_save`
- `striaautosavekeepread_keep_note_never_hides_an_error`
- `striabinmonitorunusedlay_click_lays_an_unused_sequence_reel`
- `striaclipdurnoteall_note_after_a_length_word`
- `striacliphealmore_face_key_and_through`
- `striaclipoffkernel_e_is_clip_off_on_the_host_keys`
- `striacropmarks_face_word_and_chords`
- `striadragnotetc_face_transition_note`
- `striadragpreviewsource_face_source_change_rebuilds_picture`
- `striadragshowncost_shown_built_once_per_change`
- `striadragshownsource_face_unload_key_replays`
- `striaentrymore_closed_entry_takes_nothing`
- `striaentryusage_bare_word_refused_with_usage`
- `striaexportqueuelist_key_skips`
- `striaextendkeys_keys_fire_the_ripple_words_and_help_names_them`
- `striafillgappartial_face_word`
- `striakdragnotes_face_trim_note`
- `striakeyslive_dump_of_a_reset_table_starts_with_reset`
- `striakeysunbind_dump_loads_back_to_the_same_table`
- `striakstackpaint_one_step_serves_note_and_badges`
- `striaktarget_face_a_steps_the_target_and_notes`
- `strianoteone_one_note_one_rule`
- `striaplayaroundmore_alt_a_fires_the_word`
- `striaplayheadsnap_face_snaps_the_playhead`
- `striaplaymarkskeys_chords_reach_the_words`
- `striarazorkernel_keys_and_help`
- `striaredosavedkey_chord_walks_forward_to_the_save`
- `striareversekeys_chord_reverses_the_run_and_help_names_it`
- `striasplitmarksnote_face_notes`
- `striatoptailkeys_keys_fire_the_words_and_help_names_them`
- `striatracklockall_key_help_and_note`
- `striatransitionkernel_edge_drag_note`
- `striatrimmarks_face_word`
- `striausedstepkeys_chords_fire_the_step_words`

**sv r8 10 r9 10**
- `striakeysunbind_tests::striakeysunbind_dump_args`
- `striaplayaround_tests::striaplayaround_do_word_and_button`
- `striaplayaroundasym_tests::striaplayaroundasym_do_token_carries_the_pair`
- `striaplayaroundfrac_tests::striaplayaroundfrac_do_token_carries_tenths`
- `striaplayaroundframes_tests::striaplayaroundframes_do_token_carries_frames`
- `striaplayaroundlen_tests::striaplayaroundlen_do_token_carries_the_seconds`
- `striaplayaroundmore_tests::striaplayaroundmore_do_length_and_key`
- `striaplayaroundtc_tests::striaplayaroundtc_do_token_carries_a_timecode`
- `striaplayaroundtoken_tests::striaplayaroundtoken_colon_pair_plays_like_the_spaced_form`
- `striaplayloop_tests::striaplayloop_witness_loop_field`

**lib r8 7 r9 5**
- `nle_face::striaentryusage_tests::striaentryusage_refusals_and_rows`
- `nle_face::striaentryusagekernel_tests::striaentryusagekernel_one_table`
- `nle_face::striamatchkeys_tests::striamatchkeys_chords_fire_match_and_match_back`
- `nle_face::striapacetail_tests::striapacetail_tail_bounded`
- `nle_face::striapacetail_tests::striapacetail_tail_drains`

**cli r8 0 r9 0**

**exp r8 0 r9 0**

**demux r8 0 r9 0**

## Repairs

None of code or test: no compile error and no newly red test. Doc items from the ROUND NINE LIST:
- handlers.md L104: the SR9082 KEYS clause named `Alt+Down` / `Alt+Up` for env- / env+ and the SR9080 KEYS
  clause named `Alt+Left` / `Alt+Right` for source stepping; after SR10218 they are `Alt+Shift+Down` /
  `Alt+Shift+Up` and `Alt+Shift+Left` / `Alt+Shift+Right`. Corrected in place (294044074); one balanced
  parenthesised pair added, balance stays +9, one `;;`, 119 lines.
- tests/nle.rs `fold3r8_played_src_reversed_rated_split_runs`: its doc line said "A reversed 2x clip" while the
  loop runs four cases; the doc now names the four (comment only).
- Carried, not edited: SR10139 renamed two tests (refused -> letterboxed), a note SR10077's row lacks; round
  eight's doc-pass commit message said one println where it added two; the three fold3r8 pin tests flip when
  Peter rules (SR10151 extract locks, the lift-marks note prefix, recover after a same-session sequence reel).
  These are recorded here and in SR10222, not by rewriting SR10077's row or a commit message.

## Not run
No kernel leg, no `./arroyo check` (the line's kernel vplay.rs does not parse; SR10217 owes it), no QEMU, no
metal, no root-workspace cargo test. demux_core links into the kernel: its kernel legs stay owed.
