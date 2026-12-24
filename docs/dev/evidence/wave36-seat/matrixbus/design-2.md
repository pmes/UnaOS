# matrixbus: the designs of items 4, 5 and 6 (da3695d97; nothing of them written)

ALIGN
(a) CODEX: Matrix = Files; item 5's makers are its host arm. R140, R144, Peter's thumbnail words.
(b) BP-shape-2 / BP-handlers-4 / R104: who opens (`card::opener_of`), what Delete and undo do (`window.rs`, `trash.rs` new), how a
name is cut and when it is drawn (`grid.rs`) are usage_core's, no_std, for matrix's face.rs and the UnaOS pane (owed
BROWSER-CARD-UNA). Outside: bus messages, shaping (text_host), makers' threads, the host trash's renames.
(c) Kept: BP-shape-2, -10, BP-handlers-1, -2, -4, BP-storage-14 (trash_core stays the one Trash where UnaOS owns the volume; see 6),
BP-storage-22's shape (undo at most 64 deep). (d) LAWS 3, 5; R131. No kernel file, no bandy, no decoder core.

## 4. MATRIX-IGNITE-OPEN and MATRIX-VIEW-BUS
- `finder::facet_delegation` becomes `delegation(root, event, receipt) -> Option<SMessage>`: a successful Open goes to `opener_of`'s
  program by the one `open_with`. `ignite` fires it. What changes for people: in `una`, Matrix's Open of a text now reaches
  Tabula, which una runs. Two pins: finder_bus's "only the image is delegated" stays true of Facet and gains one EditorOpen.
  Two tables disagree today: bandy's `image_mime_for` claims 6 image types, `opener_of` every image/*. `opener_of` wins; Facet
  answers what it cannot open with its own words, and those reach the foot line.
- A real program: a Synapse lives in one process, and nothing carries it between processes. So "running on the bus" means a handler
  in the same process. Tests: the REAL Facet, Tabula and Stria handlers on one Synapse with matrix-view's loop, a real PNG, text
  and WAV: answered, the foot line goes; a broken PNG: Facet's own words; no handler: "is not running here", as now.
  `matrix-view` itself still starts nothing and so still says that. A bus between processes: owed MATRIX-BUS-PROCESSES (bandy's).
  ASKED: `facet`, `stria`, `tabula` as DEV-dependencies of matrix-view (in-tree paths). It adds three names to matrix-view's own
  block in Cargo.lock and no package. If no: only Tabula, from una's tests, which has it already.
- for-bench.md: the kernel's openers.rs against `opener_of`, row by row.

## 5. GRID-FLING and GRID-ONE-MAKER
Measured (release, 1920 x 1000, 153 new names a frame, processor time of the face's thread, no pictures in hand):
  names "IMG_0001.jpg": middle 17.5, longest 23.0 ms; long names: middle 27.5, longest 33.5 ms.
  one short name 0.095 ms: 0.035 finding the face for its height, 0.036 finding the same faces again to shape, 0.023 shaping. One long
  name 0.155. Drawing a shaped name 0.004 to 0.012. So most of a frame is looking up one and the same font 306 times.
Cure, in this order, each measured:
 a. text_host: a style's faces and height are found once and kept (`TextStyle::resolved()`, whose `shape` is the one body
    `TextStyle::shape` calls). The same glyphs to the bit: tested over Latin, Hebrew and a fallback letter. No other caller changes.
 b. `grid::cut` tries up to 7 shapings for a name too long; it starts from the name's own width instead and steps, same result.
 c. The bound: what a and b cannot hold (a folder of Chinese or very long names) is held by a limit. The face spends at most 6 ms a
    frame shaping names never seen; the rest of the names come with the next frame, the pictures' places at once. `Text` gains
    `ready(&str) -> bool`, true by default. A person scrolling normally never meets it.
One maker (a machine of one or two cores): a picture made ahead is not stopped when the screen asks. Measured first: the wait it
causes, for a 12 MP photo and for a film. Cure: with a single maker, an ask of the screen raises the running AHEAD job's flag (the
one that already stops what nobody wants); it goes back to the queue, unkept. Its work so far is lost, at most one picture.
How soon a decode heeds the flag is measured; where it does not, that is the stated limit (decoder cores are not mine).

## 6. MATRIX-VIEW-TRASH
Behind one trait in usage_core, `trash::Bin { take(path) -> Result<Taken, String>; put_back(&Taken) -> Result<String, String> }`. It has
no way to empty or to unlink, so the window cannot destroy a file by any key.
- On UnaFS: trash_core, as it is (`/home/<user>/.Trash`, attributes); matrix's `VaultTrash` answers `Bin`.
- On a host: the trash the person's own desktop has, so they can also take a file back from there. Linux: the freedesktop.org
  trash (`$XDG_DATA_HOME/Trash`, `files/` and `info/<name>.trashinfo` with the path and the date). macOS: owed MATRIX-TRASH-MAC, refused in
  words until then. trash_core's own index is not used there: no other program could read it.
- Order: the info file is made first, exclusively (it reserves the name), then ONE rename. Nothing is ever copied and deleted: on another
  disk than the trash the file stays and the line says so (owed MATRIX-TRASH-OTHER-DISK). A rename that fails takes its info
  file back. Putting back never writes over anything: RENAME_NOREPLACE, or refused where a file of that name came meanwhile.
- A link is moved itself, never followed. Refused: the window's own root, the trash, a folder that holds the trash.
- Delete, in the list, the grid and by size, moves the SELECTED thing, not the one under the pointer. No question first, since it comes back:
  the line says "“x” is in the Trash. Ctrl+Z puts it back." Ctrl+Z (Cmd+Z) undoes, the last first, 64 deep, and selects it. The
  neighbour is selected after a Delete. Emptying the Trash and removing versions by size stay refused.
- WHO MAY: `FinderFace::open` has no trash and refuses as today, so every existing pin stays and no test can reach a real trash.
  Only matrix-view's `main` hands it the person's.
- Tests, in temp folders only: bytes, dates and inode the same after Delete and undo; two of one name; undo with the name taken;
  a rename that fails leaves everything; the tree compared for every key; UnaFS the same story on a volume in memory.

Order: SR1838 item 4, SR1839 item 5, SR1855 item 6 (SR1836, SR1837 kept for 2 and 3).

## The seat's verdict: MEASURE: PASS for 4, 5 and 6, with these answers and conditions
(a) facet, stria, tabula as in-tree dev-dependencies: yes, if the lock gains no package and moves no version.
(b) NO: trash_core on the host too (BP-storage-14, R104). `.Trash/.index`, same device only; the desktop's own trash is not used; a question for Peter.
4: three real handlers on one Synapse, one request each, the foot line for each outcome, PDF among them; una: a text to Tabula, Facet as before.
5: existing text_host digests unmoved; a name not drawn yet keeps its place, visible rows first, a stated number of frames at most; before and after at
both sizes, short and long names; how soon a decode obeys; no thread is killed.
6: the trait has no delete; name, place, bytes, times; a collision refused, never overwritten; a folder whole; the neighbour; the words; a failed rename.
6, where: MEASURE: PASS. Under the person's home and on its device: `<home>/.Trash`; else `<root of its volume>/.Trash`, refused in words if it cannot be made.
Pinned: both places; a home on another device; the refusal; `.index`; two windows at once (a lock); never overwrites. trash_core is not changed; its reading of a file named .index goes to for-bench.md.
