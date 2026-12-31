# AMBERHOVER design (SR1366, SR1380; later commits, if any, SR1381-SR1384 in order; never SR1367-SR1379) — exec-rmbp-amberusage @ ba1bd9326 — executor amberusage (Opus)

Peter, R144 (verbatim, relayed by the seat): "du looks good. images could show thumbnails or maybe better everything
hovered over could have something pop up to give user context". The view is accepted; the arc: whatever the pointer
rests on (or the keyboard selects) gets a CARD with context, every kind of thing; media gets a preview through a
face hook that uses the ONE existing preview road.

## ALIGN
(a) CODEX: Matrix (Files, the Finder) owns the by-size view the card lives in (R140, R141); Amber Bytes (Disks,
widened by R139) owns the volume-side words (what kept versions / the file system's own share / held back ARE, what
removing returns). The preview pixels are each media handler's: Facet (Images) decodes pictures, Stria (A/V) the
poster frame and a sound's length — Matrix delegates, it never decodes (finder.rs:430-433 "Matrix never decodes an
image itself").
(b) BP-shape-2 / BP-handlers-4 / R104: everything the card IS (when it shows, what it says per kind, where it is
placed, what it asks a preview for, what it keeps in memory, the pixels of its frame and words) lives in usage_core
(`card.rs` new + `face.rs`), linked by both faces. Face-only lines, each a platform arm: the face's CLOCK (it sends
`Input::Tick`), and the answer to the new `Previews` hook — on the host `handlers/matrix/src/usage.rs` routes the ask
onto the bus to Facet / Stria (the existing roads) and reads text heads through its own `StdVolume`; on UnaOS the
answer is Quarry's Quick Look dispatch (owed, kernel). The core never reads a file's contents.
(c) Kept: BP-shape-2, -4, -9, -10 (no crates.io dep; matrix gains the in-tree `yuv_core`), -11; BP-handlers-1, -2,
-3, -4 (shape kept; no list change), -5 (dwell and card size are the face's arguments, nothing stored), -9 (the host
bus: Matrix speaks FacetCommand / SMessage::MediaPoster, the existing verbs, no new variant), -10; BP-storage-14
(the card's Trash words read trash_core's stamp). Changed: none.
(d) LAWS §0 (Peter's words quoted, his questions are the frames), §3 (files named), §5 (closed forms, a go-red per
table), §8 (what the glass looks like is his: the card frames).

