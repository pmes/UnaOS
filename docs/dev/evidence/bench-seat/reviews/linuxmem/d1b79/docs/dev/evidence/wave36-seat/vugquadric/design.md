# VUGQUADRIC (SR1325, plan arc M1) — design

ALIGN:
(a) CODEX handler: Vug (docs/CODEX.md:45, 3D, "CAD viewing, editing, and CAM/Slicing"); CODEX §3 names the geometry kernel
    ("B-Rep and Mesh math") as the shared library every face uses. Seam: shared-core. This arc builds no face behaviour.
(b) ONE core: `unaos/libs/cad/geom_core` (no_std + alloc, forbid(unsafe_code), libm only; Cargo.toml unchanged) gains the
    quadric forms and the closed-form surface/surface table; its one caller in this arc is `unaos/libs/cad/brep_core`
    (geom_core by path), which deletes its private copies and calls geom_core. The two faces reach it only through
    brep_core, never directly:
    - host `vessels/vug-view` (links brep_core + geom_core today, its Cargo.toml) and
    - UnaOS `unaos/crates/user-vug` (links no CAD core at this cut, plan 1.0; F2 links vugface_core -> brep_core -> geom_core).
    The fns each face will call (through vugface_core F1/F2 and doc_core D1, not in this arc): `brep_core::union` /
    `difference` / `intersection` (which call `surface::intersect` -> geom_core's table) and `brep_core::point_in_solid`
    (-> `geom_core::line_cylinder`). What each face will show: the same boolean body or the same named refusal
    (`NotClosedForm { Cone, Torus }`, the new `Undecided { .., why: Tangent }`, `Unsupported("hyperbola section ...")`)
    as a note at the feature, through the existing refusal road (`vessels/vug-view/src/fillet.rs:117` `refusal_note`
    prints the refusal's words); both faces identical because both link the same brep_core. Lines outside the core: NONE.
    No face file, no kernel file, no unaos/crates file, no Cargo.toml / Cargo.lock change (no new crate, no new dep).
(c) Rows kept, each checked against this diff:
    - BP-shape-2 (docs/dev/blueprint/shape.md:14): the closed forms move INTO the one core (geom_core) and brep_core calls
      it; after the arc no closed-form quadric intersection is written in brep_core (grep check in the hand-back).
    - BP-handlers-4 (handlers.md:16): no host-only code; the capability is core-only, linked by both faces via brep_core.
    - BP-vug-1: every new type and fn is f64; no f32 anywhere in the diff.
    - BP-vug-2: every band in the new code is the caller's `Tol` (`tol.lin` for distances, `tol.ang` for angles); no
      literal epsilon (the only literals are mathematical constants and test fixtures).
    - BP-vug-4: pure fns; no I/O, no clock, no global state; `alloc` only for the `Vec` of returned curves; no panic path
      (degenerate input -> `Degenerate`, an undecidable branch -> `Undecided`, an unsupported configuration -> `NotClosedForm`).
    - BP-vug-3, -5, -6, -7: not touched by this diff (no make_core, scan, format or Vein code).
    - BP-shape-4 (subsystem names only), BP-shape-10 (no new dependency): kept.
    - Blueprint invariant NEW: none. So per the brief, docs/dev/blueprint/vug.md is NOT edited. Owed to the seat (named in
      the hand-back): the VUG-GEOM row's "VUG-GEOM-QUADRIC (carried ...)" owed item and the VUG-BREP-2 row's sentence
      "line / cylinder, circle / plane, plane / cylinder and plane / sphere stay private, geom_core has no quadric forms"
      become stale with this commit.
(d) LAWS: §3 (one arc, the blueprint front gate, commit on the executor branch, never stash/push), §4 (the executor
    builds and proves its own fixture, no battery), §5 (verification by execution: every claim a test, go-red by
    mutation, `cmd > log; echo rc`, no pipe on a verdict, counts with their sha), §8 R131 (this design before the cut).

## 1. Measured at the cut (99a98dab6, worktree clean)

Private closed forms brep_core holds (content search of brep_core/src for the curve/surface math):
- `line_cylinder` + `enum LineCyl { None, On, Tangent(f64), Two(f64, f64) }`, `brep_core/src/classify.rs:360-388`,
  pub(crate); callers `classify.rs:460` (ray parity in `Body::locate`) and `bool.rs:217` (`curve_surface`).
- circle / plane, inline in `bool.rs:223-240` (`curve_surface`, the arm `(Curve::Circle, Surface::Plane)`: a cos t + b sin t = c).
- plane / cylinder, `fn plane_cylinder` `surface.rs:191-225` (circle, one or two generator lines, ellipse).
- plane / sphere, inline `surface.rs:158-170` (circle, tangent Point, Empty).
- line / cone (named by the plan): ABSENT at this cut (no fn, no inline arm; `curve_surface` refuses any edge against a
  cone face, `bool.rs:262`). Not moved, not added (no caller in this arc); named owed in the hand-back.
- Already glue over geom_core, NOT a private copy, left as is: plane / plane (`plane_plane`, `surface.rs:148-156`) and
  parallel cylinder / cylinder (`circle_circle2` in the cross-section, `surface.rs:171-186`; it already answers coaxial
  cylinders: `Contained` -> Empty, `Coincident` -> Coincident).
- `surface::intersect` `surface.rs:145`: every other pair `NotClosedForm { a, b }` in rank order (plane 0, cylinder 1,
  sphere 2, cone 3, torus 4) `surface.rs:131-139,187`. Callers: `bool.rs:245` (circle / cylinder via the circle's own
  cylinder), `bool.rs:394` (face pairs). No other crate calls it (content search of unaos/libs/cad, vessels, handlers).
- geom_core at the cut: `intersect.rs` (296 lines: line/line2, seg/seg2, line/plane, plane/plane, ray/tri, ray/aabb,
  ray/sphere, circle/circle2, line/circle2), `prim.rs` (Line, Plane, Circle3, Circle2, Line2 ...), no quadric type, no
  frame type. `Predicate::Uncertain` is the "cannot decide, so refuse" outcome; brep maps it to `Refusal::Undecidable`
  and tries another direction (`classify.rs:449-455`).
- Existing assertion this arc's order contradicts: `brep_core/tests/curves.rs:102-103` asserts `intersect(xy-plane,
  torus about z)` is `NotClosedForm { Plane, Torus }` — that IS the "plane / torus with the normal on the axis" pair the
  brief orders built. Every other assertion in the suite is untouched by the new pairs (fillet.rs:213's NotClosedForm is
  built directly by fillet.rs:224 / :297, not by `intersect`).
- brep `Curve` has Line / Circle / Ellipse / Nurbs only (`curve.rs:47-57`) and step_core matches it exhaustively
  (`step_core/src/write.rs:131-149`, `read.rs:750-758`), so a Parabola / Hyperbola Curve variant cannot land without
  editing step_core (not in this arc's files).
- `Surface::distance` for a cone is the single-nappe meridian distance (`surface.rs:115`).
- Suites at the cut: run in this worktree before any edit (numbers in the hand-back; the plan measured 381/0 for the ten
  cad crates, brep_core 55, geom_core 28, vug-view 144/0). `./arroyo gates`: `GATES: 25 run 24 green -> FAIL`, the red
  row `deps` (`deps-audit --check (policy any): 90 crates, 25 failing`), known red at this base.

## 2. The mechanism extended, and what is not duplicated

- Extended: geom_core's closed-form intersection module (`intersect.rs`, outcome enums with named arms, every band from
  `Tol`) and its existing 2D closed forms. The coaxial road is NOT new curve math: two surfaces of revolution about one
  axis meet where their meridians meet in the (t, rho) half-plane, and those meridians are lines and circles, so the
  road calls geom_core's existing `line_line2`, `line_circle2`, `circle_circle2` (geom_core/src/intersect.rs:20, :284,
  :249) and lifts each crossing (t, rho > tol.lin) to a circle. brep_core's `surface::intersect` stays THE table brep
  calls (bool.rs keeps calling it); each arm becomes a call into geom_core plus the conversion to brep's `Curve`.
- Not duplicated: no second frame type (brep's `Frame` stays brep's; geom_core's forms are axis-based: an axis `Line`
  or a point + unit direction); no second circle type (`Circle3` is reused); no epsilon; no copy of `plane_plane` or
  of the cylinder / cylinder arm; no Curve variants in brep (step_core would break).
- Moved code keeps its arithmetic and branch order (plane / cylinder, plane / sphere, circle / plane byte-for-byte in
  expression order, so bool's results do not move); `line_cylinder` is rewritten frame-free (the axis distance by
  components perpendicular to the axis instead of the frame's x / y), the same branches and bands.

## 3. Files and the shape of each change

geom_core:
1. NEW `unaos/libs/cad/geom_core/src/quadric.rs` (the sibling; one-line CHARTER doc): the forms, each `new()` refusing by
   `Degenerate` (NonFinite, ZeroVector for a zero axis, ZeroRadius for a radius / slope <= 0), each with a closed-form
   `distance(p)` and the conic curves with `point(t)`:
   - `Cylinder { axis: Line, radius }`, `Cone { apex: Vec3, axis: Vec3, slope: f64 }` (the DOUBLE cone, both nappes,
     slope = tan of the half-angle; distance = the meridian distance to the nearer of its two generator rays),
     `Sphere { centre, radius }`, `Torus { centre, axis: Vec3, major, minor }` (distance over both meridian circles, so a
     spindle torus is answered as the set it is).
   - `Ellipse3 { centre, normal, major: Vec3 (unit), a, b }`, `Parabola3 { vertex, normal, axis: Vec3 (unit, opening),
     focal }` (point(t) = vertex + axis t^2 / (4 focal) + (normal x axis) t), `Hyperbola3 { centre, normal, major, a, b }`
     (ONE branch, the one toward +major: centre + major a cosh t + (normal x major) b sinh t; a two-branch section is two
     values, the second with major negated).
   - `enum Conic { Line(Line), Circle(Circle3), Ellipse(Ellipse3), Parabola(Parabola3), Hyperbola(Hyperbola3) }`, `point(t)`.
   - `enum Revolution { Plane(Plane), Cylinder(Cylinder), Cone(Cone), Sphere(Sphere), Torus(Torus) }` — a surface of
     revolution for the coaxial road (a plane counts when its normal is on the axis), with its meridian pieces in the
     full (t, rho) plane including the mirror (cylinder rho = +-r; cone the two lines through the apex at slope +-m;
     sphere one circle; torus the circles at (t_c, +-R); plane the line t = t_p).
2. `unaos/libs/cad/geom_core/src/intersect.rs` gains (one home for every closed form; the existing fns unchanged):
   - outcome types: `enum SurfaceMeet { Empty, Point(Vec3), Coincident, Curves(Vec<Conic>) }`;
     `enum Undecided { Tangent, OnAxis }` (the branch decision falls inside the Tol band: refused, never guessed — the
     `Predicate::Uncertain` road); `enum SsiRefusal { Degenerate(Degenerate), Undecided(Undecided), NotClosedForm }`
     (`NotClosedForm` = this configuration of the pair has no closed form here: not coaxial, plane normal off the axis).
   - MOVED: `pub fn line_cylinder(l: &Line, c: &Cylinder, tol) -> LineCylinder { Miss, On, Tangent(f64), Two(f64, f64) }`;
     `pub fn circle_plane(centre, x, y, r, pl: &Plane, tol) -> CirclePlane { On, Miss, Tangent(f64), Two(f64, f64) }`
     (the circle centre + r (x cos t + y sin t), x / y the caller's orthonormal basis, so the returned t is the
     caller's own curve parameter); `pub fn plane_cylinder(&Plane, &Cylinder, tol) -> Result<SurfaceMeet, Degenerate>`;
     `pub fn plane_sphere(&Plane, &Sphere, tol) -> SurfaceMeet`. Behaviour as today, including today's tangent outcomes
     (a tangent generator line, a tangent Point), because bool.rs and its suite read them.
   - NEW `pub fn plane_cone(&Plane, &Cone, tol) -> Result<SurfaceMeet, SsiRefusal>`. With h the apex's signed distance
     to the plane, gamma = atan2(|n x w|, |n . w|) the angle of the plane normal to the axis, beta = atan2(1, m):
     |h| > tol.lin: gamma <= tol.ang -> Circle (centre where the axis meets the plane, r = m |h / (n.w)|);
     gamma < beta - tol.ang -> Ellipse; |gamma - beta| <= tol.ang -> Parabola; gamma > beta + tol.ang -> two Hyperbola3
     (one per nappe). Semi-axes from the plane-frame equation E x^2 - y^2 - 2 q s h c x + h^2 (q c^2 - 1) = 0
     (q = 1 + m^2, c = n.w, s = |n x w|, E = q s^2 - 1): a = |h| m / |E| along the in-plane axis tilt, b = |h| m / sqrt|E|,
     centre offset x0 = q s h c / E; parabola vertex x_v = h (m^2 - 1) / (2 q s c), focal = q |s h c| / 2.
     |h| <= tol.lin (the plane through the apex): gamma < beta - tol.ang -> Point(apex); gamma > beta + tol.ang -> two
     Lines through the apex (directions e1 +- sqrt(E) e2); |gamma - beta| <= tol.ang (tangent along a generator) ->
     `Undecided::Tangent`. Parabola is the banded middle exactly as plane / cylinder's circle is the banded middle of its
     ellipses (an angle within `tol.ang`).
   - NEW `pub fn coaxial(a: &Revolution, b: &Revolution, tol) -> Result<SurfaceMeet, SsiRefusal>`: axes parallel within
     tol.ang AND collinear within tol.lin (a sphere's centre on the other's axis within tol.lin; a plane's normal on the
     axis within tol.ang), else `NotClosedForm`. Every meridian piece of a against every piece of b through
     `line_line2` / `line_circle2` / `circle_circle2`; a crossing at rho > tol.lin is a circle (centre axis.at(t),
     normal the axis, radius rho), at |rho| <= tol.lin a point on the axis, at rho < -tol.lin the mirror (skipped; its
     image is found by the mirrored pieces). Any `Tangent` arm at rho >= -tol.lin -> `Undecided::Tangent`; a
     `Coincident` arm -> `SurfaceMeet::Coincident`; an axis point with curves beside it, or more than one axis point,
     -> `Undecided::OnAxis` (SurfaceMeet cannot carry a point and curves); one axis point alone -> Point; circles
     closer than tol.lin in (t, rho) are one circle.
   - NEW `pub fn plane_torus(&Plane, &Torus, tol)` (normal on the axis: `coaxial`; else `NotClosedForm`) and
     `pub fn sphere_sphere(&Sphere, &Sphere, tol)` (centres within tol.lin: radii within tol.lin -> Coincident else
     Empty; otherwise `coaxial` about the line through the centres: the radical-plane circle, tangent -> Undecided).
3. `unaos/libs/cad/geom_core/src/lib.rs`: `pub mod quadric;` and the re-exports of the new names (the existing
   `pub use intersect::{...}` line extended). Not touched: linalg.rs (another executor's), prim.rs, tol.rs, predicates.rs.

brep_core (only where it called or held the private copies):
4. `brep_core/src/surface.rs`: `fn plane_cylinder` and the plane / sphere body deleted; `intersect` keeps its rank
   table and each arm converts brep `Surface` -> geom_core form by struct literal (axis point f.o, dir f.z; the cone's
   apex o - z r0 / k and slope |k|; torus centre f.o, axis f.z) and calls geom_core: (Plane, Cylinder) `plane_cylinder`;
   (Plane, Sphere) `plane_sphere`; (Plane, Cone) `plane_cone`; (Plane, Torus) `plane_torus`; (Sphere, Sphere)
   `sphere_sphere`; every pair of {cylinder, cone, sphere, torus} except (Cylinder, Cylinder) through `coaxial`; the
   plane / plane and cylinder / cylinder arms unchanged. Result conversion: Line -> `Curve::Line`; Circle ->
   `Curve::Circle { f: Frame::new(centre, normal, hint), r }` with today's hints kept (plane / cylinder: the cylinder's
   f.x; plane / sphere: the plane's f.x; new pairs: the first surface's f.x, else f.y when f.x is parallel to the
   circle normal); Ellipse -> `Curve::Ellipse { f: Frame::new(centre, normal, major), a, b }`; Parabola / Hyperbola ->
   `Refusal::Unsupported("parabola section (no parabola edge curve)")` / `("hyperbola section (no hyperbola edge
   curve)")`. Refusal mapping: `SsiRefusal::NotClosedForm` -> today's `NotClosedForm { a, b }` (rank order, unchanged
   for every pair still not closed-form: skew cylinders, non-coaxial pairs, a plane oblique to a torus);
   `Degenerate(d)` -> `Refusal::Degenerate(d)`; `Undecided(u)` -> the new variant below.
