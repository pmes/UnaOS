# SR1560 VUG-HOLE-FEATURE — the plan, not built in this arc

The seat's conditions (MEASURE 5): the ISO 273 table is recalled data, so every figure is marked recalled in
material_core's manner and the standard is cited by number; a hole is never presented as "to standard" beyond naming the
table row; a countersink and a counterbore replay as cuts, with the volume checked against closed form; the hole's faces
get durable names, so a study can hold a pin in it by word.

What it takes, measured at 4b90a9f2d:
1. doc_core src/lex.rs is 1,491 lines, at the 1,500 cap. Split it first as a pure move (the statement readers by
   family), the way brep_core bool.rs was split at 71009d380.
2. Stmt::Hole: `hole <id> on=<body> face=<planar face word> at=[x y] d=<mm> | std=<M size> fit=fine|medium|coarse
   depth=thru|<mm> [cbore=[D h] | csink=[D deg]]`. Write, read, diff and the face's key. vugface_core's help table
   pins its spellings; condition 6 says run the help-key pins whole.
3. Replay: ONE cutter per hole. A revolve of a stepped profile about the hole's axis (the face's normal at `at`), flush
   with the face plane (the co-planar caps go through SR1337's road). Bore r, counterbore R and h, countersink a cone
   from D/2 at the face down to r. Subtracted by THE boolean. A through hole runs the bore past the body's far side.
   The countersink's cone face is whole (its top circle is on the face plane), so no cone split is needed.
4. Names: today an entity statement's index is one EntityId, so a hole's bore, counterbore wall, its floor and the
   countersink cone would share one source and refuse `Ambiguous`. Proposed: the hole statement stamps one synthetic
   EntityId per profile segment and registers a spelling `<hole id>.bore` / `.cbore` / `.cbore-floor` / `.csink` /
   `.bottom` in doc_core's Ids map (replay.rs `Ids`, the map `spell_word` reads). A study then writes
   `face=[operand 1 [swept revolve h1.bore]]`; that word keeps resolving through later booleans (the lift rule).
5. ISO 273: doc_core standards.rs already holds the M1.6 to M30 clearance holes (fine / medium / coarse). Each figure
   is shown as "ISO 273 (ISO 20273) medium, M6: 6.6 mm, recalled" and is never called "to standard".
6. Closed forms: bore pi r^2 L; counterbore + pi (R^2 - r^2) h; countersink cone frustum pi/3 hc (R^2 + R r + r^2) with
   hc = (R - r) / tan(deg/2). Each to 1e-12.
Cost: medium (doc_core, vugface_core key and help pins, tests). Recommended next, as its own arc.
