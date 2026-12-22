# feamulti DESIGN, arc 1: BONDED bodies (SR1585..), cut 544e84121, tree clean, no product code yet

ALIGN:
(a) CODEX §2 Vug (3D CAD). Peter's ask: test designs in software.
(b) R104 / BP-handlers-4 / BP-vug-4: everything is in the no_std cores volmesh_core, fea_core, doc_core and vugface_core's
    study panel; the callers are vug-view (host) and the UnaOS face; no line outside a core except vug-view's
    `#[ignore]` frame test. The kernel is not touched; no new dependency.
(c) Kept: BP-vug-1 (f64), -2 (one Tol), -3, -4 (pure, named refusals). vug.md's owed FEA-MULTIMATERIAL clause becomes
    BUILT in place.
(d) LAWS §3, §4, §5.

MEASURED (scratch probe, release, general road, body by body, grade 1.6):
| pair | h | triangles on the shared face A / B | common |
| two 10x10x25 bars, end to end | 5 | 16 / 16 | 16 (luck) |
| same | 4 | 30 / 30 | 6 |
| same | 3 | 51 / 52 | 16 (B took one more round) |
| strip 40x5, 1 on 1 | 1 | 880 / 838 | 10 |
| pin r5 in a plate, 2 per quarter | 4 | 100 / 94 | 0 |
| same, 4 per quarter | 4 | 337 / 356 | 8 |
So body by body does not conform and a face imposed on two separate Delaunays would still have to be tiled by both.
brep union makes ONE solid of 6 faces (the shared face is gone). brep intersection of touching bodies is an EMPTY body,
of overlapping ones 6 faces: that is the overlap test.

MESH (volmesh_core, new src/bonded.rs): `mesh_bonded(&[&Brep], params, field, opts, tol, watch) -> BondedMesh`.
One arena is glued from the bodies (vertices and edges equal within Tol.lin once, a shared face ONCE), and the EXISTING
general road runs on it: one surface mesh, one Delaunay, so the shared face has one triangulation by construction and no
tie constraint exists. general.rs changes (small, one optional `glue` argument): "inside" is inside any body; the parity
flood becomes a region per tetrahedron; `peel` on a shared curved face moves the sliver to the other body instead of
outside; a shared triangle is emitted once with its two sides. No glue = today's code, bit for bit (the eleven digests).
Out: the whole mesh, plus per body its own VolMesh (its nodes, its tets, ALL its boundary with its own face Ids, its own
Brep) and its node map, plus the bond triangles. General road only (a swept bar goes through it too).
Refusals: Overlap { bodies, volume }, Apart { bodies } (not all joined through shared faces; an edge or a corner in
common is not a face), PartialContact { bodies, faces } (co-surface faces that overlap without being the same outline).

SOLVE (fea_core, new src/bonded.rs): `BondedStudy` = bodies (own VolMesh, material, build, process) + supports / loads
each on a body, resolved on that body's own mesh. assemble / loads / thermal take D, density and expansion PER ELEMENT
(one body: the same bits). Frames, the rigid-motion check, the solve, reactions and the balance run once on the whole.
Then the field half of result.rs (Gauss points, nodal average, ZZ recovery, estimate, worst, safety, outside-linear) is
lifted into one fn and run PER BODY on its own nodes with its own material: nothing is averaged across the bond and a
factor of safety can only be against that body's yield. BondedResult = whole (displacement, reactions, balance, energy,
cost) + one StudyResult per body, so peak_trust, the paint and the words work per body unchanged.
A peak on the bond's outer edge between unlike materials is singular: said in words, no trusted number.

DOCUMENT (doc_core; new files replay_bonded.rs, study_bonded.rs): `study t1 of=[strip-a strip-b] h=..`; each body keeps
its own `material <id> of=<body> lib=..`; `support` / `load` gain an optional `body=<id>`, needed only when a face word
names a face on more than one of the study's bodies (two bodies drawn from one sketch), refused by name otherwise.
`of=<one>` is written as today. A load or support on a glued face is refused ("glued to <other>"). kind=modal/buckling
with several bodies is refused in arc 1. The mesh estimate sentence is the single body's (`forecast_words`), one figure
for all the bodies. solve_study on a several-body study refuses; solve_bonded answers it.

SCREEN (vugface_core, new study/bonded.rs): one line per body: "<body> (<material>): peak <p> MPa, <f> times below its
yield of <y> MPa", then its own trust sentence, and always "the bodies are glued where they touch: no sliding, no gap; the
glue itself is not judged". Sentences: "a and b overlap by 12.3 mm3: they take the same space; ..."; "a and b do not
touch: no face of one lies on a face of the other"; "a and b touch on only part of a face ...: a bond needs the same
outline on both; split the larger face or make them match".

CLOSED CASES: series bars on side rollers (stress P/A in both, end move P L1/(M1 A) + P L2/(M2 A), to rounding); parallel
bars pulled by a moved end (force split by EA, equal nu needed: exact where nu is equal, else measured); bimetal strip
under dT against Timoshenko 1925 (measured agreement, and its trend with h); compound cylinder under pressure against
Lame with the contact pressure from compatibility; same material twice = one body's answer.

COMMITS: SR1585 mesh; SR1586 solve; SR1587 document; SR1588 screen + frames + for-peter + vug.md.
COST: solves under 10k DOF in dev; largest release measure about 60k DOF.
OWED, said now: contact with sliding or a press fit, partial faces (imprint), a load on a glued face, sweeps per body.
ARC 2 only after this, with its own message.
