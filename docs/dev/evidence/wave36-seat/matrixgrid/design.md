# matrixgrid: the designs of items 1, 2 and 3 in one message (af9afcb35, nothing written yet)

ALIGN
(a) CODEX: Matrix = Files. R140 "should integrate with the file browser and be fully interactive", R144, and Peter's thumbnail words in the brief.
(b) BP-shape-2 / BP-handlers-4 / R104: everything a person sees or does is in `usage_core` (no_std), what a file's head says is in `thumb_core` (no_std). Callers: matrix's `face.rs` (host), and the UnaOS pane when it links `Window` (owed BROWSER-CARD-UNA). Outside the cores, each a platform arm: the service's threads, one lstat of the folder, the bus messages, key names.
(c) Kept: BP-shape-2, -10 (no dependency), BP-handlers-1, -2, -4. (d) LAWS 3, 5; R131. No kernel file, no pixel_core, no Quartzite.

## 1. GRID VIEW
What exists: `browse::Mode::Grid`, its cell (112 px, a 96 x 72 picture over a name), hit test, reveal and asks. What does not: a painter, a way to it, and anything asked for beyond the screen.

- Way: `g`, and a small mark at the right end of the top bar, go between list and grid. Left / Right added to `Key`; Up / Down move a row. The view chosen stays through folders, `u` and back.
- What carries over: the selected thing stays selected. The place: one thing is the anchor (the one whose card is open, else the selected one if on screen, else the first whole one) and is put at the same height in the other view. Going back with nothing moved gives the exact scroll left. An open card stays open on its thing, its answer kept, beside its new place, until the pointer moves.
- A window made wider keeps its first thing in place too.
- Layout: the same rows in the same order (folders first). A picture or a PDF's first page: itself, centred, never enlarged. A film: its poster and a small film mark in the corner. A folder, a text, a sound, an archive, a link, an unknown: its glyph from the ONE table at 48 px, never an empty frame. A file that shows no picture falls back to its glyph.
- Long names: one line, cut in the MIDDLE so the ending stays (`words::shorten_middle` by the face's own measure); the card has the whole name.
- Placeholder: a plain sunken rectangle of the photo's own shape as it will be shown, its glyph small in the middle. The size comes from the head the service's looker already reads for a photo (`thumb_core::quick`): it hands back the size also where there is no small picture inside. The EXIF turn is counted. A HEIC's costs its boxes, a few KB. A size once known is kept for the folder (12 bytes a file). Until it is known, and for a film, the whole 96 x 72.
- Hook: `Previews::size(&ask) -> Option<(u32, u32)>` and `Previews::ahead()`, both with a default, so no other face changes.
- Asked for: what is on screen, then one screen on in the direction last scrolled (down at first), together at most `MAX_ASKS`. The service makes nothing for the screen ahead while anything on screen is still wanted, whichever client's; one that scrolls into view moves up. Nothing else in its order changes.
- While it moves: today nothing is asked until 80 ms of rest. Kept for a fling. A scroll slower than a screen a second goes on asking, so a steady scroll meets pictures.
- Never waits: `frame` and `paint` read what is in hand; the names drawn are kept shaped, for what is on screen only.
- New file `usage_core/src/grid.rs` (painter, carry over); browse.rs and window.rs call it.

Measured and reported, release, 5,000 separate 12 MP photos and 5,000 with a small picture inside: first full screen, cold (pages dropped) and warm; the longest `frame` + `paint` over a scroll through the whole folder; pictures a second; peak memory. My aims: no frame over 16 ms at 900 x 600. The first screen is SR1608's 2.1 s for 48 (0.2 s with small pictures inside): I do not expect to beat it and will say so.

## 2. KEEPING THEM FRESH: this departs from the brief, so I ask
The brief says to check on the stat the list makes when it refreshes. The list never refreshes: `Finder::list` runs when a folder is opened, never again, and it keeps no time of its stats. A photo rewritten in place does not touch its folder either. So something has to look. No watcher. While the window is open, every 2 s:
- the service's looker looks again (one lstat each, off the face's thread) at the files ON SCREEN whose answers are final. Same identity: nothing happens. Changed: a miss in the Store, the picture is made again, and the old one stands until it is in. `Previews::again(&ask)`, default nothing.
- one lstat of the folder. Only when that moved (something came, went or was renamed) is the folder listed again, on a thread, and the selection, the place and the card are kept by path; a changed folder's sizes are walked again when next wanted. If listing takes long, the next look waits ten times as long as it took.
A file off the screen costs nothing: it is looked at when it comes on.
Cost at 48 on screen: 49 stats every 2 s; I will say what that is in processor time. The vessel's loop wakes for it (one line).
Test: 5,000 photos, one rewritten in place on screen: pictures remade 1, stats counted; one off screen: 0 until it is scrolled to, then 1; one replaced by rename: 1 made, one listing.

