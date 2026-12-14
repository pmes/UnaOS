# NOSEL-VERBS-ALL (SR1389-SR1392): DESIGN — one nothing-selected kind for each of the 78 owed Editor words

Base 7ea612033 (fast-forwarded from 58b35539e; rc 0). No cargo in this phase: "today" is nosel-verbs-all.md (measured at
58b35539e on tests/nosel.rs's fixture: V1 and A1 hold A[0,20)@0 and B[0,10)@30, V2 holds B[0,10)@30; playhead 5; nothing
selected). R136 (Peter, verbatim): "whatever others do on nothing selected".

## The rules this design keeps
- **The behaviour comes from THE dispatch only.** It is one `NOSEL` row per word, read by `EditorState::verb` -> `nosel`. There
  is no face code: both faces get it by calling `verb`.
- **No new kind.** All 78 fit the existing kinds: `Need`, `Attr(Aim)`, `Track(Aim)`, `Transition` and `Same(Why)`.
- **A refusal caused by nothing being selected says what to select.** For a `Need` word, `refusal_note` already turns `NoClip`
  into `"<w>: no such clip; select the clip it acts on"`. The words whose refusal text does not name a selection are handled
  in Q3 / Q4 below.
- **Refusals for other reasons keep their text.** A missing argument, no marks or no marker at the playhead is not a
  selection refusal, so those texts stay as they are.
- **The owed-list test ends empty.** `NOSEL_VERBS_ALL` shrinks per commit (78 -> 38 -> 28 -> 2 -> 0). In the last commit the
  test becomes `strianosel_every_editor_word_has_a_row`: every `face::words` `Class::Editor` row (289) has a `NOSEL` row, so
  a new Editor word without one goes red (go-red: drop one row).
- **One file is the record.** Every row's kind is pinned in the ONE table test, `tests/nosel.rs strianosel_per_word_table`,
  which runs each word bare on the fixture: the answer, what moved, and the selection after. A word whose behaviour moves
  also gets a by-name test.

"Major editors" is recalled from memory, with no network: FCP = Final Cut Pro X; Pr = Premiere Pro; Avid = Media Composer;
Resolve = DaVinci Resolve. "Recalled (low)" means I am not confident. In those rows the kind comes from the existing kinds'
logic: the word's sibling already in `NOSEL`.

## The table, grouped by proposed kind (78 rows)

### Attr(Aim): acts on THE clip under the playhead on the target tracks (kind 3: lent, one undo step, nothing selected after) — 21 words

| word | today (measured) | major editors (recalled) | kind | MOVES | pin |
|---|---|---|---|---|---|
| `gain` | Ok: it already acts on the clip under the playhead through the `gain-` row's fallback | FCP: volume commands act on the clip under the playhead with nothing selected (recalled, moderate); Pr: needs a selection | Attr(Audio) | no: the note now also names the clip | per_word_table |
| `fade-in` | Err(NoClip) | FCP: fades on the clip under the playhead (recalled, low); sibling `fade-both` is Attr(Audio) | Attr(Audio) | yes | per_word_table + by name |
| `fade-out` | Err(NoClip) | as fade-in | Attr(Audio) | yes | per_word_table + by name |
| `env-curve` | Err(NoClip) | recalled (low); siblings `env` / `env-` / `env+` / `env-del` are Attr(Audio) | Attr(Audio) | yes | per_word_table + by name |
| `pip` | Err(NoClip) | FCP: transform resets act on the clip under the playhead (recalled, low); sibling `pip key` is Attr(Video) | Attr(Video) | yes | per_word_table + by name |
| `pip left` / `pip right` / `pip up` / `pip down` | Err(NoClip) | as pip | Attr(Video) | yes | per_word_table + by name |
| `crop` | Err(NoClip) | siblings `crop-l+` .. `crop-b-` are Attr(Video) | Attr(Video) | yes | per_word_table + by name |
| `scale-` / `scale+` | Err(NoClip) | as pip; sibling `size` is Attr(Video) | Attr(Video) | yes | per_word_table + by name |
| `title-size-` / `title-size+` / `title-align` / `title-ink` / `title-style` | Err(NoClip) | recalled (low): title styling needs the title in the inspector; by the kind-3 logic, the title the picture shows at the playhead (V tracks, top first) | Attr(Video) | yes | per_word_table + by name |
| `opacity-ease` | Err(NoClip) | siblings `opacity-key` / `opacity-unkey` are Attr(Video) | Attr(Video) | yes | per_word_table + by name |
| `pitch` | Err(NoClip) | goes with `speed`, which is Attr(Either) (SR1356) | Attr(Either) | yes | per_word_table + by name |
| `reset-attrs` | Err(Reset) "reset-attrs: select at least one clip" | FCP: Reset Attributes acts on the clip under the playhead (recalled, low) | Attr(Either) | yes | per_word_table + by name |
| `attrs` | Err(Attrs) | read-only: it shows the clip under the playhead (kind-3 logic) | Attr(Either) | yes | per_word_table + by name |

