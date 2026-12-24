# matrixtrash: the designs of items 1, 2 and 3 (9f84c34d1; only a measurement written, tests/open_cost.rs)

ALIGN
(a) CODEX: Matrix = Files; the counted tree is Amber Bytes' model, shown by Matrix. R140, R144.
(b) BP-shape-2 / BP-handlers-4 / R104: the mending, the Trash place, the question and its words, and the painter are usage_core's (no_std), for
matrix's face.rs on a host and the UnaOS pane (owed BROWSER-CARD-UNA). Outside, each a platform arm: matrix::bin (the host's disk under
trash_core, the walk's thread), face.rs (keys, a second thumbnail client for the Trash's folder), matrix::trash (UnaFS).
(c) Kept: BP-shape-2, -10 (no dependency), BP-handlers-1, -2, -4, BP-storage-14 (trash_core stays the one Trash, not changed). (d) LAWS 3, 5; R131.
Read of the blueprint: INDEX, shape, storage §1-2, handlers §1-4; the owed-row history of handlers.md (1 MB) was not read.

## 1. MATRIX-TRASH-BYSIZE (SR1857)
usage_core `mend.rs` (new; model.rs only lends its helpers), on `Usage`:
- `cut(path) -> Option<Part>`: the thing's own nodes leave the tree, and its blocks, entries, versions leave each folder around it; the largest
  three and the change span of each are taken anew from its children. `graft(path, Part)`: the reverse, wherever the thing goes. The volume's
  parts, the Trash lists, the old files and the outdated list follow. No walk.
- Where the window's root holds the Trash too, the blocks do not vanish: a Delete is a cut and a graft into `.Trash`, as on the disk.
  `Taken` gains `now: Option<String>`, the thing's place in the window's own names. Then `lstat` of the three entries whose own size a move
  can change: the folder it left, the Trash, its `.index`.
