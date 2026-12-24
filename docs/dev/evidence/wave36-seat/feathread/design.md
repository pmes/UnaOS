# feathread: design (SR1901 to SR1905; SR1900 is item 1, no round)

ALIGN
(a) Vug, 3D (CODEX 2): CAD whose designs can be tested in software; a joint is judged by its bolts.
(b) BP-shape-2, BP-handlers-4, R104: the figures in fea_core, the words in doc_core, the lines and keys in vugface_core, all no_std, linked by vessels/vug-view and by the on-UnaOS build alike. No line outside the cores but
    the frames' test in vug-view.
(c) BP-vug-1 (f64), -2 (one Tol, passed in), -4 (pure, a named refusal out), -6 (the document is text), checked on each diff. None changed.
(d) LAWS 3 (one core), 5 (go-red), 8 (second measure, plain words).

1b. SR1901 A JOINT THAT WALKS (a wrong answer found while making item 1's tests; not in the brief).
FOUND. A block 20 long pressed by 5000 N, mu 0.2, pushed along by a steady 0.6 of mu N and rocked by a swinging moment of 0.6 of what tips it: it slides on by about 1.6e-3 mm EVERY round, 3.4e-3 mm after 2, 8.7e-3 after 6, for ever.
The study says "the joint came back to where it was, within 1 %" after 2 rounds, and gives a life. CAUSE: run_swung's rounds compare the corners' FORCES between rounds and not where the corners ARE; a joint that walks repeats its forces.
MEND. A round has repeated when the forces do (as now) AND what the corners still move from round to round dies away: d_k the most any pressed corner's place changed between rounds k-1 and k, as a force by its own stiffness. Settled when
d_k <= 1e-9 of the largest force, or when it shrinks and all that is left of it (d_k r / (1 - r), r = d_k / d_(k-1)) is under 1 % of the swing. Else after 8 rounds SwingNotSettled, which says which contact slides on, and by how many mm a round.
HAND: a bridge on two feet, each half's light foot able to hold c = mu N_light: it stands for Q <= 2c, and past that goes on by (Q - 2c) / k a round, k the axial stiffness between the feet. Held at 0.99 of 2c, refused at 1.01, the mm a round against (Q - 2c) / k.
PINS: none known; a swing may take a round or two more, so frames 03 and 04's figures (199 N, 1.91, 2.10) may move in their last digits: read again, told if they do.

2. SR1902 THE THREAD (closes SR1846).
WHAT IS SOLVED. Nothing new: after the answer, the pull N, the push across V and the bending M are read as sums of the element forces across the shank (exact on the mesh, the shortening's own part taken off) just under the head, just over
the nut and at three places between, at both ends of the swing. In the thread: the circle of d - 0.9382 P (At = pi/4 of its square), sigma = N/At + 32 M/(pi ds^3), tau = V/At, as one von Mises figure; under the head the same on d.
Goodman: 1/n = Kf sa / Se + sm / Su. Kf on the swing alone; the mean is not multiplied. And against yield, Kf left out: the highest sigma in the thread.
Kf: Shigley, table of fatigue stress-concentration factors for threaded elements: rolled 2.2, cut 2.8, head fillet 2.1 for metric classes 3.6 to 5.8; 3.0, 3.8, 2.3 for 6.6 to 10.9. RECALLED, said on the screen and in the row. The class by the
material's ultimate, 600 MPa the border. The factor has no pitch in it; the pitch enters by the area.
WORDS: `thread=cut|rolled|none` on a `preload=` line. NOTHING WRITTEN: a cut thread, the coarse pitch of the shank's size, reaching the worse end, and the screen says that this was assumed. A `thread` note (SR1671) on the shank gives its pitch and
where it runs. A shank of no size in the table and no note: no figure, and the sentence says to add the note. Refused by name: a shank that is not a whole solid round (half a bolt drawn at a symmetry plane, a hollow one).
HAND: the yoke: N by the joint diagram, V and M by statics from the contacts' corner forces and, with the joint wide open, a pure cantilever (M = P x distance); factors by the sum above. The worked bracket: tight 1.91 -> about 1.6, loose 2.10 -> about
0.96, which breaks. So tight reads better than loose, by the figure that governs.
PINS THAT TURN, all words or the two named figures: 1.91 and 2.10 stay as the plain shank's and stop being the ones that govern; NOT_IN_IT ("the thread is not drawn, so its notch ... is not counted") and SHANK_ONLY in vugface_core tests/study_joint.rs.

3. SR1903 A BOLT BESIDE A FRICTION EDGE. Tests first, product only if one fails. (i) A block in a square corner, pressed to the floor by a bolt F whose head slides freely on it, to the wall by Q: held along the edge up to mu (F + Q). (ii) a sleeve on
a shaft against its shoulder, bolted onto it: turned, held up to mu times what presses each place by its radius, both faces. 0.99 held, 1.01 refused each. (iii) both swinging, on and off: held at 0.99, and a load past 2c walks and is refused (SR1901).
What does not hold to 1 % is refused in a sentence.

4. SR1904 CONDUCTANCE THAT FOLLOWS THE PRESSURE.
h = h0 (p / p0)^0.95, the exponent of Cooper, Mikic and Yovanovich (1969) for rough flat metal faces, RECALLED. Words: `conductance=<h0> at=<p0 MPa>`; without at= as today, bits and all. p is read corner by corner from the stress study and straight
between. WHERE THE FACES ARE APART NOTHING CROSSES: the gap's air is left out, said on the screen, and the error is on the safe side for the hot part (it reads hotter). Temperatures and pressures hang on each other: solved in turn from the cold
joint until the temperatures move by under 0.1 % of their range, at most 12 turns, else refused by name (such a joint can have no settled state). Refused by name: at= in a study with time= or reach=, or with nothing that presses (heat alone).
HAND: two bars end to end at 1, 5 and 20 MPa, three resistances in a row; a stiff block on a thin soft layer pressed off its middle so that half of it opens: the pressure is a triangle by statics, and the heat between two parts held at two
temperatures is dT h0 b c (pmax/p0)^n / (n + 1).

5. SR1905 HEAT BESIDE BOLTS (closes SR1841). Steady heat, or a temperature=, goes on in a step of its own, `step=` on it, nothing written: after the last bolt with the other loads. Warm strain and the bolt's shortening add (thermal.rs has both in one reader).
at= of item 4 works there through the same turns, the whole history gone through again each time. HAND: the bolt's change F = (a_c - a_b) dT L / (1/k_b + 1/k_c), steel in aluminium and aluminium in steel (where the clamp is lost, and the
temperature it opens at, 0.99 and 1.01); warmed on one side, by the mean temperature of each part. Stays refused: time= / reach= beside bolts, and heat in the step that swings.

COMMITS: one each, in this order. 6 (the worked flange) after 5 if time remains.