The table has 13 rows for 21 words: 5 rows list several words (pip left/right/up/down, scale-/+, and the five title words).

### Track(Aim): acts on the TRACK of the clip under the playhead (the target track first) — 5 words

| word | today | major editors (recalled) | kind | MOVES | pin |
|---|---|---|---|---|---|
| `track-gain` | Ok: it already acts through the `track-gain-` row's fallback (editor.rs:1647 pins it) | the track-level control needs no clip (Pr / Avid mixer) | Track(Audio) | no: the note now also names the track | per_word_table |
| `close-gaps` | Err(NoClip): the word works on the selected clip's track | Pr: Close Gap (recalled, low); by the existing logic it is a track word like `mute` / `track-lock` | Track(Either) | yes (Q2) | per_word_table + by name |
| `close-gaps keep` | Err(NoClip) | as close-gaps | Track(Either) | yes (Q2) | per_word_table + by name |
| `fill-gaps` | Err(NoClip): the selection's track | as close-gaps | Track(Either) | yes (Q2) | per_word_table + by name |
| `fill-gaps-before` | Err(NoClip) | as close-gaps | Track(Either) | yes (Q2) | per_word_table + by name |

### Transition: acts on the transition at the edit at or nearest the playhead (SR1356's `acting_cut`, the earlier edit on a tie) — 2 words

| word | today | major editors (recalled) | kind | MOVES | pin |
|---|---|---|---|---|---|
| `kind` | Err(Transition) | FCP / Resolve: a transition command with nothing selected goes to the edit nearest the playhead (recalled, moderate; the same reading SR1356 ruled for dur / xfade) | Transition | yes | per_word_table + by name |
| `ease` | Err(Transition) | as kind | Transition | yes | per_word_table + by name |

The `acting_cut` path for a non-audio word selects the transition (`select_transition`), as it does for `dur±`. With no
transition in reach the word runs its arm as before, with the same `Transition` refusal (the dur precedent).

### Need: needs a selection; refuses as before, and its NoClip refusal says what to select — 21 words

| word | today | major editors (recalled) | kind | MOVES | pin |
|---|---|---|---|---|---|
| `lift` | Err(NoClip) | Pr / Avid Lift works on In/Out marks; ours keeps a separate `lift-marks` (Same Marks), so bare `lift` is the selection's | Need | note only: gains "; select the clip it acts on" | per_word_table |
| `split-sel` | Err(NoClip) | names the selection by its own name (`split` is the kind-1 cut) | Need | note only | per_word_table |
| `goto-sel` | Err(NoClip) | seeks to the selection | Need | note only | per_word_table |
| `move-here` | Err(NoClip) | moves the selection | Need | note only | per_word_table |
| `duration-` / `duration+` | Err(NoClip) | goes with `duration±ripple`, ruled Need (ruling A) | Need | note only | per_word_table |
| `select-label` | Err(NoClip): bare reads the primary clip's label | needs the clip whose label it matches | Need | note only | per_word_table |
| `transition-all` / `transition-none` | Err(NoClip) / Err(NoClip) | a range command (every SELECTED cut); the single-edit form is `xfade` / `dur` (Transition) | Need | note only | per_word_table |
| `select-same-attrs` | Err(Attrs): its text is about attrs-copy | needs a primary clip | Need | yes, text only: Err(NoClip), "select the clip it acts on" (Q4) | per_word_table + by name |
| `match-attrs` | Err(Match): its text already names what to select | needs two or more | Need | no | per_word_table |
| `track-clear` / `track-clear-after` / `track-clear-before` | Err(TrackClear): "select a clip on it, or name its row" | destructive; no major editor clears a track with nothing selected (recalled, moderate) | Need (Q1) | no | per_word_table |
| `track-clear-marks` / `track-cut-marks` | Err(NoMarks(Both)) | as track-clear; the marks are checked first | Need (Q1) | no | per_word_table |
| `clips-to` | Err(NoTrack): bare lacks its track argument | moves the selection | Need | no | per_word_table |
| `rtrim` / `slip` / `slide` / `nudge` | None: the face says the usage (they need an argument) | siblings `slip±` / `slide±` / `nudge±` are Need | Need | no | per_word_table |

The table has 13 rows for 21 words.

