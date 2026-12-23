# SR1737: Coulomb friction, prototyped and not built

A scratch copy of contact.rs (coulomb-prototype-B.diff.txt). A pressed corner sticks, tied whole, or slides: tied along the normal, and pushed back by mu times
the N of the pass before, against its slip. Settled when no corner changes and that push moves under 1e-6 of the largest corner force. One loading:
no history. Release.

VERSION A starts every corner stuck. VERSION B settles the contact without friction, then starts every corner sliding; one that closes later slides.

| case | version | no friction | mu 0.05 | mu 0.1 | mu 0.3 | log |
|---|---|---|---|---|---|---|
| Hertz, 2 cells a half width | A | 10 passes | - | 11 | 11 | run 1 |
| Hertz, 3 | A | 10, 1.2 s | - | 12, 4.2 s | 12, 2.7 s | run 2 |
| Hertz, 6 | A | 11, 4.1 s | - | 13, 10.8 s | 13, 10.2 s | run 2 |
| Hertz, 12 | A | 13, 12.5 s | - | 14, 23.3 s | 15, 27.2 s | run 2 |
| the document's pin joint, 28,188 DOF | A | 6, 15.8 s | never: 68 corners open and shut in turn, 36 passes watched | not run | never: the same, 36 watched | |
| the same | B | as above | 19, 45.1 s | not settled at 60 | 25, 68.7 s | run 3 |
| small pin, moved, no play | A | 3 | - | 12 | not settled | run 1 |
| small pin, moved, no play | B | 3 | - | 12 | not settled at 60 | run 3 |
| small pin, the other four, loose, tight, pushed | B | 2 to 5 | - | 7 to 13 | not run | run 3 |
| small pin, loose, pushed by a force | A | 5 | - | never: 11 or 12 corners in turn | not run | run 1 |
Hertz was not run on version B. The seconds without friction use the first pass's factor again (SR1635) and those with it do not.

NOT EXPLAINED. The pin joint at mu 0.1, version B: from pass 16 on the friction push moves by 7.5 % of the largest corner force every pass, no corner
opening, closing or changing between stick and slip. Why was not found. It settles at 0.05 and at 0.3. The small pin at 0.3 does shrink, by 3 %
a pass: at 60 it still moves by 0.7 %.

ALSO AGAINST IT
- The two versions settle the small pin, moved, mu 0.1, in different states: 324.7 N of friction carried against 319.6. Coulomb's law may have more than one
  answer for one loading, or one of these is wrong; which was not looked into.
- With mu 1e-9 (version A) Hertz is the frictionless answer (279.85 MPa for 279.86), but the round pin presses 0.7 % less (3,519.96 N for 3,544.37): the mid nodes
  are tied sideways as well.
- No case was checked against a closed form.
- Solving friction and pressure together would settle better and makes the matrix unsymmetric, which geom_core's roads cannot take.