- The person stays: same folder, colours, panel; what was selected gives way to the row beside it.
- The two copies of the tree (the view's and the folder's, which the list's cards read) are both mended, so a card does not count anew either.
- What cannot be known from the tree: (i) a thing folded into "Everything else" (deleted from the list): a file by its one lstat, a folder not;
  (ii) a file with several names (hard links): the blocks may belong to a name that stays; the walk marks such nodes; (iii) a change span
  whose end was a folded thing: the "Changed" line is left out rather than wrong. For (i, a folder) and (ii) the tree is counted
  anew in the background, the old one stays on the screen and is swapped with the person's place kept. "never a whole recount"
  is so kept for everything the view itself can select but a file of several names. ASKED: is that exception accepted?
- `mark_stale` stays for its first use (a reveal of what somebody else removed, SR1594); Delete no longer calls it.
Pins that turn: matrix trash_window `trashwindow_by_size` (stale.is_some() after Delete -> the figures are right).
Tests: after any order of Deletes and put-backs, the mended tree == a tree walked anew from the disk (a real temp folder, the Trash inside
and outside the root); the same on MemHeld with versions, snapshots, a Trash and parts. Measured: a million entries, time and memory of one Delete.

## 2. MATRIX-TRASH-EMPTY and the Trash place (SR1858)
- `t`, or a mark beside the list/grid mark: the Trash as a place. A row: picture or glyph, name, where it came from, when, how big (counting
  up while it is counted). The same `Pane`: selection, pictures, the ONE hover card with the Trash's own lines. Both Trashes this window's Deletes can go to
  are in one list (the home's, the volume's); things without a note are shown and say that nobody wrote down where they were.
- Enter, a double click or Ctrl+Z puts back the chosen thing, over nothing, by the same `put_back`; the by-size tree is mended by item 1.
- `e`, or the word "Empty" in the bar: a question across the foot: "Remove the 12 things in the Trash for good? This frees 1.4 GB and cannot be
  undone." [Keep them] [Remove them]. Keep is chosen; Enter, Esc, any other key or a click elsewhere keeps. Removing takes Right then Enter, or a
  click on its button. It is asked only once everything is counted, so the sentence has both figures. Delete in the Trash only says "it is in the Trash already".
- THE TRAIT NEEDS NEW WORDS (`usage_core::trash::Bin`), each with a default that refuses, so no face must change:
    fn things(&mut self) -> Result<Vec<Thing>, String>     what is in it: Taken, when, kind
    fn sizes(&mut self) -> Sizes                            how far each is counted; asked once a frame, never waited for
    fn empty(&mut self, yes: Agreed) -> Result<(), String>  begin
    fn emptied(&mut self) -> Option<Result<usize, String>>  how it ended, asked once a frame
  `Agreed` has a private field and is made only by the window's question answered Yes; it carries the list the sentence counted. If the Trash holds
  something else by then, nothing is removed and it is asked anew with the new figures.
- `trash_core::empty` does the removing, unchanged. On the host HostFs goes on refusing unlink (its pin stays); a second disk, made only from
  `Agreed`, unlinks below its one Trash folder: every path's real folder is looked up and must be in it, links are removed and never followed, a
  folder on another disk stops it. On a thread, under the lock; meanwhile Delete and undo answer "the Trash is being emptied". A stop half way
  says how many are left. Steps of undo whose thing is gone go too.
- UnaFS: `VaultTrash` the same four. Tests in temporary folders and in memory only; a link in the Trash to a file outside it: that file stays.
Pins: `trashwindow_no_key_destroys_anything` stays, with `t`, `e` and Enter added to its keys. trash.rs's header sentence "nothing here removes a file" changes.

## 3. NEW-WINDOW FRAMES (SR1859)
Measured, release, a fresh process, 1920 x 1000, processor time of the face's thread, 8 runs each, load 6 (tests/open_cost.rs):
  grid: frame 1 16.2 to 18.7 ms, 3,716 new pages; frame 2 14.6 to 17.9 ms, 3,735 pages; frame 3 6.5 to 13.6; then 3.2.
  list: 13.0 to 18.9; 6.3 to 8.6; then 2.0.
Each frame makes TWO full pictures: the inside, then the window it is copied into: 7.6 MB each, every page touched for the first time. New names take up to 6 ms (SHAPING).
Cure: list and grid paint straight into the window's picture (`paint_on(px, w, h, down)`; `paint` and `paint_list` stay as they are for others and call it).
One picture less to touch and copy. The same picture to the byte: pinned against the old road over scrolls, cards, both looks.
If the longest is not under 16 then: a frame's 6 ms of new names counts from the frame's own start, not from the first name.

Order: SR1859 (item 3), SR1857 (item 1), SR1858 (item 2). Files besides those named: none.

## The seat's verdict: MEASURE: PASS for 1 to 3 (order 3, 1, 2; the pin `trashwindow_by_size` may turn)
A accepted: a recount in the background for those two cases only, the old tree on the screen, the place kept, the foot line saying it counts again; pinned: an
ordinary Delete starts no walk (0 lstat beyond the rename's own). B granted, each word defaulting to refusal. Conditions:
1 Mended == walked anew over random orders: a folder deleted, then a put-back into a parent itself deleted and restored; names that collide; a parent that is
the window's root; sparse files. Time and memory of one Delete on a million entries. 2 `Agreed` only from the question's Yes, shown not to compile elsewhere; it
carries the counted list, and what is not on it is never removed (a file trashed meanwhile survives, asked anew). 3 Unlinking by a descriptor walk under
the one Trash folder, no link followed at any level (targets outside and inside), no device crossed, a swap between listing and removal not followed (a hook); a
failure says what was and was not removed; the index true to the disk. 4 The sentence pinned with 1 and with many, the figure as by size shows it; Keep
on Enter, Escape and the window closing; `e` held or pressed twice does not answer. 5 One road for every put-back. 6 The same bytes by the existing
digests, named; frames 1 and 2 before and after, 8 fresh processes, both views. 7 handlers.md section 5 unread: accepted.