5. `brep_core/src/lib.rs`: `Refusal::Undecided { a: SurfaceKind, b: SurfaceKind, why: geom_core::Undecided }` (doc:
   the closed form's branch falls inside the Tol band — a tangent contact, a contact on the common axis — so the pair is
   refused rather than given a branch); the charter's VUGBREP1 sentence on the closed-form set updated to name
   geom_core. No match on brep `Refusal` outside brep_core is exhaustive (content search: vug-view fillet.rs:117 has a
   `_` arm; doc_core wraps it), so no other crate changes.
6. `brep_core/src/classify.rs`: `LineCyl` and `line_cylinder` deleted; `Body::locate` calls `geom_core::line_cylinder`
   (arms renamed, same actions); the module doc line naming `line_cylinder` updated.
7. `brep_core/src/bool.rs`: the import of `LineCyl` / `line_cylinder` replaced by geom_core's; `curve_surface`'s
   line / cylinder arm calls `geom_core::line_cylinder`, its circle / plane arm calls `geom_core::circle_plane(cf.o,
   cf.x, cf.y, r, plane, tol)`; the circle / cylinder arm and everything else unchanged. Consequence stated: a boolean
   whose face pair is now closed-form on a cone / sphere / torus face refuses at the next existing step
   (`Unsupported("section on a cone, sphere or torus face")` bool.rs:409, "oblique section" :406, the new parabola /
   hyperbola names, or the pierce / classify refusals for cone faces) instead of `NotClosedForm`; no boolean on those
   faces can succeed (M3 owns that), and a test pins it.
