# VUG: the modelling core and materials analysis, a plan

Read at `99a98dab6` (the united line exec-keeper-trunk, the read-only tree `rev-trunk`). Every path below is repo-relative.
Peter's request (2026-12-03, verbatim): "is there more work that you could do on CAD. not so much the printing but the core
of the CAD software to make models and don't forget to add materials analysis so that designs can be tested in software".

Scope: (A) the modelling core, not CAM, slicing or printing; (B) a new capability, materials analysis, so a design is tested
in software before it is made.

Conventions in this file. A measured fact carries `path:line` or a test name. "WORKS" names a test. "PARTIAL" quotes the
refusal string from the source. "ABSENT" means a content search of the named files found nothing (the search is named).
Anything not measured is marked NOT MEASURED. Finite element and solid modelling theory is marked (theory) with the formula.

The binding rule (R104, BP-shape-2 `docs/dev/blueprint/shape.md:14`, BP-handlers-4 `docs/dev/blueprint/handlers.md:16`, HEAD
rule 18): a capability is ONE `no_std` core under `unaos/libs/`, linked by the host face AND the ring-3 app. Vug is one app.
Every arc below names its core, both callers, and what each face shows.

## Measured at this sha: the suites

One run each, `cargo test --offline --locked --no-fail-fast` on the root workspace, target dir outside the tree, exit read
from the log (`echo EXIT $?`), counts summed from every `test result` line (no pipe on the verdict):

| crate | passed | failed | ignored |
|---|---|---|---|
| geom_core | 28 | 0 | 0 |
| sketch_core | 20 | 0 | 0 |
| brep_core | 55 | 0 | 0 |
| mesh_core | 30 | 0 | 0 |
| doc_core | 77 | 0 | 0 |
| step_core | 13 | 0 | 0 |
| make_core | 50 | 0 | 0 |
| scan_core | 51 | 0 | 0 |
| photo_core | 32 | 0 | 0 |
| pump_core | 25 | 0 | 0 |
| **ten cad crates** | **381** | **0** | **0** (57 test binaries, EXIT 0) |
| vessels/vug-view (the host face) | 144 | 0 | 0 (EXIT 0) |

No suite exists for the UnaOS face's CAD behaviour because it has none (section 1.0); `user-vug` was not built (no ring-3
build on this seat).

## 1. What a person can model today, per face

### 1.0 The two faces

| face | crate | what it links | anchor |
|---|---|---|---|
| host | `vessels/vug-view` (11 source files, 8,452 lines) | mesh_core, sketch_core, brep_core, geom_core, photo_core, doc_core, scan_core, plus euclase, bandy, quartzite (macOS), principia | `vessels/vug-view/Cargo.toml` |
| UnaOS | `unaos/crates/user-vug` (one file, 4,108 lines) | `una-abi` only: no CAD core, no `alloc` | `unaos/crates/user-vug/Cargo.toml:51-52`; `unaos/crates/user-vug/.cargo/config.toml` (`build-std = ["core", "compiler_builtins"]`, no alloc) |

`user-vug` is the UVUG-3 interactive crystal demo: a 288x288 window, a 14-vertex quartz crystal in Q16.16 integer maths
rotated by drag / WASD and zoomed by Q / E, banded across two EL0 worker threads (`unaos/crates/user-vug/src/main.rs:5-30`,
`:702` `crystal_vertices`, `:1118-1121`). It reads no file and holds no mesh, sketch, body or document (content search of
`main.rs` for `SYS_OPEN`, `mesh`, `sketch`, `.vug`, `.stl`: no hit). **On UnaOS a person can model nothing today.** Every
WORKS / PARTIAL row below is a host-face row; the UnaOS column is ABSENT throughout. Under R104 that difference is itself
the largest defect in the program (section 2.0).

Two facts make the UnaOS face reachable without a new mechanism: ring-3 targets are hardware float on both arches
(`unaos/x86_64-unknown-none.json:15` `+sse,+sse2`; `unaos/aarch64-base.json:7` `+neon`; FXSAVE per task, BP-ring3-11
`docs/dev/blueprint/ring3.md:23`), so the f64 cores run in ring 3; and a ring-3 ELF already links `no_std + alloc` cores
from `unaos/libs/` with a global allocator (`unaos/crates/user-aether/Cargo.toml:39-43`, `.cargo/config.toml` build-std
with alloc, `src/main.rs:108` `#[global_allocator]`).

### 1.1 Sketch

| item | host vug-view | UnaOS | evidence |
|---|---|---|---|
| entities: point, line, circle, arc | WORKS | ABSENT | `unaos/libs/cad/sketch_core/src/entity.rs:18-32`; face keys `l` / `c` / `a` / `p` (`vessels/vug-view/src/lib.rs:40`); tests `sketch_core` solve.rs `slot_two_lines_two_tangent_arcs`, vug-view tests/sketch.rs `rectangle_by_events_infers_h_v_and_coincident` |
| nineteen constraints (coincident, on-line, on-circle, horizontal, vertical, parallel, perpendicular, two tangencies, equal length / radius, distance, point-line distance, angle, radius, diameter, fix, midpoint, symmetric) | WORKS | ABSENT | `unaos/libs/cad/sketch_core/src/constraint.rs:271-298`; tests solve.rs `angle_perpendicular_midpoint_symmetric`, `circles_tangent_diameter_point_on_circle_and_line_distances` |
| solver: one weighted min-norm Levenberg-Marquardt, DOF counted with free entities named, redundant named, conflicting refused by name, drag solve | WORKS | ABSENT | `sketch_core/src/solve.rs:47-55` (Refusal: `Conflicting`, `Redundant`, `Diverged`), `:247` `solve`, `:263` `drag`, `:304` `dof`; tests `rectangle_fully_constrained_has_no_dof`, `under_constrained_rectangle_names_its_free_entities`, `conflicting_pair_is_refused_by_name_and_the_sketch_is_unchanged`, drag.rs `drag_one_corner_keeps_the_rest_still` |
| inference while drawing (coincident within 8 px, midpoint, horizontal / vertical within 3 degrees, line-circle tangency, point on circle) | WORKS, host code only | ABSENT | `vessels/vug-view/src/sketch.rs:12-13`, `:190-191`; this logic lives in the host crate, not a core (section 2.0) |
| dimension tool (typed value, type-to-override the pull) | WORKS | ABSENT | `vessels/vug-view/src/lib.rs:42`; tests/sketch.rs `dimension_tool_makes_the_rectangle_exact`, `a_conflicting_dimension_is_refused_and_the_sketch_is_unchanged` |
| erase with cascade | WORKS | ABSENT | `sketch_core/src/entity.rs:281` `remove_entity`; `vessels/vug-view/src/sketch.rs:545`; tests erase.rs `removing_a_point_cascades_its_lines_and_constraints_and_still_solves` |
| profiles (outer CCW, holes CW, exact areas) | WORKS | ABSENT | `sketch_core/src/profile.rs:136`; test profile.rs `square_with_a_circular_hole_and_an_island` |
| sketch on a body face | PARTIAL: keeps the face's Frame only, not its Name, so an edit upstream does not move the sketch | ABSENT | vug.md VUG-FACE-1 row, owed VUG-FACE-SKETCH-ON-FACE-NAMES |
| splines, ellipses, construction geometry, offset, trim / extend, sketch mirror / pattern, projected model edges, text | ABSENT | ABSENT | `sketch_core/src/entity.rs:18-32` (no other entity kind); owed VUG-SKETCH-SPLINE |
| large sketches | PARTIAL: dense normal equations (`geom_core::linalg::cholesky_solve`, `unaos/libs/cad/geom_core/src/linalg.rs:107`); "a sparse solve past a few hundred parameters" owed (vug.md VUG-SKETCH row) | ABSENT | NOT MEASURED where it slows |

