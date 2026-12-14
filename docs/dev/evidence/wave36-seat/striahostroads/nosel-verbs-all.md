# NOSEL-VERBS-ALL (STRIAHOSTROADS T, LEDGER SR1356): the 78 Editor words with no nothing-selected kind yet

The owed set of the seat's ruling A, held EXACTLY by unaos/libs/media/timeline_core/tests/nosel.rs `NOSEL_VERBS_ALL` /
`striahostroads_nosel_verbs_all_is_exact` (a word added without a kind and without a place on the list goes red; the list
only shrinks). The next arc's input under R136 ("whatever others do on nothing selected"). No behaviour of any of them moved
in this arc.

MEASURED, not read off the code: each word typed bare through `EditorState::verb` (THE dispatch both faces call; the host
face's editor road adds only its note) on tests/nosel.rs's fixture (SR1312's: V1 and A1 hold A[0,20)@0 and B[0,10)@30, V2
holds B[0,10)@30; playhead 5; nothing selected), by a throwaway probe test at this commit's tree (not committed). Columns:
the answer, then what moved.

| # | word | today with nothing selected |
|---|---|---|
| 1 | `lift` | Err(NoClip): refuses NoClip; nothing changes |
| 2 | `kind` | Err(Transition): refuses Transition; nothing changes |
| 3 | `ease` | Err(Transition): refuses Transition; nothing changes |
| 4 | `pip` | Err(NoClip): refuses NoClip; nothing changes |
| 5 | `crop` | Err(NoClip): refuses NoClip; nothing changes |
| 6 | `track+ audio` | Ok: changes the timeline (1 undo step) |
| 7 | `close-gaps` | Err(NoClip): refuses NoClip; nothing changes |
| 8 | `paste-over` | Err(NoClip): refuses NoClip; nothing changes |
| 9 | `gain` | Ok: answers Ok, the timeline unchanged |
| 10 | `fade-in` | Err(NoClip): refuses NoClip; nothing changes |
| 11 | `fade-out` | Err(NoClip): refuses NoClip; nothing changes |
| 12 | `track-gain` | Ok: answers Ok, the timeline unchanged |
| 13 | `freeze-all` | Ok: changes the timeline (1 undo step); leaves (0, 1) selected |
| 14 | `scale-` | Err(NoClip): refuses NoClip; nothing changes |
| 15 | `scale+` | Err(NoClip): refuses NoClip; nothing changes |
| 16 | `insert-all` | Err(NoClip): refuses NoClip; nothing changes |
| 17 | `insert-marked-all` | Err(NoMarks(Both)): refuses NoMarks(Both); nothing changes |
| 18 | `marker colour` | Err(Marker): refuses Marker; nothing changes |
| 19 | `marker range` | Err(Marker): refuses Marker; nothing changes |
| 20 | `marker marks` | Err(Marker): refuses Marker; nothing changes |
| 21 | `pip left` | Err(NoClip): refuses NoClip; nothing changes |
| 22 | `pip right` | Err(NoClip): refuses NoClip; nothing changes |
| 23 | `pip up` | Err(NoClip): refuses NoClip; nothing changes |
| 24 | `pip down` | Err(NoClip): refuses NoClip; nothing changes |
| 25 | `title-size-` | Err(NoClip): refuses NoClip; nothing changes |
| 26 | `title-size+` | Err(NoClip): refuses NoClip; nothing changes |
| 27 | `title-align` | Err(NoClip): refuses NoClip; nothing changes |
| 28 | `title-ink` | Err(NoClip): refuses NoClip; nothing changes |
| 29 | `env-curve` | Err(NoClip): refuses NoClip; nothing changes |
| 30 | `split-sel` | Err(NoClip): refuses NoClip; nothing changes |
| 31 | `opacity-ease` | Err(NoClip): refuses NoClip; nothing changes |
| 32 | `transition-all` | Err(NoClip): refuses NoClip; nothing changes |
| 33 | `transition-none` | Err(NoClip): refuses NoClip; nothing changes |
| 34 | `snapshots` | Ok: answers Ok, the timeline unchanged |
| 35 | `through` | Ok: answers Ok, the timeline unchanged |
| 36 | `goto-sel` | Err(NoClip): refuses NoClip; nothing changes |
| 37 | `move-here` | Err(NoClip): refuses NoClip; nothing changes |
| 38 | `match-attrs` | Err(Match): refuses Match; nothing changes |
| 39 | `duration-` | Err(NoClip): refuses NoClip; nothing changes |
| 40 | `duration+` | Err(NoClip): refuses NoClip; nothing changes |
| 41 | `gap-select` | Ok: changes the timeline (1 undo step) |
| 42 | `reset-attrs` | Err(Reset): refuses Reset; nothing changes |
| 43 | `in--` | Err(MarkUnset): refuses MarkUnset; nothing changes |
| 44 | `in++` | Err(MarkUnset): refuses MarkUnset; nothing changes |
| 45 | `out--` | Err(MarkUnset): refuses MarkUnset; nothing changes |
| 46 | `out++` | Err(MarkUnset): refuses MarkUnset; nothing changes |
| 47 | `track-clear` | Err(TrackClear): refuses TrackClear; nothing changes |
| 48 | `track-clear-after` | Err(TrackClear): refuses TrackClear; nothing changes |
| 49 | `track-clear-before` | Err(TrackClear): refuses TrackClear; nothing changes |
| 50 | `track-clear-marks` | Err(NoMarks(Both)): refuses NoMarks(Both); nothing changes |
| 51 | `attrs` | Err(Attrs): refuses Attrs; nothing changes |
| 52 | `track-cut-marks` | Err(NoMarks(Both)): refuses NoMarks(Both); nothing changes |
| 53 | `fill-gaps` | Err(NoClip): refuses NoClip; nothing changes |
| 54 | `fill-gaps-before` | Err(NoClip): refuses NoClip; nothing changes |
| 55 | `marker-at-marks` | Err(Marks): refuses Marks; nothing changes |
| 56 | `marker-clear-marks` | Err(NoMarks(Both)): refuses NoMarks(Both); nothing changes |
| 57 | `select-here` | Ok: answers Ok, the timeline unchanged; leaves (0, 0) selected |
| 58 | `marker-every` | Err(Marker): refuses Marker; nothing changes |
| 59 | `marker-keep-marks` | Err(NoMarks(Both)): refuses NoMarks(Both); nothing changes |
| 60 | `marker-snap` | Err(Marker): refuses Marker; nothing changes |
| 61 | `select-same-attrs` | Err(Attrs): refuses Attrs; nothing changes |
| 62 | `marker-renumber` | Err(Marker): refuses Marker; nothing changes |
| 63 | `playhead-snap` | Ok: answers Ok, the timeline unchanged; moves the playhead |
| 64 | `marker-trim-marks` | Err(NoMarks(Both)): refuses NoMarks(Both); nothing changes |
| 65 | `select-video` | Ok: answers Ok, the timeline unchanged; leaves (0, 0) selected |
| 66 | `select-audio` | Ok: answers Ok, the timeline unchanged; leaves (1, 0) selected |
| 67 | `pitch` | Err(NoClip): refuses NoClip; nothing changes |
| 68 | `close-gaps keep` | Err(NoClip): refuses NoClip; nothing changes |
| 69 | `rtrim` | None: not answered bare (needs its argument): the face says its usage |
| 70 | `slip` | None: not answered bare (needs its argument): the face says its usage |
| 71 | `slide` | None: not answered bare (needs its argument): the face says its usage |
| 72 | `nudge` | None: not answered bare (needs its argument): the face says its usage |
| 73 | `clips-to` | Err(NoTrack): refuses NoTrack; nothing changes |
| 74 | `title-style` | Err(NoClip): refuses NoClip; nothing changes |
| 75 | `snapshot-drop` | Err(Snapshot): refuses Snapshot; nothing changes |
| 76 | `select-label` | Err(NoClip): refuses NoClip; nothing changes |
| 77 | `select-short` | Err(ShortLength): refuses ShortLength; nothing changes |
| 78 | `select-gaps-short` | Err(ShortLength): refuses ShortLength; nothing changes |
