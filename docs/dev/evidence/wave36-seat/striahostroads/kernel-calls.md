# STRIAHOSTROADS (SR1352 onward): the kernel Player's calls, for the bench

Read-only: this arc changes no kernel file. Each commit's census is a content search (`git grep`) over `unaos/crates` at the
sha `git rev-parse origin/exec-striaunited-kernel` gave when the commit was cut (named in each section).

## Commit C — SR1352 CANCEL-DECLINES (kernel sha 4d05e3395d1a08bb9e584600de46fffe446fc4f0)

### KERNEL LINES THAT STOP COMPILING

NONE. The pub items this commit adds: `face::cancel_live`, `face::Cancelled`, `face::notes::nothing_to_cancel_note`; it changes
no existing item's shape. Census at 4d05e3395: `cancel_live` 0, `nothing_to_cancel_note` 0, `Cancelled` 1 (vplay.rs:2137,
`Entered::Cancelled`, another enum's variant: no clash), `face::words` 0, `Faced` 0. `Route` / `Effect` unchanged (vplay.rs:2244
matches `Route::Cancel`, unchanged).

### The call (replaces vplay.rs@4d05e3395:2244)

Today: `Route::Cancel => return None,` — every Escape that reaches the cancel road is declined, and a live drag is NOT dropped.

After (the editor's own state answers; `None` stays THE decline, no Route / Effect variant):

```rust
Route::Cancel => {
    let mut g = EDIT.lock();
    let e = g.as_mut().filter(|e| e.path == path)?;
    let l = /* the band's Layout, as edit_press reads it */;
    let c = timeline_core::face::cancel_live(&mut e.face, &mut e.st, &l, None); // None: this face keeps no find text (until commit P's WordState)
    if c.noted { /* band_note_set(None): the held header's live note goes with it */ }
    return c.ended.then(|| { /* BAND_DIRTY.store(true, ..) */ ms }); // nothing ended: None = DECLINED, the earlier taker still gets Escape
}
```

The kernel has no platform jobs on this road (no export / loudness / proxy / normalize job is stopped by Escape there today),
so `c.chain` needs no arm. A TYPED `cancel` on the band (`edit_line` -> `edit_word_road`): `face::word_road` answers
`Worded::Platform(Plat::Cancel)`; perform the same `cancel_live`, and when `!c.ended` write
`timeline_core::face::notes::nothing_to_cancel_note()` to the band's note (`band_note_set`).

What a person on UnaOS notices: Escape during a drag on the band drops the drag (before: the key was declined and the drag
stayed); Escape with help up / the entry line open / nothing live: unchanged (dismiss / close / declined). A typed `cancel`
with nothing live says `cancel: nothing to cancel` (once the bench routes typed words through `word_road`).

Caller-side decline lines this deletes: none exist at 4d05e3395 (the arm itself is the decline, `return None`); any line the
bench has added since to decline Escape "when nothing is live" on its newer tip is replaced by `c.ended` (the bench names it).

### The UnaOS face as a ring-3 caller (STRIA.ELF; the kernel Player until STRIAHOME, SR10263, lands)

The editor leaves the kernel for `unaos/crates/user-stria` (no_std + alloc, a global allocator, no kernel services). Commit C's
items from there: `timeline_core::face::cancel_live(&mut face_state, &mut editor_state, &layout, None)` on the app's own
`face::State` / `EditorState` and the `view::Layout` it paints its band with; decline = the app's key handler returning
"not taken" to its window's input dispatch (or `face::dispatch`'s `false` when it walks `face::ORDER`). Nothing in it reads a
kernel lock, a std path or a kernel-only type: `cancel_live` takes plain `&mut` borrows and allocates nothing; the note is an
`alloc::string::String`. Evidence: `cargo check -p timeline_core --no-default-features` (no_std + alloc) rc in suites-C.md.

## Commit N — SR1353 THE LIST AND INFO WORDS (kernel sha a764e87ca56419c0d3cad89c1e49cb44f9a42d34)

### KERNEL LINES THAT STOP COMPILING