### Same(Why): no selection is involved; unchanged — 29 words

| word(s) | today | why | kind | MOVES | pin |
|---|---|---|---|---|---|
| `paste-over`, `insert-all` | Err(NoClip): nothing on the clipboard / no source loaded | siblings `paste-insert` / `insert` are Same(Source) | Same(Source) | no | per_word_table |
| `insert-marked-all`, `gap-select`, `in--`, `in++`, `out--`, `out++` | NoMarks / Ok / MarkUnset | the export marks; siblings `insert-marked`, `in-` .. `out+` | Same(Marks) | no | per_word_table |
| `marker colour`, `marker range`, `marker marks`, `marker-at-marks`, `marker-clear-marks`, `marker-every`, `marker-keep-marks`, `marker-snap`, `marker-renumber`, `marker-trim-marks` | Marker / NoMarks / Marks | the playhead's marker or every marker; siblings `marker-left` / `unmark` | Same(Markers) | no | per_word_table |
| `through`, `select-here`, `select-video`, `select-audio`, `select-short`, `select-gaps-short` | Ok (select) / ShortLength (an argument word) | they make a selection; siblings `select-under` / `select-same` | Same(Select) | no | per_word_table |
| `track+ audio`, `freeze-all`, `snapshots`, `snapshot-drop` | Ok / Ok / Ok / Snapshot | the whole timeline; siblings `track+ video`, `freeze`, `snapshot` | Same(WholeTimeline) | no | per_word_table |
| `playhead-snap` | Ok: moves the playhead | navigation | Same(Navigation) | no | per_word_table |

Counts: Attr 21 + Track 5 + Transition 2 + Need 21 + Same 29 = 78.
- **Words that now ACT with nothing selected: 26.** These are 20 Attr (every Attr word but `gain`), 4 Track (every Track word
  but `track-gain`) and the 2 Transition words.
- **Text only:** `select-same-attrs` (Q4).
- **The note only:**
  - `gain` and `track-gain` already act today, and their note now names the clip / the track;
  - the nine Need words in NV2 gain "; select the clip it acts on".
- **Nothing moves** for the other 40.

## Questions for the seat
- **Q1 — track-clear words.** The five track-clear words are `Need` (proposed: destructive, and no editor I recall clears a
  track from nothing selected). The alternative is `Track(Either)`, as the existing logic would give for a "selected clip's
  track" word. With Need nothing moves.
- **Q2 — close-gaps / fill-gaps.** `close-gaps`, `close-gaps keep`, `fill-gaps` and `fill-gaps-before` are `Track(Either)`
  (proposed). The Track rule reads the clip under the playhead, so with the playhead in a gap on every target track they
  refuse NoClip as today. The alternative is Need: nothing moves.
- **Q3 — the select sentence for Attr / Track refusals.** With nothing under the playhead, Attr / Track words refuse
  `"<w>: no such clip"`, which does not say what to select. Proposed: `refusal_note` gains `(Attr | Track, NoClip)` ->
  `"<w>: no such clip; nothing under the playhead (select the clip it acts on)"`. This moves the existing rows' text too:
  the `striakbandrefusal_note_is_word_colon_why` line `"opacity-: no such clip"`, plus every host pin of an Attr / Track
  word's NoClip note. I will list those by search BEFORE commit 3 changes anything. The alternative is to leave the text
  (owed: NOSEL-REFUSAL-TEXT).
- **Q4 — select-same-attrs.** With nothing selected, `select-same-attrs` refuses `NoClip` (so the Need sentence) instead of
  `Attrs`, whose text is about `attrs-copy`. It is one arm line in editor.rs; with a selection, nothing changes.

## Expectations that will change (found by search at 7ea612033; old -> new; each confirmed red by its binary before it is touched)
Method, as in SR1356: each pin keeps its nothing-selected REFUSAL, unchanged, measured where the word still refuses (the
playhead past `timeline.end()`, or in a gap for Track words). Lines are only added (a playhead line before, a reset after).
The new behaviour is pinned in `tests/nosel.rs`.

