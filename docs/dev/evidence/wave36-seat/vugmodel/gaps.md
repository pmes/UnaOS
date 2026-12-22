# What a person cannot model today (SR1624)

Ten ordinary parts, each typed as a document and replayed at 0cf1052b3. The documents are in `tried/` (`.vug.txt`: attempts, not kept solids), every answer in
`run/tried-before.txt`. "Built" means: no refusal, the body validates, and it leaves as STEP and comes back with the same volume.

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

**Since then** (`run/tried-after.txt`, then `../vugcone/`): ranks 1 (across a cylinder and a cone), 2, 3, 4, 5, 6 and 7 are built, and of rank 8
the rounding of a groove's lips (SR1627, SR1650). Still refused: a cut through a rounded rim (8), and ranks 9 to 11. All four sides of a
clip's foot at once stay refused.

## The ranking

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
| 8 | cutting or rounding a rounded rim | 5 | 3 | NEW geometry (a cylinder across a torus has no closed form) |
| 9 | a round hole across a taper | 9 | | NEW geometry (cylinder across cone) |
| 10 | a rib drawn to a fillet's tangent line | | 2 | boolean, tangent contact |
| 11 | a thread | 4 as a drawing; the blank does not need one | 5 | a note on the document, or a real helix (a new surface kind) |

Not met by any of the ten: a different thickness per wall in `shell` (`UnknownKey`), a fillet whose radius changes along the edge,
a loft between two unlike outlines. Already there and used: mirror, linear and circular pattern, revolve with the axis off the
profile, parameters driving a rebuild, a groove cut inside a bore.