NONE. Changed pub items: `face::Faced` (`width` -> `layout`, + `facts`, `vocab`), `face::Own` (+ `Note`, `Pick`), `face::Plat`
(+ `InfoLine`), `face::HelpTable` (a private field), `face::NoteFacts` (+ a defaulted `fit`), `face::info` (+ `playhead_info_*`),
new `face::says`, `face::keys_for_in` / `action_of_in`. Census at a764e87ca over `unaos/crates`: `Faced` 0, `Worded` 0, `Plat::` 0,
`Own::` 0, `face::Class` / `Class::{Editor,Core,Platform,HostRoad}` 0, `NoteFacts` 0, `face::says` 0; `HelpTable` is built only by
`HelpTable::ring` (vplay.rs:3942) and named as a return type (`fn ring_table() -> HelpTable {`): no struct literal. The bench's
DESIGN-WORDROAD.md (docs at that tip) plans a `Faced { .., width }`: its code must take the new literal (faced-migration.md).

### The UnaOS face's calls (STRIA.ELF; the kernel Player until STRIAHOME lands), ring-3 no_std + alloc

Every one of the 31 words below is ONE call, `face::word_road(w, Faced { .., layout, facts: &face::NoFacts, vocab: &face::NoVocab })`,
which performs it and writes the note storage in the host's order (`face::Line`); the face supplies only its band `Layout`
(the hover and view words read it) and paints `notes` as it does. Nothing in `face::says` / `face::info` touches a lock, a
std path or a kernel type (no_std check rc 0, suites-N.md).

| word(s) | the core fn word_road runs | what a person on UnaOS sees that they did not |
|---|---|---|
| words, key-for, key-of | says::words / key_for / key_of over `HelpTable::keys` (the ring labels) | the words and the keys that fire them on THIS keyboard |
| stats, sources-info, clip-info, track-info, doc-info, view-info, playhead-info, undo-info, marks-info, transition-info, marker-info | info::*_said / *_note (doc-info / undo-info with NoFacts: "untitled, never saved", no save named) | the info lines the host shows |
| used, unused, transitions, markers, gaps (+ all, longest, shortest), selection, marker-list, transition-list, track-list, selection-list, source-list, clip-list, clipboard-info | says::* | the list lines |
| used-prev, used-next, gap-longest, gap-shortest | says::* (they seek: `plan.seek`) | the step lands the playhead and says where |
| info | `Plat::InfoLine`: the face's standing line; with none, `face::info::info_said(ed, w, &face::NoFacts)` noted on the band | the selection's media line (as a note: the standing line's clock is the face's, absent) |

## Commit E — SR1354 THE EDIT WORDS (kernel sha a764e87ca56419c0d3cad89c1e49cb44f9a42d34)

### KERNEL LINES THAT STOP COMPILING

