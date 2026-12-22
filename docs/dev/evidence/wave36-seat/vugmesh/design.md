vugmesh DESIGN — SR1565 LIP, SR1567 PLATE-Q2, SR1570 SHARP-KEYWAY, SR1566 SPHERE (SR1564 committed b7f8be9ab)

ALIGN:
(a) CODEX §2 Vug (3D): "CAD viewing, editing, and CAM/Slicing"; volmesh_core is its mesher for analysis (vug.md §1).
(b) ONE core: volmesh_core (no_std + alloc, forbid(unsafe), deps geom/sketch/brep/libm only). Callers: doc_core's study
    road, linked by the host face (vessels/vug-view through vugface_core) and the UnaOS face alike (BP-handlers-4, R104).
    Every product line lands in volmesh_core (cdt.rs, surface.rs, general.rs, general_curved.rs, lib.rs); outside it only
    tests, frames (vug-view tests) and doc_core's refusal words. No kernel line. brep_core untouched (vugcut's).
(c) BP-vug-1 (f64), BP-vug-2 (one Tol), BP-vug-4 (pure core) KEPT, each checked against the diff; vug.md §1 owed
    items VOLMESH-SPHERE / VOLMESH-PLATE-Q2-DIHEDRAL rewritten as BUILT clauses, the lip and sharp clauses added.
(d) LAWS §3 (blueprint front gate, ledger), §4 (executor builds its own fixture), §5 (verify by execution, go-reds).

MEASURED (scratch probe: an instrumented COPY of volmesh_core behind env switches, never product; release, this box)

SR1565 LIP. What does not settle is CHAIN RECONCILIATION (surface.rs mesh_surface), not the protection walk.
- Enclosure h4 q2 peel-only (relax off) on today's road meshes (14 rounds, 181 s) but its last surfaces need 14
  reconciliations (cap MAX_RECONCILE 16); every late split is on ONE face, the lip's 1 mm top strip, its long inner edge,
  1-2 splits per reconciliation (2078, 600, 252, 114 ... 4, 2, 2, 2).
- Smallest body, a straight 2 mm wall with the 1 mm lip, h 4 grade 1.6: L 20: 8 reconciliations, L 80: 11, L 160: 11,
  L 320: REFUSED in round 1 after 0.5 s, and there the cascade is the 320 x 10 FLOOR face, not the lip: the splits walk
  along it (x 314, 302, 286 ... 102, 22). Why: cdt.rs refines with FIFO queues keyed by triangle index, re-made from scratch
  each reconciliation; one new chain node renumbers everything after it, so the face's refinement changes downstream
  and asks a new split further along. The count grows with a face's length in elements; the 1 mm strip is the longest.
- A wrong word: that refusal says "within 17 rounds ... failed in 17 of them" in ROUND 1 (it is the 17th reconciliation).
- CURE (probe-measured): CHAIN FREEZE AT THE CAP. When reconciliation reaches MAX_RECONCILE, every face is meshed once
  more with the shared chains frozen (a cdt.rs refine flag: an encroached boundary subsegment is not split; a circumcentre
  blocked by or encroaching one is not inserted, counted). Conforming by construction (all faces read one chain). Every
  mesh that settles within 16 is untouched, so the eleven digests are bit for bit (they settle in 4..7). L 320: 62,537
  T10, 18 rounds, least 9.45 degrees, 10 insertions skipped once. Said: GeneralStats `frozen` (insertions skipped) and in
  the study's "meshed" words when non-zero; the reconciliation refusal is retired (unreachable), its words with it.
  Tests: tests/lip.rs: a GeneralOptions `max_reconcile` (default MAX_RECONCILE) forced to 3 on the lip wall L 40 (dev,
  seconds): meshes, conforming, `frozen` > 0, every closed-form check of tests/bodies verify; the L 320 at the real cap
  #[ignore] release with figures pinned; go-red: freeze off -> the forced case refuses.

