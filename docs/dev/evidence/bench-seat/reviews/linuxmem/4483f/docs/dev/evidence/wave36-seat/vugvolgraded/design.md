# VUGVOLGRADED (LEDGER SR1336) — a size field for volmesh_core: design for MEASURE

Executor vugvolgraded, worktree /home/user/exec/vugvolgraded, branch exec-rmbp-vugvolgraded, cut 2d2d5901b (verified:
`git log --oneline -1` = 2d2d5901b, `git status --short | wc -l` = 0). Plan section 3.4 ("true before broad"), owed by
SR1333 as VOLMESH-GRADED.

## ALIGN

(a) CODEX handler: Vug (docs/CODEX.md:45, 3D: "CAD viewing, editing, and CAM/Slicing"). What this arc is FOR: Peter
2026-12-03 "don't forget to add materials analysis so that designs can be tested in software"; volmesh_core is the mesh
fea_core's studies solve on (plan §3.0 row 2, §3.4). The measured defect (SR1333 results.md (c)): one uniform h gives the
plate-with-a-hole 4 element edges per quarter circle at the finest suite size and Kt misses Heywood by -3.571 %, at
49,167 DOF / 578.6 MB (PCG) and 227 MB / 394 s on the envelope.

(b) ONE core: `unaos/libs/cad/volmesh_core` (no_std + alloc, forbid(unsafe_code), geom_core / sketch_core / brep_core by
path; BP-shape-2, BP-handlers-4, R104). Every line of the size field lands in `volmesh_core/src/`. The two callers are
the two faces through the face core (RD-1, plan F4 FACE-STUDY): host `vessels/vug-view` and UnaOS `unaos/crates/user-vug`,
both via `vugface_core`. At this sha neither face links any cad core (plan §1.0: user-vug links una-abi only;
`grep -rn volmesh_core vessels unaos/crates` = 0 hits), so this arc adds NOTHING to either face (it is not a face arc).
What F4 will call, identically from both faces:
  - `volmesh_core::mesh_body_sized(&Brep, &Sweep, &MeshParams, &SizeField, Tol) -> Result<SweptMesh, Refusal>` (the
    study's mesh of the replayed body; `mesh_sweep_sized` the same without the NotSwept body check);
  - `SweptMesh::stats()` (its `Display` is the one mesh line both faces print: nodes, T10s, min 2D angle, min
    dihedral, volume vs body);
  - `SweptMesh::size_at(Vec2) -> f64` (the requested size at a sketch point, for a size preview a face may draw);
  - the `Refusal` variants, drawn by name at what they name: `NoSuchFace { name }` at that face, `SizeBelowTol`,
    `Aspect { element, .. }`, `TooLarge { elements, budget }`, `BadParam("per_quarter_turn" | "grade")`.
  What each face shows: the same mesh line and the same refusal text; nothing analysis- or mesh-specific in a face.
  Lines outside the core: ONE new test file `unaos/libs/cad/fea_core/tests/kirsch_graded.rs` (a test, no face, no
  fea_core/src change); docs (README row, LEDGER row, vug.md clause, evidence). No kernel, unaos/crates, handlers,
  vessels file. No face-only code exists in this arc.

(c) Rows kept, each checked against the diff:
  - BP-shape-2 (shape.md:14): the capability is in volmesh_core only — kept.
  - BP-handlers-4 (handlers.md:16): one no_std core both faces link (through vugface_core) — kept; no host-only code.
  - BP-vug-1 (vug.md:12) f64 geometry: the field, sizes, distances are f64 — kept.
  - BP-vug-2 (vug.md:13) one Tol: a size at or below `tol.lin` refuses `SizeBelowTol`; every geometric comparison takes
    the caller's Tol. `DEFAULT_GRADE`, `ASPECT_LAYER`, `MIN_DIHEDRAL_DEG` / `MAX_DIHEDRAL_DEG` are MODELLING bounds,
    the same kind lib.rs:36-44 already declares for MIN_ANGLE_DEG / MAX_ARC_STEP / MIN_CORNER_DEG ("modelling bounds,
    not tolerances"). One numeric guard is new and is NOT a geometric tolerance: `COUNT_ROUNDING` = 1e-9 relative on
    the piece COUNT of a boundary segment (an integral of 1/h that is an integer to rounding, e.g. a quarter circle at
    n = 3, gives that integer, not one more). I name it for the seat to judge; without it the counts are still
    conforming (one piece more is shorter than asked).
  - BP-vug-4 (vug.md:15) pure: no I/O, no clock, Vec / BTreeMap only, deterministic, default-features = false — kept.
  - BP-vug-3, -5, -6, -7: the diff touches no make_core / scan / format / proposal code — not touched (checked).
  - BP-shape-1, -3 .. -13: no kernel, una-abi or target-spec file — not touched.
  - vug.md line 7 (the row naming the CAD cores) gains ONE clause, because two invariants are new: "a size field with no
    source is the uniform mesh bit for bit" and "a graded element outside the pinned dihedral band refuses `Aspect` by
    name" (text in FILES below). No other sheet row changes.

(d) LAWS: §3 (one arc, commit on the executor branch only, never stash / push / rewrite, the ledger row in the same
commit, R13-R15), §4 (the executor builds and proves its own fixture; host cargo only here), §5 (verification by
execution: every claim a test against a closed form, go-red by mutation; no verdict through a pipe: logs to files, rc
read; every count scoped to its sha), §8 R131 (this design, then MEASURE).

## Measurement at 2d2d5901b

Suites (one run, `cargo test --offline --locked --no-fail-fast -p geom_core -p sketch_core -p mesh_core -p brep_core
-p volmesh_core -p material_core -p fea_core -- --nocapture --test-threads=1`, my CARGO_TARGET_DIR): EXIT 0, 63
binaries, 228 passed / 0 failed / 0 ignored (227 unique names; saved). `./arroyo gates`: `GATES: 25 run 24 green -> FAIL`,
the red row `deps` (`deps-audit --check (policy any): 90 crates, 25 failing`), red at the cut. ledger-check: `GATE-LEDGER:
RED — 2960 finding(s) across 5 file(s), 3739 rows`; `GATE-BRANCH: RED — 2474 finding(s)`.

volmesh_core (read whole: src 2,187 lines, tests 1,030):
  - `MeshParams { pub h, pub max_elements }` lib.rs:69-73 (Copy, PartialEq, all fields public). Built as a struct
    LITERAL at fea_core/tests/bench/mod.rs:71 (`MeshParams { h, max_elements: 10_000_000 }`) — a file I may not edit —
    and at volmesh tests budget.rs:51,59,62,72, refuse.rs:12,79, sweep.rs:51,322.
  - `triangulate` lib.rs:250, `mesh_sweep` lib.rs:264, `mesh_body` lib.rs:309, `replay` lib.rs:316.
  - profile.rs: `validate` :94; `piece_counts` :314 (line ceil(L / h), arc ceil(r |phi| / h) equal angle steps,
    `MeshTooCoarse` when a step passes MAX_ARC_STEP 45 deg); `estimate` :340 (factor x (area / (sqrt3/4 h^2) + boundary
    nodes)); `pieces` :367 (equal parameter steps, every node `Seg::at` ON its curve); `crowded` :394 (chord crossings,
    exact orient2d).
  - cdt.rs — THE ONE TRIANGULATOR: Bowyer-Watson insertion on exact orient2d / incircle (`cavity` :362, `insert_with`
    :407), conforming phase A (`conform` :488, curve-midpoint splits), then RUPPERT'S DELAUNAY REFINEMENT (`ruppert`
    :639): encroached subsegments split first (`encroached` :550, `split` :606 at the curve midpoint), then a bad
    triangle (`bad` :568) gets its circumcentre unless it encroaches. The size test is ONE expression, cdt.rs:580:
    `lmin < 4 r2 sin^2(20 deg) || r2 > h * h / 3.0` (circumradius above h / sqrt3, the equilateral of edge h).
    `refine(loops, pieces, h, budget, factor, tol)` :91; arena capped from the budget.
  - sweep.rs: `Map::layers` :116 (extrude ceil(L / h); revolve ceil(rho_max alpha / h), MeshTooCoarse past 45 deg);
    `build` :162: every 2D node gets the SAME layers; prisms split by THE DIAGONAL RULE (lib.rs:15-18).
  - quadratic.rs: `complete` :334 (mid-edge nodes = the sweep map at the edge's parametric midpoint; a 2D boundary
    edge's mid is the CURVE midpoint `BoundaryEdge2::mid`), `t10_check` :286 on every element (det J > 0 at 4 corners
    + 27 Stroud points).
  - tag.rs `boundary` :26 (names by construction: Side (li, j') with j' = n - 1 - j on a reversed sweep, :85; resolved on
    the replayed brep, every node on the surface). stats.rs `dihedrals` :28, `measure` :64.
  - SR1329's pins: min 2D angle >= MIN_ANGLE_DEG 20 on every fixture (plane.rs:70, sweep.rs:132); the dihedral band
    (5, 175) deg over every fixture (sweep.rs:135, measured floor 6.01); volume vs the quadratic closed form 1e-12, rate
    >= 3.5.
  - fea_core: kirsch.rs PIN_KT [2.6269, 2.8351, 2.9239] at 2 / 3 / 4 pieces per quarter circle; the hole nodes'
    |r - 10| <= 1e-12 (measured 0.0); `bench::mesh` mod.rs:69-72; fea_core's own det J judge `element::b_at`
    (element.rs:80-92) at quad.rs TET4 (Hammer-Marlowe-Stroud) and TET11 (Keast rule 4) points.
  - brep_core pub API used: `extrude`, `revolve`, `properties`, `area`, `Name { op, role, a, b }`, `Role`, `Face`.
    No per-face area is pub: per-face areas are held to closed forms in the tests (SR1329's way), the total to
    `brep_core::area`. No missing pub fn.
  - Dependency direction: no blueprint row names dev-dependency cycles (shape.md / handlers.md / INDEX.md: 0 hits for
    cycle / acyclic), but fea_core/Cargo.toml:12-13 states "acyclic (volmesh_core never depends on fea_core)". So NO
    dev-dependency on fea_core: the Jacobian test writes the C3D10 shape-function gradients itself (item 4).

## The departure the seat must rule on: the API shape

The brief says "MeshParams gains" the fields. That would break the literal at fea_core/tests/bench/mod.rs:71 (every
fea_core test binary that has `mod bench;` stops compiling) and I may not edit any existing fea_core file. Rust has no
stable default field values. So: `MeshParams` stays exactly as it is; the size field is a NEW struct beside it, passed to
NEW entry points. `h` keeps its meaning and is the far-field size when a field is given. `mesh_sweep` / `mesh_body` /
`triangulate` keep their signatures and bits. I build this shape only with the seat's PASS.

## The mechanism extended (by fn name) — nothing duplicated

1. RUPPERT'S SIZE TEST (cdt.rs:580). `refine` takes `Size<'_>` = `Uniform(f64)` | `Field(&Field)` instead of `h`.
   `bad` reads `s = match size { Uniform(h) => h, Field(f) => f.at(centroid) }` and keeps `r2 > s * s / 3.0`: on
   Uniform the expression and its operands are the same bits as today. Interior method unchanged: the same Ruppert
   refinement with a size function evaluated at the triangle's centroid (Ruppert, J. Algorithms 18 (1995) 548-585;
   Shewchuk, Comput. Geom. 22 (2002) 21-74: a size function bounded below keeps termination and the angle bound). The
   quality bound stays MIN_ANGLE_DEG = 20 deg (never below SR1329's pin).
2. BOUNDARY FIRST (profile.rs `pieces` :367). `pieces` is split into the node-parameter list per segment and ONE
   assembly loop + `crowded` shared by both paths: the uniform list is t0 + (t1 - t0) i / k with the same expressions
   (same bits); the graded list puts N + 1 nodes at equal increments of I(t) = integral of |x'(t)| / h(x(t)) dt over
   the segment (cumulative trapezoid on M samples, M = 8 x ceil(segment length / field minimum on it), capped from the
   budget, inverted by linear interpolation; arcs keep `Seg::at`, so every node stays ON the curve), N = max(1,
   ceil(I (1 - COUNT_ROUNDING)), ceil(|phi| / MAX_ARC_STEP) for an arc). The "edge length in a size field" is the
   standard discretisation (George & Borouchaki, Delaunay Triangulation and Meshing, Hermes 1998, ch. on metric edge
   lengths; recalled).
3. THE FIELD (new src/size.rs, CHARTER line). `resolve` turns a `SizeField` into sources on profile segments:
   - curvature: an arc of radius r with `per_quarter_turn: Some(n)` gets h_s = r (pi / 2) / n, and its piece count is
     at least ceil(|phi| / (pi/2) x n) (exact for quarter / half / full circles: |phi| / FRAC_PI_2 is exact there);
   - per face by brep Name: each `FaceSize { name, h }` is resolved on the REPLAYED body (exact Name equality): none ->
     `NoSuchFace { name }`; a `Side` face (a = loop, b = j') -> its segment (j = n - 1 - j' on a reversed sweep, tag.rs's
     own rule inverted) with h_s = h; a `CapStart` / `CapEnd` face IS the profile triangulation -> the far field
     becomes min(h, cap size). Along the sweep a face's elements follow the layer rule (5).
   - h(x) = min(h_far, min over sources (h_s + (grade - 1) dist(x, segment_s))), distance to a line segment / arc in
     closed form. h is (grade - 1)-Lipschitz, so two points one local size apart differ in h by at most the ratio
     `grade` (the H-variation of Borouchaki, Hecht & Frey, IJNME 43 (1998) 1143-1165; the same rule as Netgen's
     `grading`, default 0.3, Schöberl, Comput. Visual. Sci. 1 (1997) 41-52; both recalled, not checked against the
     documents, and said so in the doc). `DEFAULT_GRADE` = 1.3.
4. QUADRATIC NODES AND det J: unchanged (`quadratic::complete`, `t10_check`): mid nodes stay on the true curve at every
   size because they come from `BoundaryEdge2::mid` on the curve; every element is still checked.
5. THE SWEEP DIRECTION (sweep.rs, beside `Map::layers`). Measured fact: `build` gives every 2D node the same layers and
   the diagonal rule makes two prisms agree on their shared quad only because both columns carry the same layer
   partition; a per-column grading would leave lateral quads split differently (hanging nodes) — SR1329's split cannot
   conform it without transition elements. CHOICE: uniform layers, count = max(the uniform rule at h_far (unchanged),
   for a revolve with n: ceil(alpha / (pi/2) x n), ceil(max over 2D nodes span(x) / (ASPECT_LAYER x h(x)))) with span =
   L (extrude) or rho(x) alpha (revolve). `ASPECT_LAYER` = 3: a prism is at most 3 x as tall as the size at its column,
   which keeps the Kirsch plate (L 2) one layer thick at 16 per quarter circle (h_min 0.98) so the grading is not spent
   through the thickness. THE JUDGE is the element: on the graded path every corner tetrahedron's dihedral angles
   (stats.rs `dihedrals`, reused) must lie in [MIN_DIHEDRAL_DEG 5, MAX_DIHEDRAL_DEG 175], SR1329's own pinned band
   (sweep.rs:135); the first outside refuses `Aspect { element, degrees }` (a far field too coarse for a thin layer, or a
   needle) — never a silent sliver. The uniform path is not checked (bits unchanged).
6. ESTIMATE AND BUDGET: graded estimate = factor x (sum over a G x G grid on the profile's box, G <= 256, of the cell's
   material area / (sqrt3/4 h_lo^2) + boundary pieces), h_lo = max(h(centre) - (grade - 1) half-diagonal, h_min): an
   upper bound, so a refusal comes before allocating; `TooLarge { elements, budget }` names the count. After the 2D
   mesh the real layer count is known: tris x 3 x layers > budget refuses `TooLarge` with that count. The cdt arena cap
   is unchanged.

Not duplicated: no second triangulator (cdt.rs only), no second sweep map, no second element check, no second dihedral
fn, no second tagging, no second pieces loop. Data that moves: pure values in and out; no shared state, no lock.

## FILES and the shape of each change

- `volmesh_core/src/lib.rs`: + `SizeField { pub per_quarter_turn: Option<u32>, pub faces: Vec<FaceSize>, pub grade: f64 }`
  (`new()` / `Default`: None, empty, DEFAULT_GRADE; `is_uniform()`), `FaceSize { pub name: Name, pub h: f64 }`,
  consts `DEFAULT_GRADE`, `ASPECT_LAYER`, `MIN_DIHEDRAL_DEG`, `MAX_DIHEDRAL_DEG`; `Refusal` + `NoSuchFace { name: Name }`,
  `SizeBelowTol { size: f64 }`, `Aspect { element: u32, degrees: f64 }`; `pub fn mesh_sweep_sized(..)`, `pub fn
  mesh_body_sized(..)`; `SweptMesh` + a private resolved field and `pub fn size_at(&self, q: Vec2) -> f64` (uniform: h).
  `mesh_sweep_sized` with `is_uniform()` (no source) calls `mesh_sweep` itself: the same bits, asserted. Refusal order:
  BadParam h / budget, BadParam grade (non-finite or <= 1), BadParam per_quarter_turn (< 2), SizeBelowTol (h_far, a
  face size, a curvature size <= tol.lin), sweep params, profile validate, NoSuchFace, TooLarge (estimate), brep,
  MeshTooCoarse (revolve without n), Crowded, TooLarge (refinement / real layers), Aspect, ElementInverted, Untagged.
- `src/size.rs` (new): `Field`, `resolve`, `at`, segment distance, graded node parameters, graded estimate, graded layers.
- `src/cdt.rs`: `Size` and the one-expression size test; `refine`'s `h` -> `size`.
- `src/profile.rs`: `pieces` split into parameter lists + the one shared assembly (+ `crowded` unchanged).
- `src/sweep.rs`: `layers_sized` beside `layers`.
- `src/stats.rs`: none (`dihedrals` already pub(crate)).
- tests (volmesh_core, new files only): `uniform_identity.rs`, `graded.rs`, `graded_refuse.rs`, `jacobian.rs`.
- `unaos/libs/cad/fea_core/tests/kirsch_graded.rs` (new; `mod bench;` reused; no other fea_core file).
- `unaos/libs/cad/README.md` volmesh_core row; `docs/dev/LEDGER.md` SR1336 at the end of the table (7 cells,
  `rmbp (Vug)`, `fixed-unflown — ...`); `docs/dev/blueprint/vug.md` line 7, after the fea_core parenthesis, the clause
  ", `volmesh_core` (VUGVOLGRADED SR1336: a size field with no source is the uniform mesh bit for bit, and a graded
  element outside the pinned dihedral band refuses `Aspect` by name; exercised by `cargo test -p volmesh_core`)";
  `docs/dev/evidence/wave36-seat/vugvolgraded/` (design.md, results.md, logs, gored/*.txt). No Cargo.toml change (no
  new crate, no new dependency), so Cargo.lock does not move.

## The tests (reference and source in each comment; tolerance measured, then pinned)

1. `uniform_identity.rs` — BEFORE any src edit I add this file alone and run it on the untouched src: node count, tet
   count, boundary count and an FNV-1a 64 hash (written in the test) of every node's bits, the tets and the boundary
   for every SR1329 fixture (bar 5 / 2.5 / 1.25; quarter plate, extruded annulus 7.86 / 3.93 / 1.965; revolved wall,
   shaft, hemisphere 7.86 / 3.93 / 1.965) and every fea_core benchmark mesh (rect 10x10 x 100 at 10 / 5 / 3.333; x 20 at
   5; quarter plate x 2 at 7.86 / 5.24 / 3.93; quarter annulus 10..20 x 10 at 5 / 2.5; the rigid.rs mesh), pinned; after
   the change the same values; and `mesh_sweep_sized(.., &SizeField::new(), ..)` equals `mesh_sweep` bit for bit.
2. `graded.rs`, per fixture (quarter plate, extruded annulus, quarter annulus with a per-face size on its r_i face,
   revolved wall with n), at per_quarter_turn n = 2, 4, 8, 16 and a fixed far field:
   - volume: T10 sum = the quadratic closed form (tests/common `quadratic_area`: the exact region minus / plus each
     arc piece's circular-minus-parabolic segment, r^2 phi^5 / 960 to leading order) to 1e-12; against brep's exact
     volume the error is O(n^-4) (n pieces of phi = pi / (2n) on a quarter arc: n phi^5 ~ n^-4): observed rate
     log2(e_n / e_2n) printed, pinned >= 3.5 (theory 4), the edge order of a quadratic (parabolic) edge;
   - names and areas: every boundary triangle's Name resolves to one face of the test's replay, every node on its
     surface (1e-9); per-Name T6 area sums vs the closed form (flat 1e-12, curved = L x the parabolic arc length,
     1e-5 the 9-point rule's measured error, SR1329's figures); total vs `brep_core::area`;
   - conformity (tests/common `conformity`: interior faces twice, boundary once = the tagged set); every corner tet
     positive (exact orient3d);
   - the 2D quality bound: min angle >= MIN_ANGLE_DEG on every graded fixture (measured printed);
   - size conformance: every 2D edge length / h(midpoint) (`SweptMesh::size_at`): min, max printed, pinned band; layer
     height / (ASPECT_LAYER h_min) printed; arc pieces: max piece angle <= pi / (2n) (the curvature rule, exact);
   - gradation: (i) the field: h(y) / h(x) <= grade for every 2D node pair one size apart (sampled over all edges);
     (ii) the boundary: consecutive piece-length ratio along each segment, max printed and pinned; (iii) the interior:
     the mean-edge ratio of triangles sharing an edge, max printed and pinned, beside the uniform mesh's same figure
     (Ruppert's 20 deg bound alone lets a triangle's edges differ by up to 1 / sin 20 = 2.92);
   - the hole: every node of the r 10 face at |r - 10| <= 1e-12 (SR1333's measured 0.0) at every n;
   - determinism: the same input twice, the same bits;
   - the dihedral band of every graded mesh inside [5, 175] printed and pinned.
3. `graded_refuse.rs`: per_quarter_turn 0 and 1 -> `BadParam("per_quarter_turn")`; grade 1.0, 0.7, NaN ->
   `BadParam("grade")`; a face size on a Name the body does not carry (Side b = 99; CapEnd on a full revolve) ->
   `NoSuchFace { name }` with that name; a face size 5e-7 and h_far 1e-7 (tol.lin 1e-6), and n so large that
   r (pi/2) / n <= tol.lin -> `SizeBelowTol { size }`; a field past max_elements -> `TooLarge { elements, budget }`
   with elements > budget (the count it needs) before any per-element allocation (peak bytes measured as budget.rs
   does, in this file's own counting allocator); a thin plate with a far field too coarse for its layer -> `Aspect {
   element, degrees }` with degrees < 5; the revolve's sweep circle without n still `MeshTooCoarse`.
4. `jacobian.rs`: every element of every fixture mesh above (uniform and graded): det J > 0 at the 4 corners and at
   fea_core's TET4 and TET11 points (coordinates written in the test, sources Hammer, Marlowe & Stroud 1956 and Keast,
   CMAME 55 (1986) 339-348 rule 4, as fea_core/src/quad.rs lists them), from the C3D10 shape functions written in the
   test (N_i = L_i (2 L_i - 1), N_ij = 4 L_i L_j; Zienkiewicz, Taylor & Zhu 6th ed.; node order Abaqus C3D10): the
   same sign test as fea_core's `ElementInverted`, with no dependency on fea_core.
5. `fea_core/tests/kirsch_graded.rs` — THE PROOF IT WAS FOR. The SR1333 quarter plate (W 200, d 20, thickness 2,
   E 200 GPa, nu 0.3, the same rollers and far-edge force as kirsch.rs), per_quarter_turn 4, 8, 16 at one coarse far
   field (h 10 planned; if `Aspect` refuses at n 16 the largest far field it admits, printed); per level the row:
   h far | edges per quarter circle (measured on the mesh) | nodes | elements | DOF | bytes | road | iterations |
   residual | balance force / moment | ms | Kt | Kt / Heywood 3.032 - 1 | Kt / 3 - 1; the hole nodes |r - 10| <= 1e-12;
   Kt pinned +/- 1e-4; the 3 % target asserted MET at 16 or the test prints MISS with the number (no widened target);
   beside it SR1333's uniform rows from its cost table (3.93: 4 per quarter circle, 49,167 DOF, 578.6 MB, -3.571 %;
   5.24: 27,441 DOF, 320.6 MB, -6.499 %) and the uniform envelope's 227 MB / 394 s. Roads: envelope and PCG at the
   coarsest level (agreement printed, pinned), PCG above. Also the Lamé quarter annulus (r_i 10, r_o 20, length 10, p
   100 MPa, lame.rs's set-up) graded toward r_i (per_quarter_turn 8 and a per-face size on the r_i face), hoop and u_r
   at r_i and r_o against Lamé (Timoshenko & Goodier §33), beside lame.rs's uniform h 2.5 row (-0.437 %, 9,801 DOF,
   140.6 MB).

Go-red: one mutation per new test table (identity: the size expression nudged; graded volume / conformance: the field
ignored in `bad`; gradation: grade not applied; refusals: the NoSuchFace check skipped; jacobian: a mid node moved off
the curve; kirsch_graded: per_quarter_turn not applied), each logged to gored/<name>.txt with the command, rc and the
file's sha256 before and after the restore. no_std: `cargo check -p volmesh_core --no-default-features` rc 0, and its
go-red (a `use std::..` line, SR1329's own probe) rc != 0, restored by sha256.

Guards: after the change the same seven-crate command; the name set identical apart from the added tests; `./arroyo
gates` (deps the one red, named with its first line); ledger-check RED count before 2960 / after (my row adds none).
Owed and NOT this arc: VOLMESH-GENERAL (non-swept bodies), VOLMESH-SHARP (corners under 60 deg), FEA-ADAPT (refinement
from an error estimate), and per-column graded layers (needs transition elements).
