# STRIANOSEL (SR1338): every changed test expectation, before / after (from `git diff -U0` against 3644fd3ee)

Classes: K1 = kind-1 'nothing to cut' refusal text; K2 = kind-2 refusal text (`...; select the clip it acts on`); K3 = a kind-3 word with
nothing selected now acts on the clip under the playhead (R136), the test then undoes it where the rest of the test expects the
timeline as it was; TR = a track word takes the track of the clip under the playhead (T2); TAIL = the note names the acted clip.
No other expectation changed; no test was removed. vessels/stria-view/src/main.rs: test expectations only (seat's grant).

Total: 80 changed lines in 67 existing tests.

1. [K3] `unaos/libs/media/timeline_core/src/editor.rs:793` `gain_words_step_set_and_refuse_through_one_commit`
   - before: `assert_eq!(st.verb("gain+"), Some(Err(EditError::NoClip)));`
   - after:  `assert_eq!(st.verb("gain+"), Some(Ok(())), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); assert!(st.undo());`
2. [K3] `unaos/libs/media/timeline_core/src/editor.rs:1226` `striamultiselect_gain_refused_whole`
   - before: `assert_eq!(st.verb("gain+"), Some(Err(EditError::NoClip)));`
   - after:  `assert_eq!(st.verb("gain+"), Some(Ok(())), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); assert!(st.undo());`
3. [K3] `unaos/libs/media/timeline_core/src/editor.rs:1640` `striatrackgain_verb_refusals`
   - before: `assert_eq!(none.verb("track-gain -6"), Some(Err(EditError::NoTrack)));`
   - after:  `assert_eq!(none.verb("track-gain -6"), Some(Ok(())), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); assert!(none.undo());`
4. [TR] `unaos/libs/media/timeline_core/src/editor.rs:1641` `striatrackgain_verb_refusals`
   - before: `assert_eq!(none.verb("track-gain"), Some(Err(EditError::NoTrack)));`
   - after:  `assert_eq!(none.verb("track-gain"), Some(Ok(())), "R136 (STRIANOSEL SR1338): bare track-gain takes the track of the clip under the playhead"); while none.undo() {}`
5. [K3] `unaos/libs/media/timeline_core/src/editor.rs:2341` `striacropface_steps_and_clear_over_the_set_one_commit`
   - before: `assert_eq!(st.verb("crop-t+"), Some(Err(EditError::NoClip)));`
   - after:  `assert_eq!(st.verb("crop-t+"), Some(Ok(())), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); assert!(st.undo());`
6. [K3] `unaos/libs/media/timeline_core/src/editor.rs:2854` `striatrackgainstep_refusals`
   - before: `assert_eq!(none.verb("track-gain-"), Some(Err(EditError::NoTrack)));`
   - after:  `assert_eq!(none.verb("track-gain-"), Some(Ok(())), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); assert!(none.undo());`
7. [K3] `unaos/libs/media/timeline_core/src/editor.rs:2855` `striatrackgainstep_refusals`
   - before: `assert_eq!(none.verb("track-gain+"), Some(Err(EditError::NoTrack)));`
   - after:  `assert_eq!(none.verb("track-gain+"), Some(Ok(())), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); assert!(none.undo());`
8. [TR] `unaos/libs/media/timeline_core/src/editor.rs:3629` `striatrackgainkeysnext_channel_refusals`
   - before: `assert_eq!(st.verb("mute"), Some(Err(EditError::NoTrack)), "bare: SR837's word, nothing selected");`
   - after:  `assert_eq!(st.verb("mute"), Some(Ok(())), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); assert!(st.undo());`
9. [K3] `unaos/libs/media/timeline_core/src/editor.rs:5130` `striagainenvelope_refusals`
   - before: `assert_eq!(st.verb("env"), Some(Err(EditError::NoClip)));`
   - after:  `assert_eq!(st.verb("env"), Some(Ok(())), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); assert!(st.undo());`
10. [K3] `unaos/libs/media/timeline_core/src/editor.rs:8354` `striafadeboth_refused_whole_and_bare_clears`
   - before: `assert_eq!(st.verb("fade-both 2"), Some(Err(EditError::NoClip)));`
   - after:  `assert_eq!(st.verb("fade-both 2"), Some(Ok(())), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); assert!(st.undo());`
11. [K3] `unaos/libs/media/timeline_core/src/editor.rs:8355` `striafadeboth_refused_whole_and_bare_clears`
   - before: `assert_eq!(st.verb("fade-both"), Some(Err(EditError::NoClip)));`
   - after:  `assert_eq!(st.verb("fade-both"), Some(Ok(())), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); assert!(st.undo());`
12. [K3] `unaos/libs/media/timeline_core/src/lib.rs:5279` `striaspeedreverse_editor_word_is_one_undo_step_and_trims_refuse`
   - before: `assert_eq!(st.verb("reverse"), Some(Err(EditError::NoClip)));`
   - after:  `assert_eq!(st.verb("reverse"), Some(Ok(())), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); assert!(st.undo());`
13. [TR] `unaos/libs/media/timeline_core/tests/edl.rs:975` `striatracklock_word_and_guard`
   - before: `assert_eq!(st.verb("track-lock"), Some(Err(EditError::NoTrack)), "nothing selected");`
   - after:  `assert_eq!(st.verb("track-lock"), Some(Ok(())), "R136 (STRIANOSEL SR1338): nothing selected, the track of the clip under the playhead"); assert!(st.undo()); // STRIANOSEL (SR1338)`
14. [TR] `unaos/libs/media/timeline_core/tests/edl.rs:1064` `striatracklockall_all_none_others`
   - before: `assert_eq!(st.verb("track-lock others"), Some(Err(EditError::NoTrack)), "nothing selected");`
   - after:  `assert_eq!(st.verb("track-lock others"), Some(Ok(())), "R136 (STRIANOSEL SR1338): nothing selected, every track but the one under the playhead"); assert!(st.undo()); // STRIANOSEL (SR1338)`
15. [K3] `unaos/libs/media/timeline_core/tests/mix.rs:418` `striapan_verb_one_undo_step_and_refusals`
   - before: `assert_eq!(st.verb("pan 0.5"), Some(Err(EditError::NoClip)));`
   - after:  `{ let d = st.undo_depth(); assert_eq!(st.verb("pan 0.5"), Some(Ok(())), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); if st.undo_depth() > d { assert!(st.undo()); } } // STRIANOSEL (SR1338)`
16. [K3] `unaos/libs/media/timeline_core/tests/mix.rs:472` `striapanface_step_words_on_the_eighth_grid`
   - before: `assert_eq!(st.verb(w), Some(Err(EditError::NoClip)), "{w}");`
   - after:  `{ let d = st.undo_depth(); assert_eq!(st.verb(w), Some(Ok(())), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); if st.undo_depth() > d { assert!(st.undo()); } } // STRIANOSEL (SR1338)`
17. [K3] `unaos/libs/media/timeline_core/tests/mix.rs:703` `striapanautomation_words_one_undo_step_and_refusals`
   - before: `assert_eq!(st.verb("pan-key"), Some(Err(EditError::NoClip)));`
   - after:  `{ let d = st.undo_depth(); assert_eq!(st.verb("pan-key"), Some(Ok(())), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); if st.undo_depth() > d { assert!(st.undo()); } } // STRIANOSEL (SR1338)`
18. [K3] `unaos/libs/media/timeline_core/tests/ops.rs:976` `striaopacity_opacity_word_is_one_undo_step`
   - before: `assert_eq!(st.verb("opacity 50"), Some(Err(EditError::NoClip)), "nothing selected");`
   - after:  `{ let d = st.undo_depth(); assert_eq!(st.verb("opacity 50"), Some(Ok(())), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); if st.undo_depth() > d { assert!(st.undo()); } } // STRIANOSEL (SR1338)`
19. [K3] `unaos/libs/media/timeline_core/tests/ops.rs:1359` `striaopacityface_step_words_clamp_and_commit_once`
   - before: `assert_eq!(st.verb("opacity-"), Some(Err(EditError::NoClip)), "nothing selected");`
   - after:  `{ let d = st.undo_depth(); assert_eq!(st.verb("opacity-"), Some(Ok(())), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); if st.undo_depth() > d { assert!(st.undo()); } } // STRIANOSEL (SR1338)`
20. [K3] `unaos/libs/media/timeline_core/tests/ops.rs:1449` `striagradeface_step_words_one_commit_each`
   - before: `assert_eq!(st.verb("bright+"), Some(Err(EditError::NoClip)));`
   - after:  `{ let d = st.undo_depth(); assert_eq!(st.verb("bright+"), Some(Ok(())), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); if st.undo_depth() > d { assert!(st.undo()); } } // STRIANOSEL (SR1338)`
21. [K3] `unaos/libs/media/timeline_core/tests/ops.rs:3663` `striaxformkeys_key_words_one_undo_step_each`
   - before: `assert_eq!(st.verb("pip key"), Some(Err(EditError::NoClip)));`
   - after:  `{ let d = st.undo_depth(); assert_eq!(st.verb("pip key"), Some(Ok(())), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); if st.undo_depth() > d { assert!(st.undo()); } } // STRIANOSEL (SR1338)`
22. [K3] `unaos/libs/media/timeline_core/tests/ops.rs:3731` `striaopacitykeys_words_are_one_undo_step`
   - before: `assert_eq!(st.verb("opacity-key 50"), Some(Err(EditError::NoClip)), "nothing selected");`
   - after:  `{ let d = st.undo_depth(); assert_eq!(st.verb("opacity-key 50"), Some(Ok(())), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); if st.undo_depth() > d { assert!(st.undo()); } } // STRIANOSEL (SR1338)`
23. [K3] `unaos/libs/media/timeline_core/tests/ops.rs:4370` `striakpointnav_kernel_road`
   - before: `assert_eq!(st.verb("point next"), Some(Err(EditError::NoClip)), "no clip shown at the playhead");`
   - after:  `assert_eq!(st.verb("point next"), Some(Err(EditError::NoPoint)), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead: it has no point that way"); // STRIANOSEL (SR1338)`
24. [K3] `unaos/libs/media/timeline_core/tests/ops.rs:4505` `striaclipdisable_toggle_is_one_commit`
   - before: `assert_eq!(st.verb("clip-off"), Some(Err(EditError::NoClip)), "nothing selected");`
   - after:  `{ let d = st.undo_depth(); assert_eq!(st.verb("clip-off"), Some(Ok(())), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); if st.undo_depth() > d { assert!(st.undo()); } } // STRIANOSEL (SR1338)`
25. [K3] `unaos/libs/media/timeline_core/tests/ops.rs:4718` `striacliplabel_word_one_commit_and_cycle`
   - before: `assert_eq!(st.verb("label red"), Some(Err(EditError::NoClip)), "nothing selected");`
   - after:  `{ let d = st.undo_depth(); assert_eq!(st.verb("label red"), Some(Ok(())), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); if st.undo_depth() > d { assert!(st.undo()); } } // STRIANOSEL (SR1338)`
26. [K3] `unaos/libs/media/timeline_core/tests/ops.rs:5481` `striacliplabelkernel_bare_label_note_as_the_player_reads_it`
   - before: `assert_eq!(st.verb("label"), Some(Err(EditError::NoClip)));`
   - after:  `{ let d = st.undo_depth(); assert_eq!(st.verb("label"), Some(Ok(())), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); if st.undo_depth() > d { assert!(st.undo()); } } // STRIANOSEL (SR1338)`
27. [K3] `unaos/libs/media/timeline_core/tests/ops.rs:5644` `striaclipoffkernel_edits_counts_the_undo_road`
   - before: `assert!(matches!(st.verb("clip-off"), Some(Err(EditError::NoClip))), "no selection: refused");`
   - after:  `assert_eq!(st.verb("delete"), Some(Err(EditError::NoClip)), "no selection: refused (R136, STRIANOSEL SR1338: clip-off now acts on the clip under the playhead, so the refused word is a kind-2 word)"); // STRIANOSEL (SR1338)`
28. [K2] `handlers/stria/src/nle_face.rs:1082` `nle2c_set_move_refused_leaves_state`
   - before: `assert_eq!(face.notes.error.take().as_deref(), Some("nudge: no such clip"));`
   - after:  `assert_eq!(face.notes.error.take().as_deref(), Some("nudge: no such clip; select the clip it acts on")); // STRIANOSEL (SR1338, G2): a kind-2 refusal says what it needs`
29. [K3] `handlers/stria/tests/nle.rs:1077` `nlesizepolicyui_refuses_an_unknown_reel_and_an_unknown_policy_by_name`
   - before: `assert_eq!(st.verb("size"), Some(Err(EditError::NoClip)), "a bare size cycles the selected clip's reel");`
   - after:  `assert_eq!(st.verb("size"), Some(Ok(())), "R136 (STRIANOSEL SR1338): a bare size with nothing selected cycles the reel of the clip under the playhead"); assert_eq!(st.verb("undo"), Some(Ok(())));`
30. [K3] `handlers/stria/tests/nle.rs:1093` `nlesizepolicyui_face_size_button_cycles_through_the_verb`
   - before: `assert_eq!(face.notes.error.take().as_deref(), Some("size: no such clip"));`
   - after:  `assert!(face.notes.error.take().is_none() && face.state.acted().is_some(), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); assert!(face.verb("undo"));`
31. [K2] `handlers/stria/tests/nle.rs:2097` `nle3eslipface_no_selection_names_the_refusal`
   - before: `assert_eq!(face.notes.error.take(), Some(format!("{v}: {}", EditError::NoClip)));`
   - after:  `assert_eq!(face.notes.error.take(), Some(timeline_core::face::notes::needs_selection_note(v))); // STRIANOSEL (SR1338)`
32. [K3] `handlers/stria/tests/nle.rs:4061` `striaclipgainface_gain_absolute_and_out_of_range_refused_by_name`
   - before: `assert_eq!(face.notes.error.take(), Some(format!("gain+: {}", timeline_core::EditError::NoClip)));`
   - after:  `assert!(face.notes.error.take().is_none() && face.state.acted().is_some(), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead");`
33. [TR] `handlers/stria/tests/nle.rs:4210` `striatrackmutesolo_face_mute_then_undo`
   - before: `assert_eq!(face.notes.error.take(), Some(format!("mute: {}", timeline_core::EditError::NoTrack)));`
   - after:  `assert!(face.notes.error.take().is_none() && face.state.acted().is_some(), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); assert!(face.verb("undo"));`
34. [K2] `handlers/stria/tests/nle.rs:4674` `striarolledit_refusals_read_on_the_message_row`
   - before: `assert_eq!(face.notes.error.take(), Some(format!("roll+: {}", EditError::NoClip)));`
   - after:  `assert_eq!(face.notes.error.take(), Some(timeline_core::face::notes::needs_selection_note("roll+"))); // STRIANOSEL (SR1338)`
35. [K2] `handlers/stria/tests/nle.rs:4677` `striarolledit_refusals_read_on_the_message_row`
   - before: `assert_eq!(face.notes.error.take(), Some(format!("roll+: {}", EditError::NoClip)));`
   - after:  `assert_eq!(face.notes.error.take(), Some(timeline_core::face::notes::needs_selection_note("roll+"))); // STRIANOSEL (SR1338)`
36. [K2] `handlers/stria/tests/nle.rs:5031` `striacopypaste_face_refusals_name_the_error`
   - before: `assert_eq!(face.notes.error.take(), Some(format!("copy: {}", EditError::NoClip)));`
   - after:  `assert_eq!(face.notes.error.take(), Some(timeline_core::face::notes::needs_selection_note("copy"))); // STRIANOSEL (SR1338)`
37. [K2] `handlers/stria/tests/nle.rs:5098` `strianudge_shift_arrows_step_ten_through_one_commit`
   - before: `assert_eq!(f.notes.error.take().as_deref(), Some("nudge: no such clip"));`
   - after:  `assert_eq!(f.notes.error.take().as_deref(), Some("nudge: no such clip; select the clip it acts on")); // STRIANOSEL (SR1338, G2)`
38. [K3] `handlers/stria/tests/nle.rs:5467` `striatrackgain_face_word_and_refusal`
   - before: `assert_eq!(face.notes.error.take(), Some(format!("track-gain -6: {}", EditError::NoTrack)));`
   - after:  `assert!(face.notes.error.take().is_none() && face.state.acted().is_some(), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); assert!(face.verb("undo"));`
39. [K2] `handlers/stria/tests/nle.rs:5596` `striacliplink_face_link_word`
   - before: `assert_eq!(face.notes.error.take().as_deref(), Some("link: no such clip"), "nothing selected, on the message row");`
   - after:  `assert_eq!(face.notes.error.take().as_deref(), Some(timeline_core::face::notes::needs_selection_note("link").as_str()), "nothing selected, on the message row"); // STRIANOSEL (SR1338)`
40. [K3] `handlers/stria/tests/nle.rs:5821` `striapanface_face_words_read_the_pan`
   - before: `assert_eq!(face.notes.error.take(), Some(format!("pan: {}", EditError::NoClip)));`
   - after:  `assert!(face.notes.error.take().is_none() && face.state.acted().is_some(), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); assert!(face.verb("undo"));`
41. [K2] `handlers/stria/tests/nle.rs:6074` `striatrackreorder_refusals_name_the_reason`
   - before: `assert_eq!(face.notes.error.take(), Some(format!("track-down: {}", EditError::NoClip)));`
   - after:  `assert_eq!(face.notes.error.take(), Some(timeline_core::face::notes::needs_selection_note("track-down"))); // STRIANOSEL (SR1338)`
42. [K3] `handlers/stria/tests/nle.rs:6413` `striaopacityface_face_buttons_step_and_name_the_percent`
   - before: `assert_eq!(face.notes.error.take(), Some(format!("opacity: {}", EditError::NoClip)), "nothing selected");`
   - after:  `assert!(face.notes.error.take().is_none() && face.state.acted().is_some(), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); assert!(face.verb("undo"));`
43. [K3] `handlers/stria/tests/nle.rs:6799` `striagradeface_verbs_before_help`
   - before: `assert_eq!(face.notes.error.take(), Some(format!("{v}: {}", EditError::NoClip)));`
   - after:  `assert!(face.notes.error.take().is_none() && face.state.acted().is_some(), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); assert!(face.verb("undo"));`
44. [K3] `handlers/stria/tests/nle.rs:7941` `striatrackgainstep_face_steps_and_line`
   - before: `assert_eq!(face.notes.error.take(), Some(format!("track-gain-: {}", EditError::NoTrack)));`
   - after:  `assert!(face.notes.error.take().is_none() && face.state.acted().is_some(), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); assert!(face.verb("undo"));`
45. [K3] `handlers/stria/tests/nle.rs:8981` `striatrackgainkeys_keys_drive_the_audio_words`
   - before: `assert_eq!(face.notes.error.take(), Some(format!("gain-: {}", EditError::NoClip)));`
   - after:  `assert!(face.notes.error.take().is_none() && face.state.acted().is_some(), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); assert!(face.verb("undo"));`
46. [TR] `handlers/stria/tests/nle.rs:8983` `striatrackgainkeys_keys_drive_the_audio_words`
   - before: `assert_eq!(face.notes.error.take(), Some(format!("mute: {}", EditError::NoTrack)));`
   - after:  `assert!(face.notes.error.take().is_none() && face.state.acted().is_some(), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead");`
47. [K3] `handlers/stria/tests/nle.rs:10108` `striagrademore_digit_keys_step_the_grade`
   - before: `assert_eq!(face.notes.error.take(), Some(format!("bright+: {}", EditError::NoClip)));`
   - after:  `assert!(face.notes.error.take().is_none() && face.state.acted().is_some(), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); assert!(face.verb("undo"));`
48. [K3] `handlers/stria/tests/nle.rs:11992` `striaopacitynext_step_note_is_not_an_error`
   - before: `assert!(face.notes.error.take().is_some_and(|e| e.starts_with("opacity: ")), "nothing selected: a refusal");`
   - after:  `assert!(face.notes.error.take().is_none() && face.state.acted().is_some(), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead");`
49. [TAIL] `handlers/stria/tests/nle.rs:11993` `striaopacitynext_step_note_is_not_an_error`
   - before: `assert_eq!(face.notes.note, None);`
   - after:  `assert_eq!(face.notes.note.take().as_deref(), Some("opacity: 100 % on V1 clip 1"), "R136 (STRIANOSEL SR1338): the note names the clip");`
50. [K3] `handlers/stria/tests/nle.rs:12244` `striapannext_note_reads_after_last_error`
   - before: `assert_eq!((face.notes.note.clone(), face.notes.error.take()), (None, Some(format!("pan: {}", EditError::NoClip))), "a refusal: no note");`
   - after:  `assert!(face.notes.error.take().is_none() && face.state.acted().is_some(), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); assert!(face.verb("undo"));`
51. [K2] `handlers/stria/tests/nle.rs:12910` `strialinkautothree_keys_drive_the_link_words`
   - before: `assert_eq!(face.notes.error.take().as_deref(), Some("link: no such clip"), "nothing selected, on the message row");`
   - after:  `assert_eq!(face.notes.error.take().as_deref(), Some(timeline_core::face::notes::needs_selection_note("link").as_str()), "nothing selected, on the message row"); // STRIANOSEL (SR1338)`
52. [K3] `handlers/stria/tests/nle.rs:13578` `striapanautomation_face_words_set_and_clear_a_point`
   - before: `assert!(face.notes.error.take().is_some(), "nothing selected: refused");`
   - after:  `assert!(face.notes.error.take().is_none() && face.state.acted().is_some(), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); assert!(face.verb("undo"));`
53. [K3] `handlers/stria/tests/nle.rs:17442` `striakbandrefusal_face_refusal_is_refusal_note`
   - before: `for w in ["size", "delete"] {`
   - after:  `for w in ["delete"] { // STRIANOSEL (SR1338): size, a kind-3 word, acts on the clip under the playhead (below)`
54. [K3] `handlers/stria/tests/nle.rs:17447` `striakbandrefusal_face_refusal_is_refusal_note`
   - before: `assert_eq!(face.notes.error.take().as_deref(), Some("size: no such clip"));`
   - after:  `assert!(face.notes.error.take().is_none() && face.state.acted().is_some(), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead");`
55. [K3] `handlers/stria/tests/nle.rs:18115` `striapankeynote_face_pan_key_words_leave_the_note`
   - before: `assert_eq!((face.notes.note.clone(), face.notes.error.take()), (None, Some(format!("pan: {}", EditError::NoClip))), "a refusal: no note");`
   - after:  `assert!(face.notes.error.take().is_none() && face.state.acted().is_some(), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead");`
56. [K3] `handlers/stria/tests/nle.rs:19508` `striaclipdisable_face_word`
   - before: `assert!(face.notes.error.take().is_some(), "nothing selected: a refusal");`
   - after:  `assert!(face.notes.error.take().is_none() && face.state.acted().is_some(), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); assert!(face.verb("undo"));`
57. [K2] `handlers/stria/tests/nle.rs:19795` `striaclipdup_face_refusals_name_the_error`
   - before: `assert_eq!(face.notes.error.take(), Some(format!("dup: {}", EditError::NoClip)));`
   - after:  `assert_eq!(face.notes.error.take(), Some(timeline_core::face::notes::needs_selection_note("dup"))); // STRIANOSEL (SR1338)`
58. [K1] `handlers/stria/tests/nle.rs:19857` `striatoptail_face_words_and_refusal`
   - before: `assert_eq!(face.notes.error.take(), Some(format!("{w}: {}", timeline_core::EditError::NoClip)));`
   - after:  `assert_eq!(face.notes.error.take(), Some(timeline_core::face::notes::nothing_to_cut_note(w))); // STRIANOSEL (SR1338)`
59. [TR] `handlers/stria/tests/nle.rs:20191` `striatracklockall_key_help_and_note`
   - before: `assert_eq!(face.notes.error.take().as_deref(), Some("track-lock: no such track"));`
   - after:  `assert_eq!(face.notes.error.take(), None, "R136 (STRIANOSEL SR1338): nothing selected, the track of the clip under the playhead");`
60. [TR] `handlers/stria/tests/nle.rs:20192` `striatracklockall_key_help_and_note`
   - before: `assert_eq!(face.notes.note, None);`
   - after:  `assert_eq!(face.notes.note.as_deref(), Some("track-lock: A1 locked"), "R136 (STRIANOSEL SR1338): every track but the one under the playhead (V1) locked");`
61. [K2] `handlers/stria/tests/nle.rs:20451` `striatoptailkeys_keys_fire_the_words_and_help_names_them`
   - before: `assert_eq!(face.notes.error.take(), Some(format!("extend-in: {}", timeline_core::EditError::NoClip)));`
   - after:  `assert_eq!(face.notes.error.take(), Some(timeline_core::face::notes::needs_selection_note("extend-in"))); // STRIANOSEL (SR1338)`
62. [K2] `handlers/stria/tests/nle.rs:21467` `striaextendkeys_keys_fire_the_ripple_words_and_help_names_them`
   - before: `assert_eq!(face.notes.error.take(), Some(format!("extend-in-ripple: {}", timeline_core::EditError::NoClip)));`
   - after:  `assert_eq!(face.notes.error.take(), Some(timeline_core::face::notes::needs_selection_note("extend-in-ripple"))); // STRIANOSEL (SR1338)`
63. [K2] `handlers/stria/tests/nle.rs:22770` `striamovetracks_words_before_help`
   - before: `assert_eq!(face.notes.error.take(), Some(format!("{v}: {}", timeline_core::EditError::NoClip)));`
   - after:  `assert_eq!(face.notes.error.take(), Some(timeline_core::face::notes::needs_selection_note(v))); // STRIANOSEL (SR1338)`
64. [K2] `handlers/stria/tests/nle.rs:22802` `striapastehere_face_refusal_names_the_error`
   - before: `assert_eq!(face.notes.error.take(), Some(format!("copy-here insert: {}", EditError::NoClip)));`
   - after:  `assert_eq!(face.notes.error.take(), Some(timeline_core::face::notes::needs_selection_note("copy-here insert"))); // STRIANOSEL (SR1338)`
65. [K2] `handlers/stria/tests/nle.rs:24570` `striacopyherekeys_chord_copies_here_one_undo`
   - before: `assert_eq!(bare.notes.error.take(), Some(format!("copy-here: {}", EditError::NoClip)));`
   - after:  `assert_eq!(bare.notes.error.take(), Some(timeline_core::face::notes::needs_selection_note("copy-here"))); // STRIANOSEL (SR1338)`
66. [K2] `handlers/stria/tests/nle.rs:25206` `strialinknote_face_notes`
   - before: `assert_eq!((face.notes.error.take().as_deref(), face.notes.note.as_deref()), (Some("link: no such clip"), None), "a refusal stays the error, no note");`
   - after:  `assert_eq!((face.notes.error.take().as_deref(), face.notes.note.as_deref()), (Some(timeline_core::face::notes::needs_selection_note("link").as_str()), None), "a refusal stays the error, no note"); // STRIANOSEL (SR1338)`
67. [K2] `handlers/stria/tests/nle.rs:34218` `strialinknotecountunlink_face_unlink_note`
   - before: `assert_eq!((face.notes.error.take().as_deref(), face.notes.note.as_deref()), (Some("unlink: no such clip"), None), "a refusal stays the error, no note");`
   - after:  `assert_eq!((face.notes.error.take().as_deref(), face.notes.note.as_deref()), (Some(timeline_core::face::notes::needs_selection_note("unlink").as_str()), None), "a refusal stays the error, no note"); // STRIANOSEL (SR1338)`
68. [TAIL] `handlers/stria/tests/nle.rs:34268` `striatrackgainmsg_track_gain_line_on_note`
   - before: `assert_eq!((face.notes.error.as_deref(), face.notes.note.as_deref()), (None, Some("track-gain: A1 -6.0 dB")));`
   - after:  `assert_eq!((face.notes.error.as_deref(), face.notes.note.as_deref()), (None, Some("track-gain: A1 -6.0 dB on A1 clip 1"))); // STRIANOSEL (SR1338): the clip whose track it acted on`
69. [TAIL] `handlers/stria/tests/nle.rs:34269` `striatrackgainmsg_track_gain_line_on_note`
   - before: `assert_eq!(face.message_text().as_deref(), Some("track-gain: A1 -6.0 dB"));`
   - after:  `assert_eq!(face.message_text().as_deref(), Some("track-gain: A1 -6.0 dB on A1 clip 1")); // STRIANOSEL (SR1338): the clip whose track it acted on`
70. [TAIL] `handlers/stria/tests/nle.rs:34273` `striatrackgainmsg_track_gain_line_on_note`
   - before: `assert_eq!(face.notes.note.as_deref(), Some("track-gain: A1 -6.0 dB"));`
   - after:  `assert_eq!(face.notes.note.as_deref(), Some("track-gain: A1 -6.0 dB on A1 clip 1")); // STRIANOSEL (SR1338)`
71. [TR] `vessels/stria-view/src/main.rs:1419` `striatrackgain_witness_token_and_button`
   - before: `assert_eq!(drive(&mut none, "track-gain:-6"), vec![format!("track-gain -6: {}", timeline_core::EditError::NoTrack)]);`
   - after:  `assert_eq!(drive(&mut none, "track-gain:-6"), Vec::<String>::new(), "nothing selected: track-gain -6 takes the track of the clip under the playhead"); // STRIANOSEL (SR1338, R136)`
72. [TAIL] `vessels/stria-view/src/main.rs:3321` `striatrackgainthree_witness_track_gain_channel`
   - before: `assert_eq!((drive(&mut face, "track-gain:A1:-6"), face.notes.note.as_deref()), (Vec::<String>::new(), Some("track-gain: A1 -6.0 dB")));`
   - after:  `assert_eq!((drive(&mut face, "track-gain:A1:-6"), face.notes.note.as_deref()), (Vec::<String>::new(), Some("track-gain: A1 -6.0 dB on A1 clip 1"))); // STRIANOSEL (SR1338, R136)`
73. [TAIL] `vessels/stria-view/src/main.rs:3322` `striatrackgainthree_witness_track_gain_channel`
   - before: `assert_eq!((drive(&mut face, "track-gain+:A1"), face.notes.note.as_deref()), (Vec::<String>::new(), Some("track-gain: A1 -5.0 dB")));`
   - after:  `assert_eq!((drive(&mut face, "track-gain+:A1"), face.notes.note.as_deref()), (Vec::<String>::new(), Some("track-gain: A1 -5.0 dB on A1 clip 1"))); // STRIANOSEL (SR1338, R136)`
74. [TAIL] `vessels/stria-view/src/main.rs:3324` `striatrackgainthree_witness_track_gain_channel`
   - before: `assert_eq!((drive(&mut face, "track-gain:A1"), face.notes.note.as_deref()), (Vec::<String>::new(), Some("track-gain: A1 0.0 dB")));`
   - after:  `assert_eq!((drive(&mut face, "track-gain:A1"), face.notes.note.as_deref()), (Vec::<String>::new(), Some("track-gain: A1 0.0 dB on A1 clip 1"))); // STRIANOSEL (SR1338, R136)`
75. [K1] `vessels/stria-view/src/main.rs:4393` `striatoptail_do_top_and_ripple`
   - before: `assert_eq!(drive(&mut face, "tail-ripple"), vec![format!("tail-ripple: {}", timeline_core::EditError::NoClip)], "13 is B's head now: not strictly inside");`
   - after:  `assert_eq!(drive(&mut face, "tail-ripple"), vec![timeline_core::face::notes::nothing_to_cut_note("tail-ripple")], "13 is B's head now: not strictly inside"); // STRIANOSEL (SR1338, R136)`
76. [K2] `vessels/stria-view/src/main.rs:4718` `striatoptailkeys_do_extend`
   - before: `assert_eq!(drive(&mut face, "extend-out"), vec![format!("extend-out: {}", timeline_core::EditError::NoClip)]);`
   - after:  `assert_eq!(drive(&mut face, "extend-out"), vec![timeline_core::face::notes::needs_selection_note("extend-out")]); // STRIANOSEL (SR1338, R136)`
77. [K2] `vessels/stria-view/src/main.rs:4955` `striaextendripple_do_extend_out_ripple`
   - before: `assert_eq!(drive(&mut face, "extend-in-ripple"), vec![format!("extend-in-ripple: {}", timeline_core::EditError::NoClip)]);`
   - after:  `assert_eq!(drive(&mut face, "extend-in-ripple"), vec![timeline_core::face::notes::needs_selection_note("extend-in-ripple")]); // STRIANOSEL (SR1338, R136)`
78. [TAIL] `vessels/stria-view/src/main.rs:9967` `striatrackgainmsg_witness_note_json`
   - before: `assert_eq!(note_json(&face), r#","note":"track-gain: A1 -6.0 dB""#);`
   - after:  `assert_eq!(note_json(&face), r#","note":"track-gain: A1 -6.0 dB on A1 clip 1""#); // STRIANOSEL (SR1338, R136)`
79. [K3] `vessels/stria-view/src/main.rs:9988` `striaclipgainmsg_witness_note_json`
   - before: `assert_eq!(drive(&mut face, "key:v"), vec![format!("gain-: {}", timeline_core::EditError::NoClip)]);`
   - after:  `assert_eq!(drive(&mut face, "key:v"), Vec::<String>::new(), "nothing selected: gain- acts on the clip under the playhead"); // STRIANOSEL (SR1338, R136)`
80. [TAIL] `vessels/stria-view/src/main.rs:9989` `striaclipgainmsg_witness_note_json`
   - before: `assert_eq!(note_json(&face), "");`
   - after:  `assert_eq!(note_json(&face), r#","note":"gain -2.0 dB on A1 clip 2""#, "the note names the clip it acted on"); // STRIANOSEL (SR1338, R136)`