8. Tests (section 4), `unaos/libs/cad/README.md` (geom_core row: quadric forms and the closed-form surface table; brep
   row: closed forms through geom_core), `docs/dev/LEDGER.md` one row at the END of the table (SR1325, 7 cells, owner
   `rmbp (Vug)`, status `fixed-unflown — ...`), `docs/dev/evidence/wave36-seat/vugquadric/` (this design, the logs,
   the mutation logs, as .md / .txt).

The one existing test line changed (named here because the brief says "suite unchanged"): `brep_core/tests/curves.rs`
`degenerate_and_refused_intersections` line 102-103 keeps its refusal assertion but on a plane OBLIQUE to the torus
axis (normal (0, sin 30, cos 30)), which stays `NotClosedForm { Plane, Torus }`; the test name set is unchanged; the
old input (the xy plane through the torus) moves into the new suite as a closed-form case (circles rho = R +- r). If the
seat prefers the line untouched, the brief's plane / torus pair cannot be built — that is the one STOP point.

## 4. Tests (every reference named in the test comment; tolerance measured, then pinned; 64 samples per curve)

NEW `geom_core/tests/quadric.rs`, one table per family, each curve sampled at 64 points (circle / ellipse t in [0, 2pi),
line t in [-10, 10] scaled by the part, parabola and hyperbola t over a stated range) and every sample's
`distance` to BOTH forms <= the pinned tolerance (the measured maximum printed `quadric: <case> max <x>`; pinned at the
next power of ten above it, target 1e-12 per the plan):
- plane / cone: circle (r = m h, the cone's definition); ellipse, parabola, hyperbola with the eccentricity
  e = cos(beta_p) / cos(alpha) checked against the returned semi-axes (Dandelin's theorem, G. P. Dandelin 1822: the
  section of a right circular cone of half-angle alpha by a plane at angle beta_p to the axis has e = cos beta_p /
  cos alpha; e < 1 ellipse, = 1 parabola, > 1 hyperbola); hyperbola: both branches, one per nappe; plane through the
  apex: the axis plane gives two lines at the full angle 2 alpha (the generators), the plane perpendicular to the axis
  through the apex gives Point(apex); the tangent plane along a generator, and that plane turned by 0.5 tol.ang ->
  `Undecided::Tangent`; turned by 100 tol.ang one way -> two lines, the other way -> Point (the right branch, never the
  other).
- coaxial (references: Pythagoras on the meridian): cylinder r 2 / sphere R 3 -> circles rho 2 at t = +-sqrt 5;
  cylinder / double cone -> two circles at m |t - t_a| = r; cone / sphere centred at the apex -> circles at t = +-R cos
  alpha, rho = R sin alpha; sphere / torus with R_s^2 = R^2 + r^2 -> circles rho = R at t = +-r; cylinder / torus
  (R 5, r 1, cylinder 4.5) -> rho 4.5 at t = +-sqrt(0.75); cone / cone sharing the apex -> Point(apex); cone / torus and
  torus / torus one case each with hand-derived crossings; tangent (cylinder radius R + r, and R + r + 0.5 tol.lin) ->
  `Undecided::Tangent`, R + r + 100 tol.lin -> Empty; identical surfaces -> Coincident; axes off by 10 tol.lin or by
  10 tol.ang -> `NotClosedForm`; a sphere through the cone's apex beside its circles -> `Undecided::OnAxis`.
- plane / torus (normal on the axis; reference: the meridian circle (rho - R)^2 + t^2 = r^2): t = 0 -> rho = R +- r;
  t = 0.5 -> rho = R +- sqrt(r^2 - 0.25); t = r -> Tangent; t > r -> Empty; oblique -> NotClosedForm.
- sphere / sphere (reference: the radical plane x = (d^2 + R1^2 - R2^2) / 2d, circle radius sqrt(R1^2 - x^2)): crossing,
  external and internal tangent -> Undecided::Tangent, apart, contained, concentric equal -> Coincident, concentric
  unequal -> Empty.
- moved fns, one table: line / cylinder (Two at the closed-form roots, Tangent, On, Miss), circle / plane (the two
  angles of a cos t + b sin t = c against acos, Tangent, On, Miss), plane / cylinder (circle, two lines, ellipse
  a = r / |n.z|), plane / sphere (circle sqrt(R^2 - d^2), Point, Empty).
- constructors: zero radius, zero axis, non-finite, slope <= 0 refuse by `Degenerate` name.

NEW `brep_core/tests/ssi.rs` (brep surfaces through `intersect`):
- the new pairs return brep `Curve`s lying on both brep surfaces at 64 samples (brep `Surface::distance`; cone samples
  only on the face nappe where brep's single-nappe distance is exact) to the pinned tolerance; argument order symmetric.
- plane / cone parabola and hyperbola -> the two `Unsupported` names; tangent pairs -> `Refusal::Undecided { a, b,
  why: Tangent }`; still-not-closed pairs unchanged: skew cylinders, a cone and a cylinder on skew axes, an oblique plane
  and a torus -> `NotClosedForm` with today's (a, b).
- a boolean of a box cutting a cone primitive still refuses (pins the name it now reaches, never Ok).
Existing suites: every pre-existing test name in the ten cad crates and vug-view passes, name sets identical apart from
the tests added (diffed from the logs).

Go-red, one per new table, each logged `docs/dev/evidence/wave36-seat/vugquadric/gored-<table>.txt` with the mutated
line, the red test output, and the file restored byte-identical by sha256 (before / after): e.g. plane / cone the sign
of x0; coaxial the rho filter; plane / torus the meridian centre; sphere / sphere the radical-plane term; moved fns the
circle / plane phase; brep ssi the circle hint / refusal mapping; the no_std proof: `cargo check -p geom_core
--no-default-features` rc 0, and red with a `std::` path planted in quadric.rs.

Pre-commit: `./arroyo gates` from unaos/ (expect 25 run, only `deps` red as at the cut), `bash unaos/scripts/ledger-check.sh`
RED count before and after (the row adds none), one cargo run at a time, `free -m` >= 6000 before each.

NOT in this arc: marching SSI, line / cone (absent, owed), Curve variants for parabola / hyperbola (owed: brep Curve +
step_core PARABOLA / HYPERBOLA), plane / torus through the axis (the two meridian circles) and oblique, any use of the
new curves in booleans (M3), any face or document change.