## 3. MATRIX-VIEW-OPEN
How it is named today: a surface asks `MatrixEvent::FileOp { verb: Open }`; `Finder::dispatch` checks the path and answers `FsOpResult`; for an image Facet claims, Matrix adds `FacetCommand::ImageOpen` (`facet_delegation`). Texts, films and sounds have verbs of their own on the bus (`TabulaCommand::EditorOpen`, `PlayMedia`), and nothing in Matrix sends them. The kernel's Quarry has the same shape (openers.rs).
- Enter or a double click on a folder: go in, as now, in both views.
- On a file: `Files::open(path)`, in place of today's "does not open them yet". matrix's face runs the Finder's own Open and puts on the bus what `ignite` would, `FsOpResult` and, for an image, `ImageOpen`; and for a text `EditorOpen`, for a film or a sound `PlayMedia` with the absolute path. One function in `finder.rs` says who opens what, from type_core's table; `facet_delegation` stays the image half of it and `ignite` is not changed.
- The line at the foot says "Facet opens this: asked." If its answer comes by the same receipt or path, the line goes. If none comes in 2 s, or it refuses: "Facet opens pictures, but it is not running here.", or its own words. In matrix-view as it stands that is always the case, and the window says so. A kind nobody opens: "Nothing in UnaOS opens this kind of file yet."
- It starts no program. A link, a pipe or a device is refused by the Finder's own Open. Nothing is removed, moved or written; the existing test that compares the whole tree before and after covers the new keys.

Pins: none I know of moves. `Files` gains `open` and `changed`, and `reveal` a mode; its two implementers are matrix's face and the test's.
Order of commits: SR1831 grid, SR1832 fresh, SR1833 open. Then item 4 as the brief has it.

## The seat's verdict: MEASURE: PASS for 1, 2 and 3, with these conditions
- 1a placeholder and picture same rectangle, cell positions before/after answers tested. 1b ahead asks dropped when direction turns or folder changes, never delay on-screen (slow maker test). 1c memory bounded by Store room: scroll all 5000, report peak. 1d middle cut counts letters, non-ASCII test. 1e report frame >16ms with cause. 1f g and mark in key help.
- 2a who looks behind a trait in usage_core ("what changed since"), 2s looker the HOST filling; row says UnaFS fills by contents number / change feed, polls nothing; need 5 in thumbcards/unafs-needs.md. 2b looker stops when hidden/unfocused if Surface reports; else say so + cost. 2c changed twice inside one look, changed while being made -> LAST contents; Store's set refuses stale: tested. 2d relist keeps selection, place, card by identity where Store has one, else path; deleted selected -> neighbour. 2e report stats per 2s and CPU share idle.
- 3a exactly one of ImageOpen/EditorOpen/PlayMedia per open, by the kind the card names; function once in core or finder.rs. 3b messages carry what Facet/Tabula/Stria read: cite file:line, no invented fields. 3c foot sentences tested for each kind + no-answer. 3d Enter on link opens target only if inside what Finder may read; dangling says so.
- All: no pin turns without message; whole suites usage_core thumb_core matrix matrix-view before each commit.
