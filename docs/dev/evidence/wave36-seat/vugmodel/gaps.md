# What a person cannot model today (SR1624)

Ten ordinary parts, each typed as a document the way a person would first draw it, and replayed. First run at 0cf1052b3; run again at
79b91b6e4 (`../vugten/run/`). "Whole" means: as first drawn, with no refusal, the body valid, watertight at 0.3, 0.1 and 0.03 mm, and out as
STEP and back with the same volume to 13 digits.

## Today: ten whole

| part | as first drawn | now | what is still refused near it, in the program's own words |
|---|---|---|---|
| 1 flanged bearing housing | flange, boss, stepped bore, circlip groove, 4 bolts, 4 ribs sloping to the boss | WHOLE, 106,272.954 mm3, `parts/01-bearing-housing.vug` | |
| 2 bracket with a gusset | inside round, rounded corners, 4 holes, the gusset drawn to the corner itself | WHOLE, 28,935.909 mm3, `../vugten/parts/02-bracket.vug` (SR1666), to the bit the solid of the gusset drawn 3 mm in | |
| 3 pulley with a V groove | hub, keyway through a chamfered bore, set screw, the groove's lips rounded | WHOLE, 48,820.884 mm3, `../vugcone/parts/03-pulley-rounded.vug` | |
| 4 hex-head bolt | hex head with its 30 degree crown, neck round, tip chamfer, M10 thread | WHOLE, 4,535.430 mm3, `../vugthread/parts/04-hex-bolt.vug` (SR1671); the thread is a note, not cut | a thread on an earlier feature's name, not the body's: `WrongTarget("shank")` |
| 5 knob with a plain grip | domed knob, insert hole, finger grooves cut through the rounded rim | WHOLE, as first drawn since SR1721, `../vugtorus/parts/knob-as-first-drawn.vug`; the other way round, 20,335.692 mm3, `parts/05-knob.vug`, still builds | a cross hole through the rounded rim builds since SR1755; at a slant: "a round hole or bar runs at a slant across a rounded edge or a bend: only one square to the ring, or along its axis, leaves an edge with an exact curve, so this one is not built; make it square, or keep it clear of the rounding" |
| 6 pipe elbow | legs, a mitred corner, a bolted flange straight on each leg | WHOLE, 69,815.739 mm3, `../vugten/parts/06-mitred-elbow.vug` (SR1655); with a bend, `parts/06-pipe-elbow.vug` | a flange or a leg joined by hand to a bare bend builds since SR1753, a cut across the bend since SR1756 |
| 7 gearbox cover | pocket, gasket groove, bolts, bored boss, 2 sloped ribs | WHOLE, 131,385.385 mm3, `parts/07-gearbox-cover.vug` | |
| 8 hinge leaf | knuckles, pin hole, 3 countersunk M3 screws, rounded corners | WHOLE, 5,050.970 mm3, `parts/08-hinge-leaf.vug` | |
| 9 tapered handle | round, domed, the butt rounded, a blind socket, a lanyard hole across | WHOLE, 32,913.783 mm3, `../vugten/parts/09-round-handle.vug` (SR1665, SR1668); flat-sided, 42,522.039 mm3, `../vugten/parts/09-tapered-handle.vug` | nothing: the butt rounded after the lanyard hole builds since SR1691, `../cadjoin/parts/handle-butt-last.vug` |
| 10 snap-fit clip | a clip on a lid, all four sides of its foot rounded, mirrored | WHOLE, 9,111.762 mm3, `../vugten/parts/10-snap-clip.vug` (SR1667) | |

**Modelled is not studied.** Asked for a strength study of each on the joined line (`../cadjoin/sr1689.md`), the program answers for two, the
bracket (2) and the hinge leaf (8). The mesher refuses the other eight, naming the edge or face: a flat sloping across a round (1, 6 mitred,
7; SR1632), a flat across a cone (3, 4; SR1653), a face that comes to a point or whose distance from its axis more than doubles (5, 6 with a
bend, 9, 10; SR1688). A thread is not in a study's figures.

## As it was at the start (0cf1052b3)

The documents are in `tried/` (`.vug.txt`: attempts, not kept solids), every answer in `run/tried-before.txt`; the answers
now in `../vugten/run/tried.txt`.