SR1567 PLATE-Q2-DIHEDRAL. The band test (tests/general.rs every_fixture...) covers nine fixtures, all flat or at 4 per
quarter turn; the plate at 2 (and 8) is held only by its digest and the convergence test. The 5.07 is THE MESHER, not the
body: all four corners of the worst element are interior, 2.8 mm above the hole wall; untangle moved vertex 665 from
(19.422, 20.497, 4.294) (0.5 mm off the wall, its curved T10 inverted by the q2 chord's sagitta) to (18.716, 22.802,
4.396), accepted at the 5.0 floor, leaving 5.07 / 8.57 / 8.57 around it. With a 9-degree admissibility floor untangle
finds (18.976, 22.619, 4.360): same round, 2,894 T10, least 9.08.
- CURE: untangle tries the band first (admissible at PIN-band 9.0, a named const UNTANGLE_BAND_DEG) and falls back to the
  5.0 floor only for a vertex no band move untangles. A mesh whose untangle never accepted a sub-9 step is bit for bit.
  The plate q2 digest 0x3fed363995f32b79 moves (named old -> new with the plate's tension solve before / after, SR1540's
  30,000 N on x 40); every other digest and SR1555's node-for-node pins measured at build: if any other moves, I STOP and
  report (the alternative then: no cure, and the honest pin is "every element under 9 degrees is incident to an untangled
  vertex", a test that names untangle as the only road under the band).
- HONEST PIN: the plate at 2 per quarter turn enters the 9-degree band (its own row in the band test); band unmoved.

SR1570 SHARP-KEYWAY (the probe lowers MIN_EDGE_DIHEDRAL_DEG / MIN_CORNER_DEG by env; h 5 grade 1.6)
- Wedge prisms (one sweep edge of the angle): 90: 3 rounds, least 10.12; 80: 1 round 10.00; 70: 1 round 10.16;
  60: 1 round 10.71. 45: does NOT settle (round 1 past 300 s: its sharp edge, 20 mm long, reaches 548 chain nodes after 7
  reconciliations, the two side faces and the 45-degree caps splitting the shared chain back and forth). 20: Undecidable.
  So 90 is not the measured limit; the protecting-ball argument in its doc holds below 60 here, not below 90.
- Part-way flat (the keyway flat's end wall in planes: a right-triangle wall, its corner at the side face): 60: 1 round
  11.06; 45: 1 round 10.45; 33.56: refused in round 1, NotConforming at the corner vertex (20, 20, 10), the protection
  vertex check with a source at or under tol (two faces meeting only at that vertex are not "adjacent" in the protection
  check, so a node ON the shared vertex reads as a wall at gap 0).
- CURE: (1) MIN_EDGE_DIHEDRAL_DEG 90 -> 60 (measured band >= 10 at 80/70/60); the keyway's 80.41 passes. (2) In the
  protection check, faces that share a VERTEX are neighbours as faces sharing an edge are (point sources, never a wall),
  and a sharp face corner (under 60) gets a corner source at its vertex sized to its shortest incident chain piece;
  MIN_CORNER_DEG 60 -> 30 on the general road only if the flat at 33.56 and 30 then mesh inside the 9-degree band; else
  the measured limit is stated in the constant and the refusal (profile.rs's swept-road SharpCorner and cdt.rs's 2D
  60-degree Ruppert bound unchanged). Edges under 60 stay refused SharpEdge with the limit in the words.
- Quality: band 9 not loosened; a sharp body that cannot meet it is pinned per body class, named, with the figure.
- CLOSING CASE: a block with an 80.41-degree edge and a 33.56-degree face corner (the planar keyway + part-way flat) under
  uniform axial tension: closed form sigma = F / A everywhere and the stretch F L / (E A) (T10 reproduces a linear field
  exactly: pinned to 1e-9 relative), plus the screen frame. Eleven digests bit for bit (wedges at >= 90 unchanged roads).

SR1566 SPHERE (measured on tests/quadric.rs's zone r 10, -30 .. 30 degrees, q 4, grade 1.3)
- Today's domain gives a sphere s = v (s_of's fallback), NOT conformal: with the refusal lifted the zone gives no mesh in
  300 s. With the conformal (Mercator) coordinate s = rho_ref atanh(sin v): 14,990 T10, 3 rounds, least 10.02. Gabriel
  flips added: 1 round but 5.10 (so the flips stay cone / torus). The near tie changes nothing on the zone.
- The pole: the hemisphere is refused BadParam in face_dom (no uv domain reaches a pole) and both closed cases (the thick
  sphere's octant, a ball end) reach one.
- CURE: (1) a sphere patch clear of both poles: the Mercator coordinate in s_of / v_of (the cone / torus checks: rho range
  within MAX_PATCH_RHO_RATIO). (2) a patch reaching ONE pole: a STEREOGRAPHIC domain from the far pole (Dom::Stereo):
  conformal and circle-preserving, so the face's 2D Delaunay is Delaunay ON the sphere exactly (the cospherical fact
  SR1522 named); parallels -> arcs about the origin (cdt.rs splits arc pieces on the arc), meridians -> rays, the pole ->
  the origin; mid nodes ON the sphere by the inverse map of the 2D midpoint (as the torus by its own uv). Not chosen: the
  octahedral imposed tiling (one tiling the size field cannot grade) and a lifted-weight tie rule (the ties are the
  domain's, not del3's). (3) a whole sphere (both poles) stays refused by name. The stereographic domain is NOT yet
  prototyped: if it does not mesh the hemisphere inside the band, I STOP and report before the closed cases.
- Every new branch is Sphere-only: plane / cylinder / cone / torus meshes are bit for bit (eleven digests).
- CLOSED CASES: the Lame thick sphere (octant ri 10 ro 20, internal pressure p, symmetry rollers): sigma_r = -p ri^3
  (ro^3 / r^3 - 1) / (ro^3 - ri^3), sigma_t = p ri^3 (ro^3 / (2 r^3) + 1) / (ro^3 - ri^3), pinned at stated nodes with
  the gap stated; the ball-ended pin (cylinder + hemisphere end) freely heated: displacement alpha dT (p - A), stress 0 (the
  SR1522 torus test's form), and in tension its far-field F / A. Memory estimated first, under 10k DOF in dev.

ORDER: SR1565, SR1567, SR1570, SR1566; each its own commit, ledger row SR1565 .. SR1570 (SR1568 / SR1569 left for the
seat's rulings), evidence and frames under docs/dev/evidence/wave36-seat/vugmesh/, a plain-words for-peter.md.
