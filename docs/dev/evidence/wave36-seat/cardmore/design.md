# cardmore design 1: BROWSER-CARD-BIG

ALIGN
(a) CODEX: Matrix = Files (docs/CODEX.md:35); the walk is Amber Bytes' usage model (R139). Peter: "everything hovered over could have something pop up to give user context" (R144).
(b) BP-shape-2 / BP-handlers-4 / R104: all of it lives in `usage_core` (no_std). Callers: matrix `browser.rs` (host) and the UNA tree pane (owed, BROWSER-CARD-UNA). Outside the core: the thread, the Mutex, and a names-only `read_dir`: platform arms.
(c) Kept: BP-shape-2, BP-shape-10 (no dep), BP-handlers-4. (d) LAWS 3 (deps, ledger), 5 (go-reds), R131.

Extends: `model::Walker` / `build`, `card::Open` / `content_of_entry` / `file_lines`, `browse::Pane::poll`, matrix `browser::walk`. Not duplicated: no second walk, no second card, no second painter.

1. model.rs: `build_watched(vol, root, budget, config, &mut dyn FnMut(Step))`; `build` calls it with nothing. The walker already keeps the exact running sums (entries, blocks). For each folder directly in the root it says a `Tally { items, blocks, largest (3), done }`: every 1024 entries while inside it, and once when it leaves it. No clock in the core.
2. `model::Count`: what a face keeps of the steps (unit, now, at most `max_listed` finished folders, the one under way, how the walk ended). One small struct behind the host's Mutex, held for a copy only.
3. `Pane::poll` takes `Known::{Whole(&Usage), SoFar(&Count)}` in place of `Option<&Usage>`. The card opens after the dwell from the one lstat: kind, place, own size, time, and "Still counting this folder." While SoFar, a folder's lines read "1234 items so far", "1.2 GB so far", "Largest so far: ..."; Whole replaces them with today's words exactly.
4. The size never jumps: a card opened early reserves its lines at opening (largest 3, change 2, last line 2); names in "Largest" are cut in the middle to 12 letters on such a card only. A card opened with the model in hand is today's, byte for byte.
5. Past the budget: a watched walk counts up to the limit and stops there, not at the listing; the card then says "More than N items", "At least X", and that it stopped counting. A file's card is complete but for its share of the view.
6. The browser's budget: 4,000,000 entries (the usage screen's stays 2,000,000), so the measured tree gets its full card; peak memory measured and reported.
7. Found on the way, both fixed here: (i) `Walker` drops to "everything else" whatever comes after 20,000 live nodes in one folder, so "Largest" is wrong in a big flat folder: it lets go of the smallest whenever a folder holds 2 x top_n, same result in every folder that fits today. (ii) the walk stats each file twice (`list` for a size it never reads, then `facts`): `Held::names`, default over `list`, the host's over `read_dir` alone.

Tests: one existing assertion changes, tests/pane.rs `browsercard_opens_after_the_rest_and_the_model...` (it pins that nothing shows before the model: the thing being changed). No frame pin moves.
Measured: P/big with 2,000,000 hard links, dwell to first card and to the full one, before and after; peak memory.
Raw figures already: names alone 1.3 s, one stat each 6.5 s, on this disk.
