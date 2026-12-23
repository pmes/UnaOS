# Three designs: friction (SR1737), three heat words, heat that changes with time

ALIGN (all three)
(a) Vug, 3D (CODEX 2): CAD whose designs can be tested in software.
(b) BP-shape-2, BP-handlers-4, R104: all of it lands in no_std cores: fea_core (the solve), doc_core (the words), vugface_core (the lines and keys), material_core (one figure). Callers of each:
    the host face vessels/vug-view and the on-UnaOS build, which link the same crates. No line lands outside the cores.
(c) kept, to be checked against the diff at each commit: BP-vug-1 (f64), -2 (one Tol, passed in), -4 (pure, a named refusal out), -6 (the document is text a diff can read). None changed.
(d) LAWS 3 (one core), 5 (go-red, wire before comment), 8 (plain words; the second measure).

## 1. FEA-COULOMB
WHAT IT EXTENDS. contact.rs `settle` (the passes), `ties` / `reduced` / `read` (the elimination), `loose`; a gripping contact is the start: a corner that sticks IS today's gripping corner.
New file src/friction.rs, a child of contact.rs as kept.rs is. Not duplicated: the pull and crossing thresholds, MOST_SLIDE, the roads, the balance.
THE SCHEME (prototyped). A pressed corner sticks, or slides held by mu N along one direction. tau = T - r d, T what friction gives there now, d its slip, r the two nodes' own stiffness
(K's diagonal: it steers the passes and is not in the answer). It sticks while |tau| <= mu N or where it slid along its own push; else it slides along tau, and the matrix takes the spring
(mu N r / (|tau| - mu N)) (I - nn - tt), symmetric and never negative. Settled when no corner changes state and Coulomb's law, read again on the answer, is off by at most 1e-6 of the largest corner force.
Where the sliding corners alone hold the body, each is held back a little along its own push from where it was (2e-3 of that spring); that push must fade to 1e-6 as well before an answer is given.
TWO THINGS THE PROTOTYPE SHOWED ON THE WAY
 - A mid node's slide has to be its corners' slides carried round the curve by the least turn. Taken as they are, a shaft can never turn in its sleeve: 1.05 x mu p A r still held.
 - With that, mu 1e-9 gives the study without friction: 3,544.23 N for 3,544.37 (it was 3,519.96, the 0.7 % not explained before).

MEASURED (release)
| case | mu | passes | seconds |
|---|---|---|---|
| the document's pin joint, 28,188 DOF (never settled at 0.1) | 0.05 / 0.1 / 0.3 / 0.6 | 16 / 17 / 20 / 23 | 48 / 70 / 71 / 82 (machine loaded) |
| small pin at 0.1, five cases (moved, loose, tight, pushed, loose and pushed) | 0.1 | 5, 5, 5, 6, 8 | |
| the same at 0.3 | 0.3 | 7, 7, 7, 9, 10 | |
| the same at 1e-9, 0.05, 0.6 and 1.0 | | 2 to 12 | |
Thirty small-pin runs, each from every corner sliding and from every corner stuck: all 60 settle, and the two starts agree in pressed force and in friction to 1 part in 1e5.

CLOSED FORMS
 - A BLOCK ON A SLOPE (T10, steel on steel), mu 0.1 and 0.3: it holds at tan = 0.999 mu and is refused at 1.001 mu; between those it is ContactNotSettled at 40 passes.
 - A SHRINK FIT'S HOLDING TORQUE, whole round, mu 0.15, p from the solve: holds 22,210 N mm of mu p A r = 22,384 (0.992), refused at 1.01 of it. PULLED OUT: holds 2,730 N of 2,754 (0.991), refused at 1.01.
 - CATTANEO AND MINDLIN, Hertz's line contact pushed sideways: the part still stuck ends within one cell of a sqrt(1 - Q / mu P) (0.750 read, 0.792 by hand, cells of 0.125).
   The push's shape is within 1 % in the middle; the worst corner is the outermost pressed one, off by 5.5 % of the highest (10.7 % at the smallest push tried, whose slipping ring is thinner than a cell).
WHEN IT DOES NOT HOLD OR SETTLE. No figure, a sentence:
 "ContactSlips: a friction coefficient of 0.15 does not hold shaft in sleeve: the whole face slides under these loads; press it harder, load it less, or add a support that stops it"
 "ContactNotSettled: after 40 solves the friction on contact c1 still changes; no answer is given (this near the load it slips at, a little less or a little more settles)"
WORDS. `contact c1 study=t1 of=[a b] mu=0.15 [interference= | clearance=]`: mu over 0. With `kind=slide`, which is without friction, a refusal in words. Without mu= nothing changes, to the byte
(tests pin one gripping and one sliding answer's bits, and the written text). In fea_core `Contact` gains `mu: Option<f64>`.
SCREEN. How much of the pressed face sticks and how much slides, by how much at most, the friction carried, and the share of what the pressure could give. Always said: the loads are put on once
and together; with friction the order matters, and this is not a history. `j` goes grip, friction (it asks for the coefficient), slide, glued. No coefficient is suggested: none is held here.
REFUSED, OWED: two faces of one contact that meet at an edge (a shaft and its shoulder) with friction.

## 2. HEAT, THREE WORDS
(a) AIR ON ALL THE REST. `heat h9 study=t1 face=rest film=10 air=0 [body=b]`: every outside face that no other `heat` of the study names (of every body, or of the one named).
    fea_core `Heat::Rest { h, air, every }`, resolved in heat.rs `solve` where a face's triangles are collected, into the film's own rule; one line on the screen with its watts and how many faces it
    took. `rest` with held= or power= is refused; two `rest`s on one body are refused; one that finds no face is refused.
(b) A MOVED SUPPORT THAT STANDS. `swing=no` on a support of kind moved, cylinder-moved or point-moved: the word a load already has. fatigue.rs `swinging` then keeps the support and moves it by nothing.
    On a support that does not move: refused. Absent: today's reading and bytes.
(c) HEAT ACROSS A JOINT. `contact c1 ... conductance=3000` (W/(m² K)). Heat and a contact may then be in one study. Each body has its own nodes there already (contact.rs `split`); heat.rs adds
    ∫ h (Na Ta - Nb Tb)² over the shared face, the film's own rule on two faces. The temperatures are on the split numbering, which the stress run makes again the same.
    Without it: the screen says "contact c1 is taken as not conducting: nothing says how much heat crosses it (conductance=)", and a body left with no way to lose heat is refused by name.
    Said: it is taken over the whole shared face, pressed or open. conductance= in a study with no heat is said to be unread.
    Closed forms: two slabs with a joint, q = (T1 - T2) / (L1 / k1 + 1 / h + L2 / k2), the jump q / h; two rings, the same in ln; a very large h against the glued answer.

## 3. HEAT THAT CHANGES WITH TIME
A `heat` study with `time=<s>` on the study: the part starts all over at the temperature it was made at (0), and the answer is at that time. `reach=<K>` in its place: the time at which the slowest place of
the part has passed that temperature. Words on the study statement; a study without them reads as today.
fea_core src/warming.rs: C = ∫ rho c N_i N_j on heat.rs's own mesh, faces and rules (heat.rs `solve` split so that both take the same K and f; its bits pinned).
STEP: the two-stage, second-order method with gamma = 1 - 1 / sqrt 2 (SDIRK2, L-stable: no ringing after a sudden cooling); both stages have ONE matrix, C + gamma dt K, factored once a step length.
Step lengths double in blocks from the start, for a sudden cooling is fastest at first. Everything is run with twice as many steps: the finer is the answer, and the screen says the step and what halving
it changed (hottest, coldest, the peak stress's time). Past a stated change it is a refusal.
STRESS ON THE WAY: when the study has supports, the static study is run on the temperatures at each block's end and then again between the two times beside the highest; the screen gives the highest
stress, when, and the highest at the end; the frame is the part at that time. It says how many solves that is before it starts.
CHECK: heat in less heat out is what the part stored, over the whole time, to the study's tolerance, or a refusal.
CLOSED FORMS: a small body in a slow stream of air, 1 - exp(-h A t / (rho c V)); a slab cooled on both faces, the first term at Fourier numbers over 0.2 (and the full series before); its stress
E alpha (T mean - T) / (1 - nu).
material_core: Field::SpecificHeat, J/(kg K), recalled: steel-s235 440 (EN 1993-1-2 at 20 C), al-6061-t6 896, ss-304 500, brass-c360 380; steel-a36 and the plastics absent and refused by name.
All owed a check against a printed source, as the conductivities are (a ledger row lists them). Density is there.
NOT in it, said: a film or a power that changes with time, radiation, figures that change with temperature, time with a contact's opening.

Commits: 1; 2a+2b; 2c; 3 (material and temperatures), 3 (stress on the way). Ledger SR1795 on. SR1737 is closed by the first.
