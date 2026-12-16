# VUGSTUDYFACE — the study seen in the CAD face (the owed F4); design for MEASURE

Executor vugstudy. Tip 0e2327789 (SR1442: the small-load rule proved on a chamfered plate, its go-red red). Ledger
SR1443-SR1447. No code before MEASURE: PASS.

## ALIGN

(a) CODEX §2 Vug. Peter, today: how the analysis is going in the CAD app. True answer: it works in the cores and
cannot be seen. This arc makes a person set up, run and read a study in the face.

(b) BP-shape-2 / BP-handlers-4 / R104: the study screen is ONE no_std core.
- The screen is `vugface_core::study`: its state, its rows, its words, its colours, its picks and its frame layers.
- vug-view only paints the frame the core returns, forwards input, and runs the solve on a worker thread through
  SR1409's watch / stop seam.
- The UnaOS face links the same core later. Today `unaos/crates/user-vug` does not link vugface_core at all: it is
  4,108 lines under a 0x2000 `.text` ceiling, so that is its own arc.

(c) Kept:
- BP-vug-1 (f64 in the cores; the face reads f32 on its side of the seam), BP-vug-4 (no I/O, no clock in the core),
  BP-vug-6.
- fea_core / doc_core results are read only, and nothing they do not expose is needed (listed below).
- SR1421's sentences are shown verbatim, in the face's capitals.
- The key vocabulary's two disagreements with keyname_core are not widened (see KEYS).

(d) LAWS, R131, R143, the load rule. Proof by frames in the amberusage form.

## MEASURED

