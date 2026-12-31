# hevcaccept6: exec-hevchold 3f93b4c09df9 against 40b0fd397 and f4fc79fb1

Copies (HEAD-OF-COPY in each) and cargo targets, none shared between commits' own workspaces:
n6 3f93b4c09 (read by the harness), n6s 3f93b4c09 (suites, tgt-n6s), n4 40b0fd397, n5a and n5b f4fc79fb1.
Harness `six` (old = 40b0fd397, second old = f4fc79fb1; tgt-six) and `six5` (old = f4fc79fb1; tgt-six5) each link the
decoders of several commits in one program, told apart by package version; f4fc79fb1 and 3f93b4c09 run under the same adapter rule.

## (a) The regression shapes (bound.txt, far.txt)
All 14 shapes of bound.txt, six roads each: at f4fc79fb1 11 runs END; at 3f93b4c09 none. 120 numbers of 5 after one lost
reference: 1315 right, 604 counted, to the end. Plain seek at 120 numbers of 10, undamaged: 1360 right, 0 counted, 1200 lead-in, to the end.
S1 films: 11/13/15 counted at f4fc79fb1, 3/5/7 at 3f93b4c09, 0 wrong.

Still ends where 40b0fd397 played on (far.txt): the shape the builder names, and wider than named:
- the slack of twice a refresh exists only once a point was read. A loss before the first point has none: points 650 apart over 30:
  loss in the first stretch ends the film, the same loss in the second stretch does not (it does from 662 on).
- a film with no recovery points and IDR pictures 700 or 1500 apart: one missing, empty or zero reference picture ends the film
  601 pictures on. 40b0fd397 played to the end. The same at f4fc79fb1.
- entered (a seek) behind a refresh in such a film, nothing damaged: 0 shown, ends.

## The rest
Copy n6f 3f93b4c09, target tgt-n6f: faults (fault6.py, fault.txt) and the bus count (wire_count.rs, wire.txt). Copy n6s, tgt-n6s: the cores' suites
(suite-cores.txt); the crates above were stopped when the job changed. The bar keeps its own copies and one cargo target a tip, named in its first line.
