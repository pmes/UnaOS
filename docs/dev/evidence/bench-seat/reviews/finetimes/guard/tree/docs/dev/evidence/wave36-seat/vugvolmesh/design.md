ALIGN: (arc VUGVOLMESH, plan A4 VOLMESH-SWEEP, LEDGER SR1329; cut 99a98dab6 on exec-rmbp-vugvolmesh)
(a) CODEX handler: Vug (docs/CODEX.md:45, "3D ... CAD viewing, editing, and CAM/Slicing", The Sculptor). This arc serves
    Peter's 2026-12-03 request ("materials analysis so that designs can be tested in software"): the volume mesh is the
    first half of analysis (plan section 3.4); the solver is fea_core (A3/A5), not here.
(b) BP-shape-2 (docs/dev/blueprint/shape.md:14) / BP-handlers-4 (handlers.md:16) / R104: the capability lives in ONE new
    no_std + alloc core, `unaos/libs/cad/volmesh_core` (forbid(unsafe_code); geom_core, sketch_core, brep_core, libm by
    path, default-features = false, the brep_core manifest shape). Its two callers are the host face `vessels/vug-view`
    and the UnaOS ring-3 face `unaos/crates/user-vug`, BOTH through `vugface_core` (RD-1; arcs F1 / F2 / F4). Neither face
    links it in this arc (plan 2.0: until F1 lands an arc lands core work with host cargo test as its witness and adds
    nothing to a face). The face core will call, identically for both faces:
      - `volmesh_core::mesh_body(&body, &Sweep, &MeshParams, Tol) -> Result<SweptMesh, Refusal>` with the body doc_core
        replayed for the study's feature (or `mesh_sweep(&Sweep, ..)` when it has only the statement);
      - `SweptMesh::stats() -> Stats` and `impl Display for Stats` -> both faces show ONE line in the study panel:
        `mesh: <n> nodes (<c> corners), <e> T10, min 2D angle <a> deg, min dihedral <d> deg, volume <v> mm3 (body <v0>)`;
      - `SweptMesh.mesh.boundary` (6-node triangles, each with the brep face `Name` / `Id` it lies on) -> both faces draw
        the mesh overlay through mesh_core's f32 seam (BP-vug-1) and pick a face for a support or load by its Name;
      - a `Refusal` is shown by name at what it names (NotSwept at the fillet / boolean face Id, MeshTooCoarse at the
        sketch entity of the hole, TooLarge with its count), never as a colour.
    fea_core (A5) is the other caller: it reads `VolMesh` (nodes, T10 connectivity in the stated node order, boundary
    Names). Lines outside the core, each non-behavioural: the root `Cargo.toml` member line, `Cargo.lock` (as cargo
    writes it), the `unaos/libs/cad/README.md` row, the `docs/dev/LEDGER.md` row, `docs/dev/evidence/wave36-seat/vugvolmesh/`.
    No kernel file, no unaos/crates file, no vessels / handlers file.
