# STRIAREPAIRFACE — repair table (branch seat-striarepairface, base ec0548372)

Method: every site traced with `git log -S` / word diffs over 342421097..3381703b9; the fix is the text the damaging
commit's own diff fragments, message or parent show. Commits on the branch carry the per-site evidence.

## Parse damage (nle_face.rs 6 rustfmt errors -> 0; tests/nle.rs 2 -> 0)

| site | damaging commit | fix |
|---|---|---|
| meter_levels / paint_meters | STRIAKMETER 368e9938d (SR9058) | `strip(self.playing \|\| self.scrub_metered(), ..)`; plain `view::paint_meters(..)` |
| wave_fill loop | STRIATHUMBNAILSTHREE 1106c77a8 (SR9044) then STRIAKWAVEFORM cfc31534c (SR9059) | `peaks_want(.., &\|s\| self.peaks.map.contains_key(&s)) else { break };` |
| clip_audio_verb / audio_line / SR839 comment / Thumbs::insert | STRIAXFORMTHREE db37528a0 (SR9033) | restored from db37528a0^ |
| marker_verb rename / mark arms | STRIAOPACITYNEXT 596b82dc4 (SR993), STRIAPANNEXT 2700199cb (SR994), STRIAPANAUTOWRITE e94ea7c92 (SR9084) | marker match from 596b82dc4^; SR993's note arm into opacity_word; SR994/SR9084's pan note into pan_face_verb |
| press line, orphan in impl Face | STRIAKGAINENV 9e7ac791b (SR9111), STRIAKSNAP 6ec814c41 | `press_grab(x, y, mods)`; orphan removed; press_grab keeps press_nosnap(alt, snap_off) + begin_xfade_edge (SR892 / SR9023) |
| frame_verb `let ph`, track_remove_verb | STRIATRACKSTHREE f17d341a9 (SR9038) | `let ph = ..`; `let v: &str = &self.headed(v);` in track_remove_verb |
| tests: 7 unrelated tests + history pins | STRIAHISTORYNAMES 0a598f0fc (SR9106) | restored from 0a598f0fc^; (2 clips) delta line moved to striahistoryripple |

## Type errors (stria lib 112 -> 0; test targets -> 0)

See commits 0a5b50338 (twelve Face.note copies), b42cbd14f (14 sites), fd76c6b5d (test targets).

## Dead code / missing wiring (P7 and unwired calls) — commits 8e78ff95e, f26f44ad8

## NOT LANDED

- STRIATHUMBNAILSTHREE 1106c77a8 (SR9044): Thumbs::fill never marks the keys a paint wants (`Thumbs::want` only in
  tests; "at the fold the `want` marking goes inside that one loop" never written). Visible-tile pinning inert.
- (gap) stack layers render with Grade::IDENTITY: VideoMix has no track, SR957's grade cannot be looked up.

## Tip and results

Tip 17685c784 (9 commits over ec0548372). Final logs in this directory: final_stria.log, final_nle.log, final_view.log.

| package / target | passed | failed |
|---|---|---|
| stria lib | 150 | 2 |
| stria tests/audio | 7 | 0 |
| stria tests/media | 53 | 0 |
| stria tests/nle | 609 | 10 |
| stria tests/nle_export | 39 | 0 |
| nle (tools/nle) cli | 35 | 2 |
| stria-view | 93 | 29 |

Baseline after parse/type repair (fd76c6b5d, test1.log): stria lib 146/6, nle 524/95; nle did not compile its
completions (13 panics); stria-view did not compile.

## Remaining red, by cause (none is a damaged line)

COLLISIONS between two features from separate branches (the seat decides; not invented):
- KEYS Alt+Up/Down bound twice: SR922 track-up/down vs SR9082 env+/env-; Alt+Left/Right: SR959 pan-/pan+ vs SR9080
  src-prev/src-next (first row wins). -> striagainenvdrag_keys_free, striagainenvdrag_face_drag_and_keys,
  striasourceplay_alt_chords_drive_the_source_words.
