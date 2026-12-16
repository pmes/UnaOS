# usage_core — where a volume's space went

AMBERUSAGE (LEDGER SR1357). Amber Bytes owns the volume side (Peter, R139: "it should help user free up space by
graphically showing disk usage and make the visual easy to remove outdated stuff they may want ot get rid of 1st");
the by-size view is a mode of Matrix's Finder (R140: "it should integrate with the file browser and be fully
interactive"); a big job checks before it starts, and only a person removes a kept version (R141).

`#![no_std]` + `alloc`, no `unsafe`, in-tree no_std dependencies only (matrix_core, type_core, trash_core,
palette_core, una-abi; unafs with default features off under the `unafs` feature). Nothing in this crate removes,
writes or moves anything: every answer is data a face shows and a person acts on.

## What is here

| module | what |
|---|---|
| `held` | THE WALK SEAM: `Held` extends matrix_core's one `Volume` seam with the blocks an entry holds, its kept versions, the volume's totals and what the file system charges (`Costs`: unit, per-file blocks, write margin, from the adapter, never a constant here). `MemHeld` is the fixture. |
| `unafs_walk` | (feature `unafs`) the UnaFS adapter, read-only over the unafs lib's pub API. |
| `model` | the usage model: every block attributed once (an entry's own live blocks, then its versions newest first, then snapshots); the parts (files, kept versions, the Trash, snapshots, the file system's own share, held back for safety, free) sum to the volume, `Parts::exact` says when that is an equality; the budget refuses before it allocates past a limit. |
| `class` | the colour class (from type_core's one extension table) and the age band. |
| `treemap` | squarified rows (Bruls, Huizing & van Wijk 2000, recalled) with exact integer edges: cells tile the rectangle, never overlap, hit-test. |
| `candidates` | outdated first: the Trash, kept versions oldest first, snapshots, large old files (caller thresholds); each with exactly what removing it returns and whether it can be undone; `plan` simulates an ordered removal. |
| `fullsave` | R138's answer for a person's own save on a full volume: the fewest oldest kept versions that make room, and the alternatives. Anyone else is offered no version. |
| `fit` | R141's check before a big job: fits, or short by how much, the options with what each returns, the smallest combination, what would still be missing; `fit_words` gives the sentences. |
| `words` | every sentence a person reads: sizes, never blocks. |
| `card` | the hover card (AMBERHOVER, R144): whatever the pointer rests on (or the `i` key selects) gets a card with context in a person's words; media asks the face's `Previews` hook (Pending / a still / a length / lines / nothing) only for the shown item, at the card's box; the card's size is fixed before any answer. |
| `face` | the interactive view: `Face::input(Input) -> Vec<Effect>` (hover, select, drill in and out, the file list sharing the one selection, the candidates and versions panels, by kind / by age, three ways to show the hidden parts) and `paint` into RGBA. |

## What a caller supplies (the UnaOS face, or any other)

A caller links this crate with `alloc` and supplies exactly:

1. a `Held` over its volume (on a UnaFS volume, `unafs_walk::UnaFsHeld` over its mounted `UnaFS`);
2. a `Text` to draw the words (optional: without it the picture has no text; its `width` fits rows to their space);
2b. a `card::Previews` answering previews over its own roads (optional: a card is complete without one), and its
   clock as `face::Input::Tick` (the card shows after `Face::dwell_ms`), calling `Face::poll` on its frame pass;
3. input events as `face::Input` (pointer move / press with click count and modifiers / release, keys, resize);
4. performers for the effects: `Effect::Trash(paths)` (its own interlocked Trash road: the person confirms, then the
   one Trash, trash_core), `Effect::Reveal(path)` (show it in the file list), `Effect::Versions(path)`,
   `Effect::Plan(plan)` (a removal the person asked for, step by step);
5. `Config::now` (its clock) and the "large and old" thresholds.

Calls: `model::build(&mut held, root, &budget, config)`, `Face::new(usage, w, h)`, `face.input(ev)`, `face::paint(&face,
text)`; a job before it writes: `fit::fit(free, costs, Some(&usage) or None, &job)` and `fit::fit_words`; a person's
save on a full volume: `fullsave::full_save(&usage, bytes, new_files, Who::Person)`.

## Limits it states

- On a volume with snapshots a removal can return less than it seems; those figures are "at most" / "nothing while a
  snapshot keeps it" / "at least" and never enter the fit or full-save arithmetic. The exact figure needs a unafs pub
  read of a snapshot's block set (owed, the seat's S1).
- A UnaFS inode's extent-spill index blocks are not readable through the pub API: they count in the file system's own
  share.
- Inside the volume's safety reserve the free count is not readable exactly (`free_blocks()` reads 0): the parts are
  then reported as an inequality.
- Left out: duplicate files (content hashing is a platform cost, owed with its measurement) and caches (no rule in the
  tree names a path a cache). "Rebuildable build output" (matrix_core's build-noise names) is proposed, not built.