### 1.2 Features

| feature | host vug-view | UnaOS | evidence; the refusal quoted where PARTIAL |
|---|---|---|---|
| extrude of a profile, holes become inner loops | WORKS (`e`, drag or typed distance) | ABSENT | `unaos/libs/cad/brep_core/src/build.rs:174`; `vessels/vug-view/src/extrude.rs:23`; tests sweep.rs `extruded_rectangle_with_a_rectangular_hole`, vug-view `extrude_ten_gives_the_box_volume`. PARTIAL past that: an arc extruded off the sketch normal refuses `ObliqueArc` (`build.rs:209-211`) |
| revolve (segments to plane, cylinder, cone, sphere, torus; partial angles) | core and document WORK; NO face tool | ABSENT | `build.rs:296`; doc `Stmt::Revolve` `unaos/libs/cad/doc_core/src/lib.rs:208`; tests sweep.rs `revolved_rectangle_is_the_cylinder`, `partial_revolves_validate`; refusals `ProfileCrossesAxis`, `Unsupported("arc touching the axis inside its sweep")` (`build.rs:404`); owed VUG-FACE-REVOLVE |
| boolean union / difference / intersection | core only, plane and cylinder faces; NOT in the document, NOT in the face | ABSENT | `brep_core/src/bool.rs:55-67`; tests bool.rs `cube_minus_a_cube_through_one_face`, `plate_minus_a_through_cylinder_keeps_the_cylinder_name`; refusals quoted: `"oblique section of a curved face"` (`bool.rs:406`), `"section on a cone, sphere or torus face"` (`:409`), `"split of a cone, sphere or torus face"` (`:573`), `"partial cut across a curved face"` (`:854`, `:870`), `"oblique cut on a curved face"` (`:874`), `Contact "coincident faces"` (test `coplanar_union_refuses_by_name`). `doc_core::Stmt` has no boolean verb (`doc_core/src/lib.rs:196-231`) and replay pushes every extrude / revolve as its own solid (`doc_core/src/replay.rs:311-317`), so **no document and no face can cut a hole into a body or join two bodies today** |
| fillet / chamfer | WORKS for: straight edges between two planes (convex or concave), the convex box corner (all three edges, one r), the closed plane / cylinder circle rim (torus quarter, cone frustum) | ABSENT | `brep_core/src/fillet.rs:80`, `:90`; doc `Stmt::Fillet` / `Chamfer` (`doc_core/src/lib.rs:220-222`); face `f` / Shift+f (`vessels/vug-view/src/lib.rs:48`); tests fillet.rs `all_twelve_edges_filleted_is_the_minkowski_box`, `boss_top_rim_filleted_is_a_torus_quarter`, vug-view `editing_the_fillet_row_to_three_refillets_to_the_closed_form`. PARTIAL past that, quoted: `"fillet of a curved edge between planes"` (`fillet.rs:230`), `"fillet end vertex where more than three faces meet"` (`:254`), `"fillet end face oblique to the edge"` (`:302`), `"oblique plane / cylinder edge"` (`:953`), `NotClosedForm` for any non-plane pair (`:224`), `CornerNotBlended` reasons partial / degree / oblique / concave / unequal-radii (`brep_core/src/lib.rs:126`) |
| shell, offset, draft, linear / circular pattern, mirror, sweep along a path, loft, hole feature, rib, thread, datum plane / axis | ABSENT | ABSENT | content search of `brep_core/src/*.rs` and `doc_core/src/lex.rs` for `shell`, `offset`, `draft`, `pattern`, `mirror`, `transformed`, `loft`, `fn sweep`: no operation (two prose hits only, `build.rs:196`, `topo.rs:42`). Raw material exists for holes: ISO 262 / 273 tables in `doc_core/src/standards.rs:1-25` (used today only to read a measured hole as a standard size) |

### 1.3 Geometry each operation accepts

| geometry | represented | mass | tessellate | boolean | fillet | STEP |
|---|---|---|---|---|---|---|
| plane | yes (`brep_core/src/surface.rs:30`) | exact (Green, `mass.rs:83`) | exact (earcut) | yes | yes | read / write |
| cylinder | yes (`:31`) | uv-rectangle only | uv grid | yes, full-span cuts only | as a blend; plane / cylinder rim only | read / write |
| cone | yes (`:32`) | uv-rectangle only | yes | refused (`bool.rs:409`, `:573`) | as a chamfer result only | read / write |
| sphere | yes (`:33`) | uv-rectangle only | yes | refused | as the corner patch only | read / write |
| torus | yes (`:34`) | uv-rectangle only | yes | refused | as the rim blend only | read / write |
| NURBS curve | evaluation only (`brep_core/src/curve.rs:95-181`) | refused `"NURBS edge on a planar face"` (`mass.rs:94`) | refused `"NURBS edge tessellation"` (`tess.rs:45`) | refused (`bool.rs:263`) | refused (`fillet.rs:338`) | read |
| NURBS surface | ABSENT (`Surface` has five variants, `surface.rs:29-35`) | n/a | n/a | n/a | n/a | refused (test `a_b_spline_surface_refuses_by_instance`) |
| trimmed curved face (a curved face bounded by anything but its uv rectangle) | ABSENT: `Face::uv: Option<UvBox>` (`brep_core/src/topo.rs:102-122`) | refused `"trimmed curved face"` (`mass.rs:114`) | refused (`tess.rs:56`, `:198`) | refused (`bool.rs:564`) | n/a | refused (VUG-STEP row) |

Surface / surface intersection in closed form: plane / plane, plane / cylinder (circle, lines, ellipse), plane / sphere,
parallel cylinders (`surface.rs:141-188`); every other pair `NotClosedForm` by name (`surface.rs:187`). Test
`closed_form_intersections`, `degenerate_and_refused_intersections`.

### 1.4 The document, replay and editing after the fact

| item | host vug-view | UnaOS | evidence |
|---|---|---|---|
| the document: text, one statement per line, byte-deterministic write, read refusing by line and column | WORKS | ABSENT | `doc_core/src/lib.rs:1-42`; tests doc.rs `two_sketches_extrude_revolve_machine_two_ops_round_trip_byte_equal`, `every_read_refusal_names_line_and_column` |
| replay through the cores, each failing statement named by line, dependants `Upstream` | WORKS | ABSENT | `doc_core/src/replay.rs:158-364`; test `a_broken_constraint_still_reads_and_replay_names_its_line` |
| parametric rebuild: edit a value in the tree, the body regenerates | WORKS | ABSENT | `vessels/vug-view/src/journal.rs:146` `regenerate`; tests journal.rs `editing_the_width_row_regenerates_the_body`, fillet.rs `editing_the_fillet_row_to_three_refillets_to_the_closed_form` |
| stable references | PARTIAL: every vertex / edge / face carries `Id` and a generator `Name { op, role, a, b }` with a and b the PROFILE loop and segment index (`brep_core/src/topo.rs:6-10`, `:61-68`); a fillet edge resolves by `Brep::edges_named` (`topo.rs:259`), refusing `NoSuchEdge` / `AmbiguousEdge` by its four words (`doc_core/src/replay.rs:383-395`). The Name does not carry the sketch EntityId, so an upstream sketch edit that reorders segments renames edges (owed VUG-BREP-NAMES); Ids across two boolean operands collide (`bool.rs:26`) | ABSENT | test doc.rs `a_fillet_naming_a_missing_edge_refuses_no_such_edge_by_name` |
| feature reorder, suppress | ABSENT (owed VUG-FACE-TREE-DRAG, VUG-FACE-TREE-SUPPRESS) | ABSENT | vug.md VUG-FACE-1 row |
| undo / redo | WORKS (document snapshots, `u` / `U`) | ABSENT | `vessels/vug-view/src/lib.rs:58`; test journal.rs `undo_and_redo_step_the_snapshots_and_the_face_regenerates` |
| semantic diff | WORKS (core; no face caller found) | ABSENT | `doc_core/src/diff.rs`; tests diff.rs |
| parameters, expressions, units other than mm | ABSENT | ABSENT | content search of `doc_core/src/lex.rs` for `param` / `expr`: no hit; the header carries only `lin=` / `ang=` (`doc_core/src/lib.rs:37`) |
| multi-body, assemblies, mates | ABSENT (each feature is its own solid; owed VUG-DOC-ASSEMBLY) | ABSENT | `doc_core/src/replay.rs:311-317` |