- SR9081 source drag takes every split preview press with a source loaded; SR9080's test pins them not taken ->
  striasourceplay_ruler_press_seeks_the_source.
- SR941 a typed char while the help shows narrows the query (only Escape / ? dismiss; SR941 itself moved its two sibling
  tests to `End`); sibling tests pin their own typed key dismissing -> striaexportqueuelist_key_skips (E),
  striatcset_t_key_cycles_and_help_names_it (t), striasnapmore_help_..._dismisses (n),
  striakeyboardmap_dismiss_through_overlay (p).
- SR9073 binds `p` (pip key); SR886's test picked `p` as an unbound key -> striakeyboardmap_refusals.
- SR941's help-search test expects 2 nudge rows; the composed HELP has nudge-10/+10 phrases too (4 rows) ->
  striahelpsearchlive_matches_the_action_word.
- SR9046's chapters sidecar appends `, chapters.txt 1 chapter` after `-> <dir>`; SR9075's test wants the line to end at
  the dir -> striaexportrange_markers_queue_one_entry_each.
- trunk SR1129 "a key name carries no `:`" vs fold STRIATRACKGAINKEYS 4e499db25 `key::` -> stria-view
  striatrackgainkeys_witness_key_tokens.
- tools/nle: trunk source-scanning pins vs fold code: cli_verbs_pinned_to_dispatch (the fold's `nle frame` dispatch is not
  in main's VERBS; adding it cascades into two more trunk pins), cli_completions_verb_flags_scan (assumes a block arm
  pushes; the fold's --bitrate / --preset arms are blocks that assign).
STALE POSITION / COUNT PINS (stria-view, 28): button-row "my button sits just before ?" pins and `row.len() ==
VERBS.len()` pins written on separate branches (the row now holds all 149 VERBS buttons + SR977's field, exactly). Not
relaxed here: the fold's relaxation precedent (c216fc714 / ad9797dba) is for VERBS pins, applied in stria's tests only.
TIMING PREMISE: striaproxyoff_esc_cancels_the_job sends Esc right after `proxy`; nothing waits for the job to reach its
hold at frame 3; on this loaded box it was at frame 1 ("cancelled at 1/50").

## NOT LANDED / gaps
- STRIATHUMBNAILSTHREE 1106c77a8 (SR9044): BUILT by seat ruling 11 (0644ff7c6): Thumbs::fill marks the tiles each paint asks about.
- OWED STRIA-STACK-LAYER-GRADE (seat ruling 12, not built): a stack layer (STRIASTACK SR9066) renders with Grade::IDENTITY;
  SR957's per-clip grade needs the layer's track in the schedule (timeline_core VideoMix carries none). Code site: nle.rs stack_rgba.

## Seat rulings round (after the first hand-back) — tip a8656453a, all green

Commits: 5beeacb3f (1 chords: env -> Alt+Shift+Up/Down, src step -> Alt+Shift+Left/Right; no Ctrl+Alt needed), fe05dda30 (2
ruler seeks / body drags; SR9080 test flipped), 0bd? see git log for 3 (help narrows; Enter / chords dismiss; 4 tests
flipped) + a8656453a (chord = Ctrl/Alt/Meta/Super with a non-modifier key), dd44f8c74 (4 key q), ruling 5, e9beaf01f (6),
15656b5a7 (7 key:colon), 9bf69b5a6 (8 nle frame + arm shapes), d7c7fe82e (9 stria-view pins), 2ca883fc0 (10 bounded wait),
0644ff7c6 (11 SR9044 marking built), 2d5ff4b72 (12 owed STRIA-STACK-LAYER-GRADE), 4e53206b1 (merge 565ee2a3a, clean).
Final (end_*.log): stria lib 153/0, audio 7/0, media 53/0, nle 619/0, nle_export 39/0; nle cli 37/0; stria-view 122/0.
striaclipspeed_a_1x_timeline_schedules_as_before stayed green under rule B: no edit needed.
