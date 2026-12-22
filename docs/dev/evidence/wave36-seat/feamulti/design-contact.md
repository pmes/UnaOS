FEA-CONTACT design (feamulti2, SR1634..), for MEASURE. Base 64869c4cd (vugcut merged). No product code yet.

ALIGN
(a) CODEX section 2: Vug (3D). Peter: test designs in software.
(b) R104 / BP-shape-2 / BP-handlers-4: the solver is fea_core, the words doc_core, the lines and key vugface_core's study
    panel. Callers: vug-view (host) and the UnaOS face. Outside a core: only vug-view's #[ignore] frame test. No kernel
    line, no new dependency, no_std. brep_core not touched. volmesh_core: not touched either.
(c) BP-vug-1 (f64), -2 (one Tol), -4 (pure, named refusals) kept; vug.md's owed FEA-CONTACT clause becomes BUILT in place.
(d) LAWS 3, 4, 5. Read: LAWS, EXECUTOR-BRIEF, INDEX, shape.md; handlers.md and ring3.md by their invariant rows only.

WHAT THE SOLVER HAS TODAY: one linear solve. No inequality, no iteration over states; the only re-solves are the two
fallbacks (PCG tightened, envelope to PCG). Bodies share the nodes of a glued face, so nothing can jump, slide or open.

METHOD: an active set by exact elimination, no penalty. A contact face keeps the mesher's one triangulation, but each body
gets its own nodes on it. At each pair of nodes, normal n from the exact surface:
  closed, slides (frictionless): n.u_b = n.u_a + j;   closed, holds (a fit): u_b = u_a + j n;   open: free.
j is the interference (+) or clearance (-). The gap between the faces is kept LINEAR along each T10 edge: a mid node's gap is
the mean of its two corners'. Why: a T10 face's corner loads are zero under uniform pressure, so a test node by node has no
sign to read there; with a linear gap the force at a corner is the pressure over its hat, positive when pressed, and the
faces cannot cross between nodes. Pressure = that force / the hat's area.
The system solved is T'KT with the right-hand side T'(f - K g): the same size, symmetric, positive definite, so every road
(envelope, smoothed aggregation, IC(0)), support frame and budget check runs as it does now. A penalty was rejected: it adds
a number to choose and spreads K's diagonal, which solve.rs already refuses to do for prescribed motion.
Passes: open a corner that pulls, close one that would cross, solve again, until none changes.

MEASURED (scratch prototype, release, public assemble + EnvelopeFactor; measure/sr1634-prototype.txt):
| case | closed form | read |
| steel in aluminium 10/15/20, 0.01 on the radius, plane strain | 10.7579 MPa | +0.64, +0.29, +0.16 % at 3 meshes |
| the same, ends free, sliding (plane stress) | 9.8653 MPa | +0.65, +0.29, +0.16 % |
| the same, ends free, holding | (9.8653, not its closed form) | mean +1.2 %, 8.78 to 10.70 along the face |
| two blocks pressed at 7 MPa | 7 | 7.000000000000 at every corner |
| Hertz line, parabolic gap, R 100, half width 1 | peak 289.58 MPa | -1.5, -0.7, -0.7, -0.6 % at 3, 6, 8, 12 cells a half
  width; the half width right to one cell; total force to 1e-4; 9 to 12 passes, 41k DOF in 25 s on the envelope |
| a ring-shaped pin in a hole, side load, no clearance / 0.01 | none | 3 and 4 passes, opens past about 90 / 75 degrees |
NOT measured: smoothed aggregation on T'KT (every prototype solve was direct; IC(0) unshifted broke down on the
stretched Hertz mesh). First thing measured in the build; if it falls back to IC(0) I report it before going on.

COMMITS
1 (SR1634) fea_core src/contact.rs: pairs, T'KT, passes, pressure; `BondedBody` faces listed as contacts instead of glued.
  solve.rs split so a given K is solved (no contact: the same bits, held by stream_identity / result_bytes).
