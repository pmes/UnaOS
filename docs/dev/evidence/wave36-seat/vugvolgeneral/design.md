# VUGVOLGENERAL (LEDGER SR1341): the general mesher for any validated plane / cylinder body — DESIGN

Executor vugvolgeneral (Opus), worktree /home/user/exec/vugvolgeneral, branch exec-rmbp-vugvolgeneral cut from
629f6cd40 (exec-rmbp-vuganalysis). Plan section 3.4 "Second", VUG.md §4.3. Host cargo only.

## ALIGN (HEAD rule 18)

(a) CODEX handler: **Vug** (docs/CODEX.md §2, "3D — CAD viewing, editing, and CAM/Slicing"; Peter 2026-12-03:
"don't forget to add materials analysis so that designs can be tested in software"). This arc is the mesh a study of
a REAL design (after cuts, joins, fillets) runs on; today only a single extrude / revolve can be analysed.

(b) BP-shape-2 / BP-handlers-4 / R104: the capability lands in ONE existing core, `unaos/libs/cad/volmesh_core`
(no_std + alloc, forbid(unsafe_code), geom_core / sketch_core / brep_core by path; no new crate, no new dependency).
The two callers are the faces through `vugface_core` (RD-1): **vessels/vug-view** (host) and **unaos/crates/user-vug**
(the ring-3 ELF, arc F2 links the cores). Neither face is touched in this arc (F1 / F2 / F4 are the face arcs). What
each face will call, identically: `volmesh_core::mesh_body(&body, &sweep, &params, tol)` / `mesh_body_sized(..,
&field, ..)` (the document's replayed solid; returns `BodyMesh`, swept or general) or `mesh_general(&body, &params,
&field, tol)` directly, then `BodyMesh::mesh()` -> `&VolMesh` into `fea_core::Study::new` unchanged, and
`BodyMesh::stats()` (`Display`: the one line both faces show: nodes, T10, dihedral band, volume vs body), and on
failure the `Refusal`'s `Display` drawn at the face / edge it names (`face: Id`, `edge: Id`, `at: Vec3`). Lines
outside the core: none. The one line that lands outside volmesh_core is shared-core too: `insphere` in
`geom_core/src/predicates.rs` (GRANT REQUESTED below), the exact predicate every cad core shares (BP-vug-2,
VUGSHIMSWAP: no private stand-in).

(c) Rows kept, each checked against the diff:
- BP-shape-2 (one no_std core both rings link): kept — all code in volmesh_core / geom_core, no host-only code.
- BP-shape-10 (deps): kept — no new crate; libm only (already a dep).
- BP-handlers-4 (host and ELF share the core): kept — no face code.
- BP-vug-1 (f64 geometry): kept — every coordinate f64; the 2D face meshes are f64 cdt.rs.
- BP-vug-2 (one Tol): kept — every comparison takes the caller's `Tol`; new constants are modelling bounds
  (MIN_EDGE_DIHEDRAL_DEG 90, MAX_ROUNDS, RADIUS_EDGE 2.0), named as such like MIN_CORNER_DEG.
- BP-vug-4 (pure core): kept — no I/O, no clock, BTreeMap / Vec only, allocation only through alloc, every refusal a
  value; `cargo check -p volmesh_core --no-default-features` with a go-red.
- BP-vug-3, -5, -6, -7: not touched by the diff (no Op, scan, format or proposal code).
- vug.md §1 volmesh_core clause: a NEW invariant is added there (the general road keeps every brep edge as a chain
  of mesh edges and every brep vertex as a node, or refuses by name); edited by exact substring.

(d) LAWS governing: §3 (one arc, blueprint front gate, never stash / push, ledger row SR1341), §4 (Opus executor,
builds and proves its own fixture, no battery), §5 (verification by execution, go-red by mutation, a pipe launders
the verdict, counts scoped to the sha), R131 (this design before the cut), R83 / BP-shape-10 (built in UnaOS).

## Measured at the cut 629f6cd40

Suites (default thread count; logs/baseline-cargo-test.txt): `cargo test --offline --locked --no-fail-fast -p
geom_core -p sketch_core -p mesh_core -p brep_core -p volmesh_core -p material_core -p fea_core` EXIT 0, 78
binaries, **259 passed / 0 failed / 0 ignored**, 901 s; the 259 names saved (logs/baseline-names.txt).

The code (file:line at 629f6cd40):
- `volmesh_core::mesh_body_sized` lib.rs:537: `tag::check_ops` (tag.rs:105) + `tag::check_names` (tag.rs:120)
  refuse `NotSwept` for every body that is not the caller's one sweep; `mesh_sweep_sized` lib.rs:411 is the swept road.
- `cdt::refine` cdt.rs:104: the 2D CDT + Ruppert on geom_core's exact `orient2d` / `incircle`, input `Loops`
  (profile.rs `Seg`: Line / Arc curves) and `Pieces` (initial boundary nodes), size `cdt::Size::{Uniform, Field}`
  (cdt.rs:97) read in ONE test `Cdt::bad` cdt.rs:581. It splits boundary pieces only at their curve midpoints.
- size.rs: `Field::cumulative` :105 / `count` :123 / `params` :151 — the boundary rule (equal increments of the
  size-field length I = ∫ ds / h, COUNT_ROUNDING, the 45 degree arc step, per_quarter_turn).
- quadratic.rs `t10_check` :63 (det J > 0 at corners + 27 points), `t6_area`, `TET_EDGES`; stats.rs `dihedrals` :32;
  tag.rs's outward rule via `orient3d` and the six-node surface check via `Surface::distance` :62-86.
- geom_core predicates.rs: `orient2d` :67, `orient3d` :95, `incircle` :132 (Shewchuk's stage-A filter + exact
  expansion after one power-of-two rescale; `Uncertain(Range | NonFinite)` by name). **No `insphere`.**
- brep_core: `Surface` (surface.rs:30, five kinds) with `distance` :109; `point_in_solid` classify.rs:518 (ray parity,
  plane and cylinder faces only, `Unsupported` for cone / sphere / torus); `Face::uv: Option<UvBox>` topo.rs:102
  (every curved face a uv rectangle); booleans produce plane faces (any loops of lines and circles) and cylinder
  uv-rectangles (bool.rs:785 split only by full-span iso lines); `validate` validate.rs:58; `properties` mass.rs:183.
- fea_core reads only `VolMesh` / `BoundaryTri` / `Name` (study.rs:191 `active`): a mesh of the same shape needs no
  fea_core/src change. fea_core does not match volmesh_core's `Refusal` or `Entity` (grep), so new variants are safe.
- `mesh_body`'s only callers: volmesh_core tests/refuse.rs:154-170 (grep of the tree).

The fixtures the brief names, built with brep_core at this sha (scratch probe, logs/probe-fixtures.txt):

| fixture | brep result | faces |
|---|---|---|
| (b) plate 40x30x10 minus r 5 through (cutter z -1..11) | validates, genus 1, V = 12000 - 250 pi (rel 1.6e-16) | 6 planes + cylinder uv [0, 2pi] x [1, 11] reversed |
| (b) Kirsch quarter plate by difference then intersection | **REFUSED** `Contact "vertex on face"` (the cutter's seam vertex lies on the clip plane y = 0) | — |
| (b) quarter plate minus a corner cylinder | **REFUSED** `Contact "edge meets edge"` | — |
| (c) L bracket A [0,40]x[0,10]x[0,20] ∪ B [-5,10]x[5,40]x[2,18] | validates, V 15600 exact | 12 planes, re-entrant edges |
| (d) box ∪ boss r 5 z 5..20 | validates, V 12000 + 250 pi | 7 planes + cylinder |
| (e) one box edge filleted r 3 | validates, V closed form | 6 planes + cylinder blend uv [0, pi/2] |
| (f) blind round pocket r 5 depth 6; blind square pocket | validate | planes + reversed cylinder; planes |
| (g) two disjoint boxes | 2 solids | — |
| (h) 40 x 30 x 0.5 plate | validates | 6 planes |

QUARTER-PLATE PROBE with the cutter's seam rotated to 45 degrees (logs/probe-quarter.txt): (plate [-100,100]^2 x [0,2] minus r 10 cutter z -1..3, arc start pi/4) intersected with the box [0,150]^2 x [-1,3]: **validates**, genus 0, V = 2 (10^4 - 25 pi) = 19842.920367320512 (rel 0), 8 faces: 6 planes and the hole wall as TWO reversed cylinder uv-rectangles u [pi/4, pi/2] and [2 pi, 2 pi + pi/4] (split at the cutter's seam), v [1, 3]. This IS SR1336's Kirsch quarter plate (100 x 100 x 2, r 10 at the corner), so (b)'s study runs on the same geometry as the swept graded mesh.

## The method, and why (literature named; what is recalled is marked recalled)

What the arc must be true about, in order: (1) terminate or refuse by name; (2) every T10 passes the Jacobian check,
a pinned dihedral band; (3) sharp features kept EXACTLY; (4) one Name per boundary triangle, per-Name areas and
volume converge; (5) the size field; (6) deterministic.

- **Isosurface stuffing** (Labelle & Shewchuk, SIGGRAPH 2007; recalled: BCC lattice, dihedral bounds about 10.7 to
  164.8 degrees, always terminates) meshes a SMOOTH isosurface; sharp edges and corners are not preserved (recalled:
  the paper says so). Snapping afterwards moves vertices onto edges with no guarantee on the elements it bends.
  Fails (3), the requirement a bracket study is about. Rejected.
- **Constrained Delaunay tetrahedralization with boundary recovery** (TetGen, Si, ACM TOMS 41 (2015); recalled:
  Steiner points on missing segments and facets, flips, documented failure cases) keeps the boundary exactly but its
  recovery is the large, fragile part (VUG.md §4.3: OpenCascade's mesher fails on 1.6 % of ABC models).
- **Advancing front** (Löhner; George & Borouchaki, Delaunay Triangulation and Meshing, Hermes 1998, recalled): good
  boundary quality, no termination guarantee (a front can fail to close). Fails (1) except by refusal.
- **Chosen: conforming Delaunay with a fixed, exact surface and protecting balls** (Shewchuk, "Tetrahedral mesh
  generation by Delaunay refinement", SoCG 1998, recalled: conforming refinement, radius-edge bound 2, terminates
  when no input dihedral is acute; Cheng, Dey & Shewchuk, Delaunay Mesh Generation, CRC 2012, recalled: protecting
  balls keep sharp features). The surface is built FIRST and exactly, from the brep, so (3) holds by construction;
  the volume is a Delaunay tetrahedralization whose conformity to that surface is VERIFIED, never assumed:

1. **Edge chains** (sharp features). Every brep edge (line or circle) is divided by the size-field rule size.rs
   already states (equal increments of I = ∫ ds / h, the 45 degree arc step, per_quarter_turn, COUNT_ROUNDING), the
   node positions `curve.point(t)` exactly, the end nodes the brep vertices' own positions. One chain per edge,
   shared by every face that uses the edge.
2. **Face meshes**, one per brep face, by the EXISTING `cdt::refine` (Ruppert, min angle 20 degrees, boundary nodes
   on the curves) in the face's own 2D domain: a plane in its face frame (classify.rs's `plane_frame` convention:
   lines and circle arcs, `profile::Seg`); a cylinder uv-rectangle UNROLLED isometrically to (r u, v) (its circle
   edges horizontal lines, its generators vertical; the seam appears at u0 and u1, both mapped to the one chain).
   Initial pieces are the chains. cdt.rs may split a boundary piece (encroachment); the split is read back as a chain
   parameter (Ruppert splits at the parametric midpoint, so it is snapped to the dyadic midpoint in the edge's own
   parameter), added to the shared chain, and every face of that edge is re-meshed until no face splits a boundary
   piece (bounded: MAX_RECONCILE, else `NotConforming`). The size the faces refine to is the 3D field read at the
   lifted point: a third arm `cdt::Size::Point(&dyn Fn(Vec2) -> f64)` in `Cdt::bad` (the two existing arms
   untouched: uniform bits unchanged).
3. **Surface check** (protection): no surface vertex strictly inside another face triangle's equatorial ball (a
   thin wall, a nearby feature); each violation adds a point size source (half the triangle's longest edge, graded)
   and the round restarts at 1 (bounded MAX_ROUNDS, else `NotConforming { rounds, at }`).
4. **Interior points**: a graded BCC-like set (leaf centres and corners of an octree over the body's box, a leaf
   split while larger than the field's Lipschitz lower bound on it), kept only when `brep_core::point_in_solid` says
   Inside AND the point lies outside every surface triangle's CLOSED equatorial ball. Lemma (the cap argument): a
   point outside a triangle's closed equatorial ball is outside every circumsphere of a tetrahedron on its far side
   restricted to that side, so Bowyer-Watson insertion of it never removes the triangle. So protected points never
   un-conform the surface.
5. **3D Delaunay** (Bowyer-Watson in a new module `del3.rs`: a tetrahedron arena with neighbours, a super
   tetrahedron, visibility walk on exact `orient3d`, the cavity by exact `insphere` (strict), every fan tetrahedron
   checked positive or `Undecidable`; the cdt.rs shape in 3D), inserting the surface vertices, then the interior
   points, in a deterministic order.
6. **Conformity, verified**: each face triangulation is grouped into TIE GROUPS (adjacent triangles coplanar and
   cocircular in 3D, decided by exact `orient3d` / `insphere`); a group must be TILED by Delaunay faces among its
   own vertices (one face for a lone triangle; for a tie group the present faces' area equals the group's). This
   accepts Delaunay's free choice of diagonal in a cocircular quad (a box face, a chord rectangle of a cylinder) and
   nothing else. A group not tiled adds a point source there and the round restarts (MAX_ROUNDS). Every chain
   segment is then a Delaunay edge (a polygon's tiling contains its boundary edges).
7. **Inside / outside** by exact parity: flood fill from the super tetrahedron, the depth +1 across a surface face;
   inside = odd. A surface face whose two sides do not differ is `Undecidable` (never guessed).
8. **Quality pass**: Delaunay refinement of inside tetrahedra with radius-edge > 2 (Shewchuk's bound) or a
   circumradius past the field: the circumcentre is inserted only when it is inside and outside every closed
   protecting ball (else that tetrahedron is left as is); bounded by the budget. Slivers are NOT removed (sliver
   exudation, Cheng et al. JACM 47 (2000), recalled, is owed VOLMESH-SLIVER); the dihedral band is measured and pinned.
9. **T10**: corners first, then mid-edge nodes: on a chain segment the curve's parametric midpoint (on the circle,
   so on both faces), on a cylinder-face edge the unrolled midpoint mapped onto the cylinder (O(h^3) geometry, as
   SR1329 measured), elsewhere the straight midpoint; `t10_check` on every element; an inverted curved element adds a
   point source and restarts (MAX_ROUNDS) — never shipped inverted.
10. **Names**: every surface face of the volume mesh is one face triangle of brep face F; its BoundaryTri carries F's
   own `Name` and `Id`, oriented outward by `orient3d` (tag.rs's rule), its six nodes checked onto F's surface within
   Tol.lin (`Untagged` else). `src` is None on the general road.

Termination (1): every loop is bounded (MAX_RECONCILE, MAX_ROUNDS, the walk's step bound, the budget's arena caps);
the element estimate (field-weighted volume of the body over a 32^3 cell grid, x ESTIMATE_SLACK) refuses `TooLarge`
BEFORE anything per element is allocated (SR1336's rule). What I can and cannot promise: termination and correctness
are guaranteed (verified, else refused by name); CONVERGENCE of the restart rounds is argued only for edges whose
dihedral is in [90, 270] degrees (at an acute edge the neighbour face's nodes stay inside a triangle's ball at every
scale) — so an edge outside that range refuses `SharpEdge` by name (owed VOLMESH-SHARP), a face corner below
MIN_CORNER_DEG refuses `SharpFaceCorner`.

Supported, measured: plane faces (lines and circle edges), cylinder uv-rectangles (any u range: holes, bosses, fillet
blends). Refused by name (`UnsupportedSurface { face, kind }`, owed VOLMESH-GENERAL-QUADRIC): cone, sphere, torus faces
(brep_core's own `point_in_solid` refuses them, classify.rs:507; a cone is developable and the next arc can unroll it
the same way); ellipse / NURBS edges (`UnsupportedCurve { edge }`). So (e) the filleted box edge MESHES (its blend is a
cylinder); a fillet corner sphere or a ring torus refuses by name.

The size field (5), limits stated: far field `params.h`; per-face sizes by Name (all faces carrying it; the distance to
a face is max(surface distance, distance to the face's box): never coarser than asked, possibly finer near the box);
per_quarter_turn on every cylinder face and circle edge (h = r (pi/2) / n); `grade` the Lipschitz rate; with no
per_quarter_turn an h past r pi/4 on a circle refuses `MeshTooCoarse` (the swept road's rule). Beyond the field, the
protection forces sizes down near thin walls and close features (an isotropic tetrahedron cannot be thinner than its
walls): the general mesh of a thin plate is larger than the swept prism mesh, by design and printed.

## What is NOT duplicated

- The 2D mesher: `cdt::refine` itself meshes every face (one new `Size` arm). Not a second CDT.
- The boundary rule: size.rs's cumulative / count / inversion are factored into three `pub(crate)` fns taking a
  closure (`divide`), with the same operations in the same order (graded bits unchanged: tests/graded.rs and
  fea_core kirsch_graded's ±1e-4 Kt pins stay green), and the 3D chains call them. Not a second rule.
- `t10_check`, `t6_area`, `TET_EDGES`, `dihedrals`, `Stats`, the outward rule and surface check of tag.rs: reused.
- brep_core's `validate`, `properties`, `point_in_solid`, `Surface::distance`: called, never re-implemented.
- Exact predicates: geom_core's. `insphere` is ADDED THERE (grant), never a private copy in volmesh_core.

## GRANT REQUESTED (HEAD rule 3): geom_core

`unaos/libs/cad/geom_core/src/predicates.rs` gains `pub fn insphere(a, b, c, d, e: Vec3) -> Predicate` (positive when e
lies inside the sphere through a, b, c, d given orient3d(a, b, c, d) > 0, Shewchuk's convention) by the SAME method as
its siblings: `prepare(&mut v, 160)` (T = floor(1074 / 5) - 54), the stage-A filter with Shewchuk's isperrboundA =
(16 + 224 eps) eps against the permanent, then `insphereexact`'s expansion with the file's own diff / mul / add / sub /
sign; `lib.rs` re-exports it. Tests in a NEW file `geom_core/tests/insphere.rs`: a point inside / outside / on (the
eight cube corners cospherical: Zero), coplanar input, translation and power-of-two scale invariance, a near-tie the
filter cannot decide settled exactly (one ulp either side), NaN -> `Uncertain(NonFinite)`, a 2^-200 spread ->
`Uncertain(Range)`. If the seat refuses the grant, the arc STOPS (a private insphere would be the stand-in VUGSHIMSWAP
removed).

## Files and the shape of each change

- `volmesh_core/src/lib.rs`: `mod del3; mod general; mod surface;`; re-export; `BodyMesh { Swept(SweptMesh),
  General(GeneralMesh) }` with `mesh()`, `stats()`; `mesh_general(body: &Brep, params: &MeshParams, field: &SizeField,
  tol: Tol) -> Result<GeneralMesh, Refusal>`; `mesh_body` / `mesh_body_sized` now return `Result<BodyMesh, Refusal>`:
  `check_ops` + `check_names` pass -> `Swept(mesh_sweep_sized(..))` (bit-identical: the same call), else
  `General(mesh_general(body, params, field, tol))`. New Refusal variants (each with Display): `EmptyBody`,
  `MultipleSolids { solids }`, `UnsupportedSurface { face: Id, kind: SurfaceKind }`, `UnsupportedCurve { edge: Id }`,
  `SharpEdge { edge: Id, degrees }`, `SharpFaceCorner { face: Id, vertex: Id, degrees }`, `NotConforming { rounds, at:
  Vec3 }`; `Entity` gains `Edge { id }` and `Face { id }` (MeshTooCoarse on the general road). New constants (modelling
  bounds): `MIN_EDGE_DIHEDRAL_DEG` 90, `MAX_ROUNDS` 32, `MAX_RECONCILE` 16, `RADIUS_EDGE` 2.0.
- `GeneralMesh { pub mesh: VolMesh, stats: GeneralStats }` and `GeneralStats` (nodes, corners, elements, boundary,
  min face angle, dihedral band, volume, volume_linear, body_volume, rounds, surface vertices, interior points,
  quality insertions) with `Display`.
- NEW `volmesh_core/src/del3.rs` (CHARTER line): the Bowyer-Watson tetrahedralization (arena, walk, cavity, fan,
  neighbour links, budget cap, `faces()` map), on geom_core `orient3d` / `insphere`.
- NEW `volmesh_core/src/surface.rs` (CHARTER line): the body read (support check, dihedral and corner checks), the 3D
  field (sources: far field, faces by Name, per_quarter_turn on cylinders and circles, restart point sources in a
  grid), edge chains, face domains (plane / unrolled cylinder) as `Loops` + `Pieces`, the cdt calls and the chain
  reconciliation, lift to 3D.
- NEW `volmesh_core/src/general.rs` (CHARTER line): rounds, protection, interior points, conformity by tie groups,
  parity, quality pass, T10 and names, estimate, stats.
- `volmesh_core/src/cdt.rs`: one `Size::Point` arm in the enum and in `bad` (nothing else).
- `volmesh_core/src/size.rs`: the three factored fns, Field's methods calling them (same arithmetic).
- `volmesh_core/tests/refuse.rs`: `not_swept_names_the_fillet_face_and_the_boolean_edge` keeps its name; its asserts
  change to the brief's rule (the plain bar still takes the swept road; the filleted bar, the bar minus a hole and the
  longer bar now take the GENERAL road and mesh; `NotSwept` stays in the enum for `check_ops`' own report). This is the
  one existing test whose content the brief's `mesh_body chooses` changes; named in the hand-back.
- NEW tests (volmesh_core): `general.rs` (fixtures a-i geometry), `general_refuse.rs`, `general_budget.rs` (ONE test,
  counting allocator), `general_cost.rs` (ONE test, counting allocator: wall and peak bytes per fixture), `del3.rs`
  (Delaunay property on random and degenerate sets: every circumsphere empty by exact insphere, cube lattice ties,
  determinism).
- NEW tests (fea_core, test files only): `general_cantilever.rs` (a), `general_kirsch.rs` (b), `general_bracket.rs` (c).
- geom_core (grant): predicates.rs `insphere`, lib.rs re-export, tests/insphere.rs.
- README row, LEDGER row SR1341 at the end, vug.md §1 clause, evidence dir docs/dev/evidence/wave36-seat/vugvolgeneral/.

## The tests (closed forms in comments; tolerances measured then pinned; every table one go-red)

For EVERY general mesh: conformity (tests/common `conformity`: interior faces twice, boundary once = the tagged
set), every corner tetrahedron positive by exact orient3d, Jacobian at corners + TET4 + TET11 points (jacobian.rs's
independent det J), the dihedral band (measured, pinned), every boundary triangle's Name and Id resolve to one face of
the body and its six nodes within 1e-9 of that surface, SHARP FEATURES: every brep vertex is a mesh node (bit-equal
position) and every brep edge's mesh-edge chain covers it (the boundary edges whose both ends lie on the edge curve
within 1e-12 sum to its length / arc), per-Name areas against brep_core's per-face areas (t6_area summed; flat faces
exact to 1e-12, cylinder faces at the measured O(h^4) rate), volume vs `properties` (exact on planar bodies, the
measured rate on curved), determinism (FNV digest twice equal), size conformance (edge / h(mid) band printed, pinned).

(a) box 100x10x10 = the cantilever bar: general vs swept table (volume, face areas, elements, quality) and in fea_core
the cantilever on BOTH meshes vs Timoshenko (0.20156 mm) within SR1333's bands (T10 tip within 1 % at the finest).
(b) plate 40x30x10 minus r 5 through: V = 12000 - 250 pi, hole-wall nodes on r = 5 (pinned), top face area 1200 - 25 pi
(its arcs are parabolic: the closed form of tests/common `quadratic_area` per piece), per_quarter_turn convergence
rate. The Kirsch study: the BOOLEAN quarter plate above (SR1336's geometry; rollers on x = 0, y = 0, z = 0, the force on
x = 100, kirsch_graded.rs's set-up), graded per_quarter_turn 4 / 8 / 16; Kt against Heywood 3.0322 and SR1336's pinned 3.0846, DOF and bytes beside the swept graded mesh.
(c) L bracket: the re-entrant edges' chains present; fea_core study (root face fixed, tip force): runs, `free_modes`
empty, balance, worst point and `on_support` / the ZZ estimator's largest eta_e location printed (singular-suspect at
the re-entrant edge or not: reported as found).
(d) box ∪ boss; (e) filleted edge (the blend's nodes on r 3, V closed form); (f) blind round and square pockets;
(g) two disjoint boxes -> `MultipleSolids { solids: 2 }`; (h) 40x30x0.5 plate at h 5: meshes (the protection refines
across the wall) and fea_core `coarse` is printed (flags or not, reported); (i) every SR1329 swept fixture on the
general road beside the swept road (bar, quarter plate, annulus, wall revolved, shaft revolved: volume, areas, element
count, quality table); the hemisphere and the kite refuse `UnsupportedSurface` (sphere, cone) by name.
Refusals (general_refuse.rs): each new variant reached by a real body (a cone face, a sphere, an acute edge (a wedge
extruded with a 45 degree corner), MeshTooCoarse at a coarse h on a hole, TooLarge from the estimate with the peak
below budget x size_of [u32; 10] in its own binary, bad params).
Go-red per new table (logged .txt, file restored byte-identical by sha256). Every suite run three times at the
default thread count.

## Guards

Before / after: the 259 baseline names identical apart from the added tests and the one refuse.rs test whose content
changes (name kept); uniform_identity's 28 digests unchanged; `cargo check -p volmesh_core --no-default-features` rc 0
with a go-red; `./arroyo gates` before the commit (deps the known red); ledger-check RED count before / after;
Cargo.lock as cargo writes it (expected unchanged: no new dependency). Owed (not this arc): VOLMESH-SLIVER,
VOLMESH-GENERAL-QUADRIC (cone by unrolling; sphere / torus), VOLMESH-SHARP (acute edges), FEA-ADAPT, VOLMESH-AXIS-GRADE.

## For the next arc in the lane

F4 (FACE-STUDY) calls `mesh_body` on the replayed solid and gets a `BodyMesh` either way; the refusal names a brep
`Id` / point a face can highlight. VOLMESH-GENERAL-QUADRIC extends `surface.rs`'s face domains (a cone unrolls to a
sector) and needs `point_in_solid` for cones from brep_core (lane M).