| part | the ordinary version | what stopped it (the program's own words) | what does build |
|---|---|---|---|
| 1 flanged bearing housing | flange, boss, stepped bore, circlip groove, 4 bolts, root fillet: BUILT. With 4 sloped ribs: NOT | ribs: `Unsupported("oblique section of a curved face")`. A fillet typed after the bolts: `SourceGone`, though the same face named for a load or a hole is found | ribs with a square top; the fillet typed before the holes |
| 2 bracket with a gusset | L, inside fillet, rounded corners, 4 holes, gusset: BUILT, but only when the gusset is drawn 3 mm into the L | gusset drawn to the inside corner beside the fillet: `Contact("tangent faces")` | overlap the gusset |
| 3 pulley with a V groove | groove, hub, keyway, set screw: BUILT. With the bore's edges chamfered: NOT | keyway across the chamfer: `Unsupported("hyperbola section (no hyperbola edge curve)")`. Rounding a groove's rim: `NotClosedForm(Cone, Cylinder)` | leave the chamfer out; draw the rim's round in the profile |
| 4 hex-head bolt blank | hex head, shank, tip chamfer, neck fillet: BUILT. The 30 degree crown on the hex: NOT | crown: the same hyperbola sentence. A thread: `UnknownVerb("thread")` | a head with sharp corners |
| 5 knob with a plain grip | domed knob with an insert hole: BUILT. With finger grooves through the rounded rim: NOT | `NotClosedForm(Cylinder, Torus)` | a lobed outline extruded and rounded all round |
| 6 pipe elbow | the bare 90 degree bend: BUILT. With a straight leg or a flange: NOT | `NotClosedForm(Plane, Torus)`; a mitred elbow: `oblique section of a curved face`; `UnknownVerb("sweep")` | nothing with legs |
| 7 gearbox cover | rounded plate, pocket, gasket groove, bolts, bored boss, straight inside rib: BUILT (holes before the groove) | a rib sloping up to the boss: `oblique section`. Bolts in a grid: `NotPatternable("bx")`. Drafted walls: `UnknownVerb("draft")` | two rows typed twice; walls square |
| 8 hinge leaf | leaf, 3 knuckles, pin hole: BUILT. With M3 countersunk screws: NOT | "the countersink runs over the edge of its face". It does not: a 6 mm, 90 degree countersink in a 3 mm leaf has its cone's tip exactly on the far face, and that refuses | a 5 mm countersink (run on a plain plate) |
| 9 tapered handle | round, domed end, blind socket: BUILT. A flat-sided tapered grip: NOT. A lanyard hole across it: NOT | `UnknownKey("taper")`, `UnknownVerb("loft")`; sloped side cuts across rounded corners: `oblique section`; lanyard hole: `NotClosedForm(Cylinder, Cone)` | round only |
| 10 snap-fit clip | clip on a plate, mirrored to a pair; a clip in one profile with root fillets: BUILT. Root fillet on a clip narrower than its plate: NOT | `Unsupported("fillet end edge along the edge")`; all four sides: `CornerNotBlended("partial")` | clip as wide as the plate |

## The ranking

Built since: ranks 1 to 7, 9 and 10, 11 as a note, and of rank 8 the rounding of a groove's lips. The cut through a
rounded rim (8) is built since SR1721. Left: a thread that is cut (11).

A part counts when its ordinary version is refused outright ("stops"), or builds only by a detour ("detour").

| rank | missing | stops | detour | kind of work |
|---|---|---|---|---|
| 1 | a sloped or flat cut across a round face (cylinder, then cone) | 1, 7, 9, 6 (mitre) on a cylinder; 3, 4 on a cone | | NEW geometry: one exact edge kind. No new surface |
| 2 | taper on an extrude (draft) | 9 | 5, 7, 10 when moulded | statement over existing surfaces (planes and cones), a new builder |
| 3 | sweep a profile along a path | 6 | | statement over existing surfaces (planes, cylinders, tori), a new builder |
| 4 | a countersink whose cone's tip lies on the far face | 8 | any countersink twice as wide as the plate is thick | a defect, small |
| 5 | a pattern in two directions | | 2, 7, 8 | statement over what brep_core does |
| 6 | an edge word that still names its edge after a later hole | | 1, 3, 7, 8 (typed documents; the screen writes the long word itself) | names only |
| 7 | rounding the foot of a rib or clip that ends part way | 10 | 2 | new corner work in the fillet |
| 8 | cutting or rounding a rounded rim | 5 | 3 | NEW geometry (the edge has an exact curve; a cut torus face is what is missing, SR1670) |
| 9 | a round hole across a taper | 9 | | NEW geometry (cylinder across cone) |
| 10 | a rib drawn to a fillet's tangent line | | 2 | boolean, tangent contact |
| 11 | a thread | 4 as a drawing; the blank does not need one | 5 | a note on the document, or a real helix (a new surface kind) |

Not met by any of the ten: a different thickness per wall in `shell` (`UnknownKey`), a fillet whose radius changes along the edge,
a loft between two unlike outlines. Already there and used: mirror, linear and circular pattern, revolve with the axis off the
profile, parameters driving a rebuild, a groove cut inside a bore.