NONE. Changed pub items: `EditorState::verb` (resolves `editor::spelled` first; same signature), `editor::slipslide_word`
(takes `nudge` / `roll`), `face::slipslide_word` (now the editor's), new `editor::{SPELLINGS, spelled, SPEED_CYCLE, TITLE_SECS,
speed_word, speed_verb, next_speed, rspeed_cycle, add_title}`, `face::edits`, `face::Own::{Marks, EntryEdit}`, three refusal
consts in `face::notes`, `keys::ROWS` (six rows' `answer` value), `editor::NOSEL` (+4 rows). Census at a764e87ca: every new
name 0; `slipslide_word` 0; `Answer::` / `NOSEL` / `editor::verb` named only in comments (vplay.rs) and `st.gap_select(verb, at)`
(vplay.rs:2277, the dur half commit T replaces).

### The UnaOS face's calls (STRIA.ELF; the kernel Player until STRIAHOME lands)

| word(s) | the call | what a person on UnaOS sees that they did not |
|---|---|---|
| speed, rspeed (bare), title, nudge±10, roll±10, swap-*-sync, duration±ripple, close-sync, close-all | `EditorState::verb(w)` on the editor road (`word_road` answers `Worded::Editor`), its plan `perform::verb` | each acts (before: "not a face word"); the ±10 steps also from their chords once the ring carries Ctrl+arrows (owed: no byte) |
| in, out [<tc>] | `word_road`: `Worded::Done(plan)`, `plan.save` when the marks changed; the refusal on `notes.error` | the in / out marks from typed words, with the host's refusals |
| title-ink-edit, title-size-edit, retitle-edit | `word_road`: the entry line opens seeded (`EntryState`), or the refusal | the title's ink / size / text editable from the entry line |

## Commit P — SR1355 PICKS, FIND, GOTO, TC, GRADE-SLIDER, ROWS; HostRoad DELETED (kernel sha a764e87ca56419c0d3cad89c1e49cb44f9a42d34)

### KERNEL LINES THAT STOP COMPILING

NONE. Changed pub items: `face::Class` (`HostRoad` deleted), `face::Worded` (`HostRoad` deleted), `face::Own` (+ `Tc`, `Find`,
`GradeSlider`), `face::State` (+ `tc`), `face::Faced` (+ `words: &mut WordState`), `face::NoteFacts` (+ defaulted `canvas`), new
`face::picks` (`lay`, `WordState`, `tc_unit_of`, `goto_target`, `view_selection_span`, `source_select_line`, `GRADE_SLIDER_*`).
Census at a764e87ca: `HostRoad` 0, `WordState` 0, `Faced` 0, `Own::` 0, `NoteFacts` 0; `face::State` is built only by
`State::default()` (no literal: `face::State {` 0), so the new field compiles there.

### The UnaOS face's calls (STRIA.ELF; the kernel Player until STRIAHOME lands)

`Faced` gains `words: &mut face::WordState` (the face keeps one beside its `face::State`); faced-migration.md has the literal.

| word(s) | the call | what a person on UnaOS sees that they did not |
|---|---|---|
| clip-pick, source-select, transition-pick, marker-pick, deselect-track, select-at-markers, select-view, view-selection, goto | `word_road` (`Worded::Done`, `plan.seek` when the playhead moved) | picks by number, selects, the view brought to the selection, typed goto |
| tc | `word_road`; the band's readout reads `e.face.tc` (`view::tc_readout(tl, playhead, unit)` when `Some`) | `t` / typed `tc` steps the readout (the key row stays Host until KEYROWS-HOSTROADS) |
| find-clip, find-next, find-prev | `word_road` with the face's `WordState`; Escape: `cancel_live(.., Some(&mut words.find))` | find a clip by reel / title text and step through the matches |
| grade-slider | `word_road` (the slider's channel in `e.face.grade_slider`) | the slider armed by a typed word |
| rows-up, rows-down | `word_road` over the band layout | the band's rows scroll by word |
| reel-length | `Worded::Platform(Plat::Open)`: the face's file length (`SourceIndex::duration`), else `not_here_note` | `reel-length: not on this face yet` (unchanged meaning, now named a platform piece) |

### `not_here_note` after P: only a Platform word a face has no performer for (MEASURE condition 5)

Every word is now Editor, Core or Platform. What the UnaOS face shows for each `Plat` once it routes typed words through
`word_road` (its performers measured at vplay.rs@4d05e3395 in SR1347's kernel-calls.md; a764e87ca has not adopted the road,
so TODAY every one of these, typed, says "not a face word"):

| Plat | words | performer on UnaOS | shows |
|---|---|---|---|
| Play, Shuttle, Stop | play, shuttle-, shuttle+, stop | the Player's transport (`shuttle_key`) | acts |
| Cancel | cancel | `face::cancel_live` (SR1352) | ends a live thing; typed with nothing live: `cancel: nothing to cancel` |
| Meters | meters-reset | `meter_reset` | acts |
| SeqRate | seqrate | the Player's seqrate arm | acts |
| InfoLine | info | none (no standing line with its clock); its text: `face::info::info_said(&e.st, w, &face::NoFacts)` -> `Said::Note(t)` to the band's note, `Said::Error(e)` to its error | the selection's media line as a note (MEASURE condition 4: the call the bench adds; it lacks only the standing line's clock and the reel summary, a fact NoFacts omits) |
| Open | open-recent, relink-edit, relink, keys-save, keys-save!, keys-load, reel-length | none | `<w>: not on this face yet` |
| Document | save, recover, changed, undo-saved, redo-saved, goto-saved | none as words (the Player saves through its own job) | `<w>: not on this face yet` |
| Export | export, export-* , preset, export marker(s), export-preset | none as words (`nle export` is a shell verb) | `<w>: not on this face yet` |
| Loop | loop, loop-marks, play-around, play-marks, through-marks | none | `<w>: not on this face yet` |
| Sequence | seq, seq-holes, seq-retry, seq-relink, seq-edit | none | `<w>: not on this face yet` |
| Measure | loudness, normalize | none | `<w>: not on this face yet` |
| Proxy | proxy, proxy-off, proxy-all | none | `<w>: not on this face yet` |
| Still | frame | none | `<w>: not on this face yet` |
| Bin | bin-sort, bin-filter | none (no bin Surface) | `<w>: not on this face yet` |

## Commit T — SR1356 NOSEL-TRANSITION and NOSEL-VERBS (kernel sha a764e87ca56419c0d3cad89c1e49cb44f9a42d34)

### KERNEL LINES THAT STOP COMPILING

NONE. Changed pub items: `editor::Acted` (+ `Edit { track, at }`), `EditorState::acting_cut`, `editor::cut_words`, `editor::NOSEL`
(+ 9 rows), `NoSel::Transition` (doc only). Census at a764e87ca: `acting_cut` / `cut_words` 0; the kernel's two `Acted`
matches end in `_ =>` (vplay.rs:3607, :6066), so the new variant compiles there; `NoSel::Transition` and `gap_select` are kept,
so vplay.rs:2276-2278 still compile.

### The call, and the lines it deletes

vplay.rs@a764e87ca:2276-2278 (`if st.selection.is_none() && nosel_kind(verb) == Some(NoSel::Transition) && shown_clip(..)
.is_none() { st.gap_select(verb, at); }`) GO: `EditorState::verb` now finds the edit itself (`acting_cut`). While they stay,
nothing breaks: they pre-select the fade to black over the playhead, and the core's rule steps aside for a selected transition.
What a person on UnaOS notices once they go: `dur-` / `dur+` / `xfade` / `xfade-curve` with nothing selected act on the edit at
or beside the playhead (the earlier of two equidistant edits), and the band's note names it (`on V1 cut at 00:00:00:10`);
`speed` / `rspeed` act on the clip under the playhead (kind 3).

## The UnaOS face as a RING-3 caller: the whole arc (STRIA.ELF, no_std + alloc; the kernel Player until STRIAHOME lands)

Checked at this tree: `cargo check -p timeline_core --no-default-features` rc 0 (no_std + alloc: suites-T.md); the four modules
this arc added or grew (face/says.rs, edits.rs, picks.rs, words.rs) name no `std::` path, no lock, no `static mut` (a content
search, empty), and take only plain `&` / `&mut` borrows of values a ring-3 app constructs itself (`EditorState::new`,
`face::State::default()`, `HelpState` / `EntryState` / `NoteState` / `WordState::default()`, `HelpTable::ring(&arrives)`,
`view::Layout` from `face::picks::lay` or `Layout::of_role`). NOTHING in the core needs a kernel service: none found.

| item | the core call | what the face supplies |
|---|---|---|
| a typed line / a key's word | `face::word_road(w, Faced { ed, st, help, table, entry, notes, layout, facts: &NoFacts, vocab: &NoVocab, words })` | its states (above), its band `layout`, its paint of `notes` |
| `Worded::Editor` | `EditorState::verb(w)` then `face::perform::verb(&r, ed, at, changed)` | perform the plan: repaint, save its document, seek its picture |
| `Worded::Done(plan)` | performed already (the 13 view rows + Note / Pick / Marks / EntryEdit / Tc / Find / GradeSlider) | the plan: repaint; `seek` when `Some`; `save` only for `in` / `out` |
| `Worded::Platform(p)` | the face's piece, else `face::not_here_note(w)` | Play / Shuttle / Stop: its transport; Cancel: `cancel_live` + its jobs; Meters, SeqRate: its arms; InfoLine: `face::info::info_said(ed, w, &NoFacts)` as a band note; the rest: not here (table above) |
| Escape / `cancel` | `face::cancel_live(&mut st, &mut ed, &layout, Some(&mut words.find))`; declined = its key handler answers "not taken" | its jobs, only when `!c.chain` |
| the `Line` write order | inside `word_road` (it writes `notes`) | nothing: paint `notes.error` / `notes.note` |
| NoFacts / NoVocab | the omission rule (a clause naming a missing fact dropped) | nothing |
| `tc` | `State.tc` (set by `word_road`) | its readout's paint: `view::tc_readout(&tl, playhead, unit)` |
| find | `WordState.find` (set by `word_road`, cleared by `cancel_live`) | keep one `WordState` per open document |
| the transition rule | inside `EditorState::verb` (`acting_cut`) | nothing; its note via `face::notes::acted_tail(&ed)` |

## NOSEL-VERBS-ALL NV1 — SR1389 (kernel sha a764e87ca56419c0d3cad89c1e49cb44f9a42d34, the local origin/exec-striaunited-kernel)

### KERNEL LINES THAT STOP COMPILING

NONE. Changed pub items: `editor::NOSEL` (+ 39 rows; its type unchanged). Census at a764e87ca over `unaos/crates`: `NOSEL` 11
(comments and the `nosel_kind` call), `nosel_kind` 1 (vplay.rs:2276), `NoSel::` 2, `refusal_note` 7 (calls, unchanged
signature), `NOSEL_VERBS_ALL` 0.

What the UnaOS face (STRIA.ELF; the kernel Player until STRIAHOME lands) shows: nothing new. Every word of NV1 answers and
refuses as before through `EditorState::verb`; its band note is `refusal_note`'s, unchanged for these rows.

## NOSEL-VERBS-ALL NV2 — SR1390 (kernel sha a764e87ca56419c0d3cad89c1e49cb44f9a42d34, the local origin/exec-striaunited-kernel)

### KERNEL LINES THAT STOP COMPILING

NONE. Changed pub items: `EditError` (+ `NothingUnder`), `EditorState::acting_clip` (its not-found error), `NOSEL` (+ 11
rows), `select_same_attrs` (its nothing-selected error). Census at a764e87ca: no exhaustive `match` on `EditError` in
`unaos/crates` (the kernel builds `EditError::NoClip` / `NoSource` and prints through `refusal_note`); `acting_clip` is read
once, `.ok()` (vplay.rs:6120); `refusal_note` 7 calls, signature unchanged.

What the UnaOS face (STRIA.ELF; the kernel Player until STRIAHOME lands) shows: its band note is `refusal_note`'s, so the
same sentences as the host: a nothing-selected Need word names what to select; a kind-3 / track word with nothing under the
playhead says so (vplay.rs's `Q` mute with nothing under it: `mute: no such clip; nothing under the playhead (select the
clip it acts on)`, was `mute: no such track`).

## NOSEL-VERBS-ALL NV3 — SR1391 (kernel sha a764e87ca56419c0d3cad89c1e49cb44f9a42d34, the local origin/exec-striaunited-kernel)

### KERNEL LINES THAT STOP COMPILING

NONE. Changed: `editor::NOSEL` (+ 29 rows), `EditorState::attrs_show_note` and `EditorState::fill_gaps_with` (bodies only; same
signatures). The kernel names neither fn (census at a764e87ca: `attrs_show_note` 0, `fill_gaps_with` 0).

What the UnaOS face (STRIA.ELF; the kernel Player until STRIAHOME lands) shows: through `EditorState::verb` the 21 kind-3 and 5
track words act with nothing selected on the clip under the playhead / its track, one undo step, and its band note names the
clip (`face::notes::acted_tail`), as on the host.

## NOSEL-VERBS-ALL NV4 — SR1392 (kernel sha a764e87ca56419c0d3cad89c1e49cb44f9a42d34, the local origin/exec-striaunited-kernel)

### KERNEL LINES THAT STOP COMPILING

NONE. Changed: `editor::NOSEL` (+ `kind`, `ease` as `NoSel::Transition`); no signature changed.

What the UnaOS face (STRIA.ELF; the kernel Player until STRIAHOME lands) shows: through `EditorState::verb`, `kind` / `ease` with
nothing selected step the transition at the edit nearest the playhead, and its band note names the cut. NOTE for the bench:
vplay.rs@a764e87ca:2276-2278 pre-selects a gap (`gap_select`) when `nosel_kind(verb) == Some(NoSel::Transition)` and no clip
is shown; since NV4 that test also holds for `kind` / `ease`. Those lines still compile; they go once the bench adopts SR1356
(the core finds the edit itself), as kernel-calls.md's T section says.