## Measured: the preview roads at ba1bd9326 (use them; no second decoder)
| what | UnaOS (kernel) | host |
|---|---|---|
| picture | Quarry Quick Look `unaos/crates/kernel/src/video/quarry/quicklook.rs:10-21` dispatches by opener; `facet` -> `video::facet::decode_file` (`video/facet.rs:2032`) | Matrix delegates to Facet over the bus (`handlers/matrix/src/finder.rs:430` `facet_delegation`): `FacetCommand::ImageOpen` -> `ImageOpened{handle}` -> `ImageRender{handle,width,height,view}` -> `ImageRendered{rgba}` (`libs/bandy/src/signals.rs:855-872`); Facet decodes through its one source (`handlers/facet/src/lib.rs:115-128`) |
| film poster + length | `video::vplay::poster` (`video/vplay.rs:811`): `None` while its job runs, the first ask starts it; ONE slot keyed by path; `poster_fresh` (:829) | Stria's bus verb `SMessage::MediaPoster{url}` -> `MediaOpened{duration_ns,width,height,..}` + one `MediaFrame{rgba}` (`signals.rs:313`, `:332`, `:348`; `handlers/stria/src/media_bus.rs:13`, `:330`); end with `MediaStop` |
| sound length | Quick Look names the format only (`quicklook.rs:259` `audio_core::sniff`); a length is OWED there | the same `MediaPoster` road: `MediaOpened.duration_ns` (no frame) |
| text / document head | `video::fileview::quicklook_body` (`video/fileview.rs:530`) paints the viewer's head | Matrix's own `StdVolume` (the one std walker) gains a capped `head(path, max_bytes)` |
| scaling a frame into the card | — | `yuv_core::scale` (`unaos/libs/media/yuv_core/src/scale.rs:5-12`, `fit` :26, `area_rows` :155): "the ONE nearest resampler", packed RGBA as a mono `Picture<u32>` |
No thumbnail core exists under unaos/libs (searched: thumb / preview / poster); handlers/matrix has none (its README:
"previews ... not yet implemented"). So: no new decoder, no new cache store; the only cache is the one Still the card
holds (and each road's own: the kernel poster's one slot, Facet's handle).

## The hook's contract (usage_core `card.rs`)
```
pub enum PreviewKind { Picture, Film, Sound, Text }          // from type_core's MIME (image/ video/ audio/ text,json,md,pdf? -> Text only for text/*, json, markdown)
pub struct Ask { pub path: String, pub kind: PreviewKind, pub max_w: u32, pub max_h: u32, pub max_bytes: u32, pub max_lines: u16 }
pub struct Still { pub w: u32, pub h: u32, pub rgba: Vec<u8> }   // straight RGBA, top row first, w*h*4
pub enum Preview { Pending, Still { still: Still, length_ns: Option<u64> }, Length(u64), Lines(Vec<String>), None }
pub trait Previews { fn preview(&mut self, ask: &Ask) -> Preview; }
```
- Asked ONLY for the item the card is showing, ONLY once the card shows (after the dwell or the key), at the card's
  preview box (max_w x max_h: 160 x 120 px, a card constant of LAYOUT, not of policy), text capped at 2048 bytes /
  6 lines. Nothing is pre-fetched; another item, or the card closing, drops the answer: the core holds at most ONE
  `Preview` (one Still, <= 160*120*4 = 76,800 bytes).
- `Pending`: the card shows its facts at once; the face polls again (`Face::poll(&mut dyn Previews)` on its frame
  pass); the first non-Pending answer is kept and never re-asked for that item. `None`: the card is complete without
  a preview. A `Still` larger than asked, or with a wrong byte length, is refused (treated as `None`) — the core never
  scales (the face answers at the size asked; the host face scales with yuv_core).
- Who caches: the core keeps the one answer for the shown item; each road keeps its own (kernel poster slot, Facet's
  handle, the host adapter's one in-flight ask).

## When the card shows (the core holds no clock)
`Input::Tick { ms }` (the face's monotonic clock) is new. `Face.dwell_ms` (a field the face sets; 500 by default, the
face's to change) — the card for the cell (or list row) under the pointer shows when `ms - last_move_ms >= dwell_ms`
and the pointer is still on it; any Move to another target, a Press, a key, leaving the map/list hides it and resets
the dwell. Keyboard: `i` (Get Info: the existing key table had c m h v r) shows the card for the single selected
item (anchored to its cell), `i` again or Esc closes it.

## The card's layout rule
- Width: min(300, view width - 16) px; padding 8; a title line block (the FULL name, wrapped by the Text hook's
  `width`, else CHAR_PX per character, never shortened), then the facts lines (each wrapped the same way), then the
  preview box (only when the kind has a preview: 160 x 120 reserved, the Still centred in it; a Length or Lines
  answer as lines), line height 14.
- Placement: candidate origins around the ANCHOR (the pointer, or the selected cell / row): right-below (x+14,
  y+14), left-below, right-above, left-above. The first that lies fully inside the view AND does not intersect the
  described cell's rect is used; else the first fully inside the view; else the right-below one CLAMPED into the
  view (a card taller than the view is clamped to its top). A list row's card is anchored at the row's left edge
  (it opens over the map, beside the list). Never outside the view: asserted.
- Paint: SURFACE_OVERLAY fill, LINE_STRONG 1 px frame, words in TEXT_PRIMARY / TEXT_SECONDARY, the Still blitted 1:1
  (palette_core tokens only); words through the Text hook (none without it: the label-free picture shows the card's
  frame, the preview, no text).

## The words (pinned in tests; sizes in KB/MB/GB; no "block", "inode", "reserve", "overhead")
| kind | lines |
|---|---|
| any file | NAME (full, wrapped) / "In {folder}" / "{size} · {p}% of this view · {q}% of the disk" (disk share only on a whole volume) / "Changed {ago}" / "+{n} kept versions holding {x}" / "In the Trash since {ago}" / the removal line below |
| removal line | not in the Trash: "Moving it to the Trash frees nothing until the Trash is emptied; then {x}." / in the Trash: "Removing it frees {x}. This cannot be undone." / exactness: Exact -> as written; AtMost -> "at most {x}: a snapshot may keep some of it"; Pinned -> "A snapshot keeps it: removing it frees nothing while that snapshot stays." |
| picture / film / sound | the file lines + the preview (film: poster + "{length}"; sound: "{length}") |
| text / document | the file lines + up to 6 first lines (Text kind only) |
| folder | NAME / "In {folder}" / "{size} · {p}% of this view" / "{n} items" / "Largest: {a} {x}, {b} {y}, {c} {z}" (top 3 retained children with shares) / "Changed between {oldest ago} and {newest ago}" (needs per-folder oldest/newest: two fields added to `model::Node`, set in the walk) |
| Kept versions | "Kept versions are the earlier contents of your files, kept when a file was saved over. Here they hold {x}. You can remove them, oldest first, from the outdated list; once removed they cannot be brought back." |
| Trash | "Things you moved to the Trash. They can be put back until it is emptied. Emptying it frees {x}; that cannot be undone." |
| Snapshots | "A snapshot keeps the disk as it was at a moment. Snapshots hold at least {x} that nothing else does; dropping one cannot be undone." |
| The file system's own share | "The records that say where every file is. They cannot be removed; they shrink when files are removed." |
| Held back for safety | "Room the file system keeps so that it can always delete, even on a full disk. Files cannot use it." |
| Free | "Room for new files." |
| Smaller items (n) | "{n} items each too small to draw here; together {x}." |
| Everything else (n) | "{n} more items this view did not keep one by one; together exactly {x}." |
| a kept-versions sub-cell of a file | the file's versions: "{n} kept versions of {name}, holding {x}" / each "replaced {ago} · was {size}" (up to 4) |

## FOLD-IN: what the outdated list offers (the 0-bytes row in labelled-07)
Rule: a candidate is OFFERED for freeing space iff what it returns BY ITSELF is more than nothing: `Exact(n)`,
`AtMost(n)`, `AtLeast(n)` with n > 0; never `Exact(0)`, `AtMost(0)`, `AtLeast(0)` or `Pinned`. New
`candidates::offered(u) -> Vec<Candidate>` (the list the face's panel and `amber usage` show and number);
`candidates()` stays the COMPLETE set the arithmetic uses — so `full_save` still removes, oldest first, exactly what
the file system drops (a version that frees nothing alone, v2 of notes.txt, frees its block once v1 is gone: the
lib dropped [1, 1, 2]); the not-offered versions stay visible in the file's versions panel and card.

## Not in this arc (named owed)
THUMBS-IN-CELLS: thumbnails inside the map's own cells. Cost: one preview per visible media cell (tens to hundreds
of decodes per view: each a Facet open + render or a Stria poster job), as many Stills in memory (76.8 KB each at
160 x 120), a cache with an eviction rule, and the cell painter blitting under the labels. SOUND-LENGTH-UNAOS: Quick
Look names a sound's format but not its length. The UnaOS face's `Previews` over Quick Look's dispatch (kernel).

## Tests (by name while building; the changed crates' suites once at the last commit; a go-red each)
usage_core `tests/card.rs` (new; MemHeld and the UnaFS fixture):
- C1 words per kind (file, file with versions, trashed item, folder with largest + oldest/newest, each part,
  Smaller, Everything else, a versions sub-cell): lines pinned verbatim; go-red: the folder's oldest/newest unset.
- C2 dwell: Move then Tick below dwell -> no card; at dwell -> card; Move to another target resets; leaving hides;
  go-red: the dwell compare removed (a card at the first Move).
- C3 preview: a recording hook answering Pending, then Still: the card's facts are present at once with no preview;
  after the next poll the Still is there; exactly ONE ask per poll and none after the answer, none for an item
  the card is not showing, none before the card shows, every ask at 160 x 120 / 2048 bytes / 6 lines; moving away
  drops the Still (held count 0); a Still larger than asked is refused; go-red: re-ask after the answer (asks counted).
- C4 placement: the pointer on a grid over the whole view (every 20 px) on the fixture: the card always inside the
  view; when there is room it never intersects the described cell; the four edge cases named; go-red: the clamp
  removed.
- C5 keyboard: `i` on a selection shows its card at its cell; `i` / Esc hides; no selection -> no card.
- C6 the list pane: dwelling on a row shows that row's card, anchored at the row, opening over the map.
- C7 offered: notes.txt's v2 (Exact(0)) is not offered, still in its versions panel; a Pinned one not offered; the
  full-save equivalence test (volume.rs) unchanged and green; go-red: the filter removed.
- frames (face.rs `a_person_explores_the_volume` extended + a new labelled set): the card on a picture (a test
  `Previews` drawing a synthetic thumbnail), a film (poster + length), a text file (first lines), a folder, the kept
  versions cell, a list row, and the card at each of the four edges. PINS: frame 01 and the CLI view stay
  byte-identical (no card without a dwell); frame-07 changes (the 0-bytes row is no longer offered) — not pinned.
handlers/matrix `tests/usage_view.rs` (extended): the host `Previews` over a recorded bus: a picture ask answers
Pending and emits `FacetCommand::ImageOpen`; fed `ImageOpened` it emits `ImageRender{width<=160,height<=120}`; fed
`ImageRendered` the next ask returns the Still; a film emits `MediaPoster`, folds `MediaOpened.duration_ns` and a
full-size `MediaFrame` scaled by yuv_core to fit 160 x 120, then `MediaStop`; a text ask reads at most 2048 bytes
through `StdVolume::head`; go-red: the frame not scaled (the core refuses it).
amber_bytes `tests/usage_cli.rs`: the list numbers only offered candidates (no 0-bytes row).

## Files and the shape of each change
- usage_core: `src/card.rs` NEW (Ask, Still, Preview, PreviewKind, Previews, Card { target, anchor, rect, lines,
  preview }, `card_lines`, `place`), `src/face.rs` (Input::Tick, dwell_ms, the card state, key `i`, `poll`, paint
  the card, the list row card), `src/model.rs` (Node.oldest / Node.newest, set in the walk), `src/candidates.rs`
  (`offered`), `src/words.rs` (the parts' sentences), `src/lib.rs` (exports), README (the hook in the call table);
  `tests/card.rs` NEW, `tests/face.rs` (frames), `tests/narrow.rs` (offered count).
- handlers/matrix: `src/usage.rs` (`BusPreviews`: the host `Previews` over the bus, Pending until the answer, one
  in-flight ask), `src/volume.rs` (`StdVolume::head(path, max_bytes)`), `Cargo.toml` (yuv_core path dep, in-tree
  no_std), `tests/usage_view.rs`, README (the card).
- handlers/amber_bytes: `src/usage.rs` (lists `offered`), `tests/usage_cli.rs`.
- docs/dev/LEDGER.md rows at the end (SR1366 core, SR1380 faces), handlers.md untouched (no new BP; the sheet is at
  its cap), evidence under docs/dev/evidence/wave36-seat/amberusage/ (design-amberhover.md, frames, records).

## Commit split
SR1366 `usage: AMBERHOVER — the hover card: context for whatever the pointer rests on, a preview hook, offered
candidates only` (usage_core + its tests + frames + ledger row). SR1380 `matrix, amber_bytes: AMBERHOVER — the host
answers the preview hook over Facet's and Stria's bus roads; the list offers only what frees space` (+ the suites of
usage_core, amber_bytes, matrix once, gates, ledger-check).
