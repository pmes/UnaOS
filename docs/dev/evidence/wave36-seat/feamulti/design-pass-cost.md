STEP 3 design, SR1635 CONTACT-PASS-COST (feamulti3). Base 8c591e257. No product code yet; prototype in a scratch copy.

ALIGN
(a) CODEX section 2: Vug (3D). Peter: test designs in software; what this buys is waiting less for a contact.
(b) R104 / BP-shape-2 / BP-handlers-4: fea_core (contact.rs, solve.rs, one new file) and geom_core's envelope loops. Callers: vug-view and
    the UnaOS face, both through doc_core, unchanged. No face line, no kernel line, no dependency, no_std.
(c) BP-vug-1 (f64), -4 (pure, named refusals) kept.
(d) LAWS 3, 4, 5. brep_core and volmesh_core not touched. geom_core is touched: say if another executor holds it.

WHERE THE TIME GOES (release, one pass, Hertz 12 cells, 34,821 DOF, 74 corners, 13 passes)
| road | ties and T'KT | the factor or the set-up | the solve |
| direct | 0.05 s | 1.32 s | 0.52 to 0.60 s for ONE back-solve |
| iterative | 0.05 s | not split | 12.8 to 16.7 s, 687 to 856 iterations |
The pin joint (28,188 DOF, 151 corners, 6 passes) goes iterative on Auto: 1.4 to 2.6 s a pass, 12.1 of its 13.8 s.
Corners that change a pass: Hertz 1 to 11 of 74. The pin joint 148, then 65, 16, 10, 4 of 151.

FOUND: a back-solve should take a few hundredths of a second. geom_core `substitute_by` looks at EVERY later row for each column
(35k x 35k / 2 looks), and `factor_watched_by` does the same. Rows past column + the widest row can hold nothing there.

A. BOUND BOTH SCANS by the widest row (geom_core linalg.rs, one 3-line fn, two loop ends). It skips only rows the loop skips already, so
   the arithmetic and the bits are the same, and no byte is allocated. It serves EVERY direct solve, not only contacts.
   Measured: factor 1.32 -> 1.00 s, back-solve 0.52 -> 0.09 s here; on a solid 41,154 DOF 1.04 -> 0.48 s, its factor the same (17 s).

B. FACTOR ONCE, CORRECT FOR WHAT OPENED (direct road; new fea_core src/kept.rs, about 200 lines). Pass 1 (every corner pressed) keeps its
   factor. An opened corner k adds one unknown, its gap (three where the faces grip), with a shape phi_k on a few nodes:
     u = T0 (x0 - A0^-1 B d) + g0 + Phi d,   (Phi'K Phi - B'A0^-1 B) d = Phi'(f - K g0) - B'x0,   B = T0'K Phi
   One back-solve per corner the FIRST time it opens, one more a pass, a dense Cholesky the size of the open corners. By symmetry no
   column of length n is stored. All-pressed is the reference because it is held whenever any state is.
   THE ANSWER IS NOT TAKEN FROM IT: when a corrected pass settles, that state is solved in full as today, and its own check
   decides; if it changes anything the passes go on from there. So the answer is today's last solve, bit for bit.
   WHEN: a pass is corrected if (new columns + 1) x profile x 25 is under the factor's multiply-adds (25: 14 ns a stored value against
   1.8e9 a second, measured), and the kept factor fits the budget beside the pass; else the pass is a full one, as today. Dropped before
   the full solve, so the peak never holds two factors.
   ONE decision fn (what opens, closes, the loose body, the state seen before) serves both kinds of pass.

MEASURED, Hertz, direct (my copy does one extra back-solve in each full pass, in every column alike)
| cells | passes | today | A | A and B | the answer's bits |
| 3 | 10 | 3.0 s | 2.0 | 0.9 | the same in all three |
| 6 | 11 | 10.6 | 6.4 | 3.4 | the same |
| 12 | 13 | 32.6 | 17.3 | 9.0 | the same |
The states gone through are the same too, so the passes a person is told are the same number.

THE ITERATIVE ROAD: NOT CURED, and I propose to leave it so.
- Tried: middle passes to a loose stop, then the settled state in full. The answer's bits never changed, but it is NOT SOUND ENOUGH: at 1e-4
  and 1e-5 the pin joint flips one corner back and forth (35, 36, 35 ...) and refuses after 40 passes a study that settles in 6 today.
  At 1e-3 it settles, in 9 passes and no less time (14.1 s against 13.8 to 14.4).
- B does not carry over: each corner's column would be a whole iterative solve.
- Not measured: starting from the last answer, keeping the multigrid set-up. SR1635 stays open for that road, with these figures.
So the pin joint a person meets first stays at about 14 s. A and B help contacts whose mesh is flat or small enough for the direct road.

TESTS: the scan bound against the plain loop, bit for bit, on envelopes of random widths; a settled answer with and without the kept factor equal
to the bit (slide, grip, two faces at a square edge, a moved support, a held slant); the corrected state itself against a full solve of the
same state; a full solve that disagrees goes on; too small a budget, and too many corners, take full passes; the pass count unchanged.
Go-reds: the reach one short; a column forgotten; the full solve skipped; phi without its mid nodes.
Every pin and digest unchanged. Commits: A alone, then B.

THE SEAT'S ANSWER: MEASURE: PASS on A and B, each its own commit, A first. CONDITIONS: A's bits shown, not argued, by a test with the old loops as
the reference; B's settled state solved in full, its bits the answer, the pass count the same, a corner that opens and closes again tested, the
memory in the estimate said before the run; the 1e10 bound not moved, its rows printed again with a recommendation; SR1635 open for the
iterative road, and there starting from the last answer and keeping the multigrid set-up measured, not built.
