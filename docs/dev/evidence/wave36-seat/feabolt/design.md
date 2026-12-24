# FEA-BOLT: loads in an order, and a bolt tightened first (items 1 and 2)

ALIGN
(a) Vug, 3D (CODEX 2): CAD whose designs can be tested in software. A bolted joint is decided by its tightening.
(b) BP-shape-2, BP-handlers-4, R104: the solve in fea_core, the words in doc_core, the lines and keys in vugface_core, all no_std. Callers of each: the host face vessels/vug-view and the
    on-UnaOS build, which link the same crates. No line lands outside the cores.
(c) Kept, to be checked against each diff: BP-vug-1 (f64), -2 (one Tol, passed in), -4 (pure, a named refusal out), -6 (the document is text). None changed.
(d) LAWS 3 (one core), 5 (go-red), 8 (the second measure; plain words).

WHAT IT EXTENDS. contact.rs `ties` / `reduced` / `read` (the elimination), kept.rs's columns (one back-solve for each way a corner can part), friction.rs's law, fatigue.rs `beside`. One new file,
fea_core src/joint.rs, a child of contact.rs. Not duplicated: pairs, normals, areas, the mid nodes carried round, MOST_SLIDE, the balance, the stress recovery.

THE BOLT. It is shortened evenly along its axis, all of the body, until a cut across it carries the force; then that shortening is locked. An even strain fits itself, so a free bolt has no stress from it
and no cut has to be drawn or meshed. The pull is read as the sum of what acts on one side of the cut, exact on the mesh. Several bolts at once: each its own shortening.

THE STEPS. Each step's end is solved with all loads on by then; every corner's slip is counted from where the step before left it, and what friction holds there is carried over.
Within one step the loads still go on together, and that is said.

THE SOLVE, NOT AS TODAY. Today's passes do not settle from a tightened state: after tightening every pressed corner of a ring is AT its limit (the head dishes, the faces creep outward), and the next load
makes the states go round for 40 passes at a quarter of the slip load. Three cures tried and refused (limits held between passes; Newton with a line search; stiffer and softer steering).
What settles: the joint is reduced ONCE to its contact corners (one factor with every corner tied, one back-solve a way), and each step is then a small dense problem swept corner by corner, each corner
solved exactly for open, stuck or sliding. The factor and the columns serve every step, so a history costs little more than its first state. The whole answer is one back-solve from that; Coulomb's law and the
balance are then read again on it, from K u - f, not from the small problem. ONLY a study with a preload or a step takes this road: every other document keeps today's passes, bits pinned.

MEASURED (prototype outside the product, opt-level 2, a loaded machine)
| case | by hand | read |
|---|---|---|
| joint diagram, no friction, still shut: the bolt at 0.5, 0.9, 0.99 of the opening load | F + P kb / (kb + kc) | 5.5e-5, 9.0e-5, 9.7e-5 high (the heads are 1,000 times as stiff, not rigid: the likely cause, not checked) |
| the same, open: at 1.01 and 1.5 | P | within 7e-11 |
| the load it opens at | F / (1 - share) = 1272.7 N | shut at 0.99, open at 1.01 |
| the same six with mu 0.2 | the same | the same misses, 9.5e-5 at most |
| tightening alone, today's passes against the reduced joint | | the same: 5000 N, slips 2.33e-3 and 8.78e-4 mm |
| a lap joint, mu 0.2, F 5000 N: the plates' whole face slides | mu F = 1000 N | between 1.05 and 1.5 of it, the bolt's bending carrying the rest |
| the same, past the last hold: 2 mu F with the F left in the bolt | 1.84 of mu F at the 4,589 N it had there | at 1.9 all three faces slide and the sweeps do not settle; 1.5 does |
| eight steps (tighten, on, off, back, on, off, back, on) | | at 1.5 mu F and under all settle, 11 to 1,589 sweeps; the bolt goes 5000 to 4984 N at 0.25 mu F, to 4915 N at 0.95 |
| cost, eight steps: 5,157 DOF, 45 corners / 19,593 DOF, 198 corners | | 7 s / 191 s |
OWED IN THE BUILD: near the last slip load the sweeps reach the prototype's stop at 20,000 (413 s for the eight steps at 1.9). They will be capped and stop once a face has slid past MOST_SLIDE; refused in words, no figure.

WORDS
    load tight study=t1 body=bolt face=[swept extrude shankc] preload=8000      the round face gives the axis; N; over nought
    load pull  study=t1 face=... force=[...] step=2
step= on a load or a moved support, a whole number from 1. Left out: a preload is step 1; any other goes on in the step after the last tightening. preload= needs a study of several bodies with a contact.
A study with neither word reads, is written and answers as today, to the byte.
Refused by name: a step that puts nothing on; two preloads on one body; heat or a temperature in a study with steps (owed); preload on a body no contact touches.
fea_core: BondedStudy gains `bolts` and the loads' and supports' steps; an empty list is today's road.

SCREEN, for each bolt: "bolt: tightened to 8,000 N; it carries 8,214 N now, 214 of the load's 1,500 (14 %)". For each contact: what pressed it after tightening, what presses it now, how much has opened,
whether it slipped and by how much, how much friction is left in hand. Then the order the loads went on in. Said always: the thread is not drawn, a nut is taken as one piece with the bolt; the tightening's
twist and later settling of the parts are not in it.

2. FATIGUE OF A JOINT. cycle= beside a contact stays refused (ContactOnCycle) EXCEPT where the study has steps: the last step's loads swing, all before stands. Solved on, then off (or turned round), again and
again until both ends repeat within 1 % of the swing, at most 8 rounds, else refused; amplitude and mean tensor by tensor from the two ends, by `beside`'s own rule. The screen gives the swing in the bolt beside the
load's, and says a thread's notch is not in it (it is where bolts break).

PINS that turn: the count of load keys (LOAD_KEYS) where a test lists them; ContactOnCycle's sentence gains its exception. Each will be sent by name, old and new, before it is changed.
COMMITS: (1) fea_core: joint.rs, bolts, steps, closed forms; (2) doc_core and vugface_core: words, lines, a frame; (3) fatigue; (4) the worked bracket. Ledger SR1840 to SR1843.