(c) Rows kept, each checked against this diff:
    - BP-shape-2: one core under unaos/libs/cad, root-workspace member like its siblings, not in unaos/Cargo.toml. KEPT.
    - BP-handlers-4: no capability in a face; the faces' future calls named in (b). KEPT.
    - BP-vug-1: every coordinate f64 (Vec2 / Vec3 of geom_core); no f32 anywhere in the crate. KEPT.
    - BP-vug-2: every comparison that needs an epsilon takes the caller's `geom_core::Tol` (closure, axis test, surface
      match, refusal thresholds); the crate defines no epsilon. Two pinned modelling constants are NOT tolerances and
      are named as such: MIN_ANGLE_DEG = 20 (the refinement's quality bound) and MAX_ARC_STEP = pi/4 (the largest arc a
      curved element edge may span). Encroachment and quality tests are float measures that only choose WHERE to refine;
      every topological decision (point location, cavity, orientation of every 2D and 3D element) is geom_core's exact
      orient2d / incircle / orient3d, and `Predicate::Uncertain` refuses `Undecidable`. KEPT.
    - BP-vug-4: pure: values in, a validated value or a named Refusal out; no I/O, clock, global state; `alloc` only;
      `std` feature is the seam only (sibling spelling). Deterministic: Vec and BTreeMap only, no hash order. KEPT.
    - BP-vug-3 / -5 / -6 / -7: not touched (no Make, no scan, no format, no proposal). KEPT (untouched).
    - BP-shape-4 (subsystem names): names are mesh / sweep / profile words, no board. KEPT.
    - BP-shape-10 (deps): no new third-party crate; libm 0.2 (0.2.16 in Cargo.lock, already the siblings'). KEPT.
    - BP-shape-11 (licence): SPDX LGPL-3.0-or-later, the cad siblings' licence. KEPT.
    - blueprint sheet vug.md: NO new invariant (the crate obeys BP-vug-1/2/4 as written), so NO sheet edit; the README row
      carries the crate. Blueprint line: `blueprint: shape,vug kept=BP-shape-2,BP-shape-4,BP-shape-10,BP-shape-11,
      BP-handlers-4,BP-vug-1,BP-vug-2,BP-vug-3,BP-vug-4,BP-vug-5,BP-vug-6,BP-vug-7 changed=none`.
(d) LAWS: section 3 (one arc, commit only on my branch, never stash / rewrite / push; ledgers SR row at the table end;
    licence; deps "built in UnaOS"), section 4 (Opus executor; builds and proves its own fixture, no battery), section 5
    (verification from execution: every claim a host test against a named closed-form reference, go-red by mutation per
    table; `cmd > log 2>&1; echo rc=$?`, never a pipe on a verdict), section 8 / R131 (this design before code).

MEASUREMENT AT THE CUT (99a98dab6)
- geom_core/src/predicates.rs: `orient2d` :67, `orient3d` :95, `incircle` :132 all exist (Shewchuk stage A + exact
  expansion, `Predicate::Uncertain(Unsure)` :38). No predicate is missing: predicates.rs is NOT touched.
- geom_core: `Tol` tol.rs:18 (DEFAULT 1e-6 mm / 1e-9 rad), `Vec2` / `Vec3` vec.rs, `Arc2` prim.rs:165, `area`
  polygon.rs:8, `line_circle2` / `circle_circle2` intersect.rs:284 / :249 (read only; intersect.rs and linalg.rs untouched).
- sketch_core/src/profile.rs: `Profile { outer: Loop, holes: Vec<Loop> }` :117, `Loop { edges, area }` :90,
  `Edge::{Line{from,to,src}, Arc{arc,src}}` :22 (signed sweep; `src: EntityId`), `profiles()` :136 (outer CCW, holes CW,
  loops assumed not to cross: "VUG-SKETCH-SPLINE owes the detection" :8-9 -> volmesh refuses a crossing itself).
- brep_core (read only): `extrude` build.rs:174, `revolve` :296; names minted `nm(op, role, li, j)` :167-169: caps
  `(Extrude|Revolve, CapStart|CapEnd, 0, 0)`, sides `(op, Side, li, j)` with li = loop index (0 outer, then holes in
  Profile order, `loops_of` :113) and j = segment index AFTER the reversal brep applies (extrude when dir.z < 0, :212-221;
  revolve when ex x ey < 0, :385-388): j' = n-1-j. Revolve axis segments sweep no face (:443-445); on-axis vertices are
  shared (:421); `ProfileCrossesAxis`, `Unsupported("arc touching the axis inside its sweep")` :404. `Name { op, role, a,
  b }` topo.rs:63 (no source yet: RD-2 / M2 owed); `Brep.faces[i].name / .id / .surface` pub; `Surface::distance`
  surface.rs:109; `properties(&Brep, Tol).volume` mass.rs:183; `area(&Brep)` :210; `fillet` fillet.rs:80; `difference`
  bool.rs:60; `OpKind::{Extrude, Revolve, Boolean, Import, Fillet, Chamfer}` topo.rs:23.
- Every brep_core pub fn this arc needs exists; brep_core/src is not touched.
- Baseline at the cut (`cargo test --offline --locked --no-fail-fast -p geom_core -p sketch_core -p mesh_core -p brep_core`):
  rc 0, 24 binaries, 133 passed / 0 failed / 0 ignored (28 + 20 + 30 + 55, the plan's numbers); name list kept in scratch.

THE MECHANISM EXTENDED (and what is NOT duplicated)
- Profile: sketch_core's `Profile` is the input, read as is (no conversion type copied from brep_core's private Seg2).
- Geometry and predicates: geom_core's Vec2 / Vec3 / Arc2 / orient2d / incircle / orient3d / line_circle2 /
  circle_circle2 / segment_segment2; no private predicate, no private vector.
- The body: brep_core's `extrude` / `revolve` are REPLAYED with the same arguments; the mesh's names are the replayed
  faces' own `Name`s (copied from `Brep.faces`, matched by op / role / a / b fields, so M2's added source field rides
  along unchanged), the reference volume is brep_core's `properties`, the face check is brep_core's `Surface::distance`.
