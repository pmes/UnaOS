# `face::Faced` at STRIAHOSTROADS N (LEDGER SR1353): what a caller of `word_road` writes

For the UnaOS face's caller of `timeline_core::face::word_road` (STRIA.ELF, no_std + alloc; the kernel Player until
STRIAHOME, SR10263, lands). SR1345-SR1352's `Faced` carried the face's width alone; from SR1353 it carries the face's laid-out
tracks and its two fact traits, because the list / info / hover / view words read them.

## Old and new literal

| SR1345 .. SR1352 | SR1353 on |
|---|---|
| `Faced { ed: &mut e.st, st: &mut e.face, help: &mut e.hs, table: &e.help_table, entry: &mut e.entry, notes: &mut notes, width: band_w }` | `Faced { ed: &mut e.st, st: &mut e.face, help: &mut e.hs, table: &e.help_table, entry: &mut e.entry, notes: &mut notes, layout: band_layout, facts: &face::NoFacts, vocab: &face::NoVocab, words: &mut e.words }` (`words` from SR1355) |

- `layout: view::Layout` is the band's laid-out tracks as the face paints them (the same value its press / hit road reads).
  `layout.w` replaces `width`: the fit words (`zoom-fit`, `zoom-sel`) fill `layout.w`; `clip-info` / `track-info` read the
  hover under the pointer through it; `view-info`, the rows and view words read its rows and shown span.
- `facts: &dyn face::NoteFacts`: a face with no platform facts passes `&face::NoFacts`. Every method is defaulted; the
  omission rule drops a clause naming a missing fact (`doc-info` then says `untitled, never saved`; `undo-info` names no save;
  `words` lines are not fitted to a font, `NoteFacts::fit` returns the line whole).
- `vocab: &dyn face::EntryFacts`: a face with no exporter passes `&face::NoVocab` (the usage forms `words <text>` lists are
  then the core's; `export`'s is absent).
- `words: &mut face::WordState` (SR1355): the word road's own memory, the last `find-clip` text; the face keeps one beside its
  `face::State` (`WordState::default()` at open) and passes it to `cancel_live` too (`Some(&mut words.find)`).
- `face::State` gains `tc` (the readout's unit, default off): built by `State::default()` as today.
- `table: &face::HelpTable` is unchanged in type; it now also holds the face's key pairs (`HelpTable::keys`): build it with
  `HelpTable::ring(&arrives)` as today, and `key-for` / `key-of` / `words` answer with the ring's labels.

## The no-band rule

A caller with no band painted (no layout yet) does NOT call `word_road` for an `Own::Fit` word (`zoom-fit`, `zoom-sel`): it
keeps its own `no view` refusal (a fit into width 0 would succeed and squeeze the view; the bench's second measure,
DESIGN-WORDROAD.md at a764e87ca). Every other word may be sent with the last painted layout.

## What comes back

`Worded::Editor` (run `EditorState::verb` on the editor road), `Worded::Done(plan)` (repaint; seek when `plan.seek` is
`Some`: the pick / step words; `plan.save` is false for every list and info word), `Worded::Platform(p)` (perform the piece or
show `face::not_here_note(w)`; for `Plat::InfoLine` the text is `face::info::info_said(ed, w, &face::NoFacts)`, shown as a
band note when the face has no standing line), `Worded::NotAWord`
(`face::not_a_word_note`). The note storage (`notes`) already holds the line in its order (`face::Line`).