| what | measured |
|---|---|
| vugface_core today | 11 modules, about 5,400 lines, no_std + alloc. `View<X>` owns the camera, the design (sketch, body, pull), the edge tool, the help and the host's `ext`. ONE input order: `View::key`: open field edit, edge tool, `Face::key_first`, journal (`u` `U` `t` and the tree rows), `Face::key_datum`, sketch, `Face::key_last`, base keys. ONE paint order: `raster::render` = fill, grid, `Face::underlay`, triad, `View::overlay` (sketch, edge tool, `Face::overlay_mid`, journal panel, `Face::overlay_top`, help). |
| screens and rows | The tree panel (journal.rs `paint_panel`, `panel_x0` / `panel_cols` / `panel_fit`, rows of 14 px), its field line (`field_line_at`), the fix cards, the help pages. No study row exists anywhere in the face. |
| picking | `View::hit` gives the point and triangle from mesh_core's BVH. `Body::face_of[tri]` gives (brep, face Id); brep_core `face_ref` gives the durable word (the fillet tool's road, SR511). A click is the preset's Pick action on release. |
| keys in use | h H 0 Home 1 3 7 p P l c a e o d D f F i r t u U s Cmd+S Cmd+Shift+S ? Tab Return / KP_Enter BackSpace Delete Escape Up Down PageUp PageDown. Free letters: b g j k m n q w x y z. |
| the vocabulary disagreements | view.rs MOD_SHIFT 1, MOD_CONTROL 2, MOD_ALT 4 (bandy's wire) against keyname_core (exec branch 6ac00389a, SR1399) CTRL 1, ALT 2, SHIFT 4, META 8. sketch.rs `FieldKey::of` reads `"\u{7f}"` as Backspace; keyname_core names 0x7F Delete. |
| the font | raster.rs `FONT`: 3x5 bitmaps at 2x (6 x 10 px, 8 px advance), 56 glyphs, CAPITALS ONLY (every panel draws upper-cased). It has no `%`, no `;`, no `'`: each of SR1421's sentences carries at least one, and an unknown glyph draws nothing. |
| the raster | Flat shading per triangle (`shade_on`: a camera-relative key light, hemisphere ambient, silhouette darkening), the albedo from `Face::albedo`. No per-vertex colour, no interpolation. |
| a scalar field today | vug-view deviation.rs (SR525), host-side. scan_core's ONE ramp `colour(shade(d, band))` gives discrete status bands per scan vertex; each triangle is painted on the per-channel mean of its three vertices; a corner text (top right) holds the statistics; a click rings the nearest vertex and names its value. No legend bar. Nothing in the core paints a field. |
| vug-view's threads | `main.rs`: one tokio multi-thread runtime. ONE controller task takes a message, drains the queue and renders ONE frame per burst; the AppKit main thread only blits. No worker thread exists. A solve in the controller would freeze input for its whole run. The headless witness (`--keys`, `--out shot.png`) runs the same controller synchronously. |
| what `Solved` gives a screen | `mesh.mesh()`: VolMesh nodes, tets, boundary T6 triangles with their body face Id. `result`: `nodal_von_mises` and `displacement` per node (T10: every node); `worst` (node, point, von Mises, on_support); `safety` (factor, criterion, strength.value, recalled, node, at, on_support, note) or the material's refusal; `outside_linear`; `peak_displacement`; `coarse` / `unbounded`; `cost` (dofs, road). `peak`: `PeakTrust` and its `sentences()`. |
| what the study statements give | `Stmt::Study { h, quarter, elements, budget }`; `Support { kind (7 kinds), face }`; `Load { kind (6), face }`; `Material { lib }`. `Replay::studies` holds the typed `StudyOut`; replay failures arrive by line. The material list is material_core `Library::builtin()`: steel-s235, steel-a36, al-6061-t6, ss-304, brass-c360. |
| missing from fea_core / doc_core | NOTHING. |
| a solve on the face (release; through the document, its automatic check included) | lug h 2.5 / 8: 18,189 DOF, 0.98 s. L-bracket h 5: 6,900 DOF, 0.13 s. Round-hole bar h 5 / 4: 53,580 DOF, about 7 s (SR1410). Lug h 1.25: 104,505 DOF, 46 s. |
| the same in dev (the tests' profile) | lug h 2.5 22 s; L-bracket h 5 2.5 s; round hole 60 s. |

The one gap to name: the screen needs fea_core, volmesh_core and material_core TYPES (`PeakTrust`, `Check`, `VolMesh`,
`Library`). vugface_core reaches them today only through doc_core's fields. I add three in-tree path dependencies to
vugface_core's Cargo.toml. All three are no_std and already in the build through doc_core, so no new crate enters it;
Cargo.lock gains three edge lines.

The alternative is `pub use fea_core; pub use volmesh_core; pub use material_core;` in doc_core's lib.rs (a doc_core
edit, no result change). Your call. My default is the path dependencies.

## THE SCREEN (decided)

`x` opens and closes the study screen, outside a sketch and an open edit. While open, it takes keys before the journal
and the sketch; navigation, `?` and `u` / `U` stay live. The tree panel's place (right) holds the STUDY PANEL. Its rows
wrap: never clipped (the mock clipped). The camera frames the model in the area left of the panel.

### (1) Setting up

Panel rows, top to bottom:
- `study t1 of bar: element size h 5 mm, 4 segments per quarter turn of a curve`. Enter edits h, then quarter, through
  the tree's field line. With several studies, Left / Right on this row moves between them.
- `material: steel-s235 (E 210000 MPa, Poisson 0.3, yield 235 MPa, recalled)`. With none: `material: none (Enter to
  choose)`. Enter opens the CHOOSER: every `Library::builtin()` entry with its E, yield and ultimate (each marked
  recalled where it is). Up / Down / Tab, Enter.
- One row per support: `support root: fixed on [extrude cap_start 0 0] (plane, 100 mm2)`.
- One row per load: `load tip: force [0 -100 0] N on [extrude cap_end 0 0] (plane, 100 mm2)`.
- `+ support`, `+ load`.
- The status row: the step in progress, or the last refusal.

Adding:
1. Enter on `+ support` gives the kind chooser: fixed, roller, cylinder (pin / bearing), moved, cylinder-moved, point,
   point-moved.
2. Then the step: `click a face for the support (Esc cancels)`. The face under the pointer is tinted in the accent
   (the whole brep face, through `face_of`). The status row names it as you move: `[swept extrude s1l2]: plane, 40 mm2`.
   A click picks it.
3. Then each value in the field line, in order:
   - moved and point-moved: by=[x y z] mm;
   - cylinder: radial / axial / tangential, each yes or no, Left / Right;
   - force / bearing / remote / moment: [x y z]. The default is 100 N into the picked face along its inward normal,
     shown and editable;
   - pressure: MPa;
   - gravity: [0 0 -9810] mm/s2, no face.
4. A point support's at=, and a remote load's at=, are PICKED: a click snaps to the nearest brep vertex or edge midpoint
   within 8 px, else the surface point.

Each finished row is ONE statement recorded through the journal (`Journal::adopt`): undoable with `u`, saved with `s`.
Enter on a row edits its values; Delete or BackSpace removes it (with the journal's dependants rule). Every statement
the document can hold is reachable; nothing that can be picked is typed (faces, points, material, kinds).

On the model, while the screen is open, each support face is tinted moss and each load face clay. Each carries its
statement id, a force or bearing has an arrow from the face's centroid, and gravity has an arrow at the body's centre.

### (2) Running

- `r` runs the study. The panel's status row becomes `solving: <Progress.words verbatim>` (e.g. `meshing (round 2:
  refining)`, `solving (iterating), 42 %`, `checking the peak on a coarser mesh: meshed`) over a bar at
  `Progress.fraction`. The model stays navigable.
- Escape stops it. The row says `Stopped: study t1 (line 9) was stopped while solving (iterating); it holds no result`
  (StudyFault's own words).
- `k` checks the peak on request (`check_peak`) when the automatic check did not run; `K` adds the third level. Both
  run through the same seam and the same stop.
- A refusal says the cause and what to change. The words come from the cores; the screen adds only the lead.
  - Too big: `cannot run: study t1 (line 9) needs 3.1e9 bytes, past this machine's limit of 2.1e9; a coarser h asks for
    less (Enter on the study row edits h)`.
  - A document cap: `... past the document's budget=...; raise or remove budget=`.
- The host's limits: elements 5,000,000 and bytes 2 GiB, with check_dofs left at the default 20,000. They are constants
  in vug-view, said in the refusal.

### (3) The result on the model

Colour on the surface:
- von Mises on each boundary T6, drawn as four flat triangles on its corner and mid nodes.
- Colour per vertex from the result's own nodal value, INTERPOLATED across each triangle (a new Gouraud path in
  raster.rs). The light is the same `shade_on` factor.

