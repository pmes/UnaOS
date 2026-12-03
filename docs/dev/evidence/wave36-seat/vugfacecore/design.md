DESIGN — VUGFACECORE (plan arc F1 FACE-CORE-EXTRACT, decision RD-1; LEDGER SR1326 for commit 1). Executor vugfacecore, Opus.
Worktree /home/user/exec/vugfacecore, branch exec-rmbp-vugfacecore, cut 99a98dab6 (status clean, measured).

ALIGN:
(a) CODEX handler: Vug (docs/CODEX.md:45, "3D — CAD viewing, editing, and CAM/Slicing"). Seam: shared-core.
    The capability built here is the FACE BEHAVIOUR of Vug: the camera and navigation, the software raster that turns
    the model + view into RGBA, the tool state machines (sketch tools with inference and the dimension tool, the extrude
    pull, the fillet / chamfer edge tool), selection and pick, the journal (document, undo / redo, the tree rows, the fix
    cards, the status / corner text) and the help overlay.
(b) BP-shape-2 (shape.md:14), BP-handlers-4 (handlers.md:16), R104 (RULINGS.md:135): ONE no_std + alloc core,
    `unaos/libs/cad/vugface_core`, #![no_std] #![forbid(unsafe_code)], the sibling manifest shape (std = [] seam only,
    default ["std"], linked with default-features = false), geom_core / sketch_core / brep_core / mesh_core / doc_core /
    palette_core / libm by path. Its two callers:
    - HOST: vessels/vug-view links it and keeps ONLY face-only lines: the window (main.rs quartzite / headless PNG),
      the platform input source (bandy SMessage -> the core's input vocabulary: lib.rs Viewer::input, Button::from_wire's
      wire numbers), file open / save (lib.rs open_*, save, save_as, write_atomic, photo path refs; model.rs `open` /
      `read_mesh` = std::fs::read + the core's byte parser; journal `beside` = std::path), and blitting what the core
      answers (Viewer::frame -> SurfaceBlit). This arc ALSO leaves photo.rs (2,056) and deviation.rs (1,239) in the host,
      MEASURED and owed (they need principia, doc_host, bandy Intent and std::path today); they plug into the core's
      input order and layers through ONE trait the core defines (`view::Face`, below), so the order is the core's.
    - UnaOS: unaos/crates/user-vug (NOT edited in this arc; arc F2, the bench's leg). It will link vugface_core with
      `View<()>` (the unit `Face`: every face row answers None) and call exactly: `Model::from_triangles` /
      `model::mesh_from_bytes(ext, bytes)` + `Model::from_mesh` (open a mesh from file bytes), `doc_core::read` +
      `Journal::load` (open a .vug from its text), `View::new`, `View::input(&Model, Input)` (every press / release /
      move / wheel / pinch / key / resize), `raster::render(&Model, &View) -> Frame` (straight RGBA top row first, to
      blit), `Journal::dirty` / `doc_core::write` (the text to save), `help::SHORTCUTS`. It will SHOW the same pixels the
      host shows for the same model, view and input (same bytes: libm on both faces, below).
    Lines outside the core and why each is face-only: listed in FILES per commit (window, input mapping, files, blit,
    and the two measured-owed host roads photo / deviation behind `Face`).
(c) Rows kept, each checked against the diff:
    BP-shape-2 kept (the core is the ONE home; host and ring-3 link it). BP-handlers-4 kept (the midden_core / timeline_core
    shape: host face + UnaOS face, one core). BP-vug-1 kept: geometry stays f64 (sketch plane hits keep `ray_f64` /
    `project_f64` f64, view.rs:225-257; brep / sketch / doc untouched); the camera and raster are on the f32 SIDE of
    mesh_core's `to_f32_buffers` exactly as today (they read Model::positions f32), and euclase is not touched (it stays
    f32 for the GPU, BP-vug-1's own words). BP-vug-2 kept: every Tol the moved code names is `geom_core::Tol::DEFAULT` /
    `brep_core::Tol` / `mesh_core::Tol` as today; the pixel constants (SNAP_PX 8, HV_DEG 3, CLICK_PX 4, REOPEN_PX 12) are
    screen-space UI thresholds, not geometric epsilons, moved unchanged. BP-vug-4 kept: the core does no I/O (every
    std::fs / std::path line stays host), no clock, alloc only. BP-vug-3, -5, -6, -7: not touched (no Make, scan, format
    or proposal code moves; photo / deviation stay host this arc). BP-shape-1/3/4/5/6/7/8/10/11/12/13: no kernel,
    no una-abi, no board name, no new dep (libm, palette_core, the cad cores are in-tree / already locked).
    Blueprint invariant NEW: yes, one: "Vug's face behaviour lives in vugface_core; a face keeps window, input mapping,
    files and blit" -> a clause `VUG-FACE-CORE BUILT by SR1326 (...)` appended to the VUG-FACE-1 row of
    docs/dev/blueprint/vug.md (by exact substring at the row's end), naming the f32 camera / raster on the f32 side of
    the mesh_core seam and the owed rows below.
(d) LAWS: §3 (one arc, milestones each green; never stash / rewrite; blueprint front gate; deps), §4 (executor builds
    and proves its own fixture, Opus), §5 (verification from execution: go-red by mutation; a pipe launders the
    verdict; byte identity measured, never argued), HEAD rules 16-21 (R131 front gate, ALIGN, gates leg, ledger shape,
    branch registry untouched).

MEASUREMENT AT THE CUT (99a98dab6)

The host face today (vessels/vug-view/src, 8,452 lines): lib.rs 626, main.rs 235, view.rs 507, raster.rs 430, model.rs
116, extrude.rs 104, fillet.rs 269, sketch.rs 1,580, journal.rs 1,290, photo.rs 2,056, deviation.rs 1,239.
Units = top-level fn / struct / enum / const / type items: view 48, raster 30, model 12, extrude 8, fillet 16,
sketch 91, journal 82. Tests: 144 (view 12, sketch 12, fillet 9, journal 22, photo 46, deviation 43).

THE CLOSURE (who names whom, measured by the `use` lines and `crate::` calls):
- LEAVES (name nothing in the face): model.rs (mesh_core only), extrude.rs (brep_core, model), the camera types in
  view.rs:13-148 (Button, Action, Preset + table / click_menu / resolve / name / parse / next, PRESETS, CLICK_PX, UP,
  PITCH_MAX, ORBIT_PER_PX, Camera + basis / view: 18 units, 147 lines; bandy's MOD_* / BUTTON_* the only outside names),
  the raster primitives in raster.rs (BACKGROUND, ALBEDO, ACCENT, GRID_MAJOR, GRID_MINOR, AXIS, MAJOR_MM, MINOR_MM,
  Frame + pixel, rgba, v3, corners, Sv, edge, raster_tri, line_cover, blend, line, tint, FONT, glyph, text: 23 units,
  about 310 lines).
- ONE STRONGLY CONNECTED SET (each names the others): View (view.rs:150-507: `design: sketch::Design`,
  `fillet: Option<fillet::EdgeTool>`, `help: Option<crate::Help>`; key / press / motion / release / wheel call
  sketch::, fillet::, journal::), raster::render / fill / grid / triad / shade / shade_on / tri_colour (take &View),
  sketch.rs (Design holds `journal: journal::Journal`, sketch.rs:157-168; every tool fn takes &View), journal.rs (uses
  sketch::{Design, SketchFace, Dim, Dimension, type_into}, extrude::{Body, Pull}, view::View), fillet.rs (uses
  view::View, sketch::*, extrude::Body, journal::*), lib.rs Help + SHORTCUTS (lib.rs:29-64, :462-501; Help reads
  journal::panel_fit). About 3,720 lines. It cannot be cut into the brief's example pieces (camera+raster+pick /
  sketch+inference / journal+fillet+tree) without inventing temporary seams, which would be redesign, not transcription.
- The set reaches the two host-only files at exactly these sites (measured): view.rs:315-327 (key: fillet -> photo::key
  -> journal -> deviation::datum_key -> sketch -> deviation::key -> base), :352 (press: photo::press -> fillet::press ->
  sketch::press -> navigation), :370 (motion: photo::hover), :398 (release: photo::release), :409 (the Pick arm:
  deviation::fault_click, then the hit, then deviation::pick), :421 (wheel: photo::wheel), :261-265 (overlay: sketch,
  fillet, photo::overlay, deviation::overlay, journal, deviation::line_overlay, help), raster.rs:105 (tri_colour:
  deviation::albedo), :120 (render: photo::underlay between grid and triad); journal.rs:148 calls
  `deviation::split_faults` (deviation.rs:706-709, 4 lines, pure: journal::solid_stmts) and journal.rs:1105, :1199 call
  `photo::renamed` (photo.rs:1020-1044, 25 lines, pure text). Nothing else in the set names photo or deviation.
- Outside dependencies of the set: std only for std::mem (-> core::mem), std::sync::Arc (-> alloc::sync::Arc),
  std::fmt (-> core::fmt), std::f64::consts (-> core::f64::consts), journal::beside (journal.rs:1121, std::path +
  &Viewer: stays host), and the float methods below; bandy only for the five MOD_* / BUTTON_* constants (view.rs:10);
  euclase only for Vec3 / Mat4 (view.rs:11, raster.rs:13, deviation.rs:246).

FLOAT MATH (the one byte-identity hazard, measured before writing this):
- A no_std core has no f32 / f64 sin, cos, tan, atan, asin, exp, hypot, atan2, sqrt, floor, ceil, round, rem_euclid,
  powi (a no_std probe crate refused rem_euclid and powi by E0599; abs / min / max / clamp / is_finite / to_radians /
  to_degrees are in core). The siblings take every one from libm (MATH-ONE SR362, geom_core / mesh_core Cargo.toml).
- Measured (probe in my scratch, release, 2,000,000 random inputs each): libm vs the platform libm std calls differ in
  the last bit on sinf 1.3 %, cosf 1.3 %, tanf 14 %, atanf 0.4 %, asinf 9 %, expf 10 %, f64 sin / cos 3 %, tan 4 %,
  hypot 14 %, atan2 18 %; sqrt / sqrtf / floor / round 0 (correctly rounded). Every trig input the PNG guard's camera
  uses agrees bit for bit (yaw 90 / 135 / 180 deg and the home / top pitch: sin and cos; tan of the half field of view;
  look()'s atan, asin and sin).
- DECISION: libm on both faces, as every sibling (a std-gated math switch would make the two faces compute different
  pixels for the same input, and the siblings' `std` feature is "the seam only: nothing in src/ is std-gated").
  Exact transcriptions where they exist: rem_euclid -> `let r = libm::fmod(x, m); if r < 0.0 { r + m.abs() } else { r }`
  (std's own body; fmod is exact), powi(2) -> `e * e` (__powidf2's n = 2 path), floor / ceil / round / sqrt -> libm
  (exact). The guard that may not move (144 unchanged + the PNG byte-identical) measures it; if any of the 144 or the PNG
  moves, that is a STOP-and-report, not a fix in a test.

THE MECHANISM I EXTEND / FOLLOW
- The crate shape: the cad siblings' manifest (geom_core/Cargo.toml:8-17: no_std + alloc, forbid(unsafe_code), libm,
  `std = []` seam only), root Cargo.toml member line beside the other unaos/libs/cad members.
- The face-core shape: timeline_core::face at ebd115433 (NOT at this cut: face.rs / face/route.rs are absent from
  99a98dab6; read on that ref for the pattern only, no code copied): INPUT as the core's own vocabulary, the face's
  order owned by the core, the rows a face answers named, the host adapter re-exporting under the same names
  ("Moved whole from stria::nle_face (re-exported there under the same names)").
- The ORDER: View::key / press / motion / release / wheel and raster::render / View::overlay keep their order verbatim
  in the core. The host's photo / deviation rows are answered through ONE trait `vugface_core::view::Face` with one
  associated fn per row, each defaulting to "no answer" (None / false / nothing drawn), named by the host fn that answers
  it today: key_first (photo::key), key_datum (deviation::datum_key), key_last (deviation::key), press_first
  (photo::press), hover (photo::hover), release_first (photo::release), click (deviation::fault_click), picked
  (deviation::pick), wheel_first (photo::wheel), albedo (deviation::albedo), underlay (photo::underlay), overlay_mid
  (photo::overlay then deviation::overlay), overlay_top (deviation::line_overlay). `impl Face for ()`: user-vug's face.
- The view carries the face's own state as `View<X: Face = ()> { ..core fields.., pub ext: X }` with
  `Deref / DerefMut<Target = X>`, so `view.photo` / `view.deviation` / `view.sheet` / `view.entry` in the host (and in
  the unchanged tests) read the host's `Ext` struct through auto-deref, and photo.rs / deviation.rs keep taking
  `&mut View` (the host alias `pub type View = vugface_core::view::View<Ext>`). Every core fn that takes a View gains
  `<X: Face>` (mechanical; counted in the commit).
- INPUT (new, the core's vocabulary): `view::Input { Press { button, mods, x, y }, Release { x, y }, Move { x, y },
  Wheel { dy }, Pinch { scale, x, y }, Key(&str), Resize { w, h } }` and `View::input(&mut self, &Model, Input) -> bool`,
  which is today's Viewer::input match body minus the bandy decode (lib.rs:186-214). The core's mods bits and button
  numbers carry bandy's wire values (MOD_SHIFT 1, MOD_CONTROL 2, MOD_ALT 4, BUTTON_RIGHT 1, BUTTON_MIDDLE 2), so the host
  mapping is the identity, held by a compile-time `assert!` in the host that each equals bandy's (a drift is a compile
  error). Key names are today's host spellings (FieldKey::of, sketch.rs:1111; View::key's names); user-vug maps its ring
  bytes onto them (F2). Viewer::key keeps its host order (help_key [core] -> line_key [deviation, host] -> save_as_key
  [file road] -> save -> View::key [core]) because the `:` line and Save As are host roads that sit between.

WHAT I WILL NOT DUPLICATE
- No second order: the host's View::key / press / motion / release / wheel, raster::render and View::overlay bodies are
  deleted from the host and exist once, in the core.
- No second copy of any moved item: the host modules become re-exports (`pub use vugface_core::<m>::*`) under today's
  paths, plus only the host-only lines named below.
- split_faults (deviation.rs:706) and renamed (photo.rs:1020) MOVE into the core's journal (their one caller set is the
  journal + the host files, which then call the core's); deleted from deviation.rs / photo.rs.
- No new geometry, no new numeric epsilon.
- ONE COPY I CANNOT AVOID, named: the f32 Vec3 / Mat4 subset the camera and raster use (euclase vec3.rs: new, zero,
  dot, cross, mag_sq, magnitude, normalize and the + - * / neg ops; mat4.rs look_at_rh + mul_vec4 + transform_point3;
  vec4 the four lanes they read), transcribed into `vugface_core::math` (about 120 lines). euclase cannot be linked by a
  no_std core (it links wgpu and transmutes in to_cols_array, libs/euclase/Cargo.toml, mat4.rs:197), and geom_core's
  Vec3 is f64 (would move the PNG). After commit 1 vug-view no longer links euclase at all, so Vug has ONE f32 camera
  math (the core's); euclase keeps its own for the GPU pipeline (VECTORS_DIRECTIVE). Owed row proposed:
  VUG-FACE-CAMERA-F64 (the camera on geom_core's f64 with the f32 only at the raster, a golden re-pin arc) OR euclase's
  math split into a no_std crate both link; the seat chooses.

FILES AND THE SHAPE OF EACH CHANGE — a series of THREE commits, in order, each green before the next

Commit 1 — VUGFACECORE (SR1326): the crate and the LEAVES.
- unaos/libs/cad/vugface_core/Cargo.toml (new: the sibling shape; deps geom_core, mesh_core, brep_core, sketch_core,
  palette_core, libm by path; doc_core joins in commit 2).
- src/lib.rs (new: CHARTER line "Vug — shared-core", module doc naming both callers, the module list).
- src/math.rs (new: the euclase f32 subset above, transcribed op for op).
- src/model.rs (moved from vug-view model.rs:11-97: Model, from_triangles, from_mesh, positions, indices,
  triangle_count, bounds, centre, radius, pick; plus `mesh_from_bytes(ext, bytes, label)` = read_mesh's parse half,
  model.rs:104-115, with the extension computed by the HOST through std::path as today).
- src/extrude.rs (moved whole, extrude.rs:15-104; std::fmt -> core::fmt, Arc -> alloc::sync::Arc, powi(2) -> e * e).
- src/view.rs (the camera types, view.rs:13-148, verbatim; bandy constants -> the core's MOD_* / BUTTON_* with the same
  values; euclase -> math).
- src/raster.rs (the 23 primitive units above, verbatim; f32 floor / ceil / round -> libm).
- vessels/vug-view: Cargo.toml (+ vugface_core, - euclase), model.rs -> `pub use vugface_core::model::*` + host `open`
  / `read_mesh` (fs read + the core parser), extrude.rs -> re-export, view.rs (View stays: imports the core camera
  types, euclase::Vec3 -> vugface_core::math::Vec3 re-exported as `view::Vec3`, the bandy==core assert), raster.rs
  (render / fill / grid / triad / shade / shade_on / tri_colour stay; the primitives re-exported), deviation.rs:246
  (pick's hit type path), lib.rs:120 (Model::open -> model::open).
- Root Cargo.toml (one member line), Cargo.lock (as cargo writes it), unaos/libs/cad/README.md (the crate's row),
  docs/dev/LEDGER.md (SR1326 at the end of the table), docs/dev/evidence/wave36-seat/vugfacecore/ (design.md, logs).
- Tests changed, PATH ONLY, counted: tests/view.rs:262, :275, :280, :281 `Model::open(` -> `vug_view::model::open(`
  (an associated fn on a core type cannot read a file: 4 lines); tests/deviation.rs:593 `euclase::Vec3::new` ->
  `vug_view::view::Vec3::new` (1 line). Nothing else.
- Core suite (new, tests/leaves.rs): Preset::resolve tables (the host presets test's rows), Model::pick on the 20 mm
  cube, Camera::basis orthonormal, raster::line / text pixels, mesh_from_bytes refusals by name (STL / PLY / OBJ words).

Commit 2 — VUGFACECORE2 (SR id from the seat): the strongly connected set.
- vugface_core: view.rs gains View<X: Face = ()> (view.rs:150-507 verbatim: new, focal_px, ray, project, basis_f64,
  ray_f64, project_f64, overlay, hit, centre, look, home, front, right, top, key, resize, press, motion, release, wheel,
  pinch, zoom_target, orbit, pan, dolly, help_key, help_overlay), the `Face` trait, `impl Face for ()`, `Input` and
  View::input; raster.rs gains render / fill / grid / triad / shade / shade_on / tri_colour (raster.rs:71-165, 226-278,
  verbatim, the two host calls through Face); sketch.rs (moved whole, 1,580; every `&View` fn gains <X>; libm for the
  float methods; pub(crate) -> pub for the items photo.rs / deviation.rs / lib.rs read: fmt_value, refusal_word,
  type_into, type_text_at, FieldKey + of, caret_key, field_char, SketchFace::issued); journal.rs (moved, 1,290 minus
  `beside`; + split_faults, renamed; pub(crate) -> pub: live_solids, live_outs, type_pair, parse_pair, panel_fit,
  panel_cols, paint_panel, field_line_at, hold, standing, held_roots); fillet.rs (moved whole, 269); help.rs (lib.rs
  SHORTCUTS + Help, verbatim); Cargo.toml + doc_core.
- vessels/vug-view: view.rs -> `Ext { photo, deviation, sheet, entry }` + `impl Face for Ext` (each row one call to
  today's photo:: / deviation:: fn) + `pub type View = vugface_core::view::View<Ext>` + `pub use` of the camera names;
  raster.rs, sketch.rs, fillet.rs -> re-exports; journal.rs -> re-export + `beside` (host: std::path, &Viewer);
  lib.rs: SHORTCUTS / Help re-exported at the crate root, Viewer::input maps SMessage -> view::Input (BrowserAuxButton
  through Button::from_wire, BrowserResize -> Input::Resize then `true` as today), everything else unchanged;
  photo.rs / deviation.rs: `crate::` paths that pointed at moved pub(crate) items keep working through the re-exports;
  split_faults / renamed definitions deleted and their callers pointed at journal::; no behaviour line edited.
- docs/dev/LEDGER.md (its row), README row updated.
- Witness: the 144 host tests UNCHANGED (beyond commit 1's 5 counted lines) and the PNG byte-identical.

Commit 3 — VUGFACECORE3 (SR id from the seat): the face core's OWN suite and the measurements.
- unaos/libs/cad/vugface_core/tests/face.rs: the moved state machines driven by `View<()>::input` / `View::key` with the
  host tests' numbers and no host crate: the 160x120 cube front view (pixel 86,62 is the lit colour of triangle 4 or 5,
  the corners the background), click picks and highlights, orbit keeps the pivot under the cursor, zoom keeps the cursor
  point, the Onshape right click does not orbit; the rectangle by events infers H / V / coincident, the dimension tool
  makes it exact, extrude ten gives the box volume, a typed pull; f 2 Enter fillets the top front edge to the SR502
  volume, Shift+f 2,3 chamfers to 970, u restores; undo / redo step the snapshots, editing the width row regenerates.
  Each numeric reference is the host test's (named in the comment with its host test name and the closed form it
  pins), tolerance the host test's.
- tests/heap.rs: a counting global allocator (the TEST crate's, the lib stays forbid(unsafe_code)) measures peak heap
  for the cube fixture: (1) the 20 mm cube mesh, View::new + one render at 160x120 and at 800x600; (2) a cube DOCUMENT
  (rectangle 20 x 20 + extrude 20, doc_core::read) through Journal::load + one render at 800x600; the peaks printed and
  pinned as a ceiling (measured value + stated margin).
- no_std proof: `cargo check -p vugface_core --no-default-features` rc 0; go-red by planting `use std::vec::Vec;` in
  src/lib.rs (must fail E0432 / unresolved std), restored byte-identical by sha256.
- docs/dev/blueprint/vug.md: the VUG-FACE-CORE clause on the VUG-FACE-1 row (exact-substring append); LEDGER row.

TESTS AND GUARDS (every run: `free -m` >= 6000 MB, the env of the brief, timeout 3000, one run at a time, log + rc)
- BASELINE before any edit: `cargo test -p vug-view` (expect 144 / 0) with the PNG's sha256 recorded from
  $CARGO_TARGET_TMPDIR/vug-cube-front.png; `cargo test` of the cad crates I depend on: geom_core, sketch_core,
  brep_core, mesh_core, doc_core, make_core (doc_core's dep), palette_core (name sets recorded from `--list`).
- AFTER EACH COMMIT: the same runs; name sets identical apart from the tests I add; vug-view 144 pass with only the
  5 counted path lines changed; the PNG sha256 equal to the baseline; vugface_core's own suite; `cargo check -p
  vugface_core --no-default-features`; `./arroyo gates` from unaos/ (deps known red at the cut; every other red named
  with its first line); `bash unaos/scripts/ledger-check.sh` count before / after (my rows add none).
- Go-red per new test table (leaves.rs, face.rs, heap.rs): one mutation each in the core (e.g. CLICK_PX 4 -> 40;
  HV_DEG 3 -> 0; the heap ceiling), the red logged to .txt, the file restored byte-identical by sha256.
- No test contacts a non-loopback host (none of these opens a socket).

THE GATE (GATE-ONEFACE)
- unaos/scripts/oneface.registry and oneface-check.py are ABSENT at 99a98dab6 (added on 20b49b9ab, another line). Not
  built here (not in my files). Proposed rows for when it reaches this line (its grammar, read at 20b49b9ab):
    vug | core | unaos/libs/cad/vugface_core
    vug | charter | Vug
    vug | scope | vessels/vug-view handlers/vug unaos/crates/user-vug
    vug | face | vug-view vessels/vug-view
    vug | distinct | SHORTCUTS            # the key table / help rows (host + ring-3 must read the core's)
    vug | distinct | world_planes
    vug | distinct | snap_at line_marks   # sketch inference
    vug | distinct | SNAP_PX HV_DEG REOPEN_PX CLICK_PX ORBIT_PER_PX PITCH_MAX
    vug | distinct | panel_fit panel_cols paint_panel field_line_at   # the tree panel
    vug | distinct | regenerate solid_stmts live_solids split_faults   # the journal's rules
    vug | distinct | tri_colour raster_tri line_cover   # the raster
    vug | distinct | edge_at                # the fillet edge pick
    vug | word | type_text_at caret_key field_char   # generic field-editing names: flagged only in a tied file
  Rule 2 then reds any of these declared under vessels/vug-view or unaos/crates/user-vug outside the core. Today's
  photo / deviation words (offer, glyphs, corner, retint, ...) are NOT registered until they move (they would be baseline).

LEDGER IDS: SR1326 for commit 1 (the brief). I ask the seat for the ids of commits 2 and 3.
ledger-check at the cut, before any edit: `GATE-LEDGER: RED — 2960 finding(s) across 5 file(s), 3734 rows` (and
GATE-BRANCH red=2454, the pre-repair registry); each of my rows must leave the GATE-LEDGER count at 2960.

OWED (named now, measured where possible; carried to the hand-back)
- F1-PHOTO (photo.rs 2,056 lines, 46 tests) and F1-DEVIATION (deviation.rs 1,239, 43 tests) into the core: they need
  principia's prefs read (photo.rs:1268-1296), doc_host DirLib, bandy Intent (photo.rs:43) and std::path; each is its own
  measured arc; until then they are the host's `Face` rows.
- VUG-FACE-CAMERA-F64 or the euclase no_std math split (above).
- F2 (the bench): user-vug's link; the hand-back lists what user-vug must provide and the measured heap.

THE SEAT'S VERDICT (received before any edit):
MEASURE: PASS — SR1326 to SR1328 create vugface_core and move Vug's face behaviour into it in three commits (the leaves: model, extrude, camera types, raster primitives; then the one strongly connected set: the view with its input order, render, sketch tools, journal, fillet and help, with the host's photo and deviation rows answering through one Face trait whose unit impl is the UnaOS face; then the core's own event-driven suite and the heap measurement), transcribed not redesigned, libm on both faces, guarded by the 144 host tests unchanged and the cube PNG byte-identical.
Ids: commit 2 SR1327, commit 3 SR1328. Rulings: the f32 maths copy ACCEPTED for this arc, the owed fix named VUG-FACE-MATH-ONE (euclase's maths as a no_std crate both link; math.rs carries the euclase file:line of each fn); libm on both faces YES (the PNG or any of the 144 moving is a STOP); the oneface gate is not built here, rows go in oneface-rows-proposed.txt; photo.rs / deviation.rs behind Face accepted as OWED, each its own arc, the Face doc naming each row's host fn and that the row is temporary.
Conditions: (a) commit 2 carries the unit census and a mechanical proof that bodies are byte-identical apart from listed edits (script kept in evidence); (b) View<()> compiles and runs every core test with no host type, commit 3's suite uses only View<()>; (c) the ring byte -> key name table for user-vug, from the Stria line's keys.rs ring map if readable, else owed to F2; (d) heap peak for the two cases with a ceiling and stated headroom; (e) rule 20 for three rows, rule 21, the vug.md clause by exact-substring insert quoted before and after; (f) a host test changing beyond the 5 counted path lines, or the PNG moving, is a STOP.