- The one thing volmesh computes that brep_core also computes privately: the 2D -> 3D sweep map (extrude: frame.at +
  dir * s; revolve: the meridian frame of build.rs:384-396). brep_core exposes no pub map; volmesh writes the map once in
  `sweep.rs` and EVERY boundary node (corner and mid) is checked onto the replayed brep face's surface with
  `Surface::distance <= Tol.lin`, so a divergence refuses `Untagged`, never mis-tags.
- NOT built here: the general mesher (A8), any solver or linalg (A2 / A3 own them), any doc_core statement, any face.

FILES AND THE SHAPE OF EACH CHANGE
- NEW unaos/libs/cad/volmesh_core/Cargo.toml: brep_core's manifest shape (geom_core, sketch_core, brep_core, libm by path,
  default-features = false; `std` feature = the seam only).
- NEW src/lib.rs: CHARTER line (Vug, shared-core), `#![no_std] #![forbid(unsafe_code)]`, the public types and fns below.
- NEW src/profile.rs: validation of a Profile and the initial boundary pieces at h.
- NEW src/cdt.rs: 2D constrained Delaunay + Ruppert refinement (triangle arena with neighbours, Bowyer-Watson cavities).
- NEW src/sweep.rs: layers, the 2D -> 3D map, prisms -> tetrahedra by the diagonal rule, axis collapse, the seam.
- NEW src/quadratic.rs: T10 mid-edge nodes, the quadrature rule, element volume, the Jacobian check.
- NEW src/tag.rs: boundary faces from the element faces, Name by construction, matched on the replayed brep; NotSwept.
- NEW src/stats.rs: Stats and its Display line.
- NEW tests/plane.rs, tests/sweep.rs, tests/quadratic.rs, tests/refuse.rs (+ tests/common/mod.rs fixtures).
- Cargo.toml (root): one member line beside the cad siblings. Cargo.lock: as cargo writes it.
- unaos/libs/cad/README.md: one row. docs/dev/LEDGER.md: one SR1329 row at the END of the table (7 cells, owner
  `rmbp (Vug)`, status `fixed-unflown — ...`). docs/dev/evidence/wave36-seat/vugvolmesh/: design.md, the cargo / gates /
  ledger-check logs as .txt, the go-red logs.