The colour map, cividis (Nuñez, Anderton and Renslow, PLoS ONE 13 (2018) e0199239), at nine stated stops, linear
between them:
- #00224E, #123570, #3B496C, #575D6D, #707173, #8A8779, #A59F74, #C3B867, #FEE838.
- It is monotone in lightness and reads the same to deuteranopes and protanopes. No rainbow.
- Its endpoints and stops are pinned in a test.

The legend, at the left:
- `von Mises stress (MPa)`;
- a 240 px bar, the result's maximum (`worst.von_mises`) at the top and its minimum (the smallest nodal value) at the
  bottom;
- six labels at equal steps, in the result's own numbers;
- under the bar: `cividis: dark blue low, yellow high`.

The peak:
- An accent ring at `worst.point` and `peak 299.1 MPa`.
- When `PeakTrust.singular` is set, NO NUMBER at the marker: `peak: not a reliable number (below)`. The singular
  sentence is shown instead.

The sentences block, bottom-left, wrapped, never clipped:
- `PeakTrust::sentences()` verbatim.
- The safety line:
  - `factor of safety 2.41 against yield 235 MPa (steel-s235, recalled)`.
  - Below 1: `factor of safety 0.79 against yield 235 MPa (steel-s235, recalled): below 1, the part yields at the peak`.
    The lug at 2000 N does: 299 MPa.
  - When the factor governs at a singular point (`safety.on_support`, or the peak is singular and the factor's node is
    the peak's): `factor of safety: not given: it governs at the same point as the peak, which is not a reliable number`.
  - When the material states no strength: `no factor of safety: <id> states no strength (<material_core's refusal>)`.
  - Under MaxPrincipal with no tension: `no factor of safety: nothing is in tension`.
- `outside_linear`, when set: one line in the cores' words.
- The coarse-mesh flags, when set: one line each.
- The size: `18,189 degrees of freedom, solved in 0.98 s` (the host's clock, passed in; the core holds none).

The deformed shape:
- OFF by default: the colour is first read on the shape as designed, and an exaggerated shape misleads a first look.
- `v` turns it on. The surface then moves by u times N, with N the 1-2-5 number nearest to 5 % of the bounding
  diagonal over the largest displacement.
- SAID in the legend: `shape: deformed, displacements drawn 500 times their size` (off: `shape: as designed (v: deformed)`).
- Colours stay on the moved surface.

The pick:
- A click on the coloured surface rings the point and reads `at (12.31, 4.07, 1.00) mm: von Mises 123.4 MPa,
  displacement 0.0123 mm [0.0101 -0.0070 0.0000]`.
- The values are interpolated in the hit sub-triangle from its three nodes' own values, so exact at a node.
- A click on nothing clears it. Click only, no hover (the deviation map's rule: a moving number is not read).

### (4) The stale rule

The result keeps the document's text from when it ran (`doc_core::write`). When the journal's text differs (any edit to
the model or the study: a dimension, a fillet, h, a support):
- the result is NEVER painted. No colours, no legend, no marker, no figure.
- The model is drawn plain.
- The panel's status row: `the result is out of date: the model or the study changed after it ran; r runs it again`.
- An undo back to the identical text makes it current again: the same document, the same result.

### (5) Empty and refusal states

- No body: `nothing to study: make a body first`.
- A body and no study: `no study of <body> yet: Enter makes one`. h is the default: the body's smallest extent / 2,
  capped at its diagonal / 20, on a 1-2-5 step.
- No material: the row says `material: none (Enter to choose)`. `r` says `cannot run: <body> has no material; choose
  one on the material row`, doc_core's NoMaterial with its near names.
- No support: fea_core's Unconstrained, in its own words:
  `cannot run: the supports leave the body free to move: <FreeMode words, e.g. free to slide along x, free to turn
  about z>; add a support (fixed holds a face completely)`.
- Nothing loaded: `cannot run: the study has no load; add a load` (fea_core NoLoad).
- A face that has gone after an edit: the row turns critical with doc_core's replay refusal at its line (NoSuchFace,
  SourceGone, Ambiguous with the count). Enter on it re-picks the face.

## KEYS (every key added, named as the host spells it; no byte mapping added, no modifier bit used)

| key | where | what |
|---|---|---|
| `x` | outside a sketch and an edit | open / close the study screen (SHORTCUTS gains its row) |
| `Up` / `Down` | screen | move between rows; in a chooser, between choices (`Tab` too, the existing convention) |
| `Left` / `Right` | the study row; a yes / no value | the other study; toggle yes / no |
| `Return` / `KP_Enter` (FieldKey::Enter) | screen | edit / choose / confirm / make the first study |
| `Delete` / `BackSpace` (FieldKey) | a support or load row | remove it (undo brings it back) |
| `Escape` (FieldKey) | screen | cancel a pick or a field; while running, STOP; else close |
| `r` | screen | run / run again |
| `v` | a current result | deformed shape on / off |
| `k` / `K` | a current result | check the peak on a coarser mesh on request / with a third level |
| click | a pick step / a current result | pick the face or point / read the point |

The two disagreements are left exactly as they are. The screen reads keys only through their NAMES and
`FieldKey::of`, which already folds `"\u{7f}"` into Backspace. Delete and Backspace do the same thing on the panel, so
neither reading of 0x7F changes an outcome here. No modifier is read. Folding the two vocabularies stays owed to its own
arc: I name it, I do not touch it.

## THE THREAD (the solve must not freeze the face)

The core never runs a solve inside an input.
- `r` leaves a `Job` (the `StudyOut`, the `Limits`, the document text) that the face takes with `View::study_job()`.
- vug-view runs it on `tokio::task::spawn_blocking`, the runtime's blocking pool, one job at a time.
- The watch closure sends each `Progress` through a tokio mpsc channel back to the controller task. Each arrival is an
  input: `study_progress(p)`, then a frame.
- The closure answers `!stop`, an `Arc<AtomicBool>` that the controller sets when the core says stop (Escape).
- On return the controller hands the core `study_finished(result, text, seconds)`.
- The headless witness and every core test call `study::run_here(view, watch)`: synchronous, the same seam. A
  single-threaded face (UnaOS later) can do the same, or slice the work through the watch.

## PROOF

FRAMES: docs/dev/evidence/wave36-seat/vugstudyface/frames/, written by a vug-view test. The core paints and vug-view
encodes with pixel_core, which it already depends on. Each PNG has its words file beside it (the panel rows, the status
row, the sentences block, the legend labels, all as the core returned them), and frames.md is the index (amberusage's
form). Every case is solved in-test under 60 s dev:

1. The lug, h 2.5 / 8: the result, with the peak and its three sentences; safety 0.79, "the part yields".
2. The round-hole bar, h 10 / quarter 2 (11k DOF: the h 5 level is 60 s dev, too slow for a frame test): the result.
3. The L-bracket, h 5: the result, "peak: not a reliable number", the singular sentence, the safety not given.
4. The lug after h was edited: the stale state.
5. A study refused:
   - no support: Unconstrained in words;
   - too big: TooLarge, with small Limits.
6. A study mid-solve: the panel's bar and the words, from a real `Progress` captured by the watch.
7. Setup:
   - no study yet;
   - the material chooser;
   - picking a face (the hovered face tinted, its word in the status row);
   - a finished study's rows.
8. The deformed shape on, its scale said.

TESTS (vugface_core, std in tests only):
- Every sentence asserted from the core: rows, status, refusals, legend title and labels, safety and stale words.
- Colours from values in closed form: the ramp's nine stops and the linear steps between them; a manufactured linear
  field (von Mises = x on a box) gives vertex colours equal to ramp((x − lo) / (hi − lo)). The Gouraud path is checked
  at a known triangle's centroid against the mean of its three colours times `shade_on`'s factor.
- Pick to value: a click at a node's projected position reads that node's `nodal_von_mises` and `displacement`.
- The stale rule: an edit hides every coloured pixel (the frame equals the plain one); an undo brings it back.
- Every statement reachable: each support and load kind built by keys and clicks only, the document text asserted.
- Stop: Escape mid-run, then "Stopped ... holds no result"; the view still navigates.
- Go-reds:
  - the stale rule off (colours after an edit);
  - the singular rule off at the marker (a number shown);
  - the ramp reversed;
  - the pick by triangle centroid (the round trip fails);
  - the stop not forwarded;
  - the deformed scale unsaid (the legend line asserted).

## COMMITS AND FILES

1. **SR1443, setup.** vugface_core: src/study.rs new (the Screen: rows, choosers, the face and point picks, the
   statements through the journal, the words); src/view.rs (`View.study`, its rows in the key / press / release / paint
   order); src/help.rs (the `x` row); src/lib.rs; Cargo.toml (the three path dependencies); tests/study_setup.rs new.
   Cargo.lock: three edge lines.
2. **SR1444, running.** vugface_core study.rs (Job, progress, finished, stop, `run_here`, the refusal words);
   vug-view src/lib.rs (the worker on spawn_blocking, the channel, the stop flag), src/main.rs (the headless synchronous
   road for `--keys`); tests/study_run.rs new.
3. **SR1445, the result.** vugface_core raster.rs (the Gouraud path; the glyphs `%` `;` `'`), study.rs (ramp, legend,
   marker, sentences, safety, deformed, pick, stale); tests/study_result.rs new.
4. **SR1446, frames.** vug-view tests/study_frames.rs new; evidence frames/*.png, *.txt, frames.md.
5. **SR1447.** Full suites once (vugface_core, vug-view, doc_core, fea_core, volmesh_core, geom_core) after the load
   wait; --no-run for the dependents; README (cad), docs/dev/blueprint/vug.md, the ledger rows.

NOT touched: fea_core, doc_core (unless you choose the re-export), volmesh_core, material_core, brep_core, the
kernel, user-vug. Pins that move: none expected. The help table gains one row; tests/bodies.rs walks every SHORTCUTS key and
tests/pull.rs reads the `o` row, so I run both by name at SR1443 and list any that moves before the commit.

## THE MOCK (scratch probe, never committed; the core's own raster)

Files in scratch:
- (scratch) mock-lug.png (+ .txt);
- (scratch) mock-bracket.png (+ .txt);
- the probe source: (scratch) zz_mock.rs.

What they show:
- The lug through its document: 18,189 DOF, 0.98 s release; cividis from 0.6 to 299.1 MPa; peak 299.1 at the hole's
  bearing edge; the three sentences; safety 0.79.
- The L-bracket: 6,900 DOF, 0.13 s; peak marker "not a reliable number"; the singular sentence; "factor of safety: not
  given".

Defects the mock shows, which the design fixes:
- The sentence block ran off the frame's foot (wrap and place from the foot up).
- The panel's rows were clipped (wrap).
- The camera framed part of the lug under the panel (frame the free area).
- The triangles are flat (Gouraud).
- `%` and `;` were stand-ins (the glyphs).

## MEASURE: PASS and its conditions (as built)

- **The gap:** the default was taken: three in-tree path dependencies in vugface_core, doc_core untouched.
- **C1:** a singular peak's number appears nowhere.
  - The colour top is the highest nodal value outside the zone, the nodes of the elements holding the peak node
    (`study::zone`).
  - The zone is painted the top colour; the legend's top label reads `above <top> MPa`, with a note that the top colour
    marks the zone.
  - The marker carries no number, a reading inside the zone answers the sentence, and the safety line gives no factor.
- **C2:** the pointer reads (one BVH hit per pointer event, only while the screen is open). A click pins the reading,
  the next click or Escape unpins. Over a face it names the face and its statement.
- **C3:** `study::safety_words`, one place. The band is [1/(1+E), 1/(1−E)], and the figure the band used is named.
- **C4:** the keys are checked against SHORTCUTS in a test. The shadow table is in results-sr1443.md. The help shows
  the study keys while the screen is open.
- **C5:**
  - the peak label is white with a dark halo, the ring white with a dark outline;
  - the model is framed between the legend column, the panel and the sentences;
  - the sentences page (PageDown / PageUp) rather than leave the frame;
  - rows wrap;
  - a test checks every run at 960x600 and 640x480.
- **C6:** each figure has its unit: the material figures in their published units, the pick in mm, every legend label
  in MPa.
- **C7:**
  - one job at a time, and a second `r` is refused in words;
  - `x` or closing the window stops the job and joins its thread (the stop-then-drop test);
  - the limits are vug-view's `STUDY_LIMITS`, set in one place.
- **C8:** a result is shown only on its own study and its own document text (pinned with two studies).
- **C9:** `%`, `;`, `'` and `²` are added to the one font table. A test walks every sentence builder through
  `raster::has_glyph`.
- **C10:** frames/, frames.md and for-peter.md.