| file:line | word | old | new |
|---|---|---|---|
| timeline_core src/editor.rs:2347 | crop | Err(NoClip) at the fixture playhead | the same, at end + 10 |
| src/editor.rs:2508 | fade-in | Err(NoClip) | the same, past the end |
| src/editor.rs:4351 | title-style | Err(NoClip) | the same, past the end |
| src/editor.rs:5728 | env-curve | Err(NoClip) | the same, past the end |
| src/lib.rs:8443 | pitch | Err(NoClip) "nothing selected" | the same, past the end |
| tests/ops.rs:677 / 3497 | close-gaps / close-gaps keep | Err(NoClip) | the same, playhead in a gap |
| tests/ops.rs:1742 / 2505 / 2931 | pip / scale+ / pip left | Err(NoClip) | the same, past the end |
| tests/ops.rs:4806 | opacity-ease | Err(NoClip) | the same, past the end |
| tests/ops.rs:7261 | reset-attrs | Err(Reset) | the same, past the end |
| tests/ops.rs:8450 | attrs | Err(Attrs) | the same, past the end |
| tests/ops.rs:8649 / 8835 | fill-gaps / fill-gaps-before | Err(NoClip) | the same, playhead in a gap |
| tests/ops.rs:9050 | select-same-attrs | Err(Attrs) | Err(NoClip) (Q4) |
| handlers/stria/tests/nle.rs:5061 | close-gaps | "close-gaps: no such clip" | the same, playhead in a gap (+ Q3's text if ruled) |
| nle.rs:7670 / 9605 / 14156 | pip / scale+ / title-size+ | "<w>: no such clip" | the same, past the end (+ Q3's text if ruled) |
| nle.rs:26029 / 26753 | fill-gaps / fill-gaps-before | "<w>: no such clip" | the same, playhead in a gap (+ Q3) |
| nle.rs:27871 | select-same-attrs | "select-same-attrs: attrs: attrs-copy one selected clip, .." | "select-same-attrs: no such clip; select the clip it acts on" (Q4) |
| nle.rs:22007 / 22028 / 34002 | goto-sel / move-here / duration+ | "<w>: no such clip" | "<w>: no such clip; select the clip it acts on" (Need) |
| tests/nosel.rs | NOSEL_VERBS_ALL | 78 words | shrinks per commit; in commit 4 the test becomes every-Editor-row-has-a-row |

Two cases may move a pin the search did not find, and none will be changed without being listed:
- a pin that runs a moving word with nothing selected while the playhead is over a clip, written in a shape the search
  missed;
- kind / ease with nothing selected at a cut that carries a transition.

Such a pin goes red in the per-commit binary runs. It is then listed old -> new in that commit's changed-*.md and in a note
to the seat BEFORE its line changes.

## Commit split (one id each; whole test binaries green before each commit)

As built: `clips-to` moved from NV1 to NV2 (measured before NV1: see changed-NV1.md); Q3 ruled into NV2 by the seat.

| id | commit | rows | moves | owed list after |
|---|---|---|---|---|
| SR1389 | NV1 | the 29 Same rows, plus the 10 Need rows whose refusal is unchanged (match-attrs, the five track-clear words, rtrim, slip, slide, nudge): 39 rows | none | 39 |
| SR1390 | NV2 | the 9 Need rows that gain the select sentence, plus clips-to (its argument form `clips-to V2` refuses NoClip: nle.rs:24641), plus select-same-attrs (Q4): 11 rows; and Q3's sentence (ruled into NV2) | note text only | 28 |
| SR1391 | NV3 | the 21 Attr and 5 Track rows, and Q3's text if ruled | 24 words act; gain / track-gain note only | 2 |
| SR1392 | NV4 | kind and ease (Transition); `NOSEL_VERBS_ALL` deleted; the every-Editor-row test | 2 words act | empty |

## Testing (R143, the seat's rule)
- **While building:** by name.
- **Before EACH commit:** `cargo test -p timeline_core --no-fail-fast --lib --test nosel --test ops --test transition --test
  edits` (whole binaries, every file the commit touches). For a host change, `cargo test -p stria --test nle` and the other
  touched stria binaries. Plus the no_std check.
- **At NV4:** the full timeline_core + stria + stria-view + nle suites ONCE.
- **Go-red per commit:** drop one row, so the exact-list / every-row test goes red.
- **Gates and ledger-check:** once per commit; ONEFACE new=0.

## KERNEL LINES THAT STOP COMPILING (searched at origin/exec-striaunited-kernel = a764e87ca56419c0d3cad89c1e49cb44f9a42d34, the local ref, not fetched)
NONE expected. No signature changes: rows are only added to `NOSEL`, `refusal_note(verb, &EditError)` keeps its shape, and
`nosel_kind` and `NoSel::Transition` are unchanged. The kernel names these only through calls:
- `refusal_note` at vplay.rs:5359;
- `nosel_kind` and `NoSel::Transition` at vplay.rs:2276;
- `NOSEL_VERBS_ALL` 0 times, `select_same_attrs` 0.

Per commit the census is repeated at the bench's tip of the day.

What the UnaOS face notices once it routes words through `verb` (it already does for editor words): the same as the host,
because both faces call `verb`. The band note texts are `refusal_note`'s.
