STEP 1 design, feakinds: FATIGUE, THERMAL, FRICTION. Base f2d01bd29, clean. No product code yet; friction prototype in a scratch copy.

TWO THINGS TO KNOW FIRST
1. STEP 3's uniform temperature IS ALREADY BUILT, solver, document word and screen: SR1518 (`load .. temperature=<K>`), and the bimetal strip by SR1586.
2. FRICTION was prototyped and it does not always settle: the document's own pin joint is refused at friction 0.1. Figures below.

ALIGN
(a) CODEX section 2: Vug (3D). Peter: "test designs in software". Seam shared-core.
(b) BP-shape-2 / BP-handlers-4 / R104: figures in material_core, answers in fea_core, words in doc_core, paint and keys in vugface_core. Callers: vug-view and
    the UnaOS face, both linking those cores. No line outside them, no kernel line, no dependency, no_std.
(c) Kept: BP-vug-1 (f64), -2 (the caller's Tol), -4 (pure, named refusals); vug.md's material_core clause (a figure with no source is absent).
(d) LAWS 3, 4, 5. brep_core and volmesh_core not touched.

1. MEASURED
| material | E | nu | density | yield | ultimate | expansion | endurance, conductivity |
| steel-s235 | y | y | y | y | y | y | none |
| al-6061-t6 | y | y | y | y | y | y | none |
| steel-a36 | y | - | y | y | y | y | none |
| ss-304 | y | - | y | y | y | - | none |
| brass-c360 | y | - | y | - | - | - | none |
| pla petg abs pa6 | - | - | y | - | - | - | none |
- EVERY figure is Recalled; none has been read against its document. I searched docs, cores and handlers: no named source in the tree has an endurance or a
  conductivity. So any I add is recalled, or derived from a recalled one.
- Only s235 and 6061-T6 have a Poisson's ratio, so ONLY THOSE TWO CAN BE STUDIED TODAY.
- The study screen prints: peak, how far to trust it, the factor against yield, always with the places it is read away from (`Settled::away_words`).
- fatigue: no solve. Uniform temperature: done. Conduction: geom_core's SymCsr, envelope and IC(0) PCG take a one-unknown-a-node matrix, but it is a new element
  matrix, new boundary words, and a thermal strain that varies. Friction: the contact passes, extended.

2. FATIGUE (SR1730 figures, SR1731 solver, SR1732 words, SR1733 screen)
FIGURES. `Isotropic::endurance: Option<Endurance { strength: Sourced, cycles, knee }>`, and a third `Provenance::Derived { rule }`.
| s235, a36 | half the ultimate: 180 MPa at 1e6, a knee | DERIVED, by the textbook rule for steels (Shigley; rule recalled) from a recalled ultimate |
| 6061-T6 | 96.5 MPa at 5e8, NO knee | RECALLED (ASM, rotating beam, 14 ksi) |
| every other | absent, refused MaterialField | |
WORD. On the STUDY, not a load: `study t1 .. cycle=reversed` or `cycle=zero-to-max`: all its loads swing together. A steady load beside a swinging one needs a second
solve: not built, said. Written only when set, so every digest holds. Key `c` steps none, reversed, zero-to-max.
ANSWER, new fea_core src/fatigue.rs, from the von Mises stress sigma already read:
- reversed a = sigma, m = 0; zero-to-max a = m = sigma / 2. Goodman 1/n = a/Se + m/Su. Both rise with sigma, so the governing node is today's.
- n >= 1: the factor. With a knee "no end of life is reckoned"; without one, "lasts the 500 million cycles its figure was tested to", never "for ever".
- n < 1: Basquin through (1e3, 0.9 Su) and (Ne, Se) at a / (1 - m/Su), to two digits. Under 1e3 cycles, or past yield on the first pull: no life, said.
- The static factor stays beside it. At 200 MPa zero-to-max on s235 it is the lower one: 1.175 against Goodman's 1.20.
- Read away from the same places, same phrase, plus: a crack starts at just such a place, so this says nothing of them. No static verdict, no fatigue one.
SCREEN: "the longest it could last, not the life to expect: surface finish, size and welds are not in it, and each shortens it".
ONE POINT OF THE BRIEF I READ DIFFERENTLY: notch sensitivity. Leaving it out counts the full peak, which SHORTENS the life; so does taking a pressed place as
pulled (von Mises has no sign). So "upper bound" is not strictly true. I would name both as erring the other way, and still have it read as a longest life.
REFUSED: cycle with kind=modal or buckling; with a contact (reversing or lifting the load changes what is pressed); a printed or build-axis material.
CLOSED FORMS: a round bar in rotating bending, 32 M / (pi d^3), reversed; a bar pulled zero-to-max, P/A, 200 MPa gives 1.2 exactly; one finite life by hand.

3. THERMAL
Built and tested: free growth alpha dT L (0.12 mm), a bar held between rollers -E alpha dT (-252 MPa, miss 3.6e-10), a box -630, bimetal 0.33 % off Timoshenko.
GAP: no test has a temperature AND a contact. I would add one, a shrink fit: a sleeve held by dT alone against Lame with (alpha difference) dT r. Tests only
(SR1734), unless it finds a fault.
CONDUCTION (design; build if you say so): new src/heat.rs, k grad N . grad N on the T10 rule; faces at a temperature, heat in W, a film to air. Conductivity added,
both recalled: s235 53.3 (EN 1993-1-2 at 20 C), 6061-T6 167 W/mK. Then `[f64; 6]` thermal strain becomes one per point in five callers (thermal::force, result::field,
estimate, settled, bonded), from corner temperatures, linear in the element so it matches the strain. Closed forms: a slab, a tube (ln r), a free bar under a
linear temperature bends with no stress, the thick tube's hoop stress. Existing solvers only, but it is the largest of the four. Not measured.

4. FRICTION
PROTOTYPE: a pressed corner sticks (tied whole) or slides (tied along the normal, pushed back by mu N of the pass before). It settles when no corner changes and that
push moves under 1e-6 of the largest corner force. One loading only: no history. Release, 1e-6:
| case | no friction | mu 0.05 | mu 0.1 | mu 0.3 |
| Hertz, 3 cells a half width | 10 passes, 1.2 s | - | 12, 4.2 s | 12, 2.7 s |
| Hertz, 6 | 11, 4.1 s | - | 13, 10.8 s | 13, 10.2 s |
| Hertz, 12 | 13, 12.5 s | - | 14, 23.3 s | 15, 27.2 s |
| the document's pin joint, 28,188 DOF | 6, 15.8 s | 19, 45.1 s | REFUSED at 60 | 25, 68.7 s |
| the small hand-built pin, five cases | 2 to 5 passes | - | 7 to 13 | the first not settled at 60 |
Hertz and the pins are DIFFERENT PROTOTYPES: Hertz starts every corner stuck, and that arm sent the pushed pins round for ever (68 corners open and shut in turn). The
pins' rows settle the contact first, then start every corner sliding. Hertz was not run again on the second. The passes with friction do not reuse the first factor
(SR1635), the no-friction column does, so the seconds compare two things; the passes do not.
- WHY IT FAILS: at mu 0.1 the pin joint's push stays 7.5 % off from pass 16 on, no corner changing; the small pin at 0.3 shrinks 3 % a pass. I did not find the
  cause. A sounder scheme (friction and pressure solved together) makes the matrix unsymmetric, which geom_core cannot solve.
- HOW FAR TO TRUST IT: mu 1e-9 gives plain Hertz (279.85 for 279.86 MPa), but on the round pin 0.7 % less force: the mid nodes were tied sideways too.
  No friction case was checked against a closed form.
- RECOMMENDED: do not build Coulomb now. BUILD INSTEAD what answers most of "does it slip", with no pass more: for a fit that GRIPS, `Contacts::read` already works
  out each corner's whole force and drops the sideways part. Keep it, and say the friction the fit needs: over the whole face, and at the worst corner with its place;
  the person compares it with their own coefficient, and none is stored. Closed form: a sleeve turned on a shaft, T / (2 pi r^2 L p). It does not say what happens after
  slip starts. SR1735; not prototyped.

ORDER I PROPOSE: 2, then 4's friction needed, then 3's shrink-fit test; conduction last, on your word. Ids SR1730 to SR1735; SR1736 conduction, SR1737 Coulomb (open row).
MOVES: no pin, digest or frame that I know of; the key help gains a row. Each commit: go-reds, whole fea_core.

I NEED FROM YOU: PASS or FAIL on 2 and its "longest life" wording; yes or no on the friction needed in place of Coulomb; yes or no on conduction.
