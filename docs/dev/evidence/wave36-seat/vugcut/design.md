vugcut DESIGN (SR1558 CUT-CURVED; SR1559 build; SR1560/SR1561 short), cut c10bb09fd, tree clean, no product code yet

ALIGN:
(a) CODEX §2 Vug (3D): "CAD viewing, editing, and CAM/Slicing"; Peter: "the core of the CAD software to make models".
(b) BP-shape-2 / BP-handlers-4 / R104 / BP-vug-4: the cut lives in ONE no_std core, brep_core (bool, mass, tess,
    classify); step_core (no_std) reads it back; doc_core replays it with NO new word (`extrude .. as=cut into=`).
    Callers: vessels/vug-view (host face: vugface_core + doc_core + brep_core) and unaos/crates/user-vug (the UnaOS face;
    links no cad core at this cut, vug.md F2, unchanged). Nothing lands outside a core; the screen's cut tool is unchanged
    (it stops being refused).
(c) Kept, checked against the diff: BP-vug-1 (f64), BP-vug-2 (every new comparison takes the caller's Tol; no epsilon),
    BP-vug-4 (pure), BP-vug-6 (STEP AP214 by step_core's own writer/reader), BP-shape-2, BP-handlers-4. No BP row
    changes; vug.md rows edited in place (VUG-BREP-2's "partial cut" owed clause -> BUILT by SR1559, CUT-CURVED in
    VUG-BREP-1's row), sheet stays 52 lines.
(d) LAWS §3 (blueprint gate, ledger SR1558-1559 rows), §4, §5 (go-red by mutation, exact pins, a check that can fire).

MEASURED IN THE CODE (why each is refused, at c10bb09fd):
- Keyway (closed or run-out), slot, flat ending part way: brep_core bool.rs `split_cylinder` (:1389) splits a cylinder
  face ONLY by full-span iso sections into its uv grid. The keyway's side planes (y = +-2, parallel to the axis) meet
  the r 12 cylinder in generator LINES, its end planes (x = 5, 25, perpendicular) in coaxial CIRCLES: both closed form
  already (surface::intersect plane/cylinder). The sections on the face are a line of v-span 5..25 (not 0..30) ->
  :1428, and arcs of u-span 2 asin(2/12) (not the face's 2 pi) -> :1412, both `Unsupported("partial cut across a curved
  face")`. Underneath: a curved face IS its uv box (topo.rs Face::uv doc; mass.rs `curved`, tess.rs grid, classify.rs
  `in_box`, step_core read.rs `uv_box` all read only the box), so a hole or notch in one has no representation.
- Round-end keyway, cross hole: surface.rs `intersect` (:212) refuses any non-parallel cylinder pair
  `NotClosedForm{Cylinder,Cylinder}`. The curve: axes crossing at angle a with offset d, radii R >= r:
  * d = 0 and R = r: TWO ELLIPSES in the bisector planes (conics; brep_core already has Curve::Ellipse). Closed form.
  * every other case: a quartic space curve of genus 1 (no rational, so no exact NURBS). BUT it has an EXACT explicit
    form: on the small cylinder P(t) = o2 + r e2(t) + s(t) z2, s(t) the root of a s^2 + b(t) s + c(t) = 0
    (a = sin^2 a), s = (-b +- sqrt(b^2 - 4ac)) / 2a, the two signs the two branches. When r + d < R (strictly, by
    Tol.lin) the discriminant is positive for every t: two smooth closed branches, each evaluable to rounding, its
    tangent by formula. No fit, no tolerance, so BP-vug-2 holds with no error bound to carry. When r + d >= R (a hole
    breaking out through the side, or a figure-eight at equality) the branch points make t a bad parameter: refused by
    name. The removed volume is closed form in complete elliptic integrals (k = r/R, crossing axes d = 0, a = 90 deg):
    V = 8R/3 [(R^2 + r^2) E(k) - (R^2 - r^2) K(k)], K and E by the AGM to rounding (r = R: 16/3 R^3, Steinmetz).
  So the cross hole IS exact, but it needs a new curve kind through bool, mass, tess, classify, step (AP214 has no such
  curve: written as an INTERSECTION_CURVE over a B-spline with its stated deviation, read back to the exact kind), AND
  volmesh_core (check_body refuses any edge not a line or circle: UnsupportedCurve), which this arc may not edit.

WHAT I BUILD (SR1559, after PASS): the TRIMMED CYLINDER FACE, rectilinear in uv, so the straight keyway (closed and
run-out), a slot and a flat ending part way are cut, studied and exported. Cross hole + round-end keyway: NOT this arc
(proposed SR1562 below; it needs the volmesh_core curve too).

Representation (no new field, no struct-literal churn): a cylinder face keeps `uv: Some(box)` as the BOUNDING box of its
region; the region is its LOOPS. New brep_core `src/trim.rs` (CHARTER line): `uv_region(b, fi) -> Region` unrolls each
loop to (u, v) (each co-edge an axis line = iso-u, or a coaxial circle of radius r = iso-v, else refused "trimmed
curved face": the cross hole stays refused), walked from the face's u0 by each arc's advance; `Region::Box(uv)` EXACTLY
the stored box when there is one loop and every co-edge lies on the box's sides (every face built today: bit for bit),
else `Region::Cells(Vec<UvBox>)`: the u-slab decomposition (breaks at every vertex u; in each slab the v-intervals by
even-odd over the iso-v pieces), values snapped to the box sides within Tol. A loop winding about the axis without the
seam refuses `Unsupported("a cut region that winds about the axis")`.

- bool (`split_cylinder`): every section full-span -> today's grid road UNCHANGED (bit for bit). Otherwise (partial iso
  lines / arcs) -> the face's pieces in the unrolled plane (U = r (u - u0), v: a line is vertical, an arc horizontal)
  through THE dart arrangement, lifted out of `split_planar` unchanged as `arrange(segs, from, tol)` (split_planar calls
  it; no copy). Darts are local angles, so the seam's two sides need no special case; each cycle's polygon is placed by
  walking its advances (a cycle that does not close in the unrolled plane is the winding refusal); holes by containment
  (tested at q and q +- 2 pi r). Each kept cycle set is a `Sub` with `uv` its bounding box and `trim: true`.
- 6c `merge_pair`: a trimmed sub never merges (stays as two; one new row in the LEFT AS TWO table, owed
  VUG-BREP-MERGE-TRIM). `cosurface` with a trimmed face: `Contact "coincident trimmed cylinder faces"`.
- classify.rs: `FaceGeo::Trimmed { surface, cells, segs }`: a point near a loop piece (curve distance <= Tol.lin) is
  Boundary, else Inside iff inside a cell. bool `sub_holds` and `face_subs` (untouched trimmed face: sample at its first
  cell's centre) use it.
- mass.rs `curved`: the same tensor GL over each cell (a box face is one cell, the same sums in the same order).
- tess.rs: a trimmed face is its cells, each through the existing `strip` road (its sides are straight, so a T-node on
  a slab line is a fan node); each cell corner on an arc becomes a node of that EDGE's sample list (one list per edge,
  read by both faces, so still watertight). Cone / sphere / torus faces stay boxes (`trimmed curved face`).
- Guards by name: fillet ring.rs / chain.rs on a trimmed wall `Unsupported("fillet along a cut cylinder face")`; shell
  `Unsupported("shell of a body with a cut cylinder face")`; motion maps the box as today (loops move with their edges).
- step_core read.rs `uv_box`: a cylinder whose loops are all axis lines / coaxial circles takes the outer loop's
  extent as the box (inner loops and off-box vertices allowed there only); write.rs unchanged (it writes loops).
- volmesh_core: NOT edited. Its `face_dom` already walks every loop of a cylinder in (rho u, v); measured on the result.

CLOSED CHECKS (tests/keyway.rs of -p brep_core; the SR1520 shaft r 12 x 30 + r 8 x 30):
- closed keyway 20 x 4 x 3.5 (z 9.5..13): removed = L A, A = a sqrt(R^2 - a^2) + R^2 asin(a/R) - 2 a zb (a 2, R 12,
  zb 9.5): 195.54 mm3; run-out (x -1..25, L 25): 244.42; flat 30 x 26 x 3 (exists) unchanged; a keyway away from the
  seam and one across it; the mass to 1e-12 relative, centroid and inertia against the prism-minus-segment by formula.
- validate, genus 0, faces (the cylinder stays ONE face, + 5 keyway faces closed / 4 + the notched end disk run-out).
- tessellation watertight (0 boundary loops, Euler 2) at two chords, chord witness.
- a second cut into the keyed face (a second keyway at u + pi): exercises classify Trimmed and split of a trimmed face.
- STEP write -> read: volume to the bit, the face's loops and box (step_core tests).
- names: `[swept revolve l5]` still resolves to the ONE cylinder face (no Ambiguous); new faces `[operand 1 [swept
  extrude k1..k4]]`, `[operand 1 [extrude cap_end ..]]`; a study support on the keyed shaft's l6 face replays.
- mesh + study (doc_core, release #[ignore], figures pinned in evidence): the keyed shaft meshes by the general road
  (or the refusal reported with its figure, volmesh untouched); its peak said `InsideCorner` singular at the keyway's
  bottom edge (270 deg) - the honest answer; a fillet of that edge ends at a three-plane concave corner and is refused
  `CornerNotBlended`, said so.
- doc_core: the SR1520 shaft-keyway-closed / -runout documents replay (were Brep(Unsupported(partial cut ...))).
- vug-view: headless frames of the keyed shaft (frames under docs/dev/evidence/wave36-seat/vugcut/).

REFUSALS LEFT, BY NAME: oblique cut on a curved face (unchanged), a cut region winding about the axis, coincident
trimmed cylinder faces, fillet along / shell of a cut cylinder face, a partial cut of a cone / sphere / torus face
(unchanged), skew cylinders NotClosedForm (unchanged, SR1562).

GO-REDS (each alone, seen red, reverted, byte-checked): Region::Cells collapsed to the box (the keyway volume red); the
arc corner node not added to the edge list (watertight red); the walk's advance sign flipped (the across-seam keyway
red); the trimmed guard dropped from merge_pair (the second keyway's faces red); step read takes the box only (STEP
volume red).

FILES / COMMIT ORDER:
1. brep_core: bool.rs (1,917 lines, over the 1,500 cap) split as a PURE MOVE into src/bool/mod.rs (road, ~1,275),
   src/bool/split.rs (face_subs, split_planar, split_cylinder, cell_loop, ~320), src/bool/regularise.rs (6c, ~390);
   brep_core bool / coincident / merge tests by name. No behaviour change.
2. brep_core TRIM: src/trim.rs (new, ~250), bool/split.rs (+arrange lift, +partial road ~180), bool/regularise.rs
   (guard), bool/mod.rs (cosurface, sub_holds), classify.rs (+40), mass.rs (+10), tess.rs (+110), fillet/ring.rs,
   fillet/chain.rs, shell.rs (guards), tests/keyway.rs (new).
3. step_core: read.rs uv_box; tests/step.rs keyway round trip.
4. doc_core tests/keyway.rs (replay, names, study #[ignore] release), vug-view frames, evidence + for-peter.md, ledger
   rows SR1558/SR1559, vug.md clauses in place. Suites at the last commit as the brief lists, plus step_core whole.

SR1560 VUG-HOLE-FEATURE: `hole <id> on= face=<planar word> at=[x y] d= depth=thru|<mm> [cbore=[D h] | csink=[D deg]]
[std=iso273 M6 fit=medium]` replayed as cuts through THE boolean (doc_core; the ISO 273 table exists); names `[hole h1
bore|cbore|csink]`; the countersink needs a cone face split by a full-span iso circle (split_cylinder's grid road for
cones, small). Cost medium (doc_core + vugface_core key). RECOMMEND: yes, the next arc (the most common feature).
SR1561 FILLET-CHAIN-CHAMFER: chain.rs's road with a chamfer plane per line and a cone frustum per arc (SR519's ring
chamfer), joined on the shared rulings; exact by Pappus; cones mesh (MESH-QUADRIC). Cost small-medium. RECOMMEND: yes,
cheap, after SR1560.
PROPOSED SR1562 CUT-CROSS: the exact two-branch cylinder/cylinder curve above (+ the equal-radius ellipses), the
non-rectilinear trimmed cylinder (trim.rs regions with curved uv boundaries, Green's theorem in uv for mass), the
round-end keyway and the cross hole, the elliptic-integral volume; with a volmesh_core arc for the curve. SR1563: seat's.
