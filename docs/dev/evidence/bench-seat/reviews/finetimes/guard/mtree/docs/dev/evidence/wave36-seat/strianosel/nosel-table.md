# STRIANOSEL (LEDGER SR1338, R136): the per-word table, MEASURED on the built tree

Every `Answer::Editor` word of `timeline_core::keys` ROWS (198 at 3644fd3ee). Fixture (SR1312's): V1 and A1 hold A[0,20)@0 and
B[0,10)@30, V2 holds B[0,10)@30; playhead 5; NOTHING selected; `EditorState::verb(word)`. `before` = at the cut 3644fd3ee (the
timeline changed?); `after` = on the built tree (scratch program `measure2`, kind read from the core's own `NOSEL` row); `acts on` =
the clip (kind 3 / track) or tracks (kind 1) the rule took; `note` = the refusal note both faces show (`editor::refusal_note`) or,
after an edit, the host face's message row as measured through `stria::nle_face::Face` (G1). The after column equals the emulated
column the design was passed on, row for row (198 / 198). Glosses are given for kinds 1, 3, track and transition and for `[ ] { }`.

| # | word | kind | what it does | before | after | acts on | note |
|---|---|---|---|---|---|---|---|
| 1 | `mark-in` | 1 Top | trim the clip's head (in edge) to the playhead: the one-clip form of top; a TRIM TO THE PLAYHEAD, so kind 1 | Err(NoClip) (no change) | Ok (changed) | V1, A1 |  |
| 2 | `mark-out` | 1 Tail | trim the clip's tail (out edge) to the playhead: the one-clip form of tail; a TRIM TO THE PLAYHEAD, so kind 1 | Err(NoClip) (no change) | Ok (changed) | V1, A1 |  |
| 3 | `zoom+` | unchanged view |  | Ok (no change) | Ok (no change) | - |  |
| 4 | `zoom-` | unchanged view |  | Ok (no change) | Ok (no change) | - |  |
| 5 | `redo` | unchanged undo |  | Ok (no change) | Ok (no change) | - | redo: nothing to redo |
| 6 | `delete` | 2 |  | Err(NoClip) (no change) | Err(NoClip) (no change) | - | delete: no such clip; select the clip it acts on |
| 7 | `home` | unchanged navigation |  | Ok (no change) | Ok (no change) | - |  |
| 8 | `end` | unchanged navigation |  | Ok (no change) | Ok (no change) | - |  |
| 9 | `undo` | unchanged undo |  | Ok (no change) | Ok (no change) | - | undo: nothing to undo |
| 10 | `prev` | unchanged navigation |  | Ok (no change) | Ok (no change) | - |  |
| 11 | `next` | unchanged navigation |  | Ok (no change) | Ok (no change) | - |  |
| 12 | `prev 10` | unchanged navigation |  | Ok (no change) | Ok (no change) | - |  |
| 13 | `next 10` | unchanged navigation |  | Ok (no change) | Ok (no change) | - |  |
| 14 | `nudge-` | 2 |  | Err(NoClip) (no change) | Err(NoClip) (no change) | - | nudge: no such clip; select the clip it acts on |
| 15 | `nudge+` | 2 |  | Err(NoClip) (no change) | Err(NoClip) (no change) | - | nudge: no such clip; select the clip it acts on |
| 16 | `[` | 2 | move the selected clip's head one frame earlier: a nudge of one EDGE by a frame, not a trim to the playhead, so it needs the clip chosen (kind 2), as Premiere's and Resolve's trim keys need a selected edit | Err(NoClip) (no change) | Err(NoClip) (no change) | - | [: no such clip; select the clip it acts on |
| 17 | `]` | 2 | move the selected clip's head one frame later (kind 2, see [) | Err(NoClip) (no change) | Err(NoClip) (no change) | - | ]: no such clip; select the clip it acts on |
| 18 | `mark in` | unchanged marks |  | Ok (changed) | Ok (changed) | - |  |
| 19 | `mark out` | unchanged marks |  | Ok (changed) | Ok (changed) | - |  |
| 20 | `mark clear` | unchanged marks |  | Ok (no change) | Ok (no change) | - |  |
| 21 | `slip-` | 2 |  | Err(NoClip) (no change) | Err(NoClip) (no change) | - | slip-: no such clip; select the clip it acts on |
| 22 | `slip+` | 2 |  | Err(NoClip) (no change) | Err(NoClip) (no change) | - | slip+: no such clip; select the clip it acts on |
| 23 | `slide-` | 2 |  | Err(NoClip) (no change) | Err(NoClip) (no change) | - | slide-: no such clip; select the clip it acts on |
| 24 | `slide+` | 2 |  | Err(NoClip) (no change) | Err(NoClip) (no change) | - | slide+: no such clip; select the clip it acts on |
| 25 | `slip-10` | 2 |  | Err(NoClip) (no change) | Err(NoClip) (no change) | - | slip-10: no such clip; select the clip it acts on |
| 26 | `slip+10` | 2 |  | Err(NoClip) (no change) | Err(NoClip) (no change) | - | slip+10: no such clip; select the clip it acts on |
| 27 | `slide-10` | 2 |  | Err(NoClip) (no change) | Err(NoClip) (no change) | - | slide-10: no such clip; select the clip it acts on |
| 28 | `slide+10` | 2 |  | Err(NoClip) (no change) | Err(NoClip) (no change) | - | slide+10: no such clip; select the clip it acts on |
| 29 | `mark` | unchanged marks |  | Ok (changed) | Ok (changed) | - | marked M1 at 00:00:00:05 |
| 30 | `roll-` | 2 |  | Err(NoClip) (no change) | Err(NoClip) (no change) | - | roll-: no such clip; select the clip it acts on |
| 31 | `roll+` | 2 |  | Err(NoClip) (no change) | Err(NoClip) (no change) | - | roll+: no such clip; select the clip it acts on |
| 32 | `copy` | 2 |  | Err(NoClip) (no change) | Err(NoClip) (no change) | - | copy: no such clip; select the clip it acts on |
| 33 | `cut` | 2 |  | Err(NoClip) (no change) | Err(NoClip) (no change) | - | cut: no such clip; select the clip it acts on |
| 34 | `paste` | unchanged source |  | Err(NoClip) (no change) | Err(NoClip) (no change) | - | paste: no such clip |
| 35 | `paste-insert` | unchanged source |  | Err(NoClip) (no change) | Err(NoClip) (no change) | - | paste-insert: no such clip |
| 36 | `track-up` | 2 |  | Err(NoClip) (no change) | Err(NoClip) (no change) | - | track-up: no such clip; select the clip it acts on |
| 37 | `track-down` | 2 |  | Err(NoClip) (no change) | Err(NoClip) (no change) | - | track-down: no such clip; select the clip it acts on |
| 38 | `cut-` | unchanged navigation |  | Ok (no change) | Ok (no change) | - | cut-: 00:00:00:00 |
| 39 | `cut+` | unchanged navigation |  | Ok (no change) | Ok (no change) | - | cut+: 00:00:00:20 |
| 40 | `marker-` | unchanged navigation |  | Ok (no change) | Ok (no change) | - | marker-: no marker before 00:00:00:05 |
| 41 | `marker+` | unchanged navigation |  | Ok (no change) | Ok (no change) | - | marker+: no marker after 00:00:00:05 |
| 42 | `insert` | unchanged source |  | Err(NoClip) (no change) | Err(NoClip) (no change) | - | insert: no such clip |
| 43 | `overwrite` | unchanged source |  | Err(NoClip) (no change) | Err(NoClip) (no change) | - | overwrite: no such clip |
| 44 | `insert-marked` | unchanged marks |  | Err(NoMarks(Both)) (no change) | Err(NoMarks(Both)) (no change) | - | insert-marked: no in or out mark is set |
| 45 | `overwrite-marked` | unchanged marks |  | Err(NoMarks(Both)) (no change) | Err(NoMarks(Both)) (no change) | - | overwrite-marked: no in or out mark is set |
| 46 | `xfade` | transition (owed) | add or step an audio crossfade on the selected clip's cut (transition word, rule owed) | Err(NoClip) (no change) | Err(NoClip) (no change) | - | xfade: no clip selected (select the incoming audio clip) |
| 47 | `xfade-curve` | transition (owed) | step the selected crossfade's curve (transition word, rule owed) | Err(NoClip) (no change) | Err(NoClip) (no change) | - | xfade-curve: no clip selected (select the incoming audio clip) |
| 48 | `gain-` | 3 audio | clip volume down one step (audio) | Err(NoClip) (no change) | Ok (changed) | A1 clip 1 | gain -1.0 dB on A1 clip 1 |
| 49 | `gain+` | 3 audio | clip volume up one step (audio) | Err(NoClip) (no change) | Ok (changed) | A1 clip 1 | gain +1.0 dB on A1 clip 1 |
| 50 | `track-gain-` | track audio | the clip's track volume down 1 dB | Err(NoTrack) (no change) | Ok (changed) | A1 clip 1 | track-gain- on A1 clip 1 |
| 51 | `track-gain+` | track audio | the clip's track volume up 1 dB | Err(NoTrack) (no change) | Ok (changed) | A1 clip 1 | track-gain+ on A1 clip 1 |
| 52 | `mute` | track either | mute (or unmute) the clip's track | Err(NoTrack) (no change) | Ok (changed) | V1 clip 1 | mute on V1 clip 1 |
| 53 | `solo` | track either | solo (or unsolo) the clip's track | Err(NoTrack) (no change) | Ok (changed) | V1 clip 1 | solo on V1 clip 1 |
| 54 | `bright-` | 3 video | clip picture darker one step | Err(NoClip) (no change) | Ok (changed) | V1 clip 1 | bright- on V1 clip 1 |
| 55 | `bright+` | 3 video | clip picture brighter one step | Err(NoClip) (no change) | Ok (changed) | V1 clip 1 | bright+ on V1 clip 1 |
| 56 | `contrast-` | 3 video | clip contrast down one step | Err(NoClip) (no change) | Ok (changed) | V1 clip 1 | contrast- on V1 clip 1 |
| 57 | `contrast+` | 3 video | clip contrast up one step | Err(NoClip) (no change) | Ok (changed) | V1 clip 1 | contrast+ on V1 clip 1 |
| 58 | `sat-` | 3 video | clip colour saturation down one step | Err(NoClip) (no change) | Ok (changed) | V1 clip 1 | sat- on V1 clip 1 |
| 59 | `sat+` | 3 video | clip colour saturation up one step | Err(NoClip) (no change) | Ok (changed) | V1 clip 1 | sat+ on V1 clip 1 |
| 60 | `opacity-` | 3 video | clip 10 % more transparent | Err(NoClip) (no change) | Ok (changed) | V1 clip 1 | opacity: 90 % on V1 clip 1 |
| 61 | `opacity+` | 3 video | clip 10 % more opaque | Err(NoClip) (no change) | Ok (no change) | V1 clip 1 | opacity: 100 % on V1 clip 1 |
| 62 | `clip-off` | 3 either | switch the clip off (or back on): it stays on the timeline, unseen and unheard | Err(NoClip) (no change) | Ok (changed) | V1 clip 1 | clip-off on V1 clip 1 |
| 63 | `select-fwd` | unchanged select |  | Ok (no change) | Ok (no change) | - | select-fwd: 3 clips on 3 tracks |
| 64 | `select-back` | unchanged select |  | Err(Select) (no change) | Err(Select) (no change) | - | select-back: no clip to select there (from the playhead on the track, or every track) |
| 65 | `select-track` | unchanged select |  | Err(NoClip) (no change) | Err(NoClip) (no change) | - | select-track: no such clip |
| 66 | `select-invert` | unchanged select |  | Ok (no change) | Ok (no change) | - | select-invert: 5 clips on 3 tracks |
| 67 | `select-under` | unchanged select |  | Ok (no change) | Ok (no change) | - | select-under: 2 clips on 2 tracks |
| 68 | `select-same` | unchanged select |  | Err(NoClip) (no change) | Err(NoClip) (no change) | - | select-same: no such clip |
| 69 | `pan-` | 3 audio | clip pan one eighth to the left | Err(NoClip) (no change) | Ok (changed) | A1 clip 1 | pan: L 13 on A1 clip 1 |
| 70 | `pan` | 3 audio | clip pan to the centre | Err(NoClip) (no change) | Ok (no change) | A1 clip 1 | pan: centre on A1 clip 1 |
| 71 | `pan+` | 3 audio | clip pan one eighth to the right | Err(NoClip) (no change) | Ok (changed) | A1 clip 1 | pan: R 13 on A1 clip 1 |
| 72 | `unmark all` | unchanged markers |  | Err(Marker) (no change) | Err(Marker) (no change) | - | unmark all: no markers |
| 73 | `crop-l+` | 3 video | crop more off the clip's left side | Err(NoClip) (no change) | Ok (changed) | V1 clip 1 | crop-l+ on V1 clip 1 |
| 74 | `crop-l-` | 3 video | crop less off the clip's left side | Err(NoClip) (no change) | Ok (no change) | V1 clip 1 | crop-l- on V1 clip 1 |
| 75 | `crop-t+` | 3 video | crop more off the clip's top | Err(NoClip) (no change) | Ok (changed) | V1 clip 1 | crop-t+ on V1 clip 1 |
| 76 | `crop-t-` | 3 video | crop less off the clip's top | Err(NoClip) (no change) | Ok (no change) | V1 clip 1 | crop-t- on V1 clip 1 |
| 77 | `crop-r+` | 3 video | crop more off the clip's right side | Err(NoClip) (no change) | Ok (changed) | V1 clip 1 | crop-r+ on V1 clip 1 |
| 78 | `crop-r-` | 3 video | crop less off the clip's right side | Err(NoClip) (no change) | Ok (no change) | V1 clip 1 | crop-r- on V1 clip 1 |
| 79 | `crop-b+` | 3 video | crop more off the clip's bottom | Err(NoClip) (no change) | Ok (changed) | V1 clip 1 | crop-b+ on V1 clip 1 |
| 80 | `crop-b-` | 3 video | crop less off the clip's bottom | Err(NoClip) (no change) | Ok (no change) | V1 clip 1 | crop-b- on V1 clip 1 |
| 81 | `link-av` | unchanged wholetimeline |  | Ok (changed) | Ok (changed) | - |  |
| 82 | `unlink` | 2 |  | Err(NoClip) (no change) | Err(NoClip) (no change) | - | unlink: no such clip; select the clip it acts on |
| 83 | `link` | 2 |  | Err(NoClip) (no change) | Err(NoClip) (no change) | - | link: no such clip; select the clip it acts on |
| 84 | `unlink-all` | unchanged wholetimeline |  | Ok (no change) | Ok (no change) | - |  |
| 85 | `pip key` | 3 video | add a placement (picture-in-picture) point at the playhead | Err(NoClip) (no change) | Ok (changed) | V1 clip 1 | pip key on V1 clip 1 |
| 86 | `pip unkey` | 3 video | remove the placement point at the playhead | Err(NoClip) (no change) | Err(XKey) (no change) | - | pip unkey: a placement key needs the playhead on the selected clip, at most 8 points, and a point there to remove, and a keyed clip for an ease (linear/in/out/inout) |
| 87 | `source` | unchanged source |  | Err(NoClip) (no change) | Err(NoClip) (no change) | - | source: no such clip |
| 88 | `unload` | unchanged source |  | Ok (no change) | Ok (no change) | - |  |
| 89 | `src-prev` | unchanged source |  | Err(NoSource) (no change) | Err(NoSource) (no change) | - | src-prev: no such source |
| 90 | `src-next` | unchanged source |  | Err(NoSource) (no change) | Err(NoSource) (no change) | - | src-next: no such source |
| 91 | `src-in` | unchanged source |  | Err(NoSource) (no change) | Err(NoSource) (no change) | - | src-in: no such source |
| 92 | `src-out` | unchanged source |  | Err(NoSource) (no change) | Err(NoSource) (no change) | - | src-out: no such source |
| 93 | `match` | unchanged source |  | Ok (no change) | Ok (no change) | - | source A 00:00:00:05  in 00:00:00:00  out 00:00:00:20 |
| 94 | `match-back` | unchanged source |  | Err(NoSource) (no change) | Err(NoSource) (no change) | - | match-back: no such source |
| 95 | `dur-` | transition (owed) | the selected transition one frame shorter (transition word, rule owed) | Err(Transition) (no change) | Err(Transition) (no change) | - | dur-: transition is not on a cut of a video track |
| 96 | `dur+` | transition (owed) | the selected transition one frame longer (transition word, rule owed) | Err(Transition) (no change) | Err(Transition) (no change) | - | dur+: transition is not on a cut of a video track |
| 97 | `env` | 3 audio | add a volume-envelope point at the playhead | Err(NoClip) (no change) | Ok (changed) | A1 clip 1 | env: 0.0 dB at 5, 1 points on A1 clip 1 |
| 98 | `env-del` | 3 audio | remove the volume-envelope point at the playhead | Err(NoClip) (no change) | Err(Gain) (no change) | - | env-del: gain out of range |
| 99 | `env-` | 3 audio | volume-envelope point at the playhead down one step | Err(NoClip) (no change) | Ok (changed) | A1 clip 1 | env: -1.0 dB at 5, 1 points on A1 clip 1 |
| 100 | `env+` | 3 audio | volume-envelope point at the playhead up one step | Err(NoClip) (no change) | Ok (changed) | A1 clip 1 | env: +1.0 dB at 5, 1 points on A1 clip 1 |
| 101 | `reverse` | 3 either | play the clip backwards (or forwards again) | Err(NoClip) (no change) | Ok (changed) | V1 clip 1 | reverse on V1 clip 1 |
| 102 | `opacity-key` | 3 video | add an opacity point at the playhead | Err(NoClip) (no change) | Ok (changed) | V1 clip 1 | opacity key: 100 % at 5 on V1 clip 1 |
| 103 | `opacity-unkey` | 3 video | remove the opacity point at the playhead | Err(NoClip) (no change) | Err(OpacityKey) (no change) | - | opacity-unkey: no opacity key here: a selected video clip under the playhead, at most 8 keys, an ease linear/hold/in/out/inout |
| 104 | `point prev` | 3 either | move the playhead to the clip's previous point (pan, volume, opacity or placement) | Err(NoClip) (no change) | Err(NoPoint) (no change) | - |  |
| 105 | `point next` | 3 either | move the playhead to the clip's next point | Err(NoClip) (no change) | Err(NoPoint) (no change) | - |  |
| 106 | `target` | unchanged view |  | Ok (no change) | Ok (no change) | - | target: V1 |
| 107 | `pan-key` | 3 audio | add a pan point at the playhead | Err(NoClip) (no change) | Ok (changed) | A1 clip 1 | pan: centre keys 1 on A1 clip 1 |
| 108 | `pan-unkey` | 3 audio | remove the pan point at the playhead | Err(NoClip) (no change) | Err(PanKey) (no change) | - | pan: pan points full, or no pan point there |
| 109 | `track-lock` | track either | lock (or unlock) the clip's track against edits | Err(NoTrack) (no change) | Ok (changed) | V1 clip 1 | track-lock: V1 locked on V1 clip 1 |
| 110 | `split-all` | 1 AllTracks | cut every unlocked track at the playhead (Add Edit to All Tracks); unchanged | Ok (changed) | Ok (changed) | - | split-all: 2 clips split |
| 111 | `label` | 3 either | step the clip's colour label | Err(NoClip) (no change) | Ok (changed) | V1 clip 1 | label: orange on 1 clip on V1 clip 1 |
| 112 | `top` | 1 Top | remove the part of the clip before the playhead, leaving a gap | Ok (changed) | Ok (changed) | V1, A1 |  |
| 113 | `tail` | 1 Tail | remove the part of the clip after the playhead, leaving a gap | Ok (changed) | Ok (changed) | V1, A1 |  |
| 114 | `top-ripple` | 1 TopRipple | remove the part before the playhead and close the gap (Ripple Trim Previous Edit to Playhead) | Ok (changed) | Ok (changed) | V1, A1 |  |
| 115 | `tail-ripple` | 1 TailRipple | remove the part after the playhead and close the gap (Ripple Trim Next Edit to Playhead) | Ok (changed) | Ok (changed) | V1, A1 |  |
| 116 | `extend-in` | 2 |  | Err(NoClip) (no change) | Err(NoClip) (no change) | - | extend-in: no such clip; select the clip it acts on |
| 117 | `extend-out` | 2 |  | Err(NoClip) (no change) | Err(NoClip) (no change) | - | extend-out: no such clip; select the clip it acts on |
| 118 | `dup` | 2 |  | Err(NoClip) (no change) | Err(NoClip) (no change) | - | dup: no such clip; select the clip it acts on |
| 119 | `dup-ripple` | 2 |  | Err(NoClip) (no change) | Err(NoClip) (no change) | - | dup-ripple: no such clip; select the clip it acts on |
| 120 | `split-marks` | unchanged marks |  | Err(NoMarks(Both)) (no change) | Err(NoMarks(Both)) (no change) | - | split-marks: no in or out mark is set |
| 121 | `swap-prev` | 2 |  | Err(NoClip) (no change) | Err(NoClip) (no change) | - | swap-prev: no such clip; select the clip it acts on |
| 122 | `swap-next` | 2 |  | Err(NoClip) (no change) | Err(NoClip) (no change) | - | swap-next: no such clip; select the clip it acts on |
| 123 | `fade-both` | 3 audio | clear the clip's audio fade-in and fade-out | Err(NoClip) (no change) | Ok (no change) | A1 clip 1 | fade-in 0, fade-out 0 on A1 clip 1 |
| 124 | `extend-in-ripple` | 2 |  | Err(NoClip) (no change) | Err(NoClip) (no change) | - | extend-in-ripple: no such clip; select the clip it acts on |
| 125 | `extend-out-ripple` | 2 |  | Err(NoClip) (no change) | Err(NoClip) (no change) | - | extend-out-ripple: no such clip; select the clip it acts on |
| 126 | `reverse-order` | 2 |  | Err(NoClip) (no change) | Err(NoClip) (no change) | - | reverse-order: no such clip; select the clip it acts on |
| 127 | `select-marks` | unchanged select |  | Err(NoMarks(Both)) (no change) | Err(NoMarks(Both)) (no change) | - | select-marks: no in or out mark is set |
| 128 | `snapshot` | unchanged wholetimeline |  | Ok (no change) | Ok (no change) | - | snapshot kept: snap-1 |
| 129 | `snapshot-restore` | unchanged wholetimeline |  | Err(Snapshot) (no change) | Err(Snapshot) (no change) | - | snapshot-restore: no such snapshot (snapshot <name> keeps one) |
| 130 | `trim-marks` | unchanged marks |  | Err(NoMarks(Both)) (no change) | Err(NoMarks(Both)) (no change) | - | trim-marks: no in or out mark is set |
| 131 | `crop-marks` | unchanged marks |  | Err(NoMarks(Both)) (no change) | Err(NoMarks(Both)) (no change) | - | crop-marks: no in or out mark is set |
| 132 | `lift-marks` | unchanged marks |  | Err(NoMarks(Both)) (no change) | Err(NoMarks(Both)) (no change) | - | lift-marks: no in or out mark is set |
| 133 | `extract-marks` | unchanged marks |  | Err(NoMarks(Both)) (no change) | Err(NoMarks(Both)) (no change) | - | extract-marks: no in or out mark is set |
| 134 | `replace` | 2 |  | Err(NoClip) (no change) | Err(NoClip) (no change) | - | replace: no such clip; select the clip it acts on |
| 135 | `heal` | unchanged wholetimeline |  | Err(Heal) (no change) | Err(Heal) (no change) | - | heal: not a through edit: one source continuing on the next tick, every other field equal, no transition on the cut |
| 136 | `swap-prev sync` | 2 |  | Err(NoClip) (no change) | Err(NoClip) (no change) | - | swap-prev sync: no such clip; select the clip it acts on |
| 137 | `swap-next sync` | 2 |  | Err(NoClip) (no change) | Err(NoClip) (no change) | - | swap-next sync: no such clip; select the clip it acts on |
| 138 | `gap-next` | unchanged navigation |  | Err(Gap) (no change) | Err(Gap) (no change) | - | gap-next: no gap on the track here |
| 139 | `gap-prev` | unchanged navigation |  | Ok (no change) | Ok (no change) | - | gap-prev: gap 00:00:00:00 - 00:00:01:05 |
| 140 | `gap-close` | unchanged wholetimeline |  | Ok (changed) | Ok (changed) | - | gap-close: gap 00:00:00:00 - 00:00:01:05 |
| 141 | `transition-next` | unchanged navigation |  | Err(NoTransition) (no change) | Err(NoTransition) (no change) | - | transition-next: no transition on the timeline |
| 142 | `transition-prev` | unchanged navigation |  | Err(NoTransition) (no change) | Err(NoTransition) (no change) | - | transition-prev: no transition on the timeline |
| 143 | `transition-first` | unchanged navigation |  | Err(NoTransition) (no change) | Err(NoTransition) (no change) | - | transition-first: no transition on the timeline |
| 144 | `transition-last` | unchanged navigation |  | Err(NoTransition) (no change) | Err(NoTransition) (no change) | - | transition-last: no transition on the timeline |
| 145 | `clips-up` | 2 |  | Err(NoClip) (no change) | Err(NoClip) (no change) | - | clips-up: no such clip; select the clip it acts on |
| 146 | `clips-down` | 2 |  | Err(NoClip) (no change) | Err(NoClip) (no change) | - | clips-down: no such clip; select the clip it acts on |
| 147 | `marker-left` | unchanged markers |  | Err(Marker) (no change) | Err(Marker) (no change) | - | marker-left: no marker at 00:00:00:05 |
| 148 | `marker-right` | unchanged markers |  | Err(Marker) (no change) | Err(Marker) (no change) | - | marker-right: no marker at 00:00:00:05 |
| 149 | `align-start` | 2 |  | Err(Align) (no change) | Err(Align) (no change) | - | align-start: align needs the primary clip and a selected clip on another track |
| 150 | `align-end` | 2 |  | Err(Align) (no change) | Err(Align) (no change) | - | align-end: align needs the primary clip and a selected clip on another track |
| 151 | `align-here` | 2 |  | Err(AlignNone) (no change) | Err(AlignNone) (no change) | - | align-here: align-end-here or align-here needs a selected clip, butt two on one track |
| 152 | `align-end-here` | 2 |  | Err(AlignNone) (no change) | Err(AlignNone) (no change) | - | align-end-here: align-end-here or align-here needs a selected clip, butt two on one track |
| 153 | `purge-unused` | unchanged wholetimeline |  | Err(NothingUnused) (no change) | Err(NothingUnused) (no change) | - | purge-unused: every reel is used |
| 154 | `in-` | unchanged marks |  | Err(MarkUnset) (no change) | Err(MarkUnset) (no change) | - | in-: that mark is not set |
| 155 | `in+` | unchanged marks |  | Err(MarkUnset) (no change) | Err(MarkUnset) (no change) | - | in+: that mark is not set |
| 156 | `out-` | unchanged marks |  | Err(MarkUnset) (no change) | Err(MarkUnset) (no change) | - | out-: that mark is not set |
| 157 | `out+` | unchanged marks |  | Err(MarkUnset) (no change) | Err(MarkUnset) (no change) | - | out+: that mark is not set |
| 158 | `marks-here` | unchanged marks |  | Err(MarkUnset) (no change) | Err(MarkUnset) (no change) | - | marks-here: that mark is not set |
| 159 | `marks-all` | unchanged marks |  | Ok (changed) | Ok (changed) | - | marks: 00:00:00:00 .. 00:00:01:15 |
| 160 | `goto-edit` | unchanged navigation |  | Err(NoUndo) (no change) | Err(NoUndo) (no change) | - | goto-edit: no edit to go to: the undo stack is empty |
| 161 | `goto-redo` | unchanged navigation |  | Err(NoRedo) (no change) | Err(NoRedo) (no change) | - | goto-redo: no edit to go to: the redo stack is empty |
| 162 | `clip-center` | 2 |  | Err(Center) (no change) | Err(Center) (no change) | - | clip-center: clip-center needs a selected clip |
| 163 | `mark-selection` | unchanged marks |  | Err(NoClip) (no change) | Err(NoClip) (no change) | - | mark-selection: no such clip |
| 164 | `mark-clip` | unchanged marks |  | Ok (changed) | Ok (changed) | - | mark-clip: 00:00:00:00 .. 00:00:00:20 |
| 165 | `mark-track` | unchanged marks |  | Ok (changed) | Ok (changed) | - | mark-track: 00:00:01:05 .. 00:00:01:15 |
| 166 | `select-linked` | unchanged select |  | Err(NoClip) (no change) | Err(NoClip) (no change) | - | select-linked: no such clip |
| 167 | `alone` | unchanged select |  | Err(NoClip) (no change) | Err(NoClip) (no change) | - | alone: no such clip |
| 168 | `undo-all` | unchanged undo |  | Ok (no change) | Ok (no change) | - | undo-all: nothing to undo |
| 169 | `redo-all` | unchanged undo |  | Ok (no change) | Ok (no change) | - | redo-all: nothing to redo |
| 170 | `marker-first` | unchanged navigation |  | Ok (no change) | Ok (no change) | - | marker-first: no marker on the timeline |
| 171 | `marker-last` | unchanged navigation |  | Ok (no change) | Ok (no change) | - | marker-last: no marker on the timeline |
| 172 | `copy-here` | 2 |  | Err(NoClip) (no change) | Err(NoClip) (no change) | - | copy-here: no such clip; select the clip it acts on |
| 173 | `attrs-copy` | 2 |  | Err(Attrs) (no change) | Err(Attrs) (no change) | - | attrs-copy: attrs: attrs-copy one selected clip, then attrs-paste onto selected clips (gain, fades, opacity) |
| 174 | `attrs-paste` | 2 |  | Err(Attrs) (no change) | Err(Attrs) (no change) | - | attrs-paste: attrs: attrs-copy one selected clip, then attrs-paste onto selected clips (gain, fades, opacity) |
| 175 | `mark-markers` | unchanged marks |  | Err(Marker) (no change) | Err(Marker) (no change) | - | mark-markers: no marker on the timeline |
| 176 | `gap-close-all` | unchanged wholetimeline |  | Ok (changed) | Ok (changed) | - | gap-close-all: 1 gap closed |
| 177 | `gap-close-tracks` | unchanged wholetimeline |  | Ok (changed) | Ok (changed) | - | gap-close-tracks: 3 gaps closed on 3 tracks |
| 178 | `gap-close-sync` | unchanged wholetimeline |  | Ok (changed) | Ok (changed) | - | gap-close-sync: 1 span closed, 10 ticks |
| 179 | `fill-gap` | 2 |  | Err(NoClip) (no change) | Err(NoClip) (no change) | - | fill-gap: no such clip; select the clip it acts on |
| 180 | `fill-gap-before` | 2 |  | Err(NoClip) (no change) | Err(NoClip) (no change) | - | fill-gap-before: no such clip; select the clip it acts on |
| 181 | `butt` | 2 |  | Err(AlignNone) (no change) | Err(AlignNone) (no change) | - | butt: align-end-here or align-here needs a selected clip, butt two on one track |
| 182 | `track-dup` | 2 |  | Err(TrackDup) (no change) | Err(TrackDup) (no change) | - | track-dup: no track to duplicate: select a clip on it, at most 9 tracks of a kind |
| 183 | `goto-in` | unchanged navigation |  | Err(MarkUnset) (no change) | Err(MarkUnset) (no change) | - | goto-in: that mark is not set |
| 184 | `goto-out` | unchanged navigation |  | Err(MarkUnset) (no change) | Err(MarkUnset) (no change) | - | goto-out: that mark is not set |
| 185 | `clip-center-marks` | unchanged marks |  | Err(CenterMarks) (no change) | Err(CenterMarks) (no change) | - | clip-center-marks: clip-center-marks needs the in and out marks |
| 186 | `marker-clips` | unchanged markers |  | Ok (changed) | Ok (changed) | - | marker-clips: 1 marker added |
| 187 | `marker-selection` | unchanged markers |  | Err(NoClip) (no change) | Err(NoClip) (no change) | - | marker-selection: nothing selected |
| 188 | `split` | 1 Split | cut the clip in two at the playhead (Add Edit / Blade) | Err(NoClip) (no change) | Ok (changed) | V1, A1 |  |
| 189 | `{` | 2 | move the selected clip's tail one frame earlier (kind 2, see [) | Err(NoClip) (no change) | Err(NoClip) (no change) | - | {: no such clip; select the clip it acts on |
| 190 | `}` | 2 | move the selected clip's tail one frame later (kind 2, see [) | Err(NoClip) (no change) | Err(NoClip) (no change) | - | }: no such clip; select the clip it acts on |
| 191 | `zoom0` | unchanged view |  | Ok (no change) | Ok (no change) | - |  |
| 192 | `size` | 3 video | step the clip's reel through its size policy (letterbox, fill, stretch, adopt) | Err(NoClip) (no change) | Ok (changed) | V1 clip 1 | size on V1 clip 1 |
| 193 | `unmark` | unchanged markers |  | Err(Marker) (no change) | Err(Marker) (no change) | - | unmark: no marker at 00:00:00:05 |
| 194 | `gap` | 2 |  | Err(NoClip) (no change) | Err(NoClip) (no change) | - | gap: no such clip; select the clip it acts on |
| 195 | `close-gaps sync` | unchanged wholetimeline |  | Ok (changed) | Ok (changed) | - |  |
| 196 | `track+ video` | unchanged wholetimeline |  | Ok (changed) | Ok (changed) | - |  |
| 197 | `track-` | 2 |  | Err(NoTrack) (no change) | Err(NoTrack) (no change) | - | track-: no such track |
| 198 | `freeze` | unchanged wholetimeline |  | Ok (changed) | Ok (changed) | - |  |