### 1.5 Selection and measure

| item | host vug-view | UnaOS | evidence |
|---|---|---|---|
| face pick (BVH) | WORKS | ABSENT | `vessels/vug-view/src/model.rs`; test view.rs `click_picks_and_highlights` |
| edge pick (for fillet) | WORKS | ABSENT | `vessels/vug-view/src/fillet.rs`; test fillet.rs `f_two_enter_fillets_the_top_front_edge_to_the_sr502_volume` |
| orbit about the cursor, pan, zoom, five navigation presets | WORKS | PARTIAL: the crystal demo rotates and zooms its own fixed shape | `vessels/vug-view/src/view.rs`; tests view.rs `orbit_keeps_the_pivot_under_the_cursor`, `zoom_keeps_the_cursor_point_under_the_cursor` |
| mass properties (volume, area, centroid, inertia tensor), exact by the divergence theorem | core WORKS at unit density; NO face shows it | ABSENT | `brep_core/src/mass.rs:183` `properties`; tests primitives.rs `box_closed_form` ... `torus_closed_form`; content search of `vessels/vug-view/src` for `properties(`: no hit |
| distance / angle measure between picked entities, section view | ABSENT | ABSENT | content search of `vessels/vug-view/src` for `measure` returns only the scan deviation map (`deviation.rs`) |

### 1.6 Import and export

| format | core | host face | UnaOS |
|---|---|---|---|
| STL, OBJ, PLY | read / write (mesh_core) | open only (`vessels/vug-view/src/model.rs:104-112`); no export | ABSENT |
| 3MF | read / write (`mesh_core/src/threemf.rs`; tests threemf.rs) | not opened, not written | ABSENT |
| STEP AP214 | read / write of the analytic subset (`step_core`; tests step.rs `hand_written_cube_reads_and_validates`, `cone_sphere_and_torus_round_trip`) | no caller: no face or tool lists step_core in its manifest (content search of `vessels`, `tools`, `handlers` Cargo.toml) | ABSENT |
| the .vug document | read / write / replay | open and save (`s`, Cmd+S, Cmd+Shift+S; `vessels/vug-view/src/lib.rs:268` `save`) | ABSENT |

### 1.7 Where the faces differ, plainly