2 (SR1635) THE PRESS FIT end to end: `contact c1 study=t1 of=[shaft sleeve] kind=fit interference=0.02` (mm on the DIAMETER;
  round faces only). It holds without sliding while pressed. The panel shows its pressure (mean, lowest, highest, total force)
  and says that sliding under a torque or a push is not judged.
3 (SR1636) SLIDING CONTACT: `kind=slide`, optional `clearance=`; frictionless, may open; the panel says how much of the face
  is pressed, the peak pressure, and that the peak pressure depends on the mesh when the pressed width is under 4 cells.
4 (SR1637) FEA-BONDED-KINDS (frequency, buckling over GLUED bodies) only if it stays small: per-element density and stiffness
  exist for the static road; kinds.rs is at 1,489 of 1,500 lines, so it needs a move first. Else owed. With a contact: refused.
5 frames, for-peter, vug.md.
A pair of touching bodies no statement names stays glued, so every document today reads and answers as before.

STOPPING AND ITS WORDS: settled in N passes; a state seen before, or 40 passes, refuses "ContactNotSettled" with the count.
Each pass checks the rigid motions of every body group under supports and closed pairs, so a loose body is named, not
solved: "the pin is free to turn about its axis: a sliding contact does not hold it; add a support", or "lifts off".

REFUSED BY NAME: faces that do not match (PartContact, today's: a shaft longer than its sleeve must be split into glued
lengths, said in the words); friction; a contact normal neither along nor across a support's held direction at one node; two
contact faces meeting at a node with normals not at right angles; sliding past 10 % of the face's own width (large sliding);
interference on a flat face; kind=modal / buckling.
The rim of a contact face joins crate::settled's places (as a bond's edge does), so no factor is read there.

TESTS: Lame (both materials, strain and stress), flat blocks, Hertz line, one body twice, pin with clearance; go-reds: sign of j,
the pull test off, mid nodes untied, the loose body unsaid. All dev cases under 10k DOF.

ONE CHOICE FOR YOU: a fit HOLDS (no slip) by default. A real fit grips by friction, and a sliding sleeve would be refused as
loose in nearly every document. The price is the 1.2 % above and an end effect. I recommend holding.

THE SEAT'S ANSWER: MEASURE: PASS. A fit grips by default, `slide` the stated option; the words say which, and with grip that the pressure varies along the face, Lame's frictionless figure given beside it. CONDITIONS:
(1) report the smoothed-aggregation measure BEFORE building on it; a breakdown is a named refusal or an automatic fall to the direct road within the memory estimate, never a wrong answer or a stall.
(2) stated pass cap; not settling refused with the pass count and how many pairs still flip; result independent of the start (test all-open and all-closed).
(3) the settled state is checked: no closed pair in tension, no open pair crossing, stated tolerances, printed in the evidence.
(4) interference from the document (diametral mm, or two diameters); Lame with both E and nu; pressure and both hoop stresses with the mesh-estimate sentence; per-body safety through SR1589, the contact edge an unsettled place and named; past yield said per body.
(5) Hertz tolerance as a function of cells per half width, as measured. (6) no `contact` statement: byte for byte, bit for bit as today. (7) every refusal has its sentence and a test. (8) kinds.rs split before adding; kinds over glued bodies owed if not small. (9) every solve estimated first.
SEAT, after the smoothed-aggregation report: build on it. ROAD RULE: a study with a contact that may open takes the DIRECT road whenever its estimate fits the byte budget, iterative only above; the study's words say which road; pinned at a size that fits and at one that does not (lower budget). Fallback test before the commit. Owed row CONTACT-PASS-COST with the figures. Hertz tolerance 1 % + 10 %/m^2 accepted.
SEAT: work bound accepted: direct when it fits the bytes AND at most 1e10 multiply-adds a pass; constant named, said as chosen, the three block rows and the Hertz row in its comment; Hertz work printed first; three tests. Commit when ready.
