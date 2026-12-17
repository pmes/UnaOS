vugthin DESIGN (SR1539 VOLMESH-THIN + SR1540 VOLMESH-NEAR-TIE + SR1541 SHELL), cut e7444a20c, tree clean, no product code yet.
Records: scratch vugthin/measure/*.txt (release, this box, one process unless said); the harness and an instrumented COPY of
volmesh_core live in scratch only (no product code); both are copied into the evidence dir with the first commit.

ALIGN:
(a) CODEX §2 Vug (3D) "CAD viewing, editing, and CAM/Slicing"; Peter: "the core of the CAD software to make models and don't
    forget to add materials analysis so that designs can be tested in software". Seam: shared-core.
(b) BP-shape-2 / BP-handlers-4 / R104 / BP-vug-4: every change is in ONE no_std core under unaos/libs/cad: volmesh_core
    (general.rs: the thickness regions, the near tie; a `general_forecast`), doc_core (study.rs: the forecast said before the
    mesh, the wall named in the refusal). Callers: vessels/vug-view (host) -> vugface_core study/run.rs, which copies doc_core's
    Progress words into the row paint.rs draws ("solving: {words}") -> doc_core::solve_study_watched -> volmesh_core;
    unaos/crates/user-vug (UnaOS face) links una-abi only at this cut (vug.md F2): when it links vugface_core it shows the same
    words, nothing face-only is built. Outside the cores: tests (volmesh_core, fea_core, doc_core, vug-view frames) and docs only.
(c) Kept, checked against the planned diff: BP-vug-1 (f64), BP-vug-2 (no new epsilon: a region's box is padded by its own
    triangles' longest edge; NEAR_TIE stays the rounding band SR1522 named), BP-vug-4 (pure: the forecast's time class is a
    count against measured constants, no clock), BP-vug-3/-5/-6/-7 untouched, BP-shape-2, BP-handlers-4. vug.md §5 edited in
    place: owed VOLMESH-THIN -> BUILT by SR1539, owed VOLMESH-NEAR-TIE -> BUILT by SR1540, SHELL stays owed with this measure,
    new owed VOLMESH-THIN-FILLET (below). Sheet stays 52 lines.
(d) LAWS §3 (one arc, blueprint gate, one ledger row per commit), §4 (design before code), §5 (go-red by mutation, measured
    pins, byte identity measured not argued).

SR1539 MEASURED (not guessed)
- A thin plate is NOT the defect. Plate t x 40 x 40 at h 4 (the study's grade 1.6): t 10..3 one round; t 2 8 rounds 0.7 s;
  t 1.5 7 rounds 1.9 s; t 1 11 rounds 8.4 s, all mesh. Open box 40 x 40 x 20, walls t: t 10..3 one round; t 2 13 rounds 4.7 s.
- The SR1520 enclosure (encl-study.vug, h 2.3, grade 1.6) reproduces: NotConforming after 32 rounds, 45 s release, 44 MB.
  Instrumented copy: 29 of the 32 rounds restart at PROTECTION, 3 at TILING. The protection failures are all at the 1 mm
  features, not the 2 mm walls: the lip ring (1 mm wide, faces at x 1 / 2, 78 / 79, y 1 / 2, 48 / 49) and the 1 mm ledge of
  the box top beside it, gap 1.000. Round 1: 264 vertex + 3,040 wall violations; falls to 3..30 by round 8 and stays there to
  round 31. WHY: a restart sets size 1.5 x gap at TWO POINTS (the triangle's centroid and the near point); cdt.rs refines a
  triangle while its circumradius exceeds h / sqrt 3 at ITS centroid, and the field rises 0.6 per mm from a point at grade
  1.6, so every round some new triangle whose centroid lies ~0.4 mm from every source has a ball radius 1.0..1.17 over the
  1.0 gap again: a random walk, never a fixed point. The same body meshes at grade 1.3 (12 rounds, 49 s) and at grade 1.6
  with h 1.5 (5 rounds, 36 s, 158,791 T10); h 1.2 gave no answer within 1,200 s. The 3 tiling restarts are each TWO triangles
  of one 2 mm wall face whose diagonal the 3D Delaunay took the other way: the near tie (SR1540), an opposite wall's node
  deciding a quad cocircular in exact arithmetic. The refusal's "last at (80.000, 30.926, 1.118)" is the last TILING restart,
  not where the trouble is.
- Smallest part that shows it: a tee, a rib t standing on a 40 x 40 x t plate, h 2.3, grade 1.6: t 1 11 rounds 38 s;
  t 0.8 24 rounds 102 s (one step from NotConforming). A dev test will use a smaller tee (under 60 s).
- Nothing is said before: `general_estimate` exists (34,575 for the enclosure, real 68,991: the 24^3 estimate grid cannot see
  a 1 mm wall) and no face shows it; no time is said until fea_core's factor (direct road only).

SR1539 CURE (recommended; prototyped in the scratch copy)
THE PROTECTION CHECK IS THE THICKNESS READER: a violation between two faces that SHARE NO EDGE (an opposite wall, a coplanar
face across a rib) restarts with a REGION source on the violating triangle's face: Field3's existing `Src::Face` (surface
distance, box distance) over the box of that face's failing triangles padded by their longest edge, size min(RESTART_GAP x
least gap, 0.75 l, >= 0.05 l) (today's clamp), one region per face per round; the gap is the node's distance to the TRIANGLE
(closest point), not to its plane (the plane distance read 0 for the tee's coplanar plate halves and spread 0.111 over a
whole rib: 1,179,289 T10). A node of a face that SHARES an edge with the triangle's face (a concave corner's foot) keeps
today's two point sources. Measured with the near tie of SR1540 (release):
| body | today | cure |
| enclosure h 2.3 | NotConforming 32 rounds 45 s | 8 rounds 24.0 s, 68,991 T10, dihedral 5.02..173.08, volume rel 3.7e-6 |
| tee t 1 / 0.8 | 11 rounds 38 s / 24 rounds 102 s | 2 rounds 0.9 s / 2 rounds 1.3 s |
| plate t 1 / t 2 | 11 rounds 8.4 s / 8 rounds 0.7 s | 2 rounds 0.4 s / 2 rounds 0.1 s |
| open box t 2 | 13 rounds 4.7 s | 3 rounds 0.7 s |
Weighed, not taken: (1) recovering both faces of a wall together (a mapped / prism layer through the wall): a second mesher,
large, and the protection rule needs only balls under the gap, which the field gives; (2) a size field from a separate
thickness pass (ray casts from sample points): the protection check already measures exactly the gap that matters, against
the triangles that will be meshed; (3) refusing before start: kept, as the forecast below, not as the cure; (4) N elements
through the wall: measured not needed for T10 (below), so the region asks only what conformity needs (ball < gap, h 1.5 gap).
NOT CURED, measured, owed VOLMESH-THIN-FILLET: the SR1524 floor-filleted enclosure (r 1 concave chain in the 2 mm floor) at
h 4 quarter=2: today 32 protection rounds 170 s; with the cure protection settles in 3 rounds, then INVERTED curved elements
along the concave fillet restart round after round (same point-source walk); a region for them too meshes it in 12 rounds
183 s but at 385,068 T10 (past what this box solves); at quarter=4 it meshes, 10 rounds 138 s, 273,084 T10. The forecast says
that cost before it starts; the inverted-element rule is its own arc.

WHAT IS SAID BEFORE A MESH STARTS (SR1539, same arc; seat may split it as SR1542)
volmesh_core `general_forecast(body, params, field, tol) -> Result<Forecast, Refusal>`: the body read, ONE surface mesh and
the protection check (the SAME fn one_round runs, moved out, not copied), its regions added to the field, then the existing
`estimate`: Forecast { elements, walls: the thinnest first (the two faces by durable word, the gap, where, the size it asks) }.
Cost: one surface mesh (0.4 s release on the enclosure). doc_core solve_study_watched: before meshing, the Progress words
"meshing: about N elements, about M MB, <time class>; thinnest wall 1.000 mm between [face] and [face]" (M = the forecast's
elements x bytes per element measured on the arc's closed cases for the mesh's heap and fea_core's Cost.bytes per DOF, said
"about"; the EXACT check stays the existing one after meshing: heap_bytes + Cost.bytes against the byte cap); the time class
fea_core's own words ("seconds" / "minutes" / "tens of minutes or more") from measured release rates per element (the
debug factor stated). Past the element cap it refuses BEFORE round 1: a new volmesh_core `Refusal::ThinWall { faces, gap, at,
h, elements, budget }` -> StudyFault words "the wall between [a] and [b] is 1.000 mm thick at (..); it needs elements of
1.5 mm there, about N elements, past the cap M". The estimate's slack is re-measured with the walls in the field and the
forecast / real ratio printed and pinned on every closed case.

CLOSED CASES (SR1539)
1. Thin plate in bending, against plate theory: plane-strain cantilever strip 40 x 8 x 2 (x 0 fixed, rollers on y 0 and y 8,
   10 N on x 40), general road, T10 (quadratic tetrahedra; no T4 study), MEASURED: tip vs strip theory + Timoshenko shear
   (P L^3 / 3 D b + P L / (5/6) G b t, D = E t^3 / 12 (1 - nu^2)): h = t -0.45 %, h = t/2 -0.24 %, h = t/3 -0.21 %
   (one element size per thickness is within half a percent; T10 does not lock here). Pinned with the mid-span bending stress
   6 M / b t^2 (to measure) and the error stated in the test and for-peter, never hidden.
2. Thin-walled ROUND tube in torsion: r_o 20, t 2, one end fixed, a moment on the other: exact Saint-Venant (tau = T r / J,
   twist T L / G J) and Bredt's thin-wall form beside it (its own gap ~t / 2 r stated). Through the general road with the
   wall regions.
3. The enclosure end to end: encl-study.vug through doc_core solve_study (release, #[ignore], figures pinned in evidence),
   its peak and factor of safety, and vug-view frames of the study screen; the tee and a small enclosure-like body in dev
   tests under 60 s.

PINS (the eleven digests): the cure moves three, named old -> new with the reason (each had a protection restart a region
now settles): Kirsch quarter t5 2,390 -> 2,911 T10 (5 rounds -> 2), L bracket 5,978 -> 6,362 (2 -> 2), thin 20x10x1
1,133 -> 1,379 (6 -> 2). Five are bit for bit (bar, boss, fillet r3, square pocket, plate q2). The near tie moves its three.

SR1540 VOLMESH-NEAR-TIE: RECOMMEND EVERYWHERE. Measured (release, each solved in tension, 30,000 N on x 40):
| mesh | tets scoped -> everywhere | rounds | ms | min dihedral | energy rel | peak nodal vM MPa |
| plate minus r5 q4 | 10,101 -> 9,290 | 2 -> 1 | 300 -> 210 | 10.17 -> 5.02 | 1.1e-5 | 345.2 -> 341.3 |
| plate minus r5 q8 | 33,648 -> 32,274 | 3 -> 1 | 1,150 -> 640 | 10.03 -> 10.01 | 1.1e-6 | 343.8 -> 344.2 |
| round pocket q4 | 10,623 -> 9,681 | 2 -> 1 | 360 -> 200 | 10.01 -> 10.00 | 2.7e-5 | 262.5 -> 283.6 (singular floor edge) |
Heywood's finite-width Kt (recalled, not checked) gives about 347 MPa for the plate; both rules within 2 %. Why one rule:
the class is the same everywhere (four points cocircular in exact arithmetic, decided by rounding), every restart it saves
was a restart for nothing, and the thin walls need it (the enclosure's tiling rounds). The honest cost: the plate q4's least
dihedral falls to 5.02, still over the 5.0 floor the road refuses under. Pins move, named: those three.

SR1541 SHELL (short): a wall-thickness command is a TOPOLOGY-KEEPING OFFSET in brep_core, not a boolean: the boolean table
refuses torus pairs (NotClosedForm), and SR1524's rounded boxes carry torus patches. Each face offset along its normal in
closed form (plane moved t; cylinder r -+ t; torus minor -+ t; the coaxial / perpendicular adjacencies of planar +
cylindrical + chain-filleted bodies stay closed-form lines and circles), edges and vertices recomputed, the inner shell
reversed, the chosen planar face replaced by its rim (the face minus the inner loop). Checks: V(shell) = V(body) - V(inner)
by prisms and Pappus; the SR1520 hand-drawn enclosure equals the shell of its box to the last bit in volume and STEP.
Refuses: a convex blend radius <= t (the inner corner degenerates; names edge, r, t), a feature narrower than 2 t (the lip:
inner offsets collide), a cone / sphere / NURBS face, an open face not planar. Cost: medium-large (~800 lines, one module).
RECOMMEND: yes, its own arc right after this one, now that a 2 mm wall meshes (a shell nobody can test is half a feature).

PROPOSAL: SR1539 the thickness regions + the closed cases 1-2 (+ the tee); SR1540 the near tie everywhere (pins named);
SR1542 the forecast and ThinWall refusal + the enclosure end to end + frames + for-peter (or folded into SR1539 as the seat
rules); SR1541 SHELL and VOLMESH-THIN-FILLET as owed rows. Files: volmesh_core src/general.rs (rule, gap, near tie, forecast
fn; split first if it would pass 1,500 lines: it is 1,245), src/surface.rs (Field3 region add, one fn), src/lib.rs (Forecast,
ThinWall, re-export); doc_core src/study.rs (words, refusal); tests in volmesh_core (thin.rs, quadric.rs pins), fea_core
(thin_bending.rs, tube_torsion.rs), doc_core (study_thin.rs), vug-view frames; docs/dev/LEDGER.md rows, vug.md §5 in place,
evidence docs/dev/evidence/wave36-seat/vugthin/.