Everything in 1.1 to 1.6 exists on the host face or in a core with no face; nothing exists on UnaOS. In addition, behaviour
the UnaOS face will need lives inside the host crate rather than a core: the camera and navigation (`vessels/vug-view/src/view.rs`,
507 lines), the software rasteriser (`raster.rs`, 430, on euclase's f32 types, `raster.rs:13`), the sketch tool and its
inference (`sketch.rs`, 1,580), the feature tree, undo and save journal (`journal.rs`, 1,290), the fillet edge tool
(`fillet.rs`, 269) and the pull (`extrude.rs`, 104). By BP-handlers-4 these are a core's.

## 2. The gap to a usable parametric modeller

Ordered by what blocks real parts first. "Carries" says whether the present representation holds it without change.
Sizes are honest estimates in arcs (one arc = one reviewable commit of roughly the size of VUGBREP2 / VUGBREP3); they are
NOT MEASURED.

### 2.0 Before any gap: the one-Vug defect

| gap | blocks | carries | size |
|---|---|---|---|
| G0. The face logic (camera, raster, tools, inference, journal) is in `vessels/vug-view`; `user-vug` links no core | every feature a person can use on UnaOS; every later arc's ALIGN | the cores are already `no_std + alloc` (BP-vug-4); the face logic needs a new core | 3 to 4 arcs (extract, then link) |

The decision (RD-1 in section 4.0): a new core, `unaos/libs/cad/vugface_core`, holding everything a face does that is not a
window, an input source or a file: the camera (f64 view maths, the f32 conversion at the existing `mesh_core` seam, BP-vug-1),
the software rasteriser, the tool state machines (sketch tools, inference, pull, edge pick, fillet value), the journal (doc,
undo, tree rows) and a draw list. `vug-view` keeps quartzite / AppKit / GTK and the file system; `user-vug` keeps the
SYS_WIN / SYS_INPUT / file syscalls. The precedent is `timeline_core`, whose view lives in the core (BP-handlers-4 names
"timeline_core view's GUIDE token", `docs/dev/blueprint/handlers.md:104`). Until this lands, an arc may land core and document
work with host `cargo test` as its witness, and adds NO new behaviour to `vug-view` outside the face core.

### 2.1 The modelling gaps

| # | gap | why it blocks real parts | mathematics (theory) | carries without change? | size |
|---|---|---|---|---|---|
| G1 | booleans in the document and the face: extrude / revolve as new / join / cut / intersect into a target body; body / body booleans | every hole, pocket, slot, boss on a body; the face pulls only new solids | the existing road (`bool.rs:4-21`) | yes for plane / cylinder; doc_core needs a body model (RD-4) | 1 arc core + doc, 1 face |
| G2 | trimmed curved faces | a radial hole in a tube, an oblique cut through a cylinder, a slot ending in a cylinder wall, every cone / sphere / torus boolean, STEP trimmed import, every fillet whose blend is cut by a neighbour | each co-edge on a curved face carries a pcurve, the boundary in the surface's (u, v); mass by Green in uv: for f the integrand pulled back, ∬_D f(u, v) |S_u x S_v| du dv = ∮_∂D F(u, v) dv with F = ∫ f du (the planar road `mass.rs:8-12` lifted to uv); tessellation by triangulating the uv loops (the existing `earcut` plus interior grid nodes) and refining to the chord rule; classification by uv winding | **NO: representation change** (`Face::uv: Option<UvBox>` becomes loops with pcurves; `UvBox` kept as the bounding box) | 4 arcs (pcurves + validate; mass; tess; booleans across curved faces) |
| G3 | general surface / surface intersection | cones, spheres, tori in booleans; countersinks; drafted walls; skew cylinders (cross holes) | closed form where it exists (theory): plane / cone is a conic, plane / torus with the plane normal on the axis two circles, coaxial pairs circles; otherwise marching (Newton on F(x) = (S1(u1,v1) - S2(u2,v2)), step along t = n1 x n2) with the curve stored as a fitted curve with its deviation bound, seeded by subdivision of both surfaces' bounding boxes | the closed-form cases yes (new `Intersection` arms); marched curves need a tolerant edge (RD-3) | 1 arc closed-form additions; 2 arcs marching |
| G4 | persistent naming through rebuild | an edit upstream silently renames edges; the tree breaks (VUG.md §3 principle 3) | names from the generator plus the SOURCE: the sketch EntityId for swept entities, the operand index and source Name for boolean results, the edge / vertex Name for blends; resolution by Name then by geometric tie-break refused when ambiguous | NO, small: `Name` gains a source field; the document's `[op role a b]` words gain one (RD-2) | 1 arc |
| G5 | datum planes / axes and sketch-on-face by Name | sketching on a body face that moves when the body changes | a datum is a Frame defined by a rule (offset from a face Name, through an edge, three points), re-evaluated at replay | doc_core: new statements; no brep change | 1 arc |
| G6 | units, parameters, expressions | "width = 2 x height", a design table, an inch part | a parameter statement and expression values evaluated at replay in dependency order, refusing a cycle by name; display units a Principia preference, the document always mm (BP-vug-2) | doc_core format: new statement and value form (RD-5) | 1 arc core, 1 face |
| G7 | hole feature with standards | every fastener hole | the counterbore / countersink profile revolved and cut (ISO 273 clearance, ISO 262 tap drill from `doc_core/src/standards.rs`); a countersink cone needs plane / cone (G3) and cone classification (G2) | yes for a plain or counterbored hole once G1 lands; countersink after G2, G3 | 1 arc |
| G8 | pattern and mirror | bolt circles, ribs, symmetric parts | a `Brep` transformed by a rigid `geom_core::Transform` (a mirror reverses every loop and `Face::reversed` so `validate`'s outward rule holds), names extended by the instance index, then a union | new function; Name instance index (with G4) | 1 arc |
| G9 | shell and offset | enclosures | offset of the analytic set is analytic (theory): plane by d, cylinder r + d, sphere r + d, torus minor + d, cone frustum shifted along its normal; at a concave edge the offset faces intersect (G3), at a convex edge the gap closes with a cylinder / torus / sphere blend of radius d | prismatic bodies (plane / cylinder) after G1; general after G2, G3 | 2 arcs |
| G10 | draft | moulded and cast parts | a planar face rotated about its neutral line stays a plane; a cylinder becomes a cone | after G3 (plane / cone) | 1 arc |
| G11 | fillets beyond plane / plane and the box corner | real parts round edges between a plane and a cylinder side, chains of tangent edges, variable radii | rolling-ball blend: the spine is the intersection of the two offset surfaces (G3), the blend a pipe surface around it (a NURBS surface unless both are planes / coaxial) | after G2, G3, and G12 for the general blend | 3 arcs |
| G12 | NURBS curves in every road, NURBS surfaces | sweep, loft, freeform, general blends, STEP from other systems | de Boor / Cox evaluation (built for curves, `curve.rs:137`), surface derivatives, point inversion by Newton, knot insertion, subdivision for intersection | **NO: representation change** (`Surface` gains a NURBS variant; mass, tess, classify gain a numerical road with a stated error) | 4 to 6 arcs |
| G13 | sweep along a path, loft | handles, ducts, transitions | swept / skinned NURBS surfaces | after G12 | 2 arcs |
| G14 | robust tolerant modelling | imported geometry and marched curves never meet exactly | per-edge and per-vertex tolerance (the Parasolid model, theory): a vertex is a ball of radius tol_v, an edge a tube of tol_e, validation by containment | **NO: representation change, small** (an optional tolerance on `Vertex` / `Edge`, default the document's Tol) (RD-3) | 1 arc plus use in G3 |
| G15 | feature edit, reorder, suppress in the face | a usable tree | replay already regenerates in order; reorder is a move of statement lines with the reference rule (an id declared on an earlier line) re-checked | yes | 1 arc (face core) |
| G16 | multi-body, assemblies, mates | anything with two parts | a part document per part; an assembly document of instances with a rigid placement each; mates as constraints on placements solved by the same LM shape as sketch_core in 6 DOF per instance | doc_core: new statements (VUG-DOC-ASSEMBLY); brep unchanged | 3 arcs |
| G17 | measure, section view, mass readout | checking a design | geom_core closest points (exists); a section is the mesh clipped by a plane in the face core (display), or the body intersected with a half-space (G1) | yes | 1 arc (face core) |
| G18 | STEP, 3MF and mesh export / import in the face | moving parts in and out | the cores exist (1.6) | yes | 1 arc (face core) |

What the present kernel carries without change: the five analytic surfaces, lines, circles, ellipses, exact mass for
untrimmed faces, the plane / cylinder boolean road, plane-bounded fillets, generator names, the text document and its
replay. What needs a representation change, said early because a wrong representation is the expensive mistake: trimmed
faces with pcurves (G2), NURBS surfaces (G12), tolerant entities (G14), source-carrying names (G4), and in the document a
body model (G1) and parameters (G6). The order of those decisions is section 4.0.

## 3. Materials analysis: a new shared core

### 3.0 The crates (the repo's convention: `unaos/libs/cad/<name>_core`, `no_std + alloc`, `forbid(unsafe_code)`, geom_core by path, one `Tol`)

| crate | owns | why separate |
|---|---|---|
| `unaos/libs/cad/material_core` | the materials library as data, units, the constitutive matrix | make_core (density for mass, later feeds) and the slicer read it too; it has no solver |
| `unaos/libs/cad/volmesh_core` | the volume mesher: tetrahedra from a body, boundary faces tagged with brep `Name`s, quality measures | thermal and modal studies use the same mesh; it can be built and tested in parallel with the solver |
| `unaos/libs/cad/fea_core` | elements, assembly, loads, supports, the static solve, results, the error estimate, refusals; later modal, buckling, thermal, fatigue | the analysis itself |
| `geom_core::linalg` (extended, no new crate) | the sparse symmetric matrix, ordering, the envelope Cholesky (exists: `cholesky_profile`, `geom_core/src/linalg.rs:122`), conjugate gradient | the dense and envelope kernels the CAD cores share already live here (VUG-GEOM-LINALG SR520, SR540); owed VUG-GEOM-LINALG-SPARSE names exactly this |

Callers of all four: `vessels/vug-view` through `vugface_core`, and `user-vug` through `vugface_core`. `doc_core` replays a
study (3.5). Nothing analysis-specific lives in a face.

### 3.1 The materials library (material_core)

Units are the consistent mm-N-s-tonne system (theory: 1 N = 1 t mm / s^2, so stress in MPa = N/mm^2, density in t/mm^3,
gravity 9810 mm/s^2; steel 7.85e-9 t/mm^3). Every entry stores, per field, the value, its unit, and a source (publication,
datasheet name and revision, or test report) and a basis word: `typical`, `minimum` (a design allowable), or `measured`
(coupon tests). An entry without a source for a field refuses by name when that field is read (`MaterialField { name, field }`).

| field | unit | isotropic | transversely isotropic (printed, build axis z) |
|---|---|---|---|
| density | t/mm^3 | rho | rho (solid, 100 % infill) |
| Young's modulus | MPa | E | E_xy, E_z |
| Poisson ratio | 1 | nu | nu_xy, nu_xz |
| shear modulus | MPa | E / (2 (1 + nu)), derived | G_xz, stored |
| yield strength | MPa | S_y (ductile; absent for brittle) | none: printed polymers are rated by strength |
| ultimate strength | MPa | S_u | S_u,xy, S_u,z (interlayer) |
| thermal expansion | 1/K | alpha | alpha_xy, alpha_z |
| print basis | words | n/a | layer height, nozzle, perimeters, infill, orientation of the coupons |

Checks the core runs on every entry (theory): -1 < nu < 0.5 for isotropic; for orthotropic the compliance matrix S is
positive definite (all leading minors positive, through `geom_core::linalg::jacobi_sym`, `linalg.rs:28`, eigenvalues > 0);
S_u >= S_y; the reciprocal relation nu_ij / E_i = nu_ji / E_j holds.

The honest treatment of printed parts: a fused-filament part is not the filament. It is weaker and softer across layers
than along them, and infill below 100 % lowers stiffness and strength by an amount that depends on pattern (theory:
Gibson-Ashby, E*/E about (rho*/rho)^2 for bending-dominated cells and about rho*/rho for stretch-dominated ones, so the
scaling itself is uncertain by pattern). The library therefore holds printed entries only as coupon data with their print
basis. Until a coupon entry exists, a printed material is the filament's datasheet value with basis `typical` and the
direction-dependent strength UNKNOWN, and a study on it says so: the factor of safety is computed against the weakest
stored strength (interlayer when present), the result line carries `printed: across-layer strength assumed = <value>` or
`printed: no interlayer data, factor of safety is an upper bound`, and an infill below 100 % (read from the document's slice
Op, `make_core/src/slice.rs:44-45`) is refused by name for strength (`InfillBelowSolid { density }`) until a cellular model
with its own benchmark lands. Stiffness in the solve takes the full 6x6 D in the material frame, rotated into the part frame
by the build orientation, so orthotropy costs nothing extra in the element.

Starting entries (theory: typical handbook / datasheet values, listed for scale; the arc that adds each entry cites its
source per field and these numbers are replaced by the cited ones): aluminium 6061-T6 (E 68.9 GPa, nu 0.33, S_y 276 MPa,
S_u 310 MPa, rho 2.70e-9 t/mm^3, alpha 23.6e-6 /K); steel 1018 cold drawn (E 205 GPa, nu 0.29, S_y 370 MPa, S_u 440 MPa,
rho 7.87e-9, alpha 11.5e-6); stainless 304 annealed; brass C360; acetal (POM); PLA, PETG, ABS, ASA, nylon as filament
entries (E about 2 to 3.5 GPa) with their print basis empty. Which materials go in first is a question for Peter (Q6).

### 3.2 The first analysis: linear static stress on one solid body

Inputs: one validated body (brep_core `validate`), one material (or one per body later), supports, loads, a mesh size
(or a target accuracy), the element order.

Supports (each on faces named by brep `Name`, resolved like fillet edges, refused `NoSuchFace` / `AmbiguousFace` by name):
`fixed` (u = 0), `roller` (the face normal component zero: symmetry planes and sliding contact), `pin` (on a cylinder face:
radial and axial zero, rotation free). Loads: `force` (a total vector spread over the faces by area, consistent nodal
loads), `pressure` (MPa, normal to the face, positive inward), `gravity` (an acceleration vector, body force rho g).

The element (theory). A 4-node tetrahedron (T4) has linear displacement and constant strain. In bending, the strain varies
linearly through the thickness and a T4 represents it only by many elements across the section; its stiffness error is
O(h) in the energy norm and its bending response locks in shear, so a cantilever meshed two or three elements through the
thickness comes out tens of percent too stiff. That error is silent: the picture looks smooth and the numbers are wrong.
A 10-node tetrahedron (T10) has quadratic displacement and linear strain, represents pure bending in each element exactly,
converges O(h^2) in the energy norm, and accepts curved (isoparametric) edges so a hole is a circle to O(h^3), not a polygon.
**T10 is the default; T4 is kept only for the patch test and as the documented counter-example (a test prints its error on
the cantilever).** Integration: the T10 stiffness with the 4-point degree-2 Gauss rule, exact for straight-sided elements
(B is linear, B^T D B quadratic); curved elements use the 11-point rule. A negative Jacobian at any Gauss point refuses
`ElementInverted { element }`.

Assembly: the global stiffness K is symmetric; stored as the upper triangle in compressed sparse rows, one 3x3 block per
node pair (3 DOF per node). Supports are applied by eliminating the constrained DOF (a roller rotates the nodal frame so
the normal DOF is eliminated exactly).

The solver, no_std + alloc (theory and sizing):

| road | memory | time | what it is for |
|---|---|---|---|
| envelope (skyline) Cholesky after reverse Cuthill-McKee ordering, `geom_core::linalg::cholesky_profile` (exists) | for a 3D mesh of N DOF the profile after RCM grows about N^(5/3) (theory) | about N^(7/3) | the benchmarks and small parts: exact to rounding, deterministic, and a non-positive pivot names a singular K (a rigid-body mode that the support check missed) |
| preconditioned conjugate gradient, block-Jacobi (3x3 nodal blocks) first, incomplete Cholesky IC(0) second | O(nnz): a T10 mesh carries about 80 to 100 non-zeros per row of K (theory), so 1e5 DOF is about 1e7 entries, about 100 MB with indices | iterations grow with the square root of the condition number, which grows as 1/h^2 | parts past the envelope's reach |

Both roads are built and one is cross-checked against the other in tests. The face passes a memory budget and the core
refuses `TooLarge { dofs, bytes, budget }` before allocating. The ring-3 heap available to `user-vug` is NOT MEASURED; the
bench arc that links the cores measures it and sets the budget. PCG stops at a stated relative residual (1e-10 for
benchmarks) and refuses `NotConverged { iterations, residual }`, never returning a partial field.

Results: nodal displacement; the stress tensor at Gauss points and recovered at nodes by superconvergent patch recovery
(Zienkiewicz-Zhu, theory); von Mises sigma_vm = sqrt(((s1 - s2)^2 + (s2 - s3)^2 + (s3 - s1)^2) / 2); principal stresses as
the eigenvalues of the 3x3 tensor (`geom_core::linalg::jacobi_sym`, exists); factor of safety S_y / sigma_vm for a ductile
material and S_u / max(s1) for a brittle one (printed parts, 3.1), the minimum and where it is; reactions R = K_full u - f
on the supported DOF. **The reactions must balance the loads: sum(R) + sum(F) = 0 and the moments likewise, to 1e-9
relative; a study that fails this refuses `Unbalanced { force, moment }`** (a check that catches a wrong load assembly that
no picture would show).

### 3.3 Verification is the deliverable

Every analysis arc ships closed-form benchmarks as tests, with the tolerance it meets stated in the test and the ledger
row, and a convergence table printed (h, h/2, h/4 and the observed rate). The numbers below are the targets (theory); the
arc measures and states what it meets.

| benchmark | set-up | reference (theory) | target |
|---|---|---|---|
| patch test | a cube of distorted T4 and T10 elements, linear displacement imposed on the boundary | the exact constant strain | strain exact to 1e-10 relative |
| single-element rigid modes | one T10's 30x30 stiffness | exactly 6 zero eigenvalues | 6 eigenvalues below 1e-10 x max |
| cantilever | L 100, b = h 10 mm, E 200 GPa, nu 0.3, tip load P 100 N, root face fixed | Euler-Bernoulli tip deflection PL^3 / (3EI) = 0.2000 mm (I = bh^3/12 = 833.3 mm^4); Timoshenko adds PL / (k G A) with k = 5/6, G = E / (2(1 + nu)): total 0.2016 mm; bending stress at mid-span P (L/2)(h/2) / I = 30 MPa | T10 tip deflection within 1 % of Timoshenko at the finest mesh, monotone convergence; mid-span bending stress within 2 %. The root stress (60 MPa by beam theory) is NOT a benchmark: a fully fixed face with nu > 0 has a stress singularity at its edges, and the test asserts that refining the mesh raises the root peak, as it must |
| T4 counter-example | the same cantilever, T4, the same nodes | as above | the test prints the T4 error (expected tens of percent at two elements through the thickness) and asserts it is worse than T10 |
| plate with a hole | width W 200, hole d 20 (d / W = 0.1), thickness 2, uniaxial tension, quarter model on two roller planes | Kirsch Kt = 3 for the infinite plate; finite width (Heywood, theory) Kt_net = 2 + (1 - d/W)^3 = 2.729, gross 3.03 | Kt within 3 % of 3.03 with the hole resolved by at least 16 elements per quarter circle |
| thick-walled cylinder | r_i 10, r_o 20, internal pressure p 100 MPa, open ends, quarter annulus extruded, rollers on the cut planes and one end | Lame: sigma_theta(r) = p r_i^2 / (r_o^2 - r_i^2) (1 + r_o^2 / r^2), 166.7 MPa at r_i; sigma_r(r_i) = -p; u(r) = p r_i^2 / (E (r_o^2 - r_i^2)) ((1 - nu) r + (1 + nu) r_o^2 / r) | hoop stress and radial displacement within 1 % at r_i and r_o |
| bar under its own weight | length L, top fixed, gravity along the bar | sigma(x) = rho g (L - x); elongation rho g L^2 / (2E); total reaction rho g V | stress within 1 %; reaction equal to rho g V to 1e-9 relative |
| uniaxial bar | end load | exact for both elements | displacement exact to 1e-10 |

Refusals by name, never a coloured guess: `InvalidBody` (validate's own refusal, e.g. `CoEdgeCount`, i.e. non-manifold),
`Unconstrained { free }` (the six rigid-body modes, three translations and three rotations about the centroid, projected
onto the supported DOF: a rank below 6 names the free ones, checked before any solve), `NoLoad`, `NoSuchFace` /
`AmbiguousFace`, `MaterialField`, `MeshTooCoarse { feature, size, element }` (a hole, fillet or wall thinner than two T10
elements across, found from the brep: circle radii, face widths), `NotConverged`, `ElementInverted`, `TooLarge`,
`Unbalanced`, `InfillBelowSolid`, and `OutsideLinear { strain, displacement }` (peak strain past the yield strain, or a
displacement past 1 % of the body's size: the linear assumption no longer holds, so the number is not a prediction).

How a result tells a person its own uncertainty: every study is solved on the mesh asked for AND on one twice as coarse;
the reported quantities (peak von Mises, peak displacement, minimum factor of safety) carry a Richardson estimate
e = |q_h - q_2h| / (2^p - 1) with p the observed rate (theory, p near 2 for T10 displacement), shown as `+/- x %`; the
Zienkiewicz-Zhu estimator (recovered minus raw stress, in the energy norm, per element) marks where the mesh is too coarse
and drives the next refinement. A study whose estimate exceeds a threshold (10 % on the factor of safety) says
`unconverged` beside the number instead of a bare value.

### 3.4 The mesher (volmesh_core), true before broad

First: a swept mesher for the bodies the document builds today. An extrude is its profile times a length and a revolve its
profile times an angle, so a quality 2D triangulation of the profile (Ruppert / Chew Delaunay refinement, theory: minimum
angle about 20.7 degrees) swept into prisms and split into three tetrahedra each (a consistent diagonal rule) gives a mesh
whose boundary is the body's boundary exactly on planes and to O(h^3) on curved faces with T10 mid-nodes placed on the true
circle. Every boundary triangle carries the brep face `Name` it lies on (the profile segment index plus the cap / side role,
the same generator names `build.rs:167-169` mints), which is how a load or support finds its faces. All three benchmark
geometries (cantilever box, plate with hole, quarter annulus) are single extrudes. A body after a boolean or a fillet
refuses `NotSwept { feature }` by name until the general mesher lands.

Second: the general mesher for any validated body. The recommendation is isosurface stuffing (Labelle and Shewchuk 2007,
theory: dihedral angles bounded between about 10.7 and 164.8 degrees) on the body's signed distance (brep_core
`point_in_solid` for the sign, `Surface::distance` for the magnitude, both exist: `classify.rs:518`, `surface.rs:109`),
which always terminates with guaranteed quality, followed by snapping to sharp edges named by the brep; its boundary error is
a stated fraction of the cell size and enters the uncertainty line. The alternative, constrained Delaunay
tetrahedralization (TetGen's approach), conforms exactly to the boundary but needs Steiner points and has failure modes the
research names (VUG.md §4.3: OpenCascade's mesher fails on 1.6 % of ABC models); it is the later road for exact conformity.

### 3.5 What comes after, in order

1. Mass, centre of mass and inertia with a material: `brep_core::properties` (exists, unit density) times rho, in the
   document and both faces. Cheapest user-visible step; it needs only material_core.
2. Modal analysis: K phi = omega^2 M phi with the consistent T10 mass matrix (degree-4 rule), the lowest modes by subspace
   iteration or Lanczos with shift-invert on the same envelope factor. Benchmark: cantilever first frequency
   omega_1 = 1.875^2 sqrt(EI / (rho A L^4)) (theory), within 1 %; a free body shows six zero modes.
3. Linear buckling: (K + lambda K_G) phi = 0 with the geometric stiffness from the static stress. Benchmark: Euler column
   P = pi^2 E I / (4 L^2) for a cantilever (theory), within 2 %.
4. Steady thermal conduction on the same mesh (scalar T10), then thermal stress (alpha delta T as an initial strain).
   Benchmarks: slab and thick cylinder conduction (theory: linear and logarithmic profiles), free thermal expansion gives
   zero stress, a clamped bar gives -E alpha delta T.
5. Simple fatigue: stress-life with an S-N curve per material entry (sourced), Marin factors, Goodman mean-stress
   correction (theory), from the static result scaled by the load amplitude. Refuses by name where the entry has no S-N data.
6. Tolerance and interference checks between bodies: intersection volume by booleans (G1, G2) and the minimum distance
   between faces; needs multi-body (G16).
7. Printed-part orientation strength: the stress tensor rotated into each candidate build frame and the transversely
   isotropic criterion (Tsai-Hill, theory) evaluated per orientation, so the face can say which orientation is strongest;
   needs coupon data (3.1) to say anything true.

### 3.6 How a study lives in the design document

New doc_core statements (verbs chosen not to collide: `fixture` is already make_core's workholding, `doc_core/src/lib.rs:213`):

```
material m1 lib=al6061-t6                      # or inline fields, each with its source
assign a1 on=<feature> material=m1 [build=[x y z]]
support s1 on=<feature> faces=[[extrude cap_start 0 0]] kind=fixed
load l1 on=<feature> faces=[[extrude cap_end 0 0]] force=[0 0 -100]
load l2 on=<feature> gravity=[0 0 -9810]
study t1 on=<feature> kind=static order=2 size=2 [accuracy=0.05]
expect e1 study=t1 fos>=2                      # the design carries its own test
```

Faces are named by the same `[op role a b]` words fillet edges use (`doc_core/src/lib.rs:449-453`), resolved on the replayed
solid. Replay runs a study after its solid regenerates, like an Op after its feature (`doc_core/src/replay.rs:320-354`);
results are derived, never written into the document (BP-vug-6: intent only). An `expect` that does not hold is a replay
`Failure` by its line, so a design that no longer meets its own requirement after an edit says so in the tree the same way a
broken constraint does. A study re-runs when its body changes (the semantic diff names whether it did). Diff names study,
load and support changes.

What each face shows (identical on both, drawn by `vugface_core`): the von Mises field on the tessellated body in a
palette_core band (the deviation map's band machinery is the existing pattern, `vessels/vug-view/src/deviation.rs`, to be
moved into the face core with G0), the worst point marked with its value, the minimum factor of safety and where, the
uncertainty `+/- x %`, the reaction balance, and one line naming the benchmark family the build's element passed
(`fea: patch exact, cantilever 0.4 % (Timoshenko)`) taken from the test constants the core carries. A refusal is shown by
name at the face or feature it names, never as a colour.

## 4. The ordered arc list

### 4.0 Decisions to make before arcs start (the seat's, LAWS §8; my recommendation and the alternative)

| id | decision | recommendation | alternative | blocks |
|---|---|---|---|---|
| RD-1 | where face logic lives | `unaos/libs/cad/vugface_core` (no_std + alloc): camera, raster, tool state machines, inference, journal, draw list; faces keep window, input, files | keep `vug-view` and write a second face in `user-vug` (a port: ALIGN FAIL by HEAD rule 18) | every face arc |
| RD-2 | persistent names | `Name` gains a source (the sketch EntityId's text id via the document, the operand index for boolean results, the instance index for patterns); the document's edge words gain the source word | a topological naming history graph (OpenCascade TNaming shape): more general, much larger, and the research's own advice is names from intent (VUG.md §3.3) | G4, G8, G1 names across operands |
| RD-3 | tolerant entities | an optional per-vertex and per-edge tolerance, default the document's `Tol` | exact only, refusing every marched curve (keeps today's purity, blocks G3, G11, STEP from other systems) | G3 marching, G14 |
| RD-4 | the body model in the document | extrude / revolve gain `as=new|join|cut|common` and `into=<body>`; a `boolean` statement for body / body; a feature's solid replaces its target body's (the face's existing "an edit stands in its on solid's place" rule, `vessels/vug-view/src/journal.rs:152`, moved into replay) | a separate boolean statement after every feature only (longer documents, same power) | G1, studies on the final body |
| RD-5 | parameters and expressions | `param <id> value=<expr>` and any numeric value may be `(<expr>)` over earlier params; an older build refuses the verb by name (the SR652 precedent keeps version 1) | a version 2 format | G6 |
| RD-6 | trimmed faces | pcurves on co-edges, uv loops bounding curved faces, `UvBox` kept as the bound | keep uv-rectangles and refuse (cheap now, a dead end: G2, G3, G7, G9 to G13 all stop on it) | G2 and everything after |

RD-1 and RD-4 are needed before the first face and document arcs; RD-2, RD-6 before the brep arcs that build on them. The
analysis arcs A1 to A6 need none of them.

### 4.1 Lanes that can run in parallel (no two touch the same files)

| lane | files it owns | arcs |
|---|---|---|
| A (analysis cores) | `unaos/libs/cad/material_core/**`, `volmesh_core/**`, `fea_core/**`, `geom_core/src/linalg.rs` + its test | A1 to A6 |
| M (modelling cores) | `unaos/libs/cad/brep_core/**`, `geom_core/src/intersect.rs` | M1 to M6 |
| D (document) | `unaos/libs/cad/doc_core/**` | D1 to D4 (one at a time: they share lex / write / replay) |
| F (faces) | `unaos/libs/cad/vugface_core/**` (new), `vessels/vug-view/**`, `unaos/crates/user-vug/**` | F1 to F5 (one at a time) |

Shared by every lane that adds a crate: the root `Cargo.toml` member line and `Cargo.lock` (union at the fold, the seat's
existing practice), `docs/dev/blueprint/vug.md` §5 rows (edited in place by row, 52 lines today against the 120-line cap; a clause is added to the row that names its subject), `docs/dev/LEDGER.md` (one row each), `unaos/libs/cad/README.md` (one row each).

### 4.2 The arcs, first the pure cores with closed-form tests (host cargo only, startable today)

Every arc: blueprint sheet `vug.md`, keeps BP-vug-1 (f64), BP-vug-2 (one Tol), BP-vug-4 (pure core), BP-shape-2,
BP-handlers-4; new crates are root-workspace members with their own suite as the witness. "Callers" names the two faces;
until F2 lands the UnaOS caller is the face core's link in `user-vug` (F2), and an arc that precedes it states its core API
is what F2 links.

| # | arc | core(s) | callers (host / UnaOS), what each face shows | tests that prove it (reference and source) | NOT in it | bench seat |
|---|---|---|---|---|---|---|
| A1 | MATERIALS | new `material_core` | vug-view / user-vug via `vugface_core` (F3): the material picker and its source line; nothing until F3 | every entry: nu bounds, compliance positive definite, reciprocity, G derived = E / (2(1 + nu)); unit round trips (MPa, t/mm^3); an entry missing a field's source refuses `MaterialField` by name | no solver; entries beyond the starting set; coupon data | none (host only) |
| A2 | LINALG-SPARSE (owed VUG-GEOM-LINALG-SPARSE) | `geom_core::linalg` extended: CSR symmetric, RCM ordering, assembly from triplets, PCG with block-Jacobi and IC(0), the envelope road on the existing `cholesky_profile` | none direct (fea_core's) | 2D and 3D Poisson matrices with a manufactured solution (exact to the residual tolerance); PCG and envelope Cholesky agree to 1e-10; an indefinite matrix refuses by name; RCM profile smaller than natural order on a 3D grid (printed); the existing linalg tests unchanged | no supernodal Cholesky; no multigrid | none |
| A3 | FEA-ELEMENT | new `fea_core`: T4 and T10 shape functions, B, D (isotropic and orthotropic from material_core), element stiffness, Gauss rules, assembly into A2's CSR | none until A5 | patch test exact (1e-10) for T4 and T10 on a distorted cube; single T10: six zero eigenvalues of Ke; uniaxial bar exact; Ke symmetric; inverted element refuses `ElementInverted` | no mesher, no solve of a part | none |
| A4 | VOLMESH-SWEEP | new `volmesh_core`: Ruppert 2D refinement of a sketch_core `Profile`, swept prisms to tetrahedra for extrude and revolve, T10 mid-nodes on true curves, boundary triangles tagged with brep face `Name`s | none until A5 | mesh volume equals `brep_core::properties` volume to 1e-12 on straight profiles and to the T10 geometric bound on curved ones (printed per h); minimum 2D angle >= 20 degrees; every boundary triangle's Name resolves on the replayed brep; a filleted body refuses `NotSwept` | no general mesher | none |
| A5 | FEA-STATIC | `fea_core`: supports (fixed, roller, pin), loads (force, pressure, gravity), the rigid-mode check, the solve on both roads, stress recovery, von Mises, principal, factor of safety, reactions and their balance | none until F4 | the section 3.3 table: cantilever (Euler-Bernoulli and Timoshenko), plate with a hole (Kirsch, Heywood), Lame cylinder, bar under gravity, T4 counter-example; reactions balance to 1e-9; `Unconstrained` names the free modes of a body held on one face by a roller; convergence table printed | no estimate yet (A6); no thermal, modal | none |
| A6 | FEA-ESTIMATE | `fea_core`: ZZ recovery and estimator, the coarse-mesh Richardson estimate, `MeshTooCoarse`, `OutsideLinear`, `TooLarge` | none until F4 | the estimate brackets the true error on the cantilever and Lame cases (the reference known); a hole thinner than two elements refuses `MeshTooCoarse` naming the face; a load that yields refuses `OutsideLinear` | general mesher | none |
| M1 | GEOM-QUADRIC + SSI-CLOSED (owed VUG-GEOM-QUADRIC, part of VUG-BREP-SSI) | `geom_core` quadric forms (line / cylinder, line / cone, circle / plane moved from brep_core's private copies, `classify.rs:370`), `brep_core::surface::intersect` gains plane / cone (conic), coaxial cylinder / cone / sphere / torus pairs (circles), plane / torus with the normal on the axis | none direct | every returned curve lies on both surfaces to 1e-12 at 64 sample points; the brep suite unchanged; the old refusals for the pairs still not closed-form unchanged | no marching; no use in booleans (needs M3) | none |
| M2 | BREP-NAMES (RD-2) | `brep_core::Name` gains its source; extrude / revolve stamp the sketch entity; booleans the operand index | (D2 writes it) | a sketch edit that reorders segments keeps a fillet resolving (test through doc_core replay); boolean result names unique across operands; every existing test unchanged | no face | none |
| M3 | BREP-TRIM (RD-6), a series of four: M3a pcurves + validate; M3b mass over trimmed faces; M3c tessellation of trimmed faces; M3d booleans across curved faces | `brep_core` topo, validate, mass, tess, classify, bool | (faces show it through existing roads) | M3a: a pcurve agrees with its 3D curve to Tol at sample points, validate refuses a mismatch by name; M3b: a cylinder cut by an oblique plane has volume pi r^2 times the mean height (theory), a sphere cap V = pi h^2 (3r - h) / 3, to 1e-9; M3c: chord witness holds, watertight (manifold check); M3d: a radial hole through a tube, a slot ending in a cylinder wall, volume identities V(A) = V(A - B) + V(A n B) to 1e-9 | no NURBS | none |
| M4 | BREP-TRANSFORM + PATTERN / MIRROR | `brep_core`: `Brep::transformed`, mirror with loop reversal, instance names | (D3 writes it) | volume invariant, validate passes, a mirrored body's inertia tensor the reflected one; a circular pattern of six holes cut from a plate has the closed-form volume | no face | none |
| M5 | SHELL-PRISMATIC | `brep_core` offset of plane / cylinder faces, shell with removed faces, convex blends | (D3) | a shelled box's volume = outer - inner (closed form); a shelled cylinder cup; wall thinner than the fillet radius refuses by name | cones, spheres, tori (after M3, M1) | none |
| M6 | BREP-TOLERANT (RD-3) | `brep_core` vertex / edge tolerance; validate by containment | none | an imported cube with 1e-4 gaps validates with tolerance and refuses without; the existing suite unchanged | marching (G3 next) | none |

Then the document and face arcs (each one at a time in its lane; the D lane can start the day RD-4 is decided; F lane needs RD-1):

| # | arc | core(s) | callers, what each face shows | tests | NOT in it | bench seat |
|---|---|---|---|---|---|---|
| D1 | DOC-BOOL (RD-4) | `doc_core`: `as=` / `into=` on extrude and revolve, `boolean` statement, the target-body rule in replay | both faces through F1 / F2: a pull below the face cuts; the tree shows join / cut | a plate with a through hole replays to the closed-form volume; a cut naming no body refuses by line; diff names `as` changes; every existing doc test unchanged | the face tool (F3) | none |
| D2 | DOC-NAMES + DATUM | `doc_core`: the source word in names (M2), `datum` statements, sketch-on-face by Name | faces: a sketch on a face follows the face | a sketch on a top face moves when the extrude length changes (replay); a datum offset from a face replays | no assemblies | none |
| D3 | DOC-PARAM (RD-5) + PATTERN / MIRROR / SHELL statements | `doc_core` | faces: a parameter row in the tree | expressions evaluate in order; a cycle refuses by name; an older build refuses `param` by `UnknownVerb` | display units (Principia) | none |
| D4 | DOC-STUDY | `doc_core`: `material`, `assign`, `support`, `load`, `study`, `expect`; replay runs fea_core | faces through F4 | the cantilever as a document replays to the A5 numbers; an `expect fos>=2` that fails is a `Failure` by line; diff names a load change | the face (F4) | none |
| F1 | FACE-CORE-EXTRACT (RD-1), a short series | new `vugface_core`; `vessels/vug-view` becomes window, input, files | host: unchanged behaviour | every existing `cargo test -p vug-view` test unchanged (the headless cube PNG, `cube_front_view_pixels_and_png`, byte-identical; the sketch, fillet and journal tests); the face core's own suite on the moved state machines | no new feature | none (host); the macOS AppKit lines are the bench's mac leg |
| F2 | FACE-ELF (owed VUG-FACE-ELF) | `user-vug` gains alloc and a global allocator (the user-aether shape), links `vugface_core`, doc_core, brep_core, mesh_core, sketch_core, geom_core; opens a .vug and shows the replayed body; the crystal stays as the empty-state | UnaOS: the same body, the same orbit, the same pick | host: the face core suite; bench: `user-vug` builds for x86 and aarch64, the ring-3 heap measured, a witness line printed by the ELF with the replayed volume of a fixture document equal to the host's | sketching on UnaOS (F3) | YES: ring-3 build both arches, QEMU (q35 by the x86 seat, raspi4b by the pi seat, R39), metal view by Peter |
| F3 | FACE-MODEL | `vugface_core`: revolve tool, cut / join pull, measure (distance, angle, mass with material), section view, material picker, STEP / 3MF open and STL / 3MF / STEP export | both faces | face-core tests by events (the vug-view test style); host file roads through the existing cores | assemblies | YES for the UnaOS leg (one QEMU run of the ELF with its witness) |
| F4 | FACE-STUDY | `vugface_core`: supports and loads picked on faces, the study run off the UI thread, the field, worst point, FoS, uncertainty, benchmark line | both faces | the cantilever study by events reaches the A5 numbers in the face core; a refusal is drawn at its face | modal, thermal | YES for the UnaOS leg |
| F5 | FACE-TREE-EDIT (G15) | `vugface_core`: reorder, suppress | both | reorder re-checks the reference rule; a refused move names the line | none | UnaOS leg |

After these, in order: A7 mass with material in document and faces (3.5 item 1, small; can run as soon as A1 and F1 land),
M7 SSI marching (G3, after M6), A8 VOLMESH-GENERAL (isosurface stuffing, 3.4), A9 modal, A10 buckling, M8 draft, M9 holes
with standards (after D1, M1, M3), A11 thermal, M10 fillets on curved faces (after M3, M7), G12 NURBS surfaces (a series),
G16 assemblies, A12 fatigue, A13 printed orientation.

### 4.3 What the bench seat is needed for, and what the host proves alone

Host alone (`cargo test` on the root workspace, the cloud seat's executors): A1 to A6, M1 to M6, D1 to D4, F1, and the face
core suites of F3 to F5. Bench: F2 (the ring-3 build of `user-vug` on both arches, its QEMU run per board owner under R39,
the ring-3 heap measurement), the UnaOS leg of F3 to F5 (one QEMU run each carrying the ELF's witness), and the metal view
by Peter. No arc in this plan touches the kernel.

### 4.4 The first five arcs

A1 MATERIALS, A2 LINALG-SPARSE, M1 GEOM-QUADRIC + SSI-CLOSED, F1 FACE-CORE-EXTRACT (after RD-1), and A3 FEA-ELEMENT (after
A2). A1, A2, M1 and F1 own disjoint files and can run at once.

## 5. Questions that are Peter's (what to build, what the glass shows)

1. Which part families first? Recommendation: brackets, plates and enclosures (prismatic: extrude, cut, fillet, shell,
   holes), which the photo road, the 3-axis mill and the printer already serve; then turned parts (revolve; the lathe
   machine kind exists); then printed-part specifics; sheet metal last.
2. Do analysis results gate a Make through Helm? Recommendation: a design whose own `expect` fails makes Helm ASK (never a
   silent pass); a refusal only if the person set the expect to refuse. The default never blocks a Make on a study the
   person did not write.
3. Units on the glass: recommendation mm, N, MPa by default, with inch / lbf / psi as a display preference in Principia;
   the document stays mm.
4. What the glass shows for a result first: recommendation one line (minimum factor of safety, where, and its +/-), the
   stress field one key away, the benchmark line in the study's panel rather than on the model.
5. When does a study run? Recommendation: automatically after each edit when the mesh is small enough to finish within a
   second, otherwise on demand, with the old result greyed and marked stale until the new one arrives; never blocking the
   viewport.
6. Which materials do you use? The library starts with the materials you actually machine and print (name them: your
   filaments and their brands, your bar stock); coupon data for printed parts makes the printed results true, so whether
   to print and test coupons on the bench is also yours.

## Seat decisions (2026-12-03), binding on the arcs cut from this plan

RD-1 to RD-6 are engineering decisions and the seat takes the plan's recommendation on each:
RD-1 one face core, `unaos/libs/cad/vugface_core`, linked by `vug-view` and `user-vug`; RD-2 names carry their source;
RD-3 optional per-vertex and per-edge tolerance; RD-4 `as=` / `into=` on extrude and revolve plus a `boolean` statement;
RD-5 `param` statements and expressions, an older build refusing the verb by name; RD-6 pcurves and uv loops on co-edges.
The questions in section 5 are Peter's and are open until he answers; no arc before F3 depends on them.
Ledger ids: A1 MATERIALS SR1323, A2 LINALG-SPARSE SR1324, M1 GEOM-QUADRIC + SSI-CLOSED SR1325, F1 FACE-CORE-EXTRACT
SR1326. Later arcs take the next free SR13xx at their cut.