PUBLIC API (signatures as they will land)
  pub const MIN_ANGLE_DEG: f64 = 20.0;            // Ruppert bound (theory: terminates below 20.7 deg for input angles >= 60 deg)
  pub const MAX_ARC_STEP: f64 = FRAC_PI_4;         // a curved element edge spans at most 45 deg of its circle
  pub const MIN_CORNER_DEG: f64 = 60.0;            // smaller input corners refuse SharpCorner (owed VOLMESH-SHARP)
  pub struct MeshParams { pub h: f64, pub max_elements: u64 }
  pub enum Sweep<'a> {
      Extrude { profile: &'a Profile, frame: Frame, dir: Vec3, length: f64 },
      Revolve { profile: &'a Profile, frame: Frame, axis_o: Vec2, axis_d: Vec2, angle: f64 },
  }
  pub fn triangulate(profile: &Profile, h: f64, max_triangles: u64, tol: Tol) -> Result<Tri2, Refusal>;
  pub fn mesh_sweep(sweep: &Sweep, params: &MeshParams, tol: Tol) -> Result<SweptMesh, Refusal>;
  pub fn mesh_body(body: &Brep, sweep: &Sweep, params: &MeshParams, tol: Tol) -> Result<SweptMesh, Refusal>;
  pub struct Tri2 { pub nodes: Vec<Vec2>, pub tris: Vec<[u32; 3]>, pub boundary: Vec<BoundaryEdge2>, pub min_angle_deg: f64 }
  pub struct BoundaryEdge2 { pub a: u32, pub b: u32, pub loop_: u32, pub segment: u32, pub src: EntityId, pub t0: f64, pub t1: f64, pub mid: Vec2 }
  pub struct VolMesh { pub nodes: Vec<Vec3>, pub corners: u32, pub tets: Vec<[u32; 10]>, pub boundary: Vec<BoundaryTri> }
  pub struct BoundaryTri { pub nodes: [u32; 6], pub element: u32, pub name: Name, pub face: Id, pub src: Option<EntityId> }
  pub struct SweptMesh { pub mesh: VolMesh, pub plane: Tri2, pub body: Brep }
  impl SweptMesh { pub fn stats(&self) -> Stats }
  pub struct Stats { pub nodes: u32, pub corners: u32, pub elements: u32, pub boundary: u32, pub min_angle_2d_deg: f64,
                     pub min_dihedral_deg: f64, pub max_dihedral_deg: f64, pub volume: f64, pub volume_linear: f64, pub body_volume: f64 }
  impl core::fmt::Display for Stats
  pub fn t10_volume(x: &[Vec3; 10]) -> f64;                       // exact for the quadratic map (det J is cubic)
  pub fn t10_check(element: u32, x: &[Vec3; 10]) -> Result<f64, Refusal>;  // det J > 0 at every listed point, else ElementInverted
  pub fn t6_area(x: &[Vec3; 6]) -> f64;                           // 6-node triangle area by the triangle conical rule
  pub mod rule { pub fn tet_points() -> [([f64; 4], f64); 27]; pub fn tri_points() -> ... }
  Node order (VTK / Abaqus C3D10): corners 0..3, mids 4:(0,1) 5:(1,2) 6:(2,0) 7:(0,3) 8:(1,3) 9:(2,3); boundary 6-node
  triangle corners 0..2 counter-clockwise seen from outside, mids 3:(0,1) 4:(1,2) 5:(2,0). VolMesh.nodes holds the corner
  nodes first (0..corners), then the mid-edge nodes.

REFUSALS (pub enum Refusal; every one names what and where)
  BadParam(&'static str)                          h / length / angle / budget not finite or not positive
  EmptyProfile                                    no edge in a loop
  OpenLoop { loop_, segment, gap }                segment's end is not the next segment's start within Tol.lin
  DegenerateSegment { loop_, segment }            a line shorter than Tol.lin, an arc of radius or sweep <= Tol
  Orientation { loop_ }                           outer not CCW or a hole not CW (exact loop area)
  SelfIntersection { a: (loop_, segment), b: (loop_, segment) }   two curves of the profile cross or touch (not at the
                                                  shared end of consecutive segments): line/line exact orient2d,
                                                  line/arc and arc/arc by geom_core line_circle2 / circle_circle2 + Arc2 range
  HoleOutside { hole }                            a hole not inside the outer loop, or inside another hole
  SharpCorner { loop_, vertex, degrees }          an input corner below MIN_CORNER_DEG (Ruppert does not terminate there)
  MeshTooCoarse { entity: Entity, h, max_h }      at h a curved entity would get element edges over MAX_ARC_STEP:
                                                  Entity::Segment { loop_, segment, src: EntityId } (an arc / hole) or
                                                  Entity::Sweep (the revolve's largest circle); max_h is the largest h that passes
  Crowded { a: (loop_, segment), b: (loop_, segment) }   at h the chord pieces of two curves cross (features closer
                                                  than the arc's sagitta), or an arc midpoint lands past another boundary
  TooLarge { elements, budget }                   checked BEFORE allocating from the estimate
                                                  3 * layers * ceil(area / (sqrt(3)/4 h^2)); re-checked as the
                                                  refinement grows (the count reached, the arena never grows past it)
  Undecidable                                     an exact predicate returned Uncertain
  ElementInverted { element }                     a T10's det J <= 0 at a listed point (or a T4 orient3d <= 0)
  NotSwept { id: Id, op: OpKind }                 mesh_body: the body has an entity not made by this sweep (a fillet /
                                                  chamfer / boolean / import entity, or a face name the replay lacks)
  Untagged { triangle }                           a boundary triangle whose Name has no unique face on the replay, or a
                                                  node off that face's surface by more than Tol.lin
  Brep(brep_core::Refusal)                        the replay's own refusal (ObliqueArc, ProfileCrossesAxis,
                                                  Unsupported("arc touching the axis inside its sweep"), ...)

ALGORITHM, PART BY PART
(1) 2D quality triangulation (`triangulate`; profile.rs + cdt.rs).
  Validate in this order: params, loops non-empty, closure, degenerate segments, corners (angle between the incoming
  end tangent and outgoing start tangent, material on the left: interior = pi - turn), self-intersection, orientation,
  hole containment. Initial pieces: a line in ceil(L / h) equal parameter steps, an arc in k = ceil(r |phi| / h) equal
  ANGLE steps; if |phi| / k > MAX_ARC_STEP: MeshTooCoarse naming the arc's EntityId (so h > r pi / 4 refuses a full hole).
  Every boundary node is computed ON its curve (line: from + (to - from) t; arc: centre + r (cos t, sin t), sketch_core's
  formula). Crowded if any two initial chord pieces cross (exact orient2d, bounding-box prefilter).
  Delaunay: a triangle arena (`[u32; 3]` vertices CCW, `[u32; 3]` neighbours, per-edge subsegment index), a super
  triangle 20 x the bounding box, Bowyer-Watson insertion (cavity = triangles whose circumcircle strictly contains p by
  exact incircle, grown from the containing triangle by a deterministic visibility walk on exact orient2d, never across
  a constrained edge; every fan triangle checked positive by orient2d or Undecidable). Phase A (conforming): all
  boundary nodes inserted in loop order; a piece that is not an edge is split at its curve midpoint (arc: the angular
  midpoint, on the circle) until every piece is an edge; then all pieces are marked constrained and every triangle gets
  inside / outside by parity (BFS from the super triangle, +1 per constrained edge crossed; odd = material). Phase B
  (Ruppert): a subsegment is encroached when the apex of its inside triangle lies strictly in its diametral circle
  ((a - p).(b - p) < 0); a triangle is bad when its smallest angle < MIN_ANGLE_DEG or its circumradius > h / sqrt(3)
  (an equilateral of edge h). Encroached subsegments are split first (FIFO); for a bad triangle its circumcentre c is
  located by the walk from it: blocked by a constrained edge -> split that subsegment; else if c is strictly inside the
  diametral circle of a constrained edge of its cavity -> split those; else insert c. A split unmarks the subsegment,
  inserts its curve midpoint, re-marks the two halves (Crowded if a half is not an edge). New triangles take inside =
  neighbour across their cavity-boundary edge XOR that edge constrained. Output: the inside triangles, vertices
  renumbered in first-use order, each boundary edge with its loop, segment, source EntityId, curve range and curve
  midpoint. Determinism: FIFO queues of arena indices, fixed edge order in walks, no hashing.
(2) Sweep (sweep.rs). Layers: extrude n = ceil(length / h); revolve m = ceil(rho_max alpha / h) and MeshTooCoarse
  (Entity::Sweep) if alpha / m > MAX_ARC_STEP. A global corner node is (2D node, layer); a revolve node with rho <= Tol.lin
  is ONE axis node for every layer; a full 360 revolve has layer m == layer 0 (the seam closed). Map: extrude
  frame.at(x, y, 0) + dir_unit * (length k / n); revolve a3 + rho (p3 cos th + q3 sin th) + d3 z in brep's meridian frame.
  THE DIAGONAL RULE: each lateral quad between 2D nodes p, q and layers k, k+1 is cut by the diagonal from
  (min(p, q), k) to (max(p, q), k+1) (min / max of the 2D node numbers). With a triangle's 2D nodes sorted i < j < l the
  prism is the three tetrahedra {i_k j_k l_k l_k+1}, {i_k j_k j_k+1 l_k+1}, {i_k i_k+1 j_k+1 l_k+1}; two prisms sharing a
  quad compute the same diagonal from the same two numbers, so they agree, and layer k+1's bottom is layer k's top
  unsplit. A tetrahedron with a repeated node (an axis node in both layers) is dropped: one axis node leaves the pyramid
  over its quad cut by the same diagonal (two tetrahedra), two leave one tetrahedron. Each tetrahedron is ordered
  positive by exact orient3d on its corners (nodes 0, 1 swapped when negative; zero -> ElementInverted).
(3) T10 (quadratic.rs). One mid node per tet edge, keyed (min, max) in a BTreeMap. Its position is the sweep map at the
  edge's PARAMETRIC midpoint: the 2D midpoint is the curve midpoint when the two 2D nodes are a boundary edge on an arc
  (else the chord midpoint), the layer coordinate the mean of the two layers (an axis node takes the other node's layer).
  So a mid node on a profile arc lies on the true cylinder / torus / sphere, a circumferential mid node of a revolve on
  its true circle, every mid node on a plane or cone stays on it, and interior mid nodes follow the same map. Check:
  det J > 0 at the 27 points of the tetrahedron rule below and at the 4 corners, else ElementInverted { element }.
  Volume: sum of w_q det J_q over the same rule; det J of a quadratic tetrahedron is a cubic polynomial and the rule is
  exact to degree 5, so each element's volume is exact for its quadratic map.
  The rule: Stroud's conical product (Stroud 1971, "Approximate Calculation of Multiple Integrals", the T_n:2m-1 collapsed
  Gauss product): 3-point Gauss-Legendre in each collapsed direction (nodes 0, +-sqrt(3/5), weights 8/9, 5/9) mapped by
  the Duffy collapse, 27 positive weights summing to 1/6; for triangles the 3 x 3 = 9-point analogue (weights sum 1/2).
  The test pins its exactness by every monomial of degree <= 5 against the Dirichlet integral
  int L1^a L2^b L3^c L4^d dV = a! b! c! d! 3! V / (a+b+c+d+3)! (and the 2D analogue).
(4) Tags (tag.rs). The element faces are counted (BTreeMap on the sorted corner triple); a face used once is a boundary
  face, oriented outward (orient3d(a, b, c, d) > 0 with d the element's fourth corner), mids carried. Its Name by
  construction: every corner at layer 0 -> CapStart, every corner at the top layer -> CapEnd (extrude, partial revolve;
  axis nodes ignored), else its two distinct 2D nodes are a boundary edge of loop li, segment j -> (op, Side, li, j') with
  j' = n-1-j when brep reverses that loop (rule measured above). Then the replayed brep: exactly one face whose name has
  that op / role / a / b, and all six nodes within Tol.lin of its surface, else Untagged. The BoundaryTri stores the
  face's own Name and Id and the segment's sketch EntityId. When M2 (RD-2) lands, Name gains its source: volmesh still
  matches on op / role / a / b and copies the face's full Name, so the source arrives in the mesh with no change here;
  matching by the source instead of the segment index becomes a one-line change then.
  `mesh_body`: every vertex, edge and face of `body` must carry the sweep's OpKind (else NotSwept { id, op } naming the
  first in arena order: a fillet face, a chamfer face, a boolean section edge) and its face name list must equal the
  replay's (else NotSwept naming the first face the replay lacks); then mesh_sweep.
(5) Stats (stats.rs): nodes, corners, elements, boundary triangles, min 2D angle (from Tri2), min / max dihedral angle of
  the corner tetrahedra (from the face normals), volume (T10, curved), volume_linear (corner T4s), body_volume
  (brep_core properties of the replay). Display prints the one line in (b).
Order inside mesh_sweep: params -> validate profile -> TooLarge estimate (no allocation yet) -> brep replay (its
refusals first) -> triangulate -> sweep -> T10 + check -> tag + match -> stats.

TESTS (host; each reference named in the test's comment with the tolerance MET, measured then pinned)
- tests/quadratic.rs: the 27-point and 9-point rules integrate every monomial of degree <= 5 to the Dirichlet closed form
  (measured, pinned ~1e-15); a straight T10's volume equals its T4's (|a b c| / 6); a T10 with a mid node pushed through
  the opposite face refuses ElementInverted { element } naming the index; t6_area of a planar straight triangle equals
  the shoelace area.
- tests/plane.rs: rectangle, plate with hole, slot (lines + tangent arcs): min 2D angle >= 20 deg (measured value
  printed and pinned); every boundary node on its curve (distance to the circle <= 1e-12 r); linear triangle areas sum to
  the chord polygon's exact area and the 6-node areas to the closed form "loop area minus per-piece (circular segment
  r^2 (phi - sin phi)/2 minus parabolic segment (2/3) c s)" to 1e-12 relative; same input twice -> identical bits.
- tests/sweep.rs, the four benchmark fixtures the analysis arcs will use: cantilever bar (100 x 10 x 10 extrude), plate
  with a central hole (the plan's quarter model: 100 x 100 with an r 10 quarter hole, thickness 2), thick-walled
  cylinder (r_i 10, r_o 20: as a revolve AND as an extruded annulus), stepped shaft by a full revolve (radii 10 / 6).
  For each:
  * volume: straight profiles (the bar): T10 and T4 volume = brep_core properties volume to 1e-12 relative (measured,
    pinned). Curved: the closed-form volume of the QUADRATIC geometry, derived in the test's comment: an extruded arc
    piece leaves the parabola through its ends and midpoint (each element's cross-section depends on one barycentric
    coordinate), so V_mesh = L (A_exact -+ sum over arc pieces (circular segment - parabolic segment)); a revolve of
    axis-parallel / axis-normal segments leaves at every z the parabolic m-gon, area m (R^2 sin(dth)/2 + (2/3) 2R
    sin(dth/2) R (1 - cos(dth/2))) -> V_mesh closed form; asserted to 1e-12 relative (measured, pinned). The error
    against brep_core's exact volume printed per h for h, h/2, h/4 (h chosen so piece and layer counts double) and the
    observed rate asserted >= 3.5 (theory 4: the segment deficit is r^2 phi^5 / 960 per piece).
  * conformity: every element face counted by the TEST's own face map: interior faces exactly twice, the once-used faces
    exactly the set of `mesh.boundary` triangles; every corner T4 positive by orient3d; every T10 t10_check Ok.
  * names: every boundary triangle's Name resolves to exactly one face of `brep_core::extrude/revolve` replayed in the
    test; the tagged triangles of each face sum (t6_area) to that face's closed-form area: planar faces to the
    parabolic closed form at 1e-12, curved faces within the measured quadrature + geometry bound (printed per h,
    converging to 2 pi r L etc. at rate >= 3.5); the sum over all faces against brep_core `area`.
  * stats line printed per fixture and h; min dihedral printed and pinned at its measured floor.
  * determinism: each fixture meshed twice, nodes compared by to_bits, connectivity and names equal.
- tests/refuse.rs: OpenLoop (a gap), SelfIntersection (bow-tie), Orientation (CW outer), HoleOutside, SharpCorner (30 deg
  triangle), MeshTooCoarse naming the hole's EntityId (plate hole at h > r pi / 4) and Entity::Sweep, TooLarge with its
  count on a 1e-4 h (returns at once: no allocation of the estimate), BadParam on h = 0 / NaN, Brep(ProfileCrossesAxis)
  and Brep(Unsupported("arc touching the axis inside its sweep")) through mesh_sweep, an axis-touching profile HANDLED
  (a triangle with one vertex on the axis, and the shaft whose side is the axis: conformity + closed-form volume),
  NotSwept naming the fillet face (brep_core::fillet of the bar's edge) and the boolean section edge (bar minus a
  through cylinder by brep_core::difference), ElementInverted through t10_check.
- Go-red: one mutation per test file (four tables), each logged .txt with the file restored byte-identical by sha256.
- Guards: before = 133 / 0 (geom, sketch, mesh, brep); after: those 133 names identical plus volmesh_core's;
  `cargo check -p volmesh_core --no-default-features` rc 0 and a go-red (a `std::` path inserted, refused, restored);
  `./arroyo gates` before the commit (deps the known red; every red row named with its first line); ledger-check RED
  count before and after (the row adds none).

WHAT THE NEXT ARC IN THE LANE NEEDS (A5 FEA-STATIC, A6 FEA-ESTIMATE)
VolMesh in the stated node order; boundary triangles by brep Name for supports and loads; the element volume / Jacobian
rule (`rule`, `t10_check`); MeshTooCoarse's meaning (curved edges <= 45 deg); A6's "thinner than two elements" refusal is
fea_core's, not this crate's. Owed and named: VOLMESH-SHARP (input corners < 60 deg by concentric shells),
VOLMESH-GENERAL (A8, any validated body), VOLMESH-NAMES-SOURCE (match by M2's source).
