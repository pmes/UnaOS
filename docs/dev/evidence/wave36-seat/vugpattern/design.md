VUGPATTERN — DESIGN (plan arcs M4 BREP-TRANSFORM + PATTERN / MIRROR and the pattern / mirror half of D3, with
VUG-DOC-PARAM-INT owed by SR1334; LEDGER SR1350 brep, SR1351 doc + face rows)
Worktree /home/user/exec/vugpattern, branch exec-rmbp-vugpattern, cut 3bc91107a (measured: `git log --oneline -1` =
3bc91107a, `git status --short | wc -l` = 0).

ALIGN:
(a) CODEX §2: Vug (3D), "CAD viewing, editing, and CAM/Slicing"; this arc is the modelling core under it: a feature
    made once and repeated (a bolt circle, a row of slots, a half mirrored into the whole), and a count that is a
    parameter. Plan lane M (brep_core/**) for commit 1, lane D (doc_core/**) for commit 2, with the granted face
    lines. Peter, 2026-12-03: "the core of the CAD software to make models".
(b) BP-shape-2 / BP-handlers-4 / R104: ONE no_std + alloc core per capability, already there:
    unaos/libs/cad/brep_core (the geometry: rigid motion, reflection, the pattern of booleans; `#![no_std]`,
    `#![forbid(unsafe_code)]` src/lib.rs:45-46, geom_core / sketch_core / mesh_core by path) and
    unaos/libs/cad/doc_core (the statements, `#![no_std]` src/lib.rs:63-64). No new crate, no dependency, Cargo.toml
    and Cargo.lock untouched. geom_core's own `Transform` (quat + uniform scale + translation, transform.rs:9) and
    `Plane` (unit normal, d; prim.rs:111) are the argument types: no second matrix or plane type.
    The two callers are the two Vug faces, both through vugface_core (RD-1): vessels/vug-view (host) and
    unaos/crates/user-vug (UnaOS, at F2, which links vugface_core + doc_core + brep_core per the plan). The fns each
    face calls, and what each shows, identical on both:
      - `Journal::load(doc)` -> `regenerate` -> `doc_core::replay` -> `Replay::bodies` (journal.rs:208-214): replay
        calls `brep_core::pattern` / `Brep::mirrored` / `brep_core::union`; both faces DRAW the patterned plate (six
        holes) and the mirrored / joined bracket with no face code (measured in commit 2 BEFORE any journal.rs line
        is touched, see G below);
      - `Journal::rows` -> `row_text` (journal.rs:373-376, :1574): the two new rows, `PATTERN P1 OF=H1 KIND=CIRCULAR
        ... ANGLE=FULL COUNT=6` (a numeric angle in degrees, R1) and `MIRROR M1 OF=HALF ... AS=JOIN`;
      - the row edit `commit_value` -> `edit_line` -> `doc_core::apply` (journal.rs:594-611, :1748-1814): Enter on a
        pattern row, type `8` (the count), `8,25` (count and spacing; a circular row's second value is the step
        angle in degrees), or `(n+2)` (an expression into `count`), Enter: the body regenerates; a refused count
        names the line and keeps the last body.
    Lines outside the cores: vugface_core/src/journal.rs only, the granted file, only the row text / row edit / the
    one solid-statement arm (G below says why that arm is the row edit's); NO vug-view, user-vug, kernel,
    unaos/crates, sketch_core, geom_core, volmesh_core or fea_core line. The pattern TOOL (a pointer gesture) is not
    this arc: owed VUG-FACE-PATTERN.
(c) BP rows, each checked against the diff:
    BP-shape-2 kept (capability in brep_core / doc_core, the shared cores); BP-handlers-4 kept (no face logic: the
    face gains row arms over doc_core's statements only); BP-vug-1 kept (every new number f64; no f32);
    BP-vug-2 kept (every comparison takes the caller's Tol: spacing > tol.lin, a step > tol.ang, the full-turn test
    (n-1)|step| < TAU - tol.ang, the whole-number band |v - round(v)| <= the document's tol.lin; the reflection and the
    rotation compare nothing); BP-vug-4 kept (pure: value in, Brep or named refusal out; no I/O, clock, global);
    BP-vug-6 kept (the native document stays a text a diff reads; version 1 kept, the SR652 / SR1332 / SR1334
    precedent: an older build refuses the new verbs by name, measured below); BP-shape-10 kept (no dependency).
    BP-vug-3 / -5 / -7 not touched. No BP invariant is new or changed. vug.md gets §5 clauses only, by exact
    substring: VUG-BREP-1 row gains `VUG-BREP-TRANSFORM BUILT by SR1350 (...)` and owed VUG-BREP-PATTERN-BATCH;
    VUG-DOC row's `owed VUG-DOC-PARAM-INT (integer slots)` becomes `VUG-DOC-PARAM-INT BUILT by SR1351 (...)`, and it
    gains `VUG-DOC-PATTERN BUILT by SR1351 (...)` with owed VUG-FACE-PATTERN. Line count unchanged (52).
(d) LAWS: §3 (one arc, commits on the executor branch only, ledger row in the same commit, never stash / rewrite /
    push), §4 (Opus executor, host fixture only), §5 (verification by execution: every claim a closed form measured
    then pinned, one go-red by mutation per new test table, `cmd > log; echo rc`, never a pipe on a verdict, counts
    with their sha), §8 R131 (this design before code); HEAD rules 16-21 (front gate, ALIGN, `./arroyo gates` before
    each commit, ledger row shape, exec-branches.txt untouched). CHARTER: Vug (CODEX §2) — seam shared-core; the new
    file src/motion.rs and src/pattern.rs each open with a CHARTER line (brep_core's shape, names.rs:1-2).

MEASURED AT THE CUT 3bc91107a
Suites (`cargo test --offline --locked --no-fail-fast` of geom_core sketch_core mesh_core brep_core doc_core make_core
step_core scan_core photo_core pump_core vugface_core vug-view; private target tgt-vugC; EXIT 0): 706 passed / 0
failed / 0 ignored (brep_core 111, doc_core 121, vugface_core 71, geom_core 38, sketch_core 20, mesh_core 30,
make_core 50, step_core 13, scan_core 51, photo_core 32, pump_core 25 = the ten cad crates 491 + vugface_core 71;
vug-view 144). The plan's 381 / 144 was measured at 99a98dab6; this base is ahead. Name set saved (706 names).
vug-view's cube PNG sha256 = ca3c101ed7c4857bbc9e1456254d372ef06ecd11c63955bbf1d6d1f6f37fa1b2 (the brief's value).

Probe (a scratch crate in my scratch dir, path deps on the unmodified worktree = the 3bc91107a cores, nothing in the
tree touched; logs/probe-cut.log, probe-cut2.log):
  P1 n sequential hole cuts through the ONE boolean (200 x 200 x 10 plate, r 2 holes on a radius-80 circle, each
     cutter z -1..11), dev profile, loaded shared box (load ~5):
       n = 6: 0.068 s (first step 3.8 ms, last 20 ms), V rel 1.5e-15
       n = 24: 0.93 s (last step 82 ms), V rel 6.5e-15
       n = 96: 16.0 s (last step 280 ms), V rel 3.6e-15
     Each step's cost grows with the holes already in the plate (the top face's loops), so n steps are quadratic.
     96 is not interactive: said in the row and owed VUG-BREP-PATTERN-BATCH (one boolean against all instances as one
     operand), not built here.
  P2 touching (spacing = diameter): two r 3 through holes 6 apart -> Contact { what: "tangent faces" }; two r 3
     bosses 6 apart joined -> Contact "tangent faces". The boolean refuses tangency today; the pattern carries it
     with the instance index.
  P3 overlapping (spacing 4 < 6): through cutters (z -1..11) -> Unsupported("partial cut across a curved face") (the
     second cutter's wall is longer than the first hole's); FLUSH cutters (z 0..10) -> V 99496.46296395628 against
     100000 - (2 pi 9 - lens) 10, lens = 2 r^2 acos(d / 2r) - (d / 2) sqrt(4 r^2 - d^2), rel 2.0e-15; bosses
     (z 10..15) -> V rel 5.8e-16, one solid.
  P4 the reader at 3bc91107a on `pattern p1 of=h1 kind=circular axis_o=[50 50 0] axis_d=[0 0 1] angle=full count=6`,
     `pattern p2 of=h1 kind=linear dir=[0 1 0] spacing=8 count=(n)` and `mirror m1 of=plate plane_o=[100 0 0]
     plane_n=[1 0 0] as=join` after a 14-statement plate: line 16 col 1 UnknownVerb("pattern") (both) and line 16
     col 1 UnknownVerb("mirror"); the control without them reads (14 statements). This is the older-build refusal,
     run for real; the commit-2 evidence carries it (older-reader.txt). Version 1 kept.

THE CODE AT THE CUT (what is extended, by name)
- geom_core: `Transform { rot: Quat, scale, trans }` (transform.rs:9-71; `apply_point` / `apply_vector`), `Plane {
  normal, d }` (prim.rs:111-140, `from_point_normal` normalizes). `Frame` is brep_core's (curve.rs:8-44, right-handed:
  `Frame::new` sets y = z x x).
- brep_core curves (curve.rs:48-57): Line { o, dir }, Circle { f, r }, Ellipse { f, a, b }, Nurbs (private fields,
  same crate). Surfaces (surface.rs:31-38, uv rules :4-11): Plane { f }, Cylinder { f, r }, Cone { f, r0, k }, Sphere
  { f, r }, Torus { f, major, minor }; `Face::reversed` flips the outward normal (topo.rs:114-131), `uv: Option<UvBox>`.
  `validate` (validate.rs:68): vertex on curve, edge on surface, loops close, co-edge pairing / sense, Euler, planar
  loop CCW about the outward normal, positive volume. `properties` (mass.rs:183): V, A, centroid, inertia about it.
- names (names.rs:61-72): `Source { Name, Swept, Operand { k: u8, of }, Blend, Corner }`, derive Ord (sorted pairs
  and rings use it); word writer `W::src` (:201-236), reader `R::src` (:368-404), `reference` (:441-452). The ONE
  exhaustive match on Source outside brep_core: doc_core replay.rs:647-656 `entity_of`.
- booleans (bool.rs): `combine(a, b, op, tol) -> (Brep, Regularised)` (:640); a kept face's src is
  `Operand { k, of }` and `also` the other parts (:1060-1077). Sequential booleans therefore NEST every surviving face
  one `Operand { 0, .. }` deeper per step, so a pattern built as n booleans would name instance 2's wall at a depth
  that depends on the count: the pattern op below unwraps it.
- doc_core: `Stmt::Combined { feature, op, into }` (lib.rs:260) is how a feature names its tool (the extrude /
  revolve inside, built by replay's ONE `sweep`, replay.rs:864) and its body (`into`); replay's body table (`Body`,
  `live`, `combine`, `settle` with `EmptyBody` / `MultipleSolids`, `stand`; replay.rs:895-1009). Reader: `statement`
  (lex.rs:619), `VERBS` (:941), `State::body` (:383), `drive` (:950, every `(expr)` leaf evaluated and its Slot
  recorded), and ONE integer fn `int` (:456-463) behind `int_max` (:465) and `Fields::u32` (:555): the header
  version, machine `loaded`, tool `number` / `nof`, and the Ops' `tool` / `perimeters` / `top_layers` /
  `bottom_layers` / `after` / `passes`; today an expression there refuses BadNumber. Writer: `W::num` (write.rs:89,
  the slot table), `W::u` (:118, NOT through the slot table). diff (diff.rs): generic over the writer's text;
  `ordered` (:206) and `angle_key` (:336) are the per-verb lists.
- vugface_core journal.rs: `bare` (:150), `value` (:270), `with_value` (:288), `value_keys` (:1723), `edit_line`
  (:1748, an expression is written into EVERY value key, the chamfer rule), `edit_key`'s pair flag (:1906),
  `angle_keys` (:1553), `row_text` (:1574), `solid_stmts` (:738, which statements' failures refuse a regenerate,
  `split_faults` :1473).

WHAT I WILL NOT DUPLICATE: no matrix, quaternion or plane type (geom_core's); no second boolean, no second classifier
(the pattern is n calls of `combine`); no second word grammar (names.rs's, extended); no second reader / writer /
expression evaluator (lex.rs `int` and write.rs `W::u` extended in place; `drive` / `expr::eval` unchanged); no copy of
`sweep` (the pattern rebuilds its feature's tool through it); no second body table; no face-side geometry.

================================ COMMIT 1 — brep_core (SR1350) ================================

(a) src/motion.rs (new, CHARTER line): THE two motions, per kind, exactly.
  pub fn Brep::transformed(&self, m: &Transform) -> Result<Brep, Refusal>
  pub fn Brep::mirrored(&self, plane: &Plane) -> Result<Brep, Refusal>
  pub fn Curve::transformed(&self, m: &Transform) -> Result<Curve, Refusal>
  pub fn Curve::mirrored(&self, plane: &Plane) -> Result<Curve, Refusal>
  pub fn Surface::transformed(&self, m: &Transform) -> Result<Surface, Refusal>
  pub fn Surface::mirrored(&self, plane: &Plane) -> Result<Surface, Refusal>
  (the Curve / Surface ones are public so each kind is tested on its own, including the ellipse and the NURBS curve
  no builder produces; Brep's call them.)
  Rigid motion R, t (geom_core Transform): refuses `scale != 1.0` by name, `Unsupported("scaled transform: a rigid
  motion has scale 1")`, and a non-finite translation / zero quaternion `Degenerate` (geom_core's). Every frame
  (o, x, y, z) -> (R o + t, R x, R y, R z) (right-handed stays right-handed); Line (R o + t, R dir); NURBS control
  points R c + t, knots and weights kept (a rational B-spline is affine invariant); radii, k, parameter ranges, uv
  boxes, loops, `reversed`, Ids, Names, sources, `also`, shells, solids unchanged.
  Reflection M p = p - 2 n (n . p - d), M v = v - 2 n (n . v) (n re-normalized from the Plane, a zero / non-finite
  normal refuses `Degenerate`). M is improper: M a x M b = -M (a x b), so a reflected right-handed frame is
  left-handed. THE MAP, per kind (derived from the parametrizations at surface.rs:4-9 and curve.rs:50-54):
    curve frames (circle, ellipse): (M o, M x, M y, -M z): right-handed (M x x M y = -M z), and
      C'(t) = M o + r (M x cos t + M y sin t) = M C(t) for the SAME t: edge ranges [t0, t1] and its vertex order kept;
    Line: (M o, M dir), same t;   NURBS: control points M c, knots / weights kept, same t;
    Plane: (M o, M x, -M y, M z): right-handed, normal M z = M (old normal), so `reversed` is KEPT; a plane face has
      no uv box;
    Cylinder / Sphere / Torus: (M o, M x, M y, -M z), radii kept: S'(u, v) = M S(u, -v); the uv box v-range
      [v0, v1] -> [-v1, -v0], u kept; S'_u x S'_v at (u, -v) = M (S_u x S_v at (u, v)) (one parameter reversed and one
      improper map: two sign changes), so `reversed` is KEPT;
    Cone: the same frame and v rule with k -> -k: S'(u, v) = M o + (r0 - k v) M e(u) - v M z = M S(u, -v); the nappe
      r0 + k v >= 0 and the apex map with it; `reversed` KEPT.
  So for EVERY face `reversed` is kept and the outward normal at M p is M (outward at p); what must flip is the loop
  sense: every loop's co-edge order is reversed and every co-edge's `reversed` toggled (bool.rs:1049-1054's own flip),
  which keeps loop closure, co-edge pairing (both uses toggle) and makes a planar outer loop CCW about M n again (a
  reflection turns CCW into CW). Every kind maps exactly: no kind is refused. Sources: every face's `src` -> `Mirror {
  of: src }` and each `also` entry likewise (b); Ids and Names kept (a mirrored body is a new operand).
  Mirror of a mirror: the geometry is the original bit for bit on a coordinate plane through the origin (n = e_i,
  d = 0: x - 2 x = -x and -(-x) are exact in f64) and within a pinned bound on an oblique plane (measured, then
  pinned); its sources are `[mirror [mirror src]]` (a mirror is a feature; no unwrapping).

(b) src/names.rs: two variants APPENDED to `Source` (so the derived order of every existing source, and therefore every
  sorted pair, ring and `also`, and every existing word, is unchanged):
    Instance { k: u32, of: Box<Source> }   word `[instance <k> <src>]`, k >= 1 (k = 0 is the original and carries NO
                                           wrapper, so a pattern of one is the original; the reader refuses
                                           `[instance 0 ..]` WordRefusal "instance index", and a non-decimal k
                                           "bad number");
    Mirror { of: Box<Source> }             word `[mirror <src>]`.
  `W::src`, `R::src` (arity 3 / 2) and `R::reference` (both tags are face sources) gain the arms; the `Ref` / EdgeRef /
  VertexRef resolution is unchanged (equality of sources, the lift rule). An instance's faces are distinct from the
  original's and from every other instance's; "the third hole's wall" is `[operand 1 [instance 2 [swept extrude hc]]]`
  at count 6 AND at count 8; at count 2 no face answers it and `resolve_*` refuses `SourceGone { src: Operand { 1,
  Instance { 2, .. } } }` (names.rs `present`, unchanged), naming the instance.
  doc_core/src/replay.rs:647-656 `entity_of` matches Source exhaustively: commit 1 adds its two arms there
  (`Source::Instance { of, .. } | Source::Mirror { of } => entity_of(of)`), the only honest way to leave the tree
  compiling with the variants in brep_core; it is the one doc_core line commit 1 touches, said here and in the commit.

(c) src/pattern.rs (new, CHARTER line): the operation on bodies.
  pub enum Layout {
      Linear { dir: Vec3, spacing: f64, count: u32 },
      Circular { axis_o: Vec3, axis_d: Vec3, step: Step, count: u32 },
  }
  pub enum Step { Full, Angle(f64) }
  pub struct Patterned { pub brep: Brep, pub instances: u32, pub regularised: Regularised }
  pub enum PatternRefusal { Layout(Refusal), Instance { k: u32, why: InstanceFault } }
  pub enum InstanceFault { Boolean(Refusal), Empty, Split { solids: u32 }, Missed }
  pub fn pattern(target: &Brep, tool: &Brep, op: Op, layout: &Layout, from: u32, tol: Tol)
      -> Result<Patterned, PatternRefusal>
  - Instance k's motion: Linear, translation k * spacing * dir/|dir| (a negative spacing runs the other way);
    Circular, the rotation by k * theta about the axis through axis_o along axis_d (Transform { rot:
    Quat::from_axis_angle(d, k theta), trans: o - R o }); `Full` is theta = TAU / count, the angle computed as
    TAU * k / count; `Angle(a)` is the step between consecutive instances (like `spacing`), sign = sense. Instance 0
    is the tool itself, never transformed (bit-identical).
  - Layout refusals (`PatternRefusal::Layout`): count 0 `BadParam("pattern count 0")`; zero / non-finite dir or axis
    `Degenerate`; |spacing| <= tol.lin or non-finite `BadParam("pattern spacing")`; |step| <= tol.ang or non-finite
    `BadParam("pattern angle")`; (count - 1) |step| >= TAU - tol.ang `BadParam("circular pattern reaches a full
    turn")` (instance count would sit on instance 0; `Full` never does).
  - The road: for k in from..count, tool_k = tool.transformed(motion k) with its sources wrapped `Instance { k, .. }`
    (k >= 1), then `combine(acc, tool_k, op)` — THE boolean, so SR1337 (flush) and SR1348 (regularise) apply to every
    step. After step k, in this order: the step's own result is judged (no solid: `Instance { k, Empty }`; more than
    one: `Instance { k, Split { solids } }`; NO result face whose src or `also` is an `Operand { 1, .. }`:
    `Instance { k, Missed }`; a boolean refusal: `Instance { k, Boolean(e) }`, its own name, e.g. Contact "tangent
    faces"); then, for k > 0, every result face's `src` and `also` entry `Operand { 0, x }` becomes `x`.
    THE NAMING RULE: the boolean of instance 0 wraps the target as operand 0 (it is the feature's own boolean, whether
    `pattern` runs it (from = 0) or the document already did (from = 1)); every later step unwraps operand 0, so the
    result reads as ONE boolean of the target with all instances as operand 1: target faces `[operand 0 s]`, instance
    k's `[operand 1 [instance k s]]`, k = 0 `[operand 1 s]`. A pattern of one IS the plain combine, bit for bit
    (tested); the depth never depends on the count.
  - MISSED, decided: REFUSED by name, not skipped. A pattern says "count = 6"; an instance that changes nothing (a hole
    off the plate, a boss wholly inside, a cutter on an earlier one) would make the document say six and draw five;
    refusing names the instance so the person fixes the spacing or the count. The test is exact (topology, no
    Tol): the step's result keeps no face of operand 1 (src or `also`), checked BEFORE the unwrap.
  - A join instance in the air is `Split { solids: 2 }`; a cut that halves the body `Split`; a common that misses
    `Empty`: the boolean's result judged per instance, the same names doc_core's `settle` uses.
  - Cost: n = count - from booleans, each over the accumulated body; quadratic in n (P1). Printed by the tests for 6,
    24 and 96 holes; 96 is not interactive, owed VUG-BREP-PATTERN-BATCH.
  lib.rs: `pub mod motion; pub mod pattern;` and the re-exports (`pattern`, `Layout`, `Step`, `Patterned`,
  `PatternRefusal`, `InstanceFault`); the crate doc gains a VUGPATTERN paragraph. Refusal enum: NO new variant (the
  names above are existing variants with new texts, plus the new PatternRefusal / InstanceFault types).

TESTS, commit 1 (every reference a closed form named in the comment; tolerances MEASURED on the first run, printed,
then pinned at the crate's 1e-14 where met; a bound that is not met is pinned at what is measured and said):
  tests/motion.rs
    T1 every curve kind (line, circle, ellipse, NURBS) and surface kind (plane, cylinder, cone, sphere, torus):
       transformed: C'(t) = R C(t) + t, S'(u, v) = R S(u, v) + t, normal R n, at 64 (t) / 8 x 8 (u, v) samples;
       mirrored: C'(t) = M C(t), S'(u, -v) = M S(u, v) (a plane: S'(u, -v) = M S(u, v) too), normal'(u, -v) = M
       normal(u, v); each frame right-handed (x x y = z to 1e-15); a scaled transform and a zero normal refuse by name.
    T2 five deterministic rigid motions (about x, y, z, the axis (1, 2, 3) by 0.7 rad, and a composed one, each with a
       translation) of three bodies covering the kinds: a 40 x 30 x 10 plate with an r 5 through hole (plane,
       cylinder, line, circle), a revolve of a profile with an oblique segment and an arc centred on the axis (cone,
       sphere) and a revolve of an off-axis arc (torus): validate; V and A equal; centroid R c + t; inertia R I R^T
       (about the centroid, unit density); Ids, Names, sources unchanged; tessellate closed and manifold.
    T3 mirrored, the same bodies, on x = 0 and on an oblique plane: validate; V and A equal; centroid M c; inertia
       M I M^T; outward: for the plane / cylinder bodies a point 1e-3 mm outside each face's sample is Outside and 1e-3
       inside is Inside by `point_in_solid` (classify.rs reads only plane / cylinder faces), for every body each
       face's outward normal at M p equals M (outward at p); every face src `[mirror ..]`, distinct; tessellate closed.
    T4 mirror of a mirror: bit-equal geometry (vertices, curves, surfaces, uv, loops, reversed) on x = 0, y = 0, z = 0;
       pinned bound on the oblique plane; sources `[mirror [mirror s]]`.
  tests/pattern.rs (plate 100 x 100 x 10 at z 0..10 unless said)
    P-a circular: six r 3 holes on a bolt circle of radius 15 (diameter 30) about (50, 50): V = 100000 - 6 pi 9 10;
        the same with count 8: V = 100000 - 8 pi 9 10; from = 0, the pattern of one equals the plain `combine` (the
        whole Brep equal, `==`).
    P-b linear: five slots (a stadium, two lines and two arcs, straight 10, width 6) at spacing 15 along x:
        V = 100000 - 5 (60 + 9 pi) 10.
    P-c touch (spacing = diameter, r 3, 6 apart): holes and bosses refuse Instance { 1, Boolean(Contact "tangent
        faces") } (P2); overlap (4 apart): flush holes V = 100000 - 10 (2 pi 9 - lens), bosses V = 100000 + 5 (2 pi 9
        - lens), lens = 2 r^2 acos(d / 2r) - (d / 2) sqrt(4 r^2 - d^2) (the circle-circle lens, the standard formula);
        through holes refuse Instance { 1, Boolean(Unsupported("partial cut across a curved face")) } (P3, owed to
        the trimmed-face arcs M3).
    P-d a linear row whose instance 3 is off the plate: Instance { 3, Missed }; a pattern of bars that halves the
        plate: Instance { k, Split { solids: 2 } }; a common with an instance outside: Instance { k, Empty }; each
        layout refusal by name.
    P-e a pattern of r 3 bosses (z 10..15) joined: V = 100000 + 6 pi 9 5.
    P-f names: each instance's faces carry `[operand 1 [instance k ..]]`, all distinct; the reference to instance 2's
        wall (`Brep::face_ref`) minted at count 6 resolves at count 8 to the wall at the same place; at count 2 it
        refuses SourceGone with the instance-2 source; a plate face's reference is the same at 1, 6 and 8.
    P-g half bracket mirror-join (brep level; doc level in commit 2): an L profile (x 0..40, z 0..5 base, x 35..40
        z 5..25 upright) extruded 30 along y, an r 3 hole at (20, 15) through the base; union with its mirror in x = 0:
        V = 2 (300 x 30 - 45 pi); no face lies on x = 0; 12 faces (the U profile's 8 sides + 2 caps + 2 hole walls);
        the two hole walls answer `[operand 0 [operand 1 s]]` and `[operand 1 [mirror [operand 1 s]]]`.
    P-h timing: 6, 24 and 96 holes (P1's plate), wall time printed (the row and the hand-back carry the table).
  The existing 111 brep_core tests unchanged (step_core / doc_core / vugface_core suites rerun: names identical).
  Go-red by mutation, each logged and restored byte-identical by sha256: motion (the loop reversal skipped: validate
  LoopNotClosed / LoopDirection reds T3), the mirror frame rule (z not negated: T1 reds), names (the Instance word
  arm dropped: P-f round trip reds), the pattern unwrap skipped (P-f count-8 resolution reds), Missed check removed
  (P-d reds), no_std (`std::println!` in motion.rs: `cargo check -p brep_core --no-default-features` rc 101).

================================ COMMIT 2 — doc_core + the granted face lines (SR1351) ================================

(d) THE STATEMENTS (grammar chosen after `Stmt::Combined`: the feature names its tool and body, so `of=` names the
  feature and the pattern inherits both; a bare word is not grammar here (`Trailing`), so the kind is `kind=`):
    pattern <id> of=<feature> kind=linear dir=[x y z] spacing=<mm> count=<n>
    pattern <id> of=<feature> kind=circular axis_o=[x y z] axis_d=[x y z] angle=<rad | full> count=<n>
    mirror <id> of=<body> plane_o=[x y z] plane_n=[x y z]            (a new body named <id>; `as=new`, never written)
    mirror <id> of=<body> plane_o=[x y z] plane_n=[x y z] as=join    (joined into <body>: the symmetric whole)
  Writer key order: as listed. Every f64 may be `(<expr>)` (THE slot road); `count=` takes `(<expr>)` by (e).
  lib.rs: Stmt::Pattern { id, of, kind: PatternKind, count: u32 }, PatternKind { Linear { dir: [f64; 3], spacing:
  f64 }, Circular { axis_o: [f64; 3], axis_d: [f64; 3], angle: Option<f64> } } (None = `full`), Stmt::Mirror { id, of,
  plane_o: [f64; 3], plane_n: [f64; 3], join: bool }; `id()` arms; `refs()` = [of] (a pattern's feature, a mirror's
  body); What::NotPatternable(String), What::NotAnInteger { key: String, value: f64 }.
  WHAT `of=` MAY NAME (the reader, at the value's column): a pattern's `of=` must be a combining extrude / revolve
  (`as=join|cut|common into=<body>`, driven or not): the pattern repeats THAT feature's tool with THAT feature's op into
  THAT feature's body. Undeclared or later: UnknownRef; not a feature: WrongTarget; a feature of another kind (a bare
  extrude / revolve = a new body, a fillet, a chamfer, a boolean statement, a pattern, a mirror): NotPatternable(id)
  (patterning a fillet, a body-body boolean or a pattern is owed with VUG-FACE-PATTERN's successors, not built); the
  feature's body consumed by a later boolean: Consumed { body, by }. A mirror's `of=`: a live body (State::body:
  UnknownRef / WrongTarget / Consumed); `as=` new | join, any other word BadValue { as }. Missing keys MissingKey, a
  bad kind BadValue { kind }, a kind's foreign key UnknownKey. The pattern declares its id a Feature (an Op, a fillet
  `on=` may stand on it); a mirror declares a Feature and, with as=new, a body.
  lex.rs: VERBS 26 -> 28; `statement` arms; State gains `combining: BTreeMap<feature id, body>` and `lin`.
  write.rs: the two arms (angle `full` as the word).
  replay.rs: step 3 arms beside `Combined` / `Boolean`:
    pattern: the feature statement found by id (a Doc built in code with another kind: `NotSweep`); not built:
      `Upstream(of)`; its body live (`live`, else `Upstream`); its tool rebuilt by THE `sweep`; `brep_core::pattern(
      body, tool, op, layout, from = 1, tol)` (instance 0 is the feature itself, already in the body); success stands
      the pattern in the body (`at` = the pattern id) and pushes its solid; a refusal holds the body and is the
      failure: Layout(e) -> Brep(e); Instance { k, .. } -> Fault::Instance { k, fault: Box<Fault> } with Brep(e) /
      EmptyBody / MultipleSolids { solids } / Fault::Missed inside (Debug: `Instance(2, Brep(..))`, `Instance(3,
      Missed)`).
    mirror: the body live (else Upstream); `Brep::mirrored` (Brep(e)); as=new: a new Body { id, at: id } pushed after
      the others; as=join: `settle(body, mirrored, Union)` (Brep / EmptyBody / MultipleSolids), stands in the body.
  The face's names: a fillet `on=<pattern>` edges=[[edge [operand 0 [..top..]] [operand 1 [instance 2 [swept
  extrude hc]]]]] resolves at count 6 and 8; at count 2 replay's SourceGone names `operand 1 [instance 2 [swept
  extrude hc]]` (the source word in the document's ids) and the entity `hc`.

(e) VUG-DOC-PARAM-INT: `int` (lex.rs:456) takes an evaluated expression: v = the value; w = round(v) (half away from
  zero); |v - w| <= lin (the document's ONE Tol, its `lin`, BP-vug-2; 1e-6 by default) is the whole-number rule, so
  5.9999999999 is 6 and 5.5 refuses NotAnInteger { key, value: 5.5 } at the value's column; w < 0 refuses BadNumber
  (the literal `-1`'s refusal today); past the slot's max BadNumber (int_max, unchanged). It is the SAME one fn every
  integer slot reads, so every slot changes together: machine `loaded`, tool `number` and `nof`, the Ops' `tool`,
  `perimeters`, `top_layers`, `bottom_layers`, `after`, `passes`, and the new `count`; the header `version` stays
  refused (the header is never driven: value None, BadNumber as today). The writer's `W::u` reads the slot table
  exactly as `W::num` does, so a driven integer writes `(<expr>)` back (no slot: the integer, every existing document
  byte-identical). `Fields` gains `lin` (the header's Fields 0.0, never read). `replay_with(doc, [("n", 8.0)])`
  re-reads through THE reader, so count=(n) is 8, the plate regenerates with eight holes, the text is untouched.

(f) diff: `ordered` gains Pattern and Mirror (replay reads their order: a moved pattern is a Moved); `angle_key`
  gains ("pattern", "angle") (radians compared under `ang`); count / spacing / angle changes come through the generic
  field road: `~ pattern p1 count: 6 -> 8`, `~ pattern p2 spacing: 15 -> 12`, `~ pattern p1 angle: full ->
  1.0471975511965976`. Older build: P4 above (filed in older-reader.txt); version 1 kept.

(g) FACE (vugface_core/src/journal.rs, granted for the row text and row edit of the two statements):
  FIRST, before any journal.rs line: a vugface_core test (tests/pattern.rs) loads the patterned plate through
  `Journal::load`, renders the top view and asserts one body, its closed-form volume, and the background colour at
  each of the six hole centres (+1.5 mm off-axis, the SR1340 through-hole test's rule), with the plate colour beside;
  it is RUN against the unmodified journal.rs and its result logged (draw-before-face.txt): the draw needs no face
  change. Then the face lines, each one arm in an existing match:
    `value` / `with_value` / `value_keys`: a pattern row's value is its `count` (the keys ["count", "spacing"] for
      linear, ["count", "angle"] for circular); `8` sets the count, `8,25` count and spacing (mm) / count and the
      step angle (degrees; written in radians, the revolve row's rule; `full` replaced by the typed angle);
    `edit_line`: the pair's second value for a pattern (beside the chamfer's `d2`), and an expression goes into
      `count` only (the chamfer writes it into both of its keys; a pattern's other key keeps its own token);
    `edit_key`: a pattern row takes the pair comma (beside the chamfer);
    `angle_keys`: a circular pattern's `angle` shows in degrees (`full` shown as is, `degrees` leaves a word);
    `solid_stmts`: Pattern and Mirror are solid statements. This is the row edit's own need: without it a count
      edited to a failing value (an instance that touches) would be CARRIED as a non-solid fault and the body would
      silently vanish from the drawing (live_bodies draws `Replay::bodies`, where the held body is absent); with it the
      edit refuses `line N: Instance(..)`, names the row and keeps the last good body, as an extrude's row does.
  A mirror row is text only (no value; Enter says `no value`, today's rule).
  Tests (vugface_core tests/pattern.rs): the draw above; the rows pinned (literal list, upper-cased); the count row
  edited 6 -> 8 through the panel keys (Enter, `8`, Enter): eight background holes, V closed form, the document's
  text changed only in `count=8`; `8,45` on a circular row: count 8 and angle=0.7853981633974483; `(n+2)` with a
  param n = 6: count=(n+2) written, V for 8; an edit to a touching count refused naming the line, the body unchanged;
  the mirror-join bracket draws one body with its closed-form volume.

TESTS, commit 2 (doc_core tests/pattern.rs; closed forms named; tolerances measured then pinned):
  the circular plate document: V = 100000 - 6 pi 9 10 (bolt circle radius 15); `replay_with(n = 8)` V for 8 and the
  text byte-identical before / after; count=(n) with n = 5.9999999999 reads 6, n = 5.5 refuses NotAnInteger at the
  column of `(`; n = -1 BadNumber; a tool `number=(t)` and a drill `tool=(t)` read and write back `(t)`; the linear
  5-slot document V; the mirror as=new (two bodies, the copy's volume equal and centroid reflected) and as=join half
  bracket (V = 2 x half, no face on the plane, the hole and its mirror both present with distinct stable source words
  through `edge_word`); the fillet on instance 2's rim (a torus quarter, SR519's concave hole rim, Pappus volume) at
  count 6 and 8 (resolves, the same closed form), SourceGone at count 2 naming `operand 1 [instance 2 [swept extrude
  hc]]` and `hc`; round trip `write(read(t)) == t` and `read(write(d)) == d` for each new form, written twice
  byte-identical; diff rows (count, spacing, angle, a moved pattern); every refusal by name, line and column
  (NotPatternable of a fillet / a bare extrude / a boolean, UnknownRef, WrongTarget, Consumed, BadValue { kind } /
  { as }, MissingKey, UnknownKey, NotAnInteger); replay faults Instance { k, Brep(Contact "tangent faces") },
  Instance { k, Missed }, Upstream; the older-build refusal (P4) copied as evidence.
  Every existing doc_core / vugface_core / vug-view test unchanged (names identical apart from the new ones); the
  cube PNG sha256 equal; no_std: `cargo check -p doc_core --no-default-features` and `-p vugface_core
  --no-default-features` rc 0, one go-red. Go-reds: the int rule (no rounding: 5.9999999999 refuses, test reds), W::u
  slot lookup removed (round trip reds), the pattern's from = 0 in replay (instance 0 re-cut: Missed, reds), the
  solid_stmts arm removed (the refused-edit face test reds), the draw test against a body list without the pattern
  arm in replay (reds).

HAND-BACK will carry: shas, `git show --stat`, each cargo command with rc and counts, the GATES line with every red
row named (deps, red at the cut), ledger-check RED count before / after, the public API (signatures above), every
refusal name, the tolerance table, the timing table (P1 re-measured by the tests), the word forms `[instance k s]` /
`[mirror s]`, and what is owed: VUG-BREP-PATTERN-BATCH (one boolean for all instances; 96 holes 16 s), VUG-FACE-PATTERN
(the pointer tool), patterning a fillet / a body-body boolean / a pattern, through-hole overlap and touching
instances (the boolean's own refusals today: M3 trimmed faces, tangency), VUG-INTENT-PATTERNS (suggest's bolt circle
as a pattern statement). Refs made: refs/heads/exec-rmbp-vugpattern only.

FILES
commit 1: unaos/libs/cad/brep_core/src/{motion.rs (new), pattern.rs (new), names.rs, lib.rs},
  brep_core/tests/{motion.rs, pattern.rs} (new), doc_core/src/replay.rs (entity_of: two arms), unaos/libs/cad/README.md
  (brep_core row), docs/dev/LEDGER.md (SR1350 at the end), docs/dev/blueprint/vug.md (VUG-BREP-1 clause),
  docs/dev/evidence/wave36-seat/vugpattern/ (design.md, probe-cut.txt, suites, gored-*.txt, gates.txt, timing.txt,
  ledger-check.txt).
commit 2: unaos/libs/cad/doc_core/src/{lib.rs, lex.rs, write.rs, replay.rs, diff.rs}, doc_core/tests/pattern.rs (new),
  vugface_core/src/journal.rs (the arms in (g)), vugface_core/tests/pattern.rs (new), README (doc_core / vugface_core
  rows), LEDGER (SR1351 at the end), vug.md (VUG-DOC clauses), evidence (older-reader.txt, draw-before-face.txt, ...).
Not touched: geom_core, sketch_core, mesh_core, make_core, step_core, volmesh_core, fea_core, vessels/vug-view,
unaos/crates/**, the kernel, Cargo.toml, Cargo.lock, docs/dev/exec-branches.txt.
